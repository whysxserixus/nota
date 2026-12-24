//! "Listen along": the host publishes what is playing to a room on the relay (a Cloudflare Worker, folder
//! `relay/`), and guests with Nota repeat it with their own player: the same track in the same service, or in
//! another one a certain match by title, artist and duration (`room_track`, `import::same_song`). Sound is
//! never transmitted. The protocol is in `relay/README.md`.

use crate::choices::Choices;
use crate::*;
use futures_util::{SinkExt, StreamExt};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http::header::AUTHORIZATION, Message};

/// Built-in relay; `listen_relay` in config.json is only an override.
pub(crate) const DEFAULT_RELAY: &str = "https://nota-listen.notaplayer.workers.dev";
/// Landing page served by the relay itself (`GET /listen`): opens Nota or leads to the download. The code is
/// in the fragment, it does not go to the server.
pub(crate) const LANDING: &str = "https://nota-listen.notaplayer.workers.dev/listen#";
/// The host sends the state on every change, and this is insurance against drift. It should not be
/// more frequent: every message wakes the Durable Object, and the free duration limit would then
/// suffice for just one room.
const HEARTBEAT: Duration = Duration::from_secs(30);
const KEEPALIVE: Duration = Duration::from_secs(25);
const TICK: Duration = Duration::from_secs(1);
const SEEK_AFTER_MS: i64 = 2000;
const REPUBLISH_AFTER_MS: i64 = 1500;
/// Nothing from the host for longer than two heartbeats – consider it gone.
const HOST_SILENT: Duration = Duration::from_secs(75);
const HOST_GONE: Duration = Duration::from_secs(180);
const COOLDOWN: Duration = Duration::from_secs(3);
/// An automatic room closes after this many minutes without music, so as not to hold the
/// relay.
const AUTO_IDLE: Duration = Duration::from_secs(10 * 60);
/// The relay did not create an automatic room: pauses before the next attempts, after that
/// the last of them.
const AUTO_RETRY: [Duration; 5] = [Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60), Duration::from_secs(120), Duration::from_secs(300)];
/// A manual "End" suspends the automatic room until a new session: silence no shorter than this, then
/// playing again.
const AUTO_SESSION_GAP: Duration = Duration::from_secs(2 * 60);
const BACKOFF_MAX: u64 = 30;
const MATCHES_LIMIT: usize = 500;
const RETRY: Duration = Duration::from_secs(20);
/// How long we remember that a song is not here or that an id does not play.
const NOTHING_FOR: Duration = Duration::from_secs(600);
/// How many matches are tried when the previous ones did not play.
const TRIES: usize = 3;
/// Versions in different services differ in length: when the host seeks back, we return only if there is
/// still something to play before our end.
const REWOUND_MS: i64 = 5000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RoomState {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub position_ms: i64,
    pub playing: bool,
    /// Relay time (ms since the epoch) when the position was `position_ms`.
    pub sent_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    /// `off`, `host` or `guest`.
    mode: &'static str,
    url: String,
    listeners: u32,
    connected: bool,
    host_name: String,
    /// Name the host entered on purpose (`room_track::Room.name`).
    host_given: String,
    host_online: bool,
    /// Guest: title of the host's track that could not be started.
    unavailable: String,
    /// The host is listening to something this version of Nota does not know yet.
    outdated: bool,
    /// Guest in another service: the host's track that is being searched for, was not found or has
    /// already ended here.
    searching: String,
    unmatched: String,
    ended: String,
    /// Guest: the host's track in place of which only a similar version is playing.
    similar: String,
    /// Guest: a match is playing, not the same id – it can be rejected.
    replaced: bool,
    /// Why even the search failed.
    trouble: String,
    /// The automatic room is suspended by a manual "End".
    auto_paused: bool,
    /// Why there is no "Listen along" in the Discord status; empty – the button is there.
    /// The value is a `Button`.
    no_button: &'static str,
}

impl Status {
    /// A new track from the host: everything said about the previous one is outdated.
    fn fresh_track(&mut self) {
        for note in [&mut self.unavailable, &mut self.searching, &mut self.unmatched, &mut self.ended, &mut self.similar, &mut self.trouble] {
            note.clear();
        }
        self.replaced = false;
    }
}

impl Default for Status {
    fn default() -> Self {
        Self { mode: "off", url: String::new(), listeners: 0, connected: false, host_name: String::new(), host_given: String::new(), host_online: false, unavailable: String::new(), outdated: false, searching: String::new(), unmatched: String::new(), ended: String::new(), similar: String::new(), replaced: false, trouble: String::new(), auto_paused: false, no_button: "" }
    }
}

/// Offset of the relay clock from ours. The most precise one comes from the shortest
/// ping/pong round trip.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Clock {
    offset: i64,
    rtt: Option<i64>,
}

impl Clock {
    pub(crate) fn sample(&mut self, sent: i64, server: i64, received: i64) {
        let rtt = received - sent;
        if rtt < 0 || self.rtt.is_some_and(|best| rtt > best) {
            return;
        }
        self.rtt = Some(rtt);
        self.offset = server - (sent + received) / 2;
    }

    pub(crate) fn ready(&self) -> bool {
        self.rtt.is_some()
    }

    pub(crate) fn server_now(&self, local: i64) -> i64 {
        local + self.offset
    }
}

/// Where the host is now: the position at `sent_at` plus the time passed, if playing.
pub(crate) fn host_position_ms(state: &RoomState, server_now: i64) -> i64 {
    let elapsed = if state.playing { (server_now - state.sent_at).max(0) } else { 0 };
    state.position_ms.saturating_add(elapsed).max(0)
}

pub(crate) fn needs_seek(local_ms: i64, target_ms: i64) -> bool {
    (local_ms - target_ms).abs() > SEEK_AFTER_MS
}

/// Whether it is worth publishing again: another track, pause/playback or a seek.
pub(crate) fn changed(last: &RoomState, elapsed_ms: i64, next: &RoomState) -> bool {
    if last.video_id != next.video_id || last.playing != next.playing {
        return true;
    }
    let expected = last.position_ms + if last.playing { elapsed_ms } else { 0 };
    (next.position_ms - expected).abs() > REPUBLISH_AFTER_MS
}

