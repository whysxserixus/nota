//! Синхронізація «де зупинився» між пристроями через той самий relay, що й «Слухати разом».
//! Один стан на акаунт: останній трек + позиція. Увімкнено, коли задано `config.sync_key`.
//!
//! Контракт relay (`relay/src/index.js`, клас `Sync`):
//! - `PUT {relay}/sync`  із `Authorization: Bearer <sync_key>`, тіло
//!   `{videoId, title, artist, cover, positionMs, durationMs, paused, device}` → `{ok:true}`.
//! - `GET {relay}/sync`  із тим самим ключем → той самий стан плюс `updatedAt`, або `204`.
//!
//! ПК публікує стан при зміні треку чи паузи (терміново) і раз на 15 с (дрейф позиції) та на виході,
//! а на старті тягне стан: якщо його лишив ІНШИЙ пристрій і він свіжіший за локальну сесію —
//! підхоплює трек і позицію (за налаштуванням «Продовжувати з того ж місця»).

use crate::*;
use listen::{relay_url, valid_code};
use playback::Track;
use std::time::UNIX_EPOCH;

/// Як часто публікувати позицію (крім термінових PUT на зміну треку/паузи).
const PUSH_EVERY: Duration = Duration::from_secs(15);
/// GET на старті не повинен тримати запуск: короткий таймаут.
const PULL_TIMEOUT: Duration = Duration::from_secs(8);
/// Останній PUT на виході – ще коротший, бо далі застосунок закривається.
const FINAL_TIMEOUT: Duration = Duration::from_secs(3);

/// Остання опублікована «суть» стану – щоб терміново не слати те саме двічі.
#[derive(Clone, Default, PartialEq)]
struct Mark {
    video_id: String,
    cover: String,
    paused: bool,
    offset_ms: i64,
}

impl Mark {
    fn of(snap: &Snap) -> Self {
        Self { video_id: snap.video_id.clone(), cover: snap.cover.clone(), paused: snap.paused, offset_ms: snap.offset_ms }
    }
}

#[derive(Default)]
pub(crate) struct Sync {
    last: Mutex<Mark>,
}

/// Облік того, що треба опублікувати: порожній трек нічого не публікує.
struct Snap {
    video_id: String,
    title: String,
    artist: String,
    cover: String,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
    offset_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    video_id: &'a str,
    title: &'a str,
    artist: &'a str,
    cover: &'a str,
    position_ms: i64,
    duration_ms: i64,
    paused: bool,
    offset_ms: i64,
    device: &'a str,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Remote {
    video_id: String,
    title: String,
    artist: String,
    cover: String,
    position_ms: f64,
    duration_ms: f64,
    paused: bool,
    offset_ms: f64,
    device: String,
    updated_at: i64,
}

/// Ключ коректний для relay: base64url (сюди ж підходить hex із `random_token`), 22–64 символи.
pub(crate) fn valid_key(key: &str) -> bool {
    valid_code(key)
}

/// Ім'я цього пристрою у полі `device` (щоб на старті відрізнити власне відлуння від чужого стану).
fn device_name() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::env::var("USERNAME").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ПК".into());
    raw.chars().take(32).collect()
}

/// Ключ і relay, якщо синхронізацію ввімкнено.
fn creds(shared: &Shared) -> Option<(String, String)> {
    let cfg = shared.config.locked();
    (!cfg.sync_key.is_empty()).then(|| (slot(&cfg.sync_key, cfg.service), relay_url(&cfg.listen_relay)))
}

/// У relay на ключ припадає один стан, а в кожного сервісу він свій: Spotify має ключ, виведений з основного.
/// Телефон і старіші Nota про нього не знають, тож трек Spotify за трек YouTube не приймуть.
fn slot(key: &str, service: Source) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::Digest;
    if service == Source::Spotify { URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(format!("spotify:{key}"))) } else { key.to_string() }
}

/// Що стоїть у `videoId` стану Spotify: сам id – в адресі обкладинки, після `#`.
const SPOTIFY: &str = "spotify";

fn spotify_id(cover: &str) -> Option<(&str, &str)> {
    cover.rsplit_once('#').filter(|(_, id)| playback::valid_spotify_id(id))
}

/// Що публікувати з поточного стану; `None` – немає треку.
fn snap(np: &NowPlaying) -> Option<Snap> {
    let track = np.track.as_ref()?;
    if track.is_local() {
        return None;
    }
    let cover = if track.cover.starts_with("https://") { track.cover.as_str() } else { "" };
    // Relay не приймає id довших за 20 символів, тож трек Spotify (22) їде в адресі обкладинки. Його стан лежить
    // окремо (`slot`), і читає його лише Nota в режимі Spotify.
    let (video_id, cover) = if track.is_spotify() {
        (SPOTIFY.to_string(), format!("{}#{}", if cover.is_empty() { "https://open.spotify.com/" } else { cover }, track.video_id))
    } else {
        (track.video_id.clone(), cover.to_string())
    };
    let ms = |s: f64| if s.is_finite() && s > 0.0 { (s * 1000.0).round() as i64 } else { 0 };
    Some(Snap {
        video_id,
        title: track.title.clone(),
        artist: track.artist.clone(),
        cover,
        position_ms: ms(np.position),
        duration_ms: ms(if np.duration > 0.0 { np.duration } else { track.duration }),
        paused: np.paused,
        offset_ms: if np.offset.is_finite() { (np.offset * 1000.0).round() as i64 } else { 0 },
    })
}

