//! GOG: Galaxy and the offline installers register each game under
//! `HKLM\SOFTWARE\GOG.com\Games\<gameId>`; DLCs name their game in `dependsOn`.

use crate::model::{Art, Game, Launch, Source};
use crate::reg::{Hive, Key, View};
use std::path::PathBuf;

/// The values of one `Games\<id>` key that matter.
#[derive(Debug, Default, Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub exe: String,
    pub args: String,
    pub working_dir: String,
    pub depends_on: String,
}

pub fn to_game(e: &Entry) -> Option<Game> {
    if !e.depends_on.trim().is_empty() || e.path.is_empty() || e.exe.is_empty() {
        return None;
    }
    let exe = PathBuf::from(&e.exe);
    let exe = if exe.is_absolute() { exe } else { PathBuf::from(&e.path).join(exe) };
    let cwd = if e.working_dir.is_empty() { exe.parent().map(PathBuf::from) } else { Some(PathBuf::from(&e.working_dir)) };
    Some(Game {
        source: Source::Gog,
        id: e.id.clone(),
        name: super::clean_name(if e.name.is_empty() { &e.id } else { &e.name }),
        install_dir: Some(PathBuf::from(&e.path)),
        launch: Launch::Exe { path: exe, args: e.args.clone(), cwd },
        art: Art::default(),
        steam_appid: None,
    })
}

pub fn scan() -> Vec<Game> {
    let Some(root) = Key::open(Hive::LocalMachine, r"SOFTWARE\GOG.com\Games", View::Wow32) else {
        return Vec::new();
    };
    root.subkeys()
        .into_iter()
        .filter_map(|id| {
            let k = root.subkey(&id)?;
            let s = |n: &str| k.string(n).unwrap_or_default();
            to_game(&Entry {
                id: id.clone(),
                name: s("gameName"),
                path: s("path"),
                exe: s("exe"),
                args: s("launchParam"),
                working_dir: s("workingDir"),
                depends_on: s("dependsOn"),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_but_not_dlcs() {
        let e = Entry {
            id: "1207664663".into(),
            name: "The Witcher 3: Wild Hunt".into(),
            path: r"D:\GOG\Witcher 3".into(),
            exe: r"D:\GOG\Witcher 3\bin\x64\witcher3.exe".into(),
            ..Default::default()
        };
        let g = to_game(&e).unwrap();
        assert_eq!(g.key(), "gog:1207664663");
        match &g.launch {
            Launch::Exe { path, cwd, .. } => {
                assert_eq!(path, &PathBuf::from(r"D:\GOG\Witcher 3\bin\x64\witcher3.exe"));
                assert_eq!(cwd.as_deref(), Some(std::path::Path::new(r"D:\GOG\Witcher 3\bin\x64")));
            }
            other => panic!("{other:?}"),
        }
        assert!(to_game(&Entry { depends_on: "1207664663".into(), ..e.clone() }).is_none());
        assert!(to_game(&Entry { exe: String::new(), ..e }).is_none());
    }
}
