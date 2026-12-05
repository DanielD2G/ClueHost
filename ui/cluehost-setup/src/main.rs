//! ClueHost's installer, updater and uninstaller in one binary.
//!
//! `ClueHostSetup.exe` carries the files (a zip compiled in) and installs or updates in place;
//! the same program without files is `uninstall.exe` in the install folder. Both take the
//! switches in `args.rs`; `docs/clue/installer.md` is the reference.
//!
//! The window shares the app's look: `theme.rs` and `motion.rs` are the app's own files,
//! compiled in here as they are.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod certs;
mod conf;
mod gamepad;
mod log;
#[path = "../../cluehost-app/src/motion.rs"]
#[allow(dead_code)]
mod motion;
mod payload;
mod plan;
mod steps;
mod system;
#[path = "../../cluehost-app/src/theme.rs"]
#[allow(dead_code)]
mod theme;
mod ui;
mod widgets;

use args::{Args, Mode};
use plan::Existing;
use std::path::{Path, PathBuf};
use steps::Job;

/// Exit codes, the ones msiexec uses where there is one (`docs/clue/installer.md`).
pub mod code {
    pub const OK: i32 = 0;
    /// Done; Windows must restart to finish (a driver, or a file that was in use).
    pub const RESTART: i32 = 3010;
    pub const FAILED: i32 = 1603;
    pub const CANCELLED: i32 = 1602;
    /// The UAC prompt was declined (ERROR_CANCELLED, from ShellExecuteEx).
    #[allow(dead_code)]
    pub const UAC_DECLINED: i32 = 1223;
    /// Another ClueHost setup is running.
    pub const BUSY: i32 = 1618;
    /// A newer version is installed and `--allow-downgrade` wasn't given.
    pub const NEWER_INSTALLED: i32 = 1638;
    pub const BAD_ARGS: i32 = 1639;
}

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cluehost-setup.exe"));
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let args = match Args::parse(std::env::args_os().skip(1), &stem) {
        Ok(a) => a,
        Err(e) => {
            // A silent run never waits on a window, not even to say the command line is wrong.
            if std::env::args_os().skip(1).any(|a| args::is_silent_switch(&a.to_string_lossy().to_ascii_lowercase())) {
                eprintln!("{e}");
            } else {
                message_box(&format!("{e}\n\nSee docs/clue/installer.md for the options."));
            }
            return code::BAD_ARGS;
        }
    };

    if let Some((src, out)) = &args.pack {
        return match payload::pack(src, out) {
            Ok(n) => {
                println!("packed {n} files from {} into {}", src.display(), out.display());
                0
            }
            Err(e) => {
                eprintln!("pack failed: {e}");
                1
            }
        };
    }

    if let Some((zip, exe)) = &args.embed {
        return match payload::embed(zip, exe) {
            Ok(n) => {
                println!("embedded {} ({n} bytes) in {}", zip.display(), exe.display());
                0
            }
            Err(e) => {
                eprintln!("embed failed: {e}");
                1
            }
        };
    }

    if let Some(exe) = &args.check_payload {
        return match payload::inspect(exe) {
            Ok((files, bytes)) => {
                println!("{} carries {files} files ({bytes} bytes)", exe.display());
                0
            }
            Err(e) => {
                eprintln!("check failed: {e}");
                1
            }
        };
    }

    if args.help {
        message_box(&help_text(&Job::from_args(&args)));
        return code::OK;
    }

    if args.preview.is_some() {
        // Captures only: sample data, nothing installed, no elevation.
        return ui::run(Job::from_args(&args), &args);
    }

    log::open(&args.log.clone().unwrap_or_else(log::default_path));
    logln!("ClueHost setup {} ({:?}) args: {:?}", plan::version(), args.mode(), args.forward());

    if !system::is_elevated() {
        if args.elevated {
            logln!("still not elevated after asking UAC");
            return code::FAILED;
        }
        let mut forward = args.forward();
        forward.push("--elevated".into());
        let code = system::shell_execute_wait(&exe, &forward, true);
        logln!("elevated copy exited with {code}");
        return code;
    }

    let job = Job::from_args(&args);
    if args.mode() == Mode::Install && job.payload.is_none() {
        let msg = "This program has no files to install. Run ClueHostSetup.exe, or uninstall.exe --uninstall.";
        logln!("{msg}");
        if !args.silent {
            message_box(msg);
        }
        return code::FAILED;
    }

    // An uninstaller inside the folder it deletes runs from a temporary copy instead.
    if args.mode() == Mode::Uninstall && !args.relocated && exe.starts_with(&job.dir) {
        return relocate(&exe, &args, &job.dir);
    }
    if args.relocated {
        system::delete_on_reboot(&exe);
    }

    // One setup at a time per install (an update from the app and a double-click, say).
    let Some(_running) = system::SingleRun::acquire(&format!("Global\\ClueHostSetup-{}", job.names.product)) else {
        let msg = "Another ClueHost setup is running. Wait for it to finish.";
        logln!("{msg}");
        if !args.silent {
            message_box(msg);
        }
        return code::BUSY;
    };

    // Going back a version needs `--allow-downgrade` (the app's roll back); the same version
    // installs again, as a repair.
    if let Existing::Installer { version, .. } = &job.existing {
        if args.mode() == Mode::Install && !args.allow_downgrade && plan::is_newer(version, plan::version()) {
            let msg = format!("ClueHost {version} is installed, newer than this setup ({}).", plan::version());
            logln!("{msg}");
            if !args.silent {
                message_box(&msg);
            }
            return code::NEWER_INSTALLED;
        }
    }

    let code = if args.silent { silent(&job, &args) } else { ui::run(job, &args) };
    logln!("exit {code}");
    code
}

