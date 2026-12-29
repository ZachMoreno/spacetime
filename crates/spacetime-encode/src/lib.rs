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
//! - `ffmpeg6`/`ffmpeg7` — the rsmpeg-backed [`H264Encoder`].
//! - `camera` — [`CameraFrames`], raw frames from a webcam via nokhwa.
//!
//! With an ABI enabled there is also [`SyntheticVideoSource`]: the same encoded
//! stream from a generated test pattern instead of a camera, so the pipeline
//! below the device can be driven without hardware.
//!
//! The encoder is exercised end to end in `tests/fmp4_roundtrip.rs` whenever an
//! FFmpeg ABI is enabled: synthetic frames go in, and the resulting bytes are
//! demuxed and decoded back to check the container, dimensions, frame count and
//! timing. Only the camera *device* is untestable without hardware, so that is
//! the one piece verified by hand.

use thiserror::Error;

/// True when some FFmpeg ABI is selected and the rsmpeg-backed code is compiled.
#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
mod ffmpeg_encoder;
#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
pub use ffmpeg_encoder::H264Encoder;

#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
mod synthetic;
#[cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
pub use synthetic::{SyntheticVideoSource, test_pattern_frame};

// The camera source needs the encoder, so it needs an ABI too.
#[cfg(all(feature = "camera", not(any(feature = "ffmpeg6", feature = "ffmpeg7"))))]
compile_error!(
    "feature `camera` requires an FFmpeg ABI feature as well: enable `ffmpeg7` (or `ffmpeg6`)"
);

#[cfg(all(feature = "camera", any(feature = "ffmpeg6", feature = "ffmpeg7")))]
mod camera;
#[cfg(all(feature = "camera", any(feature = "ffmpeg6", feature = "ffmpeg7")))]
pub use camera::{CameraFrames, camera_names};

/// Largest frame edge accepted, so a nonsense probe result (or a hostile
/// manifest) can't ask the encoder to allocate an absurd buffer.
pub const MAX_DIMENSION: u32 = 8192;
/// Frame-rate bounds. A camera that reports 0 fps is clamped up, not trusted.
pub const MIN_FPS: u32 = 1;
pub const MAX_FPS: u32 = 240;
/// Floor for the derived bitrate, so a small frame size can't produce a
/// zero-bitrate (and therefore invalid) encoder configuration.
pub const MIN_BITRATE: i64 = 64_000;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Target bitrate in bits/sec.
    pub bitrate: i64,
}

impl EncoderConfig {
    /// Build a config from a camera's reported geometry, clamping the frame
    /// rate into a sane range and deriving a bitrate. Dimensions are taken as
    /// given — use [`even_dims`] first if they may be odd, since 4:2:0 chroma
    /// is subsampled 2x2 and cannot represent an odd edge.
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        let fps = fps.clamp(MIN_FPS, MAX_FPS);
        Self {
            width,
            height,
            fps,
            // ~0.1 bits/pixel/frame is a reasonable default for talking-head video.
            bitrate: ((width as i64 * height as i64 * fps as i64) / 10).max(MIN_BITRATE),
        }
    }

    /// Reject a configuration no H.264/4:2:0 encoder could honour, with a
    /// message naming the offending field. Checked before any FFI call so a bad
    /// camera probe surfaces as an error, not as an FFmpeg-internal failure.
    pub fn validate(&self) -> Result<(), EncodeError> {
        let bad = |msg: String| Err(EncodeError::InvalidConfig(msg));
        if self.width == 0 || self.height == 0 {
            return bad(format!("zero-sized frame {}x{}", self.width, self.height));
        }
        if self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
            return bad(format!(
                "frame {}x{} exceeds the {MAX_DIMENSION}px limit",
                self.width, self.height
            ));
        }
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return bad(format!(
                "frame {}x{} has an odd edge; 4:2:0 chroma needs even dimensions",
                self.width, self.height
            ));
        }
        if !(MIN_FPS..=MAX_FPS).contains(&self.fps) {
            return bad(format!(
                "frame rate {} outside {MIN_FPS}..={MAX_FPS}",
                self.fps
            ));
        }
        if self.bitrate <= 0 {
            return bad(format!("non-positive bitrate {}", self.bitrate));
        }
        Ok(())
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

/// Round a capture resolution down to even edges, which 4:2:0 chroma requires.
///
/// Cameras overwhelmingly report even resolutions, but a mode like 1279x719
/// exists in the wild; recording one column/row less is a better outcome than
/// refusing to record. Pair with [`crop_rgb24`] to trim the frames to match.
pub fn even_dims(width: u32, height: u32) -> (u32, u32) {
    (width & !1, height & !1)
}

