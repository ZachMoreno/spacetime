//! Editing a recording of everyone.
//!
//! An edit is a list of clips: which stretch of whose recording plays when. It
//! only ever points at the recordings, which stay exactly as they are.
//!
//! Someone's camera and microphone are one lane, cut together. Clips count time
//! from when the first person's recording began, so a clip that hasn't been
//! moved has `at == from`, and everyone's are lined up however late they were.

use crate::film::Film;
use crate::mix::Span;
use crate::player::{PLAYER, Program, Wave};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use spacetime_core::manifest::AudioParams;
use std::path::{Path, PathBuf};

/// How long the first and last pictures are shown when the camera started or
/// stopped a little apart from the microphone, in seconds.
const HOLD: f64 = 1.0;

/// Far more than anyone would make; bounds what a damaged file can ask for.
const MAX_CLIPS: usize = 10_000;
/// Starts further outside the host's recording than this are a clock gone
/// wrong, not somebody late.
const PLAUSIBLE: f64 = 5.0;

/// Someone's part of a recording, as files.
#[derive(Clone, Debug)]
pub(crate) struct LaneFiles {
    pub person: String,
    pub mine: bool,
    /// Unix milliseconds, by the host's clock.
    pub started_at_ms: u64,
    pub sound: Option<LaneFile>,
    pub video: Option<LaneFile>,
}

#[derive(Clone, Debug)]
pub(crate) struct LaneFile {
    pub file: String,
    pub audio: Option<AudioParams>,
    pub starts_at_ms: Option<u64>,
}

/// One file of a lane, in seconds.
#[derive(Clone, Debug, Serialize)]
pub struct TrackView {
    pub file: String,
    pub starts: f64,
    pub seconds: f64,
}

/// Someone's part of a recording.
#[derive(Clone, Debug, Serialize)]
pub struct LaneView {
    /// What clips refer to it by.
    pub id: String,
    pub person: String,
    pub mine: bool,
    /// What to ask [`Pictures`](crate::Pictures) for while it plays.
    pub picture: String,
    pub starts: f64,
    pub ends: f64,
    pub sound: Option<TrackView>,
    pub video: Option<TrackView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: u32,
    pub lane: String,
    #[serde(flatten)]
    pub span: Span,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub clips: Vec<Clip>,
    /// Lanes that aren't heard.
    #[serde(default)]
    pub muted: Vec<String>,
}

/// Everything needed to begin editing.
#[derive(Clone, Debug, Serialize)]
pub struct EditorView {
    pub take: usize,
    pub lanes: Vec<LaneView>,
    pub edit: Edit,
}

pub(crate) fn edit_path(dir: &Path, take: usize) -> PathBuf {
    dir.join(format!("edit-{take}.json"))
}

