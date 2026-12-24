//! Відтворення: стан для інтерфейсу, черга, перехід між треками, сесія, статистика прослуховувань, Last.fm, тексти.

use crate::*;

const LYRICS_CACHE_LIMIT: usize = 200;
/// Пауза перед повтором тексту після помилки: 30 с → 2 хв → 10 хв.
const LYRICS_RETRY: [u64; 3] = [30, 120, 600];
const SESSION_EVERY: Duration = Duration::from_secs(10);
const LASTFM_RETRY: Duration = Duration::from_secs(10 * 60);

pub(crate) fn now_playing(shared: &Shared) -> NowPlaying {
    let engine = shared.engine.locked().clone();
    let pb = shared.playback.locked();
    let track = pb.current().cloned();
    let mut out = NowPlaying {
        service: pb.service,
        index: pb.index,
        queue_len: pb.queue.len(),
        shuffle: pb.shuffle,
        repeat: pb.repeat.clone(),
        volume: pb.volume,
        // У Spotify це дозвіл змінювати бібліотеку: без нього лайк не поставити.
        logged_in: if pb.service == Source::Spotify { shared.spotify_edit.load(Ordering::Relaxed) } else { engine.logged_in },
        ready: engine.ready || pb.service == Source::Spotify,
        offline: shared.engine_down.load(Ordering::Relaxed) && pb.service == Source::Youtube,
        paused: true,
        status: "idle".into(),
        ..Default::default()
    };
    if let Some(track) = track {
        let engine = if track.is_spotify() { shared.spotify.locked().clone() } else { engine };
        let same = engine.video_id == track.video_id;
        out.duration = track.duration;
        if engine.ad {
            out.status = "ad".into();
            out.paused = engine.status == "paused";
        } else if same && pb.started {
            out.position = engine.position;
            if engine.duration > 0.0 {
                out.duration = engine.duration;
            }
            out.status = match engine.status.as_str() {
                "playing" | "buffering" | "paused" => engine.status.clone(),
                _ => "paused".into(),
            };
            out.paused = !matches!(engine.status.as_str(), "playing" | "buffering");
        } else if pb.loading {
            out.status = "loading".into();
            out.paused = false;
        } else {
            out.status = "paused".into();
            if let Some(resume) = shared.resume.locked().as_ref().filter(|r| r.video_id == track.video_id) {
                out.position = resume.start;
            }
        }
        let rating = shared.rating.locked();
        if rating.0 == track.video_id {
            out.rating = rating.1.clone();
        }
        out.offset = offsets::get(shared, &track.video_id);
        out.track = Some(track);
    }
    out
}

pub(crate) fn emit_player(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let np = now_playing(&shared);

    let (show_status, show_line) = {
        let cfg = shared.config.locked();
        // Прослуховування у Spotify Discord показує сам, з акаунта: наша картка була б другою.
        let wanted = if np.service == Source::Spotify { cfg.discord_spotify } else { cfg.discord_enabled };
        let show = wanted && !cfg.private_mode;
        (show, show && cfg.discord_lyrics)
    };
    let lyrics = {
        let lyrics = shared.lyrics.locked();
        let ours = np.track.as_ref().is_some_and(|t| t.video_id == lyrics.key);
        if show_line && ours && lyrics.status == "synced" { shared.discord.cues(&lyrics) } else { Default::default() }
    };
    // Той самий знак ручного зсуву, що в ui/now.js; рядок з'являється на 0,3 с раніше за голос.
    let zero = {
        let seen = if np.service == Source::Spotify { &shared.spotify_seen } else { &shared.engine_seen }.locked().filter(|_| np.status == "playing");
        let position = np.position + seen.map(|t| t.elapsed().as_secs_f64().min(5.0)).unwrap_or(0.0) + np.offset + 0.3;
        Instant::now().checked_sub(Duration::from_secs_f64(position.max(0.0))).unwrap_or_else(Instant::now)
    };
    let presence = match (&np.track, np.paused, np.status.as_str()) {
        _ if !show_status => None,
        // Без id, обкладинки й кімнати: посилатися на локальний файл нікуди.
        (Some(track), false, "playing" | "buffering") if track.is_local() => Some(discord::Presence {
            spotify: false,
            title: track.title.clone(),
            artist: track.lead_artist(),
            album: track.album_name(),
            cover: String::new(),
            video_id: String::new(),
            started_at: discord::now_unix() - np.position.round() as i64,
            duration: np.duration.round() as i64,
            lyrics,
            zero,
            listen: String::new(),
            company: String::new(),
            lang: i18n::current(),
        }),
        (Some(track), false, "playing" | "buffering") => Some(discord::Presence {
            title: track.title.clone(),
            artist: track.lead_artist(),
            album: track.album_name(),
            cover: track.cover.clone(),
            video_id: track.video_id.clone(),
            spotify: track.is_spotify(),
            started_at: discord::now_unix() - np.position.round() as i64,
            duration: np.duration.round() as i64,
            lyrics,
            zero,
            listen: listen::share_url(app).unwrap_or_default(),
            company: listen::company(app),
            lang: i18n::current(),
        }),
        _ => None,
    };
    // Наступний трек ще вантажиться: стара картка мить почекає, щоб не витрачати оновлення на її зникнення.
    shared.discord.update(presence, show_status && np.status == "loading");
    #[cfg(windows)]
    taskbar::update(app, np.track.is_some(), np.paused, &np.status, np.position, np.duration);
    #[cfg(windows)]
    media::update(app);
    let _ = app.emit("player-state", &np);
    listen::on_player(app, &np);
    listen::watch_button(app, &np);
    sync::on_player(app, &np);
}

