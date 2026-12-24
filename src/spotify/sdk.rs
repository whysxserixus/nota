//! Spotify sound: the official Web Playback SDK in a separate hidden window `spotify` (`ui/spotify.html`).
//!
//! A separate window rather than `main`: the main window's page falls asleep in the tray (`hide_window`), and
//! the third-party SDK script must not see Nota's commands. A separate WebView2 profile is needed for the
//! flag that turns the media session off: media keys are caught by `media.rs`, otherwise Windows would show
//! the SDK player, which does not know Nota's queue.
//!
//! The SDK gets exactly one track at a time, and its state becomes the same `EngineState` as the YouTube
//! Music engine's – from there the queue, position, lyrics and Discord are handled by the same code
//! (`engine::follow`).

use super::{auth, browse, host, Fault, Spotify};
use crate::*;

const LABEL: &str = "spotify";
/// Same as the other windows, but without Chromium's media session.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,HardwareMediaKeyHandling,MediaSessionService \
--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows";
/// Applies only to the player page: the main window does not let third-party scripts in.
const CSP: &str = "default-src 'self'; script-src 'self' https://sdk.scdn.co; frame-src https://sdk.scdn.co; \
connect-src 'self' ipc: http://ipc.localhost https://*.spotify.com wss://*.spotify.com https://*.scdn.co https://*.spotifycdn.com; \
media-src 'self' blob: https://*.scdn.co https://*.spotifycdn.com; img-src 'self' https://*.scdn.co; style-src 'self' 'unsafe-inline'";
const SDK: &str = "https://sdk.scdn.co/spotify-player.js";
const READY_WAIT: Duration = Duration::from_secs(25);
/// Spotify accepted the command, but there is no sound.
const START_WAIT: Duration = Duration::from_secs(15);
/// After this many minutes without sound from Spotify the player window is closed so as not
/// to hold memory.
const IDLE_MINUTES: u32 = 15;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Link {
    #[default]
    Off,
    Connecting,
    /// The player is connected; the value is the device id for the Web API.
    Ready(String),
    Failed(Fault),
}

/// State from the page: only what Nota needs.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Heard {
    id: String,
    /// Which track was requested, if Spotify substituted its twin from another release.
    linked: String,
    title: String,
    previous: Vec<String>,
    paused: bool,
    loading: bool,
    position: f64,
    duration: f64,
}

/// The track Nota asked to play.
#[derive(Clone, Debug, Default)]
pub(super) struct Want {
    id: String,
    title: String,
    duration: f64,
    /// Has already sounded: before that a pause still means loading, not the end.
    seen: bool,
    ended: bool,
    /// Another Spotify device took over playback.
    lost: bool,
    last: f64,
}

#[derive(Debug, PartialEq)]
struct Reading {
    status: &'static str,
    ours: bool,
    /// The SDK is playing something Nota did not ask for: silence it.
    stray: bool,
}

/// Seconds before the end within which a stop counts as the end of the track.
const TAIL: f64 = 3.0;

fn read(want: &mut Want, heard: Option<&Heard>) -> Reading {
    let Some(heard) = heard else {
        want.lost |= want.seen && !want.ended;
        return Reading { status: "paused", ours: want.seen, stray: false };
    };
    let position = heard.position / 1000.0;
    let same_song = !want.title.is_empty() && heard.title == want.title && (heard.duration / 1000.0 - want.duration).abs() <= 3.0;
    let ours = !want.id.is_empty() && (heard.id == want.id || heard.linked == want.id || same_song);
    let near_end = want.duration > 0.0 && want.last >= want.duration - TAIL;
    if !ours {
        // Our track was finishing, and Spotify moved on to a similar one by itself.
        want.ended |= want.seen && near_end;
        let status = if want.ended { "ended" } else if want.seen { "paused" } else { "idle" };
        return Reading { status, ours: want.seen, stray: !heard.paused };
    }
    want.lost = false;
    if want.ended {
        return Reading { status: "ended", ours, stray: !heard.paused };
    }
    if !heard.paused {
        want.seen = true;
        want.last = position;
        if heard.duration > 0.0 {
            want.duration = heard.duration / 1000.0;
        }
        return Reading { status: if heard.loading { "buffering" } else { "playing" }, ours, stray: false };
    }
    if !want.seen {
        return Reading { status: "idle", ours, stray: false };
    }
    if heard.position == 0.0 && (near_end || heard.previous.contains(&heard.id)) {
        want.ended = true;
        return Reading { status: "ended", ours, stray: false };
    }
    want.last = position;
    Reading { status: "paused", ours, stray: false }
}

