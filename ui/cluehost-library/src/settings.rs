//! The user's library choices, in `%LOCALAPPDATA%\ClueHost\library.json`: which games stay
//! out of Clue and which ones get optimized for the stream.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Keys of games the user took out of Clue (every found game shows otherwise).
    pub hidden: BTreeSet<String>,
    /// Keys of games to optimize with the NVIDIA app while streaming (off unless chosen,
    /// since it changes the game's own settings for the session).
    pub optimize: BTreeSet<String>,
}

impl Settings {
    pub fn load_from(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn load() -> Settings {
        Settings::load_from(&crate::paths::library_file())
    }

    /// Writes through a temp file so a crash never leaves half a file.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        std::fs::rename(&tmp, path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&crate::paths::library_file())
    }

    pub fn shown(&self, key: &str) -> bool {
        !self.hidden.contains(key)
    }

    pub fn set_shown(&mut self, key: &str, shown: bool) {
        if shown {
            self.hidden.remove(key);
        } else {
            self.hidden.insert(key.to_owned());
        }
    }

    pub fn optimized(&self, key: &str) -> bool {
        self.optimize.contains(key)
    }

    pub fn set_optimized(&mut self, key: &str, on: bool) {
        if on {
            self.optimize.insert(key.to_owned());
        } else {
            self.optimize.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("sub").join("library.json");
        assert_eq!(Settings::load_from(&f), Settings::default());
        let mut s = Settings::default();
        s.set_shown("steam:1", false);
        s.set_optimized("steam:2", true);
        s.save_to(&f).unwrap();
        let back = Settings::load_from(&f);
        assert!(!back.shown("steam:1") && back.shown("steam:2"));
        assert!(back.optimized("steam:2") && !back.optimized("steam:1"));
        std::fs::write(&f, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&f), Settings::default());
    }
}
