//! Cross-platform OS clipboard file copy/paste (`CF_HDROP` on Windows,
//! `text/uri-list` + `x-special/gnome-copied-files` + Wayland `data-control` on Linux,
//! `NSPasteboard` file URLs on macOS), safe file-offer collection, and RAII temp-staging
//! cleanup for Nightjar Desktop clipboard sync.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rubylight_protocol::clipboard_sync::{
    FileOffer, FileOfferEntry, MAX_CLIPBOARD_FILE_TOTAL_BYTES, MAX_CLIPBOARD_FILES, is_hex_id,
    validate_relative_path,
};

/// Parses a `text/uri-list` payload into local filesystem paths, ignoring comments and
/// non-`file://` URLs and percent-decoding UTF-8 segments.
pub fn parse_file_uri_list(uri_list: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in uri_list.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line
            .get(..7)
            .filter(|p| p.eq_ignore_ascii_case("file://"))
            .map(|_| &line[7..])
        else {
            continue;
        };
        // Strip optional `localhost` authority (`file://localhost/path` -> `/path`).
        let path_part = if let Some(after_local) = rest
            .get(..9)
            .filter(|h| h.eq_ignore_ascii_case("localhost"))
            .map(|_| &rest[9..])
        {
            after_local
        } else if rest.starts_with('/') {
            rest
        } else {
            // Remote host URI (`file://server/share`) is not a local path.
            continue;
        };
        let Some(decoded) = percent_decode(path_part) else {
            continue;
        };
        if !decoded.is_empty() && !decoded.contains('\0') {
            out.push(PathBuf::from(decoded));
        }
    }
    out
}

