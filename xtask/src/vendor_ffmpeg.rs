//! `cargo xtask vendor-ffmpeg` — build a bundled, LGPL FFmpeg from source.
//!
//! Spacetime's video encoder links FFmpeg, but we do not assume it is installed
//! on the machine. This builds a pinned FFmpeg into `third_party/ffmpeg/` and
//! the workspace `.cargo/config.toml` points `FFMPEG_PKG_CONFIG_PATH` there, so
//! `cargo build --features video` just works with nothing installed system-wide.
//!
//! The build is LGPL (`--disable-gpl`), so it has no `libx264` and every
//! platform needs its own H.264 encoder arranged for it:
//!
//! - **macOS** — `h264_videotoolbox`, provided by the OS. Nothing to install.
//! - **Windows** — `h264_mf`, Media Foundation, likewise provided by the OS.
//! - **Linux** — nothing universal exists. Hardware encoders (VAAPI, NVENC)
//!   depend on the user's GPU and drivers *and* would become load-time
//!   dependencies of libavcodec, so the build links **OpenH264**
//!   (BSD-licensed, LGPL-compatible) as a software encoder that always works.
//!   It ships in the installer alongside FFmpeg's own libraries.
//!
//! Getting this wrong is invisible until runtime: an LGPL build with no usable
//! H.264 encoder configures, compiles, links, and then fails the moment someone
//! presses record.
//!
//! Requirements: a C toolchain, `make`, `curl`, and `tar` — all present in Xcode
//! Command Line Tools on macOS. Linux additionally needs OpenH264's headers
//! (`libopenh264-dev` on Debian/Ubuntu).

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
    // Each platform needs an H.264 encoder that is not GPL libx264.
    if cfg!(target_os = "macos") {
        // Hardware, provided by the OS.
        configure_args.push("--enable-videotoolbox".into());
        // Record the libraries' own names as `@rpath/libavcodec.61.dylib`
        // rather than an absolute path into this build directory. Without it
        // every binary that links them hardcodes a path that exists only on the
        // machine that built them, and the bundled copies inside the .app are
        // never loaded.
        configure_args.push("--install-name-dir=@rpath".into());
    } else if cfg!(target_os = "windows") {
        // Media Foundation, provided by the OS.
        configure_args.push("--enable-mediafoundation".into());
    } else {
        // No universal hardware encoder on Linux, so link OpenH264 (BSD) and
        // let it work everywhere. VAAPI is deliberately left off: enabling it
        // makes libva a hard load-time dependency of libavcodec, which would
        // stop the app starting on any machine without it, to buy hardware
        // encoding only on machines whose drivers cooperate.
        configure_args.push("--enable-libopenh264".into());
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

    verify_h264_encoder(&src_dir);

    println!(
        "\n✓ bundled FFmpeg {FFMPEG_VERSION} installed at {}\n\
         The workspace .cargo/config.toml already points FFMPEG_PKG_CONFIG_PATH here,\n\
         so `cargo run -p spacetime-app --features video` will link it.",
        prefix.display()
    );
}

/// Fail the vendoring if the configured build has no H.264 encoder.
///
/// `configure` happily produces an FFmpeg with no way to encode H.264 — a
/// missing OpenH264 on Linux just silently drops `libopenh264`. Catching it
/// here turns a bug that only shows up when a user presses record into a build
/// failure.
fn verify_h264_encoder(src_dir: &Path) {
    const H264_ENCODERS: &[&str] = &["H264_VIDEOTOOLBOX", "H264_MF", "LIBOPENH264", "H264_VAAPI"];

    // FFmpeg 5.1 moved the per-codec flags out of config.h; read both.
    let config_h: String = ["config_components.h", "config.h"]
        .iter()
        .filter_map(|name| std::fs::read_to_string(src_dir.join(name)).ok())
        .collect();
    let found: Vec<&str> = H264_ENCODERS
        .iter()
        .copied()
        .filter(|name| config_h.contains(&format!("CONFIG_{name}_ENCODER 1")))
        .collect();

    if found.is_empty() {
        eprintln!(
            "\nThis FFmpeg has no H.264 encoder, so recording video would fail at\n\
             runtime. Looked for: {H264_ENCODERS:?}.\n\
             On Linux, install OpenH264's headers (libopenh264-dev on Debian/Ubuntu)\n\
             and rebuild with `cargo xtask vendor-ffmpeg --force`; {} records what\n\
             configure decided and why.",
            src_dir.join("ffbuild/config.log").display()
        );
        std::process::exit(1);
    }
    println!("H.264 encoders in this build: {}", found.join(", "));
}
