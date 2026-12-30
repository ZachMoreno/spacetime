//! `cargo xtask stage-bundle` — collect everything that ships beside the app.
//!
//! Two things travel with the installer: the `spacetime-encoder` helper (the
//! app links no FFmpeg of its own, see `crates/spacetime-app/src/sidecar.rs`)
//! and the FFmpeg libraries that helper loads. Linking is dynamic because the
//! bundled FFmpeg is LGPL and users must be able to swap those libraries.
//!
//! Tauri bundles whatever `bundle.resources` names, so both are staged into one
//! fixed directory — `crates/spacetime-app/bundled` — rather than encoding
//! version numbers and per-platform prefixes in the Tauri config.
//!
//! Symlinks are resolved to real files named after their SONAME
//! (`libavcodec.so.61`, `libavcodec.61.dylib`), because that is the name the
//! dynamic loader looks for at runtime and installers do not preserve links.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Libraries FFmpeg links that a user's machine cannot be assumed to have.
/// OpenH264 is Linux's only portable H.264 encoder here, so libavcodec has a
/// hard dependency on it and it has to travel with the app.
#[cfg(target_os = "linux")]
const EXTERNAL_DEPS: &[&str] = &["libopenh264"];

/// Library name stems FFmpeg installs. Anything else in the prefix is headers,
/// pkg-config files, or programs we disabled.
const LIB_STEMS: &[&str] = &[
    "avcodec",
    "avformat",
    "avutil",
    "avfilter",
    "avdevice",
    "swscale",
    "swresample",
    "postproc",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a parent")
        .to_path_buf()
}

/// Where the app expects its bundled payload. Gitignored; rebuilt on demand.
pub fn stage_dir() -> PathBuf {
    repo_root().join("crates/spacetime-app/bundled")
}

/// The FFmpeg install prefix to stage from: `--prefix` if given, else the
/// vendored build, else whatever `FFMPEG_PKG_CONFIG_PATH` points into.
fn resolve_prefix(explicit: Option<String>) -> PathBuf {
    if let Some(p) = explicit {
        return PathBuf::from(p);
    }
    let vendored = repo_root().join("third_party/ffmpeg");
    if vendored.join("lib").is_dir() {
        return vendored;
    }
    // .../lib/pkgconfig -> ...
    if let Ok(pc) = std::env::var("FFMPEG_PKG_CONFIG_PATH")
        && let Some(prefix) = Path::new(&pc).parent().and_then(Path::parent)
    {
        return prefix.to_path_buf();
    }
    vendored
}

/// True for exactly the file name the dynamic loader asks for at runtime: the
/// SONAME. FFmpeg installs each library three times over — `libavcodec.so`
/// (a development symlink), `libavcodec.so.61` (the SONAME) and
/// `libavcodec.so.61.19.100` (the real file) — and staging more than one of
/// them just doubles what every user downloads.
fn should_stage(name: &str) -> bool {
    let one_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());

    for stem in LIB_STEMS {
        // Linux: libavcodec.so.61
        if let Some(rest) = name.strip_prefix(&format!("lib{stem}.so.")) {
            return one_number(rest);
        }
        // macOS: libavcodec.61.dylib
        if let Some(rest) = name
            .strip_prefix(&format!("lib{stem}."))
            .and_then(|r| r.strip_suffix(".dylib"))
        {
            return one_number(rest);
        }
        // Windows: avcodec-61.dll
        if let Some(rest) = name
            .strip_prefix(&format!("{stem}-"))
            .and_then(|r| r.strip_suffix(".dll"))
        {
            return one_number(rest);
        }
    }
    false
}

