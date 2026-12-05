//! The virtual gamepad's certificate (VHF: gamepads, and keyboard and mouse).
//!
//! The pinned VHF package comes unsigned from its producer; the build signs it with ClueHost's
//! own self-signed code-signing certificate and ships the public half next to the driver
//! (`driver\VibeshineVhfGamepad.cer`). Windows installs the driver only if that certificate is in
//! LocalMachine `Root` and `TrustedPublisher`, and the package's own script adds it there only
//! when told the exact thumbprint (`-ConsentCertificateThumbprint`), and only for the thumbprint
//! pinned in that script. Like the display driver's certificate, the window shows it before
//! installing: installing is the consent, so there is no switch for it.

//!
//! Whether that certificate is used at all depends on what this PC already runs: like its
//! script, the installer keeps an active virtual gamepad on an equal or newer driver (and then
//! trusts nothing), and installs this package otherwise ([`Plan`]). The window says which before
//! installing, and the uninstaller removes only a gamepad driver this installer put there.

use crate::payload::Source;
use crate::{logln, system};

const LOCK: &str = r"drivers\vhf-gamepad\release-lock.json";
const LOCAL_CERT: &str = r"drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cer";
pub const INF: &str = r"drivers\vhf-gamepad\driver\VibeshineVhfGamepad.inf";

/// A driver component version (`DriverVer`'s second part), as Windows orders them.
pub type Version = [u16; 4];

/// `0.1.0.92` → `[0, 1, 0, 92]`. `None` for anything else, as the driver scripts reject it too.
pub fn parse_version(s: &str) -> Option<Version> {
    let parts: Vec<u16> = s.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

pub fn format_version(v: &Version) -> String {
    v.map(|p| p.to_string()).join(".")
}

/// An INF's text. INFs are UTF-16 LE with a byte-order mark as often as not (the VHF one is),
/// otherwise UTF-8 or ANSI; a BOM decides, and without one the bytes are read as UTF-8.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |rest: &[u8], word: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| word(*c)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// The component version in an INF's `[Version]` section (`DriverVer = <date>,<version>`).
pub fn inf_version(inf: &str) -> Option<Version> {
    let mut in_version = false;
    let mut found = None;
    for line in inf.lines() {
        let text = line.split(';').next().unwrap_or("").trim();
        if let Some(section) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            in_version = section.eq_ignore_ascii_case("Version");
            continue;
        }
        let Some((key, value)) = text.split_once('=') else { continue };
        if in_version && key.trim().eq_ignore_ascii_case("DriverVer") {
            if found.is_some() {
                return None; // ambiguous, as the scripts say
            }
            found = Some(parse_version(value.split_once(',')?.1)?);
        }
    }
    found
}

/// A virtual gamepad root device running on this PC, and the driver it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveDriver {
    pub version: Version,
    /// The signer of that driver's catalog (`CN=...`), when Windows can tell.
    pub signer: String,
}

impl ActiveDriver {
    /// For the window: the signer's name and the version.
    pub fn describe(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.signer.is_empty() {
            lines.push(crate::certs::common_name(&self.signer).to_string());
        }
        lines.push(format!("Version {}", format_version(&self.version)));
        lines
    }
}

/// What installing does with the virtual gamepad on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// This package's driver goes in (with its certificate, when it's self-signed): there is no
    /// root device, or it runs an older driver. A package only staged in the Driver Store (an
    /// uninstall left it) doesn't count: the device is recreated.
    Install,
    /// An active root device already runs an equal or newer driver. It stays as it is, and no
    /// certificate is added. The same rule as `Test-ActiveGamepadDeviceRetained` in the package's
    /// `install.ps1`.
    Keep(ActiveDriver),
}

impl Plan {
    pub fn decide(bundled: Version, active: &[ActiveDriver]) -> Plan {
        match active.iter().filter(|d| d.version >= bundled).max_by_key(|d| d.version) {
            Some(d) => Plan::Keep(d.clone()),
            None => Plan::Install,
        }
    }

