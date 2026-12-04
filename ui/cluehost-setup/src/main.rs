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
mod conf;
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
use std::path::{Path, PathBuf};
use steps::Job;

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cluehost-setup.exe"));
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let args = match Args::parse(std::env::args_os().skip(1), &stem) {
        Ok(a) => a,
        Err(e) => {
            message_box(&format!("{e}\n\nSee docs/clue/installer.md for the options."));
            return 2;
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

    if args.preview.is_some() {
        // Captures only: sample data, nothing installed, no elevation.
        return ui::run(Job::from_args(&args), &args);
    }

    log::open(&args.log.clone().unwrap_or_else(log::default_path));
    logln!("ClueHost setup {} ({:?}) args: {:?}", plan::version(), args.mode(), args.forward());

    if !system::is_elevated() {
        if args.elevated {
            logln!("still not elevated after asking UAC");
            return 1;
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
        return 1;
    }

    // An uninstaller inside the folder it deletes runs from a temporary copy instead.
    if args.mode() == Mode::Uninstall && !args.relocated && exe.starts_with(&job.dir) {
        return relocate(&exe, &args, &job.dir);
    }
    if args.relocated {
        system::delete_on_reboot(&exe);
    }

    let code = if args.silent { silent(&job, &args) } else { ui::run(job, &args) };
    logln!("exit {code}");
    code
}

/// `--silent`: the same steps, no window. 0 done, 3010 done but restart Windows, 1 failed.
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
    };
    match result {
        Ok(outcome) => {
            for w in &outcome.warnings {
                logln!("warning: {w}");
            }
            if args.launch && args.mode() == Mode::Install {
                system::open_as_user(&job.dir.join("cluehost-app.exe"));
            }
            if outcome.restart_required {
                3010
            } else {
                0
            }
        }
        Err(e) => {
            logln!("failed: {e}");
            1
        }
    }
}

/// Copies this uninstaller to %TEMP% and runs it from there, so the install folder can go.
fn relocate(exe: &Path, args: &Args, dir: &Path) -> i32 {
    let copy = std::env::temp_dir().join(format!("cluehost-uninstall-{}.exe", std::process::id()));
    if let Err(e) = std::fs::copy(exe, &copy) {
        logln!("could not copy the uninstaller to {}: {e}", copy.display());
        return 1;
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
            1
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
