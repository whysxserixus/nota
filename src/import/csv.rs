//! CSV with a list of tracks: Exportify (exportify.app, exportify.net), TuneMyMusic, Soundiiz or the user's
//! own table. Columns are found by name, the separator by the header row.

use super::Song;
use crate::spotify;

#[derive(Debug, PartialEq)]
pub(super) enum Flaw {
    Encoding,
    Header,
    Empty,
}

const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];
const TITLE: &[&str] = &["track name", "title", "track title", "song", "song name", "name", "track", "назва", "назва треку", "трек", "пісня", "название", "песня"];
const ARTIST: &[&str] = &["artist name s", "artist names", "artist name", "artists", "artist", "виконавець", "виконавці", "артист", "исполнитель", "исполнители"];
const ALBUM: &[&str] = &["album name", "album title", "album", "альбом"];
const DURATION: &[&str] = &["track duration ms", "duration ms", "duration", "track duration", "length", "time", "тривалість", "длительность"];
const LINK: &[&str] = &["track uri", "spotify uri", "spotify track uri", "uri", "spotify id", "track id", "url", "track url"];

/// UTF-8 (with or without a BOM) or UTF-16 with a BOM – that is how Excel saves "Unicode
/// Text".
fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |raw: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = raw.chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

/// Rows by RFC 4180: quotes hide the separator and line break, a doubled quote is one quote. A quote in the
/// middle of an unquoted field is an ordinary character (`7" version`). The second value tells whether all
/// quotes are closed.
fn split(text: &str, delimiter: char) -> (Vec<Vec<String>>, bool) {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let (mut quoted, mut fresh) = (false, true);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if fresh => (quoted, fresh) = (true, false),
            c if c == delimiter => {
                row.push(std::mem::take(&mut field));
                fresh = true;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                fresh = true;
            }
            c => {
                field.push(c);
                fresh = false;
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    (rows, !quoted)
}

/// An unclosed quote would swallow the rest of the file: then each line is read separately.
fn records(text: &str, delimiter: char) -> Vec<Vec<String>> {
    match split(text, delimiter) {
        (rows, true) => rows,
        (_, false) => text.lines().flat_map(|line| split(line, delimiter).0).collect(),
    }
}

fn plain(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

struct Columns {
    title: usize,
    artist: usize,
    album: Option<usize>,
    /// The column and whether its name says it holds milliseconds.
    duration: Option<(usize, bool)>,
    link: Option<usize>,
}

fn columns(header: &[String]) -> Option<Columns> {
    let names: Vec<String> = header.iter().map(|name| plain(name)).collect();
    // The order of names in the list matters: "Track Name" is more precise than "Name".
    let find = |wanted: &[&str]| wanted.iter().find_map(|name| names.iter().position(|have| have == name));
    Some(Columns {
        title: find(TITLE)?,
        artist: find(ARTIST)?,
        album: find(ALBUM),
        duration: find(DURATION).map(|at| (at, names[at].ends_with("ms"))),
        link: find(LINK),
    })
}

/// Seconds from `215000` (ms), `215`, `3:35` or `1:02:03`; anything unclear – 0 (unknown).
fn seconds(raw: &str, millis: bool) -> f64 {
    let raw = raw.trim();
    if raw.contains(':') {
        return raw.split(':').try_fold(0.0, |sum, part| part.trim().parse::<f64>().ok().map(|n| sum * 60.0 + n)).unwrap_or(0.0);
    }
    let Ok(number) = raw.replace(',', ".").parse::<f64>() else { return 0.0 };
    // A two-hour track hardly ever exists, but 7200+ in a column without units means
    // milliseconds.
    let value = if millis || number > 7200.0 { number / 1000.0 } else { number };
    if value.is_finite() && value > 0.0 { value } else { 0.0 }
}

/// "A;B" (exportify.net), "A, B" or "A\, Inc, B" (exportify.app escapes a comma in a name with a
/// backslash).
fn artists(raw: &str) -> Vec<String> {
    let separator = if raw.contains(';') { ';' } else { ',' };
    let mut out = vec![String::new()];
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|next| matches!(next, ',' | ';' | '\\')) => out.last_mut().expect("є ім'я").extend(chars.next()),
            c if c == separator => out.push(String::new()),
            c => out.last_mut().expect("є ім'я").push(c),
        }
    }
    out.into_iter().map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect()
}

/// `spotify:track:<id>`, an open.spotify.com link or a bare id.
fn track_id(raw: &str) -> String {
    let id = raw.trim().split(['?', '#']).next().unwrap_or_default().rsplit([':', '/']).next().unwrap_or_default();
    if spotify::valid_id(id) { id.to_string() } else { String::new() }
}

