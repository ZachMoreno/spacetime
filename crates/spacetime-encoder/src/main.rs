//! `spacetime-encoder` — camera capture and H.264 encoding, in its own process.
//!
//! # Why this is a separate binary
//!
//! The app links LiveKit, whose `libwebrtc.a` statically contains its own
//! FFmpeg and exports its symbols globally: `avcodec_open2`, `av_frame_alloc`
//! and friends. Link FFmpeg into the same binary and those symbols win — the
//! app's encoder calls bind to WebRTC's copy, which is a decode-only build with
//! no H.264 encoder in it, compiled against different headers than the ones the
//! bindings were generated from. The result is video that silently never
//! records, on top of struct layouts that do not agree.
//!
//! No amount of link ordering makes two FFmpeg copies in one address space
//! safe. So the app links none: it runs this binary and reads the encoded bytes
//! off its stdout, exactly as it would read them from a callback.
//!
//! # Protocol
//!
//! - `spacetime-encoder probe` — print the camera's geometry as JSON and exit,
//!   so the caller can write the track manifest before capture starts.
//! - `spacetime-encoder stream` — write a fragmented-MP4 byte stream to stdout
//!   until stdin closes.
//!
//! Both accept `--synthetic` (or `SPACETIME_ENCODER_SYNTHETIC=1`) to generate a
//! test pattern instead of opening a camera.
//!
//! Closing stdin is the stop signal, rather than a signal proper: it works the
//! same on Windows, and it lets the encoder finish its current fragment and
//! write the container's trailer instead of dying mid-file.

use spacetime_capture::{Source, SourceHandle};
use spacetime_encode::{EncodedCameraSource, SyntheticVideoSource};
use std::io::{Read, Write};
use std::sync::mpsc;

/// Frame geometry, printed by `probe` and used to build the track manifest.
struct Geometry {
    width: u32,
    height: u32,
    fps: f32,
}

impl Geometry {
    fn to_json(&self) -> String {
        format!(
            r#"{{"width":{},"height":{},"fps":{}}}"#,
            self.width, self.height, self.fps
        )
    }
}

fn usage() -> ! {
    eprintln!(
        "usage:\n  \
         spacetime-encoder probe [--synthetic]\n  \
         spacetime-encoder stream [--synthetic]\n\n\
         `--synthetic` substitutes a generated test pattern for the camera, for\n\
         machines that have none."
    );
    std::process::exit(2)
}

fn synthetic_source() -> SyntheticVideoSource {
    SyntheticVideoSource::pattern(1280, 720, 30)
}

fn geometry(synthetic: bool) -> Result<Geometry, String> {
    let info = if synthetic {
        synthetic_source().info()
    } else {
        EncodedCameraSource::default_camera()
            .map_err(|e| e.to_string())?
            .info()
    };
    let params = info.video.ok_or("source reported no video parameters")?;
    Ok(Geometry {
        width: params.width,
        height: params.height,
        fps: params.frame_rate,
    })
}

/// Start the source, writing everything it produces to stdout.
fn stream(synthetic: bool) -> Result<(), String> {
    // Every write goes straight out: the app is reading this pipe live, and a
    // buffer here would reintroduce exactly the latency the encoder settings
    // were tuned to avoid.
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let sink = Box::new(move |bytes: Vec<u8>| {
        let _ = tx.send(bytes);
    });

    let handle: SourceHandle = if synthetic {
        Box::new(synthetic_source()).start(sink)
    } else {
        Box::new(EncodedCameraSource::default_camera().map_err(|e| e.to_string())?).start(sink)
    }
    .map_err(|e| e.to_string())?;

    // Closing stdin means "stop". Watch it on its own thread so the byte pump
    // below stays responsive.
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        loop {
            match std::io::stdin().read(&mut buf) {
                Ok(0) | Err(_) => break, // EOF or a broken pipe: the app is done
                Ok(_) => continue,       // nothing is sent to us; ignore it
            }
        }
        let _ = stop_tx.send(());
    });

    let mut out = std::io::stdout().lock();
    loop {
        // Stop as soon as stdin closes, but drain whatever is already encoded.
        if stop_rx.try_recv().is_ok() {
            break;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(bytes) => {
                out.write_all(&bytes).map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // Stopping the source flushes the encoder, which emits the last fragment
    // and the container trailer through the same channel.
    handle.stop();
    while let Ok(bytes) = rx.try_recv() {
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The environment variable exists so a caller that does not control the
    // command line — the app, or a test driving it — can still ask for the
    // test pattern on a machine with no camera.
    let synthetic = args.iter().any(|a| a == "--synthetic")
        || std::env::var("SPACETIME_ENCODER_SYNTHETIC").as_deref() == Ok("1");

    let result = match args.first().map(String::as_str) {
        Some("probe") => geometry(synthetic).map(|g| println!("{}", g.to_json())),
        Some("stream") => stream(synthetic),
        _ => usage(),
    };

    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
