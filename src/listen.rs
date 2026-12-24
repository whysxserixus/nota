//! «Слухати разом»: хост публікує, що грає, у кімнату на relay (Cloudflare Worker, тека `relay/`),
//! гості з Nota повторюють це власним плеєром: у тому самому сервісі – той самий трек, в іншому – певний збіг за назвою,
//! артистом і тривалістю (`room_track`, `import::same_song`). Звук ніколи не передаємо. Протокол – `relay/README.md`.

use crate::*;
use futures_util::{SinkExt, StreamExt};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http::header::AUTHORIZATION, Message};

/// Вбудований relay; `listen_relay` у config.json – лише перевизначення.
pub(crate) const DEFAULT_RELAY: &str = "https://nota-listen.notaplayer.workers.dev";
/// Сторінка-посадка, яку віддає сам relay (`GET /listen`): відкриває Nota або веде на завантаження. Код – у fragment, на сервер він не йде.
pub(crate) const LANDING: &str = "https://nota-listen.notaplayer.workers.dev/listen#";
/// Хост шле стан при кожній зміні, а це – страховка від дрейфу. Частіше не варто: кожне повідомлення
/// будить Durable Object, і безкоштовного ліміту тривалості вистачало б лише на одну кімнату.
const HEARTBEAT: Duration = Duration::from_secs(30);
const KEEPALIVE: Duration = Duration::from_secs(25);
const TICK: Duration = Duration::from_secs(1);
const SEEK_AFTER_MS: i64 = 2000;
const REPUBLISH_AFTER_MS: i64 = 1500;
/// Від хоста нічого довше за два heartbeat – вважаємо, що він пропав.
const HOST_SILENT: Duration = Duration::from_secs(75);
const HOST_GONE: Duration = Duration::from_secs(180);
const COOLDOWN: Duration = Duration::from_secs(3);
/// Автокімната закривається після стількох хвилин без музики, щоб не тримати relay.
const AUTO_IDLE: Duration = Duration::from_secs(10 * 60);
/// Relay не створив автокімнату – наступна спроба не раніше.
const AUTO_RETRY: Duration = Duration::from_secs(5 * 60);
/// Ручне «Завершити» призупиняє автокімнату до нового сеансу: тиша не коротша за це, а потім знову грає.
const AUTO_SESSION_GAP: Duration = Duration::from_secs(2 * 60);
const BACKOFF_MAX: u64 = 30;
const MATCHES_LIMIT: usize = 500;
const RETRY: Duration = Duration::from_secs(20);
/// Версії в різних сервісах різної довжини: перемотка хоста назад повертає нас, лише якщо до нашого кінця ще є що грати.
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
    /// Час relay (мс від епохи), коли позиція була `position_ms`.
    pub sent_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    /// `off`, `host` або `guest`.
    mode: &'static str,
    url: String,
    listeners: u32,
    connected: bool,
    host_name: String,
    host_online: bool,
    /// Гість: назва треку хоста, який не вдалося ввімкнути.
    unavailable: String,
    /// Гість в іншому сервісі: трек хоста, який саме шукаємо, якого не знайшли або який у нас уже скінчився.
    searching: String,
    unmatched: String,
    ended: String,
    /// Чому не вдалося навіть пошукати.
    trouble: String,
    /// Автокімнату призупинено ручним «Завершити».
    auto_paused: bool,
}

impl Status {
    /// Новий трек хоста: усе, що казали про попередній, застаріло.
    fn fresh_track(&mut self) {
        for note in [&mut self.unavailable, &mut self.searching, &mut self.unmatched, &mut self.ended, &mut self.trouble] {
            note.clear();
        }
    }
}

impl Default for Status {
    fn default() -> Self {
        Self { mode: "off", url: String::new(), listeners: 0, connected: false, host_name: String::new(), host_online: false, unavailable: String::new(), searching: String::new(), unmatched: String::new(), ended: String::new(), trouble: String::new(), auto_paused: false }
    }
}

/// Зсув годинника relay відносно нашого. Найточніший – з найкоротшого кола ping/pong.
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

/// Де зараз хост: позиція в момент `sent_at` плюс скільки минуло, якщо грає.
pub(crate) fn host_position_ms(state: &RoomState, server_now: i64) -> i64 {
    let elapsed = if state.playing { (server_now - state.sent_at).max(0) } else { 0 };
    state.position_ms.saturating_add(elapsed).max(0)
}

