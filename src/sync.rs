//! "Where you left off" sync between devices through the same relay as "Listen along". One state per
//! account: the last track + position. On when `config.sync_key` is set.
//!
//! Relay contract (`relay/src/index.js`, class `Sync`):
//! - `PUT {relay}/sync` with `Authorization: Bearer <sync_key>`, body
//!   `{videoId, title, artist, cover, positionMs, durationMs, paused, device}` → `{ok:true}`.
//! - `GET {relay}/sync` with the same key → the same state plus `updatedAt`, or `204`.
//!
//! The PC publishes its state on a track change or pause (urgently), every 15 s (position drift) and
//! on exit, and pulls the state on start: if ANOTHER device left it and it is more recent than the
//! local session, the track and position are picked up (subject to the "Resume where you left off"
//! setting).

use crate::*;
use listen::{relay_url, valid_code};
use playback::Track;
use std::time::UNIX_EPOCH;

/// How often to publish the position (besides urgent PUTs on a track change/pause).
const PUSH_EVERY: Duration = Duration::from_secs(15);
/// The GET on start must not hold up the launch: a short timeout.
const PULL_TIMEOUT: Duration = Duration::from_secs(8);
/// The last PUT on exit is even shorter, because the app closes next.
const FINAL_TIMEOUT: Duration = Duration::from_secs(3);

/// The "essence" of the last published state – so as not to urgently send the same thing
/// twice.
#[derive(Clone, Default, PartialEq)]
struct Mark {
    video_id: String,
    cover: String,
    paused: bool,
    offset_ms: i64,
}

impl Mark {
    fn of(snap: &Snap) -> Self {
        Self { video_id: snap.video_id.clone(), cover: snap.cover.clone(), paused: snap.paused, offset_ms: snap.offset_ms }
    }
}

#[derive(Default)]
pub(crate) struct Sync {
    last: Mutex<Mark>,
}

/// Tracks what has to be published: an empty track publishes nothing.
struct Snap {
    video_id: String,
    title: String,
    artist: String,
    cover: String,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
    offset_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    video_id: &'a str,
    title: &'a str,
    artist: &'a str,
    cover: &'a str,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
    offset_ms: i64,
    device: &'a str,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Remote {
    video_id: String,
    title: String,
    artist: String,
    cover: String,
    position_ms: f64,
    duration_ms: f64,
    paused: bool,
    offset_ms: f64,
    device: String,
    updated_at: i64,
}

/// The key is valid for the relay: base64url (hex from `random_token` suits too), 22–64
/// characters.
pub(crate) fn valid_key(key: &str) -> bool {
    valid_code(key)
}

/// Name of this device in the `device` field (to tell our own echo from another's state on start).
fn device_name() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::env::var("USERNAME").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ПК".into());
    raw.chars().take(32).collect()
}

/// The key and relay, if sync is on.
fn creds(shared: &Shared) -> Option<(String, String)> {
    let cfg = shared.config.locked();
    (!cfg.sync_key.is_empty()).then(|| (slot(&cfg.sync_key, cfg.service), relay_url(&cfg.listen_relay)))
}

/// The relay holds one state per key, and each service has its own: Spotify gets a key derived from the main
/// one. The phone and older Nota versions do not know about it, so they will not take a Spotify track for a
/// YouTube one.
fn slot(key: &str, service: Source) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::Digest;
    if service == Source::Spotify { URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(format!("spotify:{key}"))) } else { key.to_string() }
}

/// What stands in `videoId` of a Spotify state: the id itself is in the cover address,
/// after `#`.
const SPOTIFY: &str = "spotify";

fn spotify_id(cover: &str) -> Option<(&str, &str)> {
    cover.rsplit_once('#').filter(|(_, id)| playback::valid_spotify_id(id))
}

/// What to publish from the current state; `None` – there is no track.
fn snap(np: &NowPlaying) -> Option<Snap> {
    let track = np.track.as_ref()?;
    if track.is_local() {
        return None;
    }
    let cover = if track.cover.starts_with("https://") { track.cover.as_str() } else { "" };
    // The relay does not accept ids longer than 20 characters, so a Spotify track (22) travels in the cover
    // address. Its state is stored separately (`slot`), and only Nota in Spotify mode reads it.
    let (video_id, cover) = if track.is_spotify() {
        (SPOTIFY.to_string(), format!("{}#{}", if cover.is_empty() { "https://open.spotify.com/" } else { cover }, track.video_id))
    } else {
        (track.video_id.clone(), cover.to_string())
    };
    let ms = |s: f64| if s.is_finite() && s > 0.0 { (s * 1000.0).round() as i64 } else { 0 };
    Some(Snap {
        video_id,
        title: track.title.clone(),
        artist: track.artist.clone(),
        cover,
        position_ms: ms(np.position),
        duration_ms: ms(if np.duration > 0.0 { np.duration } else { track.duration }),
        paused: np.paused,
        offset_ms: if np.offset.is_finite() { (np.offset * 1000.0).round() as i64 } else { 0 },
    })
}

