//! Windows `main`/`engine`/`mini`, monitors, tray and global hotkeys.

use crate::*;

const MINI_W: f64 = 480.0;
const MINI_H: f64 = 152.0;
const MINI_H_EXPANDED: f64 = 560.0;
/// Margin of the mini player from the edges of the work area (logical pixels).
const MINI_MARGIN: f64 = 24.0;
/// Whether the lyrics are expanded in the mini player (the window height depends on it).
static MINI_EXPANDED: AtomicBool = AtomicBool::new(false);
/// The main window was hidden because the mini player opened – bring it back when the mini
/// player is closed.
static MAIN_HIDDEN_BY_MINI: AtomicBool = AtomicBool::new(false);
/// The main window is minimised: its page is hidden the same way as when closing to the
/// tray.
static MAIN_MINIMIZED: AtomicBool = AtomicBool::new(false);
/// The mini player is created when first opened; the flag prevents creating two.
static MINI_BUILDING: AtomicBool = AtomicBool::new(false);
/// The mini player is being positioned by the program: do not record the intermediate
/// geometry in `window.json`.
static MINI_PLACING: AtomicBool = AtomicBool::new(false);
/// System text scaling factor (WebView2 `devicePixelRatio / scale_factor`, in thousandths).
static MINI_TEXT_SCALE: AtomicU64 = AtomicU64::new(1000);
/// Logical sizes the collapsed mini player really needs after the fonts are rendered.
static MINI_FIT_W: AtomicU64 = AtomicU64::new(0);
static MINI_FIT_H: AtomicU64 = AtomicU64::new(0);
/// The engine window is on screen (account sign-in): the page filter lets images and fonts
/// through.
static ENGINE_TRIM: AtomicBool = AtomicBool::new(true);
/// The flags are shared by all windows: WebView2 with one profile is one browser process.
/// `--disable-backgrounding-occluded-windows` is needed by the engine: its window is hidden, and without
/// the flag Chromium would consider the page invisible and throttle its timers (the watchdog then sees a
/// "dead" engine). That is why the `main` and `mini` pages are hidden explicitly (`hide_window`), otherwise
/// they draw animations even in the tray.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows --enable-blink-features=AudioVideoTracks";
/// In a debug build `NOTA_BROWSER_ARGS` appends its own flags (e.g. `--remote-debugging-port=…` for checks).
pub(crate) fn browser_args() -> String {
    #[cfg(debug_assertions)]
    if let Ok(extra) = std::env::var("NOTA_BROWSER_ARGS") {
        return format!("{BROWSER_ARGS} {extra}");
    }
    BROWSER_ARGS.into()
}
pub(crate) const MINIMIZED_ARG: &str = "--minimized";
/// Window background while the page loads: `--surface` of the default theme from `ui/tokens.css`
/// instead of white.
const MAIN_BACKGROUND: tauri::window::Color = tauri::window::Color(13, 11, 17, 255);
const MAIN_SIZE: placement::Sizes = placement::Sizes { default: (1240.0, 800.0), min: (400.0, 560.0), frame: (0.0, 0.0) };

#[tauri::command]
pub(crate) fn toggle_mini_player(app: AppHandle) {
    toggle_mini(&app);
}

#[tauri::command]
pub(crate) fn mini_set_expanded(window: WebviewWindow, expanded: bool) {
    MINI_EXPANDED.store(expanded, Ordering::Relaxed);
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        let (w, h) = mini_size();
        let _ = window.set_size(LogicalSize::new(w, h));
        return;
    };
    let (w, h) = placement::physical(mini_size(), window.scale_factor().unwrap_or(1.0));
    let now = placement::Rect { x: pos.x, y: pos.y, w: size.width, h: size.height };
    // The bottom stays in place: the lyrics expand upwards.
    let rect = placement::Rect { x: pos.x, y: pos.y + size.height as i32 - h as i32, w, h };
    let screens = screens(&window);
    let rect = placement::screen_at(now, &screens).map_or(rect, |screen| placement::keep_inside(rect, screen));
    let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
    let _ = window.set_size(PhysicalSize::new(rect.w, rect.h));
}

