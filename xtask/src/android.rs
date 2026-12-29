//! `cargo xtask android`: an APK for 64-bit ARM phones.
//!
//! Needs `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME`. On ARM Linux, run
//! `scripts/android-on-arm-linux.sh` once first.

use std::path::{Path, PathBuf};
use std::process::{Command, exit};

fn required(variable: &str) -> PathBuf {
    match std::env::var_os(variable).map(PathBuf::from) {
        Some(path) if path.is_dir() => path,
        _ => {
            eprintln!("Set {variable} to an installed copy. See CONTRIBUTING.md.");
            exit(1);
        }
    }
}

fn run_or_exit(command: &mut Command) {
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("{command:?}: {e}");
            exit(1);
        }
    }
}

pub fn run() {
    let flag = |name| std::env::args().any(|a| a == name);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let app = root.join("crates/spacetime-app");
    let (sdk, ndk) = (required("ANDROID_HOME"), required("NDK_HOME"));
    required("JAVA_HOME");

    let tauri = root
        .join("src-ui/node_modules/.bin")
        .join(if cfg!(windows) { "tauri.cmd" } else { "tauri" });
    let mut build = Command::new(tauri);
    build
        .args(["android", "build", "--apk", "--ci", "--target", "aarch64"])
        .current_dir(&app)
        .env("ANDROID_NDK_HOME", &ndk)
        // One library in the app uses C++, so it can carry its own copy.
        .env("CXXSTDLIB_aarch64_linux_android", "c++_static");
    if flag("--debug") {
        build.arg("--debug");
    }
    if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        // Gradle would otherwise download an x86-64 copy.
        let mut versions: Vec<_> = std::fs::read_dir(sdk.join("build-tools"))
            .expect("read build-tools")
            .flatten()
            .map(|e| e.path().join("aapt2"))
            .collect();
        versions.sort();
        let aapt2 = versions.pop().expect("an installed build-tools");
        build.env("ORG_GRADLE_PROJECT_android.aapt2FromMavenOverride", aapt2);
    }
    run_or_exit(&mut build);

    let kind = if flag("--debug") { "debug" } else { "release" };
    let apk = app.join(format!(
        "gen/android/app/build/outputs/apk/universal/{kind}/app-universal-{kind}.apk"
    ));
    println!("{}", apk.display());
    if flag("--install") {
        run_or_exit(Command::new("adb").args(["install", "-r"]).arg(&apk));
    }
}