/// Where everyone was on one timeline, starting from 0.
pub(crate) fn lanes(files: &[LaneFiles], dir: &Path) -> Vec<LaneView> {
    let mut lanes: Vec<(LaneView, f64)> = Vec::new();
    // Everything is measured from the host's own start, whose clock it is.
    let zero = (files.iter().find(|f| f.mine))
        .or(files.first())
        .map_or(0, |f| f.started_at_ms);
    for person in files {
        let since = |ms: u64| (ms as f64 - zero as f64) / 1000.0;
        let track = |f: &Option<LaneFile>| {
            let f = f.as_ref()?;
            let path = dir.join(&f.file);
            // Nothing in it, or not readable: as if it weren't there.
            let seconds = match &f.audio {
                Some(params) => Wave::open(path, params.clone()).ok()?.seconds(),
                None => Film::open(&path).ok()?.seconds,
            };
            Some(TrackView {
                file: f.file.clone(),
                starts: since(f.starts_at_ms.unwrap_or(person.started_at_ms)),
                seconds,
            })
        };
        let (sound, video) = (track(&person.sound), track(&person.video));
        let Some(id) = sound.as_ref().or(video.as_ref()).map(|t| t.file.clone()) else {
            continue;
        };
        let tracks = || sound.iter().chain(&video);
        let starts = tracks().map(|t| t.starts).fold(f64::INFINITY, f64::min);
        let ends = tracks().map(|t| t.starts + t.seconds).fold(0.0, f64::max);
        let picture = format!("{PLAYER}-{}", lanes.len());
        let lane = LaneView {
            id,
            person: person.person.clone(),
            mine: person.mine,
            picture,
            starts,
            ends,
            sound,
            video,
        };
        lanes.push((lane, 0.0));
    }
    // A guest's clock is only as good as they say it is.
    let last = lanes.iter().filter(|(l, _)| l.mine).map(|(l, _)| l.ends);
    let last = last.fold(0.0, f64::max);
    for (lane, shift) in &mut lanes {
        let ok = lane.mine || (-PLAUSIBLE..=last + PLAUSIBLE).contains(&lane.starts);
        if !ok {
            *shift = -lane.starts;
        }
    }
    let first = (lanes.iter())
        .map(|(l, shift)| l.starts + shift)
        .fold(f64::INFINITY, f64::min);
    for (lane, shift) in &mut lanes {
        let by = *shift - first;
        lane.starts += by;
        lane.ends += by;
        for t in lane.sound.iter_mut().chain(&mut lane.video) {
            t.starts += by;
        }
    }
    lanes.into_iter().map(|(lane, _)| lane).collect()
}

/// Everything everyone recorded, uncut.
pub(crate) fn untouched(lanes: &[LaneView]) -> Edit {
    let clips = lanes.iter().zip(0..).map(|(lane, id)| Clip {
        id,
        lane: lane.id.clone(),
        span: Span {
            at: lane.starts,
            from: lane.starts,
            to: lane.ends,
        },
    });
    Edit {
        clips: clips.collect(),
        muted: Vec::new(),
    }
}

impl Edit {
    /// Refuse what can't be played.
    pub(crate) fn check(&self, lanes: &[LaneView]) -> Result<()> {
        ensure!(self.clips.len() <= MAX_CLIPS, "There are too many clips.");
        for clip in &self.clips {
            let Span { at, from, to } = clip.span;
            let known = lanes.iter().any(|l| l.id == clip.lane);
            // Also false for anything that isn't a number.
            let sound = at >= 0.0 && from >= 0.0 && to > from && at + to < 1e7;
            ensure!(known && sound, "That edit doesn't fit this recording.");
        }
        Ok(())
    }

    /// When the last of it ends.
    pub(crate) fn seconds(&self) -> f64 {
        let ends = self.clips.iter().map(|c| c.span.end());
        ends.fold(0.0, f64::max)
    }

    fn spans(&self, lane: &str, track: &TrackView) -> Vec<Span> {
        (self.clips.iter().filter(|c| c.lane == lane))
            .filter_map(|c| c.span.within(track.starts, track.seconds))
            .collect()
    }

    /// What is heard of each microphone.
    pub(crate) fn sounds(
        &self,
        lanes: &[LaneView],
        files: &[LaneFiles],
        dir: &Path,
    ) -> Result<Vec<(Wave, Vec<Span>)>> {
        let mut sounds = Vec::new();
        for lane in lanes.iter().filter(|l| !self.muted.contains(&l.id)) {
            let Some(track) = &lane.sound else { continue };
            let spans = self.spans(&lane.id, track);
            let params = (files.iter())
                .filter_map(|f| f.sound.as_ref())
                .find(|f| f.file == track.file)
                .and_then(|f| f.audio.clone())
                .context("That recording has no format.")?;
            if !spans.is_empty() {
                sounds.push((Wave::open(dir.join(&track.file), params)?, spans));
            }
        }
        Ok(sounds)
    }