#[tauri::command]
pub(crate) fn mini_sync_size(window: WebviewWindow, width: f64, height: f64, dpr: f64) {
    if MINI_EXPANDED.load(Ordering::Relaxed) || !width.is_finite() || !height.is_finite() {
        return;
    }
    let win_scale = window.scale_factor().unwrap_or(1.0);
    if !dpr.is_finite() || dpr <= 0.0 || win_scale <= 0.0 || dpr < win_scale - 0.01 {
        return;
    }
    let ratio = (dpr / win_scale).clamp(1.0, 2.0);
    MINI_TEXT_SCALE.store((ratio * 1000.0).round() as u64, Ordering::Relaxed);
    let fit_w = width.ceil().clamp(MINI_W, 640.0) as u64;
    let fit_h = height.ceil().clamp(MINI_H, 260.0) as u64;
    MINI_FIT_W.store(fit_w, Ordering::Relaxed);
    MINI_FIT_H.store(fit_h, Ordering::Relaxed);

    let (w, h) = placement::physical(mini_size(), win_scale);
    let Ok(cur) = window.inner_size() else { return };
    if cur.width.abs_diff(w) <= 1 && cur.height.abs_diff(h) <= 1 {
        return;
    }
    if let Ok(pos) = window.outer_position() {
        let now = placement::Rect { x: pos.x, y: pos.y, w: cur.width, h: cur.height };
        let rect = placement::Rect { x: pos.x, y: pos.y + cur.height as i32 - h as i32, w, h };
        let screens = screens(&window);
        let rect = placement::screen_at(now, &screens).map_or(rect, |screen| placement::keep_inside(rect, screen));
        MINI_PLACING.store(true, Ordering::Relaxed);
        let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
        let _ = window.set_size(PhysicalSize::new(rect.w, rect.h));
        MINI_PLACING.store(false, Ordering::Relaxed);
    } else {
        let _ = window.set_size(PhysicalSize::new(w, h));
    }
}

#[tauri::command]
pub(crate) fn mini_hide(app: AppHandle) {
    hide_mini(&app);
}

#[tauri::command]
pub(crate) fn show_main(app: AppHandle) {
    show_main_window(&app);
}

/// Action for the arguments of a second launch: exactly one and only from the list. Anything else is an
/// ordinary launch, which shows the window.
fn launch_action<S: AsRef<str>>(args: &[S]) -> Option<&'static str> {
    let [_, arg] = args else { return None };
    match arg.as_ref() {
        "--next" => Some("next"),
        "--previous" => Some("previous"),
        "--toggle" => Some("toggle"),
        _ => None,
    }
}

/// Nota was launched while already running: a shortcut, a script or a `nota://` link.
pub(crate) fn second_launch(app: &AppHandle, args: &[String]) {
    match launch_action(args) {
        Some(action) => do_control(app, action, None),
        None => show_main_window(app),
    }
}

pub(crate) fn show_main_window(app: &AppHandle) {
    MAIN_HIDDEN_BY_MINI.store(false, Ordering::Relaxed);
    if let Some(main) = app.get_webview_window("main") {
        show_window(&main);
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

/// Shows the `main`/`mini` window together with its page.
pub(crate) fn show_window(window: &WebviewWindow) {
    let _ = window.show();
    set_page_shown(window, true);
}

/// Hides the `main`/`mini` window together with its page. `window.hide()` hides only the Windows
/// window, while the page (the WebView2 controller) stays "visible" and draws frames. This does not
/// concern the engine: its page must play and report in a hidden window.
pub(crate) fn hide_window(window: &WebviewWindow) {
    set_page_shown(window, false);
    let _ = window.hide();
    // A window shown by a connection request (`remote::attention`) is considered hidden by tao
    // and left alone.
    #[cfg(windows)]
    if let (true, Ok(hwnd)) = (window.is_visible().unwrap_or(false), window.hwnd()) {
        use ::windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{ShowWindow, SW_HIDE}};
        let _ = unsafe { ShowWindow(HWND(hwnd.0), SW_HIDE) };
    }
    if window.label() == "main" {
        page::rest_later(window.app_handle());
    }
}

/// `Webview::hide` is `controller.SetIsVisible(false)`: the page gets `document.hidden`, and
/// frames, rAF and CSS animations stop. A hidden page is also told to give memory back.
/// Showing the main window wakes the sleeping engine: the interface will ask it for data at
/// once.
fn set_page_shown(window: &WebviewWindow, shown: bool) {
    let page: &tauri::Webview = window.as_ref();
    let _ = if shown { page.show() } else { page.hide() };
    #[cfg(windows)]
    memory_level(window, !shown);
    if shown && window.label() == "main" {
        page::wake(window.app_handle());
        wake_engine(window.app_handle());
    }
}

#[cfg(windows)]
fn memory_level(window: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use ::windows::core::Interface;
    let _ = window.with_webview(move |webview| unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else { return };
        let Ok(core) = core.cast::<ICoreWebView2_19>() else { return };
        let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        let _ = core.SetMemoryUsageTargetLevel(level);
    });
}