/// Повна черга йде в інтерфейс лише тоді, коли змінився її склад. Зміну поточного треку
/// інтерфейс бачить з `player-state` (поле `index`).
pub(crate) fn emit_queue(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let view = {
        let pb = shared.playback.locked();
        (shared.queue_sent.swap(pb.revision, Ordering::Relaxed) != pb.revision).then(|| QueueView {
            tracks: pb.queue.clone(),
            index: pb.index,
            undo: pb.offered(),
        })
    };
    if let Some(view) = view {
        let _ = app.emit("queue", &view);
    }
    save_session(app, true);
}

pub(crate) fn resend_queue(app: &AppHandle) {
    app.state::<Shared>().queue_sent.store(u64::MAX, Ordering::Relaxed);
    emit_queue(app);
}

pub(crate) fn load_current(app: &AppHandle) {
    app.state::<Shared>().resume.locked().take();
    load_track(app, None);
}

pub(crate) fn load_track(app: &AppHandle, from: Option<(f64, bool)>) {
    let shared = app.state::<Shared>();
    let generation = shared.load_generation.fetch_add(1, Ordering::Relaxed) + 1;
    let current = {
        let mut pb = shared.playback.locked();
        pb.started = false;
        pb.loading = false;
        pb.current().map(|t| (t.video_id.clone(), t.is_spotify()))
    };
    let Some((id, spotify)) = current else { return };
    // Гість «Слухати разом» грає рівно те, що хост (його Nota вже вибрала аудіоверсію): інша версія – інший таймінг.
    // У Spotify відеокліпів замість пісень немає, у локального файлу – аудіоверсії.
    if spotify || playback::is_local(&id) || listen::is_guest(app) {
        start_track(app, from, None);
        return;
    }
    let cached = shared.audio.locked().get(&id).cloned();
    if let Some(song) = cached {
        start_track(app, from, song);
        return;
    }
    emit_player(app);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let song = audio_version(&handle, &id).await;
        let shared = handle.state::<Shared>();
        let current = shared.playback.locked().current().map(|t| t.video_id.clone());
        if shared.load_generation.load(Ordering::Relaxed) != generation || current.as_deref() != Some(id.as_str()) {
            return;
        }
        start_track(&handle, from, song);
    });
}

async fn audio_version(app: &AppHandle, video_id: &str) -> Option<Track> {
    let shared = app.state::<Shared>();
    if let Some(hit) = shared.audio.locked().get(video_id) {
        return hit.clone();
    }
    let call = engine_call(app, "audioVersion", vec![Value::from(video_id)]);
    let value = tokio::time::timeout(Duration::from_secs(8), call).await.ok()?.ok()?;
    let song = serde_json::from_value::<Option<Track>>(value).ok()?.filter(|s| s.video_id != video_id);
    let mut cache = shared.audio.locked();
    if cache.len() > 2000 {
        cache.clear();
    }
    if let Some(song) = &song {
        cache.insert(song.video_id.clone(), None);
    }
    cache.insert(video_id.to_string(), song.clone());
    song
}

/// Заздалегідь дізнається про наступний трек: аудіоверсію і, якщо треба минати дизлайки, оцінку.
fn prefetch_next(app: &AppHandle) {
    let shared = app.state::<Shared>();
    if service::is_spotify(&shared) {
        return prefetch_radio(app);
    }
    let Some(id) = shared.playback.locked().upcoming().map(|t| t.video_id.clone()) else { return };
    let rate = shared.config.locked().skip_disliked && shared.engine.locked().logged_in;
    if playback::is_local(&id) || (!rate && shared.audio.locked().contains_key(&id)) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let song = audio_version(&handle, &id).await;
        if !rate {
            return;
        }
        // Оцінку має та версія, що гратиме, а в черзі поки стоїть початкова.
        let playing = song.map_or_else(|| id.clone(), |s| s.video_id);
        if let Some(status) = rating_of(&handle, &playing).await {
            remember_rating(&handle.state::<Shared>(), &id, &status);
        }
    });
}

