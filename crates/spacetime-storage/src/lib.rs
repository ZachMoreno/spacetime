//! On-disk persistence for recordings.
//!
//! Three concerns, kept separate:
//! - [`ChunkStore`] — a content-addressed blob store (`root/<blake3>`). Writes
//!   are idempotent and verified, which is exactly what a resumable, dedup-ing
//!   transfer needs on both ends of the wire.
//! - [`TrackFile`] — the media file itself, appended to as bytes arrive and
//!   playable at every checkpoint. Used for a participant's own recording and
//!   for the host's accumulating copy alike.
//! - [`manifest`] — persist/load the [`SessionManifest`].
//!
//! [`SessionManifest`]: spacetime_core::SessionManifest

pub mod manifest;
pub mod track;

pub use track::TrackFile;

use spacetime_core::Chunk;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("chunk {hash} failed verification")]
    CorruptChunk { hash: String },
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// A content-addressed blob store. Each chunk lives at `root/<hash>`.
#[derive(Debug, Clone)]
pub struct ChunkStore {
    root: PathBuf,
}

impl ChunkStore {
    /// Open (creating if needed) a store rooted at `root`.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, StorageError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn path_for(&self, hash: &str) -> PathBuf {
        self.root.join(hash)
    }

    /// True if a chunk with this hash is already stored.
    pub fn has(&self, hash: &str) -> bool {
        self.path_for(hash).exists()
    }

    /// Store a chunk. Verifies the bytes against the advertised hash, then
    /// writes atomically. A no-op if the chunk is already present — so a
    /// retried or duplicated transfer costs nothing and never corrupts.
    pub fn put(&self, chunk: &Chunk) -> Result<(), StorageError> {
        if !chunk.verify() {
            return Err(StorageError::CorruptChunk {
                hash: chunk.meta.hash.clone(),
            });
        }
        let final_path = self.path_for(&chunk.meta.hash);
        if final_path.exists() {
            return Ok(());
        }
        // Write to a temp sibling then rename, so a reader never sees a
        // half-written blob at the content address.
        let tmp = self.root.join(format!("{}.tmp", chunk.meta.hash));
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&chunk.bytes)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &final_path)?;
        Ok(())
    }

    /// Read a stored chunk's bytes by hash.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        Ok(fs::read(self.path_for(hash))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::{Chunker, TrackId};

    fn chunks(bytes: &[u8], size: usize) -> Vec<Chunk> {
        let mut c = Chunker::with_chunk_size(TrackId::new("alice", 0), size);
        let mut out = c.push(bytes);
        out.extend(c.finish());
        out
    }

    #[test]
    fn chunk_store_roundtrips_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let store = ChunkStore::open(dir.path()).unwrap();
        let cs = chunks(&[7u8; 300], 128);
        for c in &cs {
            store.put(c).unwrap();
            store.put(c).unwrap(); // idempotent
            assert!(store.has(&c.meta.hash));
            assert_eq!(store.get(&c.meta.hash).unwrap(), c.bytes);
        }
    }

    #[test]
    fn chunk_store_rejects_corrupt_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let store = ChunkStore::open(dir.path()).unwrap();
        let mut c = chunks(&[1, 2, 3, 4], 4).pop().unwrap();
        c.bytes[0] ^= 0xFF; // hash no longer matches
        assert!(matches!(
            store.put(&c),
            Err(StorageError::CorruptChunk { .. })
        ));
        assert!(!store.has(&c.meta.hash));
    }
}
