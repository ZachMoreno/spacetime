use std::{fs, path::Path};

fn main() {
    // `bundle.resources` names `bundled/*`, and tauri-build fails when a glob
    // matches nothing. `cargo xtask stage-bundle` fills the directory for
    // installers; a fresh clone needs only for it not to be empty.
    let bundled = Path::new("bundled");
    fs::create_dir_all(bundled).expect("create bundled/");
    if fs::read_dir(bundled)
        .expect("read bundled/")
        .next()
        .is_none()
    {
        fs::write(bundled.join(".keep"), "").expect("write bundled/.keep");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // The static C++ library the codecs use comes in two halves.
        println!("cargo:rustc-link-arg=-lc++abi");
    }
    tauri_build::build()
}
