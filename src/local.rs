//! Local files: the index of the user's folders (`local.json`), tags, the `notalocal` protocol and the
//! hidden `local` window that plays these files. The window has the same `inject.js` as the engine
//! (volume, equaliser, effects, spectrum, crossfade, state reports), only instead of the YouTube Music
//! page there is a player from `local_player.js`. The engine page has no access to the files: the protocol
//! checks which window is asking.

use crate::*;
use lofty::{
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, TaggedFile, TaggedFileExt},
    picture::PictureType,
    prelude::Accessor,
    probe::Probe,
    tag::ItemKey,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{atomic::AtomicUsize, Arc},
    thread,
};
use tauri::{
    http::{header, Request, Response, StatusCode},
    UriSchemeContext, UriSchemeResponder,
};

pub(crate) const SCHEME: &str = "notalocal";
pub(crate) const WINDOW: &str = "local";
#[cfg(windows)]
const ORIGIN: &str = "http://notalocal.localhost";
#[cfg(not(windows))]
const ORIGIN: &str = "notalocal://localhost";
const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Nota</title><div id=movie_player><video></video></div>";
const PAGE_CSP: &str = "default-src 'none'; media-src 'self'; img-src 'self'; connect-src ipc: http://ipc.localhost";
/// The protocol response is held in memory as a whole, so a file is served in chunks: the player
/// asks for the rest itself.
const CHUNK: u64 = 1 << 20;
const WORKERS: usize = 4;
const LYRICS_LIMIT: u64 = 1 << 20;
/// The page reports at least once every 3 s: a longer silence means it is absent, loading
/// or crashed.
const STALE: Duration = Duration::from_secs(10);
const OPEN_AGAIN: Duration = Duration::from_secs(5);
/// After another source plays this long, the files window is closed so as not to keep its
/// renderer.
const UNUSED: Duration = Duration::from_secs(3 * 60);

const TYPES: [(&str, &str); 8] = [
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("wav", "audio/wav"),
];

fn mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    TYPES.iter().find(|(known, _)| *known == ext).map(|(_, mime)| *mime)
}

// ─── index ───

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Entry {
    path: String,
    size: u64,
    modified: u64,
    title: String,
    artist: String,
    album: String,
    disc: u32,
    number: u32,
    duration: f64,
    cover: bool,
}

/// `loc-` and 16 hexadecimal digits from the path: the same file has the same id after a rescan.
fn id_of(path: &str) -> String {
    let hash = Sha256::digest(path.as_bytes());
    let hex: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}{hex}", playback::LOCAL_PREFIX)
}

pub(crate) fn cover_url(id: &str) -> String {
    format!("{ORIGIN}/cover/{id}")
}

/// For the remote: it takes covers of local files from the remote server (`/cover/<id>`).
pub(crate) fn for_remote(json: &str) -> String {
    json.replace(ORIGIN, "")
}

impl Entry {
    fn track(&self) -> Track {
        let id = id_of(&self.path);
        let named = |name: &str| playback::Ref { name: name.into(), id: String::new() };
        Track {
            cover: if self.cover { cover_url(&id) } else { String::new() },
            video_id: id,
            title: self.title.clone(),
            artist: self.artist.clone(),
            artists: if self.artist.is_empty() { Vec::new() } else { vec![named(&self.artist)] },
            album: (!self.album.is_empty()).then(|| named(&self.album)),
            duration: self.duration,
            explicit: false,
            isrc: String::new(),
            source: playback::Source::Local,
        }
    }

    fn matches(&self, words: &[String]) -> bool {
        let text = format!("{} {} {}", self.title, self.artist, self.album).to_lowercase();
        words.iter().all(|word| text.contains(word))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    folders: Vec<String>,
    files: Vec<Entry>,
}

#[derive(Default)]
struct Index {
    folders: Vec<String>,
    files: Vec<Entry>,
    by_id: HashMap<String, usize>,
}

fn under(path: &str, folder: &str) -> bool {
    Path::new(path).starts_with(folder)
}

impl Index {
    /// Only files from the listed folders, without repeats, in the order "artist – album –
    /// number – title".
    fn new(folders: Vec<String>, mut files: Vec<Entry>) -> Self {
        let mut seen = HashSet::new();
        files.retain(|f| folders.iter().any(|folder| under(&f.path, folder)) && seen.insert(f.path.clone()));
        files.sort_by_cached_key(|f| (f.artist.to_lowercase(), f.album.to_lowercase(), f.disc, f.number, f.title.to_lowercase()));
        let by_id = files.iter().enumerate().map(|(i, f)| (id_of(&f.path), i)).collect();
        Self { folders, files, by_id }
    }

    fn get(&self, id: &str) -> Option<&Entry> {
        self.by_id.get(id).map(|&i| &self.files[i])
    }

