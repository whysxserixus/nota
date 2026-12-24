//! Changes in the Spotify library: likes, saved albums and playlists, own playlists. Needs a sign-in with
//! permission to make changes (`auth::can_edit`); without it every action answers `Fault::Edit`.

use super::api::{request, text, valid_id};
use super::{Fault, Spotify};
use crate::*;
use reqwest::Method;

/// This many tracks Spotify accepts per request.
const BATCH: usize = 100;
const KNOWN_LIMIT: usize = 2000;

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Written {
    #[serde(skip)]
    pub id: String,
    pub title: String,
    pub count: usize,
}

fn uri(kind: &str, id: &str) -> Result<String, Fault> {
    if !matches!(kind, "track" | "album" | "playlist") || !valid_id(id) {
        return Err(Fault::NotFound);
    }
    Ok(format!("spotify:{kind}:{id}"))
}

fn editable(app: &AppHandle) -> Result<(), Fault> {
    if app.state::<Spotify>().can_edit() { Ok(()) } else { Err(Fault::Edit) }
}

/// Whether a track, album or playlist is in the library. The answer is remembered: a track is played more
/// than once, and the quota is small.
pub(super) async fn saved(app: &AppHandle, kind: &str, id: &str) -> Result<bool, Fault> {
    let uri = uri(kind, id)?;
    let spotify = app.state::<Spotify>();
    if let Some(known) = spotify.saved.locked().get(&uri) {
        return Ok(*known);
    }
    let reply = request(app, Method::GET, "/me/library/contains", &[("uris", uri.clone())], None).await?;
    let saved = reply[0].as_bool().unwrap_or(false);
    remember(&spotify, uri, saved);
    Ok(saved)
}

fn remember(spotify: &Spotify, uri: String, saved: bool) {
    let mut known = spotify.saved.locked();
    if known.len() >= KNOWN_LIMIT {
        known.clear();
    }
    known.insert(uri, saved);
}

pub(super) async fn save(app: &AppHandle, kind: &str, id: &str, on: bool) -> Result<(), Fault> {
    let uri = uri(kind, id)?;
    editable(app)?;
    let method = if on { Method::PUT } else { Method::DELETE };
    request(app, method, "/me/library", &[("uris", uri.clone())], None).await?;
    remember(&app.state::<Spotify>(), uri, on);
    Ok(())
}

/// Spotify has no "Dislike", so Nota keeps the list itself: `spotify_dislikes.json` on this PC.
pub(crate) struct Dislikes {
    path: Option<std::path::PathBuf>,
    ids: Mutex<std::collections::BTreeSet<String>>,
}

impl Dislikes {
    pub(crate) fn load(path: Option<std::path::PathBuf>) -> Self {
        let saved = path.as_deref().and_then(|path| std::fs::read_to_string(path).ok());
        Self { ids: Mutex::new(saved.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()), path }
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.ids.locked().contains(id)
    }

    fn set(&self, id: &str, on: bool) {
        let mut ids = self.ids.locked();
        let changed = if on { ids.insert(id.to_string()) } else { ids.remove(id) };
        let (true, Some(path)) = (changed, &self.path) else { return };
        let saved = serde_json::to_string(&*ids).map_err(std::io::Error::other).and_then(|text| files::write_atomic(path, text));
        if let Err(err) = saved {
            log::warn!("не вдалося зберегти дизлайки Spotify: {err}");
        }
    }
}

pub(super) async fn rating(app: &AppHandle, id: &str) -> Result<&'static str, Fault> {
    if app.state::<Shared>().dislikes.contains(id) {
        return Ok("DISLIKE");
    }
    Ok(if saved(app, "track", id).await? { "LIKE" } else { "INDIFFERENT" })
}

/// A like is Spotify's "Liked songs", a dislike is Nota's list. A dislike removes the track from the liked
/// ones, if possible.
pub(super) async fn rate(app: &AppHandle, id: &str, status: &str) -> Result<(), Fault> {
    let on = status == "LIKE";
    if on || saved(app, "track", id).await.unwrap_or(false) {
        let done = save(app, "track", id, on).await;
        if status != "DISLIKE" {
            done?;
        }
    }
    app.state::<Shared>().dislikes.set(id, status == "DISLIKE");
    Ok(())
}

/// Appends tracks to a playlist; with an empty `playlist` it first creates a private one named `title`. If
/// interrupted midway, `count` says how many tracks were really written.
pub(super) async fn add(app: &AppHandle, playlist: &str, title: String, ids: &[String]) -> Result<Written, Fault> {
    editable(app)?;
    let uris = ids.iter().map(|id| uri("track", id)).collect::<Result<Vec<_>, _>>()?;
    let id = if playlist.is_empty() {
        let body = serde_json::json!({ "name": title, "public": false });
        text(&request(app, Method::POST, "/me/playlists", &[], Some(body)).await?["id"])
    } else {
        playlist.to_string()
    };
    if !valid_id(&id) {
        return Err(Fault::NotFound);
    }
    let mut count = 0;
    for batch in uris.chunks(BATCH) {
        match request(app, Method::POST, &format!("/playlists/{id}/items"), &[], Some(serde_json::json!({ "uris": batch }))).await {
            Ok(_) => count += batch.len(),
            Err(fault) if count == 0 && !playlist.is_empty() => return Err(fault),
            Err(fault) => {
                log::warn!("плейлист Spotify: записано {count} з {}: {fault}", uris.len());
                break;
            }
        }
    }
    Ok(Written { id, title, count })
}

/// Track details that lists do not have.
pub(super) async fn song(app: &AppHandle, id: &str) -> Result<Value, Fault> {
    if !valid_id(id) {
        return Err(Fault::NotFound);
    }
    let mut found = details(&request(app, Method::GET, &format!("/tracks/{id}"), &[], None).await?);
    let (handle, id) = (app.clone(), id.to_string());
    let plays = move || handle.state::<Shared>().history.read(|plays| plays.iter().filter(|play| play.track.video_id == id).count());
    // Spotify no longer says how many others listened: show the user's own plays.
    found["own"] = tauri::async_runtime::spawn_blocking(plays).await.unwrap_or(0).into();
    Ok(found)
}

fn details(track: &Value) -> Value {
    serde_json::json!({
        "released": text(&track["album"]["release_date"]),
        "number": track["track_number"].as_u64(),
        "total": track["album"]["total_tracks"].as_u64(),
        "isrc": text(&track["external_ids"]["isrc"]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_things_get_a_uri() {
        let id = "4iV5W9uYEdYUVa79Axb7Rh";
        assert_eq!(uri("track", id).as_deref(), Ok("spotify:track:4iV5W9uYEdYUVa79Axb7Rh"));
        assert_eq!(uri("user", id), Err(Fault::NotFound));
        assert_eq!(uri("track", "yt000000001"), Err(Fault::NotFound));
    }

    #[test]
    fn missing_details_stay_empty() {
        let full = serde_json::json!({ "track_number": 3, "external_ids": { "isrc": "GBUM71029604" }, "album": { "release_date": "1979", "total_tracks": 12 } });
        assert_eq!(details(&full), serde_json::json!({ "released": "1979", "number": 3, "total": 12, "isrc": "GBUM71029604" }));
        assert_eq!(details(&Value::Null)["number"], Value::Null);
    }
}
