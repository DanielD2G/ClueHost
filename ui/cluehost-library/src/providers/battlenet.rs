//! Battle.net: its games register an "Uninstall" entry whose uninstaller carries `--uid=<uid>`;
//! the launcher starts a game by its product code (`Battle.net.exe --exec="launch Fen"`).

use crate::model::{Art, Game, Launch, Source};
use crate::reg::{uninstall_entries, Hive, Key, View};
use std::path::PathBuf;

/// Uninstaller uid → launch code.
const CODES: &[(&str, &str)] = &[
    ("fenris", "Fen"),       // Diablo IV
    ("diablo3", "D3"),       // Diablo III
    ("osi", "OSI"),          // Diablo II: Resurrected
    ("anbs", "ANBS"),        // Diablo Immortal
    ("prometheus", "Pro"),   // Overwatch 2
    ("wow", "WoW"),          // World of Warcraft
    ("wow_classic", "WoWC"), // WoW Classic
    ("wow_classic_era", "WoWC"),
    ("hs_beta", "WTCG"),     // Hearthstone
    ("heroes", "Hero"),      // Heroes of the Storm
    ("s2", "S2"),            // StarCraft II
    ("s1", "S1"),            // StarCraft Remastered
    ("w3", "W3"),            // Warcraft III: Reforged
    ("rtro", "RTRO"),        // Blizzard Arcade Collection
    ("wlby", "WLBY"),        // Crash Bandicoot 4
    ("viper", "VIPR"),       // Call of Duty: Black Ops 4
    ("odin", "ODIN"),        // Call of Duty: Modern Warfare (2019)
    ("lazarus", "LAZR"),     // Call of Duty: MW2 Campaign Remastered
    ("zeus", "ZEUS"),        // Call of Duty: Black Ops Cold War
    ("fore", "FORE"),        // Call of Duty: Vanguard
    ("auks", "AUKS"),        // Call of Duty (MWII / MWIII / BO6 hub)
    ("gryphon", "GRY"),      // Warcraft Rumble
];

/// The `--uid=` of an uninstall string.
pub fn uid_of(uninstall: &str) -> Option<String> {
    let at = uninstall.find("--uid=")? + "--uid=".len();
    let rest = uninstall[at..].trim_start_matches('"');
    let uid: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != '"').collect();
    (!uid.is_empty()).then_some(uid)
}

pub fn code_for(uid: &str) -> Option<&'static str> {
    CODES.iter().find(|(u, _)| u.eq_ignore_ascii_case(uid)).map(|(_, c)| *c)
}

fn launcher() -> PathBuf {
    let from_reg = Key::open(Hive::LocalMachine, r"SOFTWARE\Blizzard Entertainment\Battle.net\Capabilities", View::Wow32)
        .and_then(|k| k.string("ApplicationIcon"))
        .map(|s| s.trim_matches('"').split(',').next().unwrap_or("").trim_matches('"').to_owned())
        .filter(|s| s.to_lowercase().ends_with(".exe"))
        .map(PathBuf::from);
    from_reg
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net.exe"))
}

pub fn scan() -> Vec<Game> {
    let exe = launcher();
    let mut games = Vec::new();
    for (_, key) in uninstall_entries() {
        let Some(uninstall) = key.string("UninstallString") else { continue };
        if !uninstall.to_lowercase().contains("battle.net") {
            continue;
        }
        let Some(uid) = uid_of(&uninstall) else { continue };
        // The launcher's own entry and unknown products are left out.
        let Some(code) = code_for(&uid) else { continue };
        let name = key.string("DisplayName").unwrap_or_else(|| uid.clone());
        games.push(Game {
            source: Source::Battlenet,
            id: uid.clone(),
            name: super::clean_name(&name),
            install_dir: key.string("InstallLocation").filter(|s| !s.is_empty()).map(PathBuf::from),
            launch: Launch::Exe { path: exe.clone(), args: format!("--exec=\"launch {code}\""), cwd: exe.parent().map(PathBuf::from) },
            art: Art::default(),
            steam_appid: None,
        });
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_uid() {
        let s = r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=fenris --displayname="Diablo IV""#;
        assert_eq!(uid_of(s).as_deref(), Some("fenris"));
        assert_eq!(code_for("fenris"), Some("Fen"));
        assert_eq!(code_for("Prometheus"), Some("Pro"));
        assert_eq!(uid_of("x.exe --lang=enUS"), None);
        assert_eq!(code_for("battle.net"), None);
    }
}
