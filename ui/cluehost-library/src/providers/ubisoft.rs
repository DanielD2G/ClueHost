//! Ubisoft Connect: `HKLM\SOFTWARE\Ubisoft\Launcher\Installs\<id>` holds each game's folder;
//! its "Uplay Install <id>" uninstall entry holds the name.

use crate::model::{Art, Game, Launch, Source};
use crate::reg::{uninstall_entries, Hive, Key, View};
use std::path::PathBuf;

pub fn to_game(id: &str, dir: &str, name: Option<String>) -> Option<Game> {
    let dir = dir.trim().trim_end_matches(['/', '\\']).replace('/', "\\");
    if dir.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let folder = PathBuf::from(&dir);
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
        folder.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| id.to_owned())
    });
    Some(Game {
        source: Source::Ubisoft,
        id: id.to_owned(),
        name: super::clean_name(&name),
        install_dir: Some(folder),
        launch: Launch::Uri(format!("uplay://launch/{id}/0")),
        art: Art::default(),
        steam_appid: None,
    })
}

pub fn scan() -> Vec<Game> {
    let Some(root) = Key::open(Hive::LocalMachine, r"SOFTWARE\Ubisoft\Launcher\Installs", View::Wow32) else {
        return Vec::new();
    };
    let names: Vec<(String, String)> = uninstall_entries()
        .into_iter()
        .filter_map(|(n, k)| {
            let id = n.strip_prefix("Uplay Install ")?.to_owned();
            Some((id, k.string("DisplayName")?))
        })
        .collect();
    root.subkeys()
        .into_iter()
        .filter_map(|id| {
            let dir = root.subkey(&id)?.string("InstallDir")?;
            let name = names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone());
            to_game(&id, &dir, name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn games_from_install_keys() {
        let g = super::to_game("5595", "D:/Ubisoft/Assassin's Creed Mirage/", None).unwrap();
        assert_eq!(g.key(), "ubisoft:5595");
        assert_eq!(g.name, "Assassin's Creed Mirage");
        assert_eq!(g.launch, crate::Launch::Uri("uplay://launch/5595/0".into()));
        assert_eq!(super::to_game("5595", "D:/X", Some("Real Name".into())).unwrap().name, "Real Name");
        assert!(super::to_game("abc", "D:/X", None).is_none());
        assert!(super::to_game("1", "  ", None).is_none());
    }
}
