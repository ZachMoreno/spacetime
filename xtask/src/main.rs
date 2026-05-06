mod dev;

fn main() {
    let cmd = std::env::args().nth(1);
    match cmd.as_deref() {
        Some("dev") | None => dev::run(),
        Some(other) => eprintln!("unknown command: {other}\n\nusage: cargo xtask dev [room]"),
    }
}