/// Minimising the main window hides its page, restoring it shows the page.
pub(crate) fn main_resized(window: &Window) {
    let minimized = window.is_minimized().unwrap_or(false);
    if MAIN_MINIMIZED.swap(minimized, Ordering::Relaxed) != minimized && window.is_visible().unwrap_or(false) {
        if let Some(main) = window.app_handle().get_webview_window("main") {
            set_page_shown(&main, !minimized);
        }
    }
    remember_main(window);
}

fn toggle_mini(app: &AppHandle) {
    match app.get_webview_window("mini") {
        Some(mini) if mini.is_visible().unwrap_or(false) => hide_mini(app),
        Some(mini) => open_mini(app, &mini),
        None => {
            if MINI_BUILDING.swap(true, Ordering::Relaxed) {
                return;
            }
            // WebView2 cannot be created from the event thread (tray, hotkey, synchronous
            // command): it waits for the same message loop, so the window is built from a
            // separate thread.
            let app = app.clone();
            std::thread::spawn(move || {
                match build_mini_window(&app) {
                    Ok(mini) => open_mini(&app, &mini),
                    Err(err) => log::warn!("міні-плеєр не створено: {err}"),
                }
                MINI_BUILDING.store(false, Ordering::Relaxed);
            });
        }
    }
}

fn open_mini(app: &AppHandle, mini: &WebviewWindow) {
    MINI_PLACING.store(true, Ordering::Relaxed);
    place_mini(mini);
    show_window(mini);
    // Align again on the main thread after showing, so that Windows/WebView2 have time to apply the
    // DPI.
    let mini_again = mini.clone();
    if mini
        .run_on_main_thread(move || {
            place_mini(&mini_again);
            let _ = mini_again.set_focus();
            MINI_PLACING.store(false, Ordering::Relaxed);
        })
        .is_err()
    {
        MINI_PLACING.store(false, Ordering::Relaxed);
    }
    if app.state::<Shared>().config.locked().mini_hides_main {
        if let Some(main) = app.get_webview_window("main").filter(|main| main.is_visible().unwrap_or(false)) {
            hide_window(&main);
            MAIN_HIDDEN_BY_MINI.store(true, Ordering::Relaxed);
        }
    }
}

pub(crate) fn hide_mini(app: &AppHandle) {
    if let Some(mini) = app.get_webview_window("mini") {
        hide_window(&mini);
    }
    if MAIN_HIDDEN_BY_MINI.load(Ordering::Relaxed) {
        show_main_window(app);
    }
}

fn mini_size() -> (f64, f64) {
    let text_scale = (MINI_TEXT_SCALE.load(Ordering::Relaxed) as f64 / 1000.0).clamp(1.0, 2.0);
    let w = (MINI_FIT_W.load(Ordering::Relaxed) as f64).max(MINI_W);
    let h = if MINI_EXPANDED.load(Ordering::Relaxed) {
        MINI_H_EXPANDED
    } else {
        (MINI_FIT_H.load(Ordering::Relaxed) as f64).max(MINI_H)
    };
    (w * text_scale, h * text_scale)
}

