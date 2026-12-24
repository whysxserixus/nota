//! Equaliser, sound effects and spectrum. The engine receives ready band gains, not a preset name.

use crate::config::Config;
use crate::*;

/// The band frequencies are in `inject.js` (`BAND_HZ`) and `ui/eq.js`.
pub(crate) const BANDS: usize = 6;
const MAX_GAIN: f32 = 12.0;
const MAX_MINE: usize = 20;
const MAX_NAME: usize = 30;
/// User preset in `Config::eq`: `my:<name>`.
const MINE: &str = "my:";

const PRESETS: [(&str, [f32; BANDS]); 8] = [
    ("bass", [6.0, 4.5, 0.0, 0.0, 0.0, 0.0]),
    ("vocal", [-3.0, -1.5, 1.0, 3.5, 3.0, 1.0]),
    ("rock", [4.5, 2.5, -1.5, 0.5, 3.0, 4.0]),
    ("electronic", [5.5, 3.0, -1.0, 0.5, 2.5, 4.5]),
    ("hiphop", [6.0, 3.5, 0.0, -1.0, 1.5, 2.5]),
    ("pop", [-1.0, 1.0, 2.5, 3.0, 1.5, -0.5]),
    ("treble", [0.0, 0.0, 0.0, 1.0, 4.0, 6.0]),
    ("night", [-6.0, -3.0, 0.0, 2.0, 1.0, -2.0]),
];

const EFFECTS: [&str; 5] = ["none", "underwater", "hall", "orbit", "phone"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqPreset {
    pub name: String,
    pub bands: Vec<f32>,
}

/// Gains that should sound now; `None` – the equaliser is off.
fn gains(cfg: &Config) -> Option<Vec<f32>> {
    match cfg.eq.as_str() {
        "off" => None,
        "custom" => Some(cfg.eq_bands.clone()),
        id => match id.strip_prefix(MINE) {
            Some(name) => cfg.eq_presets.iter().find(|p| p.name == name).map(|p| p.bands.clone()),
            None => PRESETS.iter().find(|(preset, _)| *preset == id).map(|(_, bands)| bands.to_vec()),
        },
    }
}

fn known(cfg: &Config, id: &str) -> bool {
    match id.strip_prefix(MINE) {
        Some(name) => cfg.eq_presets.iter().any(|p| p.name == name),
        None => id == "off" || id == "custom" || PRESETS.iter().any(|(preset, _)| *preset == id),
    }
}

fn valid_bands(bands: &[f32]) -> bool {
    bands.len() == BANDS && bands.iter().all(|g| g.is_finite() && g.abs() <= MAX_GAIN)
}

/// Tidies up what was read from disk; spreads the 4 bands of the old equaliser over 6.
pub(crate) fn tidy(cfg: &mut Config) {
    if let [low, low_mid, high_mid, high] = cfg.eq_bands[..] {
        cfg.eq_bands = vec![low, low / 2.0, low_mid / 2.0, low_mid, high_mid, high];
    }
    cfg.eq_bands.resize(BANDS, 0.0);
    for gain in &mut cfg.eq_bands {
        *gain = gain.clamp(-MAX_GAIN, MAX_GAIN);
    }
    cfg.eq_presets.retain(|p| valid_bands(&p.bands));
    if !known(cfg, &cfg.eq) {
        cfg.eq = "off".into();
    }
    if !EFFECTS.contains(&cfg.effect.as_str()) {
        cfg.effect = "none".into();
    }
}

fn save_preset(cfg: &mut Config, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(tr("назва пресету – від 1 до 30 символів").into());
    }
    let bands = gains(cfg).unwrap_or_else(|| vec![0.0; BANDS]);
    match cfg.eq_presets.iter().position(|p| p.name == name) {
        Some(i) => cfg.eq_presets[i].bands = bands,
        None if cfg.eq_presets.len() >= MAX_MINE => return Err(tr("забагато власних пресетів").into()),
        None => cfg.eq_presets.push(EqPreset { name: name.into(), bands }),
    }
    cfg.eq = format!("{MINE}{name}");
    Ok(())
}

/// A deleted active preset keeps sounding as "Custom".
fn delete_preset(cfg: &mut Config, name: &str) {
    if cfg.eq.strip_prefix(MINE) == Some(name) {
        if let Some(bands) = gains(cfg) {
            cfg.eq_bands = bands;
        }
        cfg.eq = "custom".into();
    }
    cfg.eq_presets.retain(|p| p.name != name);
}

pub(crate) fn push(app: &AppHandle, cfg: &Config) {
    engine_cmd(app, "eq", &serde_json::json!(gains(cfg)));
    engine_cmd(app, "effect", &Value::from(cfg.effect.as_str()));
}

