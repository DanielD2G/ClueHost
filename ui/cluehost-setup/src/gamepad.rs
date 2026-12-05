//! The virtual gamepad's certificate (VHF: gamepads, and keyboard and mouse).
//!
//! The pinned VHF package comes unsigned from its producer; the build signs it with ClueHost's
//! own self-signed code-signing certificate and ships the public half next to the driver
//! (`driver\VibeshineVhfGamepad.cer`). Windows installs the driver only if that certificate is in
//! LocalMachine `Root` and `TrustedPublisher`, and the package's own script adds it there only
//! when told the exact thumbprint (`-ConsentCertificateThumbprint`), and only for the thumbprint
//! pinned in that script. Like the display driver's certificate, the window shows it before
//! installing: installing is the consent, so there is no switch for it.

use crate::payload::Source;

const LOCK: &str = r"drivers\vhf-gamepad\release-lock.json";
const LOCAL_CERT: &str = r"drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cer";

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
