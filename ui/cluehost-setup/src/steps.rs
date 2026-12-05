//! Installing, updating and removing ClueHost. The same code runs behind the window and in
//! `--silent` mode; the window only watches the [`Report`]s.
//!
//! Install (and update, which is the same thing over an existing folder):
//!   1. Prepare  stop the service and anything running from the folder
//!   2. Files    write the payload, drop what the previous install had and this one doesn't,
//!               create `config\sunshine.conf` once or top it up (settings and paired
//!               devices are never overwritten)
//!   3. Drivers  the bundled virtual display and gamepad drivers, through the same scripts
//!               Vibepollo's installer used (they leave newer or equal drivers alone)
//!   4. Service  `ClueHostService` (runs the host as SYSTEM in the user session) and the
//!               Private-network firewall rules
//!   5. Finish   shortcuts, start with Windows, the Apps & features entry, start the host
//!
//! Uninstall undoes all of it. The drivers stay when Vibepollo is installed, since it uses
//! the same ones.

use crate::args::{Args, Mode};
use crate::certs::{self, Record, Signer, Signers};
use crate::payload::{self, Source};
use crate::plan::{self, Existing, Names};
use crate::{conf, gamepad, logln, system};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Prepare,
    Files,
    Drivers,
    Service,
    Finish,
}

impl Phase {
    #[cfg(test)]
    pub const ALL: [Phase; 5] = [Phase::Prepare, Phase::Files, Phase::Drivers, Phase::Service, Phase::Finish];

    /// Where this phase starts and how much of the bar it takes.
    fn span(self) -> (f32, f32) {
        match self {
            Phase::Prepare => (0.0, 0.04),
            Phase::Files => (0.04, 0.56),
            Phase::Drivers => (0.60, 0.25),
            Phase::Service => (0.85, 0.08),
            Phase::Finish => (0.93, 0.07),
        }
    }

    pub fn install_label(self) -> &'static str {
        match self {
            Phase::Prepare => "Stopping ClueHost",
            Phase::Files => "Copying files",
            Phase::Drivers => "Installing drivers",
            Phase::Service => "Setting up the service",
            Phase::Finish => "Finishing",
        }
    }

    pub fn uninstall_label(self) -> &'static str {
        match self {
            Phase::Prepare => "Stopping ClueHost",
            Phase::Files => "Removing files",
            Phase::Drivers => "Removing drivers",
            Phase::Service => "Removing the service",
            Phase::Finish => "Finishing",
        }
    }
}

/// Where the work is: the phase and the whole bar, 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    pub phase: Phase,
    pub progress: f32,
}

impl Report {
    fn at(phase: Phase, within: f32) -> Report {
        let (start, len) = phase.span();
        Report { phase, progress: (start + len * within.clamp(0., 1.)).clamp(0., 1.) }
    }

    /// The same for an uninstall, whose phases run in another order: stop, service and
    /// firewall, drivers, files.
    fn removing(phase: Phase, within: f32) -> Report {
        let (start, len) = match phase {
            Phase::Prepare => (0.0, 0.10),
            Phase::Service => (0.10, 0.20),
            Phase::Drivers => (0.30, 0.30),
            Phase::Files => (0.60, 0.38),
            Phase::Finish => (0.98, 0.02),
        };
        Report { phase, progress: (start + len * within.clamp(0., 1.)).clamp(0., 1.) }
    }

    /// `--gamepad-only`: the driver, then finishing.
    fn gamepad(phase: Phase, within: f32) -> Report {
        let (start, len) = if phase == Phase::Finish { (0.95, 0.05) } else { (0.0, 0.95) };
        Report { phase, progress: (start + len * within.clamp(0., 1.)).clamp(0., 1.) }
    }
}

/// How it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Windows must restart before a driver change takes effect.
    pub restart_required: bool,
    /// Things that didn't work but don't stop ClueHost from running (a driver that didn't
    /// install), in words for the person.
    pub warnings: Vec<String>,
    /// What the person should know that isn't a problem: a driver that was already here and
    /// stays, say.
    pub notes: Vec<String>,
    /// Install: the desktop app was open and the install closed it; it opens again when done.
    pub reopen_app: bool,
}

