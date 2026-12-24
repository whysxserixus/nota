use crate::config::DiscordButton;
use crate::i18n::tr;
use discord_rich_presence::{
    activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps},
    DiscordIpc, DiscordIpcClient,
};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Sender},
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
    /// `video_id` – трек Spotify, а не відео YouTube.
    pub spotify: bool,
    pub started_at: i64,
    pub duration: i64,
    pub line: String,
    /// Посилання на кімнату «Слухати разом»; порожнє – кнопки нема.
    pub listen: String,
    /// З ким слухаємо: «Слухають разом: 2»; порожньо – самі.
    pub company: String,
    /// Мова наших підписів: перемкнули – картку шлемо наново.
    pub lang: &'static str,
}

#[derive(Clone)]
enum Msg {
    Show(Presence),
    Clear,
}

pub struct Handle {
    tx: Sender<Msg>,
    last: std::sync::Mutex<Option<Presence>>,
}

/// Застосунок Discord «Nota» – статус працює без власного Application ID.
pub const DEFAULT_CLIENT_ID: &str = "1571974623984230622";

/// `discord_client_id` з конфігу – лише перевизначення; порожній → вбудований.
fn client_id(configured: &str) -> String {
    match configured.trim() {
        "" => DEFAULT_CLIENT_ID.to_string(),
        id => id.to_string(),
    }
}

/// Наші підписи – мовою Nota (`tr`). Discord приймає до 32 байтів, а кирилична літера – це два.
const LISTEN_LABEL: &str = "Слухати разом";
const SPOTIFY_LABEL: &str = "Слухати у Spotify";
const YOUTUBE_LABEL: &str = "Слухати в YouTube Music";

