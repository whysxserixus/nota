//! Імпорт плейлиста в увімкнений сервіс: джерело (власний плейлист Spotify або CSV) → пошук кожної пісні через двигун
//! → перевірка людиною → новий приватний плейлист. До підтвердження в акаунт нічого не пишемо: це робить лише
//! `import_write`. Самі списки живуть тільки в пам'яті, поки триває імпорт.

mod csv;
mod matching;
mod room;

use crate::*;
use futures_util::StreamExt as _;
pub(crate) use room::Found;
pub(crate) use matching::{neutral_aside, song_key, title_versions};
use matching::Verdict;
use std::future::Future;

const FILE_LIMIT: usize = 20_000_000;
/// Більше YouTube Music у плейлист не приймає.
const SONGS_LIMIT: usize = 5000;
/// Стільки пісень шукаємо водночас і не частіше, ніж раз на `PACE`.
const WORKERS: usize = 3;
const PACE: Duration = Duration::from_millis(350);
/// Паузи перед повтором невдалого запиту.
const RETRY: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(6)];
/// Стільки пісень поспіль без відповіді – значить, зв'язку нема, і далі йти марно.
const GIVE_UP: usize = 5;
/// `playlistCreate` приймає не більше: решту дописуємо по одній.
const FIRST_BATCH: usize = 500;
const OPTIONS: usize = 5;

/// Пісня з джерела.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Song {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    /// Секунди; 0 – невідомо.
    pub duration: f64,
    pub explicit: bool,
    /// id треку Spotify для посилання на оригінал; порожній – нема.
    pub spotify: String,
}

#[derive(Serialize)]
pub(crate) struct Source {
    songs: Vec<Song>,
    /// Подкасти, вилучені треки, рядки без назви.
    skipped: usize,
    /// Скільки не влізло в `SONGS_LIMIT`.
    cut: usize,
}

impl Source {
    fn new(mut songs: Vec<Song>, skipped: usize) -> Self {
        let cut = songs.len().saturating_sub(SONGS_LIMIT);
        songs.truncate(SONGS_LIMIT);
        Self { songs, skipped, cut }
    }
}

/// Номер чинного завдання: нове чи скасування робить попереднє неактуальним.
#[derive(Default)]
pub(crate) struct Import {
    job: AtomicU64,
    writing: AtomicBool,
    /// Невдале створення: плейлист міг таки з'явитись, хоч відповідь і загубилась.
    attempt: Mutex<Option<Attempt>>,
}

/// Що ми збирались створити і які плейлисти були до того.
#[derive(Clone, Debug, PartialEq)]
struct Attempt {
    title: String,
    first: Vec<String>,
    known: Vec<String>,
}

impl Import {
    fn begin(&self) -> u64 {
        self.job.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn live(&self, job: u64) -> bool {
        self.job.load(Ordering::Relaxed) == job
    }
}

/// Каталог увімкненого сервісу (`engine_call`); у тестах – підроблений.
trait Engine: Sync {
    fn call(&self, method: &'static str, args: Vec<Value>) -> impl Future<Output = Result<Value, String>> + Send;
}

impl Engine for AppHandle {
    async fn call(&self, method: &'static str, args: Vec<Value>) -> Result<Value, String> {
        engine_call(self, method, args).await
    }
}

/// Не дає запитам іти щільніше за `gap`.
struct Pace {
    gap: Duration,
    next: tokio::sync::Mutex<Instant>,
}

impl Pace {
    fn new(gap: Duration) -> Self {
        Self { gap, next: tokio::sync::Mutex::new(Instant::now()) }
    }