/// Everything an install or uninstall needs to know.
#[derive(Debug, Clone)]
pub struct Job {
    pub names: Names,
    pub dir: PathBuf,
    pub existing: Existing,
    pub autostart: bool,
    pub keep_config: bool,
    pub port: u16,
    pub skip_drivers: bool,
    pub no_start: bool,
    pub no_shortcuts: bool,
    pub payload: Option<Source>,
    /// The gamepad package's bundled self-signed certificate, which its script is told to trust
    /// (see `gamepad.rs`).
    pub gamepad_signer: Option<String>,
    /// Who signed the driver packages (`certs.rs`).
    pub signers: Signers,
    /// What installing does with the virtual gamepad here (`None` without a package to install).
    pub gamepad_plan: Option<gamepad::Plan>,
    /// Uninstall: an install of this product put the virtual gamepad driver here.
    pub gamepad_ours: bool,
    /// Uninstall: a virtual gamepad root device is active on this PC.
    pub gamepad_present: bool,
}

impl Job {
    /// The job the command line describes, before the person changes anything in the window.
    pub fn from_args(args: &Args) -> Job {
        let names = Names::new(args.test_id.as_deref());
        let existing = plan::detect(&names, args.dir.as_deref());
        let dir = args
            .dir
            .clone()
            .or_else(|| existing.dir().map(Path::to_path_buf))
            .unwrap_or_else(|| names.default_dir());
        let payload = Source::pick(args.payload.as_deref());
        // Where the drivers come from: the payload, or the install folder for --gamepad-only.
        let drivers = match args.mode() {
            Mode::Gamepad => Some(Source::Dir(dir.clone())),
            Mode::Install => payload.clone(),
            Mode::Uninstall => None,
        };
        let gamepad_signer = crate::gamepad::local_signer(drivers.as_ref());
        let signers = Signers::read(drivers.as_ref());
        let gamepad_plan = match args.mode() {
            _ if args.skip_drivers || signers.gamepad == Some(Signer::Unsigned) => None,
            Mode::Uninstall => None,
            _ => gamepad::Plan::for_payload(drivers.as_ref()),
        };
        let (gamepad_ours, gamepad_present) = if args.mode() == Mode::Uninstall {
            let present = gamepad::active_drivers().is_some_and(|d| !d.is_empty());
            (plan::gamepad_installed(&names), present)
        } else {
            (false, false)
        };
        let autostart = match &existing {
            _ if args.no_autostart => false,
            Existing::Installer { autostart, .. } => *autostart,
            _ => true,
        };
        Job {
            names,
            dir,
            existing,
            autostart,
            keep_config: !args.delete_config,
            port: args.port.unwrap_or(conf::DEFAULT_PORT),
            skip_drivers: args.skip_drivers,
            no_start: args.no_start,
            no_shortcuts: args.no_shortcuts,
            gamepad_signer,
            signers,
            gamepad_plan,
            gamepad_ours,
            gamepad_present,
            payload,
        }
    }

    fn app(&self) -> PathBuf {
        self.dir.join("cluehost-app.exe")
    }

    fn shortcuts(&self) -> [PathBuf; 2] {
        let file = self.names.shortcut_file();
        [system::start_menu_dir().join(&file), system::public_desktop_dir().join(&file)]
    }

    /// The display driver's signer, when installing would add it to a store that doesn't
    /// have it yet: the window says so before installing.
    pub fn display_trust_to_add(&self) -> Option<&Signer> {
        Self::trust_to_add(self.signers.display.as_ref(), certs::DISPLAY_CATALOG, self.skip_drivers)
    }

    /// The same for the gamepad driver's signer, only when this package's driver is the one that
    /// goes in: a gamepad already running an equal or newer driver stays, and nothing is trusted.
    pub fn gamepad_trust_to_add(&self) -> Option<&Signer> {
        if !matches!(self.gamepad_plan, Some(gamepad::Plan::Install)) {
            return None;
        }
        Self::trust_to_add(self.signers.gamepad.as_ref(), certs::GAMEPAD_CATALOG, self.skip_drivers)
    }

