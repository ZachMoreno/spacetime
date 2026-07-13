use livekit_api::access_token::{AccessToken, VideoGrants};
use std::{
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const API_KEY: &str = "devkey";
const API_SECRET: &str = "secret";
const CONTAINER: &str = "livekit-dev";
const LIVEKIT_IMAGE: &str = "livekit/livekit-server:v1.11";
const LIVEKIT_PORT: u16 = 7880;
const VITE_PORT: u16 = 1420;

fn make_token(identity: &str, room: &str) -> String {
    AccessToken::with_api_key(API_KEY, API_SECRET)
        .with_identity(identity)
        .with_name(identity)
        .with_ttl(Duration::from_secs(3600))
        .with_grants(VideoGrants {
            room_join: true,
            room: room.to_string(),
            can_publish: true,
            can_subscribe: true,
            ..Default::default()
        })
        .to_jwt()
        .expect("token generation failed")
}

fn spawn_in_terminal(_title: &str, cmd: &str) -> bool {
    // +new-tab sends IPC to the running Ghostty instance and exits immediately.
    // Use status() so we know if it actually succeeded before falling back.
    // No GHOSTTY_SOCKET check — works from outside Ghostty too if it's running.
    let tab_ok = Command::new("ghostty")
        .args(["+new-tab", "--", "bash", "-c", cmd])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if tab_ok {
        return true;
    }

    // Ghostty not running or +new-tab failed — open a new window instead
    if Command::new("ghostty")
        .args(["-e", "bash", "-c", cmd])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
    {
        return true;
    }

    #[cfg(target_os = "macos")]
    {
        let escaped = cmd.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            r#"set cmd to "bash -c \"{escaped}\""
if application "iTerm" is running then
    tell application "iTerm"
        tell current window
            create tab with default profile command cmd
        end tell
    end tell
else
    tell application "iTerm"
        create window with default profile command cmd
    end tell
end if"#
        );
        if Command::new("osascript")
            .args(["-e", &script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return true;
        }
    }

    false
}

fn port_open(port: u16) -> bool {
    let timeout = Duration::from_millis(200);
    // try both IPv4 and IPv6 — Vite on Linux often binds to ::1
    TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), timeout).is_ok()
        || TcpStream::connect_timeout(&format!("[::1]:{port}").parse().unwrap(), timeout).is_ok()
}

fn wait_for_port(port: u16, label: &str) {
    print!("waiting for {label}");
    loop {
        if port_open(port) {
            println!(" ready");
            return;
        }
        print!(".");
        std::io::Write::flush(&mut std::io::stdout()).ok();
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn stop_existing() {
    Command::new("docker")
        .args(["rm", "-f", CONTAINER])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok();
}

fn kill_existing_apps() {
    // Kill stale app + WebKit child processes from previous runs.
    // WebKitWebProcess children outlive the parent and corrupt IPC for new instances.
    for pat in &["spacetime-app", "WebKitWebProcess"] {
        Command::new("pkill")
            .args(["-f", pat])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok();
    }
    std::thread::sleep(Duration::from_millis(500));
}

fn verify_livekit() {
    // LiveKit serves HTTP on the same port — a 404 or 200 means it's alive;
    // a connection-refused or non-HTTP response means something is wrong.
    let output = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "3",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            &format!("http://127.0.0.1:{LIVEKIT_PORT}/"),
        ])
        .output();

    match output {
        Ok(out) => {
            let code = String::from_utf8_lossy(&out.stdout);
            eprintln!("LiveKit HTTP check: {code}");
        }
        Err(e) => eprintln!("LiveKit HTTP check failed (curl not found?): {e}"),
    }
}

const LIVEKIT_CONFIG_PATH: &str = "/tmp/livekit-dev.yaml";

// No external STUN — host candidates resolve instantly for local dev.
const LIVEKIT_CONFIG: &str = "\
port: 7880
rtc:
  tcp_port: 7881
  port_range_start: 7882
  port_range_end: 7882
  use_external_ip: false
  stun_servers: []
keys:
  devkey: secret
log_level: info
";

fn write_livekit_config() {
    std::fs::write(LIVEKIT_CONFIG_PATH, LIVEKIT_CONFIG)
        .expect("failed to write livekit dev config");
}

// On macOS, Docker Desktop runs in a VM so --network host exposes the VM's
// localhost, not the Mac's. Map ports explicitly instead.
#[cfg(target_os = "macos")]
const DOCKER_NET_ARGS: &[&str] = &["-p", "7880:7880", "-p", "7881:7881", "-p", "7882:7882"];
#[cfg(not(target_os = "macos"))]
const DOCKER_NET_ARGS: &[&str] = &["--network", "host"];

fn start_livekit() {
    write_livekit_config();

    #[cfg(target_os = "macos")]
    let net = "-p 7880:7880 -p 7881:7881 -p 7882:7882";
    #[cfg(not(target_os = "macos"))]
    let net = "--network host";

    let cmd = format!(
        "docker run --rm --name {CONTAINER} {net} \
         -v {LIVEKIT_CONFIG_PATH}:/etc/livekit.yaml \
         {LIVEKIT_IMAGE} --config /etc/livekit.yaml; \
         echo; echo 'LiveKit stopped — press enter to close.'; read"
    );

    if spawn_in_terminal("LiveKit", &cmd) {
        return;
    }

    // fallback: detached
    let vol = format!("{LIVEKIT_CONFIG_PATH}:/etc/livekit.yaml");
    let mut args = vec!["run", "-d", "--rm", "--name", CONTAINER];
    args.extend_from_slice(DOCKER_NET_ARGS);
    args.extend_from_slice(&["-v", &vol, LIVEKIT_IMAGE, "--config", "/etc/livekit.yaml"]);
    Command::new("docker")
        .args(&args)
        .status()
        .expect("docker not found");
}

