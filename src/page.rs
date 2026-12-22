//! Сторінка головного вікна: поки Nota довго в треї, її вивантажено (about:blank), а на показ вона вантажиться знову.
//! Вікно лишається тим самим: на його HWND тримаються місце на екрані, кнопки панелі задач, медіаклавіші
//! й блимання при пейрингу. Що було відкрито, запам'ятовує й відновлює сама сторінка (`ui/rest.js`).

use crate::*;
use std::sync::atomic::AtomicU8;

const PAGE_REST: Duration = Duration::from_secs(5 * 60);
/// Тост, який не було кому показати, застаріває.
const NOTICE_TTL: Duration = Duration::from_secs(10);

/// Вантажиться: слухачів подій ще нема.
const COMING: u8 = 0;
const HERE: u8 = 1;
const GONE: u8 = 2;
/// Змінюється лише в головному потоці, разом із `navigate`: показ і вивантаження не переплітаються.
static PAGE: AtomicU8 = AtomicU8::new(COMING);
/// Росте з кожним хованням і показом: старий відлік бачить, що він уже не свій.
static TURN: AtomicU64 = AtomicU64::new(0);
static HOME: Mutex<Option<tauri::Url>> = Mutex::new(None);
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

struct Notice {
    at: Instant,
    event: &'static str,
    payload: Value,
}

fn rest_after() -> Duration {
    // Лише для перевірки в debug-збірці: `NOTA_PAGE_REST=10` – вивантажити через 10 с.
    #[cfg(debug_assertions)]
    if let Some(secs) = std::env::var("NOTA_PAGE_REST").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_secs(secs);
    }
    PAGE_REST
}

fn hidden(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|main| !main.is_visible().unwrap_or(true))
}

/// Головне вікно сховали: через `PAGE_REST` питаємо сторінку, чи можна її вивантажити. Вона відповідає
/// `page_rest` або мовчить, коли відкрито діалог (там міг лишитися набраний текст), – тоді питаємо знову.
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

/// Сторінка запам'ятала своє місце й зняла слухачів подій: далі вона або порожня, або нова.
#[tauri::command]
pub(crate) fn page_rest(window: WebviewWindow) {
    let main = window.clone();
    let _ = window.run_on_main_thread(move || {
        // Перехід обриває відповідь на цю ж команду, і Tauri може надіслати її вдруге іншим каналом.
        if PAGE.load(Ordering::Relaxed) != HERE {
            return;
        }
        let Ok(home) = main.url() else { return };
        *HOME.locked() = Some(home.clone());
        // Вікно встигли показати, поки сторінка збиралась: слухачів уже нема, тож вантажимо її наново.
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

/// Головне вікно показують (або ось-ось покажуть): вивантажену сторінку вантажимо знову.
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

/// Сторінка вже слухає події: віддаємо свіжі повідомлення й запит на пейринг, що прийшли, поки її не було.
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

/// Одноразове повідомлення (тост) усім вікнам і пультам; головне вікно, що саме вантажиться, отримає його потім.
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
