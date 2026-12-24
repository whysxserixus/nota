#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod choices;
mod commands;
mod config;
mod cues;
mod discord;
mod engine;
mod files;
mod i18n;
mod import;
mod lastfm;
mod listen;
mod local;
mod logs;
mod lyrics;
mod offsets;
mod page;
mod playback;
mod placement;
mod player;
mod remote;
mod room_track;
mod service;
mod session;
mod sound;
mod spotify;
mod stats;
mod sync;
mod timer;
mod update;
mod windows;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod taskbar;

use i18n::{tr, trf};
use playback::{Playback, Source, Track};
use tauri_plugin_autostart::ManagerExt as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        LazyLock, Mutex, MutexGuard,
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

use commands::*;
use engine::*;
use player::*;
use windows::*;

/// `lock()` that survives poisoning: a panic in one thread does not bring the whole player
/// down.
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
    /// Why `status` is error, in the player's words; for the log.
    reason: String,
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
        self.reason = self.reason.chars().filter(|c| !c.is_control()).take(200).collect();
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
    service: Source,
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
    offset: f64,
}

#[derive(Clone, Serialize)]
struct QueueView {
    tracks: Vec<Track>,
    index: Option<usize>,
    /// Number for `queue_undo`; `None` – there is no previous queue.
    undo: Option<u64>,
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
    /// Known ratings: whether a track is disliked (`player::next_in_queue`).
    disliked: Mutex<HashMap<String, bool>>,
    load_generation: AtomicU64,
    lyric_offsets: Mutex<HashMap<String, f64>>,
    offsets_file: Option<std::path::PathBuf>,
    /// Last state of the Spotify player in the same form as `engine`.
    spotify: Mutex<EngineState>,
    /// The Spotify sign-in allows changing the library and playlists. When the Spotify
    /// player last said where it is.
    spotify_seen: Mutex<Option<Instant>>,
    spotify_edit: AtomicBool,
    dislikes: spotify::Dislikes,
}

/// Lyrics request for the current track: not duplicated, and after an error we wait longer
/// and longer.
#[derive(Default)]
struct LyricsRequest {
    key: String,
    busy: bool,
    failures: usize,
    retry_at: Option<Instant>,
}

/// What is already written to session.json / position.json, so as not to write the same
/// again.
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

