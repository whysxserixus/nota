use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub mini_player: String,
    pub show_window: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            play_pause: "Ctrl+Alt+P".into(),
            next: "Ctrl+Alt+Right".into(),
            previous: "Ctrl+Alt+Left".into(),
            mini_player: "Ctrl+Alt+M".into(),
            show_window: "Ctrl+Alt+N".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiscordButton {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub discord_client_id: String,
    pub discord_enabled: bool,
    pub discord_lyrics: bool,
    pub private_mode: bool,
    pub lastfm_user: String,
    pub lastfm_session: String,
    pub discord_buttons: Vec<DiscordButton>,
    pub autoplay_radio: bool,
    pub volume: u32,
    pub shuffle: bool,
    pub repeat: String,
    pub mini_always_on_top: bool,
    pub user_agent: String,
    pub hotkeys: Hotkeys,
    pub remote_port: u16,
    pub remote_token: String,
    pub resume: String,
    pub window_monitor: String,
    pub compressor: bool,
    pub eq: String,
    pub crossfade: u32,
    pub language: String,
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            discord_client_id: String::new(),
            discord_enabled: true,
            discord_lyrics: true,
            private_mode: false,
            lastfm_user: String::new(),
            lastfm_session: String::new(),
            discord_buttons: Vec::new(),
            autoplay_radio: true,
            volume: 100,
            shuffle: false,
            repeat: "off".into(),
            mini_always_on_top: true,
            user_agent: String::new(),
            hotkeys: Hotkeys::default(),
            remote_port: 7710,
            remote_token: String::new(),
            resume: "paused".into(),
            window_monitor: String::new(),
            compressor: false,
            eq: "off".into(),
            crossfade: 3,
            language: String::new(),
            check_updates: true,
        }
    }
}

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("config.json"))
}

pub fn load(app: &AppHandle) -> Config {
    let Some(file) = path(app) else {
        return Config::default();
    };
    let mut cfg = match fs::read_to_string(&file) {
        Ok(raw) => match serde_json::from_str::<Config>(&raw) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("[nota] config.json пошкоджений ({err}), беру стандартні значення");
                return Config::default();
            }
        },
        Err(_) => Config::default(),
    };
    if !matches!(cfg.eq.as_str(), "off" | "bass" | "vocal") {
        cfg.eq = "off".into();
    }
    if !crate::i18n::valid(&cfg.language) {
        cfg.language.clear();
    }
    let missing_token = cfg.remote_token.len() < 16;
    if missing_token {
        cfg.remote_token = random_token();
    }
    if missing_token || !file.exists() {
        save(app, &cfg);
    }
    cfg
}

pub(crate) fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    let part = || RandomState::new().hash_one(std::time::SystemTime::now());
    format!("{:016x}{:016x}", part(), part())
}

pub fn save(app: &AppHandle, cfg: &Config) {
    let Some(file) = path(app) else { return };
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(raw) = serde_json::to_string_pretty(cfg) {
        if let Err(err) = fs::write(&file, raw) {
            eprintln!("[nota] не вдалося зберегти config.json: {err}");
        }
    }
}
