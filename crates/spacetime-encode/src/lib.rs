//! Video encoding: raw frames in, fragmented-MP4 bytes out.
//!
//! This crate turns the raw frames a camera produces into an encoded byte
//! stream that flows through the *same* chunk/transfer machinery as audio. The
//! container is **fragmented MP4** (`movflags=frag_keyframe+empty_moov+…`):
//! unlike a normal MP4, an fMP4 is a sequence of independently-appendable
//! fragments with no trailer to patch at the end, so the muxer emits bytes
//! continuously as frames arrive — which is exactly what progressive,
//! record-while-transferring needs.
//!
//! The FFI-backed pieces are feature-gated so the crate builds without FFmpeg:
//! - `ffmpeg` — the rsmpeg-backed [`H264Encoder`].
//! - `camera` — [`EncodedCameraSource`], a [`Source`] that captures with nokhwa
//!   and encodes with FFmpeg, delivering fMP4 bytes.
//!
//! Correctness of the encoded output requires a camera and an H.264 encoder in
//! the FFmpeg build, so it is verified on a real machine; this crate is
//! compiled and type-checked against system FFmpeg here.
//!
//! [`Source`]: spacetime_capture::Source

use thiserror::Error;

/// True when some FFmpeg ABI is selected and the rsmpeg-backed code is compiled.
#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
mod ffmpeg_encoder;
#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
pub use ffmpeg_encoder::H264Encoder;

// The camera source needs the encoder, so it needs an ABI too.
#[cfg(all(feature = "camera", not(any(feature = "ffmpeg6", feature = "ffmpeg7"))))]
compile_error!(
    "feature `camera` requires an FFmpeg ABI feature as well: enable `ffmpeg7` (or `ffmpeg6`)"
);

#[cfg(all(feature = "camera", any(feature = "ffmpeg6", feature = "ffmpeg7")))]
mod camera;
#[cfg(all(feature = "camera", any(feature = "ffmpeg6", feature = "ffmpeg7")))]
pub use camera::EncodedCameraSource;

/// A single raw video frame: tightly-packed 24-bit RGB, top-to-bottom.
#[derive(Clone, Debug)]
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    /// `width * height * 3` bytes of R,G,B.
    pub rgb: Vec<u8>,
}

impl RawFrame {
    pub fn expected_len(width: u32, height: u32) -> usize {
        width as usize * height as usize * 3
    }
}

/// Encoder configuration.
#[derive(Clone, Copy, Debug)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Target bitrate in bits/sec.
    pub bitrate: i64,
}

impl EncoderConfig {
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        Self {
            width,
            height,
            fps,
            // ~0.1 bits/pixel/frame is a reasonable default for talking-head video.
            bitrate: (width as i64 * height as i64 * fps as i64) / 10,
        }
    }
}

/// A sink the encoder pushes muxed fMP4 bytes into as they are produced.
pub type ByteSink = Box<dyn FnMut(Vec<u8>) + Send>;

/// Planar YUV 4:2:0 (I420) image: full-res luma, quarter-res chroma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I420 {
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

/// Convert tightly-packed RGB24 to I420 using the BT.601 full-range-ish
/// coefficients FFmpeg's default encoders expect. Chroma is point-sampled from
/// each 2x2 block. `width`/`height` must be even.
///
/// This is the one part of the video path with no FFI, so it is unit-tested
/// directly; the FFmpeg muxer around it is only compile-checked here.
pub fn rgb_to_i420(rgb: &[u8], width: u32, height: u32) -> I420 {
    let (w, h) = (width as usize, height as usize);
    let cw = w / 2;
    let ch = h / 2;
    let mut y = vec![0u8; w * h];
    let mut u = vec![0u8; cw * ch];
    let mut v = vec![0u8; cw * ch];

    let at = |x: usize, yy: usize| {
        let i = (yy * w + x) * 3;
        (rgb[i] as f32, rgb[i + 1] as f32, rgb[i + 2] as f32)
    };

    for row in 0..h {
        for col in 0..w {
            let (r, g, b) = at(col, row);
            let luma = 0.257 * r + 0.504 * g + 0.098 * b + 16.0;
            y[row * w + col] = luma.round().clamp(0.0, 255.0) as u8;
        }
    }
    for row in 0..ch {
        for col in 0..cw {
            let (r, g, b) = at(col * 2, row * 2);
            let cb = -0.148 * r - 0.291 * g + 0.439 * b + 128.0;
            let cr = 0.439 * r - 0.368 * g - 0.071 * b + 128.0;
            u[row * cw + col] = cb.round().clamp(0.0, 255.0) as u8;
            v[row * cw + col] = cr.round().clamp(0.0, 255.0) as u8;
        }
    }
    I420 {
        width,
        height,
        y,
        u,
        v,
    }
}

#[derive(Debug, Error)]
pub enum EncodeError {
    #[error("no H.264 encoder available in this FFmpeg build")]
    NoEncoder,
    #[error("frame size mismatch: expected {expected} bytes, got {got}")]
    FrameSize { expected: usize, got: usize },
    #[error("ffmpeg error: {0}")]
    Ffmpeg(String),
    #[error("camera error: {0}")]
    Camera(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_len_is_rgb24() {
        assert_eq!(RawFrame::expected_len(640, 480), 640 * 480 * 3);
    }

    #[test]
    fn config_derives_a_positive_bitrate() {
        let c = EncoderConfig::new(1280, 720, 30);
        assert!(c.bitrate > 0);
    }

    #[test]
    fn i420_plane_sizes_are_correct() {
        let rgb = vec![0u8; RawFrame::expected_len(4, 2)];
        let img = rgb_to_i420(&rgb, 4, 2);
        assert_eq!(img.y.len(), 4 * 2);
        assert_eq!(img.u.len(), 2 * 1);
        assert_eq!(img.v.len(), 2 * 1);
    }

    #[test]
    fn white_and_black_map_to_expected_luma() {
        // Black -> Y≈16, white -> Y≈235 (studio-swing luma).
        let black = rgb_to_i420(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2, 2);
        assert_eq!(black.y[0], 16);
        let white = rgb_to_i420(&[255; 12], 2, 2);
        assert!(
            (234..=236).contains(&white.y[0]),
            "white luma {}",
            white.y[0]
        );
        // Neutral colors sit at chroma 128.
        assert_eq!(white.u[0], 128);
        assert_eq!(white.v[0], 128);
    }
}