async fn put(http: &reqwest::Client, relay: &str, key: &str, device: &str, snap: &Snap) {
    let body = Body {
        video_id: &snap.video_id,
        title: &snap.title,
        artist: &snap.artist,
        cover: &snap.cover,
        position_ms: snap.position_ms,
        duration_ms: snap.duration_ms,
        paused: snap.paused,
        offset_ms: snap.offset_ms,
        device,
    };
    let result = http
        .put(format!("{relay}/sync"))
        .bearer_auth(key)
        .timeout(PUSH_EVERY)
        .json(&body)
        .send()
        .await
        .and_then(|r| r.error_for_status());
    if let Err(err) = result {
        log::warn!("синхронізація: не вдалося опублікувати стан: {err}");
    }
}

/// Publishing ticker: every 15 s sends the current position while something plays and the
/// key is set. Started once at launch; with sync off it simply skips the tick.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(PUSH_EVERY).await;
            let shared = app.state::<Shared>();
            let Some((key, relay)) = creds(&shared) else { continue };
            let np = now_playing(&shared);
            let Some(state) = snap(&np) else { continue };
            let device = device_name();
            put(&shared.http, &relay, &key, &device, &state).await;
            *app.state::<Sync>().last.locked() = Mark::of(&state);
        }
    });
}

/// Called from `emit_player` on every change: an urgent PUT only when the track or the pause changed,
/// the rest (position drift) is left to the ticker.
pub(crate) fn on_player(app: &AppHandle, np: &NowPlaying) {
    let shared = app.state::<Shared>();
    let Some((key, relay)) = creds(&shared) else { return };
    let Some(state) = snap(np) else { return };
    let mark = Mark::of(&state);
    let sync = app.state::<Sync>();
    {
        let mut last = sync.last.locked();
        if *last == mark {
            return;
        }
        *last = mark;
    }
    let http = shared.http.clone();
    let device = device_name();
    tauri::async_runtime::spawn(async move {
        put(&http, &relay, &key, &device, &state).await;
    });
}

/// The last PUT before exit – blocking, with a short timeout.
pub(crate) fn push_final(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some((key, relay)) = creds(&shared) else { return };
    let np = now_playing(&shared);
    let Some(state) = snap(&np) else { return };
    let http = shared.http.clone();
    let device = device_name();
    let body = Body {
        video_id: &state.video_id,
        title: &state.title,
        artist: &state.artist,
        cover: &state.cover,
        position_ms: state.position_ms,
        duration_ms: state.duration_ms,
        paused: state.paused,
        offset_ms: state.offset_ms,
        device: &device,
    };
    let result = tauri::async_runtime::block_on(async {
        http.put(format!("{relay}/sync")).bearer_auth(&key).timeout(FINAL_TIMEOUT).json(&body).send().await
    });
    if let Err(err) = result {
        log::warn!("синхронізація: фінальний стан не опубліковано: {err}");
    }
}