    fn search(&self, query: &str) -> Vec<&Entry> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        self.files.iter().filter(|f| f.matches(&words)).collect()
    }
}

#[derive(Default)]
struct Scan {
    running: bool,
    /// Another scan was requested while scanning (a folder was added).
    again: bool,
    done: usize,
    found: usize,
    failed: usize,
    shown: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Local {
    file: Option<PathBuf>,
    index: Mutex<Arc<Index>>,
    scan: Mutex<Scan>,
    /// Last report of the page in the `local` window.
    seen: Mutex<Option<Instant>>,
    opened: Mutex<Option<Instant>>,
    unused: Mutex<Option<Instant>>,
}

impl Local {
    pub(crate) fn load(file: Option<PathBuf>) -> Self {
        let saved = file.as_deref().and_then(|path| match serde_json::from_str::<Saved>(&fs::read_to_string(path).ok()?) {
            Ok(saved) => Some(saved),
            Err(err) => {
                log::warn!("local.json пошкоджений: {err}");
                files::set_aside(path);
                None
            }
        });
        let saved = saved.unwrap_or_default();
        Self { file, index: Mutex::new(Arc::new(Index::new(saved.folders, saved.files))), ..Default::default() }
    }

    /// Changes the index under a lock (scanning and the folder list do not overwrite each other)
    /// and writes it to disk.
    fn change(&self, change: impl FnOnce(&Index) -> Index) {
        let mut slot = self.index.locked();
        let next = Arc::new(change(&slot));
        *slot = next.clone();
        let Some(file) = &self.file else { return };
        let saved = Saved { folders: next.folders.clone(), files: next.files.clone() };
        let result = serde_json::to_string(&saved).map_err(std::io::Error::other).and_then(|raw| files::write_atomic(file, raw));
        if let Err(err) = result {
            log::error!("не вдалося зберегти local.json: {err}");
        }
    }
}

/// The only entrance to the index for commands, the protocol and lyrics. A mode without local
/// files closes them here with one line (`None`): other content must not be combined with
/// Spotify.
fn library(app: &AppHandle) -> Option<Arc<Index>> {
    if service::is_spotify(&app.state::<Shared>()) {
        return None;
    }
    Some(app.state::<Local>().index.locked().clone())
}

fn open_library(app: &AppHandle) -> Result<Arc<Index>, String> {
    library(app).ok_or_else(|| tr("Локальні файли зараз недоступні").to_string())
}

// ─── scanning ───

struct Found {
    path: String,
    size: u64,
    modified: u64,
}

/// Audio files of a folder with its subfolders. Links and mount points are not followed: they can
/// loop.
fn walk(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                log::warn!("локальні файли: не читається {}: {err}", dir.display());
                continue;
            }
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() && mime(&path).is_some() {
                let Ok(meta) = entry.metadata() else { continue };
                let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
                let Ok(path) = path.into_os_string().into_string() else { continue };
                out.push(Found { path, size: meta.len(), modified });
            }
        }
    }
    out
}

fn parse(path: &Path, mut options: ParseOptions) -> Result<TaggedFile, String> {
    let options = options.parsing_mode(ParsingMode::Relaxed);
    let probe = Probe::open(path).map_err(|err| err.to_string())?.options(options).guess_file_type().map_err(|err| err.to_string())?;
    probe.read().map_err(|err| err.to_string())
}

fn read_entry(found: &Found) -> Result<Entry, String> {
    let path = Path::new(&found.path);
    // Broken tags are no reason to lose a file that plays: then only the audio properties
    // are taken.
    let file = parse(path, ParseOptions::new()).or_else(|_| parse(path, ParseOptions::new().read_tags(false)))?;
    let duration = file.properties().duration().as_secs_f64();
    if duration <= 0.0 {
        return Err("немає звуку".into());
    }
    let tags = file.tags();
    let text = |key: ItemKey| tags.iter().filter_map(|t| t.get_string(key)).map(str::trim).find(|s| !s.is_empty()).map(str::to_string);
    let stem = || path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    Ok(Entry {
        path: found.path.clone(),
        size: found.size,
        modified: found.modified,
        title: text(ItemKey::TrackTitle).unwrap_or_else(stem),
        artist: text(ItemKey::TrackArtist).or_else(|| text(ItemKey::AlbumArtist)).unwrap_or_default(),
        album: text(ItemKey::AlbumTitle).unwrap_or_default(),
        disc: tags.iter().find_map(|t| t.disk()).unwrap_or(0),
        number: tags.iter().find_map(|t| t.track()).unwrap_or(0),
        duration,
        cover: tags.iter().any(|t| !t.pictures().is_empty()),
    })
}