/// Останній трек черги Spotify: радіо, яке заграє після нього, збираємо зараз – потім буде вже готове.
fn prefetch_radio(app: &AppHandle) {
    let shared = app.state::<Shared>();
    // Гість «Слухати разом» чекає наступного від хоста.
    if listen::is_guest(app) {
        return;
    }
    let last = {
        let pb = shared.playback.locked();
        pb.current().filter(|_| pb.upcoming().is_none()).map(|t| t.video_id.clone())
    };
    let Some(id) = last.filter(|_| shared.config.locked().autoplay_radio && !spotify::silent(app)) else { return };
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = radio_tracks(&handle, id).await;
    });
}

async fn rating_of(app: &AppHandle, video_id: &str) -> Option<String> {
    let value = engine_call(app, "rating", vec![Value::from(video_id)]).await.ok()?;
    let status = value.get("status").and_then(Value::as_str).unwrap_or("INDIFFERENT").to_string();
    remember_rating(&app.state::<Shared>(), video_id, &status);
    Some(status)
}

pub(crate) fn remember_rating(shared: &Shared, video_id: &str, status: &str) {
    let mut disliked = shared.disliked.locked();
    if disliked.len() > 2000 {
        disliked.clear();
    }
    disliked.insert(video_id.to_string(), status == "DISLIKE");
}

/// Переводить чергу на наступний трек; автоматично – повз дизлайки, якщо так налаштовано.
pub(crate) fn next_in_queue(shared: &Shared, auto: bool) -> bool {
    if !auto || !shared.config.locked().skip_disliked {
        return shared.playback.locked().go_next(auto);
    }
    if service::is_spotify(shared) {
        return shared.playback.locked().go_next_liked(|id| Some(shared.dislikes.contains(id)));
    }
    let disliked = shared.disliked.locked();
    shared.playback.locked().go_next_liked(|id| disliked.get(id).copied())
}

/// Де зараз поточний трек і чи він на паузі. Поки трек чекає в `Resume`, двигун про це не знає.
fn place(shared: &Shared, np: &NowPlaying) -> (f64, bool) {
    let current = np.track.as_ref().map(|t| t.video_id.as_str()).unwrap_or_default();
    let resume = shared.resume.locked();
    resume.as_ref().filter(|r| r.video_id == current).map_or((np.position, np.paused), |r| (r.start, r.paused))
}

/// Місце в черзі, яку ось-ось замінять. None – гість «Слухати разом»: там грає черга хоста, а не його.
pub(crate) fn undo_place(app: &AppHandle) -> Option<(f64, bool)> {
    let shared = app.state::<Shared>();
    (!listen::is_guest(app)).then(|| place(&shared, &now_playing(&shared)))
}

/// Чергу щойно замінили: запам'ятовує, де грала попередня. Кнопку «Повернути» інтерфейс малює з `QueueView.undo`,
/// тож кликати до `emit_queue`.
pub(crate) fn offer_undo(shared: &Shared, place: Option<(f64, bool)>) {
    if let Some((position, paused)) = place {
        shared.playback.locked().offer_undo(position, paused);
    }
}

fn start_track(app: &AppHandle, mut from: Option<(f64, bool)>, song: Option<Track>) {
    let shared = app.state::<Shared>();
    if let Some(song) = song {
        let new = song.video_id.clone();
        let old = {
            let mut pb = shared.playback.locked();
            let old = pb.current().map(|t| t.video_id.clone()).unwrap_or_default();
            pb.replace_current(song).then_some(old)
        };
        if let Some(old) = old {
            from = from.map(|(_, paused)| (0.0, paused));
            if let Some(resume) = shared.resume.locked().as_mut().filter(|r| r.video_id == old) {
                resume.video_id = new;
                resume.start = 0.0;
            }
        }
    }
    let (track, volume) = {
        let mut pb = shared.playback.locked();
        pb.loading = true;
        pb.failed.clear();
        (pb.current().cloned(), pb.volume)
    };
    let Some(track) = track else { return };
    let continued = from.is_some()
        && shared.listening.locked().progress().is_some_and(|(id, _, _)| id == track.video_id);
    if !continued {
        record_listen(app, Some(track.clone()));
    }
    fetch_rating(app, track.video_id.clone());
    if !track.is_spotify() {
        // Звучить лише одне джерело: інше замовкає до того, як почне це.
        player_cmd(app, !track.is_local(), "stop", &Value::Null);
    }
    if track.is_spotify() {
        spotify::load(app, &track, from.map_or(0.0, |(start, _)| start));
    } else if player_dormant(app) {
        // Сторінка двигуна спить чи ще вантажиться: команда «load» їй не дійде. Трек чекає в `Resume`,
        // і `resume_session` увімкне його, щойно двигун звітує «готовий».
        let (start, paused) = from.unwrap_or((0.0, false));
        *shared.resume.locked() = Some(Resume { video_id: track.video_id.clone(), start, paused, sent: false });
        wake_player(app);
    } else {
        engine_cmd(app, "volume", &Value::from(volume));
        engine_cmd(app, "compressor", &Value::from(shared.config.locked().compressor));
        engine_cmd(app, "normalize", &Value::from(shared.config.locked().normalize));
        sound::push(app, &shared.config.locked());
        engine_cmd(app, "crossfade", &Value::from(shared.config.locked().crossfade));
        timer::push(app);
        engine_cmd(app, "lang", &Value::from(i18n::current()));
        let mut load = serde_json::json!({ "id": track.video_id, "title": track.title, "duration": track.duration });
        if let Some((start, paused)) = from {
            load["start"] = Value::from(start);
            load["paused"] = Value::from(paused);
        }
        engine_cmd(app, "load", &load);
        if track.is_local() {
            local::announce(app, &track);
        }
    }

    let fresh = lyrics::Lyrics::with_status(&track.video_id, "loading");
    *shared.lyrics.locked() = fresh.clone();
    let _ = app.emit("lyrics", &fresh);
    request_lyrics(app, &track, track.duration);

    emit_player(app);
    emit_queue(app);
    prefetch_next(app);
}