pub(crate) fn valid_code(code: &str) -> bool {
    (22..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Room code from `nota://listen/<code>`, a landing page link (`…/listen/#<code>`) or the bare code.
pub(crate) fn parse_link(text: &str) -> Option<String> {
    let text = text.trim();
    let code = if let Some(rest) = text.strip_prefix("nota://listen/") {
        rest.split(['?', '#']).next().unwrap_or_default()
    } else if text.starts_with("https://") {
        let (page, fragment) = text.split_once('#')?;
        if !page.trim_end_matches('/').ends_with("/listen") {
            return None;
        }
        fragment
    } else {
        text
    };
    let code = code.trim_end_matches('/');
    valid_code(code).then(|| code.to_string())
}

pub(crate) fn relay_url(configured: &str) -> String {
    let configured = configured.trim().trim_end_matches('/');
    if configured.starts_with("https://") || configured.starts_with("http://") {
        configured.to_string()
    } else {
        if !configured.is_empty() {
            log::warn!("listen_relay у config.json має починатись з https://, беру вбудований");
        }
        DEFAULT_RELAY.to_string()
    }
}

fn ws_url(relay: &str, code: &str) -> String {
    let base = match relay.strip_prefix("https://") {
        Some(rest) => format!("wss://{rest}"),
        None => format!("ws://{}", relay.trim_start_matches("http://")),
    };
    format!("{base}/rooms/{code}/ws")
}

/// The name guests see in "Listening along with …": `listen_name` from the config or the Windows user
/// name.
fn host_name(configured: &str) -> String {
    let name = match configured.trim() {
        "" => std::env::var("USERNAME").unwrap_or_default(),
        name => name.to_string(),
    };
    let name: String = name.trim().chars().take(32).collect();
    if name.is_empty() {
        "Nota".into()
    } else {
        name
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

enum Out {
    State(RoomState),
    End,
}

#[derive(Default)]
struct Host {
    tx: Option<mpsc::UnboundedSender<Out>>,
    sent: Option<(RoomState, Instant)>,
    clock: Clock,
}

#[derive(Default)]
struct Guest {
    room: String,
    state: Option<RoomState>,
    clock: Clock,
    /// Our service and the host's videoId for which everything is decided: started or
    /// absent.
    loaded: Option<(Source, String)>,
    /// The track ended or is unavailable – wait for the next one from the host.
    done: bool,
    /// Our version has finished: its duration in ms. The host may still seek back.
    ended: Option<i64>,
    /// The search or the player failed (network, quota): do not retry before this time.
    retry_at: Option<Instant>,
    /// Our last command to the engine: give it time to take effect.
    acted: Option<Instant>,
    heard: Option<Instant>,
    lost_since: Option<Instant>,
}

/// Automatic host (`listen_auto_host`).
#[derive(Default)]
struct Auto {
    /// The user ended the room – do not open one until a new listening session (`pause_holds`), a restart or
    /// a toggle of the setting.
    suppressed: bool,
    /// Since when the music has not been playing, while suspended.
    quiet_since: Option<Instant>,
    retry_at: Option<Instant>,
    /// How many times in a row the relay failed to create an automatic room.
    refused: usize,
    /// The current room was opened automatically – it is the one to close after silence.
    room: bool,
    idle_since: Option<Instant>,
}

struct Matched {
    /// Best first; empty – nothing suited.
    found: Vec<import::Found>,
    /// Searched in advance, still without the album: an empty answer is not final then.
    early: bool,
    /// The previous ones were rejected or did not play, so the search already excluded
    /// them.
    again: bool,
    at: Instant,
}

impl Matched {
    fn settled(&self, early: bool) -> bool {
        !self.found.is_empty() || (early || !self.early) && self.at.elapsed() < NOTHING_FOR
    }
}

#[derive(Default)]
pub(crate) struct Listen {
    status: Mutex<Status>,
    session: AtomicU64,
    host: Mutex<Host>,
    guest: Mutex<Guest>,
    auto: Mutex<Auto>,
    starting: AtomicBool,
    /// What we last said about the Discord button: `None` – nothing yet.
    button: Mutex<Option<&'static str>>,
    /// Matches for the host's tracks in our service (`room_track::match_key`).
    matches: Mutex<HashMap<String, Matched>>,
    /// Ids that did not play here, and when: in another country or later things may differ, so
    /// not for long.
    blocked: Mutex<HashMap<String, Instant>>,
    /// What exactly is being searched for.
    pending: Mutex<std::collections::HashSet<String>>,
}

fn alive(app: &AppHandle, session: u64) -> bool {
    app.state::<Listen>().session.load(Ordering::Relaxed) == session
}

/// Status for the UI: `auto_paused` is taken from `Auto`, because it survives a mode
/// change.
fn current(listen: &Listen) -> Status {
    let mut status = listen.status.locked().clone();
    status.auto_paused = listen.auto.locked().suppressed;
    status.no_button = listen.button.locked().unwrap_or("silence");
    status
}

fn emit(app: &AppHandle) {
    let _ = app.emit("listen", &current(&app.state::<Listen>()));
}

/// Changes the status only if the session is still the same.
fn set(app: &AppHandle, session: u64, change: impl FnOnce(&mut Status)) {
    if !alive(app, session) {
        return;
    }
    change(&mut app.state::<Listen>().status.locked());
    emit(app);
}

fn notice(app: &AppHandle, text: &str) {
    page::notice(app, "listen-notice", text);
}

pub(crate) fn is_guest(app: &AppHandle) -> bool {
    app.state::<Listen>().status.locked().mode == "guest"
}

/// Room link for the Discord button: the host has its own, a guest has the same one when the host itself
/// shows it to everyone.
pub(crate) fn share_url(app: &AppHandle) -> Option<String> {
    let listen = app.state::<Listen>();
    let status = listen.status.locked();
    (status.mode == "host" || status.connected && status.host_online).then(|| status.url.clone()).filter(|url| !url.is_empty())
}

/// Whether the host shows the room to everyone: `card` – its Discord card is on.
fn public(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let spotify = service::is_spotify(&shared);
    let cfg = shared.config.locked();
    !cfg.private_mode && if spotify { cfg.discord_spotify } else { cfg.discord_enabled }
}

/// What guests should know about the room.
fn room(app: &AppHandle) -> room_track::Room {
    let name = host_given_name(&app.state::<Shared>().config.locked().listen_name);
    let listeners = app.state::<Listen>().status.locked().listeners;
    room_track::Room { public: public(app), count: listeners + 1, name }
}

/// A name entered on purpose; the Windows user name does not get here: it may be a real one, and everyone
/// sees Discord.
fn host_given_name(configured: &str) -> String {
    configured.trim().chars().take(32).collect()
}

/// Line for the Discord card while there is company in the room; empty – listening alone.
pub(crate) fn company(app: &AppHandle) -> String {
    let listen = app.state::<Listen>();
    let status = listen.status.locked();
    let count = |n: u32| trf("Слухають разом: {n}", &[("n", &n)]);
    match status.mode {
        "host" if status.listeners > 0 => count(status.listeners + 1),
        "guest" if status.connected && status.host_online => match (status.host_given.as_str(), status.listeners) {
            ("", 0 | 1) => tr("Слухає разом з другом").into(),
            ("", n) => count(n),
            (name, _) => trf("Слухає разом з {name}", &[("name", &name)]),
        },
        _ => String::new(),
    }
}

/// Why there is no "Listen along" button now; empty – it is there.
fn no_button(app: &AppHandle, np: &NowPlaying) -> &'static str {
    let listen = app.state::<Listen>();
    let shared = app.state::<Shared>();
    let (private, auto_host) = {
        let cfg = shared.config.locked();
        (cfg.private_mode, cfg.listen_auto_host)
    };
    if private {
        return "private";
    }
    if !public(app) {
        return "card";
    }
    if np.paused || !matches!(np.status.as_str(), "playing" | "buffering") {
        return "silence";
    }
    if np.track.as_ref().is_some_and(Track::is_local) {
        return "local";
    }
    if share_url(app).is_some() {
        return "";
    }
    if is_guest(app) {
        return "guest";
    }
    let auto = listen.auto.locked();
    match () {
        _ if listen.starting.load(Ordering::Relaxed) => "starting",
        _ if !auto_host => "manual",
        _ if auto.suppressed => "paused",
        _ if auto.retry_at.is_some_and(|at| Instant::now() < at) => "relay",
        _ => "starting",
    }
}

/// Watches the button in the Discord status: the dialog shows the change, the log shows the
/// reason.
pub(crate) fn watch_button(app: &AppHandle, np: &NowPlaying) {
    let listen = app.state::<Listen>();
    // There is a moment without music between tracks, but the card stays (`discord::HOLD`),
    // and so does its button.
    if np.status == "loading" && listen.button.locked().is_some() {
        return;
    }
    let now = no_button(app, np);
    let before = listen.button.locked().replace(now);
    if before == Some(now) {
        return;
    }
    if now.is_empty() {
        log::info!("Discord: кнопка «Listen along» є ({})", if is_guest(app) { "кімната хоста" } else { "своя кімната" });
    } else if before.is_none_or(str::is_empty) || now != "silence" {
        log::info!("Discord: кнопки «Listen along» нема: {now}");
    }
    emit(app);
}

/// Ends any mode: the host closes the room, a guest leaves.
fn stop(app: &AppHandle, pause_guest: bool) {
    let listen = app.state::<Listen>();
    listen.session.fetch_add(1, Ordering::Relaxed);
    let mode = std::mem::take(&mut *listen.status.locked()).mode;
    match mode {
        "host" => {
            let host = std::mem::take(&mut *listen.host.locked());
            if let Some(tx) = host.tx {
                let _ = tx.send(Out::End);
            }
            let mut auto = listen.auto.locked();
            auto.room = false;
            auto.idle_since = None;
            log::info!("«Слухати разом»: кімнату закрито");
        }
        "guest" => {
            *listen.guest.locked() = Guest::default();
            if pause_guest {
                source_cmd(app, "pause", 0.0);
            }
            log::info!("«Слухати разом»: вийшов з кімнати");
        }
        _ => return,
    }
    emit(app);
    emit_player(app);
}

/// Another service was enabled. The host goes on: guests will see its new queue. A guest stays in the room
/// and searches for the host's track here.
pub(crate) fn switched(app: &AppHandle) {
    if !is_guest(app) {
        return;
    }
    if silent_guest(app) {
        return;
    }
    {
        let listen = app.state::<Listen>();
        let mut guest = listen.guest.locked();
        guest.loaded = None;
        guest.done = false;
        guest.acted = None;
    }
    sync(app);
}

/// A guest in Spotify mode with no sound to come: leave and offer the same room through YouTube Music.
pub(crate) fn silent_guest(app: &AppHandle) -> bool {
    let reason = if service::is_spotify(&app.state::<Shared>()) { spotify::mute(app) } else { None };
    let (Some(reason), true) = (reason, is_guest(app)) else { return false };
    let room = app.state::<Listen>().guest.locked().room.clone();
    stop(app, false);
    offer(app, &room, reason);
    true
}

fn offer(app: &AppHandle, room: &str, reason: &str) {
    log::info!("«Слухати разом»: у Spotify звуку не буде ({reason}) – пропоную YouTube Music");
    page::notice(app, "listen-offer", serde_json::json!({ "code": room, "reason": reason }));
}

/// The guest started something of their own – leave the mode instead of interrupting it
/// with the host's music.
pub(crate) fn leave_guest(app: &AppHandle) {
    if is_guest(app) {
        stop(app, false);
        notice(app, tr("Ти вийшов із «Слухати разом»"));
    }
}

#[derive(Deserialize)]
struct Created {
    room: String,
    secret: String,
}

#[tauri::command]
pub(crate) fn listen_get(listen: State<'_, Listen>) -> Status {
    current(&listen)
}

#[tauri::command]
pub(crate) async fn listen_start(app: AppHandle) -> Result<Status, String> {
    start_host(&app, false).await
}

async fn start_host(app: &AppHandle, auto: bool) -> Result<Status, String> {
    if service::is_spotify(&app.state::<Shared>()) {
        match spotify::mute(app) {
            Some("premium") => return Err(tr("Без Spotify Premium слухати в Nota не можна").into()),
            Some(_) => return Err(tr("Увійди в Spotify ще раз").into()),
            None => {}
        }
    }
    let listen = app.state::<Listen>();
    {
        let status = listen.status.locked();
        if status.mode == "host" {
            return Ok(status.clone());
        }
    }
    if listen.starting.swap(true, Ordering::Relaxed) {
        return Err(tr("Кімнату вже створюю…").into());
    }
    let result = create_room(app, auto).await;
    listen.starting.store(false, Ordering::Relaxed);
    result
}

async fn create_room(app: &AppHandle, auto: bool) -> Result<Status, String> {
    let shared = app.state::<Shared>();
    let (relay, name) = {
        let cfg = shared.config.locked();
        (relay_url(&cfg.listen_relay), host_name(&cfg.listen_name))
    };
    let http = shared.http.clone();
    let request = async {
        http.post(format!("{relay}/rooms")).json(&serde_json::json!({ "name": name })).send().await?.error_for_status()?.json::<Created>().await
    };
    let created = request.await.map_err(|err| {
        log::warn!("«Слухати разом»: relay не створив кімнату: {err}");
        trf("Не вдалося створити кімнату: {error}", &[("error", &err)])
    })?;
    if !valid_code(&created.room) || created.secret.len() < 32 {
        return Err(tr("Сервер «Слухати разом» відповів щось незрозуміле").into());
    }
    let listen = app.state::<Listen>();
    // While the room was being created, the user may have joined someone else's: being a guest
    // matters more than the automatic host.
    if auto && listen.status.locked().mode != "off" {
        return Err(String::new());
    }
    stop(app, false);
    let session = listen.session.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = mpsc::unbounded_channel();
    *listen.host.locked() = Host { tx: Some(tx), ..Default::default() };
    {
        let mut state = listen.auto.locked();
        state.room = auto;
        state.idle_since = None;
        state.suppressed = false;
        state.quiet_since = None;
        state.retry_at = None;
        state.refused = 0;
    }
    let status = Status { mode: "host", url: format!("{LANDING}{}", created.room), ..Default::default() };
    *listen.status.locked() = status.clone();
    log::info!("«Слухати разом»: кімнату створено{}", if auto { " автоматично" } else { "" });
    emit(app);
    emit_player(app);
    tauri::async_runtime::spawn(host_task(app.clone(), session, ws_url(&relay, &created.room), created.secret, rx));
    Ok(status)
}

#[tauri::command]
pub(crate) fn listen_stop(app: AppHandle) {
    let listen = app.state::<Listen>();
    let host = listen.status.locked().mode == "host";
    if host && app.state::<Shared>().config.locked().listen_auto_host {
        let mut auto = listen.auto.locked();
        auto.suppressed = true;
        auto.quiet_since = None;
        log::info!("«Слухати разом»: кімнату завершено вручну – сам не відкриваю, поки не почнеться новий сеанс слухання");
    }
    stop(&app, true);
}

/// "Open now": lifts the suspension of the automatic room and creates one at once.
#[tauri::command]
pub(crate) async fn listen_auto_resume(app: AppHandle) -> Result<Status, String> {
    {
        let listen = app.state::<Listen>();
        let mut auto = listen.auto.locked();
        auto.suppressed = false;
        auto.quiet_since = None;
        auto.retry_at = None;
    }
    emit(&app);
    start_host(&app, true).await
}

#[tauri::command]
pub(crate) fn listen_name_get(app: AppHandle) -> String {
    app.state::<Shared>().config.locked().listen_name.clone()
}

/// Name for friends; empty – friends see the Windows user name, and Discord sees nothing.
#[tauri::command]
pub(crate) fn listen_name_set(app: AppHandle, name: String) -> String {
    let name = host_given_name(&name.replace(char::is_control, " "));
    {
        let shared = app.state::<Shared>();
        let mut cfg = shared.config.locked();
        cfg.listen_name = name.clone();
        config::save(&app, &cfg);
    }
    emit_player(&app);
    name
}

#[tauri::command]
pub(crate) fn listen_auto_get(app: AppHandle) -> bool {
    app.state::<Shared>().config.locked().listen_auto_host
}

/// Toggling the setting lifts "ended manually". Turning it off keeps an open room, but as an ordinary one.
#[tauri::command]
pub(crate) fn listen_auto_set(app: AppHandle, on: bool) {
    let shared = app.state::<Shared>();
    {
        let mut cfg = shared.config.locked();
        cfg.listen_auto_host = on;
        config::save(&app, &cfg);
    }
    {
        let listen = app.state::<Listen>();
        let mut auto = listen.auto.locked();
        auto.suppressed = false;
        auto.quiet_since = None;
        auto.retry_at = None;
        if !on {
            auto.room = false;
            auto.idle_since = None;
        }
    }
    emit(&app);
    if on {
        maybe_auto_start(&app, &now_playing(&shared));
    }
}

/// Whether the automatic room stays suspended: silence (not playing) is remembered in
/// `quiet_since`; playing again after silence ≥ `AUTO_SESSION_GAP` is a new session, and
/// the suspension is lifted.
fn pause_holds(quiet_since: &mut Option<Instant>, playing: bool, now: Instant) -> bool {
    if !playing {
        quiet_since.get_or_insert(now);
        return true;
    }
    !quiet_since.take().is_some_and(|since| now.saturating_duration_since(since) >= AUTO_SESSION_GAP)
}

/// Automatic host: music started, there is no room, we are not a guest and not in private mode
/// – open one.
fn maybe_auto_start(app: &AppHandle, np: &NowPlaying) {
    let listen = app.state::<Listen>();
    {
        let mut auto = listen.auto.locked();
        if auto.suppressed {
            let playing = matches!(np.status.as_str(), "playing" | "buffering");
            if pause_holds(&mut auto.quiet_since, playing, Instant::now()) {
                return;
            }
            auto.suppressed = false;
            drop(auto);
            log::info!("«Слухати разом»: новий сеанс слухання – автокімнату знову ввімкнено");
            emit(app);
        }
    }
    if np.status != "playing" || np.track.as_ref().is_some_and(Track::is_local) {
        return;
    }
    let shared = app.state::<Shared>();
    {
        let cfg = shared.config.locked();
        // The automatic room is needed by the Discord button, and in Spotify mode Nota's
        // card there is off by default.
        if !cfg.listen_auto_host || cfg.private_mode || (np.service == Source::Spotify && !cfg.discord_spotify) {
            return;
        }
    }
    if listen.status.locked().mode != "off" || listen.starting.load(Ordering::Relaxed) {
        return;
    }
    if listen.auto.locked().retry_at.is_some_and(|t| Instant::now() < t) {
        return;
    }
    if np.service == Source::Spotify && spotify::mute(app).is_some() {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        // An empty error – the room is no longer needed (just joined someone else's), it is
        // not a refusal of the relay.
        if start_host(&handle, true).await.is_err_and(|error| !error.is_empty()) {
            let listen = handle.state::<Listen>();
            let mut auto = listen.auto.locked();
            let pause = AUTO_RETRY[auto.refused.min(AUTO_RETRY.len() - 1)];
            auto.refused += 1;
            auto.retry_at = Some(Instant::now() + pause);
            log::warn!("«Слухати разом»: автокімнати нема, ще одна спроба за {} с", pause.as_secs());
        }
    });
}

/// Automatic room: 10 min without music or private mode is on – time to close.
fn auto_expired(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let private = shared.config.locked().private_mode;
    let playing = !plays_local(&shared) && matches!(now_playing(&shared).status.as_str(), "playing" | "buffering");
    let listen = app.state::<Listen>();
    let mut auto = listen.auto.locked();
    if !auto.room {
        return false;
    }
    if private {
        log::info!("«Слухати разом»: приватний режим – закриваю автокімнату");
        return true;
    }
    if playing {
        auto.idle_since = None;
        return false;
    }
    let expired = auto.idle_since.get_or_insert_with(Instant::now).elapsed() >= AUTO_IDLE;
    if expired {
        log::info!("«Слухати разом»: 10 хв без музики – закриваю автокімнату");
    }
    expired
}

#[tauri::command]
pub(crate) fn listen_join(app: AppHandle, link: String) -> Result<(), String> {
    let code = parse_link(&link).ok_or_else(|| tr("Погане посилання на «Слухати разом»").to_string())?;
    enter(&app, code);
    Ok(())
}

/// Joins if there will be something to hear; otherwise explains and offers YouTube Music.
fn enter(app: &AppHandle, code: String) {
    let mute = if service::is_spotify(&app.state::<Shared>()) { spotify::mute(app) } else { None };
    match mute {
        Some(reason) => offer(app, &code, reason),
        None => join(app, code),
    }
}

/// `nota://listen/<code>` from a deep link (on start or from a second copy of Nota).
pub(crate) fn open_link(app: &AppHandle, url: &str) {
    if !url.starts_with("nota:") {
        return;
    }
    match parse_link(url) {
        Some(code) => {
            show_main_window(app);
            enter(app, code);
        }
        None => {
            log::warn!("«Слухати разом»: незрозуміле посилання nota://");
            notice(app, tr("Погане посилання на «Слухати разом»"));
        }
    }
}

fn join(app: &AppHandle, code: String) {
    let listen = app.state::<Listen>();
    if is_guest(app) && listen.guest.locked().room == code {
        return;
    }
    stop(app, false);
    // Joined again – try even what was not found last time.
    listen.matches.locked().retain(|_, known| !known.found.is_empty());
    let session = listen.session.fetch_add(1, Ordering::Relaxed) + 1;
    *listen.guest.locked() = Guest { room: code.clone(), ..Default::default() };
    *listen.status.locked() = Status { mode: "guest", ..Default::default() };
    app.state::<Shared>().resume.locked().take();
    log::info!("«Слухати разом»: приєднуюсь до кімнати");
    emit(app);
    let relay = relay_url(&app.state::<Shared>().config.locked().listen_relay);
    tauri::async_runtime::spawn(guest_task(app.clone(), session, ws_url(&relay, &code)));
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

enum Refused {
    Status(u16),
    Other(String),
}

async fn connect(url: &str, secret: Option<&str>) -> Result<Socket, Refused> {
    let mut request = url.into_client_request().map_err(|err| Refused::Other(err.to_string()))?;
    if let Some(secret) = secret {
        let value = format!("Bearer {secret}").parse().map_err(|_| Refused::Other("secret".into()))?;
        request.headers_mut().insert(AUTHORIZATION, value);
    }
    match tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(request)).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => Err(Refused::Status(response.status().as_u16())),
        Ok(Err(err)) => Err(Refused::Other(err.to_string())),
        Err(_) => Err(Refused::Other("timeout".into())),
    }
}

fn ping() -> Message {
    Message::text(serde_json::json!({ "t": "ping", "c": now_ms() }).to_string())
}

fn state_message(state: &RoomState) -> Message {
    Message::text(serde_json::json!({ "t": "state", "state": state }).to_string())
}

fn snapshot(np: &NowPlaying, next: Option<&Track>, seen: Option<Instant>, host: &Host, room: &room_track::Room) -> Option<RoomState> {
    // Guests do not have a local file, and after switching the service the queue may be empty: for them the
    // host is paused at the last shared track.
    let Some(track) = np.track.as_ref().filter(|track| !track.is_local()) else {
        return host.sent.as_ref().map(|(last, _)| RoomState { playing: false, ..last.clone() });
    };
    if !matches!(np.status.as_str(), "playing" | "buffering" | "paused") {
        return None;
    }
    let mut position = np.position;
    if np.status == "playing" {
        position += seen.map(|t| t.elapsed().as_secs_f64().min(5.0)).unwrap_or(0.0);
    }
    // Spotify sometimes plays another release than the one in the catalogue, and in YouTube Music the queue
    // may lack durations: what matters is what is heard.
    let sounding = Track { duration: if (np.duration - track.duration).abs() > 3.0 { np.duration } else { track.duration }, ..track.clone() };
    let (video_id, artist, cover) = room_track::pack(&sounding, next, room);
    Some(RoomState {
        video_id,
        title: track.title.clone(),
        artist,
        cover,
        position_ms: (position * 1000.0).round() as i64,
        playing: !np.paused,
        sent_at: host.clock.server_now(now_ms()),
    })
}

/// When the player of the enabled service last reported the position.
fn seen(shared: &Shared, spotify: bool) -> Option<Instant> {
    *if spotify { &shared.spotify_seen } else { &shared.engine_seen }.locked()
}

fn upcoming(shared: &Shared) -> Option<Track> {
    shared.playback.locked().upcoming().cloned()
}

/// Host: called from `emit_player` on every state change and publishes only what guests should
/// know.
pub(crate) fn on_player(app: &AppHandle, np: &NowPlaying) {
    maybe_auto_start(app, np);
    let listen = app.state::<Listen>();
    let mut host = listen.host.locked();
    let Some(tx) = host.tx.clone() else { return };
    let shared = app.state::<Shared>();
    let Some(next) = snapshot(np, upcoming(&shared).as_ref(), seen(&shared, np.service == Source::Spotify), &host, &room(app)) else { return };
    if host.sent.as_ref().is_some_and(|(last, at)| !changed(last, at.elapsed().as_millis() as i64, &next) && last.cover == next.cover) {
        return;
    }
    host.sent = Some((next.clone(), Instant::now()));
    let _ = tx.send(Out::State(next));
}

/// Current state for the heartbeat and after a reconnect.
fn publish_now(app: &AppHandle) -> Option<RoomState> {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);
    let (after, seen) = (upcoming(&shared), seen(&shared, np.service == Source::Spotify));
    let listen = app.state::<Listen>();
    let mut host = listen.host.locked();
    let next = snapshot(&np, after.as_ref(), seen, &host, &room(app))?;
    host.sent = Some((next.clone(), Instant::now()));
    Some(next)
}