/// Where the main window is now (or was last, if minimised) – physical pixels.
fn main_rect(app: &AppHandle) -> Option<placement::Rect> {
    let main = app.get_webview_window("main")?;
    if !main.is_minimized().unwrap_or(false) {
        if let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) {
            return Some(placement::Rect { x: pos.x, y: pos.y, w: size.width, h: size.height });
        }
    }
    app.state::<Shared>().window_saved.locked().rect
}

/// Puts the mini player on the required monitor. The size is in physical pixels of that very
/// monitor: otherwise a window created on a monitor with another scale stays too small and
/// cuts off its content.
fn place_mini(mini: &WebviewWindow) {
    let app = mini.app_handle();
    let shared = app.state::<Shared>();
    let wanted = shared.config.locked().mini_monitor.clone();
    let saved = shared.window_saved.locked().mini;
    if let Some(rect) = placement::choose_mini(saved, main_rect(app), &screens(mini), &wanted, mini_size(), MINI_MARGIN) {
        let _ = mini.set_position(PhysicalPosition::new(rect.x, rect.y));
        let _ = mini.set_size(PhysicalSize::new(rect.w, rect.h));
    }
}

/// The mini player was dragged to a monitor with another scale: keep its logical size (Windows
/// itself does not do so when "Show window contents while dragging" is off).
pub(crate) fn mini_scale_changed(window: &Window, scale: f64) {
    let mini = window.clone();
    let _ = window.run_on_main_thread(move || {
        let (w, h) = placement::physical(mini_size(), scale);
        let _ = mini.set_size(PhysicalSize::new(w, h));
    });
}

pub(crate) fn register_hotkeys(app: &AppHandle, keys: &config::Hotkeys) {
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

pub(crate) fn build_main_window(app: &AppHandle) -> tauri::Result<()> {
    let minimized = std::env::args().any(|arg| arg == MINIMIZED_ARG);
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Nota")
        .inner_size(MAIN_SIZE.default.0, MAIN_SIZE.default.1)
        .min_inner_size(MAIN_SIZE.min.0, MAIN_SIZE.min.1)
        .center()
        .visible(false)
        .decorations(false)
        .theme(Some(tauri::Theme::Dark))
        .background_color(MAIN_BACKGROUND)
        .additional_browser_args(&browser_args())
        .build()?;
    let shared = app.state::<Shared>();
    let wanted = shared.config.locked().window_monitor.clone();
    place_main(&window, &wanted);
    if shared.window_saved.locked().maximized {
        let _ = window.maximize();
    }
    if minimized {
        hide_window(&window);
    } else {
        let _ = window.show();
    }
    #[cfg(windows)]
    taskbar::init(&window);
    Ok(())
}

pub(crate) fn screens(window: &WebviewWindow) -> Vec<placement::Screen> {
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
    let sizes = placement::Sizes { frame: frame(window), ..MAIN_SIZE };
    if let Some(rect) = placement::choose(saved, &screens(window), wanted, sizes) {
        let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
        let _ = window.set_size(PhysicalSize::new(rect.w, rect.h));
    }
}

/// Frame and title bar of a non-maximised window around the page, logical pixels.
fn frame(window: &WebviewWindow) -> (f64, f64) {
    let (Ok(outer), Ok(inner)) = (window.outer_size(), window.inner_size()) else { return (0.0, 0.0) };
    let scale = window.scale_factor().unwrap_or(1.0);
    (outer.width.saturating_sub(inner.width) as f64 / scale, outer.height.saturating_sub(inner.height) as f64 / scale)
}

/// Whether the window is maximised, according to Windows itself. tao updates `is_maximized()` only in
/// WM_SIZE, while `Moved` comes earlier (from WM_WINDOWPOSCHANGED), so on maximising the full-screen geometry
/// would be recorded as the normal one.
fn maximized(window: &Window) -> bool {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        use ::windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsZoomed};
        return unsafe { IsZoomed(HWND(hwnd.0)) }.as_bool();
    }
    window.is_maximized().unwrap_or(false)
}

