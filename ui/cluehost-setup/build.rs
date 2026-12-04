//! Embeds the Clue icon, the version metadata (VERSIONINFO), and the payload when
//! `CLUEHOST_SETUP_PAYLOAD` names a zip.
//!
//! Without it the binary has an empty payload: that build is the uninstaller that ships inside
//! the payload (`uninstall.exe`), and a development build that can install from
//! `--payload <dir|zip>`. `packaging/windows/clue-setup/build.ps1` makes both.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=setup.rc");
    println!("cargo:rerun-if-changed=../cluehost-app/assets/clue.ico");
    println!("cargo:rerun-if-env-changed=CLUEHOST_SETUP_PAYLOAD");
    println!("cargo:rerun-if-env-changed=CLUEHOST_VERSION");

    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let payload = std::env::var_os("CLUEHOST_SETUP_PAYLOAD").filter(|p| !p.is_empty());

    let rc = out.join("setup.rc");
    std::fs::write(&rc, version_resource(&manifest_dir, payload.is_some()))
        .expect("write setup.rc");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("compile setup.rc");

    let target = out.join("payload.zip");
    match payload {
        Some(src) => {
            let src = PathBuf::from(src);
            println!("cargo:rerun-if-changed={}", src.display());
            std::fs::copy(&src, &target)
                .unwrap_or_else(|e| panic!("copy payload {}: {e}", src.display()));
        }
        None => std::fs::write(&target, []).expect("write empty payload"),
    }
}

/// setup.rc with its blanks filled: the installer and the uninstaller are the same program, told
/// apart by the payload.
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
