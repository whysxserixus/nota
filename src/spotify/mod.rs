//! Spotify: sign-in (`auth`, `store`), reading own playlists for the import (`api`), and in Spotify mode the
//! catalogue (`browse`) and sound through the official Web Playback SDK (`sdk`).
//!
//! Spotify mode and YouTube Music never work together (`service`). Without Premium Nota only opens the track
//! in the official app: listening to Spotify in other programs is allowed to subscribers only (Developer
//! Policy, IV.1).

mod api;
mod auth;
mod browse;
mod catalog;
mod library;
mod radio;
pub(crate) mod sdk;
mod store;

pub(crate) use api::{songs, valid_id, Playlist};
pub(crate) use catalog::call as catalog;
pub(crate) use library::Dislikes;
pub(crate) use sdk::{control, load};

use crate::*;
use tokio::sync::watch;

/// Spotify address. In a debug build `NOTA_SPOTIFY=http://127.0.0.1:<port>` replaces it with a test
/// server, and links go there to `/opened` instead of the browser: this is how scenarios are checked
/// without an account.
fn host(real: &'static str, path: &str) -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_SPOTIFY") {
        return format!("{fake}{path}");
    }
    let _ = path;
    real.to_string()
}

const DASHBOARD: &str = "https://developer.spotify.com/dashboard";

/// Why it failed. The user sees the text, so no tokens or response bodies.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fault {
    SignedOut,
    Expired,
    ClientId,
    Denied,
    Refused,
    Cancelled,
    Timeout,
    Port,
    Storage,
    Offline,
    NotListed,
    OwnerPremium,
    /// Needs scopes the import did not ask for.
    Scope,
    /// A sign-in without permission to change the library.
    Edit,
    Premium,
    Forbidden,
    NotFound,
    /// Spotify has no such thing.
    Absent,
    Limited(u64),
    Quota(u64),
    Server(u16),
    Player,
    Drm,
    Device,
    Silent,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::SignedOut => tr("Увійди в Spotify ще раз"),
            Self::Expired => tr("Вхід у Spotify більше не діє – увійди знову"),
            Self::ClientId => tr("Spotify не знає такого Client ID – перевір його в Dashboard"),
            Self::Denied => tr("Ти не дозволив доступ на сторінці Spotify"),
            Self::Refused => tr("Spotify відхилив запит – спробуй увійти ще раз"),
            Self::Cancelled => tr("Вхід у Spotify скасовано"),
            Self::Timeout => tr("Не дочекались відповіді зі сторінки Spotify. Якщо там була помилка, перевір Client ID і Redirect URI"),
            Self::Port => tr("Не вдалося відкрити локальну адресу для входу"),
            Self::Storage => tr("Windows не дала зберегти вхід у Credential Manager"),
            Self::Offline => tr("Немає зв'язку зі Spotify"),
            Self::NotListed => tr("Цього акаунта немає в застосунку Spotify: власник Client ID має додати твій email у Dashboard → User Management"),
            Self::OwnerPremium => tr("Власник цього Client ID не має Spotify Premium, тому Spotify не пускає застосунок"),
            Self::Scope => tr("Для режиму Spotify потрібен ще один вхід – з дозволом на відтворення"),
            Self::Edit => tr("Щоб ставити вподобання й зберігати плейлисти, увійди у Spotify ще раз і дозволь зміни"),
            Self::Premium => tr("Без Spotify Premium слухати в Nota не можна"),
            Self::Player => tr("Плеєр Spotify не під'єднався – перевір інтернет і спробуй ще раз"),
            Self::Drm => tr("Windows не підготувала захищене відтворення для Spotify – спробуй ще раз за хвилину"),
            Self::Device => tr("Spotify не бачить плеєр Nota – спробуй ще раз"),
            Self::Silent => tr("Spotify не почав грати цей трек"),
            Self::Forbidden => tr("Spotify не дає доступу до цього"),
            Self::Absent => tr("Зі Spotify це не працює – перемкнись на YouTube Music"),
            Self::NotFound => tr("Spotify цього не знайшов"),
            Self::Limited(seconds) => return f.write_str(&trf("Забагато запитів до Spotify – спробуй за {seconds} с", &[("seconds", seconds)])),
            Self::Quota(seconds) => return f.write_str(&trf("Ліміт запитів Spotify вичерпано – спробуй за {minutes} хв", &[("minutes", &seconds.div_ceil(60))])),
            Self::Server(status) => return f.write_str(&trf("Spotify зараз не працює (HTTP {status})", &[("status", status)])),
        };
        f.write_str(text)
    }
}

