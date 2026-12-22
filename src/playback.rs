use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const QUEUE_LIMIT: usize = 5000;
pub const LOCAL_PREFIX: &str = "loc-";

/// Звідки трек: сторінка YouTube Music (і все, що записано до появи поля), файл на цьому ПК чи Spotify. Він же –
/// увімкнений сервіс (`Playback.service`), де файли належать до YouTube Music.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Local,
    Spotify,
    #[default]
    #[serde(other)]
    Youtube,
}

/// Id файлу – 20 символів, id YouTube – 11, тож за id джерело видно й там, де самого треку нема.
pub fn is_local(id: &str) -> bool {
    id.len() == 20 && id.starts_with(LOCAL_PREFIX)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ref {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    /// id у своєму джерелі: відео YouTube або трек Spotify.
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<Ref>,
    pub album: Option<Ref>,
    pub duration: f64,
    pub cover: String,
    pub explicit: bool,
    pub source: Source,
}

pub fn valid_video_id(id: &str) -> bool {
    id.len() <= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// id Spotify – рівно 22 символи base62, тож із YouTube (11) не сплутати.
pub fn valid_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn clip(text: &mut String, max: usize) {
    if text.chars().count() > max {
        *text = text.chars().take(max).collect();
    }
}

impl Track {
    pub fn is_spotify(&self) -> bool {
        self.source == Source::Spotify
    }

    pub fn is_local(&self) -> bool {
        self.source == Source::Local
    }

    pub fn album_name(&self) -> String {
        self.album.as_ref().map(|a| a.name.clone()).unwrap_or_default()
    }

    fn sanitized(mut self) -> Option<Self> {
        let known = match self.source {
            Source::Spotify => valid_spotify_id(&self.video_id),
            _ => !self.video_id.is_empty() && valid_video_id(&self.video_id),
        };
        if !known || self.title.trim().is_empty() {
            return None;
        }
        clip(&mut self.title, 300);
        clip(&mut self.artist, 300);
        clip(&mut self.cover, 1000);
        self.artists.truncate(12);
        for artist in &mut self.artists {
            clip(&mut artist.name, 200);
            clip(&mut artist.id, 80);
        }
        if let Some(album) = &mut self.album {
            clip(&mut album.name, 300);
            clip(&mut album.id, 80);
        }
        if !self.is_spotify() {
            self.source = if is_local(&self.video_id) { Source::Local } else { Source::Youtube };
        }
        let cover_ok = self.cover.starts_with("https://")
            || (cfg!(debug_assertions) && self.cover.starts_with("http://127.0.0.1"));
        if self.is_local() && !self.cover.is_empty() {
            self.cover = crate::local::cover_url(&self.video_id);
        } else if !cover_ok {
            self.cover.clear();
        }
        if !self.duration.is_finite() || self.duration < 0.0 {
            self.duration = 0.0;
        }
        Some(self)
    }
}

/// Черга належить одному сервісу (локальні файли грають разом із YouTube Music): чужі треки сюди не потрапляють.
fn clean(tracks: Vec<Track>, service: Source) -> Vec<Track> {
    tracks.into_iter().filter(|t| t.is_spotify() == (service == Source::Spotify)).filter_map(Track::sanitized).collect()
}

pub struct Playback {
    /// Який сервіс зараз увімкнено; `queue` – його черга.
    pub service: Source,
    pub queue: Vec<Track>,
    pub index: Option<usize>,
    pub history: Vec<usize>,
    pub shuffle: bool,
    pub repeat: String,
    pub volume: u32,
    pub started: bool,
    pub loading: bool,
    pub failed: String,
    pub errors: u32,
    pub radio_pending: bool,
    /// Росте при кожній зміні складу черги (не індексу): за ним шлемо чергу й пишемо session.json.
    pub revision: u64,
    seed: u64,
}

impl Playback {
    pub fn new(volume: u32, shuffle: bool, repeat: &str) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            | 1;
        Self {
            service: Source::default(),
            queue: Vec::new(),
            index: None,
            history: Vec::new(),
            shuffle,
            repeat: match repeat {
                "all" | "one" => repeat.to_string(),
                _ => "off".to_string(),
            },
            volume: volume.min(100),
            started: false,
            loading: false,
            failed: String::new(),
            errors: 0,
            radio_pending: false,
            revision: 0,
            seed,
        }
    }

    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.queue.get(i))
    }

    pub fn replace_current(&mut self, track: Track) -> bool {
        let (Some(i), Some(track)) = (self.index, track.sanitized()) else {
            return false;
        };
        match self.queue.get_mut(i) {
            Some(slot) => {
                *slot = track;
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    pub fn upcoming(&self) -> Option<&Track> {
        if self.shuffle || self.repeat == "one" {
            return None;
        }
        let next = self.index? + 1;
        self.queue.get(next).or_else(|| if self.repeat == "all" { self.queue.first() } else { None })
    }

    fn random(&mut self, bound: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % bound.max(1) as u64) as usize
    }

    pub fn replace(&mut self, tracks: Vec<Track>, start: usize) -> bool {
        let mut tracks = clean(tracks, self.service);
        tracks.truncate(QUEUE_LIMIT);
        if tracks.is_empty() {
            return false;
        }
        self.index = Some(start.min(tracks.len() - 1));
        self.queue = tracks;
        self.revision += 1;
        self.history.clear();
        self.errors = 0;
        true
    }

    pub fn is_full(&self) -> bool {
        self.queue.len() >= QUEUE_LIMIT
    }

    /// Додає скільки влазить до `QUEUE_LIMIT`; повертає кількість доданих.
    pub fn add(&mut self, tracks: Vec<Track>, next: bool) -> usize {
        let mut tracks = clean(tracks, self.service);
        tracks.truncate(QUEUE_LIMIT.saturating_sub(self.queue.len()));
        let count = tracks.len();
        if count == 0 {
            return 0;
        }
        match (self.index, next) {
            (Some(current), true) => {
                let at = current + 1;
                self.queue.splice(at..at, tracks);
                for played in &mut self.history {
                    if *played >= at {
                        *played += count;
                    }
                }
            }
            _ => self.queue.extend(tracks),
        }
        if self.index.is_none() {
            self.index = Some(0);
        }
        self.revision += 1;
        count
    }

    /// Нові для черги треки (без повторів), скільки влазить до `QUEUE_LIMIT`.
    fn fresh(&self, tracks: Vec<Track>) -> Vec<Track> {
        let known: std::collections::HashSet<&str> = self.queue.iter().map(|t| t.video_id.as_str()).collect();
        clean(tracks, self.service)
            .into_iter()
            .filter(|t| !known.contains(t.video_id.as_str()))
            .take(QUEUE_LIMIT.saturating_sub(self.queue.len()))
            .collect()
    }

    pub fn append_and_jump(&mut self, tracks: Vec<Track>) -> bool {
        let fresh = self.fresh(tracks);
        if fresh.is_empty() {
            return false;
        }
        if let Some(current) = self.index {
            self.history.push(current);
        }
        self.index = Some(self.queue.len());
        self.queue.extend(fresh);
        self.revision += 1;
        true
    }

    /// Радіо від треку: у черзі лишається тільки `seed`. Якщо він уже грає, його не
    /// перезапускаємо; повертає, чи треба вантажити трек.
    pub fn seed_radio(&mut self, seed: Track) -> bool {
        if self.current().is_some_and(|t| t.video_id == seed.video_id) {
            self.keep_only_current();
            return false;
        }
        self.replace(vec![seed], 0)
    }

    /// Дописує треки радіо в кінець, поки `seed` ще грає (інакше користувач уже ввімкнув інше).
    pub fn append_radio(&mut self, seed: &str, tracks: Vec<Track>) -> usize {
        if self.current().is_none_or(|t| t.video_id != seed) {
            return 0;
        }
        let fresh = self.fresh(tracks);
        let count = fresh.len();
        if count > 0 {
            self.queue.extend(fresh);
            self.revision += 1;
        }
        count
    }

    pub fn jump(&mut self, index: usize) -> bool {
        if index >= self.queue.len() {
            return false;
        }
        if let Some(current) = self.index {
            if current != index {
                self.history.push(current);
            }
        }
        self.index = Some(index);
        self.errors = 0;
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.queue.len() {
            return false;
        }
        self.queue.remove(index);
        self.revision += 1;
        self.history.retain(|&i| i != index);
        for played in &mut self.history {
            if *played > index {
                *played -= 1;
            }
        }
        match self.index {
            Some(current) if current == index => {
                self.index = if self.queue.is_empty() {
                    None
                } else {
                    Some(index.min(self.queue.len() - 1))
                };
                true
            }
            Some(current) if current > index => {
                self.index = Some(current - 1);
                false
            }
            _ => false,
        }
    }

    /// Інший сервіс – інша черга: від попередньої лишаються тільки гучність, повтор і перемішування.
    pub fn switch(&mut self, service: Source, tracks: Vec<Track>, index: usize) {
        self.service = service;
        self.queue.clear();
        self.index = None;
        self.history.clear();
        self.started = false;
        self.loading = false;
        self.failed.clear();
        self.errors = 0;
        self.radio_pending = false;
        self.revision += 1;
        self.replace(tracks, index);
    }

    /// Прибирає всі треки, для яких `gone`. Повертає, чи зник поточний: тоді індекс – на наступному, що лишився.
    pub fn purge(&mut self, gone: impl Fn(&Track) -> bool) -> bool {
        let keep: Vec<bool> = self.queue.iter().map(|t| !gone(t)).collect();
        if keep.iter().all(|&kept| kept) {
            return false;
        }
        let place = |i: usize| keep[..i].iter().filter(|&&kept| kept).count();
        let lost = self.index.is_some_and(|i| !keep[i]);
        self.history = self.history.iter().filter(|&&i| keep.get(i) == Some(&true)).map(|&i| place(i)).collect();
        self.index = self.index.map(place);
        let mut kept = keep.iter();
        self.queue.retain(|_| kept.next() == Some(&true));
        self.index = self.index.filter(|_| !self.queue.is_empty()).map(|i| i.min(self.queue.len() - 1));
        self.revision += 1;
        lost
    }

    pub fn move_track(&mut self, from: usize, to: usize) -> bool {
        let len = self.queue.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let track = self.queue.remove(from);
        self.queue.insert(to, track);
        self.revision += 1;
        let shift = |p: usize| -> usize {
            if p == from {
                to
            } else if from < to && p > from && p <= to {
                p - 1
            } else if from > to && p >= to && p < from {
                p + 1
            } else {
                p
            }
        };
        self.index = self.index.map(shift);
        for played in &mut self.history {
            *played = shift(*played);
        }
        true
    }

    pub fn keep_only_current(&mut self) {
        match self.current().cloned() {
            Some(track) => {
                self.queue = vec![track];
                self.index = Some(0);
            }
            None => {
                self.queue.clear();
                self.index = None;
            }
        }
        self.history.clear();
        self.revision += 1;
    }

    pub fn go_next(&mut self, auto: bool) -> bool {
        let count = self.queue.len();
        let Some(current) = self.index else {
            return false;
        };
        if count == 0 {
            return false;
        }
        if auto && self.repeat == "one" {
            return true;
        }
        let next = if self.shuffle && count > 1 {
            let mut fresh: Vec<usize> = (0..count)
                .filter(|i| *i != current && !self.history.contains(i))
                .collect();
            if fresh.is_empty() && self.repeat == "all" {
                self.history.clear();
                fresh = (0..count).filter(|i| *i != current).collect();
            }
            if fresh.is_empty() {
                None
            } else {
                let pick = self.random(fresh.len());
                Some(fresh[pick])
            }
        } else if current + 1 < count {
            Some(current + 1)
        } else if self.repeat == "all" {
            Some(0)
        } else {
            None
        };
        match next {
            Some(index) => {
                self.history.push(current);
                if self.history.len() > QUEUE_LIMIT {
                    self.history.remove(0);
                }
                self.index = Some(index);
                true
            }
            None => false,
        }
    }

    pub fn go_previous(&mut self) -> bool {
        let Some(current) = self.index else {
            return false;
        };
        let previous = self
            .history
            .pop()
            .filter(|i| *i < self.queue.len())
            .or_else(|| current.checked_sub(1));
        match previous {
            Some(index) if index != current => {
                self.index = Some(index);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Трек {id}"),
            ..Default::default()
        }
    }

    fn playback(ids: &[&str], start: usize) -> Playback {
        let mut pb = Playback::new(100, false, "off");
        assert!(pb.replace(ids.iter().map(|id| track(id)).collect(), start));
        pb
    }

    fn current(pb: &Playback) -> &str {
        &pb.current().unwrap().video_id
    }

    #[test]
    fn plays_in_order_and_stops_at_end() {
        let mut pb = playback(&["a", "b", "c"], 0);
        assert!(pb.go_next(true));
        assert!(pb.go_next(true));
        assert_eq!(current(&pb), "c");
        assert!(!pb.go_next(true));
        assert_eq!(current(&pb), "c");
    }

    #[test]
    fn repeat_modes() {
        let mut pb = playback(&["a", "b"], 1);
        pb.repeat = "all".into();
        assert!(pb.go_next(true));
        assert_eq!(current(&pb), "a");

        pb.repeat = "one".into();
        assert!(pb.go_next(true));
        assert_eq!(current(&pb), "a");
        assert!(pb.go_next(false));
        assert_eq!(current(&pb), "b");
    }

    #[test]
    fn previous_walks_back_through_history() {
        let mut pb = playback(&["a", "b", "c", "d"], 0);
        assert!(pb.jump(3));
        assert!(pb.go_previous());
        assert_eq!(current(&pb), "a");
        assert!(!pb.go_previous());
    }

    #[test]
    fn shuffle_visits_everything_once() {
        let ids = ["a", "b", "c", "d", "e", "f"];
        let mut pb = playback(&ids, 2);
        pb.shuffle = true;
        let mut seen = vec![current(&pb).to_string()];
        while pb.go_next(true) {
            seen.push(current(&pb).to_string());
        }
        seen.sort();
        assert_eq!(seen, ids);
    }

    #[test]
    fn add_next_and_remove_keep_position() {
        let mut pb = playback(&["a", "b", "c"], 1);
        pb.add(vec![track("x")], true);
        let order: Vec<&str> = pb.queue.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(order, ["a", "b", "x", "c"]);
        assert_eq!(current(&pb), "b");

        assert!(!pb.remove(0));
        assert_eq!(current(&pb), "b");
        assert!(pb.remove(0));
        assert_eq!(current(&pb), "x");
    }

    #[test]
    fn radio_appends_only_new_tracks() {
        let mut pb = playback(&["a", "b"], 1);
        assert!(pb.append_and_jump(vec![track("b"), track("c"), track("d")]));
        assert_eq!(current(&pb), "c");
        assert_eq!(pb.queue.len(), 4);
        assert!(!pb.append_and_jump(vec![track("a")]));
    }

    #[test]
    fn radio_from_track_keeps_only_seed_then_appends_mix() {
        let mut pb = playback(&["a", "b", "c"], 0);
        assert!(pb.seed_radio(track("x")));
        let ids = |pb: &Playback| pb.queue.iter().map(|t| t.video_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&pb), ["x"]);
        assert_eq!(pb.append_radio("x", vec![track("x"), track("m1"), track("m2")]), 2);
        assert_eq!(ids(&pb), ["x", "m1", "m2"]);
        assert_eq!(current(&pb), "x");

        // Той самий трек уже грає: не перезапускаємо, лише відкидаємо решту черги.
        assert!(pb.go_next(false));
        assert!(!pb.seed_radio(track("m1")));
        assert_eq!(ids(&pb), ["m1"]);

        // Поки радіо вантажилось, користувач увімкнув інше – запізнілі треки не дописуємо.
        assert_eq!(pb.append_radio("x", vec![track("m3")]), 0);
        assert_eq!(ids(&pb), ["m1"]);
    }

    #[test]
    fn rejects_bad_tracks() {
        let mut pb = Playback::new(100, false, "off");
        let bad = Track {
            video_id: "bad id'); alert(1)//".into(),
            title: "x".into(),
            ..Default::default()
        };
        assert!(!pb.replace(vec![bad, Track::default()], 0));
        assert!(pb.current().is_none());
    }

    const SPOTIFY_ID: &str = "4iV5W9uYEdYUVa79Axb7Rh";

    fn spotify() -> Track {
        Track { source: Source::Spotify, ..track(SPOTIFY_ID) }
    }

    #[test]
    fn queue_takes_only_its_service() {
        let mut pb = Playback::new(100, false, "off");
        assert!(!pb.replace(vec![spotify()], 0));
        assert!(pb.replace(vec![track("a"), spotify()], 1));
        assert_eq!((pb.queue.len(), current(&pb)), (1, "a"));
        assert_eq!(pb.add(vec![spotify()], true), 0);
        pb.switch(Source::Spotify, vec![spotify(), track("b")], 0);
        assert_eq!((pb.queue.len(), current(&pb)), (1, SPOTIFY_ID));
        assert_eq!(pb.add(vec![track("b")], false), 0);
        // id мусить підходити своєму сервісу.
        assert!(!pb.replace(vec![Track { source: Source::Spotify, ..track("dQw4w9WgXcQ") }], 0));
    }

    #[test]
    fn switching_forgets_the_old_queue_but_not_the_controls() {
        let mut pb = playback(&["a", "b", "c"], 0);
        pb.volume = 30;
        pb.repeat = "all".into();
        assert!(pb.jump(2));
        pb.started = true;
        let before = pb.revision;
        pb.switch(Source::Spotify, Vec::new(), 0);
        assert!(pb.current().is_none() && pb.history.is_empty() && !pb.started && pb.revision > before);
        assert_eq!((pb.volume, pb.repeat.as_str()), (30, "all"));
        pb.switch(Source::Youtube, vec![track("a"), track("b")], 1);
        assert_eq!(current(&pb), "b");
    }

    #[test]
    fn source_is_explicit_and_defaults_to_youtube() {
        let parse = |raw: &str| serde_json::from_str::<Track>(raw).unwrap().source;
        assert_eq!(parse(r#"{"videoId":"a","title":"A"}"#), Source::Youtube);
        assert_eq!(parse(r#"{"videoId":"a","title":"A","source":"tidal"}"#), Source::Youtube);
        assert_eq!(parse(r#"{"videoId":"a","title":"A","source":"spotify"}"#), Source::Spotify);
        assert_eq!(serde_json::to_value(track("a")).unwrap()["source"], "youtube");
        assert_eq!(serde_json::to_value(spotify()).unwrap()["source"], "spotify");
    }

    const FILE_A: &str = "loc-00112233aabbccdd";
    const FILE_B: &str = "loc-ffeeddccbbaa9988";

    #[test]
    fn source_is_known_by_id_and_defaults_to_youtube() {
        // Черга, записана до локальних файлів, і поле, якого ми не знаємо.
        let old: Track = serde_json::from_str(r#"{"videoId":"dQw4w9WgXcQ","title":"x","cover":"https://i.ytimg.com/a.jpg"}"#).unwrap();
        let other: Track = serde_json::from_str(r#"{"videoId":"dQw4w9WgXcQ","title":"x","source":"radio"}"#).unwrap();
        assert_eq!((old.source, other.source), (Source::Youtube, Source::Youtube));
        // Телефон міг повернути трек без джерела чи з чужою обкладинкою.
        let sent: Track = serde_json::from_str(&format!(r#"{{"videoId":"{FILE_A}","title":"x","cover":"/cover/{FILE_A}"}}"#)).unwrap();
        let forged = Track { source: Source::Local, ..track("dQw4w9WgXcQ") };
        // Id YouTube теж може починатися з `loc-`.
        let mut pb = Playback::new(100, false, "off");
        assert!(pb.replace(vec![sent, forged, track("loc-aBcD_12")], 0));
        assert_eq!(pb.queue.iter().map(|t| t.source).collect::<Vec<_>>(), [Source::Local, Source::Youtube, Source::Youtube]);
        assert_eq!(pb.queue[0].cover, crate::local::cover_url(FILE_A));
        assert!(serde_json::to_string(&pb.queue[0]).unwrap().contains(r#""source":"local""#));
    }

    #[test]
    fn mixed_queue_moves_between_sources() {
        let mut pb = playback(&["yt1", FILE_A, "yt2", FILE_B], 0);
        let local = |pb: &Playback| pb.current().unwrap().is_local();
        let mut seen = vec![local(&pb)];
        while pb.go_next(true) {
            seen.push(local(&pb));
        }
        assert_eq!(seen, [false, true, false, true]);
        assert!(pb.go_previous());
        assert_eq!(current(&pb), "yt2");
        pb.repeat = "all".into();
        assert!(pb.go_next(true) && pb.go_next(true));
        assert_eq!(current(&pb), "yt1");
        pb.repeat = "one".into();
        assert!(pb.jump(1) && pb.go_next(true));
        assert_eq!(current(&pb), FILE_A);
        pb.repeat = "off".into();
        pb.shuffle = true;
        pb.history.clear();
        let mut seen = vec![current(&pb).to_string()];
        while pb.go_next(true) {
            seen.push(current(&pb).to_string());
        }
        seen.sort();
        assert_eq!(seen, [FILE_A, FILE_B, "yt1", "yt2"]);
    }

    #[test]
    fn purge_keeps_place_in_the_queue() {
        let gone = |t: &Track| t.is_local();
        let mut pb = playback(&[FILE_A, "a", FILE_B, "b"], 0);
        assert!(pb.jump(1) && pb.jump(3));
        assert!(!pb.purge(gone));
        assert_eq!((current(&pb), pb.index, pb.history.as_slice()), ("b", Some(1), [0].as_slice()));
        assert!(!pb.purge(gone));

        let mut pb = playback(&["a", FILE_A, FILE_B, "b"], 1);
        assert!(pb.purge(gone));
        assert_eq!(current(&pb), "b");
        let mut pb = playback(&["a", FILE_A], 1);
        assert!(pb.purge(gone));
        assert_eq!(current(&pb), "a");
        let mut pb = playback(&[FILE_A], 0);
        assert!(pb.purge(gone));
        assert!(pb.current().is_none() && pb.index.is_none());
    }

    #[test]
    fn moving_keeps_current_track_and_history() {
        let mut pb = playback(&["a", "b", "c", "d"], 0);
        assert!(pb.jump(2));
        assert!(pb.move_track(2, 0));
        assert_eq!(current(&pb), "c");
        assert_eq!(pb.queue.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>(), ["c", "a", "b", "d"]);
        assert_eq!(pb.history, [1]);
        assert!(pb.move_track(3, 0));
        assert_eq!(current(&pb), "c");
        assert!(!pb.move_track(0, 9));
    }

    #[test]
    fn add_fills_up_to_limit_and_bumps_revision() {
        let ids: Vec<String> = (0..QUEUE_LIMIT - 1).map(|i| format!("t{i}")).collect();
        let mut pb = playback(&ids.iter().map(String::as_str).collect::<Vec<_>>(), 0);
        let before = pb.revision;
        assert_eq!(pb.add(vec![track("x"), track("y"), track("z")], false), 1);
        assert!(pb.is_full());
        assert_eq!(pb.revision, before + 1);
        assert_eq!(pb.add(vec![track("w")], true), 0);
        assert_eq!(pb.revision, before + 1);
        assert!(pb.jump(3));
        assert_eq!(pb.revision, before + 1);
    }
}
