//! Where the library keeps its files: `%LOCALAPPDATA%\ClueHost\…`.

use std::path::PathBuf;

/// `%LOCALAPPDATA%\ClueHost` (`CLUEHOST_DATA_DIR` overrides it, for tests).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLUEHOST_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    base.join("ClueHost")
}

pub fn library_file() -> PathBuf {
    data_dir().join("library.json")
}

pub fn art_cache() -> PathBuf {
    data_dir().join("library").join("art")
}

pub fn optimize_dir() -> PathBuf {
    data_dir().join("optimize")
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// A key as a folder name (`steam:292030` → `steam_292030`).
pub fn key_dir_name(key: &str) -> String {
    key.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect()
}

/// The folder next to this program (where the sibling helpers live).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    #[test]
    fn key_dir_names_are_safe() {
        assert_eq!(super::key_dir_name("steam:292030"), "steam_292030");
        assert_eq!(super::key_dir_name("xbox:Microsoft.Limitless"), "xbox_Microsoft.Limitless");
        assert_eq!(super::key_dir_name("epic:a/b\\c"), "epic_a_b_c");
    }
}