pub(crate) fn needs_seek(local_ms: i64, target_ms: i64) -> bool {
    (local_ms - target_ms).abs() > SEEK_AFTER_MS
}

/// Чи варто публікувати знову: інший трек, пауза/відтворення або перемотування.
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

/// Код кімнати з `nota://listen/<код>`, посилання на сторінку-посадку (`…/listen/#<код>`) або голий код.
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

/// Ім'я, яке гості бачать у «Слухаю разом з …»: `listen_name` з конфігу або ім'я користувача Windows.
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
    /// Свій сервіс і videoId хоста, з яким уже все вирішено: увімкнули або його нема.
    loaded: Option<(Source, String)>,
    /// Трек скінчився чи недоступний – чекаємо наступного від хоста.
    done: bool,
    /// Наша версія дограла: її тривалість у мс. Хост може ще перемотати назад.
    ended: Option<i64>,
    /// Трек Spotify з цим id тут не заграв – шукаємо той самий запис під іншим.
    avoid: String,
    /// Пошук або плеєр не вдався (мережа, квота): до цього часу не повторюємо.
    retry_at: Option<Instant>,
    /// Остання наша команда двигуну: даємо їй час подіяти.
    acted: Option<Instant>,
    heard: Option<Instant>,
    lost_since: Option<Instant>,
}

/// Автохост (`listen_auto_host`).
#[derive(Default)]
struct Auto {
    /// Користувач сам завершив кімнату – не відкриваємо до нового сеансу слухання (`pause_holds`), перезапуску чи перемикання настройки.
    suppressed: bool,
    /// Відколи музика не грає, поки призупинено.
    quiet_since: Option<Instant>,
    retry_at: Option<Instant>,
    /// Поточну кімнату відкрито автоматично – її й закриваємо після тиші.
    room: bool,
    idle_since: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Listen {
    status: Mutex<Status>,
    session: AtomicU64,
    host: Mutex<Host>,
    guest: Mutex<Guest>,
    auto: Mutex<Auto>,
    starting: AtomicBool,
    /// Відповідники треків хоста в нашому сервісі (`room_track::match_key`); `None` – певного збігу нема.
    matches: Mutex<HashMap<String, Option<Track>>>,
    /// Що саме шукаємо.
    pending: Mutex<std::collections::HashSet<String>>,
}

fn alive(app: &AppHandle, session: u64) -> bool {
    app.state::<Listen>().session.load(Ordering::Relaxed) == session
}

/// Статус для UI: `auto_paused` береться з `Auto`, бо він переживає зміну режиму.
fn current(listen: &Listen) -> Status {
    let mut status = listen.status.locked().clone();
    status.auto_paused = listen.auto.locked().suppressed;
    status
}

fn emit(app: &AppHandle) {
    let _ = app.emit("listen", &current(&app.state::<Listen>()));
}

/// Змінює статус, лише якщо сесія ще та сама.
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

/// Посилання для друзів, поки ми хост (кнопка в Discord).
pub(crate) fn share_url(app: &AppHandle) -> Option<String> {
    let listen = app.state::<Listen>();
    let status = listen.status.locked();
    (status.mode == "host").then(|| status.url.clone())
}

/// Завершує будь-який режим: хост закриває кімнату, гість виходить.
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

/// Увімкнули інший сервіс. Хост веде далі: гості побачать його нову чергу. Гість лишається в кімнаті й шукає трек
/// хоста вже тут.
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

/// Гість у режимі Spotify, де звуку не буде: виходимо й пропонуємо ту саму кімнату через YouTube Music.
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

/// Гість сам увімкнув щось своє – виходимо з режиму, а не перебиваємо його музикою хоста.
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
    // Поки кімната створювалась, користувач міг приєднатися до чужої: гість важливіший за автохост.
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

/// «Відкрити зараз»: знімає призупинення автокімнати й одразу її створює.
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
pub(crate) fn listen_auto_get(app: AppHandle) -> bool {
    app.state::<Shared>().config.locked().listen_auto_host
}

/// Перемикання настройки знімає «завершено вручну». Вимкнення лишає відкриту кімнату, але вже як звичайну.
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

/// Чи лишається автокімната призупиненою: тиша (не грає) запам'ятовується в `quiet_since`;
/// знову грає після тиші ≥ `AUTO_SESSION_GAP` – новий сеанс, призупинення знімається.
fn pause_holds(quiet_since: &mut Option<Instant>, playing: bool, now: Instant) -> bool {
    if !playing {
        quiet_since.get_or_insert(now);
        return true;
    }
    !quiet_since.take().is_some_and(|since| now.saturating_duration_since(since) >= AUTO_SESSION_GAP)
}

/// Автохост: музика заграла, кімнати нема, ми не гість і не в приватному режимі – відкриваємо.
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
        // Автокімната потрібна кнопці в Discord, а в режимі Spotify картка Nota там типово вимкнена.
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
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if start_host(&handle, true).await.is_err() {
            handle.state::<Listen>().auto.locked().retry_at = Some(Instant::now() + AUTO_RETRY);
        }
    });
}

