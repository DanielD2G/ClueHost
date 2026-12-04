//! Processes: which ones run a game (by folder or by package), and closing them politely
//! (`WM_CLOSE` to their windows) before terminating what is left.

use std::collections::HashSet;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows_sys::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub exe: PathBuf,
    /// The package family of a packaged (Store / Game Pass) process.
    pub family: Option<String>,
}

fn query(pid: u32) -> (Option<PathBuf>, Option<String>) {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return (None, None);
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let exe = (QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0)
            .then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])));
        let mut flen = 256u32;
        let mut fbuf = vec![0u16; flen as usize];
        let family = (GetPackageFamilyName(h, &mut flen, fbuf.as_mut_ptr()) == 0).then(|| {
            let end = fbuf.iter().position(|&c| c == 0).unwrap_or(flen as usize);
            String::from_utf16_lossy(&fbuf[..end])
        });
        CloseHandle(h);
        (exe, family)
    }
}

/// Every process this user can see, with its image path.
pub fn list() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            if e.th32ProcessID > 4 {
                let (exe, family) = query(e.th32ProcessID);
                if let Some(exe) = exe {
                    out.push(Proc { pid: e.th32ProcessID, parent: e.th32ParentProcessID, exe, family });
                }
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

fn norm(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned();
    s.trim_end_matches('\\').to_owned()
}

/// Whether `exe` sits under `dir`.
pub fn is_under(exe: &Path, dir: &Path) -> bool {
    let (e, d) = (norm(exe), norm(dir));
    !d.is_empty() && e.len() > d.len() && e.starts_with(&d) && e.as_bytes()[d.len()] == b'\\'
}

/// What identifies a game's processes.
#[derive(Debug, Clone, Default)]
pub struct Matcher {
    pub dirs: Vec<PathBuf>,
    /// A package family name (`Name_publisherhash`).
    pub family: Option<String>,
    /// Programs that live in the folder but are not the game (crash reporters, launchers…).
    pub ignore: Vec<String>,
}

impl Matcher {
    pub fn matches(&self, p: &Proc) -> bool {
        let file = p.exe.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
        if self.ignore.iter().any(|i| i.eq_ignore_ascii_case(&file)) {
            return false;
        }
        if let (Some(want), Some(have)) = (&self.family, &p.family) {
            if want.eq_ignore_ascii_case(have) {
                return true;
            }
        }
        self.dirs.iter().any(|d| is_under(&p.exe, d))
    }

    pub fn running(&self) -> Vec<Proc> {
        let me = std::process::id();
        list().into_iter().filter(|p| p.pid != me && self.matches(p)).collect()
    }
}

/// Programs that ship in game folders but never are the game.
pub const HELPERS: &[&str] = &[
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "crashreportclient.exe",
    "crashpad_handler.exe",
    "easyanticheat_setup.exe",
    "unins000.exe",
    "vc_redist.x64.exe",
    "dxsetup.exe",
];

struct EnumCtx {
    pids: HashSet<u32>,
    posted: usize,
}

unsafe extern "system" fn post_close(hwnd: HWND, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp as *mut EnumCtx);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if ctx.pids.contains(&pid) && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
        ctx.posted += 1;
    }
    1
}

/// Asks every top-level window of these processes to close; returns how many were asked.
pub fn post_close_windows(pids: &HashSet<u32>) -> usize {
    let mut ctx = EnumCtx { pids: pids.clone(), posted: 0 };
    unsafe {
        EnumWindows(Some(post_close), &mut ctx as *mut EnumCtx as LPARAM);
    }
    ctx.posted
}

pub fn terminate(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1) != 0;
        CloseHandle(h);
        ok
    }
}

/// Closes a game: `WM_CLOSE` to its windows, up to `grace` to exit, then terminates the rest.
/// Returns whether anything was still running at the end.
pub fn close_game(m: &Matcher, grace: Duration) -> bool {
    let first: HashSet<u32> = m.running().iter().map(|p| p.pid).collect();
    if first.is_empty() {
        return false;
    }
    post_close_windows(&first);
    let until = Instant::now() + grace;
    while Instant::now() < until {
        if m.running().is_empty() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    for p in m.running() {
        terminate(p.pid);
    }
    std::thread::sleep(Duration::from_millis(500));
    !m.running().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_containment() {
        let d = Path::new(r"D:\SteamLibrary\steamapps\common\The Witcher 3");
        assert!(is_under(Path::new(r"d:\steamlibrary\steamapps\common\the witcher 3\bin\x64\witcher3.exe"), d));
        assert!(is_under(Path::new(r"\\?\D:\SteamLibrary\steamapps\common\The Witcher 3\a.exe"), d));
        assert!(!is_under(Path::new(r"D:\SteamLibrary\steamapps\common\The Witcher 3 Extra\a.exe"), d));
        assert!(!is_under(Path::new(r"D:\x.exe"), Path::new("")));
    }

    #[test]
    fn matcher_uses_family_folder_and_ignore_list() {
        let m = Matcher {
            dirs: vec![PathBuf::from(r"C:\Games\G")],
            family: Some("Pub.Game_abc".into()),
            ignore: vec!["CrashReportClient.exe".into()],
        };
        let p = |exe: &str, family: Option<&str>| Proc { pid: 1, parent: 0, exe: exe.into(), family: family.map(String::from) };
        assert!(m.matches(&p(r"C:\Games\G\g.exe", None)));
        assert!(m.matches(&p(r"C:\Elsewhere\g.exe", Some("pub.game_ABC"))));
        assert!(!m.matches(&p(r"C:\Games\G\CrashReportClient.exe", None)));
        assert!(!m.matches(&p(r"C:\Other\x.exe", None)));
    }

    #[test]
    fn lists_this_process() {
        let me = std::process::id();
        assert!(list().iter().any(|p| p.pid == me));
    }
}
