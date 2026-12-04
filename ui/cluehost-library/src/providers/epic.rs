//! Epic Games: each installed game has a JSON `.item` manifest under
//! `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests`.

use crate::model::{Art, Game, Launch, Source};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct Item {
    #[serde(rename = "DisplayName")]
    display_name: String,
    #[serde(rename = "InstallLocation")]
    install_location: String,
    #[serde(rename = "CatalogNamespace")]
    namespace: String,
    #[serde(rename = "CatalogItemId")]
    item_id: String,
    #[serde(rename = "AppName")]
    app_name: String,
    #[serde(rename = "AppCategories")]
    categories: Vec<String>,
    #[serde(rename = "bIsIncompleteInstall")]
    incomplete: bool,
    #[serde(rename = "MainGameAppName")]
    main_game: String,
}

pub fn manifests_dir() -> PathBuf {
    let pd = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    pd.join(r"Epic\EpicGamesLauncher\Data\Manifests")
}

/// A manifest's game, when it is a complete install of a game (not a DLC or an engine).
pub fn parse_item(json: &str) -> Option<Game> {
    let it: Item = serde_json::from_str(json).ok()?;
    let is_game = it.categories.iter().any(|c| c.eq_ignore_ascii_case("games"));
    let is_addon = !it.main_game.is_empty() && it.main_game != it.app_name;
    if it.incomplete || !is_game || is_addon || it.app_name.is_empty() || it.install_location.is_empty() {
        return None;
    }
    Some(Game {
        source: Source::Epic,
        id: it.app_name.clone(),
        name: super::clean_name(if it.display_name.is_empty() { &it.app_name } else { &it.display_name }),
        install_dir: Some(PathBuf::from(&it.install_location)),
        launch: Launch::Uri(format!(
            "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
            it.namespace, it.item_id, it.app_name
        )),
        art: Art::default(),
        steam_appid: None,
    })
}

pub fn scan_dir(dir: &Path) -> Vec<Game> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut games: Vec<Game> = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")) {
            continue;
        }
        let Some(g) = std::fs::read_to_string(&p).ok().and_then(|t| parse_item(&t)) else { continue };
        if !games.iter().any(|x| x.id == g.id) {
            games.push(g);
        }
    }
    games
}

pub fn scan() -> Vec<Game> {
    scan_dir(&manifests_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(app: &str, cats: &str, main: &str, incomplete: bool) -> String {
        format!(
            r#"{{"DisplayName":"Alan Wake 2™","InstallLocation":"D:\\Epic\\AlanWake2","CatalogNamespace":"ns1","CatalogItemId":"id1","AppName":"{app}","AppCategories":[{cats}],"bIsIncompleteInstall":{incomplete},"MainGameAppName":"{main}"}}"#
        )
    }

    #[test]
    fn parses_games_and_skips_the_rest() {
        let g = parse_item(&item("Cowbird", r#""public","games","applications""#, "Cowbird", false)).unwrap();
        assert_eq!(g.key(), "epic:Cowbird");
        assert_eq!(g.name, "Alan Wake 2");
        assert_eq!(g.launch, Launch::Uri("com.epicgames.launcher://apps/ns1%3Aid1%3ACowbird?action=launch&silent=true".into()));
        assert_eq!(g.install_dir, Some(PathBuf::from(r"D:\Epic\AlanWake2")));
        assert!(parse_item(&item("UE_5.4", r#""engines""#, "", false)).is_none());
        assert!(parse_item(&item("Dlc1", r#""games""#, "Cowbird", false)).is_none());
        assert!(parse_item(&item("Cowbird", r#""games""#, "", true)).is_none());
        assert!(parse_item("{").is_none());
    }

    #[test]
    fn scans_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("A.item"), item("Cowbird", r#""games""#, "", false)).unwrap();
        std::fs::write(tmp.path().join("B.item"), item("Cowbird", r#""games""#, "", false)).unwrap();
        std::fs::write(tmp.path().join("C.txt"), "x").unwrap();
        assert_eq!(scan_dir(tmp.path()).len(), 1);
    }
}
