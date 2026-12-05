// Embeds Clue's icon and ClueHost's version metadata (VERSIONINFO) in the .exe.
// The Windows manifest comes from gpui (gpui-pre's `windows-manifest` feature).
//
// The visible version is the build's (CLUEHOST_VERSION, which CI passes as 0.1.0-rc.1) or the
// crate's; the numeric one (FILEVERSION) is always the crate's X.Y.Z, same as VERSION.txt.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/clue.ico");
    println!("cargo:rerun-if-env-changed=CLUEHOST_VERSION");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let numeric = format!(
        "{},{},{},0",
        env::var("CARGO_PKG_VERSION_MAJOR").unwrap(),
        env::var("CARGO_PKG_VERSION_MINOR").unwrap(),
        env::var("CARGO_PKG_VERSION_PATCH").unwrap()
    );
    let display = env::var("CLUEHOST_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap());
    let display: String = display
        .trim()
        .trim_start_matches('v')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .collect();
    let icon = manifest_dir.join("assets").join("clue.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");

    let template = fs::read_to_string(manifest_dir.join("app.rc")).expect("read app.rc");
    let rc = template
        .replace("@ICON_PATH@", &icon)
        .replace("@VERSION_NUMERIC@", &numeric)
        .replace("@VERSION@", &display);
    let generated = out_dir.join("app.rc");
    fs::write(&generated, rc).expect("write app.rc");

    embed_resource::compile(&generated, embed_resource::NONE)
        .manifest_optional()
        .expect("compile app.rc");
}