pub(crate) fn remember_main(window: &Window) {
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let shared = window.state::<Shared>();
    let maximized = maximized(window);
    {
        let mut saved = shared.window_saved.locked();
        saved.maximized = maximized;
        if !maximized {
            if let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
                saved.rect = Some(placement::Rect { x: pos.x, y: pos.y, w: size.width, h: size.height });
            }
        }
    }
    save_window_later(window.app_handle());
}

pub(crate) fn remember_mini(window: &Window) {
    if MINI_PLACING.load(Ordering::Relaxed) || !window.is_visible().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
    window.state::<Shared>().window_saved.locked().mini = Some(placement::Rect { x: pos.x, y: pos.y, w: size.width, h: size.height });
    save_window_later(window.app_handle());
}

/// Writes window.json a second after the last movement of the window.
fn save_window_later(app: &AppHandle) {
    let generation = app.state::<Shared>().window_moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        if app.state::<Shared>().window_moves.load(Ordering::Relaxed) == generation {
            save_window(&app);
        }
    });
}

pub(crate) fn save_window(app: &AppHandle) {
    let shared = app.state::<Shared>();
    if let Some(path) = &shared.window_file {
        let saved = shared.window_saved.locked().clone();
        placement::save(path, &saved);
    }
}

#[derive(Serialize)]
pub(crate) struct MonitorInfo {
    id: String,
    label: String,
    primary: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MonitorsView {
    selected: String,
    mini: String,
    mini_hides_main: bool,
    monitors: Vec<MonitorInfo>,
}

#[tauri::command]
pub(crate) fn monitors_get(window: WebviewWindow, shared: State<'_, Shared>) -> MonitorsView {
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
    let cfg = shared.config.locked();
    MonitorsView { selected: cfg.window_monitor.clone(), mini: cfg.mini_monitor.clone(), mini_hides_main: cfg.mini_hides_main, monitors }
}

/// `mini` – choosing the monitor for the mini player (`"same"`, `""` or a name), otherwise for
/// the main window.
#[tauri::command]
pub(crate) fn monitor_set(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>, id: String, mini: Option<bool>) {
    let mini = mini.unwrap_or(false);
    {
        let mut cfg = shared.config.locked();
        if mini {
            cfg.mini_monitor = id.clone();
        } else {
            cfg.window_monitor = id.clone();
        }
        config::save(&app, &cfg);
    }
    if mini {
        if let Some(mini) = app.get_webview_window("mini").filter(|w| w.is_visible().unwrap_or(false)) {
            place_mini(&mini);
        }
        return;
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

#[tauri::command]
pub(crate) fn mini_hides_main_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    let mut cfg = shared.config.locked();
    cfg.mini_hides_main = on;
    config::save(&app, &cfg);
}

#[tauri::command]
pub(crate) fn cover_motion_get(shared: State<'_, Shared>) -> bool {
    shared.config.locked().cover_motion
}

#[tauri::command]
pub(crate) fn cover_motion_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    let mut cfg = shared.config.locked();
    cfg.cover_motion = on;
    config::save(&app, &cfg);
}

/// Whether the window is completely covered by others: then nobody sees the cover moving. Chromium will
/// not say so itself – its occlusion detection is turned off by a flag (`BROWSER_ARGS`). Translucent
/// windows (overlays) do not count.
#[tauri::command]
pub(crate) fn window_covered(window: WebviewWindow) -> bool {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        return unsafe { covered(::windows::Win32::Foundation::HWND(hwnd.0)) };
    }
    let _ = window;
    false
}

