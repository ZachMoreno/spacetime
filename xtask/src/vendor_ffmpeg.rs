//! `cargo xtask vendor-ffmpeg` — build a bundled, LGPL FFmpeg from source.
//!
//! Spacetime's video encoder links FFmpeg, but we do not assume it is installed
//! on the machine. This builds a pinned FFmpeg into `third_party/ffmpeg/` and
//! the workspace `.cargo/config.toml` points `FFMPEG_PKG_CONFIG_PATH` there, so
//! `cargo build --features video` just works with nothing installed system-wide.
//!
//! The build is LGPL (`--disable-gpl`), so it has no `libx264`; the encoder
//! selects a hardware encoder instead (`h264_videotoolbox` on macOS).
//!
//! Requirements: a C toolchain, `make`, `curl`, and `tar` — all present in Xcode
//! Command Line Tools on macOS.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Pinned FFmpeg release. Matches the `ffmpeg7` ABI feature of spacetime-encode.
const FFMPEG_VERSION: &str = "7.1";

fn repo_root() -> PathBuf {
    // xtask/ -> repo root
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a parent")
        .to_path_buf()
}

fn run(cmd: &mut Command, what: &str) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn {what}: {e}"));
    if !status.success() {
        eprintln!("\n{what} failed ({status})");
        std::process::exit(1);
    }
}

pub fn run_vendor(force: bool) {
    let root = repo_root();
    let prefix = root.join("third_party/ffmpeg");
    let pc = prefix.join("lib/pkgconfig/libavcodec.pc");

    if pc.exists() && !force {
        println!(
            "bundled FFmpeg already present at {}\n(use `cargo xtask vendor-ffmpeg --force` to rebuild)",
            prefix.display()
        );
        return;
    }

    let build_dir = root.join("target/ffmpeg-src");
    std::fs::create_dir_all(&build_dir).expect("create build dir");
    let tarball = build_dir.join(format!("ffmpeg-{FFMPEG_VERSION}.tar.xz"));
    let src_dir = build_dir.join(format!("ffmpeg-{FFMPEG_VERSION}"));

    if !tarball.exists() {
        let url = format!("https://ffmpeg.org/releases/ffmpeg-{FFMPEG_VERSION}.tar.xz");
        println!("downloading {url}");
        run(
            Command::new("curl")
                .args(["-fSL", "-o"])
                .arg(&tarball)
                .arg(&url),
            "curl download",
        );
    }

    if !src_dir.exists() {
        println!("extracting {}", tarball.display());
        run(
            Command::new("tar")
                .arg("xf")
                .arg(&tarball)
                .arg("-C")
                .arg(&build_dir),
            "tar extract",
        );
    }

    // LGPL, shared, no CLI programs/docs. Keep it lean but functional.
    let mut configure_args: Vec<String> = vec![
        format!("--prefix={}", prefix.display()),
        "--enable-shared".into(),
        "--disable-static".into(),
        "--disable-programs".into(),
        "--disable-doc".into(),
        "--disable-htmlpages".into(),
        "--disable-manpages".into(),
        "--disable-gpl".into(),
        "--disable-nonfree".into(),
        "--disable-debug".into(),
    ];
    if cfg!(target_os = "macos") {
        // Hardware H.264 encoder/decoder — no GPL libx264 needed.
        configure_args.push("--enable-videotoolbox".into());
    }

    println!(
        "configuring FFmpeg {FFMPEG_VERSION} (LGPL, shared) -> {}",
        prefix.display()
    );
    run(
        Command::new("./configure")
            .args(&configure_args)
            .current_dir(&src_dir),
        "configure",
    );

    let jobs = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    println!("building with -j{jobs} (this takes a few minutes the first time)");
    run(
        Command::new("make")
            .arg(format!("-j{jobs}"))
            .current_dir(&src_dir),
        "make",
    );
    run(
        Command::new("make").arg("install").current_dir(&src_dir),
        "make install",
    );

    println!(
        "\n✓ bundled FFmpeg {FFMPEG_VERSION} installed at {}\n\
         The workspace .cargo/config.toml already points FFMPEG_PKG_CONFIG_PATH here,\n\
         so `cargo run -p spacetime-app --features video` will link it.",
        prefix.display()
    );
}
