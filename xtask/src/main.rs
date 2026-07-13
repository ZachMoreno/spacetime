mod dev;
mod vendor_ffmpeg;

fn main() {
    let cmd = std::env::args().nth(1);
    match cmd.as_deref() {
        Some("dev") | None => dev::run(),
        Some("vendor-ffmpeg") => {
            let force = std::env::args().any(|a| a == "--force");
            vendor_ffmpeg::run_vendor(force);
        }
        Some(other) => eprintln!(
            "unknown command: {other}\n\nusage:\n  cargo xtask dev [room]\n  cargo xtask vendor-ffmpeg [--force]"
        ),
    }
}
