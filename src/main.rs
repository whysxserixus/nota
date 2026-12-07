#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod discord;
mod files;
mod i18n;
mod lastfm;
mod logs;
mod lyrics;
mod playback;
mod placement;
mod remote;
mod session;
mod stats;
mod update;
#[cfg(windows)]
mod taskbar;

use i18n::{tr, trf};
use playback::{Playback, Track};
use tauri_plugin_autostart::ManagerExt as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::oneshot;

const HOME_URL: &str = "https://music.youtube.com/";
const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&ltmpl=music&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const MINI_W: f64 = 440.0;
const MINI_H: f64 = 148.0;
const MINI_H_EXPANDED: f64 = 560.0;
const LYRICS_CACHE_LIMIT: usize = 200;
/// Пауза перед повтором тексту після помилки: 30 с → 2 хв → 10 хв.
const LYRICS_RETRY: [u64; 3] = [30, 120, 600];
const SESSION_EVERY: Duration = Duration::from_secs(10);
/// Двигун живий, якщо звітував недавно й готовий. Інакше після `ENGINE_GRACE` – «немає зв'язку» і перезавантаження.
const ENGINE_STALE: Duration = Duration::from_secs(15);
const ENGINE_GRACE: Duration = Duration::from_secs(20);
const ENGINE_RETRY: (Duration, Duration) = (Duration::from_secs(10), Duration::from_secs(300));
const LASTFM_RETRY: Duration = Duration::from_secs(10 * 60);

const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows --enable-blink-features=AudioVideoTracks";

/// `lock()`, що переживає отруєння: паніка в одному потоці не кладе весь плеєр.
trait Locked<T> {
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> Locked<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EngineState {
    ready: bool,
    logged_in: bool,
    video_id: String,
    position: f64,
    duration: f64,
    status: String,
    ad: bool,
}

impl EngineState {
    fn sanitized(mut self) -> Self {
        fn num(v: f64) -> f64 {
            if v.is_finite() && v >= 0.0 {
                v.min(86_400.0)
            } else {
                0.0
            }
        }
        if !playback::valid_video_id(&self.video_id) {
            self.video_id.clear();
        }
        self.position = num(self.position);
        self.duration = num(self.duration);
        const KNOWN: [&str; 6] = ["idle", "playing", "paused", "buffering", "ended", "error"];
        if !KNOWN.contains(&self.status.as_str()) {
            self.status = "idle".into();
        }
        self
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct NowPlaying {
    track: Option<Track>,
    index: Option<usize>,
    queue_len: usize,
    position: f64,
    duration: f64,
    paused: bool,
    status: String,
    shuffle: bool,
    repeat: String,
    volume: u32,
    logged_in: bool,
    ready: bool,
    rating: String,
    offline: bool,
}

#[derive(Clone, Serialize)]
struct QueueView {
    tracks: Vec<Track>,
    index: Option<usize>,
}

#[derive(Serialize)]
struct Snapshot {
    player: NowPlaying,
    queue: QueueView,
    lyrics: lyrics::Lyrics,
}

type Reply = oneshot::Sender<Result<Value, String>>;

struct Shared {
    engine: Mutex<EngineState>,
    engine_seen: Mutex<Option<Instant>>,
    engine_down: AtomicBool,
    playback: Mutex<Playback>,
    queue_sent: AtomicU64,
    lyrics: Mutex<lyrics::Lyrics>,
    lyrics_request: Mutex<LyricsRequest>,
    cache: Mutex<HashMap<String, lyrics::Lyrics>>,
    config: Mutex<config::Config>,
    prefs_moves: AtomicU64,
    discord: discord::Handle,
    http: reqwest::Client,
    pending: Mutex<HashMap<u64, Reply>>,
    next_id: AtomicU64,
    rating: Mutex<(String, String)>,
    listening: Mutex<stats::Session>,
    history: stats::History,
    scrobbles: lastfm::Pending,
    session: Option<std::path::PathBuf>,
    session_mark: Mutex<SessionMark>,
    session_seq: AtomicU64,
    session_written: Mutex<(u64, u64)>,
    resume: Mutex<Option<Resume>>,
    window_file: Option<std::path::PathBuf>,
    window_saved: Mutex<placement::Saved>,
    window_moves: AtomicU64,
    audio: Mutex<HashMap<String, Option<Track>>>,
    load_generation: AtomicU64,
}

/// Запит тексту для поточного треку: не дублюємо, а після помилки чекаємо дедалі довше.
#[derive(Default)]
struct LyricsRequest {
    key: String,
    busy: bool,
    failures: usize,
    retry_at: Option<Instant>,
}

/// Що вже записано в session.json / position.json, щоб не писати те саме знову.
#[derive(Default)]
struct SessionMark {
    at: Option<Instant>,
    queue: Option<(u64, Option<usize>)>,
    spot: session::Spot,
}

struct Resume {
    video_id: String,
    start: f64,
    paused: bool,
    sent: bool,
}

fn now_playing(shared: &Shared) -> NowPlaying {
    let engine = shared.engine.locked().clone();
    let pb = shared.playback.locked();
    let track = pb.current().cloned();
    let mut out = NowPlaying {
        index: pb.index,
        queue_len: pb.queue.len(),
        shuffle: pb.shuffle,
        repeat: pb.repeat.clone(),
        volume: pb.volume,
        logged_in: engine.logged_in,
        ready: engine.ready,
        offline: shared.engine_down.load(Ordering::Relaxed),
        paused: true,
        status: "idle".into(),
        ..Default::default()
    };
    if let Some(track) = track {
        let same = engine.video_id == track.video_id;
        out.duration = track.duration;
        if engine.ad {
            out.status = "ad".into();
            out.paused = false;
        } else if same && pb.started {
            out.position = engine.position;
            if engine.duration > 0.0 {
                out.duration = engine.duration;
            }
            out.status = match engine.status.as_str() {
                "playing" | "buffering" | "paused" => engine.status.clone(),
                _ => "paused".into(),
            };
            out.paused = !matches!(engine.status.as_str(), "playing" | "buffering");
        } else if pb.loading {
            out.status = "loading".into();
            out.paused = false;
        } else {
            out.status = "paused".into();
            if let Some(resume) = shared.resume.locked().as_ref().filter(|r| r.video_id == track.video_id) {
                out.position = resume.start;
            }
        }
        let rating = shared.rating.locked();
        if rating.0 == track.video_id {
            out.rating = rating.1.clone();
        }
        out.track = Some(track);
    }
    out
}

fn emit_player(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);

    let (show_status, show_line) = {
        let cfg = shared.config.locked();
        let show = cfg.discord_enabled && !cfg.private_mode;
        (show, show && cfg.discord_lyrics)
    };
    let line = if show_line {
        let lyrics = shared.lyrics.locked();
        let key = np.track.as_ref().map(|t| t.video_id.as_str()).unwrap_or_default();
        if lyrics.status == "synced" && lyrics.key == key {
            lyrics.lines.iter().rev().find(|l| l.t <= np.position + 0.3).map(|l| l.text.trim().to_string()).unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let presence = match (&np.track, np.paused, np.status.as_str()) {
        _ if !show_status => None,
        (Some(track), false, "playing" | "buffering") => Some(discord::Presence {
            title: track.title.clone(),
            artist: lyrics::first_artist(&track.artist),
            album: track.album_name(),
            cover: track.cover.clone(),
            video_id: track.video_id.clone(),
            started_at: discord::now_unix() - np.position.round() as i64,
            duration: np.duration.round() as i64,
            line,
        }),
        _ => None,
    };
    shared.discord.update(presence);
    #[cfg(windows)]
    taskbar::update(app, np.track.is_some(), np.paused, &np.status, np.position, np.duration);
    let _ = app.emit("player-state", &np);
}

/// Повна черга йде в інтерфейс лише тоді, коли змінився її склад. Зміну поточного треку
/// інтерфейс бачить з `player-state` (поле `index`).
fn emit_queue(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let view = {
        let pb = shared.playback.locked();
        (shared.queue_sent.swap(pb.revision, Ordering::Relaxed) != pb.revision).then(|| QueueView {
            tracks: pb.queue.clone(),
            index: pb.index,
        })
    };
    if let Some(view) = view {
        let _ = app.emit("queue", &view);
    }
    save_session(app, true);
}

fn resend_queue(app: &AppHandle) {
    app.state::<Shared>().queue_sent.store(u64::MAX, Ordering::Relaxed);
    emit_queue(app);
}

fn engine_eval(app: &AppHandle, js: &str) {
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.eval(js);
    }
}

fn engine_cmd(app: &AppHandle, action: &str, value: &Value) {
    engine_eval(app, &format!("window.__nota && window.__nota.cmd('{action}', {value});"));
}

fn load_current(app: &AppHandle) {
    app.state::<Shared>().resume.locked().take();
    load_track(app, None);
}

fn load_track(app: &AppHandle, from: Option<(f64, bool)>) {
    let shared = app.state::<Shared>();
    let generation = shared.load_generation.fetch_add(1, Ordering::Relaxed) + 1;
    let id = {
        let mut pb = shared.playback.locked();
        pb.started = false;
        pb.loading = false;
        pb.current().map(|t| t.video_id.clone())
    };
    let Some(id) = id else { return };
    let cached = shared.audio.locked().get(&id).cloned();
    if let Some(song) = cached {
        start_track(app, from, song);
        return;
    }
    emit_player(app);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let song = audio_version(&handle, &id).await;
        let shared = handle.state::<Shared>();
        let current = shared.playback.locked().current().map(|t| t.video_id.clone());
        if shared.load_generation.load(Ordering::Relaxed) != generation || current.as_deref() != Some(id.as_str()) {
            return;
        }
        start_track(&handle, from, song);
    });
}

async fn audio_version(app: &AppHandle, video_id: &str) -> Option<Track> {
    let shared = app.state::<Shared>();
    if let Some(hit) = shared.audio.locked().get(video_id) {
        return hit.clone();
    }
    let call = engine_call(app, "audioVersion", vec![Value::from(video_id)]);
    let value = tokio::time::timeout(Duration::from_secs(8), call).await.ok()?.ok()?;
    let song = serde_json::from_value::<Option<Track>>(value).ok()?.filter(|s| s.video_id != video_id);
    let mut cache = shared.audio.locked();
    if cache.len() > 2000 {
        cache.clear();
    }
    if let Some(song) = &song {
        cache.insert(song.video_id.clone(), None);
    }
    cache.insert(video_id.to_string(), song.clone());
    song
}

fn prefetch_audio_version(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some(id) = shared.playback.locked().upcoming().map(|t| t.video_id.clone()) else { return };
    if shared.audio.locked().contains_key(&id) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        audio_version(&handle, &id).await;
    });
}