/// Whether this is the installed Nota and not a spare copy or a test build: only it registers itself in
/// Windows. Otherwise an old copy, launched once, would take over links and autostart.
pub(crate) fn installed() -> bool {
    let named = std::env::current_exe().is_ok_and(|exe| exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Nota.exe")));
    named && !cfg!(debug_assertions)
}

/// Autostart remembers the full path, and a portable exe may have moved.
fn refresh_autostart(app: &AppHandle) {
    let launcher = app.autolaunch();
    if installed() && launcher.is_enabled().unwrap_or(false) {
        if let Err(err) = launcher.enable() {
            log::warn!("автозапуск: {err}");
        }
    }
}

/// `nota://listen/<code>`: the scheme is written to HKCU on every start (a portable exe may
/// have moved); a link from the command line is handled at once, one from a second copy goes
/// through single-instance → deep-link.
fn open_listen_links(app: &AppHandle) {
    use tauri_plugin_deep_link::DeepLinkExt;
    let links = app.deep_link();
    #[cfg(windows)]
    if installed() {
        if let Err(err) = links.register("nota") {
            log::warn!("не вдалося зареєструвати nota:// у реєстрі: {err}");
        }
    }
    let handle = app.clone();
    links.on_open_url(move |event| {
        for url in event.urls() {
            listen::open_link(&handle, url.as_str());
        }
    });
    if let Ok(Some(urls)) = links.get_current() {
        for url in urls {
            listen::open_link(app, url.as_str());
        }
    }
}

fn main() {
    update::wait_for_parent();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| second_launch(app, &args)))
        .plugin(tauri_plugin_deep_link::init())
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
        .register_asynchronous_uri_scheme_protocol(local::SCHEME, local::serve)
        .invoke_handler(tauri::generate_handler![
            engine_state,
            engine_reply,
            engine_media,
            yt,
            play_tracks,
            queue_add,
            queue_play,
            queue_remove,
            queue_move,
            recent_ids,
            crossfade_set,
            queue_clear,
            queue_undo,
            timer::sleep_get,
            timer::sleep_set,
            control,
            get_snapshot,
            open_login,
            toggle_mini_player,
            mini_set_expanded,
            mini_sync_size,
            mini_hide,
            show_main,
            page::page_rest,
            page::page_ready,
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
            skip_disliked_get,
            skip_disliked_set,
            monitors_get,
            monitor_set,
            mini_hides_main_set,
            cover_motion_get,
            cover_motion_set,
            window_covered,
            pair_answer,
            translate_lyrics,
            wrapped,
            sound::sound_get,
            sound::eq_set,
            sound::eq_bands_set,
            sound::eq_preset_save,
            sound::eq_preset_delete,
            sound::effect_set,
            sound::spectrum_watch,
            sound::engine_spectrum,
            normalize_set,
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
            update::update_check,
            update::update_install,
            update::update_open,
            listen::listen_get,
            listen::listen_start,
            listen::listen_stop,
            listen::listen_join,
            listen::listen_auto_get,
            listen::listen_auto_set,
            listen::listen_name_get,
            listen::listen_name_set,
            listen::listen_wrong,
            listen::listen_auto_resume,
            sync::sync_get,
            sync::sync_set,
            sync::sync_generate,
            spotify::spotify_get,
            spotify::spotify_login,
            spotify::spotify_cancel,
            spotify::spotify_logout,
            spotify::spotify_playlists,
            spotify::spotify_open,
            spotify::spotify_home,
            spotify::spotify_search,
            spotify::spotify_library,
            spotify::spotify_page,
            spotify::spotify_playlist_add,
            spotify::spotify_saved,
            spotify::spotify_save,
            spotify::spotify_song,
            spotify::sdk::spotify_token,
            spotify::sdk::spotify_event,
            service::service_get,
            service::service_set,
            import::import_spotify,
            import::import_csv,
            import::import_match,
            import::import_write,
            import::import_cancel,
            local::local_get,
            local::local_add_folder,
            local::local_remove_folder,
            local::local_scan,
            local::local_search,
            local::local_play,
            local::local_reveal,
            lyric_offset_get,
            lyric_offset_set
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = handle.path().app_data_dir().ok();
            logs::init(data_dir.clone());
            log::info!("Nota {} запущено: {}", update::VERSION, std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_default());
            let cfg = config::load(&handle);
            i18n::set(&cfg.language);
            let history = stats::History::new(data_dir.as_ref().map(|dir| dir.join("history.jsonl")));
            let session = data_dir.as_ref().map(|dir| dir.join("session.json"));
            let offsets_file = data_dir.as_ref().map(|dir| dir.join("lyric_offsets.json"));
            let lyric_offsets = offsets::load(offsets_file.as_deref());
            let window_file = data_dir.as_ref().map(|dir| dir.join("window.json"));
            let window_saved = window_file.as_deref().map(placement::load).unwrap_or_default();
            let (playback, listening, resume) = restore_session(&cfg, session.as_deref(), &history);
            let session_mark = SessionMark {
                queue: playback.current().is_some().then_some((playback.revision, playback.index)),
                ..Default::default()
            };

            app.manage(listen::Listen::default());
            app.manage(choices::Choices::load(data_dir.as_ref().map(|dir| dir.join("room_choices.json"))));
            app.manage(sync::Sync::default());
            app.manage(spotify::Spotify::restore());
            app.manage(import::Import::default());
            app.manage(local::Local::load(data_dir.as_ref().map(|dir| dir.join("local.json"))));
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
                disliked: Mutex::new(HashMap::new()),
                load_generation: AtomicU64::new(0),
                lyric_offsets: Mutex::new(lyric_offsets),
                offsets_file,
                spotify: Mutex::new(EngineState::default()),
                dislikes: spotify::Dislikes::load(data_dir.as_ref().map(|dir| dir.join("spotify_dislikes.json"))),
                spotify_seen: Mutex::new(None),
                spotify_edit: AtomicBool::new(app.state::<spotify::Spotify>().can_edit()),
            });

            build_engine_window(&handle, &cfg)?;
            build_main_window(&handle)?;
            build_tray(&handle)?;
            register_hotkeys(&handle, &cfg.hotkeys);
            remote::start(&handle, cfg.remote_port);
            update::start(&handle, cfg.check_updates);
            sync::start(&handle);
            sync::pull(&handle);
            watch_engine(&handle);
            // "Resume playback" for a local file: it need not wait for the engine to be ready.
            if plays_local(&handle.state::<Shared>()) {
                resume_session(&handle, false);
            }
            retry_scrobbles(&handle);
            open_listen_links(&handle);
            refresh_autostart(&handle);
            if cfg.service == Source::Spotify {
                // YouTube Music continues the track itself as soon as the engine is ready;
                // for Spotify there is nobody to wait for.
                resume_session(&handle, false);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                match window.label() {
                    "main" => {
                        save_window(window.app_handle());
                        if let Some(main) = window.app_handle().get_webview_window("main") {
                            hide_window(&main);
                        }
                    }
                    "mini" => hide_mini(window.app_handle()),
                    _ => hide_engine(window.app_handle()),
                }
            }
            WindowEvent::Resized(_) if window.label() == "main" => main_resized(window),
            WindowEvent::Moved(_) if window.label() == "main" => remember_main(window),
            WindowEvent::Moved(_) if window.label() == "mini" => remember_mini(window),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } if window.label() == "mini" => mini_scale_changed(window, *scale_factor),
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("не вдалося запустити Nota");
}