/// Автокімната: 10 хв без музики або ввімкнено приватний режим – пора закривати.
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

/// Приєднується, якщо буде що чути; інакше пояснює й пропонує YouTube Music.
fn enter(app: &AppHandle, code: String) {
    let mute = if service::is_spotify(&app.state::<Shared>()) { spotify::mute(app) } else { None };
    match mute {
        Some(reason) => offer(app, &code, reason),
        None => join(app, code),
    }
}

/// `nota://listen/<код>` з deep link (на старті або від другої копії Nota).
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

fn snapshot(np: &NowPlaying, next: Option<&Track>, seen: Option<Instant>, host: &Host) -> Option<RoomState> {
    // Локального файлу гості не мають, а після перемикання сервісу черга буває порожня: для них хост на паузі там, де
    // був останній спільний трек.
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
    let (video_id, cover) = room_track::pack(track, next);
    Some(RoomState {
        video_id,
        title: track.title.clone(),
        artist: track.artist.clone(),
        cover,
        position_ms: (position * 1000.0).round() as i64,
        playing: !np.paused,
        sent_at: host.clock.server_now(now_ms()),
    })
}

/// Коли плеєр увімкненого сервісу востаннє звітував про позицію.
fn seen(shared: &Shared, spotify: bool) -> Option<Instant> {
    *if spotify { &shared.spotify_seen } else { &shared.engine_seen }.locked()
}

fn upcoming(shared: &Shared) -> Option<Track> {
    shared.playback.locked().upcoming().cloned()
}

/// Хост: кличеться з `emit_player` на кожну зміну стану й публікує лише те, що гості мають знати.
pub(crate) fn on_player(app: &AppHandle, np: &NowPlaying) {
    maybe_auto_start(app, np);
    let listen = app.state::<Listen>();
    let mut host = listen.host.locked();
    let Some(tx) = host.tx.clone() else { return };
    let shared = app.state::<Shared>();
    let Some(next) = snapshot(np, upcoming(&shared).as_ref(), seen(&shared, np.service == Source::Spotify), &host) else { return };
    if host.sent.as_ref().is_some_and(|(last, at)| !changed(last, at.elapsed().as_millis() as i64, &next)) {
        return;
    }
    host.sent = Some((next.clone(), Instant::now()));
    let _ = tx.send(Out::State(next));
}

/// Поточний стан для heartbeat і після перепідключення.
fn publish_now(app: &AppHandle) -> Option<RoomState> {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);
    let (after, seen) = (upcoming(&shared), seen(&shared, np.service == Source::Spotify));
    let listen = app.state::<Listen>();
    let mut host = listen.host.locked();
    let next = snapshot(&np, after.as_ref(), seen, &host)?;
    host.sent = Some((next.clone(), Instant::now()));
    Some(next)
}

/// Чекає `delay`, але одразу виходить, якщо хост завершив (`false`).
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

/// `true` – хост завершив, `false` – з'єднання впало, треба перепідключитись.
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

