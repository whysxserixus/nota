//! Звук Spotify: офіційний Web Playback SDK в окремому схованому вікні `spotify` (`ui/spotify.html`).
//!
//! Окреме вікно, а не `main`: сторінка головного вікна в треї засинає (`hide_window`), а чужий скрипт SDK не має
//! бачити команд Nota. Власний профіль WebView2 потрібен заради прапорця без медіасесії: медіаклавіші ловить `media.rs`,
//! інакше Windows показував би плеєр SDK, який не знає черги Nota.
//!
//! SDK щоразу отримує рівно один трек, а його стан стає таким самим `EngineState`, як у двигуна YouTube Music, – далі
//! чергою, позицією, текстом і Discord займається той самий код (`engine::follow`).

use super::{auth, browse, host, Fault, Spotify};
use crate::*;

const LABEL: &str = "spotify";
/// Як у решти вікон, але без медіасесії Chromium.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,HardwareMediaKeyHandling,MediaSessionService \
--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows";
/// Діє лише на сторінку плеєра: головне вікно чужих скриптів не пускає.
const CSP: &str = "default-src 'self'; script-src 'self' https://sdk.scdn.co; frame-src https://sdk.scdn.co; \
connect-src 'self' ipc: http://ipc.localhost https://*.spotify.com wss://*.spotify.com https://*.scdn.co https://*.spotifycdn.com; \
media-src 'self' blob: https://*.scdn.co https://*.spotifycdn.com; img-src 'self' https://*.scdn.co; style-src 'self' 'unsafe-inline'";
const SDK: &str = "https://sdk.scdn.co/spotify-player.js";
const READY_WAIT: Duration = Duration::from_secs(25);
/// Spotify прийняв команду, але звуку нема.
const START_WAIT: Duration = Duration::from_secs(15);
/// Стільки хвилин без звуку зі Spotify – і вікно плеєра закриваємо, щоб не тримати пам'ять.
const IDLE_MINUTES: u32 = 15;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Link {
    #[default]
    Off,
    Connecting,
    /// Плеєр на зв'язку; значення – id пристрою для Web API.
    Ready(String),
    Failed(Fault),
}

/// Стан зі сторінки: лише те, що потрібно Nota.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Heard {
    id: String,
    /// Який трек просили, якщо Spotify підставив його двійника з іншого видання.
    linked: String,
    title: String,
    previous: Vec<String>,
    paused: bool,
    loading: bool,
    position: f64,
    duration: f64,
}

/// Трек, який Nota попросила зіграти.
#[derive(Clone, Debug, Default)]
pub(super) struct Want {
    id: String,
    title: String,
    duration: f64,
    /// Уже звучав: до того пауза – це ще завантаження, а не кінець.
    seen: bool,
    ended: bool,
    /// Відтворення забрав інший пристрій Spotify.
    lost: bool,
    last: f64,
}

#[derive(Debug, PartialEq)]
struct Reading {
    status: &'static str,
    ours: bool,
    /// SDK грає те, чого Nota не просила: заглушити.
    stray: bool,
}

/// Секунди до кінця, коли зупинку вважаємо кінцем треку.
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
        // Наш трек догравав, і Spotify сам перейшов до схожого.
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

/// Той самий вигляд, що й у двигуна YouTube Music.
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

/// Кросфейду з накладанням SDK не вміє: два треки Spotify водночас не звучать. Тож кінець треку стихає, а наступний
/// наростає – гучністю плеєра (`ui/spotify-player.js`). Тим самим стишує й таймер сну в кінці треку.
pub(crate) fn push_fade(app: &AppHandle) {
    let seconds = app.state::<Shared>().config.locked().crossfade.max(timer::tail());
    cmd(app, "fade", seconds);
}

/// Стишити до нуля за `ms`, як перед паузою таймера сну; 0 – повернути гучність.
pub(crate) fn doze(app: &AppHandle, ms: u64) {
    cmd(app, "doze", ms);
}