fn start_track(app: &AppHandle, mut from: Option<(f64, bool)>, song: Option<Track>) {
    let shared = app.state::<Shared>();
    if let Some(song) = song {
        let new = song.video_id.clone();
        let old = {
            let mut pb = shared.playback.locked();
            let old = pb.current().map(|t| t.video_id.clone()).unwrap_or_default();
            pb.replace_current(song).then_some(old)
        };
        if let Some(old) = old {
            from = from.map(|(_, paused)| (0.0, paused));
            if let Some(resume) = shared.resume.locked().as_mut().filter(|r| r.video_id == old) {
                resume.video_id = new;
                resume.start = 0.0;
            }
        }
    }
    let (track, volume) = {
        let mut pb = shared.playback.locked();
        pb.loading = true;
        pb.failed.clear();
        (pb.current().cloned(), pb.volume)
    };
    let Some(track) = track else { return };
    let continued = from.is_some()
        && shared.listening.locked().progress().is_some_and(|(id, _, _)| id == track.video_id);
    if !continued {
        record_listen(app, Some(track.clone()));
    }
    fetch_rating(app, track.video_id.clone());
    engine_cmd(app, "volume", &Value::from(volume));
    engine_cmd(app, "compressor", &Value::from(shared.config.locked().compressor));
    engine_cmd(app, "eq", &Value::from(shared.config.locked().eq.clone()));
    engine_cmd(app, "crossfade", &Value::from(shared.config.locked().crossfade));
    engine_cmd(app, "levels", &Value::from(VISUALIZER.load(std::sync::atomic::Ordering::Relaxed)));
    engine_cmd(app, "lang", &Value::from(i18n::current()));
    let mut load = serde_json::json!({ "id": track.video_id, "title": track.title, "duration": track.duration });
    if let Some((start, paused)) = from {
        load["start"] = Value::from(start);
        load["paused"] = Value::from(paused);
    }
    engine_cmd(app, "load", &load);

    let fresh = lyrics::Lyrics::with_status(&track.video_id, "loading");
    *shared.lyrics.locked() = fresh.clone();
    let _ = app.emit("lyrics", &fresh);
    request_lyrics(app, &track, track.duration);

    emit_player(app);
    emit_queue(app);
    prefetch_audio_version(app);
}

fn stop_playback(app: &AppHandle) {
    let shared = app.state::<Shared>();
    {
        let mut pb = shared.playback.locked();
        pb.started = false;
        pb.loading = false;
    }
    engine_cmd(app, "pause", &Value::Null);
    record_listen(app, None);
    emit_player(app);
}

fn record_listen(app: &AppHandle, next: Option<Track>) {
    let shared = app.state::<Shared>();
    let started = next.clone();
    let done = {
        let mut session = shared.listening.locked();
        match next {
            Some(track) => session.begin(track, stats::now_unix()),
            None => session.finish(),
        }
    };
    let lastfm_session = {
        let cfg = shared.config.locked();
        if cfg.private_mode { String::new() } else { cfg.lastfm_session.clone() }
    };
    if !lastfm_session.is_empty() {
        if let Some(p) = done.as_ref().filter(|p| lastfm::counts(p.seconds, p.track.duration)) {
            shared.scrobbles.push(lastfm::Scrobble { song: lastfm_song(&p.track), at: p.at });
        }
        let playing = started.as_ref().map(lastfm_song);
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            lastfm_sync(&handle, &lastfm_session, playing).await;
        });
    }
    if let Some(play) = done {
        shared.history.append(play);
        let _ = app.emit("history", ());
    }
}

/// Шле невідправлені скробли й «Зараз слухає». Недійсну сесію (код 9) скидає й каже інтерфейсу.
async fn lastfm_sync(app: &AppHandle, session: &str, playing: Option<lastfm::Song>) {
    let shared = app.state::<Shared>();
    let http = shared.http.clone();
    let mut result = shared.scrobbles.flush(&http, session).await;
    if let (Ok(()), Some(song)) = (&result, playing) {
        result = lastfm::now_playing(&http, session, &song).await;
    }
    let Err(error) = result else { return };
    log::warn!("{}", error.message);
    if !error.invalid_session() {
        return;
    }
    let expired = {
        let mut cfg = shared.config.locked();
        let same = cfg.lastfm_session == session;
        if same {
            cfg.lastfm_user.clear();
            cfg.lastfm_session.clear();
            config::save(app, &cfg);
        }
        same
    };
    if expired {
        let _ = app.emit("lastfm-expired", ());
    }
}

/// Повторює відправку черги скроблів, якщо мережа зникала.
fn retry_scrobbles(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(LASTFM_RETRY).await;
            let shared = handle.state::<Shared>();
            let session = shared.config.locked().lastfm_session.clone();
            if !session.is_empty() && !shared.scrobbles.is_empty() {
                lastfm_sync(&handle, &session, None).await;
            }
        }
    });
}

fn lastfm_song(track: &Track) -> lastfm::Song {
    lastfm::Song {
        artist: lyrics::first_artist(&track.artist),
        title: track.title.clone(),
        album: track.album_name(),
        duration: track.duration.round() as u32,
    }
}

