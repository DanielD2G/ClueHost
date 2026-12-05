//! What an install is called and where it lives, and what is already on this PC.
//!
//! Every Windows-wide name comes from [`Names`], so a test install (`--test-id`) never
//! touches the real one: its own service, firewall rules, uninstall entry, shortcuts and Run
//! value.

use crate::logln;
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

pub const DEFAULT_DIR: &str = r"C:\ClueHost";
const UNINSTALL_ROOT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

/// This build's version (SemVer): set by the packaging script; `0.0.0-dev` for a plain cargo build.
pub fn version() -> &'static str {
    option_env!("CLUEHOST_VERSION").unwrap_or("0.0.0-dev")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// The Windows service (`ClueHostService`, the name `install.sh` and the docs use).
    pub service: String,
    /// The firewall rule's display name (`ClueHost`, plus `ClueHost WGC helper`).
    pub firewall: String,
    /// The key under `...\Uninstall`, the Run value and the shortcuts' file name.
    pub product: String,
    /// What Apps & features shows.
    pub display_name: String,
}

impl Names {
    pub fn new(test_id: Option<&str>) -> Names {
        match test_id {
            None => Names {
                service: "ClueHostService".into(),
                firewall: "ClueHost".into(),
                product: "ClueHost".into(),
                display_name: "ClueHost".into(),
            },
            Some(id) => Names {
                service: format!("ClueHostService-{id}"),
                firewall: format!("ClueHost-{id}"),
                product: format!("ClueHost-{id}"),
                display_name: format!("ClueHost ({id})"),
            },
        }
    }

    /// The default folder: `C:\ClueHost`, or `C:\ClueHost-<id>` for a test install.
    pub fn default_dir(&self) -> PathBuf {
        if self.product == "ClueHost" {
            PathBuf::from(DEFAULT_DIR)
        } else {
            PathBuf::from(format!("C:\\{}", self.product))
        }
    }

    pub fn uninstall_key(&self) -> String {
        format!("{UNINSTALL_ROOT}\\{}", self.product)
    }

    pub fn shortcut_file(&self) -> String {
        format!("{}.lnk", self.display_name)
    }
}

/// What is already installed under these names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Existing {
    Nothing,
    /// Installed by this installer: its folder, version and start-with-Windows choice.
    Installer { dir: PathBuf, version: String, autostart: bool },
    /// Installed by `tools/clue/install.sh` (files and maybe a config, no uninstall entry).
    Script { dir: PathBuf },
}

impl Existing {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Existing::Nothing => None,
            Existing::Installer { dir, .. } | Existing::Script { dir } => Some(dir),
        }
    }
}

/// Looks for an install under `names`: the uninstall entry first, then a folder the script
/// filled (`dir_hint`, else the default folder).
pub fn detect(names: &Names, dir_hint: Option<&Path>) -> Existing {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(key) = hklm.open_subkey_with_flags(names.uninstall_key(), KEY_READ) {
        if let Ok(dir) = key.get_value::<String, _>("InstallLocation") {
            let version = key.get_value::<String, _>("DisplayVersion").unwrap_or_default();
            let autostart = key.get_value::<u32, _>("StartWithWindows").map(|v| v != 0).unwrap_or(true);
            return Existing::Installer { dir: PathBuf::from(dir), version, autostart };
        }
    }
    let dir = dir_hint.map(Path::to_path_buf).unwrap_or_else(|| names.default_dir());
    if dir.join("sunshine.exe").is_file() {
        Existing::Script { dir }
    } else {
        Existing::Nothing
    }
}

/// A SemVer version (`0.1.0`, `0.1.0-rc.1`, `0.1.0+build`), ordered by SemVer precedence.
#[derive(Debug, PartialEq, Eq)]
struct SemVer {
    core: [u64; 3],
    pre: Vec<String>,
}

