//! Reads recorded video back.
//!
//! Understands the fragmented MP4s that recordings here are: one H.264 track,
//! pictures stored in the order they're shown. A guest's file is untrusted, so
//! every size and offset in it is checked against the file before use.

use anyhow::{Context, Result, bail, ensure};
use spacetime_mix::Look;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Boxes other than media are small.
const MAX_BOX: u64 = 4 * 1024 * 1024;
const MAX_FRAME: u32 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Seconds from the start.
    pub at: f64,
    pub key: bool,
    offset: u64,
    len: u32,
}

/// A recording open for reading.
pub struct Film {
    file: File,
    pub look: Look,
    pub frames: Vec<Frame>,
    pub seconds: f64,
    /// Bytes in each picture part's length prefix.
    prefix: usize,
    /// Annex B parameter sets, which every keyframe needs before it.
    config: Vec<u8>,
}

/// What the movie header says.
struct Track {
    timescale: u32,
    look: Look,
    prefix: usize,
    config: Vec<u8>,
    /// Default duration, size and flags.
    defaults: [u32; 3],
}

impl Film {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let end = file.metadata()?.len();
        let (mut at, mut track, mut frames, mut clock) = (0u64, None, Vec::new(), 0u64);
        while at + 8 <= end {
            file.seek(SeekFrom::Start(at))?;
            let mut head = [0; 16];
            file.read_exact(&mut head[..8])?;
            let mut size = u64::from(u32::from_be_bytes(head[..4].try_into()?));
            let mut skip = 8;
            if size == 1 && at + 16 <= end {
                file.read_exact(&mut head[8..])?;
                size = u64::from_be_bytes(head[8..].try_into()?);
                skip = 16;
            }
            // Still arriving, or cut short: what came before it plays.
            let Some(next) = at.checked_add(size).filter(|n| size >= skip && *n <= end) else {
                break;
            };
            let kind = &head[4..8];
            if kind == b"moov" || kind == b"moof" {
                ensure!(size <= MAX_BOX, "oversized header");
                let mut body = vec![0; (size - skip) as usize];
                file.read_exact(&mut body)?;
                if kind == b"moov" {
                    track = Some(movie(&body)?);
                } else {
                    let track = track.as_ref().context("no movie header")?;
                    let before = frames.len();
                    fragment(&body, at, track, &mut clock, &mut frames)?;
                    // Its media may not all be here yet.
                    let whole = |f: &Frame| f.offset + u64::from(f.len) <= end;
                    if !frames[before..].iter().all(whole) {
                        frames.truncate(before);
                        break;
                    }
                }
            }
            at = next;
        }
        let track = track.context("not a video")?;
        ensure!(!frames.is_empty(), "nothing recorded yet");
        let last = frames[frames.len() - 1].at;
        let step = last / (frames.len().max(2) - 1) as f64;
        Ok(Self {
            file,
            look: track.look,
            seconds: last + step,
            frames,
            prefix: track.prefix,
            config: track.config,
        })
    }

    /// The last frame at or before `seconds`.
    pub fn frame_at(&self, seconds: f64) -> usize {
        self.frames
            .partition_point(|f| f.at <= seconds)
            .saturating_sub(1)
    }

    /// Where decoding must begin in order to show `frame`.
    pub fn key_before(&self, frame: usize) -> usize {
        self.frames[..=frame]
            .iter()
            .rposition(|f| f.key)
            .unwrap_or(0)
    }

    /// One frame as Annex B, ready to decode.
    pub fn read(&mut self, index: usize) -> Result<Vec<u8>> {
        let frame = self.frames[index];
        let mut data = vec![0; frame.len as usize];
        self.file.seek(SeekFrom::Start(frame.offset))?;
        self.file.read_exact(&mut data)?;
        let mut out = Vec::with_capacity(data.len() + self.config.len() + 16);
        if frame.key {
            out.extend(&self.config);
        }
        let mut rest = &data[..];
        while rest.len() > self.prefix {
            let (len, after) = rest.split_at(self.prefix);
            let len = len.iter().fold(0usize, |n, b| n << 8 | usize::from(*b));
            ensure!(len <= after.len(), "damaged frame");
            out.extend([0, 0, 0, 1]);
            out.extend(&after[..len]);
            rest = &after[len..];
        }
        Ok(out)
    }
}

