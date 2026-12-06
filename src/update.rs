use crate::i18n::{tr, trf};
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub notes: String,
    pub page: String,
    #[serde(skip)]
    zip: String,
    #[serde(skip)]
    apk: Option<String>,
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

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

pub fn start(app: &AppHandle, enabled: bool) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
    if !enabled {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            if let Some(found) = check().await {
                let fresh = FOUND.lock().unwrap().as_ref().map_or(true, |f| f.version != found.version);
                if fresh {
                    *FOUND.lock().unwrap() = Some(found.clone());
                    let _ = app.emit("update", found);
                }
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

async fn check() -> Option<Available> {
    let release: Release = client().get(LATEST).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    if !newer(&release.tag_name, env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let asset = |wanted: &dyn Fn(&str) -> bool| release.assets.iter().find(|a| wanted(&a.name)).map(|a| a.browser_download_url.clone());
    let zip = asset(&|name| name.ends_with("-windows.zip"))?;
    let apk = asset(&|name| name == "Nota-mobile.apk");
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

fn extract(archive: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| e.to_string())?;
    let mut file = zip.by_name(name).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    file.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[tauri::command]
pub fn update_open() {
    if let Some(found) = FOUND.lock().unwrap().as_ref() {
        let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(&found.page).spawn();
    }
}

#[tauri::command]
pub fn update_get() -> Option<Available> {
    FOUND.lock().unwrap().clone()
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let found = FOUND.lock().unwrap().clone().ok_or_else(|| tr("Оновлення не знайдено").to_string())?;
    let failed = |error: String| trf("Не вдалося оновити: {error}", &[("error", &error)]);
    let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    let http = client();
    let archive = download(&http, &found.zip).await.map_err(failed)?;
    let fresh = extract(&archive, "Nota.exe").map_err(failed)?;

    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| failed(e.to_string()))?;
    if let Err(error) = std::fs::write(&exe, &fresh) {
        let _ = std::fs::rename(&old, &exe);
        return Err(failed(error.to_string()));
    }

    let apk_path = exe.with_file_name("Nota-mobile.apk");
    if let (true, Some(url)) = (apk_path.exists(), found.apk.as_deref()) {
        if let Ok(apk) = download(&http, url).await {
            let _ = std::fs::write(&apk_path, apk);
        }
    }

    restart(&app, &exe);
    Ok(())
}

fn restart(app: &AppHandle, exe: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let line = format!("/C ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display());
        let _ = std::process::Command::new("cmd").raw_arg(line).creation_flags(0x0800_0000).spawn();
    }
    crate::quit_app(app);
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions_compare_numerically() {
        assert!(newer("v0.4.1", "0.4.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(newer("v1.0.0", "0.99.0"));
        assert!(!newer("v0.4.0", "0.4.0"));
        assert!(!newer("v0.3.9", "0.4.0"));
    }
}
