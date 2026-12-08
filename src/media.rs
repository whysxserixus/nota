//! Медіаклавіші, поки двигун спить. Разом зі сторінкою YouTube Music вивантажується і її медіасесія,
//! тож ⏯ ⏭ ⏮ на клавіатурі (і в панелі гучності Windows) ловить тимчасова сесія SMTC головного вікна.
//! Двигун прокидається – сесію знімаємо, далі знову працює сесія сторінки.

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

/// Сесія й підписка на кнопки (щоб зняти її, коли двигун прокинеться).
static SESSION: Mutex<Option<(SystemMediaTransportControls, i64)>> = Mutex::new(None);

pub(crate) fn start(app: &AppHandle, track: Option<&Track>) {
    let Some(main) = app.get_webview_window("main") else { return };
    let Ok(hwnd) = main.hwnd() else { return };
    // HWND не Send: у потік вікна передаємо число.
    let hwnd = hwnd.0 as isize;
    let (title, artist) = track.map(|t| (t.title.clone(), t.artist.clone())).unwrap_or_default();
    let handle = app.clone();
    let _ = main.run_on_main_thread(move || {
        // Двигун міг прокинутися, поки виклик чекав своєї черги: тоді сесія сторінки вже своя.
        if !engine_asleep() {
            return;
        }
        if let Err(err) = open(&handle, HWND(hwnd as _), &title, &artist) {
            log::warn!("медіаклавіші на час сну двигуна: {err}");
        }
    });
}

fn open(app: &AppHandle, hwnd: HWND, title: &str, artist: &str) -> ::windows::core::Result<()> {
    let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsNextEnabled(true)?;
    controls.SetIsPreviousEnabled(true)?;
    controls.SetPlaybackStatus(MediaPlaybackStatus::Paused)?;
    let display = controls.DisplayUpdater()?;
    display.SetType(MediaPlaybackType::Music)?;
    let music = display.MusicProperties()?;
    music.SetTitle(&HSTRING::from(title))?;
    music.SetArtist(&HSTRING::from(artist))?;
    display.Update()?;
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
    if let Some((old, token)) = SESSION.locked().replace((controls, token)) {
        close(&old, token);
    }
    Ok(())
}

pub(crate) fn stop(app: &AppHandle) {
    let Some((controls, token)) = SESSION.locked().take() else { return };
    let _ = app.run_on_main_thread(move || close(&controls, token));
}

fn close(controls: &SystemMediaTransportControls, token: i64) {
    let _ = controls.RemoveButtonPressed(token);
    let _ = controls.SetIsEnabled(false);
}
