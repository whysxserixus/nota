//! Зміни в бібліотеці Spotify: вподобання, збережені альбоми й плейлисти, власні плейлисти. Потрібен вхід із
//! дозволом на зміни (`auth::can_edit`); без нього кожна дія відповідає `Fault::Edit`.

use super::api::{request, text, valid_id};
use super::{Fault, Spotify};
use crate::*;
use reqwest::Method;

/// Стільки треків Spotify приймає за один запит.
const BATCH: usize = 100;
const KNOWN_LIMIT: usize = 2000;

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Written {
    title: String,
    count: usize,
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

/// Чи є трек, альбом або плейлист у бібліотеці. Відповідь пам'ятаємо: трек вмикають не раз, а квота невелика.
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

/// Дописує треки в плейлист; з порожнім `playlist` спершу створює приватний з назвою `title`. Якщо обірвалось
/// посередині, `count` каже, скільки треків справді записано.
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
    Ok(Written { title, count })
}

/// Подробиці треку, яких нема в списках.
pub(super) async fn song(app: &AppHandle, id: &str) -> Result<Value, Fault> {
    if !valid_id(id) {
        return Err(Fault::NotFound);
    }
    Ok(details(&request(app, Method::GET, &format!("/tracks/{id}"), &[], None).await?))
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
