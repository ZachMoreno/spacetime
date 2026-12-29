//! Writes H.264 from a hardware encoder as fragmented MP4.
//!
//! Phones encode video themselves but offer no way to write an MP4 that is
//! playable before it's finished, which is what recordings here must be: each
//! fragment stands alone, so a crash costs at most the last second.

/// Ticks per second.
const TIMESCALE: u32 = 90_000;
const KEY: u32 = 0x0200_0000;
const NOT_KEY: u32 = 0x0101_0000;

struct Sample {
    /// In ticks from the first sample.
    at: u64,
    key: bool,
    data: Vec<u8>,
}

/// One recording.
pub struct Fmp4 {
    first_us: Option<i64>,
    waiting: Vec<Sample>,
    sequence: u32,
}

/// The picture as encoded, and the clockwise turn that puts it upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u16,
    pub height: u16,
    pub rotation: u16,
}

impl Fmp4 {
    /// Returns the start of the file too. `config` is Annex B parameter sets;
    /// `None` if it lacks them.
    pub fn new(frame: Frame, config: &[u8]) -> Option<(Self, Vec<u8>)> {
        let sps = nals(config).find(|n| n[0] & 31 == 7 && n.len() >= 4)?;
        let pps = nals(config).find(|n| n[0] & 31 == 8)?;
        let writer = Self {
            first_us: None,
            waiting: Vec::new(),
            sequence: 0,
        };
        Some((writer, header(frame, sps, pps)))
    }

    /// Add one encoded picture. Returns the fragment it completes, if any.
    pub fn push(&mut self, us: i64, key: bool, annex_b: &[u8]) -> Option<Vec<u8>> {
        let first = *self.first_us.get_or_insert(us);
        let mut at = (us - first).max(0) as u64 * u64::from(TIMESCALE) / 1_000_000;
        if let Some(last) = self.waiting.last() {
            at = at.max(last.at + 1);
        }
        let done = (key && !self.waiting.is_empty()).then(|| self.fragment(at));
        let mut data = Vec::with_capacity(annex_b.len() + 8);
        // Parameter sets live in the header, and delimiters mean nothing here.
        for nal in nals(annex_b).filter(|n| !matches!(n[0] & 31, 7..=9)) {
            data.extend((nal.len() as u32).to_be_bytes());
            data.extend(nal);
        }
        self.waiting.push(Sample { at, key, data });
        done
    }

    /// The last fragment.
    pub fn finish(mut self) -> Option<Vec<u8>> {
        let [.., last] = &self.waiting[..] else {
            return None;
        };
        let step = match &self.waiting[..] {
            [.., a, b] => b.at - a.at,
            _ => u64::from(TIMESCALE / 30),
        };
        let end = last.at + step;
        Some(self.fragment(end))
    }

    fn fragment(&mut self, end: u64) -> Vec<u8> {
        self.sequence += 1;
        let samples = std::mem::take(&mut self.waiting);
        let mut runs = Vec::new();
        for (i, s) in samples.iter().enumerate() {
            let next = samples.get(i + 1).map_or(end, |n| n.at);
            runs.extend(((next - s.at) as u32).to_be_bytes());
            runs.extend((s.data.len() as u32).to_be_bytes());
            runs.extend(if s.key { KEY } else { NOT_KEY }.to_be_bytes());
        }
        let moof = |offset: u32| {
            let trun = [
                &(samples.len() as u32).to_be_bytes()[..],
                &be(&[offset]),
                &runs,
            ]
            .concat();
            let traf = [
                // Offsets count from this fragment's start.
                full(b"tfhd", 0, 0x02_0000, &be(&[1])),
                full(b"tfdt", 1, 0, &samples[0].at.to_be_bytes()),
                // Offset, then duration, size and flags per sample.
                full(b"trun", 0, 0x701, &trun),
            ]
            .concat();
            let sequence = full(b"mfhd", 0, 0, &be(&[self.sequence]));
            atom(b"moof", &[sequence, atom(b"traf", &traf)].concat())
        };
        let offset = moof(0).len() as u32 + 8;
        let mut out = moof(offset);
        let media: Vec<u8> = samples.iter().flat_map(|s| &s.data).copied().collect();
        out.extend(atom(b"mdat", &media));
        out
    }
}