/// `--silent`: the same steps, no window. Returns OK, RESTART or FAILED.
fn silent(job: &Job, args: &Args) -> i32 {
    let mut last = -1;
    let mut report = |r: steps::Report| {
        let pct = (r.progress * 100.) as i32;
        if pct / 10 != last / 10 {
            last = pct;
            logln!("progress {pct}% ({:?})", r.phase);
        }
    };
    let result = match args.mode() {
        Mode::Install => steps::install(job, &mut report),
        Mode::Uninstall => steps::uninstall(job, &mut report),
        Mode::Gamepad => steps::install_gamepad(job, &mut report),
    };
    match result {
        Ok(outcome) => {
            for w in &outcome.warnings {
                logln!("warning: {w}");
            }
            for n in &outcome.notes {
                logln!("note: {n}");
            }
            // `--launch`, or an update that closed the open app: it opens again, as the user.
            if (args.launch || outcome.reopen_app) && args.mode() == Mode::Install {
                system::open_as_user(&job.dir.join("cluehost-app.exe"));
            }
            if outcome.restart_required {
                code::RESTART
            } else {
                code::OK
            }
        }
        Err(e) => {
            logln!("failed: {e}");
            code::FAILED
        }
    }
}

/// Copies this uninstaller to %TEMP% and runs it from there, so the install folder can go.
fn relocate(exe: &Path, args: &Args, dir: &Path) -> i32 {
    let copy = std::env::temp_dir().join(format!("cluehost-uninstall-{}.exe", std::process::id()));
    if let Err(e) = std::fs::copy(exe, &copy) {
        logln!("could not copy the uninstaller to {}: {e}", copy.display());
        return code::FAILED;
    }
    let mut forward = args.forward();
    forward.retain(|a| a != "--elevated");
    if args.dir.is_none() {
        forward.push("--dir".into());
        forward.push(dir.display().to_string());
    }
    forward.push("--relocated".into());
    logln!("running the uninstaller from {}", copy.display());
    match std::process::Command::new(&copy).args(&forward).spawn() {
        Ok(_) => 0,
        Err(e) => {
            logln!("could not start {}: {e}", copy.display());
            code::FAILED
        }
    }
}

fn message_box(text: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};
    let w = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (w(text), w("ClueHost Setup"));
    // SAFETY: two valid NUL-terminated strings; no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// `--help`: the public switches, and the certificates installing makes Windows trust (silent
/// installs see no window, so this and `docs/clue/installer.md` are where they're stated).
fn help_text(job: &Job) -> String {
    let mut text = String::from(
        "ClueHostSetup.exe [--silent] [--dir <folder>] [--no-autostart] [--launch] [--allow-downgrade] [--log <file>]\n\
         ClueHostSetup.exe --gamepad-only [--silent]\n\
         uninstall.exe [--silent] [--delete-config] [--log <file>]\n\n\
         Exit codes: 0 done, 3010 restart needed, 1603 failed, 1602 cancelled, 1618 another setup is \
         running, 1638 a newer version is installed, 1639 bad command line.\n",
    );
    text.push_str("\nInstalling, also with --silent, installs these drivers and trusts their signing certificates on this PC:\n");
    let line = |name: &str, signer: Option<&certs::Signer>| match signer {
        Some(s @ certs::Signer::Signed { subject, thumbprint, .. }) => {
            format!("- {name}: {subject} {thumbprint} ({})\n", s.stores().join(" and "))
        }
        Some(certs::Signer::Unsigned) => format!("- {name}: not in this build (its driver isn't signed)\n"),
        None => format!("- {name}\n"),
    };
    text.push_str(&line("virtual display", job.signers.display.as_ref()));
    text.push_str(&line("virtual gamepad (controllers)", job.signers.gamepad.as_ref()));
    if let Some(kept) = job.gamepad_kept() {
        text.push_str(&format!(
            "  This PC already runs virtual gamepad driver {}: it stays, and nothing is trusted for it.\n",
            crate::gamepad::format_version(&kept.version)
        ));
    }
    text.push_str("Uninstalling takes them out of the stores installing added them to, and removes only the drivers ClueHost installed.\n");
    text.push_str("Uninstalling keeps the settings and paired devices; --delete-config removes them too.\n");
    text.push_str("\nMore in docs/clue/installer.md.");
    text
}
