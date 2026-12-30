//! Several recordings, cut up and played together as one.

use crate::player::Wave;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use spacetime_core::manifest::{AudioParams, SampleFormat};
use spacetime_mix::Resampler;
use spacetime_storage::TrackFile;
use std::collections::VecDeque;
use std::path::Path;

/// Beginnings and ends are softened over this long, or they would click.
const FADE: f64 = 0.005;
/// Samples heard before the first one wanted, for the resampler to settle on.
const SETTLE: f64 = 64.0;
/// Closer together than this is the same moment.
const SAME: f64 = 1e-6;
/// Samples a second in an exported file.
const EXPORT_RATE: u32 = 48_000;

/// A stretch of a recording, and when it plays. All in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub at: f64,
    /// Within the recording.
    pub from: f64,
    pub to: f64,
}

impl Span {
    pub fn end(&self) -> f64 {
        self.at + self.to - self.from
    }

    /// The part of this that a recording covers, if it begins at `starts` and
    /// lasts for `seconds`. The result counts from the recording's beginning.
    pub fn within(&self, starts: f64, seconds: f64) -> Option<Self> {
        let from = self.from.max(starts);
        let to = self.to.min(starts + seconds);
        (to > from).then_some(Self {
            at: self.at + from - self.from,
            from: from - starts,
            to: to - starts,
        })
    }
}

/// In order, with those that carry straight on from each other made into one.
pub(crate) fn join(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut joined: Vec<Span> = Vec::new();
    for span in spans {
        match joined.last_mut() {
            Some(last)
                if (last.end() - span.at).abs() < SAME && (last.to - span.from).abs() < SAME =>
            {
                last.to = span.to;
            }
            _ => joined.push(span),
        }
    }
    joined
}

struct Voice {
    wave: Wave,
    from: f64,
    /// When it is heard, in samples of the result.
    begins: u64,
    ends: u64,
    /// Converted and waiting, from `at` on.
    ready: VecDeque<[f32; 2]>,
    at: Option<u64>,
    next: u64,
    convert: [Resampler; 2],
    failed: bool,
}

impl Voice {
    fn new(wave: Wave, span: Span, rate: u32) -> Self {
        let sample = |seconds: f64| (seconds * f64::from(rate)).round().max(0.0) as u64;
        let from = wave.params.sample_rate;
        Self {
            from: span.from,
            begins: sample(span.at),
            ends: sample(span.end()),
            ready: VecDeque::new(),
            at: None,
            next: 0,
            convert: [(); 2].map(|()| Resampler::new(from, rate)),
            failed: false,
            wave,
        }
    }

    /// Add what is heard of this from sample `pos` on.
    fn add(&mut self, pos: u64, out: &mut [[f32; 2]], rate: u32) {
        let begin = self.begins.max(pos);
        let end = self.ends.min(pos + out.len() as u64);
        if begin >= end || self.failed {
            return;
        }
        let source = self.wave.params.sample_rate;
        let mut early = 0;
        if self.at != Some(begin) {
            let from = self.from + (begin - self.begins) as f64 / f64::from(rate);
            let settle = SETTLE.min((from * f64::from(rate)).floor());
            let from = from - settle / f64::from(rate);
            self.next = (from * f64::from(source)).round() as u64;
            early = settle as usize;
            self.convert = [(); 2].map(|()| Resampler::new(source, rate));
            self.ready.clear();
        }
        let wanted = early + (end - begin) as usize;
        let block = u64::from(source / 20).max(1);
        while self.ready.len() < wanted {
            let [mut left, mut right] = match self.wave.read(self.next, block) {
                Ok(read) => read,
                Err(e) => {
                    log::error!("reading sound: {e:#}");
                    self.failed = true;
                    return;
                }
            };
            self.next += block;
            // Past the end there is silence, which also pushes the last of it
            // through the resampler.
            left.resize(block as usize, 0.0);
            right.resize(block as usize, 0.0);
            let mut converted = [Vec::new(), Vec::new()];
            self.convert[0].process(&left, 1.0, &mut converted[0]);
            self.convert[1].process(&right, 1.0, &mut converted[1]);
            let [left, right] = converted;
            self.ready
                .extend(left.into_iter().zip(right).map(|(l, r)| [l, r]));
        }
        let fade = FADE * f64::from(rate);
        let edge = |away: u64| (away as f64 / fade).min(1.0) as f32;
        let into = &mut out[(begin - pos) as usize..];
        for (n, (out, heard)) in into
            .iter_mut()
            .zip(self.ready.drain(..wanted).skip(early))
            .enumerate()
        {
            let now = begin + n as u64;
            let gain = edge(now - self.begins) * edge(self.ends - now);
            out[0] += heard[0] * gain;
            out[1] += heard[1] * gain;
        }
        self.at = Some(end);
    }
}

/// Plays any number of recordings at once, from any point.
pub(crate) struct Mixer {
    voices: Vec<Voice>,
    rate: u32,
    pos: u64,
    ends: u64,
}

impl Mixer {
    pub fn new(sounds: Vec<(Wave, Vec<Span>)>, rate: u32) -> Self {
        let voices: Vec<_> = sounds
            .into_iter()
            .flat_map(|(wave, spans)| {
                join(spans)
                    .into_iter()
                    .map(move |span| Voice::new(wave.clone(), span, rate))
            })
            .collect();
        Self {
            ends: voices.iter().map(|v| v.ends).max().unwrap_or(0),
            voices,
            rate,
            pos: 0,
        }
    }

    pub fn seek(&mut self, seconds: f64) {
        self.pos = (seconds * f64::from(self.rate)).round().max(0.0) as u64;
    }

    /// Nothing more will be heard.
    pub fn is_over(&self) -> bool {
        self.pos >= self.ends
    }

