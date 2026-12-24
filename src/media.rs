//! Media keys when there is no media session to borrow: the engine sleeps (its session is unloaded with
//! the YouTube Music page) or Spotify is playing (the SDK player does not know Nota's queue). Then ⏯ ⏭ ⏮
//! on the keyboard (and in the Windows volume panel) are caught by the SMTC session of the main window.
//! Afterwards the page's session works again.

use crate::*;
use ::windows::{
    core::{factory, Ref, HSTRING},
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

/// What the session shows.
#[derive(Clone, Debug, Default, PartialEq)]
struct Show {
    title: String,
    artist: String,
    playing: bool,
}

static WANTED: Mutex<Option<Show>> = Mutex::new(None);
/// The session and the button subscription (to remove it when no longer needed).
static SESSION: Mutex<Option<(SystemMediaTransportControls, i64)>> = Mutex::new(None);

fn wanted(app: &AppHandle) -> Option<Show> {
    let shared = app.state::<Shared>();
    let pb = shared.playback.locked();
    let track = pb.current();
    let spotify = pb.service == Source::Spotify;
    // The local files window has its own media session, like the engine page.
    let files = track.is_some_and(Track::is_local) && app.get_webview_window(local::WINDOW).is_some();
    (spotify || (engine_asleep() && !files)).then(|| Show {
        title: track.map(|t| t.title.clone()).unwrap_or_default(),
        artist: track.map(|t| t.artist.clone()).unwrap_or_default(),
        playing: spotify && (pb.loading || matches!(shared.spotify.locked().status.as_str(), "playing" | "buffering")),
    })
}

/// Opens, updates or removes the session. Called on every state change, so without changes it returns
/// at once.
pub(crate) fn update(app: &AppHandle) {
    let next = wanted(app);
    if std::mem::replace(&mut *WANTED.locked(), next.clone()) == next {
        return;
    }
    let Some(hwnd) = app.get_webview_window("main").and_then(|main| main.hwnd().ok()) else { return };
    // HWND is not Send: a number is passed to the window's thread.
    let hwnd = hwnd.0 as isize;
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // What is wanted may have changed while the call waited its turn: take the latest.
        let result = match WANTED.locked().clone() {
            Some(show) => open(&handle, HWND(hwnd as _), &show),
            None => {
                close();
                Ok(())
            }
        };
        if let Err(err) = result {
            log::warn!("медіаклавіші Nota: {err}");
        }
    });
}

fn open(app: &AppHandle, hwnd: HWND, show: &Show) -> ::windows::core::Result<()> {
    let mut session = SESSION.locked();
    let controls = match &*session {
        Some((controls, _)) => controls.clone(),
        None => {
            let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
            controls.SetIsPlayEnabled(true)?;
            controls.SetIsPauseEnabled(true)?;
            controls.SetIsNextEnabled(true)?;
            controls.SetIsPreviousEnabled(true)?;
            let handle = app.clone();
            let token = controls.ButtonPressed(&TypedEventHandler::new(
                move |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                    let action = match args.ok()?.Button()? {
                        SystemMediaTransportControlsButton::Play | SystemMediaTransportControlsButton::Pause => "toggle",
                        SystemMediaTransportControlsButton::Next => "next",
                        SystemMediaTransportControlsButton::Previous => "previous",
                        _ => return Ok(()),
                    };
                    do_control(&handle, action, None);
                    Ok(())
                },
            ))?;
            controls.SetIsEnabled(true)?;
            *session = Some((controls.clone(), token));
            controls
        }
    };
    controls.SetPlaybackStatus(if show.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
    let display = controls.DisplayUpdater()?;
    display.SetType(MediaPlaybackType::Music)?;
    let music = display.MusicProperties()?;
    music.SetTitle(&HSTRING::from(&show.title))?;
    music.SetArtist(&HSTRING::from(&show.artist))?;
    display.Update()
}

fn close() {
    if let Some((controls, token)) = SESSION.locked().take() {
        let _ = controls.RemoveButtonPressed(token);
        let _ = controls.SetIsEnabled(false);
    }
}
