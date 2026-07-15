//! Streaming chunker.
//!
//! A [`Chunker`] turns an open-ended byte stream (the growing output of a
//! capture/encode pipeline) into an ordered sequence of fixed-size,
//! content-addressed [`Chunk`]s. Chunks are emitted the moment enough bytes
//! have accumulated, which is what makes transfer *progressive*: the host can
//! start pulling chunk 0 while the guest is still recording chunk 12.
//!
//! Reassembly is trivial and exact: concatenate every chunk's bytes in `seq`
//! order and you have the original stream back.

use crate::manifest::{ChunkMeta, TrackId};

/// Default chunk size. Large enough that per-chunk overhead (a hash, a blob
/// announce) is negligible, small enough that a chunk finalizes every fraction
/// of a second of media and transfer stays close to real time.
pub const DEFAULT_CHUNK_SIZE: usize = 256 * 1024;

/// A finalized, content-addressed slice of a track's byte stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub track_id: TrackId,
    pub meta: ChunkMeta,
    pub bytes: Vec<u8>,
}

impl Chunk {
    /// Verify the chunk's bytes hash to its advertised [`ChunkMeta::hash`].
    pub fn verify(&self) -> bool {
        self.meta.len as usize == self.bytes.len()
            && blake3::hash(&self.bytes).to_hex().as_str() == self.meta.hash
    }
}

/// Splits a byte stream into `chunk_size` pieces, hashing each as it closes.
#[derive(Debug)]
pub struct Chunker {
    track_id: TrackId,
    chunk_size: usize,
    buf: Vec<u8>,
    next_seq: u64,
}

impl Chunker {
    pub fn new(track_id: TrackId) -> Self {
        Self::with_chunk_size(track_id, DEFAULT_CHUNK_SIZE)
    }

    pub fn with_chunk_size(track_id: TrackId, chunk_size: usize) -> Self {
        assert!(chunk_size > 0, "chunk_size must be non-zero");
        Self {
            track_id,
            chunk_size,
            buf: Vec::with_capacity(chunk_size),
            next_seq: 0,
        }
    }

    /// Feed bytes in. Returns any chunks that became full as a result. Bytes
    /// that don't fill a whole chunk stay buffered until the next `push` or
    /// [`finish`](Self::finish).
    pub fn push(&mut self, data: &[u8]) -> Vec<Chunk> {
        let mut out = Vec::new();
        let mut rest = data;
        while !rest.is_empty() {
            let need = self.chunk_size - self.buf.len();
            let take = need.min(rest.len());
            self.buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.buf.len() == self.chunk_size {
                out.push(self.close_chunk());
            }
        }
        out
    }

    /// Flush the trailing partial chunk, if any. Call exactly once when the
    /// stream ends. Returns `None` if the stream ended on a chunk boundary.
    pub fn finish(mut self) -> Option<Chunk> {
        if self.buf.is_empty() {
            None
        } else {
            Some(self.close_chunk())
        }
    }

    /// Number of whole chunks emitted so far.
    pub fn chunks_emitted(&self) -> u64 {
        self.next_seq
    }

    fn close_chunk(&mut self) -> Chunk {
        let bytes = std::mem::replace(&mut self.buf, Vec::with_capacity(self.chunk_size));
        let seq = self.next_seq;
        self.next_seq += 1;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let meta = ChunkMeta {
            seq,
            hash,
            len: bytes.len() as u32,
        };
        Chunk {
            track_id: self.track_id.clone(),
            meta,
            bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tid() -> TrackId {
        TrackId::new("alice", 0)
    }

    #[test]
    fn exact_boundary_emits_no_trailing_chunk() {
        let mut c = Chunker::with_chunk_size(tid(), 4);
        let chunks = c.push(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].meta.seq, 0);
        assert_eq!(chunks[1].meta.seq, 1);
        assert!(c.finish().is_none());
    }

    #[test]
    fn partial_tail_flushed_on_finish() {
        let mut c = Chunker::with_chunk_size(tid(), 4);
        let chunks = c.push(&[1, 2, 3, 4, 5]);
        assert_eq!(chunks.len(), 1);
        let tail = c.finish().expect("partial tail");
        assert_eq!(tail.meta.seq, 1);
        assert_eq!(tail.bytes, vec![5]);
        assert_eq!(tail.meta.len, 1);
    }

    #[test]
    fn many_small_pushes_accumulate() {
        let mut c = Chunker::with_chunk_size(tid(), 3);
        let mut all = Vec::new();
        for b in 0u8..10 {
            all.extend(c.push(&[b]));
        }
        all.extend(c.finish());
        // 10 bytes / 3 => chunks of [0,1,2] [3,4,5] [6,7,8] [9]
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].bytes, vec![0, 1, 2]);
        assert_eq!(all[3].bytes, vec![9]);
    }

    #[test]
    fn reassembly_reproduces_input_and_hashes_verify() {
        let input: Vec<u8> = (0..1000).map(|i| (i % 251) as u8).collect();
        let mut c = Chunker::with_chunk_size(tid(), 64);
        let mut chunks = c.push(&input);
        chunks.extend(c.finish());

        let mut reassembled = Vec::new();
        for (i, ch) in chunks.iter().enumerate() {
            assert_eq!(ch.meta.seq, i as u64);
            assert!(ch.verify(), "chunk {i} failed hash verification");
            reassembled.extend_from_slice(&ch.bytes);
        }
        assert_eq!(reassembled, input);
    }

    #[test]
    fn identical_bytes_hash_identically() {
        let mut a = Chunker::with_chunk_size(tid(), 8);
        let mut b = Chunker::with_chunk_size(TrackId::new("bob", 3), 8);
        let data = [9u8; 8];
        let ca = a.push(&data).pop().unwrap();
        let cb = b.push(&data).pop().unwrap();
        // Content addressing is independent of which track produced the bytes.
        assert_eq!(ca.meta.hash, cb.meta.hash);
    }
}
