//! Reading from the Spotify Web API (Personal tier, schema as of December 2026): profile, own playlists,
//! liked songs. Answers are read through `Value`: a vanished field leaves an empty place and does not break
//! the import.

use super::{auth, host, Fault, Spotify};
use crate::import::Song;
use crate::*;

const API: &str = "https://api.spotify.com/v1";
const PAGE: u32 = 50;
/// How long we wait ourselves when Spotify asks to slow down; if longer, we tell the user.
const PATIENCE: u64 = 10;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Playlist {
    pub id: String,
    pub title: String,
    pub count: Option<u64>,
}

/// A page of a list: what was read, how much was skipped and where to read on.
#[derive(Debug, Default, PartialEq)]
struct Page {
    songs: Vec<Song>,
    skipped: usize,
    next: Option<u32>,
    total: usize,
}

/// A Spotify id is 22 base62 characters.
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub(super) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_string()
}

pub(super) fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn next(value: &Value) -> Option<u32> {
    let number = |name: &str| value[name].as_u64().map(|n| n as u32);
    let step = number("limit").unwrap_or(list(&value["items"]).len() as u32);
    (value["next"].is_string() && step > 0).then(|| number("offset").unwrap_or(0) + step)
}

/// Podcasts and removed tracks (null) are skipped. Local files have no id, but they do have a title and
/// an artist.
fn song(value: &Value) -> Option<Song> {
    let title = text(&value["name"]);
    if title.is_empty() || value["type"].as_str().is_some_and(|kind| kind != "track") {
        return None;
    }
    Some(Song {
        title,
        artists: list(&value["artists"]).iter().map(|a| text(&a["name"])).filter(|n| !n.is_empty()).collect(),
        album: text(&value["album"]["name"]),
        duration: value["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0,
        explicit: value["explicit"].as_bool().unwrap_or(false),
        spotify: value["id"].as_str().filter(|id| valid_id(id)).unwrap_or_default().to_string(),
    })
}

fn page(value: &Value) -> Page {
    let raw = list(&value["items"]);
    // `track` is the old name of `item` in playlists and the current one in liked songs.
    let songs: Vec<Song> = raw.iter().filter_map(|v| song(if v["item"].is_object() { &v["item"] } else { &v["track"] })).collect();
    Page { skipped: raw.len() - songs.len(), songs, next: next(value), total: value["total"].as_u64().unwrap_or(0) as usize }
}

/// Own ones only: it is allowed to transfer the user's own data, not other people's saved playlists
/// (Developer Policy, III.9).
fn own_playlists(value: &Value, user: &str) -> Vec<Playlist> {
    list(&value["items"])
        .iter()
        .filter(|v| !user.is_empty() && v["owner"]["id"].as_str() == Some(user))
        .filter_map(|v| {
            let id = v["id"].as_str().filter(|id| valid_id(id))?;
            let count = v["items"]["total"].as_u64().or_else(|| v["tracks"]["total"].as_u64());
            Some(Playlist { id: id.to_string(), title: text(&v["name"]), count })
        })
        .collect()
}

/// Why Spotify refused. The 403 body "not in the user list" comes as plain text, not JSON.
fn fault(status: u16, body: &str, retry_after: Option<u64>) -> Fault {
    let reply: Value = serde_json::from_str(body).unwrap_or_default();
    let reason = reply["error"]["reason"].as_str().unwrap_or_default();
    let message = reply["error"]["message"].as_str().unwrap_or(body).to_lowercase();
    match status {
        401 => Fault::Expired,
        403 if reason == "PREMIUM_REQUIRED" => Fault::Premium,
        403 if message.contains("premium") => Fault::OwnerPremium,
        403 if message.contains("registered") => Fault::NotListed,
        403 => Fault::Forbidden,
        404 => Fault::NotFound,
        429 if reason == "QUOTA_EXCEEDED" => Fault::Quota(retry_after.unwrap_or(3600)),
        429 => Fault::Limited(retry_after.unwrap_or(1)),
        500.. => Fault::Server(status),
        _ => Fault::Refused,
    }
}

pub(super) async fn request(app: &AppHandle, method: reqwest::Method, path: &str, query: &[(&str, String)], body: Option<Value>) -> Result<Value, Fault> {
    let spotify = app.state::<Spotify>();
    let http = &app.state::<Shared>().http;
    let mut rejected: Option<String> = None;
    let mut waits = 0;
    loop {
        // The quota is used up: Spotify asks not to be disturbed until the given time.
        if let Some(left) = spotify.quota.locked().and_then(|until| until.checked_duration_since(Instant::now())) {
            return Err(Fault::Quota(left.as_secs().max(1)));
        }
        let token = auth::access_token(app, rejected.as_deref()).await?;
        let mut call = http.request(method.clone(), format!("{}{path}", host(API, "/v1"))).query(query).bearer_auth(&token);
        if let Some(body) = &body {
            call = call.json(body);
        } else if method != reqwest::Method::GET {
            // Google servers, which stand in front of Spotify, answer 411 to a change
            // without a body and a length.
            call = call.header(reqwest::header::CONTENT_LENGTH, 0);
        }
        let response = call.send().await.map_err(|_| Fault::Offline)?;
        let status = response.status();
        if status.is_success() {
            // Player commands answer with an empty body.
            let raw = response.text().await.map_err(|_| Fault::Offline)?;
            return Ok(serde_json::from_str(&raw).unwrap_or_default());
        }
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
        let raw = response.text().await.unwrap_or_default();
        let fault = fault(status.as_u16(), &raw, retry_after);
        match fault {
            Fault::Expired if rejected.is_none() => rejected = Some(token),
            Fault::Limited(seconds) if seconds <= PATIENCE && waits < 3 => {
                waits += 1;
                tokio::time::sleep(Duration::from_secs(seconds.max(1))).await;
            }
            fault => {
                if let Fault::Quota(seconds) = fault {
                    *spotify.quota.locked() = Some(Instant::now() + Duration::from_secs(seconds.min(86_400)));
                }
                let told: Value = serde_json::from_str(&raw).unwrap_or_default();
                let told = super::redact(&format!("{} {}", text(&told["error"]["reason"]), text(&told["error"]["message"])));
                log::warn!("Spotify {path}: HTTP {} – {fault} [{}]", status.as_u16(), told.trim());
                return Err(fault);
            }
        }
    }
}

async fn get(app: &AppHandle, path: &str, offset: Option<u32>) -> Result<Value, Fault> {
    let window = offset.map(|offset| vec![("limit", PAGE.to_string()), ("offset", offset.to_string())]).unwrap_or_default();
    request(app, reqwest::Method::GET, path, &window, None).await
}

/// `(id, name)`. Also the first real request: it is the one that shows whether the app lets this
/// account in.
pub(super) async fn profile(app: &AppHandle) -> Result<(String, String), Fault> {
    let me = get(app, "/me", None).await?;
    let id = text(&me["id"]);
    let name = text(&me["display_name"]);
    Ok((id.clone(), if name.is_empty() { id } else { name }))
}

pub(super) async fn playlists(app: &AppHandle, user: &str) -> Result<Vec<Playlist>, Fault> {
    let mut out = Vec::new();
    let mut offset = Some(0);
    while let Some(at) = offset {
        let value = get(app, "/me/playlists", Some(at)).await?;
        out.extend(own_playlists(&value, user));
        offset = next(&value);
    }
    Ok(out)
}

/// All tracks of an own playlist or the liked ones (empty `id`). `live` – whether it was not cancelled;
/// `tell` – how many were read already.
pub(crate) async fn songs(app: &AppHandle, id: &str, live: impl Fn() -> bool, tell: impl Fn(usize, usize)) -> Result<(Vec<Song>, usize), Fault> {
    let path = match id {
        "" => "/me/tracks".to_string(),
        id if valid_id(id) => format!("/playlists/{id}/items"),
        _ => return Err(Fault::NotFound),
    };
    let (mut songs, mut skipped) = (Vec::new(), 0);
    let mut offset = Some(0);
    while let Some(at) = offset {
        if !live() {
            return Err(Fault::Cancelled);
        }
        let page = page(&get(app, &path, Some(at)).await?);
        songs.extend(page.songs);
        skipped += page.skipped;
        offset = page.next;
        tell(songs.len() + skipped, page.total);
    }
    Ok((songs, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: &str = "4iV5W9uYEdYUVa79Axb7Rh";
    const B: &str = "1301WleyT98MSxVHPZCA6M";

    fn track(id: &str) -> Value {
        json!({
            "type": "track", "id": id, "name": "Пісня", "duration_ms": 215_500,
            "artists": [{ "name": "Перший" }, { "name": "Другий" }], "album": { "id": B, "name": "Альбом" },
        })
    }

    #[test]
    fn playlist_page_keeps_songs_and_counts_the_rest() {
        let mut episode = track(A);
        episode["type"] = json!("episode");
        let mut local = track(A);
        local["id"] = Value::Null;
        let value = json!({
            "total": 180, "limit": 50, "offset": 50, "next": "https://api.spotify.com/…",
            "items": [{ "item": track(A) }, { "item": null }, { "item": episode }, { "item": local }, { "track": track(B) }],
        });
        let page = page(&value);
        assert_eq!((page.songs.len(), page.skipped, page.next, page.total), (3, 2, Some(100), 180));
        let first = &page.songs[0];
        assert_eq!((first.title.as_str(), first.album.as_str(), first.duration, first.spotify.as_str()), ("Пісня", "Альбом", 215.5, A));
        assert_eq!(first.artists, ["Перший", "Другий"]);
        assert_eq!(page.songs[1].spotify, "");
    }

    #[test]
    fn last_or_strange_page_ends_the_reading() {
        assert_eq!(page(&json!({ "items": [{ "track": track(A) }], "limit": 50, "offset": 0, "next": null })).next, None);
        assert_eq!(page(&json!({ "next": "x" })), Page::default());
        assert_eq!(page(&Value::Null), Page::default());
    }

    #[test]
    fn only_own_playlists_are_offered() {
        let list = |owner: &str, id: &str, name: &str| json!({ "id": id, "name": name, "owner": { "id": owner }, "items": { "total": 7 } });
        let value = json!({ "items": [list("me", A, "Моє"), list("spotify", B, "Чуже"), null] });
        assert_eq!(own_playlists(&value, "me"), [Playlist { id: A.into(), title: "Моє".into(), count: Some(7) }]);
        assert!(own_playlists(&value, "").is_empty());
    }

    #[test]
    fn refusals_are_told_apart() {
        let api = |status: u16, reason: &str| json!({ "error": { "status": status, "message": "x", "reason": reason } }).to_string();
        assert_eq!(fault(403, "Check settings on https://developer.spotify.com/dashboard, the user may not be registered.", None), Fault::NotListed);
        assert_eq!(fault(403, "Active premium subscription required for the owner of the app.", None), Fault::OwnerPremium);
        assert_eq!(fault(403, &api(403, "PREMIUM_REQUIRED"), None), Fault::Premium);
        assert_eq!(fault(403, &api(403, ""), None), Fault::Forbidden);
        assert_eq!(fault(401, "", None), Fault::Expired);
        assert_eq!(fault(429, &api(429, "QUOTA_EXCEEDED"), Some(900)), Fault::Quota(900));
        assert_eq!(fault(429, r#"{"error":{"status":429,"message":"Too many requests"}}"#, Some(7)), Fault::Limited(7));
        assert_eq!(fault(502, "<html>", None), Fault::Server(502));
    }
}
