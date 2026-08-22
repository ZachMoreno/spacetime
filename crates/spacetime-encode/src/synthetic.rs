//! Synthetic video source: encoded frames with no camera attached.
//!
//! The video counterpart to [`SineSource`]. A real camera is the one piece of
//! the video path that cannot be exercised in a test or on a headless machine,
//! and without a substitute *everything downstream of it* — chunking, transfer,
//! host reassembly — goes untested for video too. This produces the same
//! fragmented-MP4 byte stream [`EncodedCameraSource`] does, so the rest of the
//! pipeline can be driven end to end.
//!
//! [`SineSource`]: spacetime_capture::SineSource
//! [`EncodedCameraSource`]: crate::EncodedCameraSource

use crate::{EncoderConfig, H264Encoder, RawFrame};
use spacetime_capture::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::VideoParams;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// A moving test pattern: a horizontal gradient that drifts, a vertical
/// gradient that doesn't, and a bar sweeping left to right. Deliberately
/// full of motion — a static image would let the encoder emit almost nothing,
/// which would make any test built on it prove almost nothing.
pub fn test_pattern_frame(width: u32, height: u32, index: usize) -> RawFrame {
    let (w, h) = (width as usize, height as usize);
    let mut rgb = vec![0u8; RawFrame::expected_len(width, height)];
    let bar = (index * 8) % w.max(1);
    for row in 0..h {
        for col in 0..w {
            let p = (row * w + col) * 3;
            rgb[p] = (((col + index * 2) * 255 / w.max(1)) % 256) as u8;
            rgb[p + 1] = (row * 255 / h.max(1)) as u8;
            rgb[p + 2] = if col.abs_diff(bar) < w.div_ceil(32) {
                255
            } else {
                40
            };
        }
    }
    RawFrame { width, height, rgb }
}

/// Generates a test pattern and encodes it exactly as a camera source would.
#[derive(Clone, Copy, Debug)]
pub struct SyntheticVideoSource {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Stop automatically after this many frames. `None` runs until stopped.
    pub max_frames: Option<usize>,
    /// When true, sleep between frames to emit in real time (like a device).
    /// Tests set this false to run flat-out.
    pub paced: bool,
}

impl SyntheticVideoSource {
    /// A real-time-paced source that runs until stopped — the "no camera, use
    /// this" signal.
    pub fn pattern(width: u32, height: u32, fps: u32) -> Self {
        Self {
            width,
            height,
            fps,
            max_frames: None,
            paced: true,
        }
    }

    /// An unpaced source that emits exactly `total_frames` frames then stops.
    /// Deterministic and fast — for tests.
    pub fn test(width: u32, height: u32, fps: u32, total_frames: usize) -> Self {
        Self {
            width,
            height,
            fps,
            max_frames: Some(total_frames),
            paced: false,
        }
    }

    fn config(&self) -> EncoderConfig {
        EncoderConfig::new(self.width, self.height, self.fps)
    }

    fn video_params(&self) -> VideoParams {
        let cfg = self.config();
        VideoParams {
            width: cfg.width,
            height: cfg.height,
            frame_rate: cfg.fps as f32,
            codec: "h264".into(),
            container: "fmp4".into(),
        }
    }
}

impl Source for SyntheticVideoSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::video(self.video_params())
    }

    fn start(self: Box<Self>, sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let this = *self;
        let cfg = this.config();
        cfg.validate()
            .map_err(|e| CaptureError::Backend(e.to_string()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        let join = std::thread::spawn(move || {
            let mut encoder = match H264Encoder::new(cfg, sink) {
                Ok(e) => e,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));

            let frame_time = Duration::from_micros(1_000_000 / cfg.fps.max(1) as u64);
            let mut index = 0usize;
            while !stop_thread.load(Ordering::SeqCst) {
                if this.max_frames.is_some_and(|max| index >= max) {
                    break;
                }
                let frame = test_pattern_frame(cfg.width, cfg.height, index);
                if let Err(e) = encoder.encode(&frame) {
                    log::error!("synthetic video source stopping: {e}");
                    break;
                }
                index += 1;
                if this.paced {
                    std::thread::sleep(frame_time);
                }
            }
            if let Err(e) = encoder.finish() {
                log::error!("encoder finish error: {e}");
            }
        });

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(SourceHandle::new(stop, join)),
            Ok(Err(e)) => Err(CaptureError::Backend(e)),
            Err(_) => Err(CaptureError::Backend("encoder thread died".into())),
        }
    }
}