#[tauri::command]
fn lastfm_get(shared: State<'_, Shared>) -> String {
    shared.config.locked().lastfm_user.clone()
}

#[tauri::command]
async fn lastfm_connect(app: AppHandle, shared: State<'_, Shared>) -> Result<String, String> {
    let http = shared.http.clone();
    let token = lastfm::token(&http).await?;
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(lastfm::auth_url(&token)).spawn();
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if let Ok((name, key)) = lastfm::session(&http, &token).await {
            let private = {
                let mut cfg = shared.config.locked();
                cfg.lastfm_user = name.clone();
                cfg.lastfm_session = key.clone();
                config::save(&app, &cfg);
                cfg.private_mode
            };
            let playing = shared.playback.locked().current().map(lastfm_song).filter(|_| !private);
            lastfm_sync(&app, &key, playing).await;
            return Ok(name);
        }
    }
    Err(tr("Не дочекались дозволу на сторінці Last.fm").into())
}

#[tauri::command]
fn lastfm_disconnect(app: AppHandle, shared: State<'_, Shared>) {
    let mut cfg = shared.config.locked();
    cfg.lastfm_user.clear();
    cfg.lastfm_session.clear();
    config::save(&app, &cfg);
}

fn fetch_rating(app: &AppHandle, video_id: String) {
    let shared = app.state::<Shared>();
    if !shared.engine.locked().logged_in || shared.rating.locked().0 == video_id {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(value) = engine_call(&handle, "rating", vec![Value::from(video_id.as_str())]).await else {
            return;
        };
        let status = value.get("status").and_then(Value::as_str).unwrap_or("INDIFFERENT").to_string();
        *handle.state::<Shared>().rating.locked() = (video_id, status);
        emit_player(&handle);
    });
}

fn advance(app: &AppHandle, auto: bool) {
    let shared = app.state::<Shared>();
    let (moved, last_id) = {
        let mut pb = shared.playback.locked();
        let last = pb.current().map(|t| t.video_id.clone()).unwrap_or_default();
        (pb.go_next(auto), last)
    };
    if moved {
        load_current(app);
        return;
    }
    let radio = shared.config.locked().autoplay_radio;
    if !radio || last_id.is_empty() {
        stop_playback(app);
        return;
    }
    {
        let mut pb = shared.playback.locked();
        if pb.radio_pending {
            return;
        }
        pb.radio_pending = true;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = engine_call(&handle, "radio", vec![Value::from(last_id)]).await;
        let shared = handle.state::<Shared>();
        let tracks: Vec<Track> = result
            .ok()
            .and_then(|v| v.get("tracks").cloned())
            .and_then(|v| serde_json::from_value::<Vec<Track>>(v).ok())
            .unwrap_or_default();
        let started = {
            let mut pb = shared.playback.locked();
            pb.radio_pending = false;
            pb.append_and_jump(without_recent(&shared, tracks))
        };
        if started {
            load_current(&handle);
        } else {
            stop_playback(&handle);
        }
    });
}

fn go_previous(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let position = now_playing(&shared).position;
    if position > 4.0 {
        engine_cmd(app, "seek", &Value::from(0.0));
        return;
    }
    let moved = shared.playback.locked().go_previous();
    if moved {
        load_current(app);
    } else {
        engine_cmd(app, "seek", &Value::from(0.0));
    }
}

fn toggle_play(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (has_track, started) = {
        let pb = shared.playback.locked();
        (pb.current().is_some(), pb.started)
    };
    if !has_track {
        return;
    }
    if started {
        engine_cmd(app, "toggle", &Value::Null);
    } else if !resume_session(app, true) {
        load_current(app);
    }
}

fn resume_session(app: &AppHandle, play: bool) -> bool {
    let shared = app.state::<Shared>();
    let current = shared.playback.locked().current().map(|t| t.video_id.clone());
    let ready = shared.engine.locked().ready;
    let from = {
        let mut slot = shared.resume.locked();
        let Some(resume) = slot.as_mut().filter(|r| Some(&r.video_id) == current.as_ref()) else {
            return false;
        };
        if play {
            resume.paused = false;
        }
        if !ready || (resume.sent && !play) {
            return true;
        }
        resume.sent = true;
        (resume.start, resume.paused)
    };
    load_track(app, Some(from));
    true
}

fn save_session(app: &AppHandle, force: bool) {
    write_session(app, force, false);
}

/// Черга й індекс ідуть у session.json лише після зміни; позиція – у маленький position.json.
/// Пише фоновий потік; `now` – на виході, коли чекати нема коли.
fn write_session(app: &AppHandle, force: bool, now: bool) {
    let shared = app.state::<Shared>();
    let Some(path) = shared.session.clone() else { return };
    let pending = shared.resume.locked().as_ref().map(|r| (r.video_id.clone(), r.start));
    let np = now_playing(&shared);
    let current = np.track.as_ref().map(|t| t.video_id.clone()).unwrap_or_default();
    let position = match pending {
        Some((id, start)) if id == current => start,
        _ => np.position,
    };
    let listen = shared.listening.locked().progress().and_then(|(id, at, seconds)| {
        (id == current).then(|| session::Listen { video_id: id.to_string(), at, seconds })
    });
    let spot = session::Spot { video_id: current, position, listen };
    let mut mark = shared.session_mark.locked();
    if !force && mark.at.is_some_and(|at| at.elapsed() < SESSION_EVERY) {
        return;
    }
    let saved = {
        let pb = shared.playback.locked();
        let key = (pb.revision, pb.index);
        (now || mark.queue != Some(key)).then(|| {
            mark.queue = Some(key);
            session::Saved { queue: pb.queue.clone(), index: pb.index, position, listen: spot.listen.clone() }
        })
    };
    if !now && saved.is_none() && mark.spot == spot {
        return;
    }
    mark.at = Some(Instant::now());
    mark.spot = spot.clone();
    drop(mark);
    let seq = shared.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let handle = app.clone();
    let job = move || {
        let shared = handle.state::<Shared>();
        let mut written = shared.session_written.locked();
        if let Some(saved) = saved.filter(|_| seq > written.0) {
            session::save(&path, &saved);
            written.0 = seq;
        }
        if seq > written.1 {
            session::save_spot(&path, &spot);
            written.1 = seq;
        }
    };
    if now {
        job();
    } else {
        tauri::async_runtime::spawn_blocking(job);
    }
}

fn quit_app(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let resume = shared.config.locked().resume != "off";
    if !resume {
        record_listen(app, None);
    }
    write_session(app, true, true);
    save_playback_prefs(app);
    save_window(app);
    app.exit(0);
}

fn restore_session(
    cfg: &config::Config,
    path: Option<&std::path::Path>,
    history: &stats::History,
) -> (Playback, stats::Session, Option<Resume>) {
    let mut playback = Playback::new(cfg.volume, cfg.shuffle, &cfg.repeat);
    let mut listening = stats::Session::default();
    let saved = path.map(session::load).unwrap_or_default();
    if let (Some(track), Some(listen)) = (saved.current(), saved.listen.as_ref()) {
        if listen.video_id == track.video_id {
            listening.resume(track.clone(), listen.at, listen.seconds);
        }
    }
    let start = saved.position;
    let index = saved.index.unwrap_or(0);
    let restored = cfg.resume != "off" && playback.replace(saved.queue, index);
    let resume = restored.then(|| playback.current()).flatten().map(|track| Resume {
        video_id: track.video_id.clone(),
        start,
        paused: cfg.resume != "play",
        sent: false,
    });
    if resume.is_none() {
        if let Some(play) = listening.finish() {
            history.append(play);
        }
    }
    (playback, listening, resume)
}

fn save_playback_prefs(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (volume, shuffle, repeat) = {
        let pb = shared.playback.locked();
        (pb.volume, pb.shuffle, pb.repeat.clone())
    };
    let mut cfg = shared.config.locked();
    cfg.volume = volume;
    cfg.shuffle = shuffle;
    cfg.repeat = repeat;
    config::save(app, &cfg);
}

