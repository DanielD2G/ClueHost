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
use crate::{conf, logln, system};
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
    /// The gamepad certificate thumbprint the person must consent to (see `gamepad.rs`).
    pub gamepad_consent: Option<String>,
    /// They did: install the gamepad and trust that certificate.
    pub trust_gamepad: bool,
    /// Who signed the driver packages (`certs.rs`).
    pub signers: Signers,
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
        let gamepad_consent = crate::gamepad::consent_needed(drivers.as_ref());
        let signers = Signers::read(drivers.as_ref());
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
            keep_config: args.keep_config,
            port: args.port.unwrap_or(conf::DEFAULT_PORT),
            skip_drivers: args.skip_drivers,
            no_start: args.no_start,
            no_shortcuts: args.no_shortcuts,
            trust_gamepad: trust_from_args(
                gamepad_consent.as_deref(),
                args.trust_gamepad_certificate.as_deref(),
                args.silent,
            ),
            gamepad_consent,
            signers,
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
        let signer = self.signers.display.as_ref().filter(|_| !self.skip_drivers)?;
        let rec = Record::before_install(signer, certs::DISPLAY_CATALOG)?;
        (!rec.added.is_empty()).then_some(signer)
    }

    /// This build's gamepad driver isn't signed: Windows won't install it.
    pub fn gamepad_unsigned(&self) -> bool {
        self.signers.gamepad == Some(Signer::Unsigned)
    }
}