impl SemVer {
    /// `None` for anything that isn't `MAJOR.MINOR.PATCH[-pre][+build]` (a leading `v` is ok).
    fn parse(v: &str) -> Option<SemVer> {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let v = v.split('+').next()?;
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (v, Vec::new()),
        };
        let mut nums = core.split('.').map(|p| p.parse::<u64>().ok());
        let core = [nums.next()??, nums.next()??, nums.next()??];
        if nums.next().is_some() {
            return None;
        }
        Some(SemVer { core, pre })
    }

    /// `0.0.0` (a dev build): never blocks, and is never blocked by, a downgrade check.
    fn is_dev(&self) -> bool {
        self.core == [0, 0, 0]
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Equal,
            // A release is later than its prereleases.
            (true, false) => Greater,
            (false, true) => Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Less,
                        (Err(_), Ok(_)) => Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if ord != Equal {
                        return ord;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

/// `installed` is a later version than `ours`, by SemVer precedence. A dev build (`0.0.0…`) on
/// either side, or a version that isn't SemVer, never counts as newer: an odd version never
/// blocks an install.
pub fn is_newer(installed: &str, ours: &str) -> bool {
    match (SemVer::parse(installed), SemVer::parse(ours)) {
        (Some(a), Some(b)) if !a.is_dev() && !b.is_dev() => a > b,
        _ => false,
    }
}

/// `HKLM\SOFTWARE\<product>`: `Version` and `InstallPath`, for the app and its updater, and
/// `Certificates` (`certs.rs`).
pub fn product_key(names: &Names) -> String {
    format!(r"SOFTWARE\{}", names.product)
}

const GAMEPAD_MARK: &str = "GamepadDriverInstalled";

/// Notes that this installer put the virtual gamepad driver on this PC
/// (`HKLM\SOFTWARE\<product>\GamepadDriverInstalled` = 1), so the uninstaller removes it. A
/// driver that was already there and stayed is never marked; an update that keeps a driver an
/// earlier install put there keeps the mark.
pub fn mark_gamepad_installed(names: &Names) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(product_key(names))?;
    key.set_value(GAMEPAD_MARK, &1u32)
}

/// Whether an install of this product put the virtual gamepad driver here (read before the
/// uninstaller removes the product key).
pub fn gamepad_installed(names: &Names) -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(product_key(names), KEY_READ)
        .and_then(|k| k.get_value::<u32, _>(GAMEPAD_MARK))
        .is_ok_and(|v| v != 0)
}

/// Vibepollo (Apollo) on this PC: its service or its default folder. ClueHost then keeps the
/// shared virtual display and gamepad drivers on uninstall.
pub fn vibepollo_installed() -> bool {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    hklm.open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services\ApolloService", KEY_READ)
        .is_ok()
        || Path::new(r"C:\Program Files\Apollo\sunshine.exe").is_file()
}

/// The Apps & features entry.
pub struct Registration<'a> {
    pub names: &'a Names,
    pub dir: &'a Path,
    pub version: &'a str,
    pub autostart: bool,
    pub size_kb: u32,
}

pub fn register(r: &Registration) -> std::io::Result<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let (key, _) = hklm.create_subkey(r.names.uninstall_key())?;
    let uninstaller = r.dir.join("uninstall.exe");
    let app = r.dir.join("cluehost-app.exe");
    let q = |p: &Path| format!("\"{}\"", p.display());
    key.set_value("DisplayName", &r.names.display_name)?;
    key.set_value("DisplayVersion", &r.version)?;
    key.set_value("Publisher", &"Clue")?;
    key.set_value("DisplayIcon", &format!("{},0", app.display()))?;
    key.set_value("InstallLocation", &r.dir.display().to_string())?;
    key.set_value("UninstallString", &q(&uninstaller))?;
    key.set_value("QuietUninstallString", &format!("{} --silent", q(&uninstaller)))?;
    key.set_value("URLInfoAbout", &"https://github.com/DanielD2G/ClueHost")?;
    key.set_value("EstimatedSize", &r.size_kb)?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    key.set_value("StartWithWindows", &u32::from(r.autostart))?;
    key.set_value("ServiceName", &r.names.service)?;
    let (product, _) = hklm.create_subkey(product_key(r.names))?;
    product.set_value("Version", &r.version)?;
    product.set_value("InstallPath", &r.dir.display().to_string())?;
    Ok(())
}