pub fn run(prefix: Option<String>) {
    let prefix = resolve_prefix(prefix);
    // Windows puts DLLs in bin/, everything else in lib/ — except Debian and
    // Ubuntu, which nest a multiarch directory under it, so `--prefix /usr`
    // works on the distros a Linux contributor is most likely to be on.
    let mut sources = vec![prefix.join("lib"), prefix.join("bin")];
    if let Ok(entries) = std::fs::read_dir(prefix.join("lib")) {
        sources.extend(
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.to_string_lossy().contains("-linux-gnu")),
        );
    }
    let dest = stage_dir();

    if !sources.iter().any(|d| d.is_dir()) {
        eprintln!(
            "no FFmpeg found at {} — run `cargo xtask vendor-ffmpeg`, or pass\n\
             `--prefix <dir>` / set FFMPEG_PKG_CONFIG_PATH to an existing install.",
            prefix.display()
        );
        std::process::exit(1);
    }

    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(&dest).expect("create staging dir");

    let mut staged = 0usize;
    for dir in sources.iter().filter(|d| d.is_dir()) {
        for entry in std::fs::read_dir(dir)
            .expect("read FFmpeg lib dir")
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().to_string();
            if !should_stage(&name) {
                continue;
            }
            // Resolve symlinks: copy the real bytes under the link's name.
            let from = std::fs::canonicalize(entry.path()).unwrap_or_else(|_| entry.path());
            if from.is_dir() {
                continue;
            }
            std::fs::copy(&from, dest.join(&name))
                .unwrap_or_else(|e| panic!("copy {} -> {}: {e}", from.display(), name));
            staged += 1;
        }
    }

    staged += stage_external_deps(&dest);
    find_each_other(&dest);
    staged += stage_helper(&dest);

    if staged == 0 {
        eprintln!(
            "found {} but it contains no FFmpeg libraries to stage",
            prefix.display()
        );
        std::process::exit(1);
    }
    println!(
        "staged {staged} file(s) from {} into {}",
        prefix.display(),
        dest.display()
    );
}

/// Copy the non-system libraries FFmpeg links into the staging directory.
///
/// FFmpeg's own libraries are only half the story: `libavcodec` links
/// `libopenh264` on Linux, and a machine without it cannot even load the app.
/// Reading the dependencies off the built library is more honest than listing
/// paths that vary by distribution.
#[cfg(target_os = "linux")]
fn stage_external_deps(dest: &Path) -> usize {
    let mut copied = 0;
    let staged: Vec<PathBuf> = std::fs::read_dir(dest)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();

    for lib in staged {
        let Ok(out) = Command::new("ldd").arg(&lib).output() else {
            continue;
        };
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            // "\tlibopenh264.so.7 => /lib/x86_64-linux-gnu/libopenh264.so.7 (0x...)"
            let Some((name, rest)) = line.trim().split_once(" => ") else {
                continue;
            };
            if !EXTERNAL_DEPS.iter().any(|d| name.starts_with(d)) {
                continue;
            }
            let from = rest.split_whitespace().next().unwrap_or_default();
            let to = dest.join(name);
            if from.is_empty() || to.exists() {
                continue;
            }
            match std::fs::copy(from, &to) {
                Ok(_) => {
                    println!("staged {name} (linked by {})", lib.display());
                    copied += 1;
                }
                Err(e) => eprintln!("could not stage {name} from {from}: {e}"),
            }
        }
    }
    copied
}

/// macOS uses VideoToolbox and Windows Media Foundation, both provided by the
/// OS, so FFmpeg links nothing there that needs to travel with the app.
#[cfg(not(target_os = "linux"))]
fn stage_external_deps(_dest: &Path) -> usize {
    0
}

/// Have each library look for the others beside itself. The helper's own search
/// path only covers what it links directly, not what those libraries link.
#[cfg(target_os = "linux")]
fn find_each_other(dest: &Path) {
    let libraries = std::fs::read_dir(dest)
        .expect("read staging dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().contains(".so"));
    for lib in libraries {
        let done = Command::new("patchelf")
            .args(["--set-rpath", "$ORIGIN"])
            .arg(&lib)
            .status();
        if !done.is_ok_and(|s| s.success()) {
            eprintln!("patchelf failed on {}; is it installed?", lib.display());
            std::process::exit(1);
        }
    }
}

/// FFmpeg is built to look in `@rpath` on macOS, which the helper sets, and
/// Windows looks beside the program.
#[cfg(not(target_os = "linux"))]
fn find_each_other(_dest: &Path) {}

/// Copy the encoder helper in, if it has been built. Release builds win over
/// debug ones, since that is what an installer ships.
fn stage_helper(dest: &Path) -> usize {
    let name = if cfg!(windows) {
        "spacetime-encoder.exe"
    } else {
        "spacetime-encoder"
    };
    let root = repo_root();
    for profile in ["release", "debug"] {
        let built = root.join("target").join(profile).join(name);
        if !built.is_file() {
            continue;
        }
        match std::fs::copy(&built, dest.join(name)) {
            Ok(_) => {
                println!("staged {name} ({profile} build)");
                return 1;
            }
            Err(e) => eprintln!("could not stage {name}: {e}"),
        }
    }
    eprintln!(
        "no {name} built — the installer will record audio only.\n\
         Build it first: cargo build --release -p spacetime-encoder"
    );
    0
}
