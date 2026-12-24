//! Радіо в режимі Spotify. Рекомендацій Spotify стороннім застосункам не дає (`/recommendations` і «схожі артисти»
//! закриті), тож схоже підказує Last.fm, а грають треки, знайдені звичайним пошуком Spotify. Квота невелика: один
//! запит дає десяток треків артиста, і відповіді живуть до кінця сеансу.

use super::browse::{self, search_types};
use super::{Fault, Spotify};
use crate::import::{song_key, title_versions};
use crate::*;

/// Скількох схожих артистів питаємо в Spotify – стільки ж запитів.
const ARTISTS: usize = 5;
const PER_ARTIST: usize = 4;
const LENGTH: usize = 25;
const TASTE_FOR: Duration = Duration::from_secs(6 * 3600);
const KEEP: usize = 500;

#[derive(Default)]
pub(super) struct Cache {
    radios: HashMap<String, Vec<Track>>,
    artists: HashMap<String, Vec<Track>>,
    /// Топ і збережені треки користувача.
    taste: Option<(Instant, Vec<Track>)>,
}

/// Популярні треки артиста: пошук за ним, без чужих пісень, де артист лише в назві.
pub(super) async fn by_artist(app: &AppHandle, name: &str) -> Result<Vec<Track>, Fault> {
    let key = name.to_lowercase();
    if let Some(known) = app.state::<Spotify>().radio.locked().artists.get(&key) {
        return Ok(known.clone());
    }
    let query = format!("artist:\"{}\"", name.replace('"', " "));
    let mut tracks = search_types(app, &query, "track", 0).await?.tracks.playable();
    tracks.retain(|track| track.artists.iter().any(|artist| artist.name.to_lowercase() == key));
    let spotify = app.state::<Spotify>();
    let mut cache = spotify.radio.locked();
    if cache.artists.len() >= KEEP {
        cache.artists.clear();
    }
    cache.artists.insert(key, tracks.clone());
    Ok(tracks)
}

async fn taste(app: &AppHandle) -> Result<Vec<Track>, Fault> {
    if let Some((at, tracks)) = &app.state::<Spotify>().radio.locked().taste {
        if at.elapsed() < TASTE_FOR {
            return Ok(tracks.clone());
        }
    }
    let mut tracks = browse::top(app, "medium_term").await?;
    tracks.extend(browse::library(app, "songs", &Value::Null).await?.playable());
    app.state::<Spotify>().radio.locked().taste = Some((Instant::now(), tracks.clone()));
    Ok(tracks)
}

/// Трек за id: з черги або від Spotify.
pub(super) async fn seed(app: &AppHandle, id: &str) -> Result<Track, Fault> {
    let known = app.state::<Shared>().playback.locked().queue.iter().find(|t| t.video_id == id).cloned();
    match known {
        Some(track) => Ok(track),
        None => browse::one(app, id).await,
    }
}

pub(super) async fn radio(app: &AppHandle, id: &str) -> Result<Vec<Track>, Fault> {
    let spotify = app.state::<Spotify>();
    // Радіо від одного треку просять і черга, і підготовка до її кінця: другий чекає готове.
    let _turn = spotify.radio_turn.lock().await;
    if let Some(known) = spotify.radio.locked().radios.get(id) {
        return Ok(known.clone());
    }
    let seed = seed(app, id).await?;
    let lead = seed.lead_artist();
    let shared = app.state::<Shared>();
    let similar = lastfm::similar_tracks(&shared.http, &lead, &seed.title).await;
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: String| {
        if name.to_lowercase() != lead.to_lowercase() && !names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            names.push(name);
        }
    };
    similar.iter().for_each(|(artist, _)| add(artist.clone()));
    if similar.len() < 10 {
        lastfm::similar_artists(&shared.http, &lead).await.into_iter().for_each(add);
    }

    let mut groups = vec![by_artist(app, &lead).await?];
    for name in names.iter().take(ARTISTS) {
        match by_artist(app, name).await {
            Ok(tracks) => groups.push(closest(tracks, &similar)),
            // Квоту вичерпано чи зникла мережа: радіо буде з того, що вже є.
            Err(_) => break,
        }
    }
    let own = taste(app).await.unwrap_or_default();
    let near = |track: &Track| track.artists.iter().any(|a| a.name == lead || names.contains(&a.name));
    // Last.fm артиста не знає – лишається смак самого користувача.
    groups.push(if groups.len() > 1 { own.into_iter().filter(near).collect() } else { shuffled(own) });
    let tracks = blend(&seed, groups, |id| shared.dislikes.contains(id));
    if !tracks.is_empty() {
        let mut cache = spotify.radio.locked();
        if cache.radios.len() >= KEEP {
            cache.radios.clear();
        }
        cache.radios.insert(id.to_string(), tracks.clone());
    }
    Ok(tracks)
}

