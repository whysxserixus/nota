//! The engine – a hidden music.youtube.com page: RPC (`engine_call`), the commands it sends, the
//! reload watchdog and sleep (unloading the page after a long pause).

use crate::*;
use std::sync::atomic::AtomicU8;

const HOME_URL: &str = "https://music.youtube.com/";
/// The engine is alive if it reported recently and is ready. Otherwise, after `ENGINE_GRACE` – "no
/// connection" and a reload.
const ENGINE_STALE: Duration = Duration::from_secs(15);
const ENGINE_GRACE: Duration = Duration::from_secs(20);
const ENGINE_RETRY: (Duration, Duration) = (Duration::from_secs(10), Duration::from_secs(300));
/// After this long on pause with the windows hidden the YouTube Music page is unloaded
/// (`sleep_engine`).
const ENGINE_SLEEP: Duration = Duration::from_secs(15 * 60);

const AWAKE: u8 = 0;
/// The page is unloaded (about:blank): there are no reports, and the watchdog knows it.
const ASLEEP: u8 = 1;
/// The page is loading again; until the first "ready" report the track waits in `Resume`.
const WAKING: u8 = 2;
static SLEEP: AtomicU8 = AtomicU8::new(AWAKE);

fn engine_eval(app: &AppHandle, js: &str) {
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.eval(js);
    }
}

/// The current track is a file on the PC: it is played by the `local` window, not the
/// YouTube Music page.
pub(crate) fn plays_local(shared: &Shared) -> bool {
    shared.playback.locked().current().is_some_and(Track::is_local)
}

/// A command to the window playing the current track (the language always goes to the
/// engine: it is for its requests).
pub(crate) fn engine_cmd(app: &AppHandle, action: &str, value: &Value) {
    let local = action != "lang" && plays_local(&app.state::<Shared>());
    player_cmd(app, local, action, value);
}

pub(crate) fn player_cmd(app: &AppHandle, local: bool, action: &str, value: &Value) {
    let js = format!("window.__nota && window.__nota.cmd('{action}', {value});");
    if !local {
        engine_eval(app, &js);
    } else if let Some(window) = app.get_webview_window(local::WINDOW) {
        let _ = window.eval(js);
    }
}

pub(crate) fn stop_sources(app: &AppHandle) {
    for local in [false, true] {
        player_cmd(app, local, "stop", &Value::Null);
    }
}

/// The window that should play the current track is not ready yet: commands will not reach it, the
/// track waits in `Resume`.
pub(crate) fn player_dormant(app: &AppHandle) -> bool {
    if plays_local(&app.state::<Shared>()) { !local::ready(app) } else { engine_dormant() }
}

fn mentions_local(value: &Value) -> bool {
    match value {
        Value::String(text) => playback::is_local(text),
        Value::Array(items) => items.iter().any(mentions_local),
        Value::Object(fields) => fields.values().any(mentions_local),
        _ => false,
    }
}