/// The same shape as the YouTube Music engine's.
fn state(want: &Want, reading: &Reading) -> EngineState {
    EngineState {
        ready: true,
        video_id: if reading.ours { want.id.clone() } else { String::new() },
        position: want.last,
        duration: want.duration,
        status: reading.status.into(),
        ..Default::default()
    }
}

fn cmd(app: &AppHandle, action: &str, value: impl Into<Value>) {
    if let Some(page) = app.get_webview_window(LABEL) {
        let _ = page.eval(format!("window.__spotify && window.__spotify.cmd('{action}', {});", value.into()));
    }
}

/// The SDK cannot do an overlapping crossfade: two Spotify tracks do not sound at once. So the end of a track
/// fades out and the next one fades in – with the player's volume (`ui/spotify-player.js`). The sleep timer
/// fades the end of the track the same way.
pub(crate) fn push_fade(app: &AppHandle) {
    let seconds = app.state::<Shared>().config.locked().crossfade.max(timer::tail());
    cmd(app, "fade", seconds);
}

/// Fade to zero over `ms`, as before a sleep timer pause; 0 – restore the volume.
pub(crate) fn doze(app: &AppHandle, ms: u64) {
    cmd(app, "doze", ms);
}

/// The same cubic volume curve as in the YouTube Music engine.
fn gain(volume: u32) -> f64 {
    (f64::from(volume.min(100)) / 100.0).powi(3)
}

/// Spotify player commands – the counterpart of `engine_cmd`.
pub(crate) fn control(app: &AppHandle, action: &str, value: f64) {
    let shared = app.state::<Shared>();
    let spotify = app.state::<Spotify>();
    match action {
        "volume" => cmd(app, "volume", gain(value as u32)),
        "seek" => {
            let target = {
                let mut want = spotify.want.locked();
                want.last = if want.duration > 0.0 { value.min((want.duration - 1.0).max(0.0)) } else { value };
                want.last
            };
            shared.spotify.locked().position = target;
            *shared.spotify_seen.locked() = Some(Instant::now());
            cmd(app, "seek", (target * 1000.0).round());
            emit_player(app);
        }
        "toggle" | "play" => {
            let (started, loading) = {
                let pb = shared.playback.locked();
                (pb.started, pb.loading)
            };
            let playing = started && matches!(shared.spotify.locked().status.as_str(), "playing" | "buffering");
            let (lost, id, last) = {
                let want = spotify.want.locked();
                (want.lost, want.id.clone(), if want.ended { 0.0 } else { want.last })
            };
            if action == "play" && (loading || playing) {
                return;
            }
            if loading {
                hold(app);
            } else if playing {
                cmd(app, "pause", Value::Null);
            } else if lost || !started || !matches!(*spotify.link.borrow(), Link::Ready(_)) {
                // The device is gone (the window was closed after silence, or the phone took the music
                // over): start the track again from the same place.
                shared.playback.locked().started = false;
                *shared.resume.locked() = Some(Resume { video_id: id, start: last, paused: false, sent: false });
                resume_session(app, true);
            } else {
                cmd(app, "play", Value::Null);
            }
        }
        _ if shared.playback.locked().loading => hold(app),
        _ => cmd(app, "pause", Value::Null),
    }
}

/// Another Spotify device took over playback.
pub(crate) fn lost(app: &AppHandle) -> bool {
    app.state::<Spotify>().want.locked().lost
}

