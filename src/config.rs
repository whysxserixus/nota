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

/// A paired remote. Only the device knows the key; here is its SHA-256.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub hash: String,
    pub added: i64,
}

impl RemoteDevice {
    pub fn new(name: String, key: &str) -> Self {
        Self { id: random_token()[..12].to_string(), name, hash: key_hash(key), added: crate::stats::now_unix() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub discord_client_id: String,
    pub discord_enabled: bool,
    pub discord_lyrics: bool,
    /// Nota's Discord status in Spotify mode. Off by default: Spotify itself shows the "Listening to Spotify"
    /// card.
    pub discord_spotify: bool,
    pub private_mode: bool,
    pub lastfm_user: String,
    pub lastfm_session: String,
    pub discord_buttons: Vec<DiscordButton>,
    pub autoplay_radio: bool,
    /// Skip disliked tracks when a track starts by itself.
    pub skip_disliked: bool,
    pub volume: u32,
    pub shuffle: bool,
    pub repeat: String,
    pub mini_always_on_top: bool,
    /// Monitor of the mini player: `"same"` – where the main window is, `""` – where the mini player was
    /// last, otherwise the monitor name.
    pub mini_monitor: String,
    /// Hide the main window while the mini player is open.
    pub mini_hides_main: bool,
    /// Animate the cover on the "Now playing" screen.
    pub cover_motion: bool,
    pub user_agent: String,
    pub hotkeys: Hotkeys,
    pub remote_port: u16,
    /// The old shared remote key: only read, to migrate it into `remote_devices`.
    #[serde(skip_serializing)]
    pub remote_token: String,
    pub remote_devices: Vec<RemoteDevice>,
    pub resume: String,
    pub window_monitor: String,
    pub compressor: bool,
    /// Volume normalisation between tracks by `loudnessDb` from YouTube's player response.
    pub normalize: bool,
    pub eq: String,
    /// Band gains of the "Custom" equaliser in dB (`sound::BANDS`), in effect when `eq ==
    /// "custom"`.
    pub eq_bands: Vec<f32>,
    /// User presets; the active one is `eq == "my:<name>"`.
    pub eq_presets: Vec<crate::sound::EqPreset>,
    /// Sound effect (`sound::EFFECTS`).
    pub effect: String,
    pub crossfade: u32,
    pub language: String,
    pub check_updates: bool,
    /// The user's own relay for "Listen along" (`https://…`); empty → the built-in
    /// `listen::DEFAULT_RELAY`.
    pub listen_relay: String,
    /// Name in "Listening along with …"; empty → the Windows user name.
    pub listen_name: String,
    /// Open a "Listen along" room by itself as soon as music plays (and close it after 10 min of silence). On
    /// by default: the "Listen along" button in Discord is always there when something plays.
    pub listen_auto_host: bool,
    /// Shared key of the "where you left off" sync between devices (the same relay). Empty → off.
    pub sync_key: String,
    /// Unload the main window's page when it stays in the tray for long. The gain is small (331 → 311 MB
    /// while playing), so off by default.
    pub unload_page: bool,
    /// The enabled service: `youtube` or `spotify`.
    pub service: crate::playback::Source,
    /// Client ID of the user's own app from the Spotify Dashboard (not a secret). The sign-in itself is in
    /// Windows Credential Manager.
    pub spotify_client_id: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            discord_client_id: String::new(),
            discord_enabled: true,
            discord_lyrics: true,
            discord_spotify: false,
            private_mode: false,
            lastfm_user: String::new(),
            lastfm_session: String::new(),
            discord_buttons: Vec::new(),
            autoplay_radio: true,
            skip_disliked: false,
            volume: 100,
            shuffle: false,
            repeat: "off".into(),
            mini_always_on_top: true,
            mini_monitor: "same".into(),
            mini_hides_main: false,
            cover_motion: false,
            user_agent: String::new(),
            hotkeys: Hotkeys::default(),
            remote_port: 7710,
            remote_token: String::new(),
            remote_devices: Vec::new(),
            resume: "paused".into(),
            window_monitor: String::new(),
            compressor: false,
            normalize: false,
            eq: "off".into(),
            eq_bands: vec![0.0; crate::sound::BANDS],
            eq_presets: Vec::new(),
            effect: "none".into(),
            crossfade: 3,
            language: String::new(),
            check_updates: true,
            listen_relay: String::new(),
            listen_name: String::new(),
            listen_auto_host: true,
            sync_key: String::new(),
            unload_page: false,
            service: Default::default(),
            spotify_client_id: String::new(),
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
                log::warn!("config.json пошкоджений ({err}), беру стандартні значення");
                crate::files::set_aside(&file);
                Config::default()
            }
        },
        Err(_) => Config::default(),
    };
    crate::sound::tidy(&mut cfg);
    if !crate::i18n::valid(&cfg.language) {
        cfg.language.clear();
    }
    let legacy = std::mem::take(&mut cfg.remote_token);
    let migrated = legacy.len() >= 16;
    if migrated {
        cfg.remote_devices.push(RemoteDevice::new(String::new(), &legacy));
    }
    if migrated || !file.exists() {
        save(app, &cfg);
    }
    cfg
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("ОС не дала випадкових байтів");
    bytes
}

/// 128 random bits from the OS, 32 hex characters.
pub(crate) fn random_token() -> String {
    hex(&random_bytes::<16>())
}

pub fn key_hash(key: &str) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(key.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn save(app: &AppHandle, cfg: &Config) {
    let Some(file) = path(app) else { return };
    if let Ok(raw) = serde_json::to_string_pretty(cfg) {
        if let Err(err) = crate::files::write_atomic(&file, raw) {
            log::error!("не вдалося зберегти config.json: {err}");
        }
    }
}
