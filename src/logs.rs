use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

/// Після 1 МБ журнал переїжджає в `nota.log.1` (попередній `.1` затирається).
const LIMIT: u64 = 1_000_000;

struct FileLog {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

static LOG: OnceLock<FileLog> = OnceLock::new();

impl log::Log for FileLog {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        meta.level() <= log::Level::Info && meta.target().starts_with(env!("CARGO_CRATE_NAME"))
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{} {:<5} {}\n", stamp(crate::stats::now_unix()), record.level(), record.args());
        #[cfg(debug_assertions)]
        eprint!("{line}");
        let mut slot = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().and_then(|f| f.metadata().ok()).is_some_and(|m| m.len() > LIMIT) {
            *slot = None;
            let _ = fs::rename(&self.path, self.path.with_extension("log.1"));
        }
        if slot.is_none() {
            *slot = OpenOptions::new().create(true).append(true).open(&self.path).ok();
        }
        if let Some(file) = slot.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

/// Пише `log::*` у `<dir>/nota.log`. Без теки (не вдалось визначити AppData) журнал лише в stderr debug-збірки.
pub fn init(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let _ = fs::create_dir_all(&dir);
    let logger = LOG.get_or_init(|| FileLog { path: dir.join("nota.log"), file: Mutex::new(None) });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

pub fn file() -> Option<&'static Path> {
    LOG.get().map(|log| log.path.as_path())
}

/// `2026-12-07 10:15:00Z` з Unix-часу (UTC), без сторонніх крейтів.
pub(crate) fn stamp(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(stamp(1_796_646_896), "2026-12-07 12:34:56Z");
    }
}