/// Повзунок гучності шле значення на кожен рух: конфіг пишемо через секунду тиші.
fn save_prefs_later(app: &AppHandle) {
    let generation = app.state::<Shared>().prefs_moves.fetch_add(1, Ordering::Relaxed) + 1;
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if handle.state::<Shared>().prefs_moves.load(Ordering::Relaxed) == generation {
            save_playback_prefs(&handle);
        }
    });
}

fn do_control(app: &AppHandle, action: &str, value: Option<f64>) {
    let shared = app.state::<Shared>();
    let value = value.filter(|v| v.is_finite());
    match action {
        "toggle" => toggle_play(app),
        "pause" => engine_cmd(app, "pause", &Value::Null),
        "next" => advance(app, false),
        "previous" => go_previous(app),
        "seek" => {
            if let Some(v) = value {
                engine_cmd(app, "seek", &Value::from(v.max(0.0)));
            }
        }
        "volume" => {
            let volume = value.unwrap_or(100.0).clamp(0.0, 100.0).round() as u32;
            shared.playback.locked().volume = volume;
            engine_cmd(app, "volume", &Value::from(volume));
            save_prefs_later(app);
            emit_player(app);
        }
        "shuffle" => {
            {
                let mut pb = shared.playback.locked();
                pb.shuffle = !pb.shuffle;
                pb.history.clear();
            }
            save_playback_prefs(app);
            emit_player(app);
        }
        "repeat" => {
            {
                let mut pb = shared.playback.locked();
                pb.repeat = match pb.repeat.as_str() {
                    "off" => "all",
                    "all" => "one",
                    _ => "off",
                }
                .to_string();
            }
            save_playback_prefs(app);
            emit_player(app);
        }
        _ => {}
    }
}

fn request_lyrics(app: &AppHandle, track: &Track, duration: f64) {
    if duration < 1.0 {
        return;
    }
    let shared = app.state::<Shared>();
    let key = track.video_id.as_str();
    if let Some(hit) = shared.cache.locked().get(key) {
        let mut current = shared.lyrics.locked();
        if current.key != key || current.status == "loading" {
            *current = hit.clone();
            drop(current);
            let _ = app.emit("lyrics", hit);
        }
        return;
    }
    {
        let mut request = shared.lyrics_request.locked();
        if request.key != key {
            *request = LyricsRequest { key: key.to_string(), ..Default::default() };
        } else if request.busy || request.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        request.busy = true;
    }
    let key = key.to_string();
    let query = lyrics::Query {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album_name(),
        duration,
    };
    let http = shared.http.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = fetch_lyrics(&handle, &http, &key, &query).await;
        let shared = handle.state::<Shared>();
        {
            let mut request = shared.lyrics_request.locked();
            if request.key == key {
                request.busy = false;
                if found.status == "error" {
                    let wait = LYRICS_RETRY[request.failures.min(LYRICS_RETRY.len() - 1)];
                    request.failures += 1;
                    request.retry_at = Some(Instant::now() + Duration::from_secs(wait));
                }
            }
        }
        if found.status != "error" {
            let mut cache = shared.cache.locked();
            if cache.len() >= LYRICS_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(key, found.clone());
        }
        publish_lyrics(&handle, found);
    });
}

fn publish_lyrics(app: &AppHandle, found: lyrics::Lyrics) {
    let shared = app.state::<Shared>();
    let mut current = shared.lyrics.locked();
    if current.key == found.key {
        *current = found;
        let _ = app.emit("lyrics", &*current);
    }
}

/// Рядковий текст (YouTube Music / LRCLIB) показуємо, щойно він є; пословний з BetterLyrics
/// приходить окремим оновленням і заміняє його.
async fn fetch_lyrics(app: &AppHandle, http: &reqwest::Client, key: &str, query: &lyrics::Query) -> lyrics::Lyrics {
    use futures_util::future::{select, Either};
    let ytm = Box::pin(async {
        let call = engine_call(app, "lyrics", vec![Value::from(key)]);
        match tokio::time::timeout(Duration::from_secs(15), call).await {
            Ok(Ok(value)) => lyrics::parse_ytm(value),
            _ => None,
        }
    });
    let lrclib = Box::pin(lyrics::fetch(http, key, query));
    let lines = Box::pin(async move {
        match select(ytm, lrclib).await {
            Either::Left((ytm, lrclib)) => match ytm.as_ref().and_then(|y| y.synced(key)) {
                Some(found) => found,
                None => lyrics::combine(key, ytm.as_ref(), lrclib.await),
            },
            Either::Right((lrclib, ytm)) => lyrics::combine(key, ytm.await.as_ref(), lrclib),
        }
    });
    let words = Box::pin(lyrics::better(http, key, query));
    match select(words, lines).await {
        Either::Left((Some(words), _)) => words,
        Either::Left((None, lines)) => lines.await,
        Either::Right((lines, words)) => {
            if !lines.lines.is_empty() || !lines.plain.is_empty() {
                publish_lyrics(app, lines.clone());
            }
            words.await.unwrap_or(lines)
        }
    }
}

#[tauri::command]
async fn translate_lyrics(shared: State<'_, Shared>, lines: Vec<String>) -> Result<Value, String> {
    let http = shared.http.clone();
    lyrics::translate(&http, &lines).await
}

