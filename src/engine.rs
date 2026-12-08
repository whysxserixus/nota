//! Двигун – схована сторінка music.youtube.com: RPC (`engine_call`), команди, які вона шле, і сторож перезавантаження.

use crate::*;

const HOME_URL: &str = "https://music.youtube.com/";
/// Двигун живий, якщо звітував недавно й готовий. Інакше після `ENGINE_GRACE` – «немає зв'язку» і перезавантаження.
const ENGINE_STALE: Duration = Duration::from_secs(15);
const ENGINE_GRACE: Duration = Duration::from_secs(20);
const ENGINE_RETRY: (Duration, Duration) = (Duration::from_secs(10), Duration::from_secs(300));

fn engine_eval(app: &AppHandle, js: &str) {
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.eval(js);
    }
}

pub(crate) fn engine_cmd(app: &AppHandle, action: &str, value: &Value) {
    engine_eval(app, &format!("window.__nota && window.__nota.cmd('{action}', {value});"));
}

pub(crate) async fn engine_call(app: &AppHandle, method: &str, args: Vec<Value>) -> Result<Value, String> {
    const METHODS: [&str; 17] = [
        "page", "search", "suggestions", "radio", "audioVersion", "library", "releases", "stats", "rating", "rate", "lyrics", "playlists", "playlistAdd", "playlistCreate", "artistReleases", "librarySave", "home",
    ];
    if !METHODS.contains(&method) {
        return Err(tr("невідомий запит").into());
    }
    let shared = app.state::<Shared>();

    let mut waited = 0;
    loop {
        if shared.engine_down.load(Ordering::Relaxed) {
            return Err(tr("Немає зв'язку з YouTube Music – пробую знову").into());
        }
        let alive = shared.engine_seen.locked().is_some_and(|t| t.elapsed() < Duration::from_secs(8));
        let ready = shared.engine.locked().ready;
        if alive && ready {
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
pub(crate) fn engine_state(app: AppHandle, shared: State<'_, Shared>, state: EngineState) {
    let state = state.sanitized();
    *shared.engine_seen.locked() = Some(Instant::now());
    if state.ready {
        shared.engine_down.store(false, Ordering::Relaxed);
    }
    if state.ready && !shared.engine.locked().ready {
        engine_cmd(&app, "lang", &Value::from(i18n::current()));
    }
    let was_logged_in = {
        let mut engine = shared.engine.locked();
        let before = engine.logged_in;
        *engine = state.clone();
        before
    };

    if state.logged_in && !was_logged_in {
        if let Some(engine) = app.get_webview_window("engine") {
            if engine.is_visible().unwrap_or(false) {
                let _ = engine.hide();
                show_main_window(&app);
            }
        }
        let _ = app.emit("account", true);
    }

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
                    pb.errors = 0;
                } else if hold && pb.loading && state.status == "paused" {
                    pb.started = true;
                    pb.loading = false;
                }
                if pb.started && state.status == "ended" {
                    pb.started = false;
                    step = Step::Next;
                }
                if state.duration > 0.0 {
                    lyrics_for = Some((track.clone(), state.duration));
                }
            }
            if state.status == "error" && pb.loading && !pb.started && pb.failed != track.video_id {
                pb.failed = track.video_id.clone();
                pb.errors += 1;
                step = if pb.errors <= 3 { Step::Skip } else { Step::Failed };
            }
        }
        (step, lyrics_for, pb.started)
    };
    if started {
        shared.resume.locked().take();
    }

    if let Some((track, duration)) = lyrics_for {
        request_lyrics(&app, &track, duration);
    }
    match step {
        Step::Next | Step::Skip | Step::Failed if listen::guest_hold(&app, !matches!(step, Step::Next)) => {}
        Step::Next => advance(&app, true),
        Step::Skip => {
            let _ = app.emit("playback-error", "skip");
            advance(&app, true);
        }
        Step::Failed => {
            let _ = app.emit("playback-error", "failed");
            stop_playback(&app);
        }
        Step::None => emit_player(&app),
    }
    if state.ready {
        resume_session(&app, false);
    }
    if state.status == "playing" {
        save_session(&app, false);
    }
}

/// Сторож двигуна: якщо сторінка YouTube Music мовчить або не готова (Nota стартувала офлайн,
/// мережа зникала), каже інтерфейсу «немає зв'язку» й перезавантажує її з дедалі довшою паузою.
pub(crate) fn watch_engine(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut bad_since = Some(Instant::now());
        let mut delay = ENGINE_RETRY.0;
        let mut next_reload: Option<Instant> = None;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let shared = handle.state::<Shared>();
            let seen = *shared.engine_seen.locked();
            let healthy = shared.engine.locked().ready && seen.is_some_and(|t| t.elapsed() < ENGINE_STALE);
            if healthy {
                bad_since = None;
                delay = ENGINE_RETRY.0;
                next_reload = None;
                continue;
            }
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
            let np = now_playing(&shared);
            {
                let mut pb = shared.playback.locked();
                if pb.started {
                    pb.started = false;
                    if let Some(track) = pb.current() {
                        let video_id = track.video_id.clone();
                        *shared.resume.locked() = Some(Resume { video_id, start: np.position, paused: np.paused, sent: false });
                    }
                }
            }
            if let Err(err) = engine.navigate(engine_home()) {
                log::warn!("не вдалося перезавантажити двигун: {err}");
            }
            next_reload = Some(Instant::now() + delay);
            delay = (delay * 2).min(ENGINE_RETRY.1);
        }
    });
}

pub(crate) static VISUALIZER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub(crate) fn engine_levels(app: AppHandle, levels: Vec<f32>) {
    if VISUALIZER.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = app.emit_to("main", "levels", levels);
    }
}

#[tauri::command]
pub(crate) fn visualizer_set(app: AppHandle, on: bool) {
    VISUALIZER.store(on, std::sync::atomic::Ordering::Relaxed);
    engine_cmd(&app, "levels", &Value::from(on));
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
