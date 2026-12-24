//! Interface commands (Tauri `invoke`) and `remote_invoke` – the same commands from the
//! remote.

use crate::*;

const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&ltmpl=music&continue=https%3A%2F%2Fmusic.youtube.com%2F";

#[tauri::command]
pub(crate) fn lastfm_get(shared: State<'_, Shared>) -> String {
    shared.config.locked().lastfm_user.clone()
}

#[tauri::command]
pub(crate) async fn lastfm_connect(app: AppHandle, shared: State<'_, Shared>) -> Result<String, String> {
    let http = shared.http.clone();
    let token = lastfm::token(&http).await?;
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(lastfm::auth_url(&token)).spawn();
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if let Ok((name, key)) = lastfm::session(&http, &token).await {
            let private = {
                let mut cfg = shared.config.locked();
                cfg.lastfm_user = name.clone();
                cfg.lastfm_session = key.clone();
                config::save(&app, &cfg);
                cfg.private_mode
            };
            let playing = shared.playback.locked().current().map(lastfm_song).filter(|_| !private);
            lastfm_sync(&app, &key, playing).await;
            return Ok(name);
        }
    }
    Err(tr("Не дочекались дозволу на сторінці Last.fm").into())
}

#[tauri::command]
pub(crate) fn lastfm_disconnect(app: AppHandle, shared: State<'_, Shared>) {
    let mut cfg = shared.config.locked();
    cfg.lastfm_user.clear();
    cfg.lastfm_session.clear();
    config::save(&app, &cfg);
}

#[tauri::command]
pub(crate) async fn translate_lyrics(shared: State<'_, Shared>, lines: Vec<String>) -> Result<Value, String> {
    let http = shared.http.clone();
    lyrics::translate(&http, &lines).await
}

#[tauri::command]
pub(crate) fn privacy_get(shared: State<'_, Shared>) -> Value {
    privacy_state(&shared.config.locked())
}

fn privacy_state(cfg: &config::Config) -> Value {
    serde_json::json!({ "discord": cfg.discord_enabled, "lyrics": cfg.discord_lyrics, "spotify": cfg.discord_spotify, "private": cfg.private_mode })
}

#[tauri::command]
pub(crate) fn privacy_set(app: AppHandle, shared: State<'_, Shared>, key: String, on: bool) -> Result<Value, String> {
    let state = {
        let mut cfg = shared.config.locked();
        match key.as_str() {
            "discord" => cfg.discord_enabled = on,
            "lyrics" => cfg.discord_lyrics = on,
            "spotify" => cfg.discord_spotify = on,
            "private" => cfg.private_mode = on,
            _ => return Err(trf("невідоме налаштування: {key}", &[("key", &key)])),
        }
        config::save(&app, &cfg);
        privacy_state(&cfg)
    };
    emit_player(&app);
    let _ = app.emit("privacy", &state);
    Ok(state)
}

#[tauri::command]
pub(crate) fn crossfade_set(app: AppHandle, shared: State<'_, Shared>, seconds: u32) -> Result<(), String> {
    if seconds > 12 {
        return Err(tr("завелика тривалість переходу").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.crossfade = seconds;
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "crossfade", &Value::from(seconds));
    spotify::sdk::push_fade(&app);
    Ok(())
}

#[tauri::command]
pub(crate) fn compressor_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    {
        let mut cfg = shared.config.locked();
        cfg.compressor = on;
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "compressor", &Value::from(on));
}

#[tauri::command]
pub(crate) fn normalize_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    {
        let mut cfg = shared.config.locked();
        cfg.normalize = on;
        config::save(&app, &cfg);
    }
    engine_cmd(&app, "normalize", &Value::from(on));
}

