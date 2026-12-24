//! Таймер сну: пауза через N хвилин або в кінці треку. Перед паузою звук плавно стихає – це робить
//! сторінка двигуна (`inject.js`: `doze`, `sleep-tail`) або плеєр Spotify (`doze`, `fade`), а час і стан тримає Rust, тож усе працює
//! зі схованими вікнами й однаково видно з ПК і з пульта.

use crate::*;

const FADE: Duration = Duration::from_secs(12);
const MAX_MINUTES: u32 = 12 * 60;
/// Стільки після паузи чекаємо трек, який саме вантажився: він не має заграти, коли все вже спить.
const SETTLE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Off,
    Time {
        minutes: u32,
        until: Instant,
    },
    TrackEnd,
}

#[derive(Default)]
struct Timer {
    mode: Mode,
    /// Звук уже стихає.
    fading: bool,
    /// Росте з кожною зміною: старий відлік бачить, що він уже не свій.
    turn: u64,
}

impl Timer {
    fn set(&mut self, mode: Mode) -> u64 {
        *self = Timer { mode, fading: false, turn: self.turn + 1 };
        self.turn
    }

    /// Трек дограв сам. Чи зупинитися на цьому: у режимі «в кінці треку» або коли звук уже стихає.
    fn takes_track_end(&mut self) -> bool {
        let stop = self.fading || self.mode == Mode::TrackEnd;
        if stop {
            self.set(Mode::Off);
        }
        stop
    }

    fn view(&self, now: Instant) -> View {
        match self.mode {
            Mode::Off => View { mode: "off", minutes: 0, left: 0 },
            Mode::Time { minutes, until } => View { mode: "time", minutes, left: until.saturating_duration_since(now).as_secs() },
            Mode::TrackEnd => View { mode: "track", minutes: 0, left: 0 },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct View {
    mode: &'static str,
    /// Скільки хвилин вибрано і скільки секунд лишилося.
    minutes: u32,
    left: u64,
}

static TIMER: LazyLock<Mutex<Timer>> = LazyLock::new(Mutex::default);

fn view() -> View {
    TIMER.locked().view(Instant::now())
}

fn emit(app: &AppHandle) {
    let _ = app.emit("sleep-timer", view());
}

#[tauri::command]
pub(crate) fn sleep_get() -> View {
    view()
}

/// `minutes` – пауза через стільки хвилин, `track` – у кінці треку, без обох – вимкнути.
#[tauri::command]
pub(crate) fn sleep_set(app: AppHandle, minutes: Option<u32>, track: Option<bool>) -> Result<View, String> {
    let mode = match (minutes, track.unwrap_or(false)) {
        (_, true) => Mode::TrackEnd,
        (None, false) => Mode::Off,
        (Some(minutes @ 1..=MAX_MINUTES), false) => Mode::Time { minutes, until: Instant::now() + Duration::from_secs(u64::from(minutes) * 60) },
        (Some(_), false) => return Err(trf("Таймер сну – від 1 до {max} хвилин", &[("max", &MAX_MINUTES)])),
    };
    let (turn, was_fading) = {
        let mut timer = TIMER.locked();
        let fading = timer.fading;
        (timer.set(mode), fading)
    };
    if was_fading {
        doze(&app, 0);
    }
    push(&app);
    if let Mode::Time { until, .. } = mode {
        tauri::async_runtime::spawn(run(app.clone(), turn, until));
    }
    emit(&app);
    Ok(view())
}

/// Стишення в кінці треку двигун робить сам; перезавантажена сторінка про нього не знає, тож шлемо з кожним треком.
pub(crate) fn push(app: &AppHandle) {
    engine_cmd(app, "sleep-tail", &Value::from(tail()));
    spotify::sdk::push_fade(app);
}

/// За скільки секунд до кінця треку починати стишення; 0 – не треба.
pub(crate) fn tail() -> u32 {
    if TIMER.locked().mode == Mode::TrackEnd { FADE.as_secs() as u32 } else { 0 }
}

/// Стишує те, що звучить: сторінку двигуна або плеєр Spotify.
fn doze(app: &AppHandle, ms: u64) {
    if service::is_spotify(&app.state::<Shared>()) {
        spotify::sdk::doze(app, ms);
    } else {
        engine_cmd(app, "doze", &Value::from(ms));
    }
}

async fn run(app: AppHandle, turn: u64, until: Instant) {
    tokio::time::sleep_until((until - FADE).into()).await;
    let fades = !now_playing(&app.state::<Shared>()).paused;
    {
        let mut timer = TIMER.locked();
        if timer.turn != turn {
            return;
        }
        timer.fading = fades;
    }
    if fades {
        // Гість повторює за хостом: поки він у кімнаті, пауза не втримається.
        listen::leave_guest(&app);
        doze(&app, FADE.as_millis() as u64);
        // Після сну ПК `until` уже позаду, а звук усе одно має встигнути стихнути.
        tokio::time::sleep(FADE).await;
    } else {
        tokio::time::sleep_until(until.into()).await;
    }
    {
        let mut timer = TIMER.locked();
        if timer.turn != turn {
            return;
        }
        timer.set(Mode::Off);
    }
    log::info!("таймер сну: пауза");
    emit(&app);
    let settled = Instant::now() + SETTLE;
    while Instant::now() < settled {
        let shared = app.state::<Shared>();
        let np = now_playing(&shared);
        // Черга могла щойно скінчитися: музика стоїть, але мікс для продовження вже вантажиться.
        if np.paused && !shared.playback.locked().radio_pending {
            return;
        }
        if !np.paused && np.status != "loading" {
            source_cmd(&app, "pause", 0.0);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Трек дограв. True – таймер сну спрацював: наступний трек стоїть на паузі на початку.
pub(crate) fn track_ended(app: &AppHandle) -> bool {
    if !TIMER.locked().takes_track_end() {
        return false;
    }
    log::info!("таймер сну: пауза в кінці треку");
    doze(app, 0);
    push(app);
    emit(app);
    listen::leave_guest(app);
    if next_in_queue(&app.state::<Shared>(), true) {
        load_at(app, 0.0, true);
    } else {
        stop_playback(app);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_counts_down_and_never_goes_below_zero() {
        let now = Instant::now();
        let mut timer = Timer::default();
        assert_eq!(timer.view(now), View { mode: "off", minutes: 0, left: 0 });
        timer.set(Mode::Time { minutes: 2, until: now + Duration::from_secs(120) });
        assert_eq!(timer.view(now + Duration::from_secs(30)), View { mode: "time", minutes: 2, left: 90 });
        assert_eq!(timer.view(now + Duration::from_secs(500)).left, 0);
    }

    #[test]
    fn every_change_retires_the_previous_countdown() {
        let mut timer = Timer::default();
        let first = timer.set(Mode::TrackEnd);
        timer.fading = true;
        let second = timer.set(Mode::Off);
        assert_ne!(first, second);
        assert!(!timer.fading);
    }

    #[test]
    fn track_end_stops_only_when_asked_or_already_fading() {
        let mut timer = Timer::default();
        assert!(!timer.takes_track_end());
        timer.set(Mode::Time { minutes: 30, until: Instant::now() + Duration::from_secs(1800) });
        assert!(!timer.takes_track_end());
        assert_ne!(timer.mode, Mode::Off);
        timer.fading = true;
        assert!(timer.takes_track_end());
        assert_eq!(timer.mode, Mode::Off);
        timer.set(Mode::TrackEnd);
        assert!(timer.takes_track_end());
        assert!(!timer.takes_track_end());
    }
}
