//! What a found game is: its store, a stable key, how to start it and where its art is.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The store a game was installed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Xbox,
    Epic,
    Gog,
    Battlenet,
    Ubisoft,
    Ea,
}

impl Source {
    pub const ALL: [Source; 7] = [
        Source::Steam,
        Source::Xbox,
        Source::Epic,
        Source::Gog,
        Source::Battlenet,
        Source::Ubisoft,
        Source::Ea,
    ];

    /// The key prefix ("steam" in "steam:292030").
    pub fn id(self) -> &'static str {
        match self {
            Source::Steam => "steam",
            Source::Xbox => "xbox",
            Source::Epic => "epic",
            Source::Gog => "gog",
            Source::Battlenet => "battlenet",
            Source::Ubisoft => "ubisoft",
            Source::Ea => "ea",
        }
    }

    /// The store's name as people say it.
    pub fn title(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Xbox => "Xbox",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Battlenet => "Battle.net",
            Source::Ubisoft => "Ubisoft Connect",
            Source::Ea => "EA app",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// How a game starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Launch {
    /// A store URI (`steam://rungameid/292030`), opened by the shell.
    Uri(String),
    /// A program with its arguments (`Battle.net.exe --exec="launch Fen"`).
    Exe {
        path: PathBuf,
        args: String,
        cwd: Option<PathBuf>,
    },
    /// A packaged app, by its AppUserModelID (`PFN!AppId`).
    Aumid(String),
}

/// Local art files of a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Art {
    /// The portrait capsule (2:3).
    pub cover: Option<PathBuf>,
    /// The wide background.
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
}

/// One installed game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub source: Source,
    /// The store's own id (appid, package name, AppName, gameId…).
    pub id: String,
    pub name: String,
    /// Where the game's files are; its processes run from under it.
    pub install_dir: Option<PathBuf>,
    pub launch: Launch,
    pub art: Art,
    /// The Steam appid, when the game is a Steam game (used for art).
    pub steam_appid: Option<u32>,
}

impl Game {
    /// `source:id`, stable across scans; the host keys its app entry on it.
    pub fn key(&self) -> String {
        format!("{}:{}", self.source.id(), self.id)
    }
}

/// Splits `source:id`.
pub fn parse_key(key: &str) -> Option<(Source, &str)> {
    let (source, id) = key.split_once(':')?;
    let source = Source::from_id(source)?;
    (!id.is_empty()).then_some((source, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for s in Source::ALL {
            assert_eq!(Source::from_id(s.id()), Some(s));
        }
        let g = Game {
            source: Source::Steam,
            id: "292030".into(),
            name: "The Witcher 3".into(),
            install_dir: None,
            launch: Launch::Uri("steam://rungameid/292030".into()),
            art: Art::default(),
            steam_appid: Some(292030),
        };
        assert_eq!(g.key(), "steam:292030");
        assert_eq!(parse_key("steam:292030"), Some((Source::Steam, "292030")));
        assert_eq!(parse_key("xbox:Microsoft.Limitless"), Some((Source::Xbox, "Microsoft.Limitless")));
        assert_eq!(parse_key("nope:1"), None);
        assert_eq!(parse_key("steam:"), None);
        assert_eq!(parse_key("steam"), None);
    }
}
