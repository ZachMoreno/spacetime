//! The small live picture. What gets recorded is encoded separately, at the
//! camera's full quality, and is unaffected by anything here.

use crate::CodecError as Error;
use openh264::OpenH264API;
use openh264::decoder::Decoder;
use openh264::encoder::{
    BitRate, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, RateControlMode,
    UsageType,
};
use openh264::formats::{YUVSlices, YUVSource};

/// Largest preview edge accepted from anyone.
const MAX_EDGE: usize = 1920;
const JPEG_QUALITY: u8 = 78;

fn err(e: impl std::fmt::Display) -> Error {
    Error::Codec(e.to_string())
}

/// A planar 4:2:0 picture with no padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub i420: Vec<u8>,
}

impl Picture {
    /// `None` unless the data is exactly one such picture.
    pub fn new(width: usize, height: usize, i420: Vec<u8>) -> Option<Self> {
        let ok = (2..=MAX_EDGE).contains(&width)
            && (2..=MAX_EDGE).contains(&height)
            && width.is_multiple_of(2)
            && height.is_multiple_of(2)
            && i420.len() == width * height * 3 / 2;
        ok.then_some(Self {
            width,
            height,
            i420,
        })
    }

    fn slices(&self) -> YUVSlices<'_> {
        let (w, h) = (self.width, self.height);
        let (y, chroma) = self.i420.split_at(w * h);
        let (u, v) = chroma.split_at(w * h / 4);
        YUVSlices::new((y, u, v), (w, h), (w, w / 2, w / 2))
    }

    /// Any webview can show a JPEG, which is more than can be said for H.264.
    pub fn to_jpeg(&self) -> Result<Vec<u8>, Error> {
        let mut rgb = vec![0; self.width * self.height * 3];
        let (w, h) = (self.width, self.height);
        let (y, chroma) = self.i420.split_at(w * h);
        let (u, v) = chroma.split_at(w * h / 4);
        for (i, px) in rgb.chunks_exact_mut(3).enumerate() {
            let (col, row) = (i % w, i / w);
            let c = row / 2 * (w / 2) + col / 2;
            // BT.601 studio swing, in 8.8 fixed point.
            let y = 298 * (y[i] as i32 - 16) + 128;
            let (u, v) = (u[c] as i32 - 128, v[c] as i32 - 128);
            px[0] = ((y + 409 * v) >> 8).clamp(0, 255) as u8;
            px[1] = ((y - 100 * u - 208 * v) >> 8).clamp(0, 255) as u8;
            px[2] = ((y + 516 * u) >> 8).clamp(0, 255) as u8;
        }
        jpeg(&rgb, self.width, self.height)
    }
}

fn jpeg(rgb: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(rgb.len() / 12);
    let mut enc = jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    enc.encode(
        rgb,
        width as u16,
        height as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .map_err(err)?;
    Ok(out)
}

/// Encodes our camera for the call.
pub struct VideoSender {
    encoder: Encoder,
    size: (usize, usize),
    bitrate: u32,
    want_key: bool,
}

impl VideoSender {
    pub fn new(bitrate: u32) -> Result<Self, Error> {
        Ok(Self {
            encoder: encoder(bitrate)?,
            size: (0, 0),
            bitrate,
            want_key: true,
        })
    }

    /// Make the next frame decodable on its own.
    pub fn want_keyframe(&mut self) {
        self.want_key = true;
    }

    pub fn set_bitrate(&mut self, bitrate: u32) -> Result<(), Error> {
        if bitrate != self.bitrate {
            *self = Self::new(bitrate)?;
        }
        Ok(())
    }

    /// Encode one picture, returning whether it's a keyframe and its data.
    /// `None` when the encoder skipped it to stay within its bitrate.
    pub fn encode(&mut self, picture: &Picture) -> Result<Option<(bool, Vec<u8>)>, Error> {
        let size = (picture.width, picture.height);
        if size != self.size {
            self.encoder = encoder(self.bitrate)?;
            self.size = size;
            self.want_key = true;
        }
        if self.want_key {
            self.encoder.force_intra_frame();
        }
        let bits = self.encoder.encode(&picture.slices()).map_err(err)?;
        let key = matches!(bits.frame_type(), FrameType::IDR | FrameType::I);
        let data = bits.to_vec();
        if data.is_empty() {
            return Ok(None);
        }
        self.want_key &= !key;
        Ok(Some((key, data)))
    }
}

fn encoder(bitrate: u32) -> Result<Encoder, Error> {
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bitrate))
        .max_frame_rate(FrameRate::from_hz(30.0))
        .rate_control_mode(RateControlMode::Bitrate)
        .usage_type(UsageType::CameraVideoRealTime)
        .skip_frames(true)
        // Only when someone needs one: they are expensive.
        .intra_frame_period(IntraFramePeriod::from_num_frames(300));
    Encoder::with_api_config(OpenH264API::from_source(), config).map_err(err)
}

