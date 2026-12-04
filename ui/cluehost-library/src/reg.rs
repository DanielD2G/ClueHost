//! Just enough of the registry: open a key, list subkeys, read string and DWORD values.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_SZ,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

/// Which registry view of HKLM\SOFTWARE to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Native,
    Wow32,
    Wow64,
}

pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

impl Key {
    pub fn open(hive: Hive, path: &str, view: View) -> Option<Key> {
        let root = match hive {
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
            Hive::CurrentUser => HKEY_CURRENT_USER,
        };
        let flags = KEY_READ
            | match view {
                View::Native => 0,
                View::Wow32 => KEY_WOW64_32KEY,
                View::Wow64 => KEY_WOW64_64KEY,
            };
        let mut out: HKEY = std::ptr::null_mut();
        let path = wide(path);
        let rc = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, flags, &mut out) };
        (rc == ERROR_SUCCESS).then_some(Key(out))
    }

    pub fn subkey(&self, name: &str) -> Option<Key> {
        let mut out: HKEY = std::ptr::null_mut();
        let name = wide(name);
        let rc = unsafe { RegOpenKeyExW(self.0, name.as_ptr(), 0, KEY_READ, &mut out) };
        (rc == ERROR_SUCCESS).then_some(Key(out))
    }

    pub fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut buf = vec![0u16; 512];
        for i in 0.. {
            let mut len = buf.len() as u32;
            let rc = unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    buf.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if rc != ERROR_SUCCESS {
                break;
            }
            out.push(OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned());
        }
        out
    }

    fn raw(&self, name: &str) -> Option<(u32, Vec<u8>)> {
        let name = wide(name);
        let mut kind = 0u32;
        let mut len = 0u32;
        let rc = unsafe {
            RegQueryValueExW(self.0, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut len)
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let mut data = vec![0u8; len as usize];
        let rc = unsafe {
            RegQueryValueExW(self.0, name.as_ptr(), std::ptr::null(), &mut kind, data.as_mut_ptr(), &mut len)
        };
        (rc == ERROR_SUCCESS).then(|| {
            data.truncate(len as usize);
            (kind, data)
        })
    }

    /// A REG_SZ / REG_EXPAND_SZ value (environment variables expanded), trimmed of its NUL.
    pub fn string(&self, name: &str) -> Option<String> {
        let (kind, data) = self.raw(name)?;
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return None;
        }
        let words: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
        let s = OsString::from_wide(&words[..end]).to_string_lossy().into_owned();
        Some(if kind == REG_EXPAND_SZ { expand_env(&s) } else { s })
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        let (kind, data) = self.raw(name)?;
        (kind == REG_DWORD && data.len() >= 4).then(|| u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
    }
}

/// `%VAR%` expansion from the process environment.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The machine's "Uninstall" entries (both registry views and the user's), as
/// (key name, key). Several stores register their games here.
pub fn uninstall_entries() -> Vec<(String, Key)> {
    const PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = Vec::new();
    for (hive, view) in [
        (Hive::LocalMachine, View::Wow32),
        (Hive::LocalMachine, View::Wow64),
        (Hive::CurrentUser, View::Native),
    ] {
        let Some(root) = Key::open(hive, PATH, view) else { continue };
        for name in root.subkeys() {
            if out.iter().any(|(n, _): &(String, Key)| n.eq_ignore_ascii_case(&name)) {
                continue;
            }
            if let Some(k) = root.subkey(&name) {
                out.push((name, k));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_variables_only() {
        std::env::set_var("CLUEHOST_TEST_VAR", "X");
        assert_eq!(expand_env("a%CLUEHOST_TEST_VAR%b"), "aXb");
        assert_eq!(expand_env("%NOPE_NOT_SET_123%\\x"), "%NOPE_NOT_SET_123%\\x");
        assert_eq!(expand_env("100%"), "100%");
    }

    #[test]
    fn reads_a_well_known_key() {
        let k = Key::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", View::Native).unwrap();
        assert!(k.string("ProductName").is_some_and(|s| s.contains("Windows")));
        assert!(Key::open(Hive::LocalMachine, r"SOFTWARE\Does\Not\Exist\ClueHost", View::Native).is_none());
    }
}
