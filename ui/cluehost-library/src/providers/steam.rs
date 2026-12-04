//! Steam: `libraryfolders.vdf` lists the libraries, each `steamapps\appmanifest_<appid>.acf`
//! is an installed app, and `appcache\librarycache\<appid>` holds its art.

use crate::model::{Art, Game, Launch, Source};
use crate::reg::{Hive, Key, View};
use crate::vdf;
use std::path::{Path, PathBuf};

/// Apps Steam installs that are not games: redistributables, runtimes, tools.
const NOT_GAMES: &[u32] = &[
    228980,  // Steamworks Common Redistributables
    250820,  // SteamVR
    1007,    // Steam client (legacy)
    1070560, // Steam Linux Runtime 1.0
    1391110, // Steam Linux Runtime 2.0
    1628350, // Steam Linux Runtime 3.0
    1493710, // Proton Experimental
    1826330, // Proton EasyAntiCheat Runtime
    1161040, // Proton BattlEye Runtime
    431960,  // Wallpaper Engine (an app)
];

/// Name fragments of non-games (case-insensitive).
const NOT_GAME_NAMES: &[&str] = &[
    "redistributable",
    "steamworks common",
    "proton ",
    "steam linux runtime",
    "steamvr",
    "dedicated server",
    "soundtrack",
    "sdk",
];

/// The Steam folder: HKCU SteamPath, else HKLM InstallPath.
pub fn steam_dir() -> Option<PathBuf> {
    let user = Key::open(Hive::CurrentUser, r"Software\Valve\Steam", View::Native)
        .and_then(|k| k.string("SteamPath"));
    let machine = || {
        Key::open(Hive::LocalMachine, r"SOFTWARE\Valve\Steam", View::Wow32).and_then(|k| k.string("InstallPath"))
    };
    let dir = PathBuf::from(user.or_else(machine)?.replace('/', "\\"));
    dir.is_dir().then_some(dir)
}

/// The library folders of a `libraryfolders.vdf`.
pub fn library_paths(vdf_text: &str) -> Vec<PathBuf> {
    let root = vdf::parse(vdf_text);
    let Some(lf) = root.get("libraryfolders") else {
        return Vec::new();
    };
    lf.entries()
        .iter()
        .filter_map(|(_, node)| match node {
            // Old format: "1" "D:\\SteamLibrary"
            vdf::Vdf::Value(p) => Some(PathBuf::from(p)),
            vdf::Vdf::Block(_) => node.str("path").map(PathBuf::from),
        })
        .collect()
}

/// An `appmanifest_*.acf`'s (appid, name, installdir) when the app is fully installed.
pub fn parse_manifest(text: &str) -> Option<(u32, String, String)> {
    let root = vdf::parse(text);
    let st = root.get("AppState")?;
    let appid: u32 = st.str("appid")?.trim().parse().ok()?;
    let name = st.str("name").unwrap_or("").trim().to_owned();
    let dir = st.str("installdir")?.trim().to_owned();
    let flags: u32 = st.str("StateFlags").and_then(|f| f.trim().parse().ok()).unwrap_or(0);
    // 4 = fully installed (an update pending keeps the bit).
    (flags & 4 != 0 && !dir.is_empty()).then_some((appid, if name.is_empty() { dir.clone() } else { name }, dir))
}

/// Whether an app is a game rather than a tool or redistributable.
pub fn is_game(appid: u32, name: &str) -> bool {
    if NOT_GAMES.contains(&appid) {
        return false;
    }
    let lower = format!("{} ", name.to_lowercase());
    !NOT_GAME_NAMES.iter().any(|n| lower.contains(n))
}

/// The art Steam cached for an app: the flat legacy names or the per-app folder (whose files
/// may sit in a hash-named subfolder).
pub fn local_art(steam: &Path, appid: u32) -> Art {
    let cache = steam.join("appcache").join("librarycache");
    let find = |file: &str| -> Option<PathBuf> {
        let legacy = cache.join(format!("{appid}_{file}"));
        if legacy.is_file() {
            return Some(legacy);
        }
        let dir = cache.join(appid.to_string());
        let direct = dir.join(file);
        if direct.is_file() {
            return Some(direct);
        }
        std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .map(|e| e.path().join(file))
            .find(|p| p.is_file())
    };
    Art {
        cover: find("library_600x900.jpg").or_else(|| find("library_600x900_2x.jpg")),
        hero: find("library_hero.jpg"),
        logo: find("logo.png"),
    }
}