    pub(crate) fn program(
        &self,
        take: usize,
        lanes: &[LaneView],
        files: &[LaneFiles],
        dir: &Path,
    ) -> Result<Program> {
        self.check(lanes)?;
        let mut films = Vec::new();
        for lane in lanes {
            let Some(track) = &lane.video else { continue };
            // The first picture is there already just before the film starts.
            let held = TrackView {
                starts: track.starts - HOLD,
                seconds: track.seconds + 2.0 * HOLD,
                ..track.clone()
            };
            let mut spans = self.spans(&lane.id, &held);
            for span in &mut spans {
                span.from -= HOLD;
                span.to -= HOLD;
            }
            if !spans.is_empty() {
                let film = Film::open(&dir.join(&track.file))?;
                films.push((lane.picture.clone(), film, spans));
            }
        }
        Ok(Program {
            file: format!("edit-{take}"),
            edit: Some(take),
            films,
            sounds: self.sounds(lanes, files, dir)?,
            seconds: self.seconds(),
        })
    }
}

/// A name that isn't taken: `Recording 1 edit.wav`, `Recording 1 edit 2.wav`...
pub(crate) fn export_path(dir: &Path, take: usize) -> PathBuf {
    let name = |n: usize| match n {
        1 => format!("Recording {take} edit.wav"),
        n => format!("Recording {take} edit {n}.wav"),
    };
    (1..)
        .map(|n| dir.join(name(n)))
        .find(|p| !p.exists())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::manifest::SampleFormat;
    use spacetime_storage::TrackFile;

    fn person(dir: &Path, name: &str, start: u64, exact: Option<u64>, seconds: usize) -> LaneFiles {
        let params = AudioParams {
            sample_rate: 8_000,
            channels: 1,
            format: SampleFormat::I16,
        };
        let file = format!("{name}.wav");
        let mut track = TrackFile::create(dir.join(&file), Some(&params)).unwrap();
        track.append(&vec![1; 16_000 * seconds]).unwrap();
        LaneFiles {
            person: name.into(),
            mine: name == "host",
            started_at_ms: start,
            sound: Some(LaneFile {
                file,
                audio: Some(params),
                starts_at_ms: exact,
            }),
            video: None,
        }
    }

    #[test]
    fn late_starts_and_bad_clocks() {
        let dir = tempfile::tempdir().unwrap();
        let day = 86_400_000;
        let files = [
            person(dir.path(), "host", day, Some(day + 100), 10),
            // Joined 4 seconds in. Before the clocks were compared, theirs
            // seemed to be an hour out.
            person(dir.path(), "late", day - 3_600_000, Some(day + 4_100), 6),
            // Began first, by a hair.
            person(dir.path(), "early", day, Some(day + 50), 10),
            // Too old to say when, and wrong by a day.
            person(dir.path(), "wrong", 2 * day, None, 10),
        ];
        let lanes = lanes(&files, dir.path());
        let starts: Vec<_> = (lanes.iter())
            .map(|l| (l.starts * 1000.0).round() as i64)
            .collect();
        assert_eq!(starts, [100, 4_100, 50, 0]);
        assert_eq!(lanes[1].sound.as_ref().unwrap().starts, lanes[1].starts);
        assert!((lanes[1].ends - 10.1).abs() < 1e-6);

        let edit = untouched(&lanes);
        let program = edit.program(1, &lanes, &files, dir.path()).unwrap();
        assert!((program.seconds - 10.1).abs() < 1e-6);
        assert_eq!(program.sounds.len(), 4);
        let late = program.sounds[1].1[0];
        assert!((late.at - 4.1).abs() < 1e-6 && late.from == 0.0);

        let muted = Edit {
            muted: vec!["late.wav".into()],
            ..edit.clone()
        };
        assert_eq!(muted.sounds(&lanes, &files, dir.path()).unwrap().len(), 3);
        for (lane, at, to) in [
            ("../secret.wav", 0.0, 1.0),
            ("host.wav", f64::NAN, 1.0),
            ("host.wav", 0.0, 0.0),
            ("host.wav", -1.0, 1.0),
            ("host.wav", 0.0, f64::INFINITY),
        ] {
            let bad = Edit {
                clips: vec![Clip {
                    id: 0,
                    lane: lane.into(),
                    span: Span { at, from: 0.0, to },
                }],
                muted: Vec::new(),
            };
            assert!(bad.check(&lanes).is_err(), "{bad:?}");
        }
    }
}
