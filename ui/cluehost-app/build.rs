// Embebe el ícono de Clue en el .exe. El manifiesto de Windows lo pone gpui
// (feature `windows-manifest` de gpui-pre), así que acá solo va el ícono.
fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/clue.ico");
    embed_resource::compile("app.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("compile app.rc");
}