/// A pause while the track is still starting: withdraw it and wait for "play" from the same
/// place.
fn hold(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (id, start) = {
        let spotify = app.state::<Spotify>();
        let want = spotify.want.locked();
        (want.id.clone(), want.last)
    };
    shared.load_generation.fetch_add(1, Ordering::Relaxed);
    *shared.resume.locked() = Some(Resume { video_id: id, start, paused: true, sent: false });
    stop_playback(app);
}

/// Starts a track. Connects the player first, so the answer comes as a state or an error.
pub(crate) fn load(app: &AppHandle, track: &Track, start: f64) {
    let shared = app.state::<Shared>();
    let generation = shared.load_generation.load(Ordering::Relaxed);
    *app.state::<Spotify>().want.locked() = Want { id: track.video_id.clone(), title: track.title.clone(), duration: track.duration, last: start, ..Default::default() };
    *shared.spotify.locked() = EngineState::default();
    let (app, id) = (app.clone(), track.video_id.clone());
    tauri::async_runtime::spawn(async move {
        let result = start_track(&app, &id, start, generation).await;
        if app.state::<Shared>().load_generation.load(Ordering::Relaxed) == generation {
            if let Err(fault) = result {
                failed(&app, &id, fault);
            }
        }
    });
}

async fn start_track(app: &AppHandle, id: &str, start: f64, generation: u64) -> Result<(), Fault> {
    let shared = app.state::<Shared>();
    let spotify = app.state::<Spotify>();
    let stale = || shared.load_generation.load(Ordering::Relaxed) != generation;
    {
        // Commands go one at a time: a quick "next, next" must not overtake itself.
        let _turn = spotify.turn.lock().await;
        let mut tries = 0;
        loop {
            if stale() {
                return Ok(());
            }
            let device = connect(app).await?;
            if stale() {
                return Ok(());
            }
            match browse::play(app, &device, id, start).await {
                Ok(()) => break,
                // Spotify does not see a freshly connected player at once; if it still does
                // not later, connect again.
                Err(Fault::NotFound) if tries < 3 => {
                    tries += 1;
                    if tries == 2 {
                        spotify.link.send_replace(Link::Off);
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(Fault::NotFound) => return Err(Fault::Device),
                Err(fault) => return Err(fault),
            }
        }
        cmd(app, "volume", gain(shared.playback.locked().volume));
        push_fade(app);
    }
    tokio::time::sleep(START_WAIT).await;
    if !stale() && shared.playback.locked().loading {
        return Err(Fault::Silent);
    }
    Ok(())
}

/// While the error concerns the track itself, skip it like an unavailable one in YouTube Music; anything else
/// stops the queue.
fn failed(app: &AppHandle, id: &str, fault: Fault) {
    if fault == Fault::Cancelled {
        return;
    }
    log::warn!("трек Spotify не заграв: {fault}");
    if fault == Fault::Silent || (fault == Fault::Forbidden && listen::is_guest(app)) {
        follow(app, &EngineState { ready: true, status: "error".into(), reason: fault.to_string(), ..Default::default() });
        return;
    }
    stop_playback(app);
    if fault == Fault::Premium {
        super::set_premium(app, false);
        close(app);
        // Opening the track in Spotify is no use to a guest: they should hear the same as
        // the host.
        if !listen::silent_guest(app) {
            explain_premium(app, id);
        }
        return;
    }
    if listen::guest_trouble(app, &fault.to_string()) {
        return;
    }
    let _ = app.emit("spotify-error", fault.to_string());
}

/// Without Premium there will be no sound in Nota. The first "play" explains this and gives a choice: the
/// Spotify app, opened at once, would cover the explanation. After that a track opens in Spotify at once.
fn explain_premium(app: &AppHandle, id: &str) {
    let seen = app.get_webview_window("main").is_some_and(|main| main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(true));
    if seen && !app.state::<Spotify>().told.swap(true, Ordering::Relaxed) {
        let title = app.state::<Shared>().playback.locked().current().map(|t| t.title.clone()).unwrap_or_default();
        let _ = app.emit("spotify-premium", serde_json::json!({ "id": id, "title": title, "app": super::installed() }));
        return;
    }
    super::open_link(&format!("spotify:track:{id}"));
    let _ = app.emit("spotify-error", tr("Без Premium звук є лише в самому Spotify. Відкриваю трек там – натисни відтворення"));
}

/// Device id of Nota's player; if needed, opens its window and waits for the SDK to connect.
pub(super) async fn connect(app: &AppHandle) -> Result<String, Fault> {
    let spotify = app.state::<Spotify>();
    let ready = || match &*spotify.link.borrow() {
        Link::Ready(device) => Some(device.clone()),
        _ => None,
    };
    if let Some(device) = ready() {
        return Ok(device);
    }
    let _guard = spotify.starting.lock().await;
    let mut fault = Fault::Player;
    for attempt in 0..3u64 {
        if let Some(device) = ready() {
            return Ok(device);
        }
        {
            let status = spotify.status.locked();
            if status.signed_in && !status.full {
                return Err(Fault::Scope);
            }
            if status.premium == Some(false) {
                return Err(Fault::Premium);
            }
        }
        tokio::time::sleep(Duration::from_secs(attempt * 2)).await;
        // It is better to report a sign-in error at once than to wait until the SDK digests
        // it.
        auth::access_token(app, None).await?;
        // The user may have returned to YouTube Music while we were waiting.
        if !service::is_spotify(&app.state::<Shared>()) {
            return Err(Fault::Cancelled);
        }
        let mut link = spotify.link.subscribe();
        spotify.link.send_replace(Link::Connecting);
        if let Err(err) = open_page(app) {
            log::warn!("вікно плеєра Spotify: {err}");
            continue;
        }
        let settled = tokio::time::timeout(READY_WAIT, link.wait_for(|l| *l != Link::Connecting)).await;
        match settled.ok().and_then(Result::ok).map(|l| l.clone()) {
            Some(Link::Ready(device)) => return Ok(device),
            Some(Link::Failed(Fault::Premium)) => return Err(Fault::Premium),
            Some(Link::Failed(other)) => fault = other,
            // The window was closed: signed out of the account or another service.
            Some(Link::Off) if app.get_webview_window(LABEL).is_none() => return Err(Fault::Cancelled),
            _ => fault = Fault::Player,
        }
    }
    close(app);
    Err(fault)
}

/// In a debug build `NOTA_SPOTIFY` also substitutes a fake SDK.
fn csp_header() -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_SPOTIFY") {
        return CSP.replace("https://sdk.scdn.co", &format!("https://sdk.scdn.co {fake}")).replace("connect-src", &format!("connect-src {fake}"));
    }
    CSP.into()
}