/// Walks the folders and reads the tags of new and changed files; unchanged ones are taken from the
/// old index. A folder that is absent now (disk disconnected) does not lose its files.
/// `progress(done, total, unread)`.
fn collect(folders: &[String], old: &Index, progress: &(dyn Fn(usize, usize, usize) + Sync)) -> Vec<Entry> {
    let known: HashMap<&str, &Entry> = old.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut ready = Vec::new();
    let mut todo = Vec::new();
    for folder in folders {
        let root = Path::new(folder);
        let found = walk(root);
        if !root.is_dir() {
            ready.extend(old.files.iter().filter(|f| under(&f.path, folder)).cloned());
            continue;
        }
        for file in found {
            match known.get(file.path.as_str()) {
                Some(entry) if entry.size == file.size && entry.modified == file.modified => ready.push((*entry).clone()),
                _ => todo.push(file),
            }
        }
    }
    let (next, done, failed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    progress(0, todo.len(), 0);
    let work = || {
        let mut out = Vec::new();
        while let Some(file) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
            match read_entry(file) {
                Ok(entry) => out.push(entry),
                Err(err) => {
                    failed.fetch_add(1, Ordering::Relaxed);
                    log::warn!("локальні файли: пропускаю {}: {err}", file.path);
                }
            }
            progress(done.fetch_add(1, Ordering::Relaxed) + 1, todo.len(), failed.load(Ordering::Relaxed));
        }
        out
    };
    let parsed: Vec<Entry> = thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(todo.len())).map(|_| scope.spawn(work)).collect();
        workers.into_iter().filter_map(|worker| worker.join().ok()).flatten().collect()
    });
    ready.extend(parsed);
    ready
}

fn emit_status(app: &AppHandle) {
    let _ = app.emit_to("main", "local", scan_view(app));
}

fn scan_view(app: &AppHandle) -> Value {
    let local = app.state::<Local>();
    let total = local.index.locked().files.len();
    let scan = local.scan.locked();
    serde_json::json!({ "scanning": scan.running, "done": scan.done, "found": scan.found, "failed": scan.failed, "total": total })
}

/// Scans in a separate thread; a request during a scan means one more round after it.
fn scan(app: &AppHandle) {
    {
        let local = app.state::<Local>();
        let mut scan = local.scan.locked();
        if scan.running {
            scan.again = true;
            return;
        }
        *scan = Scan { running: true, ..Default::default() };
    }
    emit_status(app);
    let app = app.clone();
    thread::spawn(move || {
        let local = app.state::<Local>();
        loop {
            let old = local.index.locked().clone();
            let progress = |done: usize, found: usize, failed: usize| {
                {
                    let mut scan = local.scan.locked();
                    (scan.done, scan.found, scan.failed) = (scan.done.max(done), found, failed);
                    if scan.shown.is_some_and(|at| at.elapsed() < Duration::from_millis(250)) {
                        return;
                    }
                    scan.shown = Some(Instant::now());
                }
                emit_status(&app);
            };
            let files = collect(&old.folders, &old, &progress);
            local.change(|now| Index::new(now.folders.clone(), files));
            let mut scan = local.scan.locked();
            if !std::mem::take(&mut scan.again) {
                scan.running = false;
                log::info!("локальні файли: прочитано {} нових чи змінених, не вдалося {}", scan.found - scan.failed, scan.failed);
                break;
            }
            *scan = Scan { running: true, ..Default::default() };
        }
        emit_status(&app);
    });
}

// ─── protocol ───

/// Bounds of the response (inclusive); `None` – the range is outside the file. Without a header or with an
/// unclear one – from the beginning.
fn range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let last = len.checked_sub(1)?;
    let bounds = header.and_then(|h| h.strip_prefix("bytes=")).and_then(|r| r.split_once('-')).and_then(|(from, to)| {
        let number = |s: &str| if s.is_empty() { Some(None) } else { s.parse::<u64>().ok().map(Some) };
        match (number(from)?, number(to)?) {
            (None, None) => None,
            (None, Some(tail)) => Some((len.saturating_sub(tail), if tail == 0 { 0 } else { last })),
            (Some(from), to) => Some((from, to.unwrap_or(last).min(last))),
        }
    });
    let (from, to) = bounds.unwrap_or((0, last));
    (from <= to).then(|| (from, to.min(from + CHUNK - 1)))
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
}

fn serve_file(path: &Path, header: Option<&str>) -> std::io::Result<Response<Vec<u8>>> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let Some((from, to)) = range(header, len) else {
        let mut response = status(StatusCode::RANGE_NOT_SATISFIABLE);
        if let Ok(value) = format!("bytes */{len}").parse() {
            response.headers_mut().insert(header::CONTENT_RANGE, value);
        }
        return Ok(response);
    };
    let mut body = vec![0; (to - from + 1) as usize];
    file.seek(SeekFrom::Start(from))?;
    file.read_exact(&mut body)?;
    Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_TYPE, mime(path).unwrap_or("application/octet-stream"))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{len}"))
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .map_err(std::io::Error::other)
}