async fn engine_call(app: &AppHandle, method: &str, args: Vec<Value>) -> Result<Value, String> {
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
fn engine_state(app: AppHandle, shared: State<'_, Shared>, state: EngineState) {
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
fn watch_engine(app: &AppHandle) {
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

static VISUALIZER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn engine_levels(app: AppHandle, levels: Vec<f32>) {
    if VISUALIZER.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = app.emit_to("main", "levels", levels);
    }
}

#[tauri::command]
fn visualizer_set(app: AppHandle, on: bool) {
    VISUALIZER.store(on, std::sync::atomic::Ordering::Relaxed);
    engine_cmd(&app, "levels", &Value::from(on));
}

#[tauri::command]
fn privacy_get(shared: State<'_, Shared>) -> Value {
    privacy_state(&shared.config.locked())
}

fn privacy_state(cfg: &config::Config) -> Value {
    serde_json::json!({ "discord": cfg.discord_enabled, "lyrics": cfg.discord_lyrics, "private": cfg.private_mode })
}

#[tauri::command]
fn privacy_set(app: AppHandle, shared: State<'_, Shared>, key: String, on: bool) -> Result<Value, String> {
    let state = {
        let mut cfg = shared.config.locked();
        match key.as_str() {
            "discord" => cfg.discord_enabled = on,
            "lyrics" => cfg.discord_lyrics = on,
            "private" => cfg.private_mode = on,
            _ => return Err(trf("невідоме налаштування: {key}", &[("key", &key)])),
        }
        config::save(&app, &cfg);
        privacy_state(&cfg)
    };
    emit_player(&app);
    let _ = app.emit("privacy", &state);
    Ok(state)
}

#[tauri::command]
fn sound_get(shared: State<'_, Shared>) -> Value {
    let cfg = shared.config.locked();
    serde_json::json!({ "compressor": cfg.compressor, "eq": cfg.eq, "crossfade": cfg.crossfade })
}

#[tauri::command]
fn crossfade_set(app: AppHandle, shared: State<'_, Shared>, seconds: u32) -> Result<(), String> {
    if seconds > 12 {
        return Err(tr("завелика тривалість переходу").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.crossfade = seconds;
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "crossfade", &Value::from(seconds));
    Ok(())
}

#[tauri::command]
fn compressor_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    {
        let mut cfg = shared.config.locked();
        cfg.compressor = on;
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "compressor", &Value::from(on));
}

#[tauri::command]
fn eq_set(app: AppHandle, shared: State<'_, Shared>, preset: String) -> Result<(), String> {
    if !matches!(preset.as_str(), "off" | "bass" | "vocal") {
        return Err(tr("невідомий пресет").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.eq = preset.clone();
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "eq", &Value::from(preset));
    Ok(())
}

#[tauri::command]
fn engine_media(app: AppHandle, action: String) {
    if matches!(action.as_str(), "next" | "previous" | "toggle") {
        do_control(&app, &action, None);
    }
}

#[tauri::command]
fn engine_reply(shared: State<'_, Shared>, id: u64, ok: bool, data: Value) {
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
async fn yt(app: AppHandle, method: String, args: Vec<Value>) -> Result<Value, String> {
    engine_call(&app, &method, args).await
}

#[tauri::command]
fn play_tracks(app: AppHandle, shared: State<'_, Shared>, tracks: Vec<Track>, start: usize) {
    let ok = shared.playback.locked().replace(tracks, start);
    if ok {
        load_current(&app);
    }
}

#[derive(Serialize)]
struct Added {
    added: usize,
    full: bool,
}

/// Додає скільки влазить у чергу й чесно каже, скільки саме.
#[tauri::command]
fn queue_add(app: AppHandle, shared: State<'_, Shared>, tracks: Vec<Track>, next: bool) -> Added {
    let (start_now, result) = {
        let mut pb = shared.playback.locked();
        let was_empty = pb.current().is_none();
        let added = pb.add(tracks, next);
        (was_empty && pb.index.is_some(), Added { added, full: pb.is_full() })
    };
    if start_now {
        load_current(&app);
    } else if result.added > 0 {
        emit_queue(&app);
        emit_player(&app);
    }
    result
}

pub(crate) fn party_state(app: &AppHandle) -> Value {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);
    let pb = shared.playback.locked();
    let brief = |t: &Track| serde_json::json!({ "title": t.title, "artist": t.artist, "cover": t.cover });
    let upcoming: Vec<Value> = match pb.index {
        Some(i) => pb.queue.iter().skip(i + 1).take(10).map(brief).collect(),
        None => Vec::new(),
    };
    serde_json::json!({
        "track": np.track.as_ref().map(brief),
        "paused": np.paused,
        "upcoming": upcoming,
    })
}

pub(crate) fn party_add(app: &AppHandle, track: Value) -> Result<(), String> {
    let track: Track = serde_json::from_value(track).map_err(|_| tr("не той трек").to_string())?;
    if !playback::valid_video_id(&track.video_id) || track.video_id.is_empty() {
        return Err(tr("не той трек").into());
    }
    let title = format!("{} – {}", track.title, track.artist);
    if queue_add(app.clone(), app.state(), vec![track], false).added == 0 {
        return Err(tr("Черга заповнена").into());
    }
    let _ = app.emit_to("main", "party-added", title);
    Ok(())
}

#[tauri::command]
fn party_start(shared: State<'_, Shared>) -> Result<RemoteInfo, String> {
    let port = shared.config.locked().remote_port;
    if port == 0 {
        return Err(tr("Сервер пульта вимкнено (remote_port = 0 у config.json)").into());
    }
    let address = remote::lan_address().ok_or(tr("ПК не в мережі"))?;
    let key = remote::party_start();
    let url = format!("http://{address}:{port}/party?k={key}");
    Ok(RemoteInfo { enabled: true, qr_svg: remote::qr_svg(&url).unwrap_or_default(), url, addresses: Vec::new() })
}

#[tauri::command]
fn party_stop() {
    remote::party_stop();
}

#[tauri::command]
fn party_active() -> bool {
    remote::party_key().is_some()
}

#[tauri::command]
async fn image_bytes(url: String) -> Result<tauri::ipc::Response, String> {
    let parsed = reqwest::Url::parse(&url).map_err(|_| tr("погане посилання").to_string())?;
    let host = parsed.host_str().unwrap_or_default().to_string();
    let allowed = ["googleusercontent.com", "ytimg.com", "ggpht.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    if parsed.scheme() != "https" || !allowed {
        return Err(tr("не та адреса").into());
    }
    const LIMIT: usize = 8_000_000;
    let too_big = || tr("завелика картинка").to_string();
    let mut response = lyrics::client().get(parsed).send().await.map_err(|e| e.to_string())?;
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(too_big());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn save_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(tr("порожня картинка").into());
    };
    let name: String = request
        .headers()
        .get("name")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("nota")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(60)
        .collect();
    let dir = app.path().picture_dir().map_err(|e| e.to_string())?.join("Nota");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.png", if name.is_empty() { "nota" } else { &name }));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", file.display())).spawn();
    Ok(file.display().to_string())
}

/// Індекс з інтерфейсу міг застаріти (чергу змінили з пульта чи радіо): за ним має стояти той самий трек.
fn same_slot(pb: &Playback, index: usize, video_id: &str) -> bool {
    pb.queue.get(index).is_some_and(|t| t.video_id == video_id)
}

fn stale_queue(app: &AppHandle) -> Result<(), String> {
    resend_queue(app);
    Err(tr("Черга змінилась – спробуй ще раз").into())
}

#[tauri::command]
fn queue_play(app: AppHandle, shared: State<'_, Shared>, index: usize, video_id: String) -> Result<(), String> {
    let jumped = {
        let mut pb = shared.playback.locked();
        if !same_slot(&pb, index, &video_id) {
            drop(pb);
            return stale_queue(&app);
        }
        pb.jump(index)
    };
    if jumped {
        load_current(&app);
    }
    Ok(())
}

#[tauri::command]
fn queue_remove(app: AppHandle, shared: State<'_, Shared>, index: usize, video_id: String) -> Result<(), String> {
    let (removed_current, has_current) = {
        let mut pb = shared.playback.locked();
        if !same_slot(&pb, index, &video_id) {
            drop(pb);
            return stale_queue(&app);
        }
        (pb.remove(index), pb.current().is_some())
    };
    if removed_current {
        if has_current {
            load_current(&app);
        } else {
            engine_cmd(&app, "stop", &Value::Null);
        }
    }
    emit_queue(&app);
    emit_player(&app);
    Ok(())
}

#[tauri::command]
fn queue_move(app: AppHandle, shared: State<'_, Shared>, from: usize, to: usize) {
    if shared.playback.locked().move_track(from, to) {
        emit_queue(&app);
        emit_player(&app);
    }
}

/// Читання статистики – у фоновому потоці: перший раз розбирає history.jsonl, далі – кеш у пам'яті.
async fn read_history<R: Send + 'static>(app: &AppHandle, read: impl FnOnce(&[stats::Play]) -> R + Send + 'static) -> Result<R, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || handle.state::<Shared>().history.read(read)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn recent_ids(app: AppHandle, hours: u32) -> Result<Vec<String>, String> {
    read_history(&app, move |plays| recent_set(plays, hours).into_iter().collect()).await
}

fn recent_set(plays: &[stats::Play], hours: u32) -> std::collections::HashSet<String> {
    let since = stats::now_unix() - i64::from(hours) * 3600;
    plays.iter().filter(|p| p.at >= since).map(|p| p.track.video_id.clone()).collect()
}

fn without_recent(shared: &Shared, tracks: Vec<Track>) -> Vec<Track> {
    let recent = shared.history.read(|plays| recent_set(plays, 3));
    let fresh: Vec<Track> = tracks.iter().filter(|t| !recent.contains(&t.video_id)).cloned().collect();
    if fresh.len() >= 5 { fresh } else { tracks }
}

#[tauri::command]
fn queue_clear(app: AppHandle, shared: State<'_, Shared>) {
    shared.playback.locked().keep_only_current();
    emit_queue(&app);
    emit_player(&app);
}

#[tauri::command]
fn control(app: AppHandle, action: String, value: Option<f64>) {
    do_control(&app, &action, value);
}

#[tauri::command]
fn get_snapshot(shared: State<'_, Shared>) -> Snapshot {
    let queue = {
        let pb = shared.playback.locked();
        QueueView {
            tracks: pb.queue.clone(),
            index: pb.index,
        }
    };
    Snapshot {
        player: now_playing(&shared),
        queue,
        lyrics: shared.lyrics.locked().clone(),
    }
}

