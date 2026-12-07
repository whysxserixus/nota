use crate::i18n::{tr, trf};
use crate::Locked;
use serde::{Deserialize, Serialize};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Emitter};

const LATEST: &str = "https://api.github.com/repos/whysxserixus/nota/releases/latest";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// Новий процес після оновлення отримує PID старого й чекає, поки той завершиться.
const WAIT_ARG: &str = "--wait-pid";
const LOADER: &str = "WebView2Loader.dll";
/// Публічний ключ Ed25519, яким release.yml підписує файли релізу (`<файл>.sig`, 64 байти).
const UPDATE_KEY: [u8; 32] = [
    0xf6, 0x5a, 0x0d, 0xa0, 0xa0, 0xb0, 0xa1, 0x40, 0x3a, 0xbc, 0x56, 0xd3, 0xb4, 0x0e, 0x83, 0xa6, 0xde, 0x6e, 0x4a, 0x5b, 0x5d, 0x74,
    0x85, 0xe1, 0xe4, 0x62, 0x97, 0x99, 0x9a, 0xde, 0xc4, 0x11,
];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub notes: String,
    pub page: String,
    #[serde(skip)]
    zip: Signed,
    #[serde(skip)]
    apk: Option<Signed>,
}

#[derive(Clone)]
struct Signed {
    url: String,
    signature: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

static FOUND: Mutex<Option<Available>> = Mutex::new(None);

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Nota/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(300))
        .build()
        .unwrap_or_default()
}

fn parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect()
}

pub fn newer(remote: &str, local: &str) -> bool {
    parts(remote) > parts(local)
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Викликати першим рядком `main`: до перевірки single-instance старий процес має завершитись.
pub fn wait_for_parent() {
    let Some(pid) = std::env::args().skip_while(|a| a != WAIT_ARG).nth(1).and_then(|p| p.parse::<u32>().ok()) else {
        return;
    };
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
        };
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(process, 30_000);
            let _ = CloseHandle(process);
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}

