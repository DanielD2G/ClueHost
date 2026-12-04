//! What the installer asks of Windows: elevation, commands, the service, the firewall,
//! shortcuts, the registry. Commands run without a console window and their output goes to
//! the log. PowerShell scripts get their paths through environment variables, never spliced
//! into the script text, so no path can break the quoting.

use crate::logln;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A command's exit code and its output (stdout then stderr).
#[derive(Debug)]
pub struct Output {
    pub code: i32,
    pub text: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

/// Runs `program args` with `env`, logging the command line and its output.
pub fn run(program: &str, args: &[&str], env: &[(&str, &OsStr)]) -> std::io::Result<Output> {
    logln!("> {program} {}", args.join(" "));
    let mut cmd = Command::new(program);
    cmd.args(args).creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        text.push_str(&err);
    }
    let code = out.status.code().unwrap_or(-1);
    if !text.trim().is_empty() {
        crate::log::line(text.trim_end());
    }
    logln!("< exit {code}");
    Ok(Output { code, text })
}

fn powershell_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// Runs an inline PowerShell script. Values reach it as `$env:NAME`.
pub fn powershell(script: &str, env: &[(&str, &OsStr)]) -> std::io::Result<Output> {
    let exe = powershell_exe();
    run(
        &exe.to_string_lossy(),
        &["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script],
        env,
    )
}

/// Runs a PowerShell script file with arguments.
pub fn powershell_file(file: &Path, args: &[&str]) -> std::io::Result<Output> {
    let exe = powershell_exe();
    let file = file.to_string_lossy();
    let mut all = vec!["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &file];
    all.extend_from_slice(args);
    run(&exe.to_string_lossy(), &all, &[])
}

// ---------- Elevation ----------

/// Whether this process runs elevated (as an administrator, past UAC).
pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: plain Win32 calls on our own process token, with a correctly sized buffer.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// One argument quoted for a Windows command line (the MSVCRT rules `CommandLineToArgvW` reads).
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Starts `exe args` through ShellExecute (`runas` asks UAC for elevation) and waits for it.
/// Returns its exit code; 1223 when the user says no to UAC.
pub fn shell_execute_wait(exe: &Path, args: &[String], runas: bool) -> i32 {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = wide(if runas { "runas" } else { "open" });
    let file = wide(exe);
    let params = wide(args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" "));
    // SAFETY: the info struct is zero-initialized, sized, and every string outlives the call.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            return GetLastError() as i32;
        }
        if info.hProcess.is_null() {
            return 0;
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        code as i32
    }
}

/// Opens `target` as the signed-in user, not elevated: Explorer starts it, so the app never
/// inherits the installer's administrator token.
pub fn open_as_user(target: &Path) {
    let explorer = std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join("explorer.exe"))
        .unwrap_or_else(|| PathBuf::from("explorer.exe"));
    logln!("open as user: {}", target.display());
    let _ = Command::new(explorer).arg(target).spawn();
}