#[tauri::command]
fn open_login(app: AppHandle, shared: State<'_, Shared>) {
    let logged_in = shared.engine.locked().logged_in;
    if let Some(engine) = app.get_webview_window("engine") {
        if !logged_in {
            let _ = engine.eval(format!("location.href = '{LOGIN_URL}';"));
        }
        let _ = engine.show();
        let _ = engine.set_focus();
    }
}

#[tauri::command]
fn toggle_mini_player(app: AppHandle) {
    toggle_mini(&app);
}

#[tauri::command]
fn mini_set_expanded(window: WebviewWindow, expanded: bool) {
    let target = if expanded { MINI_H_EXPANDED } else { MINI_H };
    let scale = window.scale_factor().unwrap_or(1.0);
    let before = (window.outer_position(), window.outer_size());
    let _ = window.set_size(LogicalSize::new(MINI_W, target));
    if let (Ok(pos), Ok(size)) = before {
        let delta = (target * scale).round() as i32 - size.height as i32;
        let top = window
            .current_monitor()
            .ok()
            .flatten()
            .map(|m| m.position().y)
            .unwrap_or(0);
        let y = (pos.y - delta).max(top);
        let _ = window.set_position(PhysicalPosition::new(pos.x, y));
    }
}

#[tauri::command]
fn mini_hide(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
fn pair_answer(id: u64, allow: bool) {
    remote::answer(id, allow);
}

#[tauri::command]
fn remote_devices(app: AppHandle) -> Value {
    remote::devices(&app)
}

/// Без `id` – відключити всі спарені пристрої.
#[tauri::command]
fn remote_forget(app: AppHandle, id: Option<String>) {
    remote::forget(&app, id.as_deref());
}

#[tauri::command]
fn show_main(app: AppHandle) {
    show_main_window(&app);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteInfo {
    enabled: bool,
    url: String,
    qr_svg: String,
    /// Усі приватні адреси ПК у LAN, найкраща першою.
    addresses: Vec<String>,
}

/// QR-код з одноразовим ключем запрошення; `address` – вибрана користувачем адреса з `addresses`.
#[tauri::command]
fn remote_info(shared: State<'_, Shared>, address: Option<String>) -> RemoteInfo {
    let port = shared.config.locked().remote_port;
    let addresses = remote::lan_addresses();
    let chosen = address
        .and_then(|a| a.parse().ok())
        .filter(|a| addresses.contains(a))
        .or_else(|| addresses.first().copied());
    let (true, Some(address)) = (port != 0, chosen) else {
        return RemoteInfo { enabled: false, url: String::new(), qr_svg: String::new(), addresses: Vec::new() };
    };
    let url = format!("http://{address}:{port}/?t={}", remote::invite());
    RemoteInfo {
        enabled: true,
        qr_svg: remote::qr_svg(&url).unwrap_or_default(),
        url,
        addresses: addresses.iter().map(ToString::to_string).collect(),
    }
}

fn arg<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null)).map_err(|err| format!("{name}: {err}"))
}

async fn remote_invoke(app: &AppHandle, command: &str, args: Value) -> Result<Value, String> {
    match command {
        "yt" => yt(app.clone(), arg(&args, "method")?, arg(&args, "args")?).await,
        "play_tracks" => {
            play_tracks(app.clone(), app.state(), arg(&args, "tracks")?, arg(&args, "start")?);
            Ok(Value::Null)
        }
        "queue_add" => serde_json::to_value(queue_add(app.clone(), app.state(), arg(&args, "tracks")?, arg(&args, "next")?))
            .map_err(|err| err.to_string()),
        "queue_play" => queue_play(app.clone(), app.state(), arg(&args, "index")?, arg(&args, "videoId")?).map(|_| Value::Null),
        "queue_remove" => queue_remove(app.clone(), app.state(), arg(&args, "index")?, arg(&args, "videoId")?).map(|_| Value::Null),
        "queue_move" => {
            queue_move(app.clone(), app.state(), arg(&args, "from")?, arg(&args, "to")?);
            Ok(Value::Null)
        }
        "recent_ids" => serde_json::to_value(recent_ids(app.clone(), arg(&args, "hours")?).await?).map_err(|e| e.to_string()),
        "crossfade_set" => crossfade_set(app.clone(), app.state(), arg(&args, "seconds")?).map(|_| Value::Null),
        "queue_clear" => {
            queue_clear(app.clone(), app.state());
            Ok(Value::Null)
        }
        "control" => {
            do_control(app, &arg::<String>(&args, "action")?, arg(&args, "value")?);
            Ok(Value::Null)
        }
        "get_snapshot" => serde_json::to_value(get_snapshot(app.state())).map_err(|err| err.to_string()),
        "sound_get" => Ok(sound_get(app.state())),
        "compressor_set" => {
            compressor_set(app.clone(), app.state(), arg(&args, "on")?);
            Ok(Value::Null)
        }
        "eq_set" => eq_set(app.clone(), app.state(), arg(&args, "preset")?).map(|_| Value::Null),
        "rate" => {
            rate(app.clone(), arg(&args, "videoId")?, arg(&args, "status")?).await?;
            Ok(Value::Null)
        }
        "listening_stats" => serde_json::to_value(listening_stats(app.clone(), arg(&args, "days")?, arg(&args, "offsetMinutes")?).await?)
            .map_err(|err| err.to_string()),
        "recent_tracks" => serde_json::to_value(recent_tracks(app.clone(), arg(&args, "limit")?).await?).map_err(|err| err.to_string()),
        "wrapped" => serde_json::to_value(wrapped(app.clone(), arg(&args, "from")?, arg(&args, "to")?, arg(&args, "offsetMinutes")?).await?)
            .map_err(|err| err.to_string()),
        "translate_lyrics" => {
            let http = app.state::<Shared>().http.clone();
            lyrics::translate(&http, &arg::<Vec<String>>(&args, "lines")?).await
        }
        "sync_plays" => {
            let incoming: Vec<stats::Play> = arg(&args, "plays")?;
            let since: i64 = arg(&args, "since")?;
            if !app.state::<Shared>().history.available() {
                return Err(tr("журнал статистики недоступний").into());
            }
            let handle = app.clone();
            let plays = tauri::async_runtime::spawn_blocking(move || handle.state::<Shared>().history.merge(incoming))
                .await
                .map_err(|err| err.to_string())?;
            let _ = app.emit("history", ());
            let cursor = plays.iter().map(|p| p.at).max().unwrap_or(since);
            let fresh: Vec<&stats::Play> = plays.iter().filter(|p| p.at > since).collect();
            Ok(serde_json::json!({ "plays": fresh, "cursor": cursor }))
        }
        "play_from" => {
            let tracks: Vec<Track> = arg(&args, "tracks")?;
            let start: usize = arg(&args, "start")?;
            let position: f64 = arg::<f64>(&args, "position")?.max(0.0);
            if app.state::<Shared>().playback.locked().replace(tracks, start) {
                app.state::<Shared>().resume.locked().take();
                load_track(app, Some((position, false)));
            }
            Ok(Value::Null)
        }
        "language_get" => Ok(language_get(app.state())),
        "language_set" => language_set(app.clone(), app.state(), arg(&args, "lang")?).map(|_| Value::Null),
        _ => Err(tr("ця дія доступна лише на ПК").into()),
    }
}

