//! Manual lyrics offset per videoId: a map in `lyric_offsets.json` next to config.json. Rust sees
//! it (so that the Discord status shows the same line as the UI), and the UI/remote reach it
//! through commands. The value is in seconds; the sign means the same as in the UI: effective
//! lyrics time = position + offset.

use crate::*;
use std::collections::HashMap;
use std::path::Path;

/// Reads the videoId→offset(s) map from the file; a missing/broken file → empty.
pub(crate) fn load(path: Option<&Path>) -> HashMap<String, f64> {
    let Some(path) = path else { return HashMap::new() };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Track offset in seconds; 0 if not set.
pub(crate) fn get(shared: &Shared, video_id: &str) -> f64 {
    shared.lyric_offsets.locked().get(video_id).copied().unwrap_or(0.0)
}

/// Saves the track offset (rounded to 0.1 s; 0 removes the entry) and writes the file
/// atomically.
pub(crate) fn set(shared: &Shared, video_id: &str, offset: f64) {
    let offset = if offset.is_finite() { (offset * 10.0).round() / 10.0 } else { 0.0 };
    {
        let mut map = shared.lyric_offsets.locked();
        if offset == 0.0 {
            map.remove(video_id);
        } else {
            map.insert(video_id.to_string(), offset);
        }
    }
    persist(shared);
}

fn persist(shared: &Shared) {
    let Some(path) = shared.offsets_file.as_deref() else { return };
    let text = {
        let map = shared.lyric_offsets.locked();
        serde_json::to_string(&*map)
    };
    match text {
        Ok(text) => {
            if let Err(err) = crate::files::write_atomic(path, text) {
                log::warn!("не вдалося зберегти зсув тексту: {err}");
            }
        }
        Err(err) => log::warn!("не вдалося серіалізувати зсув тексту: {err}"),
    }
}
