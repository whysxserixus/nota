//! What the "Listen along" host is playing, in a language both services understand. The relay lets through
//! only `videoId` (up to 20 characters), the title, the artist and the cover address (up to 512), so the rest
//! travels in the address itself after `#`: browsers and older Nota versions do not read this part, and the
//! relay need not be changed.
//!
//! `…cover#nota&s=s&t=<Spotify id>&p=1&n=2&d=259&i=<ISRC>&nt=<next:
//! title>&na=<artist>&nd=<seconds>&al=<album>`

use crate::import::Song;
use crate::listen::RoomState;
use crate::*;

const MARK: &str = "#nota";
/// This many characters of an address pass through the relay.
const RELAY_LIMIT: usize = 512;
/// Older Nota versions do not put a longer address in the Discord status. They cannot play a
/// Spotify track anyway.
const OLD_LIMIT: usize = 256;
/// Stands in for `videoId` of a Spotify track: unique for each, but not 11 characters, so no YouTube video
/// with such an id exists.
const SPOTIFY_ID: &str = "sp-";
const NO_COVER: &str = "https://open.spotify.com/";

/// What the host says about the room itself. Older Nota versions say nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Room {
    /// The host itself shows it to everyone in the Discord status, so a guest may invite to
    /// it too.
    pub public: bool,
    /// How many are listening together with the host; 0 – unknown.
    pub count: u32,
    /// Name the host entered on purpose: only such a name may be shown in Discord.
    pub name: String,
}

/// The host's track as the guest heard it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heard {
    pub source: Source,
    pub id: String,
    pub song: Song,
    pub isrc: String,
    pub cover: String,
    pub next: Option<Song>,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !c.is_control()) {
        match c {
            '%' | '&' | '=' | ';' | '/' | '"' | '\\' | '#' => out.push_str(&format!("%{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut parts = text.split('%');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        match part.get(..2).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte as char);
                out.push_str(&part[2..]);
            }
            None => out.push_str(part),
        }
    }
    out
}

fn names(track: &Track) -> Vec<String> {
    let names: Vec<String> = track.artists.iter().map(|a| a.name.clone()).filter(|name| !name.is_empty()).collect();
    if names.is_empty() { split(&track.artist) } else { names }
}

fn split(artist: &str) -> Vec<String> {
    let artist = artist.split(" • ").next().unwrap_or(artist);
    artist.split(", ").map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// `(videoId, artist, cover address)` for the relay. Added from the most important while there
/// is room.
pub(crate) fn pack(track: &Track, next: Option<&Track>, room: &Room) -> (String, String, String) {
    let spotify = track.is_spotify();
    let id = if spotify { format!("{SPOTIFY_ID}{}", track.video_id.get(5..).unwrap_or(&track.video_id)) } else { track.video_id.clone() };
    let cover = match track.cover.as_str() {
        "" if spotify => NO_COVER.to_string(),
        "" => format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", track.video_id),
        cover => cover.to_string(),
    };
    let limit = if spotify { RELAY_LIMIT } else { OLD_LIMIT };
    let list = |names: &[String]| names.iter().map(|name| escape(name)).collect::<Vec<_>>().join(";");
    let artists = names(track);
    let mut parts = vec![if spotify { format!("&s=s&t={}", track.video_id) } else { "&s=y".to_string() }];
    if room.public {
        parts.push("&p=1".into());
    }
    if room.count > 1 {
        parts.push(format!("&n={}", room.count));
    }
    if track.explicit {
        parts.push("&x=1".into());
    }
    if track.duration > 0.0 {
        parts.push(format!("&d={}", track.duration.round()));
    }
    // "Tyler, The Creator" is one artist, not two.
    let mut artist = track.artist.clone();
    if spotify || artists != split(&track.artist) {
        let part = format!("&ar={}", list(&artists));
        // Older Nota versions cannot play a Spotify track and show only the title and artist: let
        // that say what to do.
        if spotify && cover.len() + MARK.len() + parts.iter().map(String::len).sum::<usize>() + part.len() <= limit {
            artist = tr("Онови Nota, щоб чути треки зі Spotify").into();
        }
        parts.push(part);
    }
    if !room.name.is_empty() {
        parts.push(format!("&hn={}", escape(&room.name)));
    }
    if !track.isrc.is_empty() {
        parts.push(format!("&i={}", escape(&track.isrc)));
    }
    if let Some(next) = next.filter(|next| !next.is_local()) {
        parts.push(format!("&nt={}&na={}&nd={}", escape(&next.title), list(&names(next)), next.duration.round()));
    }
    let album = track.album_name();
    if !album.is_empty() {
        parts.push(format!("&al={}", escape(&album)));
    }
    let mut out = format!("{cover}{MARK}");
    for (at, part) in parts.iter().enumerate() {
        if out.len() + part.len() <= limit {
            out.push_str(part);
        } else if at == 0 {
            return (id, track.artist.clone(), cover);
        }
    }
    (id, artist, out)
}

/// An older host adds nothing after `#`: it is always on YouTube Music.
pub(crate) fn unpack(state: &RoomState) -> Heard {
    let (cover, extra) = state.cover.split_once(MARK).unwrap_or((&state.cover, ""));
    let field = |name: &str| extra.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('=')).unwrap_or_default();
    let list = |text: &str| text.split(';').filter(|name| !name.is_empty()).map(unescape).collect::<Vec<_>>();
    let seconds = |text: &str| text.parse::<f64>().ok().filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.0);
    let spotify = field("s") == "s" && playback::valid_spotify_id(field("t"));
    let artists = match list(field("ar")) {
        names if names.is_empty() => split(&state.artist),
        names => names,
    };
    let next = Song { title: unescape(field("nt")), artists: list(field("na")), duration: seconds(field("nd")), ..Default::default() };
    Heard {
        source: if spotify { Source::Spotify } else { Source::Youtube },
        id: if spotify { field("t").to_string() } else { state.video_id.clone() },
        song: Song { title: state.title.trim().to_string(), artists, album: unescape(field("al")), duration: seconds(field("d")), explicit: field("x") == "1", ..Default::default() },
        isrc: unescape(field("i")),
        cover: if cover == NO_COVER { String::new() } else { cover.to_string() },
        next: (!next.title.is_empty()).then_some(next),
    }
}