#[cfg(windows)]
unsafe fn covered(hwnd: ::windows::Win32::Foundation::HWND) -> bool {
    use ::windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE},
            Gdi::{CombineRgn, CreateRectRgnIndirect, DeleteObject, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, NULLREGION, RGN_AND, RGN_DIFF},
        },
        UI::WindowsAndMessaging::{GetWindow, GetWindowLongW, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GW_HWNDPREV, WS_EX_LAYERED, WS_EX_TRANSPARENT},
    };
    unsafe fn attribute<T: Default>(hwnd: HWND, name: DWMWINDOWATTRIBUTE) -> T {
        let mut value = T::default();
        let _ = unsafe { DwmGetWindowAttribute(hwnd, name, (&mut value as *mut T).cast(), size_of::<T>() as u32) };
        value
    }
    unsafe {
        if attribute::<u32>(hwnd, DWMWA_CLOAKED) != 0 {
            return true;
        }
        let left = CreateRectRgnIndirect(&attribute::<RECT>(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS));
        // A maximised window extends a few pixels past the monitor: nothing will cover
        // those.
        if IsZoomed(hwnd).as_bool() {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                let screen = CreateRectRgnIndirect(&info.rcMonitor);
                CombineRgn(Some(left), Some(left), Some(screen), RGN_AND);
                let _ = DeleteObject(screen.into());
            }
        }
        let mut hidden = false;
        let mut above = GetWindow(hwnd, GW_HWNDPREV);
        while let Ok(other) = above {
            let style = GetWindowLongW(other, GWL_EXSTYLE) as u32;
            let solid = style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) == 0;
            if solid && IsWindowVisible(other).as_bool() && !IsIconic(other).as_bool() && attribute::<u32>(other, DWMWA_CLOAKED) == 0 {
                let area = CreateRectRgnIndirect(&attribute::<RECT>(other, DWMWA_EXTENDED_FRAME_BOUNDS));
                hidden = CombineRgn(Some(left), Some(left), Some(area), RGN_DIFF) == NULLREGION;
                let _ = DeleteObject(area.into());
                if hidden {
                    break;
                }
            }
            above = GetWindow(other, GW_HWNDPREV);
        }
        let _ = DeleteObject(left.into());
        hidden
    }
}

pub(crate) fn build_engine_window(app: &AppHandle, cfg: &config::Config) -> tauri::Result<()> {
    let home = engine_home();
    let host = home.host_str().unwrap_or("music.youtube.com").to_string();
    let url = if cfg.service == Source::Spotify {
        start_asleep();
        "about:blank".parse().expect("about:blank")
    } else {
        home
    };

    let mut builder = WebviewWindowBuilder::new(app, "engine", WebviewUrl::External(url))
        .title(tr("Nota – вхід у YouTube Music"))
        .inner_size(1100.0, 760.0)
        .center()
        .visible(false)
        .skip_taskbar(false)
        .additional_browser_args(&browser_args())
        .initialization_script(engine_script(&host));
    if !cfg.user_agent.trim().is_empty() {
        builder = builder.user_agent(cfg.user_agent.trim());
    }
    let engine = builder.build()?;
    #[cfg(windows)]
    trim_engine(&engine);
    Ok(())
}

/// Shows the engine window (account sign-in) with the page as it is: a person needs the images
/// and fonts.
pub(crate) fn show_engine(engine: &WebviewWindow) {
    if service::is_spotify(&engine.state::<Shared>()) {
        return;
    }
    ENGINE_TRIM.store(false, Ordering::Relaxed);
    wake_engine(engine.app_handle());
    let _ = engine.show();
    let _ = engine.set_focus();
}

pub(crate) fn hide_engine(app: &AppHandle) {
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.hide();
    }
    ENGINE_TRIM.store(true, Ordering::Relaxed);
}

