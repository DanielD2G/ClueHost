//! Command line. Everything has a default: a double-click installs (or updates) with the UI.
//!
//! Public switches (documented in `docs/clue/installer.md`):
//!   --silent            no UI; exit code 0, 3010 (done, restart Windows) or 1603 (failed)
//!   --dir <path>        install folder (default: the current install, else C:\ClueHost)
//!   --no-autostart      a new install doesn't start with Windows (an update keeps its choice)
//!   --launch            open the desktop app when done (one-click updates from the app)
//!   --log <path>        log file (default: %TEMP%\ClueHostSetup.log)
//!   --uninstall         remove ClueHost (the default when the binary is `uninstall.exe`)
//!   --delete-config     with --uninstall: delete settings and paired devices too (kept by
//!                       default; --keep-config, the old switch, is accepted and changes nothing)
//!   --allow-downgrade   install over a newer version (the app's roll back)
//!   --gamepad-only      install only the virtual gamepad driver, from the install folder
//!   --help, /?          the switches, and the certificates installing trusts
//!
//! Test-only switches, so a test install never touches the real one:
//!   --test-id <id>      own names: service ClueHostService-<id>, firewall rule ClueHost-<id>,
//!                       uninstall entry, shortcuts and Run value ClueHost-<id>
//!   --port <n>          base port written to a new config (default 57989)
//!   --skip-drivers      don't install or remove drivers
//!   --no-start          don't start the service after installing
//!   --no-shortcuts      don't create Start menu or desktop shortcuts
//!   --payload <dir|zip> install these files instead of the embedded payload
//!   --preview <screen>  show one screen with sample data, change nothing (for captures)
//!   --pack <dir> <zip>  build tool: zip a staged install folder into a payload
//!   --embed <zip> <exe> build tool: add a payload to a copy of the setup (ClueHostSetup.exe)
//!   --check-payload <exe>  build tool: read the payload of a setup without running it

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
    /// `--gamepad-only`: the virtual gamepad driver, from the install folder.
    Gamepad,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Args {
    pub uninstall: bool,
    pub gamepad_only: bool,
    pub help: bool,
    pub silent: bool,
    pub dir: Option<PathBuf>,
    pub no_autostart: bool,
    pub launch: bool,
    pub log: Option<PathBuf>,
    /// `--delete-config`: the uninstaller removes the `config` folder too. Kept by default.
    pub delete_config: bool,
    pub allow_downgrade: bool,
    pub test_id: Option<String>,
    pub port: Option<u16>,
    pub skip_drivers: bool,
    pub no_start: bool,
    pub no_shortcuts: bool,
    pub payload: Option<PathBuf>,
    pub preview: Option<String>,
    pub pack: Option<(PathBuf, PathBuf)>,
    pub embed: Option<(PathBuf, PathBuf)>,
    pub check_payload: Option<PathBuf>,
    /// Set on the elevated copy the installer starts of itself.
    pub elevated: bool,
    /// Set on the temp copy an uninstaller runs from (so it can delete its own folder).
    pub relocated: bool,
}

impl Args {
    pub fn mode(&self) -> Mode {
        if self.gamepad_only {
            Mode::Gamepad
        } else if self.uninstall {
            Mode::Uninstall
        } else {
            Mode::Install
        }
    }