/// Спершу ті, що Last.fm назвав схожими, далі – решта популярних того ж артиста.
fn closest(mut tracks: Vec<Track>, similar: &[(String, String)]) -> Vec<Track> {
    let keys: Vec<_> = similar.iter().map(|(artist, title)| song_key(title, artist)).collect();
    tracks.sort_by_key(|track| !keys.contains(&song_key(&track.title, &track.lead_artist())));
    tracks
}

fn shuffled(mut tracks: Vec<Track>) -> Vec<Track> {
    for i in (1..tracks.len()).rev() {
        tracks.swap(i, u64::from_le_bytes(config::random_bytes::<8>()) as usize % (i + 1));
    }
    tracks
}

/// По черзі з кожної групи, без самого `seed`, повторів (зокрема того самого запису з іншого альбому), дизлайків і
/// концертних чи інших версій, якщо й сам `seed` не така.
fn blend(seed: &Track, groups: Vec<Vec<Track>>, disliked: impl Fn(&str) -> bool) -> Vec<Track> {
    let key = |track: &Track| song_key(&track.title, &track.lead_artist());
    let versions = title_versions(&seed.title);
    let mut seen = std::collections::HashSet::from([key(seed)]);
    let mut groups: Vec<_> = groups
        .into_iter()
        .map(|group| group.into_iter().filter(|t| title_versions(&t.title).iter().all(|v| versions.contains(v)) && !disliked(&t.video_id)).collect::<Vec<_>>().into_iter())
        .collect();
    let mut out = Vec::new();
    for _ in 0..PER_ARTIST {
        for group in &mut groups {
            if let Some(track) = group.find(|track| seen.insert(key(track))) {
                out.push(track);
            }
        }
    }
    // Коли схожих артистів мало, радіо все одно має бути завдовжки з альбом.
    for track in groups.into_iter().flatten() {
        if out.len() < LENGTH && seen.insert(key(&track)) {
            out.push(track);
        }
    }
    out.truncate(LENGTH);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track { source: Source::Spotify, video_id: id.into(), title: title.into(), artist: artist.into(), artists: vec![playback::Ref { name: artist.into(), id: String::new() }], ..Default::default() }
    }

    fn ids(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|t| t.video_id.as_str()).collect()
    }

    #[test]
    fn radio_alternates_artists_without_repeats_versions_and_dislikes() {
        let seed = track("s", "Hurt", "A");
        let groups = vec![
            vec![track("s2", "Hurt - Remastered 2011", "A"), track("a1", "One", "A"), track("a2", "Two", "A")],
            vec![track("b1", "Song", "B"), track("b2", "Song - Live", "B"), track("b3", "Song - Single Version", "B"), track("b4", "Other", "B")],
            vec![track("c1", "Bad", "C"), track("a1", "One", "A")],
        ];
        assert_eq!(ids(&blend(&seed, groups, |id| id == "c1")), ["a1", "b1", "a2", "b4"]);
    }

    #[test]
    fn live_seed_may_bring_live_tracks() {
        let seed = track("s", "Hurt - Live", "A");
        assert_eq!(ids(&blend(&seed, vec![vec![track("b", "Song - Live at X", "B"), track("c", "Song - Remix", "C")]], |_| false)), ["b"]);
    }

    #[test]
    fn named_by_lastfm_go_first() {
        let tracks = vec![track("1", "Hit", "B"), track("2", "Deep Cut - 2009 Remaster", "B")];
        assert_eq!(ids(&closest(tracks, &[("B".into(), "Deep Cut".into())])), ["2", "1"]);
    }
}
