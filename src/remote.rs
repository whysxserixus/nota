use axum::{
    extract::{ConnectInfo, Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::{
    future::{select, Either},
    stream::{self, Stream},
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    convert::Infallible,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    pin::pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};
use crate::config::{random_bytes, random_token, RemoteDevice};
use crate::i18n::{tr, trf};
use crate::Locked;
use tauri::{AppHandle, Emitter, Listener, Manager};
use tokio::sync::{broadcast, watch};

const EVENTS: [&str; 10] =
    ["player-state", "queue", "lyrics", "account", "language", "playback-error", "sleep-timer", "service", "spotify-error", "spotify-premium"];
const DISCOVER: &[u8] = b"NOTA?";
const PAIR_WAIT: Duration = Duration::from_secs(60);
const PAIR_GAP: Duration = Duration::from_secs(10);
const INVITE_TTL: Duration = Duration::from_secs(10 * 60);
const COOKIE: &str = "nota_remote";
const COOKIE_AGE: u32 = 90 * 24 * 3600;
const CSP: &str = "default-src 'self'; img-src 'self' https: data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'";
const SEARCH_GAP: Duration = Duration::from_secs(2);
const ADD_GAP: Duration = Duration::from_secs(5);
const GUEST_TRACKS: u32 = 10;

#[derive(Clone)]
struct Ctx {
    app: AppHandle,
    port: u16,
    events: broadcast::Sender<Arc<str>>,
}

// ─── devices ───

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn device_id(app: &AppHandle, key: &str) -> Option<String> {
    if key.len() < 16 {
        return None;
    }
    let hash = crate::config::key_hash(key);
    let shared = app.state::<crate::Shared>();
    let cfg = shared.config.locked();
    cfg.remote_devices.iter().find(|d| same(&d.hash, &hash)).map(|d| d.id.clone())
}

fn add_device(app: &AppHandle, name: String) -> String {
    let key = random_token();
    {
        let shared = app.state::<crate::Shared>();
        let mut cfg = shared.config.locked();
        cfg.remote_devices.push(RemoteDevice::new(name, &key));
        crate::config::save(app, &cfg);
    }
    let _ = app.emit_to("main", "remote-devices", ());
    key
}

/// Revocation counter: open SSE streams check whether their device is still in the list.
static REVOKED: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::channel(0).0);

pub fn devices(app: &AppHandle) -> Value {
    let shared = app.state::<crate::Shared>();
    let cfg = shared.config.locked();
    cfg.remote_devices.iter().map(|d| json!({ "id": d.id, "name": d.name, "added": d.added })).collect()
}

/// `None` – disconnect all devices.
pub fn forget(app: &AppHandle, id: Option<&str>) {
    {
        let shared = app.state::<crate::Shared>();
        let mut cfg = shared.config.locked();
        cfg.remote_devices.retain(|d| id.is_some_and(|id| d.id != id));
        crate::config::save(app, &cfg);
    }
    REVOKED.send_modify(|n| *n += 1);
    let _ = app.emit_to("main", "remote-devices", ());
}

struct Invite {
    key: String,
    until: Instant,
}

static INVITE: Mutex<Option<Invite>> = Mutex::new(None);

/// One-time key for the QR code: lives for 10 minutes, a new QR cancels the previous one.
pub fn invite() -> String {
    let key = random_token();
    *INVITE.locked() = Some(Invite { key: key.clone(), until: Instant::now() + INVITE_TTL });
    key
}

fn take_invite(given: &str) -> bool {
    INVITE.locked().take_if(|i| Instant::now() < i.until && same(&i.key, given)).is_some()
}

fn clean_name(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string()
}

fn browser_name(headers: &HeaderMap) -> String {
    const PLATFORMS: [(&str, &str); 6] =
        [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Windows", "Windows"), ("Mac OS", "macOS"), ("Linux", "Linux")];
    let agent = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or_default();
    match PLATFORMS.iter().find(|(needle, _)| agent.contains(needle)) {
        Some((_, platform)) => trf("Браузер ({platform})", &[("platform", platform)]),
        None => tr("Браузер").into(),
    }
}

// ─── pairing ───

struct Pending {
    id: u64,
    ticket: String,
    ip: IpAddr,
    name: String,
    code: String,
    decision: watch::Sender<Option<bool>>,
}

/// Shows on the PC the request waiting for a decision; the main window's page repeats this as soon
/// as it loads.
pub fn show_pairing(app: &AppHandle) {
    // The event is sent without the lock: `emit` waits for the main thread, and that may be
    // waiting for `PAIRING`.
    let request = PAIRING.locked()
        .as_ref()
        .filter(|p| p.decision.borrow().is_none())
        .map(|p| json!({ "id": p.id, "name": p.name, "code": p.code }));
    if let Some(request) = request {
        let _ = app.emit("pair-request", request);
    }
}

static PAIRING: Mutex<Option<Pending>> = Mutex::new(None);
static PAIR_ID: AtomicU64 = AtomicU64::new(1);
static PAIR_TRIES: LazyLock<Mutex<HashMap<IpAddr, Instant>>> = LazyLock::new(Mutex::default);

pub fn answer(id: u64, allow: bool) {
    if let Some(pending) = PAIRING.locked().as_ref().filter(|p| p.id == id) {
        pending.decision.send_replace(Some(allow));
    }
}

fn pair_allowed(ip: IpAddr) -> bool {
    let mut tries = PAIR_TRIES.locked();
    let now = Instant::now();
    tries.retain(|_, at| now.duration_since(*at) < PAIR_GAP);
    tries.insert(ip, now).is_none()
}

/// A pairing request does not steal the focus: a hidden window appears minimised, its taskbar button
/// flashes.
fn attention(app: &AppHandle) {
    let Some(main) = app.get_webview_window("main") else { return };
    crate::page::wake(app);
    if !main.is_visible().unwrap_or(false) {
        #[cfg(windows)]
        if let Ok(hwnd) = main.hwnd() {
            use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE}};
            let _ = unsafe { ShowWindow(HWND(hwnd.0), SW_SHOWMINNOACTIVE) };
        }
        #[cfg(not(windows))]
        show_window(&main);
    }
    let _ = main.request_user_attention(Some(tauri::UserAttentionType::Informational));
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| tr("ПК").into())
}

