//! `spacetime-encoder` — owns the camera, in its own process.
//!
//! The app links no FFmpeg. Keeping it here means a camera driver or codec that
//! crashes takes the picture with it and nothing else, and the LGPL libraries
//! stay replaceable.
//!
//! Most systems let only one program open a camera, so this one opens it once
//! and serves both uses: a small live picture all the time, and a full-quality
//! recording on request.
//!
//! # Protocol
//!
//! `spacetime-encoder run [--camera N]` writes frames to stdout, each a tag
//! byte, a big-endian `u32` length, and that many bytes:
//!
//! - `I` — once, first: the camera's geometry, as JSON.
//! - `P` — a live picture: `u16` width, `u16` height, then I420 planes.
//! - `M` — recorded fragmented-MP4 bytes.
//! - `E` — the recording is finished; its content is the reason, if it failed.
//!
//! It reads single-byte commands from stdin: `r` starts a recording, `s` stops
//! it. Closing stdin finishes any recording and exits, which works the same on
//! every platform and leaves no orphan holding the camera if the app dies.
//!
//! `spacetime-encoder list` prints the cameras as JSON.
//!
//! `--synthetic` (or `SPACETIME_ENCODER_SYNTHETIC=1`) substitutes a generated
//! test pattern, for machines with no camera. `SPACETIME_ENCODER_PATTERN=640x360@10`
//! changes its size and frame rate, for machines too slow for several at once.

use spacetime_encode::{
    CameraFrames, EncodeError, EncoderConfig, H264Encoder, RawFrame, camera_names, rgb_to_i420,
    shrink, test_pattern_frame,
};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const PREVIEW_WIDTH: u32 = 640;
const MAX_PREVIEW_FPS: u32 = 30;

enum Frames {
    Camera(CameraFrames),
    Pattern {
        cfg: EncoderConfig,
        index: usize,
        next: Instant,
    },
}

impl Frames {
    fn geometry(&self) -> EncoderConfig {
        match self {
            // Trust the camera's size, not its frame rate: some report 0.
            Self::Camera(c) => EncoderConfig::new(c.size().0, c.size().1, c.fps()),
            Self::Pattern { cfg, .. } => *cfg,
        }
    }

    fn next(&mut self) -> Result<RawFrame, EncodeError> {
        match self {
            Self::Camera(c) => c.next_frame(),
            Self::Pattern { cfg, index, next } => {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                *next = (*next + Duration::from_secs(1) / cfg.fps).max(Instant::now());
                *index += 1;
                Ok(test_pattern_frame(cfg.width, cfg.height, *index))
            }
        }
    }
}

/// The only writer to stdout.
fn emit(tag: u8, parts: &[&[u8]]) -> std::io::Result<()> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = std::io::stdout().lock();
    out.write_all(&[tag])?;
    out.write_all(&(len as u32).to_be_bytes())?;
    for part in parts {
        out.write_all(part)?;
    }
    out.flush()
}

fn emit_preview(frame: &RawFrame) -> Result<(), String> {
    let small = shrink(frame, PREVIEW_WIDTH);
    let yuv = rgb_to_i420(&small.rgb, small.width, small.height).map_err(|e| e.to_string())?;
    let size = [
        (small.width as u16).to_be_bytes(),
        (small.height as u16).to_be_bytes(),
    ]
    .concat();
    emit(b'P', &[&size, &yuv.y, &yuv.u, &yuv.v]).map_err(|e| e.to_string())
}

fn start_recording(cfg: EncoderConfig) -> Result<H264Encoder, EncodeError> {
    H264Encoder::new(
        cfg,
        Box::new(|bytes| {
            // A closed pipe also closes stdin, which ends the main loop.
            let _ = emit(b'M', &[&bytes]);
        }),
    )
}

fn finish(recording: Option<(H264Encoder, Option<Instant>)>) -> std::io::Result<()> {
    match recording.map(|(encoder, _)| encoder.finish()) {
        None => Ok(()),
        Some(Ok(())) => emit(b'E', &[]),
        Some(Err(e)) => emit(b'E', &[e.to_string().as_bytes()]),
    }
}