/// Будить вікно, яке має грати поточний трек.
fn wake_player(app: &AppHandle) {
    if plays_local(&app.state::<Shared>()) {
        local::open(app);
    } else {
        wake_engine(app);
    }
}

pub(crate) fn stop_playback(app: &AppHandle) {
    let shared = app.state::<Shared>();
    {
        let mut pb = shared.playback.locked();
        pb.started = false;
        pb.loading = false;
    }
    source_cmd(app, "pause", 0.0);
    record_listen(app, None);
    emit_player(app);
}

/// Команда плеєру ввімкненого сервісу.
pub(crate) fn source_cmd(app: &AppHandle, action: &str, value: f64) {
    if service::is_spotify(&app.state::<Shared>()) {
        spotify::control(app, action, value);
    } else {
        engine_cmd(app, action, &Value::from(value));
    }
}

fn record_listen(app: &AppHandle, next: Option<Track>) {
    let shared = app.state::<Shared>();
    // Без Premium трек у Nota не заграє: «Зараз слухає» було б неправдою.
    let started = next.clone().filter(|track| !track.is_spotify() || !spotify::silent(app));
    let done = {
        let mut session = shared.listening.locked();
        match next {
            Some(track) => session.begin(track, stats::now_unix()),
            None => session.finish(),
        }
    };
    let lastfm_session = {
        let cfg = shared.config.locked();
        if cfg.private_mode { String::new() } else { cfg.lastfm_session.clone() }
    };
    if !lastfm_session.is_empty() {
        // У файлу без тегів виконавця немає – Last.fm таке не приймає.
        let named = |track: &Track| !track.artist.trim().is_empty();
        if let Some(p) = done.as_ref().filter(|p| named(&p.track) && lastfm::counts(p.seconds, p.track.duration)) {
            shared.scrobbles.push(lastfm::Scrobble { song: lastfm_song(&p.track), at: p.at });
        }
        let playing = started.as_ref().filter(|t| named(t)).map(lastfm_song);
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            lastfm_sync(&handle, &lastfm_session, playing).await;
        });
    }
    if let Some(play) = done {
        shared.history.append(play);
        let _ = app.emit("history", ());
    }
}

/// Шле невідправлені скробли й «Зараз слухає». Недійсну сесію (код 9) скидає й каже інтерфейсу.
pub(crate) async fn lastfm_sync(app: &AppHandle, session: &str, playing: Option<lastfm::Song>) {
    let shared = app.state::<Shared>();
    let http = shared.http.clone();
    let mut result = shared.scrobbles.flush(&http, session).await;
    if let (Ok(()), Some(song)) = (&result, playing) {
        result = lastfm::now_playing(&http, session, &song).await;
    }
    let Err(error) = result else { return };
    log::warn!("{}", error.message);
    if !error.invalid_session() {
        return;
    }
    let expired = {
        let mut cfg = shared.config.locked();
        let same = cfg.lastfm_session == session;
        if same {
            cfg.lastfm_user.clear();
            cfg.lastfm_session.clear();
            config::save(app, &cfg);
        }
        same
    };
    if expired {
        let _ = app.emit("lastfm-expired", ());
    }
}