    /// The virtual gamepad driver this PC already runs and that installing keeps.
    pub fn gamepad_kept(&self) -> Option<&gamepad::ActiveDriver> {
        match &self.gamepad_plan {
            Some(gamepad::Plan::Keep(d)) if !self.skip_drivers => Some(d),
            _ => None,
        }
    }

    fn trust_to_add<'a>(signer: Option<&'a Signer>, catalog: &str, skip_drivers: bool) -> Option<&'a Signer> {
        let signer = signer.filter(|_| !skip_drivers)?;
        let rec = Record::before_install(signer, catalog)?;
        (!rec.added.is_empty()).then_some(signer)
    }

    /// This build's gamepad driver isn't signed: Windows won't install it.
    pub fn gamepad_unsigned(&self) -> bool {
        self.signers.gamepad == Some(Signer::Unsigned)
    }
}

/// Installing or removing drivers, for the words of what went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DriverAction {
    Install,
    Remove,
}

/// What the driver scripts printed, read for restarts and warnings.
fn read_driver_output(text: &str, action: DriverAction, outcome: &mut Outcome) {
    if text.contains("RESTART_REQUIRED") {
        outcome.restart_required = true;
    }
    // Which driver waits on the restart, in words: a silent install otherwise says only 3010.
    for (marker, driver) in [
        ("VIRTUAL_DISPLAY_RESTART_REQUIRED", "virtual display"),
        ("VIRTUAL_GAMEPAD_RESTART_REQUIRED", "virtual gamepad"),
    ] {
        if text.contains(marker) {
            outcome
                .notes
                .push(format!("Windows has to restart to finish setting up the {driver} driver. ClueHost runs meanwhile; the log has the details."));
        }
    }
    let failed = match action {
        DriverAction::Install => "didn't install",
        DriverAction::Remove => "couldn't be removed",
    };
    if text.contains("VIRTUAL_DISPLAY_DRIVER_WARNING") {
        outcome.warnings.push(format!("The virtual display driver {failed}. The log has the details."));
    }
    if text.contains("VIRTUAL_GAMEPAD_DRIVER_WARNING") {
        outcome.warnings.push(format!("The virtual gamepad driver {failed}. The log has the details."));
    }
}

/// Whether `stop_processes_under` closed the desktop app (a `stopped cluehost-app.exe <pid>`
/// line): an update reopens what it closed, with or without `--launch`.
fn closed_the_app(stopped: &str) -> bool {
    stopped.lines().any(|l| {
        let mut words = l.split_whitespace();
        words.next() == Some("stopped") && words.next().is_some_and(|n| n.eq_ignore_ascii_case("cluehost-app.exe"))
    })
}

/// The note for a virtual gamepad driver that was here before ClueHost and stays.
fn gamepad_kept_note(driver: Option<&gamepad::ActiveDriver>, removing: bool) -> String {
    let which = driver
        .map(|d| format!("The virtual gamepad driver already on this PC (version {})", gamepad::format_version(&d.version)))
        .unwrap_or_else(|| "The virtual gamepad driver already on this PC".into());
    if removing {
        "The virtual gamepad driver stays: it was on this PC before ClueHost, which didn't install it.".into()
    } else {
        format!("{which} is as new as ClueHost's, so it stays and no certificate was added.")
    }
}