/// The boxes directly inside `body`.
fn boxes(mut body: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(body.get(..4)?.try_into().ok()?) as usize;
        let inside = body.get(8..size)?;
        let kind = &body[4..8];
        body = &body[size..];
        Some((kind, inside))
    })
}

fn find<'a>(body: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(body, |body, kind| {
        boxes(body).find(|(k, _)| k == *kind).map(|(_, b)| b)
    })
}

/// Big-endian fields, one after another.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(n).context("header cut short")?;
        self.0 = rest;
        Ok(now)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into()?))
    }
}

fn movie(moov: &[u8]) -> Result<Track> {
    let trak = find(moov, &[b"trak"]).context("no track")?;
    let mut tkhd = Fields(find(trak, &[b"tkhd"]).context("no track header")?);
    let version = tkhd.u32()? >> 24;
    tkhd.take(if version == 1 { 32 } else { 20 } + 16)?;
    let (a, b) = (tkhd.u32()? as i32, tkhd.u32()? as i32);
    let rotation = match (a.signum(), b.signum()) {
        (0, 1) => 90,
        (-1, 0) => 180,
        (0, -1) => 270,
        _ => 0,
    };

    let mut mdhd = Fields(find(trak, &[b"mdia", b"mdhd"]).context("no media header")?);
    let version = mdhd.u32()? >> 24;
    mdhd.take(if version == 1 { 16 } else { 8 })?;
    let timescale = mdhd.u32()?;
    ensure!(timescale > 0, "no timescale");

    let stsd = find(trak, &[b"mdia", b"minf", b"stbl", b"stsd"]).context("no format")?;
    let entries = stsd.get(8..).context("no format")?;
    let avc1 = find(entries, &[b"avc1"]).context("not H.264")?;
    let avcc = find(avc1.get(78..).context("no format")?, &[b"avcC"]).context("not H.264")?;
    let mut avcc = Fields(avcc);
    avcc.take(4)?;
    let prefix = usize::from(avcc.u8()? & 3) + 1;
    let (mut config, mut look) = (Vec::new(), Look::default());
    for mask in [31, 255] {
        for _ in 0..avcc.u8()? & mask {
            let len = avcc.u16()?;
            let set = avcc.take(len.into())?;
            if set.first().is_some_and(|b| b & 31 == 7) {
                look = colour(set).unwrap_or_default();
            }
            config.extend([0, 0, 0, 1]);
            config.extend(set);
        }
    }
    look.rotation = rotation;

    let mut defaults = [0; 3];
    if let Some(trex) = find(moov, &[b"mvex", b"trex"]) {
        let mut trex = Fields(trex);
        trex.take(12)?;
        for d in &mut defaults {
            *d = trex.u32()?;
        }
    }
    Ok(Track {
        timescale,
        look,
        prefix,
        config,
        defaults,
    })
}