    /// The plan for the gamepad package in `payload`, from what this PC runs now. `None` without
    /// a gamepad package. When Windows can't be asked, it's `Install`: the script decides then,
    /// and the window says what installing would trust.
    pub fn for_payload(payload: Option<&Source>) -> Option<Plan> {
        let bytes = payload?.read(INF)?;
        // Anything unreadable is `Install`, the plan that shows and records the certificate.
        let Some(bundled) = decode_text(&bytes).as_deref().and_then(inf_version) else {
            logln!("gamepad: no readable DriverVer in the bundled INF; installing it");
            return Some(Plan::Install);
        };
        let plan = match active_drivers() {
            Some(active) => Plan::decide(bundled, &active),
            None => Plan::Install,
        };
        logln!("gamepad: bundled {} -> {plan:?}", format_version(&bundled));
        Some(plan)
    }
}

/// The virtual gamepad root devices and their drivers (`ROOT\VIBESHINEVIRTUALGAMEPAD\*`), with
/// the signer of each driver's catalog. `None` if Windows couldn't be asked.
pub fn active_drivers() -> Option<Vec<ActiveDriver>> {
    let script = r#"$ErrorActionPreference = 'Stop'
$catroot = Join-Path $env:SystemRoot 'System32\CatRoot\{F750E6C3-38EE-11D1-85E5-00C04FC295EE}'
Get-CimInstance -ClassName Win32_PnPSignedDriver -Filter "DeviceID LIKE 'ROOT\\VIBESHINEVIRTUALGAMEPAD\\%'" | ForEach-Object {
  $signer = ''
  if ($_.InfName) {
    $cat = Join-Path $catroot ([IO.Path]::ChangeExtension([string]$_.InfName, '.cat'))
    $s = Get-AuthenticodeSignature -LiteralPath $cat -ErrorAction SilentlyContinue
    if ($s -and $s.SignerCertificate) { $signer = $s.SignerCertificate.Subject }
  }
  'driver|{0}|{1}' -f $_.DriverVersion, $signer
}
'end'"#;
    let out = system::powershell(script, &[]).ok()?;
    if !out.ok() || !out.text.lines().any(|l| l.trim() == "end") {
        logln!("gamepad: couldn't list the active drivers: {}", out.text.trim());
        return None;
    }
    Some(parse_active(&out.text))
}

fn parse_active(text: &str) -> Vec<ActiveDriver> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, '|');
            (parts.next()? == "driver").then_some(())?;
            let version = parse_version(parts.next()?)?;
            Some(ActiveDriver { version, signer: parts.next().unwrap_or("").trim().to_string() })
        })
        .collect()
}

/// The thumbprint of the self-signed certificate bundled with the gamepad package, which its
/// script needs named to trust it. `None` without a gamepad package or with a package signed by a
/// publisher Windows already trusts.
pub fn local_signer(payload: Option<&Source>) -> Option<String> {
    let payload = payload?;
    payload.read(LOCAL_CERT)?;
    let lock = String::from_utf8(payload.read(LOCK)?).ok()?;
    let thumbprint = json_string(&lock, "catalog_signer_thumbprint")?.to_ascii_uppercase();
    is_thumbprint(&thumbprint).then_some(thumbprint)
}