pub(crate) async fn engine_call(app: &AppHandle, method: &str, args: Vec<Value>) -> Result<Value, String> {
    if service::is_spotify(&app.state::<Shared>()) {
        return spotify::catalog(app, method, &args).await;
    }
    const METHODS: [&str; 20] = [
        "page", "search", "moods", "suggestions", "radio", "track", "artistSongs", "audioVersion", "library", "releases", "stats", "rating", "rate", "lyrics", "playlists", "playlistAdd", "playlistCreate", "artistReleases", "librarySave", "home",
    ];
    if !METHODS.contains(&method) {
        return Err(tr("невідомий запит").into());
    }
    // The id of a local file must not go to YouTube, no matter who passed it here.
    if args.iter().any(mentions_local) {
        return Err(tr("Це локальний файл – у YouTube Music його немає").into());
    }
    let shared = app.state::<Shared>();
    wake_engine(app);

    let mut waited = 0;
    loop {
        if service::is_spotify(&shared) {
            return Err(tr("Зараз увімкнено Spotify – перемкнись на YouTube Music").into());
        }
        if shared.engine_down.load(Ordering::Relaxed) {
            return Err(tr("Немає зв'язку з YouTube Music – пробую знову").into());
        }
        let alive = shared.engine_seen.locked().is_some_and(|t| t.elapsed() < Duration::from_secs(8));
        let ready = shared.engine.locked().ready;
        if alive && ready && !engine_dormant() {
            break;
        }
        if waited >= 80 {
            return Err(tr("YouTube Music не відповідає – перевір інтернет або вхід в акаунт").into());
        }
        waited += 1;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    shared.pending.locked().insert(id, tx);
    let args = Value::Array(args);
    engine_eval(app, &format!("window.__nota && window.__nota.rpc({id}, '{method}', {args});"));

    match tokio::time::timeout(Duration::from_secs(40), rx).await {
        Ok(Ok(result)) => result,
        _ => {
            shared.pending.locked().remove(&id);
            Err(tr("YouTube Music не відповів вчасно").into())
        }
    }
}

#[tauri::command]
pub(crate) fn engine_state(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>, state: EngineState) {
    let state = state.sanitized();
    let local = plays_local(&shared);
    if window.label() == local::WINDOW {
        local::seen(&app);
        if local {
            {
                let mut engine = shared.engine.locked();
                *engine = EngineState { ready: engine.ready, logged_in: engine.logged_in, ..state.clone() };
            }
            follow_player(&app, &state);
        }
        return;
    }
    match SLEEP.load(Ordering::Relaxed) {
        // The last report of the page being unloaded right now: it must not wake the
        // engine.
        ASLEEP => return,
        WAKING if state.ready => {
            SLEEP.store(AWAKE, Ordering::Relaxed);
            log::info!("двигун прокинувся");
        }
        _ => {}
    }
    *shared.engine_seen.locked() = Some(Instant::now());
    if state.ready {
        shared.engine_down.store(false, Ordering::Relaxed);
    }
    if state.ready && !shared.engine.locked().ready {
        engine_cmd(&app, "lang", &Value::from(i18n::current()));
    }
    let (was_ready, was_logged_in) = {
        let mut engine = shared.engine.locked();
        let before = (engine.ready, engine.logged_in);
        if local {
            (engine.ready, engine.logged_in) = (state.ready, state.logged_in);
        } else {
            *engine = state.clone();
        }
        before
    };

    if state.logged_in && !was_logged_in {
        if let Some(engine) = app.get_webview_window("engine") {
            if engine.is_visible().unwrap_or(false) {
                hide_engine(&app);
                show_main_window(&app);
            }
        }
        let _ = app.emit("account", true);
    }
    // A file is playing: only readiness and sign-in are needed from the YouTube Music page.
    if local {
        if (was_ready, was_logged_in) != (state.ready, state.logged_in) {
            emit_player(&app);
        }
    } else {
        follow_player(&app, &state);
    }
}

/// Report of the window playing the current track: start, end, error.
fn follow_player(app: &AppHandle, state: &EngineState) {
    follow(app, state);
    if state.ready {
        resume_session(app, false);
    }
}

/// Drives the queue by the state of the player playing the current track (the YouTube Music page, the local
/// files window or the Spotify SDK): started, ended, failed to start.
pub(crate) fn follow(app: &AppHandle, state: &EngineState) {
    let shared = app.state::<Shared>();
    enum Step {
        None,
        Next,
        Skip,
        Failed,
    }
    let hold = shared.resume.locked().as_ref().is_some_and(|r| r.sent && r.paused);
    let (step, lyrics_for, started) = {
        let mut pb = shared.playback.locked();
        let current = pb.current().cloned();
        let mut step = Step::None;
        let mut lyrics_for = None;
        if let Some(track) = current {
            let same = state.video_id == track.video_id;
            if same && !state.ad {
                shared.listening.locked().tick(state.status == "playing", Instant::now());
                if matches!(state.status.as_str(), "playing" | "buffering") {
                    pb.started = true;
                    pb.loading = false;
                    // A vanished file also "buffers" before the error: otherwise a queue of
                    // them would be flipped through endlessly.
                    if state.status == "playing" || !track.is_local() {
                        pb.errors = 0;
                    }
                } else if hold && pb.loading && state.status == "paused" {
                    pb.started = true;
                    pb.loading = false;
                }
                if pb.started && state.status == "ended" {
                    pb.started = false;
                    pb.played();
                    step = Step::Next;
                }
                if state.duration > 0.0 {
                    lyrics_for = Some((track.clone(), state.duration));
                }
            }
            // A file may vanish in the middle of a track too (deleted, disk disconnected).
            let broken = if track.is_local() { same } else { pb.loading && !pb.started };
            if state.status == "error" && broken && pb.failed != track.video_id {
                pb.started = false;
                pb.failed = track.video_id.clone();
                pb.errors += 1;
                step = if pb.errors <= 3 { Step::Skip } else { Step::Failed };
                log::warn!("трек не заграв: «{}» [{:?} {}] – {}", track.title, track.source, track.video_id, state.reason);
            }
        }
        (step, lyrics_for, pb.started)
    };
    if started {
        shared.resume.locked().take();
    }

    if let Some((track, duration)) = lyrics_for {
        request_lyrics(app, &track, duration);
    }
    match step {
        Step::Next if timer::track_ended(app) => {}
        Step::Next | Step::Skip | Step::Failed if listen::guest_hold(app, !matches!(step, Step::Next)) => {}
        Step::Next => advance(app, true),
        Step::Skip => {
            page::notice(app, "playback-error", "skip");
            advance(app, true);
        }
        Step::Failed => {
            page::notice(app, "playback-error", if plays_local(&shared) { "file" } else { "failed" });
            stop_playback(app);
        }
        Step::None => emit_player(app),
    }
    if state.status == "playing" {
        save_session(app, false);
    }
}

/// Engine watchdog: if the YouTube Music page is silent or not ready (Nota started offline, the
/// network went away), it tells the interface "no connection" and reloads the page with ever
/// longer pauses. It also puts the engine to sleep (`sleep_engine`) and leaves a deliberately
/// unloaded page alone.
pub(crate) fn watch_engine(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut bad_since = Some(Instant::now());
        let mut delay = ENGINE_RETRY.0;
        let mut next_reload: Option<Instant> = None;
        let mut idle_since: Option<Instant> = None;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let shared = handle.state::<Shared>();
            // The local files window went silent in the middle of a track (the page crashed): open
            // it again from the same place.
            let local = plays_local(&shared);
            if local && shared.playback.locked().started && !local::ready(&handle) {
                keep_place(&shared, false);
                resume_session(&handle, false);
            }
            local::tidy(&handle, local);
            if SLEEP.load(Ordering::Relaxed) == ASLEEP {
                bad_since = None;
                delay = ENGINE_RETRY.0;
                next_reload = None;
                idle_since = None;
                continue;
            }
            let seen = *shared.engine_seen.locked();
            let healthy = shared.engine.locked().ready && seen.is_some_and(|t| t.elapsed() < ENGINE_STALE);
            if healthy {
                bad_since = None;
                delay = ENGINE_RETRY.0;
                next_reload = None;
                if !may_sleep(&handle) {
                    idle_since = None;
                } else if idle_since.get_or_insert_with(Instant::now).elapsed() >= sleep_after() {
                    idle_since = None;
                    sleep_engine(&handle);
                }
                continue;
            }
            idle_since = None;
            if bad_since.get_or_insert_with(Instant::now).elapsed() < ENGINE_GRACE {
                continue;
            }
            if !shared.engine_down.swap(true, Ordering::Relaxed) {
                log::warn!("YouTube Music не відповідає, перезавантажую двигун");
                emit_player(&handle);
            }
            if next_reload.is_some_and(|at| Instant::now() < at) {
                continue;
            }
            let Some(engine) = handle.get_webview_window("engine") else { continue };
            if engine.is_visible().unwrap_or(false) {
                continue;
            }
            if !local {
                keep_place(&shared, false);
            }
            if let Err(err) = engine.navigate(engine_home()) {
                log::warn!("не вдалося перезавантажити двигун: {err}");
            }
            next_reload = Some(Instant::now() + delay);
            delay = (delay * 2).min(ENGINE_RETRY.1);
        }
    });
}

