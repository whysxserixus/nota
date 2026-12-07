use std::{
    cell::RefCell,
    ffi::c_void,
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use crate::i18n::tr;
use tauri::{
    window::{ProgressBarState, ProgressBarStatus},
    AppHandle, Manager, WebviewWindow,
};
use windows::{
    core::w,
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{
            CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
            DIB_RGB_COLORS,
        },
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{
                DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THUMBBUTTON,
                THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP,
            },
            WindowsAndMessaging::{
                CreateIconIndirect, DestroyIcon, RegisterWindowMessageW, HICON, ICONINFO,
                SM_CXSMICON, WM_COMMAND,
            },
        },
    },
};

const SUBCLASS_ID: usize = 0x4E6F_7461;
const BTN_PREVIOUS: u32 = 0x4E01;
const BTN_TOGGLE: u32 = 0x4E02;
const BTN_NEXT: u32 = 0x4E03;
const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Buttons {
    enabled: bool,
    paused: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    None,
    Loading,
    Normal(u64),
    Paused(u64),
}

impl Progress {
    fn same_kind(self, other: Progress) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    fn state(self) -> ProgressBarState {
        let (status, progress) = match self {
            Progress::None => (ProgressBarStatus::None, None),
            Progress::Loading => (ProgressBarStatus::Indeterminate, None),
            Progress::Normal(p) => (ProgressBarStatus::Normal, Some(p)),
            Progress::Paused(p) => (ProgressBarStatus::Paused, Some(p)),
        };
        ProgressBarState { status: Some(status), progress }
    }
}

struct Status {
    buttons: Buttons,
    progress: Option<(Progress, Instant)>,
}

static STATUS: Mutex<Status> = Mutex::new(Status {
    buttons: Buttons { enabled: false, paused: true },
    progress: None,
});
static APP: OnceLock<AppHandle> = OnceLock::new();
static CREATED_MSG: AtomicU32 = AtomicU32::new(0);

struct Ui {
    hwnd: HWND,
    taskbar: ITaskbarList3,
    icons: Option<Icons>,
    added: bool,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn status() -> std::sync::MutexGuard<'static, Status> {
    STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn init(window: &WebviewWindow) {
    let hwnd = match window.hwnd() {
        Ok(h) => HWND(h.0),
        Err(e) => {
            log::warn!("панель задач: немає HWND головного вікна: {e}");
            return;
        }
    };
    let _ = APP.set(window.app_handle().clone());
    let taskbar: ITaskbarList3 =
        match unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) } {
            Ok(t) => t,
            Err(e) => {
                log::warn!("панель задач: ITaskbarList3 недоступний: {e}");
                return;
            }
        };
    if let Err(e) = unsafe { taskbar.HrInit() } {
        log::warn!("панель задач: HrInit: {e}");
        return;
    }
    CREATED_MSG.store(unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }, Ordering::Relaxed);
    let _ = UI.try_with(|ui| {
        *ui.borrow_mut() = Some(Ui { hwnd, taskbar, icons: None, added: false });
    });
    if !unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0) }.as_bool() {
        log::warn!("панель задач: не вдалося підкласувати вікно");
        return;
    }
    sync_buttons(Sync::Init);
}

pub fn update(app: &AppHandle, has_track: bool, paused: bool, status_name: &str, position: f64, duration: f64) {
    let buttons = Buttons { enabled: has_track, paused };
    let progress = if !has_track {
        Progress::None
    } else if matches!(status_name, "loading" | "ad") {
        Progress::Loading
    } else {
        let percent = if duration > 0.0 {
            (position / duration * 100.0).clamp(0.0, 100.0).round() as u64
        } else {
            0
        };
        if paused {
            Progress::Paused(percent)
        } else {
            Progress::Normal(percent)
        }
    };
    let (buttons_changed, progress_changed) = {
        let mut st = status();
        let buttons_changed = st.buttons != buttons;
        st.buttons = buttons;
        let progress_changed = match st.progress {
            Some((last, _)) if last == progress => false,
            Some((last, at)) if last.same_kind(progress) => at.elapsed() >= PROGRESS_INTERVAL,
            _ => true,
        };
        if progress_changed {
            st.progress = Some((progress, Instant::now()));
        }
        (buttons_changed, progress_changed)
    };
    if buttons_changed {
        if let Err(e) = app.run_on_main_thread(|| sync_buttons(Sync::Update)) {
            log::warn!("панель задач: {e}");
        }
    }
    if progress_changed {
        apply_progress(app, progress);
    }
}

