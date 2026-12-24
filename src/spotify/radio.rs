//! Радіо в режимі Spotify. Рекомендацій і схожих артистів Spotify стороннім застосункам не дає, а ключ Last.fm, що має
//! Nota, на такі запити відповідає «Pro Required». Тож схоже підказують слухачі: беремо кілька публічних плейлистів,
//! які знаходяться за іменем артиста, і дивимось, кого в них ставлять поруч. Квота невелика, тому відповіді живуть до
//! кінця сеансу.

use super::browse::{self, search_types};
use super::{Fault, Spotify};
use crate::import::{song_key, title_versions};
use crate::*;

/// Зі скількох чужих плейлистів збираємо сусідів і скільки разів для цього пробуємо.
const PLAYLISTS: usize = 3;
const TRIES: usize = 5;
const ARTISTS: usize = 8;
const PER_ARTIST: usize = 4;
const LENGTH: usize = 25;
const TASTE_FOR: Duration = Duration::from_secs(6 * 3600);
const KEEP: usize = 500;

#[derive(Default)]
pub(super) struct Cache {
    radios: HashMap<String, Vec<Track>>,
    artists: HashMap<String, Vec<Track>>,
    /// Артист → плейлисти, у яких він є.
    company: HashMap<String, Vec<Vec<Track>>>,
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

fn plays(track: &Track, name: &str) -> bool {
    track.artists.iter().any(|artist| artist.name.to_lowercase() == name)
}

/// Плейлисти слухачів, де артист стоїть поруч з іншими; суцільні збірки його самого нічого не підказують.
async fn company(app: &AppHandle, lead: &str) -> Result<Vec<Vec<Track>>, Fault> {
    let key = lead.to_lowercase();
    if let Some(known) = app.state::<Spotify>().radio.locked().company.get(&key) {
        return Ok(known.clone());
    }
    let found = search_types(app, lead, "playlist", 0).await?.playlists;
    let mut out: Vec<Vec<Track>> = Vec::new();
    for id in found.listeners().take(TRIES) {
        if out.len() == PLAYLISTS {
            break;
        }
        let tracks = match browse::open(app, "playlist", &id, 0).await {
            Ok(page) => page.playable(),
            // Плейлист закрили або Spotify його не віддає.
            Err(Fault::NotFound | Fault::Forbidden) => continue,
            Err(fault) if out.is_empty() => return Err(fault),
            Err(_) => break,
        };
        let own = tracks.iter().filter(|track| plays(track, &key)).count();
        if own > 0 && own * 2 <= tracks.len() {
            out.push(tracks);
        }
    }
    app.state::<Spotify>().radio.locked().company.insert(key, out.clone());
    Ok(out)
}

/// Сусіди за плейлистами: спершу ті, хто є в більшій кількості з них, далі – у кого там більше треків.
fn neighbours(lead: &str, playlists: Vec<Vec<Track>>) -> Vec<Vec<Track>> {
    let lead = lead.to_lowercase();
    let mut found: Vec<(String, std::collections::BTreeSet<usize>, Vec<Track>)> = Vec::new();
    for (at, tracks) in playlists.into_iter().enumerate() {
        for track in tracks.into_iter().filter(|track| !plays(track, &lead)) {
            let name = track.lead_artist().to_lowercase();
            let entry = match found.iter_mut().find(|(known, _, _)| *known == name) {
                Some(entry) => entry,
                None => {
                    found.push((name, Default::default(), Vec::new()));
                    found.last_mut().expect("щойно додано")
                }
            };
            entry.1.insert(at);
            entry.2.push(track);
        }
    }
    found.sort_by_key(|(_, lists, tracks)| std::cmp::Reverse((lists.len(), tracks.len())));
    found.into_iter().map(|(_, _, tracks)| tracks).collect()
}

/// Артисти, яких слухачі ставлять поруч із цим.
pub(super) async fn similar_artists(app: &AppHandle, name: &str) -> Result<Vec<playback::Ref>, Fault> {
    let groups = neighbours(name, company(app, name).await?);
    Ok(groups.iter().filter_map(|tracks| tracks.first()?.artists.first().cloned()).take(12).collect())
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
    let mut groups = vec![by_artist(app, &lead).await?];
    // Квоту вичерпано чи зникла мережа: радіо буде з того, що вже є.
    groups.extend(neighbours(&lead, company(app, &lead).await.unwrap_or_default()).into_iter().take(ARTISTS));
    let own = taste(app).await.unwrap_or_default();
    let near = |track: &Track| groups.iter().any(|group| group.iter().any(|other| other.lead_artist() == track.lead_artist()));
    // Сусідів не знайшлося – лишається смак самого користувача.
    let mine = if groups.len() > 1 { own.into_iter().filter(near).collect() } else { shuffled(own) };
    groups.push(mine);
    let shared = app.state::<Shared>();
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
    fn neighbours_are_ranked_by_playlists_they_share() {
        let lists = vec![
            vec![track("1", "x", "Lead"), track("2", "x", "Once"), track("3", "y", "Once"), track("4", "x", "Both")],
            vec![track("5", "x", "Lead"), track("6", "y", "Both")],
        ];
        let found: Vec<_> = neighbours("lead", lists).iter().map(|tracks| (tracks[0].artist.clone(), tracks.len())).collect();
        assert_eq!(found, [("Both".to_string(), 2), ("Once".to_string(), 2)]);
    }
}