/// Reconnecting means a clean page: Spotify does not register a second `Spotify.Player` on the same page as a
/// device.
fn open_page(app: &AppHandle) -> tauri::Result<()> {
    if let Some(page) = app.get_webview_window(LABEL) {
        return page.eval("location.reload()");
    }
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("spotify.html".into()))
        .title("Nota – Spotify")
        .inner_size(400.0, 300.0)
        .visible(false)
        .skip_taskbar(true)
        .additional_browser_args(BROWSER_ARGS)
        .initialization_script(format!("window.__sdk = {};", Value::from(host(SDK, "/sdk/player.js"))))
        .on_web_resource_request(|_, response| {
            if let Some(csp) = response.headers_mut().get_mut("Content-Security-Policy") {
                if let Ok(value) = csp_header().parse() {
                    *csp = value;
                }
            }
        });
    if let Ok(dir) = app.path().app_local_data_dir() {
        builder = builder.data_directory(dir.join("spotify"));
    }
    builder.build()?;
    watch_idle(app);
    Ok(())
}

/// Closes the player: the sound disappears together with the page.
pub(crate) fn close(app: &AppHandle) {
    if let Some(page) = app.get_webview_window(LABEL) {
        let _ = page.destroy();
    }
    app.state::<Spotify>().link.send_replace(Link::Off);
}