/// Before reloading or putting the page to sleep: the current track waits in `Resume` from the same
/// position. After sleep it is always paused; a track that has not played yet waits too (otherwise the
/// woken engine does not know it).
fn keep_place(shared: &Shared, sleeping: bool) {
    // The Spotify queue is driven by another window: the YouTube Music page has nothing to
    // do with it.
    if service::is_spotify(shared) {
        return;
    }
    let np = now_playing(shared);
    let mut pb = shared.playback.locked();
    let started = std::mem::take(&mut pb.started);
    if !started && !sleeping {
        return;
    }
    let Some(track) = pb.current() else { return };
    *shared.resume.locked() = Some(Resume { video_id: track.video_id.clone(), start: np.position, paused: sleeping || np.paused, sent: false });
}

fn sleep_after() -> Duration {
    // Only for checks in a debug build: `NOTA_ENGINE_SLEEP=60` – fall asleep after a
    // minute.
    #[cfg(debug_assertions)]
    if let Some(secs) = std::env::var("NOTA_ENGINE_SLEEP").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_secs(secs);
    }
    ENGINE_SLEEP
}

/// Sleep is allowed when nothing plays, all windows are hidden (or the main one is minimised),
/// nobody waits for an engine answer, and Nota is not a "Listen along" guest (a guest follows the
/// host and must be on standby).
fn may_sleep(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    if listen::is_guest(app) || !shared.pending.locked().is_empty() {
        return false;
    }
    if !matches!(now_playing(&shared).status.as_str(), "paused" | "idle") {
        return false;
    }
    ["main", "mini", "engine"].into_iter().all(|label| {
        app.get_webview_window(label)
            .is_none_or(|w| !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false))
    })
}

