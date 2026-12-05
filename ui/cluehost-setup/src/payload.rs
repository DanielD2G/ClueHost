//! The files an install puts in place: a zip embedded in the setup binary as a resource (or,
//! for tests, a folder or zip given with `--payload`). `--pack` makes that zip from a staged
//! folder and `--embed` adds it to a copy of the setup.
//!
//! The payload is added after the build, as an RCDATA resource, so packaging never recompiles
//! the setup: CI builds the Rust workspace beside the host and only packs here.
//!
//! The payload never carries `config\`: settings and paired devices belong to the PC, and an
//! update leaves them alone.

use crate::logln;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, FindResourceW, LoadLibraryExW, LoadResource, LockResource,
    SizeofResource, UpdateResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
};
use windows_sys::core::PCWSTR;

/// MAKEINTRESOURCE(RT_RCDATA): raw data.
const RT_RCDATA: PCWSTR = 10 as PCWSTR;

/// The name of the RCDATA resource that holds the payload zip.
const RESOURCE_NAME: &str = "CLUEHOST_PAYLOAD";

/// The payload `--embed` added to this binary; empty for the uninstaller and a development build.
fn embedded() -> &'static [u8] {
    static EMBEDDED: OnceLock<&'static [u8]> = OnceLock::new();
    // A null module is this executable; its resources stay mapped while it runs.
    EMBEDDED.get_or_init(|| unsafe { resource(std::ptr::null_mut()) }.unwrap_or_default())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The payload resource of `module`, if it has one. The bytes live as long as the module.
unsafe fn resource(module: HMODULE) -> Option<&'static [u8]> {
    let name = wide(RESOURCE_NAME);
    let info = FindResourceW(module, name.as_ptr(), RT_RCDATA);
    if info.is_null() {
        return None;
    }
    let size = SizeofResource(module, info) as usize;
    let data = LoadResource(module, info);
    if data.is_null() || size == 0 {
        return None;
    }
    let ptr = LockResource(data) as *const u8;
    (!ptr.is_null()).then(|| std::slice::from_raw_parts(ptr, size))
}

