//! Core session state and the shared recording data model.
//!
//! This crate is the hub every other recording crate depends on. It defines the
//! vocabulary — tracks, chunks, manifests — and owns the recording lifecycle
//! state machine. It performs no I/O and pulls in no native dependencies, so it
//! builds and tests everywhere (including CI without audio/FFmpeg libraries).
//!
//! The central idea is **content-addressed chunking**: every track's byte
//! stream is split into BLAKE3-hashed [`Chunk`](chunker::Chunk)s the instant
//! enough bytes exist. Those chunks can be written to disk locally *and*
//! streamed to a peer while recording is still going. The [`SessionManifest`]
//! records only the ordered chunk hashes, never the bytes — so it is cheap to
//! replicate over the Sync transport while the bytes flow over Blobs.

pub mod chunker;
pub mod manifest;
pub mod session;

pub use chunker::{Chunk, Chunker, DEFAULT_CHUNK_SIZE};
pub use manifest::{
    AudioParams, ChunkMeta, SampleFormat, SessionManifest, TrackId, TrackKind, TrackManifest,
    VideoParams,
};
pub use session::{RecordingSession, RecordingState, SessionError};