/// Unloads the YouTube Music page (~130 MB of renderer). about:blank rather than `TrySuspend`: a
/// suspended page stays in memory and needs a hidden controller (and with it `document.hidden`, to
/// which the site reacts itself), while a reload is the already proven path of the watchdog.
pub(crate) fn sleep_engine(app: &AppHandle) {
    let Some(engine) = app.get_webview_window("engine") else { return };
    let shared = app.state::<Shared>();
    keep_place(&shared, true);
    local::close(app);
    SLEEP.store(ASLEEP, Ordering::Relaxed);
    {
        let mut state = shared.engine.locked();
        *state = EngineState { logged_in: state.logged_in, ..Default::default() };
    }
    *shared.engine_seen.locked() = None;
    if let Err(err) = engine.navigate("about:blank".parse().expect("about:blank")) {
        // The page stayed: the next "ready" report brings the engine back, the track waits
        // in `Resume`.
        log::warn!("не вдалося приспати двигун: {err}");
        SLEEP.store(WAKING, Ordering::Relaxed);
        return;
    }
    log::info!("двигун заснув");
    emit_player(app);
}

/// Started in Spotify mode: the YouTube Music page was never even opened.
pub(crate) fn start_asleep() {
    SLEEP.store(ASLEEP, Ordering::Relaxed);
}

/// The page is unloaded and nobody has woken the engine yet.
pub(crate) fn engine_asleep() -> bool {
    SLEEP.load(Ordering::Relaxed) == ASLEEP
}

/// The page is unloaded or still loading after sleep: commands will not reach it.
pub(crate) fn engine_dormant() -> bool {
    SLEEP.load(Ordering::Relaxed) != AWAKE
}