/// Waits for `delay`, but leaves at once if the host ended (`false`).
async fn backoff(rx: &mut mpsc::UnboundedReceiver<Out>, delay: u64) -> bool {
    let pause = tokio::time::sleep(Duration::from_secs(delay));
    tokio::pin!(pause);
    loop {
        tokio::select! {
            _ = &mut pause => return true,
            msg = rx.recv() => if !matches!(msg, Some(Out::State(_))) { return false },
        }
    }
}

async fn host_task(app: AppHandle, session: u64, url: String, secret: String, mut rx: mpsc::UnboundedReceiver<Out>) {
    let mut delay = 1;
    loop {
        match connect(&url, Some(&secret)).await {
            Ok(socket) => {
                delay = 1;
                if host_session(&app, session, socket, &mut rx).await {
                    return;
                }
            }
            Err(Refused::Status(code @ (403 | 404))) => {
                log::warn!("«Слухати разом»: relay не впускає хоста ({code})");
                if alive(&app, session) {
                    stop(&app, false);
                    notice(&app, tr("Кімнату закрито – почни «Слухати разом» знову"));
                }
                return;
            }
            Err(Refused::Status(code)) if delay == 1 => log::warn!("«Слухати разом»: relay відповів {code}"),
            Err(Refused::Other(err)) if delay == 1 => log::warn!("«Слухати разом»: немає з'єднання з relay: {err}"),
            Err(_) => {}
        }
        set(&app, session, |s| s.connected = false);
        if !backoff(&mut rx, delay).await {
            return;
        }
        delay = (delay * 2).min(BACKOFF_MAX);
    }
}

