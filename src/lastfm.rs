use crate::i18n::tr;
use serde_json::Value;

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const KEY: &str = "f14c1ef64f998be138fb63b6d48b7cb2";
const SECRET: &str = "d4074e46e7382c3b26f38773ac31edc0";

fn signature(params: &[(&str, String)]) -> String {
    let mut sorted: Vec<&(&str, String)> = params.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut text = String::new();
    for (name, value) in sorted {
        text.push_str(name);
        text.push_str(value);
    }
    text.push_str(SECRET);
    md5_hex(text.as_bytes())
}

async fn call(http: &reqwest::Client, method: &str, mut params: Vec<(&str, String)>, post: bool) -> Result<Value, String> {
    params.push(("method", method.to_string()));
    params.push(("api_key", KEY.to_string()));
    let sig = signature(&params);
    params.push(("api_sig", sig));
    params.push(("format", "json".to_string()));
    let request = if post { http.post(API).form(&params) } else { http.get(API).query(&params) };
    let response = request.send().await.map_err(|_| tr("Немає зв'язку з Last.fm").to_string())?;
    let body: Value = response.json().await.map_err(|_| tr("Last.fm відповів незрозуміло").to_string())?;
    if let Some(error) = body.get("error") {
        return Err(format!("Last.fm: {} ({error})", body["message"].as_str().unwrap_or(tr("помилка"))));
    }
    Ok(body)
}

pub async fn token(http: &reqwest::Client) -> Result<String, String> {
    let body = call(http, "auth.getToken", Vec::new(), false).await?;
    body["token"].as_str().map(str::to_string).ok_or_else(|| tr("Last.fm не дав токен").into())
}

pub fn auth_url(token: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={KEY}&token={token}")
}

pub async fn session(http: &reqwest::Client, token: &str) -> Result<(String, String), String> {
    let body = call(http, "auth.getSession", vec![("token", token.to_string())], false).await?;
    let name = body["session"]["name"].as_str().unwrap_or_default().to_string();
    let key = body["session"]["key"].as_str().unwrap_or_default().to_string();
    if key.is_empty() {
        return Err(tr("Last.fm не дав ключ сесії").into());
    }
    Ok((name, key))
}

pub struct Song {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration: u32,
}

fn song_params(song: &Song, session: &str) -> Vec<(&'static str, String)> {
    let mut params = vec![("artist", song.artist.clone()), ("track", song.title.clone()), ("sk", session.to_string())];
    if !song.album.is_empty() {
        params.push(("album", song.album.clone()));
    }
    if song.duration > 0 {
        params.push(("duration", song.duration.to_string()));
    }
    params
}

pub async fn now_playing(http: &reqwest::Client, session: &str, song: &Song) -> Result<(), String> {
    call(http, "track.updateNowPlaying", song_params(song, session), true).await.map(|_| ())
}

pub async fn scrobble(http: &reqwest::Client, session: &str, song: &Song, started: i64) -> Result<(), String> {
    let mut params = song_params(song, session);
    params.push(("timestamp", started.to_string()));
    call(http, "track.scrobble", params, true).await.map(|_| ())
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
