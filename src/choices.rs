//! "Wrong song": which matches the guest rejected. Remembered between launches so as not to make the same
//! mistake twice.

use crate::files;
use crate::Locked;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

const LIMIT: usize = 500;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Choice {
    /// The host's song and our service (`room_track::match_key`).
    song: String,
    wrong: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Choices {
    file: Option<PathBuf>,
    /// Newest at the end.
    list: Mutex<Vec<Choice>>,
}

impl Choices {
    pub fn load(file: Option<PathBuf>) -> Self {
        let list = file.as_ref().and_then(|file| std::fs::read_to_string(file).ok()).and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
        Self { file, list: Mutex::new(list) }
    }

    pub fn reject(&self, song: &str, id: &str) {
        let mut list = self.list.locked();
        let mut choice = match list.iter().position(|c| c.song == song) {
            Some(at) => list.remove(at),
            None => Choice { song: song.into(), ..Default::default() },
        };
        if !choice.wrong.iter().any(|known| known == id) {
            choice.wrong.push(id.into());
        }
        list.push(choice);
        let extra = list.len().saturating_sub(LIMIT);
        list.drain(..extra);
        let Some(file) = &self.file else { return };
        let saved = serde_json::to_string(&*list).map_err(std::io::Error::other).and_then(|raw| files::write_atomic(file, raw));
        if let Err(error) = saved {
            log::warn!("«Слухати разом»: не вдалося запам'ятати вибір: {error}");
        }
    }

    pub fn wrong(&self, song: &str, id: &str) -> bool {
        self.list.locked().iter().any(|c| c.song == song && c.wrong.iter().any(|known| known == id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejected_match_stays_rejected_after_a_restart_and_only_for_its_song() {
        let file = std::env::temp_dir().join(format!("nota-choices-{}.json", std::process::id()));
        let choices = Choices::load(Some(file.clone()));
        choices.reject("São Paulo|302", "short");
        let again = Choices::load(Some(file.clone()));
        assert!(again.wrong("São Paulo|302", "short"));
        assert!(!again.wrong("São Paulo|149", "short"));
        assert!(!again.wrong("São Paulo|302", "long"));
        std::fs::remove_file(file).unwrap();
    }
}