/// Повторює відправку черги скроблів, якщо мережа зникала.
pub(crate) fn retry_scrobbles(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(LASTFM_RETRY).await;
            let shared = handle.state::<Shared>();
            let session = shared.config.locked().lastfm_session.clone();
            if !session.is_empty() && !shared.scrobbles.is_empty() {
                lastfm_sync(&handle, &session, None).await;
            }
        }
    });
}

pub(crate) fn lastfm_song(track: &Track) -> lastfm::Song {
    lastfm::Song {
        artist: track.lead_artist(),
        title: track.title.clone(),
        album: track.album_name(),
        duration: track.duration.round() as u32,
    }
}

fn fetch_rating(app: &AppHandle, video_id: String) {
    let shared = app.state::<Shared>();
    let spotify = service::is_spotify(&shared);
    if playback::is_local(&video_id) || (!spotify && !shared.engine.locked().logged_in) || shared.rating.locked().0 == video_id {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let status = if spotify {
            spotify::rating(&handle, &video_id).await
        } else {
            rating_of(&handle, &video_id).await
        };
        let Some(status) = status else { return };
        let shared = handle.state::<Shared>();
        // Запізніла відповідь про трек, який уже змінився, нового не стосується.
        if shared.playback.locked().current().is_none_or(|t| t.video_id != video_id) {
            return;
        }
        *shared.rating.locked() = (video_id, status.clone());
        if skip_current(&handle, &status) {
            advance(&handle, true);
        } else {
            emit_player(&handle);
        }
    });
}

/// Оцінка прийшла, коли трек уже ввімкнувся: чи йти далі. На паузі лишаємось, щоб музика не заграла сама.
fn skip_current(app: &AppHandle, status: &str) -> bool {
    let shared = app.state::<Shared>();
    if status != "DISLIKE" {
        shared.playback.locked().played();
        return false;
    }
    let on = shared.config.locked().skip_disliked;
    let paused = place(&shared, &now_playing(&shared)).1;
    on && !paused && !listen::is_guest(app) && shared.playback.locked().skip()
}

pub(crate) fn advance(app: &AppHandle, auto: bool) {
    let shared = app.state::<Shared>();
    let (moved, last_id) = {
        let last = shared.playback.locked().current().map(|t| t.video_id.clone()).unwrap_or_default();
        (next_in_queue(&shared, auto), last)
    };
    if moved {
        load_current(app);
        return;
    }
    let radio = shared.config.locked().autoplay_radio;
    if !radio || last_id.is_empty() {
        stop_playback(app);
        return;
    }
    let generation = {
        let mut pb = shared.playback.locked();
        if pb.radio_pending {
            return;
        }
        pb.radio_pending = true;
        pb.generation
    };
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let tracks = radio_tracks(&handle, last_id).await;
        let shared = handle.state::<Shared>();
        let started = {
            let mut pb = shared.playback.locked();
            pb.radio_pending = false;
            // Поки радіо збиралось, користувач увімкнув іншу чергу або повернув попередню.
            if pb.generation != generation {
                return;
            }
            pb.append_and_jump(tracks)
        };
        if started {
            load_current(&handle);
        } else {
            stop_playback(&handle);
        }
    });
}