/// `true` – the host ended, `false` – the connection dropped, reconnect.
async fn host_session(app: &AppHandle, session: u64, socket: Socket, rx: &mut mpsc::UnboundedReceiver<Out>) -> bool {
    let (mut sink, mut stream) = socket.split();
    app.state::<Listen>().host.locked().clock = Clock::default();
    for _ in 0..3 {
        if sink.send(ping()).await.is_err() {
            return false;
        }
    }
    let start = tokio::time::Instant::now();
    let mut heartbeat = tokio::time::interval_at(start + HEARTBEAT, HEARTBEAT);
    let mut keepalive = tokio::time::interval_at(start + KEEPALIVE, KEEPALIVE);
    let mut answered = true;
    loop {
        let out = tokio::select! {
            msg = rx.recv() => match msg {
                Some(Out::State(state)) => Some(state_message(&state)),
                _ => {
                    let _ = sink.send(Message::text(r#"{"t":"end"}"#)).await;
                    let _ = sink.close().await;
                    return true;
                }
            },
            incoming = stream.next() => {
                answered = true;
                match incoming {
                    Some(Ok(Message::Text(text))) => host_message(app, session, text.as_str()).map(|s| state_message(&s)),
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return false,
                    Some(Ok(_)) => None,
                }
            },
            _ = heartbeat.tick() => {
                if auto_expired(app) {
                    stop(app, false);
                    None
                } else {
                    publish_now(app).map(|s| state_message(&s))
                }
            },
            _ = keepalive.tick() => {
                if !answered {
                    return false;
                }
                answered = false;
                Some(Message::Ping(Default::default()))
            },
        };
        if let Some(msg) = out {
            if sink.send(msg).await.is_err() {
                return false;
            }
        }
    }
}

/// A relay message to the host. Returns the state that must be sent again (after clock calibration).
fn host_message(app: &AppHandle, session: u64, text: &str) -> Option<RoomState> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let listeners = msg["listeners"].as_u64().map(|n| n.min(1000) as u32);
    match msg["t"].as_str()? {
        "welcome" => set(app, session, |s| {
            s.connected = true;
            s.listeners = listeners.unwrap_or(0);
        }),
        "listeners" => {
            set(app, session, |s| s.listeners = listeners.unwrap_or(0));
            // Guests also show how many of us there are: from here the new state goes to
            // them too.
            emit_player(app);
        }
        "pong" => {
            let first = {
                let listen = app.state::<Listen>();
                let mut host = listen.host.locked();
                let first = !host.clock.ready();
                host.clock.sample(msg["c"].as_i64()?, msg["now"].as_i64()?, now_ms());
                first
            };
            if first {
                return publish_now(app);
            }
        }
        "error" => log::debug!("«Слухати разом»: relay: {}", msg["error"]),
        _ => {}
    }
    None
}

async fn guest_task(app: AppHandle, session: u64, url: String) {
    let mut delay = 1;
    while alive(&app, session) {
        let reason = match connect(&url, None).await {
            Ok(socket) => {
                delay = 1;
                guest_session(&app, session, socket).await
            }
            Err(Refused::Status(404)) => Some(tr("Кімнату не знайдено – можливо, хост уже завершив")),
            Err(Refused::Status(429)) => Some(tr("У кімнаті вже забагато слухачів")),
            Err(Refused::Status(code)) => {
                if delay == 1 {
                    log::warn!("«Слухати разом»: relay відповів {code}");
                }
                None
            }
            Err(Refused::Other(err)) => {
                if delay == 1 {
                    log::warn!("«Слухати разом»: немає з'єднання з relay: {err}");
                }
                None
            }
        };
        if let Some(reason) = reason {
            if alive(&app, session) {
                stop(&app, false);
                notice(&app, reason);
            }
            return;
        }
        if !alive(&app, session) {
            return;
        }
        set(&app, session, |s| s.connected = false);
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(BACKOFF_MAX);
    }
}

/// `Some(reason)` – the room is gone, `None` – reconnect (or the guest has already left).
async fn guest_session(app: &AppHandle, session: u64, socket: Socket) -> Option<&'static str> {
    let (mut sink, mut stream) = socket.split();
    app.state::<Listen>().guest.locked().clock = Clock::default();
    for _ in 0..3 {
        if sink.send(ping()).await.is_err() {
            return None;
        }
    }
    let mut tick = tokio::time::interval(TICK);
    let mut keepalive = tokio::time::interval_at(tokio::time::Instant::now() + KEEPALIVE, KEEPALIVE);
    let mut answered = true;
    loop {
        tokio::select! {
            incoming = stream.next() => {
                answered = true;
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Some(reason) = guest_message(app, session, text.as_str()) {
                            return Some(reason);
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return None,
                    Some(Ok(_)) => {}
                }
            }
            _ = tick.tick() => {
                if !alive(app, session) {
                    let _ = sink.close().await;
                    return None;
                }
                if let Some(reason) = watch_host(app, session) {
                    return Some(reason);
                }
                sync(app);
            }
            _ = keepalive.tick() => {
                if !answered || sink.send(Message::Ping(Default::default())).await.is_err() {
                    return None;
                }
                answered = false;
            }
        }
    }
}

