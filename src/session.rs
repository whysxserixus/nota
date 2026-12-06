use crate::playback::Track;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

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

fn parse(raw: &str) -> Saved {
    match serde_json::from_str::<Saved>(raw) {
        Ok(saved) => saved.sanitized(),
        Err(err) => {
            eprintln!("[nota] session.json пошкоджений ({err}), починаю з порожньої черги");
            Saved::default()
        }
    }
}

pub fn load(path: &Path) -> Saved {
    fs::read_to_string(path).map(|raw| parse(&raw)).unwrap_or_default()
}

pub fn save(path: &Path, saved: &Saved) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let Ok(raw) = serde_json::to_string(saved) else { return };
    let tmp = path.with_extension("json.tmp");
    if let Err(err) = fs::write(&tmp, raw).and_then(|_| fs::rename(&tmp, path)) {
        eprintln!("[nota] не вдалося зберегти session.json: {err}");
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
    fn broken_or_missing_file_is_empty() {
        assert_eq!(parse("{\"queue\": [ обірвано"), Saved::default());
        assert_eq!(parse(""), Saved::default());
        assert_eq!(load(Path::new("Z:/nota-немає/session.json")), Saved::default());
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
    fn save_replaces_file() {
        let dir = std::env::temp_dir().join(format!("nota-session-{}", std::process::id()));
        let path = dir.join("session.json");
        let mut saved = Saved {
            queue: vec![track("a", 100.0)],
            index: Some(0),
            position: 10.0,
            listen: None,
        };
        save(&path, &saved);
        saved.position = 20.0;
        save(&path, &saved);
        assert_eq!(load(&path), saved);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(dir);
    }
}