/// `radio`: only `tracks[start]` plays, followed by a radio based on it (like clicking a
/// song in search or on the YTM home page). Otherwise the whole list in order (album,
/// playlist…).
#[tauri::command]
pub(crate) fn play_tracks(app: AppHandle, shared: State<'_, Shared>, tracks: Vec<Track>, start: usize, radio: bool) {
    let before = undo_place(&app);
    listen::leave_guest(&app);
    if !radio {
        if shared.playback.locked().replace(tracks, start) {
            offer_undo(&shared, before);
            load_current(&app);
        }
        return;
    }
    let Some(seed) = tracks.into_iter().nth(start) else { return };
    let seed_id = seed.video_id.clone();
    let load = shared.playback.locked().seed_radio(seed);
    offer_undo(&shared, before);
    if load {
        load_current(&app);
    } else {
        emit_queue(&app);
        emit_player(&app);
    }
    let generation = shared.playback.locked().generation;
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut tracks = radio_tracks(&handle, seed_id.clone()).await;
        tracks.retain(|t| t.video_id != seed_id);
        if handle.state::<Shared>().playback.locked().append_radio(generation, tracks) > 0 {
            emit_queue(&handle);
            emit_player(&handle);
        }
    });
}

#[derive(Serialize)]
pub(crate) struct Added {
    added: usize,
    full: bool,
}

/// Adds as many as fit into the queue and honestly reports how many that was.
#[tauri::command]
pub(crate) fn queue_add(app: AppHandle, shared: State<'_, Shared>, tracks: Vec<Track>, next: bool) -> Added {
    let (start_now, result) = {
        let mut pb = shared.playback.locked();
        let was_empty = pb.current().is_none();
        let added = pb.add(tracks, next);
        (was_empty && pb.index.is_some(), Added { added, full: pb.is_full() })
    };
    if start_now {
        load_current(&app);
    } else if result.added > 0 {
        emit_queue(&app);
        emit_player(&app);
    }
    result
}

pub(crate) fn party_state(app: &AppHandle) -> Value {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);
    let pb = shared.playback.locked();
    let cover = |t: &Track| if t.is_local() { String::new() } else { t.cover.clone() };
    let brief = |t: &Track| serde_json::json!({ "title": t.title, "artist": t.artist, "cover": cover(t) });
    let upcoming: Vec<Value> = match pb.index {
        Some(i) => pb.queue.iter().skip(i + 1).take(10).map(brief).collect(),
        None => Vec::new(),
    };
    serde_json::json!({
        "track": np.track.as_ref().map(brief),
        "paused": np.paused,
        "upcoming": upcoming,
    })
}

pub(crate) fn party_add(app: &AppHandle, track: Value) -> Result<(), String> {
    let track: Track = serde_json::from_value(track).map_err(|_| tr("не той трек").to_string())?;
    let spotify = service::is_spotify(&app.state::<Shared>());
    let known = if spotify { playback::valid_spotify_id(&track.video_id) } else { playback::valid_video_id(&track.video_id) && !track.video_id.is_empty() && !playback::is_local(&track.video_id) };
    if !known {
        return Err(tr("не той трек").into());
    }
    let title = format!("{} – {}", track.title, track.artist);
    if queue_add(app.clone(), app.state(), vec![track], false).added == 0 {
        return Err(tr("Черга заповнена").into());
    }
    page::notice(app, "party-added", title);
    Ok(())
}

#[tauri::command]
pub(crate) fn party_start(app: AppHandle, shared: State<'_, Shared>) -> Result<RemoteInfo, String> {
    if service::is_spotify(&shared) && spotify::silent(&app) {
        return Err(tr("Без Spotify Premium слухати в Nota не можна").into());
    }
    let port = shared.config.locked().remote_port;
    if port == 0 {
        return Err(tr("Сервер пульта вимкнено (remote_port = 0 у config.json)").into());
    }
    let address = remote::lan_address().ok_or(tr("ПК не в мережі"))?;
    let key = remote::party_start();
    let url = format!("http://{address}:{port}/party?k={key}");
    Ok(RemoteInfo { enabled: true, qr_svg: remote::qr_svg(&url).unwrap_or_default(), url, addresses: Vec::new() })
}

#[tauri::command]
pub(crate) fn party_stop() {
    remote::party_stop();
}

