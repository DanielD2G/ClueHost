//! Embeds the Clue icon, and the payload when `CLUEHOST_SETUP_PAYLOAD` names a zip.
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
    embed_resource::compile("setup.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("compile setup.rc");

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let target = out.join("payload.zip");
    match std::env::var_os("CLUEHOST_SETUP_PAYLOAD") {
        Some(src) if !src.is_empty() => {
            let src = PathBuf::from(src);
            println!("cargo:rerun-if-changed={}", src.display());
            std::fs::copy(&src, &target)
                .unwrap_or_else(|e| panic!("copy payload {}: {e}", src.display()));
        }
        _ => std::fs::write(&target, []).expect("write empty payload"),
    }
}