/// Whether this can be the host's track: `sp-…` without the Spotify id itself means
/// nothing.
pub(crate) fn known(state: &RoomState) -> bool {
    let heard = unpack(state);
    match heard.source {
        Source::Spotify => true,
        _ => !heard.id.is_empty() && !heard.id.starts_with(SPOTIFY_ID) && playback::valid_video_id(&heard.id) && !playback::is_local(&heard.id),
    }
}

/// A track from a service this version does not know yet: the host marked it differently from
/// what we can read.
pub(crate) fn newer(state: &RoomState) -> bool {
    !state.video_id.is_empty() && !playback::is_local(&state.video_id) && (!known(state) || state.cover.split_once(MARK).is_some_and(|(_, extra)| !matches!(service_mark(extra), "" | "s" | "y")))
}

pub(crate) fn room(state: &RoomState) -> Room {
    let extra = state.cover.split_once(MARK).map(|(_, extra)| extra).unwrap_or_default();
    let field = |name: &str| extra.split('&').find_map(|part| part.strip_prefix(name)).unwrap_or_default();
    Room { public: field("p=") == "1", count: field("n=").parse().unwrap_or(0), name: unescape(field("hn=")).trim().chars().take(32).collect() }
}

fn service_mark(extra: &str) -> &str {
    extra.split('&').find_map(|part| part.strip_prefix("s=")).unwrap_or_default()
}

impl Heard {
    /// The same track for a guest with the same service.
    pub(crate) fn exact(&self) -> Track {
        Track {
            source: self.source,
            video_id: self.id.clone(),
            title: if self.song.title.is_empty() { self.id.clone() } else { self.song.title.clone() },
            artist: self.song.artists.join(", "),
            artists: self.song.artists.iter().map(|name| playback::Ref { name: name.clone(), id: String::new() }).collect(),
            album: (!self.song.album.is_empty()).then(|| playback::Ref { name: self.song.album.clone(), id: String::new() }),
            duration: self.song.duration,
            cover: self.cover.clone(),
            isrc: self.isrc.clone(),
            ..Default::default()
        }
    }

    /// "Title – Artist" for messages.
    pub(crate) fn label(&self) -> String {
        [self.song.title.as_str(), &self.song.artists.join(", ")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" – ")
    }
}

