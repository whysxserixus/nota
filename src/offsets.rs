//! Ручний зсув тексту (lyric offset) per-videoId: мапа у `lyric_offsets.json` поруч із config.json.
//! Бачить Rust (щоб Discord-статус показував той самий рядок, що й UI) і доступний UI/пульту через
//! команди. Значення – секунди; семантика знаку як в UI: ефективний час тексту = позиція + offset.

use crate::*;
use std::collections::HashMap;
use std::path::Path;

/// Читає мапу videoId→offset(с) із файлу; відсутній/зламаний файл → порожня.
pub(crate) fn load(path: Option<&Path>) -> HashMap<String, f64> {
    let Some(path) = path else { return HashMap::new() };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Офсет треку в секундах; 0, якщо не задано.
pub(crate) fn get(shared: &Shared, video_id: &str) -> f64 {
    shared.lyric_offsets.locked().get(video_id).copied().unwrap_or(0.0)
}

/// Зберігає офсет треку (округлення до 0.1 с; 0 прибирає запис) і атомарно пише файл.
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