/// A SHA-1 certificate thumbprint: 40 hex digits.
pub fn is_thumbprint(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// The string value of `"key": "value"` in a small JSON file (no escapes in the values we read).
fn json_string(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lock_thumbprint() {
        let lock = r#"{ "schema_version":  2,
            "catalog_signer_thumbprint":  "7F1868BF86698A8674F40E686B02C8C702BD3B88",
            "device_setup_signer_thumbprint": "x" }"#;
        assert_eq!(
            json_string(lock, "catalog_signer_thumbprint").as_deref(),
            Some("7F1868BF86698A8674F40E686B02C8C702BD3B88")
        );
        assert_eq!(json_string(lock, "missing"), None);
    }

    #[test]
    fn reads_the_inf_component_version() {
        let inf = "; comment\r\n[Version]\r\nSignature=\"$WINDOWS NT$\"\r\nDriverVer = 10/29/2026,0.1.0.92 ; date,version\r\n[Strings]\r\nDriverVer=1/1/2000,9.9.9.9\r\n";
        assert_eq!(inf_version(inf), Some([0, 1, 0, 92]));
        assert_eq!(inf_version("[Version]\nDriverVer=1/1/2000,1.2\n"), None);
        assert_eq!(inf_version("[Version]\nDriverVer=1/1/2000,1.2.3.4\nDriverVer=1/1/2000,1.2.3.5\n"), None);
        assert_eq!(inf_version("[Strings]\nDriverVer=1/1/2000,1.2.3.4\n"), None);
        assert_eq!(parse_version("1.2.3.70000"), None);
        assert_eq!(format_version(&[0, 1, 0, 92]), "0.1.0.92");
    }

    #[test]
    fn reads_an_inf_in_any_encoding_it_ships_in() {
        let inf = "; Copyright\r\n[Version]\r\nDriverVer = 10/29/2026,0.1.0.92\r\n";
        // UTF-16 LE with a BOM: the VHF package's own INF (FF FE ';' 00 ...).
        let mut le = vec![0xFF, 0xFE];
        le.extend(inf.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(le[..4], [0xFF, 0xFE, b';', 0]);
        let mut be = vec![0xFE, 0xFF];
        be.extend(inf.encode_utf16().flat_map(u16::to_be_bytes));
        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend(inf.as_bytes());
        for bytes in [le, be, utf8_bom, inf.as_bytes().to_vec()] {
            let text = decode_text(&bytes).expect("decodes");
            assert_eq!(inf_version(&text), Some([0, 1, 0, 92]));
        }
        // A lone surrogate isn't text: the plan falls back to Install.
        assert_eq!(decode_text(&[0xFF, 0xFE, 0x00, 0xD8]), None);
    }

    #[test]
    fn an_active_equal_or_newer_driver_is_kept() {
        let nonary = |v| ActiveDriver { version: v, signer: "CN=Nonary Nightly VHF Gamepad Signing".into() };
        let bundled = [0, 1, 0, 92];
        // Nothing active (an uninstall may have left the package staged): install, recreating the device.
        assert_eq!(Plan::decide(bundled, &[]), Plan::Install);
        // Older: upgrade.
        assert_eq!(Plan::decide(bundled, &[nonary([0, 1, 0, 48])]), Plan::Install);
        // Equal or newer: kept as it is, nothing trusted.
        assert_eq!(Plan::decide(bundled, &[nonary([0, 1, 0, 92])]), Plan::Keep(nonary([0, 1, 0, 92])));
        assert_eq!(
            Plan::decide(bundled, &[nonary([0, 1, 0, 48]), nonary([0, 1, 1, 0])]),
            Plan::Keep(nonary([0, 1, 1, 0]))
        );
        assert_eq!(nonary([0, 1, 0, 92]).describe(), vec!["Nonary Nightly VHF Gamepad Signing", "Version 0.1.0.92"]);
    }

    #[test]
    fn parses_the_active_driver_list() {
        let text = "driver|0.1.0.92|CN=Nonary Nightly VHF Gamepad Signing\r\ndriver|bad|x\r\ndriver|0.1.0.48|\r\nend\r\n";
        assert_eq!(
            parse_active(text),
            vec![
                ActiveDriver { version: [0, 1, 0, 92], signer: "CN=Nonary Nightly VHF Gamepad Signing".into() },
                ActiveDriver { version: [0, 1, 0, 48], signer: String::new() },
            ]
        );
    }

    #[test]
    fn thumbprints_are_40_hex_digits() {
        assert!(is_thumbprint("7F1868BF86698A8674F40E686B02C8C702BD3B88"));
        assert!(!is_thumbprint("7F1868BF"));
        assert!(!is_thumbprint("ZZ1868BF86698A8674F40E686B02C8C702BD3B88"));
    }

    #[test]
    fn a_package_without_a_gamepad_has_no_signer() {
        let dir = std::env::temp_dir().join(format!("cluehost-gamepad-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(local_signer(Some(&Source::Dir(dir.clone()))), None);
        assert_eq!(local_signer(None), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bundled_certificate_gives_its_thumbprint() {
        let dir = std::env::temp_dir().join(format!("cluehost-gamepad-test2-{}", std::process::id()));
        let driver = dir.join(r"drivers\vhf-gamepad\driver");
        std::fs::create_dir_all(&driver).unwrap();
        std::fs::write(
            dir.join(LOCK),
            r#"{"catalog_signer_thumbprint": "00000000000000000000000000000000000000ab"}"#,
        )
        .unwrap();
        // No .cer: a publisher-signed package, nothing to name.
        assert_eq!(local_signer(Some(&Source::Dir(dir.clone()))), None);
        std::fs::write(driver.join("VibeshineVhfGamepad.cer"), b"cert").unwrap();
        assert_eq!(
            local_signer(Some(&Source::Dir(dir.clone()))).as_deref(),
            Some("00000000000000000000000000000000000000AB")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