/// What the interface sees.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    signed_in: bool,
    /// Waiting for the user to finish on the Spotify page.
    waiting: bool,
    name: String,
    /// The scopes are enough for Spotify mode, not only for the import.
    full: bool,
    /// There is permission to change the library and playlists.
    edit: bool,
    /// The Web API does not show the subscription, only the player tells about it. `None` –
    /// not tried yet.
    premium: Option<bool>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    #[serde(flatten)]
    status: Status,
    client_id: String,
    redirect: &'static str,
}

pub(crate) struct Spotify {
    session: tokio::sync::Mutex<Option<auth::Session>>,
    status: Mutex<Status>,
    /// While we wait for the browser; a new sign-in or a cancellation releases the old one.
    login: Mutex<Option<oneshot::Sender<()>>>,
    /// Until this time Spotify asked not to send requests.
    quota: Mutex<Option<Instant>>,
    link: watch::Sender<sdk::Link>,
    starting: tokio::sync::Mutex<()>,
    turn: tokio::sync::Mutex<()>,
    want: Mutex<sdk::Want>,
    /// What we already know about the library: `spotify:track:…` → whether it is there.
    saved: Mutex<HashMap<String, bool>>,
    radio: Mutex<radio::Cache>,
    radio_turn: tokio::sync::Mutex<()>,
    /// Why there is no sound without Premium has already been explained.
    told: AtomicBool,
}

impl Spotify {
    /// Brings up the saved sign-in; does not touch the network.
    pub(crate) fn restore() -> Self {
        let stored = store::load(store::TARGET).unwrap_or_default();
        let status = stored.as_ref().map(|s| Status { signed_in: true, name: s.name.clone(), full: auth::can_listen(&s.scope), edit: auth::can_edit(&s.scope), ..Default::default() }).unwrap_or_default();
        Self {
            session: tokio::sync::Mutex::new(stored.map(auth::Session::restored)),
            status: Mutex::new(status),
            login: Mutex::default(),
            quota: Mutex::default(),
            link: watch::Sender::default(),
            starting: tokio::sync::Mutex::default(),
            turn: tokio::sync::Mutex::default(),
            want: Mutex::default(),
            saved: Mutex::default(),
            radio: Mutex::default(),
            radio_turn: tokio::sync::Mutex::default(),
            told: AtomicBool::default(),
        }
    }

    pub(crate) fn can_edit(&self) -> bool {
        self.status.locked().edit
    }
}

/// Why Spotify will not play here: `signin` – no sign-in with permission for playback, `premium` – an account
/// without Premium.
pub(crate) fn mute(app: &AppHandle) -> Option<&'static str> {
    let spotify = app.state::<Spotify>();
    let status = spotify.status.locked();
    if !status.full {
        Some("signin")
    } else {
        (status.premium == Some(false)).then_some("premium")
    }
}

/// There will certainly be no sound: an account without Premium.
pub(crate) fn silent(app: &AppHandle) -> bool {
    app.state::<Spotify>().status.locked().premium == Some(false)
}

fn view(app: &AppHandle) -> View {
    View {
        status: app.state::<Spotify>().status.locked().clone(),
        client_id: app.state::<Shared>().config.locked().spotify_client_id.clone(),
        redirect: auth::REDIRECT_URI,
    }
}

