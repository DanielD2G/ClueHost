//! Embeds the Clue icon and the version metadata (VERSIONINFO).
//!
//! The installer and the uninstaller are the same program. `CLUEHOST_SETUP_INSTALLER=1` gives
//! it the installer's metadata (ClueHostSetup.exe); without it, the uninstaller's
//! (`uninstall.exe`). The payload is not compiled in: `--embed` adds it to a copy of the
//! installer build afterwards (src/payload.rs). `packaging/windows/clue-setup/build.ps1` makes
//! both.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=setup.rc");
    println!("cargo:rerun-if-changed=../cluehost-app/assets/clue.ico");
    println!("cargo:rerun-if-env-changed=CLUEHOST_SETUP_INSTALLER");
    println!("cargo:rerun-if-env-changed=CLUEHOST_VERSION");

    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let installer = std::env::var("CLUEHOST_SETUP_INSTALLER").is_ok_and(|v| v.trim() == "1");

    let rc = out.join("setup.rc");
    std::fs::write(&rc, version_resource(&manifest_dir, installer)).expect("write setup.rc");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("compile setup.rc");
}

/// setup.rc with its blanks filled, for the installer or the uninstaller.
fn version_resource(manifest_dir: &std::path::Path, installer: bool) -> String {
    let display = std::env::var("CLUEHOST_VERSION")
        .ok()
        .map(|v| v.trim().trim_start_matches('v').to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION"));
    // Only what a resource string can hold as is.
    let display: String = display
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .collect();
    let icon = manifest_dir.join("../cluehost-app/assets/clue.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let (description, internal, file) = if installer {
        ("ClueHost Setup", "ClueHostSetup", "ClueHostSetup.exe")
    } else {
        ("ClueHost Uninstaller", "uninstall", "uninstall.exe")
    };
    let template = std::fs::read_to_string(manifest_dir.join("setup.rc")).expect("read setup.rc");
    template
        .replace("@ICON_PATH@", &icon)
        .replace("@VERSION_NUMERIC@", &numeric_version(&display))
        .replace("@VERSION@", &display)
        .replace("@DESCRIPTION@", description)
        .replace("@INTERNAL_NAME@", internal)
        .replace("@FILE_NAME@", file)
}

/// FILEVERSION's four numbers: X.Y.Z of the version shown (0.1.0-rc.1 -> 0,1,0,0), else the crate's.
fn numeric_version(display: &str) -> String {
    let core = display.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<u16> = core.split('.').map_while(|p| p.parse().ok()).collect();
    let parts = if parts.len() == 3 && core.split('.').count() == 3 {
        parts
    } else {
        ["MAJOR", "MINOR", "PATCH"]
            .iter()
            .map(|k| {
                std::env::var(format!("CARGO_PKG_VERSION_{k}"))
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect()
    };
    format!("{},{},{},0", parts[0], parts[1], parts[2])
}
