//! `cargo xtask dev`: two participants on one machine.
//!
//! Starts the frontend dev server and two copies of the app, each with its own
//! recordings folder. They use generated sound and pictures, and connect
//! directly, unless `--real` asks for real devices and the real network.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, exit};
use std::time::Duration;

const VITE_PORT: u16 = 1420;

fn vite_is_up() -> bool {
    // Vite binds only one of these, depending on the system.
    ["127.0.0.1", "[::1]"].iter().any(|host| {
        let addr = format!("{host}:{VITE_PORT}").parse().unwrap();
        TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
    })
}

fn run_or_exit(command: &mut Command) {
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("{command:?} failed: {status}");
            exit(1);
        }
        Err(e) => {
            eprintln!("{command:?}: {e}");
            exit(1);
        }
    }
}

/// WebKitGTK keeps its per-app sockets in `XDG_RUNTIME_DIR`, and two copies of
/// one app sharing them end up driving each other's windows. Give each its own,
/// with the desktop's display and audio sockets linked in.
#[cfg(target_os = "linux")]
fn isolate(command: &mut Command, home: &Path) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let runtime = home.join("runtime");
    std::fs::remove_dir_all(&runtime).ok();
    std::fs::create_dir_all(&runtime).expect("create runtime dir");
    std::fs::set_permissions(&runtime, PermissionsExt::from_mode(0o700)).ok();
    if let Some(real) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
        for socket in [display.as_str(), "pipewire-0", "pulse"] {
            if real.join(socket).exists() {
                symlink(real.join(socket), runtime.join(socket)).ok();
            }
        }
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            let bus = format!("unix:path={}", real.join("bus").display());
            command.env("DBUS_SESSION_BUS_ADDRESS", bus);
        }
    }
    command.env("XDG_RUNTIME_DIR", runtime);
    for (var, sub) in [
        ("XDG_DATA_HOME", "data"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        command.env(var, home.join(sub));
    }
}

#[cfg(not(target_os = "linux"))]
fn isolate(_: &mut Command, _: &Path) {}

fn launch(binary: &Path, who: &str, real: bool) -> Child {
    let home = std::env::temp_dir().join(format!("spacetime-dev-{who}"));
    let mut command = Command::new(binary);
    isolate(&mut command, &home);
    command.env("SPACETIME_DIR", home.join("recordings"));
    if !real {
        command
            .env("SPACETIME_SYNTHETIC", "1")
            .env("SPACETIME_LOCAL", "1");
    }
    println!("{who}: recordings in {}", home.join("recordings").display());
    command.spawn().unwrap_or_else(|e| {
        eprintln!("starting {}: {e}", binary.display());
        exit(1)
    })
}

pub fn run() {
    let real = std::env::args().any(|a| a == "--real");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    run_or_exit(
        Command::new("cargo")
            .args(["build", "-p", "spacetime-app"])
            .current_dir(root),
    );

    // Not through npm: killing that would leave Vite itself running.
    let ui = root.join("src-ui");
    let vite_js = ui.join("node_modules/vite/bin/vite.js");
    if !vite_js.exists() {
        eprintln!("Run `npm ci` in {} first.", ui.display());
        exit(1);
    }
    let mut vite = (!vite_is_up()).then(|| {
        Command::new("node")
            .arg(&vite_js)
            .current_dir(&ui)
            .spawn()
            .expect("start the frontend dev server")
    });
    for _ in 0..60 {
        if vite_is_up() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    let target = std::env::var_os("CARGO_TARGET_DIR").map_or(root.join("target"), PathBuf::from);
    let binary = target
        .join("debug")
        .join(format!("spacetime-app{}", std::env::consts::EXE_SUFFIX));
    if !binary
        .with_file_name(format!("spacetime-encoder{}", std::env::consts::EXE_SUFFIX))
        .exists()
    {
        println!("No video: build it with `cargo build -p spacetime-encoder`.");
    }
    let mut apps = ["host", "guest"].map(|who| launch(&binary, who, real));
    for app in &mut apps {
        let _ = app.wait();
    }
    if let Some(vite) = &mut vite {
        let _ = vite.kill();
    }
}