#[tauri::command]
pub(crate) fn party_active() -> bool {
    remote::party_key().is_some()
}

#[tauri::command]
pub(crate) async fn image_bytes(url: String) -> Result<tauri::ipc::Response, String> {
    let parsed = reqwest::Url::parse(&url).map_err(|_| tr("погане посилання").to_string())?;
    let host = parsed.host_str().unwrap_or_default().to_string();
    let allowed = ["googleusercontent.com", "ytimg.com", "ggpht.com", "scdn.co", "spotifycdn.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    if parsed.scheme() != "https" || !allowed {
        return Err(tr("не та адреса").into());
    }
    const LIMIT: usize = 8_000_000;
    let too_big = || tr("завелика картинка").to_string();
    let mut response = lyrics::client().get(parsed).send().await.map_err(|e| e.to_string())?;
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(too_big());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub(crate) fn save_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(tr("порожня картинка").into());
    };
    let name: String = request
        .headers()
        .get("name")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("nota")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(60)
        .collect();
    let dir = app.path().picture_dir().map_err(|e| e.to_string())?.join("Nota");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.png", if name.is_empty() { "nota" } else { &name }));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", file.display())).spawn();
    Ok(file.display().to_string())
}

/// The index from the interface may be stale (the queue was changed from the remote or by the radio): the
/// same track must be behind it.
fn same_slot(pb: &Playback, index: usize, video_id: &str) -> bool {
    pb.queue.get(index).is_some_and(|t| t.video_id == video_id)
}

fn stale_queue(app: &AppHandle) -> Result<(), String> {
    resend_queue(app);
    Err(tr("Черга змінилась – спробуй ще раз").into())
}