async fn put(http: &reqwest::Client, relay: &str, key: &str, device: &str, snap: &Snap) {
    let body = Body {
        video_id: &snap.video_id,
        title: &snap.title,
        artist: &snap.artist,
        cover: &snap.cover,
        position_ms: snap.position_ms,
        duration_ms: snap.duration_ms,
        paused: snap.paused,
        offset_ms: snap.offset_ms,
        device,
    };
    let result = http
        .put(format!("{relay}/sync"))
        .bearer_auth(key)
        .timeout(PUSH_EVERY)
        .json(&body)
        .send()
        .await
        .and_then(|r| r.error_for_status());
    if let Err(err) = result {
        log::warn!("синхронізація: не вдалося опублікувати стан: {err}");
    }
}

/// Тикер публікації: раз на 15 с шле поточну позицію, поки щось грає й ключ заданий.
/// Запускається один раз на старті; вимкнена синхронізація просто пропускає такт.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(PUSH_EVERY).await;
            let shared = app.state::<Shared>();
            let Some((key, relay)) = creds(&shared) else { continue };
            let np = now_playing(&shared);
            let Some(state) = snap(&np) else { continue };
            let device = device_name();
            put(&shared.http, &relay, &key, &device, &state).await;
            *app.state::<Sync>().last.locked() = Mark::of(&state);
        }
    });
}

/// Кличеться з `emit_player` на кожну зміну: терміновий PUT лише коли інший трек або змінилась пауза,
/// решту (дрейф позиції) добирає тикер.
pub(crate) fn on_player(app: &AppHandle, np: &NowPlaying) {
    let shared = app.state::<Shared>();
    let Some((key, relay)) = creds(&shared) else { return };
    let Some(state) = snap(np) else { return };
    let mark = Mark::of(&state);
    let sync = app.state::<Sync>();
    {
        let mut last = sync.last.locked();
        if *last == mark {
            return;
        }
        *last = mark;
    }
    let http = shared.http.clone();
    let device = device_name();
    tauri::async_runtime::spawn(async move {
        put(&http, &relay, &key, &device, &state).await;
    });
}

/// Останній PUT перед виходом – блокуюче, з коротким таймаутом.
pub(crate) fn push_final(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some((key, relay)) = creds(&shared) else { return };
    let np = now_playing(&shared);
    let Some(state) = snap(&np) else { return };
    let http = shared.http.clone();
    let device = device_name();
    let body = Body {
        video_id: &state.video_id,
        title: &state.title,
        artist: &state.artist,
        cover: &state.cover,
        position_ms: state.position_ms,
        duration_ms: state.duration_ms,
        paused: state.paused,
        offset_ms: state.offset_ms,
        device: &device,
    };
    let result = tauri::async_runtime::block_on(async {
        http.put(format!("{relay}/sync")).bearer_auth(&key).timeout(FINAL_TIMEOUT).json(&body).send().await
    });
    if let Err(err) = result {
        log::warn!("синхронізація: фінальний стан не опубліковано: {err}");
    }
}