/// Append the frames of one `moof` that begins at `start` in the file. `clock`
/// is where it begins in time, unless it says so itself.
fn fragment(
    moof: &[u8],
    start: u64,
    track: &Track,
    clock: &mut u64,
    frames: &mut Vec<Frame>,
) -> Result<()> {
    let traf = find(moof, &[b"traf"]).context("empty fragment")?;
    let mut tfhd = Fields(find(traf, &[b"tfhd"]).context("no fragment header")?);
    let flags = tfhd.u32()?;
    tfhd.u32()?; // which track: there is one
    let base = if flags & 1 != 0 { tfhd.u64()? } else { start };
    if flags & 2 != 0 {
        tfhd.u32()?;
    }
    let mut defaults = track.defaults;
    for (bit, d) in [8, 0x10, 0x20].into_iter().zip(&mut defaults) {
        if flags & bit != 0 {
            *d = tfhd.u32()?;
        }
    }
    if let Some(tfdt) = find(traf, &[b"tfdt"]) {
        let mut tfdt = Fields(tfdt);
        *clock = match tfdt.u32()? >> 24 {
            1 => tfdt.u64()?,
            _ => tfdt.u32()?.into(),
        };
    }
    let mut offset = base;
    for (_, trun) in boxes(traf).filter(|(k, _)| k == b"trun") {
        let mut trun = Fields(trun);
        let flags = trun.u32()?;
        let count = trun.u32()?;
        if flags & 1 != 0 {
            let relative = i64::from(trun.u32()? as i32);
            offset = base.checked_add_signed(relative).context("bad offset")?;
        }
        let first = if flags & 4 != 0 {
            Some(trun.u32()?)
        } else {
            None
        };
        // Without a size each, a few bytes could claim billions of frames.
        ensure!(flags & 0x200 != 0 || count <= 100_000, "too many frames");
        for n in 0..count {
            let mut field = |bit, default| match flags & bit {
                0 => Ok(default),
                _ => trun.u32(),
            };
            let duration = field(0x100, defaults[0])?;
            let len = field(0x200, defaults[1])?;
            let mut what = field(0x400, defaults[2])?;
            field(0x800, 0)?;
            if let Some(first) = first.filter(|_| n == 0) {
                what = first;
            }
            if len > MAX_FRAME {
                bail!("oversized frame");
            }
            frames.push(Frame {
                at: *clock as f64 / f64::from(track.timescale),
                key: what & 0x1_0000 == 0,
                offset,
                len,
            });
            offset = offset.checked_add(len.into()).context("bad offset")?;
            *clock = clock.checked_add(duration.into()).context("bad time")?;
        }
    }
    Ok(())
}

struct Bits<'a> {
    raw: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0u32, |value, _| {
            let bit = (*self.raw.get(self.at / 8)? >> (7 - self.at % 8)) & 1;
            self.at += 1;
            Some((value << 1) | u32::from(bit))
        })
    }

    /// An Exp-Golomb number.
    fn ue(&mut self) -> Option<u32> {
        let zeros = (0..32).find_map(|n| match self.bits(1) {
            Some(0) => None,
            Some(_) => Some(Some(n)),
            None => Some(None),
        })??;
        Some((1u32 << zeros) - 1 + self.bits(zeros)?)
    }
}

