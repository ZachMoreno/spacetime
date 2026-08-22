mod dev;
mod stage_bundle;
mod vendor_ffmpeg;

fn main() {
    let cmd = std::env::args().nth(1);
    match cmd.as_deref() {
        Some("dev") | None => dev::run(),
        Some("stage-bundle") => {
            let prefix = std::env::args().skip_while(|a| a != "--prefix").nth(1);
            stage_bundle::run(prefix);
        }
        Some("vendor-ffmpeg") => {
            let force = std::env::args().any(|a| a == "--force");
            vendor_ffmpeg::run_vendor(force);
        }
        Some(other) => eprintln!(
            "unknown command: {other}\n\nusage:\n  \
             cargo xtask dev [room]\n  \
             cargo xtask vendor-ffmpeg [--force]\n  \
             cargo xtask stage-bundle [--prefix <dir>]"
        ),
    }
}