pub(crate) fn view(cfg: &Config) -> Value {
    let presets: Vec<Value> = PRESETS.iter().map(|(id, bands)| serde_json::json!({ "id": id, "bands": bands })).collect();
    serde_json::json!({
        "compressor": cfg.compressor,
        "normalize": cfg.normalize,
        "crossfade": cfg.crossfade,
        "eq": cfg.eq,
        "eqBands": cfg.eq_bands,
        "eqPresets": presets,
        "eqMine": cfg.eq_presets,
        "effect": cfg.effect,
    })
}

/// Changes the config, saves it, passes it to the engine and returns the new state for the
/// interface.
fn update(app: &AppHandle, change: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Value, String> {
    let shared = app.state::<Shared>();
    let mut cfg = shared.config.locked();
    change(&mut cfg)?;
    config::save(app, &cfg);
    push(app, &cfg);
    Ok(view(&cfg))
}

#[tauri::command]
pub(crate) fn sound_get(shared: State<'_, Shared>) -> Value {
    view(&shared.config.locked())
}

#[tauri::command]
pub(crate) fn eq_set(app: AppHandle, preset: String) -> Result<Value, String> {
    update(&app, |cfg| {
        if !known(cfg, &preset) {
            return Err(tr("невідомий пресет").into());
        }
        cfg.eq = preset;
        Ok(())
    })
}

#[tauri::command]
pub(crate) fn eq_bands_set(app: AppHandle, bands: Vec<f32>) -> Result<Value, String> {
    update(&app, |cfg| {
        if !valid_bands(&bands) {
            return Err(tr("погані смуги еквалайзера").into());
        }
        cfg.eq_bands = bands;
        cfg.eq = "custom".into();
        Ok(())
    })
}

#[tauri::command]
pub(crate) fn eq_preset_save(app: AppHandle, name: String) -> Result<Value, String> {
    update(&app, |cfg| save_preset(cfg, &name))
}

#[tauri::command]
pub(crate) fn eq_preset_delete(app: AppHandle, name: String) -> Result<Value, String> {
    update(&app, |cfg| {
        delete_preset(cfg, &name);
        Ok(())
    })
}

#[tauri::command]
pub(crate) fn effect_set(app: AppHandle, effect: String) -> Result<Value, String> {
    update(&app, |cfg| {
        if !EFFECTS.contains(&effect.as_str()) {
            return Err(tr("невідомий ефект").into());
        }
        cfg.effect = effect;
        Ok(())
    })
}

/// The engine sends the spectrum for a few seconds after each call, so a forgotten window
/// does not hold it.
#[tauri::command]
pub(crate) fn spectrum_watch(app: AppHandle) {
    engine_cmd(&app, "spectrum", &Value::Null);
}

#[tauri::command]
pub(crate) fn engine_spectrum(app: AppHandle, mut bins: Vec<u8>) {
    bins.truncate(64);
    let _ = app.emit_to("main", "spectrum", bins);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_four_bands_become_six() {
        let mut cfg = Config { eq: "custom".into(), eq_bands: vec![6.0, 2.0, -4.0, 20.0], ..Default::default() };
        tidy(&mut cfg);
        assert_eq!(gains(&cfg), Some(vec![6.0, 3.0, 1.0, 2.0, -4.0, 12.0]));
    }

    #[test]
    fn unknown_values_fall_back() {
        let mut cfg = Config { eq: "my:нема".into(), effect: "x".into(), ..Default::default() };
        tidy(&mut cfg);
        assert_eq!((cfg.eq.as_str(), cfg.effect.as_str(), gains(&cfg)), ("off", "none", None));
    }

    #[test]
    fn deleting_active_preset_keeps_its_sound() {
        let mut cfg = Config { eq: "rock".into(), ..Default::default() };
        let rock = gains(&cfg);
        save_preset(&mut cfg, " Моє ").unwrap();
        assert_eq!(cfg.eq, "my:Моє");
        delete_preset(&mut cfg, "Моє");
        assert_eq!((cfg.eq.as_str(), gains(&cfg)), ("custom", rock));
        assert!(cfg.eq_presets.is_empty());
    }

    #[test]
    fn preset_names_and_count_are_limited() {
        let mut cfg = Config::default();
        assert!(save_preset(&mut cfg, "  ").is_err());
        assert!(save_preset(&mut cfg, &"я".repeat(31)).is_err());
        for i in 0..MAX_MINE {
            save_preset(&mut cfg, &i.to_string()).unwrap();
        }
        assert!(save_preset(&mut cfg, "ще").is_err());
        assert!(save_preset(&mut cfg, "0").is_ok());
    }
}
