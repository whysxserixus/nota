use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const KEY: &str = "f14c1ef64f998be138fb63b6d48b7cb2";
const SECRET: &str = "d4074e46e7382c3b26f38773ac31edc0";
/// Last.fm приймає до 50 скроблів за запит і не старші 14 днів.
const BATCH: usize = 50;
const MAX_AGE: i64 = 14 * 86_400;
const MAX_PENDING: usize = 5000;
const INVALID_SESSION: i64 = 9;

pub struct Error {
    code: i64,
    pub message: String,
}

impl Error {
    pub fn invalid_session(&self) -> bool {
        self.code == INVALID_SESSION
    }
}

impl From<Error> for String {
    fn from(error: Error) -> String {
        error.message
    }
}

fn signature(params: &[(String, String)]) -> String {
    let mut sorted: Vec<&(String, String)> = params.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut text = String::new();
    for (name, value) in sorted {
        text.push_str(name);
        text.push_str(value);
    }
    text.push_str(SECRET);
    md5_hex(text.as_bytes())
}

async fn call(http: &reqwest::Client, method: &str, mut params: Vec<(String, String)>, post: bool) -> Result<Value, Error> {
    let fail = |code: i64, message: String| Error { code, message };
    params.push(("method".into(), method.to_string()));
    params.push(("api_key".into(), KEY.to_string()));
    let sig = signature(&params);
    params.push(("api_sig".into(), sig));
    params.push(("format".into(), "json".to_string()));
    let request = if post { http.post(api()).form(&params) } else { http.get(api()).query(&params) };
    let response = request.send().await.map_err(|_| fail(0, tr("Немає зв'язку з Last.fm").into()))?;
    let body: Value = response.json().await.map_err(|_| fail(0, tr("Last.fm відповів незрозуміло").into()))?;
    if let Some(error) = body.get("error") {
        let message = format!("Last.fm: {} ({error})", body["message"].as_str().unwrap_or(tr("помилка")));
        return Err(fail(error.as_i64().unwrap_or(-1), message));
    }
    Ok(body)
}

/// У debug-збірці сценарії підміняють Last.fm.
fn api() -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_LASTFM") {
        return fake;
    }
    API.into()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Схожі треки (виконавець, назва) від найближчого. Акаунт не потрібен; невідомий трек чи збій – порожньо.
pub async fn similar_tracks(http: &reqwest::Client, artist: &str, title: &str) -> Vec<(String, String)> {
    let params = [("artist", artist), ("track", title), ("autocorrect", "1"), ("limit", "50")].map(|(k, v)| (k.to_string(), v.to_string()));
    let body = call(http, "track.getSimilar", params.into(), false).await.unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    list(&body["similartracks"]["track"]).iter().map(|t| (text(&t["artist"]["name"]), text(&t["name"]))).filter(|(artist, title)| !artist.is_empty() && !title.is_empty()).collect()
}

pub async fn similar_artists(http: &reqwest::Client, artist: &str) -> Vec<String> {
    let params = [("artist", artist), ("autocorrect", "1"), ("limit", "20")].map(|(k, v)| (k.to_string(), v.to_string()));
    let body = call(http, "artist.getSimilar", params.into(), false).await.unwrap_or_default();
    list(&body["similarartists"]["artist"]).iter().filter_map(|a| a["name"].as_str()).map(str::to_string).collect()
}

pub async fn token(http: &reqwest::Client) -> Result<String, String> {
    let body = call(http, "auth.getToken", Vec::new(), false).await?;
    body["token"].as_str().map(str::to_string).ok_or_else(|| tr("Last.fm не дав токен").into())
}

pub fn auth_url(token: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={KEY}&token={token}")
}

pub async fn session(http: &reqwest::Client, token: &str) -> Result<(String, String), String> {
    let body = call(http, "auth.getSession", vec![("token".into(), token.to_string())], false).await?;
    let name = body["session"]["name"].as_str().unwrap_or_default().to_string();
    let key = body["session"]["key"].as_str().unwrap_or_default().to_string();
    if key.is_empty() {
        return Err(tr("Last.fm не дав ключ сесії").into());
    }
    Ok((name, key))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration: u32,
}