/// Request filter of the hidden engine page: images, fonts and telemetry get an empty 204 response
/// (which ones – see `engine_blocks`). The filters are narrow, so that audio and the API do not go
/// through the handler. We answer only on https: `http://*.localhost` (Tauri IPC) is handled by
/// wry's own handler.
#[cfg(windows)]
fn trim_engine(engine: &WebviewWindow) {
    use webview2_com::{
        take_pwstr,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_22, COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        },
        WebResourceRequestedEventHandler,
    };
    use ::windows::core::{Interface, HSTRING, PWSTR};
    const FILTERS: [(&str, COREWEBVIEW2_WEB_RESOURCE_CONTEXT); 5] = [
        ("*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE),
        ("*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT),
        ("https://music.youtube.com/youtubei/v1/log_event*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
        ("https://play.google.com/log*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
        ("https://*google-analytics.com/*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
    ];
    let result = engine.with_webview(|webview| unsafe {
        let env = webview.environment();
        let Ok(core) = webview.controller().CoreWebView2() else { return };
        // As in wry: the new API also sees requests of the service worker.
        let core22 = core.cast::<ICoreWebView2_22>().ok();
        for (uri, context) in FILTERS {
            let uri = HSTRING::from(uri);
            let added = match &core22 {
                Some(core22) => core22.AddWebResourceRequestedFilterWithRequestSourceKinds(&uri, context, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL),
                None => core.AddWebResourceRequestedFilter(&uri, context),
            };
            if let Err(err) = added {
                log::warn!("фільтр двигуна {uri}: {err}");
            }
        }
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = PWSTR::null();
            args.Request()?.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            args.ResourceContext(&mut context)?;
            let asset = ENGINE_TRIM.load(Ordering::Relaxed)
                && matches!(context, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT);
            if engine_blocks(&uri, asset) {
                args.SetResponse(&env.CreateWebResourceResponse(None, 204, &HSTRING::from("No Content"), &HSTRING::new())?)?;
            }
            Ok(())
        }));
        let mut token = 0;
        if let Err(err) = core.add_WebResourceRequested(&handler, &mut token) {
            log::warn!("фільтр двигуна не підключено: {err}");
        }
    });
    if let Err(err) = result {
        log::warn!("фільтр двигуна не підключено: {err}");
    }
}

/// The position and size in monitor pixels are set by `place_mini` on every opening.
/// Created only when first opened (`toggle_mini`) – and not from the event thread.
fn build_mini_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let on_top = app.state::<Shared>().config.locked().mini_always_on_top;
    WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("mini.html".into()))
        .title(tr("Nota – міні-плеєр"))
        .inner_size(MINI_W, MINI_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(on_top)
        .visible(false)
        .additional_browser_args(&browser_args())
        .build()
}

pub(crate) fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let show = MenuItemBuilder::with_id("show", tr("Показати Nota")).build(app)?;
    let mini = MenuItemBuilder::with_id("mini", tr("Міні-плеєр")).build(app)?;
    let toggle = MenuItemBuilder::with_id("toggle", tr("Пауза / відтворення")).build(app)?;
    let next = MenuItemBuilder::with_id("next", tr("Наступний трек")).build(app)?;
    let previous = MenuItemBuilder::with_id("previous", tr("Попередній трек")).build(app)?;
    let engine = MenuItemBuilder::with_id("engine", tr("Вікно YouTube Music (вхід в акаунт)"))
        .enabled(!service::is_spotify(&app.state::<Shared>()))
        .build(app)?;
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

/// Tray menu for the current language and service.
pub(crate) fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("nota-tray") else { return };
    match tray_menu(app) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(err) => log::warn!("меню трея: {err}"),
    }
}

pub(crate) fn build_tray(app: &AppHandle) -> tauri::Result<()> {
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
                    show_engine(&engine);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_known_argument_controls_playback() {
        assert_eq!(launch_action(&["nota.exe", "--next"]), Some("next"));
        assert_eq!(launch_action(&["nota.exe", "--previous"]), Some("previous"));
        assert_eq!(launch_action(&["nota.exe", "--toggle"]), Some("toggle"));
        // Anything else only shows the window.
        for args in [
            &["nota.exe"][..],
            &["nota.exe", "--show"],
            &["nota.exe", "--minimized"],
            &["nota.exe", "next"],
            &["nota.exe", "--NEXT"],
            &["nota.exe", "--next "],
            &["nota.exe", "--quit"],
            &["nota.exe", "--next", "--next"],
            &["nota.exe", "nota://listen/abcdef", "--next"],
            &["nota.exe", "nota://listen/abcdef"],
        ] {
            assert_eq!(launch_action(args), None, "{args:?}");
        }
    }
}