/// Adds `zip` to the executable `exe` as its payload resource (replacing one it already has).
/// Returns the payload's size.
pub fn embed(zip: &Path, exe: &Path) -> io::Result<u64> {
    let data = fs::read(zip)?;
    zip::ZipArchive::new(Cursor::new(&data)).map_err(|e| io::Error::other(format!("{}: {e}", zip.display())))?;
    let size = u32::try_from(data.len()).map_err(|_| io::Error::other("the payload is over 4 GB"))?;
    let path = wide(&exe.to_string_lossy());
    let name = wide(RESOURCE_NAME);
    unsafe {
        let update = BeginUpdateResourceW(path.as_ptr(), 0);
        if update.is_null() {
            return Err(io::Error::last_os_error());
        }
        // Language neutral, as FindResourceW looks it up.
        if UpdateResourceW(update, RT_RCDATA, name.as_ptr(), 0, data.as_ptr().cast(), size) == 0 {
            let err = io::Error::last_os_error();
            EndUpdateResourceW(update, 1);
            return Err(err);
        }
        if EndUpdateResourceW(update, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(data.len() as u64)
}

/// The payload resource of another executable, read without running it: how a build checks the
/// setup it made. Returns the number of files and the zip's size.
pub fn inspect(exe: &Path) -> io::Result<(usize, u64)> {
    let path = wide(&exe.to_string_lossy());
    unsafe {
        let module = LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        if module.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = match resource(module) {
            Some(bytes) => zip::ZipArchive::new(Cursor::new(bytes))
                .map(|z| (z.len(), bytes.len() as u64))
                .map_err(io::Error::other),
            None => Err(io::Error::other(format!("{} has no payload", exe.display()))),
        };
        FreeLibrary(module);
        result
    }
}

/// The list of files the last install wrote, relative to the install folder.
pub const MANIFEST: &str = "install-manifest.txt";

#[derive(Debug, Clone)]
pub enum Source {
    Embedded,
    Zip(PathBuf),
    Dir(PathBuf),
}

impl Source {
    /// `--payload` if given, else the embedded zip if there is one.
    pub fn pick(arg: Option<&Path>) -> Option<Source> {
        match arg {
            Some(p) if p.is_dir() => Some(Source::Dir(p.to_path_buf())),
            Some(p) => Some(Source::Zip(p.to_path_buf())),
            None if !embedded().is_empty() => Some(Source::Embedded),
            None => None,
        }
    }

    /// One file of the payload (`rel` with `/` or `\`), without extracting the rest.
    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        let wanted = rel.replace('/', "\\").to_ascii_lowercase();
        let from_zip = |zip: &mut zip::ZipArchive<Box<dyn ReadSeek>>| -> Option<Vec<u8>> {
            let name = zip
                .file_names()
                .find(|n| n.replace('/', "\\").to_ascii_lowercase() == wanted)?
                .to_string();
            let mut entry = zip.by_name(&name).ok()?;
            let mut out = Vec::new();
            entry.read_to_end(&mut out).ok()?;
            Some(out)
        };
        match self {
            Source::Embedded => {
                let reader: Box<dyn ReadSeek> = Box::new(Cursor::new(embedded()));
                from_zip(&mut zip::ZipArchive::new(reader).ok()?)
            }
            Source::Zip(p) => {
                let reader: Box<dyn ReadSeek> = Box::new(File::open(p).ok()?);
                from_zip(&mut zip::ZipArchive::new(reader).ok()?)
            }
            Source::Dir(p) => fs::read(p.join(&wanted)).ok(),
        }
    }

    /// Writes every file under `dest`. `progress(done, total)` counts bytes. Returns the
    /// relative paths written (with `\`).
    pub fn extract(&self, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> io::Result<Vec<String>> {
        match self {
            Source::Embedded => extract_zip(Cursor::new(embedded()), dest, progress),
            Source::Zip(p) => extract_zip(File::open(p)?, dest, progress),
            Source::Dir(p) => copy_dir(p, dest, progress),
        }
    }
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// A payload path that can't climb out of the install folder, with Windows separators.
fn safe_relative(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|p| *p == ".." || *p == "." || p.contains(':')) {
        return None;
    }
    if parts[0].eq_ignore_ascii_case("config") {
        return None; // never shipped, never overwritten
    }
    Some(parts.join("\\"))
}

/// Writes `data` at `path`. A file that is still locked (a process we couldn't stop) is moved
/// aside and deleted at the next restart, and the new one takes its place.
fn write_file(path: &Path, data: &mut dyn Read) -> io::Result<u64> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = match File::create(path) {
        Ok(f) => f,
        Err(e) if path.exists() => {
            let aside = PathBuf::from(format!("{}.old", path.display()));
            logln!("{} is locked ({e}); moving it aside", path.display());
            let _ = fs::remove_file(&aside);
            fs::rename(path, &aside)?;
            crate::system::delete_on_reboot(&aside);
            File::create(path)?
        }
        Err(e) => return Err(e),
    };
    let n = io::copy(data, &mut file)?;
    file.flush()?;
    Ok(n)
}

fn extract_zip<R: Read + Seek>(reader: R, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> io::Result<Vec<String>> {
    let mut zip = zip::ZipArchive::new(reader).map_err(io::Error::other)?;
    let total: u64 = (0..zip.len())
        .filter_map(|i| zip.by_index_raw(i).ok().map(|f| f.size()))
        .sum();
    let mut done = 0;
    let mut written = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::other)?;
        if entry.is_dir() {
            continue;
        }
        let Some(rel) = safe_relative(entry.name()) else {
            logln!("skipping payload entry {}", entry.name());
            continue;
        };
        done += write_file(&dest.join(&rel), &mut entry)?;
        written.push(rel);
        progress(done, total);
    }
    Ok(written)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk(root, &path, out)?;
        } else {
            out.push(path.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    Ok(())
}

fn copy_dir(src: &Path, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    walk(src, src, &mut files)?;
    let total: u64 = files.iter().filter_map(|f| fs::metadata(src.join(f)).ok()).map(|m| m.len()).sum();
    let mut done = 0;
    let mut written = Vec::new();
    for f in files {
        let Some(rel) = safe_relative(&f.to_string_lossy()) else { continue };
        done += write_file(&dest.join(&rel), &mut File::open(src.join(&f))?)?;
        written.push(rel);
        progress(done, total);
    }
    Ok(written)
}

/// Zips the staged install folder `src` into `out` (deflate). `config\` is left out.
pub fn pack(src: &Path, out: &Path) -> io::Result<usize> {
    let mut files = Vec::new();
    walk(src, src, &mut files)?;
    files.sort();
    let mut zip = zip::ZipWriter::new(File::create(out)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut n = 0;
    for f in files {
        let Some(rel) = safe_relative(&f.to_string_lossy()) else { continue };
        zip.start_file(rel.replace('\\', "/"), options).map_err(io::Error::other)?;
        io::copy(&mut File::open(src.join(&f))?, &mut zip)?;
        n += 1;
    }
    zip.finish().map_err(io::Error::other)?;
    Ok(n)
}

/// The files the previous install wrote (empty when there is no manifest).
pub fn read_manifest(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(MANIFEST))
        .map(|s| s.lines().map(str::to_string).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

pub fn write_manifest(dir: &Path, files: &[String]) -> io::Result<()> {
    let mut text = files.join("\r\n");
    text.push_str("\r\n");
    fs::write(dir.join(MANIFEST), text)
}

/// What an install made by `tools/clue/install.sh` (or an older installer) left that this one
/// no longer ships: Vibepollo's service and PATH scripts, the Playnite plugin and launcher,
/// the legacy SudoVDA driver and the stand-alone diagnostics tools.
pub const LEGACY_LEFTOVERS: &[&str] = &[
    "scripts",
    "plugins",
    r"drivers\sudovda",
    r"tools\playnite-launcher.exe",
    r"tools\audio-info.exe",
    r"tools\dxgi-info.exe",
];

/// Removes files from the previous install that the new one doesn't have, then empty folders.
/// `config\` is never touched.
pub fn remove_stale(dir: &Path, previous: &[String], current: &[String], legacy: bool) {
    let keep: std::collections::HashSet<String> = current.iter().map(|s| s.to_ascii_lowercase()).collect();
    for rel in previous {
        if keep.contains(&rel.to_ascii_lowercase()) || safe_relative(rel).is_none() {
            continue;
        }
        let path = dir.join(rel);
        if fs::remove_file(&path).is_ok() {
            logln!("removed stale {rel}");
        }
    }
    if legacy {
        for rel in LEGACY_LEFTOVERS {
            let path = dir.join(rel);
            let removed = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
            if removed.is_ok() {
                logln!("removed legacy {rel}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cluehost-setup-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn relative_paths_stay_inside_and_skip_config() {
        assert_eq!(safe_relative("tools/sunshinesvc.exe").as_deref(), Some(r"tools\sunshinesvc.exe"));
        assert_eq!(safe_relative("../evil.exe"), None);
        assert_eq!(safe_relative("C:/Windows/x"), None);
        assert_eq!(safe_relative("config/sunshine.conf"), None);
        assert_eq!(safe_relative("Config\\apps.json"), None);
    }

    #[test]
    fn pack_then_extract_round_trips_and_keeps_config() {
        let src = tmp("src");
        fs::create_dir_all(src.join("tools")).unwrap();
        fs::create_dir_all(src.join("config")).unwrap();
        fs::write(src.join("sunshine.exe"), b"host").unwrap();
        fs::write(src.join("tools").join("sunshinesvc.exe"), b"svc").unwrap();
        fs::write(src.join("config").join("sunshine.conf"), b"from-payload").unwrap();
        let zip = tmp("zip").join("payload.zip");
        assert_eq!(pack(&src, &zip).unwrap(), 2, "config is not packed");

        let dest = tmp("dest");
        fs::create_dir_all(dest.join("config")).unwrap();
        fs::write(dest.join("config").join("sunshine.conf"), b"user").unwrap();
        let mut last = (0, 0);
        let files = Source::Zip(zip).extract(&dest, &mut |d, t| last = (d, t)).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(last, (7, 7), "host (4 bytes) + svc (3 bytes)");
        assert_eq!(fs::read(dest.join(r"tools\sunshinesvc.exe")).unwrap(), b"svc");
        assert_eq!(fs::read(dest.join(r"config\sunshine.conf")).unwrap(), b"user");
    }

    #[test]
    fn embed_adds_a_payload_another_build_can_read() {
        let src = tmp("embed-src");
        fs::write(src.join("sunshine.exe"), b"host").unwrap();
        fs::write(src.join("zlib1.dll"), b"zlib").unwrap();
        let dir = tmp("embed");
        let zip = dir.join("payload.zip");
        assert_eq!(pack(&src, &zip).unwrap(), 2);
        // Any PE file takes resources: a copy of this test binary stands in for the setup.
        let exe = dir.join("setup.exe");
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        assert!(inspect(&exe).is_err(), "no payload before --embed");
        let size = embed(&zip, &exe).unwrap();
        assert_eq!(size, fs::metadata(&zip).unwrap().len());
        assert_eq!(inspect(&exe).unwrap(), (2, size));
        // Embedding again replaces the payload instead of adding a second one.
        fs::write(src.join("extra.txt"), b"x").unwrap();
        pack(&src, &zip).unwrap();
        let size = embed(&zip, &exe).unwrap();
        assert_eq!(inspect(&exe).unwrap(), (3, size));
        // The copy, run, finds the payload in itself the way the installer does.
        let status = std::process::Command::new(&exe)
            .args(["--ignored", "--exact", "payload::tests::a_running_binary_reads_its_own_payload"])
            .env("CLUEHOST_TEST_EXPECT_PAYLOAD", "1")
            .status()
            .unwrap();
        assert!(status.success(), "the embedded copy could not read its own payload");
        // Only zips go in.
        let not_zip = dir.join("not.zip");
        fs::write(&not_zip, b"nope").unwrap();
        assert!(embed(&not_zip, &exe).is_err());
    }

    /// Run by `embed_adds_a_payload_another_build_can_read` inside a copy of this test binary
    /// that carries a payload.
    #[test]
    #[ignore]
    fn a_running_binary_reads_its_own_payload() {
        if std::env::var_os("CLUEHOST_TEST_EXPECT_PAYLOAD").is_none() {
            return;
        }
        assert!(!embedded().is_empty());
        let source = Source::pick(None).expect("the embedded payload");
        assert!(matches!(source, Source::Embedded));
        assert_eq!(source.read("sunshine.exe").as_deref(), Some(&b"host"[..]));
        let dest = tmp("embedded-extract");
        let files = source.extract(&dest, &mut |_, _| {}).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(fs::read(dest.join("zlib1.dll")).unwrap(), b"zlib");
    }

    #[test]
    fn stale_files_go_config_stays() {
        let dir = tmp("stale");
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::write(dir.join("old.dll"), b"x").unwrap();
        fs::write(dir.join("new.dll"), b"x").unwrap();
        fs::write(dir.join(r"scripts\install-service.bat"), b"x").unwrap();
        fs::write(dir.join(r"config\sunshine.conf"), b"x").unwrap();
        remove_stale(
            &dir,
            &["old.dll".into(), "new.dll".into(), r"config\sunshine.conf".into()],
            &["NEW.dll".into()],
            true,
        );
        assert!(!dir.join("old.dll").exists());
        assert!(dir.join("new.dll").exists());
        assert!(!dir.join("scripts").exists());
        assert!(dir.join(r"config\sunshine.conf").exists());
    }
}