fn read_cover(path: &Path) -> Option<(String, Vec<u8>)> {
    let file = parse(path, ParseOptions::new().read_properties(false)).ok()?;
    let tags = file.tags();
    let picture = tags
        .iter()
        .find_map(|t| t.get_picture_type(PictureType::CoverFront))
        .or_else(|| tags.iter().find_map(|t| t.pictures().first()))?;
    let mime = picture.mime_type().map_or("image/jpeg", |m| m.as_str());
    // The type is written by the file itself: a picture with a foreign type (html) is not
    // served.
    mime.starts_with("image/").then(|| (mime.to_string(), picture.data().to_vec()))
}

/// Cover of a file from the index – for the remote (the remote server checks the device
/// itself).
pub(crate) fn cover(app: &AppHandle, id: &str) -> Option<(String, Vec<u8>)> {
    read_cover(Path::new(&library(app)?.get(id)?.path))
}

/// A path from the request never becomes a path on disk: only the id is taken from it, and
/// the file comes from the index. Files are served only to the `local` window, covers also to
/// `main` and `mini`.
fn respond(index: &Index, window: &str, path: &str, header: Option<&str>) -> Response<Vec<u8>> {
    let player = window == WINDOW;
    let entry = |id: &str| index.get(id).map(|e| Path::new(&e.path));
    if let Some(id) = path.strip_prefix("/cover/").filter(|_| player || matches!(window, "main" | "mini")) {
        let Some((mime, body)) = entry(id).and_then(read_cover) else { return status(StatusCode::NOT_FOUND) };
        return Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "max-age=3600")
            // The theme colour is computed from the cover pixels on a canvas.
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(body)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR));
    }
    if !player {
        return status(StatusCode::FORBIDDEN);
    }
    if path == "/" {
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_SECURITY_POLICY, PAGE_CSP)
            .body(PAGE.into())
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR));
    }
    match path.strip_prefix("/file/").and_then(entry).map(|file| serve_file(file, header)) {
        Some(Ok(response)) => response,
        Some(Err(err)) => {
            log::warn!("локальний файл не читається: {err}");
            status(StatusCode::NOT_FOUND)
        }
        None => status(StatusCode::NOT_FOUND),
    }
}

pub(crate) fn serve(ctx: UriSchemeContext<'_, tauri::Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let window = ctx.webview_label().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let index = library(&app).unwrap_or_default();
        let header = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok());
        responder.respond(respond(&index, &window, request.uri().path(), header));
    });
}

// ─── the playing window ───

/// The page of the `local` window is alive and accepts commands.
pub(crate) fn ready(app: &AppHandle) -> bool {
    app.get_webview_window(WINDOW).is_some() && app.state::<Local>().seen.locked().is_some_and(|at| at.elapsed() < STALE)
}

pub(crate) fn seen(app: &AppHandle) {
    *app.state::<Local>().seen.locked() = Some(Instant::now());
}

fn page_url() -> tauri::Url {
    format!("{ORIGIN}/").parse().expect("ORIGIN")
}

/// Creates the window (or reloads a page that went silent). Meanwhile the track waits in `Resume`, as
/// when the engine is waking: `resume_session` starts it with the first report of the page.
pub(crate) fn open(app: &AppHandle) {
    {
        let local = app.state::<Local>();
        let mut opened = local.opened.locked();
        if opened.is_some_and(|at| at.elapsed() < OPEN_AGAIN) {
            return;
        }
        *opened = Some(Instant::now());
    }
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.navigate(page_url());
        return;
    }
    // Same as the mini player: WebView2 cannot be created from the event thread.
    let app = app.clone();
    thread::spawn(move || {
        let script = include_str!("inject.js")
            .replace("/*__NOTA_API__*/", include_str!("local_player.js"))
            .replace("__NOTA_HOST__", page_url().host_str().unwrap_or_default());
        let built = WebviewWindowBuilder::new(&app, WINDOW, WebviewUrl::CustomProtocol(format!("{SCHEME}://localhost/").parse().expect("SCHEME")))
            .title("Nota")
            .visible(false)
            .skip_taskbar(true)
            .additional_browser_args(&browser_args())
            .initialization_script(script)
            .build();
        if let Err(err) = built {
            log::error!("вікно локальних файлів не створено: {err}");
        }
    });
}

