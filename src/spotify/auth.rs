//! Spotify sign-in: Authorization Code + PKCE without a client secret. The scheme (the user's own Client ID,
//! return address at 127.0.0.1:8898) is the same as in Rustify (MIT,
//! https://github.com/OfficialLew/rustify).

use super::{host, store, Fault, Spotify};
use crate::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

const AUTH_URL: &str = "https://accounts.spotify.com/authorize";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// The user enters this address in the Dashboard. For PKCE Spotify accepts any port on 127.0.0.1 with the
/// same path, so when 8898 is busy we take a free one.
pub(super) const REDIRECT_URI: &str = "http://127.0.0.1:8898/callback";
const REDIRECT_PORT: u16 = 8898;
const REDIRECT_PATH: &str = "/callback";
/// Import needs reading only: own playlists (private and collaborative ones included) and liked
/// songs.
const READ: &str = "playlist-read-private playlist-read-collaborative user-library-read";
/// Spotify mode also needs the home page, followed artists and sound (the profile is required by the Web
/// Playback SDK itself).
const LISTEN: &str = "user-top-read user-read-recently-played user-follow-read streaming user-read-email user-read-private user-modify-playback-state";

/// Likes, albums in the library, own and collaborative playlists. Those who signed in earlier can listen
/// without this too, and Nota asks for permission to make changes separately.
const EDIT: &str = "user-library-modify playlist-modify-private playlist-modify-public";

fn scopes(listen: bool) -> String {
    if listen { format!("{READ} {LISTEN} {EDIT}") } else { READ.to_string() }
}

fn granted_all(granted: &str, needed: &str) -> bool {
    needed.split(' ').all(|need| granted.split_whitespace().any(|have| have == need))
}

pub(super) fn can_edit(granted: &str) -> bool {
    granted_all(granted, EDIT)
}

/// Whether the granted scopes are enough for Spotify mode.
pub(super) fn can_listen(granted: &str) -> bool {
    granted_all(granted, LISTEN)
}
const WAIT: Duration = Duration::from_secs(300);
/// The token is refreshed a little before it expires.
const MARGIN: i64 = 60;

/// The session in memory. Without `Debug`, so that tokens do not get into the log.
#[derive(Clone)]
pub(super) struct Session {
    pub access: String,
    pub expires_at: i64,
    pub stored: store::Stored,
}

impl Session {
    pub fn restored(stored: store::Stored) -> Self {
        Self { access: String::new(), expires_at: 0, stored }
    }
}

struct Pkce {
    verifier: String,
    challenge: String,
}

fn random_text<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(config::random_bytes::<N>())
}

fn challenge(verifier: &str) -> String {
    use sha2::Digest;
    URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()))
}

fn pkce() -> Pkce {
    let verifier = random_text::<48>();
    Pkce { challenge: challenge(&verifier), verifier }
}

fn authorize_url(client_id: &str, redirect: &str, scope: &str, state: &str, challenge: &str) -> String {
    let mut url = reqwest::Url::parse(&host(AUTH_URL, "/authorize")).expect("AUTH_URL");
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", scope)
        .append_pair("state", state)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", challenge);
    url.into()
}

#[derive(Debug, PartialEq)]
enum Callback {
    Code(String),
    /// The user refused on the Spotify page.
    Denied,
    /// Spotify returned another error.
    Refused,
    /// A foreign `state`: not an answer to our request, keep waiting.
    Foreign,
    /// Not our address (favicon and so on).
    Other,
}

/// `target` – the path from the browser request: `/callback?code=…&state=…`.
fn parse_callback(target: &str, expected: &str) -> Callback {
    let Some(url) = target.starts_with('/').then(|| reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()).flatten() else {
        return Callback::Other;
    };
    if url.path() != REDIRECT_PATH {
        return Callback::Other;
    }
    let value = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, v)| v.into_owned());
    if expected.is_empty() || value("state").as_deref() != Some(expected) {
        return Callback::Foreign;
    }
    match (value("error").as_deref(), value("code")) {
        (Some("access_denied"), _) => Callback::Denied,
        (None, Some(code)) if !code.is_empty() => Callback::Code(code),
        _ => Callback::Refused,
    }
}