fn room_state(value: &Value) -> Option<RoomState> {
    let state: RoomState = serde_json::from_value(value.clone()).ok()?;
    room_track::known(&state).then_some(state)
}

/// What the host said about the room: whether our card may invite to it, the host's name and how
/// many of us there are.
fn meet(app: &AppHandle, session: u64, state: Option<&RoomState>) {
    let listen = app.state::<Listen>();
    let room = state.map(room_track::room).unwrap_or_default();
    let url = if room.public { format!("{LANDING}{}", listen.guest.locked().room) } else { String::new() };
    {
        let status = listen.status.locked();
        if status.url == url && status.host_given == room.name && status.listeners == room.count {
            return;
        }
    }
    set(app, session, |s| {
        s.url = url;
        if !room.name.is_empty() {
            s.host_name = room.name.clone();
        }
        s.host_given = room.name;
        s.listeners = room.count;
    });
}

/// The host's track is from a service this Nota does not know: stay silent and say that an
/// update is needed.
fn too_new(app: &AppHandle, session: u64, value: &Value) {
    let new = serde_json::from_value::<RoomState>(value.clone()).is_ok_and(|state| room_track::newer(&state));
    let listen = app.state::<Listen>();
    if listen.status.locked().outdated == new {
        return;
    }
    if new {
        {
            let mut guest = listen.guest.locked();
            guest.state = None;
            guest.loaded = None;
        }
        log::warn!("«Слухати разом»: хост грає те, чого ця версія не знає");
        stop_playback(app);
    }
    set(app, session, |s| s.outdated = new);
}

