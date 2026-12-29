//! The webcam, as a supply of raw frames.
//!
//! Feature-gated (`camera`). Everything downstream of a frame is covered by
//! tests using [`test_pattern_frame`](crate::test_pattern_frame); the device
//! needs real hardware, so this fails loudly rather than quietly supplying
//! nothing.

use crate::{EncodeError, RawFrame, crop_rgb24, even_dims};
use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{ApiBackend, CameraFormat, CameraIndex, RequestedFormat, RequestedFormatType};
use std::time::Duration;

/// How many failed frames in a row end the capture. A camera that has been
/// unplugged (or a driver that has wedged) fails every call forever; without a
/// cap the loop spins at full CPU while recording nothing, and the guest gets
/// no signal that their video died.
const MAX_CONSECUTIVE_FRAME_ERRORS: u32 = 60;

/// Pause between failed frames, so a transient error doesn't turn the capture
/// loop into a busy-wait.
const ERROR_BACKOFF: Duration = Duration::from_millis(5);

fn camera_error(e: impl std::fmt::Display) -> EncodeError {
    EncodeError::Camera(e.to_string())
}

fn requested_format() -> RequestedFormat<'static> {
    RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate)
}

/// The format to record in: the largest up to 1080p that still moves smoothly,
/// at the rate nearest 30. Asking the camera for its fastest format instead
/// gets 640x480 from the many webcams that only reach 60 fps there.
fn best_format(formats: &[CameraFormat]) -> Option<CameraFormat> {
    formats.iter().copied().max_by_key(|f| {
        let smooth = f.frame_rate() >= 24;
        let fits = f.width().max(f.height()) <= 1920 && f.width().min(f.height()) <= 1080;
        let area = i64::from(f.width()) * i64::from(f.height());
        // Of formats that are all too big, the smallest.
        let size = if fits { area } else { -area };
        let off = std::cmp::Reverse(f.frame_rate().abs_diff(30));
        (smooth, fits, size, off)
    })
}

/// Linux lists every video device, including hardware codecs and scalers.
#[cfg(target_os = "linux")]
fn captures(index: u32) -> bool {
    use v4l::capability::Flags;
    v4l::Device::new(index as usize)
        .and_then(|d| d.query_caps())
        // One that can't be asked (in use, say) may still be a camera.
        .map_or(true, |c| {
            c.capabilities
                .intersects(Flags::VIDEO_CAPTURE | Flags::VIDEO_CAPTURE_MPLANE)
        })
}

#[cfg(not(target_os = "linux"))]
fn captures(_: u32) -> bool {
    true
}

/// Cameras present, as `(index, name)`.
pub fn camera_names() -> Vec<(u32, String)> {
    nokhwa::query(ApiBackend::Auto)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| Some((c.index().as_index().ok()?, c.human_name())))
        .filter(|(index, _)| captures(*index))
        .collect()
}

/// An open camera.
pub struct CameraFrames {
    camera: Camera,
    /// What the camera reports; frames arrive at this size.
    native: (u32, u32),
    /// The native size rounded down to even edges, which 4:2:0 chroma
    /// requires. Frames are cropped to this when they differ.
    size: (u32, u32),
    fps: u32,
    dropped: u64,
}

impl CameraFrames {
    /// Open the camera at `index`, or the first that works.
    pub fn open(index: Option<u32>) -> Result<Self, EncodeError> {
        if let Some(index) = index {
            return Self::open_one(index);
        }
        let mut last = EncodeError::Camera("no camera found".into());
        for (index, name) in camera_names() {
            match Self::open_one(index) {
                Ok(camera) => return Ok(camera),
                // Some systems list codecs and scalers alongside cameras.
                Err(e) => {
                    log::info!("{name} is not usable as a camera: {e}");
                    last = e;
                }
            }
        }
        Err(last)
    }

    fn open_one(index: u32) -> Result<Self, EncodeError> {
        let mut camera =
            Camera::new(CameraIndex::Index(index), requested_format()).map_err(camera_error)?;
        let formats = camera.compatible_camera_formats().unwrap_or_default();
        if let Some(best) = best_format(&formats) {
            let exactly = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Exact(best));
            if let Err(e) = camera.set_camera_requset(exactly) {
                log::warn!("camera refused {best}, using its own choice: {e}");
            }
        }
        camera.open_stream().map_err(camera_error)?;
        let native = (camera.resolution().width(), camera.resolution().height());
        let size = even_dims(native.0, native.1);
        if size.0 == 0 || size.1 == 0 {
            return Err(camera_error("no picture"));
        }
        let fps = camera.frame_rate();
        Ok(Self {
            camera,
            native,
            size,
            fps,
            dropped: 0,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// As reported, which may be 0.
    pub fn fps(&self) -> u32 {
        self.fps
    }

    /// Wait for the next frame. An error means the camera is gone for good.
    pub fn next_frame(&mut self) -> Result<RawFrame, EncodeError> {
        let mut last = String::new();
        for _ in 0..MAX_CONSECUTIVE_FRAME_ERRORS {
            match self.try_frame() {
                Ok(frame) => return Ok(frame),
                Err(e) => {
                    self.dropped += 1;
                    log::warn!("camera frame dropped ({} so far): {e}", self.dropped);
                    last = e.to_string();
                    std::thread::sleep(ERROR_BACKOFF);
                }
            }
        }
        Err(camera_error(format!(
            "the camera stopped responding ({last})"
        )))
    }

    fn try_frame(&mut self) -> Result<RawFrame, EncodeError> {
        let rgb = self
            .camera
            .frame()
            .and_then(|buffer| buffer.decode_image::<RgbFormat>())
            .map_err(camera_error)?
            .into_raw();
        let (width, height) = self.size;
        let rgb = if self.size == self.native {
            let expected = RawFrame::expected_len(width, height);
            if rgb.len() != expected {
                return Err(EncodeError::FrameSize {
                    expected,
                    got: rgb.len(),
                });
            }
            rgb
        } else {
            crop_rgb24(&rgb, self.native.0, self.native.1, width, height)?
        };
        Ok(RawFrame { width, height, rgb })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nokhwa::utils::FrameFormat;

    fn best(formats: &[(u32, u32, u32)]) -> (u32, u32, u32) {
        let formats: Vec<_> = formats
            .iter()
            .map(|&(w, h, fps)| CameraFormat::new_from(w, h, FrameFormat::MJPEG, fps))
            .collect();
        let f = best_format(&formats).unwrap();
        (f.width(), f.height(), f.frame_rate())
    }

    #[test]
    fn sharpness_beats_frame_rate_until_it_stutters() {
        let webcam = [(640, 480, 60), (1920, 1080, 30), (1280, 720, 60)];
        assert_eq!(best(&webcam), (1920, 1080, 30));
        let usb2 = [(1920, 1080, 5), (1280, 720, 10), (640, 480, 30)];
        assert_eq!(best(&usb2), (640, 480, 30));
        let fast = [(1920, 1080, 60), (1920, 1080, 30), (3840, 2160, 30)];
        assert_eq!(best(&fast), (1920, 1080, 30));
        assert_eq!(
            best(&[(3840, 2160, 30), (2560, 1440, 30)]),
            (2560, 1440, 30)
        );
        assert!(best_format(&[]).is_none());
    }
}
