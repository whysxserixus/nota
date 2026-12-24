//! Sleep timer: a pause after N minutes or at the end of the track. Before the pause the sound fades smoothly
//! – this is done by the engine page (`inject.js`: `doze`, `sleep-tail`) or the Spotify player (`doze`,
//! `fade`), while the time and state are kept by Rust, so everything works with hidden windows and looks the
//! same from the PC and the remote.

use crate::*;

const FADE: Duration = Duration::from_secs(12);
const MAX_MINUTES: u32 = 12 * 60;
/// How long after the pause we wait for a track that was just loading: it must not start when
/// everything is already asleep.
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
    /// The sound is already fading.
    fading: bool,
    /// Grows with every change: an old countdown sees that it is no longer valid.
    turn: u64,
}

impl Timer {
    fn set(&mut self, mode: Mode) -> u64 {
        *self = Timer { mode, fading: false, turn: self.turn + 1 };
        self.turn
    }

    /// The track finished by itself. Whether to stop here: in the "at the end of the track"
    /// mode or when the sound is already fading.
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
    /// How many minutes were chosen and how many seconds are left.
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

/// `minutes` – pause after this many minutes, `track` – at the end of the track, neither –
/// turn off.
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

/// The engine does the fade at the end of the track itself; a reloaded page does not know about it, so it is
/// sent with every track.
pub(crate) fn push(app: &AppHandle) {
    engine_cmd(app, "sleep-tail", &Value::from(tail()));
    spotify::sdk::push_fade(app);
}

/// How many seconds before the end of the track to start the fade; 0 – not needed.
pub(crate) fn tail() -> u32 {
    if TIMER.locked().mode == Mode::TrackEnd { FADE.as_secs() as u32 } else { 0 }
}

/// Fades whatever is sounding: the engine page or the Spotify player.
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
        // A guest follows the host: while they are in the room, a pause will not hold.
        listen::leave_guest(&app);
        doze(&app, FADE.as_millis() as u64);
        // After the PC sleeps, `until` is already in the past, but the sound must still
        // have time to fade.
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
        // The queue may have just ended: the music stands still, but a mix to continue with
        // is already loading.
        if np.paused && !shared.playback.locked().radio_pending {
            return;
        }
        if !np.paused && np.status != "loading" {
            source_cmd(&app, "pause", 0.0);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The track finished. True – the sleep timer fired: the next track is paused at its
/// beginning.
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