pub fn unregister(names: &Names) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let _ = hklm.delete_subkey_all(names.uninstall_key());
    let _ = hklm.delete_subkey_all(product_key(names));
}

/// The app's flag to start in the tray without showing the window.
pub const BACKGROUND_ARG: &str = "--background";

/// The app starts with Windows (in the tray) for every user when `on`.
pub fn set_run_at_login(names: &Names, app: &Path, on: bool) -> std::io::Result<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let run = hklm.open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE)?;
    if on {
        run.set_value(&names.product, &format!("\"{}\" {BACKGROUND_ARG}", app.display()))
    } else {
        match run.delete_value(&names.product) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// `tools/clue/install.sh` adds the app for the user who ran it: a Run value in HKCU and a
/// Start menu shortcut in their own Programs folder. The installer does both for every user,
/// so these would start the app twice and list it twice. Removes them for the user running
/// the installer (the elevated one, usually the same person). The Run value goes only if it
/// starts the app in `dir`.
pub fn remove_script_login_entries(names: &Names, dir: &Path) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(run) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE) {
        if let Ok(value) = run.get_value::<String, _>(&names.product) {
            let app = dir.join("cluehost-app.exe").display().to_string().to_lowercase();
            if value.to_lowercase().contains(&app) && run.delete_value(&names.product).is_ok() {
                logln!("removed the per-user Run value {}", names.product);
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let lnk = PathBuf::from(appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs")
            .join(names.shortcut_file());
        if std::fs::remove_file(&lnk).is_ok() {
            logln!("removed the per-user shortcut {}", lnk.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_names_match_the_script_install() {
        let n = Names::new(None);
        assert_eq!(n.service, "ClueHostService");
        assert_eq!(n.firewall, "ClueHost");
        assert_eq!(n.default_dir(), PathBuf::from(r"C:\ClueHost"));
        assert_eq!(n.shortcut_file(), "ClueHost.lnk");
        assert!(n.uninstall_key().ends_with(r"\Uninstall\ClueHost"));
    }

    #[test]
    fn test_names_never_collide_with_real_ones() {
        let real = Names::new(None);
        let t = Names::new(Some("t1"));
        assert_eq!(t.service, "ClueHostService-t1");
        assert_eq!(t.firewall, "ClueHost-t1");
        assert_eq!(t.default_dir(), PathBuf::from(r"C:\ClueHost-t1"));
        assert_ne!(t.uninstall_key(), real.uninstall_key());
        assert_ne!(t.shortcut_file(), real.shortcut_file());
    }

    #[test]
    fn versions_compare_by_semver() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        // Prereleases come before their release, ordered by identifiers.
        assert!(is_newer("0.1.0", "0.1.0-rc.1"));
        assert!(!is_newer("0.1.0-rc.1", "0.1.0"));
        assert!(is_newer("0.1.0-rc.2", "0.1.0-rc.1"));
        assert!(is_newer("0.1.0-rc.10", "0.1.0-rc.9"));
        assert!(is_newer("0.1.0-rc.1", "0.1.0-beta.5"));
        assert!(is_newer("0.1.0-rc.1.1", "0.1.0-rc.1"));
        assert!(!is_newer("v0.1.0+abc", "0.1.0"));
        assert!(!is_newer("0.1.0+abc", "0.1.0+def"));
    }

    #[test]
    fn dev_and_odd_versions_never_block() {
        assert!(!is_newer("0.0.0-dev", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.0.0-dev"));
        assert!(!is_newer("", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert!(!is_newer("1.2", "0.1.0"));
    }

    #[test]
    fn nothing_installed_under_a_fresh_test_name() {
        let n = Names::new(Some("never-installed-xyz"));
        assert_eq!(detect(&n, None), Existing::Nothing);
    }
}
