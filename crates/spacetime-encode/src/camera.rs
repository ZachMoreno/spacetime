//! A camera [`Source`] that captures with nokhwa and encodes with FFmpeg.
//!
//! Ties raw-frame capture and H.264/fMP4 encoding into a single [`Source`], so a
//! webcam plugs into the exact same recording pipeline as a microphone: the
//! encoder's byte output *is* the source's [`FrameSink`], so fMP4 bytes flow
//! through the chunker and out to the host progressively.
//!
//! Feature-gated (`camera`) and verified on real hardware; compile-checked here.

use crate::{EncoderConfig, H264Encoder, RawFrame};
use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{CameraIndex, RequestedFormat, RequestedFormatType};
use spacetime_capture::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::VideoParams;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

fn requested_format() -> RequestedFormat<'static> {
    RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate)
}

/// Captures the default camera and delivers an H.264 fragmented-MP4 byte stream.
pub struct EncodedCameraSource {
    index: u32,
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
        Ok(Self {
            index: 0,
            width: res.width(),
            height: res.height(),
            fps: cam.frame_rate(),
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
        let cfg = EncoderConfig::new(this.width, this.height, this.fps.max(1));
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
            if let Err(e) = cam.open_stream() {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(()));

            let expected = RawFrame::expected_len(this.width, this.height);
            while !stop_thread.load(Ordering::SeqCst) {
                let buffer = match cam.frame() {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!("camera frame error: {e}");
                        continue;
                    }
                };
                let rgb = match buffer.decode_image::<RgbFormat>() {
                    Ok(img) => img.into_raw(),
                    Err(e) => {
                        log::warn!("frame decode error: {e}");
                        continue;
                    }
                };
                if rgb.len() != expected {
                    continue;
                }
                let frame = RawFrame {
                    width: this.width,
                    height: this.height,
                    rgb,
                };
                if let Err(e) = encoder.encode(&frame) {
                    log::error!("encode error: {e}");
                    break;
                }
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