/// Радіо від треку засобами ввімкненого сервісу (без нещодавно чутого, якщо лишається з чого вибрати).
pub(crate) async fn radio_tracks(app: &AppHandle, seed: String) -> Vec<Track> {
    // Без Premium черга не зіграє, а радіо коштує запитів із невеликої квоти.
    if service::is_spotify(&app.state::<Shared>()) && spotify::silent(app) {
        return Vec::new();
    }
    let tracks: Vec<Track> = engine_call(app, "radio", vec![Value::from(seed)])
        .await
        .ok()
        .and_then(|v| v.get("tracks").cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    without_recent(&app.state::<Shared>(), tracks)
}

pub(crate) fn go_previous(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let position = now_playing(&shared).position;
    if position > 4.0 {
        seek_to(app, 0.0);
        return;
    }
    let moved = shared.playback.locked().go_previous();
    if moved {
        load_current(app);
    } else {
        seek_to(app, 0.0);
    }
}

/// Поки двигун спить (а трек Spotify ще не ввімкнено), перемотування запам'ятовує позицію, з якої трек увімкнеться.
fn seek_to(app: &AppHandle, position: f64) {
    let shared = app.state::<Shared>();
    let waiting = if service::is_spotify(&shared) { !shared.playback.locked().started } else { player_dormant(app) };
    if !waiting {
        source_cmd(app, "seek", position);
        return;
    }
    if let Some(resume) = shared.resume.locked().as_mut().filter(|r| !r.sent) {
        resume.start = position;
    }
    emit_player(app);
}

fn toggle_play(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (has_track, started) = {
        let pb = shared.playback.locked();
        // Плеєр Spotify вмикається секунду-дві: друге натискання за цей час – це пауза.
        (pb.current().is_some(), pb.started || (pb.loading && pb.service == Source::Spotify))
    };
    if !has_track {
        return;
    }
    if started {
        source_cmd(app, "toggle", 0.0);
    } else if !resume_session(app, true) {
        load_current(app);
    }
}

pub(crate) fn resume_session(app: &AppHandle, play: bool) -> bool {
    let shared = app.state::<Shared>();
    let current = shared.playback.locked().current().map(|t| t.video_id.clone());
    let spotify = service::is_spotify(&shared);
    let local = plays_local(&shared);
    let ready = spotify || (!player_dormant(app) && (local || shared.engine.locked().ready));
    let mut paused = false;
    let from = {
        let mut slot = shared.resume.locked();
        let Some(resume) = slot.as_mut().filter(|r| Some(&r.video_id) == current.as_ref()) else {
            return false;
        };
        if play {
            resume.paused = false;
        }
        paused |= resume.paused;
        // Плеєр Spotify не вміє завантажити трек на паузі: він чекає тут, поки його не ввімкнуть.
        if !ready || (resume.sent && !play) || (spotify && resume.paused) {
            None
        } else {
            resume.sent = true;
            Some((resume.start, resume.paused))
        }
    };
    match from {
        Some(from) => load_track(app, Some(from)),
        // Двигун не готовий: на старті він і так вантажиться, а приспаний треба розбудити.
        // Вікно локальних файлів заради паузи не відкриваємо.
        None if !ready && !(local && paused) => wake_player(app),
        None => {}
    }
    true
}

/// Вантажить поточний трек з потрібного місця, за потреби на паузі: тоді він чекає в `Resume`, як після запуску.
pub(crate) fn load_at(app: &AppHandle, start: f64, paused: bool) {
    let shared = app.state::<Shared>();
    let current = {
        let mut pb = shared.playback.locked();
        pb.started = false;
        pb.loading = false;
        pb.current().map(|t| t.video_id.clone())
    };
    if paused && service::is_spotify(&shared) {
        spotify::control(app, "pause", 0.0);
    }
    *shared.resume.locked() = current.map(|video_id| Resume { video_id, start, paused, sent: false });
    resume_session(app, false);
    emit_player(app);
}

pub(crate) fn save_session(app: &AppHandle, force: bool) {
    write_session(app, force, false);
}

/// Стирає збережену чергу сервісу; запис, який ще чекає у фоні, її не поверне.
pub(crate) fn forget_session(app: &AppHandle, service: Source) {
    let shared = app.state::<Shared>();
    let Some(path) = &shared.session else { return };
    let mut written = shared.session_written.locked();
    let seq = shared.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
    *written = (seq, seq);
    session::forget(&session::path(path, service));
}

/// Черга й індекс ідуть у session.json лише після зміни; позиція – у маленький position.json.
/// Пише фоновий потік; `now` – на виході, коли чекати нема коли.
pub(crate) fn write_session(app: &AppHandle, force: bool, now: bool) {
    let shared = app.state::<Shared>();
    let Some(path) = shared.session.clone() else { return };
    let np = now_playing(&shared);
    let current = np.track.as_ref().map(|t| t.video_id.clone()).unwrap_or_default();
    let (position, _) = place(&shared, &np);
    let listen = shared.listening.locked().progress().and_then(|(id, at, seconds)| {
        (id == current).then(|| session::Listen { video_id: id.to_string(), at, seconds })
    });
    let spot = session::Spot { video_id: current, position, listen };
    let mut mark = shared.session_mark.locked();
    if !force && mark.at.is_some_and(|at| at.elapsed() < SESSION_EVERY) {
        return;
    }
    let path = session::path(&path, np.service);
    let saved = {
        let pb = shared.playback.locked();
        // Поки ми збирали стан, сервіс перемкнули: чергу нового не можна записати у файл старого.
        if pb.service != np.service {
            return;
        }
        let key = (pb.revision, pb.index);
        (now || mark.queue != Some(key)).then(|| {
            mark.queue = Some(key);
            session::Saved { queue: pb.queue.clone(), index: pb.index, position, listen: spot.listen.clone() }
        })
    };
    if !now && saved.is_none() && mark.spot == spot {
        return;
    }
    mark.at = Some(Instant::now());
    mark.spot = spot.clone();
    drop(mark);
    let seq = shared.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let handle = app.clone();
    let job = move || {
        let shared = handle.state::<Shared>();
        let mut written = shared.session_written.locked();
        if let Some(saved) = saved.filter(|_| seq > written.0) {
            session::save(&path, &saved);
            written.0 = seq;
        }
        if seq > written.1 {
            session::save_spot(&path, &spot);
            written.1 = seq;
        }
    };
    if now {
        job();
    } else {
        tauri::async_runtime::spawn_blocking(job);
    }
}

pub(crate) fn quit_app(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let resume = shared.config.locked().resume != "off";
    if !resume {
        record_listen(app, None);
    }
    write_session(app, true, true);
    save_playback_prefs(app);
    save_window(app);
    sync::push_final(app);
    app.exit(0);
}

pub(crate) fn restore_session(
    cfg: &config::Config,
    path: Option<&std::path::Path>,
    history: &stats::History,
) -> (Playback, stats::Session, Option<Resume>) {
    let mut playback = Playback::new(cfg.volume, cfg.shuffle, &cfg.repeat);
    playback.service = cfg.service;
    let mut listening = stats::Session::default();
    let saved = path.map(|path| session::load(&session::path(path, cfg.service))).unwrap_or_default();
    if let (Some(track), Some(listen)) = (saved.current(), saved.listen.as_ref()) {
        if listen.video_id == track.video_id {
            listening.resume(track.clone(), listen.at, listen.seconds);
        }
    }
    let start = saved.position;
    let index = saved.index.unwrap_or(0);
    let restored = cfg.resume != "off" && playback.replace(saved.queue, index);
    let resume = restored.then(|| playback.current()).flatten().map(|track| Resume {
        video_id: track.video_id.clone(),
        start,
        paused: cfg.resume != "play",
        sent: false,
    });
    if resume.is_none() {
        if let Some(play) = listening.finish() {
            history.append(play);
        }
    }
    (playback, listening, resume)
}

fn save_playback_prefs(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (volume, shuffle, repeat) = {
        let pb = shared.playback.locked();
        (pb.volume, pb.shuffle, pb.repeat.clone())
    };
    let mut cfg = shared.config.locked();
    cfg.volume = volume;
    cfg.shuffle = shuffle;
    cfg.repeat = repeat;
    config::save(app, &cfg);
}

/// Повзунок гучності шле значення на кожен рух: конфіг пишемо через секунду тиші.
fn save_prefs_later(app: &AppHandle) {
    let generation = app.state::<Shared>().prefs_moves.fetch_add(1, Ordering::Relaxed) + 1;
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if handle.state::<Shared>().prefs_moves.load(Ordering::Relaxed) == generation {
            save_playback_prefs(&handle);
        }
    });
}

