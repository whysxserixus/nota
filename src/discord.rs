use crate::config::DiscordButton;
use crate::cues::{self, Cue};
use crate::i18n::tr;
use discord_rich_presence::{
    activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps},
    DiscordIpc, DiscordIpcClient,
};
use std::{
    collections::VecDeque,
    sync::{
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    pub video_id: String,
    /// `video_id` – a Spotify track, not a YouTube video.
    pub spotify: bool,
    pub started_at: i64,
    pub duration: i64,
    /// Timed lyrics lines; empty – show the title and artist.
    pub lyrics: Arc<Vec<Cue>>,
    /// When this song would have started from zero – including the manual lyrics offset.
    pub zero: Instant,
    /// Link to the "Listen along" room; empty – no button.
    pub listen: String,
    /// Who we listen with: "Listening together: 2"; empty – alone.
    pub company: String,
    /// Language of our captions: once switched, the card is sent anew.
    pub lang: &'static str,
}

#[derive(Clone)]
enum Msg {
    Show(Presence),
    Clear,
    /// Remove unless a new one appears within `HOLD`: there is a moment without music
    /// between tracks.
    Fade,
}

pub struct Handle {
    tx: Sender<Msg>,
    last: Mutex<Option<Presence>>,
    fading: Mutex<bool>,
    /// Lines of the current lyrics: `(whose they are, lines)`.
    cues: Mutex<(String, Arc<Vec<Cue>>)>,
}

/// The "Nota" Discord application – the status works without the user's own Application ID.
pub const DEFAULT_CLIENT_ID: &str = "1571974623984230622";

/// `discord_client_id` from the config is only an override; empty → built-in.
fn client_id(configured: &str) -> String {
    match configured.trim() {
        "" => DEFAULT_CLIENT_ID.to_string(),
        id => id.to_string(),
    }
}

/// Our captions are in Nota's language (`tr`). Discord accepts up to 32 bytes, and a Cyrillic
/// letter takes two.
const LISTEN_LABEL: &str = "Слухати разом";
const SPOTIFY_LABEL: &str = "Слухати у Spotify";
const YOUTUBE_LABEL: &str = "Слухати в YouTube Music";

impl Handle {
    pub fn start(client_id_override: &str, buttons: &[DiscordButton]) -> Self {
        let client_id = client_id(client_id_override);
        // Empty `discord_buttons` → our button for the track; the user's own buttons stay as written.
        let buttons = (!buttons.is_empty()).then(|| valid_buttons(buttons));
        let (tx, rx) = mpsc::channel::<Msg>();
        thread::Builder::new()
            .name("nota-discord".into())
            .spawn(move || {
                let mut client: Option<DiscordIpcClient> = None;
                let mut last_attempt: Option<Instant> = None;
                let mut stage = Stage::default();
                // The buttons Discord last confirmed: only a change of the set is logged.
                let mut shown_buttons: Option<String> = None;
                loop {
                    // Without a connection time does not matter: try once per `RETRY`.
                    let wait = match stage.due(Instant::now()) {
                        Some(at) if client.is_some() || dry() => at.saturating_duration_since(Instant::now()).max(Duration::from_millis(20)),
                        _ => RETRY,
                    };
                    match rx.recv_timeout(wait) {
                        Ok(msg) => stage.want(Instant::now(), msg),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    while let Ok(msg) = rx.try_recv() {
                        stage.want(Instant::now(), msg);
                    }
                    // The card must be removed at once even when the update limit is used up:
                    // Discord clears it as soon as the connection is closed. Without a
                    // connection nothing is shown anyway.
                    let connected = client.is_some() || dry();
                    if stage.clearing(Instant::now()) && (!connected || stage.due(Instant::now()).is_some_and(|at| Instant::now() < at)) {
                        if dry() {
                            log::info!("Discord: картки нема");
                        }
                        if let Some(mut open) = client.take() {
                            let _ = open.close();
                            last_attempt = None;
                        }
                        stage.cleared();
                        continue;
                    }
                    if stage.due(Instant::now()).is_none_or(|at| Instant::now() < at) {
                        continue;
                    }
                    let Some(card) = stage.next(Instant::now()) else { continue };
                    // Scenarios check the card in the log: the real Discord on this PC must
                    // not be touched.
                    #[cfg(debug_assertions)]
                    if dry() {
                        match &card {
                            None => log::info!("Discord: картки нема"),
                            Some((p, line)) => {
                                let labels: Vec<_> = links(p, buttons.as_deref()).into_iter().map(|(label, _)| label).collect();
                                log::info!("Discord: {} – {} | {line} | {} | {} | {}", p.title, p.artist, about(p), labels.join(", "), p.listen);
                            }
                        }
                        stage.sent(Instant::now(), card);
                        continue;
                    }
                    if client.is_none() {
                        if last_attempt.is_some_and(|t| t.elapsed() < RETRY) {
                            continue;
                        }
                        last_attempt = Some(Instant::now());
                        let mut fresh = DiscordIpcClient::new(&client_id);
                        if fresh.connect().is_err() {
                            continue;
                        }
                        client = Some(fresh);
                    }
                    let Some(active) = client.as_mut() else { continue };
                    let result = match &card {
                        None => active.clear_activity(),
                        Some((p, line)) => active.set_activity(build(p, line, buttons.as_deref())),
                    }
                    .and_then(|()| active.recv());
                    match result {
                        Ok((_, reply)) => {
                            if reply.get("evt").and_then(|e| e.as_str()) == Some("ERROR") {
                                log::warn!("Discord відхилив статус: {}", reply.get("data").unwrap_or(&reply));
                            } else if card.is_some() {
                                let labels = reply.pointer("/data/buttons").map(|b| b.to_string()).unwrap_or_else(|| "[]".into());
                                if shown_buttons.as_deref() != Some(labels.as_str()) {
                                    log::info!("Discord прийняв статус, кнопки: {labels}");
                                    shown_buttons = Some(labels);
                                }
                            }
                            stage.sent(Instant::now(), card);
                        }
                        Err(_) => {
                            let _ = active.close();
                            client = None;
                        }
                    }
                }
            })
            .ok();
        Self {
            tx,
            last: Default::default(),
            fading: Default::default(),
            cues: Default::default(),
        }
    }

    /// Lyrics lines for the card; computed once per song, not every second.
    pub fn cues(&self, lyrics: &crate::lyrics::Lyrics) -> Arc<Vec<Cue>> {
        let of = format!("{}|{}|{}", lyrics.key, lyrics.source, lyrics.lines.len());
        let mut known = self.cues.lock().unwrap_or_else(|e| e.into_inner());
        if known.0 != of {
            *known = (of, Arc::new(cues::cues(&lyrics.lines)));
        }
        known.1.clone()
    }

    /// `loading` – there is no card only because the track is still loading.
    pub fn update(&self, next: Option<Presence>, loading: bool) {
        let tx = &self.tx;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let same = match (&*last, &next) {
            // A pause was set while the card was lingering: remove it at once.
            (None, None) => loading || !std::mem::take(&mut *self.fading.lock().unwrap_or_else(|e| e.into_inner())),
            (Some(a), Some(b)) => {
                a.title == b.title
                    && a.artist == b.artist
                    && Arc::ptr_eq(&a.lyrics, &b.lyrics)
                    && moved(a.zero, b.zero) <= DRIFT
                    && a.video_id == b.video_id
                    && a.listen == b.listen
                    && a.company == b.company
                    && a.lang == b.lang
                    && a.cover == b.cover
                    && a.duration == b.duration
                    && (a.started_at - b.started_at).abs() <= 3
            }
            _ => false,
        };
        if same {
            return;
        }
        *self.fading.lock().unwrap_or_else(|e| e.into_inner()) = next.is_none() && loading;
        let _ = tx.send(match &next {
            Some(p) => Msg::Show(p.clone()),
            None if loading => Msg::Fade,
            None => Msg::Clear,
        });
        *last = next;
    }
}

/// The engine position arrives once a second and wanders a little; a more noticeable jump is a seek or a
/// lyrics offset.
const DRIFT: Duration = Duration::from_millis(500);

fn moved(a: Instant, b: Instant) -> Duration {
    a.max(b) - a.min(b)
}

/// How long the old card waits for the next track while it loads.
const HOLD: Duration = Duration::from_secs(3);

/// The scenario build writes the card to the log instead of Discord.
fn dry() -> bool {
    cfg!(debug_assertions) && std::env::var_os("NOTA_DISCORD").is_some()
}

/// What is on the card now, what should be there and when to send it. No clock and no Discord, so it can be
/// tested on made-up time.
#[derive(Default)]
struct Stage {
    /// `None` – nothing new; `Some(None)` – remove the card.
    want: Option<Option<Presence>>,
    /// The card and line that Discord shows.
    shown: Option<(Presence, String)>,
    /// The following lines by plan.
    shows: VecDeque<(Instant, String)>,
    sends: VecDeque<Instant>,
    /// The card is not removed before this time.
    hold: Option<Instant>,
}

impl Stage {
    fn want(&mut self, now: Instant, msg: Msg) {
        self.hold = matches!(msg, Msg::Fade).then(|| now + HOLD);
        self.want = Some(match msg {
            Msg::Show(p) => Some(p),
            Msg::Clear | Msg::Fade => None,
        });
    }

    fn clearing(&self, now: Instant) -> bool {
        matches!(self.want, Some(None)) && self.hold.is_none_or(|at| at <= now)
    }

    fn cleared(&mut self) {
        (self.want, self.shown) = (None, None);
        self.shows.clear();
    }

    /// When to send the next one; `None` – nothing to send.
    fn due(&self, now: Instant) -> Option<Instant> {
        let Some(want) = &self.want else { return self.shows.front().map(|(at, _)| (*at).max(next_send(&self.sends, false).unwrap_or(*at))) };
        let at = match (&self.shown, want) {
            // Only the words, the time or the company changed: wait until it fits the plan, leaving
            // the reserve to the track.
            (Some((prev, _)), Some(next)) if same_card(prev, next) => return Some(self.line_from(next).max(now)),
            _ => next_send(&self.sends, true).unwrap_or(now),
        };
        let hold = self.hold.filter(|_| want.is_none()).unwrap_or(now);
        Some(at.max(now).max(hold))
    }

    fn history(&self, zero: Instant) -> Vec<f64> {
        self.sends.iter().map(|at| if *at >= zero { (*at - zero).as_secs_f64() } else { -(zero - *at).as_secs_f64() }).collect()
    }

    fn line_from(&self, p: &Presence) -> Instant {
        let at = cues::allowed(&self.history(p.zero));
        if at > 0.0 { p.zero + Duration::from_secs_f64(at) } else { p.zero }
    }

    /// What to send now; the outer `None` – nothing new will be on the card.
    #[allow(clippy::option_option)]
    fn next(&mut self, now: Instant) -> Option<Option<(Presence, String)>> {
        let Some(want) = self.want.take() else {
            let (_, line) = self.shows.pop_front()?;
            let (card, _) = self.shown.clone()?;
            return Some(Some((card, line)));
        };
        self.shows.clear();
        let Some(card) = want else { return Some(None) };
        let song = now.saturating_duration_since(card.zero).as_secs_f64();
        let (line, shows) = cues::plan(&card.lyrics, song, &self.history(card.zero));
        self.shows = shows.into_iter().map(|cue| (card.zero + Duration::from_secs_f64(cue.at.max(0.0)), cue.text)).collect();
        match &mut self.shown {
            // The line is the same – no update needed, only the plan is new.
            Some((prev, shown)) if same_card(prev, &card) && prev.company == card.company && *shown == line => {
                *prev = card;
                None
            }
            _ => Some(Some((card, line))),
        }
    }

    fn sent(&mut self, now: Instant, card: Option<(Presence, String)>) {
        self.shown = card;
        self.sends.push_back(now);
        if self.sends.len() > WINDOW_SENDS {
            self.sends.pop_front();
        }
    }
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fit(text: &str) -> String {
    let mut out = String::new();
    for ch in text.trim().chars() {
        if out.len() + ch.len_utf8() > 128 {
            break;
        }
        out.push(ch);
    }
    while out.len() < 2 {
        out.push(' ');
    }
    out
}

fn valid_buttons(buttons: &[DiscordButton]) -> Vec<DiscordButton> {
    buttons
        .iter()
        .filter_map(|b| {
            let label = b.label.trim();
            let url = b.url.trim();
            let ok = !label.is_empty() && label.len() <= 32 && (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 500;
            if !ok {
                log::warn!("кнопку Discord «{label}» пропущено: підпис 1–32 байти, посилання http(s)");
            }
            ok.then(|| DiscordButton { label: label.to_string(), url: url.to_string() })
        })
        .take(2)
        .collect()
}

const RETRY: Duration = Duration::from_secs(15);
/// Discord lets through no more than 5 status updates per 20 s. Lyrics lines follow the plan (`cues`) and
/// take at most four. A track change or the appearance of buttons ("Listen along" of a freshly created room)
/// goes as a cluster – up to 3 per 8 s at intervals of at least 1 s, so that the button appears at once.
const QUICK_GAP: Duration = Duration::from_secs(1);
const BURST: usize = 3;
const BURST_WINDOW: Duration = Duration::from_secs(8);
const WINDOW: Duration = Duration::from_secs(20);
const WINDOW_SENDS: usize = 5;

/// Whether it is the same card, ignoring the lyrics line and the company. A seek is visible on the time bar,
/// so it makes a different card.
fn same_card(prev: &Presence, next: &Presence) -> bool {
    prev.video_id == next.video_id
        && prev.listen == next.listen
        && prev.lang == next.lang
        && prev.title == next.title
        && prev.artist == next.artist
        && prev.cover == next.cover
        && prev.duration == next.duration
        && (prev.started_at - next.started_at).abs() <= 3
}

/// When the next update may be sent; `sent` – times of the last sends (at most `WINDOW_SENDS`). `burst` –
/// another track or new buttons: up to `BURST` of those per `BURST_WINDOW`. Discord's hard limit –
/// `WINDOW_SENDS` per `WINDOW` – always applies.
fn next_send(sent: &VecDeque<Instant>, burst: bool) -> Option<Instant> {
    let nth_last = |n: usize| (sent.len() >= n).then(|| sent[sent.len() - n]);
    let mut at = *sent.back()? + QUICK_GAP;
    if burst {
        if let Some(t) = nth_last(BURST) {
            at = at.max(t + BURST_WINDOW);
        }
    }
    if let Some(t) = nth_last(WINDOW_SENDS) {
        at = at.max(t + WINDOW);
    }
    Some(at)
}

fn image_url(p: &Presence) -> Option<String> {
    if p.cover.starts_with("https://") && p.cover.len() <= 256 {
        return Some(p.cover.clone());
    }
    (!p.video_id.is_empty() && !p.spotify).then(|| format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", p.video_id))
}

/// The state and the cover caption. The second lyrics line takes the place of the company and album while it
/// is on the card; without a cover there is no caption, so the text stays on one line.
fn state_and_caption(p: &Presence, line: &str) -> (String, String) {
    let (first, second) = if image_url(p).is_some() { cues::rows(line) } else { (line, "") };
    let state = if line.is_empty() { p.artist.clone() } else { format!("♪ {first}") };
    (state, if second.is_empty() { about(p) } else { second.into() })
}

/// Caption under the cover: the company goes first, so that a long album title does not cut
/// it off.
fn about(p: &Presence) -> String {
    [p.company.as_str(), &p.album].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn build(p: &Presence, line: &str, buttons: Option<&[DiscordButton]>) -> Activity<'static> {
    let (state, caption) = state_and_caption(p, line);
    let mut assets = Assets::new();
    if let Some(url) = image_url(p) {
        assets = assets.large_image(url);
        if !caption.is_empty() {
            assets = assets.large_text(fit(&caption));
        }
    }
    let mut stamps = Timestamps::new().start(p.started_at);
    if p.duration > 0 {
        stamps = stamps.end(p.started_at + p.duration);
    }
    let details = if line.is_empty() { p.title.clone() } else { format!("{} – {}", p.title, p.artist) };
    let mut activity = Activity::new()
        .activity_type(ActivityType::Listening)
        .status_display_type(StatusDisplayType::Details)
        .details(fit(&details))
        .state(fit(&state))
        .assets(assets)
        .timestamps(stamps);
    let links = links(p, buttons);
    if !links.is_empty() {
        activity = activity.buttons(links.into_iter().map(|(label, url)| Button::new(label, url)).collect());
    }
    activity
}

/// "Listen along" goes first, then the buttons from the config (`None` – to YouTube Music); Discord shows two
/// at most. Party secrets (Discord's own "Join" button) are incompatible with buttons, so they are not sent.
fn links(p: &Presence, buttons: Option<&[DiscordButton]>) -> Vec<(String, String)> {
    let ours = [DiscordButton { label: tr(YOUTUBE_LABEL).into(), url: "https://music.youtube.com/watch?v={videoId}".into() }];
    let buttons = buttons.unwrap_or(&ours);
    let listen = (!p.listen.is_empty() && p.listen.len() <= 512).then(|| (tr(LISTEN_LABEL).to_string(), p.listen.clone()));
    let spotify = p.spotify.then(|| (tr(SPOTIFY_LABEL).to_string(), format!("https://open.spotify.com/track/{}", p.video_id)));
    listen
        .into_iter()
        .chain(spotify)
        .chain(
            buttons
                .iter()
                .filter(|b| !b.url.contains("{videoId}") || !(p.video_id.is_empty() || p.spotify))
                .map(|b| (b.label.clone(), b.url.replace("{videoId}", &p.video_id))),
        )
        .take(2)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(label: &str, url: &str) -> DiscordButton {
        DiscordButton { label: label.into(), url: url.into() }
    }

    #[test]
    fn limits_are_counted_in_bytes() {
        let long = "ш".repeat(100);
        assert_eq!(fit(&long).len(), 128);
        assert_eq!(fit("a"), "a ");
    }

    #[test]
    fn bad_buttons_are_dropped_and_only_two_kept() {
        let kept = valid_buttons(&[
            button("Слухати на YouTube Music", "https://music.youtube.com"),
            button("me", "https://example.com/me"),
            button("", "https://example.com"),
            button("ftp", "ftp://example.com"),
            button("a", "https://a.example"),
            button("b", "https://b.example"),
        ]);
        let labels: Vec<_> = kept.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, ["me", "a"]);
    }

    #[test]
    fn empty_client_id_falls_back_to_builtin() {
        assert_eq!(client_id(""), DEFAULT_CLIENT_ID);
        assert_eq!(client_id("   "), DEFAULT_CLIENT_ID);
        assert_eq!(client_id(" 123 "), "123");
    }

    #[test]
    fn our_labels_fit_in_every_language() {
        for label in [LISTEN_LABEL, SPOTIFY_LABEL, YOUTUBE_LABEL] {
            for (index, lang) in crate::i18n::LANGS.iter().enumerate() {
                let text = crate::i18n::tr_in(index, label);
                assert!(text.len() <= 32, "{lang}: {text}");
                assert_eq!(text == label, *lang == "uk", "{lang}: {text}");
            }
        }
    }

    #[test]
    fn company_stands_before_the_album() {
        let with = |company: &str, album: &str| about(&Presence { company: company.into(), album: album.into(), ..presence("") });
        assert_eq!(with("Слухають разом: 2", "IGOR"), "Слухають разом: 2 · IGOR");
        assert_eq!((with("", "IGOR"), with("Слухають разом: 2", "")), ("IGOR".into(), "Слухають разом: 2".into()));
    }

    #[test]
    fn the_second_lyrics_row_takes_the_caption_only_while_it_is_shown() {
        let card = Presence { company: "Слухають разом: 2".into(), album: "IGOR".into(), ..presence("") };
        let rows = |p: &Presence, line: &str| state_and_caption(p, line);
        assert_eq!(rows(&card, "перший / другий"), ("♪ перший".into(), "другий".into()));
        assert_eq!(rows(&card, "один"), ("♪ один".into(), "Слухають разом: 2 · IGOR".into()));
        assert_eq!(rows(&card, ""), ("a".into(), "Слухають разом: 2 · IGOR".into()));
        let bare = Presence { video_id: String::new(), ..card };
        assert_eq!(rows(&bare, "перший / другий").0, "♪ перший / другий");
    }

    fn presence(listen: &str) -> Presence {
        Presence {
            title: "t".into(),
            artist: "a".into(),
            album: String::new(),
            cover: String::new(),
            video_id: "dQw4w9WgXcQ".into(),
            spotify: false,
            started_at: 0,
            duration: 0,
            lyrics: Default::default(),
            zero: Instant::now(),
            listen: listen.into(),
            company: String::new(),
            lang: "uk",
        }
    }

    #[test]
    fn listen_along_goes_first_and_keeps_two() {
        let url = "https://whysxserixus.github.io/nota/listen/#AbCdEfGhIjKlMnOpQrSt_-";
        let custom = [button("me", "https://example.com/me"), button("b", "https://b.example")];
        let labels = |list: Vec<(String, String)>| list.into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(links(&presence(url), Some(&custom))), [tr(LISTEN_LABEL), "me"]);
        assert_eq!(labels(links(&presence(""), Some(&custom))), ["me", "b"]);
        let with_default = links(&presence(url), None);
        assert_eq!(with_default[0].1, url);
        assert_eq!(with_default[1].1, "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
    }

    #[test]
    fn spotify_track_links_to_spotify_only() {
        let track = Presence { spotify: true, video_id: "4iV5W9uYEdYUVa79Axb7Rh".into(), ..presence("") };
        assert_eq!(links(&track, None), [(tr(SPOTIFY_LABEL).to_string(), "https://open.spotify.com/track/4iV5W9uYEdYUVa79Axb7Rh".to_string())]);
        assert_eq!(image_url(&track), None);
    }

    fn sends(start: Instant, at: &[u64]) -> VecDeque<Instant> {
        at.iter().map(|&s| start + Duration::from_secs(s)).collect()
    }

    #[test]
    fn short_burst_then_at_most_five_updates_in_20_s() {
        let t = Instant::now();
        let at = |s: u64| Some(t + Duration::from_secs(s));
        assert_eq!(next_send(&VecDeque::new(), true), None);
        assert_eq!(next_send(&sends(t, &[0]), true), at(1));
        assert_eq!(next_send(&sends(t, &[0, 1]), true), at(2));
        assert_eq!(next_send(&sends(t, &[0, 1, 2]), true), at(8));
        assert_eq!(next_send(&sends(t, &[0, 30, 31]), true), at(32));
        assert_eq!(next_send(&sends(t, &[0, 1, 2, 8, 9]), true), at(20));
        assert_eq!(next_send(&sends(t, &[0, 4, 8, 12, 16]), true), at(20));
    }

    /// Runs a scene on a made-up clock. `events` – `(second, card; None – pause)`; returns everything sent.
    fn play(start: Instant, events: Vec<(f64, Msg)>, until: f64) -> Vec<(f64, Option<(Presence, String)>)> {
        let clock = |s: f64| start + Duration::from_secs_f64(s);
        let mut stage = Stage::default();
        let mut out = Vec::new();
        let mut events = events.into_iter().peekable();
        let mut now = 0.0;
        while now < until {
            while let Some((_, msg)) = events.next_if(|(at, _)| *at <= now) {
                stage.want(clock(now), msg);
            }
            if stage.due(clock(now)).is_some_and(|at| at <= clock(now)) {
                if let Some(card) = stage.next(clock(now)) {
                    out.push((now, card.clone()));
                    stage.sent(clock(now), card);
                }
            }
            now += 0.05;
        }
        out
    }

    fn lyrics(name: &str) -> Arc<Vec<Cue>> {
        let all: serde_json::Value = serde_json::from_str(include_str!("cues_timings.json")).unwrap();
        let rows = all[name].as_array().unwrap();
        let line = |(i, row): (usize, &serde_json::Value)| Cue { at: row[0].as_f64().unwrap(), text: if row[1] == 0 { String::new() } else { format!("{i}") } };
        Arc::new(rows.iter().enumerate().map(line).collect())
    }

    fn singing(start: Instant, name: &str, song_at: f64, now: f64) -> Presence {
        let zero = start + Duration::from_secs_f64(now) - Duration::from_secs_f64(song_at);
        Presence { lyrics: lyrics(name), zero, started_at: (now - song_at) as i64, ..presence("") }
    }

    fn never_over_the_limit(out: &[(f64, Option<(Presence, String)>)]) {
        for (i, (at, _)) in out.iter().enumerate() {
            let count = out[i..].iter().take_while(|(t, _)| t - at < 19.95).count();
            assert!(count <= WINDOW_SENDS, "{count} за 20 с від {at}");
        }
    }

    #[test]
    fn a_whole_evening_stays_within_the_limit() {
        // Starts far from the clock's zero: the `zero` of a seeked song lies in the past.
        let start = Instant::now() + Duration::from_secs(4000);
        let first = singing(start, "rap", 0.0, 0.0);
        let button = Presence { listen: "https://a/listen#x".into(), ..first.clone() };
        let pair = Presence { company: "Слухають разом: 2".into(), ..button.clone() };
        let seek = Presence { company: pair.company.clone(), listen: pair.listen.clone(), ..singing(start, "rap", 200.0, 61.0) };
        let next = Presence { video_id: "next".into(), title: "next".into(), ..singing(start, "ballad", 0.0, 100.5) };
        let events = vec![(0.0, Msg::Show(first)), (1.0, Msg::Show(button)), (30.0, Msg::Show(pair)), (61.0, Msg::Show(seek)), (100.0, Msg::Fade), (100.5, Msg::Show(next.clone())), (140.0, Msg::Clear), (141.0, Msg::Show(Presence { zero: next.zero + Duration::from_secs(1), ..next }))];
        let out = play(start, events, 220.0);
        never_over_the_limit(&out);
        let first_after = |at: f64, is: &dyn Fn(&Option<(Presence, String)>) -> bool| out.iter().find(|(t, card)| *t >= at - 0.01 && is(card)).map(|(t, _)| t - at).unwrap();
        // The button, a seek, a new track and a pause do not wait for the lines.
        assert!(first_after(1.0, &|c| c.as_ref().is_some_and(|(p, _)| !p.listen.is_empty())) < 0.2);
        assert!(first_after(30.0, &|c| c.as_ref().is_some_and(|(p, _)| !p.company.is_empty())) < 8.0);
        assert!(first_after(61.0, &|c| c.as_ref().is_some_and(|(p, _)| p.started_at < -100)) < 0.2);
        assert!(first_after(100.5, &|c| c.as_ref().is_some_and(|(p, _)| p.title == "next")) < 0.2);
        assert!(first_after(140.0, &|c| c.is_none()) < 0.2);
        // The card did not flicker between tracks.
        assert!(!out.iter().any(|(t, card)| (100.0..101.0).contains(t) && card.is_none()));
    }

    #[test]
    fn lines_come_exactly_when_sung_and_never_stall() {
        let start = Instant::now() + Duration::from_secs(4000);
        for name in ["rap", "ballad", "uneven", "japanese"] {
            let out = play(start, vec![(0.0, Msg::Show(singing(start, name, 0.0, 0.0)))], 200.0);
            never_over_the_limit(&out);
            let lines = lyrics(name);
            for (at, card) in out.iter().skip(1) {
                let (_, text) = card.as_ref().unwrap();
                let Some(first) = text.split(" / ").next().filter(|text| !text.is_empty()) else { continue };
                let sung = lines.iter().find(|cue| cue.text == first).unwrap().at;
                assert!((at - sung).abs() < 0.06, "{name}: «{text}» о {at}, а співають о {sung}");
            }
        }
    }

    #[test]
    fn a_loading_gap_keeps_the_card_but_a_long_one_clears_it() {
        let start = Instant::now();
        let card = presence("");
        let out = play(start, vec![(0.0, Msg::Show(card.clone())), (10.0, Msg::Fade)], 30.0);
        assert_eq!(out.len(), 2);
        assert!(out[1].1.is_none() && (13.0..13.2).contains(&out[1].0));
        let out = play(start, vec![(0.0, Msg::Show(card)), (10.0, Msg::Clear)], 30.0);
        assert!(out[1].1.is_none() && out[1].0 < 10.2);
    }

    #[test]
    fn a_new_offset_moves_the_plan_without_a_new_card() {
        let start = Instant::now() + Duration::from_secs(4000);
        let card = singing(start, "ballad", 0.0, 0.0);
        let later = Presence { zero: card.zero + Duration::from_secs(2), ..card.clone() };
        let sung = card.lyrics.iter().find(|cue| cue.at > 20.0 && !cue.text.is_empty()).unwrap().clone();
        let seen = |events: Vec<(f64, Msg)>| play(start, events, 60.0).iter().find(|(_, c)| c.as_ref().is_some_and(|(_, text)| text.starts_with(&sung.text))).unwrap().0;
        let (before, after) = (seen(vec![(0.0, Msg::Show(card.clone()))]), seen(vec![(0.0, Msg::Show(card)), (5.0, Msg::Show(later))]));
        assert!((after - before - 2.0).abs() < 0.1, "{before} {after}");
    }
}
