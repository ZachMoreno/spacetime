//! Host-side chunk collection.
//!
//! The host binds a [`Collector`], hands its address to guests, and serves
//! incoming chunk streams. Every chunk is verified by the transport, persisted
//! to a content-addressed [`ChunkStore`], and appended to a per-track
//! [`SegmentFile`] so the host accumulates each participant's raw track as the
//! recording happens.
//!
//! The host reassembles *raw bytes*; muxing an audio track into WAV needs the
//! track's [`AudioParams`], which in the full system arrive over the Sync
//! transport. Guests keep their own local WAV regardless (local-first), so no
//! recording is ever lost while that handshake is still a follow-up.
//!
//! [`AudioParams`]: spacetime_core::manifest::AudioParams

use crate::track_stem;
use anyhow::{Result, anyhow};
use spacetime_core::manifest::TrackId;
use spacetime_storage::{ChunkStore, SegmentFile};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

use iroh::EndpointAddr;
use spacetime_wormhole::BlobNode;

#[derive(Default)]
struct HostState {
    segfiles: HashMap<TrackId, SegmentFile>,
    bytes: u64,
    error: Option<String>,
}

/// A bound host endpoint ready to serve. Call [`serve`](Self::serve) to start
/// accepting chunk streams.
pub struct Collector {
    node: BlobNode,
    out_dir: PathBuf,
    store: ChunkStore,
    state: Arc<Mutex<HostState>>,
}

impl Collector {
    /// Bind a host collector (relay + discovery) that writes into `out_dir`.
    pub async fn bind(out_dir: impl Into<PathBuf>) -> Result<Self> {
        Self::with_node(out_dir, BlobNode::bind().await?)
    }

    /// Bind an offline host collector (loopback/LAN, no relay) — for tests.
    pub async fn bind_local(out_dir: impl Into<PathBuf>) -> Result<Self> {
        Self::with_node(out_dir, BlobNode::bind_local().await?)
    }

    fn with_node(out_dir: impl Into<PathBuf>, node: BlobNode) -> Result<Self> {
        let out_dir = out_dir.into();
        let store = ChunkStore::open(out_dir.join("chunks"))?;
        Ok(Self {
            node,
            out_dir,
            store,
            state: Arc::new(Mutex::new(HostState::default())),
        })
    }

    /// An address guests can dial to stream to this host.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        self.node.addr().await
    }

    /// Start accepting chunk streams. Returns a handle to finalize later.
    pub fn serve(self) -> CollectorHandle {
        let Collector {
            node,
            out_dir,
            store,
            state,
        } = self;
        let tracks_dir = out_dir.join("tracks");
        let store_h = store.clone();
        let state_h = state.clone();

        let task = node.serve(move |chunk| {
            if let Err(e) = accept_chunk(&tracks_dir, &store_h, &state_h, chunk) {
                let mut st = state_h.lock().unwrap();
                if st.error.is_none() {
                    st.error = Some(e.to_string());
                }
            }
        });

        CollectorHandle { node, task, state }
    }
}

fn accept_chunk(
    tracks_dir: &Path,
    store: &ChunkStore,
    state: &Arc<Mutex<HostState>>,
    chunk: spacetime_core::Chunk,
) -> Result<()> {
    store.put(&chunk)?;
    let mut st = state.lock().unwrap();
    let len = chunk.bytes.len() as u64;
    // Single ordered QUIC stream per sender preserves per-track chunk order, so
    // a straight append reproduces the track.
    if !st.segfiles.contains_key(&chunk.track_id) {
        let path = tracks_dir.join(format!("{}.pcm", track_stem(&chunk.track_id)));
        st.segfiles
            .insert(chunk.track_id.clone(), SegmentFile::create(&path)?);
    }
    st.segfiles
        .get_mut(&chunk.track_id)
        .unwrap()
        .append(&chunk)?;
    st.bytes += len;
    Ok(())
}

/// A serving collector. Finalize it to flush all tracks to disk.
pub struct CollectorHandle {
    node: BlobNode,
    task: JoinHandle<()>,
    state: Arc<Mutex<HostState>>,
}

impl CollectorHandle {
    /// Total bytes received across all tracks so far.
    pub fn bytes_received(&self) -> u64 {
        self.state.lock().unwrap().bytes
    }

    /// Stop serving, flush every reassembled track, and surface the first
    /// error encountered while receiving, if any.
    pub async fn finalize(self) -> Result<()> {
        self.task.abort();
        self.node.close().await;
        let mut st = self.state.lock().unwrap();
        for seg in st.segfiles.values_mut() {
            seg.flush()?;
        }
        if let Some(e) = st.error.take() {
            return Err(anyhow!(e));
        }
        Ok(())
    }
}