/// Installs or updates. Errors are the person's words for what failed; the log has the rest.
pub fn install(job: &Job, report: &mut dyn FnMut(Report)) -> Result<Outcome, String> {
    let mut outcome = Outcome::default();
    let payload = job.payload.as_ref().ok_or("This setup has no files to install.")?;
    logln!("install ClueHost {} to {} ({:?})", plan::version(), job.dir.display(), job.existing);

    // 1. Prepare
    report(Report::at(Phase::Prepare, 0.));
    if system::service_exists(&job.names.service) {
        system::stop_service(&job.names.service)
            .map_err(|e| format!("Couldn't stop {}: {e}", job.names.service))?;
    }
    if job.dir.is_dir() {
        outcome.reopen_app = closed_the_app(&system::stop_processes_under(&job.dir));
    }

    // 2. Files
    report(Report::at(Phase::Files, 0.));
    std::fs::create_dir_all(&job.dir).map_err(|e| format!("Couldn't create {}: {e}", job.dir.display()))?;
    system::secure_install_dir(&job.dir)?;
    let previous = payload::read_manifest(&job.dir);
    let written = payload
        .extract(&job.dir, &mut |done, total| {
            report(Report::at(Phase::Files, if total == 0 { 1. } else { done as f32 / total as f32 }))
        })
        .map_err(|e| format!("Couldn't copy the files: {e}"))?;
    logln!("wrote {} files", written.len());
    let legacy = !matches!(job.existing, Existing::Installer { .. });
    payload::remove_stale(&job.dir, &previous, &written, legacy);
    payload::write_manifest(&job.dir, &written).map_err(|e| format!("Couldn't write the file list: {e}"))?;
    write_config(&job.dir, job.port).map_err(|e| format!("Couldn't write the settings: {e}"))?;

    // 3. Drivers
    report(Report::at(Phase::Drivers, 0.));
    if job.skip_drivers {
        logln!("drivers: skipped (--skip-drivers)");
    } else {
        run_drivers(job, true, &mut outcome)?;
    }

    // 4. Service
    report(Report::at(Phase::Service, 0.));
    system::install_service(&job.names.service, &job.dir.join(r"tools\sunshinesvc.exe"), job.autostart)?;
    report(Report::at(Phase::Service, 0.5));
    system::set_firewall(
        &job.names.firewall,
        &job.dir.join("sunshine.exe"),
        &job.dir.join(r"tools\sunshine_wgc_capture.exe"),
    )?;

    // 5. Finish
    report(Report::at(Phase::Finish, 0.));
    if !job.no_shortcuts {
        for lnk in job.shortcuts() {
            if let Err(e) = system::create_shortcut(&lnk, &job.app(), "Pair and set up ClueHost") {
                logln!("{e}");
            }
        }
    }
    plan::set_run_at_login(&job.names, &job.app(), job.autostart)
        .map_err(|e| format!("Couldn't set ClueHost to start with Windows: {e}"))?;
    plan::remove_script_login_entries(&job.names, &job.dir);
    let size_kb = (folder_size(&job.dir) / 1024).min(u32::MAX as u64) as u32;
    plan::register(&plan::Registration {
        names: &job.names,
        dir: &job.dir,
        version: plan::version(),
        autostart: job.autostart,
        size_kb,
    })
    .map_err(|e| format!("Couldn't add ClueHost to Apps & features: {e}"))?;
    if job.no_start {
        logln!("service: not started (--no-start)");
    } else if let Err(e) = system::start_service(&job.names.service) {
        logln!("start {}: {e}", job.names.service);
        outcome.warnings.push("The host didn't start. Restart Windows, or start it from the app.".into());
    }
    report(Report::at(Phase::Finish, 1.));
    logln!("install done: {outcome:?}");
    Ok(outcome)
}