/// Deletes `path` the next time Windows starts (for files still locked now).
pub fn delete_on_reboot(path: &Path) {
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
    let p = wide(path);
    // SAFETY: a valid, NUL-terminated path; a null destination means delete.
    let ok = unsafe { MoveFileExW(p.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    logln!("delete on reboot {}: {}", path.display(), if ok != 0 { "scheduled" } else { "failed" });
}

pub fn restart_windows() {
    let _ = run("shutdown.exe", &["/r", "/t", "5", "/c", "Restarting to finish installing ClueHost."], &[]);
}

// ---------- Service ----------

/// Whether the service `name` is registered.
pub fn service_exists(name: &str) -> bool {
    run("sc.exe", &["query", name], &[]).map(|o| o.ok()).unwrap_or(false)
}

/// Stops the service and waits (up to 30 s) until it has.
pub fn stop_service(name: &str) -> std::io::Result<Output> {
    powershell(
        "$s = Get-Service -Name $env:CLUE_SERVICE -ErrorAction SilentlyContinue
         if ($s -and $s.Status -ne 'Stopped') {
           Stop-Service -Name $env:CLUE_SERVICE -Force -ErrorAction Stop
           $s.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(30))
           'stopped'
         }",
        &[("CLUE_SERVICE", OsStr::new(name))],
    )
}

pub fn start_service(name: &str) -> std::io::Result<Output> {
    powershell(
        "Start-Service -Name $env:CLUE_SERVICE -ErrorAction Stop
         (Get-Service -Name $env:CLUE_SERVICE).WaitForStatus('Running', [TimeSpan]::FromSeconds(30))
         'running'",
        &[("CLUE_SERVICE", OsStr::new(name))],
    )
}

/// Creates the service, or points an existing one at `binary` with the given start type.
pub fn install_service(name: &str, binary: &Path, automatic: bool) -> Result<(), String> {
    let bin = format!("\"{}\"", binary.display());
    let start = if automatic { "auto" } else { "demand" };
    let verb = if service_exists(name) { "config" } else { "create" };
    let out = run(
        "sc.exe",
        &[verb, name, "binPath=", &bin, "start=", start, "DisplayName=", "ClueHost"],
        &[],
    )
    .map_err(|e| e.to_string())?;
    if !out.ok() {
        return Err(format!("sc {verb} {name} failed ({}): {}", out.code, out.text.trim()));
    }
    let _ = run(
        "sc.exe",
        &["description", name, "ClueHost: streams this PC to Clue."],
        &[],
    );
    // Come back on its own after a crash: restart after 5 s, twice, then give up for a day.
    let _ = run(
        "sc.exe",
        &["failure", name, "reset=", "86400", "actions=", "restart/5000/restart/5000//"],
        &[],
    );
    Ok(())
}

pub fn delete_service(name: &str) -> std::io::Result<Output> {
    run("sc.exe", &["delete", name], &[])
}

// ---------- Firewall ----------

/// Replaces the inbound rules named `rule` (and `rule` + " WGC helper"): the host and its
/// capture helper may accept connections on Private networks, where the tablet is.
pub fn set_firewall(rule: &str, host: &Path, helper: &Path) -> Result<(), String> {
    let out = powershell(
        "$ErrorActionPreference = 'Stop'
         foreach ($n in $env:CLUE_RULE, \"$($env:CLUE_RULE) WGC helper\") {
           Get-NetFirewallRule -DisplayName $n -ErrorAction SilentlyContinue | Remove-NetFirewallRule
         }
         New-NetFirewallRule -DisplayName $env:CLUE_RULE -Direction Inbound -Action Allow -Profile Private -Program $env:CLUE_HOST | Out-Null
         New-NetFirewallRule -DisplayName \"$($env:CLUE_RULE) WGC helper\" -Direction Inbound -Action Allow -Profile Private -Program $env:CLUE_HELPER | Out-Null
         'firewall rules set'",
        &[
            ("CLUE_RULE", OsStr::new(rule)),
            ("CLUE_HOST", host.as_os_str()),
            ("CLUE_HELPER", helper.as_os_str()),
        ],
    )
    .map_err(|e| e.to_string())?;
    if out.ok() {
        Ok(())
    } else {
        Err(format!("firewall rules failed: {}", out.text.trim()))
    }
}

pub fn remove_firewall(rule: &str) {
    let _ = powershell(
        "foreach ($n in $env:CLUE_RULE, \"$($env:CLUE_RULE) WGC helper\") {
           Get-NetFirewallRule -DisplayName $n -ErrorAction SilentlyContinue | Remove-NetFirewallRule
         }",
        &[("CLUE_RULE", OsStr::new(rule))],
    );
}

// ---------- Processes ----------

/// Stops every process whose executable lives under `dir` (the host's helpers, the app),
/// except this one.
pub fn stop_processes_under(dir: &Path) {
    let pid = std::process::id().to_string();
    let _ = powershell(
        "$d = $env:CLUE_DIR.TrimEnd('\\') + '\\'
         Get-CimInstance Win32_Process |
           Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($d, [StringComparison]::OrdinalIgnoreCase) -and $_.ProcessId -ne [int]$env:CLUE_PID } |
           ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue; \"stopped $($_.Name) $($_.ProcessId)\" }",
        &[("CLUE_DIR", dir.as_os_str()), ("CLUE_PID", OsStr::new(&pid))],
    );
}

// ---------- Shortcuts ----------

/// `%ProgramData%\Microsoft\Windows\Start Menu\Programs`: shortcuts for every user.
pub fn start_menu_dir() -> PathBuf {
    let root = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs")
}