/// Time of the last local player activity – by `position.json` of its service (written often during
/// playback).
fn local_mtime_ms(session: &std::path::Path, service: Source) -> i64 {
    std::fs::metadata(session::spot_path(&session::path(session, service)))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// On start: pulls the state. If another device left it and it is more recent than the
/// local session, picks up the track and position (while the engine has not started playing
/// yet). Spawned from `setup`.
pub(crate) fn pull(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shared = app.state::<Shared>();
        let (key, relay, resume_mode, session, service) = {
            let cfg = shared.config.locked();
            if cfg.sync_key.is_empty() || cfg.resume == "off" {
                return;
            }
            (slot(&cfg.sync_key, cfg.service), relay_url(&cfg.listen_relay), cfg.resume.clone(), shared.session.clone(), cfg.service)
        };
        let device = device_name();
        let local_ms = session.as_deref().map(|session| local_mtime_ms(session, service)).unwrap_or(0);
        let fetched = shared
            .http
            .get(format!("{relay}/sync"))
            .bearer_auth(&key)
            .timeout(PULL_TIMEOUT)
            .send()
            .await
            .and_then(|r| r.error_for_status());
        let response = match fetched {
            Ok(response) if response.status() == reqwest::StatusCode::NO_CONTENT => return,
            Ok(response) => response,
            Err(err) => {
                log::warn!("синхронізація: не вдалося прочитати стан: {err}");
                return;
            }
        };
        let Ok(mut remote) = response.json::<Remote>().await else { return };
        let spotify = service == Source::Spotify;
        if spotify {
            let Some((cover, id)) = spotify_id(&remote.cover).map(|(cover, id)| (cover.to_string(), id.to_string())) else { return };
            (remote.cover, remote.video_id) = (if cover == "https://open.spotify.com/" { String::new() } else { cover }, id);
        } else if !playback::valid_video_id(&remote.video_id) || remote.video_id.is_empty() {
            return;
        }
        // Our own echo or something more recent locally – pick up nothing.
        if remote.device == device || remote.updated_at <= local_ms {
            return;
        }
        // The manual lyrics offset for this track is picked up too (the same sign as
        // everywhere).
        if remote.offset_ms.is_finite() {
            offsets::set(&shared, &remote.video_id, remote.offset_ms / 1000.0);
        }
        let title = if remote.title.trim().is_empty() { remote.video_id.clone() } else { remote.title.clone() };
        let position = if remote.position_ms.is_finite() && remote.position_ms > 0.0 { remote.position_ms / 1000.0 } else { 0.0 };
        let track = Track {
            source: service,
            video_id: remote.video_id.clone(),
            title,
            artist: remote.artist.clone(),
            cover: if remote.cover.starts_with("https://") { remote.cover.clone() } else { String::new() },
            duration: if remote.duration_ms.is_finite() && remote.duration_ms > 0.0 { remote.duration_ms / 1000.0 } else { 0.0 },
            ..Default::default()
        };
        // The state does not carry the album or the individual artists, but the lyrics,
        // radio and song page need them.
        let track = if spotify { spotify::track(&app, &track.video_id).await.unwrap_or(track) } else { track };
        {
            let mut pb = shared.playback.locked();
            // The user has already started something (or the local resume managed to fire)
            // – do not interrupt.
            if pb.started || !pb.replace(vec![track], 0) {
                return;
            }
        }
        *shared.resume.locked() = Some(Resume {
            video_id: remote.video_id,
            start: position,
            paused: resume_mode != "play",
            sent: false,
        });
        log::info!("синхронізація: підхопив трек з пристрою «{}» на позиції {:.0} с", remote.device, position);
        resend_queue(&app);
        emit_player(&app);
        if spotify {
            // The YouTube Music engine picks up `Resume` itself, while for Spotify there is
            // nobody to wait for.
            resume_session(&app, false);
        }
    });
}

#[tauri::command]
pub(crate) fn sync_get(shared: State<'_, Shared>) -> Value {
    let key = shared.config.locked().sync_key.clone();
    let qr = (!key.is_empty()).then(|| remote::qr_svg(&key)).flatten();
    serde_json::json!({ "key": key, "qr": qr })
}

#[tauri::command]
pub(crate) fn sync_set(app: AppHandle, shared: State<'_, Shared>, key: String) -> Result<(), String> {
    let key = key.trim().to_string();
    if !key.is_empty() && !valid_key(&key) {
        return Err(tr("Невірний ключ синхронізації").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.sync_key = key.clone();
        config::save(&app, &cfg);
    }
    *app.state::<Sync>().last.locked() = Mark::default();
    if !key.is_empty() {
        emit_player(&app);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn sync_generate(app: AppHandle, shared: State<'_, Shared>) -> String {
    let key = config::random_token();
    {
        let mut cfg = shared.config.locked();
        cfg.sync_key = key.clone();
        config::save(&app, &cfg);
    }
    *app.state::<Sync>().last.locked() = Mark::default();
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_state_has_its_own_slot_and_fits_the_relay() {
        let key = "0123456789abcdef0123456789abcdef";
        assert_eq!(slot(key, Source::Youtube), key);
        let own = slot(key, Source::Spotify);
        assert!(own != key && valid_key(&own));
        let track = Track { source: Source::Spotify, video_id: "4iV5W9uYEdYUVa79Axb7Rh".into(), title: "x".into(), ..Default::default() };
        let snap = snap(&NowPlaying { track: Some(track), ..Default::default() }).unwrap();
        // The relay accepts ids of up to 20 characters.
        assert!(snap.video_id.len() <= 20 && snap.cover.starts_with("https://"));
        assert_eq!(spotify_id(&snap.cover), Some(("https://open.spotify.com/", "4iV5W9uYEdYUVa79Axb7Rh")));
        assert_eq!(spotify_id("https://i.ytimg.com/a.jpg#x"), None);
    }
}
