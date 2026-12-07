//! Update now for a Mac's app bundle: the release's disk image is mounted, its `Nightjar.app` is
//! copied into a hidden folder beside the installed bundle and checked (`prepare`, on the
//! download's thread, as it takes seconds), then the two are swapped by renames and the new one
//! is opened (`install`).
//!
//! A copy is such a bundle only where this user can replace it (`copy`). One that macOS runs from
//! somewhere else (App Translocation, for a download that was never moved by hand), one on a
//! mounted disk image, one in a folder this user cannot write to and one that belongs to another
//! user keep the link to the release page.
//!
//! The release is ad-hoc signed and not notarized, so no certificate vouches for it: the size and
//! SHA-256 from GitHub's release answer do (self_update.rs), as for the AppImage. `codesign
//! --verify` only says that the copied bundle is whole. Nightjar downloads the image itself, so it
//! carries no quarantine flag and macOS asks nothing before the new version's first start.
//!
//! The old bundle stays in the hidden folder, as Nightjar is still running from it. A later
//! launch removes the folder (`remove_stale`), as it does one whose copy was never used: the
//! update was cancelled or refused just as the copy was done. It also unmounts the image of a
//! Nightjar that ended while it was mounted (`unmounted`).

use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

use super::CopyKind;
#[cfg(target_os = "macos")]
use super::{Asset, Failure};

/// CFBundleIdentifier, as package-macos.py writes it.
#[cfg(any(target_os = "macos", test))]
const BUNDLE_ID: &str = "io.github.ramazankara.nightjar.macos";
/// The bundle in the disk image (package-macos-universal.py).
#[cfg(any(target_os = "macos", test))]
const IMAGE_APP: &str = "Nightjar.app";
/// How long `open` gets to say that the new version does not start. It ends as soon as macOS has
/// started the app; after this long it is taken to be on its way.
#[cfg(target_os = "macos")]
const OPEN_WATCH: Duration = Duration::from_secs(10);
/// How long one of the system's tools gets. Each takes a second or two here; one that never ends
/// (hdiutil did once, making a test's image) must not keep the update waiting for ever.
#[cfg(target_os = "macos")]
const TOOL_PATIENCE: Duration = Duration::from_secs(60);

/// The release's one disk image, for both architectures.
pub(super) fn asset(version: &str) -> String {
    format!("nightjar-desktop-{version}-macos-universal.dmg")
}

/// The version in a disk image's name: the bundle inside has to be that one.
#[cfg(any(target_os = "macos", test))]
fn asset_version(name: &str) -> Option<&str> {
    name.strip_prefix("nightjar-desktop-")?.strip_suffix("-macos-universal.dmg")
}

/// A bundle to replace only when this program is `<name>.app/Contents/MacOS/<program>` and
/// `replaceable` says this user can swap that bundle. Every other Mac copy keeps the link.
pub(super) fn copy(exe: &Path, replaceable: impl Fn(&Path) -> bool) -> CopyKind {
    let exe = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
    match bundle_of(&exe) {
        Some(bundle) if !translocated(bundle) && replaceable(bundle) => CopyKind::MacApp(bundle.to_path_buf()),
        _ => CopyKind::Portable,
    }
}

fn bundle_of(exe: &Path) -> Option<&Path> {
    let bundle = exe.parent().filter(|folder| folder.ends_with("Contents/MacOS"))?.parent()?.parent()?;
    bundle.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("app")).then_some(bundle)
}

/// Gatekeeper runs a downloaded app that was never moved by hand from a read-only copy at a random
/// path: that path is not where the app is.
fn translocated(bundle: &Path) -> bool {
    bundle.components().any(|part| part.as_os_str() == "AppTranslocation")
}

/// Whether this user can swap `bundle` for another: its folder takes new entries (not a mounted
/// disk image; /Applications only for an administrator), and the bundle is this user's own, so
/// its files can be removed afterwards.
#[cfg(target_os = "macos")]
pub(super) fn replaceable(bundle: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;

    let Some(folder) = bundle.parent().and_then(|folder| std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()) else { return false };
    // SAFETY: a NUL-terminated path that outlives the call, and a call that takes nothing and cannot fail.
    let (writable, me) = unsafe { (libc::access(folder.as_ptr(), libc::W_OK) == 0, libc::geteuid()) };
    writable && std::fs::metadata(bundle).is_ok_and(|bundle| bundle.is_dir() && bundle.uid() == me)
}

