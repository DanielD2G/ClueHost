//! EA app: its games register an "Uninstall" entry whose folder holds
//! `__Installer\installerdata.xml`; that file names the game's executable.

use crate::model::{Art, Game, Launch, Source};
use crate::reg::uninstall_entries;
use std::path::{Path, PathBuf};

/// The executable an `installerdata.xml` launches, relative to the game folder. Its paths
/// start with a registry reference to the folder (`[HKEY_…\Install Dir]bin\game.exe`).
pub fn exe_from_installer_data(xml: &str) -> Option<String> {
    let start = xml.find("<filePath>")? + "<filePath>".len();
    let end = xml[start..].find("</filePath>")? + start;
    let raw = xml[start..end].trim();
    let rel = match raw.rfind(']') {
        Some(i) => &raw[i + 1..],
        None => raw,
    };
    let rel = rel.trim_start_matches(['\\', '/']).trim();
    rel.to_lowercase().ends_with(".exe").then(|| rel.to_owned())
}

pub fn to_game(key_name: &str, name: &str, dir: &Path) -> Option<Game> {
    let xml = std::fs::read_to_string(dir.join("__Installer").join("installerdata.xml")).ok()?;
    let rel = exe_from_installer_data(&xml)?;
    let exe = dir.join(rel);
    let id: String = key_name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_').collect();
    (!id.is_empty()).then(|| Game {
        source: Source::Ea,
        id,
        name: super::clean_name(name),
        install_dir: Some(dir.to_path_buf()),
        launch: Launch::Exe { cwd: exe.parent().map(PathBuf::from), path: exe, args: String::new() },
        art: Art::default(),
        steam_appid: None,
    })
}

pub fn scan() -> Vec<Game> {
    uninstall_entries()
        .into_iter()
        .filter_map(|(key_name, k)| {
            let publisher = k.string("Publisher").unwrap_or_default().to_lowercase();
            if !publisher.contains("electronic arts") {
                return None;
            }
            let dir = PathBuf::from(k.string("InstallLocation")?.trim_matches('"'));
            to_game(&key_name, &k.string("DisplayName")?, &dir)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_executable() {
        let xml = r#"<DiPManifest><runtime><launcher><filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\EA Games\STAR WARS Jedi Survivor\Install Dir]JediSurvivor.exe</filePath></launcher></runtime></DiPManifest>"#;
        assert_eq!(exe_from_installer_data(xml).as_deref(), Some("JediSurvivor.exe"));
        assert_eq!(exe_from_installer_data("<filePath>bin\\x.exe</filePath>").as_deref(), Some("bin\\x.exe"));
        assert_eq!(exe_from_installer_data("<filePath>[X]readme.txt</filePath>"), None);
    }

    #[test]
    fn builds_a_game_from_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("__Installer")).unwrap();
        std::fs::write(tmp.path().join("__Installer").join("installerdata.xml"), "<filePath>[K]bin\\game.exe</filePath>").unwrap();
        let g = to_game("{1234-ABC}", "Jedi™", tmp.path()).unwrap();
        assert_eq!(g.key(), "ea:1234-ABC");
        assert_eq!(g.name, "Jedi");
        assert!(matches!(&g.launch, Launch::Exe { path, .. } if path.ends_with(r"bin\game.exe")));
    }
}