async fn read_target(socket: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut chunk = [0u8; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = tokio::time::timeout(Duration::from_secs(5), socket.read(&mut chunk)).await.ok()?.ok()?;
        if n == 0 || request.len() + n > 16_384 {
            return None;
        }
        request.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&request);
    text.lines().next()?.strip_prefix("GET ")?.split(' ').next().map(str::to_string)
}

async fn serve(mut socket: TcpStream, state: String, done: mpsc::Sender<Result<String, Fault>>) {
    let Some(target) = read_target(&mut socket).await else { return };
    let (status, text, result) = match parse_callback(&target, &state) {
        Callback::Code(code) => ("200 OK", tr("Готово. Закрий вкладку й повертайся в Nota."), Some(Ok(code))),
        Callback::Denied => ("200 OK", tr("Доступ не дозволено. Повернись у Nota й спробуй ще раз."), Some(Err(Fault::Denied))),
        Callback::Refused => ("200 OK", tr("Spotify не завершив вхід. Повернись у Nota й спробуй ще раз."), Some(Err(Fault::Refused))),
        Callback::Foreign => ("400 Bad Request", tr("Це посилання входу вже не діє. Почни вхід у Nota знову."), None),
        Callback::Other => ("404 Not Found", "", None),
    };
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Nota</title><body style=\"font:18px system-ui;background:#141218;color:#e6e0e9;display:grid;place-items:center;height:100vh;margin:0\"><p>{text}</p>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body.as_bytes()).await;
    let _ = socket.shutdown().await;
    if let Some(result) = result {
        let _ = done.send(result).await;
    }
}

/// Each connection gets its own task: the browser likes to open an empty spare one.
async fn wait_for_code(listener: TcpListener, state: String, cancel: oneshot::Receiver<()>, wait: Duration) -> Result<String, Fault> {
    let (done, mut result) = mpsc::channel(1);
    let accept = async {
        loop {
            match listener.accept().await {
                Ok((socket, _)) => drop(tokio::spawn(serve(socket, state.clone(), done.clone()))),
                Err(err) => {
                    log::warn!("вхід у Spotify: {err}");
                    return;
                }
            }
        }
    };
    tokio::select! {
        Some(result) = result.recv() => result,
        _ = accept => Err(Fault::Refused),
        _ = cancel => Err(Fault::Cancelled),
        _ = tokio::time::sleep(wait) => Err(Fault::Timeout),
    }
}

async fn listener() -> Result<(TcpListener, String), Fault> {
    let bound = match TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).await {
        Ok(bound) => bound,
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await.map_err(|_| Fault::Port)?,
    };
    let port = bound.local_addr().map_err(|_| Fault::Port)?.port();
    Ok((bound, format!("http://127.0.0.1:{port}{REDIRECT_PATH}")))
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    expires_in: i64,
    /// No field – everything requested was granted.
    #[serde(default)]
    scope: Option<String>,
}

/// What a refusal from the token address means. Only `invalid_grant` on refresh ends the session; a
/// network failure, 429 or 5xx leave the saved sign-in alone.
fn token_fault(status: u16, body: &str, refreshing: bool) -> Fault {
    let reply: Value = serde_json::from_str(body).unwrap_or_default();
    match (status, reply["error"].as_str().unwrap_or_default()) {
        (_, "invalid_grant") if refreshing => Fault::Expired,
        (_, "invalid_client") => Fault::ClientId,
        (429, _) => Fault::Limited(30),
        (500.., _) => Fault::Server(status),
        _ => Fault::Refused,
    }
}

async fn token_request(http: &reqwest::Client, form: &[(&str, &str)], refreshing: bool) -> Result<Tokens, Fault> {
    let response = http.post(host(TOKEN_URL, "/api/token")).form(form).send().await.map_err(|_| Fault::Offline)?;
    let status = response.status().as_u16();
    let body = response.text().await.map_err(|_| Fault::Offline)?;
    if status != 200 {
        let fault = token_fault(status, &body, refreshing);
        log::warn!("Spotify не дав токен (HTTP {status}): {fault}");
        return Err(fault);
    }
    serde_json::from_str(&body).map_err(|_| Fault::Refused)
}

