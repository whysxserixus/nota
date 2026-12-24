//! Page of the main window: while Nota stays in the tray for long it is unloaded (about:blank), and it loads
//! again when shown. The window stays the same: its HWND holds the place on screen, the taskbar buttons, the
//! media keys and the flashing during pairing. What was open is remembered and restored by the page itself
//! (`ui/rest.js`).

use crate::*;
use std::sync::atomic::AtomicU8;

const PAGE_REST: Duration = Duration::from_secs(5 * 60);
/// A toast that nobody was there to see becomes outdated.
const NOTICE_TTL: Duration = Duration::from_secs(10);

/// Loading: there are no event listeners yet.
const COMING: u8 = 0;
const HERE: u8 = 1;
const GONE: u8 = 2;
/// Changes only on the main thread, together with `navigate`: showing and unloading do not
/// interleave.
static PAGE: AtomicU8 = AtomicU8::new(COMING);
/// Grows with every hide and show: an old countdown sees that it is no longer valid.
static TURN: AtomicU64 = AtomicU64::new(0);
static HOME: Mutex<Option<tauri::Url>> = Mutex::new(None);
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

struct Notice {
    at: Instant,
    event: &'static str,
    payload: Value,
}

fn rest_after() -> Duration {
    // Only for checks in a debug build: `NOTA_PAGE_REST=10` – unload after 10 s.
    #[cfg(debug_assertions)]
    if let Some(secs) = std::env::var("NOTA_PAGE_REST").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_secs(secs);
    }
    PAGE_REST
}

fn hidden(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|main| !main.is_visible().unwrap_or(true))
}

/// The main window was hidden: after `PAGE_REST` ask the page whether it can be unloaded. It answers with
/// `page_rest`, or stays silent when a dialog is open (typed text may be left there) – then ask again.
pub(crate) fn rest_later(app: &AppHandle) {
    if !app.state::<Shared>().config.locked().unload_page {
        return;
    }
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(rest_after()).await;
            if TURN.load(Ordering::Relaxed) != turn || !hidden(&app) || PAGE.load(Ordering::Relaxed) == GONE {
                return;
            }
            let _ = app.emit_to("main", "page-rest", ());
        }
    });
}

/// The page remembered its place and removed the event listeners: from here it is either
/// empty or new.
#[tauri::command]
pub(crate) fn page_rest(window: WebviewWindow) {
    let main = window.clone();
    let _ = window.run_on_main_thread(move || {
        // The navigation cuts off the answer to this very command, and Tauri may send it a
        // second time through another channel.
        if PAGE.load(Ordering::Relaxed) != HERE {
            return;
        }
        let Ok(home) = main.url() else { return };
        *HOME.locked() = Some(home.clone());
        // The window was shown while the page was getting ready: the listeners are gone, so
        // load it anew.
        let shown = main.is_visible().unwrap_or(true);
        PAGE.store(if shown { COMING } else { GONE }, Ordering::Relaxed);
        let target = if shown { home } else { "about:blank".parse().expect("about:blank") };
        match main.navigate(target) {
            Ok(()) if shown => {}
            Ok(()) => log::info!("сторінку головного вікна вивантажено"),
            Err(err) => log::warn!("не вдалося вивантажити сторінку головного вікна: {err}"),
        }
    });
}

/// The main window is shown (or is about to be): load the unloaded page again.
pub(crate) fn wake(app: &AppHandle) {
    TURN.fetch_add(1, Ordering::Relaxed);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if PAGE.compare_exchange(GONE, COMING, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return;
        }
        let home = HOME.locked().clone();
        if let (Some(main), Some(home)) = (handle.get_webview_window("main"), home) {
            log::info!("сторінка головного вікна вантажиться знову");
            if let Err(err) = main.navigate(home) {
                log::warn!("не вдалося повернути сторінку головного вікна: {err}");
                PAGE.store(GONE, Ordering::Relaxed);
            }
        }
    });
}

/// The page already listens to events: deliver the fresh messages and the pairing request that came while
/// it was absent.
#[tauri::command]
pub(crate) fn page_ready(app: AppHandle) {
    PAGE.store(HERE, Ordering::Relaxed);
    for notice in fresh(std::mem::take(&mut *NOTICES.locked()), Instant::now()) {
        let _ = app.emit_to("main", notice.event, notice.payload);
    }
    remote::show_pairing(&app);
}

fn fresh(notices: Vec<Notice>, now: Instant) -> Vec<Notice> {
    notices.into_iter().filter(|n| now.duration_since(n.at) < NOTICE_TTL).collect()
}

/// A one-off message (toast) to all windows and remotes; a main window that is still loading gets it later.
pub(crate) fn notice(app: &AppHandle, event: &'static str, payload: impl Serialize) {
    let payload = serde_json::to_value(payload).unwrap_or_default();
    if PAGE.load(Ordering::Relaxed) != HERE {
        let now = Instant::now();
        let mut notices = NOTICES.locked();
        *notices = fresh(std::mem::take(&mut *notices), now);
        notices.push(Notice { at: now, event, payload: payload.clone() });
    }
    let _ = app.emit(event, payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_notices_are_dropped_and_order_is_kept() {
        let start = Instant::now();
        let notice = |after: u64, event| Notice { at: start + Duration::from_secs(after), event, payload: Value::Null };
        let kept = fresh(vec![notice(0, "a"), notice(5, "b"), notice(11, "c")], start + Duration::from_secs(12));
        assert_eq!(kept.iter().map(|n| n.event).collect::<Vec<_>>(), ["b", "c"]);
    }
}
