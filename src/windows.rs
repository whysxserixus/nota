//! Вікна `main`/`engine`/`mini`, монітори, трей і глобальні гарячі клавіші.

use crate::*;

const MINI_W: f64 = 440.0;
const MINI_H: f64 = 148.0;
const MINI_H_EXPANDED: f64 = 560.0;
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows --enable-blink-features=AudioVideoTracks";
pub(crate) const MINIMIZED_ARG: &str = "--minimized";
const MAIN_SIZE: placement::Sizes = placement::Sizes { default: (1240.0, 800.0), min: (400.0, 560.0) };

#[tauri::command]
pub(crate) fn toggle_mini_player(app: AppHandle) {
    toggle_mini(&app);
}

#[tauri::command]
pub(crate) fn mini_set_expanded(window: WebviewWindow, expanded: bool) {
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
pub(crate) fn mini_hide(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
pub(crate) fn show_main(app: AppHandle) {
    show_main_window(&app);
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
    if let Some(rect) = placement::choose(saved, &screens(window), wanted, MAIN_SIZE) {
        let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
        let _ = window.set_size(PhysicalSize::new(rect.w, rect.h));
    }
}

pub(crate) fn remember_main(window: &Window) {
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
pub(crate) struct MonitorsView {
    selected: String,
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
    MonitorsView { selected: shared.config.locked().window_monitor.clone(), monitors }
}

#[tauri::command]
pub(crate) fn monitor_set(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>, id: String) {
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

pub(crate) fn build_engine_window(app: &AppHandle, cfg: &config::Config) -> tauri::Result<()> {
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

pub(crate) fn build_mini_window(app: &AppHandle, cfg: &config::Config) -> tauri::Result<()> {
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

pub(crate) fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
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
