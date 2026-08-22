//! `cargo xtask stage-ffmpeg` — copy FFmpeg's runtime libraries next to the app
//! so they can be bundled into an installer.
//!
//! The video build links FFmpeg dynamically (LGPL: users must be able to swap
//! the libraries), which means the shipped app has to carry them. Tauri bundles
//! whatever is listed in `bundle.resources`, so this stages the libraries into
//! one fixed directory the config can name — `crates/spacetime-app/ffmpeg-libs`
//! — rather than encoding version numbers and per-platform prefixes there.
//!
//! Symlinks are resolved to real files named after their SONAME
//! (`libavcodec.so.61`, `libavcodec.61.dylib`), because that is the name the
//! dynamic loader looks for at runtime and installers do not preserve links.

use std::path::{Path, PathBuf};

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

/// Where the app expects staged libraries. Gitignored; rebuilt on demand.
pub fn stage_dir() -> PathBuf {
    repo_root().join("crates/spacetime-app/ffmpeg-libs")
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

    if staged == 0 {
        eprintln!(
            "found {} but it contains no FFmpeg libraries to stage",
            prefix.display()
        );
        std::process::exit(1);
    }
    println!(
        "staged {staged} FFmpeg librar{} from {} into {}",
        if staged == 1 { "y" } else { "ies" },
        prefix.display(),
        dest.display()
    );
}
