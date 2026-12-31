//! The small live picture. What gets recorded is encoded separately, at the
//! camera's full quality, and is unaffected by anything here.

use crate::CodecError as Error;
use openh264::OpenH264API;
use openh264::decoder::{DecodeOptions, DecodedYUV, Decoder, Flush};
use openh264::encoder::{
    BitRate, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, RateControlMode,
    UsageType,
};
use openh264::formats::{YUVSlices, YUVSource};
use std::collections::VecDeque;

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

/// Compress an RGB picture.
pub fn jpeg(rgb: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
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

/// How a recorded picture is to be shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Clockwise degrees, in quarter turns.
    pub rotation: u16,
    /// Black is 0 and white 255, rather than 16 and 235.
    pub full_range: bool,
    /// Coloured by BT.709, rather than BT.601.
    pub bt709: bool,
}

/// Decodes recorded video for playback. Unlike [`VideoReceiver`] it is told
/// which pictures are wanted, as seeking passes many that aren't.
///
/// Some encoders, Apple's among them, number pictures so that this one can't tell
/// whether an earlier one is still to come. It holds each back until it has the
/// next. Asking for it sooner makes OpenH264 lose track of the memory it was in,
/// and fail a few pictures later, so that's left for [`finish`](Self::finish).
pub struct FilmDecoder {
    decoder: Decoder,
    /// What the pictures inside are called, in the order they'll come out.
    inside: VecDeque<usize>,
}

/// A picture that came out: what it's called, and as a JPEG if it was wanted.
pub type Shown = (usize, Option<Vec<u8>>);

/// Largest recorded edge played.
const MAX_FILM_EDGE: usize = 4096;
/// Largest edge drawn.
const SHOWN_EDGE: usize = 1280;

impl FilmDecoder {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            decoder: Decoder::new().map_err(err)?,
            inside: VecDeque::new(),
        })
    }

    /// Forget what's inside, to begin elsewhere at a keyframe.
    pub fn restart(&mut self) -> Result<(), Error> {
        if !self.inside.is_empty() {
            *self = Self::new()?;
        }
        Ok(())
    }

    /// Decode the frame called `name`. What comes out may be an earlier one, and
    /// is drawn if `look` says how.
    pub fn decode(
        &mut self,
        name: usize,
        annex_b: &[u8],
        look: impl FnOnce(usize) -> Option<Look>,
    ) -> Result<Option<Shown>, Error> {
        let wait = DecodeOptions::new().flush_after_decode(Flush::NoFlush);
        self.inside.push_back(name);
        let decoded = self.decoder.decode_with_options(annex_b, wait);
        let Some(yuv) = decoded.map_err(err)? else {
            return Ok(None);
        };
        let name = self.inside.pop_front().unwrap_or(name);
        let jpeg = look(name).map(|look| Self::draw(&yuv, look)).transpose()?;
        Ok(Some((name, jpeg)))
    }

    /// The last picture, when no more frames will come. The next to be decoded
    /// must be a keyframe.
    pub fn finish(
        &mut self,
        look: impl FnOnce(usize) -> Option<Look>,
    ) -> Result<Option<Shown>, Error> {
        let Some(name) = self.inside.pop_back() else {
            return Ok(None);
        };
        let left = self.decoder.flush_remaining().map_err(err)?;
        let shown = match (left.last(), look(name)) {
            (Some(yuv), Some(look)) => Some((name, Some(Self::draw(yuv, look)?))),
            (Some(_), None) => Some((name, None)),
            (None, _) => None,
        };
        drop(left);
        *self = Self::new()?;
        Ok(shown)
    }

    fn draw(yuv: &DecodedYUV<'_>, look: Look) -> Result<Vec<u8>, Error> {
        let (w, h) = yuv.dimensions();
        if !(2..=MAX_FILM_EDGE).contains(&w) || !(2..=MAX_FILM_EDGE).contains(&h) {
            return Err(Error::Codec(format!("{w}x{h} video")));
        }
        let planes = (yuv.y(), yuv.u(), yuv.v());
        let (rgb, w, h) = draw(planes, yuv.strides(), (w, h), look, SHOWN_EDGE);
        jpeg(&rgb, w, h)
    }

    /// Decode a keyframe to a small RGB picture that fills `size`, losing
    /// whatever sticks out at the sides. For a new decoder only.
    pub fn thumbnail(
        &mut self,
        annex_b: &[u8],
        look: Look,
        (w, h): (usize, usize),
    ) -> Result<Option<Vec<u8>>, Error> {
        let Some(yuv) = self.decoder.decode(annex_b).map_err(err)? else {
            return Ok(None);
        };
        let from = yuv.dimensions();
        if !(2..=MAX_FILM_EDGE).contains(&from.0) || !(2..=MAX_FILM_EDGE).contains(&from.1) {
            return Err(Error::Codec(format!("{}x{} video", from.0, from.1)));
        }
        let planes = (yuv.y(), yuv.u(), yuv.v());
        let (rgb, big_w, big_h) = draw(planes, yuv.strides(), from, look, 480);
        // The largest window of the right shape, averaged down.
        let (win_w, win_h) = if big_w * h > big_h * w {
            ((big_h * w / h).max(1), big_h)
        } else {
            (big_w, (big_w * h / w).max(1))
        };
        let (left, top) = ((big_w - win_w) / 2, (big_h - win_h) / 2);
        let span = |i: usize, of: usize, win: usize| {
            let start = i * win / of;
            start..((i + 1) * win / of).max(start + 1)
        };
        let mut out = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut n) = ([0u32; 3], 0);
                for sy in span(y, h, win_h) {
                    for sx in span(x, w, win_w) {
                        let at = ((top + sy) * big_w + left + sx) * 3;
                        for (s, c) in sum.iter_mut().zip(&rgb[at..at + 3]) {
                            *s += u32::from(*c);
                        }
                        n += 1;
                    }
                }
                out.extend(sum.map(|s| (s / n) as u8));
            }
        }
        Ok(Some(out))
    }
}

