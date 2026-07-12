//! Recording lifecycle state machine.
//!
//! Deliberately tiny and synchronous: it owns *only* the legal state
//! transitions and the growing [`SessionManifest`]. The actual movement of
//! bytes (capture, chunking, disk, transfer) is driven by other crates that
//! call into this to record what happened. Keeping the state machine free of
//! I/O is what makes the recording lifecycle unit-testable.

use crate::chunker::Chunk;
use crate::manifest::{SessionManifest, TrackId, TrackManifest};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingState {
    /// No recording in progress; tracks may already be registered.
    Idle,
    /// Capturing and accepting chunks.
    Recording,
    /// Finalized; manifest is complete and immutable.
    Stopped,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SessionError {
    #[error("cannot {action} while {state:?}")]
    BadState {
        action: &'static str,
        state: RecordingState,
    },
    #[error("unknown track {0}")]
    UnknownTrack(String),
    #[error("chunk seq {got} out of order for {track}, expected {expected}")]
    OutOfOrder {
        track: String,
        expected: u64,
        got: u64,
    },
}

/// Owns the state machine and the manifest under construction.
#[derive(Debug)]
pub struct RecordingSession {
    state: RecordingState,
    manifest: SessionManifest,
}

impl RecordingSession {
    pub fn new(session_id: impl Into<String>, started_at_ms: u64) -> Self {
        Self {
            state: RecordingState::Idle,
            manifest: SessionManifest::new(session_id, started_at_ms),
        }
    }

    pub fn state(&self) -> RecordingState {
        self.state
    }

    pub fn manifest(&self) -> &SessionManifest {
        &self.manifest
    }

    /// Register a track before recording starts (or add a late-joining track
    /// while recording). Idempotent per [`TrackId`]; re-registering replaces
    /// the track's parameters but is rejected once stopped.
    pub fn register_track(&mut self, track: TrackManifest) -> Result<(), SessionError> {
        if self.state == RecordingState::Stopped {
            return Err(SessionError::BadState {
                action: "register track",
                state: self.state,
            });
        }
        self.manifest.upsert_track(track);
        Ok(())
    }

    /// Idle -> Recording.
    pub fn start(&mut self) -> Result<(), SessionError> {
        match self.state {
            RecordingState::Idle => {
                self.state = RecordingState::Recording;
                Ok(())
            }
            _ => Err(SessionError::BadState {
                action: "start",
                state: self.state,
            }),
        }
    }

    /// Record a finalized chunk against its track. Enforces dense, monotonic
    /// sequencing so a dropped or duplicated chunk is caught immediately rather
    /// than surfacing as a corrupt file at reassembly time.
    pub fn record_chunk(&mut self, chunk: &Chunk) -> Result<(), SessionError> {
        if self.state != RecordingState::Recording {
            return Err(SessionError::BadState {
                action: "record chunk",
                state: self.state,
            });
        }
        let track = self
            .manifest
            .track_mut(&chunk.track_id)
            .ok_or_else(|| SessionError::UnknownTrack(chunk.track_id.key()))?;
        let expected = track.chunks.len() as u64;
        if chunk.meta.seq != expected {
            return Err(SessionError::OutOfOrder {
                track: chunk.track_id.key(),
                expected,
                got: chunk.meta.seq,
            });
        }
        track.push_chunk(chunk.meta.clone());
        Ok(())
    }

    /// Recording -> Stopped. The manifest is final after this.
    pub fn stop(&mut self) -> Result<&SessionManifest, SessionError> {
        match self.state {
            RecordingState::Recording => {
                self.state = RecordingState::Stopped;
                Ok(&self.manifest)
            }
            _ => Err(SessionError::BadState {
                action: "stop",
                state: self.state,
            }),
        }
    }

    /// Total bytes committed across all tracks so far. Useful for progress UI.
    pub fn total_bytes(&self) -> u64 {
        self.manifest.tracks.values().map(|t| t.total_bytes).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunker::Chunker;
    use crate::manifest::{AudioParams, SampleFormat};

    fn audio_track(id: TrackId) -> TrackManifest {
        TrackManifest::audio(
            id,
            AudioParams {
                sample_rate: 48_000,
                channels: 1,
                format: SampleFormat::I16,
            },
        )
    }

    #[test]
    fn happy_path_lifecycle() {
        let id = TrackId::new("alice", 0);
        let mut s = RecordingSession::new("sess", 0);
        s.register_track(audio_track(id.clone())).unwrap();
        s.start().unwrap();

        let mut chunker = Chunker::with_chunk_size(id.clone(), 4);
        let mut chunks = chunker.push(&[1, 2, 3, 4, 5, 6]);
        chunks.extend(chunker.finish());
        for c in &chunks {
            s.record_chunk(c).unwrap();
        }

        let manifest = s.stop().unwrap();
        let track = manifest.track(&id).unwrap();
        assert_eq!(track.total_bytes, 6);
        assert!(track.is_contiguous());
        assert_eq!(s.total_bytes(), 6);
    }

    #[test]
    fn cannot_record_before_start() {
        let id = TrackId::new("alice", 0);
        let mut s = RecordingSession::new("sess", 0);
        s.register_track(audio_track(id.clone())).unwrap();
        let mut chunker = Chunker::with_chunk_size(id, 4);
        let c = chunker.push(&[1, 2, 3, 4]).pop().unwrap();
        assert!(matches!(
            s.record_chunk(&c),
            Err(SessionError::BadState { .. })
        ));
    }

    #[test]
    fn out_of_order_chunk_rejected() {
        let id = TrackId::new("alice", 0);
        let mut s = RecordingSession::new("sess", 0);
        s.register_track(audio_track(id.clone())).unwrap();
        s.start().unwrap();
        let mut chunker = Chunker::with_chunk_size(id.clone(), 4);
        let chunks = chunker.push(&[0; 12]); // seq 0,1,2
        s.record_chunk(&chunks[0]).unwrap();
        // Skip seq 1, try seq 2.
        let err = s.record_chunk(&chunks[2]).unwrap_err();
        assert_eq!(
            err,
            SessionError::OutOfOrder {
                track: id.key(),
                expected: 1,
                got: 2,
            }
        );
    }

    #[test]
    fn double_start_and_post_stop_rejected() {
        let mut s = RecordingSession::new("sess", 0);
        s.start().unwrap();
        assert!(matches!(s.start(), Err(SessionError::BadState { .. })));
        s.stop().unwrap();
        assert!(matches!(s.stop(), Err(SessionError::BadState { .. })));
        assert!(matches!(
            s.register_track(audio_track(TrackId::new("x", 0))),
            Err(SessionError::BadState { .. })
        ));
    }

    #[test]
    fn unknown_track_rejected() {
        let mut s = RecordingSession::new("sess", 0);
        s.start().unwrap();
        let mut chunker = Chunker::with_chunk_size(TrackId::new("ghost", 9), 4);
        let c = chunker.push(&[1, 2, 3, 4]).pop().unwrap();
        assert!(matches!(
            s.record_chunk(&c),
            Err(SessionError::UnknownTrack(_))
        ));
    }
}