#[tauri::command]
pub(crate) fn queue_play(app: AppHandle, shared: State<'_, Shared>, index: usize, video_id: String) -> Result<(), String> {
    listen::leave_guest(&app);
    let jumped = {
        let mut pb = shared.playback.locked();
        if !same_slot(&pb, index, &video_id) {
            drop(pb);
            return stale_queue(&app);
        }
        pb.jump(index)
    };
    if jumped {
        load_current(&app);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn queue_remove(app: AppHandle, shared: State<'_, Shared>, index: usize, video_id: String) -> Result<(), String> {
    let (removed_current, has_current) = {
        let mut pb = shared.playback.locked();
        if !same_slot(&pb, index, &video_id) {
            drop(pb);
            return stale_queue(&app);
        }
        (pb.remove(index), pb.current().is_some())
    };
    if removed_current {
        if has_current {
            load_current(&app);
        } else {
            stop_sources(&app);
        }
    }
    emit_queue(&app);
    emit_player(&app);
    Ok(())
}

#[tauri::command]
pub(crate) fn queue_move(app: AppHandle, shared: State<'_, Shared>, from: usize, to: usize) {
    if shared.playback.locked().move_track(from, to) {
        emit_queue(&app);
        emit_player(&app);
    }
}

/// Statistics are read in a background thread: the first time parses history.jsonl, then an
/// in-memory cache. Each service sees its own: a track from one will not play in the other.
async fn read_history<R: Send + 'static>(app: &AppHandle, read: impl FnOnce(&[stats::Play]) -> R + Send + 'static) -> Result<R, String> {
    let handle = app.clone();
    let job = move || {
        let shared = handle.state::<Shared>();
        let spotify = service::is_spotify(&shared);
        shared.history.read(|plays| read(&stats::of_service(plays, spotify)))
    };
    tauri::async_runtime::spawn_blocking(job).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn recent_ids(app: AppHandle, hours: u32) -> Result<Vec<String>, String> {
    read_history(&app, move |plays| recent_set(plays, hours).into_iter().collect()).await
}

#[tauri::command]
pub(crate) fn queue_clear(app: AppHandle, shared: State<'_, Shared>) {
    let before = undo_place(&app);
    shared.playback.locked().keep_only_current();
    offer_undo(&shared, before);
    emit_queue(&app);
    emit_player(&app);
}

/// "Restore previous queue": queue, track and position. `id` – the `undo` field of the
/// queue.
#[tauri::command]
pub(crate) fn queue_undo(app: AppHandle, shared: State<'_, Shared>, id: u64) -> Result<(), String> {
    let undone = shared.playback.locked().undo(id).ok_or(tr("Цю чергу вже не повернути"))?;
    listen::leave_guest(&app);
    emit_queue(&app);
    match undone {
        playback::Undone::SameTrack => emit_player(&app),
        playback::Undone::Load { position, paused } => load_at(&app, position, paused),
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn control(app: AppHandle, action: String, value: Option<f64>) {
    do_control(&app, &action, value);
}

#[tauri::command]
pub(crate) fn get_snapshot(shared: State<'_, Shared>) -> Snapshot {
    let queue = {
        let pb = shared.playback.locked();
        QueueView {
            tracks: pb.queue.clone(),
            index: pb.index,
            undo: pb.offered(),
        }
    };
    Snapshot {
        player: now_playing(&shared),
        queue,
        lyrics: shared.lyrics.locked().clone(),
    }
}

#[tauri::command]
pub(crate) fn open_login(app: AppHandle, shared: State<'_, Shared>) {
    let logged_in = shared.engine.locked().logged_in;
    if let Some(engine) = app.get_webview_window("engine") {
        if !logged_in {
            let _ = engine.eval(format!("location.href = '{LOGIN_URL}';"));
        }
        show_engine(&engine);
    }
}

/// Manual lyrics offset (seconds) for a track; 0 – none.
#[tauri::command]
pub(crate) fn lyric_offset_get(shared: State<'_, Shared>, video_id: String) -> f64 {
    offsets::get(&shared, &video_id)
}

/// Saves the offset and updates the Discord status at once; with sync enabled, sync picks it up.
#[tauri::command]
pub(crate) fn lyric_offset_set(app: AppHandle, shared: State<'_, Shared>, video_id: String, offset: f64) {
    offsets::set(&shared, &video_id, offset);
    emit_player(&app);
}

#[tauri::command]
pub(crate) fn pair_answer(id: u64, allow: bool) {
    remote::answer(id, allow);
}

#[tauri::command]
pub(crate) fn remote_devices(app: AppHandle) -> Value {
    remote::devices(&app)
}

/// Without `id` – disconnect all paired devices.
#[tauri::command]
pub(crate) fn remote_forget(app: AppHandle, id: Option<String>) {
    remote::forget(&app, id.as_deref());
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteInfo {
    enabled: bool,
    url: String,
    qr_svg: String,
    /// All private LAN addresses of the PC, best first.
    addresses: Vec<String>,
}

/// QR code with a one-time invitation key; `address` – the address the user chose from
/// `addresses`.
#[tauri::command]
pub(crate) fn remote_info(shared: State<'_, Shared>, address: Option<String>) -> RemoteInfo {
    let port = shared.config.locked().remote_port;
    let addresses = remote::lan_addresses();
    let chosen = address
        .and_then(|a| a.parse().ok())
        .filter(|a| addresses.contains(a))
        .or_else(|| addresses.first().copied());
    let (true, Some(address)) = (port != 0, chosen) else {
        return RemoteInfo { enabled: false, url: String::new(), qr_svg: String::new(), addresses: Vec::new() };
    };
    let url = format!("http://{address}:{port}/?t={}", remote::invite());
    RemoteInfo {
        enabled: true,
        qr_svg: remote::qr_svg(&url).unwrap_or_default(),
        url,
        addresses: addresses.iter().map(ToString::to_string).collect(),
    }
}

pub(crate) fn arg<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null)).map_err(|err| format!("{name}: {err}"))
}

pub(crate) async fn remote_invoke(app: &AppHandle, command: &str, args: Value) -> Result<Value, String> {
    match command {
        "yt" => yt(app.clone(), arg(&args, "method")?, arg(&args, "args")?).await,
        "play_tracks" => {
            let radio = args.get("radio").and_then(Value::as_bool).unwrap_or(false);
            play_tracks(app.clone(), app.state(), arg(&args, "tracks")?, arg(&args, "start")?, radio);
            Ok(Value::Null)
        }
        "queue_add" => serde_json::to_value(queue_add(app.clone(), app.state(), arg(&args, "tracks")?, arg(&args, "next")?))
            .map_err(|err| err.to_string()),
        "queue_play" => queue_play(app.clone(), app.state(), arg(&args, "index")?, arg(&args, "videoId")?).map(|_| Value::Null),
        "queue_remove" => queue_remove(app.clone(), app.state(), arg(&args, "index")?, arg(&args, "videoId")?).map(|_| Value::Null),
        "queue_move" => {
            queue_move(app.clone(), app.state(), arg(&args, "from")?, arg(&args, "to")?);
            Ok(Value::Null)
        }
        "recent_ids" => serde_json::to_value(recent_ids(app.clone(), arg(&args, "hours")?).await?).map_err(|e| e.to_string()),
        "crossfade_set" => crossfade_set(app.clone(), app.state(), arg(&args, "seconds")?).map(|_| Value::Null),
        "queue_clear" => {
            queue_clear(app.clone(), app.state());
            Ok(Value::Null)
        }
        "queue_undo" => queue_undo(app.clone(), app.state(), arg(&args, "id")?).map(|_| Value::Null),
        "sleep_get" => serde_json::to_value(timer::sleep_get()).map_err(|err| err.to_string()),
        "sleep_set" => serde_json::to_value(timer::sleep_set(app.clone(), arg(&args, "minutes")?, arg(&args, "track")?)?).map_err(|err| err.to_string()),
        "control" => {
            do_control(app, &arg::<String>(&args, "action")?, arg(&args, "value")?);
            Ok(Value::Null)
        }
        "get_snapshot" => serde_json::to_value(get_snapshot(app.state())).map_err(|err| err.to_string()),
        "sound_get" => Ok(sound::sound_get(app.state())),
        "compressor_set" => {
            compressor_set(app.clone(), app.state(), arg(&args, "on")?);
            Ok(Value::Null)
        }
        "eq_set" => sound::eq_set(app.clone(), arg(&args, "preset")?),
        "eq_bands_set" => sound::eq_bands_set(app.clone(), arg(&args, "bands")?),
        "eq_preset_save" => sound::eq_preset_save(app.clone(), arg(&args, "name")?),
        "eq_preset_delete" => sound::eq_preset_delete(app.clone(), arg(&args, "name")?),
        "effect_set" => sound::effect_set(app.clone(), arg(&args, "effect")?),
        "normalize_set" => {
            normalize_set(app.clone(), app.state(), arg(&args, "on")?);
            Ok(Value::Null)
        }
        "rate" => {
            rate(app.clone(), arg(&args, "videoId")?, arg(&args, "status")?).await?;
            Ok(Value::Null)
        }
        "listening_stats" => serde_json::to_value(listening_stats(app.clone(), arg(&args, "days")?, arg(&args, "offsetMinutes")?).await?)
            .map_err(|err| err.to_string()),
        "recent_tracks" => serde_json::to_value(recent_tracks(app.clone(), arg(&args, "limit")?).await?).map_err(|err| err.to_string()),
        "wrapped" => serde_json::to_value(wrapped(app.clone(), arg(&args, "from")?, arg(&args, "to")?, arg(&args, "offsetMinutes")?).await?)
            .map_err(|err| err.to_string()),
        "translate_lyrics" => {
            let http = app.state::<Shared>().http.clone();
            lyrics::translate(&http, &arg::<Vec<String>>(&args, "lines")?).await
        }
        "sync_plays" => {
            let incoming: Vec<stats::Play> = arg(&args, "plays")?;
            let since: i64 = arg(&args, "since")?;
            if !app.state::<Shared>().history.available() {
                return Err(tr("журнал статистики недоступний").into());
            }
            let handle = app.clone();
            let plays = tauri::async_runtime::spawn_blocking(move || handle.state::<Shared>().history.merge(incoming))
                .await
                .map_err(|err| err.to_string())?;
            let _ = app.emit("history", ());
            let cursor = plays.iter().map(|p| p.at).max().unwrap_or(since);
            // The phone cannot play the PC's local files or Spotify: their statistics are
            // not given to it.
            let fresh: Vec<&stats::Play> = plays.iter().filter(|p| p.at > since && p.track.source == Source::Youtube).collect();
            Ok(serde_json::json!({ "plays": fresh, "cursor": cursor }))
        }
        "play_from" => {
            let tracks: Vec<Track> = arg(&args, "tracks")?;
            let start: usize = arg(&args, "start")?;
            let position: f64 = arg::<f64>(&args, "position")?.max(0.0);
            // The phone hands over a YouTube Music queue.
            service::youtube_only(&app.state::<Shared>())?;
            let before = undo_place(app);
            listen::leave_guest(app);
            if app.state::<Shared>().playback.locked().replace(tracks, start) {
                app.state::<Shared>().resume.locked().take();
                offer_undo(&app.state::<Shared>(), before);
                load_track(app, Some((position, false)));
            }
            Ok(Value::Null)
        }
        "service_get" => Ok(service::service_get(app.state())),
        "service_set" => service::service_set(app.clone(), arg(&args, "service")?).await.map(|_| Value::Null),
        "spotify_playlists" => serde_json::to_value(spotify::spotify_playlists(app.clone()).await?).map_err(|err| err.to_string()),
        "spotify_playlist_add" => spotify::spotify_playlist_add(app.clone(), arg(&args, "playlist")?, arg(&args, "title")?, arg(&args, "ids")?).await,
        "spotify_saved" => spotify::spotify_saved(app.clone(), arg(&args, "kind")?, arg(&args, "id")?).await.map(Value::from),
        "spotify_save" => spotify::save(app, &arg::<String>(&args, "kind")?, &arg::<String>(&args, "id")?, arg(&args, "on")?).await.map(|()| Value::Null),
        "spotify_song" => spotify::spotify_song(app.clone(), arg(&args, "id")?).await,
        "spotify_home" => spotify::spotify_home(app.clone(), arg(&args, "shelf")?).await,
        "spotify_search" => spotify::spotify_search(app.clone(), arg(&args, "query")?, arg(&args, "kind")?, arg(&args, "offset")?).await,
        "spotify_library" => spotify::spotify_library(app.clone(), arg(&args, "kind")?, arg(&args, "from")?).await,
        "spotify_page" => spotify::spotify_page(app.clone(), arg(&args, "kind")?, arg(&args, "id")?, arg(&args, "offset")?).await,
        "language_get" => Ok(language_get(app.state())),
        "language_set" => language_set(app.clone(), app.state(), arg(&args, "lang")?).map(|_| Value::Null),
        "lyric_offset_get" => Ok(serde_json::json!(lyric_offset_get(app.state(), arg(&args, "videoId")?))),
        "lyric_offset_set" => {
            lyric_offset_set(app.clone(), app.state(), arg(&args, "videoId")?, arg(&args, "offset")?);
            Ok(Value::Null)
        }
        _ => Err(tr("ця дія доступна лише на ПК").into()),
    }
}

#[tauri::command]
pub(crate) async fn rate(app: AppHandle, video_id: String, status: String) -> Result<(), String> {
    let spotify = service::is_spotify(&app.state::<Shared>());
    let known = if spotify { playback::valid_spotify_id(&video_id) } else { !video_id.is_empty() && playback::valid_video_id(&video_id) && !playback::is_local(&video_id) };
    if !known {
        return Err(tr("невідомий трек").into());
    }
    if !matches!(status.as_str(), "LIKE" | "DISLIKE" | "INDIFFERENT") {
        return Err(tr("невідома оцінка").into());
    }
    let previous = {
        let shared = app.state::<Shared>();
        remember_rating(&shared, &video_id, &status);
        let mut rating = shared.rating.locked();
        std::mem::replace(&mut *rating, (video_id.clone(), status.clone()))
    };
    emit_player(&app);
    let id = video_id.clone();
    let result = if spotify {
        spotify::rate(&app, &video_id, &status).await
    } else {
        engine_call(&app, "rate", vec![Value::from(video_id), Value::from(status)]).await.map(|_| ())
    };
    if let Err(err) = result {
        app.state::<Shared>().disliked.locked().remove(&id);
        *app.state::<Shared>().rating.locked() = previous;
        emit_player(&app);
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn mix_seeds(app: AppHandle) -> Result<stats::MixSeeds, String> {
    read_history(&app, |plays| stats::mix_seeds(plays, stats::now_unix())).await
}

#[tauri::command]
pub(crate) async fn wrapped(app: AppHandle, from: i64, to: i64, offset_minutes: i32) -> Result<stats::Wrapped, String> {
    read_history(&app, move |plays| stats::wrapped(plays, from, to, -i64::from(offset_minutes) * 60)).await
}

#[tauri::command]
pub(crate) async fn listening_stats(app: AppHandle, days: u32, offset_minutes: i32) -> Result<stats::Summary, String> {
    let from = if days == 0 { 0 } else { stats::now_unix() - i64::from(days) * 86_400 };
    read_history(&app, move |plays| stats::summarize(plays, from, -i64::from(offset_minutes) * 60)).await
}

#[tauri::command]
pub(crate) async fn recent_tracks(app: AppHandle, limit: usize) -> Result<Vec<Track>, String> {
    read_history(&app, move |plays| stats::recent(plays, limit.min(50))).await
}

#[tauri::command]
pub(crate) fn autostart_get(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub(crate) fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    if enabled && !installed() {
        return Err(tr("Це запасна копія Nota – запусти Nota.exe").into());
    }
    let launcher = app.autolaunch();
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|err| trf("не вдалося змінити автозапуск: {err}", &[("err", &err)]))?;
    Ok(launcher.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
pub(crate) fn resume_get(shared: State<'_, Shared>) -> String {
    shared.config.locked().resume.clone()
}

#[tauri::command]
pub(crate) fn resume_set(app: AppHandle, shared: State<'_, Shared>, mode: String) -> Result<(), String> {
    if !matches!(mode.as_str(), "paused" | "play" | "off") {
        return Err(tr("невідомий режим").into());
    }
    let mut cfg = shared.config.locked();
    cfg.resume = mode;
    config::save(&app, &cfg);
    Ok(())
}

#[tauri::command]
pub(crate) fn skip_disliked_get(shared: State<'_, Shared>) -> bool {
    shared.config.locked().skip_disliked
}

#[tauri::command]
pub(crate) fn skip_disliked_set(app: AppHandle, shared: State<'_, Shared>, on: bool) {
    let mut cfg = shared.config.locked();
    cfg.skip_disliked = on;
    config::save(&app, &cfg);
}

#[tauri::command]
pub(crate) fn language_get(shared: State<'_, Shared>) -> Value {
    let selected = shared.config.locked().language.clone();
    serde_json::json!({ "effective": i18n::effective(&selected), "selected": selected })
}

#[tauri::command]
pub(crate) fn language_set(app: AppHandle, shared: State<'_, Shared>, lang: String) -> Result<(), String> {
    if !i18n::valid(&lang) {
        return Err(tr("невідома мова").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.language = lang.clone();
        config::save(&app, &cfg);
    }
    let code = i18n::set(&lang);
    refresh_tray(&app);
    emit_player(&app);
    #[cfg(windows)]
    taskbar::refresh(&app);
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.set_title(tr("Nota – вхід у YouTube Music"));
    }
    if let Some(mini) = app.get_webview_window("mini") {
        let _ = mini.set_title(tr("Nota – міні-плеєр"));
    }
    engine_cmd(&app, "lang", &Value::from(code));
    let _ = app.emit("language", code);
    Ok(())
}