pub fn start(app: &AppHandle, enabled: bool) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(sibling(&exe, ".old"));
        let _ = std::fs::remove_file(sibling(&exe.with_file_name(LOADER), ".old"));
    }
    if !enabled {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            if let Some(found) = check().await {
                let fresh = FOUND.locked().as_ref().map_or(true, |f| f.version != found.version);
                if fresh {
                    *FOUND.locked() = Some(found.clone());
                    let _ = app.emit("update", found);
                }
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Реліз без підпису архіву не пропонується: встановити його однаково не можна.
async fn check() -> Option<Available> {
    let release: Release = client().get(LATEST).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    if !newer(&release.tag_name, env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let signed = |wanted: &dyn Fn(&str) -> bool| {
        let asset = release.assets.iter().find(|a| wanted(&a.name))?;
        let signature = release.assets.iter().find(|a| a.name == format!("{}.sig", asset.name))?;
        Some(Signed { url: asset.browser_download_url.clone(), signature: signature.browser_download_url.clone() })
    };
    let zip = signed(&|name| name.ends_with("-windows.zip"))?;
    let apk = signed(&|name| name == "Nota-mobile.apk");
    Some(Available {
        version: release.tag_name.trim_start_matches('v').to_string(),
        notes: release.body.unwrap_or_default(),
        page: release.html_url,
        zip,
        apk,
    })
}

async fn download(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let response = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    response.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
}

fn verify(data: &[u8], signature: &[u8]) -> Result<(), String> {
    let key = ed25519_dalek::VerifyingKey::from_bytes(&UPDATE_KEY).map_err(|e| e.to_string())?;
    let signature = ed25519_dalek::Signature::from_slice(signature).map_err(|_| tr("підпис оновлення пошкоджений").to_string())?;
    key.verify_strict(data, &signature).map_err(|_| tr("підпис оновлення не збігається – файл підмінено або пошкоджено").to_string())
}

/// Завантажує файл і його підпис; без правильного підпису повертає помилку.
async fn download_signed(http: &reqwest::Client, file: &Signed) -> Result<Vec<u8>, String> {
    let data = download(http, &file.url).await?;
    let signature = download(http, &file.signature).await?;
    verify(&data, &signature)?;
    Ok(data)
}

fn extract(archive: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| e.to_string())?;
    let mut file = zip.by_name(name).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    file.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Запис через `.new` і rename. Зайнятий файл (exe, DLL працюючого процесу) спершу відсувається в `.old`.
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fresh = sibling(path, ".new");
    let old = sibling(path, ".old");
    std::fs::write(&fresh, bytes).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&old);
    let moved = path.exists();
    if moved {
        if let Err(error) = std::fs::rename(path, &old) {
            let _ = std::fs::remove_file(&fresh);
            return Err(error.to_string());
        }
    }
    if let Err(error) = std::fs::rename(&fresh, path) {
        if moved {
            let _ = std::fs::rename(&old, path);
        }
        let _ = std::fs::remove_file(&fresh);
        return Err(error.to_string());
    }
    Ok(())
}

fn roll_back(path: &Path) {
    let _ = std::fs::rename(sibling(path, ".old"), path);
}

#[tauri::command]
pub fn update_open() {
    if let Some(found) = FOUND.locked().as_ref() {
        let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(&found.page).spawn();
    }
}

#[tauri::command]
pub fn update_get() -> Option<Available> {
    FOUND.locked().clone()
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let found = FOUND.locked().clone().ok_or_else(|| tr("Оновлення не знайдено").to_string())?;
    let failed = |error: String| trf("Не вдалося оновити: {error}", &[("error", &error)]);
    let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    let http = client();
    let archive = download_signed(&http, &found.zip).await.map_err(failed)?;
    let fresh = extract(&archive, "Nota.exe").map_err(failed)?;
    let loader = extract(&archive, LOADER).map_err(failed)?;

    replace(&exe, &fresh).map_err(failed)?;
    if let Err(error) = replace(&exe.with_file_name(LOADER), &loader) {
        roll_back(&exe);
        return Err(failed(error));
    }

    let apk_path = exe.with_file_name("Nota-mobile.apk");
    if let (true, Some(apk)) = (apk_path.exists(), found.apk.as_ref()) {
        match download_signed(&http, apk).await {
            Ok(bytes) => {
                if let Err(error) = replace(&apk_path, &bytes) {
                    log::warn!("не вдалося оновити Nota-mobile.apk: {error}");
                }
            }
            Err(error) => log::warn!("Nota-mobile.apk з релізу не взято: {error}"),
        }
    }

    std::process::Command::new(&exe)
        .arg(WAIT_ARG)
        .arg(std::process::id().to_string())
        .spawn()
        .map_err(|e| trf("Оновлення встановлено, але Nota не перезапустилась: {error}", &[("error", &e)]))?;
    crate::quit_app(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(newer("v0.4.1", "0.4.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(newer("v1.0.0", "0.99.0"));
        assert!(!newer("v0.4.0", "0.4.0"));
        assert!(!newer("v0.3.9", "0.4.0"));
    }

    /// Підпис зроблено тим самим способом, що й у release.yml: `openssl pkeyutl -sign -rawin`.
    #[test]
    fn openssl_signature_verifies() {
        let hex = "3e81d1cb4f257bc2c10553f65903336d9a601c2c7194da02202b681ab84302ccc7f5812c5448bb8e54883d44edca447c503114cf57259a64758b28ef15fad406";
        let signature: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        assert!(verify(b"Nota update test\n", &signature).is_ok());
        assert!(verify(b"Nota update test!\n", &signature).is_err());
        assert!(verify(b"Nota update test\n", &signature[..63]).is_err());
    }

    #[test]
    fn replace_keeps_old_copy_next_to_file() {
        let dir = std::env::temp_dir().join(format!("nota-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Nota.exe");
        std::fs::write(&file, b"old").unwrap();
        replace(&file, b"new").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(std::fs::read(sibling(&file, ".old")).unwrap(), b"old");
        assert!(!sibling(&file, ".new").exists());
        roll_back(&file);
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