    /// Parses `args` (without the program name). `exe_stem` is the binary's file stem:
    /// `uninstall` makes `--uninstall` the default.
    pub fn parse(args: impl IntoIterator<Item = OsString>, exe_stem: &str) -> Result<Args, String> {
        let mut out = Args {
            uninstall: exe_stem.eq_ignore_ascii_case("uninstall"),
            ..Args::default()
        };
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let arg = arg.to_string_lossy().into_owned();
            let mut value = |name: &str| -> Result<String, String> {
                it.next()
                    .map(|v| v.to_string_lossy().into_owned())
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match arg.to_ascii_lowercase().as_str() {
                "--uninstall" | "/uninstall" => out.uninstall = true,
                "--gamepad-only" => out.gamepad_only = true,
                "--help" | "-h" | "/?" | "/help" => out.help = true,
                s if is_silent_switch(s) => out.silent = true,
                "--dir" => out.dir = Some(PathBuf::from(value("--dir")?)),
                "--no-autostart" => out.no_autostart = true,
                "--launch" => out.launch = true,
                "--log" | "/log" => out.log = Some(PathBuf::from(value("--log")?)),
                "--keep-config" => {} // the default
                "--delete-config" => out.delete_config = true,
                "--allow-downgrade" | "/allow-downgrade" => out.allow_downgrade = true,
                "--test-id" => {
                    let id = value("--test-id")?;
                    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                        return Err("--test-id takes letters, digits and '-'".into());
                    }
                    out.test_id = Some(id);
                }
                "--port" => {
                    let v = value("--port")?;
                    out.port = Some(v.parse().map_err(|_| format!("bad --port {v}"))?);
                }
                "--skip-drivers" | "/skip-drivers" => out.skip_drivers = true,
                "--no-start" => out.no_start = true,
                "--no-shortcuts" => out.no_shortcuts = true,
                "--payload" => out.payload = Some(PathBuf::from(value("--payload")?)),
                "--preview" => out.preview = Some(value("--preview")?),
                "--pack" => {
                    let src = PathBuf::from(value("--pack")?);
                    let dst = PathBuf::from(value("--pack")?);
                    out.pack = Some((src, dst));
                }
                "--embed" => {
                    let zip = PathBuf::from(value("--embed")?);
                    let exe = PathBuf::from(value("--embed")?);
                    out.embed = Some((zip, exe));
                }
                "--check-payload" => out.check_payload = Some(PathBuf::from(value("--check-payload")?)),
                "--elevated" => out.elevated = true,
                "--relocated" => out.relocated = true,
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(out)
    }

    /// The arguments to pass on to the elevated (or relocated) copy of the installer.
    pub fn forward(&self) -> Vec<String> {
        let mut v = Vec::new();
        let mut flag = |on: bool, name: &str| {
            if on {
                v.push(name.to_string());
            }
        };
        flag(self.uninstall, "--uninstall");
        flag(self.gamepad_only, "--gamepad-only");
        flag(self.silent, "--silent");
        flag(self.no_autostart, "--no-autostart");
        flag(self.launch, "--launch");
        flag(self.delete_config, "--delete-config");
        flag(self.allow_downgrade, "--allow-downgrade");
        flag(self.skip_drivers, "--skip-drivers");
        flag(self.no_start, "--no-start");
        flag(self.no_shortcuts, "--no-shortcuts");
        let mut pair = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                v.push(name.to_string());
                v.push(value);
            }
        };
        pair("--dir", self.dir.as_ref().map(|p| p.display().to_string()));
        pair("--log", self.log.as_ref().map(|p| p.display().to_string()));
        pair("--test-id", self.test_id.clone());
        pair("--port", self.port.map(|p| p.to_string()));
        pair("--payload", self.payload.as_ref().map(|p| p.display().to_string()));
        v
    }
}

/// The ways to ask for no window (MSI and Inno habits included).
pub fn is_silent_switch(s: &str) -> bool {
    matches!(s, "--silent" | "/silent" | "/quiet" | "/qn" | "/s")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(a: &[&str], stem: &str) -> Result<Args, String> {
        Args::parse(a.iter().map(OsString::from), stem)
    }

    #[test]
    fn double_click_installs_with_ui() {
        let a = parse(&[], "ClueHostSetup").unwrap();
        assert_eq!(a.mode(), Mode::Install);
        assert!(!a.silent);
    }

    #[test]
    fn uninstall_exe_uninstalls() {
        assert_eq!(parse(&[], "uninstall").unwrap().mode(), Mode::Uninstall);
        assert_eq!(parse(&["--uninstall"], "ClueHostSetup").unwrap().mode(), Mode::Uninstall);
    }

    #[test]
    fn gamepad_only_wins_over_the_uninstaller_name() {
        assert_eq!(parse(&["--gamepad-only"], "uninstall").unwrap().mode(), Mode::Gamepad);
        assert_eq!(parse(&["--gamepad-only"], "ClueHostSetup").unwrap().mode(), Mode::Gamepad);
        assert!(parse(&["/?"], "x").unwrap().help);
    }

    #[test]
    fn silent_aliases() {
        for s in ["--silent", "/S", "/quiet", "/qn"] {
            assert!(parse(&[s], "x").unwrap().silent, "{s}");
        }
    }

    #[test]
    fn values_and_errors() {
        let a = parse(&["--dir", "D:\\Clue", "--port", "58989", "--test-id", "t1"], "x").unwrap();
        assert_eq!(a.dir, Some(PathBuf::from("D:\\Clue")));
        assert_eq!(a.port, Some(58989));
        assert_eq!(a.test_id.as_deref(), Some("t1"));
        assert!(parse(&["--port", "x"], "x").is_err());
        assert!(parse(&["--dir"], "x").is_err());
        assert!(parse(&["--test-id", "a b"], "x").is_err());
        assert!(parse(&["--bogus"], "x").is_err());
    }

    #[test]
    fn uninstalling_keeps_settings_unless_asked() {
        // Default, and the old switch: kept.
        assert!(!parse(&["--silent"], "uninstall").unwrap().delete_config);
        assert!(!parse(&["--silent", "--keep-config"], "uninstall").unwrap().delete_config);
        let a = parse(&["--silent", "--delete-config"], "uninstall").unwrap();
        assert!(a.delete_config);
        // The relocated copy an uninstaller runs from gets the same choice.
        assert!(a.forward().contains(&"--delete-config".to_string()));
        assert!(!parse(&[], "uninstall").unwrap().forward().contains(&"--delete-config".to_string()));
    }

    #[test]
    fn forward_round_trips() {
        let a = parse(
            &["--silent", "--dir", "C:\\T", "--test-id", "t1", "--port", "60000", "--skip-drivers", "--launch"],
            "x",
        )
        .unwrap();
        let again = Args::parse(a.forward().into_iter().map(OsString::from), "x").unwrap();
        assert_eq!(again, a);
    }
}
