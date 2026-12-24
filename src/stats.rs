use crate::playback::Track;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const MIN_SECONDS: f64 = 30.0;
const MAX_GAP: f64 = 3.0;
const TOP_TRACKS: usize = 20;
const TOP_ARTISTS: usize = 12;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Play {
    pub at: i64,
    pub seconds: u32,
    pub track: Track,
}

pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Default)]
pub struct Session {
    track: Option<Track>,
    started_at: i64,
    seconds: f64,
    last: Option<Instant>,
}

impl Session {
    pub fn begin(&mut self, track: Track, at: i64) -> Option<Play> {
        let done = self.finish();
        self.track = Some(track);
        self.started_at = at;
        done
    }

    pub fn tick(&mut self, playing: bool, now: Instant) {
        if !playing {
            self.last = None;
            return;
        }
        if let Some(last) = self.last {
            self.seconds += now.duration_since(last).as_secs_f64().min(MAX_GAP);
        }
        self.last = Some(now);
    }

    pub fn progress(&self) -> Option<(&str, i64, f64)> {
        self.track.as_ref().map(|track| (track.video_id.as_str(), self.started_at, self.seconds))
    }

    pub fn resume(&mut self, track: Track, at: i64, seconds: f64) {
        self.track = Some(track);
        self.started_at = at;
        self.seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
        self.last = None;
    }

    pub fn finish(&mut self) -> Option<Play> {
        let seconds = std::mem::take(&mut self.seconds);
        self.last = None;
        let track = self.track.take()?;
        let half = track.duration > 0.0 && seconds >= (track.duration * 0.5).max(10.0);
        (seconds >= MIN_SECONDS || half).then(|| Play {
            at: self.started_at,
            seconds: seconds.round() as u32,
            track,
        })
    }
}

fn append(path: &Path, play: &Play) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let Ok(line) = serde_json::to_string(play) else { return };
    let result = OpenOptions::new().create(true).read(true).append(true).open(path).and_then(|mut file| {
        let mut last = [b'\n'];
        if file.metadata()?.len() > 0 {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
        }
        let lead = if last[0] == b'\n' { "" } else { "\n" };
        writeln!(file, "{lead}{line}")
    });
    if let Err(err) = result {
        log::error!("не вдалося записати статистику: {err}");
    }
}

fn load(path: &Path) -> Vec<Play> {
    fs::read_to_string(path)
        .map(|raw| raw.lines().filter_map(|line| serde_json::from_str(line).ok()).collect())
        .unwrap_or_default()
}

/// `history.jsonl`, розібраний у пам'яті. Один замок і на дописування, і на злиття з телефоном,
/// тож запис не загубиться між читанням і перезаписом файлу.
pub struct History {
    path: Option<PathBuf>,
    plays: Mutex<Option<Vec<Play>>>,
}