/// Only a Mac has bundles to replace.
#[cfg(not(target_os = "macos"))]
pub(super) fn replaceable(_: &Path) -> bool {
    false
}

/// The hidden folder beside `bundle` that one download's update works in: on the bundle's
/// volume, so the swap is two renames, and named as the download, which `remove_stale` knows. In
/// it the new bundle is `new` and the replaced one `old`, without `.app`, so nothing lists a
/// second Nightjar.
#[cfg(target_os = "macos")]
fn work_dir(part: &Path, bundle: &Path) -> Option<std::path::PathBuf> {
    bundle.parent().zip(part.file_stem()).map(|(folder, name)| folder.join(name))
}

/// On the download's thread, once the disk image `part` is verified: copies its bundle beside
/// `bundle` and checks it. Afterwards the copy waits for `install`, or nothing of this attempt is
/// left, the image included.
#[cfg(target_os = "macos")]
pub(super) fn prepare(part: &Path, asset: &Asset, bundle: &Path, cancel: &AtomicBool) -> Result<(), Failure> {
    let prepared = match stage(part, &asset.name, bundle) {
        Ok(()) if cancel.load(Ordering::SeqCst) => Err(Failure::Cancelled),
        staged => staged.map_err(Failure::Apply),
    };
    if prepared.is_err() { discard(part, bundle); }
    prepared
}