/// Crop a tightly-packed RGB24 image to `dst_w` x `dst_h`, keeping the
/// top-left corner. Returns the input untouched when nothing needs trimming.
pub fn crop_rgb24(
    rgb: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, EncodeError> {
    let expected = RawFrame::expected_len(src_w, src_h);
    if rgb.len() != expected {
        return Err(EncodeError::FrameSize {
            expected,
            got: rgb.len(),
        });
    }
    if dst_w > src_w || dst_h > src_h {
        return Err(EncodeError::InvalidConfig(format!(
            "cannot crop {src_w}x{src_h} up to {dst_w}x{dst_h}"
        )));
    }
    if (dst_w, dst_h) == (src_w, src_h) {
        return Ok(rgb.to_vec());
    }
    let (src_stride, dst_stride) = (src_w as usize * 3, dst_w as usize * 3);
    let mut out = Vec::with_capacity(dst_stride * dst_h as usize);
    for row in 0..dst_h as usize {
        let start = row * src_stride;
        out.extend_from_slice(&rgb[start..start + dst_stride]);
    }
    Ok(out)
}

/// Shrink a frame to at most `max_width` across by averaging, keeping its shape
/// and even edges. Frames already small enough only have odd edges trimmed.
pub fn shrink(frame: &RawFrame, max_width: u32) -> RawFrame {
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let scale = (frame.width as f64 / max_width as f64).max(1.0);
    let (width, height) = even_dims(
        (frame.width as f64 / scale) as u32,
        (frame.height as f64 / scale) as u32,
    );
    let (width, height) = (width.max(2), height.max(2));
    let (dw, dh) = (width as usize, height as usize);
    let mut rgb = Vec::with_capacity(dw * dh * 3);
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y + 1) * sh / dh).max(y * sh / dh + 1));
        for x in 0..dw {
            let (x0, x1) = (x * sw / dw, ((x + 1) * sw / dw).max(x * sw / dw + 1));
            let mut sum = [0u32; 3];
            for row in y0..y1 {
                for px in frame.rgb[(row * sw + x0) * 3..(row * sw + x1) * 3].chunks_exact(3) {
                    for (s, c) in sum.iter_mut().zip(px) {
                        *s += *c as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            rgb.extend(sum.map(|s| (s / n) as u8));
        }
    }
    RawFrame { width, height, rgb }
}

/// Convert tightly-packed RGB24 to I420 using the BT.601 studio-swing
/// coefficients FFmpeg's default encoders expect. Chroma is point-sampled from
/// each 2x2 block, so `width`/`height` must be even.
///
/// This is the one part of the video path with no FFI, so it is unit-tested
/// directly.
pub fn rgb_to_i420(rgb: &[u8], width: u32, height: u32) -> Result<I420, EncodeError> {
    if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(EncodeError::InvalidConfig(format!(
            "cannot convert {width}x{height} to 4:2:0; dimensions must be even and non-zero"
        )));
    }
    let expected = RawFrame::expected_len(width, height);
    if rgb.len() != expected {
        return Err(EncodeError::FrameSize {
            expected,
            got: rgb.len(),
        });
    }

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
    Ok(I420 {
        width,
        height,
        y,
        u,
        v,
    })
}