/// Повідомлення relay хостові. Повертає стан, який треба надіслати ще раз (після калібрування годинника).
fn host_message(app: &AppHandle, session: u64, text: &str) -> Option<RoomState> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let listeners = msg["listeners"].as_u64().map(|n| n.min(1000) as u32);
    match msg["t"].as_str()? {
        "welcome" => set(app, session, |s| {
            s.connected = true;
            s.listeners = listeners.unwrap_or(0);
        }),
        "listeners" => set(app, session, |s| s.listeners = listeners.unwrap_or(0)),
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

/// `Some(причина)` – кімнати більше нема, `None` – перепідключитись (або гість уже вийшов).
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

fn guest_message(app: &AppHandle, session: u64, text: &str) -> Option<&'static str> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let listen = app.state::<Listen>();
    let online = match msg["t"].as_str()? {
        "welcome" => {
            let name: String = msg["name"].as_str().unwrap_or_default().chars().take(32).collect();
            let online = msg["host"].as_bool().unwrap_or(false);
            listen.guest.locked().state = room_state(&msg["state"]);
            set(app, session, |s| {
                s.connected = true;
                s.host_name = name;
            });
            online
        }
        "state" => {
            let state = room_state(&msg["state"])?;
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

/// Шукає наступний трек хоста заздалегідь, щоб між треками не було тиші.
fn prefetch(app: &AppHandle) {
    let listen = app.state::<Listen>();
    let service = app.state::<Shared>().playback.locked().service;
    let Some(heard) = listen.guest.locked().state.as_ref().map(room_track::unpack) else { return };
    if let Some(next) = heard.next.filter(|_| heard.source != service) {
        search(app, service, next, String::new());
    }
}

/// Шукає відповідник у своєму сервісі, якщо його ще не шукали; відповідь пам'ятаємо, навіть коли її нема.
fn search(app: &AppHandle, service: Source, song: import::Song, isrc: String) {
    let listen = app.state::<Listen>();
    let key = room_track::match_key(service, &song);
    if listen.matches.locked().contains_key(&key) || !listen.pending.locked().insert(key.clone()) {
        return;
    }
    let avoid = listen.guest.locked().avoid.clone();
    let session = listen.session.load(Ordering::Relaxed);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = import::same_song(&app, &song, &isrc, &avoid).await;
        let listen = app.state::<Listen>();
        listen.pending.locked().remove(&key);
        // Поки шукали, сервіс перемкнули: знайдене в іншому каталозі сюди не годиться.
        if app.state::<Shared>().playback.locked().service != service {
            return;
        }
        match found {
            Ok(track) => {
                log::info!("«Слухати разом»: відповідник {}", if track.is_some() { "знайдено" } else { "не знайдено" });
                let mut matches = listen.matches.locked();
                if matches.len() >= MATCHES_LIMIT {
                    matches.clear();
                }
                matches.insert(key, track);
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

/// Хост мовчить довше за два heartbeat – вважаємо, що він пропав; не повернувся за `HOST_GONE` – виходимо.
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

/// Що робити з треком хоста в нашому сервісі.
enum Pick {
    Play(Track),
    Search,
    Missing,
}

fn pick(listen: &Listen, heard: &room_track::Heard, service: Source, avoid: &str) -> Pick {
    if heard.source == service && heard.id != avoid {
        return Pick::Play(heard.exact());
    }
    match listen.matches.locked().get(&room_track::match_key(service, &heard.song)) {
        Some(Some(track)) => Pick::Play(track.clone()),
        Some(None) => Pick::Missing,
        None => Pick::Search,
    }
}

/// Гість: доганяє стан хоста – інший трек, пауза/відтворення, позиція.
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
    // Наша версія дограла, а хост повернувся туди, де вона ще звучить (перемотав або повторює трек).
    if guest.done && state.playing && guest.ended.is_some_and(|length| target + REWOUND_MS < length) {
        guest.loaded = None;
    }
    let spotify = service == Source::Spotify;
    if guest.loaded.as_ref() != Some(&(service, state.video_id.clone())) {
        if guest.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let heard = room_track::unpack(&state);
        let choice = pick(&listen, &heard, service, &guest.avoid);
        if matches!(choice, Pick::Search) {
            drop(guest);
            wait_for(app, |s| s.searching = heard.label());
            search(app, service, heard.song, heard.isrc);
            return;
        }
        guest.loaded = Some((service, state.video_id.clone()));
        guest.done = matches!(choice, Pick::Missing);
        guest.ended = None;
        guest.acted = Some(Instant::now());
        drop(guest);
        let Pick::Play(track) = choice else {
            log::info!("«Слухати разом»: певного збігу для треку хоста нема – чекаю наступного");
            wait_for(app, |s| s.unmatched = heard.label());
            return;
        };
        let length = (track.duration * 1000.0) as i64;
        if length > 0 && target > length - 1000 {
            // Наша версія коротша, і хост уже за її кінцем.
            let mut guest = listen.guest.locked();
            guest.done = true;
            guest.ended = Some(length);
            drop(guest);
            wait_for(app, |s| s.ended = heard.label());
            return;
        }
        listen.status.locked().fresh_track();
        emit(app);
        let id = track.video_id.clone();
        if !shared.playback.locked().replace(vec![track], 0) {
            return;
        }
        *shared.resume.locked() = Some(Resume { video_id: id, start: target as f64 / 1000.0, paused: !state.playing, sent: false });
        log::info!("«Слухати разом»: гість вмикає трек хоста з {:.1} с ({})", target as f64 / 1000.0, if state.playing { "грає" } else { "пауза" });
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
        // Ще вантажиться (або двигун не готовий): оновлюємо, звідки почати.
        let waiting = match shared.resume.locked().as_mut().filter(|r| !r.sent) {
            Some(resume) => {
                resume.start = target as f64 / 1000.0;
                resume.paused = !state.playing;
                true
            }
            None => false,
        };
        // Двигун YouTube Music підхопить це сам, а плеєр Spotify треба попросити.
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
        // Наша версія може бути коротша: біля її кінця хай дограє, а якщо хост уже далеко за ним – замовкаємо.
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

/// Треку хоста зараз не зіграти: замовкаємо, щоб не звучало попереднє, і кажемо чому.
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

/// Плеєр гостя не під'єднався чи скінчилась квота: трек тут ні до чого, тож скоро пробуємо його знову.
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

/// Гість: трек скінчився або не грає – не перемикаємо й не вмикаємо радіо, чекаємо хоста.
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
        // Цього id Spotify тут не дає (інша країна, інше видання) – раз шукаємо той самий запис під іншим.
        if unavailable && np.service == Source::Spotify && heard.source == Source::Spotify && guest.avoid != heard.id {
            guest.avoid = heard.id;
            guest.loaded = None;
            drop(guest);
            log::info!("«Слухати разом»: трек хоста тут не грає – шукаю інше видання");
            stop_playback(app);
            sync(app);
            return true;
        }
        guest.done = true;
        guest.ended = (!unavailable && np.duration > 0.0).then_some((np.duration * 1000.0) as i64);
        // Хост ще слухає довшу версію – скажемо, чому тихо.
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
        assert!(snapshot(&np, None, None, &host).is_none());
        host.sent = Some((state(70_000, true, 1), Instant::now()));
        let seen = snapshot(&np, None, None, &host).unwrap();
        assert_eq!((seen.video_id.as_str(), seen.playing, seen.position_ms), ("dQw4w9WgXcQ", false, 70_000));
        assert!(room_state(&serde_json::json!({ "videoId": "loc-00112233aabbccdd" })).is_none());
    }

    #[test]
    fn position_runs_only_while_playing() {
        assert_eq!(host_position_ms(&state(10_000, true, 1_000), 4_500), 13_500);
        assert_eq!(host_position_ms(&state(10_000, false, 1_000), 4_500), 10_000);
        // Годинник «у минулому» не відкочує позицію назад.
        assert_eq!(host_position_ms(&state(10_000, true, 5_000), 4_000), 10_000);
    }

    #[test]
    fn clock_keeps_the_shortest_round_trip() {
        let mut clock = Clock::default();
        assert!(!clock.ready());
        // Наш годинник відстає від relay на 5 с; коло 400 мс, сервер відповів посередині.
        clock.sample(1_000, 6_200, 1_400);
        assert_eq!(clock.server_now(2_000), 7_000);
        // Довше коло – менш точне, не замінює.
        clock.sample(2_000, 9_000, 4_000);
        assert_eq!(clock.server_now(2_000), 7_000);
        // Коротше – точніше.
        clock.sample(3_000, 8_050, 3_100);
        assert_eq!(clock.server_now(0), 5_000);
        assert!(clock.ready());
    }

    #[test]
    fn guest_position_with_clock_skew() {
        // Хост надіслав 60 с о 100_000 за relay; гість відстає на 2 с, зараз у нього 102_500 → relay 104_500.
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
        // Наступний трек без довгої паузи – досі призупинено.
        assert!(pause_holds(&mut quiet, true, start));
        assert!(pause_holds(&mut quiet, false, start));
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(60)));
        assert!(pause_holds(&mut quiet, true, start + Duration::from_secs(119)));
        assert_eq!(quiet, None);
        // Пауза ≥ 2 хв і знову грає – призупинення знімається.
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(200)));
        assert!(pause_holds(&mut quiet, false, start + Duration::from_secs(250)));
        assert!(!pause_holds(&mut quiet, true, start + Duration::from_secs(320)));
    }
}
