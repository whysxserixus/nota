use crate::{files, playback::Track};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Listen {
    pub video_id: String,
    pub at: i64,
    pub seconds: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    pub queue: Vec<Track>,
    pub index: Option<usize>,
    pub position: f64,
    pub listen: Option<Listen>,
}

impl Saved {
    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.queue.get(i))
    }

    fn sanitized(mut self) -> Self {
        if self.queue.is_empty() {
            return Self::default();
        }
        let index = self.index.unwrap_or(0).min(self.queue.len() - 1);
        self.index = Some(index);
        let duration = self.queue[index].duration;
        let limit = if duration.is_finite() && duration > 0.0 { duration } else { 86_400.0 };
        self.position = if self.position.is_finite() { self.position.clamp(0.0, limit) } else { 0.0 };
        if let Some(listen) = &mut self.listen {
            if !listen.seconds.is_finite() || listen.seconds < 0.0 {
                listen.seconds = 0.0;
            }
        }
        self
    }
}

/// Позиція поточного треку: пишеться часто й окремо від черги (`position.json` поруч із `session.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Spot {
    pub video_id: String,
    pub position: f64,
    pub listen: Option<Listen>,
}

fn spot_path(path: &Path) -> PathBuf {
    path.with_file_name("position.json")
}

fn overlay(mut saved: Saved, spot: Option<Spot>) -> Saved {
    if let Some(spot) = spot.filter(|s| saved.current().is_some_and(|t| t.video_id == s.video_id)) {
        saved.position = spot.position;
        saved.listen = spot.listen;
    }
    saved.sanitized()
}

pub fn load(path: &Path) -> Saved {
    let Ok(raw) = fs::read_to_string(path) else { return Saved::default() };
    let saved = match serde_json::from_str::<Saved>(&raw) {
        Ok(saved) => saved,
        Err(err) => {
            log::warn!("session.json пошкоджений ({err}), починаю з порожньої черги");
            files::set_aside(path);
            return Saved::default();
        }
    };
    let spot = fs::read_to_string(spot_path(path)).ok().and_then(|raw| serde_json::from_str(&raw).ok());
    overlay(saved, spot)
}

pub fn save(path: &Path, saved: &Saved) {
    let Ok(raw) = serde_json::to_string(saved) else { return };
    if let Err(err) = files::write_atomic(path, raw) {
        log::error!("не вдалося зберегти session.json: {err}");
    }
}

pub fn save_spot(path: &Path, spot: &Spot) {
    let Ok(raw) = serde_json::to_string(spot) else { return };
    if let Err(err) = files::write_atomic(&spot_path(path), raw) {
        log::error!("не вдалося зберегти position.json: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, duration: f64) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Трек {id}"),
            duration,
            ..Default::default()
        }
    }

    fn parse(raw: &str) -> Saved {
        overlay(serde_json::from_str::<Saved>(raw).unwrap(), None)
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("nota-session-{name}-{}", std::process::id()))
    }

    #[test]
    fn round_trip() {
        let saved = Saved {
            queue: vec![track("a", 200.0), track("b", 180.0)],
            index: Some(1),
            position: 75.5,
            listen: Some(Listen {
                video_id: "b".into(),
                at: 1_700_000_000,
                seconds: 40.0,
            }),
        };
        let raw = serde_json::to_string(&saved).unwrap();
        assert_eq!(parse(&raw), saved);
        assert_eq!(parse(&raw).current().unwrap().video_id, "b");
    }

    #[test]
    fn queue_saved_before_local_files_still_loads() {
        let raw = r#"{"queue":[{"videoId":"dQw4w9WgXcQ","title":"Стара","artist":"Х","artists":[{"name":"Х","id":"UC1"}],"album":null,"duration":212.0,"cover":"https://x/y","explicit":false}],"index":0,"position":12.5,"listen":null}"#;
        let saved = parse(raw);
        assert_eq!((saved.position, saved.current().unwrap().title.as_str()), (12.5, "Стара"));
        assert!(!saved.current().unwrap().is_local());
    }

    #[test]
    fn broken_file_is_set_aside_and_missing_is_empty() {
        let dir = temp("broken");
        let path = dir.join("session.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "{\"queue\": [ обірвано").unwrap();
        assert_eq!(load(&path), Saved::default());
        assert!(!path.exists());
        assert!(dir.join("session.json.bad").exists());
        assert_eq!(load(Path::new("Z:/nota-немає/session.json")), Saved::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clamps_index_and_position() {
        let raw = serde_json::json!({
            "queue": [track("a", 200.0), track("b", 120.0)],
            "index": 7,
            "position": 999.0,
        });
        let saved = parse(&raw.to_string());
        assert_eq!(saved.index, Some(1));
        assert_eq!(saved.position, 120.0);

        let raw = serde_json::json!({ "queue": [], "index": 3, "position": 50.0 });
        assert_eq!(parse(&raw.to_string()), Saved::default());

        let raw = serde_json::json!({ "queue": [track("a", 0.0)], "position": -5.0 });
        let saved = parse(&raw.to_string());
        assert_eq!((saved.index, saved.position), (Some(0), 0.0));
    }

    #[test]
    fn position_file_overrides_matching_track_only() {
        let dir = temp("spot");
        let path = dir.join("session.json");
        let mut saved = Saved {
            queue: vec![track("a", 100.0), track("b", 100.0)],
            index: Some(0),
            position: 10.0,
            listen: None,
        };
        save(&path, &saved);
        let listen = Some(Listen { video_id: "a".into(), at: 5, seconds: 30.0 });
        save_spot(&path, &Spot { video_id: "a".into(), position: 42.0, listen: listen.clone() });
        assert_eq!(load(&path), Saved { position: 42.0, listen, ..saved.clone() });
        save_spot(&path, &Spot { video_id: "b".into(), position: 70.0, listen: None });
        assert_eq!(load(&path).position, 10.0);
        saved.index = Some(1);
        save(&path, &saved);
        assert_eq!(load(&path).position, 70.0);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(dir);
    }
}
