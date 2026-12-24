//! The enabled service – YouTube Music or Spotify, always exactly one. Switching stops the old one, saves its
//! queue and place in its own file (`session::path`) and brings up the queue of the new one paused. They
//! never work together.

use crate::*;

/// Switches go one at a time, however fast the clicking.
static TURN: Mutex<()> = Mutex::new(());

pub(crate) fn is_spotify(shared: &Shared) -> bool {
    shared.playback.locked().service == Source::Spotify
}

/// For what exists only in YouTube Music.
pub(crate) fn youtube_only(shared: &Shared) -> Result<(), String> {
    if is_spotify(shared) {
        return Err(tr("Зі Spotify це не працює – перемкнись на YouTube Music").into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn service_get(shared: State<'_, Shared>) -> Value {
    serde_json::json!(shared.playback.locked().service)
}

#[tauri::command]
pub(crate) async fn service_set(app: AppHandle, service: String) -> Result<(), String> {
    let service = match service.as_str() {
        "youtube" => Source::Youtube,
        "spotify" => Source::Spotify,
        _ => return Err(tr("невідомий сервіс").into()),
    };
    // Disk and windows – not on the main thread.
    tauri::async_runtime::spawn_blocking(move || switch(&app, service)).await.map_err(|err| err.to_string())
}

fn switch(app: &AppHandle, to: Source) {
    let _turn = TURN.locked();
    let shared = app.state::<Shared>();
    if shared.playback.locked().service == to {
        return;
    }
    // The place is saved while the player is still playing: after stopping, the position
    // cannot be learned any more.
    write_session(app, true, true);
    // Everything the old service was still loading is outdated.
    shared.load_generation.fetch_add(1, Ordering::Relaxed);
    // Guests were searching in the catalogue of the old service.
    remote::party_stop();
    match to {
        Source::Spotify => {
            engine_cmd(app, "pause", &Value::from("now"));
        }
        _ => spotify::sdk::close(app),
    }
    let saved = shared.session.as_deref().map(|path| session::load(&session::path(path, to))).unwrap_or_default();
    let mut listening = stats::Session::default();
    if let (Some(track), Some(listen)) = (saved.current(), saved.listen.as_ref()) {
        if listen.video_id == track.video_id {
            listening.resume(track.clone(), listen.at, listen.seconds);
        }
    }
    let position = saved.position;
    let current = {
        let mut pb = shared.playback.locked();
        pb.switch(to, saved.queue, saved.index.unwrap_or(0));
        pb.current().map(|t| t.video_id.clone())
    };
    if to == Source::Youtube {
        // A player that was just connecting may have opened after the first close.
        spotify::sdk::close(app);
    }
    *shared.resume.locked() = current.map(|video_id| Resume { video_id, start: position, paused: true, sent: false });
    *shared.listening.locked() = listening;
    *shared.rating.locked() = Default::default();
    *shared.spotify.locked() = EngineState::default();
    *shared.lyrics_request.locked() = LyricsRequest::default();
    {
        let mut cfg = shared.config.locked();
        cfg.service = to;
        config::save(app, &cfg);
    }
    match to {
        Source::Spotify => {
            hide_engine(app);
            sleep_engine(app);
        }
        _ => wake_engine(app),
    }
    log::info!("сервіс: {}", if to == Source::Spotify { "Spotify" } else { "YouTube Music" });
    let idle = lyrics::Lyrics::with_status("", "idle");
    *shared.lyrics.locked() = idle.clone();
    let _ = app.emit("service", to);
    let _ = app.emit("lyrics", &idle);
    resend_queue(app);
    emit_player(app);
    refresh_tray(app);
    listen::switched(app);
    if to == Source::Spotify {
        sync::pull(app);
    }
}
