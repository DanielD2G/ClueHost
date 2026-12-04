//! The virtual gamepad's certificate (VHF: gamepads, and keyboard and mouse).
//!
//! The pinned VHF package is signed with its producer's self-signed test certificate, shipped
//! next to the driver (`driver\VibeshineVhfGamepad.cer`). Windows installs the driver only if
//! that certificate is in LocalMachine `Root` and `TrustedPublisher`. That trust is machine-wide
//! and lasting, so the package's own script adds it only with the person's consent for that exact
//! thumbprint: here, the "Virtual gamepad" switch or `--trust-gamepad-certificate <thumbprint>`.
//! A package signed by a publisher Windows already trusts needs no consent.

use crate::payload::Source;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const LOCK: &str = r"drivers\vhf-gamepad\release-lock.json";
const LOCAL_CERT: &str = r"drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cer";

/// Whether the switch starts on. Pending a product decision; off means nothing is trusted
/// unless the person turns it on.
pub const TRUST_BY_DEFAULT: bool = false;

/// The thumbprint the person must consent to, or `None` when there is nothing to ask: no
/// gamepad in the payload, a publisher-signed package, or a certificate already trusted.
pub fn consent_needed(payload: Option<&Source>) -> Option<String> {
    let payload = payload?;
    payload.read(LOCAL_CERT)?;
    let lock = String::from_utf8(payload.read(LOCK)?).ok()?;
    let thumbprint = json_string(&lock, "catalog_signer_thumbprint")?.to_ascii_uppercase();
    if !is_thumbprint(&thumbprint) {
        return None;
    }
    (!trusted(&thumbprint)).then_some(thumbprint)
}

/// A SHA-1 certificate thumbprint: 40 hex digits.
pub fn is_thumbprint(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// The certificate is in both LocalMachine stores the driver needs.
fn trusted(thumbprint: &str) -> bool {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    ["Root", "TrustedPublisher"].iter().all(|store| {
        let path = format!(r"SOFTWARE\Microsoft\SystemCertificates\{store}\Certificates\{thumbprint}");
        hklm.open_subkey_with_flags(path, KEY_READ).is_ok()
    })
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
    fn thumbprints_are_40_hex_digits() {
        assert!(is_thumbprint("7F1868BF86698A8674F40E686B02C8C702BD3B88"));
        assert!(!is_thumbprint("7F1868BF"));
        assert!(!is_thumbprint("ZZ1868BF86698A8674F40E686B02C8C702BD3B88"));
    }

    #[test]
    fn a_package_without_a_gamepad_asks_nothing() {
        let dir = std::env::temp_dir().join(format!("cluehost-gamepad-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(consent_needed(Some(&Source::Dir(dir.clone()))), None);
        assert_eq!(consent_needed(None), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_untrusted_local_certificate_asks_for_its_thumbprint() {
        let dir = std::env::temp_dir().join(format!("cluehost-gamepad-test2-{}", std::process::id()));
        let driver = dir.join(r"drivers\vhf-gamepad\driver");
        std::fs::create_dir_all(&driver).unwrap();
        std::fs::write(driver.join("VibeshineVhfGamepad.cer"), b"cert").unwrap();
        // A thumbprint no store has.
        std::fs::write(
            dir.join(LOCK),
            r#"{"catalog_signer_thumbprint": "00000000000000000000000000000000000000AB"}"#,
        )
        .unwrap();
        assert_eq!(
            consent_needed(Some(&Source::Dir(dir.clone()))).as_deref(),
            Some("00000000000000000000000000000000000000AB")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
