// SPDX-License-Identifier: GPL-3.0-or-later
// The program's icon (assets/icon.ico) and manifest in its Windows resources. Other systems have none (the Linux
// launcher names assets/icon.png).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    embed_resource::compile("assets/app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
