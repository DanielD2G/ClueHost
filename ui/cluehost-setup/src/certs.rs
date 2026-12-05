//! The certificates the drivers' scripts make Windows trust, and taking that back.
//!
//! `build.ps1` writes `drivers\signers.txt`, one line per driver package: the signer of its
//! catalog (`display|<thumbprint>|<subject>|<1 if self-signed>`, or `gamepad|unsigned||`). The
//! window shows it before installing; it's also how the installer knows which stores a driver
//! needs: a self-signed signer goes to `Root` and `TrustedPublisher`, a publisher with a public
//! chain to `TrustedPublisher` only.
//!
//! Before the drivers install, the installer notes, per certificate, which of those stores
//! already had it (`HKLM\SOFTWARE\<product>\Certificates`, value = thumbprint). The uninstaller
//! then takes it out of the stores the install added it to and puts it back in the ones that
//! had it before (the display driver's own uninstall removes its certificate either way).

use crate::payload::Source;
use crate::{logln, system};
use std::ffi::OsStr;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

pub const SIGNERS: &str = r"drivers\signers.txt";
pub const DISPLAY_CATALOG: &str = r"drivers\sunshine\SunshineVirtualDisplayDriver.cat";
pub const GAMEPAD_CATALOG: &str = r"drivers\vhf-gamepad\driver\VibeshineVhfGamepad.cat";
pub const STORES: [&str; 2] = ["Root", "TrustedPublisher"];

/// The signer of a driver package's catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    Signed { thumbprint: String, subject: String, self_signed: bool },
    /// The build couldn't sign it: Windows won't install it.
    Unsigned,
}

impl Signer {
    /// The stores Windows needs it in to install the driver without asking.
    pub fn stores(&self) -> &'static [&'static str] {
        match self {
            Signer::Signed { self_signed: true, .. } => &STORES,
            Signer::Signed { .. } => &STORES[1..],
            Signer::Unsigned => &[],
        }
    }

    pub fn thumbprint(&self) -> Option<&str> {
        match self {
            Signer::Signed { thumbprint, .. } => Some(thumbprint),
            Signer::Unsigned => None,
        }
    }

    /// For the window: its name, then its thumbprint in groups of four.
    pub fn describe(&self) -> Vec<String> {
        match self {
            Signer::Signed { thumbprint, subject, .. } => vec![common_name(subject).to_string(), grouped(thumbprint)],
            Signer::Unsigned => vec!["unsigned".into()],
        }
    }
}

/// The driver packages' signers, by package name (`display`, `gamepad`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signers {
    pub display: Option<Signer>,
    pub gamepad: Option<Signer>,
}

impl Signers {
    pub fn read(source: Option<&Source>) -> Signers {
        source
            .and_then(|s| s.read(SIGNERS))
            .and_then(|b| String::from_utf8(b).ok())
            .map(|t| Signers::parse(&t))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Signers {
        let mut out = Signers::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.trim().splitn(4, '|').collect();
            let signer = match parts.as_slice() {
                [_, "unsigned", ..] => Signer::Unsigned,
                [_, thumbprint, subject, self_signed] if crate::gamepad::is_thumbprint(thumbprint) => Signer::Signed {
                    thumbprint: thumbprint.to_ascii_uppercase(),
                    subject: subject.to_string(),
                    self_signed: *self_signed == "1",
                },
                _ => continue,
            };
            match parts[0] {
                "display" => out.display = Some(signer),
                "gamepad" => out.gamepad = Some(signer),
                _ => {}
            }
        }
        out
    }
}

/// `CN=Name, O=Org` → `Name`.
pub fn common_name(subject: &str) -> &str {
    subject
        .split(',')
        .map(str::trim)
        .find_map(|p| p.strip_prefix("CN="))
        .unwrap_or(subject)
}