fn apply_progress(app: &AppHandle, progress: Progress) {
    if let Some(window) = app.get_webview_window("main") {
        if let Err(e) = window.set_progress_bar(progress.state()) {
            log::warn!("панель задач: прогрес: {e}");
        }
    }
}

pub fn refresh(app: &AppHandle) {
    if let Err(e) = app.run_on_main_thread(|| sync_buttons(Sync::Update)) {
        log::warn!("панель задач: {e}");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sync {
    Init,
    Created,
    Update,
}

fn sync_buttons(mode: Sync) {
    let buttons = status().buttons;
    let _ = UI.try_with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else { return };
        let Some(ui) = slot.as_mut() else { return };
        let mut old_icons = None;
        if mode != Sync::Update || ui.icons.is_none() {
            let size = icon_size(ui.hwnd);
            let light = light_theme();
            let stale = ui.icons.as_ref().is_none_or(|i| i.size != size || i.light != light);
            if stale {
                match Icons::new(size, light) {
                    Some(icons) => old_icons = ui.icons.replace(icons),
                    None => log::warn!("панель задач: не вдалося створити іконки"),
                }
            }
        }
        let Some(icons) = ui.icons.as_ref() else { return };
        let list = icons.buttons(buttons);
        let result = match mode {
            Sync::Init | Sync::Created => match unsafe { ui.taskbar.ThumbBarAddButtons(ui.hwnd, &list) } {
                Ok(()) => {
                    ui.added = true;
                    Ok(())
                }
                Err(_) if ui.added => unsafe { ui.taskbar.ThumbBarUpdateButtons(ui.hwnd, &list) },
                Err(_) if mode == Sync::Init => Ok(()),
                Err(e) => Err(e),
            },
            Sync::Update if ui.added => unsafe { ui.taskbar.ThumbBarUpdateButtons(ui.hwnd, &list) },
            Sync::Update => Ok(()),
        };
        if let Err(e) = result {
            log::warn!("панель задач: кнопки: {e}");
        }
        drop(old_icons);
    });
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_COMMAND && ((wparam.0 >> 16) & 0xFFFF) as u32 == THBN_CLICKED {
        let action = match (wparam.0 & 0xFFFF) as u32 {
            BTN_PREVIOUS => Some("previous"),
            BTN_TOGGLE => Some("toggle"),
            BTN_NEXT => Some("next"),
            _ => None,
        };
        if let (Some(action), Some(app)) = (action, APP.get()) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { crate::do_control(&app, action, None) });
            return LRESULT(0);
        }
    } else if msg != 0 && msg == CREATED_MSG.load(Ordering::Relaxed) {
        sync_buttons(Sync::Created);
        let last = status().progress.map(|(p, _)| p);
        if let (Some(progress), Some(app)) = (last, APP.get()) {
            apply_progress(app, progress);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[derive(Clone, Copy)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}

impl Glyph {
    fn covers(self, x: f32, y: f32) -> bool {
        match self {
            Glyph::Previous => Glyph::Next.covers(1.0 - x, y),
            Glyph::Next => {
                let bar = (0.70..=0.80).contains(&x) && (0.24..=0.76).contains(&y);
                let tri = (0.20..=0.70).contains(&x) && (y - 0.5).abs() <= 0.26 * (0.70 - x) / 0.5;
                bar || tri
            }
            Glyph::Play => (0.28..=0.80).contains(&x) && (y - 0.5).abs() <= 0.32 * (0.80 - x) / 0.52,
            Glyph::Pause => {
                (0.20..=0.80).contains(&y)
                    && ((0.27..=0.43).contains(&x) || (0.57..=0.73).contains(&x))
            }
        }
    }

    fn pixels(self, size: i32, (r, g, b): (u8, u8, u8)) -> Vec<u8> {
        const SS: usize = 4;
        let n = size.max(1) as usize;
        let mut out = vec![0u8; n * n * 4];
        for py in 0..n {
            for px in 0..n {
                let mut hits = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / n as f32;
                        let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / n as f32;
                        hits += self.covers(x, y) as usize;
                    }
                }
                if hits > 0 {
                    let i = (py * n + px) * 4;
                    out[i..i + 4].copy_from_slice(&[b, g, r, (hits * 255 / (SS * SS)) as u8]);
                }
            }
        }
        out
    }
}