/// Takes the user to the Spotify page and waits for the browser to come back. Saves nothing.
pub(super) async fn sign_in(http: &reqwest::Client, client_id: &str, listen: bool, cancel: oneshot::Receiver<()>, open: impl FnOnce(&str)) -> Result<Session, Fault> {
    let (listener, redirect) = listener().await?;
    let (pkce, state) = (pkce(), random_text::<24>());
    let scope = scopes(listen);
    open(&authorize_url(client_id, &redirect, &scope, &state, &pkce.challenge));
    let code = wait_for_code(listener, state, cancel, WAIT).await?;
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", client_id),
        ("code_verifier", pkce.verifier.as_str()),
    ];
    let tokens = token_request(http, &form, false).await?;
    Ok(Session {
        expires_at: stats::now_unix() + tokens.expires_in,
        access: tokens.access_token,
        stored: store::Stored {
            client_id: client_id.to_string(),
            refresh: tokens.refresh_token.ok_or(Fault::Refused)?,
            scope: tokens.scope.unwrap_or(scope),
            user: String::new(),
            name: String::new(),
        },
    })
}

/// Whether the token in memory is usable. `rejected` – the one Spotify has just answered with 401: if memory
/// already holds another, a parallel request managed to refresh it.
fn usable(session: &Session, now: i64, rejected: Option<&str>) -> bool {
    session.expires_at > now + MARGIN && rejected != Some(session.access.as_str())
}