#[tauri::command]
async fn rate(app: AppHandle, video_id: String, status: String) -> Result<(), String> {
    if video_id.is_empty() || !playback::valid_video_id(&video_id) {
        return Err(tr("невідомий трек").into());
    }
    if !matches!(status.as_str(), "LIKE" | "DISLIKE" | "INDIFFERENT") {
        return Err(tr("невідома оцінка").into());
    }
    let previous = {
        let shared = app.state::<Shared>();
        let mut rating = shared.rating.locked();
        std::mem::replace(&mut *rating, (video_id.clone(), status.clone()))
    };
    emit_player(&app);
    let result = engine_call(&app, "rate", vec![Value::from(video_id), Value::from(status)]).await;
    if let Err(err) = result {
        *app.state::<Shared>().rating.locked() = previous;
        emit_player(&app);
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
async fn mix_seeds(app: AppHandle) -> Result<stats::MixSeeds, String> {
    read_history(&app, |plays| stats::mix_seeds(plays, stats::now_unix())).await
}

#[tauri::command]
async fn wrapped(app: AppHandle, from: i64, to: i64, offset_minutes: i32) -> Result<stats::Wrapped, String> {
    read_history(&app, move |plays| stats::wrapped(plays, from, to, -i64::from(offset_minutes) * 60)).await
}

#[tauri::command]
async fn listening_stats(app: AppHandle, days: u32, offset_minutes: i32) -> Result<stats::Summary, String> {
    let from = if days == 0 { 0 } else { stats::now_unix() - i64::from(days) * 86_400 };
    read_history(&app, move |plays| stats::summarize(plays, from, -i64::from(offset_minutes) * 60)).await
}

#[tauri::command]
async fn recent_tracks(app: AppHandle, limit: usize) -> Result<Vec<Track>, String> {
    read_history(&app, move |plays| stats::recent(plays, limit.min(50))).await
}

#[tauri::command]
fn autostart_get(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|err| trf("не вдалося змінити автозапуск: {err}", &[("err", &err)]))?;
    Ok(launcher.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
fn resume_get(shared: State<'_, Shared>) -> String {
    shared.config.locked().resume.clone()
}

#[tauri::command]
fn resume_set(app: AppHandle, shared: State<'_, Shared>, mode: String) -> Result<(), String> {
    if !matches!(mode.as_str(), "paused" | "play" | "off") {
        return Err(tr("невідомий режим").into());
    }
    let mut cfg = shared.config.locked();
    cfg.resume = mode;
    config::save(&app, &cfg);
    Ok(())
}

#[tauri::command]
fn language_get(shared: State<'_, Shared>) -> Value {
    let selected = shared.config.locked().language.clone();
    serde_json::json!({ "effective": i18n::effective(&selected), "selected": selected })
}

#[tauri::command]
fn language_set(app: AppHandle, shared: State<'_, Shared>, lang: String) -> Result<(), String> {
    if !i18n::valid(&lang) {
        return Err(tr("невідома мова").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.language = lang.clone();
        config::save(&app, &cfg);
    }
    let code = i18n::set(&lang);
    if let Some(tray) = app.tray_by_id("nota-tray") {
        match tray_menu(&app) {
            Ok(menu) => {
                let _ = tray.set_menu(Some(menu));
            }
            Err(err) => log::warn!("меню трея: {err}"),
        }
    }
    #[cfg(windows)]
    taskbar::refresh(&app);
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.set_title(tr("Nota – вхід у YouTube Music"));
    }
    if let Some(mini) = app.get_webview_window("mini") {
        let _ = mini.set_title(tr("Nota – міні-плеєр"));
    }
    engine_cmd(&app, "lang", &Value::from(code));
    let _ = app.emit("language", code);
    Ok(())
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

fn toggle_mini(app: &AppHandle) {
    let Some(mini) = app.get_webview_window("mini") else {
        return;
    };
    if mini.is_visible().unwrap_or(false) {
        let _ = mini.hide();
    } else {
        let _ = mini.show();
        let _ = mini.set_focus();
    }
}

fn register_hotkeys(app: &AppHandle, keys: &config::Hotkeys) {
    let bindings: [(&str, &'static str); 5] = [
        (keys.play_pause.as_str(), "toggle"),
        (keys.next.as_str(), "next"),
        (keys.previous.as_str(), "previous"),
        (keys.mini_player.as_str(), "mini"),
        (keys.show_window.as_str(), "show"),
    ];
    for (combo, action) in bindings {
        let combo = combo.trim();
        if combo.is_empty() {
            continue;
        }
        let result = app.global_shortcut().on_shortcut(combo, move |app, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            match action {
                "mini" => toggle_mini(app),
                "show" => show_main_window(app),
                other => do_control(app, other, None),
            }
        });
        if let Err(err) = result {
            log::warn!("гаряча клавіша {combo} не зареєстрована: {err}");
        }
    }
}

fn engine_script(host: &str) -> String {
    include_str!("inject.js")
        .replace("/*__NOTA_API__*/", include_str!("engine_api.js"))
        .replace("__NOTA_HOST__", host)
}

const MINIMIZED_ARG: &str = "--minimized";

const MAIN_SIZE: placement::Sizes = placement::Sizes { default: (1240.0, 800.0), min: (400.0, 560.0) };

fn build_main_window(app: &AppHandle) -> tauri::Result<()> {
    let minimized = std::env::args().any(|arg| arg == MINIMIZED_ARG);
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Nota")
        .inner_size(MAIN_SIZE.default.0, MAIN_SIZE.default.1)
        .min_inner_size(MAIN_SIZE.min.0, MAIN_SIZE.min.1)
        .center()
        .visible(false)
        .theme(Some(tauri::Theme::Dark))
        .additional_browser_args(BROWSER_ARGS)
        .build()?;
    let shared = app.state::<Shared>();
    let wanted = shared.config.locked().window_monitor.clone();
    place_main(&window, &wanted);
    if shared.window_saved.locked().maximized {
        let _ = window.maximize();
    }
    if !minimized {
        let _ = window.show();
    }
    #[cfg(windows)]
    taskbar::init(&window);
    Ok(())
}

fn screens(window: &WebviewWindow) -> Vec<placement::Screen> {
    let primary = window.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let area = m.work_area();
            let name = m.name().cloned().unwrap_or_default();
            placement::Screen {
                primary: primary.as_ref() == Some(&name),
                name,
                area: placement::Rect { x: area.position.x, y: area.position.y, w: area.size.width, h: area.size.height },
                scale: m.scale_factor(),
            }
        })
        .collect()
}

fn place_main(window: &WebviewWindow, wanted: &str) {
    let saved = window.state::<Shared>().window_saved.locked().rect;
    if let Some(rect) = placement::choose(saved, &screens(window), wanted, MAIN_SIZE) {
        let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
        let _ = window.set_size(PhysicalSize::new(rect.w, rect.h));
    }
}

fn remember_main(window: &Window) {
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let shared = window.state::<Shared>();
    let maximized = window.is_maximized().unwrap_or(false);
    {
        let mut saved = shared.window_saved.locked();
        saved.maximized = maximized;
        if !maximized {
            if let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
                saved.rect = Some(placement::Rect { x: pos.x, y: pos.y, w: size.width, h: size.height });
            }
        }
    }
    let generation = shared.window_moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = window.app_handle().clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        if app.state::<Shared>().window_moves.load(Ordering::Relaxed) == generation {
            save_window(&app);
        }
    });
}

fn save_window(app: &AppHandle) {
    let shared = app.state::<Shared>();
    if let Some(path) = &shared.window_file {
        let saved = shared.window_saved.locked().clone();
        placement::save(path, &saved);
    }
}

#[derive(Serialize)]
struct MonitorInfo {
    id: String,
    label: String,
    primary: bool,
}

#[derive(Serialize)]
struct MonitorsView {
    selected: String,
    monitors: Vec<MonitorInfo>,
}

#[tauri::command]
fn monitors_get(window: WebviewWindow, shared: State<'_, Shared>) -> MonitorsView {
    let primary = window.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    let monitors = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let id = m.name().cloned().unwrap_or_default();
            let digits: String = id.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
            let number = if digits.is_empty() { (i + 1).to_string() } else { digits };
            let size = m.size();
            MonitorInfo {
                label: trf("Монітор {number} · {size}", &[("number", &number), ("size", &format!("{}×{}", size.width, size.height))]),
                primary: primary.as_ref() == Some(&id),
                id,
            }
        })
        .collect();
    MonitorsView { selected: shared.config.locked().window_monitor.clone(), monitors }
}

