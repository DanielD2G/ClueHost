//! The setup log: every step and every command's output, so a failed install can be read
//! afterwards. Default path `%TEMP%\ClueHostSetup.log` (`--log` overrides it).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);

pub fn default_path() -> PathBuf {
    std::env::temp_dir().join("ClueHostSetup.log")
}

/// Opens (appends to) the log at `path`.
pub fn open(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
        *LOG.lock().unwrap() = Some((path.to_path_buf(), file));
    }
}

/// Where the log is being written, once opened.
pub fn path() -> Option<PathBuf> {
    LOG.lock().unwrap().as_ref().map(|(p, _)| p.clone())
}

/// One line, with the seconds since the epoch (the log has no other clock to agree with).
pub fn line(msg: impl AsRef<str>) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.);
    let msg = msg.as_ref();
    if cfg!(debug_assertions) {
        eprintln!("{msg}");
    }
    if let Some((_, file)) = LOG.lock().unwrap().as_mut() {
        for l in msg.lines() {
            let _ = writeln!(file, "[{secs:.3}] {l}");
        }
        let _ = file.flush();
    }
}

#[macro_export]
macro_rules! logln {
    ($($t:tt)*) => { $crate::log::line(format!($($t)*)) };
}
