//! Spotify: вхід (`auth`, `store`), читання власних плейлистів для імпорту (`api`), а в режимі Spotify – каталог
//! (`browse`) і звук через офіційний Web Playback SDK (`sdk`).
//!
//! Режим Spotify і YouTube Music ніколи не працюють разом (`service`). Без Premium Nota лише відкриває трек в
//! офіційному застосунку: слухати Spotify в інших програмах дозволено тільки передплатникам (Developer Policy, IV.1).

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

/// Адреса Spotify. У debug-збірці `NOTA_SPOTIFY=http://127.0.0.1:<порт>` підміняє його тестовим сервером,
/// а посилання замість браузера йдуть туди ж на `/opened`: так сценарії перевіряються без акаунта.
fn host(real: &'static str, path: &str) -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("NOTA_SPOTIFY") {
        return format!("{fake}{path}");
    }
    let _ = path;
    real.to_string()
}

const DASHBOARD: &str = "https://developer.spotify.com/dashboard";

/// Чому не вийшло. Текст бачить користувач, тож без токенів і тіл відповідей.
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
    /// Потрібні права, яких імпорт не просив.
    Scope,
    /// Вхід без дозволу змінювати бібліотеку.
    Edit,
    Premium,
    Forbidden,
    NotFound,
    /// Такого у Spotify нема.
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

/// Що бачить інтерфейс.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    signed_in: bool,
    /// Чекаємо, поки користувач закінчить на сторінці Spotify.
    waiting: bool,
    name: String,
    /// Прав вистачає на режим Spotify, а не лише на імпорт.
    full: bool,
    /// Є дозвіл змінювати бібліотеку й плейлисти.
    edit: bool,
    /// Web API підписку не показує, про неї каже лише плеєр. `None` – ще не пробували.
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
    /// Поки ми чекаємо браузер; новий вхід чи скасування відпускає старий.
    login: Mutex<Option<oneshot::Sender<()>>>,
    /// До цього часу Spotify просив не слати запитів.
    quota: Mutex<Option<Instant>>,
    link: watch::Sender<sdk::Link>,
    starting: tokio::sync::Mutex<()>,
    turn: tokio::sync::Mutex<()>,
    want: Mutex<sdk::Want>,
    /// Що вже знаємо про бібліотеку: `spotify:track:…` → чи є там.
    saved: Mutex<HashMap<String, bool>>,
    radio: Mutex<radio::Cache>,
    radio_turn: tokio::sync::Mutex<()>,
    /// Чому без Premium нема звуку, вже пояснено.
    told: AtomicBool,
}

impl Spotify {
    /// Піднімає збережений вхід; мережі не чіпає.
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

/// Чому Spotify тут не заграє: `signin` – нема входу з дозволом на відтворення, `premium` – акаунт без Premium.
pub(crate) fn mute(app: &AppHandle) -> Option<&'static str> {
    let spotify = app.state::<Spotify>();
    let status = spotify.status.locked();
    if !status.full {
        Some("signin")
    } else {
        (status.premium == Some(false)).then_some("premium")
    }
}

/// Звуку точно не буде: акаунт без Premium.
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

/// Усе, що дізналися про акаунт.
fn forget(spotify: &Spotify) {
    spotify.saved.locked().clear();
    *spotify.radio.locked() = radio::Cache::default();
}

/// Сеансу більше нема (вихід або Spotify відкликав доступ): плеєр без входу не грає.
fn signed_out(app: &AppHandle) {
    if service::is_spotify(&app.state::<Shared>()) {
        stop_playback(app);
    }
    sdk::close(app);
    forget(&app.state::<Spotify>());
    change(app, |status| *status = Status::default());
}

/// 32 шістнадцяткові символи – так виглядає Client ID у Dashboard.
fn valid_client_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Відкриває адресу програмою, яку вибрав користувач (браузер або застосунок Spotify).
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
    // Попередній незавершений вхід тут же скасовується: його `stop` зникає.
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
    // Плеєр попереднього акаунта більше не наш.
    sdk::close(app);
    *spotify.quota.locked() = None;
    forget(&spotify);
    spotify.told.store(false, Ordering::Relaxed);
    *spotify.session.lock().await = Some(session);
    // Сторінка входу пускає будь-кого, а чи дозволено акаунту цей застосунок, видно лише з першого запиту.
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

/// Відключення: токени зникають і з пам'яті, і з Credential Manager, а з ними й черга Spotify.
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

/// Власні плейлисти користувача; чужі збережені сюди не потрапляють.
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

/// `playlist` порожній – створити новий приватний.
#[tauri::command]
pub(crate) async fn spotify_playlist_add(app: AppHandle, playlist: String, title: String, ids: Vec<String>) -> Result<Value, String> {
    show(library::add(&app, &playlist, title, &ids).await)
}

#[tauri::command]
pub(crate) async fn spotify_song(app: AppHandle, id: String) -> Result<Value, String> {
    show(library::song(&app, &id).await)
}

/// Чужий текст для журналу, який можна комусь надіслати: без пошти й довгих кодів (токени, Client ID).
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

/// `spotify:track:<id>` → адреса для застосунку Spotify, а без нього – та сама сторінка в браузері.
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

/// Чи є програма для посилань `spotify:` (і класична, і з Microsoft Store).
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
    // Без буфера успіх – це S_FALSE із довжиною назви.
    let found = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, w!("spotify"), PCWSTR::null(), None, &mut length) };
    found.is_ok() && length > 1
}

/// Відкриває посилання `spotify:…` (або `dashboard`); `false` – це не посилання Spotify.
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
