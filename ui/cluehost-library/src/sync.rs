//! What the host gets for each library game (`apps.sync` entries), and the launcher's command
//! line that carries a game to `cluehost-launch.exe`.

use crate::model::{Game, Launch};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const LAUNCH_EXE: &str = "cluehost-launch.exe";
pub const OPTIMIZE_EXE: &str = "cluehost-optimize.exe";

/// One argument quoted the way `CommandLineToArgvW` (and Rust's `std::env::args`) reads it back.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            c => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

pub fn command_line(args: &[String]) -> String {
    args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")
}

/// Everything the launcher needs to start, follow and close one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub key: String,
    pub name: String,
    pub dir: Option<PathBuf>,
    pub launch: Launch,
    pub optimize: bool,
}

impl LaunchSpec {
    pub fn from_game(g: &Game, optimize: bool) -> LaunchSpec {
        LaunchSpec { key: g.key(), name: g.name.clone(), dir: g.install_dir.clone(), launch: g.launch.clone(), optimize }
    }

    pub fn to_args(&self) -> Vec<String> {
        let mut a = vec!["--key".into(), self.key.clone(), "--name".into(), self.name.clone()];
        if let Some(d) = &self.dir {
            a.extend(["--dir".into(), d.to_string_lossy().into_owned()]);
        }
        match &self.launch {
            Launch::Uri(u) => a.extend(["--uri".into(), u.clone()]),
            Launch::Aumid(x) => a.extend(["--aumid".into(), x.clone()]),
            Launch::Exe { path, args, cwd } => {
                a.extend(["--exe".into(), path.to_string_lossy().into_owned()]);
                if !args.is_empty() {
                    a.extend(["--args".into(), args.clone()]);
                }
                if let Some(c) = cwd {
                    a.extend(["--cwd".into(), c.to_string_lossy().into_owned()]);
                }
            }
        }
        if self.optimize {
            a.push("--optimize".into());
        }
        a
    }

    pub fn parse(args: &[String]) -> Result<LaunchSpec, String> {
        let mut key = None;
        let mut name = None;
        let mut dir = None;
        let (mut uri, mut aumid, mut exe, mut exe_args, mut cwd) = (None, None, None, String::new(), None);
        let mut optimize = false;
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let mut val = || it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--key" => key = Some(val()?),
                "--name" => name = Some(val()?),
                "--dir" => dir = Some(PathBuf::from(val()?)),
                "--uri" => uri = Some(val()?),
                "--aumid" => aumid = Some(val()?),
                "--exe" => exe = Some(PathBuf::from(val()?)),
                "--args" => exe_args = val()?,
                "--cwd" => cwd = Some(PathBuf::from(val()?)),
                "--optimize" => optimize = true,
                other => return Err(format!("unknown argument {other}")),
            }
        }
        let launch = match (uri, aumid, exe) {
            (Some(u), None, None) => Launch::Uri(u),
            (None, Some(x), None) => Launch::Aumid(x),
            (None, None, Some(path)) => Launch::Exe { path, args: exe_args, cwd },
            _ => return Err("give exactly one of --uri, --aumid, --exe".into()),
        };
        let key = key.ok_or("--key is required")?;
        let name = name.unwrap_or_else(|| key.clone());
        Ok(LaunchSpec { key, name, dir, launch, optimize })
    }
}

/// The `apps.sync` entry of one game; `bin` is the folder holding the helpers.
pub fn entry(g: &Game, optimize: bool, bin: &Path) -> Value {
    let mut args = vec![bin.join(LAUNCH_EXE).to_string_lossy().into_owned()];
    args.extend(LaunchSpec::from_game(g, optimize).to_args());
    let undo = command_line(&[bin.join(OPTIMIZE_EXE).to_string_lossy().into_owned(), "revert-pending".into()]);
    json!({
        "key": g.key(),
        "name": g.name.chars().take(100).collect::<String>(),
        "cmd": command_line(&args),
        "working_dir": bin.to_string_lossy(),
        "undo": undo,
    })
}

/// The `apps.sync` request for the games the user keeps in Clue.
pub fn request(games: &[Game], settings: &crate::settings::Settings, bin: &Path) -> Value {
    let entries: Vec<Value> = games
        .iter()
        .filter(|g| settings.shown(&g.key()))
        .map(|g| entry(g, settings.optimized(&g.key()), bin))
        .collect();
    json!({ "entries": entries })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Art, Source};

    /// Splits a command line the way the launcher's `std::env::args` will.
    fn split(cmd: &str) -> Vec<String> {
        use std::os::windows::ffi::OsStringExt;
        let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
        let mut n = 0;
        unsafe {
            let argv = windows_sys::Win32::UI::Shell::CommandLineToArgvW(wide.as_ptr(), &mut n);
            let out = (0..n as usize)
                .map(|i| {
                    let p = *argv.add(i);
                    let len = (0..).take_while(|&j| *p.add(j) != 0).count();
                    std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len)).to_string_lossy().into_owned()
                })
                .collect();
            windows_sys::Win32::Foundation::LocalFree(argv as _);
            out
        }
    }

    #[test]
    fn quoting_survives_the_round_trip() {
        let args: Vec<String> = ["C:\\Program Files\\x.exe", "plain", "", "--exec=\"launch Fen\"", "ends\\", "a b\\", "q\\\"x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(split(&command_line(&args)), args);
    }

    fn bnet() -> Game {
        Game {
            source: Source::Battlenet,
            id: "fenris".into(),
            name: "Diablo IV".into(),
            install_dir: Some(PathBuf::from(r"C:\Program Files (x86)\Diablo IV")),
            launch: Launch::Exe {
                path: PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net.exe"),
                args: "--exec=\"launch Fen\"".into(),
                cwd: Some(PathBuf::from(r"C:\Program Files (x86)\Battle.net")),
            },
            art: Art::default(),
            steam_appid: None,
        }
    }

    #[test]
    fn specs_round_trip_through_the_command_line() {
        for (g, opt) in [
            (bnet(), true),
            (
                Game { source: Source::Xbox, id: "P".into(), name: "P5R".into(), install_dir: None, launch: Launch::Aumid("Pub.P_x!App".into()), art: Art::default(), steam_appid: None },
                false,
            ),
        ] {
            let spec = LaunchSpec::from_game(&g, opt);
            let cmd = command_line(&spec.to_args());
            assert_eq!(LaunchSpec::parse(&split(&cmd)).unwrap(), spec);
        }
        assert!(LaunchSpec::parse(&["--key".into(), "k".into()]).is_err());
        assert!(LaunchSpec::parse(&["--bogus".into()]).is_err());
    }

    #[test]
    fn builds_sync_entries_for_shown_games() {
        let mut s = crate::settings::Settings::default();
        let bin = Path::new(r"C:\ClueHost");
        let req = request(&[bnet()], &s, bin);
        let e = &req["entries"][0];
        assert_eq!(e["key"], "battlenet:fenris");
        assert_eq!(e["working_dir"], r"C:\ClueHost");
        assert_eq!(e["undo"], r"C:\ClueHost\cluehost-optimize.exe revert-pending");
        let argv = split(e["cmd"].as_str().unwrap());
        assert_eq!(argv[0], r"C:\ClueHost\cluehost-launch.exe");
        assert!(!argv.contains(&"--optimize".to_string()));
        s.set_shown("battlenet:fenris", false);
        assert_eq!(request(&[bnet()], &s, bin)["entries"].as_array().unwrap().len(), 0);
    }
}
