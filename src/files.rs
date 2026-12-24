use std::{fs, io, path::Path};

/// Writes through `*.tmp` and `rename`, so an interrupted write leaves no half-written
/// file.
pub fn write_atomic(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

/// Moves a damaged file to `<name>.bad`, so that the next save does not overwrite it.
pub fn set_aside(path: &Path) {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    match fs::rename(path, &bad) {
        Ok(()) => log::warn!("{} пошкоджений, відкладено в {}", path.display(), Path::new(&bad).display()),
        Err(err) => log::error!("не вдалося відкласти пошкоджений {}: {err}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_atomically_and_sets_aside() {
        let dir = std::env::temp_dir().join(format!("nota-files-{}", std::process::id()));
        let path = dir.join("a.json");
        write_atomic(&path, "1").unwrap();
        write_atomic(&path, "2").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "2");
        assert!(!dir.join("a.json.tmp").exists());
        set_aside(&path);
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(dir.join("a.json.bad")).unwrap(), "2");
        let _ = fs::remove_dir_all(dir);
    }
}