/// A thumbprint in groups of four, easier to compare by eye.
pub fn grouped(thumbprint: &str) -> String {
    let chars: Vec<char> = thumbprint.chars().collect();
    chars.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// The LocalMachine stores (of `Root`, `TrustedPublisher`) that have this certificate.
pub fn present_in(thumbprint: &str) -> Vec<&'static str> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    STORES
        .iter()
        .copied()
        .filter(|store| {
            let path = format!(r"SOFTWARE\Microsoft\SystemCertificates\{store}\Certificates\{thumbprint}");
            hklm.open_subkey_with_flags(path, KEY_READ).is_ok()
        })
        .collect()
}

// ---------- What an install added ----------

/// Per certificate: the stores the install added it to, the ones that already had it, and the
/// catalog it signs (to put it back from).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub thumbprint: String,
    pub added: Vec<String>,
    pub kept: Vec<String>,
    pub catalog: String,
}

impl Record {
    /// What installing a driver signed by `signer` would add, from the stores as they are now.
    pub fn before_install(signer: &Signer, catalog: &str) -> Option<Record> {
        let thumbprint = signer.thumbprint()?.to_string();
        let present = present_in(&thumbprint);
        let (kept, added): (Vec<&str>, Vec<&str>) = signer.stores().iter().partition(|s| present.contains(s));
        Some(Record {
            thumbprint,
            added: added.iter().map(|s| s.to_string()).collect(),
            kept: kept.iter().map(|s| s.to_string()).collect(),
            catalog: catalog.to_string(),
        })
    }

    fn encode(&self) -> String {
        format!("added={};kept={};catalog={}", self.added.join(","), self.kept.join(","), self.catalog)
    }

    fn decode(thumbprint: &str, data: &str) -> Option<Record> {
        if !crate::gamepad::is_thumbprint(thumbprint) {
            return None;
        }
        let mut rec = Record { thumbprint: thumbprint.to_ascii_uppercase(), added: vec![], kept: vec![], catalog: String::new() };
        let stores = |v: &str| -> Vec<String> {
            v.split(',').filter(|s| STORES.contains(s)).map(str::to_string).collect()
        };
        for part in data.split(';') {
            match part.split_once('=')? {
                ("added", v) => rec.added = stores(v),
                ("kept", v) => rec.kept = stores(v),
                ("catalog", v) => rec.catalog = v.to_string(),
                _ => {}
            }
        }
        Some(rec)
    }
}

fn records_key(product_key: &str) -> String {
    format!(r"{product_key}\Certificates")
}

/// Notes `rec` unless an earlier install already did: after the first install, the stores have
/// it because of us, and that first note is the one that counts.
pub fn remember(product_key: &str, rec: &Record) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok((key, _)) = hklm.create_subkey(records_key(product_key)) else { return };
    if key.get_value::<String, _>(&rec.thumbprint).is_ok() {
        return;
    }
    logln!("certificate {}: added to [{}], already in [{}]", rec.thumbprint, rec.added.join(", "), rec.kept.join(", "));
    let _ = key.set_value(&rec.thumbprint, &rec.encode());
}

/// What the installs of this product noted (read before the product key goes).
pub fn remembered(product_key: &str) -> Vec<Record> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(key) = hklm.open_subkey_with_flags(records_key(product_key), KEY_READ) else { return vec![] };
    key.enum_values()
        .filter_map(Result::ok)
        .filter_map(|(name, value)| Record::decode(&name, &value.to_string()))
        .collect()
}