/// Called by the engine watchdog: `used` – the current track is played by this window.
pub(crate) fn tidy(app: &AppHandle, used: bool) {
    let idle = {
        let local = app.state::<Local>();
        let mut unused = local.unused.locked();
        if used || app.get_webview_window(WINDOW).is_none() {
            *unused = None;
            return;
        }
        unused.get_or_insert_with(Instant::now).elapsed()
    };
    if idle >= UNUSED {
        close(app);
    }
}

pub(crate) fn close(app: &AppHandle) {
    let local = app.state::<Local>();
    *local.seen.locked() = None;
    *local.opened.locked() = None;
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.destroy();
    }
}

/// Title and cover for the Windows volume panel (YouTube Music fills its media session itself).
pub(crate) fn announce(app: &AppHandle, track: &Track) {
    let mut meta = serde_json::json!({ "title": track.title, "artist": track.artist, "album": track.album_name() });
    if !track.cover.is_empty() {
        meta["artwork"] = serde_json::json!([{ "src": track.cover }]);
    }
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.eval(format!("navigator.mediaSession.metadata = new MediaMetadata({meta});"));
    }
}

// ─── lyrics ───

/// Lyrics from a `.lrc` file alongside or from the tags; line-synced lyrics are preferred
/// over plain ones.
pub(crate) fn lyrics(app: &AppHandle, id: &str) -> Option<lyrics::Lyrics> {
    let index = library(app)?;
    find_lyrics(id, Path::new(&index.get(id)?.path))
}

fn find_lyrics(id: &str, path: &Path) -> Option<lyrics::Lyrics> {
    let lrc = path.with_extension("lrc");
    let beside = fs::metadata(&lrc).ok().filter(|m| m.len() <= LYRICS_LIMIT).and_then(|_| fs::read_to_string(&lrc).ok());
    let embedded = parse(path, ParseOptions::new().read_properties(false).read_cover_art(false)).ok().map(|file| {
        let text = |key: ItemKey| file.tags().iter().find_map(|t| t.get_string(key)).map(str::to_string);
        [text(ItemKey::Lyrics), text(ItemKey::UnsyncLyrics)]
    });
    let texts: Vec<String> = beside
        .into_iter()
        .chain(embedded.into_iter().flatten().flatten())
        .map(|text| text.trim_start_matches('\u{feff}').trim().to_string())
        .filter(|text| !text.is_empty())
        .collect();
    let found = |status: &str, lines, plain| lyrics::Lyrics { key: id.into(), status: status.into(), lines, plain, source: tr("файл на ПК").into() };
    texts
        .iter()
        .map(|text| lyrics::parse_lrc(text))
        .find(|lines| lines.iter().any(|line| !line.text.is_empty()))
        .map(|lines| found("synced", lines, String::new()))
        .or_else(|| texts.into_iter().next().map(|plain| found("plain", Vec::new(), plain)))
}

// ─── commands (main window only) ───

/// The path in the form shared by the folder picker and the walk: real letter case, without
/// `\\?\`.
fn plain_path(path: &str) -> String {
    let full = fs::canonicalize(path).ok().and_then(|p| p.into_os_string().into_string().ok()).unwrap_or_else(|| path.to_string());
    match full.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => full.strip_prefix(r"\\?\").unwrap_or(&full).to_string(),
    }
}

/// The folder list after adding `folder`: folders nested in it become redundant, while a nested or
/// repeated one is an error.
fn with_folder(folders: &[String], folder: String) -> Result<Vec<String>, String> {
    if folders.iter().any(|f| under(&folder, f)) {
        return Err(tr("Ця тека вже є в списку").into());
    }
    Ok(folders.iter().filter(|f| !under(f, &folder)).cloned().chain([folder.clone()]).collect())
}

#[tauri::command]
pub(crate) async fn local_get(app: AppHandle) -> Result<Value, String> {
    let index = open_library(&app)?;
    let mut view = scan_view(&app);
    // A network or disconnected folder may take long to answer.
    let folders = tauri::async_runtime::spawn_blocking(move || -> Vec<Value> {
        index
            .folders
            .iter()
            .map(|path| {
                let count = index.files.iter().filter(|f| under(&f.path, path)).count();
                serde_json::json!({ "path": path, "count": count, "missing": !Path::new(path).is_dir() })
            })
            .collect()
    });
    view["folders"] = Value::from(folders.await.map_err(|err| err.to_string())?);
    Ok(view)
}

#[tauri::command]
pub(crate) async fn local_add_folder(app: AppHandle) -> Result<bool, String> {
    open_library(&app)?;
    let (tx, rx) = oneshot::channel();
    let handle = app.clone();
    thread::spawn(move || {
        let _ = tx.send(pick_folder(&handle));
    });
    let Some(picked) = rx.await.map_err(|err| err.to_string())?.map_err(|err| err.to_string())? else { return Ok(false) };
    let folder = plain_path(&picked);
    let mut result = Ok(());
    app.state::<Local>().change(|index| {
        let folders = with_folder(&index.folders, folder).unwrap_or_else(|err| {
            result = Err(err);
            index.folders.clone()
        });
        Index::new(folders, index.files.clone())
    });
    result?;
    scan(&app);
    Ok(true)
}

