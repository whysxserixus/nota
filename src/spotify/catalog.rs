//! The methods of `engine_api.js` in Spotify's terms: the same names and the same shape of answers, so the
//! home page, mixes, radio, party and remote work with one code in any service. Called by `engine_call`.

use super::browse::{self, search_types};
use super::{library, radio, Fault, Spotify};
use crate::*;
use serde_json::json;

const RELEASES_PER_ARTIST: u32 = 5;
const RELEASE_ARTISTS: usize = 8;
const RELEASES: usize = 20;

/// Moods are searched for among playlists, genres with the `genre:` filter among tracks and
/// artists.
const MOODS: [(&str, &str, &str); 9] = [
    ("Енергія", "workout", "#c2185b"), ("Релакс", "chill", "#00796b"), ("Фокус", "focus", "#3949ab"), ("Вечірка", "party", "#8e24aa"), ("Сон", "sleep", "#455a64"),
    ("Романтика", "romance", "#d81b60"), ("Сумне", "sad", "#546e7a"), ("Гарний настрій", "feel good", "#ef6c00"), ("У дорогу", "road trip", "#2e7d32"),
];
const GENRES: [(&str, &str, &str); 16] = [
    ("Українська музика", "ukrainian", "#1565c0"), ("Поп", "pop", "#d81b60"), ("Рок", "rock", "#c62828"), ("Хіп-хоп", "hip hop", "#6d4c41"), ("Електроніка", "electronic", "#00838f"),
    ("Інді", "indie", "#558b2f"), ("Метал", "metal", "#37474f"), ("R&B", "r&b", "#6a1b9a"), ("Джаз", "jazz", "#ad8b00"), ("Класика", "classical", "#4e342e"), ("Фолк", "folk", "#827717"),
    ("Панк", "punk", "#ad1457"), ("Соул", "soul", "#d84315"), ("K-pop", "k-pop", "#7b1fa2"), ("Латина", "latin", "#e65100"), ("Реґі", "reggae", "#2e7d32"),
];