/// After the drivers are gone: out of the stores the install added it to, back into the ones
/// that had it before.
pub fn restore(dir: &std::path::Path, rec: &Record) {
    if !rec.added.is_empty() {
        let script = r#"foreach ($s in $env:CLUEHOST_STORES.Split(',')) { Get-ChildItem "Cert:\LocalMachine\$s" | Where-Object { $_.Thumbprint -eq $env:CLUEHOST_THUMBPRINT } | Remove-Item }"#;
        run(script, rec, &rec.added, "", "removed from");
    }
    let missing: Vec<String> = rec.kept.iter().filter(|s| !present_in(&rec.thumbprint).contains(&s.as_str())).cloned().collect();
    if !missing.is_empty() {
        let catalog = dir.join(&rec.catalog).display().to_string();
        let script = r#"$c = (Get-AuthenticodeSignature -LiteralPath $env:CLUEHOST_CATALOG).SignerCertificate
if ($null -eq $c -or $c.Thumbprint -ne $env:CLUEHOST_THUMBPRINT) { throw 'the catalog has another signer' }
foreach ($s in $env:CLUEHOST_STORES.Split(',')) { $st = [Security.Cryptography.X509Certificates.X509Store]::new($s, 'LocalMachine'); $st.Open('ReadWrite'); $st.Add($c); $st.Close() }"#;
        run(script, rec, &missing, &catalog, "put back in");
    }
}

fn run(script: &str, rec: &Record, stores: &[String], catalog: &str, what: &str) {
    let stores = stores.join(",");
    let env = [
        ("CLUEHOST_THUMBPRINT", OsStr::new(&rec.thumbprint)),
        ("CLUEHOST_STORES", OsStr::new(&stores)),
        ("CLUEHOST_CATALOG", OsStr::new(catalog)),
    ];
    match system::powershell(script, &env) {
        Ok(out) if out.ok() => logln!("certificate {}: {what} [{stores}]", rec.thumbprint),
        Ok(out) => logln!("certificate {}: couldn't be {what} [{stores}]: {}", rec.thumbprint, out.text.trim()),
        Err(e) => logln!("certificate {}: couldn't be {what} [{stores}]: {e}", rec.thumbprint),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "37E100B2B382866FA7CE04EE33FE53DF53AEDC6D";

    #[test]
    fn signers_file_parses() {
        let s = Signers::parse(&format!(
            "display|{T}|CN=Sunshine Virtual Display Release Signing|1\r\ngamepad|unsigned||\r\njunk\r\n"
        ));
        let display = s.display.unwrap();
        assert_eq!(display.stores(), &["Root", "TrustedPublisher"]);
        assert_eq!(
            display.describe(),
            vec!["Sunshine Virtual Display Release Signing", "37E1 00B2 B382 866F A7CE 04EE 33FE 53DF 53AE DC6D"]
        );
        assert_eq!(s.gamepad, Some(Signer::Unsigned));
        let public = Signer::Signed { thumbprint: T.into(), subject: "CN=SignPath Foundation, O=SignPath Foundation".into(), self_signed: false };
        assert_eq!(public.stores(), &["TrustedPublisher"]);
        assert_eq!(common_name("CN=SignPath Foundation, O=SignPath Foundation"), "SignPath Foundation");
    }

    #[test]
    fn records_round_trip() {
        let rec = Record { thumbprint: T.into(), added: vec!["Root".into()], kept: vec!["TrustedPublisher".into()], catalog: DISPLAY_CATALOG.into() };
        assert_eq!(Record::decode(T, &rec.encode()), Some(rec));
        assert_eq!(Record::decode("nope", "added=Root"), None);
        // Unknown stores are dropped, never acted on.
        assert_eq!(Record::decode(T, "added=My,Root;kept=;catalog=x").unwrap().added, vec!["Root".to_string()]);
    }

    #[test]
    fn a_certificate_in_no_store_is_all_added() {
        let signer = Signer::Signed { thumbprint: "00000000000000000000000000000000000000AB".into(), subject: "CN=x".into(), self_signed: true };
        let rec = Record::before_install(&signer, DISPLAY_CATALOG).unwrap();
        assert_eq!(rec.added, vec!["Root".to_string(), "TrustedPublisher".to_string()]);
        assert!(rec.kept.is_empty());
        assert_eq!(Record::before_install(&Signer::Unsigned, DISPLAY_CATALOG), None);
    }
}