    async fn turn(&self) {
        let mut next = self.next.lock().await;
        tokio::time::sleep_until((*next).into()).await;
        *next = Instant::now() + self.gap;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Choice {
    track: Track,
    score: f64,
}

/// Що знайшлося для пісні `index`. `verdict: None` – YouTube Music так і не відповів.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Matched {
    index: usize,
    verdict: Option<Verdict>,
    /// Від найкращого; перший і пропонуємо.
    options: Vec<Choice>,
}

async fn ask(engine: &impl Engine, pace: &Pace, waits: &[Duration], live: &(impl Fn() -> bool + Sync), method: &'static str, args: Vec<Value>) -> Result<Value, String> {
    let mut waits = waits.iter();
    loop {
        pace.turn().await;
        if !live() {
            return Err(String::new());
        }
        match (engine.call(method, args.clone()).await, waits.next()) {
            (Err(_), Some(wait)) => tokio::time::sleep(*wait).await,
            (result, _) => return result,
        }
    }
}

async fn find(engine: &impl Engine, pace: &Pace, waits: &[Duration], live: &(impl Fn() -> bool + Sync), index: usize, song: &Song) -> Result<Matched, String> {
    let mut options: Vec<Choice> = Vec::new();
    for query in matching::queries(song) {
        let found = ask(engine, pace, waits, live, "search", vec![Value::from(query)]).await?;
        for track in playable(&found).take(20) {
            if track.video_id.is_empty() || !playback::valid_id(&track.video_id) || options.iter().any(|o| o.track.video_id == track.video_id) {
                continue;
            }
            options.push(Choice { score: matching::score(song, &track), track });
        }
        options.sort_by(|a, b| b.score.total_cmp(&a.score));
        // Певний збіг уже є – другого запиту не треба.
        if options.first().is_some_and(|best| matching::verdict(best.score) == Verdict::Confident) {
            break;
        }
    }
    options.truncate(OPTIONS);
    let verdict = options.first().map_or(Verdict::Missing, |best| matching::verdict(best.score));
    Ok(Matched { index, verdict: Some(verdict), options })
}

/// Скільки останніх різних треків з історії звіряємо перед пошуком.
const KNOWN: usize = 3000;

/// Та сама пісня в каталозі ввімкненого сервісу – для «Слухати разом». Найкраще спереду; порожньо – нічого не підійшло:
/// краще тиша, ніж не та пісня. `skip` – id, які вже не підійшли.
pub(crate) async fn counterparts(app: &AppHandle, song: &Song, isrc: &str, skip: &[String]) -> Result<Vec<Found>, String> {
    let mut hunt = room::Hunt::new(song, skip);
    {
        // Те, що гість уже слухав або має в черзі, не треба й шукати.
        let shared = app.state::<Shared>();
        let (queue, service) = {
            let playback = shared.playback.locked();
            (playback.queue.clone(), playback.service)
        };
        let heard = shared.history.read(|plays| stats::recent(plays, KNOWN));
        hunt.know(queue.into_iter().chain(heard).filter(|track| track.source == service && track.source != playback::Source::Local));
    }
    let (pace, waits) = (Pace::new(Duration::ZERO), [Duration::from_secs(1)]);
    // ISRC шукає лише Spotify. Коди в каталогах бувають помилкові, тож назву й довжину все одно звіряємо.
    if !isrc.is_empty() && service::is_spotify(&app.state::<Shared>()) {
        hunt.add(&engine_call(app, "isrc", vec![Value::from(isrc)]).await?);
    }
    while let Some((method, args)) = hunt.next() {
        match ask(app, &pace, &waits, &|| true, method, args).await {
            Ok(found) => hunt.add(&found),
            Err(_) if hunt.any() => break,
            Err(error) => return Err(error),
        }
    }
    Ok(hunt.done())
}

fn playable(found: &Value) -> impl Iterator<Item = Track> + '_ {
    let tracks = found["tracks"].as_array().map(Vec::as_slice).unwrap_or_default();
    tracks.iter().filter(|t| !t["unavailable"].as_bool().unwrap_or(false)).filter_map(|t| serde_json::from_value(t.clone()).ok())
}

/// Шукає всі пісні; кожен результат одразу йде в `tell`. Окремі збої лише позначаємо. `Ok(false)` – скасовано.
async fn match_all(
    engine: &impl Engine,
    songs: Vec<(usize, Song)>,
    pace: Duration,
    waits: &[Duration],
    live: impl Fn() -> bool + Sync,
    mut tell: impl FnMut(Matched),
) -> Result<bool, String> {
    let pace = Pace::new(pace);
    let (pace, live) = (&pace, &live);
    let mut results = futures_util::stream::iter(songs)
        .map(|(index, song)| async move { (index, find(engine, pace, waits, live, index, &song).await) })
        .buffer_unordered(WORKERS);
    let mut silent = 0;
    while let Some((index, result)) = results.next().await {
        if !live() {
            return Ok(false);
        }
        match result {
            Ok(found) => {
                silent = 0;
                tell(found);
            }
            Err(error) => {
                silent += 1;
                log::warn!("імпорт: пошук не вдався: {error}");
                tell(Matched { index, verdict: None, options: Vec::new() });
                if silent >= GIVE_UP {
                    return Err(error);
                }
            }
        }
    }
    Ok(true)
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Written {
    playlist_id: String,
    title: String,
    added: usize,
    /// Ці треки в плейлист не потрапили (відмова, збій або скасування) – їх можна дописати ще раз.
    failed: Vec<String>,
    cancelled: bool,
}

/// `(id, назва)` плейлистів акаунта. Заразом перевірка входу – ще до будь-якого запису.
async fn account_playlists(engine: &impl Engine, pace: &Pace, waits: &[Duration], live: &(impl Fn() -> bool + Sync), any_track: &str) -> Result<Vec<(String, String)>, String> {
    let list = ask(engine, pace, waits, live, "playlists", vec![Value::from(any_track)]).await?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(list.as_array().map(|items| items.iter().map(|p| (text(&p["playlistId"]), text(&p["title"]))).collect()).unwrap_or_default())
}

/// Створює приватний плейлист і повертає `(id, скільки перших треків у ньому вже є)`. Створення не повторюємо
/// наосліп: якщо відповідь загубилась, спершу шукаємо в акаунті плейлист, якого до спроби не було.
async fn create(
    engine: &impl Engine,
    pace: &Pace,
    waits: &[Duration],
    live: &(impl Fn() -> bool + Sync),
    attempt: &Mutex<Option<Attempt>>,
    title: &str,
    first: &[String],
) -> Result<(String, usize), String> {
    let existing = account_playlists(engine, pace, waits, live, &first[0]).await?;
    let newborn = |list: &[(String, String)], before: &Attempt| list.iter().find(|(id, name)| name == title && !before.known.contains(id)).map(|(id, _)| id.clone());
    let failed = attempt.locked().clone().filter(|before| before.title == title);
    if let Some(before) = failed {
        if let Some(id) = newborn(&existing, &before) {
            attempt.locked().take();
            return Ok((id, if before.first == first { first.len() } else { 0 }));
        }
    }
    let before = Attempt { title: title.to_string(), first: first.to_vec(), known: existing.into_iter().map(|(id, _)| id).collect() };
    *attempt.locked() = Some(before.clone());
    let made = ask(engine, pace, &[], live, "playlistCreate", vec![Value::from(title), serde_json::json!(first)]).await;
    let id = match made {
        Ok(made) => {
            attempt.locked().take();
            let ready = made["count"].as_u64().map_or(first.len(), |count| first.len().min(count as usize));
            return Ok((made["playlistId"].as_str().unwrap_or_default().to_string(), ready));
        }
        Err(error) if error.is_empty() => {
            attempt.locked().take();
            return Err(error);
        }
        Err(error) => {
            let now = account_playlists(engine, pace, &[], live, &first[0]).await.unwrap_or_default();
            newborn(&now, &before).ok_or(error)?
        }
    };
    attempt.locked().take();
    Ok((id, first.len()))
}

/// Створює плейлист (або дописує в `into`) і додає треки. Помилка тут – лише коли плейлиста так і нема.
#[allow(clippy::too_many_arguments)]
async fn write_all(
    engine: &impl Engine,
    attempt: &Mutex<Option<Attempt>>,
    title: &str,
    into: Option<String>,
    ids: &[String],
    pace: Duration,
    waits: &[Duration],
    live: impl Fn() -> bool + Sync,
    tell: impl Fn(usize),
) -> Result<Written, String> {
    let pace = Pace::new(pace);
    let (playlist, ready) = match into {
        Some(id) => (id, 0),
        None => create(engine, &pace, waits, &live, attempt, title, &ids[..ids.len().min(FIRST_BATCH)]).await?,
    };
    let mut written = Written { playlist_id: playlist.clone(), title: title.to_string(), added: ready, ..Default::default() };
    tell(ready);
    let mut silent = 0;
    for (at, id) in ids.iter().enumerate().skip(ready) {
        if !live() {
            written.cancelled = true;
            break;
        }
        // Зв'язку нема: решту чесно лишаємо недоданою.
        let result = if silent >= GIVE_UP {
            Err(String::new())
        } else {
            ask(engine, &pace, waits, &live, "playlistAdd", vec![Value::from(playlist.as_str()), Value::from(id.as_str())]).await
        };
        match result {
            Ok(_) => {
                silent = 0;
                written.added += 1;
            }
            Err(_) if !live() => {
                written.cancelled = true;
                break;
            }
            Err(error) => {
                silent += 1;
                if !error.is_empty() {
                    log::warn!("імпорт: трек не додано: {error}");
                }
                written.failed.push(id.clone());
            }
        }
        tell(at + 1);
    }
    if written.cancelled {
        written.failed = ids[written.added + written.failed.len()..].iter().chain(&written.failed).cloned().collect();
    }
    Ok(written)
}

fn tell(app: &AppHandle, token: u64, stage: &str, data: Value) {
    let _ = app.emit_to("main", "import", serde_json::json!({ "token": token, "stage": stage, "data": data }));
}

/// `token` вигадує інтерфейс, щоб відрізнити події цього завдання від запізнілих зі скасованого.
#[tauri::command]
pub(crate) async fn import_spotify(app: AppHandle, id: String, token: u64) -> Result<Source, String> {
    let import = app.state::<Import>();
    let job = import.begin();
    let read = spotify::songs(&app, &id, || import.live(job), |done, total| tell(&app, token, "read", serde_json::json!({ "done": done, "total": total }))).await;
    match read {
        Ok((songs, skipped)) => Ok(Source::new(songs, skipped)),
        Err(spotify::Fault::Cancelled) => Err(tr("Імпорт скасовано").into()),
        Err(fault) => Err(fault.to_string()),
    }
}

/// Вміст файлу приходить тілом запиту як є: кодування визначає `csv`.
#[tauri::command]
pub(crate) async fn import_csv(request: tauri::ipc::Request<'_>) -> Result<Source, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(tr("Файл порожній").into());
    };
    if bytes.len() > FILE_LIMIT {
        return Err(tr("Файл завеликий для плейлиста").into());
    }
    let (songs, skipped) = csv::parse(bytes).map_err(|flaw| match flaw {
        csv::Flaw::Encoding => tr("Не вдалося прочитати файл – збережи його як CSV у кодуванні UTF-8"),
        csv::Flaw::Header => tr("У першому рядку файлу мають бути назви колонок: щонайменше «Track Name» і «Artist Name(s)»"),
        csv::Flaw::Empty => tr("У файлі немає жодної пісні"),
    })?;
    Ok(Source::new(songs, skipped))
}

/// Шукає пісні в YouTube Music. `songs` – пари «місце у списку, пісня», тож можна повторити лише частину.
#[tauri::command]
pub(crate) async fn import_match(app: AppHandle, songs: Vec<(usize, Song)>, token: u64) -> Result<bool, String> {
    let import = app.state::<Import>();
    let job = import.begin();
    match_all(&app, songs, PACE, &RETRY, || import.live(job), |found| tell(&app, token, "match", serde_json::json!(found))).await
}

/// Єдине місце, де імпорт пише в акаунт: інтерфейс кличе його лише з кнопки підтвердження.
/// `playlist` – вже створений плейлист, у який треба дописати решту.
#[tauri::command]
pub(crate) async fn import_write(app: AppHandle, title: String, playlist: Option<String>, ids: Vec<String>, token: u64) -> Result<Written, String> {
    // YouTube Music цих дужок у назвах не приймає.
    let title: String = title.replace(['<', '>'], "").trim().chars().take(150).collect();
    if title.is_empty() {
        return Err(tr("Дай плейлисту назву").into());
    }
    let ids = unique(ids);
    if ids.is_empty() {
        return Err(tr("Не вибрано жодного треку").into());
    }
    let import = app.state::<Import>();
    if import.writing.swap(true, Ordering::Relaxed) {
        return Err(tr("Плейлист уже створюється").into());
    }
    let job = import.begin();
    let total = ids.len();
    let result = write_all(&app, &import.attempt, &title, playlist, &ids, PACE, &RETRY, || import.live(job), |done| tell(&app, token, "write", serde_json::json!({ "done": done, "total": total }))).await;
    import.writing.store(false, Ordering::Relaxed);
    match &result {
        Ok(done) => log::info!("імпорт: у плейлист додано {} з {total}", done.added),
        Err(error) => log::warn!("імпорт: плейлист не створено: {error}"),
    }
    result.map_err(|error| if error.is_empty() { tr("Імпорт скасовано").into() } else { error })
}

/// Дві пісні з джерела могли вказати на той самий трек; порядок зберігаємо.
fn unique(ids: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    ids.into_iter().filter(|id| !id.is_empty() && playback::valid_id(id) && seen.insert(id.clone())).take(SONGS_LIMIT).collect()
}

#[tauri::command]
pub(crate) fn import_cancel(app: AppHandle) {
    app.state::<Import>().begin();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Підроблений двигун: відповідає функцією й пам'ятає виклики. Справжнього акаунта тести не торкаються.
    struct Fake<F> {
        reply: F,
        calls: Mutex<Vec<(&'static str, Vec<Value>)>>,
    }

    fn fake<F: Fn(&str, &[Value], usize) -> Result<Value, String> + Sync>(reply: F) -> Fake<F> {
        Fake { reply, calls: Mutex::default() }
    }

    impl<F> Fake<F> {
        fn count(&self, method: &str) -> usize {
            self.calls.locked().iter().filter(|(m, _)| *m == method).count()
        }
    }

    impl<F: Fn(&str, &[Value], usize) -> Result<Value, String> + Sync> Engine for Fake<F> {
        async fn call(&self, method: &'static str, args: Vec<Value>) -> Result<Value, String> {
            let n = {
                let mut calls = self.calls.locked();
                calls.push((method, args.clone()));
                calls.len()
            };
            (self.reply)(method, &args, n)
        }
    }

    const NOW: Duration = Duration::ZERO;

    fn songs(titles: &[&str]) -> Vec<(usize, Song)> {
        titles.iter().enumerate().map(|(i, t)| (i, Song { title: (*t).into(), artists: vec!["Гурт".into()], duration: 200.0, ..Default::default() })).collect()
    }

    fn hit(id: &str, title: &str) -> Value {
        json!({ "type": "track", "videoId": id, "title": title, "artist": "Гурт", "artists": [{ "name": "Гурт", "id": "" }], "duration": 201, "album": null, "cover": "", "explicit": false })
    }

    fn ids(count: usize) -> Vec<String> {
        (0..count).map(|i| format!("v{i}")).collect()
    }

    #[tokio::test]
    async fn best_option_comes_first_and_unavailable_is_ignored() {
        let engine = fake(|_, _, _| {
            let mut gone = hit("gone", "Пісня");
            gone["unavailable"] = json!(true);
            Ok(json!({ "tracks": [gone, hit("live", "Пісня (Live)"), hit("good", "Пісня"), { "type": "track" }] }))
        });
        let mut found = Vec::new();
        assert_eq!(match_all(&engine, songs(&["Пісня"]), NOW, &[], || true, |m| found.push(m)).await, Ok(true));
        assert_eq!(found[0].verdict, Some(Verdict::Confident));
        assert_eq!(found[0].options.iter().map(|o| o.track.video_id.as_str()).collect::<Vec<_>>(), ["good", "live"]);
        assert_eq!(engine.count("search"), 1);
    }

    #[tokio::test]
    async fn one_failure_does_not_stop_the_rest_and_is_retried() {
        let engine = fake(|_, args, _| match args[0].as_str().unwrap() {
            q if q.contains("Збій") => Err("ні".into()),
            _ => Ok(json!({ "tracks": [] })),
        });
        let mut found = Vec::new();
        let done = match_all(&engine, songs(&["А", "Збій", "Б"]), NOW, &[NOW, NOW], || true, |m| found.push(m)).await;
        assert_eq!(done, Ok(true));
        found.sort_by_key(|m| m.index);
        assert_eq!(found.iter().map(|m| m.verdict).collect::<Vec<_>>(), [Some(Verdict::Missing), None, Some(Verdict::Missing)]);
        assert_eq!(engine.count("search"), 5);
    }

    #[tokio::test]
    async fn dead_connection_ends_the_search_early() {
        let engine = fake(|_, _, _| Err("нема зв'язку".into()));
        let list: Vec<String> = (0..100).map(|i| format!("Пісня {i}")).collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        let mut told = 0;
        assert_eq!(match_all(&engine, songs(&list), NOW, &[], || true, |_| told += 1).await, Err("нема зв'язку".into()));
        assert_eq!(told, GIVE_UP);
        assert!(engine.count("search") <= GIVE_UP + WORKERS);
    }

    #[tokio::test]
    async fn cancelling_stops_the_search() {
        let import = Import::default();
        let job = import.begin();
        let engine = fake(|_, _, n| {
            if n == 2 {
                import.begin();
            }
            Ok(json!({ "tracks": [] }))
        });
        let list: Vec<String> = (0..50).map(|i| format!("Пісня {i}")).collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        assert_eq!(match_all(&engine, songs(&list), NOW, &[], || import.live(job), |_| {}).await, Ok(false));
        assert!(engine.count("search") <= 2 + WORKERS);
    }

    #[tokio::test]
    async fn search_never_writes_to_the_account() {
        let engine = fake(|_, _, _| Ok(json!({ "tracks": [hit("a", "А")] })));
        match_all(&engine, songs(&["А", "Б", "В"]), NOW, &[], || true, |_| {}).await.unwrap();
        assert_eq!(engine.count("search"), engine.calls.locked().len());
    }

    #[tokio::test]
    async fn requests_are_spaced_out() {
        let engine = fake(|_, _, _| Ok(json!({ "tracks": [hit("a", "Пісня")] })));
        let started = Instant::now();
        match_all(&engine, songs(&["Пісня"; 5]), Duration::from_millis(20), &[], || true, |_| {}).await.unwrap();
        assert!(started.elapsed() >= Duration::from_millis(80));
    }

    async fn write<F: Fn(&str, &[Value], usize) -> Result<Value, String> + Sync>(engine: &Fake<F>, attempt: &Mutex<Option<Attempt>>, count: usize) -> Result<Written, String> {
        write_all(engine, attempt, "Мій", None, &ids(count), NOW, &[NOW], || true, |_| {}).await
    }

    #[tokio::test]
    async fn small_playlist_is_one_write() {
        let engine = fake(|method, _, _| Ok(if method == "playlists" { json!([]) } else { json!({ "playlistId": "PL1", "title": "Мій", "count": 3 }) }));
        let written = write(&engine, &Mutex::default(), 3).await.unwrap();
        assert_eq!(written, Written { playlist_id: "PL1".into(), title: "Мій".into(), added: 3, ..Default::default() });
        assert_eq!(engine.calls.locked()[1], ("playlistCreate", vec![json!("Мій"), json!(["v0", "v1", "v2"])]));
        assert_eq!(engine.count("playlistAdd"), 0);
    }

    #[tokio::test]
    async fn long_playlist_is_continued_and_survives_a_bad_track() {
        let engine = fake(|method, args, _| match method {
            "playlists" => Ok(json!([])),
            "playlistCreate" => Ok(json!({ "playlistId": "PL1" })),
            _ if args[1] == "v501" => Err("не додав".into()),
            _ => Ok(json!({ "added": true })),
        });
        let progress = Mutex::new(Vec::new());
        let written = write_all(&engine, &Mutex::default(), "Мій", None, &ids(504), NOW, &[NOW], || true, |done| progress.locked().push(done)).await.unwrap();
        assert_eq!((written.added, written.failed, written.cancelled), (503, vec!["v501".to_string()], false));
        assert_eq!(*progress.locked(), [500, 501, 502, 503, 504]);
        assert_eq!((engine.count("playlistCreate"), engine.count("playlistAdd")), (1, 5));
    }

    #[tokio::test]
    async fn refused_creation_is_not_repeated_blindly() {
        let engine = fake(|method, _, _| if method == "playlists" { Ok(json!([{ "playlistId": "OLD", "title": "Мій" }])) } else { Err("ні".into()) });
        assert_eq!(write(&engine, &Mutex::default(), 600).await, Err("ні".into()));
        assert_eq!((engine.count("playlistCreate"), engine.count("playlistAdd")), (1, 0));
    }

    #[tokio::test]
    async fn lost_reply_does_not_make_a_second_playlist() {
        // Плейлист створено, але відповідь загубилась; список акаунта його вже показує.
        let engine = fake(|method, _, n| match method {
            "playlists" if n == 1 => Ok(json!([{ "playlistId": "OLD", "title": "Мій" }])),
            "playlists" => Ok(json!([{ "playlistId": "NEW", "title": "Мій" }, { "playlistId": "OLD", "title": "Мій" }])),
            _ => Err("не відповів вчасно".into()),
        });
        let written = write(&engine, &Mutex::default(), 3).await.unwrap();
        assert_eq!((written.playlist_id.as_str(), written.added), ("NEW", 3));
        assert_eq!(engine.count("playlistCreate"), 1);
    }

    #[tokio::test]
    async fn retry_after_the_connection_returns_adopts_the_playlist() {
        let attempt = Mutex::default();
        // Зв'язок зник одразу після створення: перевірити нема як.
        let down = fake(|method, _, n| if method == "playlists" && n == 1 { Ok(json!([])) } else { Err("нема зв'язку".into()) });
        assert!(write(&down, &attempt, 3).await.is_err());
        let up = fake(|method, _, _| if method == "playlists" { Ok(json!([{ "playlistId": "NEW", "title": "Мій" }])) } else { Ok(json!({ "added": true })) });
        let written = write(&up, &attempt, 3).await.unwrap();
        assert_eq!((written.playlist_id.as_str(), written.added, up.count("playlistCreate"), up.count("playlistAdd")), ("NEW", 3, 0, 0));
        // Наступний імпорт із тією ж назвою – вже новий плейлист.
        assert!(attempt.locked().is_none());
    }

    #[tokio::test]
    async fn rest_is_added_to_the_same_playlist() {
        let engine = fake(|_, _, _| Ok(json!({ "added": true })));
        let written = write_all(&engine, &Mutex::default(), "Мій", Some("PL1".into()), &ids(2), NOW, &[], || true, |_| {}).await.unwrap();
        assert_eq!((written.playlist_id.as_str(), written.added, engine.count("playlistAdd"), engine.calls.locked().len()), ("PL1", 2, 2, 2));
    }

    #[tokio::test]
    async fn cancelling_keeps_what_is_added_and_names_the_rest() {
        let import = Import::default();
        let job = import.begin();
        let engine = fake(|method, _, n| {
            if n == 4 {
                import.begin();
            }
            Ok(match method {
                "playlists" => json!([]),
                "playlistCreate" => json!({ "playlistId": "PL1" }),
                _ => json!({ "added": true }),
            })
        });
        let written = write_all(&engine, &import.attempt, "Мій", None, &ids(505), NOW, &[], || import.live(job), |_| {}).await.unwrap();
        assert_eq!((written.added, written.cancelled), (502, true));
        assert_eq!(written.failed, ["v502", "v503", "v504"]);
    }

    #[tokio::test]
    async fn cancelled_before_creation_writes_nothing() {
        let engine = fake(|_, _, _| Ok(Value::Null));
        assert_eq!(write_all(&engine, &Mutex::default(), "Мій", None, &ids(3), NOW, &[], || false, |_| {}).await, Err(String::new()));
        assert!(engine.calls.locked().is_empty());
    }

    #[test]
    fn repeated_and_bad_ids_are_dropped() {
        let raw = ["a", "b", "a", "", "x y"].map(String::from).to_vec();
        assert_eq!(unique(raw), ["a", "b"]);
    }
}