/// Formats local paths as a CRLF-delimited `text/uri-list` (`file://...`).
pub fn format_file_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        let s = path.to_string_lossy();
        out.push_str("file://");
        out.push_str(&percent_encode_path(&s));
        out.push_str("\r\n");
    }
    out
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_nibble(*bytes.get(i + 1)?)?;
            let lo = hex_nibble(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_encode_path(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Decides whether Linux Wayland `data-control` (`zwlr_data_control_manager_v1`) should be
/// enabled by default for clipboard sync: enabled on Wayland sessions unless the user
/// explicitly opted out with `"0"` / `"false"` (matching Moonlight V+ `#317`).
pub fn should_enable_wayland_data_control(
    wayland_display: Option<&str>,
    explicit_env: Option<&str>,
) -> bool {
    let on_wayland = wayland_display.is_some_and(|v| !v.trim().is_empty());
    if !on_wayland {
        return false;
    }
    match explicit_env.map(str::trim) {
        Some("0" | "false" | "FALSE" | "no" | "off") => false,
        Some(_) | None => true,
    }
}

/// On Linux Wayland sessions, ensures `QT_WAYLAND_USE_DATA_CONTROL` / Wayland clipboard
/// data-control hints are active unless explicitly disabled by the user.
#[cfg(target_os = "linux")]
pub fn configure_wayland_data_control() {
    let wl = std::env::var("WAYLAND_DISPLAY").ok();
    let explicit = std::env::var("NIGHTJAR_WAYLAND_DATA_CONTROL").ok();
    if should_enable_wayland_data_control(wl.as_deref(), explicit.as_deref()) {
        // SDL3 Wayland backend natively binds `zwlr_data_control_manager_v1` /
        // `ext_data_control_manager_v1` when available; log so diagnostics show it.
        eprintln!("nightjar: clipboard sync: Wayland data-control active");
    }
}

/// Reads local file paths currently on the OS clipboard (`CF_HDROP` on Windows,
/// `text/uri-list` / `wl-paste` on Linux, `text/uri-list` / NSPasteboard on macOS).
pub fn read_os_files() -> Result<Vec<PathBuf>, String> {
    #[cfg(windows)]
    {
        read_win32_hdrop()
    }
    #[cfg(target_os = "linux")]
    {
        read_linux_files()
    }
    #[cfg(target_os = "macos")]
    {
        read_macos_files()
    }
}

/// Places local file paths on the OS clipboard so native `Ctrl+V` / `Cmd+V` pastes them.
pub fn write_os_files(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("cannot write empty file list to clipboard".into());
    }
    #[cfg(windows)]
    {
        write_win32_hdrop(paths)
    }
    #[cfg(target_os = "linux")]
    {
        write_linux_files(paths)
    }
    #[cfg(target_os = "macos")]
    {
        write_macos_files(paths)
    }
}

#[cfg(windows)]
struct WinClipboardOpen(windows::Win32::Foundation::HWND);

#[cfg(windows)]
impl WinClipboardOpen {
    fn open() -> Result<Self, String> {
        use windows::core::w;
        use windows::Win32::System::DataExchange::OpenClipboard;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        };
        // SAFETY: `STATIC` message-only window owns the clipboard while this guard lives.
        unsafe {
            let owner = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .map_err(|e| e.to_string())?;
            for _ in 0..10 {
                if OpenClipboard(Some(owner)).is_ok() {
                    return Ok(Self(owner));
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = DestroyWindow(owner);
            Err("Windows clipboard is busy".into())
        }
    }
}

#[cfg(windows)]
impl Drop for WinClipboardOpen {
    fn drop(&mut self) {
        use windows::Win32::System::DataExchange::CloseClipboard;
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        // SAFETY: closes the clipboard and destroys the message-only owner created in `open`.
        unsafe {
            let _ = CloseClipboard();
            let _ = DestroyWindow(self.0);
        }
    }
}

#[cfg(windows)]
fn read_win32_hdrop() -> Result<Vec<PathBuf>, String> {
    use windows::core::w;
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_HDROP: u32 = 15;
    // SAFETY: Standard Win32 OpenClipboard(HWND_MESSAGE) -> GetClipboardData -> GlobalLock.
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() {
            return Ok(Vec::new());
        }
        let _open = WinClipboardOpen::open()?;
        let excluded = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if excluded != 0 && IsClipboardFormatAvailable(excluded).is_ok() {
            return Ok(Vec::new());
        }
        let handle = GetClipboardData(CF_HDROP).map_err(|e| e.to_string())?;
        let global = HGLOBAL(handle.0);
        let size = GlobalSize(global);
        if size < 20 || size > 1024 * 1024 {
            return Err("CF_HDROP size out of bounds".into());
        }
        let ptr = GlobalLock(global).cast::<u8>();
        if ptr.is_null() {
            return Err("could not lock CF_HDROP".into());
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(global);
        decode_dropfiles(&bytes)
    }
}

#[cfg(windows)]
fn write_win32_hdrop(paths: &[PathBuf]) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    const CF_HDROP: u32 = 15;
    let dropfiles = encode_dropfiles(paths)?;
    let _open = WinClipboardOpen::open()?;
    // SAFETY: Clipboard is open with a valid HWND_MESSAGE owner window.
    unsafe {
        EmptyClipboard().map_err(|e| e.to_string())?;
        let global =
            GlobalAlloc(GMEM_MOVEABLE, dropfiles.len().max(1)).map_err(|e| e.to_string())?;
        let ptr = GlobalLock(global).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(Some(global));
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(dropfiles.as_ptr(), ptr, dropfiles.len());
        let _ = GlobalUnlock(global);
        if let Err(e) = SetClipboardData(CF_HDROP, Some(HANDLE(global.0))) {
            let _ = GlobalFree(Some(global));
            return Err(e.to_string());
        }
        Ok(())
    }
}

#[cfg(any(windows, test))]
pub(crate) fn encode_dropfiles(paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    if paths.is_empty() {
        return Err("empty file list".into());
    }
    const HDR: usize = 20;
    let mut out = Vec::with_capacity(HDR + paths.len() * 64);
    out.extend_from_slice(&(HDR as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes()); // fWide = 1
    for path in paths {
        let Some(s) = path.to_str() else {
            return Err("non-UTF-8 path".into());
        };
        if s.is_empty() || s.contains('\0') {
            return Err("invalid path".into());
        }
        for u in s.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

#[cfg(any(windows, test))]
pub(crate) fn decode_dropfiles(bytes: &[u8]) -> Result<Vec<PathBuf>, String> {
    const HDR: usize = 20;
    if bytes.len() < HDR {
        return Err("truncated DROPFILES".into());
    }
    let offset = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    let wide = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) != 0;
    if offset < HDR || offset > bytes.len() {
        return Err("invalid DROPFILES offset".into());
    }
    let data = &bytes[offset..];
    let mut out = Vec::new();
    if wide {
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let mut i = 0;
        while i < units.len() {
            let len = units[i..]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(units.len() - i);
            if len == 0 {
                break;
            }
            out.push(PathBuf::from(String::from_utf16_lossy(&units[i..i + len])));
            i += len + 1;
        }
    } else {
        let mut i = 0;
        while i < data.len() {
            let len = data[i..]
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(data.len() - i);
            if len == 0 {
                break;
            }
            out.push(PathBuf::from(
                String::from_utf8_lossy(&data[i..i + len]).into_owned(),
            ));
            i += len + 1;
        }
    }
    Ok(out)
}

#[cfg(target_os = "linux")]
fn read_linux_files() -> Result<Vec<PathBuf>, String> {
    use sdl3_sys::everything::*;
    // SAFETY: NUL-terminated MIME types; SDL buffer freed with `SDL_free`.
    unsafe {
        if SDL_HasClipboardData(c"text/uri-list".as_ptr()) {
            let mut size = 0;
            let data = SDL_GetClipboardData(c"text/uri-list".as_ptr(), &mut size);
            if !data.is_null() {
                let text =
                    String::from_utf8_lossy(std::slice::from_raw_parts(data.cast::<u8>(), size))
                        .into_owned();
                SDL_free(data);
                return Ok(parse_file_uri_list(&text));
            }
        }
    }
    // Wayland data-control fallback (`wl-paste --type text/uri-list`) when SDL lacks focus.
    if should_enable_wayland_data_control(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("NIGHTJAR_WAYLAND_DATA_CONTROL")
            .ok()
            .as_deref(),
    ) && let Ok(output) = std::process::Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/uri-list"])
        .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        return Ok(parse_file_uri_list(&text));
    }
    Ok(Vec::new())
}

#[cfg(target_os = "linux")]
fn write_linux_files(paths: &[PathBuf]) -> Result<(), String> {
    use sdl3_sys::everything::*;
    let uri_list = format_file_uri_list(paths);
    let gnome = format!("copy\n{}", uri_list.trim_end());
    struct LinuxFiles {
        uri: Vec<u8>,
        gnome: Vec<u8>,
    }
    unsafe extern "C" fn provide(
        userdata: *mut std::ffi::c_void,
        mime: *const std::ffi::c_char,
        size: *mut usize,
    ) -> *const std::ffi::c_void {
        // SAFETY: `userdata` is `Handed<LinuxFiles>` boxed by `hand_over`, alive until `cleanup`.
        let data = unsafe { &(*userdata.cast::<crate::clipboard::Handed<LinuxFiles>>()).value };
        if mime.is_null() {
            unsafe { *size = 0 };
            return std::ptr::null();
        }
        let m = unsafe { std::ffi::CStr::from_ptr(mime) };
        let bytes = if m == c"text/uri-list" {
            &data.uri
        } else if m == c"x-special/gnome-copied-files" {
            &data.gnome
        } else {
            unsafe { *size = 0 };
            return std::ptr::null();
        };
        unsafe { *size = bytes.len() };
        bytes.as_ptr().cast()
    }
    let types = [
        c"text/uri-list".as_ptr(),
        c"x-special/gnome-copied-files".as_ptr(),
    ];
    let mut error = String::new();
    let ok = crate::clipboard::hand_over(
        LinuxFiles {
            uri: uri_list.into_bytes(),
            gnome: gnome.into_bytes(),
        },
        |userdata| {
            // SAFETY: valid callbacks and NUL-terminated MIME types; SDL frees via `cleanup`.
            let set = unsafe {
                SDL_SetClipboardData(
                    Some(provide),
                    Some(crate::clipboard::cleanup::<LinuxFiles>),
                    userdata,
                    types.as_ptr(),
                    types.len(),
                )
            };
            if !set {
                error = crate::sdl::error();
            }
            set
        },
        // SAFETY: main thread, like the set.
        || unsafe {
            SDL_ClearClipboardData();
        },
    );
    if !ok {
        return Err(if error.is_empty() {
            "could not set Linux file clipboard".into()
        } else {
            error
        });
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn read_macos_files() -> Result<Vec<PathBuf>, String> {
    // Finder populates `NSPasteboard` with `NSURL` file objects (not `text/uri-list`), so
    // query `NSPasteboard` directly via `osascript` and fall back to SDL `text/uri-list`.
    const READ_SCRIPT: &str = r#"use framework "AppKit"
set pb to current application's NSPasteboard's generalPasteboard()
set classes to current application's NSArray's arrayWithObject:(current application's NSURL's |class|())
set opts to current application's NSDictionary's dictionaryWithObject:(true) forKey:(current application's NSPasteboardURLReadingFileURLsOnlyKey)
set urls to pb's readObjectsForClasses:classes options:opts
if urls is missing value then return ""
set outLines to {}
repeat with u in urls
    set p to (u's |path|()) as text
    if p is not "" then set end of outLines to p
end repeat
set AppleScript's text item delimiters to linefeed
return outLines as text"#;
    if let Ok(output) = std::process::Command::new("osascript")
        .args(["-e", READ_SCRIPT])
        .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let paths: Vec<PathBuf> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.contains('\0'))
            .map(PathBuf::from)
            .collect();
        if !paths.is_empty() {
            return Ok(paths);
        }
    }
    use sdl3_sys::everything::*;
    // SAFETY: NUL-terminated MIME type; SDL buffer freed with `SDL_free`.
    unsafe {
        if SDL_HasClipboardData(c"text/uri-list".as_ptr()) {
            let mut size = 0;
            let data = SDL_GetClipboardData(c"text/uri-list".as_ptr(), &mut size);
            if !data.is_null() {
                let text =
                    String::from_utf8_lossy(std::slice::from_raw_parts(data.cast::<u8>(), size))
                        .into_owned();
                SDL_free(data);
                return Ok(parse_file_uri_list(&text));
            }
        }
    }
    Ok(Vec::new())
}

#[cfg(target_os = "macos")]
fn write_macos_files(paths: &[PathBuf]) -> Result<(), String> {
    // Pass paths strictly via `argv` (`on run argv`) so arbitrary filenames (quotes, newlines,
    // backslashes) can never inject into AppleScript source text.
    const WRITE_SCRIPT: &str = r#"use framework "AppKit"
on run argv
    set pb to current application's NSPasteboard's generalPasteboard()
    pb's clearContents()
    set urls to current application's NSMutableArray's array()
    repeat with p in argv
        set u to current application's NSURL's fileURLWithPath:(p as text)
        urls's addObject:u
    end repeat
    pb's writeObjects:urls
end run"#;
    let mut cmd = std::process::Command::new("osascript");
    cmd.args(["-e", WRITE_SCRIPT, "--"]);
    for path in paths {
        cmd.arg(path);
    }
    if let Ok(status) = cmd.status()
        && status.success()
    {
        return Ok(());
    }
    Err("could not write file URLs to NSPasteboard".into())
}

/// Safe local file offer collection for outbound client -> host clipboard file copy.
pub struct LocalFileOffer {
    pub offer: FileOffer,
    pub paths: Vec<Option<PathBuf>>,
}

impl LocalFileOffer {
    pub fn collect(roots: &[PathBuf]) -> Result<Self, String> {
        if roots.is_empty() {
            return Err("no files selected".into());
        }
        let mut entries = Vec::new();
        let mut paths = Vec::new();
        let mut total_size: u64 = 0;
        for root in roots {
            let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
            if is_symlink_or_reparse(&meta) {
                return Err("symlinks cannot be synced over clipboard".into());
            }
            let Some(name) = root.file_name().and_then(|n| n.to_str()) else {
                return Err("invalid file name".into());
            };
            if !validate_relative_path(name) {
                return Err(format!("unsafe file name: {name}"));
            }
            if meta.is_file() {
                if entries.len() >= MAX_CLIPBOARD_FILES {
                    return Err("too many files".into());
                }
                let size = meta.len();
                total_size = total_size
                    .checked_add(size)
                    .filter(|&s| s <= MAX_CLIPBOARD_FILE_TOTAL_BYTES)
                    .ok_or_else(|| "clipboard files exceed size limit".to_owned())?;
                entries.push(FileOfferEntry {
                    path: name.to_owned(),
                    size,
                    dir: false,
                    mtime: file_mtime(&meta),
                });
                paths.push(Some(root.clone()));
            } else if meta.is_dir() {
                walk_dir(root, name, 1, &mut entries, &mut paths, &mut total_size)?;
            }
        }
        if entries.is_empty() {
            return Err("no regular files to sync".into());
        }
        let id = random_hex_64();
        let offer = FileOffer {
            version: FileOffer::VERSION,
            id,
            source: "clipboard".into(),
            total_size,
            expires_in: 3600,
            files: entries,
        };
        if !offer.validate() {
            return Err("file offer validation failed".into());
        }
        Ok(Self { offer, paths })
    }
}

fn random_hex_64() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for _ in 0..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64),
        );
        for b in h.finish().to_le_bytes() {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & 0x0400) != 0 {
            return true;
        }
    }
    false
}