fn guest_message(app: &AppHandle, session: u64, text: &str) -> Option<&'static str> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let listen = app.state::<Listen>();
    let online = match msg["t"].as_str()? {
        "welcome" => {
            let name: String = msg["name"].as_str().unwrap_or_default().chars().take(32).collect();
            let online = msg["host"].as_bool().unwrap_or(false);
            let state = room_state(&msg["state"]);
            too_new(app, session, &msg["state"]);
            listen.guest.locked().state = state.clone();
            set(app, session, |s| {
                s.connected = true;
                s.host_name = name;
            });
            meet(app, session, state.as_ref());
            online
        }
        "state" => {
            too_new(app, session, &msg["state"]);
            let state = room_state(&msg["state"])?;
            meet(app, session, Some(&state));
            listen.guest.locked().state = Some(state);
            true
        }
        "host" => msg["online"].as_bool().unwrap_or(false),
        "pong" => {
            let mut guest = listen.guest.locked();
            guest.clock.sample(msg["c"].as_i64()?, msg["now"].as_i64()?, now_ms());
            drop(guest);
            sync(app);
            return None;
        }
        "end" => return Some(tr("Хост завершив «Слухати разом»")),
        _ => return None,
    };
    {
        let mut guest = listen.guest.locked();
        if online {
            guest.heard = Some(Instant::now());
            guest.lost_since = None;
        } else if guest.lost_since.is_none() {
            guest.lost_since = Some(Instant::now());
        }
    }
    set(app, session, |s| s.host_online = online);
    sync(app);
    prefetch(app);
    None
}

/// Searches for the host's next track in advance, so that there is no silence between
/// tracks.
fn prefetch(app: &AppHandle) {
    let listen = app.state::<Listen>();
    let service = app.state::<Shared>().playback.locked().service;
    let Some(heard) = listen.guest.locked().state.as_ref().map(room_track::unpack) else { return };
    if let Some(next) = heard.next.filter(|_| heard.source != service) {
        search(app, service, next, String::new(), true);
    }
}

/// Searches for a match in our service if it was not searched for yet; the answer is remembered even when
/// there is none.
fn search(app: &AppHandle, service: Source, song: import::Song, isrc: String, early: bool) {
    let listen = app.state::<Listen>();
    let key = room_track::match_key(service, &song);
    // Everything found was rejected or did not play: search wider, now without it.
    let (settled, skip) = match listen.matches.locked().get(&key) {
        Some(known) if !known.again && !known.found.is_empty() && known.found.iter().all(|found| !fits(app, &key, &found.track.video_id)) => {
            (false, known.found.iter().map(|found| found.track.video_id.clone()).collect::<Vec<_>>())
        }
        Some(known) => (known.settled(early), Vec::new()),
        None => (false, Vec::new()),
    };
    if settled || !listen.pending.locked().insert(key.clone()) {
        return;
    }
    let session = listen.session.load(Ordering::Relaxed);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = import::counterparts(&app, &song, &isrc, &skip).await;
        let listen = app.state::<Listen>();
        listen.pending.locked().remove(&key);
        // The service was switched during the search: what was found in another catalogue
        // does not suit here.
        if app.state::<Shared>().playback.locked().service != service {
            return;
        }
        match found {
            Ok(found) => {
                let mut matches = listen.matches.locked();
                if matches.len() >= MATCHES_LIMIT {
                    matches.clear();
                }
                matches.insert(key, Matched { found, early, again: !skip.is_empty(), at: Instant::now() });
            }
            Err(error) => {
                log::warn!("«Слухати разом»: пошук відповідника: {error}");
                listen.guest.locked().retry_at = Some(Instant::now() + RETRY);
                set(&app, session, |s| s.trouble = error);
            }
        }
        if alive(&app, session) {
            sync(&app);
        }
    });
}

/// The host is silent for longer than two heartbeats – consider it gone; not back within `HOST_GONE` –
/// leave.
fn watch_host(app: &AppHandle, session: u64) -> Option<&'static str> {
    let listen = app.state::<Listen>();
    let silent = {
        let mut guest = listen.guest.locked();
        if guest.lost_since.is_some_and(|t| t.elapsed() > HOST_GONE) {
            return Some(tr("Хост не повертається – виходжу з «Слухати разом»"));
        }
        let silent = guest.lost_since.is_none() && guest.heard.is_some_and(|t| t.elapsed() > HOST_SILENT);
        if silent {
            guest.lost_since = Some(Instant::now());
        }
        silent
    };
    if silent {
        set(app, session, |s| s.host_online = false);
    }
    None
}

/// What to do with the host's track in our service.
enum Pick {
    /// `None` – the same id, otherwise whether the match is certain.
    Play(Track, Option<bool>),
    Search,
    Missing,
}

fn pick(app: &AppHandle, heard: &room_track::Heard, service: Source) -> Pick {
    let listen = app.state::<Listen>();
    let refused = |id: &str| refused(&listen, id);
    if heard.source == service && !refused(&heard.id) {
        return Pick::Play(heard.exact(), None);
    }
    let key = room_track::match_key(service, &heard.song);
    let matches = listen.matches.locked();
    let Some(known) = matches.get(&key).filter(|known| known.settled(false)) else { return Pick::Search };
    if known.found.iter().filter(|found| refused(&found.track.video_id)).count() >= TRIES {
        return Pick::Missing;
    }
    match known.found.iter().find(|found| fits(app, &key, &found.track.video_id)) {
        Some(found) => Pick::Play(found.track.clone(), Some(found.sure)),
        None if !known.found.is_empty() && !known.again => Pick::Search,
        None => Pick::Missing,
    }
}