fn hello_json(port: u16) -> Value {
    json!({ "app": "nota", "name": pc_name(), "port": port })
}

/// A debug build with `NOTA_LOOPBACK` listens only to this PC: checks need neither the network nor a firewall
/// permission.
fn listen_ip() -> Ipv4Addr {
    #[cfg(debug_assertions)]
    if std::env::var_os("NOTA_LOOPBACK").is_some() {
        return Ipv4Addr::LOCALHOST;
    }
    Ipv4Addr::UNSPECIFIED
}

fn answer_discovery(port: u16) {
    let Some(udp_port) = port.checked_add(1) else { return };
    std::thread::spawn(move || {
        let socket = match UdpSocket::bind((listen_ip(), udp_port)) {
            Ok(socket) => socket,
            Err(err) => {
                log::warn!("пошук ПК з телефона недоступний на порту {udp_port}: {err}");
                return;
            }
        };
        let reply = hello_json(port).to_string();
        let mut buf = [0u8; 64];
        loop {
            match socket.recv_from(&mut buf) {
                Ok((len, from)) if buf[..len].starts_with(DISCOVER) => {
                    let _ = socket.send_to(reply.as_bytes(), from);
                }
                Ok(_) => {}
                // Windows returns WSAECONNRESET when the previous answer was not delivered
                // (ICMP port unreachable).
                Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => {}
                Err(err) => {
                    log::warn!("пошук ПК з телефона: {err}");
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    });
}

pub fn start(app: &AppHandle, port: u16) {
    if port == 0 {
        return;
    }
    let (events, _) = broadcast::channel::<Arc<str>>(64);
    for name in EVENTS {
        let events = events.clone();
        app.listen_any(name, move |event| {
            let message = format!(r#"{{"event":"{name}","payload":{}}}"#, crate::local::for_remote(event.payload()));
            let _ = events.send(message.into());
        });
    }
    let ctx = Ctx { app: app.clone(), port, events };
    answer_discovery(port);
    tauri::async_runtime::spawn(async move {
        let router = Router::new()
            .route("/", get(index))
            .route("/pair.js", get(pair_script))
            .route("/api/events", get(events_stream))
            .route("/api/hello", get(hello))
            .route("/api/pair", post(pair))
            .route("/api/pair/wait", post(pair_wait))
            .route("/api/{command}", post(invoke))
            .route("/party", get(party_page))
            .route("/party/app.js", get(party_script))
            .route("/party/api/state", get(party_state))
            .route("/party/api/search", get(party_search))
            .route("/party/api/add", post(party_add))
            .route("/cover/{id}", get(local_cover))
            .route("/app/info", get(app_info))
            .route("/app/nota-mobile.apk", get(app_download))
            .route("/{*path}", get(asset))
            .layer(middleware::from_fn(host_guard))
            .with_state(ctx);
        match tokio::net::TcpListener::bind((listen_ip(), port)).await {
            Ok(listener) => {
                if let Err(err) = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await {
                    log::error!("пульт зупинився: {err}");
                }
            }
            Err(err) => log::error!("пульт не запустився на порту {port}: {err}"),
        }
    });
}

/// Protection against DNS rebinding: a foreign site that pointed its domain at this PC's IP has its
/// own name in Host.
fn host_allowed(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<Ipv4Addr>().is_ok()
        || name.strip_prefix('[').and_then(|n| n.strip_suffix(']')).is_some_and(|n| n.parse::<Ipv6Addr>().is_ok())
}

async fn host_guard(request: Request, next: Next) -> Response {
    let host = request.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    if !host_allowed(host) {
        return StatusCode::MISDIRECTED_REQUEST.into_response();
    }
    next.run(request).await
}

// ─── LAN address ───

#[derive(Clone, Debug, PartialEq)]
struct Interface {
    ip: Ipv4Addr,
    /// Ethernet or Wi-Fi by adapter type.
    physical: bool,
    gateway: bool,
    label: String,
}

fn looks_virtual(label: &str) -> bool {
    const MARKS: [&str; 18] = [
        "virtual", "vpn", "vethernet", "hyper-v", "vmware", "virtualbox", "tap-", "wintun", "wireguard", "tailscale", "zerotier",
        "openvpn", "hamachi", "radmin", "docker", "wsl", "loopback", "npcap",
    ];
    let label = label.to_lowercase();
    MARKS.iter().any(|m| label.contains(m))
}

fn score(interface: &Interface) -> i32 {
    i32::from(interface.physical) * 2 + i32::from(interface.gateway) * 4 - i32::from(looks_virtual(&interface.label)) * 8
}

/// Private IPv4 (10/8, 172.16/12, 192.168/16), best first: a physical adapter with a gateway and no signs of
/// a VPN or a virtual machine.
fn rank(mut interfaces: Vec<Interface>) -> Vec<Ipv4Addr> {
    interfaces.retain(|i| i.ip.is_private());
    interfaces.sort_by_key(|i| -score(i));
    let mut out: Vec<Ipv4Addr> = Vec::new();
    for interface in interfaces {
        if !out.contains(&interface.ip) {
            out.push(interface.ip);
        }
    }
    out
}

#[cfg(windows)]
fn interfaces() -> Vec<Interface> {
    use windows::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
        NetworkManagement::{
            IpHelper::{
                GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
                IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    let mut ready = false;
    for _ in 0..3 {
        buf = vec![0; (size as usize).div_ceil(8)];
        let rc = unsafe { GetAdaptersAddresses(u32::from(AF_INET.0), flags, None, Some(buf.as_mut_ptr().cast()), &mut size) };
        if rc == NO_ERROR.0 {
            ready = true;
            break;
        }
        if rc != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    if !ready {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut adapter = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while let Some(a) = unsafe { adapter.as_ref() } {
        adapter = a.Next;
        if a.OperStatus != IfOperStatusUp {
            continue;
        }
        let label = unsafe { format!("{} {}", a.Description.to_string().unwrap_or_default(), a.FriendlyName.to_string().unwrap_or_default()) };
        let physical = matches!(a.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211) && a.PhysicalAddressLength > 0;
        let mut unicast = a.FirstUnicastAddress;
        while let Some(u) = unsafe { unicast.as_ref() } {
            unicast = u.Next;
            let Some(sa) = (unsafe { u.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() }) else { continue };
            if sa.sin_family != AF_INET {
                continue;
            }
            let ip = Ipv4Addr::from(u32::from_be(unsafe { sa.sin_addr.S_un.S_addr }));
            out.push(Interface { ip, physical, gateway: !a.FirstGatewayAddress.is_null(), label: label.clone() });
        }
    }
    out
}

#[cfg(not(windows))]
fn interfaces() -> Vec<Interface> {
    let local = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((Ipv4Addr::new(10, 255, 255, 255), 9)).and_then(|()| s.local_addr()));
    match local.map(|a| a.ip()) {
        Ok(IpAddr::V4(ip)) => vec![Interface { ip, physical: true, gateway: true, label: String::new() }],
        _ => Vec::new(),
    }
}

pub fn lan_addresses() -> Vec<Ipv4Addr> {
    rank(interfaces())
}

pub fn lan_address() -> Option<Ipv4Addr> {
    lan_addresses().into_iter().next()
}

// ─── pages and API ───

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn with_cookie(mut response: Response, key: &str) -> Response {
    let cookie = format!("{COOKIE}={key}; Max-Age={COOKIE_AGE}; Path=/; HttpOnly; SameSite=Strict");
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

/// Device key from the cookie, if the device is still paired.
fn session(ctx: &Ctx, headers: &HeaderMap) -> Option<(String, String)> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .find_map(|key| device_id(&ctx.app, key).map(|id| (key.to_string(), id)))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn denied() -> Response {
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><title>Nota</title>\
        <body data-wait=\"{wait}\" style='font:16px system-ui;background:#141218;color:#e6e0e9;display:grid;place-items:center;height:90vh;text-align:center'>\
        <div><h2>Nota</h2><p>{scan}<br>{where_}</p>\
        <p><button id=pair style='font:inherit;font-weight:600;padding:10px 24px;border:0;border-radius:20px;background:#d0bcff;color:#381e72'>{ask}</button></p>\
        <p id=code style='font-size:44px;font-weight:700;letter-spacing:10px;margin:12px 0'></p><p id=status></p></div>\
        <script src='/pair.js'></script>",
        wait = escape(tr("Перевір, що на ПК той самий код, і натисни там «Дозволити»")),
        scan = escape(tr("Відскануй QR-код у Nota на ПК:")),
        where_ = escape(tr("кнопка «Пульт з телефона» вгорі.")),
        ask = escape(tr("Або попроси доступ з цього браузера")),
    );
    (
        StatusCode::UNAUTHORIZED,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CONTENT_SECURITY_POLICY, CSP), (header::CACHE_CONTROL, "no-cache")],
        page,
    )
        .into_response()
}

async fn pair_script() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], include_str!("../ui/pair.js")).into_response()
}

async fn index(State(ctx): State<Ctx>, Query(query): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    if let Some(given) = query.get("t") {
        let key = if take_invite(given) {
            add_device(&ctx.app, browser_name(&headers))
        } else if device_id(&ctx.app, given).is_some() {
            given.clone()
        } else {
            return denied();
        };
        return with_cookie((StatusCode::SEE_OTHER, [(header::LOCATION, "/")]).into_response(), &key);
    }
    let Some((key, _)) = session(&ctx, &headers) else {
        return denied();
    };
    let Some(page) = ctx.app.asset_resolver().get("index.html".into()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let html = String::from_utf8_lossy(page.bytes()).replacen(
        r#"<script src="theme.js"></script>"#,
        r#"<script src="remote.js"></script><script src="theme.js"></script>"#,
        1,
    );
    let response = (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        html,
    )
        .into_response();
    with_cookie(response, &key)
}

async fn asset(State(ctx): State<Ctx>, Path(path): Path<String>, headers: HeaderMap) -> Response {
    if session(&ctx, &headers).is_none() {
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
    if session(&ctx, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let args = body.map(|Json(value)| value).unwrap_or(Value::Null);
    match crate::remote_invoke(&ctx.app, &command, args).await {
        Ok(data) => ([(header::CONTENT_TYPE, "application/json")], crate::local::for_remote(&json!({ "data": data }).to_string())).into_response(),
        Err(message) => error(StatusCode::BAD_REQUEST, message),
    }
}

/// Cover of a local file. The remote does not see the files themselves or their paths.
async fn local_cover(State(ctx): State<Ctx>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    if session(&ctx, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let found = tauri::async_runtime::spawn_blocking(move || crate::local::cover(&ctx.app, &id)).await.ok().flatten();
    match found {
        Some((mime, body)) => ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "max-age=3600".into())], body).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn hello(State(ctx): State<Ctx>) -> Response {
    Json(hello_json(ctx.port)).into_response()
}

/// Step 1: the PC shows a request with a code, the phone gets the same code and a ticket
/// for step 2.
async fn pair(State(ctx): State<Ctx>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Option<Json<Value>>) -> Response {
    let ip = peer.ip();
    if !pair_allowed(ip) {
        return error(StatusCode::TOO_MANY_REQUESTS, tr("Забагато спроб – зачекай кілька секунд"));
    }
    let name = body
        .as_ref()
        .and_then(|Json(v)| v.get("name"))
        .and_then(Value::as_str)
        .map(clean_name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| browser_name(&headers));
    let id = PAIR_ID.fetch_add(1, Ordering::Relaxed);
    let ticket = random_token();
    let code = format!("{:04}", u32::from_le_bytes(random_bytes::<4>()) % 10_000);
    {
        let mut slot = PAIRING.locked();
        if slot.is_some() {
            return error(StatusCode::CONFLICT, tr("ПК уже чекає на підтвердження іншого телефона"));
        }
        *slot = Some(Pending { id, ticket: ticket.clone(), ip, name, code: code.clone(), decision: watch::channel(None).0 });
    }
    let app = ctx.app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PAIR_WAIT).await;
        if PAIRING.locked().take_if(|p| p.id == id).is_some() {
            let _ = app.emit("pair-done", json!({ "id": id }));
        }
    });
    attention(&ctx.app);
    show_pairing(&ctx.app);
    Json(json!({ "data": { "ticket": ticket, "code": code } })).into_response()
}

/// Step 2: waits for the decision on the PC and returns a new device key (both in JSON and in a
/// cookie for the browser).
async fn pair_wait(State(ctx): State<Ctx>, ConnectInfo(peer): ConnectInfo<SocketAddr>, body: Option<Json<Value>>) -> Response {
    let ticket = body.as_ref().and_then(|Json(v)| v.get("ticket")).and_then(Value::as_str).unwrap_or_default();
    let found = PAIRING.locked()
        .as_ref()
        .filter(|p| p.ip == peer.ip() && same(&p.ticket, ticket))
        .map(|p| (p.id, p.name.clone(), p.decision.subscribe()));
    let Some((id, name, mut decision)) = found else {
        return error(StatusCode::GONE, tr("Запит на підключення застарів – спробуй ще раз"));
    };
    let decided = tokio::time::timeout(PAIR_WAIT, decision.wait_for(Option::is_some)).await.ok().and_then(Result::ok).and_then(|v| *v);
    if PAIRING.locked().take_if(|p| p.id == id).is_some() {
        let _ = ctx.app.emit("pair-done", json!({ "id": id }));
    }
    match decided {
        Some(true) => {
            let key = add_device(&ctx.app, name);
            with_cookie(Json(json!({ "data": { "token": key, "name": pc_name() } })).into_response(), &key)
        }
        Some(false) => error(StatusCode::FORBIDDEN, tr("На ПК не дозволили")),
        None => error(StatusCode::REQUEST_TIMEOUT, tr("На ПК ніхто не відповів")),
    }
}

async fn events_stream(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    let Some((_, device)) = session(&ctx, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // Heartbeat every 3 s: the client keeps a short readTimeout and thus catches a "dead" PC
    // within seconds.
    Sse::new(updates(ctx.app.clone(), device, ctx.events.subscribe()))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(3)))
        .into_response()
}

/// Events for the remote; the stream closes as soon as the device is disconnected on the
/// PC.
fn updates(app: AppHandle, device: String, rx: broadcast::Receiver<Arc<str>>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((rx, REVOKED.subscribe()), move |(mut rx, mut revoked)| {
        let app = app.clone();
        let device = device.clone();
        async move {
            loop {
                let next = match select(pin!(rx.recv()), pin!(revoked.changed())).await {
                    Either::Left((message, _)) => Either::Left(message),
                    Either::Right((changed, _)) => Either::Right(changed.is_ok()),
                };
                match next {
                    Either::Left(Ok(message)) => return Some((Ok(Event::default().data(&*message)), (rx, revoked))),
                    Either::Left(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                    Either::Left(Err(broadcast::error::RecvError::Closed)) => return None,
                    Either::Right(true) if device_id_known(&app, &device) => continue,
                    Either::Right(_) => return None,
                }
            }
        }
    })
}

fn device_id_known(app: &AppHandle, id: &str) -> bool {
    let shared = app.state::<crate::Shared>();
    let cfg = shared.config.locked();
    cfg.remote_devices.iter().any(|d| d.id == id)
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

// ─── party ───

struct Party {
    key: String,
    guests: HashMap<IpAddr, Guest>,
}

#[derive(Default)]
struct Guest {
    searched: Option<Instant>,
    added_at: Option<Instant>,
    added: u32,
}

enum GuestAction {
    Search,
    Add,
}

static PARTY: Mutex<Option<Party>> = Mutex::new(None);

pub fn party_start() -> String {
    PARTY.locked().get_or_insert_with(|| Party { key: random_token(), guests: HashMap::new() }).key.clone()
}

pub fn party_stop() {
    *PARTY.locked() = None;
}

pub fn party_key() -> Option<String> {
    PARTY.locked().as_ref().map(|p| p.key.clone())
}

fn party_ok(query: &HashMap<String, String>) -> bool {
    let party = PARTY.locked();
    matches!((party.as_ref(), query.get("k")), (Some(party), Some(given)) if same(given, &party.key))
}

/// Guest limits: a search no more than once per 2 s, a song once per 5 s and no more than 10
/// per party.
fn party_guest(query: &HashMap<String, String>, ip: IpAddr, action: GuestAction) -> Result<(), Response> {
    let mut party = PARTY.locked();
    let Some(party) = party.as_mut().filter(|p| query.get("k").is_some_and(|given| same(given, &p.key))) else {
        return Err(StatusCode::FORBIDDEN.into_response());
    };
    let guest = party.guests.entry(ip).or_default();
    let now = Instant::now();
    let recent = |at: Option<Instant>, gap: Duration| at.is_some_and(|at| now.duration_since(at) < gap);
    let busy = || error(StatusCode::TOO_MANY_REQUESTS, tr("Забагато запитів – зачекай кілька секунд"));
    match action {
        GuestAction::Search if recent(guest.searched, SEARCH_GAP) => return Err(busy()),
        GuestAction::Search => guest.searched = Some(now),
        GuestAction::Add if guest.added >= GUEST_TRACKS => {
            return Err(error(StatusCode::TOO_MANY_REQUESTS, trf("Один гість може додати до {count} пісень", &[("count", &GUEST_TRACKS)])));
        }
        GuestAction::Add if recent(guest.added_at, ADD_GAP) => return Err(busy()),
        GuestAction::Add => {
            guest.added_at = Some(now);
            guest.added += 1;
        }
    }
    Ok(())
}

fn party_refund(ip: IpAddr) {
    if let Some(guest) = PARTY.locked().as_mut().and_then(|p| p.guests.get_mut(&ip)) {
        guest.added = guest.added.saturating_sub(1);
    }
}

async fn party_page(Query(query): Query<HashMap<String, String>>) -> Response {
    if !party_ok(&query) {
        let page = format!(
            "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'>\
            <body style='font:16px system-ui;background:#141218;color:#e6e0e9;display:grid;place-items:center;height:90vh;text-align:center'>\
            <p>{}<br>{}</p>",
            escape(tr("Вечірку завершено або посилання застаріло.")),
            escape(tr("Попроси господаря показати новий QR-код."))
        );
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

async fn party_search(State(ctx): State<Ctx>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Query(query): Query<HashMap<String, String>>) -> Response {
    if let Err(response) = party_guest(&query, peer.ip(), GuestAction::Search) {
        return response;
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
        Err(message) => error(StatusCode::BAD_GATEWAY, message),
    }
}

async fn party_add(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(query): Query<HashMap<String, String>>,
    body: Option<Json<Value>>,
) -> Response {
    let Some(Json(track)) = body else { return StatusCode::BAD_REQUEST.into_response() };
    if let Err(response) = party_guest(&query, peer.ip(), GuestAction::Add) {
        return response;
    }
    match crate::party_add(&ctx.app, track) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(message) => {
            party_refund(peer.ip());
            error(StatusCode::BAD_REQUEST, message)
        }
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
    if session(&ctx, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(path) = apk_path() else { return Json(json!({ "available": false })).into_response() };
    let result = tokio::task::spawn_blocking(move || -> Option<(u64, u32)> {
        let meta = std::fs::metadata(&path).ok()?;
        let key = (meta.len(), meta.modified().ok()?);
        if let Some((cached, crc)) = *APK_CRC.locked() {
            if cached == key {
                return Some((key.0, crc));
            }
        }
        let crc = crc32(&std::fs::read(&path).ok()?);
        *APK_CRC.locked() = Some((key, crc));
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
    if session(&ctx, &headers).is_none() {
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
    use super::*;

    #[test]
    fn crc32_matches_zlib() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn host_must_be_an_address() {
        assert!(host_allowed("192.168.1.5:7710"));
        assert!(host_allowed("192.168.1.5"));
        assert!(host_allowed("localhost:7710"));
        assert!(host_allowed("[::1]:7710"));
        assert!(host_allowed("[fe80::1]"));
        assert!(!host_allowed("evil.example:7710"));
        assert!(!host_allowed("192.168.1.5.nip.io:7710"));
        assert!(!host_allowed(""));
        assert!(!host_allowed(":7710"));
    }

    fn iface(ip: [u8; 4], physical: bool, gateway: bool, label: &str) -> Interface {
        Interface { ip: Ipv4Addr::from(ip), physical, gateway, label: label.into() }
    }

    #[test]
    fn lan_prefers_physical_adapter_over_vpn() {
        let ranked = rank(vec![
            iface([100, 64, 0, 7], false, false, "Tailscale Tunnel"),
            iface([10, 8, 0, 2], false, true, "WireGuard Tunnel"),
            iface([172, 20, 64, 1], true, false, "Hyper-V Virtual Ethernet Adapter vEthernet (WSL)"),
            iface([192, 168, 137, 1], true, false, "Microsoft Wi-Fi Direct Virtual Adapter"),
            iface([192, 168, 1, 23], true, true, "Intel(R) Wi-Fi 6 AX201 Wi-Fi"),
            iface([8, 8, 4, 4], true, true, "Public"),
        ]);
        assert_eq!(ranked.first(), Some(&Ipv4Addr::new(192, 168, 1, 23)));
        assert!(!ranked.contains(&Ipv4Addr::new(100, 64, 0, 7)));
        assert!(!ranked.contains(&Ipv4Addr::new(8, 8, 4, 4)));
        assert_eq!(ranked.len(), 4);
    }
}