/// Split at `00 00 01` start codes.
fn nals(annex_b: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= annex_b.len() {
        if annex_b[i..i + 3] == [0, 0, 1] {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    (0..starts.len()).filter_map(move |n| {
        let end = starts.get(n + 1).copied().unwrap_or(annex_b.len());
        let mut nal = &annex_b[starts[n] + 3..end];
        // A four-byte start code's first zero, or padding.
        while let [rest @ .., 0] = nal {
            nal = rest;
        }
        (!nal.is_empty()).then_some(nal)
    })
}

fn be(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}

fn full(kind: &[u8; 4], version: u32, flags: u32, body: &[u8]) -> Vec<u8> {
    atom(kind, &[&be(&[version << 24 | flags]), body].concat())
}

/// Turns the picture clockwise and moves it back into view.
fn matrix(f: Frame) -> Vec<u8> {
    const ONE: i32 = 1 << 16;
    let (w, h) = (i32::from(f.width) << 16, i32::from(f.height) << 16);
    let (a, b, c, d, x, y) = match f.rotation {
        90 => (0, ONE, -ONE, 0, h, 0),
        180 => (-ONE, 0, 0, -ONE, w, h),
        270 => (0, -ONE, ONE, 0, 0, w),
        _ => (ONE, 0, 0, ONE, 0, 0),
    };
    [a, b, 0, c, d, 0, x, y, 1 << 30]
        .iter()
        .flat_map(|v| v.to_be_bytes())
        .collect()
}

fn header(frame: Frame, sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let (w, h) = (u32::from(frame.width), u32::from(frame.height));
    let identity = matrix(Frame {
        rotation: 0,
        ..frame
    });

    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    avcc.extend((sps.len() as u16).to_be_bytes());
    avcc.extend(sps);
    avcc.push(1);
    avcc.extend((pps.len() as u16).to_be_bytes());
    avcc.extend(pps);
    if matches!(sps[1], 100 | 110 | 122 | 144) {
        // 4:2:0, 8 bits, nothing more.
        avcc.extend([0xfd, 0xf8, 0xf8, 0]);
    }
    let mut avc1 = be(&[0, 1, 0, 0, 0, 0, w << 16 | h, 72 << 16, 72 << 16, 0]);
    avc1.extend((1u16).to_be_bytes());
    avc1.extend([0; 32]);
    avc1.extend([0, 24, 0xff, 0xff]);
    avc1.extend(atom(b"avcC", &avcc));

    let stbl = [
        full(b"stsd", 0, 0, &[be(&[1]), atom(b"avc1", &avc1)].concat()),
        full(b"stts", 0, 0, &be(&[0])),
        full(b"stsc", 0, 0, &be(&[0])),
        full(b"stsz", 0, 0, &be(&[0, 0])),
        full(b"stco", 0, 0, &be(&[0])),
    ]
    .concat();
    let dref = [be(&[1]), full(b"url ", 0, 1, &[])].concat();
    let minf = [
        full(b"vmhd", 0, 1, &[0; 8]),
        atom(b"dinf", &full(b"dref", 0, 0, &dref)),
        atom(b"stbl", &stbl),
    ]
    .concat();
    let hdlr = [&be(&[0])[..], b"vide", &[0; 12], b"video\0"].concat();
    let mdia = [
        // Language "und".
        full(b"mdhd", 0, 0, &be(&[0, 0, TIMESCALE, 0, 0x55c4_0000])),
        full(b"hdlr", 0, 0, &hdlr),
        atom(b"minf", &minf),
    ]
    .concat();
    let tkhd = [
        be(&[0, 0, 1, 0, 0, 0, 0, 0, 0]),
        matrix(frame),
        be(&[w << 16, h << 16]),
    ]
    .concat();
    let trak = [full(b"tkhd", 0, 3, &tkhd), atom(b"mdia", &mdia)].concat();
    let mvhd = [
        be(&[0, 0, TIMESCALE, 0, 0x1_0000, 0x0100_0000, 0, 0]),
        identity,
        be(&[0, 0, 0, 0, 0, 0, 2]),
    ]
    .concat();
    let moov = [
        full(b"mvhd", 0, 0, &mvhd),
        atom(b"trak", &trak),
        atom(b"mvex", &full(b"trex", 0, 0, &be(&[1, 1, 0, 0, 0]))),
    ]
    .concat();
    let ftyp = [&b"iso5"[..], &be(&[512]), b"iso5iso6mp41"].concat();
    [atom(b"ftyp", &ftyp), atom(b"moov", &moov)].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_mix::{Picture, VideoSender};
    use std::process::Command;

    /// Left half white, right half black.
    fn split_picture() -> Picture {
        let (w, h) = (640, 360);
        let mut i420: Vec<u8> = (0..w * h)
            .map(|i| if i % w < w / 2 { 235 } else { 16 })
            .collect();
        i420.resize(w * h * 3 / 2, 128);
        Picture::new(w, h, i420).unwrap()
    }

    fn recording(rotation: u16) -> Vec<Vec<u8>> {
        let mut encoder = VideoSender::new(500_000).unwrap();
        let picture = split_picture();
        let mut writer = None;
        let mut parts = Vec::new();
        for n in 0..60i64 {
            if n % 20 == 0 {
                encoder.want_keyframe();
            }
            let Some((key, data)) = encoder.encode(&picture).unwrap() else {
                continue;
            };
            let frame = Frame {
                width: 640,
                height: 360,
                rotation,
            };
            let writer = writer.get_or_insert_with(|| {
                let (writer, head) = Fmp4::new(frame, &data).unwrap();
                parts.push(head);
                writer
            });
            parts.extend(writer.push(7_000_000 + n * 33_333, key, &data));
        }
        parts.extend(writer.unwrap().finish());
        parts
    }

    #[test]
    fn each_keyframe_starts_a_fragment() {
        let parts = recording(0);
        assert_eq!(parts.len(), 4);
        assert_eq!(&parts[0][4..8], b"ftyp");
        assert!(parts[1..].iter().all(|p| &p[4..8] == b"moof"));
    }

    #[test]
    fn needs_parameter_sets() {
        let frame = Frame {
            width: 640,
            height: 360,
            rotation: 0,
        };
        assert!(Fmp4::new(frame, &[0, 0, 1, 0x65, 1, 2]).is_none());
        assert!(Fmp4::new(frame, &[]).is_none());
    }

    #[test]
    fn start_codes_of_either_length_are_found() {
        let stream = [0, 0, 0, 1, 0x67, 9, 0, 0, 1, 0x68, 8, 0, 0, 0, 1, 0x65, 7];
        let found: Vec<_> = nals(&stream).collect();
        assert_eq!(found, [&[0x67, 9][..], &[0x68, 8], &[0x65, 7]]);
    }

    /// Judged by FFmpeg, where installed: every frame decodes, even with the
    /// end cut off, and the picture comes out turned the right way.
    #[test]
    fn players_accept_it_upright() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return eprintln!("skipped: no ffmpeg");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        // Which corner is white, after turning: (x, y) out of the final size.
        for (rotation, size, white, black) in [
            (0, (640, 360), (100, 180), (500, 180)),
            (90, (360, 640), (180, 100), (180, 500)),
            (180, (640, 360), (500, 180), (100, 180)),
            (270, (360, 640), (180, 500), (180, 100)),
        ] {
            let parts = recording(rotation);
            for (cut, frames) in [(0, 60), (1, 40)] {
                std::fs::write(&path, parts[..parts.len() - cut].concat()).unwrap();
                let out = Command::new("ffmpeg")
                    .args(["-v", "error", "-xerror", "-i"])
                    .arg(&path)
                    .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success() && said.is_empty(), "{said}");
                assert_eq!(out.stdout.len(), size.0 * size.1 * frames);
                let at = |(x, y): (usize, usize)| out.stdout[y * size.0 + x];
                assert!(at(white) > 200 && at(black) < 50, "turned {rotation}");
            }
        }
    }
}