/// This id recently failed to play here.
fn refused(listen: &Listen, id: &str) -> bool {
    listen.blocked.locked().get(id).is_some_and(|at| at.elapsed() < NOTHING_FOR)
}

fn fits(app: &AppHandle, key: &str, id: &str) -> bool {
    !refused(&app.state::<Listen>(), id) && !app.state::<Choices>().wrong(key, id)
}

/// "Wrong song": this match is not used for this song any more, start the next one.
#[tauri::command]
pub(crate) fn listen_wrong(app: AppHandle) {
    let listen = app.state::<Listen>();
    if !is_guest(&app) || !listen.status.locked().replaced {
        return;
    }
    let (service, id) = {
        let shared = app.state::<Shared>();
        let playback = shared.playback.locked();
        (playback.service, playback.current().map(|track| track.video_id.clone()).unwrap_or_default())
    };
    let Some(heard) = listen.guest.locked().state.as_ref().map(room_track::unpack) else { return };
    log::info!("«Слухати разом»: {id} – не та пісня для «{}»", heard.label());
    app.state::<Choices>().reject(&room_track::match_key(service, &heard.song), &id);
    listen.guest.locked().loaded = None;
    stop_playback(&app);
    sync(&app);
}

/// Guest: catches up with the host's state – another track, pause/playback, position.
fn sync(app: &AppHandle) {
    let listen = app.state::<Listen>();
    let shared = app.state::<Shared>();
    let service = shared.playback.locked().service;
    let mut guest = listen.guest.locked();
    let Some(state) = guest.state.clone() else { return };
    if !guest.clock.ready() {
        return;
    }
    let target = host_position_ms(&state, guest.clock.server_now(now_ms()));
    // Our version has finished, but the host returned to where it still sounds (sought back or
    // repeats the track).
    if guest.done && state.playing && guest.ended.is_some_and(|length| target + REWOUND_MS < length) {
        guest.loaded = None;
    }
    let spotify = service == Source::Spotify;
    if guest.loaded.as_ref() != Some(&(service, state.video_id.clone())) {
        if guest.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let heard = room_track::unpack(&state);
        let choice = pick(app, &heard, service);
        if matches!(choice, Pick::Search) {
            drop(guest);
            wait_for(app, |s| s.searching = heard.label());
            search(app, service, heard.song, heard.isrc, false);
            return;
        }
        guest.loaded = Some((service, state.video_id.clone()));
        guest.done = matches!(choice, Pick::Missing);
        guest.ended = None;
        guest.acted = Some(Instant::now());
        drop(guest);
        let Pick::Play(track, matched) = choice else {
            log::info!("«Слухати разом»: певного збігу для треку хоста нема – чекаю наступного");
            wait_for(app, |s| s.unmatched = heard.label());
            return;
        };
        let length = (track.duration * 1000.0) as i64;
        if length > 0 && target > length - 1000 {
            // Our version is shorter, and the host is already past its end.
            let mut guest = listen.guest.locked();
            guest.done = true;
            guest.ended = Some(length);
            drop(guest);
            wait_for(app, |s| s.ended = heard.label());
            return;
        }
        {
            let mut status = listen.status.locked();
            status.fresh_track();
            status.replaced = matched.is_some();
            if matched == Some(false) {
                status.similar = heard.label();
            }
        }
        emit(app);
        let id = track.video_id.clone();
        let how = match matched {
            None => "той самий id",
            Some(true) => "відповідник",
            Some(false) => "схожа версія",
        };
        let picked = format!("«{} – {}» [{:?} {id}, {:.0} с, {how}; у хоста {:?} «{}», {:.0} с]", track.title, track.artist, track.source, track.duration, heard.source, heard.song.title, heard.song.duration);
        if !shared.playback.locked().replace(vec![track], 0) {
            return;
        }
        *shared.resume.locked() = Some(Resume { video_id: id, start: target as f64 / 1000.0, paused: !state.playing, sent: false });
        log::info!("«Слухати разом»: гість вмикає {picked} з {:.1} с ({})", target as f64 / 1000.0, if state.playing { "грає" } else { "пауза" });
        resume_session(app, false);
        emit_queue(app);
        emit_player(app);
        return;
    }
    if guest.done || guest.acted.is_some_and(|t| t.elapsed() < COOLDOWN) {
        return;
    }
    let engine = if spotify { &shared.spotify } else { &shared.engine }.locked().clone();
    let (started, current) = {
        let pb = shared.playback.locked();
        (pb.started, pb.current().map(|t| t.video_id.clone()))
    };
    if !started || engine.ad || current.as_deref() != Some(engine.video_id.as_str()) {
        // Still loading (or the engine is not ready): update where to start.
        let waiting = match shared.resume.locked().as_mut().filter(|r| !r.sent) {
            Some(resume) => {
                resume.start = target as f64 / 1000.0;
                resume.paused = !state.playing;
                true
            }
            None => false,
        };
        // The YouTube Music engine will pick this up itself, but the Spotify player has to
        // be asked.
        if spotify && waiting && state.playing {
            guest.acted = Some(Instant::now());
            drop(guest);
            resume_session(app, false);
        }
        return;
    }
    if spotify && spotify::sdk::lost(app) {
        drop(guest);
        stop(app, false);
        notice(app, tr("Spotify заграв на іншому пристрої – ти вийшов із «Слухати разом»"));
        return;
    }
    let mut acted = false;
    let playing = matches!(engine.status.as_str(), "playing" | "buffering");
    if state.playing != playing && engine.status != "ended" {
        let action = if state.playing { "play" } else { "pause" };
        if spotify {
            spotify::control(app, action, 0.0);
        } else {
            engine_cmd(app, action, &Value::Null);
        }
        acted = true;
    }
    if matches!(engine.status.as_str(), "playing" | "paused") {
        let elapsed = if engine.status == "playing" { seen(&shared, spotify).map(|t| t.elapsed().as_secs_f64().min(5.0)).unwrap_or(0.0) } else { 0.0 };
        let local = ((engine.position + elapsed) * 1000.0) as i64;
        // Our version may be shorter: near its end let it finish, and if the host is already far past
        // it, go silent.
        let length = (engine.duration * 1000.0) as i64;
        let past = length > 0 && target > length - 1000;
        if past && length - local > SEEK_AFTER_MS + 1000 {
            guest.done = true;
            guest.ended = Some(length);
            drop(guest);
            let label = room_track::unpack(&state).label();
            wait_for(app, |s| s.ended = label);
            return;
        }
        if !past && needs_seek(local, target) {
            log::info!("«Слухати разом»: гість розійшовся з хостом на {} мс – перемотую", local - target);
            source_cmd(app, "seek", target as f64 / 1000.0);
            acted = true;
        }
    }
    if acted {
        guest.acted = Some(Instant::now());
    }
}

/// The host's track cannot be played now: go silent so that the previous one does not
/// sound, and say why.
fn wait_for(app: &AppHandle, tell: impl FnOnce(&mut Status)) {
    let listen = app.state::<Listen>();
    let before = listen.status.locked().clone();
    let now = {
        let mut status = listen.status.locked();
        status.fresh_track();
        tell(&mut status);
        status.clone()
    };
    if (now.searching, now.unmatched, now.ended) != (before.searching, before.unmatched, before.ended) {
        emit(app);
        stop_playback(app);
    }
}

/// The guest's player did not connect or the quota ran out: the track is not to blame, so try it again
/// soon.
pub(crate) fn guest_trouble(app: &AppHandle, reason: &str) -> bool {
    if !is_guest(app) {
        return false;
    }
    let listen = app.state::<Listen>();
    {
        let mut guest = listen.guest.locked();
        guest.loaded = None;
        guest.retry_at = Some(Instant::now() + RETRY);
    }
    listen.status.locked().trouble = reason.to_string();
    emit(app);
    true
}