/// Та сама кубічна крива гучності, що й у двигуна YouTube Music.
fn gain(volume: u32) -> f64 {
    (f64::from(volume.min(100)) / 100.0).powi(3)
}

/// Команди плеєра Spotify – пара до `engine_cmd`.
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
                // Пристрій зник (вікно закрито через тишу, музику забрав телефон): вмикаємо трек заново з того ж місця.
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

/// Відтворення забрав інший пристрій Spotify.
pub(crate) fn lost(app: &AppHandle) -> bool {
    app.state::<Spotify>().want.locked().lost
}

/// Пауза, поки трек ще вмикається: відкликаємо його й чекаємо на «грати» з того ж місця.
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

/// Вмикає трек. Спершу під'єднує плеєр, тож відповідь приходить станом або помилкою.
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
        // Команди йдуть по одній: швидкі «далі, далі» не мають наздоганяти одна одну.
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
                // Щойно під'єднаний плеєр Spotify бачить не одразу; якщо й далі ні – під'єднуємо заново.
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

/// Поки помилка стосується самого треку – пропускаємо його, як недоступний у YouTube Music; решта зупиняє чергу.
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
        // Гостеві відкривати трек у Spotify ні до чого: він має почути те саме, що й хост.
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

/// Без Premium звуку в Nota не буде. Перше «грати» це пояснює й дає вибір: застосунок Spotify, відкритий одразу,
/// закрив би собою пояснення. Далі трек одразу відкривається у Spotify.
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

/// id пристрою плеєра Nota; за потреби відкриває його вікно й чекає, поки SDK під'єднається.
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
        // Помилку входу краще сказати одразу, ніж чекати, поки SDK її пережує.
        auth::access_token(app, None).await?;
        // Поки чекали, могли повернутись до YouTube Music.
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
            // Вікно закрили: вихід з акаунта або інший сервіс.
            Some(Link::Off) if app.get_webview_window(LABEL).is_none() => return Err(Fault::Cancelled),
            _ => fault = Fault::Player,
        }
    }
    close(app);
    Err(fault)
}

/// У debug-збірці `NOTA_SPOTIFY` підставляє й підроблений SDK.
fn csp_header() -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_SPOTIFY") {
        return CSP.replace("https://sdk.scdn.co", &format!("https://sdk.scdn.co {fake}")).replace("connect-src", &format!("connect-src {fake}"));
    }
    CSP.into()
}

/// Повторне під'єднання – чиста сторінка: другий `Spotify.Player` на тій самій Spotify не реєструє як пристрій.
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

/// Закриває плеєр: звук зникає разом зі сторінкою.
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

/// Токен для SDK. Команда дозволена лише вікну `spotify` (`capabilities/spotify.json`), пульт її не має.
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
                // Підсумок «не під'єднався» приходить слідом за справжньою причиною.
                "connect" if matches!(*link.borrow(), Link::Failed(_)) => return,
                // Трек не заграв: якщо звуку так і не буде, спрацює `START_WAIT`.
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
    // Трек, якого вже не чекають: чергу очистили, увімкнення скасували або його ще не встигла змінити нова команда.
    let wanted = {
        let pb = shared.playback.locked();
        (pb.started || pb.loading) && pb.current().is_some_and(|t| t.is_spotify() && (state.video_id.is_empty() || t.video_id == state.video_id))
    };
    if let Some(other) = heard.filter(|h| !h.paused && (reading.stray || !wanted)) {
        // За id: поки команда йде, на його місці вже міг заграти потрібний трек.
        cmd(app, "hush", other.id);
    }
    if wanted {
        let before = std::mem::replace(&mut *shared.spotify.locked(), state.clone());
        *shared.spotify_seen.locked() = Some(Instant::now());
        let stopped = state.status == "paused" && before.status != "paused";
        follow(app, &state);
        if stopped {
            // На паузі SDK мовчить, тож іншої нагоди запам'ятати місце не буде.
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
        // Чужий трек посеред нашого (увімкнули з телефона) – глушимо, але нашого не пропускаємо.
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