fn start_vite(root: &Path) {
    let src_ui = root.join("src-ui");
    let cmd = format!(
        "cd '{}' && npm run dev; echo; echo 'Vite stopped — press enter to close.'; read",
        src_ui.display()
    );
    if !spawn_in_terminal("Vite", &cmd) {
        eprintln!("no terminal found — start Vite manually: cd src-ui && npm run dev");
    }
}

fn app_binary(root: &Path) -> PathBuf {
    root.join("target/debug/spacetime-app")
}

fn build_app(root: &Path) {
    eprintln!("building spacetime-app...");
    let status = Command::new("cargo")
        .args(["build", "-p", "spacetime-app"])
        .current_dir(root)
        .status()
        .expect("cargo not found");
    if !status.success() {
        eprintln!("build failed");
        std::process::exit(1);
    }
}

#[allow(clippy::zombie_processes)] // xtask exits after spawning; children are reparented to init
fn spawn_app(binary: &Path, instance: usize) {
    // Each instance needs an isolated XDG_RUNTIME_DIR — WebKitGTK places its
    // UI↔WebContent IPC sockets there. Sharing causes the second instance's
    // WebContent process to attach to the wrong UI process and drop all events.
    //
    // The session D-Bus socket ("bus") must NOT be symlinked here — WebKitGTK
    // registers process-management service names on the session bus, and two
    // instances competing for the same name kills the first instance's WebContent.
    // D-Bus is reached instead via DBUS_SESSION_BUS_ADDRESS (explicit path so it
    // works even when systemd socket-activates the bus without exporting the env var).
    //
    // Wayland and audio sockets ARE symlinked so the compositor and PipeWire
    // remain reachable (needed for correct DPI/scale detection and media I/O).
    let base = std::env::temp_dir().join(format!("spacetime-dev-{instance}"));
    let runtime = base.join("runtime");

    // Wipe the runtime dir on every launch — stale WebKit IPC sockets from a
    // crashed previous run would be picked up and cause immediate attach failures.
    std::fs::remove_dir_all(&runtime).ok();
    std::fs::create_dir_all(&runtime).ok();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).ok();
    }

    for sub in &["data", "config", "cache"] {
        std::fs::create_dir_all(base.join(sub)).ok();
    }

    let mut cmd = Command::new(binary);
    cmd.env("RUST_LOG", "livekit=debug,spacetime_wormhole=debug")
        .env("XDG_DATA_HOME", base.join("data"))
        .env("XDG_CONFIG_HOME", base.join("config"))
        .env("XDG_CACHE_HOME", base.join("cache"))
        .env("XDG_RUNTIME_DIR", &runtime);

    if let Ok(real_rt) = std::env::var("XDG_RUNTIME_DIR") {
        let real_rt = std::path::Path::new(&real_rt);

        // Symlink Wayland and audio sockets — skip missing ones silently.
        let wayland = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
        #[cfg(unix)]
        for name in &[wayland.as_str(), "pipewire-0", "pulse"] {
            let src = real_rt.join(name);
            if src.exists() {
                std::os::unix::fs::symlink(&src, runtime.join(name)).ok();
            }
        }

        // Expose D-Bus via env var rather than a socket symlink.
        if std::env::var("DBUS_SESSION_BUS_ADDRESS").is_err() {
            let bus = real_rt.join("bus");
            if bus.exists() {
                cmd.env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    format!("unix:path={}", bus.display()),
                );
            }
        }
    }

    cmd.stdout(Stdio::null())
        // keep stderr visible so connection errors surface
        .spawn()
        .expect("failed to spawn spacetime-app");
}

pub fn run() {
    let room = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "test-room".into());
    let root = std::env::current_dir().unwrap();

    eprintln!("stopping any existing livekit container...");
    stop_existing();
    eprintln!("killing any existing app processes...");
    kill_existing_apps();

    eprintln!("starting livekit ({LIVEKIT_IMAGE})...");
    start_livekit();
    wait_for_port(LIVEKIT_PORT, "LiveKit");
    verify_livekit();

    eprintln!("starting vite...");
    start_vite(&root);
    wait_for_port(VITE_PORT, "Vite");

    build_app(&root);
    let binary = app_binary(&root);

    eprintln!("opening two app windows...");
    spawn_app(&binary, 0);
    // small delay so both windows don't race on the same WebKit process
    std::thread::sleep(Duration::from_millis(500));
    spawn_app(&binary, 1);

    println!();
    println!("room:  {room}");
    println!("url:   ws://localhost:{LIVEKIT_PORT}");
    println!();
    println!("── user1 ──────────────────────────────────────────────────");
    println!("{}", make_token("user1", &room));
    println!();
    println!("── user2 ──────────────────────────────────────────────────");
    println!("{}", make_token("user2", &room));
    println!();
    println!("`docker stop {CONTAINER}` to shut down LiveKit.");
}