/// Guest: the track ended or does not play – do not skip and do not start a radio, wait for
/// the host.
pub(crate) fn guest_hold(app: &AppHandle, unavailable: bool) -> bool {
    if !is_guest(app) {
        return false;
    }
    let listen = app.state::<Listen>();
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);
    let heard = {
        let mut guest = listen.guest.locked();
        let heard = guest.state.as_ref().map(room_track::unpack).unwrap_or_default();
        // This id is not available here (another country, another release) – take the next
        // match.
        if unavailable {
            let id = shared.playback.locked().current().map(|track| track.video_id.clone()).unwrap_or_default();
            log::info!("«Слухати разом»: {id} тут не грає – шукаю інше видання");
            listen.blocked.locked().insert(id, Instant::now());
            if !matches!(pick(app, &heard, np.service), Pick::Missing) {
                guest.loaded = None;
                drop(guest);
                stop_playback(app);
                sync(app);
                return true;
            }
        }
        guest.done = true;
        guest.ended = (!unavailable && np.duration > 0.0).then_some((np.duration * 1000.0) as i64);
        // The host is still listening to a longer version – say why it is quiet.
        let left = guest.state.as_ref().map(|state| (heard.song.duration * 1000.0) as i64 - host_position_ms(state, guest.clock.server_now(now_ms())));
        (heard, left.is_some_and(|left| left > 3000))
    };
    let (heard, longer) = heard;
    if unavailable {
        log::warn!("«Слухати разом»: трек хоста недоступний");
        let title = heard.song.title.clone();
        listen.status.locked().unavailable = if title.is_empty() { "?".into() } else { title };
        emit(app);
    } else if longer && heard.source != np.service {
        listen.status.locked().ended = heard.label();
        emit(app);
    }
    stop_playback(app);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(position_ms: i64, playing: bool, sent_at: i64) -> RoomState {
        RoomState { video_id: "dQw4w9WgXcQ".into(), position_ms, playing, sent_at, ..Default::default() }
    }

    #[test]
    fn local_file_pauses_the_room_and_never_names_itself() {
        let track = Track { video_id: "loc-00112233aabbccdd".into(), title: "Файл".into(), source: playback::Source::Local, ..Default::default() };
        let np = NowPlaying { track: Some(track), status: "playing".into(), position: 5.0, ..Default::default() };
        let mut host = Host::default();
        assert!(snapshot(&np, None, None, &host, &Default::default()).is_none());
        host.sent = Some((state(70_000, true, 1), Instant::now()));
        let seen = snapshot(&np, None, None, &host, &Default::default()).unwrap();
        assert_eq!((seen.video_id.as_str(), seen.playing, seen.position_ms), ("dQw4w9WgXcQ", false, 70_000));
        assert!(room_state(&serde_json::json!({ "videoId": "loc-00112233aabbccdd" })).is_none());
    }

    #[test]
    fn position_runs_only_while_playing() {
        assert_eq!(host_position_ms(&state(10_000, true, 1_000), 4_500), 13_500);
        assert_eq!(host_position_ms(&state(10_000, false, 1_000), 4_500), 10_000);
        // A clock "in the past" does not roll the position back.
        assert_eq!(host_position_ms(&state(10_000, true, 5_000), 4_000), 10_000);
    }

    #[test]
    fn clock_keeps_the_shortest_round_trip() {
        let mut clock = Clock::default();
        assert!(!clock.ready());
        // Our clock is 5 s behind the relay; the round trip is 400 ms, the server answered
        // in the middle.
        clock.sample(1_000, 6_200, 1_400);
        assert_eq!(clock.server_now(2_000), 7_000);
        // A longer round trip is less precise and does not replace it.
        clock.sample(2_000, 9_000, 4_000);
        assert_eq!(clock.server_now(2_000), 7_000);
        // A shorter one is more precise.
        clock.sample(3_000, 8_050, 3_100);
        assert_eq!(clock.server_now(0), 5_000);
        assert!(clock.ready());
    }

    #[test]
    fn guest_position_with_clock_skew() {
        // The host sent 60 s at 100_000 relay time; the guest is 2 s behind and has 102_500 now →
        // relay 104_500.
        let mut clock = Clock::default();
        clock.sample(0, 2_000, 0);
        let target = host_position_ms(&state(60_000, true, 100_000), clock.server_now(102_500));
        assert_eq!(target, 64_500);
    }

    #[test]
    fn seek_only_on_real_drift() {
        assert!(!needs_seek(64_000, 64_500));
        assert!(!needs_seek(66_400, 64_500));
        assert!(needs_seek(67_000, 64_500));
        assert!(needs_seek(10_000, 64_500));
    }

    #[test]
    fn republish_on_change_not_on_steady_play() {
        let last = state(10_000, true, 0);
        assert!(!changed(&last, 5_000, &state(15_200, true, 5_000)));
        assert!(changed(&last, 5_000, &state(40_000, true, 5_000)));
        assert!(changed(&last, 5_000, &state(15_000, false, 5_000)));
        assert!(!changed(&state(10_000, false, 0), 60_000, &state(10_000, false, 60_000)));
        let mut other = state(0, true, 5_000);
        other.video_id = "aaaaaaaaaaa".into();
        assert!(changed(&last, 5_000, &other));
    }

    #[test]
    fn links_are_parsed() {
        let code = "AbCdEfGhIjKlMnOpQrSt_-";
        assert_eq!(parse_link(&format!("nota://listen/{code}")).as_deref(), Some(code));
        assert_eq!(parse_link(&format!("nota://listen/{code}/")).as_deref(), Some(code));
        assert_eq!(parse_link(&format!("  {LANDING}{code} ")).as_deref(), Some(code));
        assert_eq!(parse_link(&format!("https://whysxserixus.github.io/nota/listen#{code}")).as_deref(), Some(code));
        assert_eq!(parse_link(code).as_deref(), Some(code));
        assert_eq!(parse_link("nota://listen/short"), None);
        assert_eq!(parse_link(&format!("nota://listen/{code}x/../../etc")), None);
        assert_eq!(parse_link(&format!("https://evil.example/#{code}")), None);
        assert_eq!(parse_link(&format!("nota://other/{code}")), None);
        assert_eq!(parse_link("nota://listen/bad code with spaces!!"), None);
    }

    #[test]
    fn relay_urls() {
        assert_eq!(relay_url(""), DEFAULT_RELAY);
        assert_eq!(relay_url("ftp://x"), DEFAULT_RELAY);
        assert_eq!(relay_url(" http://127.0.0.1:8787/ "), "http://127.0.0.1:8787");
        assert_eq!(ws_url("https://a.workers.dev", "CODE"), "wss://a.workers.dev/rooms/CODE/ws");
        assert_eq!(ws_url("http://127.0.0.1:8787", "CODE"), "ws://127.0.0.1:8787/rooms/CODE/ws");
    }

    #[test]
    fn host_name_is_short_and_never_empty() {
        assert_eq!(host_name(" Оля "), "Оля");
        assert_eq!(host_name(&"я".repeat(50)).chars().count(), 32);
    }

    #[test]
    fn auto_pause_lasts_until_a_new_listening_session() {
        let start = Instant::now();
        let mut quiet = None;
        // The next track without a long pause – still suspended.
        assert!(pause_holds(&mut quiet, true, start));
        assert!(pause_holds(&mut quiet, false, start));
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(60)));
        assert!(pause_holds(&mut quiet, true, start + Duration::from_secs(119)));
        assert_eq!(quiet, None);
        // A pause ≥ 2 min and playing again – the suspension is lifted.
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(200)));
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(250)));
        assert!(!pause_holds(&mut quiet, true, start + Duration::from_secs(320)));
    }
}