#[cfg(target_os = "macos")]
fn stage(part: &Path, asset_name: &str, bundle: &Path) -> Result<(), String> {
    let version = asset_version(asset_name).ok_or_else(|| format!("{asset_name} is not Nightjar's disk image"))?;
    let work = work_dir(part, bundle).ok_or("no folder beside the app")?;
    std::fs::create_dir(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    // Mounted beside the download, in the user's own folder.
    extract(part, &part.with_extension("mount"), &work.join("new")).and_then(|()| check(&work.join("new"), version))
}

/// Removes what an attempt made: the image and the folder beside the bundle. Not that folder
/// while the old bundle is stuck in it, after a swap that could not be undone.
#[cfg(target_os = "macos")]
fn discard(part: &Path, bundle: &Path) {
    let _ = std::fs::remove_file(part);
    if let Some(work) = work_dir(part, bundle).filter(|work| work.exists() && !work.join("old").exists())
        && let Err(e) = std::fs::remove_dir_all(&work) { eprintln!("nightjar: update: leftover {}: {e}", work.display()); }
}

/// Puts the bundle `prepare` made of the download `part` in `bundle`'s place and opens it. Ok
/// means the new version is starting and this one should exit. A swap that fails leaves `bundle`
/// as it was.
#[cfg(target_os = "macos")]
pub(super) fn install(part: &Path, bundle: &Path) -> Result<(), Failure> {
    let swapped = work_dir(part, bundle).ok_or_else(|| "no folder beside the app".to_owned()).and_then(|work| swap(&work.join("new"), bundle, &work.join("old")));
    // The image goes either way; after a failure the copy does too.
    discard(part, bundle);
    swapped.map_err(Failure::Apply)?;
    // `open`, not the program itself: the new version starts as an app of its own and not as this
    // one's child. -n because this one, which is still running, is the same app to macOS.
    let mut arguments = vec!["-n".to_owned(), bundle.to_string_lossy().into_owned(), "--args".to_owned()];
    arguments.extend(super::restart_arguments());
    super::start_watched(Path::new("/usr/bin/open"), &arguments, OPEN_WATCH, || false).map_err(Failure::Restart)
}

/// Whether nothing is mounted at `folder`, one of this user's leftovers, so that it can be judged
/// and removed as any other. A disk image is still mounted there when its Nightjar ended in the
/// seconds between mounting and unmounting it (it was quit, stopped or crashed during an update):
/// nothing else unmounts it before the Mac restarts, and it is unmounted here. One whose Nightjar
/// is still running is in use and stays.
#[cfg(target_os = "macos")]
pub(super) fn unmounted(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    let device = |path: &Path| std::fs::metadata(path).map(|data| data.dev()).ok();
    if folder.parent().is_none_or(|parent| device(folder) == device(parent)) { return true; }
    if maker(folder).is_none_or(running) { return false; }
    run(Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(folder)).map_err(|e| eprintln!("nightjar: update: leftover {}: {e}", folder.display())).is_ok()
}

/// The process that named `folder`: a download and what is made of it are `<prefix><pid>-<count>`.
/// None for a name that is not one of those, which is nothing of ours to unmount.
#[cfg(target_os = "macos")]
fn maker(folder: &Path) -> Option<libc::pid_t> {
    folder.file_name()?.to_str()?.strip_prefix(super::PART_PREFIX)?.split('-').next()?.parse().ok().filter(|pid| *pid > 0)
}

#[cfg(target_os = "macos")]
fn running(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 sends nothing: it only asks whether the process is there.
    let answered = unsafe { libc::kill(pid, 0) } == 0;
    // There, and another user's.
    answered || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Copies the image's bundle to `new`. The image is mounted at `mount`, where Finder does not show
/// it, and unmounted again whatever came of the copy.
#[cfg(target_os = "macos")]
fn extract(image: &Path, mount: &Path, new: &Path) -> Result<(), String> {
    std::fs::create_dir(mount).map_err(|e| format!("{}: {e}", mount.display()))?;
    let attached = run(Command::new("/usr/bin/hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(mount).arg(image));
    let copied = attached.and_then(|()| {
        let copied = run(Command::new("/usr/bin/ditto").arg(mount.join(IMAGE_APP)).arg(new));
        let detach = |force: &[&str]| run(Command::new("/usr/bin/hdiutil").arg("detach").args(force).arg(mount));
        if let Err(e) = detach(&[]).or_else(|_| detach(&["-force"])) { eprintln!("nightjar: update: the disk image stays mounted: {e}"); }
        copied
    });
    let _ = std::fs::remove_dir(mount);
    copied
}

/// Whether the copied bundle is Nightjar, the version the release named, and whole. Its seal is
/// ad hoc: it says that nothing in the bundle changed since it was signed, not who signed it.
#[cfg(target_os = "macos")]
fn check(new: &Path, version: &str) -> Result<(), String> {
    let plist = new.join("Contents/Info.plist");
    let read = |key: &str| finish(Command::new("/usr/bin/plutil").args(["-extract", key, "raw", "-o", "-"]).arg(&plist).stdout(Stdio::piped()), TOOL_PATIENCE);
    let (id, found) = (read("CFBundleIdentifier")?, read("CFBundleShortVersionString")?);
    if id != BUNDLE_ID || found != version {
        return Err(format!("the disk image holds {id} {found}, not Nightjar {version}"));
    }
    run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(new))
}

/// Runs one of the system's tools to its end, whatever it prints.
#[cfg(target_os = "macos")]
fn run(command: &mut Command) -> Result<(), String> {
    finish(command.stdout(Stdio::null()), TOOL_PATIENCE).map(drop)
}

/// Runs one of the system's tools to its end, or stops it after `patience`, and returns what it
/// printed, which has to be little: nothing reads it while the tool runs. A failure is the last
/// line of its errors: on macOS 27 hdiutil first warns that `diskutil image` replaces it, which
/// macOS 13 does not have.
#[cfg(target_os = "macos")]
fn finish(command: &mut Command, patience: Duration) -> Result<String, String> {
    use std::io::Read;

    let name = Path::new(command.get_program()).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut child = command.stdin(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{name}: {e}"))?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < patience => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name}: no answer in {} s", patience.as_secs()));
            }
            Err(e) => return Err(format!("{name}: {e}")),
        }
    };
    let (mut printed, mut errors) = (String::new(), String::new());
    if let Some(pipe) = child.stdout.as_mut() { let _ = pipe.read_to_string(&mut printed); }
    if let Some(pipe) = child.stderr.as_mut() { let _ = pipe.read_to_string(&mut errors); }
    if status.success() {
        return Ok(printed.trim().to_owned());
    }
    let why = errors.lines().map(str::trim).rfind(|line| !line.is_empty()).map_or_else(|| status.to_string(), str::to_owned);
    Err(if why.starts_with(&name) { why } else { format!("{name}: {why}") })
}

/// Puts `new` in `bundle`'s place and leaves the bundle that was there at `old`. A failure leaves
/// `bundle` as it was.
#[cfg(any(target_os = "macos", test))]
fn swap(new: &Path, bundle: &Path, old: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", bundle.display());
    std::fs::rename(bundle, old).map_err(failed)?;
    std::fs::rename(new, bundle).map_err(|e| {
        // Back where it was: Nightjar is running from it.
        if let Err(back) = std::fs::rename(old, bundle) { eprintln!("nightjar: update: {} is left at {}: {back}", bundle.display(), old.display()); }
        failed(e)
    })
}

#[cfg(test)]
mod tests;