    /// The next `count` moments, as left and right.
    pub fn read(&mut self, count: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; count];
        for voice in &mut self.voices {
            voice.add(self.pos, &mut out, self.rate);
        }
        self.pos += count as u64;
        out
    }

    fn problem(&self) -> bool {
        self.voices.iter().any(|v| v.failed)
    }
}

/// Write `seconds` of it to a new file, however soon the last of it is heard: a
/// camera can outlast its microphone. Nothing is limited or evened out: 32-bit float
/// has room for everyone talking at once.
pub(crate) fn export(sounds: Vec<(Wave, Vec<Span>)>, seconds: f64, path: &Path) -> Result<()> {
    let params = AudioParams {
        sample_rate: EXPORT_RATE,
        channels: 2,
        format: SampleFormat::F32,
    };
    let mut mixer = Mixer::new(sounds, EXPORT_RATE);
    mixer.ends = (seconds * f64::from(EXPORT_RATE)).round() as u64;
    let mut file = TrackFile::create(path, Some(&params))
        .with_context(|| format!("Can't create {}", path.display()))?;
    let written = (|| {
        while !mixer.is_over() {
            let left = (mixer.ends - mixer.pos).min(u64::from(EXPORT_RATE)) as usize;
            let bytes: Vec<u8> = (mixer.read(left).iter().flatten())
                .flat_map(|s| s.to_le_bytes())
                .collect();
            file.append(&bytes)?;
        }
        anyhow::ensure!(!mixer.problem(), "One of the recordings can't be read.");
        Ok(file.checkpoint()?)
    })();
    if written.is_err() {
        // Half a file is worse than none. We created it a moment ago.
        let _ = std::fs::remove_file(path);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn span(at: f64, from: f64, to: f64) -> Span {
        Span { at, from, to }
    }

    /// Seconds of a steady level.
    fn level(dir: &Path, name: &str, rate: u32, seconds: u32, level: f32) -> Wave {
        let path: PathBuf = dir.join(name);
        let params = AudioParams {
            sample_rate: rate,
            channels: 1,
            format: SampleFormat::F32,
        };
        let mut file = TrackFile::create(&path, Some(&params)).unwrap();
        file.append(&level.to_le_bytes().repeat((rate * seconds) as usize))
            .unwrap();
        Wave::open(path, params).unwrap()
    }

    #[test]
    fn spans_are_cut_to_what_was_recorded() {
        // Someone who began 2 seconds in, and recorded for 5.
        assert_eq!(
            span(10.0, 0.0, 4.0).within(2.0, 5.0),
            Some(span(12.0, 0.0, 2.0))
        );
        assert_eq!(
            span(0.0, 6.0, 9.0).within(2.0, 5.0),
            Some(span(0.0, 4.0, 5.0))
        );
        assert_eq!(span(0.0, 0.0, 2.0).within(2.0, 5.0), None);
    }

    #[test]
    fn a_split_with_nothing_removed_changes_nothing() {
        let whole = vec![span(1.0, 0.0, 4.0)];
        let split = vec![span(3.5, 2.5, 4.0), span(1.0, 0.0, 2.5)];
        assert_eq!(join(split), whole);
        let apart = vec![span(0.0, 0.0, 1.0), span(1.0, 1.5, 2.0)];
        assert_eq!(join(apart.clone()), apart);
    }

    #[test]
    fn everyone_is_heard_where_they_were_put() {
        let dir = tempfile::tempdir().unwrap();
        let ana = level(dir.path(), "ana.wav", 48_000, 4, 0.25);
        let ben = level(dir.path(), "ben.wav", 44_100, 4, 0.5);
        let sounds = || {
            vec![
                (ana.clone(), vec![span(0.0, 0.0, 1.0), span(2.0, 3.0, 4.0)]),
                (ben.clone(), vec![span(0.5, 1.0, 3.0)]),
            ]
        };
        let expected = |t: f64| {
            let ana = (0.0..1.0).contains(&t) || (2.0..3.0).contains(&t);
            let ben = (0.5..2.5).contains(&t);
            f32::from(ana) * 0.25 + f32::from(ben) * 0.5
        };
        let edges = [0.0, 0.5, 1.0, 2.0, 2.5, 3.0];
        let check = |from: f64, heard: &[[f32; 2]]| {
            for (n, [l, r]) in heard.iter().enumerate() {
                let t = from + n as f64 / 48_000.0;
                if edges.iter().all(|e| (t - e).abs() > 0.006) {
                    assert!((l - expected(t)).abs() < 0.001 && l == r, "{l} at {t}");
                }
            }
        };
        let mut mixer = Mixer::new(sounds(), 48_000);
        let mut heard = Vec::new();
        while !mixer.is_over() {
            heard.extend(mixer.read(1_234));
        }
        assert!((heard.len() as i64 - 144_000).abs() < 1_300);
        check(0.0, &heard);
        // Nothing begins or ends with a jump.
        let step = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs());
        let most = step.fold(0.0, f32::max);
        assert!(most < 0.01, "jumps by {most}");

        mixer.seek(1.75);
        check(1.75, &mixer.read(30_000));

        let path = dir.path().join("out.wav");
        // A second longer than there is anything to hear.
        export(sounds(), 4.0, &path).unwrap();
        let params = AudioParams {
            sample_rate: EXPORT_RATE,
            channels: 2,
            format: SampleFormat::F32,
        };
        let wave = Wave::open(path.clone(), params).unwrap();
        assert_eq!(wave.len, 192_000);
        let [left, _] = wave.read(0, wave.len).unwrap();
        check(0.0, &left.iter().map(|l| [*l, *l]).collect::<Vec<_>>());
        // It never replaces anything, not even another export.
        assert!(export(sounds(), 4.0, &path).is_err() && path.exists());
    }
}
