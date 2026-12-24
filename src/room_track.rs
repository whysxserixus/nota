//! Що грає в хоста «Слухати разом», мовою, зрозумілою обом сервісам. Relay пропускає лише `videoId` (до 20 символів),
//! назву, артиста й адресу обкладинки (до 512), тож решта їде в самій адресі після `#`: браузер і старіші Nota цю
//! частину не читають, а relay міняти не треба.
//!
//! `…обкладинка#nota&s=s&t=<id Spotify>&d=259&i=<ISRC>&nt=<далі: назва>&na=<артист>&nd=<секунди>&al=<альбом>`

use crate::import::{song_key, Song};
use crate::listen::RoomState;
use crate::*;

const MARK: &str = "#nota";
/// Стільки символів адреси пропускає relay.
const RELAY_LIMIT: usize = 512;
/// Довшу адресу старіші Nota не ставлять у статус Discord. Трек Spotify вони однаково не зіграють.
const OLD_LIMIT: usize = 256;
/// Замість `videoId` у треку Spotify: у кожного свій, але не 11 символів, тож відео YouTube з таким id не існує.
const SPOTIFY_ID: &str = "sp-";
const NO_COVER: &str = "https://open.spotify.com/";

/// Трек хоста, як його почув гість.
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

/// `(videoId, адреса обкладинки)` для relay. Додаємо від найважливішого, поки влазить.
pub(crate) fn pack(track: &Track, next: Option<&Track>) -> (String, String) {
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
    if track.duration > 0.0 {
        parts.push(format!("&d={}", track.duration.round()));
    }
    // «Tyler, The Creator» – один артист, а не двоє.
    if artists != split(&track.artist) {
        parts.push(format!("&ar={}", list(&artists)));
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
            return (id, cover);
        }
    }
    (id, out)
}

/// Старіший хост нічого після `#` не додає: він завжди на YouTube Music.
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
        song: Song { title: state.title.trim().to_string(), artists, album: unescape(field("al")), duration: seconds(field("d")), ..Default::default() },
        isrc: unescape(field("i")),
        cover: if cover == NO_COVER { String::new() } else { cover.to_string() },
        next: (!next.title.is_empty()).then_some(next),
    }
}

/// Чи може це бути треком хоста: `sp-…` без самого id Spotify нічого не означає.
pub(crate) fn known(state: &RoomState) -> bool {
    let heard = unpack(state);
    match heard.source {
        Source::Spotify => true,
        _ => !heard.id.is_empty() && !heard.id.starts_with(SPOTIFY_ID) && playback::valid_video_id(&heard.id) && !playback::is_local(&heard.id),
    }
}

impl Heard {
    /// Той самий трек для гостя з тим самим сервісом.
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

    /// «Назва – Артист» для повідомлень.
    pub(crate) fn label(&self) -> String {
        [self.song.title.as_str(), &self.song.artists.join(", ")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" – ")
    }
}

/// Ключ знайденого відповідника: та сама пісня однакової тривалості, байдуже, «зараз» вона чи «далі».
pub(crate) fn match_key(service: Source, song: &Song) -> String {
    format!("{service:?}|{}|{}", song_key(&song.title, song.artists.first().map(String::as_str).unwrap_or_default()), song.duration.round())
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

    fn sent(track: &Track, next: Option<&Track>) -> RoomState {
        let (video_id, cover) = pack(track, next);
        RoomState { video_id, cover, title: track.title.clone(), artist: track.artist.clone(), ..Default::default() }
    }

    #[test]
    fn spotify_track_survives_the_relay() {
        let next = Track { title: "Обійми / Live".into(), artists: vec![artist("Океан Ельзи")], duration: 224.0, ..Default::default() };
        let state = sent(&spotify(), Some(&next));
        // Умови relay: id до 20 символів, адреса https:// до 512.
        assert!(state.video_id.len() <= 20 && playback::valid_video_id(&state.video_id) && state.video_id.len() != 11);
        assert!(state.cover.starts_with("https://") && state.cover.encode_utf16().count() <= 512);
        let heard = unpack(&state);
        assert_eq!((heard.source, heard.id.as_str(), heard.isrc.as_str()), (Source::Spotify, "4iV5W9uYEdYUVa79Axb7Rh", "USQX91902000"));
        assert_eq!((heard.song.artists.clone(), heard.song.duration), (vec!["Tyler, The Creator".to_string()], 190.0));
        assert_eq!(heard.song.album, "IGOR & Co; \"50%\"");
        assert_eq!(heard.cover, spotify().cover);
        let next = heard.next.clone().unwrap();
        assert_eq!((next.title.as_str(), next.artists.clone(), next.duration), ("Обійми / Live", vec!["Океан Ельзи".to_string()], 224.0));
        assert!(known(&state) && heard.exact().lead_artist() == "Tyler, The Creator");
    }

    #[test]
    fn youtube_state_stays_readable_for_older_versions() {
        let track = Track { video_id: "dQw4w9WgXcQ".into(), title: "Пісня".into(), artist: "Гурт, Гість".into(), duration: 200.0, cover: format!("https://lh3.googleusercontent.com/{}=w544-h544-l90-rj", "a".repeat(120)), ..Default::default() };
        let next = Track { title: "Дуже довга назва наступної пісні ".repeat(5), artist: "Гурт".into(), duration: 100.0, ..track.clone() };
        let state = sent(&track, Some(&next));
        assert_eq!(state.video_id, "dQw4w9WgXcQ");
        // Довшу обкладинку старіша Nota не показала б у Discord, а «/» зламав би їй вибір розміру картинки.
        assert!(state.cover.len() <= 256 && !state.cover.split_once('#').unwrap().1.contains('/'));
        let heard = unpack(&state);
        assert_eq!((heard.source, heard.id.as_str(), heard.song.duration, heard.next), (Source::Youtube, "dQw4w9WgXcQ", 200.0, None));
        assert_eq!(heard.song.artists, ["Гурт", "Гість"]);
        // Задовга адреса лишається як є.
        let long = Track { cover: format!("https://x/{}", "a".repeat(250)), ..track };
        assert_eq!(pack(&long, None).1, long.cover);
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
        assert_eq!(match_key(Source::Spotify, &song("Hurt - 2011 Remaster", &["A", "B"])), match_key(Source::Spotify, &song("Hurt", &["A"])));
        assert_ne!(match_key(Source::Spotify, &song("Hurt", &["A"])), match_key(Source::Youtube, &song("Hurt", &["A"])));
        assert_ne!(match_key(Source::Spotify, &song("Hurt", &["A"])), match_key(Source::Spotify, &song("Hurt - Live", &["A"])));
    }
}