fn watch_idle(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut quiet = 0;
        while app.get_webview_window(LABEL).is_some() {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let busy = !matches!(now_playing(&app.state::<Shared>()).status.as_str(), "paused" | "idle");
            quiet = if busy { 0 } else { quiet + 1 };
            if quiet >= IDLE_MINUTES {
                log::info!("плеєр Spotify закрито: {IDLE_MINUTES} хв без звуку");
                close(&app);
                return;
            }
        }
    });
}

/// Token for the SDK. The command is allowed only to the `spotify` window (`capabilities/spotify.json`),
/// the remote does not have it.
#[tauri::command]
pub(crate) async fn spotify_token(app: AppHandle, rejected: Option<String>) -> Result<String, String> {
    auth::access_token(&app, rejected.as_deref()).await.map_err(|fault| fault.to_string())
}

#[tauri::command]
pub(crate) fn spotify_event(app: AppHandle, kind: String, data: Value) {
    let spotify = app.state::<Spotify>();
    let link = &spotify.link;
    match kind.as_str() {
        "ready" => {
            log::info!("плеєр Spotify під'єднано");
            link.send_replace(Link::Ready(data.as_str().unwrap_or_default().to_string()));
            super::set_premium(&app, true);
        }
        "not_ready" => {
            log::warn!("Web Playback SDK: пристрій не на зв'язку");
            link.send_replace(Link::Off);
        }
        "drm" => log::info!("Web Playback SDK завантажено, Widevine: {}", super::redact(data.as_str().unwrap_or_default())),
        "state" => heard(&app, serde_json::from_value(data).unwrap_or_default()),
        "error" => {
            let code = data["code"].as_str().unwrap_or_default();
            let message = super::redact(data["message"].as_str().unwrap_or_default());
            log::warn!("Web Playback SDK, {code}: {message}");
            let fault = match code {
                "account" => Fault::Premium,
                "initialization" => Fault::Drm,
                "authentication" => Fault::Refused,
                // The "did not connect" summary follows the real reason.
                "connect" if matches!(*link.borrow(), Link::Failed(_)) => return,
                // The track did not start: if there is still no sound, `START_WAIT` fires.
                "playback" | "autoplay" => return,
                _ => Fault::Player,
            };
            if fault == Fault::Premium {
                super::set_premium(&app, false);
            }
            link.send_replace(Link::Failed(fault));
        }
        _ => {}
    }
}

