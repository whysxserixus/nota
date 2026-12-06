use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::stream::{self, Stream};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    convert::Infallible,
    net::{Ipv4Addr, UdpSocket},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use crate::i18n::tr;
use tauri::{AppHandle, Emitter, Listener};
use tokio::sync::{broadcast, oneshot};

const EVENTS: [&str; 5] = ["player-state", "queue", "lyrics", "account", "language"];
const DISCOVER: &[u8] = b"NOTA?";
const PAIR_WAIT: Duration = Duration::from_secs(60);
const COOKIE: &str = "nota_remote";
const CSP: &str = "default-src 'self'; img-src 'self' https: data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'";

#[derive(Clone)]
struct Ctx {
    app: AppHandle,
    token: Arc<str>,
    port: u16,
    events: broadcast::Sender<Arc<str>>,
}

struct Pending {
    id: u64,
    reply: oneshot::Sender<bool>,
}

static PAIRING: Mutex<Option<Pending>> = Mutex::new(None);
static PAIR_ID: AtomicU64 = AtomicU64::new(1);

pub fn answer(id: u64, allow: bool) {
    let mut slot = PAIRING.lock().unwrap();
    if slot.as_ref().is_some_and(|p| p.id == id) {
        if let Some(pending) = slot.take() {
            let _ = pending.reply.send(allow);
        }
    }
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| tr("ПК").into())
}

fn hello_json(port: u16) -> Value {
    json!({ "app": "nota", "name": pc_name(), "port": port })
}

fn answer_discovery(port: u16) {
    let Some(udp_port) = port.checked_add(1) else { return };
    std::thread::spawn(move || {
        let socket = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, udp_port)) {
            Ok(socket) => socket,
            Err(err) => {
                eprintln!("[nota] пошук ПК з телефона недоступний на порту {udp_port}: {err}");
                return;
            }
        };
        let reply = hello_json(port).to_string();
        let mut buf = [0u8; 64];
        while let Ok((len, from)) = socket.recv_from(&mut buf) {
            if buf[..len].starts_with(DISCOVER) {
                let _ = socket.send_to(reply.as_bytes(), from);
            }
        }
    });
}

pub fn start(app: &AppHandle, port: u16, token: &str) {
    if port == 0 || token.len() < 16 {
        return;
    }
    let (events, _) = broadcast::channel::<Arc<str>>(64);
    for name in EVENTS {
        let events = events.clone();
        app.listen_any(name, move |event| {
            let message = format!(r#"{{"event":"{name}","payload":{}}}"#, event.payload());
            let _ = events.send(message.into());
        });
    }
    let ctx = Ctx {
        app: app.clone(),
        token: token.into(),
        port,
        events,
    };
    answer_discovery(port);
    tauri::async_runtime::spawn(async move {
        let router = Router::new()
            .route("/", get(index))
            .route("/api/events", get(events_stream))
            .route("/api/hello", get(hello))
            .route("/api/pair", post(pair))
            .route("/api/{command}", post(invoke))
            .route("/party", get(party_page))
            .route("/party/app.js", get(party_script))
            .route("/party/api/state", get(party_state))
            .route("/party/api/search", get(party_search))
            .route("/party/api/add", post(party_add))
            .route("/app/info", get(app_info))
            .route("/app/nota-mobile.apk", get(app_download))
            .route("/{*path}", get(asset))
            .with_state(ctx);
        match tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(listener) => {
                if let Err(err) = axum::serve(listener, router).await {
                    eprintln!("[nota] пульт зупинився: {err}");
                }
            }
            Err(err) => eprintln!("[nota] пульт не запустився на порту {port}: {err}"),
        }
    });
}

pub fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn cookie_ok(ctx: &Ctx, headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .any(|value| same(value, &ctx.token))
}