#[cfg(windows)]
fn pick_folder(app: &AppHandle) -> ::windows::core::Result<Option<String>> {
    use ::windows::Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
        UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH},
    };
    let owner = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|hwnd| HWND(hwnd.0));
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let picked = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            match dialog.Show(owner) {
                Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
                shown => shown?,
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path.ok())
        })();
        CoUninitialize();
        picked
    }
}

#[cfg(not(windows))]
fn pick_folder(_app: &AppHandle) -> Result<Option<String>, String> {
    Err("немає діалогу вибору теки".into())
}

/// Removes a folder from the list. Its files are no longer read, so they leave the queue too; if one of
/// them was playing, the next track follows (paused if it was paused).
#[tauri::command]
pub(crate) fn local_remove_folder(app: AppHandle, path: String) -> Result<(), String> {
    open_library(&app)?;
    let local = app.state::<Local>();
    local.change(|index| Index::new(index.folders.iter().filter(|f| **f != path).cloned().collect(), index.files.clone()));
    let index = local.index.locked().clone();
    let shared = app.state::<Shared>();
    let paused = now_playing(&shared).paused;
    let (lost, next) = {
        let mut pb = shared.playback.locked();
        (pb.purge(|t| t.is_local() && index.get(&t.video_id).is_none()), pb.current().is_some())
    };
    if lost {
        stop_sources(&app);
        shared.resume.locked().take();
        if next {
            load_track(&app, paused.then_some((0.0, true)));
        }
    }
    emit_queue(&app);
    emit_player(&app);
    emit_status(&app);
    Ok(())
}