fn text(args: &[Value], at: usize) -> String {
    args.get(at).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn section(title: &str, items: &impl Serialize) -> Value {
    json!({ "title": title, "items": items })
}

fn filled(sections: Vec<Value>) -> Value {
    json!({ "sections": sections.into_iter().filter(|s| s["items"].as_array().is_some_and(|items| !items.is_empty())).collect::<Vec<_>>() })
}

pub(crate) async fn call(app: &AppHandle, method: &str, args: &[Value]) -> Result<Value, String> {
    answer(app, method, args).await.map_err(|fault| fault.to_string())
}

async fn answer(app: &AppHandle, method: &str, args: &[Value]) -> Result<Value, Fault> {
    let first = text(args, 0);
    match method {
        "search" => {
            let found = browse::search(app, &first, None, 0).await?;
            Ok(json!({ "tracks": found.tracks.items, "artists": found.artists.items, "albums": found.albums.items, "playlists": found.playlists.items }))
        }
        "isrc" => Ok(json!({ "tracks": search_types(app, &format!("isrc:{first}"), "track", 0).await?.tracks.items })),
        "radio" => Ok(json!({ "videoId": first, "tracks": typed(radio::radio(app, &first).await?) })),
        "rating" => Ok(json!({ "videoId": first, "status": library::rating(app, &first).await? })),
        "playlists" => {
            let user = app.state::<Spotify>().session.lock().await.as_ref().map(|s| s.stored.user.clone()).unwrap_or_default();
            let list = super::api::playlists(app, &user).await?;
            Ok(list.into_iter().map(|p| json!({ "playlistId": p.id, "title": p.title, "subtitle": "", "cover": "", "contains": false })).collect())
        }
        "playlistCreate" => {
            let ids: Vec<String> = serde_json::from_value(args.get(1).cloned().unwrap_or_default()).unwrap_or_default();
            let made = library::add(app, "", first, &ids).await?;
            Ok(json!({ "playlistId": made.id, "title": made.title, "count": made.count }))
        }
        "playlistAdd" => {
            let made = library::add(app, &first, text(args, 2), &[text(args, 1)]).await?;
            Ok(json!({ "playlistId": made.id, "videoId": text(args, 1), "title": made.title, "added": true, "created": first.is_empty() }))
        }
        "stats" => library::song(app, &first).await,
        "moods" if first.is_empty() => {
            let tiles = |list: &[(&'static str, &str, &str)], kind: &str| -> Vec<Value> {
                list.iter().map(|(title, query, color)| json!({ "title": tr(title), "params": format!("{kind}:{query}"), "color": color })).collect()
            };
            Ok(json!({ "groups": [{ "title": tr("Настрої"), "items": tiles(&MOODS, "mood") }, { "title": tr("Жанри"), "items": tiles(&GENRES, "genre") }] }))
        }
        "moods" => mood(app, &first).await,
        "releases" => Ok(json!({ "albums": search_types(app, "tag:new", "album", 0).await?.albums.items })),
        "artistReleases" => {
            let ids: Vec<String> = serde_json::from_value(args.first().cloned().unwrap_or_default()).unwrap_or_default();
            releases_of(app, &ids).await
        }
        "artistTracks" => {
            let name = text(args, 1);
            let mut tracks = radio::by_artist(app, &name).await?;
            tracks.retain(|track| track.artists.iter().any(|artist| artist.id == first));
            Ok(json!({ "tracks": typed(tracks) }))
        }
        "similarArtists" => Ok(json!(radio::similar_artists(app, &first).await?)),
        "mixSeeds" => {
            let (now, ever) = (browse::top(app, "short_term").await?, browse::top(app, "long_term").await?);
            let forgotten: Vec<_> = ever.iter().filter(|old| !now.iter().any(|t| t.video_id == old.video_id)).cloned().collect();
            let known: Vec<_> = now.iter().chain(&ever).map(|t| t.video_id.clone()).collect();
            Ok(json!({ "favorites": now, "forgotten": forgotten, "known": known }))
        }
        _ => Err(Fault::Absent),
    }
}

/// The interface tells tracks from cards by the `type` field.
fn typed(tracks: Vec<Track>) -> Vec<Value> {
    tracks
        .into_iter()
        .filter_map(|track| {
            let mut value = serde_json::to_value(track).ok()?;
            value["type"] = "track".into();
            Some(value)
        })
        .collect()
}

async fn mood(app: &AppHandle, params: &str) -> Result<Value, Fault> {
    match params.split_once(':') {
        Some(("mood", query)) => {
            let found = search_types(app, query, "playlist,album", 0).await?;
            Ok(filled(vec![section(tr("Плейлисти"), &found.playlists.items), section(tr("Альбоми"), &found.albums.items)]))
        }
        Some(("genre", query)) => {
            let found = search_types(app, &format!("genre:\"{query}\""), "track,artist", 0).await?;
            let lists = search_types(app, query, "playlist", 0).await?;
            Ok(filled(vec![section(tr("Треки"), &found.tracks.items), section(tr("Виконавці"), &found.artists.items), section(tr("Плейлисти"), &lists.playlists.items)]))
        }
        _ => Err(Fault::NotFound),
    }
}

/// New releases from several artists: one request for each, so the interface keeps the answer for
/// several hours.
async fn releases_of(app: &AppHandle, ids: &[String]) -> Result<Value, Fault> {
    let mut fresh = Vec::new();
    for id in ids.iter().take(RELEASE_ARTISTS) {
        match browse::albums_of(app, id, RELEASES_PER_ARTIST).await {
            Ok(albums) => fresh.extend(albums),
            Err(Fault::NotFound) => {}
            Err(fault) if fresh.is_empty() => return Err(fault),
            Err(_) => break,
        }
    }
    // Release dates are "YYYY-MM-DD", so they compare as text.
    let since = logs::stamp(stats::now_unix() - 365 * 86_400);
    fresh.retain(|(date, _)| date.as_str() > &since[..10]);
    fresh.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen = std::collections::HashSet::new();
    fresh.retain(|(_, card)| seen.insert(card.id().to_string()));
    Ok(fresh.into_iter().take(RELEASES).map(|(_, card)| json!(card)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_sections_are_not_shown() {
        let none: [Value; 0] = [];
        assert_eq!(filled(vec![section("a", &none), section("b", &[1])])["sections"], json!([{ "title": "b", "items": [1] }]));
    }
}