/// Key of the match found: no matter whether the song is "now" or "next". The title is full: "Spanish
/// Version" or "feat." of the same length are other recordings.
pub(crate) fn match_key(service: Source, song: &Song) -> String {
    format!("{service:?}|{}|{}|{}", song.title.trim().to_lowercase(), song.artists.first().map(|name| name.to_lowercase()).unwrap_or_default(), song.duration.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artist(name: &str) -> playback::Ref {
        playback::Ref { name: name.into(), id: String::new() }
    }

    fn spotify() -> Track {
        Track {
            source: Source::Spotify,
            video_id: "4iV5W9uYEdYUVa79Axb7Rh".into(),
            title: "EARFQUAKE".into(),
            artist: "Tyler, The Creator".into(),
            artists: vec![artist("Tyler, The Creator")],
            album: Some(artist("IGOR & Co; \"50%\"")),
            duration: 190.4,
            cover: "https://i.scdn.co/image/ab67616d0000b2737005885df706891a3c182a57".into(),
            isrc: "USQX91902000".into(),
            ..Default::default()
        }
    }

    fn host() -> Room {
        Room { public: true, count: 3, name: "Оля & Ко".into() }
    }

    fn sent(track: &Track, next: Option<&Track>) -> RoomState {
        let (video_id, artist, cover) = pack(track, next, &host());
        RoomState { video_id, cover, title: track.title.clone(), artist, ..Default::default() }
    }

    #[test]
    fn spotify_track_survives_the_relay() {
        let next = Track { title: "Обійми / Live".into(), artists: vec![artist("Океан Ельзи")], duration: 224.0, ..Default::default() };
        let state = sent(&spotify(), Some(&next));
        // Relay conditions: id up to 20 characters, an https:// address up to 512.
        assert!(state.video_id.len() <= 20 && playback::valid_video_id(&state.video_id) && state.video_id.len() != 11);
        assert!(state.cover.starts_with("https://") && state.cover.encode_utf16().count() <= 512);
        let heard = unpack(&state);
        assert_eq!((heard.source, heard.id.as_str(), heard.isrc.as_str()), (Source::Spotify, "4iV5W9uYEdYUVa79Axb7Rh", "USQX91902000"));
        assert_eq!((heard.song.artists.clone(), heard.song.duration), (vec!["Tyler, The Creator".to_string()], 190.0));
        assert_eq!(heard.song.album, "IGOR & Co; \"50%\"");
        assert_eq!(heard.cover, spotify().cover);
        let next = heard.next.clone().unwrap();
        assert_eq!((next.title.as_str(), next.artists.clone(), next.duration), ("Обійми / Live", vec!["Океан Ельзи".to_string()], 224.0));
        // An older Nota shows only the title and "artist" – that is where it says what to
        // do.
        assert_eq!(state.artist, "Онови Nota, щоб чути треки зі Spotify");
        assert_eq!(room(&state), host());
        assert!(!newer(&state));
        let plain = pack(&spotify(), None, &Room::default()).2;
        assert_eq!(room(&RoomState { cover: plain, ..state.clone() }), Room::default());
        assert!(newer(&RoomState { video_id: "xx-4iV5W9uYEdYUVa7".into(), cover: "https://a/b#nota&s=t&t=1".into(), ..Default::default() }));
        assert!(known(&state) && heard.exact().lead_artist() == "Tyler, The Creator");
    }

    #[test]
    fn youtube_state_stays_readable_for_older_versions() {
        let track = Track { video_id: "dQw4w9WgXcQ".into(), title: "Пісня".into(), artist: "Гурт, Гість".into(), duration: 200.0, cover: format!("https://lh3.googleusercontent.com/{}=w544-h544-l90-rj", "a".repeat(120)), ..Default::default() };
        let next = Track { title: "Дуже довга назва наступної пісні ".repeat(5), artist: "Гурт".into(), duration: 100.0, ..track.clone() };
        let state = sent(&track, Some(&next));
        assert_eq!(state.video_id, "dQw4w9WgXcQ");
        // An older Nota would not show a longer cover in Discord, and "/" would break its choice of
        // the picture size.
        assert!(state.cover.len() <= 256 && !state.cover.split_once('#').unwrap().1.contains('/'));
        let heard = unpack(&state);
        assert_eq!((heard.source, heard.id.as_str(), heard.song.duration, heard.next), (Source::Youtube, "dQw4w9WgXcQ", 200.0, None));
        assert_eq!(heard.song.artists, ["Гурт", "Гість"]);
        // Too long an address stays as it is.
        let long = Track { cover: format!("https://x/{}", "a".repeat(250)), ..track };
        assert_eq!(pack(&long, None, &host()).2, long.cover);
    }

    #[test]
    fn older_host_is_youtube_and_a_bare_mark_is_nothing() {
        let old = RoomState { video_id: "dQw4w9WgXcQ".into(), title: "Пісня".into(), artist: "Гурт".into(), cover: "https://i.ytimg.com/a.jpg".into(), ..Default::default() };
        let heard = unpack(&old);
        assert_eq!((heard.source, heard.song.duration, heard.cover.as_str()), (Source::Youtube, 0.0, "https://i.ytimg.com/a.jpg"));
        assert!(known(&old));
        assert!(!known(&RoomState { video_id: "sp-4iV5W9uYEdYUVa7".into(), ..old.clone() }));
        assert!(!known(&RoomState { video_id: "loc-00112233aabbccdd".into(), ..old }));
    }

    #[test]
    fn now_and_next_share_a_match() {
        let song = |title: &str, artists: &[&str]| Song { title: title.into(), artists: artists.iter().map(|a| a.to_string()).collect(), duration: 200.2, ..Default::default() };
        assert_eq!(match_key(Source::Spotify, &song("Hurt", &["A", "B"])), match_key(Source::Spotify, &song("hurt", &["A"])));
        // The same length, but different recordings; and the other way round.
        assert_ne!(match_key(Source::Spotify, &song("Bailando (Spanish Version)", &["A"])), match_key(Source::Spotify, &song("Bailando (English Version)", &["A"])));
        assert_ne!(match_key(Source::Spotify, &song("São Paulo", &["A"])), match_key(Source::Spotify, &Song { duration: 302.0, ..song("São Paulo", &["A"]) }));
        assert_ne!(match_key(Source::Spotify, &song("Hurt", &["A"])), match_key(Source::Youtube, &song("Hurt", &["A"])));
        assert_ne!(match_key(Source::Spotify, &song("Hurt", &["A"])), match_key(Source::Spotify, &song("Hurt - Live", &["A"])));
    }
}