#[tauri::command]
fn monitor_set(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>, id: String) {
    {
        let mut cfg = shared.config.locked();
        cfg.window_monitor = id.clone();
        config::save(&app, &cfg);
    }
    if id.is_empty() {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        let _ = window.unmaximize();
    }
    place_main(&window, &id);
    if maximized {
        let _ = window.maximize();
    }
}

fn engine_home() -> tauri::Url {
    std::env::var("NOTA_URL").ok().and_then(|url| url.parse().ok()).unwrap_or_else(|| HOME_URL.parse().expect("HOME_URL"))
}

fn build_engine_window(app: &AppHandle, cfg: &config::Config) -> tauri::Result<()> {
    let url = engine_home();
    let host = url.host_str().unwrap_or("music.youtube.com").to_string();

    let mut builder = WebviewWindowBuilder::new(app, "engine", WebviewUrl::External(url))
        .title(tr("Nota – вхід у YouTube Music"))
        .inner_size(1100.0, 760.0)
        .center()
        .visible(false)
        .skip_taskbar(false)
        .additional_browser_args(BROWSER_ARGS)
        .initialization_script(engine_script(&host));
    if !cfg.user_agent.trim().is_empty() {
        builder = builder.user_agent(cfg.user_agent.trim());
    }
    builder.build()?;
    Ok(())
}

fn build_mini_window(app: &AppHandle, cfg: &config::Config) -> tauri::Result<()> {
    let mini = WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("mini.html".into()))
        .title(tr("Nota – міні-плеєр"))
        .inner_size(MINI_W, MINI_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(cfg.mini_always_on_top)
        .visible(false)
        .additional_browser_args(BROWSER_ARGS)
        .build()?;

    if let Ok(Some(monitor)) = mini.primary_monitor() {
        let scale = monitor.scale_factor();
        let area = monitor.size();
        let origin = monitor.position();
        let x = origin.x + area.width as i32 - ((MINI_W + 24.0) * scale) as i32;
        let y = origin.y + area.height as i32 - ((MINI_H + 72.0) * scale) as i32;
        let _ = mini.set_position(PhysicalPosition::new(x, y));
    }
    Ok(())
}

fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let show = MenuItemBuilder::with_id("show", tr("Показати Nota")).build(app)?;
    let mini = MenuItemBuilder::with_id("mini", tr("Міні-плеєр")).build(app)?;
    let toggle = MenuItemBuilder::with_id("toggle", tr("Пауза / відтворення")).build(app)?;
    let next = MenuItemBuilder::with_id("next", tr("Наступний трек")).build(app)?;
    let previous = MenuItemBuilder::with_id("previous", tr("Попередній трек")).build(app)?;
    let engine = MenuItemBuilder::with_id("engine", tr("Вікно YouTube Music (вхід в акаунт)")).build(app)?;
    let log = MenuItemBuilder::with_id("log", tr("Відкрити журнал")).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", tr("Вийти")).build(app)?;
    MenuBuilder::new(app)
        .items(&[&show, &mini])
        .separator()
        .items(&[&toggle, &next, &previous])
        .separator()
        .items(&[&engine, &log])
        .separator()
        .item(&quit)
        .build()
}

fn open_log() {
    let Some(path) = logs::file() else { return };
    if !path.exists() {
        log::info!("журнал створено");
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app)?;

    let mut tray = TrayIconBuilder::with_id("nota-tray")
        .tooltip("Nota")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "mini" => toggle_mini(app),
            "toggle" | "next" | "previous" => do_control(app, event.id().as_ref(), None),
            "engine" => {
                if let Some(engine) = app.get_webview_window("engine") {
                    let _ = engine.show();
                    let _ = engine.set_focus();
                }
            }
            "log" => open_log(),
            "quit" => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() {
    update::wait_for_parent();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ));

    #[cfg(debug_assertions)]
    let builder = builder.plugin(
        tauri_plugin_mcp_bridge::Builder::new()
            .bind_address("127.0.0.1")
            .build(),
    );

    builder
        .invoke_handler(tauri::generate_handler![
            engine_state,
            engine_reply,
            engine_media,
            engine_levels,
            yt,
            play_tracks,
            queue_add,
            queue_play,
            queue_remove,
            queue_move,
            recent_ids,
            crossfade_set,
            queue_clear,
            control,
            get_snapshot,
            open_login,
            toggle_mini_player,
            mini_set_expanded,
            mini_hide,
            show_main,
            remote_info,
            remote_devices,
            remote_forget,
            rate,
            listening_stats,
            recent_tracks,
            autostart_get,
            autostart_set,
            resume_get,
            resume_set,
            monitors_get,
            monitor_set,
            pair_answer,
            translate_lyrics,
            wrapped,
            visualizer_set,
            sound_get,
            eq_set,
            privacy_get,
            privacy_set,
            party_start,
            party_stop,
            party_active,
            image_bytes,
            lastfm_get,
            lastfm_connect,
            lastfm_disconnect,
            save_image,
            compressor_set,
            mix_seeds,
            language_get,
            language_set,
            update::update_get,
            update::update_install,
            update::update_open
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = handle.path().app_data_dir().ok();
            logs::init(data_dir.clone());
            log::info!("Nota {} запущено", env!("CARGO_PKG_VERSION"));
            let cfg = config::load(&handle);
            i18n::set(&cfg.language);
            let history = stats::History::new(data_dir.as_ref().map(|dir| dir.join("history.jsonl")));
            let session = data_dir.as_ref().map(|dir| dir.join("session.json"));
            let window_file = data_dir.as_ref().map(|dir| dir.join("window.json"));
            let window_saved = window_file.as_deref().map(placement::load).unwrap_or_default();
            let (playback, listening, resume) = restore_session(&cfg, session.as_deref(), &history);
            let session_mark = SessionMark {
                queue: playback.current().is_some().then_some((playback.revision, playback.index)),
                ..Default::default()
            };

            app.manage(Shared {
                engine: Mutex::new(EngineState::default()),
                engine_seen: Mutex::new(None),
                engine_down: AtomicBool::new(false),
                playback: Mutex::new(playback),
                queue_sent: AtomicU64::new(u64::MAX),
                lyrics: Mutex::new(lyrics::Lyrics::with_status("", "idle")),
                lyrics_request: Mutex::new(LyricsRequest::default()),
                cache: Mutex::new(HashMap::new()),
                config: Mutex::new(cfg.clone()),
                prefs_moves: AtomicU64::new(0),
                discord: discord::Handle::start(&cfg.discord_client_id, &cfg.discord_buttons),
                http: lyrics::client(),
                pending: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
                rating: Mutex::new((String::new(), String::new())),
                listening: Mutex::new(listening),
                history,
                scrobbles: lastfm::Pending::load(data_dir.as_ref().map(|dir| dir.join("scrobbles.json"))),
                session,
                session_mark: Mutex::new(session_mark),
                session_seq: AtomicU64::new(0),
                session_written: Mutex::new((0, 0)),
                resume: Mutex::new(resume),
                window_file,
                window_saved: Mutex::new(window_saved),
                window_moves: AtomicU64::new(0),
                audio: Mutex::new(HashMap::new()),
                load_generation: AtomicU64::new(0),
            });

            build_engine_window(&handle, &cfg)?;
            build_main_window(&handle)?;
            build_mini_window(&handle, &cfg)?;
            build_tray(&handle)?;
            register_hotkeys(&handle, &cfg.hotkeys);
            remote::start(&handle, cfg.remote_port);
            update::start(&handle, cfg.check_updates);
            watch_engine(&handle);
            retry_scrobbles(&handle);
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == "main" {
                    save_window(window.app_handle());
                }
                let _ = window.hide();
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if window.label() == "main" => remember_main(window),
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("не вдалося запустити Nota");
}