fn run(mut frames: Frames) -> Result<(), String> {
    let cfg = frames.geometry();
    let info = format!(
        r#"{{"width":{},"height":{},"fps":{}}}"#,
        cfg.width, cfg.height, cfg.fps
    );
    emit(b'I', &[info.as_bytes()]).map_err(|e| e.to_string())?;

    let (tx, commands) = mpsc::channel();
    std::thread::spawn(move || {
        for byte in std::io::stdin().lock().bytes() {
            let Ok(byte) = byte else { break };
            if tx.send(byte).is_err() {
                break;
            }
        }
    });

    // With when its first frame came.
    let mut recording: Option<(H264Encoder, Option<Instant>)> = None;
    let every = (cfg.fps.div_ceil(MAX_PREVIEW_FPS)).max(1) as u64;
    for n in 0u64.. {
        loop {
            match commands.try_recv() {
                Ok(b'r') if recording.is_none() => match start_recording(cfg) {
                    Ok(encoder) => recording = Some((encoder, None)),
                    Err(e) => {
                        emit(b'E', &[e.to_string().as_bytes()]).map_err(|e| e.to_string())?;
                    }
                },
                Ok(b's') => finish(recording.take()).map_err(|e| e.to_string())?,
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return finish(recording).map_err(|e| e.to_string());
                }
            }
        }
        let frame = match frames.next() {
            Ok(frame) => frame,
            Err(e) => {
                finish(recording).ok();
                return Err(e.to_string());
            }
        };
        let came = Instant::now();
        // The recording comes first; the preview can wait a few milliseconds.
        if let Some((encoder, began)) = &mut recording
            && let Err(e) = encoder.encode_at(&frame, came - *began.get_or_insert(came))
        {
            recording = None;
            emit(b'E', &[e.to_string().as_bytes()]).map_err(|e| e.to_string())?;
        }
        if n.is_multiple_of(every) {
            emit_preview(&frame)?;
        }
    }
    Ok(())
}

fn list() {
    let cameras: Vec<_> = camera_names()
        .into_iter()
        .map(|(index, name)| serde_json::json!({ "index": index, "name": name }))
        .collect();
    println!("{}", serde_json::Value::from(cameras));
}

fn usage() -> ! {
    eprintln!(
        "usage: spacetime-encoder run [--camera N] [--synthetic]\n       spacetime-encoder list"
    );
    std::process::exit(2)
}

/// The test pattern asked for. Sides have to be even for H.264.
fn pattern() -> EncoderConfig {
    let asked = std::env::var("SPACETIME_ENCODER_PATTERN").ok();
    let parsed = asked.as_deref().and_then(|asked| {
        let (size, fps) = asked.split_once('@')?;
        let (width, height) = size.split_once('x')?;
        let side = |s: &str| {
            s.parse()
                .ok()
                .filter(|n| n % 2 == 0 && (64..=4096).contains(n))
        };
        let fps = fps.parse().ok().filter(|n| (1..=120).contains(n))?;
        Some(EncoderConfig::new(side(width)?, side(height)?, fps))
    });
    if asked.is_some() && parsed.is_none() {
        eprintln!("SPACETIME_ENCODER_PATTERN should look like 640x360@10");
        std::process::exit(2);
    }
    parsed.unwrap_or(EncoderConfig::new(1280, 720, 30))
}

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let synthetic = args.iter().any(|a| a == "--synthetic")
        || std::env::var("SPACETIME_ENCODER_SYNTHETIC").as_deref() == Ok("1");
    let camera = args
        .iter()
        .position(|a| a == "--camera")
        .map(|i| args.get(i + 1).and_then(|n| n.parse().ok()))
        .map(|n| n.unwrap_or_else(|| usage()));

    let result = match args.first().map(String::as_str) {
        Some("list") => {
            list();
            Ok(())
        }
        Some("run") if synthetic => run(Frames::Pattern {
            cfg: pattern(),
            index: 0,
            next: Instant::now(),
        }),
        Some("run") => CameraFrames::open(camera)
            .map_err(|e| e.to_string())
            .and_then(|c| run(Frames::Camera(c))),
        _ => usage(),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