#[derive(Debug, Error)]
pub enum EncodeError {
    #[error("no usable H.264 encoder in this FFmpeg build (tried: {tried})")]
    NoEncoder { tried: String },
    #[error("frame size mismatch: expected {expected} bytes, got {got}")]
    FrameSize { expected: usize, got: usize },
    #[error("invalid encoder config: {0}")]
    InvalidConfig(String),
    #[error("ffmpeg error: {0}")]
    Ffmpeg(String),
    #[error("camera error: {0}")]
    Camera(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_and_keeps_the_shape() {
        // Left half black, right half white.
        let (w, h) = (1280, 720);
        let rgb = (0..w * h)
            .flat_map(|i| [if i % w < w / 2 { 0 } else { 255 }; 3])
            .collect();
        let frame = RawFrame {
            width: w,
            height: h,
            rgb,
        };
        let small = shrink(&frame, 640);
        assert_eq!((small.width, small.height), (640, 360));
        assert_eq!(small.rgb.len(), RawFrame::expected_len(640, 360));
        assert_eq!((small.rgb[0], small.rgb[639 * 3]), (0, 255));
        let same = shrink(&small, 640);
        assert_eq!(same.rgb, small.rgb);
        let odd = shrink(
            &RawFrame {
                width: 5,
                height: 3,
                rgb: vec![9; 45],
            },
            640,
        );
        assert_eq!((odd.width, odd.height, odd.rgb.len()), (4, 2, 24));
    }

    #[test]
    fn expected_len_is_rgb24() {
        assert_eq!(RawFrame::expected_len(640, 480), 640 * 480 * 3);
    }

    #[test]
    fn config_derives_a_positive_bitrate() {
        let c = EncoderConfig::new(1280, 720, 30);
        assert!(c.bitrate > 0);
        c.validate().unwrap();
    }

    #[test]
    fn tiny_frames_still_get_a_usable_bitrate() {
        // (2*2*30)/10 == 12 bits/sec without the floor, which no encoder opens.
        let c = EncoderConfig::new(2, 2, 30);
        assert_eq!(c.bitrate, MIN_BITRATE);
        c.validate().unwrap();
    }

    #[test]
    fn frame_rate_is_clamped_into_range() {
        assert_eq!(EncoderConfig::new(640, 480, 0).fps, MIN_FPS);
        assert_eq!(EncoderConfig::new(640, 480, 10_000).fps, MAX_FPS);
    }

    #[test]
    fn validate_rejects_unusable_geometry() {
        for (w, h) in [(0, 480), (640, 0), (641, 480), (640, 481), (99_999, 480)] {
            let c = EncoderConfig::new(w, h, 30);
            assert!(
                matches!(c.validate(), Err(EncodeError::InvalidConfig(_))),
                "{w}x{h} should be rejected"
            );
        }
    }

    #[test]
    fn even_dims_rounds_odd_edges_down() {
        assert_eq!(even_dims(1279, 719), (1278, 718));
        assert_eq!(even_dims(1920, 1080), (1920, 1080));
    }

    #[test]
    fn crop_keeps_the_top_left_pixels() {
        // 2x2 image, one distinct color per pixel.
        let rgb = vec![
            1, 1, 1, 2, 2, 2, // row 0
            3, 3, 3, 4, 4, 4, // row 1
        ];
        let cropped = crop_rgb24(&rgb, 2, 2, 1, 1).unwrap();
        assert_eq!(cropped, vec![1, 1, 1]);
        let rows = crop_rgb24(&rgb, 2, 2, 2, 1).unwrap();
        assert_eq!(rows, vec![1, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn crop_is_a_passthrough_when_dimensions_match() {
        let rgb = vec![7u8; RawFrame::expected_len(4, 2)];
        assert_eq!(crop_rgb24(&rgb, 4, 2, 4, 2).unwrap(), rgb);
    }

    #[test]
    fn crop_rejects_bad_input() {
        let rgb = vec![0u8; RawFrame::expected_len(4, 2)];
        assert!(matches!(
            crop_rgb24(&rgb, 8, 8, 4, 2),
            Err(EncodeError::FrameSize { .. })
        ));
        assert!(matches!(
            crop_rgb24(&rgb, 4, 2, 8, 2),
            Err(EncodeError::InvalidConfig(_))
        ));
    }

    #[test]
    fn i420_plane_sizes_are_correct() {
        let rgb = vec![0u8; RawFrame::expected_len(4, 2)];
        let img = rgb_to_i420(&rgb, 4, 2).unwrap();
        assert_eq!(img.y.len(), 4 * 2);
        assert_eq!(img.u.len(), 2);
        assert_eq!(img.v.len(), 2);
    }

    #[test]
    fn i420_rejects_odd_dimensions_and_short_buffers() {
        let rgb = vec![0u8; RawFrame::expected_len(4, 2)];
        assert!(matches!(
            rgb_to_i420(&rgb, 3, 2),
            Err(EncodeError::InvalidConfig(_))
        ));
        assert!(matches!(
            rgb_to_i420(&rgb[..12], 4, 2),
            Err(EncodeError::FrameSize {
                expected: 24,
                got: 12
            })
        ));
    }

    #[test]
    fn white_and_black_map_to_expected_luma() {
        // Black -> Y≈16, white -> Y≈235 (studio-swing luma).
        let black = rgb_to_i420(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2, 2).unwrap();
        assert_eq!(black.y[0], 16);
        let white = rgb_to_i420(&[255; 12], 2, 2).unwrap();
        assert!(
            (234..=236).contains(&white.y[0]),
            "white luma {}",
            white.y[0]
        );
        // Neutral colors sit at chroma 128.
        assert_eq!(white.u[0], 128);
        assert_eq!(white.v[0], 128);
    }

    #[test]
    fn primaries_land_on_the_expected_chroma_side() {
        // Blue is the strongest Cb, red the strongest Cr; both well off neutral.
        let blue = rgb_to_i420(&[0, 0, 255].repeat(4), 2, 2).unwrap();
        assert!(blue.u[0] > 200 && blue.v[0] < 128, "blue {blue:?}");
        let red = rgb_to_i420(&[255, 0, 0].repeat(4), 2, 2).unwrap();
        assert!(red.v[0] > 200 && red.u[0] < 128, "red {red:?}");
    }
}