pub(crate) fn do_control(app: &AppHandle, action: &str, value: Option<f64>) {
    let shared = app.state::<Shared>();
    let value = value.filter(|v| v.is_finite());
    // Гість «Слухати разом» керує лише гучністю: решту вирішує хост.
    if action != "volume" && listen::is_guest(app) {
        return;
    }
    let spotify = service::is_spotify(&shared);
    // Дія відтворення будить приспаний двигун (пульт, Krai, трей, гарячі клавіші, медіаклавіші).
    if !spotify && matches!(action, "toggle" | "next" | "previous" | "seek") && !plays_local(&shared) {
        wake_engine(app);
    }
    match action {
        "toggle" => toggle_play(app),
        "pause" if !spotify && player_dormant(app) => {
            if let Some(resume) = shared.resume.locked().as_mut() {
                resume.paused = true;
            }
            emit_player(app);
        }
        "pause" => source_cmd(app, "pause", 0.0),
        "next" => advance(app, false),
        "previous" => go_previous(app),
        "seek" => {
            if let Some(v) = value {
                seek_to(app, v.max(0.0));
            }
        }
        "volume" => {
            let volume = value.unwrap_or(100.0).clamp(0.0, 100.0).round() as u32;
            shared.playback.locked().volume = volume;
            engine_cmd(app, "volume", &Value::from(volume));
            if spotify {
                spotify::control(app, "volume", f64::from(volume));
            }
            save_prefs_later(app);
            emit_player(app);
        }
        "shuffle" => {
            {
                let mut pb = shared.playback.locked();
                pb.shuffle = !pb.shuffle;
                pb.history.clear();
            }
            save_playback_prefs(app);
            emit_player(app);
        }
        "repeat" => {
            {
                let mut pb = shared.playback.locked();
                pb.repeat = match pb.repeat.as_str() {
                    "off" => "all",
                    "all" => "one",
                    _ => "off",
                }
                .to_string();
            }
            save_playback_prefs(app);
            emit_player(app);
        }
        _ => {}
    }
}

