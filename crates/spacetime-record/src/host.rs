//! Host-side collection of guests' recordings.
//!
//! The host binds a [`Collector`], hands its address to guests, and writes what
//! they send into the same kind of [`TrackFile`] they write themselves. Every
//! guest's track is an ordinary, playable WAV or MP4 on the host while the
//! session is still being recorded.

use crate::{RecordedTrack, manifest_name, track_file_name};
use anyhow::{Context, Result, anyhow, ensure};
use iroh::{EndpointAddr, EndpointId};
use spacetime_core::manifest::{TrackId, TrackKind};
use spacetime_core::{Chunk, SessionManifest};
use spacetime_storage::{TrackFile, manifest as manifest_io};
use spacetime_wormhole::{BlobNode, BlobReceiver, ChunkCounts, ChunkReceiver, Hello, Recorded};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

/// Far above any real setup; bounds what one guest can make the host open.
const MAX_TRACKS: usize = 32;

/// One guest recording, as held by the host.
#[derive(Clone, Debug)]
pub struct Received {
    pub recording_id: String,
    pub participant: String,
    pub started_at_ms: u64,
    pub bytes: u64,
    /// What has arrived of each track.
    pub tracks: Vec<RecordedTrack>,
    /// How much there is on the guest's side, if they've said.
    pub recorded: Option<Recorded>,
    /// The guest finished and every chunk is here.
    pub complete: bool,
}

struct Recording {
    manifest: SessionManifest,
    manifest_path: PathBuf,
    participant: String,
    files: BTreeMap<u32, TrackFile>,
    recorded: Option<Recorded>,
    complete: bool,
}

impl Recording {
    fn held(&self) -> ChunkCounts {
        self.manifest
            .tracks
            .values()
            .map(|t| (t.track_id.source, t.chunks.len() as u64))
            .collect()
    }

    fn save(&mut self) -> Result<()> {
        for file in self.files.values_mut() {
            file.checkpoint()?;
        }
        manifest_io::save(&self.manifest_path, &self.manifest)?;
        Ok(())
    }
}

/// Keyed by peer as well as id, so no guest can touch another's recording.
type Recordings = HashMap<(EndpointId, String), Arc<Mutex<Recording>>>;

struct Shelf {
    out_dir: PathBuf,
    recordings: Mutex<Recordings>,
    /// Drop the connection once upon reaching this chunk.
    #[cfg(test)]
    break_at: Mutex<Option<u64>>,
}

impl Shelf {
    fn find(&self, peer: EndpointId, id: &str) -> Result<Arc<Mutex<Recording>>> {
        self.recordings
            .lock()
            .unwrap()
            .get(&(peer, id.to_string()))
            .cloned()
            .context("unknown recording")
    }

    fn open(&self, hello: &Hello) -> Result<Recording> {
        ensure!(
            !hello.tracks.is_empty() && hello.tracks.len() <= MAX_TRACKS,
            "unsupported number of tracks"
        );
        let mut manifest = SessionManifest::new(&hello.recording_id, hello.started_at_ms);
        manifest.arrived = Some(false);
        let mut files = BTreeMap::new();
        for offered in &hello.tracks {
            let source = offered.track_id.source;
            ensure!(!files.contains_key(&source), "track {source} offered twice");
            match (&offered.kind, &offered.audio) {
                (TrackKind::Audio, Some(p)) => {
                    ensure!(p.channels > 0 && p.sample_rate > 0, "invalid audio format");
                }
                (TrackKind::Video, None) => {}
                _ => anyhow::bail!("track {source} is missing its format"),
            }
            let mut track = offered.clone();
            // Names and paths are the host's to decide, not the guest's.
            track.track_id = TrackId::new(&hello.participant, source);
            track.chunks.clear();
            track.total_bytes = 0;
            let name = track_file_name(&track.track_id, track.kind, &hello.recording_id);
            files.insert(
                source,
                TrackFile::create(self.out_dir.join(&name), track.audio.as_ref())
                    .with_context(|| format!("creating {name}"))?,
            );
            track.file = Some(name);
            manifest.upsert_track(track);
        }
        let mut recording = Recording {
            manifest,
            manifest_path: self
                .out_dir
                .join(manifest_name(&hello.participant, &hello.recording_id)),
            participant: hello.participant.clone(),
            files,
            recorded: None,
            complete: false,
        };
        recording.save()?;
        Ok(recording)
    }
}

impl ChunkReceiver for Shelf {
    fn hello(&self, peer: EndpointId, hello: &Hello) -> Result<ChunkCounts> {
        let key = (peer, hello.recording_id.clone());
        let mut recordings = self.recordings.lock().unwrap();
        if let Some(existing) = recordings.get(&key) {
            return Ok(existing.lock().unwrap().held());
        }
        let recording = self.open(hello)?;
        let held = recording.held();
        recordings.insert(key, Arc::new(Mutex::new(recording)));
        Ok(held)
    }

    fn chunk(&self, peer: EndpointId, recording_id: &str, chunk: &Chunk) -> Result<u64> {
        #[cfg(test)]
        {
            let mut break_at = self.break_at.lock().unwrap();
            if *break_at == Some(chunk.meta.seq) {
                *break_at = None;
                anyhow::bail!("simulated failure");
            }
        }
        let recording = self.find(peer, recording_id)?;
        let mut rec = recording.lock().unwrap();
        let rec = &mut *rec;
        let track = rec
            .manifest
            .track_mut(&chunk.track_id)
            .context("chunk for a track that was never offered")?;
        let held = track.chunks.len() as u64;
        // A superseded connection can still be delivering what the new one
        // already sent.
        if chunk.meta.seq < held {
            return Ok(held);
        }
        ensure!(
            chunk.meta.seq == held,
            "expected chunk {held} of {}, got {}",
            chunk.track_id,
            chunk.meta.seq
        );
        let file = rec
            .files
            .get_mut(&chunk.track_id.source)
            .context("track has no file")?;
        file.append(&chunk.bytes)?;
        file.write_header()?;
        track.push_chunk(chunk.meta.clone());
        Ok(held + 1)
    }