/// A valid access token. The lock is held for the whole refresh: Spotify may replace the refresh token,
/// and a second simultaneous request with the old one would be refused.
pub(super) async fn access_token(app: &AppHandle, rejected: Option<&str>) -> Result<String, Fault> {
    let spotify = app.state::<Spotify>();
    let mut slot = spotify.session.lock().await;
    let session = slot.as_mut().ok_or(Fault::SignedOut)?;
    if usable(session, stats::now_unix(), rejected) {
        return Ok(session.access.clone());
    }
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", session.stored.refresh.as_str()),
        ("client_id", session.stored.client_id.as_str()),
    ];
    match token_request(&app.state::<Shared>().http, &form, true).await {
        Ok(tokens) => {
            session.access = tokens.access_token;
            session.expires_at = stats::now_unix() + tokens.expires_in;
            if let Some(refresh) = tokens.refresh_token.filter(|new| *new != session.stored.refresh) {
                session.stored.refresh = refresh;
                store::save(store::TARGET, &session.stored)?;
            }
            Ok(session.access.clone())
        }
        Err(Fault::Expired) => {
            *slot = None;
            drop(slot);
            let _ = store::clear(store::TARGET);
            super::signed_out(app);
            if service::is_spotify(&app.state::<Shared>()) {
                let _ = app.emit("spotify-error", Fault::Expired.to_string());
            }
            Err(Fault::Expired)
        }
        Err(fault) => Err(fault),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(access: &str, expires_at: i64) -> Session {
        let stored = store::Stored { client_id: String::new(), refresh: String::new(), scope: String::new(), user: String::new(), name: String::new() };
        Session { access: access.into(), expires_at, stored }
    }

    #[test]
    fn pkce_matches_rfc7636() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (a, b) = (pkce(), pkce());
        assert_eq!(a.verifier.len(), 64);
        assert!(a.verifier.bytes().all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c)));
        assert_ne!(a.verifier, b.verifier);
    }

    #[test]
    fn authorize_url_hides_the_verifier() {
        let pkce = pkce();
        let url = reqwest::Url::parse(&authorize_url("abc", REDIRECT_URI, READ, "s t&1", &pkce.challenge)).unwrap();
        let get = |name: &str| url.query_pairs().find(|(k, _)| k == name).unwrap().1.into_owned();
        assert_eq!(get("redirect_uri"), REDIRECT_URI);
        assert_eq!(get("state"), "s t&1");
        assert_eq!(get("code_challenge"), pkce.challenge);
        assert_eq!(get("scope"), READ);
        assert!(!url.as_str().contains(&pkce.verifier));
    }

    #[test]
    fn import_asks_only_to_read() {
        assert!(!can_listen(&scopes(false)) && can_listen(&scopes(true)));
        // A sign-in made before library changes appeared keeps playing.
        let before = format!("{READ} {LISTEN}");
        assert!(can_listen(&before) && !can_edit(&before) && can_edit(&scopes(true)));
        assert!(!scopes(false).contains("modify") && !scopes(false).contains("streaming"));
        assert!(scopes(true).starts_with(&scopes(false)));
        assert!(!can_listen(""));
    }

    #[test]
    fn callback_needs_our_state() {
        assert_eq!(parse_callback("/callback?code=a%2Fb&state=xyz", "xyz"), Callback::Code("a/b".into()));
        assert_eq!(parse_callback("/callback?code=a&state=evil", "xyz"), Callback::Foreign);
        assert_eq!(parse_callback("/callback?code=a", "xyz"), Callback::Foreign);
        assert_eq!(parse_callback("/callback?code=a&state=", ""), Callback::Foreign);
        assert_eq!(parse_callback("/callback?error=access_denied&state=evil", "xyz"), Callback::Foreign);
        assert_eq!(parse_callback("/callback?error=access_denied&state=xyz", "xyz"), Callback::Denied);
        assert_eq!(parse_callback("/callback?error=server_error&state=xyz", "xyz"), Callback::Refused);
        assert_eq!(parse_callback("/callback?state=xyz", "xyz"), Callback::Refused);
        assert_eq!(parse_callback("/favicon.ico", "xyz"), Callback::Other);
        assert_eq!(parse_callback("http://evil/callback?code=a&state=xyz", "xyz"), Callback::Other);
    }

    async fn visit(port: u16, target: &str) -> String {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        socket.write_all(format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes()).await.unwrap();
        let mut reply = String::new();
        socket.read_to_string(&mut reply).await.unwrap();
        reply
    }

    #[tokio::test]
    async fn foreign_callback_does_not_end_the_wait() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (_keep, cancel) = oneshot::channel();
        let waiting = tokio::spawn(wait_for_code(listener, "good".into(), cancel, Duration::from_secs(10)));
        let _idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        assert!(visit(port, "/callback?code=stolen&state=bad").await.starts_with("HTTP/1.1 400"));
        assert!(visit(port, "/callback?code=mine&state=good").await.starts_with("HTTP/1.1 200"));
        assert_eq!(waiting.await.unwrap().ok().as_deref(), Some("mine"));
    }

    #[tokio::test]
    async fn waiting_can_be_cancelled_and_times_out() {
        let listener = || async { TcpListener::bind(("127.0.0.1", 0)).await.unwrap() };
        let (stop, cancel) = oneshot::channel::<()>();
        drop(stop);
        assert_eq!(wait_for_code(listener().await, "s".into(), cancel, Duration::from_secs(10)).await, Err(Fault::Cancelled));
        let (_keep, cancel) = oneshot::channel();
        assert_eq!(wait_for_code(listener().await, "s".into(), cancel, Duration::from_millis(20)).await, Err(Fault::Timeout));
    }

    #[test]
    fn token_is_refreshed_early_and_after_rejection_only() {
        let now = 1_000_000;
        assert!(usable(&session("a", now + 3600), now, None));
        assert!(!usable(&session("a", now + 30), now, None));
        assert!(!usable(&session("a", now + 3600), now, Some("a")));
        // Another request got a new token while we waited for the lock.
        assert!(usable(&session("b", now + 3600), now, Some("a")));
        assert!(!usable(&Session::restored(session("", 0).stored), now, None));
    }

    #[test]
    fn only_invalid_grant_on_refresh_ends_the_session() {
        let grant = r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#;
        assert_eq!(token_fault(400, grant, true), Fault::Expired);
        assert_eq!(token_fault(400, grant, false), Fault::Refused);
        assert_eq!(token_fault(400, r#"{"error":"invalid_client"}"#, true), Fault::ClientId);
        assert_eq!(token_fault(503, "<html>", true), Fault::Server(503));
        assert_eq!(token_fault(429, "", true), Fault::Limited(30));
    }

    #[test]
    fn refresh_reply_may_omit_the_refresh_token() {
        let tokens: Tokens = serde_json::from_str(r#"{"access_token":"A","token_type":"Bearer","expires_in":3600}"#).unwrap();
        assert!(tokens.refresh_token.is_none());
        assert_eq!(tokens.expires_in, 3600);
    }
}