/// `%PUBLIC%\Desktop`: the desktop every user sees.
pub fn public_desktop_dir() -> PathBuf {
    let root = std::env::var_os("PUBLIC").unwrap_or_else(|| "C:\\Users\\Public".into());
    PathBuf::from(root).join("Desktop")
}

pub fn create_shortcut(lnk: &Path, target: &Path, description: &str) -> Result<(), String> {
    let dir = target.parent().unwrap_or(Path::new(""));
    let out = powershell(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:CLUE_LNK)
         $s.TargetPath = $env:CLUE_TARGET
         $s.WorkingDirectory = $env:CLUE_WORKDIR
         $s.IconLocation = \"$($env:CLUE_TARGET),0\"
         $s.Description = $env:CLUE_DESC
         $s.Save()",
        &[
            ("CLUE_LNK", lnk.as_os_str()),
            ("CLUE_TARGET", target.as_os_str()),
            ("CLUE_WORKDIR", dir.as_os_str()),
            ("CLUE_DESC", OsStr::new(description)),
        ],
    )
    .map_err(|e| e.to_string())?;
    if out.ok() && lnk.exists() {
        Ok(())
    } else {
        Err(format!("shortcut {} failed: {}", lnk.display(), out.text.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_follows_msvcrt() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("C:\\Program Files\\Clue"), "\"C:\\Program Files\\Clue\"");
        // A trailing backslash before the closing quote is doubled.
        assert_eq!(quote_arg("C:\\A B\\"), "\"C:\\A B\\\\\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
    }
}

/// Held while this setup runs: a named mutex no other ClueHost setup can take at the same time.
pub struct SingleRun(windows_sys::Win32::Foundation::HANDLE);

impl SingleRun {
    /// `None` if another process holds `name`.
    pub fn acquire(name: &str) -> Option<SingleRun> {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name = wide(name);
        // SAFETY: a valid NUL-terminated name, default security, not owned.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            // No mutex at all (out of handles?): don't block the install over it.
            logln!("could not create the setup mutex");
            return Some(SingleRun(handle));
        }
        // SAFETY: read right after the call that set it.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: the handle we just got.
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(SingleRun(handle))
    }
}

impl Drop for SingleRun {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: our own handle, closed once.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

/// The install folder's permissions, set on every install: SYSTEM and Administrators can
/// change it, Users can only read and run it, and nothing comes from the parent. A folder in
/// the root of C: otherwise inherits Modify for Authenticated Users, and the service runs
/// these binaries as SYSTEM. Like Vibepollo, `config\credentials` (the host's keys) is
/// readable only by SYSTEM and Administrators. SIDs, so it works on any Windows language.
pub fn secure_install_dir(dir: &Path) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let icacls = PathBuf::from(root).join(r"System32\icacls.exe");
    let icacls = icacls.to_string_lossy();
    let path = dir.display().to_string();
    let out = run(
        &icacls,
        &[
            &path,
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-32-545:(OI)(CI)RX",
            "/Q",
        ],
        &[],
    )
    .map_err(|e| format!("Couldn't set the folder's permissions: {e}"))?;
    if !out.ok() {
        return Err(format!("Couldn't set the folder's permissions (icacls {}).", out.code));
    }
    let credentials = dir.join(r"config\credentials");
    if credentials.is_dir() {
        let path = credentials.display().to_string();
        let _ = run(
            &icacls,
            &[&path, "/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "/Q"],
            &[],
        );
    }
    Ok(())
}

// ---------- Certificates ----------

/// Takes a certificate out of LocalMachine `Root` and `TrustedPublisher`, where the virtual
/// gamepad's script put it with the person's consent.
pub fn untrust_certificate(thumbprint: &str) {
    let script = r#"foreach ($s in 'Root', 'TrustedPublisher') { Get-ChildItem "Cert:\LocalMachine\$s" | Where-Object { $_.Thumbprint -eq $env:CLUEHOST_THUMBPRINT } | Remove-Item }"#;
    match powershell(script, &[("CLUEHOST_THUMBPRINT", OsStr::new(thumbprint))]) {
        Ok(out) if out.ok() => logln!("certificate {thumbprint}: no longer trusted"),
        Ok(out) => logln!("certificate {thumbprint}: couldn't remove it: {}", out.text.trim()),
        Err(e) => logln!("certificate {thumbprint}: couldn't remove it: {e}"),
    }
}