/// What the driver scripts printed, read for restarts and warnings.
fn read_driver_output(text: &str, outcome: &mut Outcome) {
    if text.contains("RESTART_REQUIRED") {
        outcome.restart_required = true;
    }
    if text.contains("VIRTUAL_DISPLAY_DRIVER_WARNING") {
        outcome.warnings.push("The virtual display driver didn't install. The log has the details.".into());
    }
    if text.contains("VIRTUAL_GAMEPAD_DRIVER_WARNING") {
        outcome.warnings.push("The virtual gamepad driver didn't install. The log has the details.".into());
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
        system::stop_processes_under(&job.dir);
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
                read_driver_output(&out.text, &mut outcome);
            }
        }
        let gamepad = job.dir.join(r"drivers\vhf-gamepad\install.ps1");
        let gamepad_cleanup = job.dir.join(r"drivers\vhf-gamepad\cleanup.ps1");
        if gamepad.is_file() {
            if let Ok(out) = system::powershell_file(&gamepad, &["-Uninstall", "-InstallerBestEffort"]) {
                read_driver_output(&out.text, &mut outcome);
            }
        } else if gamepad_cleanup.is_file() {
            let _ = system::powershell_file(&gamepad_cleanup, &["-InstallerBestEffort"]);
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
    let packaged = job.dir.join(r"drivers\vhf-gamepad\install.ps1").is_file() && !job.gamepad_unsigned();
    // A certificate the person didn't agree to trust means no gamepad driver: its script would
    // refuse it anyway. Keyboard and mouse then use SendInput; controllers don't work.
    let declined = job.gamepad_consent.is_some() && !job.trust_gamepad;
    let gamepad = packaged && !declined;
    let product = plan::product_key(&job.names);
    let note = |signer: Option<&Signer>, catalog: &str| {
        if let Some(rec) = signer.and_then(|s| Record::before_install(s, catalog)) {
            certs::remember(&product, &rec);
        }
    };
    if display {
        note(job.signers.display.as_ref(), certs::DISPLAY_CATALOG);
    }
    if gamepad {
        note(job.signers.gamepad.as_ref(), certs::GAMEPAD_CATALOG);
        if let Some(thumbprint) = job.gamepad_consent.as_deref() {
            logln!("drivers: trusting the gamepad certificate {thumbprint}, as agreed");
        }
    }
    let script_args = driver_args(display, packaged, job.gamepad_consent.as_deref(), job.trust_gamepad);
    let script_args: Vec<&str> = script_args.iter().map(String::as_str).collect();
    let out = system::powershell_file(&script, &script_args).map_err(|e| format!("Couldn't run the driver setup: {e}"))?;
    read_driver_output(&out.text, outcome);
    if job.gamepad_unsigned() {
        logln!("drivers: this build's virtual gamepad driver isn't signed; not installing it");
        outcome.warnings.push("This build's virtual gamepad driver isn't signed, so controllers won't work.".into());
    } else if !packaged {
        logln!("drivers: this build has no virtual gamepad driver package");
        outcome.warnings.push("This build doesn't include the virtual gamepad driver.".into());
    } else if declined {
        logln!("drivers: virtual gamepad not installed (its certificate wasn't trusted)");
        outcome.warnings.push("Controllers won't work until the virtual gamepad is installed.".into());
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
    if job.gamepad_consent.is_some() && !job.trust_gamepad {
        return Err("The virtual gamepad needs its certificate trusted on this PC.".into());
    }
    run_drivers(job, false, &mut outcome)?;
    report(Report::gamepad(Phase::Finish, 1.));
    if let Some(w) = outcome.warnings.iter().find(|w| w.contains("gamepad")) {
        return Err(w.clone());
    }
    Ok(outcome)
}

/// The arguments for `drivers\install-bundled-drivers.ps1`: the virtual display (never the
/// legacy SudoVDA) when `display`, and the gamepad when the build has it and its certificate,
/// if it needs consent, was agreed to (then only that thumbprint may be trusted).
fn driver_args(display: bool, packaged: bool, consent: Option<&str>, trust: bool) -> Vec<String> {
    let gamepad = packaged && (consent.is_none() || trust);
    let mut args: Vec<String> = vec!["-InstallSudovda".into(), "0".into(), "-InstallVirtualDisplay".into()];
    args.push(if display { "1" } else { "0" }.into());
    args.push("-InstallGamepad".into());
    args.push(if gamepad { "1" } else { "0" }.into());
    if let (true, Some(thumbprint)) = (gamepad, consent) {
        for a in ["-AllowLocalGamepadCertificateTrust", "1", "-ConsentCertificateThumbprint", thumbprint] {
            args.push(a.into());
        }
    }
    args
}

/// Whether the gamepad's certificate counts as agreed to: the exact thumbprint on the command
/// line, else the switch's default in the window (never in a silent run).
fn trust_from_args(needed: Option<&str>, given: Option<&str>, silent: bool) -> bool {
    match (needed, given) {
        (Some(needed), Some(given)) => needed.eq_ignore_ascii_case(given),
        (Some(_), None) => crate::gamepad::TRUST_BY_DEFAULT && !silent,
        (None, _) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gamepad_needs_its_certificate_agreed_to() {
        const T: &str = "7F1868BF86698A8674F40E686B02C8C702BD3B88";
        let joined = |v: Vec<String>| v.join(" ");
        let base = "-InstallSudovda 0 -InstallVirtualDisplay 1 -InstallGamepad";
        // Already trusted (or publisher-signed): installed, nothing to trust.
        assert_eq!(joined(driver_args(true, true, None, false)), format!("{base} 1"));
        // Agreed to: installed, and only that thumbprint is trusted.
        assert_eq!(
            joined(driver_args(true, true, Some(T), true)),
            format!("{base} 1 -AllowLocalGamepadCertificateTrust 1 -ConsentCertificateThumbprint {T}")
        );
        // Declined, or not in this build: no gamepad, nothing trusted.
        assert_eq!(joined(driver_args(true, true, Some(T), false)), format!("{base} 0"));
        assert_eq!(joined(driver_args(true, false, Some(T), true)), format!("{base} 0"));
        // --gamepad-only: the gamepad, not the display driver.
        assert_eq!(joined(driver_args(false, true, None, false)), "-InstallSudovda 0 -InstallVirtualDisplay 0 -InstallGamepad 1");

        assert!(trust_from_args(Some(T), Some(&T.to_ascii_lowercase()), true));
        assert!(!trust_from_args(Some(T), Some("00000000000000000000000000000000000000AB"), false));
        assert!(!trust_from_args(Some(T), None, true), "a silent run never trusts on its own");
        assert!(!trust_from_args(None, Some(T), false), "nothing to trust");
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
        read_driver_output("[SunshineVirtualDisplay] VIRTUAL_DISPLAY_RESTART_REQUIRED: x", &mut o);
        assert!(o.restart_required && o.warnings.is_empty());
        read_driver_output("WARNING: VIRTUAL_GAMEPAD_DRIVER_WARNING: consent", &mut o);
        assert_eq!(o.warnings.len(), 1);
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