/// Wakes the sleeping engine; a track waiting in `Resume` is started by `resume_session` as soon as the
/// page is ready. In Spotify mode nothing wakes it: the YouTube Music page makes no requests at all.
pub(crate) fn wake_engine(app: &AppHandle) {
    if service::is_spotify(&app.state::<Shared>()) {
        return;
    }
    if SLEEP.compare_exchange(ASLEEP, WAKING, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    log::info!("двигун прокидається");
    #[cfg(windows)]
    media::update(app);
    if let Some(engine) = app.get_webview_window("engine") {
        if let Err(err) = engine.navigate(engine_home()) {
            log::warn!("не вдалося розбудити двигун: {err}");
        }
    }
}

#[tauri::command]
pub(crate) fn engine_media(app: AppHandle, action: String) {
    if matches!(action.as_str(), "next" | "previous" | "toggle") {
        do_control(&app, &action, None);
    }
}

#[tauri::command]
pub(crate) fn engine_reply(shared: State<'_, Shared>, id: u64, ok: bool, data: Value) {
    if let Some(tx) = shared.pending.locked().remove(&id) {
        let result = if ok {
            Ok(data)
        } else {
            Err(data.as_str().unwrap_or(tr("помилка запиту")).chars().take(300).collect())
        };
        let _ = tx.send(result);
    }
}

#[tauri::command]
pub(crate) async fn yt(app: AppHandle, method: String, args: Vec<Value>) -> Result<Value, String> {
    engine_call(&app, &method, args).await
}

pub(crate) fn engine_script(host: &str) -> String {
    include_str!("inject.js")
        .replace("/*__NOTA_API__*/", include_str!("engine_api.js"))
        .replace("__NOTA_HOST__", host)
}

pub(crate) fn engine_home() -> tauri::Url {
    std::env::var("NOTA_URL").ok().and_then(|url| url.parse().ok()).unwrap_or_else(|| HOME_URL.parse().expect("HOME_URL"))
}

/// What the filter of the hidden engine page cuts off (`windows::trim_engine`). `asset` – a request for
/// an image or a font (by request type). Never touched: audio (googlevideo), `/api/stats/*` (YouTube
/// Music history), BotGuard (`jnn-pa`, the source of the PO token), ads and their pixels (`ptracking`,
/// `pagead`) and Tauri's own addresses (`http://*.localhost`).
pub(crate) fn engine_blocks(uri: &str, asset: bool) -> bool {
    let Some(rest) = uri.strip_prefix("https://") else { return false };
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let under = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    const KEEP_DOMAINS: [&str; 6] = ["googlevideo.com", "jnn-pa.googleapis.com", "doubleclick.net", "googlesyndication.com", "googleadservices.com", "googletagservices.com"];
    const KEEP_PATHS: [&str; 3] = ["/api/stats/", "/ptracking", "/pagead/"];
    if KEEP_DOMAINS.iter().any(|d| under(d)) || KEEP_PATHS.iter().any(|p| path.starts_with(p)) {
        return false;
    }
    asset
        || (host == "music.youtube.com" && path.starts_with("/youtubei/v1/log_event"))
        || (host == "play.google.com" && path.starts_with("/log"))
        || under("google-analytics.com")
}

#[cfg(test)]
mod tests {
    use super::{engine_blocks, mentions_local};

    #[test]
    fn local_ids_are_found_at_any_depth() {
        let id = "loc-00112233aabbccdd";
        assert!(mentions_local(&serde_json::json!(id)));
        assert!(mentions_local(&serde_json::json!(["Назва", ["dQw4w9WgXcQ", id]])));
        assert!(mentions_local(&serde_json::json!({ "a": [{ "b": id }] })));
        assert!(!mentions_local(&serde_json::json!(["dQw4w9WgXcQ", "loc-aBcD_12", 5, null, { "all": true }])));
    }

    #[test]
    fn engine_filter_cuts_covers_fonts_and_telemetry() {
        assert!(engine_blocks("https://i.ytimg.com/vi/abc/hqdefault.jpg", true));
        assert!(engine_blocks("https://lh3.googleusercontent.com/x=w544-h544", true));
        assert!(engine_blocks("https://fonts.gstatic.com/s/roboto/v30/a.woff2", true));
        assert!(engine_blocks("https://music.youtube.com/youtubei/v1/log_event?alt=json", false));
        assert!(engine_blocks("https://play.google.com/log?format=json&hasfast=true", false));
        assert!(engine_blocks("https://www.google-analytics.com/g/collect?v=2", false));
    }

    #[test]
    fn engine_filter_keeps_audio_history_attestation_and_ads() {
        assert!(!engine_blocks("https://rr3---sn-abc.googlevideo.com/videoplayback?itag=251", false));
        assert!(!engine_blocks("https://music.youtube.com/api/stats/playback?docid=x", true));
        assert!(!engine_blocks("https://music.youtube.com/api/stats/watchtime?docid=x", true));
        assert!(!engine_blocks("https://jnn-pa.googleapis.com/$rpc/google.internal.waa.v1.Waa/GenerateIT", false));
        assert!(!engine_blocks("https://googleads.g.doubleclick.net/pagead/id", true));
        assert!(!engine_blocks("https://www.youtube.com/ptracking?ei=x", true));
        assert!(!engine_blocks("https://music.youtube.com/youtubei/v1/browse", false));
        assert!(!engine_blocks("http://ipc.localhost/engine_state", true));
    }
}