/// Decodes one remote camera, ready to show.
pub struct VideoReceiver {
    decoder: Decoder,
    /// Can't decode until a keyframe comes.
    lost: bool,
}

impl VideoReceiver {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            decoder: Decoder::new().map_err(err)?,
            lost: true,
        })
    }

    /// Decode one frame to a JPEG. An error means a keyframe is needed.
    pub fn decode(&mut self, key: bool, data: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        if key {
            self.lost = false;
        } else if self.lost {
            return Ok(None);
        }
        let decoded = match self.decoder.decode(data) {
            Ok(Some(picture)) => picture,
            Ok(None) => return Ok(None),
            Err(e) => {
                self.lost = true;
                return Err(err(e));
            }
        };
        let (w, h) = decoded.dimensions();
        if w > MAX_EDGE || h > MAX_EDGE {
            self.lost = true;
            return Err(Error::Codec(format!("{w}x{h} preview")));
        }
        let mut rgb = vec![0; w * h * 3];
        decoded.write_rgb8(&mut rgb);
        jpeg(&rgb, w, h).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(n: usize) -> Picture {
        let (w, h) = (320, 180);
        let mut i420 = vec![128u8; w * h * 3 / 2];
        for (i, y) in i420[..w * h].iter_mut().enumerate() {
            *y = ((i % w + i / w + n * 4) % 200) as u8 + 20;
        }
        Picture::new(w, h, i420).unwrap()
    }

    #[test]
    fn preview_roundtrips_and_recovers_from_garbage() {
        let mut tx = VideoSender::new(500_000).unwrap();
        let mut rx = VideoReceiver::new().unwrap();
        let mut shown = 0;
        for n in 0..30 {
            let Some((key, data)) = tx.encode(&picture(n)).unwrap() else {
                continue;
            };
            assert_eq!(key, n == 0, "frame {n}");
            if let Some(jpg) = rx.decode(key, &data).unwrap() {
                assert!(jpg.starts_with(&[0xff, 0xd8]));
                shown += 1;
            }
        }
        assert!(shown > 20, "{shown}");

        let junk: Vec<u8> = (0..500).map(|i| (i * 31) as u8).collect();
        let _ = rx.decode(false, &junk);
        rx.lost = true;
        // Frames that depend on what was lost are skipped...
        let (key, data) = (30..)
            .find_map(|n| tx.encode(&picture(n)).unwrap())
            .unwrap();
        assert!(!key);
        assert_eq!(rx.decode(key, &data).unwrap(), None);
        // ...until a keyframe.
        tx.want_keyframe();
        let shown = (40..60).any(|n| match tx.encode(&picture(n)).unwrap() {
            Some((key, data)) => rx.decode(key, &data).unwrap().is_some(),
            None => false,
        });
        assert!(shown);
    }

    #[test]
    fn only_whole_pictures_are_accepted() {
        assert!(Picture::new(4, 4, vec![0; 24]).is_some());
        assert!(Picture::new(4, 4, vec![0; 23]).is_none());
        assert!(Picture::new(3, 4, vec![0; 18]).is_none());
        assert!(Picture::new(0, 0, vec![]).is_none());
        assert!(Picture::new(8000, 2, vec![0; 24000]).is_none());
    }
}