fn change(app: &AppHandle, edit: impl FnOnce(&mut Status)) {
    let spotify = app.state::<Spotify>();
    edit(&mut spotify.status.locked());
    app.state::<Shared>().spotify_edit.store(spotify.can_edit(), Ordering::Relaxed);
    let _ = app.emit_to("main", "spotify", view(app));
}

fn set_premium(app: &AppHandle, premium: bool) {
    if app.state::<Spotify>().status.locked().premium != Some(premium) {
        change(app, |status| status.premium = Some(premium));
    }
}

/// Everything learned about the account.
fn forget(spotify: &Spotify) {
    spotify.saved.locked().clear();
    *spotify.radio.locked() = radio::Cache::default();
}

/// The session is gone (signed out, or Spotify revoked the access): the player does not
/// play without a sign-in.
fn signed_out(app: &AppHandle) {
    if service::is_spotify(&app.state::<Shared>()) {
        stop_playback(app);
    }
    sdk::close(app);
    forget(&app.state::<Spotify>());
    change(app, |status| *status = Status::default());
}

/// 32 hexadecimal characters – this is how a Client ID looks in the Dashboard.
fn valid_client_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Opens the address with the program the user chose (a browser or the Spotify app).
fn open_url(url: &str) {
    #[cfg(debug_assertions)]
    if std::env::var_os("NOTA_SPOTIFY").is_some() {
        let call = reqwest::Client::new().get(host("", "/opened")).query(&[("url", url)]).send();
        tauri::async_runtime::spawn(call);
        return;
    }
    #[cfg(windows)]
    if let Err(err) = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(url).spawn() {
        log::warn!("не вдалося відкрити посилання: {err}");
    }
}

#[tauri::command]
pub(crate) fn spotify_get(app: AppHandle) -> View {
    view(&app)
}

#[tauri::command]
pub(crate) async fn spotify_login(app: AppHandle, client_id: String, listen: bool) -> Result<View, String> {
    let client_id = client_id.trim().to_lowercase();
    if !valid_client_id(&client_id) {
        return Err(tr("Client ID – це 32 символи (цифри й літери a–f) зі сторінки твого застосунку в Dashboard").into());
    }
    {
        let shared = app.state::<Shared>();
        let mut cfg = shared.config.locked();
        cfg.spotify_client_id = client_id.clone();
        config::save(&app, &cfg);
    }
    let (stop, cancel) = oneshot::channel();
    // A previous unfinished sign-in is cancelled right here: its `stop` disappears.
    *app.state::<Spotify>().login.locked() = Some(stop);
    change(&app, |status| status.waiting = true);
    let result = sign_in(&app, &client_id, listen, cancel).await;
    if result != Err(Fault::Cancelled) {
        app.state::<Spotify>().login.locked().take();
        change(&app, |status| status.waiting = false);
    }
    result.map(|()| view(&app)).map_err(|fault| {
        log::warn!("вхід у Spotify: {fault}");
        fault.to_string()
    })
}

async fn sign_in(app: &AppHandle, client_id: &str, listen: bool, cancel: oneshot::Receiver<()>) -> Result<(), Fault> {
    let session = auth::sign_in(&app.state::<Shared>().http, client_id, listen, cancel, open_url).await?;
    let spotify = app.state::<Spotify>();
    // The previous account's player is no longer ours.
    sdk::close(app);
    *spotify.quota.locked() = None;
    forget(&spotify);
    spotify.told.store(false, Ordering::Relaxed);
    *spotify.session.lock().await = Some(session);
    // The sign-in page lets anyone in, and whether the account is allowed to use this app is seen only
    // from the first request.
    let checked = async {
        let (user, name) = api::profile(app).await?;
        let mut slot = spotify.session.lock().await;
        let session = slot.as_mut().ok_or(Fault::Cancelled)?;
        session.stored.user = user;
        session.stored.name = name.clone();
        store::save(store::TARGET, &session.stored)?;
        Ok((name, auth::can_listen(&session.stored.scope), auth::can_edit(&session.stored.scope)))
    }
    .await;
    match checked {
        Ok((name, full, edit)) => {
            change(app, |status| *status = Status { signed_in: true, waiting: status.waiting, name, full, edit, premium: None });
            emit_player(app);
            Ok(())
        }
        Err(fault) => {
            *spotify.session.lock().await = None;
            let _ = store::clear(store::TARGET);
            change(app, |status| *status = Status { waiting: status.waiting, ..Default::default() });
            Err(fault)
        }
    }
}