impl History {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path, plays: Mutex::new(None) }
    }

    pub fn available(&self) -> bool {
        self.path.is_some()
    }

    fn locked(&self) -> MutexGuard<'_, Option<Vec<Play>>> {
        self.plays.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn loaded<'a>(path: Option<&Path>, slot: &'a mut Option<Vec<Play>>) -> &'a mut Vec<Play> {
        slot.get_or_insert_with(|| path.map(load).unwrap_or_default())
    }

    pub fn read<R>(&self, f: impl FnOnce(&[Play]) -> R) -> R {
        let mut slot = self.locked();
        f(Self::loaded(self.path.as_deref(), &mut slot))
    }

    pub fn append(&self, play: Play) {
        let mut slot = self.locked();
        let plays = Self::loaded(self.path.as_deref(), &mut slot);
        if let Some(path) = &self.path {
            append(path, &play);
        }
        plays.push(play);
    }

    pub fn merge(&self, incoming: Vec<Play>) -> Vec<Play> {
        let mut slot = self.locked();
        let plays = Self::loaded(self.path.as_deref(), &mut slot);
        let mut known: HashSet<(i64, String)> = plays.iter().map(|p| (p.at, p.track.video_id.clone())).collect();
        let before = plays.len();
        plays.extend(incoming.into_iter().filter(|p| known.insert((p.at, p.track.video_id.clone()))));
        if plays.len() > before {
            plays.sort_by_key(|p| p.at);
            if let Some(path) = &self.path {
                let text: String = plays.iter().filter_map(|p| serde_json::to_string(p).ok()).map(|line| line + "\n").collect();
                if let Err(err) = crate::files::write_atomic(path, text) {
                    log::error!("не вдалося злити статистику з телефона: {err}");
                }
            }
        }
        plays.clone()
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MixSeeds {
    pub favorites: Vec<Track>,
    pub forgotten: Vec<Track>,
    pub known: Vec<String>,
}

pub fn mix_seeds(plays: &[Play], now: i64) -> MixSeeds {
    const LIMIT: usize = 40;
    let mut by_id: HashMap<&str, (u32, u32, i64, &Track)> = HashMap::new();
    // Мікси будує радіо YouTube Music, а від локального файлу його немає.
    for play in plays.iter().filter(|p| !p.track.is_local()) {
        let entry = by_id.entry(play.track.video_id.as_str()).or_insert((0, 0, 0, &play.track));
        if play.at >= now - 30 * 86_400 {
            entry.0 += 1;
        }
        entry.1 += 1;
        entry.2 = entry.2.max(play.at);
    }
    let mut rows: Vec<_> = by_id.values().copied().collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    let mut favorites: Vec<Track> = rows.iter().filter(|r| r.0 > 0).take(LIMIT).map(|r| r.3.clone()).collect();
    if favorites.len() < 10 {
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
        favorites = rows.iter().take(LIMIT).map(|r| r.3.clone()).collect();
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    let forgotten = rows.iter().filter(|r| r.1 >= 2 && r.2 < now - 21 * 86_400).take(LIMIT).map(|r| r.3.clone()).collect();
    MixSeeds { favorites, forgotten, known: by_id.keys().map(|id| id.to_string()).collect() }
}

/// Прослуховування одного сервісу; копія потрібна, лише коли в історії є обидва.
pub fn of_service(plays: &[Play], spotify: bool) -> std::borrow::Cow<'_, [Play]> {
    let own = |play: &&Play| play.track.is_spotify() == spotify;
    if plays.iter().all(|play| own(&play)) {
        plays.into()
    } else {
        plays.iter().filter(own).cloned().collect::<Vec<_>>().into()
    }
}

pub fn recent(plays: &[Play], limit: usize) -> Vec<Track> {
    let mut seen = HashSet::new();
    plays
        .iter()
        .rev()
        .filter(|play| seen.insert(play.track.video_id.as_str()))
        .take(limit)
        .map(|play| play.track.clone())
        .collect()
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopTrack {
    pub track: Track,
    pub plays: u32,
    pub minutes: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopArtist {
    pub name: String,
    pub id: String,
    pub cover: String,
    pub plays: u32,
    pub minutes: u32,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub plays: u32,
    pub minutes: u32,
    pub tracks: u32,
    pub artists: u32,
    pub top_tracks: Vec<TopTrack>,
    pub top_artists: Vec<TopArtist>,
    pub by_hour: Vec<u32>,
    pub since: Option<i64>,
}

pub fn summarize(plays: &[Play], from: i64, offset: i64) -> Summary {
    let mut summary = Summary {
        by_hour: vec![0; 24],
        since: plays.iter().map(|p| p.at).min(),
        ..Default::default()
    };
    let mut seconds_total: u64 = 0;
    let mut by_hour = [0u64; 24];
    let mut tracks: HashMap<&str, (&Track, u32, u64)> = HashMap::new();
    let mut artists: HashMap<String, (String, String, u32, u64)> = HashMap::new();

    for play in plays.iter().filter(|p| p.at >= from) {
        summary.plays += 1;
        seconds_total += u64::from(play.seconds);
        let hour = (play.at + offset).rem_euclid(86_400) / 3600;
        by_hour[hour as usize] += u64::from(play.seconds);

        let entry = tracks.entry(play.track.video_id.as_str()).or_insert((&play.track, 0, 0));
        entry.1 += 1;
        entry.2 += u64::from(play.seconds);

        let named: Vec<(String, String)> = if play.track.artists.is_empty() {
            vec![(play.track.artist.clone(), String::new())]
        } else {
            play.track.artists.iter().map(|a| (a.name.clone(), a.id.clone())).collect()
        };
        for (name, id) in named.into_iter().filter(|(name, _)| !name.trim().is_empty()) {
            let key = if id.is_empty() { name.to_lowercase() } else { id.clone() };
            let entry = artists.entry(key).or_insert((name, id, 0, 0));
            entry.2 += 1;
            entry.3 += u64::from(play.seconds);
        }
    }

    summary.minutes = (seconds_total / 60) as u32;
    summary.by_hour = by_hour.iter().map(|s| (s / 60) as u32).collect();
    summary.tracks = tracks.len() as u32;
    summary.artists = artists.len() as u32;

    let mut top_tracks: Vec<TopTrack> = tracks
        .values()
        .map(|(track, plays, seconds)| TopTrack {
            track: (*track).clone(),
            plays: *plays,
            minutes: (*seconds / 60) as u32,
        })
        .collect();
    top_tracks.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.minutes.cmp(&a.minutes)).then(a.track.title.cmp(&b.track.title)));

    let mut covers: HashMap<&str, &str> = HashMap::new();
    for top in &top_tracks {
        let names = top.track.artists.iter().map(|a| a.name.as_str()).chain(std::iter::once(top.track.artist.as_str()));
        for name in names {
            covers.entry(name).or_insert(top.track.cover.as_str());
        }
    }
    let mut top_artists: Vec<TopArtist> = artists
        .into_values()
        .map(|(name, id, plays, seconds)| {
            let cover = covers.get(name.as_str()).map(|c| c.to_string()).unwrap_or_default();
            TopArtist {
                name,
                id,
                cover,
                plays,
                minutes: (seconds / 60) as u32,
            }
        })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.minutes.cmp(&a.minutes)).then(a.name.cmp(&b.name)));

    top_tracks.truncate(TOP_TRACKS);
    top_artists.truncate(TOP_ARTISTS);
    summary.top_tracks = top_tracks;
    summary.top_artists = top_artists;
    summary
}
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct BestDay {
    pub date: i64,
    pub minutes: u32,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Wrapped {
    pub from: i64,
    pub to: i64,
    #[serde(flatten)]
    pub summary: Summary,
    pub best_day: Option<BestDay>,
    pub streak: u32,
    pub new_artists: u32,
    pub previous_minutes: u32,
}

fn artist_keys(track: &Track) -> Vec<String> {
    if track.artists.is_empty() {
        vec![track.artist.to_lowercase()]
    } else {
        track.artists.iter().map(|a| if a.id.is_empty() { a.name.to_lowercase() } else { a.id.clone() }).collect()
    }
}

pub fn wrapped(plays: &[Play], from: i64, to: i64, offset: i64) -> Wrapped {
    let inside: Vec<Play> = plays.iter().filter(|p| p.at >= from && p.at < to).cloned().collect();
    let mut summary = summarize(&inside, 0, offset);
    summary.since = plays.iter().map(|p| p.at).min();

    let mut days: HashMap<i64, u64> = HashMap::new();
    for play in &inside {
        *days.entry((play.at + offset).div_euclid(86_400)).or_default() += u64::from(play.seconds);
    }
    let best_day = days.iter().max_by_key(|(day, secs)| (**secs, -**day)).map(|(day, secs)| BestDay {
        date: day * 86_400 - offset,
        minutes: (secs / 60) as u32,
    });
    let mut sorted: Vec<i64> = days.keys().copied().collect();
    sorted.sort_unstable();
    let (mut streak, mut run) = (0u32, 0u32);
    for (i, day) in sorted.iter().enumerate() {
        run = if i > 0 && sorted[i - 1] + 1 == *day { run + 1 } else { 1 };
        streak = streak.max(run);
    }

    let before: HashSet<String> = plays.iter().filter(|p| p.at < from).flat_map(|p| artist_keys(&p.track)).collect();
    let now: HashSet<String> = inside.iter().flat_map(|p| artist_keys(&p.track)).collect();
    let new_artists = now.iter().filter(|k| !before.contains(*k)).count() as u32;

    let length = to - from;
    let previous_minutes =
        (plays.iter().filter(|p| p.at >= from - length && p.at < from).map(|p| u64::from(p.seconds)).sum::<u64>() / 60) as u32;

    Wrapped { from, to, summary, best_day, streak, new_artists, previous_minutes }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Ref;
    use std::time::Duration;

    fn track(id: &str, artists: &[(&str, &str)], duration: f64) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Трек {id}"),
            artist: artists.iter().map(|a| a.0).collect::<Vec<_>>().join(", "),
            artists: artists.iter().map(|(name, id)| Ref { name: (*name).into(), id: (*id).into() }).collect(),
            duration,
            ..Default::default()
        }
    }

    fn play(id: &str, artists: &[(&str, &str)], at: i64, seconds: u32) -> Play {
        Play {
            at,
            seconds,
            track: track(id, artists, 200.0),
        }
    }

    fn listen(session: &mut Session, start: Instant, seconds: u64) {
        for s in 0..=seconds {
            session.tick(true, start + Duration::from_secs(s));
        }
    }

    #[test]
    fn short_listens_are_not_counted() {
        let mut session = Session::default();
        let start = Instant::now();
        session.begin(track("a", &[("A", "")], 200.0), 1000);
        listen(&mut session, start, 20);
        assert_eq!(session.finish(), None);
    }

    #[test]
    fn thirty_seconds_count_and_pauses_do_not() {
        let mut session = Session::default();
        let start = Instant::now();
        session.begin(track("a", &[("A", "")], 200.0), 1000);
        listen(&mut session, start, 20);
        session.tick(false, start + Duration::from_secs(21));
        listen(&mut session, start + Duration::from_secs(3600), 15);
        let done = session.begin(track("b", &[("B", "")], 200.0), 5000).expect("зараховано");
        assert_eq!(done.track.video_id, "a");
        assert_eq!(done.at, 1000);
        assert_eq!(done.seconds, 35);
    }

    #[test]
    fn half_of_a_short_track_counts() {
        let mut session = Session::default();
        session.begin(track("a", &[("A", "")], 40.0), 0);
        listen(&mut session, Instant::now(), 20);
        assert!(session.finish().is_some());
    }

    #[test]
    fn gaps_between_updates_are_capped() {
        let mut session = Session::default();
        let start = Instant::now();
        session.begin(track("a", &[("A", "")], 200.0), 0);
        session.tick(true, start);
        session.tick(true, start + Duration::from_secs(3600));
        assert_eq!(session.finish(), None);
    }

    #[test]
    fn summary_ranks_tracks_and_artists_within_period() {
        let plays = vec![
            play("a", &[("Charli xcx", "UC1")], 100, 120),
            play("a", &[("Charli xcx", "UC1")], 200, 120),
            play("b", &[("Charli xcx", "UC1"), ("Lorde", "UC2")], 300, 180),
            play("c", &[("Lorde", "UC2")], 400, 60),
            play("d", &[("Old", "UC3")], 10, 600),
        ];
        let summary = summarize(&plays, 50, 0);
        assert_eq!(summary.plays, 4);
        assert_eq!(summary.minutes, 8);
        assert_eq!(summary.tracks, 3);
        assert_eq!(summary.artists, 2);
        assert_eq!(summary.top_tracks[0].track.video_id, "a");
        assert_eq!(summary.top_tracks[0].plays, 2);
        assert_eq!(summary.top_artists[0].name, "Charli xcx");
        assert_eq!(summary.top_artists[0].plays, 3);
        assert_eq!(summary.top_artists[1].name, "Lorde");
        assert_eq!(summary.since, Some(10));
    }

    #[test]
    fn hours_use_local_time() {
        let plays = vec![play("a", &[("A", "")], 23 * 3600 + 1800, 600)];
        let summary = summarize(&plays, 0, 2 * 3600);
        assert_eq!(summary.by_hour[1], 10);
        assert_eq!(summary.by_hour[23], 0);
    }

    #[test]
    fn each_service_has_its_own_history() {
        let mut spotify = play("s", &[("S", "")], 20, 40);
        spotify.track.source = crate::playback::Source::Spotify;
        let both = [play("a", &[("A", "")], 10, 40), spotify];
        let ids = |spotify| of_service(&both, spotify).iter().map(|p| p.track.video_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(true), ["s"]);
        assert_eq!(ids(false), ["a"]);
        assert!(matches!(of_service(&both[..1], false), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn recent_tracks_are_distinct_and_newest_first() {
        let plays = vec![
            play("a", &[("A", "")], 1, 40),
            play("b", &[("B", "")], 2, 40),
            play("a", &[("A", "")], 3, 40),
            play("c", &[("C", "")], 4, 40),
            play("c", &[("C", "")], 5, 40),
        ];
        let ids = |limit| recent(&plays, limit).into_iter().map(|t| t.video_id).collect::<Vec<_>>();
        assert_eq!(ids(10), ["c", "a", "b"]);
        assert_eq!(ids(2), ["c", "a"]);
        assert!(recent(&[], 10).is_empty());
    }

    #[test]
    fn broken_lines_are_skipped() {
        let dir = std::env::temp_dir().join(format!("nota-stats-{}", now_unix()));
        let path = dir.join("history.jsonl");
        append(&path, &play("a", &[("A", "")], 1, 40));
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"at\":2,\"sec").unwrap();
        append(&path, &play("b", &[("B", "")], 3, 40));
        let loaded = load(&path);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(loaded.iter().map(|p| p.track.video_id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn history_keeps_appends_and_merges() {
        let dir = std::env::temp_dir().join(format!("nota-history-{}-{}", std::process::id(), now_unix()));
        let path = dir.join("history.jsonl");
        let history = History::new(Some(path.clone()));
        history.append(play("a", &[("A", "")], 10, 40));
        let merged = history.merge(vec![play("b", &[("B", "")], 5, 40), play("a", &[("A", "")], 10, 40)]);
        history.append(play("c", &[("C", "")], 20, 40));
        let ids = |plays: &[Play]| plays.iter().map(|p| p.track.video_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&merged), ["b", "a"]);
        assert_eq!(history.read(|plays| ids(plays)), ["b", "a", "c"]);
        assert_eq!(ids(&load(&path)), ["b", "a", "c"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