/// The colour a sequence parameter set describes. `None` if it doesn't say.
fn colour(sps: &[u8]) -> Option<Look> {
    // Undo the escaping that keeps start codes out of the data.
    let mut raw: Vec<u8> = Vec::with_capacity(sps.len());
    for &b in sps.get(1..)? {
        if b != 3 || !raw.ends_with(&[0, 0]) {
            raw.push(b);
        }
    }
    let mut b = Bits { raw: &raw, at: 0 };
    let profile = b.bits(8)?;
    b.bits(16)?;
    b.ue()?;
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138
    ) {
        if b.ue()? == 3 {
            b.bits(1)?;
        }
        b.ue()?;
        b.ue()?;
        b.bits(1)?;
        if b.bits(1)? == 1 {
            return None; // scaling matrices: nothing here writes them
        }
    }
    b.ue()?;
    match b.ue()? {
        0 => {
            b.ue()?;
        }
        1 => return None,
        _ => {}
    }
    b.ue()?;
    b.bits(1)?;
    b.ue()?;
    b.ue()?;
    if b.bits(1)? == 0 {
        b.bits(1)?;
    }
    b.bits(1)?;
    if b.bits(1)? == 1 {
        for _ in 0..4 {
            b.ue()?;
        }
    }
    if b.bits(1)? == 0 {
        return None;
    }
    if b.bits(1)? == 1 && b.bits(8)? == 255 {
        b.bits(32)?;
    }
    if b.bits(1)? == 1 {
        b.bits(1)?;
    }
    if b.bits(1)? == 0 {
        return None;
    }
    b.bits(3)?;
    let full_range = b.bits(1)? == 1;
    let bt709 = b.bits(1)? == 1 && {
        b.bits(16)?;
        b.bits(8)? == 1
    };
    Some(Look {
        rotation: 0,
        full_range,
        bt709,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmp4::{self, Fmp4};
    use spacetime_mix::{FilmDecoder, Picture, VideoSender};

    fn recording(rotation: u16) -> Vec<u8> {
        let mut encoder = VideoSender::new(500_000).unwrap();
        let picture = Picture::new(640, 360, vec![128; 640 * 360 * 3 / 2]).unwrap();
        let mut out = Vec::new();
        let mut writer = None;
        for n in 0..60i64 {
            if n % 20 == 0 {
                encoder.want_keyframe();
            }
            let (key, data) = encoder.encode(&picture).unwrap().expect("not skipped");
            let frame = fmp4::Frame {
                width: 640,
                height: 360,
                rotation,
            };
            let writer = writer.get_or_insert_with(|| {
                let (writer, head) = Fmp4::new(frame, &data).unwrap();
                out.extend(head);
                writer
            });
            out.extend(writer.push(n * 40_000, key, &data).unwrap_or_default());
        }
        out.extend(writer.unwrap().finish().unwrap());
        out
    }

    #[test]
    fn what_was_written_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        std::fs::write(&path, recording(90)).unwrap();
        let mut film = Film::open(&path).unwrap();
        assert_eq!((film.frames.len(), film.look.rotation), (60, 90));
        assert!((film.seconds - 2.4).abs() < 0.01, "{}", film.seconds);
        let keys: Vec<_> = (0..60).filter(|n| film.frames[*n].key).collect();
        assert_eq!(keys, [0, 20, 40]);
        assert_eq!(film.frame_at(1.0), 25);
        assert_eq!(film.key_before(25), 20);
        assert_eq!((film.frame_at(-1.0), film.frame_at(99.0)), (0, 59));

        // Starting at any keyframe works.
        let mut decoder = FilmDecoder::new().unwrap();
        for n in 20..=25 {
            let frame = film.read(n).unwrap();
            let look = |n| (n == 25).then_some(film.look);
            let (name, jpeg) = decoder.decode(n, &frame, look).unwrap().unwrap();
            assert_eq!((name, jpeg.is_some()), (n, n == 25));
        }
    }

    #[test]
    fn colour_is_read_from_parameter_sets() {
        // As written by x264 for 1080p with these settings, by FFmpeg.
        let Ok(out) = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=640x360:d=0.1"])
            .args([
                "-c:v",
                "libx264",
                "-color_range",
                "pc",
                "-colorspace",
                "bt709",
            ])
            .args(["-pix_fmt", "yuvj420p", "-f", "h264", "-"])
            .output()
        else {
            return eprintln!("skipped: no ffmpeg");
        };
        if !out.status.success() {
            return eprintln!("skipped: no x264");
        }
        let at = (out.stdout.windows(4))
            .position(|w| w[..3] == [0, 0, 1] && w[3] & 31 == 7)
            .unwrap();
        let look = colour(&out.stdout[at + 3..]).unwrap();
        assert!(look.full_range && look.bt709);
        assert_eq!(colour(&[0x67, 66, 0]), None);
        assert_eq!(colour(&[0x67; 40]).map(|l| l.rotation).unwrap_or(0), 0);
    }

    #[test]
    fn half_a_file_plays_and_rubbish_never_panics() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        let whole = recording(0);
        std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();
        assert_eq!(Film::open(&path).unwrap().frames.len(), 40);
        for junk in [&b""[..], b"not a video at all", &whole[..100]] {
            std::fs::write(&path, junk).unwrap();
            assert!(Film::open(&path).is_err());
        }
        // Damage every part of the headers in turn.
        for i in 0..1200.min(whole.len()) {
            let mut bad = whole.clone();
            bad[i] ^= 0xff;
            std::fs::write(&path, &bad).unwrap();
            if let Ok(mut film) = Film::open(&path) {
                for n in 0..film.frames.len().min(3) {
                    let _ = film.read(n);
                }
            }
        }
    }
}