fn song_params(params: &mut Vec<(String, String)>, song: &Song, suffix: &str) {
    params.push((format!("artist{suffix}"), song.artist.clone()));
    params.push((format!("track{suffix}"), song.title.clone()));
    if !song.album.is_empty() {
        params.push((format!("album{suffix}"), song.album.clone()));
    }
    if song.duration > 0 {
        params.push((format!("duration{suffix}"), song.duration.to_string()));
    }
}

pub async fn now_playing(http: &reqwest::Client, session: &str, song: &Song) -> Result<(), Error> {
    let mut params = vec![("sk".to_string(), session.to_string())];
    song_params(&mut params, song, "");
    call(http, "track.updateNowPlaying", params, true).await.map(|_| ())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scrobble {
    pub song: Song,
    pub at: i64,
}

async fn scrobble(http: &reqwest::Client, session: &str, batch: &[Scrobble]) -> Result<(), Error> {
    let mut params = vec![("sk".to_string(), session.to_string())];
    for (i, item) in batch.iter().enumerate() {
        let suffix = format!("[{i}]");
        song_params(&mut params, &item.song, &suffix);
        params.push((format!("timestamp{suffix}"), item.at.to_string()));
    }
    call(http, "track.scrobble", params, true).await.map(|_| ())
}

/// Невідправлені скробли (`scrobbles.json`): переживають обрив мережі й перезапуск.
pub struct Pending {
    path: Option<PathBuf>,
    items: Mutex<Vec<Scrobble>>,
    sending: tokio::sync::Mutex<()>,
}

impl Pending {
    pub fn load(path: Option<PathBuf>) -> Self {
        let items = path
            .as_deref()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self { path, items: Mutex::new(items), sending: tokio::sync::Mutex::new(()) }
    }

    fn locked(&self) -> MutexGuard<'_, Vec<Scrobble>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn persist(&self, items: &[Scrobble]) {
        let Some(path) = &self.path else { return };
        let result = if items.is_empty() {
            fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            serde_json::to_string(items).map_err(std::io::Error::other).and_then(|raw| crate::files::write_atomic(path, raw))
        };
        if let Err(err) = result {
            log::error!("не вдалося зберегти чергу скроблів: {err}");
        }
    }

    pub fn push(&self, item: Scrobble) {
        let mut items = self.locked();
        items.push(item);
        if items.len() > MAX_PENDING {
            let extra = items.len() - MAX_PENDING;
            items.drain(..extra);
        }
        self.persist(&items);
    }

    pub fn is_empty(&self) -> bool {
        self.locked().is_empty()
    }

    /// Шле чергу пачками від найстаріших. Помилка зупиняє відправку, решта чекає наступної спроби.
    pub async fn flush(&self, http: &reqwest::Client, session: &str) -> Result<(), Error> {
        let Ok(_sending) = self.sending.try_lock() else { return Ok(()) };
        loop {
            let batch: Vec<Scrobble> = {
                let mut items = self.locked();
                let oldest = crate::stats::now_unix() - MAX_AGE;
                let before = items.len();
                items.retain(|s| s.at > oldest);
                if items.len() != before {
                    self.persist(&items);
                }
                items.iter().take(BATCH).cloned().collect()
            };
            if batch.is_empty() {
                return Ok(());
            }
            scrobble(http, session, &batch).await?;
            let mut items = self.locked();
            items.retain(|s| !batch.contains(s));
            self.persist(&items);
            drop(items);
        }
    }
}

pub fn counts(listened: u32, duration: f64) -> bool {
    duration > 30.0 && (listened as f64 >= duration / 2.0 || listened >= 240)
}

fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11,
        16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let mut message = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_le_bytes());
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in message.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]).rotate_left(S[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    [a0, b0, c0, d0].iter().flat_map(|v| v.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_rfc_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(md5_hex("ґуґл – тест".repeat(20).as_bytes()).len(), 32);
    }

    #[test]
    fn scrobble_rule() {
        assert!(!counts(20, 25.0));
        assert!(counts(100, 180.0));
        assert!(!counts(80, 180.0));
        assert!(counts(240, 900.0));
    }
}
