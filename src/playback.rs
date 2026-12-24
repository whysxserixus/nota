use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const QUEUE_LIMIT: usize = 5000;
pub const LOCAL_PREFIX: &str = "loc-";

/// Where the track comes from: the YouTube Music page (and everything recorded before the field existed), a
/// file on this PC or Spotify. It is also the enabled service (`Playback.service`), where files belong to
/// YouTube Music.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Local,
    Spotify,
    #[default]
    #[serde(other)]
    Youtube,
}

/// A file id has 20 characters, a YouTube id 11, so the id shows the source even where there is
/// no track itself.
pub fn is_local(id: &str) -> bool {
    id.len() == 20 && id.starts_with(LOCAL_PREFIX)
}
/// How many disliked tracks are skipped in a row; the next one plays, whatever it is.
const SKIP_LIMIT: u32 = 5;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ref {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    /// id in its own source: a YouTube video or a Spotify track.
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub artists: Vec<Ref>,
    pub album: Option<Ref>,
    pub duration: f64,
    pub cover: String,
    pub explicit: bool,
    /// Recording code; only Spotify knows it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub isrc: String,
    pub source: Source,
}

pub fn valid_video_id(id: &str) -> bool {
    id.len() <= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Track id in one of the catalogues.
pub fn valid_id(id: &str) -> bool {
    valid_video_id(id) || valid_spotify_id(id)
}

/// A Spotify id is exactly 22 base62 characters, so it cannot be confused with a YouTube
/// one (11).
pub fn valid_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn clip(text: &mut String, max: usize) {
    if text.chars().count() > max {
        *text = text.chars().take(max).collect();
    }
}

impl Track {
    /// The main artist. Spotify lists artists separately, so "Tyler, The Creator" is not split at the comma.
    pub fn lead_artist(&self) -> String {
        match self.artists.first().filter(|_| self.is_spotify()) {
            Some(artist) if !artist.name.is_empty() => artist.name.clone(),
            _ => crate::lyrics::first_artist(&self.artist),
        }
    }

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
        clip(&mut self.isrc, 20);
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

/// The queue belongs to one service (local files play together with YouTube Music): tracks from another one
/// do not get here.
fn clean(tracks: Vec<Track>, service: Source) -> Vec<Track> {
    let own = |mut track: Track| {
        // The phone does not name the source, but a Spotify id cannot be confused with
        // another.
        if service == Source::Spotify && valid_spotify_id(&track.video_id) {
            track.source = Source::Spotify;
        }
        (track.is_spotify() == (service == Source::Spotify)).then_some(track)
    };
    tracks.into_iter().filter_map(own).filter_map(Track::sanitized).collect()
}

/// A queue that was replaced as a whole – for "Restore".
struct Previous {
    queue: Vec<Track>,
    index: Option<usize>,
    history: Vec<usize>,
    /// The track kept playing during the replacement (clearing the queue, a radio from the
    /// current track).
    kept: bool,
    position: f64,
    paused: bool,
}

/// What to do with the player when the previous queue is restored.
#[derive(Debug, PartialEq)]
pub enum Undone {
    SameTrack,
    Load { position: f64, paused: bool },
}

pub struct Playback {
    /// Which service is enabled now; `queue` is its queue.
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
    /// Grows with every change of the queue contents (not the index): it decides when to send
    /// the queue and write session.json.
    pub revision: u64,
    /// Grows when the queue is replaced as a whole: a radio for the old queue and a stale "Restore"
    /// button see it.
    pub generation: u64,
    previous: Option<Previous>,
    /// The `generation` for which the "Restore" button is shown.
    offered: Option<u64>,
    /// The current track was started by the queue, not by a person: only such a track may
    /// be skipped because of a dislike.
    auto: bool,
    skipped: u32,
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
            generation: 0,
            previous: None,
            offered: None,
            auto: false,
            skipped: 0,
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
        let index = Some(start.min(tracks.len() - 1));
        self.swap(tracks, index, false);
        self.errors = 0;
        true
    }

    /// Sets a new queue and puts the old one aside in case of "Restore".
    fn swap(&mut self, queue: Vec<Track>, index: Option<usize>, kept: bool) {
        self.previous = Some(Previous {
            queue: std::mem::replace(&mut self.queue, queue),
            index: std::mem::replace(&mut self.index, index),
            history: std::mem::take(&mut self.history),
            kept,
            position: 0.0,
            paused: true,
        });
        self.offered = None;
        self.auto = false;
        self.generation += 1;
        self.revision += 1;
    }

    /// Whether there is something to restore after replacing the queue; `position` and `paused` – where the
    /// old queue was playing. Returns the number for `undo`.
    pub fn offer_undo(&mut self, position: f64, paused: bool) -> Option<u64> {
        let previous = self.previous.as_mut()?;
        let same = previous.queue.iter().map(|t| &t.video_id).eq(self.queue.iter().map(|t| &t.video_id));
        if previous.queue.is_empty() || same {
            return None;
        }
        (previous.position, previous.paused) = (position, paused);
        self.offered = Some(self.generation);
        self.offered
    }

    /// Number for `undo` while the previous queue still exists.
    pub fn offered(&self) -> Option<u64> {
        self.offered
    }

    /// Restores the queue that was replaced at `generation == id`; None – meanwhile it was replaced again or
    /// already restored.
    pub fn undo(&mut self, id: u64) -> Option<Undone> {
        if self.offered != Some(id) {
            return None;
        }
        self.offered = None;
        let previous = self.previous.take()?;
        let playing = self.current().map(|t| t.video_id.clone());
        self.queue = previous.queue;
        self.index = previous.index;
        self.history = previous.history;
        self.errors = 0;
        self.generation += 1;
        self.revision += 1;
        let same = previous.kept && self.current().map(|t| &t.video_id) == playing.as_ref();
        Some(if same { Undone::SameTrack } else { Undone::Load { position: previous.position, paused: previous.paused } })
    }

    pub fn is_full(&self) -> bool {
        self.queue.len() >= QUEUE_LIMIT
    }

    /// Adds as many as fit within `QUEUE_LIMIT`; returns the number added.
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

    /// Tracks new to the queue (without repeats), as many as fit within `QUEUE_LIMIT`.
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

    /// Radio from a track: only `seed` stays in the queue. If it is already playing it is
    /// not restarted; returns whether the track must be loaded.
    pub fn seed_radio(&mut self, seed: Track) -> bool {
        if self.current().is_some_and(|t| t.video_id == seed.video_id) {
            self.keep_only_current();
            return false;
        }
        self.replace(vec![seed], 0)
    }

    /// Appends radio tracks to the end while the queue is the same (otherwise the user has already started
    /// something else). The id is not checked: instead of the video we started from, the queue may already
    /// hold the audio version.
    pub fn append_radio(&mut self, generation: u64, tracks: Vec<Track>) -> usize {
        if self.generation != generation {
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
        self.auto = false;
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

    /// Another service means another queue: only the volume, repeat and shuffle are left from
    /// the previous one.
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
        // "Restore" and a late radio must not drag a queue from one service into another.
        self.previous = None;
        self.offered = None;
        self.generation += 1;
    }

    /// Removes all tracks for which `gone` holds. Returns whether the current one is gone: then the index is
    /// at the next one left.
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
        let current = self.current().cloned();
        let index = current.as_ref().map(|_| 0);
        self.swap(current.into_iter().collect(), index, true);
    }

    /// Automatic transition that skips disliked tracks (`disliked`: None – the rating is
    /// unknown). When only such tracks are left ahead, it stays in place, as at the end of
    /// the queue.
    pub fn go_next_liked(&mut self, disliked: impl Fn(&str) -> Option<bool>) -> bool {
        let place = (self.index, self.history.clone());
        while self.go_next(true) {
            match self.current().and_then(|t| disliked(&t.video_id)) {
                Some(true) if self.skip() => {}
                Some(false) => {
                    self.played();
                    return true;
                }
                _ => return true,
            }
        }
        (self.index, self.history) = place;
        false
    }

    /// Whether to skip the current disliked track. The user's own choice, a repeated track
    /// and the sixth in a row do play.
    pub fn skip(&mut self) -> bool {
        let skip = self.auto && self.repeat != "one" && self.skipped < SKIP_LIMIT;
        self.skipped = if skip { self.skipped + 1 } else { 0 };
        skip
    }

    /// A track without a dislike, or one that played to the end: the skip count starts
    /// again.
    pub fn played(&mut self) {
        self.skipped = 0;
    }

    pub fn go_next(&mut self, auto: bool) -> bool {
        self.auto = auto;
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
                self.auto = false;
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
        let radio = pb.generation;
        assert!(pb.replace_current(track("x-audio")));
        assert_eq!(pb.append_radio(radio, vec![track("x-audio"), track("m1"), track("m2")]), 2);
        assert_eq!(ids(&pb), ["x-audio", "m1", "m2"]);
        assert_eq!(current(&pb), "x-audio");

        // The same track is already playing: do not restart it, only drop the rest of the
        // queue.
        assert!(pb.go_next(false));
        assert!(!pb.seed_radio(track("m1")));
        assert_eq!(ids(&pb), ["m1"]);

        // The user started something else while the radio was loading – late tracks are not
        // appended.
        assert_eq!(pb.append_radio(radio, vec![track("m3")]), 0);
        assert_eq!(ids(&pb), ["m1"]);
    }

    fn ids(pb: &Playback) -> Vec<&str> {
        pb.queue.iter().map(|t| t.video_id.as_str()).collect()
    }

    #[test]
    fn undo_returns_queue_track_and_position_once() {
        let mut pb = playback(&["a", "b", "c"], 0);
        assert!(pb.go_next(false));
        assert!(pb.replace(vec![track("x"), track("y")], 0));
        let id = pb.offer_undo(42.0, false).expect("є що повертати");
        // The new queue has already moved on – the old one is restored all the same.
        assert!(pb.go_next(true));
        assert_eq!(pb.offered(), Some(id));
        assert_eq!(pb.undo(id), Some(Undone::Load { position: 42.0, paused: false }));
        assert_eq!(pb.offered(), None);
        assert_eq!((ids(&pb), current(&pb)), (vec!["a", "b", "c"], "b"));
        assert!(pb.go_previous());
        assert_eq!(current(&pb), "a");
        assert_eq!(pb.undo(id), None);
        assert_eq!(ids(&pb), ["a", "b", "c"]);
    }

    #[test]
    fn undo_belongs_to_the_last_replacement() {
        let mut pb = playback(&["a"], 0);
        assert!(pb.replace(vec![track("b")], 0));
        let first = pb.offer_undo(1.0, true).unwrap();
        assert!(pb.replace(vec![track("c")], 0));
        assert_eq!(pb.undo(first), None);
        let second = pb.offer_undo(2.0, true).unwrap();
        assert!(pb.undo(second).is_some());
        assert_eq!(ids(&pb), ["b"]);
    }

    #[test]
    fn undo_is_not_offered_when_nothing_was_lost() {
        // The first queue after launch: before it there was an empty one.
        let mut pb = playback(&["a", "b"], 0);
        assert_eq!(pb.offer_undo(0.0, true), None);
        assert_eq!(pb.undo(pb.generation), None);
        // The same album from another track.
        assert!(pb.replace(vec![track("a"), track("b")], 1));
        assert_eq!(pb.offer_undo(5.0, false), None);
        // Clearing a queue of one track.
        let mut pb = playback(&["a"], 0);
        pb.keep_only_current();
        assert_eq!(pb.offer_undo(5.0, false), None);
    }

    #[test]
    fn undo_after_clearing_keeps_the_track_playing_and_ignores_late_radio() {
        let mut pb = playback(&["a", "b", "c"], 1);
        assert!(!pb.seed_radio(track("b")));
        let radio = pb.generation;
        let id = pb.offer_undo(30.0, false).unwrap();
        assert_eq!(pb.undo(id), Some(Undone::SameTrack));
        assert_eq!(pb.append_radio(radio, vec![track("m1")]), 0);
        assert_eq!((ids(&pb), current(&pb)), (vec!["a", "b", "c"], "b"));
        // The user moved on after clearing: the track of the old queue has to be loaded
        // anew.
        pb.keep_only_current();
        let id = pb.offer_undo(31.0, false).unwrap();
        pb.add(vec![track("x")], true);
        assert!(pb.go_next(false));
        assert_eq!(pb.undo(id), Some(Undone::Load { position: 31.0, paused: false }));
    }

    /// Ratings for the tests: `x…` – dislike, `u…` – unknown.
    fn rated(id: &str) -> Option<bool> {
        (!id.starts_with('u')).then(|| id.starts_with('x'))
    }

    #[test]
    fn auto_advance_passes_disliked_tracks() {
        let mut pb = playback(&["a", "x1", "x2", "b", "x3"], 0);
        assert!(pb.go_next_liked(rated));
        assert_eq!(current(&pb), "b");
        // Only a dislike is ahead: the queue ended, the place did not change.
        assert!(!pb.go_next_liked(rated));
        assert_eq!((current(&pb), pb.history.len()), ("b", 3));
    }

    #[test]
    fn skipping_is_capped_when_everything_is_disliked() {
        let mut pb = playback(&["x0", "x1", "x2"], 0);
        pb.repeat = "all".into();
        // Five were skipped, the sixth plays; then the count starts again.
        assert!(pb.go_next_liked(rated));
        assert_eq!(current(&pb), "x0");
        assert!(pb.go_next_liked(rated));
        assert_eq!(current(&pb), "x0");
        // A single track with queue repeat does not loop it either.
        let mut pb = playback(&["x0"], 0);
        pb.repeat = "all".into();
        assert!(pb.go_next_liked(rated));
    }

    #[test]
    fn late_ratings_share_the_same_cap() {
        let ids: Vec<String> = (0..9).map(|i| format!("u{i}")).collect();
        let mut pb = playback(&ids.iter().map(String::as_str).collect::<Vec<_>>(), 0);
        let mut passed = 0;
        assert!(pb.go_next_liked(rated));
        // Each rating arrives after the track has started and turns out to be a dislike.
        while pb.skip() {
            passed += 1;
            assert!(pb.go_next_liked(rated));
        }
        assert_eq!((passed, current(&pb)), (5, "u6"));
        // The track played to the end: the next five may be skipped again.
        pb.played();
        assert!(pb.go_next_liked(rated) && pb.skip());
    }

    #[test]
    fn own_choice_and_repeat_one_are_never_skipped() {
        let mut pb = playback(&["a", "x1", "x2"], 0);
        assert!(pb.go_next(false));
        assert!(!pb.skip());
        assert!(pb.jump(2));
        assert!(!pb.skip());
        assert!(pb.go_previous());
        assert!(!pb.skip());
        pb.repeat = "one".into();
        assert!(pb.go_next_liked(rated));
        assert_eq!(current(&pb), "x1");
        assert!(pb.replace(vec![track("x9")], 0));
        assert!(!pb.skip());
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
        // The id must suit its service.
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
        assert!(pb.replace(vec![track("a"), track("b"), track("c")], 0));
        let (undo, radio) = (pb.offer_undo(1.0, true), pb.generation);
        assert_eq!(undo, None);
        assert!(pb.replace(vec![track("z")], 0));
        let undo = pb.offer_undo(1.0, true).unwrap();
        pb.switch(Source::Spotify, Vec::new(), 0);
        assert_eq!((pb.undo(undo), pb.append_radio(radio, vec![track("m")])), (None, 0));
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
        // A queue recorded before local files existed, and a field we do not know.
        let old: Track = serde_json::from_str(r#"{"videoId":"dQw4w9WgXcQ","title":"x","cover":"https://i.ytimg.com/a.jpg"}"#).unwrap();
        let other: Track = serde_json::from_str(r#"{"videoId":"dQw4w9WgXcQ","title":"x","source":"radio"}"#).unwrap();
        assert_eq!((old.source, other.source), (Source::Youtube, Source::Youtube));
        // The phone could return a track without a source or with someone else's cover.
        let sent: Track = serde_json::from_str(&format!(r#"{{"videoId":"{FILE_A}","title":"x","cover":"/cover/{FILE_A}"}}"#)).unwrap();
        let forged = Track { source: Source::Local, ..track("dQw4w9WgXcQ") };
        // A YouTube id may begin with `loc-` too.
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