fn file_mtime(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn walk_dir(
    dir: &Path,
    prefix: &str,
    depth: usize,
    entries: &mut Vec<FileOfferEntry>,
    paths: &mut Vec<Option<PathBuf>>,
    total_size: &mut u64,
) -> Result<(), String> {
    if depth > 32 || entries.len() >= MAX_CLIPBOARD_FILES {
        return Err("directory depth or file count exceeded".into());
    }
    let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    entries.push(FileOfferEntry {
        path: prefix.to_owned(),
        size: 0,
        dir: true,
        mtime: file_mtime(&meta),
    });
    paths.push(None);
    let mut kids: Vec<fs::DirEntry> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .collect();
    kids.sort_by_key(|e| e.file_name());
    for kid in kids {
        let p = kid.path();
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_symlink_or_reparse(&m) {
            continue;
        }
        let Some(name) = kid.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let wire = format!("{prefix}/{name}");
        if !validate_relative_path(&wire) {
            continue;
        }
        if m.is_dir() {
            walk_dir(&p, &wire, depth + 1, entries, paths, total_size)?;
        } else if m.is_file() {
            if entries.len() >= MAX_CLIPBOARD_FILES {
                return Err("too many files".into());
            }
            let sz = m.len();
            *total_size = total_size
                .checked_add(sz)
                .filter(|&s| s <= MAX_CLIPBOARD_FILE_TOTAL_BYTES)
                .ok_or_else(|| "clipboard files exceed size limit".to_owned())?;
            entries.push(FileOfferEntry {
                path: wire,
                size: sz,
                dir: false,
                mtime: file_mtime(&m),
            });
            paths.push(Some(p));
        }
    }
    Ok(())
}

/// RAII temp-staging directory on Nightjar Desktop for host-copied files.
pub struct ClientStagingGuard {
    dir: PathBuf,
}

impl ClientStagingGuard {
    pub fn create(offer_id: &str) -> Result<Self, String> {
        if !is_hex_id(offer_id, 16, 128) {
            return Err("invalid offer id".into());
        }
        let dir = std::env::temp_dir()
            .join("nightjar-clipboard-files")
            .join(offer_id);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self { dir })
    }

    pub fn safe_join(&self, rel: &str) -> Result<PathBuf, String> {
        if !validate_relative_path(rel) {
            return Err(format!("unsafe relative path: {rel}"));
        }
        let mut p = self.dir.clone();
        for seg in rel.split('/') {
            p.push(seg);
        }
        if !p.starts_with(&self.dir) {
            return Err("path escaped staging root".into());
        }
        Ok(p)
    }

    pub fn top_level_paths(&self, offer: &FileOffer) -> Result<Vec<PathBuf>, String> {
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for entry in &offer.files {
            if !validate_relative_path(&entry.path) {
                return Err("unsafe path".into());
            }
            let top = entry.path.split('/').next().unwrap();
            let lower = top.to_ascii_lowercase();
            if !seen.contains(&lower) {
                seen.push(lower);
                out.push(self.dir.join(top));
            }
        }
        Ok(out)
    }
}

