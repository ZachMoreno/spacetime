//! What has been recorded, as a list of files.

use crate::edit::{LaneFile, LaneFiles};
use crate::player::Reel;
use serde::Serialize;
use spacetime_core::SessionManifest;
use spacetime_core::manifest::TrackKind;
use spacetime_record::{Received, RecordedTrack, Recorder, Upload, UploadStatus};
use std::path::{Path, PathBuf};

/// One of our own recordings.
pub(crate) struct Take {
    pub name: String,
    pub folder: PathBuf,
    pub started_at_ms: u64,
    pub tracks: Vec<RecordedTrack>,
    pub upload: Option<Upload>,
}

impl Take {
    pub fn of(recorder: &Recorder) -> Self {
        Self {
            name: String::new(),
            folder: recorder.folder().to_path_buf(),
            started_at_ms: recorder.started_at_ms(),
            tracks: recorder.tracks(),
            upload: None,
        }
    }

    pub fn finish(&mut self, manifest: &SessionManifest, upload: Option<Upload>) {
        for t in manifest.tracks.values() {
            self.name = t.track_id.participant.clone();
            let ours = |o: &&mut RecordedTrack| o.source == t.track_id.source;
            if let Some(ours) = self.tracks.iter_mut().find(ours) {
                ours.bytes = t.total_bytes;
            }
        }
        self.upload = upload;
    }

    pub fn is_sending(&self) -> bool {
        self.upload.as_ref().is_some_and(|u| !u.status().is_final())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    /// Still growing.
    Recording,
    /// Finished, and on its way to the host.
    Sending,
    /// All there is, where it should be.
    Done,
    /// The host doesn't have all of it, and won't get it.
    Incomplete,
}

/// One recorded file.
#[derive(Clone, Debug, Serialize)]
pub struct FileView {
    /// Unique, and what to ask [`Studio::play`](crate::Studio::play) for.
    pub file: String,
    pub person: String,
    pub mine: bool,
    pub kind: TrackKind,
    /// Counts from 1 with each press of record.
    pub take: usize,
    pub state: FileState,
    /// Bytes the host has. Without a host to send to, bytes recorded.
    pub bytes: u64,
    /// Bytes recorded so far, where known.
    pub total: Option<u64>,
    pub playable: bool,
}

pub(crate) struct Shelf<'a> {
    pub me: Option<&'a str>,
    pub takes: &'a [Take],
    pub recording: Option<&'a Recorder>,
    pub received: &'a [Received],
    /// These are from a session of our own.
    pub hosting: bool,
    /// And guests can still send to it.
    pub open: bool,
}

/// A guest's recording may start this much before the host's, if their clocks
/// disagree.
const CLOCK_SLACK_MS: u64 = 1_500;

/// Which press of record something belongs to, by when it began. `takes` are of
/// one session, or a reopened one would be numbered differently.
fn numbering<'a>(
    takes: impl Iterator<Item = &'a Take>,
    recording: Option<&Recorder>,
) -> impl Fn(u64) -> usize {
    let mut starts: Vec<u64> = takes.map(|t| t.started_at_ms).collect();
    starts.extend(recording.map(Recorder::started_at_ms));
    move |at: u64| {
        let begun = starts.iter().filter(|s| **s <= at + CLOCK_SLACK_MS);
        begun.count().max(1)
    }
}

/// When a guest began. What they first said may be from before our clocks were
/// compared.
fn began(r: &Received) -> u64 {
    let exact = r.tracks.iter().filter_map(|t| t.starts_at_ms).min();
    exact.unwrap_or(r.started_at_ms)
}

/// Those that belong to a session of our own. Others may still be on their way
/// to some other host.
fn ours(takes: &[Take]) -> impl Iterator<Item = &Take> {
    takes.iter().filter(|t| t.upload.is_none())
}

