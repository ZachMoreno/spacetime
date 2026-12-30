//! Sessions we hosted before, read back from their folders.

use crate::player::Wave;
use crate::shelf::Take;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use spacetime_core::SessionManifest;
use spacetime_record::{Received, RecordedTrack};
use spacetime_storage::{manifest, track::data_offset};
use std::path::{Path, PathBuf};

/// What the folder of a session we host is called, before its time and id.
pub(crate) const PREFIX: &str = "session-";

/// A session that can be reopened.
#[derive(Clone, Debug, Serialize)]
pub struct PastSession {
    /// What to ask [`Studio::reopen`](crate::Studio::reopen) for.
    pub id: String,
    /// Unix milliseconds of the first recording.
    pub started_at_ms: u64,
    /// Ourselves first, then by name.
    pub people: Vec<String>,
    /// How many times record was pressed.
    pub recordings: usize,
    /// How long they are together.
    pub seconds: f64,
}

/// Newest first. Those with nothing in them are left out.
pub(crate) fn list(out_dir: &Path) -> Vec<PastSession> {
    let folders = std::fs::read_dir(out_dir).into_iter().flatten().flatten();
    let mut sessions: Vec<_> = folders
        .filter_map(|f| {
            let id = f.file_name().into_string().ok()?;
            let (takes, received) = open(&folder(out_dir, &id).ok()?).ok()?;
            let mut people: Vec<_> = takes.iter().map(|t| t.name.clone()).collect();
            let mut guests: Vec<_> = received.iter().map(|r| r.participant.clone()).collect();
            guests.sort();
            people.extend(guests);
            let mut seen = std::collections::HashSet::new();
            people.retain(|p| seen.insert(p.clone()));
            let ours = takes.iter().map(|t| t.started_at_ms);
            let began = ours.chain(received.iter().map(|r| r.started_at_ms)).min()?;
            let long = |t: &Take| {
                let sound = t.tracks.iter().find(|t| t.audio.is_some())?;
                let wave = Wave::open(t.folder.join(&sound.file), sound.audio.clone()?);
                Some(wave.ok()?.seconds())
            };
            Some(PastSession {
                id,
                started_at_ms: began,
                people,
                recordings: takes.len().max(1),
                seconds: takes.iter().filter_map(long).sum(),
            })
        })
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.started_at_ms));
    sessions
}

/// The folder of session `id`, which has to be one of ours.
pub(crate) fn folder(out_dir: &Path, id: &str) -> Result<PathBuf> {
    let plain = Path::new(id).file_name().is_some_and(|name| name == id);
    let dir = out_dir.join(id);
    ensure!(
        plain && id.starts_with(PREFIX) && dir.is_dir(),
        "That session isn't here any more."
    );
    Ok(dir)
}

/// Our own recordings in `dir`, and our guests'.
pub(crate) fn open(dir: &Path) -> Result<(Vec<Take>, Vec<Received>)> {
    let entries = std::fs::read_dir(dir).context("Can't open that session")?;
    let mut found: Vec<(SessionManifest, String, Vec<RecordedTrack>)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        // Edits are in here too, and don't read as one of these.
        .filter_map(|p| manifest::load(p).ok())
        .filter_map(|m| {
            let name = m.tracks.values().next()?.track_id.participant.clone();
            let tracks = tracks(&m, dir);
            (!tracks.is_empty()).then_some((m, name, tracks))
        })
        .collect();
    ensure!(!found.is_empty(), "There's nothing in that session.");
    found.sort_by(|(a, ..), (b, ..)| {
        (a.started_at_ms, &a.session_id).cmp(&(b.started_at_ms, &b.session_id))
    });
    // Older versions didn't say whose was whose, but guests only start once the
    // host has.
    let unsaid = found.iter().all(|(m, ..)| m.arrived.is_none());
    let first = found[0].1.clone();
    let (mut takes, mut received) = (Vec::new(), Vec::new());
    for (m, name, tracks) in found {
        if m.arrived.is_none() && (!unsaid || name == first) {
            takes.push(Take {
                name,
                folder: dir.to_path_buf(),
                started_at_ms: m.started_at_ms,
                tracks,
                upload: None,
            });
        } else {
            received.push(Received {
                recording_id: m.session_id,
                participant: name,
                started_at_ms: m.started_at_ms,
                bytes: tracks.iter().map(|t| t.bytes).sum(),
                tracks,
                recorded: None,
                complete: m.arrived.unwrap_or(true),
            });
        }
    }
    Ok((takes, received))
}

/// Those with a file. How big it is comes from the file itself, as a recording
/// that was cut off never got to write that down.
fn tracks(m: &SessionManifest, dir: &Path) -> Vec<RecordedTrack> {
    let tracks = m.tracks.values().filter_map(|t| {
        let file = t.file.clone()?;
        let beside = Path::new(&file).file_name().is_some_and(|n| n == &*file);
        let len = std::fs::metadata(dir.join(&file)).ok()?.len();
        let bytes = len.saturating_sub(data_offset(t.audio.as_ref()));
        (beside && bytes > 0).then_some(RecordedTrack {
            source: t.track_id.source,
            kind: t.kind,
            audio: t.audio.clone(),
            file,
            bytes,
            starts_at_ms: t.starts_at_ms,
        })
    });
    tracks.collect()
}