#[tauri::command]
pub(crate) fn spotify_cancel(app: AppHandle) {
    if app.state::<Spotify>().login.locked().take().is_some() {
        change(&app, |status| status.waiting = false);
    }
}

/// Disconnecting: the tokens disappear both from memory and from Credential Manager, and the
/// Spotify queue with them.
#[tauri::command]
pub(crate) async fn spotify_logout(app: AppHandle) -> Result<View, String> {
    let spotify = app.state::<Spotify>();
    spotify.login.locked().take();
    *spotify.session.lock().await = None;
    let cleared = store::clear(store::TARGET);
    signed_out(&app);
    let shared = app.state::<Shared>();
    if service::is_spotify(&shared) {
        shared.playback.locked().switch(Source::Spotify, Vec::new(), 0);
        shared.resume.locked().take();
        emit_queue(&app);
        emit_player(&app);
    }
    forget_session(&app, Source::Spotify);
    cleared.map(|()| view(&app)).map_err(|fault| fault.to_string())
}

/// The user's own playlists; other people's saved ones do not get here.
#[tauri::command]
pub(crate) async fn spotify_playlists(app: AppHandle) -> Result<Vec<Playlist>, String> {
    let user = app.state::<Spotify>().session.lock().await.as_ref().map(|s| s.stored.user.clone()).unwrap_or_default();
    api::playlists(&app, &user).await.map_err(|fault| fault.to_string())
}

fn show(result: Result<impl Serialize, Fault>) -> Result<Value, String> {
    serde_json::to_value(result.map_err(|fault| fault.to_string())?).map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn spotify_home(app: AppHandle, shelf: String) -> Result<Value, String> {
    show(browse::home(&app, &shelf).await)
}

#[tauri::command]
pub(crate) async fn spotify_search(app: AppHandle, query: String, kind: Option<String>, offset: u32) -> Result<Value, String> {
    show(browse::search(&app, &query, kind.as_deref(), offset).await)
}

#[tauri::command]
pub(crate) async fn spotify_library(app: AppHandle, kind: String, from: Value) -> Result<Value, String> {
    show(browse::library(&app, &kind, &from).await)
}

#[tauri::command]
pub(crate) async fn spotify_page(app: AppHandle, kind: String, id: String, offset: u32) -> Result<Value, String> {
    show(browse::open(&app, &kind, &id, offset).await)
}

#[tauri::command]
pub(crate) async fn spotify_saved(app: AppHandle, kind: String, id: String) -> Result<bool, String> {
    library::saved(&app, &kind, &id).await.map_err(|fault| fault.to_string())
}

pub(crate) async fn save(app: &AppHandle, kind: &str, id: &str, on: bool) -> Result<(), String> {
    library::save(app, kind, id, on).await.map_err(|fault| fault.to_string())
}

#[tauri::command]
pub(crate) async fn spotify_save(app: AppHandle, kind: String, id: String, on: bool) -> Result<(), String> {
    save(&app, &kind, &id, on).await
}

pub(crate) async fn rate(app: &AppHandle, id: &str, status: &str) -> Result<(), String> {
    library::rate(app, id, status).await.map_err(|fault| fault.to_string())
}

pub(crate) async fn rating(app: &AppHandle, id: &str) -> Option<String> {
    library::rating(app, id).await.ok().map(str::to_string)
}

pub(crate) async fn track(app: &AppHandle, id: &str) -> Option<Track> {
    browse::one(app, id).await.ok()
}

/// Empty `playlist` – create a new private one.
#[tauri::command]
pub(crate) async fn spotify_playlist_add(app: AppHandle, playlist: String, title: String, ids: Vec<String>) -> Result<Value, String> {
    show(library::add(&app, &playlist, title, &ids).await)
}

#[tauri::command]
pub(crate) async fn spotify_song(app: AppHandle, id: String) -> Result<Value, String> {
    show(library::song(&app, &id).await)
}

/// Foreign text for a log that may be sent to someone: without emails and long codes (tokens, Client
/// ID).
fn redact(text: &str) -> String {
    let secret = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '+');
    let mut out = String::new();
    for part in text.split_inclusive(|c| !secret(c)) {
        let word = part.trim_end_matches(|c| !secret(c));
        let hide = word.contains('@') || word.len() >= 20;
        out.push_str(if hide { "…" } else { word });
        out.push_str(&part[word.len()..]);
    }
    out.chars().take(200).collect()
}