/// Час останньої локальної активності плеєра – за `position.json` свого сервісу (пишеться часто під час гри).
fn local_mtime_ms(session: &std::path::Path, service: Source) -> i64 {
    std::fs::metadata(session::spot_path(&session::path(session, service)))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// На старті: тягне стан. Якщо його лишив інший пристрій і він свіжіший за локальну сесію —
/// підхоплює трек і позицію (поки двигун ще не почав грати). Спавниться з `setup`.
pub(crate) fn pull(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shared = app.state::<Shared>();
        let (key, relay, resume_mode, session, service) = {
            let cfg = shared.config.locked();
            if cfg.sync_key.is_empty() || cfg.resume == "off" {
                return;
            }
            (slot(&cfg.sync_key, cfg.service), relay_url(&cfg.listen_relay), cfg.resume.clone(), shared.session.clone(), cfg.service)
        };
        let device = device_name();
        let local_ms = session.as_deref().map(|session| local_mtime_ms(session, service)).unwrap_or(0);
        let fetched = shared
            .http
            .get(format!("{relay}/sync"))
            .bearer_auth(&key)
            .timeout(PULL_TIMEOUT)
            .send()
            .await
            .and_then(|r| r.error_for_status());
        let response = match fetched {
            Ok(response) if response.status() == reqwest::StatusCode::NO_CONTENT => return,
            Ok(response) => response,
            Err(err) => {
                log::warn!("синхронізація: не вдалося прочитати стан: {err}");
                return;
            }
        };
        let Ok(mut remote) = response.json::<Remote>().await else { return };
        let spotify = service == Source::Spotify;
        if spotify {
            let Some((cover, id)) = spotify_id(&remote.cover).map(|(cover, id)| (cover.to_string(), id.to_string())) else { return };
            (remote.cover, remote.video_id) = (if cover == "https://open.spotify.com/" { String::new() } else { cover }, id);
        } else if !playback::valid_video_id(&remote.video_id) || remote.video_id.is_empty() {
            return;
        }
        // Власне відлуння або локально вже є свіжіше – нічого не підхоплюємо.
        if remote.device == device || remote.updated_at <= local_ms {
            return;
        }
        // Підхоплюємо й ручний зсув тексту для цього треку (той самий знак, що й усюди).
        if remote.offset_ms.is_finite() {
            offsets::set(&shared, &remote.video_id, remote.offset_ms / 1000.0);
        }
        let title = if remote.title.trim().is_empty() { remote.video_id.clone() } else { remote.title.clone() };
        let position = if remote.position_ms.is_finite() && remote.position_ms > 0.0 { remote.position_ms / 1000.0 } else { 0.0 };
        let track = Track {
            source: service,
            video_id: remote.video_id.clone(),
            title,
            artist: remote.artist.clone(),
            cover: if remote.cover.starts_with("https://") { remote.cover.clone() } else { String::new() },
            duration: if remote.duration_ms.is_finite() && remote.duration_ms > 0.0 { remote.duration_ms / 1000.0 } else { 0.0 },
            ..Default::default()
        };
        // Альбом і виконавців поодинці стан не несе, а текст, радіо й сторінка пісні їх потребують.
        let track = if spotify { spotify::track(&app, &track.video_id).await.unwrap_or(track) } else { track };
        {
            let mut pb = shared.playback.locked();
            // Користувач уже щось запустив (або локальний resume встиг спрацювати) – не перебиваємо.
            if pb.started || !pb.replace(vec![track], 0) {
                return;
            }
        }
        *shared.resume.locked() = Some(Resume {
            video_id: remote.video_id,
            start: position,
            paused: resume_mode != "play",
            sent: false,
        });
        log::info!("синхронізація: підхопив трек з пристрою «{}» на позиції {:.0} с", remote.device, position);
        resend_queue(&app);
        emit_player(&app);
        if spotify {
            // Двигун YouTube Music підхоплює `Resume` сам, а Spotify чекати нема кого.
            resume_session(&app, false);
        }
    });
}

#[tauri::command]
pub(crate) fn sync_get(shared: State<'_, Shared>) -> Value {
    let key = shared.config.locked().sync_key.clone();
    let qr = (!key.is_empty()).then(|| remote::qr_svg(&key)).flatten();
    serde_json::json!({ "key": key, "qr": qr })
}

#[tauri::command]
pub(crate) fn sync_set(app: AppHandle, shared: State<'_, Shared>, key: String) -> Result<(), String> {
    let key = key.trim().to_string();
    if !key.is_empty() && !valid_key(&key) {
        return Err(tr("Невірний ключ синхронізації").into());
    }
    {
        let mut cfg = shared.config.locked();
        cfg.sync_key = key.clone();
        config::save(&app, &cfg);
    }
    *app.state::<Sync>().last.locked() = Mark::default();
    if !key.is_empty() {
        emit_player(&app);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn sync_generate(app: AppHandle, shared: State<'_, Shared>) -> String {
    let key = config::random_token();
    {
        let mut cfg = shared.config.locked();
        cfg.sync_key = key.clone();
        config::save(&app, &cfg);
    }
    *app.state::<Sync>().last.locked() = Mark::default();
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_state_has_its_own_slot_and_fits_the_relay() {
        let key = "0123456789abcdef0123456789abcdef";
        assert_eq!(slot(key, Source::Youtube), key);
        let own = slot(key, Source::Spotify);
        assert!(own != key && valid_key(&own));
        let track = Track { source: Source::Spotify, video_id: "4iV5W9uYEdYUVa79Axb7Rh".into(), title: "x".into(), ..Default::default() };
        let snap = snap(&NowPlaying { track: Some(track), ..Default::default() }).unwrap();
        // Relay приймає id до 20 символів.
        assert!(snap.video_id.len() <= 20 && snap.cover.starts_with("https://"));
        assert_eq!(spotify_id(&snap.cover), Some(("https://open.spotify.com/", "4iV5W9uYEdYUVa79Axb7Rh")));
        assert_eq!(spotify_id("https://i.ytimg.com/a.jpg#x"), None);
    }
}
