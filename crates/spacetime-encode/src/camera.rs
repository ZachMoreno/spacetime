//! A camera [`Source`] that captures with nokhwa and encodes with FFmpeg.
//!
//! Ties raw-frame capture and H.264/fMP4 encoding into a single [`Source`], so a
//! webcam plugs into the exact same recording pipeline as a microphone: the
//! encoder's byte output *is* the source's [`FrameSink`], so fMP4 bytes flow
//! through the chunker and out to the host progressively.
//!
//! Feature-gated (`camera`). The encoder half is covered by
//! `tests/fmp4_roundtrip.rs`; the device half needs real hardware, so this
//! module is written to fail loudly rather than quietly record nothing.

use crate::{EncoderConfig, H264Encoder, RawFrame, crop_rgb24, even_dims};
use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{CameraIndex, RequestedFormat, RequestedFormatType};
use spacetime_capture::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::VideoParams;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// How many failed frames in a row end the capture. A camera that has been
/// unplugged (or a driver that has wedged) fails every call forever; without a
/// cap the loop spins at full CPU while recording nothing, and the guest gets
/// no signal that their video died.
const MAX_CONSECUTIVE_FRAME_ERRORS: u32 = 60;

/// Pause between failed frames, so a transient error doesn't turn the capture
/// loop into a busy-wait.
const ERROR_BACKOFF: Duration = Duration::from_millis(5);

/// Record a failed frame. Returns `false` once failures have piled up without
/// a single good frame in between, meaning the capture should give up.
fn note_failure(what: &str, consecutive: &mut u32, dropped: &mut u64) -> bool {
    *consecutive += 1;
    *dropped += 1;
    if *consecutive >= MAX_CONSECUTIVE_FRAME_ERRORS {
        log::error!(
            "camera capture stopping: {MAX_CONSECUTIVE_FRAME_ERRORS} consecutive failures ({what})"
        );
        return false;
    }
    log::warn!("camera {what}");
    std::thread::sleep(ERROR_BACKOFF);
    true
}

fn requested_format() -> RequestedFormat<'static> {
    RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate)
}

/// Captures the default camera and delivers an H.264 fragmented-MP4 byte stream.
pub struct EncodedCameraSource {
    index: u32,
    /// What the camera reports; frames arrive at this size.
    native_width: u32,
    native_height: u32,
    /// What gets encoded: the native size rounded down to even edges, which
    /// 4:2:0 chroma requires. Frames are cropped to this when they differ.
    width: u32,
    height: u32,
    fps: u32,
}

impl EncodedCameraSource {
    /// Probe the default camera (index 0) to learn its resolution and frame
    /// rate, so the track manifest is known before capture starts.
    pub fn default_camera() -> Result<Self, CaptureError> {
        let cam = Camera::new(CameraIndex::Index(0), requested_format())
            .map_err(|e| CaptureError::Backend(e.to_string()))?;
        let res = cam.resolution();
        let (native_width, native_height) = (res.width(), res.height());
        let (width, height) = even_dims(native_width, native_height);
        if width == 0 || height == 0 {
            return Err(CaptureError::UnsupportedFormat);
        }
        if (width, height) != (native_width, native_height) {
            log::info!(
                "camera reports {native_width}x{native_height}; recording {width}x{height} \
                 (4:2:0 needs even dimensions)"
            );
        }
        // Trust the camera's geometry, not its frame rate: some report 0.
        let cfg = EncoderConfig::new(width, height, cam.frame_rate());
        Ok(Self {
            index: 0,
            native_width,
            native_height,
            width,
            height,
            fps: cfg.fps,
        })
    }

    fn video_params(&self) -> VideoParams {
        VideoParams {
            width: self.width,
            height: self.height,
            frame_rate: self.fps as f32,
            codec: "h264".into(),
            container: "fmp4".into(),
        }
    }
}

impl Source for EncodedCameraSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::video(self.video_params())
    }

    fn start(self: Box<Self>, sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let this = *self;
        let cfg = EncoderConfig::new(this.width, this.height, this.fps);
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        let join = std::thread::spawn(move || {
            // The encoder's byte sink is the source's frame sink: fMP4 bytes go
            // straight into the recording pipeline.
            let mut encoder = match H264Encoder::new(cfg, sink) {
                Ok(e) => e,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let mut cam = match Camera::new(CameraIndex::Index(this.index), requested_format()) {
                Ok(c) => c,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            // The manifest already promises the probed geometry, and every
            // frame is validated against it below. A camera that negotiated a
            // different mode this time would fail every one of those checks, so
            // say so now instead of recording an empty track.
            let res = cam.resolution();
            if (res.width(), res.height()) != (this.native_width, this.native_height) {
                let _ = ready_tx.send(Err(format!(
                    "camera changed mode between probe and capture: {}x{}, expected {}x{}",
                    res.width(),
                    res.height(),
                    this.native_width,
                    this.native_height
                )));
                return;
            }
            if let Err(e) = cam.open_stream() {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(()));

            let native_len = RawFrame::expected_len(this.native_width, this.native_height);
            let needs_crop = (this.width, this.height) != (this.native_width, this.native_height);
            let mut consecutive_errors = 0u32;
            let mut total_dropped = 0u64;

            while !stop_thread.load(Ordering::SeqCst) {
                let buffer = match cam.frame() {
                    Ok(b) => b,
                    Err(e) => {
                        if note_failure(
                            &format!("frame error: {e}"),
                            &mut consecutive_errors,
                            &mut total_dropped,
                        ) {
                            continue;
                        }
                        break;
                    }
                };
                let rgb = match buffer.decode_image::<RgbFormat>() {
                    Ok(img) => img.into_raw(),
                    Err(e) => {
                        if note_failure(
                            &format!("frame decode error: {e}"),
                            &mut consecutive_errors,
                            &mut total_dropped,
                        ) {
                            continue;
                        }
                        break;
                    }
                };
                if rgb.len() != native_len {
                    if note_failure(
                        &format!("frame is {} bytes, expected {native_len}", rgb.len()),
                        &mut consecutive_errors,
                        &mut total_dropped,
                    ) {
                        continue;
                    }
                    break;
                }
                consecutive_errors = 0;

                let rgb = if needs_crop {
                    match crop_rgb24(
                        &rgb,
                        this.native_width,
                        this.native_height,
                        this.width,
                        this.height,
                    ) {
                        Ok(cropped) => cropped,
                        Err(e) => {
                            log::error!("camera capture stopping: {e}");
                            break;
                        }
                    }
                } else {
                    rgb
                };

                let frame = RawFrame {
                    width: this.width,
                    height: this.height,
                    rgb,
                };
                if let Err(e) = encoder.encode(&frame) {
                    log::error!("camera capture stopping: encode error: {e}");
                    break;
                }
            }

            if total_dropped > 0 {
                log::warn!("camera capture dropped {total_dropped} frame(s)");
            }
            if let Err(e) = encoder.finish() {
                log::error!("encoder finish error: {e}");
            }
        });

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(SourceHandle::new(stop, join)),
            Ok(Err(e)) => Err(CaptureError::Backend(e)),
            Err(_) => Err(CaptureError::Backend("camera thread died".into())),
        }
    }
}