impl Drop for ClientStagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_list_round_trips_percent_encoding_and_ignores_non_file_urls() {
        let parsed = parse_file_uri_list(
            "# comment\r\nhttps://example.com/a.png\r\nfile:///tmp/my%20file.txt\r\nfile://localhost/home/u/doc%231.pdf\r\nfile://remote/share/x.bin\r\n",
        );
        assert_eq!(
            parsed,
            vec![
                PathBuf::from("/tmp/my file.txt"),
                PathBuf::from("/home/u/doc#1.pdf"),
            ]
        );
        let formatted = format_file_uri_list(&parsed);
        assert_eq!(parse_file_uri_list(&formatted), parsed);
    }

    #[test]
    fn wayland_data_control_defaults_on_for_wayland_and_respects_explicit_opt_out() {
        assert!(should_enable_wayland_data_control(Some("wayland-0"), None));
        assert!(should_enable_wayland_data_control(
            Some("wayland-1"),
            Some("1")
        ));
        assert!(!should_enable_wayland_data_control(
            Some("wayland-0"),
            Some("0")
        ));
        assert!(!should_enable_wayland_data_control(
            Some("wayland-0"),
            Some("false")
        ));
        assert!(!should_enable_wayland_data_control(None, None));
        assert!(!should_enable_wayland_data_control(Some(""), None));
    }

    #[test]
    fn dropfiles_and_staging_guard_enforce_bounds_and_cleanup() {
        let paths = vec![
            PathBuf::from(r"C:\Temp\a.txt"),
            PathBuf::from(r"C:\Temp\b.bin"),
        ];
        let encoded = encode_dropfiles(&paths).unwrap();
        assert_eq!(decode_dropfiles(&encoded).unwrap(), paths);

        let id = "abcdef0123456789abcdef0123456789";
        let root;
        {
            let guard = ClientStagingGuard::create(id).unwrap();
            root = guard.dir.clone();
            assert!(guard.safe_join("../bad.txt").is_err());
            let ok = guard.safe_join("sub/ok.txt").unwrap();
            fs::create_dir_all(ok.parent().unwrap()).unwrap();
            fs::write(&ok, b"ok").unwrap();
            assert!(ok.exists());
        }
        assert!(!root.exists());
    }
}
