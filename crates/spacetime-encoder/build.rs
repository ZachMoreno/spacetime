//! Lets the helper find FFmpeg when it is run straight from a Linux dev build.
//!
//! The app starts it as a plain child process, so none of cargo's library paths
//! apply, and a helper that can't load FFmpeg just looks like "no camera".

use std::{env, path::Path};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_PKG_CONFIG_PATH");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    // Installed: the libraries sit beside the helper, on every architecture.
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    // Development: wherever the FFmpeg being linked lives. Never in a release,
    // which must not carry a path from the machine that built it.
    if env::var("PROFILE").as_deref() == Ok("debug")
        && let Ok(pkgconfig) = env::var("FFMPEG_PKG_CONFIG_PATH")
        && let Some(lib) = Path::new(&pkgconfig).parent()
    {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{}", lib.display());
    }
}