fn denied() -> Response {
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'>\
        <body style='font:16px system-ui;background:#141218;color:#e6e0e9;display:grid;place-items:center;height:90vh;text-align:center'>\
        <div><h2>Nota</h2><p>{}<br>{}</p></div>",
        tr("Відскануй QR-код у Nota на ПК:"),
        tr("кнопка «Пульт з телефона» вгорі.")
    );
    (StatusCode::UNAUTHORIZED, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

async fn index(State(ctx): State<Ctx>, Query(query): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    if let Some(token) = query.get("t") {
        if !same(token, &ctx.token) {
            return denied();
        }
        let cookie = format!("{COOKIE}={}; Max-Age=31536000; Path=/; HttpOnly; SameSite=Strict", ctx.token);
        let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, "/")]).into_response();
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
        return response;
    }
    if !cookie_ok(&ctx, &headers) {
        return denied();
    }
    let Some(page) = ctx.app.asset_resolver().get("index.html".into()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let html = String::from_utf8_lossy(page.bytes()).replacen(
        r#"<script src="theme.js"></script>"#,
        r#"<script src="remote.js"></script><script src="theme.js"></script>"#,
        1,
    );
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        html,
    )
        .into_response()
}

async fn asset(State(ctx): State<Ctx>, Path(path): Path<String>, headers: HeaderMap) -> Response {
    if !cookie_ok(&ctx, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match ctx.app.asset_resolver().get(path) {
        Some(file) => {
            let mime = HeaderValue::from_str(file.mime_type()).unwrap_or(HeaderValue::from_static("application/octet-stream"));
            (
                [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))],
                file.bytes().to_vec(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn invoke(State(ctx): State<Ctx>, Path(command): Path<String>, headers: HeaderMap, body: Option<Json<Value>>) -> Response {
    if !cookie_ok(&ctx, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let args = body.map(|Json(value)| value).unwrap_or(Value::Null);
    match crate::remote_invoke(&ctx.app, &command, args).await {
        Ok(data) => Json(json!({ "data": data })).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response(),
    }
}

async fn hello(State(ctx): State<Ctx>) -> Response {
    Json(hello_json(ctx.port)).into_response()
}

async fn pair(State(ctx): State<Ctx>, body: Option<Json<Value>>) -> Response {
    let name: String = body
        .as_ref()
        .and_then(|Json(v)| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(tr("Телефон"))
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    let id = PAIR_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    {
        let mut slot = PAIRING.lock().unwrap();
        if slot.is_some() {
            return (StatusCode::CONFLICT, Json(json!({ "error": tr("ПК уже чекає на підтвердження іншого телефона") }))).into_response();
        }
        *slot = Some(Pending { id, reply: tx });
    }
    crate::show_main_window(&ctx.app);
    let _ = ctx.app.emit("pair-request", json!({ "id": id, "name": name }));
    let allowed = tokio::time::timeout(PAIR_WAIT, rx).await.ok().and_then(Result::ok);
    if allowed.is_none() {
        PAIRING.lock().unwrap().take_if(|p| p.id == id);
    }
    let _ = ctx.app.emit("pair-done", json!({ "id": id }));
    match allowed {
        Some(true) => Json(json!({ "data": { "token": &*ctx.token, "name": pc_name() } })).into_response(),
        Some(false) => (StatusCode::FORBIDDEN, Json(json!({ "error": tr("На ПК не дозволили") }))).into_response(),
        None => (StatusCode::REQUEST_TIMEOUT, Json(json!({ "error": tr("На ПК ніхто не відповів") }))).into_response(),
    }
}

async fn events_stream(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    if !cookie_ok(&ctx, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Sse::new(updates(ctx.events.subscribe())).keep_alive(KeepAlive::default()).into_response()
}

fn updates(rx: broadcast::Receiver<Arc<str>>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(message) => return Some((Ok(Event::default().data(&*message)), rx)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

pub fn qr_svg(url: &str) -> Option<String> {
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    Some(
        code.render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .quiet_zone(true)
            .dark_color(qrcode::render::svg::Color("#000000"))
            .light_color(qrcode::render::svg::Color("#ffffff"))
            .build(),
    )
}

static PARTY: Mutex<Option<String>> = Mutex::new(None);

pub fn party_start() -> String {
    PARTY.lock().unwrap().get_or_insert_with(|| crate::config::random_token()[..16].to_string()).clone()
}

pub fn party_stop() {
    *PARTY.lock().unwrap() = None;
}

pub fn party_key() -> Option<String> {
    PARTY.lock().unwrap().clone()
}

fn party_ok(query: &HashMap<String, String>) -> bool {
    let party = PARTY.lock().unwrap();
    matches!((party.as_deref(), query.get("k")), (Some(key), Some(given)) if same(given, key))
}

async fn party_page(Query(query): Query<HashMap<String, String>>) -> Response {
    if !party_ok(&query) {
        let page = "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'>\
            <body style='font:16px system-ui;background:#141218;color:#e6e0e9;display:grid;place-items:center;height:90vh;text-align:center'>\
            <p>Вечірку завершено або посилання застаріло.<br>Попроси господаря показати новий QR-код.</p>";
        return (StatusCode::FORBIDDEN, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response();
    }
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")),
            (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP)),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        ],
        include_str!("../ui/party.html"),
    )
        .into_response()
}

async fn party_script() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], include_str!("../ui/party.js")).into_response()
}

async fn party_state(State(ctx): State<Ctx>, Query(query): Query<HashMap<String, String>>) -> Response {
    if !party_ok(&query) {
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(crate::party_state(&ctx.app)).into_response()
}

async fn party_search(State(ctx): State<Ctx>, Query(query): Query<HashMap<String, String>>) -> Response {
    if !party_ok(&query) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let text = query.get("q").map(|q| q.trim()).unwrap_or_default();
    if text.is_empty() || text.len() > 200 {
        return Json(json!({ "tracks": [] })).into_response();
    }
    match crate::remote_invoke(&ctx.app, "yt", json!({ "method": "search", "args": [text] })).await {
        Ok(data) => {
            let tracks: Vec<Value> = data.get("tracks").and_then(Value::as_array).map(|t| t.iter().take(15).cloned().collect()).unwrap_or_default();
            Json(json!({ "tracks": tracks })).into_response()
        }
        Err(error) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": error }))).into_response(),
    }
}

async fn party_add(State(ctx): State<Ctx>, Query(query): Query<HashMap<String, String>>, body: Option<Json<Value>>) -> Response {
    if !party_ok(&query) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(Json(track)) = body else { return StatusCode::BAD_REQUEST.into_response() };
    match crate::party_add(&ctx.app, track) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response(),
    }
}

fn apk_path() -> Option<std::path::PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join("Nota-mobile.apk");
    path.is_file().then_some(path)
}

static APK_CRC: Mutex<Option<((u64, std::time::SystemTime), u32)>> = Mutex::new(None);

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *entry = c;
    }
    !data.iter().fold(!0u32, |c, &b| table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8))
}

async fn app_info(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    if !cookie_ok(&ctx, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(path) = apk_path() else { return Json(json!({ "available": false })).into_response() };
    let result = tokio::task::spawn_blocking(move || -> Option<(u64, u32)> {
        let meta = std::fs::metadata(&path).ok()?;
        let key = (meta.len(), meta.modified().ok()?);
        if let Some((cached, crc)) = *APK_CRC.lock().unwrap() {
            if cached == key {
                return Some((key.0, crc));
            }
        }
        let crc = crc32(&std::fs::read(&path).ok()?);
        *APK_CRC.lock().unwrap() = Some((key, crc));
        Some((key.0, crc))
    })
    .await
    .ok()
    .flatten();
    match result {
        Some((size, crc)) => Json(json!({ "available": true, "size": size, "crc": crc })).into_response(),
        None => Json(json!({ "available": false })).into_response(),
    }
}

async fn app_download(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    if !cookie_ok(&ctx, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(path) = apk_path() else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(&path).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, "application/vnd.android.package-archive")], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn crc32_matches_zlib() {
        assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926);
    }
}