fn write_config(dir: &Path, port: u16) -> std::io::Result<()> {
    let cfg = dir.join("config");
    std::fs::create_dir_all(&cfg)?;
    let path = cfg.join("sunshine.conf");
    match std::fs::read_to_string(&path) {
        Ok(existing) => {
            if let Some(updated) = conf::top_up(&existing) {
                logln!("config: added missing keys to {}", path.display());
                std::fs::write(&path, updated)?;
            } else {
                logln!("config: kept {}", path.display());
            }
        }
        Err(_) => {
            logln!("config: new {} (port {port})", path.display());
            let fresh = conf::top_up(&conf::default_conf(port)).unwrap_or_else(|| conf::default_conf(port));
            std::fs::write(&path, fresh)?;
        }
    }
    Ok(())
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(Result::ok)
        .map(|e| {
            let p = e.path();
            if p.is_dir() {
                folder_size(&p)
            } else {
                e.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

/// Removes ClueHost. With `keep_config`, `config\` (settings, paired devices) stays.
pub fn uninstall(job: &Job, report: &mut dyn FnMut(Report)) -> Result<Outcome, String> {
    let mut outcome = Outcome::default();
    logln!("uninstall {} from {}", job.names.product, job.dir.display());

    report(Report::removing(Phase::Prepare, 0.));
    if system::service_exists(&job.names.service) {
        let _ = system::stop_service(&job.names.service);
    }
    system::stop_processes_under(&job.dir);

    report(Report::removing(Phase::Service, 0.));
    if system::service_exists(&job.names.service) {
        system::delete_service(&job.names.service).map_err(|e| format!("Couldn't remove the service: {e}"))?;
    }
    system::remove_firewall(&job.names.firewall);
    for lnk in job.shortcuts() {
        let _ = std::fs::remove_file(lnk);
    }
    let _ = plan::set_run_at_login(&job.names, &job.app(), false);
    plan::remove_script_login_entries(&job.names, &job.dir);
    let certificates = certs::remembered(&plan::product_key(&job.names));
    let gamepad_ours = plan::gamepad_installed(&job.names);
    plan::unregister(&job.names);

    report(Report::removing(Phase::Drivers, 0.));
    if job.skip_drivers {
        logln!("drivers: skipped (--skip-drivers)");
    } else if plan::vibepollo_installed() {
        logln!("drivers: kept, Vibepollo uses them too");
    } else {
        let display = job.dir.join(r"drivers\sunshine\install.ps1");
        if display.is_file() {
            if let Ok(out) = system::powershell_file(&display, &["-Uninstall"]) {
                read_driver_output(&out.text, DriverAction::Remove, &mut outcome);
            }
        }
        // Only a gamepad driver an install of ClueHost put here: its root device and its Driver
        // Store package (a package left staged would stop a later install from recreating the
        // device). One that was here before ClueHost stays as it was found.
        let gamepad = job.dir.join(r"drivers\vhf-gamepad\install.ps1");
        let gamepad_cleanup = job.dir.join(r"drivers\vhf-gamepad\cleanup.ps1");
        let remove_store = ["-InstallerBestEffort", "-RemoveDriverStorePackage", "1"];
        if !gamepad_ours {
            logln!("drivers: the virtual gamepad driver wasn't installed by ClueHost; it stays");
            if job.gamepad_present {
                outcome.notes.push(gamepad_kept_note(None, true));
            }
        } else if gamepad.is_file() {
            if let Ok(out) = system::powershell_file(&gamepad, &[&["-Uninstall"][..], &remove_store[..]].concat()) {
                read_driver_output(&out.text, DriverAction::Remove, &mut outcome);
            }
        } else if gamepad_cleanup.is_file() {
            if let Ok(out) = system::powershell_file(&gamepad_cleanup, &remove_store) {
                read_driver_output(&out.text, DriverAction::Remove, &mut outcome);
            }
        }
        // Out of the stores the install added them to, back into the ones that had them
        // before (the gamepad's uninstall leaves its certificate; the display driver's removes
        // its own either way).
        for rec in &certificates {
            certs::restore(&job.dir, rec);
        }
    }

    report(Report::removing(Phase::Files, 0.));
    remove_folder(&job.dir, job.keep_config, &mut outcome);
    report(Report::removing(Phase::Finish, 1.));
    logln!("uninstall done: {outcome:?}");
    Ok(outcome)
}

/// Deletes the install folder (all but `config\` when `keep_config`). Files that stay locked
/// for 10 s go at the next restart.
fn remove_folder(dir: &Path, keep_config: bool, outcome: &mut Outcome) {
    if !dir.is_dir() {
        return;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let left = delete_tree(dir, keep_config);
        if left.is_empty() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            for p in left {
                system::delete_on_reboot(&p);
            }
            outcome.restart_required = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Deletes what it can under `dir` (and `dir` itself when it ends up empty); returns what's left.
fn delete_tree(dir: &Path, keep_config: bool) -> Vec<PathBuf> {
    let mut left = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if keep_config && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("config")) {
                continue;
            }
            if path.is_dir() {
                left.extend(delete_tree(&path, false));
            } else if std::fs::remove_file(&path).is_err() {
                left.push(path);
            }
        }
    }
    let _ = std::fs::remove_dir(dir); // only succeeds once empty
    left
}

/// The driver step: the virtual display (with `display`) and the gamepad, through the bundled
/// scripts. Notes first which stores already had each signer, for the uninstaller.
fn run_drivers(job: &Job, display: bool, outcome: &mut Outcome) -> Result<(), String> {
    let script = job.dir.join(r"drivers\install-bundled-drivers.ps1");
    // Without a signed gamepad package, keyboard and mouse use SendInput; controllers don't work.
    let gamepad = job.dir.join(r"drivers\vhf-gamepad\install.ps1").is_file() && !job.gamepad_unsigned();
    let product = plan::product_key(&job.names);
    let note = |signer: Option<&Signer>, catalog: &str| {
        if let Some(rec) = signer.and_then(|s| Record::before_install(s, catalog)) {
            certs::remember(&product, &rec);
        }
    };
    if display {
        note(job.signers.display.as_ref(), certs::DISPLAY_CATALOG);
    }
    // Asked again now, from the files just written: the same rule the gamepad's script applies.
    let gamepad_plan = if gamepad { gamepad::Plan::for_payload(Some(&Source::Dir(job.dir.clone()))) } else { None };
    match &gamepad_plan {
        Some(gamepad::Plan::Install) => {
            note(job.signers.gamepad.as_ref(), certs::GAMEPAD_CATALOG);
            if let Some(thumbprint) = job.gamepad_signer.as_deref() {
                logln!("drivers: the gamepad script may trust its certificate {thumbprint}");
            }
        }
        Some(gamepad::Plan::Keep(active)) => {
            logln!("drivers: the active virtual gamepad driver {} stays", gamepad::format_version(&active.version));
        }
        None => {}
    }
    let script_args = driver_args(display, gamepad, job.gamepad_signer.as_deref());
    let script_args: Vec<&str> = script_args.iter().map(String::as_str).collect();
    let out = system::powershell_file(&script, &script_args).map_err(|e| format!("Couldn't run the driver setup: {e}"))?;
    read_driver_output(&out.text, DriverAction::Install, outcome);
    match &gamepad_plan {
        // Ours now: the uninstaller removes it. A kept driver isn't marked (an earlier install's
        // mark stays).
        Some(gamepad::Plan::Install) if !out.text.contains("VIRTUAL_GAMEPAD_DRIVER_WARNING") => {
            if let Err(e) = plan::mark_gamepad_installed(&job.names) {
                logln!("drivers: couldn't note the gamepad driver as installed: {e}");
            }
        }
        Some(gamepad::Plan::Keep(active)) if !plan::gamepad_installed(&job.names) => {
            outcome.notes.push(gamepad_kept_note(Some(active), false));
        }
        _ => {}
    }
    if job.gamepad_unsigned() {
        logln!("drivers: this build's virtual gamepad driver isn't signed; not installing it");
        outcome.warnings.push("This build's virtual gamepad driver isn't signed, so controllers won't work.".into());
    } else if !gamepad {
        logln!("drivers: this build has no virtual gamepad driver package");
        outcome.warnings.push("This build doesn't include the virtual gamepad driver.".into());
    }
    Ok(())
}

/// `--gamepad-only`: the virtual gamepad driver from the install folder, for a PC where it was
/// left out at install time.
pub fn install_gamepad(job: &Job, report: &mut dyn FnMut(Report)) -> Result<Outcome, String> {
    let mut outcome = Outcome::default();
    logln!("install the virtual gamepad from {}", job.dir.display());
    report(Report::gamepad(Phase::Drivers, 0.));
    if !job.dir.join("sunshine.exe").is_file() {
        return Err(format!("ClueHost isn't installed in {}.", job.dir.display()));
    }
    if job.gamepad_unsigned() || !job.dir.join(r"drivers\vhf-gamepad\install.ps1").is_file() {
        return Err("This ClueHost has no signed virtual gamepad driver to install.".into());
    }
    run_drivers(job, false, &mut outcome)?;
    report(Report::gamepad(Phase::Finish, 1.));
    if let Some(w) = outcome.warnings.iter().find(|w| w.contains("gamepad")) {
        return Err(w.clone());
    }
    Ok(outcome)
}

/// The arguments for `drivers\install-bundled-drivers.ps1`: the virtual display (never the
/// legacy SudoVDA) when `display`, and the gamepad when `gamepad`, naming its bundled certificate
/// so its script may trust that one (and only that one, if it's the thumbprint pinned there).
fn driver_args(display: bool, gamepad: bool, signer: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = vec!["-InstallSudovda".into(), "0".into(), "-InstallVirtualDisplay".into()];
    args.push(if display { "1" } else { "0" }.into());
    args.push("-InstallGamepad".into());
    args.push(if gamepad { "1" } else { "0" }.into());
    if let (true, Some(thumbprint)) = (gamepad, signer) {
        for a in ["-AllowLocalGamepadCertificateTrust", "1", "-ConsentCertificateThumbprint", thumbprint] {
            args.push(a.into());
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gamepad_script_is_told_its_certificate() {
        const T: &str = "00000000000000000000000000000000000000AB";
        let joined = |v: Vec<String>| v.join(" ");
        let base = "-InstallSudovda 0 -InstallVirtualDisplay 1 -InstallGamepad";
        // A bundled self-signed certificate: named, so its script may trust it.
        assert_eq!(
            joined(driver_args(true, true, Some(T))),
            format!("{base} 1 -AllowLocalGamepadCertificateTrust 1 -ConsentCertificateThumbprint {T}")
        );
        // Publisher-signed: nothing to trust.
        assert_eq!(joined(driver_args(true, true, None)), format!("{base} 1"));
        // Not in this build (or unsigned): no gamepad, nothing named.
        assert_eq!(joined(driver_args(true, false, Some(T))), format!("{base} 0"));
        // --gamepad-only: the gamepad, not the display driver.
        assert_eq!(
            joined(driver_args(false, true, Some(T))),
            format!("-InstallSudovda 0 -InstallVirtualDisplay 0 -InstallGamepad 1 -AllowLocalGamepadCertificateTrust 1 -ConsentCertificateThumbprint {T}")
        );
    }

    #[test]
    fn phases_fill_the_bar_in_order() {
        let mut last = -1.;
        for p in Phase::ALL {
            let r = Report::at(p, 0.);
            assert!(r.progress > last || (last < 0. && r.progress == 0.));
            last = r.progress;
        }
        assert_eq!(Report::at(Phase::Finish, 1.).progress, 1.);
        let mut last = -1.;
        for p in [Phase::Prepare, Phase::Service, Phase::Drivers, Phase::Files, Phase::Finish] {
            let r = Report::removing(p, 0.);
            assert!(r.progress > last || (last < 0. && r.progress == 0.), "{p:?}");
            last = r.progress;
        }
        assert_eq!(Report::removing(Phase::Finish, 1.).progress, 1.);
    }

    #[test]
    fn driver_markers() {
        let mut o = Outcome::default();
        read_driver_output("[SunshineVirtualDisplay] VIRTUAL_DISPLAY_RESTART_REQUIRED: x", DriverAction::Install, &mut o);
        assert!(o.restart_required && o.warnings.is_empty());
        // The restart says which driver it's for, also with no window (silent installs).
        assert_eq!(
            o.notes,
            vec!["Windows has to restart to finish setting up the virtual display driver. ClueHost runs meanwhile; the log has the details."]
        );
        read_driver_output("WARNING: VIRTUAL_GAMEPAD_DRIVER_WARNING: consent", DriverAction::Install, &mut o);
        assert_eq!(o.warnings, vec!["The virtual gamepad driver didn't install. The log has the details."]);
        // An uninstall says what it couldn't remove, not that something didn't install.
        let mut o = Outcome::default();
        read_driver_output("VIRTUAL_GAMEPAD_DRIVER_WARNING: x\nVIRTUAL_DISPLAY_DRIVER_WARNING: y", DriverAction::Remove, &mut o);
        assert_eq!(
            o.warnings,
            vec![
                "The virtual display driver couldn't be removed. The log has the details.",
                "The virtual gamepad driver couldn't be removed. The log has the details.",
            ]
        );
        // The marker the gamepad script prints when it keeps an active driver is not a warning.
        let mut o = Outcome::default();
        read_driver_output("VIRTUAL_GAMEPAD_DRIVER_KEPT: an equal or newer driver is active", DriverAction::Install, &mut o);
        assert!(o.warnings.is_empty() && !o.restart_required);
    }

    #[test]
    fn an_update_reopens_the_app_only_if_it_closed_it() {
        assert!(closed_the_app("stopped Sunshine.exe 26420\r\nstopped cluehost-app.exe 49164\r\n"));
        assert!(closed_the_app("stopped CLUEHOST-APP.EXE 1"));
        assert!(!closed_the_app("stopped Sunshine.exe 26420\nstopped cluehost-xbox-mode.exe 2\n"));
        assert!(!closed_the_app(""));
    }

    #[test]
    fn kept_gamepad_notes_say_what_stays_and_why() {
        let d = gamepad::ActiveDriver { version: [0, 1, 0, 92], signer: String::new() };
        assert_eq!(
            gamepad_kept_note(Some(&d), false),
            "The virtual gamepad driver already on this PC (version 0.1.0.92) is as new as ClueHost's, so it stays and no certificate was added."
        );
        assert_eq!(
            gamepad_kept_note(None, true),
            "The virtual gamepad driver stays: it was on this PC before ClueHost, which didn't install it."
        );
    }

    fn job_with(plan: Option<gamepad::Plan>, gamepad: Option<Signer>) -> Job {
        let args = Args::parse(Vec::<std::ffi::OsString>::new(), "cluehost-setup").unwrap();
        let mut job = Job::from_args(&Args { skip_drivers: true, ..args });
        job.skip_drivers = false;
        job.signers.gamepad = gamepad;
        job.gamepad_plan = plan;
        job
    }

    #[test]
    fn the_gamepad_notice_follows_the_plan() {
        // A thumbprint no store has, so installing would add it.
        let signer = Signer::Signed {
            thumbprint: "00000000000000000000000000000000000000AB".into(),
            subject: "CN=ClueHost Driver Signing".into(),
            self_signed: true,
        };
        let kept = gamepad::ActiveDriver { version: [0, 1, 0, 92], signer: "CN=Nonary".into() };
        let job = job_with(Some(gamepad::Plan::Install), Some(signer.clone()));
        assert_eq!(job.gamepad_trust_to_add(), Some(&signer));
        assert_eq!(job.gamepad_kept(), None);
        let job = job_with(Some(gamepad::Plan::Keep(kept.clone())), Some(signer.clone()));
        assert_eq!(job.gamepad_trust_to_add(), None, "a kept driver trusts nothing");
        assert_eq!(job.gamepad_kept(), Some(&kept));
        let job = job_with(None, Some(signer));
        assert_eq!(job.gamepad_trust_to_add(), None);
    }

    #[test]
    fn keep_config_keeps_only_config() {
        let dir = std::env::temp_dir().join(format!("cluehost-setup-rm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(r"config\credentials")).unwrap();
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        std::fs::write(dir.join(r"config\credentials\cacert.pem"), b"x").unwrap();
        std::fs::write(dir.join(r"tools\a.exe"), b"x").unwrap();
        std::fs::write(dir.join("sunshine.exe"), b"x").unwrap();
        let mut o = Outcome::default();
        remove_folder(&dir, true, &mut o);
        assert!(dir.join(r"config\credentials\cacert.pem").exists());
        assert!(!dir.join("tools").exists() && !dir.join("sunshine.exe").exists());
        remove_folder(&dir, false, &mut o);
        assert!(!dir.exists());
        assert!(!o.restart_required);
    }
}