fn heard(app: &AppHandle, heard: Option<Heard>) {
    let shared = app.state::<Shared>();
    let (reading, state) = {
        let spotify = app.state::<Spotify>();
        let mut want = spotify.want.locked();
        let reading = read(&mut want, heard.as_ref());
        let state = state(&want, &reading);
        (reading, state)
    };
    // A track nobody waits for any more: the queue was cleared, the start was cancelled, or a new command has
    // not replaced it yet.
    let wanted = {
        let pb = shared.playback.locked();
        (pb.started || pb.loading) && pb.current().is_some_and(|t| t.is_spotify() && (state.video_id.is_empty() || t.video_id == state.video_id))
    };
    if let Some(other) = heard.filter(|h| !h.paused && (reading.stray || !wanted)) {
        // By id: while the command was on its way, the needed track may already have
        // started in its place.
        cmd(app, "hush", other.id);
    }
    if wanted {
        let before = std::mem::replace(&mut *shared.spotify.locked(), state.clone());
        *shared.spotify_seen.locked() = Some(Instant::now());
        let stopped = state.status == "paused" && before.status != "paused";
        follow(app, &state);
        if stopped {
            // The SDK is silent when paused, so there will be no other chance to remember
            // the place.
            save_session(app, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want() -> Want {
        Want { id: "A".into(), title: "Пісня".into(), duration: 200.0, ..Default::default() }
    }

    fn heard(id: &str, paused: bool, position: f64) -> Heard {
        Heard { id: id.into(), title: format!("Пісня {id}"), paused, position: position * 1000.0, duration: 200_000.0, ..Default::default() }
    }

    fn status(want: &mut Want, heard: &Heard) -> &'static str {
        read(want, Some(heard)).status
    }

    #[test]
    fn normal_play_pause_and_end() {
        let mut w = want();
        assert_eq!(status(&mut w, &heard("A", true, 0.0)), "idle");
        assert_eq!(status(&mut w, &heard("A", false, 1.0)), "playing");
        assert_eq!(status(&mut w, &heard("A", true, 50.0)), "paused");
        assert_eq!(w.last, 50.0);
        assert_eq!(status(&mut w, &heard("A", false, 198.5)), "playing");
        assert_eq!(status(&mut w, &heard("A", true, 0.0)), "ended");
        assert_eq!(status(&mut w, &heard("A", true, 0.0)), "ended");
    }

    #[test]
    fn end_is_known_from_previous_tracks_and_rewind_is_not_an_end() {
        let mut w = want();
        status(&mut w, &heard("A", false, 30.0));
        assert_eq!(status(&mut w, &heard("A", true, 0.0)), "paused");
        let done = Heard { previous: vec!["A".into()], ..heard("A", true, 0.0) };
        assert_eq!(status(&mut w, &done), "ended");
    }

    #[test]
    fn stale_end_of_the_same_track_does_not_skip_a_replay() {
        let done = Heard { previous: vec!["A".into()], ..heard("A", true, 0.0) };
        assert_eq!(status(&mut want(), &done), "idle");
    }

    #[test]
    fn autoplayed_song_is_silenced_and_ends_ours() {
        let mut w = want();
        status(&mut w, &heard("A", false, 199.0));
        assert_eq!(read(&mut w, Some(&heard("B", false, 0.2))), Reading { status: "ended", ours: true, stray: true });
        // A foreign track in the middle of ours (started from the phone) – silence it, but
        // do not skip ours.
        let mut w = want();
        status(&mut w, &heard("A", false, 40.0));
        assert_eq!(read(&mut w, Some(&heard("B", false, 0.2))), Reading { status: "paused", ours: true, stray: true });
    }

    #[test]
    fn previous_track_is_not_taken_for_the_new_one() {
        assert_eq!(read(&mut want(), Some(&heard("Z", true, 10.0))), Reading { status: "idle", ours: false, stray: false });
    }

    #[test]
    fn relinked_track_is_still_ours() {
        let linked = Heard { linked: "A".into(), ..heard("B", false, 2.0) };
        assert_eq!(status(&mut want(), &linked), "playing");
        let twin = Heard { title: "Пісня".into(), ..heard("C", false, 2.0) };
        assert_eq!(status(&mut want(), &twin), "playing");
    }

    #[test]
    fn taken_by_another_device_keeps_the_place() {
        let mut w = want();
        status(&mut w, &heard("A", false, 60.0));
        assert_eq!(read(&mut w, None), Reading { status: "paused", ours: true, stray: false });
        assert!(w.lost && w.last == 60.0);
        status(&mut w, &heard("A", false, 61.0));
        assert!(!w.lost);
    }

    #[test]
    fn page_state_is_parsed_and_null_means_inactive() {
        let raw = serde_json::json!({ "id": "A", "linked": "", "title": "П", "previous": [], "paused": false, "loading": false, "position": 1500, "duration": 9000 });
        let state: Option<Heard> = serde_json::from_value(raw).unwrap();
        assert_eq!(state.unwrap().position, 1500.0);
        assert!(serde_json::from_value::<Option<Heard>>(Value::Null).unwrap().is_none());
    }

    #[test]
    fn volume_curve_matches_the_engine() {
        assert_eq!((gain(0), gain(50), gain(100)), (0.0, 0.125, 1.0));
    }
}