/// Turn, shrink to fit and colour a picture, in one pass.
fn draw(
    (ys, us, vs): (&[u8], &[u8], &[u8]),
    (y_stride, u_stride, v_stride): (usize, usize, usize),
    (w, h): (usize, usize),
    look: Look,
    edge: usize,
) -> (Vec<u8>, usize, usize) {
    let long = w.max(h).max(edge);
    let (sw, sh) = (w * edge / long, h * edge / long);
    let sideways = matches!(look.rotation, 90 | 270);
    let (sw, sh) = (sw.max(1), sh.max(1));
    let (out_w, out_h) = if sideways { (sh, sw) } else { (sw, sh) };

    // For each step along a source axis: the two samples to blend, how much of
    // the second (of 256), and the chroma sample.
    let axis = |shown: usize, size: usize, backwards: bool| -> Vec<(usize, usize, i32, usize)> {
        (0..shown)
            .map(|i| {
                let i = if backwards { shown - 1 - i } else { i };
                let at = ((2 * i + 1) * size * 128 / shown).saturating_sub(128);
                let first = (at / 256).min(size - 1);
                let chroma = (first / 2).min((size / 2).max(1) - 1);
                (first, (first + 1).min(size - 1), (at % 256) as i32, chroma)
            })
            .collect()
    };
    let columns = axis(sw, w, matches!(look.rotation, 180 | 270));
    let rows = axis(sh, h, matches!(look.rotation, 90 | 180));

    // 8.8 fixed point: luma gain, then red from V, green from U and V, blue
    // from U.
    let (gain, black) = if look.full_range { (256, 0) } else { (298, 16) };
    let [rv, gu, gv, bu] = match (look.bt709, look.full_range) {
        (false, false) => [409, 100, 208, 516],
        (false, true) => [359, 88, 183, 454],
        (true, false) => [459, 55, 136, 541],
        (true, true) => [403, 48, 120, 475],
    };
    let mut rgb = vec![0; out_w * out_h * 3];
    for (i, px) in rgb.chunks_exact_mut(3).enumerate() {
        let (col, row) = (i % out_w, i / out_w);
        let (x, y) = if sideways { (row, col) } else { (col, row) };
        let ((x0, x1, fx, cx), (y0, y1, fy, cy)) = (columns[x], rows[y]);
        let line = |y: usize| {
            let row = &ys[y * y_stride..];
            i32::from(row[x0]) * (256 - fx) + i32::from(row[x1]) * fx
        };
        let luma = (line(y0) * (256 - fy) + line(y1) * fy) >> 16;
        let u = i32::from(us[cy * u_stride + cx]) - 128;
        let v = i32::from(vs[cy * v_stride + cx]) - 128;
        let luma = (luma - black) * gain + 128;
        px[0] = ((luma + rv * v) >> 8).clamp(0, 255) as u8;
        px[1] = ((luma - gu * u - gv * v) >> 8).clamp(0, 255) as u8;
        px[2] = ((luma + bu * u) >> 8).clamp(0, 255) as u8;
    }
    (rgb, out_w, out_h)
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

    /// A white top-left quarter lands where each turn puts it.
    #[test]
    fn recorded_pictures_are_turned_and_shrunk() {
        let (w, h) = (1920, 1080);
        let ys: Vec<u8> = (0..w * h)
            .map(|i| {
                if i % w < w / 2 && i / w < h / 2 {
                    255
                } else {
                    0
                }
            })
            .collect();
        let chroma = vec![128; w * h / 4];
        for (rotation, size, corner) in [
            (0, (1280, 720), (0, 0)),
            (90, (720, 1280), (1, 0)),
            (180, (1280, 720), (1, 1)),
            (270, (720, 1280), (0, 1)),
        ] {
            let look = Look {
                rotation,
                full_range: true,
                bt709: true,
            };
            let planes = (&ys[..], &chroma[..], &chroma[..]);
            let (rgb, ow, oh) = draw(planes, (w, w / 2, w / 2), (w, h), look, SHOWN_EDGE);
            assert_eq!((ow, oh), size);
            for (cx, cy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (ow / 4 + cx * ow / 2, oh / 4 + cy * oh / 2);
                let white = rgb[(y * ow + x) * 3];
                let expected = if (cx, cy) == corner { 255 } else { 0 };
                assert_eq!(white, expected, "turned {rotation}, corner {cx},{cy}");
            }
        }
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
