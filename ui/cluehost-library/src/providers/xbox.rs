//! Xbox / Game Pass: the user's packages that carry a `MicrosoftGame.config` are PC games. They
//! start through their AppUserModelID (`PFN!AppId`).

use crate::model::{Art, Game, Launch, Source};
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Management::Deployment::PackageManager;

/// A `MicrosoftGame.config`'s display name, logo file and executables.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct GameConfig {
    pub display_name: Option<String>,
    pub logo: Option<String>,
    pub executables: Vec<String>,
}

/// The value of `attr="…"` inside the first `<tag …>` of `xml`.
fn attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag}"))?;
    let end = xml[start..].find('>')? + start;
    attrs_of(&xml[start..end], attr)
}

fn attrs_of(element: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let mut from = 0;
    while let Some(i) = element[from..].find(&needle) {
        let at = from + i;
        // A whole attribute name, not the tail of a longer one.
        let ok = at == 0 || element.as_bytes()[at - 1].is_ascii_whitespace();
        let v = at + needle.len();
        if ok {
            let close = element[v..].find('"')? + v;
            return Some(element[v..close].to_owned());
        }
        from = v;
    }
    None
}

pub fn parse_game_config(xml: &str) -> GameConfig {
    let mut executables = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<Executable ") {
        let el = &rest[i..];
        let end = el.find('>').unwrap_or(el.len());
        if let Some(n) = attrs_of(&el[..end], "Name") {
            executables.push(n);
        }
        rest = &el[end..];
    }
    let display_name = attr(xml, "ShellVisuals", "DefaultDisplayName").filter(|n| !n.starts_with("ms-resource:"));
    let logo = attr(xml, "ShellVisuals", "Square480x480Logo")
        .or_else(|| attr(xml, "ShellVisuals", "Square150x150Logo"))
        .or_else(|| attr(xml, "ShellVisuals", "StoreLogo"));
    GameConfig { display_name, logo, executables }
}

/// The folder a WindowsApps install points to (`C:\XboxGames\<game>\Content`), where the
/// game's processes actually run from.
pub fn real_dir(dir: &Path) -> PathBuf {
    match std::fs::canonicalize(dir) {
        Ok(p) => {
            let s = p.to_string_lossy();
            PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned())
        }
        Err(_) => dir.to_path_buf(),
    }
}

pub fn scan() -> Vec<Game> {
    scan_packages().unwrap_or_default()
}

fn scan_packages() -> windows::core::Result<Vec<Game>> {
    let pm = PackageManager::new()?;
    let mut games = Vec::new();
    for pkg in pm.FindPackagesByUserSecurityId(&HSTRING::new())? {
        if pkg.IsFramework().unwrap_or(true) || pkg.IsResourcePackage().unwrap_or(true) {
            continue;
        }
        let Ok(path) = pkg.InstalledPath() else { continue };
        let dir = PathBuf::from(path.to_string_lossy());
        let Ok(xml) = std::fs::read_to_string(dir.join("MicrosoftGame.config")) else { continue };
        let config = parse_game_config(&xml);
        let Ok(entries) = pkg.GetAppListEntries() else { continue };
        let Some(entry) = entries.into_iter().next() else { continue };
        let Ok(aumid) = entry.AppUserModelId() else { continue };
        let id = pkg.Id()?.Name()?.to_string_lossy();
        let name = pkg
            .DisplayName()
            .ok()
            .map(|n| n.to_string_lossy())
            .filter(|n| !n.is_empty() && !n.starts_with("ms-resource:"))
            .or(config.display_name.clone())
            .unwrap_or_else(|| id.clone());
        let logo = config.logo.as_ref().map(|l| dir.join(l)).filter(|p| p.is_file());
        games.push(Game {
            source: Source::Xbox,
            id,
            name: super::clean_name(&name),
            install_dir: Some(real_dir(&dir)),
            launch: Launch::Aumid(aumid.to_string_lossy()),
            art: Art { cover: None, hero: None, logo },
            steam_appid: None,
        });
    }
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    const P5R: &str = r#"<?xml version="1.0"?>
<Game configVersion="1">
  <Identity Name="SEGAofAmericaInc.F0cb6b3aer" Publisher="CN=X" Version="1.10.27.0" />
  <ShellVisuals DefaultDisplayName="Persona 5 Royal"
                PublisherDisplayName="SEGA of America, Inc."
                StoreLogo="sys_resource\StoreLogo.png"
                Square480x480Logo="sys_resource\WideLogo.png" />
  <ExecutableList>
    <Executable Name="P5R.exe" Id="P5R" TargetDeviceFamily="PC" OverrideDisplayName="ms-resource:AppName" />
    <Executable Name="Launcher.exe" Id="L" />
  </ExecutableList>
</Game>"#;

    #[test]
    fn parses_a_game_config() {
        let c = parse_game_config(P5R);
        assert_eq!(c.display_name.as_deref(), Some("Persona 5 Royal"));
        assert_eq!(c.logo.as_deref(), Some(r"sys_resource\WideLogo.png"));
        assert_eq!(c.executables, vec!["P5R.exe", "Launcher.exe"]);
        assert_eq!(parse_game_config("<Game/>"), GameConfig::default());
    }

    #[test]
    fn attribute_names_must_be_whole() {
        assert_eq!(attrs_of(r#"<X OverrideName="a" Name="b">"#, "Name").as_deref(), Some("b"));
    }
}