pub(crate) fn list(shelf: &Shelf) -> Vec<FileView> {
    let shown = |t: &&Take| !shelf.hosting || t.upload.is_none();
    let takes = || shelf.takes.iter().filter(shown);
    let take_of = numbering(takes(), shelf.recording);
    // Playing aloud would end up in the recording.
    let playable = shelf.hosting && shelf.recording.is_none();

    let mut files = Vec::new();
    let mut own = |name: &str, at, tracks: &[RecordedTrack], upload: Option<&Upload>, live| {
        let sent = upload.map(Upload::tracks);
        for t in tracks {
            let progress = sent.as_ref().and_then(|s| s.get(&t.source));
            files.push(FileView {
                file: t.file.clone(),
                person: name.to_string(),
                mine: true,
                kind: t.kind,
                take: take_of(at),
                state: match upload.map(Upload::status) {
                    _ if live => FileState::Recording,
                    None | Some(UploadStatus::Complete) => FileState::Done,
                    Some(UploadStatus::Failed(_)) => FileState::Incomplete,
                    Some(_) => FileState::Sending,
                },
                bytes: progress.map_or(t.bytes, |p| p.sent_bytes),
                total: Some(progress.map_or(t.bytes, |p| p.total_bytes)),
                playable: playable && upload.is_none() && t.bytes > 0,
            });
        }
    };
    for t in takes() {
        own(
            &t.name,
            t.started_at_ms,
            &t.tracks,
            t.upload.as_ref(),
            false,
        );
    }
    if let Some(r) = shelf.recording {
        let name = shelf.me.unwrap_or_default();
        own(name, r.started_at_ms(), &r.tracks(), r.upload(), true);
    }

    for r in shelf.received {
        let ended = match &r.recorded {
            Some(so_far) => so_far.ended,
            // They haven't said, but guests stop when the host does.
            None => shelf.recording.is_none(),
        };
        for t in &r.tracks {
            let recorded = r.recorded.as_ref().and_then(|s| s.bytes.get(&t.source));
            files.push(FileView {
                file: t.file.clone(),
                person: r.participant.clone(),
                mine: false,
                kind: t.kind,
                take: take_of(began(r)),
                state: match () {
                    _ if r.complete => FileState::Done,
                    _ if !shelf.open => FileState::Incomplete,
                    _ if ended => FileState::Sending,
                    _ => FileState::Recording,
                },
                bytes: t.bytes,
                total: if r.complete {
                    Some(t.bytes)
                } else {
                    recorded.map(|n| t.bytes.max(*n))
                },
                playable: playable && t.bytes > 0,
            });
        }
    }
    // Newest first, then ourselves, then by name; cameras above microphones.
    files.sort_by_key(|f| {
        let microphone = f.kind == TrackKind::Audio;
        (
            std::cmp::Reverse(f.take),
            !f.mine,
            f.person.clone(),
            microphone,
            f.file.clone(),
        )
    });
    files
}

/// Where `file` is and what it holds, if it is one that [`list`] shows.
pub(crate) fn locate(
    file: &str,
    hosted: Option<&Path>,
    takes: &[Take],
    recording: Option<&Recorder>,
    received: &[Received],
) -> Option<(PathBuf, RecordedTrack)> {
    let ours = takes.iter().map(|t| (t.folder.clone(), t.tracks.clone()));
    let now = recording.map(|r| (r.folder().to_path_buf(), r.tracks()));
    let theirs = hosted.into_iter().flat_map(|dir| {
        received
            .iter()
            .map(|r| (dir.to_path_buf(), r.tracks.clone()))
    });
    ours.chain(now).chain(theirs).find_map(|(folder, tracks)| {
        let track = tracks.into_iter().find(|t| t.file == file)?;
        Some((folder.join(file), track))
    })
}

/// Find `file` among those in `dir`, the folder of a session we host.
pub(crate) fn reel(file: &str, dir: &Path, takes: &[Take], received: &[Received]) -> Option<Reel> {
    let recordings = ours(takes)
        .map(|t| &t.tracks)
        .chain(received.iter().map(|r| &r.tracks));
    for tracks in recordings {
        let Some(chosen) = tracks.iter().find(|t| t.file == file) else {
            continue;
        };
        let sound = match chosen.kind {
            TrackKind::Audio => Some(chosen),
            TrackKind::Video => tracks.iter().find(|t| t.audio.is_some() && t.bytes > 0),
        };
        return Some(Reel {
            file: file.to_string(),
            video: (chosen.kind == TrackKind::Video).then(|| dir.join(&chosen.file)),
            audio: sound.and_then(|t| Some((dir.join(&t.file), t.audio.clone()?))),
        });
    }
    None
}

/// Everyone's part of one recording: ourselves first, then by name. `takes` and
/// `received` are of a session we host.
pub(crate) fn lanes(take: usize, takes: &[Take], received: &[Received]) -> Vec<LaneFiles> {
    let take_of = numbering(ours(takes), None);
    let lane = |person: &str, mine, started_at_ms, tracks: &[RecordedTrack]| {
        let of = |kind: TrackKind| {
            let track = tracks.iter().find(|t| t.kind == kind && t.bytes > 0)?;
            Some(LaneFile {
                file: track.file.clone(),
                audio: track.audio.clone(),
                starts_at_ms: track.starts_at_ms,
            })
        };
        LaneFiles {
            person: person.to_string(),
            mine,
            started_at_ms,
            sound: of(TrackKind::Audio),
            video: of(TrackKind::Video),
        }
    };
    let mine = ours(takes)
        .filter(|t| take_of(t.started_at_ms) == take)
        .map(|t| lane(&t.name, true, t.started_at_ms, &t.tracks));
    let theirs = (received.iter().filter(|r| take_of(began(r)) == take))
        .map(|r| lane(&r.participant, false, r.started_at_ms, &r.tracks));
    let mut lanes: Vec<_> = mine.chain(theirs).collect();
    lanes.sort_by_key(|l| (!l.mine, l.person.clone(), l.started_at_ms));
    lanes
}