struct Icons {
    size: i32,
    light: bool,
    previous: HICON,
    play: HICON,
    pause: HICON,
    next: HICON,
}

impl Icons {
    fn new(size: i32, light: bool) -> Option<Icons> {
        let color = if light { (0x1F, 0x1F, 0x1F) } else { (0xFF, 0xFF, 0xFF) };
        let mut made = Vec::with_capacity(4);
        for glyph in [Glyph::Previous, Glyph::Play, Glyph::Pause, Glyph::Next] {
            match make_icon(size, &glyph.pixels(size, color)) {
                Some(icon) => made.push(icon),
                None => {
                    for icon in made {
                        let _ = unsafe { DestroyIcon(icon) };
                    }
                    return None;
                }
            }
        }
        Some(Icons { size, light, previous: made[0], play: made[1], pause: made[2], next: made[3] })
    }

    fn buttons(&self, state: Buttons) -> [THUMBBUTTON; 3] {
        let flags = if state.enabled { THBF_ENABLED } else { THBF_DISABLED };
        let (toggle_icon, toggle_tip) =
            if state.paused { (self.play, tr("Відтворити")) } else { (self.pause, tr("Пауза")) };
        [
            button(BTN_PREVIOUS, self.previous, tr("Попередній трек"), flags),
            button(BTN_TOGGLE, toggle_icon, toggle_tip, flags),
            button(BTN_NEXT, self.next, tr("Наступний трек"), flags),
        ]
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        for icon in [self.previous, self.play, self.pause, self.next] {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

fn button(id: u32, icon: HICON, tip: &str, flags: windows::Win32::UI::Shell::THUMBBUTTONFLAGS) -> THUMBBUTTON {
    let mut sz_tip = [0u16; 260];
    for (slot, unit) in sz_tip.iter_mut().take(259).zip(tip.encode_utf16()) {
        *slot = unit;
    }
    THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        iBitmap: 0,
        hIcon: icon,
        szTip: sz_tip,
        dwFlags: flags,
    }
}

fn make_icon(size: i32, bgra: &[u8]) -> Option<HICON> {
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size,
        biHeight: -size,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    let mut bits: *mut c_void = std::ptr::null_mut();
    unsafe {
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(color.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
        let stride = ((size as usize + 15) / 16) * 2;
        let mask_bits = vec![0u8; stride * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.ok()
    }
}

fn icon_size(hwnd: HWND) -> i32 {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd)) };
    if size > 0 {
        size
    } else {
        16
    }
}

fn light_theme() -> bool {
    let mut value: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut len),
        )
    };
    result == ERROR_SUCCESS && value != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_are_drawn_inside_the_icon() {
        for glyph in [Glyph::Previous, Glyph::Play, Glyph::Pause, Glyph::Next] {
            let px = glyph.pixels(16, (255, 255, 255));
            let area = px.chunks(4).map(|p| p[3] as f32 / 255.0).sum::<f32>();
            assert!((38.0..=64.0).contains(&area), "площа знака {area}");
            assert!(px[..16 * 4].chunks(4).all(|p| p[3] == 0));
        }
    }

    #[test]
    fn previous_mirrors_next() {
        let prev = Glyph::Previous.pixels(16, (255, 255, 255));
        let next = Glyph::Next.pixels(16, (255, 255, 255));
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(prev[(y * 16 + x) * 4 + 3], next[(y * 16 + 15 - x) * 4 + 3]);
            }
        }
    }
}
