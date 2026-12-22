//! Вхід у Spotify і читання власних плейлистів – лише щоб перенести їх у YouTube Music (`import`).
//!
//! Слухати чи гортати Spotify у Nota свідомо не можна: Developer Policy забороняє поєднувати його з потоками й
//! текстами іншого сервісу (III.5), а переносити власні дані й плейлисти дозволяє (III.9).

mod api;
mod auth;
mod store;

pub(crate) use api::{songs, valid_id, Playlist};

use crate::*;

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
    Forbidden,
    NotFound,
    Limited(u64),
    Quota(u64),
    Server(u16),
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
            Self::Forbidden => tr("Spotify не дає доступу до цього"),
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
}

impl Spotify {
    /// Піднімає збережений вхід; мережі не чіпає.
    pub(crate) fn restore() -> Self {
        let stored = store::load(store::TARGET).unwrap_or_default();
        let status = Status { signed_in: stored.is_some(), name: stored.as_ref().map(|s| s.name.clone()).unwrap_or_default(), ..Default::default() };
        Self {
            session: tokio::sync::Mutex::new(stored.map(auth::Session::restored)),
            status: Mutex::new(status),
            login: Mutex::default(),
            quota: Mutex::default(),
        }
    }
}

fn view(app: &AppHandle) -> View {
    View {
        status: app.state::<Spotify>().status.locked().clone(),
        client_id: app.state::<Shared>().config.locked().spotify_client_id.clone(),
        redirect: auth::REDIRECT_URI,
    }
}

fn change(app: &AppHandle, edit: impl FnOnce(&mut Status)) {
    edit(&mut app.state::<Spotify>().status.locked());
    let _ = app.emit_to("main", "spotify", view(app));
}

/// Сеансу більше нема (вихід або Spotify відкликав доступ).
fn signed_out(app: &AppHandle) {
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
pub(crate) async fn spotify_login(app: AppHandle, client_id: String) -> Result<View, String> {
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
    let result = sign_in(&app, &client_id, cancel).await;
    if result != Err(Fault::Cancelled) {
        app.state::<Spotify>().login.locked().take();
        change(&app, |status| status.waiting = false);
    }
    result.map(|()| view(&app)).map_err(|fault| {
        log::warn!("вхід у Spotify: {fault}");
        fault.to_string()
    })
}

async fn sign_in(app: &AppHandle, client_id: &str, cancel: oneshot::Receiver<()>) -> Result<(), Fault> {
    let session = auth::sign_in(&app.state::<Shared>().http, client_id, cancel, open_url).await?;
    let spotify = app.state::<Spotify>();
    *spotify.quota.locked() = None;
    *spotify.session.lock().await = Some(session);
    // Сторінка входу пускає будь-кого, а чи дозволено акаунту цей застосунок, видно лише з першого запиту.
    let checked = async {
        let (user, name) = api::profile(app).await?;
        let mut slot = spotify.session.lock().await;
        let session = slot.as_mut().ok_or(Fault::Cancelled)?;
        session.stored.user = user;
        session.stored.name = name.clone();
        store::save(store::TARGET, &session.stored)?;
        Ok(name)
    }
    .await;
    match checked {
        Ok(name) => {
            change(app, |status| *status = Status { signed_in: true, waiting: status.waiting, name });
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

/// Відключення: токени зникають і з пам'яті, і з Credential Manager.
#[tauri::command]
pub(crate) async fn spotify_logout(app: AppHandle) -> Result<View, String> {
    let spotify = app.state::<Spotify>();
    spotify.login.locked().take();
    *spotify.session.lock().await = None;
    let cleared = store::clear(store::TARGET);
    signed_out(&app);
    cleared.map(|()| view(&app)).map_err(|fault| fault.to_string())
}

/// Власні плейлисти користувача; чужі збережені сюди не потрапляють.
#[tauri::command]
pub(crate) async fn spotify_playlists(app: AppHandle) -> Result<Vec<Playlist>, String> {
    let user = app.state::<Spotify>().session.lock().await.as_ref().map(|s| s.stored.user.clone()).unwrap_or_default();
    api::playlists(&app, &user).await.map_err(|fault| fault.to_string())
}

/// `spotify:track:<id>` → адреса для застосунку Spotify, а без нього – та сама сторінка в браузері.
fn link(uri: &str, installed: bool) -> Option<String> {
    if uri == "dashboard" {
        return Some(DASHBOARD.into());
    }
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    if !matches!(kind, "track" | "playlist") || !valid_id(id) {
        return None;
    }
    Some(if installed { uri.to_string() } else { format!("https://open.spotify.com/{kind}/{id}") })
}

/// Чи є програма для посилань `spotify:` (і класична, і з Microsoft Store).
#[cfg(windows)]
fn installed() -> bool {
    use ::windows::{
        core::{w, PCWSTR},
        Win32::UI::Shell::{AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME},
    };
    let mut length = 0;
    // Без буфера успіх – це S_FALSE із довжиною назви.
    let found = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, w!("spotify"), PCWSTR::null(), None, &mut length) };
    found.is_ok() && length > 1
}

#[tauri::command]
pub(crate) fn spotify_open(uri: String) -> Result<(), String> {
    let url = link(&uri, installed()).ok_or_else(|| tr("погане посилання").to_string())?;
    open_url(&url);
    Ok(())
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
    fn settings_view_carries_no_tokens() {
        let view = View { status: Status::default(), client_id: "id".into(), redirect: auth::REDIRECT_URI };
        let mut keys: Vec<String> = serde_json::to_value(view).unwrap().as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["clientId", "name", "redirect", "signedIn", "waiting"]);
    }
}
