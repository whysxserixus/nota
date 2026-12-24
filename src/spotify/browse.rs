//! Каталог і бібліотека Spotify для режиму Spotify: ті самі прості об'єкти track/album/playlist/artist, що й в
//! `engine_api.js`, тож інтерфейс малює їх тими ж картками. Лише те, що дозволяє тариф Personal (схема на грудень
//! 2026): добірок, нових релізів і топ-треків артиста Spotify стороннім застосункам більше не віддає.

use super::api::{list, next, request, text, valid_id};
use super::{Fault, Spotify};
use crate::playback::{Ref, Source};
use crate::*;

const LIBRARY_LIMIT: u32 = 50;
/// Більше пошук і альбоми артиста Spotify не віддає.
const SMALL_LIMIT: u32 = 10;
const SEARCH_END: u32 = 1000;
const SHELF: u32 = 20;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(super) enum Item {
    Track(TrackItem),
    Card(Card),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct TrackItem {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    track: Track,
    unavailable: bool,
}

/// Альбом, плейлист або артист.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Card {
    #[serde(rename = "type")]
    kind: &'static str,
    source: Source,
    browse_id: String,
    title: String,
    subtitle: String,
    cover: String,
    /// Скільки треків; `None` – Spotify не сказав.
    count: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct Page {
    header: Option<Card>,
    /// Власний плейлист: прибрати його з бібліотеки означало б видалити.
    own: bool,
    pub items: Vec<Item>,
    /// З якого місця просити далі (число або курсор); порожній – це кінець.
    next: Option<Value>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub(super) struct Found {
    pub tracks: Page,
    pub artists: Page,
    pub albums: Page,
    pub playlists: Page,
}

impl Page {
    /// Плейлисти самих слухачів: редакційних (власник – Spotify) стороннім застосункам не віддають.
    pub(super) fn listeners(&self) -> impl Iterator<Item = String> + '_ {
        self.items.iter().filter_map(|item| match item {
            Item::Card(card) if card.subtitle != "Spotify" && card.count.is_none_or(|count| count >= 10) => Some(card.browse_id.clone()),
            _ => None,
        })
    }

    /// Лише треки, які можна ввімкнути.
    pub(super) fn playable(self) -> Vec<Track> {
        self.items.into_iter().filter_map(|item| match item { Item::Track(t) if !t.unavailable => Some(t.track), _ => None }).collect()
    }
}

impl Card {
    pub(super) fn id(&self) -> &str {
        &self.browse_id
    }
}

fn names(artists: &Value) -> Vec<String> {
    list(artists).iter().map(|a| text(&a["name"])).filter(|n| !n.is_empty()).collect()
}

/// Найменша картинка, якій вистачає `width` пікселів; Spotify дає їх від найбільшої.
fn cover(images: &Value, width: u64) -> String {
    let images = list(images);
    let fits = images.iter().rev().find(|i| i["width"].as_u64().is_some_and(|w| w >= width));
    fits.or(images.first()).map(|i| text(&i["url"])).unwrap_or_default()
}

/// Подкасти, локальні файли й вилучені треки (null) пропускаємо: грати їх Nota не вміє.
fn track(value: &Value, album: Option<&Value>) -> Option<Item> {
    let id = value["id"].as_str().filter(|id| valid_id(id))?;
    if value["is_local"].as_bool().unwrap_or(false) || value["type"].as_str().is_some_and(|kind| kind != "track") {
        return None;
    }
    let album = album.unwrap_or(&value["album"]);
    Some(Item::Track(TrackItem {
        kind: "track",
        unavailable: value["is_playable"].as_bool() == Some(false) || value["restrictions"].is_object(),
        track: Track {
            source: Source::Spotify,
            video_id: id.to_string(),
            title: text(&value["name"]),
            artist: names(&value["artists"]).join(", "),
            artists: list(&value["artists"]).iter().map(|a| Ref { name: text(&a["name"]), id: text(&a["id"]) }).collect(),
            album: album["name"].as_str().map(|name| Ref { name: name.to_string(), id: text(&album["id"]) }),
            duration: value["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0,
            cover: cover(&album["images"], 600),
            explicit: value["explicit"].as_bool().unwrap_or(false),
            isrc: text(&value["external_ids"]["isrc"]),
        },
    }))
}

fn artist_card(value: &Value) -> Option<Card> {
    let id = value["id"].as_str().filter(|id| valid_id(id))?;
    Some(Card { kind: "artist", source: Source::Spotify, browse_id: id.to_string(), title: text(&value["name"]), cover: cover(&value["images"], 300), ..Default::default() })
}

fn album_card(value: &Value) -> Option<Card> {
    let id = value["id"].as_str().filter(|id| valid_id(id))?;
    let year = value["release_date"].as_str().and_then(|d| d.get(..4)).unwrap_or_default().to_string();
    let mut about = vec![names(&value["artists"]).join(", "), year];
    about.retain(|part| !part.is_empty());
    Some(Card {
        kind: "album",
        source: Source::Spotify,
        browse_id: id.to_string(),
        title: text(&value["name"]),
        subtitle: about.join(" · "),
        cover: cover(&value["images"], 300),
        count: value["total_tracks"].as_u64(),
    })
}

fn playlist_card(value: &Value) -> Option<Card> {
    let id = value["id"].as_str().filter(|id| valid_id(id))?;
    Some(Card {
        kind: "playlist",
        source: Source::Spotify,
        browse_id: id.to_string(),
        title: text(&value["name"]),
        subtitle: text(&value["owner"]["display_name"]),
        cover: cover(&value["images"], 300),
        // `tracks` – стара назва `items`.
        count: value["items"]["total"].as_u64().or_else(|| value["tracks"]["total"].as_u64()),
    })
}

/// Сторінка Spotify (`items`, `limit`, `offset`, `next`) → `Page`. Відлік іде за запитаними місцями, а не за
/// показаними треками: пропущений подкаст не має зсувати наступну сторінку.
fn page(value: &Value, parse: impl Fn(&Value) -> Option<Item>) -> Page {
    Page { header: None, own: false, items: list(&value["items"]).iter().filter_map(parse).collect(), next: next(value).map(Value::from) }
}

fn wrapped_track(value: &Value) -> Option<Item> {
    track(if value["item"].is_object() { &value["item"] } else { &value["track"] }, None)
}

fn found(value: &Value) -> Found {
    let end = |mut page: Page| {
        page.next = page.next.filter(|next| next.as_u64().is_some_and(|n| n + u64::from(SMALL_LIMIT) <= u64::from(SEARCH_END)));
        page
    };
    Found {
        tracks: end(page(&value["tracks"], |v| track(v, None))),
        artists: end(page(&value["artists"], |v| artist_card(v).map(Item::Card))),
        albums: end(page(&value["albums"], |v| album_card(v).map(Item::Card))),
        playlists: end(page(&value["playlists"], |v| playlist_card(v).map(Item::Card))),
    }
}

async fn get(app: &AppHandle, path: &str, query: &[(&str, String)]) -> Result<Value, Fault> {
    request(app, reqwest::Method::GET, path, query, None).await
}

fn window(limit: u32, offset: u32) -> Vec<(&'static str, String)> {
    vec![("limit", limit.to_string()), ("offset", offset.to_string())]
}

/// Останні 50 прослуховувань – більше Spotify не віддає. Один трек слухають і по кілька разів, а в списку він один.
async fn recent(app: &AppHandle) -> Result<Page, Fault> {
    let mut page = page(&get(app, "/me/player/recently-played", &[("limit", LIBRARY_LIMIT.to_string())]).await?, wrapped_track);
    let mut seen = std::collections::HashSet::new();
    page.items.retain(|item| matches!(item, Item::Track(t) if seen.insert(t.track.video_id.clone())));
    page.next = None;
    Ok(page)
}

/// Полиця головної. Кожна – окремий запит, тож збій однієї не ховає решти.
pub(super) async fn home(app: &AppHandle, shelf: &str) -> Result<Page, Fault> {
    let mut page = match shelf {
        "recent" => {
            let mut page = recent(app).await?;
            page.items.truncate(SHELF as usize);
            page
        }
        "tracks" => page(&get(app, "/me/top/tracks", &window(SHELF, 0)).await?, |v| track(v, None)),
        "artists" => page(&get(app, "/me/top/artists", &window(SHELF, 0)).await?, |v| artist_card(v).map(Item::Card)),
        "playlists" => page(&get(app, "/me/playlists", &window(SHELF, 0)).await?, |v| playlist_card(v).map(Item::Card)),
        "albums" => page(&get(app, "/me/albums", &window(SHELF, 0)).await?, |v| album_card(&v["album"]).map(Item::Card)),
        _ => return Err(Fault::Refused),
    };
    page.next = None;
    Ok(page)
}

/// Найчастіше слухані за `short_term` (місяць), `medium_term` (пів року) або `long_term`.
pub(super) async fn top(app: &AppHandle, range: &str) -> Result<Vec<Track>, Fault> {
    let mut args = window(LIBRARY_LIMIT, 0);
    args.push(("time_range", range.to_string()));
    Ok(page(&get(app, "/me/top/tracks", &args).await?, |v| track(v, None)).playable())
}

pub(super) async fn one(app: &AppHandle, id: &str) -> Result<Track, Fault> {
    if !valid_id(id) {
        return Err(Fault::NotFound);
    }
    match track(&get(app, &format!("/tracks/{id}"), &[]).await?, None) {
        Some(Item::Track(item)) => Ok(item.track),
        _ => Err(Fault::NotFound),
    }
}

/// Останні власні альбоми й сингли артиста з датами виходу.
pub(super) async fn albums_of(app: &AppHandle, id: &str, limit: u32) -> Result<Vec<(String, Card)>, Fault> {
    if !valid_id(id) {
        return Err(Fault::NotFound);
    }
    let mut args = window(limit, 0);
    args.push(("include_groups", "album,single".into()));
    let value = get(app, &format!("/artists/{id}/albums"), &args).await?;
    Ok(list(&value["items"]).iter().filter_map(|album| Some((text(&album["release_date"]), album_card(album)?))).collect())
}

/// `kind` – лише один тип (кнопка «Показати ще»), інакше все разом.
pub(super) async fn search(app: &AppHandle, query: &str, kind: Option<&str>, offset: u32) -> Result<Found, Fault> {
    let kind = match kind {
        None => "track,artist,album,playlist",
        Some(kind @ ("track" | "artist" | "album" | "playlist")) => kind,
        Some(_) => return Err(Fault::Refused),
    };
    search_types(app, query, kind, offset).await
}

/// `types` – через кому, як їх називає Spotify.
pub(super) async fn search_types(app: &AppHandle, query: &str, types: &str, offset: u32) -> Result<Found, Fault> {
    let mut args = window(SMALL_LIMIT, offset.min(SEARCH_END - SMALL_LIMIT));
    args.push(("q", query.chars().take(250).collect()));
    args.push(("type", types.to_string()));
    Ok(found(&get(app, "/search", &args).await?))
}

/// `from` – `next` попередньої сторінки: число, а для артистів – id останнього з них.
pub(super) async fn library(app: &AppHandle, kind: &str, from: &Value) -> Result<Page, Fault> {
    let args = window(LIBRARY_LIMIT, from.as_u64().unwrap_or(0) as u32);
    match kind {
        "songs" => Ok(page(&get(app, "/me/tracks", &args).await?, wrapped_track)),
        "albums" => Ok(page(&get(app, "/me/albums", &args).await?, |v| album_card(&v["album"]).map(Item::Card))),
        "playlists" => Ok(page(&get(app, "/me/playlists", &args).await?, |v| playlist_card(v).map(Item::Card))),
        "artists" => {
            let mut args = vec![("type", "artist".to_string()), ("limit", LIBRARY_LIMIT.to_string())];
            if let Some(after) = from.as_str().filter(|id| valid_id(id)) {
                args.push(("after", after.to_string()));
            }
            Ok(followed(&get(app, "/me/following", &args).await?))
        }
        "history" => recent(app).await,
        _ => Err(Fault::Refused),
    }
}

fn followed(value: &Value) -> Page {
    let artists = &value["artists"];
    Page {
        next: artists["cursors"]["after"].as_str().filter(|_| artists["next"].is_string()).map(Value::from),
        ..page(artists, |v| artist_card(v).map(Item::Card))
    }
}

/// Альбом, плейлист чи артист. Перший запит альбому й плейлиста віддає і заголовок, і початок списку – зайвої
/// квоти не витрачаємо.
pub(super) async fn open(app: &AppHandle, kind: &str, id: &str, offset: u32) -> Result<Page, Fault> {
    if !valid_id(id) {
        return Err(Fault::NotFound);
    }
    let args = window(LIBRARY_LIMIT, offset);
    match (kind, offset) {
        ("album", 0) => Ok(album(&get(app, &format!("/albums/{id}"), &[]).await?)),
        // Сторінка треків альбому не каже, з якого він альбому: назву й обкладинку додасть інтерфейс із заголовка.
        ("album", _) => Ok(page(&get(app, &format!("/albums/{id}/tracks"), &args).await?, |v| track(v, None))),
        ("playlist", 0) => {
            let user = app.state::<Spotify>().session.lock().await.as_ref().map(|s| s.stored.user.clone());
            let value = get(app, &format!("/playlists/{id}"), &[]).await?;
            Ok(Page { own: value["owner"]["id"].as_str() == user.as_deref(), ..playlist(&value) })
        }
        ("playlist", _) => Ok(page(&get(app, &format!("/playlists/{id}/items"), &args).await?, wrapped_track)),
        ("artist", _) => {
            let header = if offset == 0 { artist_card(&get(app, &format!("/artists/{id}"), &[]).await?) } else { None };
            let albums = get(app, &format!("/artists/{id}/albums"), &window(SMALL_LIMIT, offset)).await?;
            Ok(Page { header, ..page(&albums, |v| album_card(v).map(Item::Card)) })
        }
        _ => Err(Fault::Refused),
    }
}

fn album(value: &Value) -> Page {
    Page { header: album_card(value), ..page(&value["tracks"], |v| track(v, Some(value))) }
}

fn playlist(value: &Value) -> Page {
    let items = if value["items"].is_object() { &value["items"] } else { &value["tracks"] };
    Page { header: playlist_card(value), ..page(items, wrapped_track) }
}

/// Вмикає один трек на пристрої `device` (плеєр Nota): чергою керує Nota, а не Spotify.
pub(super) async fn play(app: &AppHandle, device: &str, id: &str, start: f64) -> Result<(), Fault> {
    let body = serde_json::json!({ "uris": [format!("spotify:track:{id}")], "position_ms": (start * 1000.0).round() as u64 });
    request(app, reqwest::Method::PUT, "/me/player/play", &[("device_id", device.to_string())], Some(body)).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: &str = "4iV5W9uYEdYUVa79Axb7Rh";
    const B: &str = "1301WleyT98MSxVHPZCA6M";

    fn song(id: &str) -> Value {
        json!({
            "type": "track", "id": id, "name": "Пісня", "duration_ms": 215_500, "explicit": true, "is_local": false,
            "artists": [{ "name": "Перший", "id": "x" }, { "name": "Другий", "id": "y" }],
            "album": { "id": B, "name": "Альбом", "images": [{ "url": "https://i.scdn.co/640", "width": 640 }, { "url": "https://i.scdn.co/300", "width": 300 }, { "url": "https://i.scdn.co/64", "width": 64 }] },
        })
    }

    fn tracks(page: &Page) -> Vec<&TrackItem> {
        page.items.iter().map(|i| match i { Item::Track(t) => t, Item::Card(c) => panic!("картка {c:?}") }).collect()
    }

    #[test]
    fn track_becomes_a_nota_track() {
        let Some(Item::Track(item)) = track(&song(A), None) else { panic!() };
        assert_eq!(item.track.source, Source::Spotify);
        assert_eq!((item.track.video_id.as_str(), item.track.artist.as_str()), (A, "Перший, Другий"));
        assert_eq!(item.track.duration, 215.5);
        assert_eq!(item.track.cover, "https://i.scdn.co/640");
        assert!(!item.unavailable);
        let shown = serde_json::to_value(&item).unwrap();
        assert_eq!((&shown["type"], &shown["source"], &shown["videoId"]), (&json!("track"), &json!("spotify"), &json!(A)));
        assert_eq!(shown["artists"][0], json!({ "name": "Перший", "id": "x" }));
    }

    #[test]
    fn playlist_skips_what_cannot_play_but_keeps_paging() {
        let mut local = song(A);
        local["is_local"] = json!(true);
        let mut blocked = song(B);
        blocked["is_playable"] = json!(false);
        let mut episode = song(A);
        episode["type"] = json!("episode");
        let value = json!({
            "id": A, "name": "Плейлист", "owner": { "display_name": "Хтось" }, "images": null,
            "items": { "total": 180, "limit": 50, "offset": 0, "next": "https://api.spotify.com/…", "items": [
                { "item": song(A) }, { "item": null }, { "item": local }, { "item": episode }, { "item": blocked }, { "track": song(B) },
            ] },
        });
        let page = playlist(&value);
        assert_eq!(tracks(&page).iter().map(|t| (t.track.video_id.as_str(), t.unavailable)).collect::<Vec<_>>(), [(A, false), (B, true), (B, false)]);
        assert_eq!(page.next, Some(json!(50)));
        let header = page.header.unwrap();
        assert_eq!((header.title.as_str(), header.subtitle.as_str(), header.count), ("Плейлист", "Хтось", Some(180)));
    }

    #[test]
    fn foreign_playlist_without_items_is_only_a_header() {
        let page = playlist(&json!({ "id": A, "name": "Чужий", "owner": {} }));
        assert!(page.header.is_some() && page.items.is_empty() && page.next.is_none());
    }

    #[test]
    fn album_tracks_take_cover_and_name_from_the_album() {
        let mut bare = song(A);
        bare.as_object_mut().unwrap().remove("album");
        let value = json!({
            "id": B, "name": "Альбом", "release_date": "2019-05-01", "total_tracks": 1, "artists": [{ "name": "Перший" }],
            "images": [{ "url": "https://i.scdn.co/640", "width": 640 }],
            "tracks": { "items": [bare], "limit": 50, "offset": 0, "next": null },
        });
        let page = album(&value);
        let item = tracks(&page)[0];
        assert_eq!(item.track.album, Some(Ref { name: "Альбом".into(), id: B.into() }));
        assert_eq!(item.track.cover, "https://i.scdn.co/640");
        assert_eq!(page.header.unwrap().subtitle, "Перший · 2019");
        assert_eq!(page.next, None);
    }

    #[test]
    fn search_ignores_nulls_and_stops_at_the_limit() {
        let value = json!({
            "tracks": { "items": [song(A)], "limit": 10, "offset": 0, "next": "x" },
            "playlists": { "items": [null, { "id": A, "name": "П", "owner": { "display_name": "О" }, "tracks": { "total": 3 } }], "limit": 10, "offset": 990, "next": "x" },
        });
        let found = found(&value);
        assert_eq!(found.tracks.next, Some(json!(10)));
        assert_eq!(found.playlists.items.len(), 1);
        assert_eq!(found.playlists.next, None);
        assert_eq!(found.albums, Page::default());
    }

    #[test]
    fn followed_artists_go_by_cursor() {
        let artist = json!({ "id": A, "name": "Гурт", "images": [] });
        let more = followed(&json!({ "artists": { "items": [artist], "next": "x", "cursors": { "after": A } } }));
        assert_eq!((more.items.len(), more.next), (1, Some(json!(A))));
        assert_eq!(followed(&json!({ "artists": { "items": [], "next": null, "cursors": { "after": null } } })), Page::default());
        assert_eq!(followed(&Value::Null), Page::default());
    }
}