/// `spotify:track:<id>` → an address for the Spotify app, or without it the same page in the
/// browser.
fn link(uri: &str, installed: bool) -> Option<String> {
    if uri == "dashboard" {
        return Some(DASHBOARD.into());
    }
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    if !matches!(kind, "track" | "album" | "artist" | "playlist") || !valid_id(id) {
        return None;
    }
    Some(if installed { uri.to_string() } else { format!("https://open.spotify.com/{kind}/{id}") })
}

/// Whether there is a program for `spotify:` links (both the classic one and the one from
/// Microsoft Store).
#[cfg(windows)]
fn installed() -> bool {
    #[cfg(debug_assertions)]
    if let Ok(app) = std::env::var("NOTA_SPOTIFY_APP") {
        return app == "1";
    }
    use ::windows::{
        core::{w, PCWSTR},
        Win32::UI::Shell::{AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME},
    };
    let mut length = 0;
    // Without a buffer success is S_FALSE with the length of the name.
    let found = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, w!("spotify"), PCWSTR::null(), None, &mut length) };
    found.is_ok() && length > 1
}

/// Opens a `spotify:…` link (or `dashboard`); `false` – this is not a Spotify link.
fn open_link(uri: &str) -> bool {
    link(uri, installed()).map(|url| open_url(&url)).is_some()
}

#[tauri::command]
pub(crate) fn spotify_open(uri: String) -> Result<(), String> {
    if open_link(&uri) { Ok(()) } else { Err(tr("погане посилання").into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_id_shape() {
        assert!(valid_client_id("0123456789abcdef0123456789abcdef"));
        assert!(!valid_client_id("0123456789abcdef0123456789abcde"));
        assert!(!valid_client_id("0123456789abcdef0123456789abcdeg"));
        assert!(!valid_client_id(""));
    }

    #[test]
    fn only_spotify_links_open() {
        let track = "spotify:track:4iV5W9uYEdYUVa79Axb7Rh";
        assert_eq!(link(track, true).as_deref(), Some(track));
        assert_eq!(link(track, false).as_deref(), Some("https://open.spotify.com/track/4iV5W9uYEdYUVa79Axb7Rh"));
        assert_eq!(link("dashboard", true).as_deref(), Some(DASHBOARD));
        for bad in ["spotify:track:../../calc", "spotify:user:4iV5W9uYEdYUVa79Axb7Rh", "https://evil.example", "file:///C:/x", "spotify:track:"] {
            assert_eq!(link(bad, true), None, "{bad}");
        }
    }

    #[test]
    fn journal_text_has_no_secrets() {
        assert_eq!(redact("Invalid token scopes."), "Invalid token scopes.");
        assert_eq!(redact("user me@mail.com, key=0123456789abcdef0123456789abcdef; retry"), "user …, key=…; retry");
        assert_eq!(redact("Bearer BQD-abc_defghijklmnopqrstuvwxyz"), "Bearer …");
    }

    #[test]
    fn settings_view_carries_no_tokens() {
        let view = View { status: Status::default(), client_id: "id".into(), redirect: auth::REDIRECT_URI };
        let mut keys: Vec<String> = serde_json::to_value(view).unwrap().as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["clientId", "edit", "full", "name", "premium", "redirect", "signedIn", "waiting"]);
    }
}
