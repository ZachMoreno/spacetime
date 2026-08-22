//! The app's side of the encoder helper: spawn it, read video off the pipe,
//! stop it cleanly.
//!
//! This is the seam the FFmpeg symbol collision forced, so it is worth testing
//! as a seam: a real helper process, real pipes, real encoded bytes. The helper
//! is asked for its test pattern, so no camera is involved.

use spacetime_app::sidecar::SidecarCameraSource;
use spacetime_capture::Source;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Locate the helper built alongside the tests, or skip: an audio-only build
/// (no FFmpeg available) does not produce one.
fn helper() -> Option<std::path::PathBuf> {
    // target/debug/deps/<test binary> -> target/debug/spacetime-encoder
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.parent()?.join(if cfg!(windows) {
        "spacetime-encoder.exe"
    } else {
        "spacetime-encoder"
    });
    if path.exists() {
        Some(path)
    } else {
        eprintln!("skipping: no encoder helper at {}", path.display());
        None
    }
}

/// Top-level MP4 box names, so the bytes can be checked for structure rather
/// than merely for length.
fn boxes(bytes: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut at = 0usize;
    while at + 8 <= bytes.len() {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        names.push(String::from_utf8_lossy(&bytes[at + 4..at + 8]).to_string());
        match size {
            0 => break,
            n if n < 8 => break,
            n => at += n,
        }
    }
    names
}

#[test]
fn video_arrives_from_the_helper_process() {
    // SAFETY: single-threaded, before any thread that reads the environment.
    unsafe { std::env::set_var("SPACETIME_ENCODER_SYNTHETIC", "1") };
    let Some(exe) = helper() else { return };

    let source = SidecarCameraSource::probe(&exe).expect("probe the helper");
    let params = source.info().video.expect("video parameters");
    assert!(params.width > 0 && params.height > 0);
    assert_eq!(params.codec, "h264");
    assert_eq!(params.container, "fmp4");

    let received = Arc::new(Mutex::new(Vec::new()));
    let sink_bytes = received.clone();
    let handle = Box::new(source)
        .start(Box::new(move |bytes| {
            sink_bytes.lock().unwrap().extend_from_slice(&bytes)
        }))
        .expect("start the helper");

    // Long enough for the encoder to emit its header and at least one fragment
    // (fragments are capped at one second).
    std::thread::sleep(Duration::from_millis(2500));
    let while_running = received.lock().unwrap().len();

    // Stopping closes the helper's stdin, which makes it flush and exit rather
    // than die mid-fragment.
    handle.stop();
    let complete = received.lock().unwrap().clone();

    assert!(
        while_running > 0,
        "no video arrived while the helper was running"
    );
    assert!(
        complete.len() >= while_running,
        "bytes went missing when stopping: {} then {}",
        while_running,
        complete.len()
    );
    let names = boxes(&complete);
    assert_eq!(names.first().map(String::as_str), Some("ftyp"), "{names:?}");
    assert!(names.iter().any(|b| b == "moov"), "{names:?}");
    assert!(
        names.iter().any(|b| b == "moof"),
        "no video data: {names:?}"
    );
}