#[tauri::command]
pub(crate) fn local_scan(app: AppHandle) -> Result<(), String> {
    open_library(&app)?;
    scan(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn local_search(app: AppHandle, query: String, offset: usize, limit: usize) -> Result<Value, String> {
    let index = open_library(&app)?;
    let hits = index.search(&query);
    let tracks: Vec<Track> = hits.iter().skip(offset).take(limit.min(500)).map(|f| f.track()).collect();
    Ok(serde_json::json!({ "total": hits.len(), "tracks": tracks }))
}

/// Shows the file in Explorer. The interface knows only the id, so the path is taken from the index and goes
/// nowhere; the remote does not have this command.
#[tauri::command]
pub(crate) fn local_reveal(app: AppHandle, id: String) -> Result<(), String> {
    let index = open_library(&app)?;
    let path = index.get(&id).map(|file| Path::new(&file.path)).filter(|path| path.is_file()).ok_or(tr("Файл не знайдено"))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Quotes only around the path: otherwise Explorer does not parse paths with spaces. Names
        // themselves cannot contain them.
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn().map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Plays everything `query` found, from track `id`. A list longer than the queue becomes a window
/// around this track.
#[tauri::command]
pub(crate) async fn local_play(app: AppHandle, query: String, id: Option<String>, shuffle: bool) -> Result<(), String> {
    use std::hash::BuildHasher;
    let index = open_library(&app)?;
    let mut hits: Vec<Track> = index.search(&query).into_iter().map(Entry::track).collect();
    if shuffle {
        let order = std::hash::RandomState::new();
        hits.sort_by_cached_key(|t| order.hash_one(&t.video_id));
    }
    let start = id.and_then(|id| hits.iter().position(|t| t.video_id == id)).unwrap_or(0);
    let skip = start.min(hits.len().saturating_sub(playback::QUEUE_LIMIT));
    hits.drain(..skip);
    let shared = app.state::<Shared>();
    let before = undo_place(&app);
    listen::leave_guest(&app);
    if shared.playback.locked().replace(hits, start - skip) {
        offer_undo(&shared, before);
        load_current(&app);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::{
        config::WriteOptions,
        picture::{MimeType, Picture},
        tag::{Tag, TagExt, TagType},
    };

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnota";

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nota-local-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(PathBuf::from(plain_path(dir.to_str().unwrap())))
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            path
        }

        fn folder(&self) -> Vec<String> {
            vec![self.0.to_str().unwrap().into()]
        }

        fn scan(&self, old: &Index) -> (Index, usize) {
            let failed = AtomicUsize::new(0);
            let files = collect(&self.folder(), old, &|_, _, bad| failed.store(bad, Ordering::Relaxed));
            (Index::new(self.folder(), files), failed.into_inner())
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Two seconds of silence, 8 kHz, 8 bit, mono.
    fn wav() -> Vec<u8> {
        let mut out = b"RIFF\x00\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00".to_vec();
        for number in [8000u32, 8000] {
            out.extend(number.to_le_bytes());
        }
        out.extend([1, 0, 8, 0]);
        out.extend(b"data");
        out.extend(16_000u32.to_le_bytes());
        out.extend(vec![128; 16_000]);
        let size = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&size.to_le_bytes());
        out
    }

    /// A hundred MPEG-1 Layer III frames, 128 kbps, 44.1 kHz (≈2.6 s).
    fn mp3() -> Vec<u8> {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.resize(417, 0);
        frame.repeat(100)
    }

    /// STREAMINFO only: 44.1 kHz, stereo, 16 bit, 3 s.
    fn flac() -> Vec<u8> {
        let mut out = b"fLaC\x80\x00\x00\x22\x10\x00\x10\x00\x00\x00\x00\x00\x00\x00".to_vec();
        let packed = (44_100u64 << 44) | (1 << 41) | (15 << 36) | (44_100 * 3);
        out.extend(packed.to_be_bytes());
        out.extend([0; 16]);
        out
    }

    fn tag(path: &Path, kind: TagType, title: &str, cover: bool) {
        let mut tag = Tag::new(kind);
        tag.set_title(title.into());
        tag.set_artist("Гурт".into());
        tag.set_album("Альбом".into());
        tag.set_track(7);
        if cover {
            tag.push_picture(Picture::unchecked(PNG.to_vec()).pic_type(PictureType::CoverFront).mime_type(MimeType::Png).build());
        }
        tag.save_to_path(path, WriteOptions::default()).unwrap();
    }

    fn ask(index: &Index, window: &str, path: &str, range: Option<&str>) -> Response<Vec<u8>> {
        respond(index, window, path, range)
    }

    #[test]
    fn reads_tags_and_skips_broken_files() {
        let dir = Dir::new("tags");
        tag(&dir.write("Моя музика/100% #1 пісня.mp3", &mp3()), TagType::Id3v2, "Пісня", true);
        tag(&dir.write("b.flac", &flac()), TagType::VorbisComments, "Друга", false);
        dir.write("без тегів.WAV", &wav());
        dir.write("порожній.mp3", b"");
        dir.write("сміття.m4a", "це не музика".as_bytes());
        dir.write("нотатки.txt", b"text");
        let (index, failed) = dir.scan(&Index::default());
        assert_eq!((index.files.len(), failed), (3, 2));

        let song = &index.search("гурт пісня")[0];
        assert_eq!((song.artist.as_str(), song.album.as_str(), song.number, song.cover), ("Гурт", "Альбом", 7, true));
        assert!((song.duration - 2.6).abs() < 0.2, "{}", song.duration);
        let track = song.track();
        assert!(playback::is_local(&track.video_id) && track.is_local());
        assert_eq!(track.cover, cover_url(&track.video_id));
        assert!(!serde_json::to_string(&track).unwrap().contains("музика"), "шлях не виходить з індексу");

        assert_eq!(index.search("друга")[0].duration.round(), 3.0);
        let bare = index.search("тегів")[0];
        assert_eq!((bare.title.as_str(), bare.artist.as_str(), bare.duration.round(), bare.cover), ("без тегів", "", 2.0, false));
    }

    #[test]
    fn rescan_follows_the_disk_but_keeps_an_unplugged_folder() {
        let dir = Dir::new("rescan");
        dir.write("a.wav", &wav());
        let gone = dir.write("b.wav", &wav());
        let (index, _) = dir.scan(&Index::default());
        assert_eq!(index.files.len(), 2);
        fs::remove_file(gone).unwrap();
        dir.write("c.wav", &wav());
        let (index, _) = dir.scan(&index);
        assert_eq!(index.files.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        fs::remove_dir_all(&dir.0).unwrap();
        assert_eq!(dir.scan(&index).0.files.len(), 2);
        assert!(Index::new(Vec::new(), index.files).files.is_empty());
    }

    #[test]
    fn folders_do_not_repeat_or_nest() {
        let list = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let folders = list(&[r"C:\Музика\Рок", r"D:\Звук"]);
        assert!(with_folder(&folders, r"D:\Звук".into()).is_err());
        assert!(with_folder(&folders, r"D:\Звук\Новий альбом".into()).is_err());
        assert_eq!(with_folder(&folders, r"D:\Звук 2".into()).unwrap().len(), 3);
        assert_eq!(with_folder(&folders, r"C:\Музика".into()).unwrap(), list(&[r"D:\Звук", r"C:\Музика"]));
    }

    #[test]
    fn only_indexed_files_reach_only_our_windows() {
        let dir = Dir::new("access");
        let song = dir.write("a.mp3", &mp3());
        tag(&song, TagType::Id3v2, "Пісня", true);
        let secret = dir.write("secret.txt", b"secret");
        let (index, _) = dir.scan(&Index::default());
        let id = id_of(song.to_str().unwrap());
        let (file, cover) = (format!("/file/{id}"), format!("/cover/{id}"));

        assert_eq!(ask(&index, WINDOW, &file, None).status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(ask(&index, WINDOW, "/", None).status(), StatusCode::OK);
        for window in ["engine", "main", "mini", ""] {
            assert_eq!(ask(&index, window, &file, None).status(), StatusCode::FORBIDDEN, "{window}");
        }
        assert_eq!(ask(&index, "main", &cover, None).body(), PNG);
        assert_eq!(ask(&index, "engine", &cover, None).status(), StatusCode::FORBIDDEN);
        let secret = secret.to_str().unwrap();
        let outside = [id_of(secret), secret.to_string(), "../secret.txt".into(), "..%2Fsecret.txt".into(), format!("{id}/../secret.txt"), String::new()];
        for name in outside {
            assert_eq!(ask(&index, WINDOW, &format!("/file/{name}"), None).status(), StatusCode::NOT_FOUND, "{name}");
        }
        fs::remove_file(song).unwrap();
        assert_eq!(ask(&index, WINDOW, &file, None).status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn ranges() {
        assert_eq!(range(None, 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=2-4"), 10), Some((2, 4)));
        assert_eq!(range(Some("bytes=2-"), 10), Some((2, 9)));
        assert_eq!(range(Some("bytes=-3"), 10), Some((7, 9)));
        assert_eq!(range(Some("bytes=-30"), 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=9-99"), 10), Some((9, 9)));
        assert_eq!(range(Some("bytes=10-"), 10), None);
        assert_eq!(range(Some("bytes=5-2"), 10), None);
        assert_eq!(range(Some("bytes=-0"), 10), None);
        assert_eq!(range(Some("bytes=0-1,4-5"), 10), Some((0, 9)));
        assert_eq!(range(Some("рядки=1-2"), 10), Some((0, 9)));
        assert_eq!(range(None, 0), None);
        assert_eq!(range(Some("bytes=5-"), CHUNK * 3), Some((5, CHUNK + 4)));
        assert_eq!(range(Some("bytes=0-18446744073709551615"), 10), Some((0, 9)));

        let dir = Dir::new("range");
        let path = dir.write("a.wav", b"0123456789");
        let part = serve_file(&path, Some("bytes=3-5")).unwrap();
        assert_eq!((part.status(), part.body().as_slice()), (StatusCode::PARTIAL_CONTENT, b"345".as_slice()));
        assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 3-5/10");
        let beyond = serve_file(&path, Some("bytes=10-")).unwrap();
        assert_eq!((beyond.status(), &beyond.headers()[header::CONTENT_RANGE]), (StatusCode::RANGE_NOT_SATISFIABLE, &"bytes */10".parse().unwrap()));
    }

    #[test]
    fn lyrics_prefer_timed_text() {
        let dir = Dir::new("lyrics");
        let song = dir.write("a.mp3", &mp3());
        assert!(find_lyrics("x", &song).is_none());
        let mut own = Tag::new(TagType::Id3v2);
        own.insert_text(ItemKey::UnsyncLyrics, "Просто текст".into());
        own.save_to_path(&song, WriteOptions::default()).unwrap();
        let found = find_lyrics("x", &song).unwrap();
        assert_eq!((found.status.as_str(), found.plain.as_str()), ("plain", "Просто текст"));
        dir.write("a.lrc", "\u{feff}[00:01.50]Рядок".as_bytes());
        let found = find_lyrics("x", &song).unwrap();
        assert_eq!((found.status.as_str(), found.lines[0].t, found.lines[0].text.as_str()), ("synced", 1.5, "Рядок"));
    }

    #[test]
    fn several_thousand_files_are_quick_to_search_and_save() {
        let entry = |i: usize| Entry { path: format!(r"C:\m\{i}.mp3"), title: format!("Трек {i}"), artist: format!("Гурт {}", i % 100), duration: 1.0, ..Default::default() };
        let index = Index::new(vec![r"C:\m".into()], (0..8000).map(entry).collect());
        assert_eq!((index.files.len(), index.by_id.len()), (8000, 8000));
        assert_eq!(index.search("гурт 42 трек").len(), index.files.iter().filter(|f| f.title.contains("42") || f.artist.contains("42")).count());
        let saved = Saved { folders: index.folders.clone(), files: index.files.clone() };
        let back: Saved = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(back.files, index.files);
    }
}