/// The installed Steam games under `steam` (its libraries from `libraryfolders.vdf`).
pub fn scan_dir(steam: &Path) -> Vec<Game> {
    let mut libraries = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf"))
        .map(|t| library_paths(&t))
        .unwrap_or_default();
    if !libraries.iter().any(|l| same_dir(l, steam)) {
        libraries.insert(0, steam.to_path_buf());
    }
    let mut games: Vec<Game> = Vec::new();
    for lib in libraries {
        let apps = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&apps) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_lowercase();
            if !(file.starts_with("appmanifest_") && file.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let Some((appid, name, dir)) = parse_manifest(&text) else { continue };
            if !is_game(appid, &name) || games.iter().any(|g| g.steam_appid == Some(appid)) {
                continue;
            }
            games.push(Game {
                source: Source::Steam,
                id: appid.to_string(),
                name: super::clean_name(&name),
                install_dir: Some(apps.join("common").join(dir)),
                launch: Launch::Uri(format!("steam://rungameid/{appid}")),
                art: local_art(steam, appid),
                steam_appid: Some(appid),
            });
        }
    }
    games
}

pub fn scan() -> Vec<Game> {
    steam_dir().map(|d| scan_dir(&d)).unwrap_or_default()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn manifest(appid: u32, name: &str, dir: &str, flags: u32) -> String {
        format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n")
    }

    #[test]
    fn manifests_need_the_installed_flag() {
        assert_eq!(parse_manifest(&manifest(292030, "The Witcher 3", "The Witcher 3", 4)), Some((292030, "The Witcher 3".into(), "The Witcher 3".into())));
        assert_eq!(parse_manifest(&manifest(1, "Updating", "U", 6)).map(|m| m.0), Some(1));
        assert_eq!(parse_manifest(&manifest(2, "Downloading", "D", 1026)), None);
        assert_eq!(parse_manifest("garbage"), None);
    }

    #[test]
    fn filters_tools() {
        assert!(!is_game(228980, "Steamworks Common Redistributables"));
        assert!(!is_game(9999999, "Proton 9.0"));
        assert!(!is_game(250820, "SteamVR"));
        assert!(is_game(292030, "The Witcher 3: Wild Hunt"));
        assert!(is_game(1649240, "Returnal™"));
    }

    #[test]
    fn scans_two_libraries_with_art() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = tmp.path().join("Steam");
        let lib2 = tmp.path().join("Lib2");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::create_dir_all(lib2.join("steamapps")).unwrap();
        fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
                steam.display().to_string().replace('\\', "\\\\"),
                lib2.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();
        fs::write(steam.join("steamapps").join("appmanifest_228980.acf"), manifest(228980, "Steamworks Common Redistributables", "Steamworks Shared", 4)).unwrap();
        fs::write(lib2.join("steamapps").join("appmanifest_292030.acf"), manifest(292030, "The Witcher 3: Wild Hunt", "The Witcher 3", 4)).unwrap();
        fs::write(lib2.join("steamapps").join("appmanifest_1.acf"), manifest(1, "Half", "Half", 1026)).unwrap();
        let art = steam.join("appcache").join("librarycache").join("292030").join("abc123");
        fs::create_dir_all(&art).unwrap();
        fs::write(art.join("library_600x900.jpg"), b"jpg").unwrap();
        fs::write(steam.join("appcache").join("librarycache").join("292030").join("library_hero.jpg"), b"jpg").unwrap();

        let games = scan_dir(&steam);
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.key(), "steam:292030");
        assert_eq!(g.name, "The Witcher 3: Wild Hunt");
        assert_eq!(g.install_dir.as_deref(), Some(lib2.join("steamapps").join("common").join("The Witcher 3").as_path()));
        assert_eq!(g.launch, Launch::Uri("steam://rungameid/292030".into()));
        assert_eq!(g.art.cover.as_deref(), Some(art.join("library_600x900.jpg").as_path()));
        assert!(g.art.hero.is_some());
        assert!(g.art.logo.is_none());
    }
}
