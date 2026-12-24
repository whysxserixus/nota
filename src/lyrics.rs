use crate::i18n::{tr, trf};
use crate::import::{neutral_aside, title_versions};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Line {
    pub t: f64,
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Word {
    pub t: f64,
    pub d: f64,
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub space: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Lyrics {
    pub key: String,
    pub status: String,
    pub lines: Vec<Line>,
    pub plain: String,
    pub source: String,
}

impl Lyrics {
    pub fn with_status(key: &str, status: &str) -> Self {
        Self {
            key: key.to_string(),
            status: status.to_string(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Record {
    track_name: String,
    duration: f64,
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl Record {
    fn synced(&self) -> Option<&str> {
        self.synced_lyrics.as_deref().filter(|s| !s.trim().is_empty())
    }
    fn plain(&self) -> Option<&str> {
        self.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty())
    }
}

#[derive(Default)]
pub struct Query {
    pub title: String,
    /// The main artist; the rest are in `guests`.
    pub artist: String,
    pub guests: Vec<String>,
    pub album: String,
    pub duration: f64,
    /// A title from Spotify: version qualifiers follow rules there ("Title - Live", "Title - Remastered
    /// 2011"), so lyrics of another version are visible even without checking against YouTube Music – such
    /// lyrics are rejected.
    pub spotify: bool,
}

impl Query {
    /// The title without notes that do not change the recording.
    fn plain_title(&self) -> String {
        let title = clean_title(&self.title);
        if self.spotify { spotify_title(&title, &self.guests) } else { title }
    }

    fn same_version(&self, record: &Record) -> bool {
        !self.spotify || record.track_name.is_empty() || title_versions(&self.title) == title_versions(&record.track_name)
    }
}

/// "Title - Remastered 2011", "Title - From "Film"", "Title (with Guest)" → "Title". A concert, remix or
/// acoustic version stays: it is another recording.
fn spotify_title(title: &str, guests: &[String]) -> String {
    let mut out = title;
    while let Some((head, tail)) = out.rsplit_once(" - ") {
        if head.trim().is_empty() || !neutral_aside(tail) {
            break;
        }
        out = head.trim_end();
    }
    if let Some((head, tail)) = out.split_once(" (with ") {
        if let Some((names, rest)) = tail.split_once(')') {
            let names = names.to_lowercase();
            if guests.iter().any(|guest| names.contains(&guest.to_lowercase())) {
                return format!("{head}{rest}").trim().to_string();
            }
        }
    }
    out.to_string()
}

pub fn base_url() -> String {
    std::env::var("NOTA_LRCLIB").unwrap_or_else(|_| "https://lrclib.net".to_string())
}

/// In a debug build scenarios replace BetterLyrics too.
fn better_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_BETTER") {
        return fake;
    }
    "https://lyrics-api.boidu.dev".into()
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Nota/", env!("CARGO_PKG_VERSION"), " (desktop player)"))
        .timeout(Duration::from_secs(12))
        .build()
        .unwrap_or_default()
}

pub fn parse_lrc(raw: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for row in raw.lines() {
        let mut rest = row.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            match parse_stamp(&stripped[..end]) {
                Some(t) => stamps.push(t),
                None => {
                    stamps.clear();
                    rest = "";
                    break;
                }
            }
            rest = stripped[end + 1..].trim_start();
        }
        let text = rest.trim();
        for t in stamps {
            out.push(Line {
                t,
                text: text.to_string(),
                ..Default::default()
            });
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

fn parse_stamp(s: &str) -> Option<f64> {
    let (min, sec) = s.split_once(':')?;
    let min: f64 = min.trim().parse().ok()?;
    let sec: f64 = sec.trim().replace(',', ".").parse().ok()?;
    if min < 0.0 || !(0.0..60.0).contains(&sec) {
        return None;
    }
    Some(min * 60.0 + sec)
}

const BETTER: &str = "BetterLyrics";

fn ttml_time(s: &str) -> Option<f64> {
    s.split(':').try_fold(0.0, |acc, part| part.trim().parse::<f64>().ok().map(|v| acc * 60.0 + v))
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

pub fn parse_ttml(ttml: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = ttml;
    while let Some(open) = rest.find("<p ") {
        let Some(close) = rest[open..].find("</p>") else { break };
        let block = &rest[open..open + close];
        rest = &rest[open + close + 4..];
        let Some(head_end) = block.find('>') else { continue };
        let Some(t) = attr(&block[..head_end], "begin").and_then(ttml_time) else { continue };
        let mut words: Vec<Word> = Vec::new();
        let mut body = &block[head_end + 1..];
        while let Some(s) = body.find("<span") {
            if body[..s].chars().any(char::is_whitespace) {
                if let Some(last) = words.last_mut() {
                    last.space = true;
                }
            }
            let tag_end = match body[s..].find('>') {
                Some(e) => s + e,
                None => break,
            };
            let tag = &body[s..tag_end];
            let inner = &body[tag_end + 1..];
            body = inner;
            if inner.starts_with("<span") {
                continue;
            }
            let Some(text_end) = inner.find('<') else { break };
            let text = unescape(inner[..text_end].trim());
            let (Some(b), Some(e)) = (attr(tag, "begin").and_then(ttml_time), attr(tag, "end").and_then(ttml_time)) else {
                continue;
            };
            if !text.is_empty() {
                words.push(Word { t: b, d: (e - b).max(0.05), text, space: false });
            }
            body = &inner[text_end..];
            if let Some(after) = body.strip_prefix("</span>") {
                body = after;
            }
        }
        let text: String = words.iter().map(|w| if w.space { format!("{} ", w.text) } else { w.text.clone() }).collect();
        lines.push(Line { t, text: text.trim().to_string(), words });
    }
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    lines
}

pub async fn better(http: &reqwest::Client, key: &str, q: &Query) -> Option<Lyrics> {
    // BetterLyrics does not say which version it found: for a concert or remix from Spotify it could be the
    // studio lyrics.
    if q.spotify && !title_versions(&q.title).is_empty() {
        return None;
    }
    let mut params = vec![("s", q.plain_title()), ("a", q.artist.clone())];
    if q.duration > 0.0 {
        params.push(("d", format!("{}", q.duration.round() as i64)));
    }
    let res = http.get(format!("{}/getLyrics", better_url())).query(&params).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: serde_json::Value = res.json().await.ok()?;
    let lines = parse_ttml(body.get("ttml")?.as_str()?);
    let found = lines.iter().any(|l| !l.words.is_empty()).then(|| Lyrics {
        key: key.to_string(),
        status: "synced".into(),
        lines,
        plain: String::new(),
        source: BETTER.into(),
    })?;
    // Spotify has no line-synced lyrics from YouTube Music that `prefer` would favour.
    (!q.spotify || fits(&found, q.duration)).then_some(found)
}

pub async fn translate(http: &reqwest::Client, lines: &[String]) -> Result<serde_json::Value, String> {
    let target = crate::i18n::current();
    match translate_by_line(http, lines, target).await {
        Ok(found) => Ok(found),
        Err(_) => translate_joined(http, lines, target).await,
    }
}

async fn translate_by_line(http: &reqwest::Client, lines: &[String], target: &str) -> Result<serde_json::Value, String> {
    let filled: Vec<(usize, &str)> = lines.iter().enumerate().filter(|(_, l)| !l.trim().is_empty()).map(|(i, l)| (i, l.as_str())).collect();
    let mut out = vec![String::new(); lines.len()];
    let mut langs: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for chunk in filled.chunks(60) {
        let mut query = vec![("client", "dict-chrome-ex"), ("sl", "auto"), ("tl", target)];
        query.extend(chunk.iter().map(|(_, l)| ("q", *l)));
        let res = http
            .get("https://clients5.google.com/translate_a/t")
            .query(&query)
            .send()
            .await
            .map_err(|_| tr("Немає зв'язку з перекладачем").to_string())?;
        if !res.status().is_success() {
            return Err(trf("Перекладач відповів {status}", &[("status", &res.status())]));
        }
        let body: serde_json::Value = res.json().await.map_err(|_| tr("Перекладач відповів незрозуміло").to_string())?;
        let rows: Vec<serde_json::Value> = if body[0].is_string() { vec![body.clone()] } else { body.as_array().cloned().unwrap_or_default() };
        for (row, (index, _)) in rows.iter().zip(chunk) {
            out[*index] = row[0].as_str().unwrap_or_default().trim().to_string();
            if let Some(lang) = row[1].as_str() {
                *langs.entry(lang.to_string()).or_default() += 1;
            }
        }
    }
    let lang = langs.into_iter().max_by_key(|(_, n)| *n).map(|(l, _)| l).unwrap_or_default();
    Ok(serde_json::json!({ "lang": lang, "same": same_lang(&lang, target), "lines": out }))
}

async fn translate_joined(http: &reqwest::Client, lines: &[String], target: &str) -> Result<serde_json::Value, String> {
    let mut chunks: Vec<Vec<&str>> = vec![Vec::new()];
    let mut size = 0;
    for line in lines {
        if size + line.len() > 4500 && !chunks.last().unwrap().is_empty() {
            chunks.push(Vec::new());
            size = 0;
        }
        size += line.len() + 1;
        chunks.last_mut().unwrap().push(line.as_str());
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut lang = String::new();
    for chunk in chunks {
        let body: serde_json::Value = http
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[("client", "gtx"), ("sl", "auto"), ("tl", target), ("dt", "t")])
            .form(&[("q", chunk.join("\n"))])
            .send()
            .await
            .map_err(|_| tr("Немає зв'язку з перекладачем").to_string())?
            .json()
            .await
            .map_err(|_| tr("Перекладач відповів незрозуміло").to_string())?;
        let text: String = body[0].as_array().into_iter().flatten().filter_map(|seg| seg[0].as_str()).collect();
        if lang.is_empty() {
            lang = body[2].as_str().unwrap_or_default().to_string();
        }
        let mut parts: Vec<String> = text.split('\n').map(|s| s.trim().to_string()).collect();
        parts.resize(chunk.len(), String::new());
        out.extend(parts);
    }
    Ok(serde_json::json!({ "lang": lang, "same": same_lang(&lang, target), "lines": out }))
}

fn same_lang(detected: &str, target: &str) -> bool {
    detected.split(['-', '_']).next() == Some(target)
}

pub fn clean_title(title: &str) -> String {
    const NOISE: [&str; 12] = [
        "official", "video", "audio", "lyric", "remaster", "visualizer", "live", "hd", "4k",
        "explicit", "feat", "ft.",
    ];
    let mut out = String::new();
    let mut depth = 0usize;
    let mut chunk = String::new();
    for ch in title.chars() {
        match ch {
            '(' | '[' => {
                if depth == 0 {
                    chunk.clear();
                }
                depth += 1;
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let lower = chunk.to_lowercase();
                    if !NOISE.iter().any(|n| lower.contains(n)) {
                        out.push('(');
                        out.push_str(&chunk);
                        out.push(')');
                    }
                }
            }
            _ if depth > 0 => chunk.push(ch),
            _ => out.push(ch),
        }
    }
    let lower = out.to_lowercase();
    for marker in [" feat. ", " feat ", " ft. "] {
        if let Some(pos) = lower.find(marker) {
            if out.is_char_boundary(pos) {
                out.truncate(pos);
                break;
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn first_artist(artist: &str) -> String {
    let head = artist.split(" • ").next().unwrap_or(artist);
    let head = head.split([',', '&']).next().unwrap_or(head);
    head.trim().to_string()
}

const LRCLIB: &str = "LRCLIB";

fn from_record(key: &str, rec: &Record) -> Option<Lyrics> {
    if let Some(synced) = rec.synced() {
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return Some(Lyrics {
                key: key.to_string(),
                status: "synced".into(),
                lines,
                plain: rec.plain().unwrap_or_default().to_string(),
                source: LRCLIB.into(),
            });
        }
    }
    if let Some(plain) = rec.plain() {
        return Some(Lyrics {
            key: key.to_string(),
            status: "plain".into(),
            lines: Vec::new(),
            plain: plain.to_string(),
            source: LRCLIB.into(),
        });
    }
    if rec.instrumental {
        return Some(Lyrics {
            source: LRCLIB.into(),
            ..Lyrics::with_status(key, "instrumental")
        });
    }
    None
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ytm {
    synced: Vec<YtmLine>,
    plain: String,
    source: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct YtmLine {
    start: f64,
    text: String,
}

impl Ytm {
    fn label(&self) -> String {
        match self.source.trim() {
            "" => "YouTube Music".into(),
            provider => format!("YouTube Music · {provider}"),
        }
    }

    fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = self
            .synced
            .iter()
            .filter(|row| row.start.is_finite() && row.start >= 0.0)
            .map(|row| {
                let text = row.text.trim();
                let notes = text.chars().all(|c| c == '♪' || c.is_whitespace());
                Line {
                    t: row.start,
                    text: if notes { String::new() } else { text.to_string() },
                    ..Default::default()
                }
            })
            .collect();
        lines.sort_by(|a, b| a.t.total_cmp(&b.t));
        lines
    }

    pub fn synced(&self, key: &str) -> Option<Lyrics> {
        let lines = self.lines();
        lines.iter().any(|l| !l.text.is_empty()).then(|| Lyrics {
            key: key.to_string(),
            status: "synced".into(),
            lines,
            plain: self.plain.trim().to_string(),
            source: self.label(),
        })
    }

    fn plain(&self, key: &str) -> Option<Lyrics> {
        let plain = self.plain.trim();
        (!plain.is_empty()).then(|| Lyrics {
            key: key.to_string(),
            status: "plain".into(),
            lines: Vec::new(),
            plain: plain.to_string(),
            source: self.label(),
        })
    }
}

pub fn parse_ytm(value: serde_json::Value) -> Option<Ytm> {
    serde_json::from_value::<Option<Ytm>>(value).ok().flatten()
}

pub fn combine(key: &str, ytm: Option<&Ytm>, lrclib: Lyrics) -> Lyrics {
    if let Some(found) = ytm.and_then(|y| y.synced(key)) {
        return found;
    }
    if lrclib.status == "synced" {
        return lrclib;
    }
    ytm.and_then(|y| y.plain(key)).unwrap_or(lrclib)
}

/// Whether these are synced lyrics from YouTube Music (the "YouTube Music…" label is set by
/// `Ytm::label`).
fn is_ytm_synced(l: &Lyrics) -> bool {
    l.status == "synced" && l.source.starts_with("YouTube Music")
}

/// Tolerance for checking that word-by-word lyrics match the track.
const FITS_GRACE: f64 = 5.0;

/// Whether the word-by-word BetterLyrics text matches the track: the last line does not run past
/// the duration by more than `FITS_GRACE`, and the first one starts within the track. A different
/// mastering gives a constant shift, and such lyrics had better give way to the YTM-synced ones.
/// With an unknown duration we do not judge.
pub fn fits(words: &Lyrics, duration: f64) -> bool {
    if duration <= 0.0 {
        return true;
    }
    let mut last = 0.0_f64;
    let mut first = f64::MAX;
    for line in words.lines.iter().filter(|l| !l.text.is_empty()) {
        let end = line.words.last().map(|w| w.t + w.d).unwrap_or(line.t);
        last = last.max(end);
        first = first.min(line.t);
    }
    last <= duration + FITS_GRACE && first <= duration
}

/// If there are YTM synced lyrics and the word-by-word BetterLyrics text does not match the track
/// (another release, a constant shift), prefer the YTM-synced ones; otherwise show the word-by-word
/// text. No word-by-word text – take `lines`.
pub fn prefer(words: Option<Lyrics>, lines: Lyrics, duration: f64) -> Lyrics {
    match words {
        Some(w) if !is_ytm_synced(&lines) || fits(&w, duration) => w,
        _ => lines,
    }
}

fn pick<'a>(records: &'a [Record], q: &Query) -> Option<&'a Record> {
    let duration = q.duration;
    // Duration tolerance ±2 s: a wider one (±6 before) easily let in a different mastering and
    // caused a shift.
    let close = |r: &&Record| duration <= 0.0 || (r.duration - duration).abs() <= 2.0;
    let by_diff = |a: &&Record, b: &&Record| {
        (a.duration - duration)
            .abs()
            .total_cmp(&(b.duration - duration).abs())
    };
    records
        .iter()
        .filter(|r| r.synced().is_some() && q.same_version(r))
        .filter(close)
        .min_by(by_diff)
        .or_else(|| {
            records
                .iter()
                .filter(|r| (r.plain().is_some() || r.instrumental) && q.same_version(r))
                .filter(close)
                .min_by(by_diff)
        })
}

async fn get_exact(http: &reqwest::Client, q: &Query, title: &str, artist: &str) -> Option<Record> {
    let mut params = vec![
        ("track_name", title.to_string()),
        ("artist_name", artist.to_string()),
        ("duration", format!("{}", q.duration.round() as i64)),
    ];
    if !q.album.is_empty() {
        params.push(("album_name", q.album.clone()));
    }
    let res = http
        .get(format!("{}/api/get", base_url()))
        .query(&params)
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.json::<Record>().await.ok()
}

async fn search(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
) -> Result<Vec<Record>, reqwest::Error> {
    http.get(format!("{}/api/search", base_url()))
        .query(&[("track_name", title), ("artist_name", artist)])
        .send()
        .await?
        .error_for_status()?
        .json::<Vec<Record>>()
        .await
}

pub async fn fetch(http: &reqwest::Client, key: &str, q: &Query) -> Lyrics {
    let artist = q.artist.as_str();
    let cleaned = q.plain_title();
    let mut titles = vec![q.title.trim().to_string()];
    if !cleaned.is_empty() && cleaned != titles[0] {
        titles.push(cleaned);
    }

    let mut fallback = None;
    if q.duration > 0.0 {
        for title in &titles {
            if let Some(found) = get_exact(http, q, title, artist).await.filter(|rec| q.same_version(rec)).and_then(|rec| from_record(key, &rec)) {
                if found.status == "synced" {
                    return found;
                }
                fallback.get_or_insert(found);
            }
        }
    }

    let mut failed = false;
    for title in &titles {
        match search(http, title, artist).await {
            Ok(records) => {
                if let Some(found) = pick(&records, q).and_then(|r| from_record(key, r)) {
                    return found;
                }
            }
            Err(_) => failed = true,
        }
    }

    fallback.unwrap_or_else(|| Lyrics::with_status(key, if failed { "error" } else { "none" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_lrc() {
        let lines = parse_lrc("[ar:Хтось]\n[00:12.50] Перший рядок\n[01:02.00]Другий\n\n[00:05]Нульовий");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], Line { t: 5.0, text: "Нульовий".into(), ..Default::default() });
        assert_eq!(lines[1].t, 12.5);
        assert_eq!(lines[2], Line { t: 62.0, text: "Другий".into(), ..Default::default() });
    }

    #[test]
    fn parses_repeated_stamps_and_empty_lines() {
        let lines = parse_lrc("[00:10.00][00:30.00] Приспів\n[00:20.00]");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Приспів");
        assert_eq!(lines[1], Line { t: 20.0, text: String::new(), ..Default::default() });
        assert_eq!(lines[2], Line { t: 30.0, text: "Приспів".into(), ..Default::default() });
    }

    #[test]
    fn ignores_garbage() {
        assert!(parse_lrc("просто текст\n[offset:+100]\n[xx:yy] ні").is_empty());
    }

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title("Song Name (Official Video)"), "Song Name");
        assert_eq!(clean_title("Song [Remastered 2011] (Acoustic)"), "Song (Acoustic)");
        assert_eq!(clean_title("Song feat. Somebody"), "Song");
        assert_eq!(clean_title("Пісня (Official Audio)"), "Пісня");
    }

    fn spotify(title: &str, guests: &[&str]) -> Query {
        Query { title: title.into(), guests: guests.iter().map(|g| g.to_string()).collect(), duration: 200.0, spotify: true, ..Default::default() }
    }

    #[test]
    fn spotify_titles_lose_only_what_keeps_the_recording() {
        for (title, plain) in [
            ("Come Together - Remastered 2009", "Come Together"),
            ("Heroes - 2017 Remaster", "Heroes"),
            ("Bad Guy (feat. Justin Bieber) - Radio Edit", "Bad Guy"),
            ("City of Stars - From \"La La Land\" Soundtrack", "City of Stars"),
            ("Eastside (with Halsey & Khalid)", "Eastside"),
            ("Stay (With Me)", "Stay (With Me)"),
            ("Live Forever - Remastered", "Live Forever"),
            ("Hurt - Live at Wembley", "Hurt - Live at Wembley"),
            ("Blinding Lights - Major Lazer Remix", "Blinding Lights - Major Lazer Remix"),
            ("Обійми - Акустика", "Обійми - Акустика"),
            ("Ob-La-Di, Ob-La-Da - Remastered 2009", "Ob-La-Di, Ob-La-Da"),
        ] {
            assert_eq!(spotify(title, &["Halsey", "Khalid"]).plain_title(), plain, "{title}");
        }
        // In YouTube Music the title itself goes after the dash.
        assert_eq!(Query { title: "Rammstein - Radio".into(), ..Default::default() }.plain_title(), "Rammstein - Radio");
    }

    #[test]
    fn spotify_rejects_lyrics_of_another_version() {
        let rec = |name: &str| Record { track_name: name.into(), duration: 200.0, synced_lyrics: Some("[00:01.00] a".into()), ..Default::default() };
        let records = [rec("Hurt (Live)"), rec("Hurt")];
        let picked = |title: &str| pick(&records, &spotify(title, &[])).map(|r| r.track_name.as_str());
        assert_eq!(picked("Hurt"), Some("Hurt"));
        assert_eq!(picked("Hurt - 2011 Remaster"), Some("Hurt"));
        assert_eq!(picked("Hurt - Live at Wembley"), Some("Hurt (Live)"));
        assert_eq!(picked("Hurt - Acoustic"), None);
        // Outside Spotify everything is as before: the duration decides.
        assert!(pick(&records, &Query { title: "Hurt - Acoustic".into(), duration: 200.0, ..Default::default() }).is_some());
    }

    #[test]
    fn takes_first_artist() {
        assert_eq!(first_artist("A, B & C"), "A");
        assert_eq!(first_artist("Океан Ельзи • Земля"), "Океан Ельзи");
    }

    #[test]
    fn picks_closest_synced() {
        let query = |duration: f64| Query { duration, ..Default::default() };
        let rec = |d: f64, synced: bool| Record {
            track_name: String::new(),
            duration: d,
            instrumental: false,
            plain_lyrics: Some("text".into()),
            synced_lyrics: synced.then(|| "[00:01.00] a".to_string()),
        };
        let records = vec![rec(200.0, false), rec(203.0, true), rec(250.0, true)];
        assert_eq!(pick(&records, &query(201.0)).unwrap().duration, 203.0);
        assert!(pick(&records, &query(100.0)).is_none());
        let records = vec![rec(200.0, false), rec(250.0, true)];
        assert_eq!(pick(&records, &query(201.0)).unwrap().duration, 200.0);
    }

    #[test]
    fn parses_ytm_synced() {
        let ytm = parse_ytm(serde_json::json!({
            "synced": [
                { "start": 14.021, "end": 16.741, "text": "Yeah" },
                { "start": 0, "end": 14.021, "text": "♪" },
                { "start": 27.831, "end": 30.681, "text": "I've been tryna call" }
            ],
            "plain": "Yeah\nI've been tryna call",
            "source": "Musixmatch"
        }))
        .unwrap();
        let found = ytm.synced("id").unwrap();
        assert_eq!(found.status, "synced");
        assert_eq!(found.source, "YouTube Music · Musixmatch");
        assert_eq!(found.lines[0], Line { t: 0.0, text: String::new(), ..Default::default() });
        assert_eq!(found.lines[1], Line { t: 14.021, text: "Yeah".into(), ..Default::default() });
        assert_eq!(found.lines.len(), 3);
    }

    #[test]
    fn parses_ttml_words_and_syllables() {
        let ttml = r#"<tt><body><div><p begin="1:02.5" end="1:05"><span begin="62.5" end="63">Some</span><span begin="63" end="63.4">one</span> <span begin="63.4" end="64">&amp; me</span></p></div></body></tt>"#;
        let lines = parse_ttml(ttml);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].t, 62.5);
        assert_eq!(lines[0].text, "Someone & me");
        let words: Vec<_> = lines[0].words.iter().map(|w| (w.text.as_str(), w.space)).collect();
        assert_eq!(words, [("Some", false), ("one", true), ("& me", false)]);
    }

    #[test]
    fn parses_ytm_empty() {
        assert!(parse_ytm(serde_json::Value::Null).is_none());
        let plain = parse_ytm(serde_json::json!({ "synced": [], "plain": " текст ", "source": "" })).unwrap();
        assert!(plain.synced("id").is_none());
        let found = combine("id", Some(&plain), Lyrics::with_status("id", "none"));
        assert_eq!((found.status.as_str(), found.plain.as_str()), ("plain", "текст"));
        assert_eq!(found.source, "YouTube Music");
    }

    #[test]
    fn combines_in_order() {
        let ytm_synced = parse_ytm(serde_json::json!({
            "synced": [{ "start": 1.0, "text": "a" }], "plain": "a", "source": "LyricFind"
        }));
        let ytm_plain = parse_ytm(serde_json::json!({ "synced": [], "plain": "a", "source": "LyricFind" }));
        let lrc = |status: &str| Lyrics {
            source: LRCLIB.into(),
            ..Lyrics::with_status("id", status)
        };
        assert_eq!(combine("id", ytm_synced.as_ref(), lrc("synced")).source, "YouTube Music · LyricFind");
        assert_eq!(combine("id", ytm_plain.as_ref(), lrc("synced")).source, "LRCLIB");
        assert_eq!(combine("id", ytm_plain.as_ref(), lrc("plain")).status, "plain");
        assert_eq!(combine("id", ytm_plain.as_ref(), lrc("plain")).source, "YouTube Music · LyricFind");
        assert_eq!(combine("id", None, lrc("instrumental")).status, "instrumental");
        assert_eq!(combine("id", ytm_plain.as_ref(), lrc("error")).status, "plain");
    }

    fn better_lyrics(first: f64, last_end: f64) -> Lyrics {
        let word = |t: f64, text: &str| Word { t, d: 1.0, text: text.into(), space: false };
        Lyrics {
            key: "id".into(),
            status: "synced".into(),
            plain: String::new(),
            source: BETTER.into(),
            lines: vec![
                Line { t: first, text: "a".into(), words: vec![word(first, "a")] },
                Line { t: last_end - 1.0, text: "b".into(), words: vec![word(last_end - 1.0, "b")] },
            ],
        }
    }

    #[test]
    fn fits_flags_lyrics_beyond_duration() {
        assert!(fits(&better_lyrics(2.0, 100.0), 200.0));
        assert!(fits(&better_lyrics(2.0, 203.0), 200.0)); // +3 ≤ tolerance 5
        assert!(!fits(&better_lyrics(2.0, 210.0), 200.0)); // last line at +10
        assert!(!fits(&better_lyrics(250.0, 260.0), 200.0)); // first line outside the track
        assert!(fits(&better_lyrics(2.0, 999.0), 0.0)); // duration unknown – do not judge
    }

    #[test]
    fn prefer_keeps_words_unless_ytm_synced_and_mismatched() {
        let ytm = || Lyrics { source: "YouTube Music · X".into(), ..Lyrics::with_status("id", "synced") };
        let lrclib = || Lyrics { source: LRCLIB.into(), ..Lyrics::with_status("id", "synced") };
        assert_eq!(prefer(Some(better_lyrics(2.0, 100.0)), ytm(), 200.0).source, BETTER);
        assert_eq!(prefer(Some(better_lyrics(2.0, 300.0)), ytm(), 200.0).source, "YouTube Music · X");
        assert_eq!(prefer(Some(better_lyrics(2.0, 300.0)), lrclib(), 200.0).source, BETTER);
        assert_eq!(prefer(None, ytm(), 200.0).source, "YouTube Music · X");
    }
}