/// Songs and the number of rows that had to be skipped.
pub(super) fn parse(bytes: &[u8]) -> Result<(Vec<Song>, usize), Flaw> {
    let text = decode(bytes).ok_or(Flaw::Encoding)?;
    // Excel sometimes puts a `sep=;` hint before the header.
    let text = match text.split_once('\n') {
        Some((first, rest)) if first.trim().trim_matches('"').to_lowercase().starts_with("sep=") => rest.to_string(),
        _ => text,
    };
    if text.trim().is_empty() {
        return Err(Flaw::Empty);
    }
    let (rows, columns) = DELIMITERS
        .iter()
        .find_map(|&delimiter| {
            let rows: Vec<Vec<String>> = records(&text, delimiter).into_iter().skip_while(|row| row.iter().all(|f| f.trim().is_empty())).collect();
            let columns = columns(rows.first()?)?;
            Some((rows, columns))
        })
        .ok_or(Flaw::Header)?;
    let (mut songs, mut skipped) = (Vec::new(), 0);
    for row in rows.into_iter().skip(1) {
        if row.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        let cell = |at: usize| row.get(at).map(|field| field.trim()).unwrap_or_default();
        if cell(columns.title).is_empty() {
            skipped += 1;
            continue;
        }
        songs.push(Song {
            title: cell(columns.title).to_string(),
            artists: artists(cell(columns.artist)),
            album: columns.album.map(|at| cell(at).to_string()).unwrap_or_default(),
            duration: columns.duration.map(|(at, millis)| seconds(cell(at), millis)).unwrap_or(0.0),
            spotify: columns.link.map(|at| track_id(cell(at))).unwrap_or_default(),
            ..Default::default()
        });
    }
    if songs.is_empty() {
        return Err(Flaw::Empty);
    }
    Ok((songs, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "4iV5W9uYEdYUVa79Axb7Rh";

    fn titles(text: &str) -> Vec<String> {
        parse(text.as_bytes()).unwrap().0.into_iter().map(|s| s.title).collect()
    }

    #[test]
    fn exportify_app_columns() {
        let text = format!(
            "\u{feff}\"Track URI\",\"Track Name\",\"Artist URI(s)\",\"Artist Name(s)\",\"Album URI\",\"Album Name\",\"Album Artist Name(s)\",\"Track Duration (ms)\",\"Explicit\"\r\n\
             \"spotify:track:{ID}\",\"Say \"\"Hi\"\", Bob\",\"x\",\"Earth\\, Wind & Fire, Другий\",\"y\",\"Альбом\",\"Хтось\",\"215500\",\"false\"\r\n"
        );
        let (songs, skipped) = parse(text.as_bytes()).unwrap();
        let song = Song { title: "Say \"Hi\", Bob".into(), artists: vec!["Earth, Wind & Fire".into(), "Другий".into()], album: "Альбом".into(), duration: 215.5, spotify: ID.into(), ..Default::default() };
        assert_eq!((songs, skipped), (vec![song], 0));
    }

    #[test]
    fn exportify_net_columns() {
        let text = format!("Track URI,ISRC,Track Name,Album Name,Artist Name(s),Release Date,Duration (ms)\nspotify:track:{ID},X,Пісня,Альбом,Перший;Другий,2020,180000\n");
        let song = parse(text.as_bytes()).unwrap().0.remove(0);
        assert_eq!((song.artists.as_slice(), song.duration), (["Перший".to_string(), "Другий".to_string()].as_slice(), 180.0));
    }

    #[test]
    fn any_delimiter_and_excel_hint() {
        for d in [",", ";", "\t", "|"] {
            assert_eq!(titles(&format!("Title{d}Artist\nA{d}X\nB{d}Y")), ["A", "B"], "{d:?}");
        }
        assert_eq!(titles("sep=;\r\nНазва;Виконавець\r\nПісня;Гурт\r\n"), ["Пісня"]);
    }

    #[test]
    fn excel_unicode_text() {
        let text = "Title\tArtist\r\nПісня\tГурт\r\n";
        let mut little = vec![0xFF, 0xFE];
        little.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut big = vec![0xFE, 0xFF];
        big.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(parse(&little).unwrap().0[0].title, "Пісня");
        assert_eq!(parse(&big).unwrap().0[0].title, "Пісня");
    }

    #[test]
    fn quotes_hide_newlines_and_stray_ones_do_not_eat_the_file() {
        assert_eq!(titles("Title,Artist\n\"Two\nlines\",X\nB,Y"), ["Two\nlines", "B"]);
        assert_eq!(titles("Title,Artist\nSong 7\" mix,X\nB,Y"), ["Song 7\" mix", "B"]);
        assert_eq!(titles("Title,Artist\n\"Broken,X\nB,Y\nC,Z").last().map(String::as_str), Some("C"));
    }

    #[test]
    fn short_and_empty_rows() {
        let (songs, skipped) = parse("Title,Artist,Album\nA\n,X,Y\n\n,,\nB,Z,W,extra\n".as_bytes()).unwrap();
        assert_eq!((songs.len(), skipped), (2, 1));
        assert!(songs[0].artists.is_empty());
    }

    #[test]
    fn unusable_files_say_why() {
        assert_eq!(parse(b""), Err(Flaw::Empty));
        assert_eq!(parse(b"\xCF\xB3\xF1\xED\xFF"), Err(Flaw::Encoding));
        assert_eq!(parse(b"foo,bar\n1,2"), Err(Flaw::Header));
        assert_eq!(parse(b"Title,Artist\n"), Err(Flaw::Empty));
    }

    #[test]
    fn durations_and_links() {
        assert_eq!((seconds("3:35", false), seconds("1:02:03", false)), (215.0, 3723.0));
        assert_eq!((seconds("215", false), seconds("215000", false), seconds("5000", true)), (215.0, 215.0, 5.0));
        assert_eq!((seconds("?", false), seconds("-4", false), seconds("3:xx", false)), (0.0, 0.0, 0.0));
        assert_eq!(track_id(&format!("https://open.spotify.com/track/{ID}?si=1")), ID);
        assert_eq!((track_id(ID).as_str(), track_id("https://example.com/x").as_str()), (ID, ""));
    }
}