pub(crate) fn request_lyrics(app: &AppHandle, track: &Track, duration: f64) {
    if duration < 1.0 {
        return;
    }
    let shared = app.state::<Shared>();
    let key = track.video_id.as_str();
    if let Some(hit) = shared.cache.locked().get(key) {
        let mut current = shared.lyrics.locked();
        if current.key != key || current.status == "loading" {
            *current = hit.clone();
            drop(current);
            let _ = app.emit("lyrics", hit);
        }
        return;
    }
    {
        let mut request = shared.lyrics_request.locked();
        if request.key != key {
            *request = LyricsRequest { key: key.to_string(), ..Default::default() };
        } else if request.busy || request.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        request.busy = true;
    }
    let key = key.to_string();
    let query = lyrics::Query {
        title: track.title.clone(),
        artist: track.lead_artist(),
        guests: track.artists.iter().skip(1).map(|artist| artist.name.clone()).collect(),
        album: track.album_name(),
        duration,
        spotify: track.is_spotify(),
    };
    let http = shared.http.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = fetch_lyrics(&handle, &http, &key, &query).await;
        let shared = handle.state::<Shared>();
        {
            let mut request = shared.lyrics_request.locked();
            if request.key == key {
                request.busy = false;
                if found.status == "error" {
                    let wait = LYRICS_RETRY[request.failures.min(LYRICS_RETRY.len() - 1)];
                    request.failures += 1;
                    request.retry_at = Some(Instant::now() + Duration::from_secs(wait));
                }
            }
        }
        if found.status != "error" {
            let mut cache = shared.cache.locked();
            if cache.len() >= LYRICS_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(key, found.clone());
        }
        publish_lyrics(&handle, found);
    });
}

fn publish_lyrics(app: &AppHandle, found: lyrics::Lyrics) {
    let shared = app.state::<Shared>();
    let mut current = shared.lyrics.locked();
    if current.key == found.key {
        *current = found;
        let _ = app.emit("lyrics", &*current);
    }
}

/// Рядковий текст (YouTube Music / LRCLIB) показуємо, щойно він є; пословний з BetterLyrics
/// приходить окремим оновленням і заміняє його.
async fn fetch_lyrics(app: &AppHandle, http: &reqwest::Client, key: &str, query: &lyrics::Query) -> lyrics::Lyrics {
    use futures_util::future::{select, Either};
    if playback::is_local(key) {
        let (handle, id) = (app.clone(), key.to_string());
        let own = tauri::async_runtime::spawn_blocking(move || local::lyrics(&handle, &id)).await.ok().flatten();
        return match own {
            Some(found) => found,
            None if query.artist.trim().is_empty() => lyrics::Lyrics::with_status(key, "none"),
            None => lyrics::fetch(http, key, query).await,
        };
    }
    let ytm = Box::pin(async {
        // У режимі Spotify сторінку YouTube Music не чіпаємо.
        if query.spotify {
            return None;
        }
        let call = engine_call(app, "lyrics", vec![Value::from(key)]);
        match tokio::time::timeout(Duration::from_secs(15), call).await {
            Ok(Ok(value)) => lyrics::parse_ytm(value),
            _ => None,
        }
    });
    let lrclib = Box::pin(lyrics::fetch(http, key, query));
    let lines = Box::pin(async move {
        match select(ytm, lrclib).await {
            Either::Left((ytm, lrclib)) => match ytm.as_ref().and_then(|y| y.synced(key)) {
                Some(found) => found,
                None => lyrics::combine(key, ytm.as_ref(), lrclib.await),
            },
            Either::Right((lrclib, ytm)) => lyrics::combine(key, ytm.await.as_ref(), lrclib),
        }
    });
    let words = Box::pin(lyrics::better(http, key, query));
    match select(words, lines).await {
        // Пословний прийшов перший: показуємо одразу, лише якщо він узгоджений з треком. Інакше
        // чекаємо рядковий і, якщо то YTM-synced, віддаємо перевагу йому (чужий майстеринг зсуває текст).
        Either::Left((Some(found), _lines)) if lyrics::fits(&found, query.duration) => found,
        Either::Left((Some(found), lines)) => lyrics::prefer(Some(found), lines.await, query.duration),
        Either::Left((None, lines)) => lines.await,
        Either::Right((lines, words)) => {
            if !lines.lines.is_empty() || !lines.plain.is_empty() {
                publish_lyrics(app, lines.clone());
            }
            lyrics::prefer(words.await, lines, query.duration)
        }
    }
}

pub(crate) fn recent_set(plays: &[stats::Play], hours: u32) -> std::collections::HashSet<String> {
    let since = stats::now_unix() - i64::from(hours) * 3600;
    plays.iter().filter(|p| p.at >= since).map(|p| p.track.video_id.clone()).collect()
}

fn without_recent(shared: &Shared, tracks: Vec<Track>) -> Vec<Track> {
    let recent = shared.history.read(|plays| recent_set(plays, 3));
    let fresh: Vec<Track> = tracks.iter().filter(|t| !recent.contains(&t.video_id)).cloned().collect();
    if fresh.len() >= 5 { fresh } else { tracks }
}