impl Handle {
    pub fn start(client_id_override: &str, buttons: &[DiscordButton]) -> Self {
        let client_id = client_id(client_id_override);
        // Порожній `discord_buttons` → наша кнопка на трек; свої кнопки користувача лишаються, як він їх написав.
        let buttons = (!buttons.is_empty()).then(|| valid_buttons(buttons));
        let (tx, rx) = mpsc::channel::<Msg>();
        thread::Builder::new()
            .name("nota-discord".into())
            .spawn(move || {
                let mut client: Option<DiscordIpcClient> = None;
                let mut last_attempt: Option<Instant> = None;
                let mut pending: Option<Msg> = None;
                let mut sent: VecDeque<Instant> = VecDeque::new();
                // Кнопки, які Discord востаннє підтвердив: пишемо в журнал лише зміну набору.
                let mut shown_buttons: Option<String> = None;
                // Останній показаний стан: за ним відрізняємо просту зміну рядка тексту (рівний крок)
                // від зміни треку чи появи кнопок (кластер швидких оновлень).
                let mut last_shown: Option<Presence> = None;
                loop {
                    let pace = pending.as_ref().map_or(Pace::Burst, |msg| pace(last_shown.as_ref(), msg));
                    let wait = match (&pending, next_send(&sent, pace)) {
                        (Some(_), Some(at)) if client.is_some() => at.saturating_duration_since(Instant::now()).max(Duration::from_millis(50)),
                        _ => RETRY,
                    };
                    match rx.recv_timeout(wait) {
                        Ok(msg) => pending = Some(msg),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    while let Ok(msg) = rx.try_recv() {
                        pending = Some(msg);
                    }
                    let Some(msg) = pending.clone() else { continue };
                    // Сценарії перевіряють картку в журналі: справжній Discord на цьому ПК чіпати не можна.
                    #[cfg(debug_assertions)]
                    if std::env::var_os("NOTA_DISCORD").is_some() {
                        match &msg {
                            Msg::Clear => log::info!("Discord: картки нема"),
                            Msg::Show(p) => {
                                let labels: Vec<_> = links(p, buttons.as_deref()).into_iter().map(|(label, _)| label).collect();
                                log::info!("Discord: {} – {} | {} | {} | {} | {}", p.title, p.artist, p.line, about(p), labels.join(", "), p.listen);
                            }
                        }
                        pending = None;
                        continue;
                    }
                    // Прибрати картку треба одразу, навіть коли ліміт оновлень вичерпано: Discord стирає її, щойно
                    // закрито з'єднання. Без з'єднання нічого й не показано.
                    if matches!(msg, Msg::Clear) && (client.is_none() || next_send(&sent, Pace::Burst).is_some_and(|at| Instant::now() < at)) {
                        if let Some(mut open) = client.take() {
                            let _ = open.close();
                            last_attempt = None;
                        }
                        (pending, last_shown) = (None, None);
                        continue;
                    }
                    // Міг надійти новіший pending, поки чекали – класифікуємо саме той стан, що шлемо.
                    if next_send(&sent, self::pace(last_shown.as_ref(), &msg)).is_some_and(|at| Instant::now() < at) {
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
                    let result = match &msg {
                        Msg::Clear => active.clear_activity(),
                        Msg::Show(p) => active.set_activity(build(p, buttons.as_deref())),
                    }
                    .and_then(|()| active.recv());
                    match result {
                        Ok((_, reply)) => {
                            pending = None;
                            sent.push_back(Instant::now());
                            if sent.len() > WINDOW_SENDS {
                                sent.pop_front();
                            }
                            if reply.get("evt").and_then(|e| e.as_str()) == Some("ERROR") {
                                log::warn!("Discord відхилив статус: {}", reply.get("data").unwrap_or(&reply));
                            } else if let Msg::Show(p) = &msg {
                                last_shown = Some(p.clone());
                                let labels = reply.pointer("/data/buttons").map(|b| b.to_string()).unwrap_or_else(|| "[]".into());
                                if shown_buttons.as_deref() != Some(labels.as_str()) {
                                    log::info!("Discord прийняв статус, кнопки: {labels}");
                                    shown_buttons = Some(labels);
                                }
                            } else {
                                last_shown = None;
                            }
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
        }
    }

    pub fn update(&self, next: Option<Presence>) {
        let tx = &self.tx;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let same = match (&*last, &next) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.title == b.title
                    && a.artist == b.artist
                    && a.line == b.line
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
        let _ = tx.send(match &next {
            Some(p) => Msg::Show(p.clone()),
            None => Msg::Clear,
        });
        *last = next;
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
/// Discord пропускає не більше 5 оновлень статусу за 20 с. Темп залежить від типу оновлення:
/// зміна треку чи поява кнопок («Listen along» новоствореної кімнати) йде кластером – до 3 за 8 с
/// з інтервалом від 1 с, щоб кнопка з'явилася одразу. Проста зміна рядка тексту того самого треку
/// йде eager – мінімальний зазор `QUICK_GAP`, щоб презенс вирівнювався на реальний старт рядка.
const QUICK_GAP: Duration = Duration::from_secs(1);
const CALM_GAP: Duration = Duration::from_secs(8);
const BURST: usize = 3;
const BURST_WINDOW: Duration = Duration::from_secs(8);
const WINDOW: Duration = Duration::from_secs(20);
const WINDOW_SENDS: usize = 5;

/// Наскільки поспішає оновлення.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    /// Інший трек або кнопки.
    Burst,
    /// Лише рядок тексту.
    Line,
    /// Лише хто слухає разом: почекає, щоб не забрати місце в зміни треку.
    Company,
}

fn pace(shown: Option<&Presence>, next: &Msg) -> Pace {
    match (shown, next) {
        (Some(prev), Msg::Show(next)) if line_only(prev, next) => if prev.line == next.line { Pace::Company } else { Pace::Line },
        _ => Pace::Burst,
    }
}

/// Чи однакові всі поля, крім рядка тексту й компанії (і `started_at`).
fn line_only(prev: &Presence, next: &Presence) -> bool {
    prev.video_id == next.video_id
        && prev.listen == next.listen
        && prev.lang == next.lang
        && prev.title == next.title
        && prev.artist == next.artist
        && prev.cover == next.cover
        && prev.duration == next.duration
}

/// Коли можна слати наступне оновлення; `sent` – час останніх відправлень (не більше `WINDOW_SENDS`).
/// Базовий зазор – завжди `QUICK_GAP`: зміна рядка тексту йде eager, вирівнюючись на реальний старт
/// рядка. `Pace::Burst` (зміна треку / поява кнопок) додає кластер – до `BURST` за `BURST_WINDOW`, а `Pace::Company`
/// чекає `CALM_GAP` і завжди лишає одне оновлення вільним.
/// Жорсткий ліміт Discord – `WINDOW_SENDS` за `WINDOW` – діє завжди, в обох режимах.
fn next_send(sent: &VecDeque<Instant>, pace: Pace) -> Option<Instant> {
    let nth_last = |n: usize| (sent.len() >= n).then(|| sent[sent.len() - n]);
    let mut at = *sent.back()? + QUICK_GAP;
    if pace == Pace::Company {
        at += CALM_GAP - QUICK_GAP;
        if let Some(t) = nth_last(WINDOW_SENDS - 1) {
            at = at.max(t + WINDOW);
        }
    }
    if pace == Pace::Burst {
        if let Some(t) = nth_last(BURST) {
            at = at.max(t + BURST_WINDOW);
        }
    }
    // Жорсткий ліміт Discord – 5 за 20 с, діє в обох режимах.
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

/// Підпис під обкладинкою: компанія спереду, щоб довга назва альбому її не обрізала.
fn about(p: &Presence) -> String {
    [p.company.as_str(), &p.album].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn build(p: &Presence, buttons: Option<&[DiscordButton]>) -> Activity<'static> {
    let mut assets = Assets::new();
    if let Some(url) = image_url(p) {
        assets = assets.large_image(url);
        let about = about(p);
        if !about.is_empty() {
            assets = assets.large_text(fit(&about));
        }
    }
    let mut stamps = Timestamps::new().start(p.started_at);
    if p.duration > 0 {
        stamps = stamps.end(p.started_at + p.duration);
    }
    let (details, state) = if p.line.is_empty() {
        (p.title.clone(), p.artist.clone())
    } else {
        (format!("{} – {}", p.title, p.artist), format!("♪ {}", p.line))
    };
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

/// «Слухати разом» – першою, далі кнопки з конфігу (`None` – на YouTube Music); Discord показує максимум дві.
/// Party secrets (кнопка «Join» самого Discord) несумісні з buttons, тому їх не шлемо.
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
    fn company_waits_and_leaves_room_for_the_next_track() {
        let t = Instant::now();
        let at = |s: u64| Some(t + Duration::from_secs(s));
        let alone = presence("https://a/listen#x");
        let two = Msg::Show(Presence { company: "Слухають разом: 2".into(), ..alone.clone() });
        assert!(pace(Some(&alone), &two) == Pace::Company);
        assert!(pace(Some(&alone), &Msg::Show(Presence { line: "ля".into(), company: "x".into(), ..alone.clone() })) == Pace::Line);
        assert!(pace(Some(&alone), &Msg::Show(Presence { video_id: "x".into(), company: "x".into(), ..alone.clone() })) == Pace::Burst);
        assert_eq!(next_send(&sends(t, &[0]), Pace::Company), at(8));
        assert_eq!(next_send(&sends(t, &[0, 5, 8, 9]), Pace::Company), at(20));
        assert_eq!(next_send(&sends(t, &[0, 5, 8, 9]), Pace::Burst), at(13));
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
            line: String::new(),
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
        assert_eq!(next_send(&VecDeque::new(), Pace::Burst), None);
        assert_eq!(next_send(&sends(t, &[0]), Pace::Burst), at(1));
        assert_eq!(next_send(&sends(t, &[0, 1]), Pace::Burst), at(2));
        assert_eq!(next_send(&sends(t, &[0, 1, 2]), Pace::Burst), at(8));
        assert_eq!(next_send(&sends(t, &[0, 30, 31]), Pace::Burst), at(32));
        assert_eq!(next_send(&sends(t, &[0, 1, 2, 8, 9]), Pace::Burst), at(20));
        assert_eq!(next_send(&sends(t, &[0, 4, 8, 12, 16]), Pace::Burst), at(20));
    }

    #[test]
    fn line_only_is_eager_without_burst() {
        let t = Instant::now();
        let at = |s: u64| Some(t + Duration::from_secs(s));
        // Зміна рядка – eager: наступна дозволена через QUICK_GAP=1 с, без кластера й сітки STEP.
        assert_eq!(next_send(&sends(t, &[0]), Pace::Line), at(1));
        assert_eq!(next_send(&sends(t, &[0, 1, 2]), Pace::Line), at(3));
        // Жорсткий ліміт 5 за 20 с лишається і без кластера: 6-та блокується до звільнення вікна.
        assert_eq!(next_send(&sends(t, &[0, 1, 2, 8, 9]), Pace::Line), at(20));
        assert_eq!(next_send(&sends(t, &[0, 4, 8, 12, 16]), Pace::Line), at(20));
    }
}
