//! Radio in Spotify mode. Spotify gives third-party apps no recommendations or similar artists, and Nota's
//! Last.fm key answers "Pro Required" to such requests. So listeners suggest what is similar: we take several
//! public playlists found by the artist's name and look at who is placed next to them. The quota is small, so
//! the answers live until the end of the session.

use super::browse::{self, search_types};
use super::{Fault, Spotify};
use crate::import::{song_key, title_versions};
use crate::*;

/// From how many public playlists the neighbours are collected, and how many attempts are
/// made for that.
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
    /// Artist → playlists they are in.
    company: HashMap<String, Vec<Vec<Track>>>,
    /// The user's top and saved tracks.
    taste: Option<(Instant, Vec<Track>)>,
}

/// Popular tracks of the artist: a search by name, without other people's songs where the
/// artist is only in the title.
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

/// Listeners' playlists where the artist stands next to others; collections of that artist alone suggest
/// nothing.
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
            // The playlist was made private or Spotify does not provide it.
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

/// Neighbours by playlists: first those found in more of them, then those with more tracks there.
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

/// Artists that listeners place next to this one.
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

/// A track by id: from the queue or from Spotify.
pub(super) async fn seed(app: &AppHandle, id: &str) -> Result<Track, Fault> {
    let known = app.state::<Shared>().playback.locked().queue.iter().find(|t| t.video_id == id).cloned();
    match known {
        Some(track) => Ok(track),
        None => browse::one(app, id).await,
    }
}

pub(super) async fn radio(app: &AppHandle, id: &str) -> Result<Vec<Track>, Fault> {
    let spotify = app.state::<Spotify>();
    // The radio from one track is requested both by the queue and by the preparation for
    // its end: the second one waits for the ready result.
    let _turn = spotify.radio_turn.lock().await;
    if let Some(known) = spotify.radio.locked().radios.get(id) {
        return Ok(known.clone());
    }
    let seed = seed(app, id).await?;
    let lead = seed.lead_artist();
    let mut groups = vec![by_artist(app, &lead).await?];
    // The quota is used up or the network is gone: the radio is made from what there
    // already is.
    groups.extend(neighbours(&lead, company(app, &lead).await.unwrap_or_default()).into_iter().take(ARTISTS));
    let own = taste(app).await.unwrap_or_default();
    let near = |track: &Track| groups.iter().any(|group| group.iter().any(|other| other.lead_artist() == track.lead_artist()));
    // No neighbours were found – what remains is the user's own taste.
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

/// In turn from each group, without `seed` itself, repeats (including the same recording from another album),
/// dislikes and live or other versions, unless `seed` itself is one.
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
    // When there are few similar artists, the radio must still be as long as an album.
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