    fn end(&self, peer: EndpointId, recording_id: &str, totals: &ChunkCounts) -> Result<()> {
        let recording = self.find(peer, recording_id)?;
        let mut rec = recording.lock().unwrap();
        let held = rec.held();
        ensure!(
            held == *totals,
            "incomplete: have {held:?}, expected {totals:?}"
        );
        rec.manifest.arrived = Some(true);
        rec.save()?;
        rec.complete = true;
        Ok(())
    }

    fn recorded(&self, peer: EndpointId, recording_id: &str, so_far: Recorded) {
        if let Ok(recording) = self.find(peer, recording_id) {
            let mut rec = recording.lock().unwrap();
            for track in rec.manifest.tracks.values_mut() {
                if let Some(at) = so_far.starts_at_ms.get(&track.track_id.source) {
                    track.starts_at_ms = Some(*at);
                }
            }
            rec.recorded = Some(so_far);
        }
    }
}

/// A bound host endpoint ready to serve. Call [`serve`](Self::serve) to start
/// accepting recordings.
pub struct Collector {
    node: BlobNode,
    shelf: Arc<Shelf>,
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

    /// Collect through an endpoint someone else runs. Give it the receiver, and
    /// close it before finalizing the handle.
    pub fn shared(out_dir: impl Into<PathBuf>) -> Result<(CollectorHandle, BlobReceiver)> {
        let shelf = Self::shelf(out_dir)?;
        let receiver = BlobReceiver(shelf.clone());
        Ok((CollectorHandle { own: None, shelf }, receiver))
    }

    fn with_node(out_dir: impl Into<PathBuf>, node: BlobNode) -> Result<Self> {
        Ok(Self {
            node,
            shelf: Self::shelf(out_dir)?,
        })
    }

    fn shelf(out_dir: impl Into<PathBuf>) -> Result<Arc<Shelf>> {
        let out_dir = out_dir.into();
        // Find out now, not when the first guest starts talking.
        std::fs::create_dir_all(&out_dir)
            .with_context(|| format!("creating {}", out_dir.display()))?;
        Ok(Arc::new(Shelf {
            out_dir,
            recordings: Mutex::default(),
            #[cfg(test)]
            break_at: Mutex::default(),
        }))
    }

    /// An address guests can dial to stream to this host.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        self.node.addr().await
    }

    /// Start accepting recordings. Returns a handle to finalize later.
    pub fn serve(self) -> CollectorHandle {
        let task = self.node.serve(self.shelf.clone());
        CollectorHandle {
            own: Some((self.node, task)),
            shelf: self.shelf,
        }
    }
}

/// A serving collector. Finalize it to flush all tracks to disk.
pub struct CollectorHandle {
    /// The endpoint and its accept loop, when they are ours to stop.
    own: Option<(BlobNode, JoinHandle<()>)>,
    shelf: Arc<Shelf>,
}

impl CollectorHandle {
    /// What each guest recording amounts to so far.
    pub fn received(&self) -> Vec<Received> {
        let recordings = self.shelf.recordings.lock().unwrap();
        let mut all: Vec<_> = recordings
            .values()
            .map(|r| {
                let r = r.lock().unwrap();
                Received {
                    recording_id: r.manifest.session_id.clone(),
                    participant: r.participant.clone(),
                    started_at_ms: r.manifest.started_at_ms,
                    tracks: (r.manifest.tracks.values())
                        .map(|t| RecordedTrack {
                            source: t.track_id.source,
                            kind: t.kind,
                            audio: t.audio.clone(),
                            file: t.file.clone().unwrap_or_default(),
                            bytes: t.total_bytes,
                            starts_at_ms: t.starts_at_ms,
                        })
                        .collect(),
                    recorded: r.recorded.clone(),
                    bytes: r.manifest.tracks.values().map(|t| t.total_bytes).sum(),
                    complete: r.complete,
                }
            })
            .collect();
        all.sort_by(|a, b| {
            (&a.participant, &a.recording_id).cmp(&(&b.participant, &b.recording_id))
        });
        all
    }

    #[cfg(test)]
    pub(crate) fn break_connection_at(&self, seq: u64) {
        *self.shelf.break_at.lock().unwrap() = Some(seq);
    }

    /// Whether the simulated break has happened.
    #[cfg(test)]
    pub(crate) fn has_broken(&self) -> bool {
        self.shelf.break_at.lock().unwrap().is_none()
    }

    /// Total bytes received across all recordings so far.
    pub fn bytes_received(&self) -> u64 {
        self.received().iter().map(|r| r.bytes).sum()
    }

    /// Stop serving and flush everything, including recordings cut short. The
    /// result says which those are; their files play up to where they stop.
    pub async fn finalize(self) -> Result<Vec<Received>> {
        if let Some((node, task)) = &self.own {
            task.abort();
            node.clone().close().await;
        }
        let recordings: Vec<_> = self
            .shelf
            .recordings
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        let mut failure = None;
        for recording in recordings {
            // One bad file must not keep the others from being flushed.
            if let Err(e) = recording.lock().unwrap().save() {
                failure.get_or_insert(e);
            }
        }
        match failure {
            Some(e) => Err(anyhow!("saving guest recordings: {e:#}")),
            None => Ok(self.received()),
        }
    }
}
