//! Session and track manifests.
//!
//! A manifest is the reassembly instruction set for a recording. It carries
//! enough to reconstruct each track's file byte-for-byte from its ordered list
//! of content-addressed chunks, plus the container/codec parameters needed to
//! interpret those bytes. Chunk *bytes* never appear here — only their BLAKE3
//! hashes — which is the invariant that lets the same manifest travel over the
//! Sync transport while the bytes travel over Blobs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Identifies a single track: one source belonging to one participant.
///
/// A participant may publish several sources (multi-mic, multi-cam, screen),
/// so the source index disambiguates within a participant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TrackId {
    /// Wormhole participant identity that owns the track.
    pub participant: String,
    /// Zero-based index of the source within that participant.
    pub source: u32,
}

impl TrackId {
    pub fn new(participant: impl Into<String>, source: u32) -> Self {
        Self {
            participant: participant.into(),
            source,
        }
    }

    /// Stable filesystem/map key, e.g. `alice/0`.
    pub fn key(&self) -> String {
        format!("{}/{}", self.participant, self.source)
    }
}

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.participant, self.source)
    }
}

/// What kind of media a track carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Audio,
    Video,
}

/// PCM sample format for audio tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SampleFormat {
    /// Signed 16-bit integer, little-endian.
    I16,
    /// 32-bit float, little-endian.
    F32,
}

impl SampleFormat {
    pub fn bits_per_sample(self) -> u16 {
        match self {
            SampleFormat::I16 => 16,
            SampleFormat::F32 => 32,
        }
    }

    pub fn bytes_per_sample(self) -> usize {
        (self.bits_per_sample() / 8) as usize
    }
}

/// Parameters for reconstructing an audio track's WAV container from raw PCM.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioParams {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: SampleFormat,
}

/// Parameters describing a video track's encoded stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoParams {
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    /// Codec fourcc-ish name, e.g. `h264`.
    pub codec: String,
    /// Container the chunk bytes reassemble into, e.g. `fmp4`.
    pub container: String,
}

/// Metadata for one chunk of a track. Bytes are addressed by `hash`; the actual
/// bytes live in the Blobs store, never here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkMeta {
    /// Monotonic index within the track, starting at 0. Reassembly order.
    pub seq: u64,
    /// BLAKE3 hash of the chunk bytes, hex-encoded.
    pub hash: String,
    /// Length of the chunk in bytes.
    pub len: u32,
}

/// The manifest for a single track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackManifest {
    pub track_id: TrackId,
    pub kind: TrackKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioParams>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoParams>,
    /// Name of the track's media file, beside the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Unix milliseconds of the first moment in it, by the host's clock. Tracks
    /// begin at different times: people join late, and cameras take a while.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at_ms: Option<u64>,
    /// Ordered chunk list. `chunks[i].seq == i` holds for a well-formed track.
    pub chunks: Vec<ChunkMeta>,
    /// Sum of all chunk lengths; equals the reassembled file size.
    pub total_bytes: u64,
}

impl TrackManifest {
    pub fn audio(track_id: TrackId, params: AudioParams) -> Self {
        Self {
            track_id,
            kind: TrackKind::Audio,
            audio: Some(params),
            video: None,
            file: None,
            starts_at_ms: None,
            chunks: Vec::new(),
            total_bytes: 0,
        }
    }

    pub fn video(track_id: TrackId, params: VideoParams) -> Self {
        Self {
            track_id,
            kind: TrackKind::Video,
            audio: None,
            video: Some(params),
            file: None,
            starts_at_ms: None,
            chunks: Vec::new(),
            total_bytes: 0,
        }
    }

    /// Record a finalized chunk in the manifest.
    pub fn push_chunk(&mut self, meta: ChunkMeta) {
        self.total_bytes += u64::from(meta.len);
        self.chunks.push(meta);
    }

    /// True if chunk sequence numbers are dense and monotonic from 0.
    pub fn is_contiguous(&self) -> bool {
        self.chunks
            .iter()
            .enumerate()
            .all(|(i, c)| c.seq == i as u64)
    }
}

/// Top-level manifest for a whole recording session, keyed by track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionManifest {
    /// Opaque session identifier (host-chosen).
    pub session_id: String,
    /// Unix-millis timestamp the session started.
    pub started_at_ms: u64,
    /// Only in what a host received from a guest: whether all of it arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrived: Option<bool>,
    /// Tracks keyed by [`TrackId::key`].
    pub tracks: BTreeMap<String, TrackManifest>,
}

impl SessionManifest {
    pub fn new(session_id: impl Into<String>, started_at_ms: u64) -> Self {
        Self {
            session_id: session_id.into(),
            started_at_ms,
            arrived: None,
            tracks: BTreeMap::new(),
        }
    }

    pub fn upsert_track(&mut self, track: TrackManifest) {
        self.tracks.insert(track.track_id.key(), track);
    }

    pub fn track(&self, id: &TrackId) -> Option<&TrackManifest> {
        self.tracks.get(&id.key())
    }

    pub fn track_mut(&mut self, id: &TrackId) -> Option<&mut TrackManifest> {
        self.tracks.get_mut(&id.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_id_key_roundtrips_display() {
        let id = TrackId::new("alice", 2);
        assert_eq!(id.key(), "alice/2");
        assert_eq!(id.to_string(), "alice/2");
    }

    #[test]
    fn manifest_accumulates_total_bytes() {
        let mut t = TrackManifest::audio(
            TrackId::new("bob", 0),
            AudioParams {
                sample_rate: 48_000,
                channels: 1,
                format: SampleFormat::I16,
            },
        );
        t.push_chunk(ChunkMeta {
            seq: 0,
            hash: "a".into(),
            len: 100,
        });
        t.push_chunk(ChunkMeta {
            seq: 1,
            hash: "b".into(),
            len: 40,
        });
        assert_eq!(t.total_bytes, 140);
        assert!(t.is_contiguous());
    }

    #[test]
    fn session_manifest_json_roundtrips() {
        let mut s = SessionManifest::new("sess-1", 1_700_000_000_000);
        s.upsert_track(TrackManifest::video(
            TrackId::new("alice", 1),
            VideoParams {
                width: 1920,
                height: 1080,
                frame_rate: 30.0,
                codec: "h264".into(),
                container: "fmp4".into(),
            },
        ));
        let json = serde_json::to_string(&s).unwrap();
        let back: SessionManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }
}
