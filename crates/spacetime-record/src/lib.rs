//! Recording orchestration: the glue that turns live capture into files on disk
//! and chunks on the wire, at the same time.
//!
//! This crate wires together the pieces the other crates provide:
//!
//! ```text
//!   Source(s) ──raw bytes──▶ Chunker ──chunks──▶ ┌─ SegmentFile (local .pcm)
//!   (capture)                (core)              ├─ ChunkStore   (local, hashed)
//!                                                ├─ RecordingSession (manifest)
//!                                                └─ ChunkSink ──▶ host (iroh Blobs)
//! ```
//!
//! The defining property is that transfer is **progressive**: each chunk is
//! streamed to the host the instant the chunker closes it, not after recording
//! stops. Capture runs on device threads; a single async writer task owns all
//! the stateful bits (chunkers, files, manifest, transfer stream), so there are
//! no locks on the hot path and chunk ordering is trivially correct.
//!
//! It depends on `spacetime-wormhole` with `default-features = false` (Blobs
//! only), so the whole recording path builds and tests without LiveKit/webrtc.

use anyhow::{Context, Result, anyhow};
use spacetime_capture::{Source, SourceHandle, rms_level};
use spacetime_core::manifest::{SampleFormat, TrackId, TrackKind};
use spacetime_core::{Chunk, Chunker, DEFAULT_CHUNK_SIZE, RecordingSession, SessionManifest};
use spacetime_storage::{ChunkStore, SegmentFile, manifest as manifest_io, wav};
use spacetime_wormhole::{BlobNode, ChunkSink, TransferProgress};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub use iroh::EndpointAddr;

mod host;
pub use host::{Collector, CollectorHandle};

/// A shareable session code: the host's endpoint id as a string.
///
/// It's self-contained (no rendezvous server, per the no-cloud principle) — a
/// guest dials this id and n0 discovery resolves the host's current addresses.
/// Think Syncthing device id, not a 6-digit PIN: short codes would require a
/// server to map code → address, which Spacetime deliberately doesn't run.
pub fn ticket_for(addr: &EndpointAddr) -> String {
    addr.id.to_string()
}

/// Parse a session code produced by [`ticket_for`] back into a dialable address.
pub fn parse_ticket(code: &str) -> Result<EndpointAddr> {
    let id: iroh::EndpointId = code
        .trim()
        .parse()
        .map_err(|e| anyhow!("invalid session code: {e}"))?;
    Ok(EndpointAddr::new(id))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Filesystem-safe stem for a track (`TrackId::key` contains a `/`).
pub(crate) fn track_stem(id: &TrackId) -> String {
    format!("{}_{}", id.participant, id.source)
}

/// Configuration for a recording.
#[derive(Clone, Debug)]
pub struct RecorderConfig {
    pub session_id: String,
    /// This participant's Wormhole identity; namespaces its tracks.
    pub participant: String,
    /// Directory for the local-first copy (chunks/, tracks/, manifest.json).
    pub out_dir: PathBuf,
    /// If set, stream chunks progressively to this host as they are captured.
    pub host: Option<EndpointAddr>,
    /// Chunk size in bytes. Smaller = lower transfer latency, more overhead.
    pub chunk_size: usize,
    /// Use the offline loopback transport instead of relay + discovery. For
    /// tests and same-host use; production leaves this false.
    pub local_transport: bool,
}

impl RecorderConfig {
    pub fn new(
        session_id: impl Into<String>,
        participant: impl Into<String>,
        out_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            participant: participant.into(),
            out_dir: out_dir.into(),
            host: None,
            chunk_size: DEFAULT_CHUNK_SIZE,
            local_transport: false,
        }
    }

    pub fn with_host(mut self, host: EndpointAddr) -> Self {
        self.host = Some(host);
        self
    }

    pub fn with_chunk_size(mut self, chunk_size: usize) -> Self {
        self.chunk_size = chunk_size;
        self
    }

    /// Use the offline loopback transport (tests / same-host).
    pub fn local_transport(mut self, local: bool) -> Self {
        self.local_transport = local;
        self
    }
}

/// A running recording. Stop it to flush, finalize the manifest, and (if
/// transferring) confirm the host received everything.
pub struct Recorder {
    handles: Vec<SourceHandle>,
    writer: JoinHandle<Result<SessionManifest>>,
    /// Live RMS level (f32 bits) of the most recent audio buffer, 0.0..=1.0.
    level: Arc<AtomicU32>,
    /// Bytes delivered to the host so far (only when transferring).
    transferred: Arc<AtomicU64>,
    has_host: bool,
}

impl Recorder {
    /// Begin recording the given sources. Source `i` becomes track
    /// `participant/i`.
    pub async fn start(cfg: RecorderConfig, sources: Vec<Box<dyn Source>>) -> Result<Self> {
        let store = ChunkStore::open(cfg.out_dir.join("chunks"))?;
        let tracks_dir = cfg.out_dir.join("tracks");

        let mut session = RecordingSession::new(cfg.session_id.clone(), now_ms());
        let mut track_ids: Vec<TrackId> = Vec::new();
        let mut segfiles: HashMap<TrackId, SegmentFile> = HashMap::new();
        let mut track_kinds: HashMap<TrackId, TrackKind> = HashMap::new();
        let mut chunkers: HashMap<u32, Chunker> = HashMap::new();
        // PCM format per audio source index, for live level metering.
        let mut audio_formats: HashMap<u32, SampleFormat> = HashMap::new();

        for (idx, src) in sources.iter().enumerate() {
            let idx = idx as u32;
            let tid = TrackId::new(&cfg.participant, idx);
            let info = src.info();
            if let Some(params) = &info.audio {
                audio_formats.insert(idx, params.format);
            }
            let tm = match info.kind {
                TrackKind::Audio => spacetime_core::TrackManifest::audio(
                    tid.clone(),
                    info.audio.clone().context("audio source missing params")?,
                ),
                TrackKind::Video => spacetime_core::TrackManifest::video(
                    tid.clone(),
                    info.video.clone().context("video source missing params")?,
                ),
            };
            session.register_track(tm)?;
            let seg_path = tracks_dir.join(format!("{}.pcm", track_stem(&tid)));
            segfiles.insert(tid.clone(), SegmentFile::create(&seg_path)?);
            track_kinds.insert(tid.clone(), info.kind);
            chunkers.insert(idx, Chunker::with_chunk_size(tid.clone(), cfg.chunk_size));
            track_ids.push(tid);
        }
        session.start()?;

        // Optional progressive transfer to the host.
        let mut node: Option<BlobNode> = None;
        let mut sink: Option<ChunkSink> = None;
        if let Some(host) = cfg.host.clone() {
            let n = if cfg.local_transport {
                BlobNode::bind_local().await?
            } else {
                BlobNode::bind().await?
            };
            sink = Some(n.sender(host).await?);
            node = Some(n);
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<(u32, Vec<u8>)>();

        let level = Arc::new(AtomicU32::new(0));
        let transferred = Arc::new(AtomicU64::new(0));
        let has_host = cfg.host.is_some();
        let writer_level = level.clone();
        let writer_transferred = transferred.clone();
        let out_dir = cfg.out_dir.clone();
        let writer: JoinHandle<Result<SessionManifest>> = tokio::spawn(async move {
            while let Some((idx, data)) = rx.recv().await {
                // Update the live meter from audio buffers as they arrive.
                if let Some(&format) = audio_formats.get(&idx) {
                    writer_level.store(rms_level(&data, format).to_bits(), Ordering::Relaxed);
                }
                let emitted = chunkers
                    .get_mut(&idx)
                    .ok_or_else(|| anyhow!("no chunker for source {idx}"))?
                    .push(&data);
                for chunk in emitted {
                    let len = chunk.bytes.len() as u64;
                    commit(&chunk, &mut segfiles, &store, &mut session, &mut sink).await?;
                    if has_host {
                        writer_transferred.fetch_add(len, Ordering::Relaxed);
                    }
                }
            }
            // Channel closed: every source has stopped. Flush partial tails.
            let mut chunkers: Vec<_> = chunkers.into_iter().collect();
            chunkers.sort_by_key(|(idx, _)| *idx);
            for (_, chunker) in chunkers {
                if let Some(tail) = chunker.finish() {
                    let len = tail.bytes.len() as u64;
                    commit(&tail, &mut segfiles, &store, &mut session, &mut sink).await?;
                    if has_host {
                        writer_transferred.fetch_add(len, Ordering::Relaxed);
                    }
                }
            }

            let manifest = session.stop()?.clone();

            // Finalize local files: flush every track, mux audio into WAV.
            for (tid, seg) in segfiles.iter_mut() {
                seg.flush()?;
                if track_kinds.get(tid) == Some(&TrackKind::Audio)
                    && let Some(params) = manifest.track(tid).and_then(|t| t.audio.as_ref())
                {
                    let pcm_path = out_dir
                        .join("tracks")
                        .join(format!("{}.pcm", track_stem(tid)));
                    let wav_path = out_dir
                        .join("tracks")
                        .join(format!("{}.wav", track_stem(tid)));
                    let pcm = std::fs::read(&pcm_path)?;
                    wav::write_wav_from_pcm(&wav_path, params, &pcm)?;
                }
            }

            // Confirm the host received and verified everything, then tear down.
            if let Some(sink) = sink.take() {
                sink.finish().await?;
            }
            if let Some(node) = node.take() {
                node.close().await;
            }

            manifest_io::save(out_dir.join("manifest.json"), &manifest)?;
            Ok(manifest)
        });

        // Start each source, forwarding its raw bytes tagged with its index.
        let mut handles = Vec::with_capacity(sources.len());
        for (idx, src) in sources.into_iter().enumerate() {
            let idx = idx as u32;
            let tx = tx.clone();
            let handle = src.start(Box::new(move |buf| {
                let _ = tx.send((idx, buf));
            }))?;
            handles.push(handle);
        }
        drop(tx); // so the channel closes once all source threads end

        Ok(Self {
            handles,
            writer,
            level,
            transferred,
            has_host,
        })
    }

    /// The current input level (RMS, `0.0..=1.0`) of the most recent audio
    /// buffer, for driving a live meter while recording.
    pub fn audio_level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Upload progress to the host, or `None` when recording locally only.
    ///
    /// Transfer is synchronous with chunking (each chunk is delivered before the
    /// next is produced), so `sent_bytes == total_bytes` here — the number
    /// reflects volume delivered and stays in lockstep with recording.
    pub fn transfer_progress(&self) -> Option<TransferProgress> {
        if !self.has_host {
            return None;
        }
        let n = self.transferred.load(Ordering::Relaxed);
        Some(TransferProgress {
            sent_bytes: n,
            total_bytes: n,
        })
    }

    /// Stop capture, flush, finalize, and (if transferring) wait for the host's
    /// acknowledgement. Returns the completed session manifest.
    pub async fn stop(self) -> Result<SessionManifest> {
        for handle in self.handles {
            handle.stop();
        }
        self.writer
            .await
            .map_err(|e| anyhow!("writer task panicked: {e}"))?
    }
}

/// Commit one chunk: local reassembly file, local hashed store, manifest, and
/// (if configured) the progressive transfer stream. Runs entirely inside the
/// single writer task, so plain `&mut` is enough — no locking.
async fn commit(
    chunk: &Chunk,
    segfiles: &mut HashMap<TrackId, SegmentFile>,
    store: &ChunkStore,
    session: &mut RecordingSession,
    sink: &mut Option<ChunkSink>,
) -> Result<()> {
    segfiles
        .get_mut(&chunk.track_id)
        .ok_or_else(|| anyhow!("no segment file for {}", chunk.track_id))?
        .append(chunk)?;
    store.put(chunk)?;
    session.record_chunk(chunk)?;
    if let Some(sink) = sink.as_mut() {
        sink.send_chunk(chunk).await?;
    }
    Ok(())
}

/// Read a reassembled track's raw bytes from a recording directory (test/util).
pub fn read_track_pcm(out_dir: impl AsRef<Path>, id: &TrackId) -> Result<Vec<u8>> {
    let p = out_dir
        .as_ref()
        .join("tracks")
        .join(format!("{}.pcm", track_stem(id)));
    Ok(std::fs::read(p)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_capture::SineSource;
    use spacetime_core::manifest::SampleFormat;

    #[tokio::test]
    async fn records_locally_without_transfer() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = RecorderConfig::new("s1", "alice", dir.path()).with_chunk_size(4096);
        // 24000 frames mono i16 => 48000 bytes.
        let src = Box::new(SineSource::test(48_000, 1, SampleFormat::I16, 24_000));
        let rec = Recorder::start(cfg, vec![src]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let manifest = rec.stop().await.unwrap();

        let tid = TrackId::new("alice", 0);
        let track = manifest.track(&tid).unwrap();
        assert_eq!(track.total_bytes, 48_000);
        assert!(track.is_contiguous());

        // Local PCM and WAV both exist and are consistent.
        assert_eq!(read_track_pcm(dir.path(), &tid).unwrap().len(), 48_000);
        let wav_path = dir.path().join("tracks").join("alice_0.wav");
        let reader = hound::WavReader::open(&wav_path).unwrap();
        assert_eq!(reader.len(), 24_000); // one i16 sample per frame
    }

    #[tokio::test]
    async fn session_code_round_trips() {
        let node = spacetime_wormhole::BlobNode::bind_local().await.unwrap();
        let addr = node.addr().await.unwrap();
        let code = ticket_for(&addr);
        let parsed = parse_ticket(&code).unwrap();
        assert_eq!(parsed.id, addr.id);
        // Whitespace around a pasted code is tolerated.
        assert_eq!(parse_ticket(&format!("  {code}\n")).unwrap().id, addr.id);
    }

    #[test]
    fn bad_session_code_rejected() {
        assert!(parse_ticket("not-a-real-code").is_err());
    }

    #[tokio::test]
    async fn audio_level_reflects_input_while_recording() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = RecorderConfig::new("s1", "alice", dir.path()).with_chunk_size(4096);
        // A paced sine keeps producing so the meter has fresh input to read.
        let src = Box::new(SineSource::tone(48_000, SampleFormat::I16));
        let rec = Recorder::start(cfg, vec![src]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        // A full-scale sine reads ~0.707 RMS; assert it's clearly non-silent.
        assert!(rec.audio_level() > 0.3, "level was {}", rec.audio_level());
        rec.stop().await.unwrap();
    }

    #[tokio::test]
    async fn records_and_transfers_progressively_to_host() {
        let host_dir = tempfile::tempdir().unwrap();
        let guest_dir = tempfile::tempdir().unwrap();

        // Host: bind an offline collector and start serving.
        let collector = Collector::bind_local(host_dir.path()).await.unwrap();
        let host_addr = collector.addr().await.unwrap();
        let handle = collector.serve();

        // Guest: record a sine tone and stream it to the host.
        let cfg = RecorderConfig::new("s1", "bob", guest_dir.path())
            .with_host(host_addr)
            .with_chunk_size(4096)
            .local_transport(true);
        let src = Box::new(SineSource::test(48_000, 1, SampleFormat::I16, 24_000));
        let rec = Recorder::start(cfg, vec![src]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        // Progress is tracked while transferring.
        let progress = rec.transfer_progress().expect("transferring to a host");
        assert!(progress.sent_bytes > 0);
        rec.stop().await.unwrap();

        // Let the host drain any final in-flight chunk, then finalize.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        handle.finalize().await.unwrap();

        // Host's reassembled bytes match the guest's local copy, byte-for-byte.
        let tid = TrackId::new("bob", 0);
        let guest_pcm = read_track_pcm(guest_dir.path(), &tid).unwrap();
        let host_pcm = read_track_pcm(host_dir.path(), &tid).unwrap();
        assert_eq!(guest_pcm.len(), 48_000);
        assert_eq!(host_pcm, guest_pcm);
    }
}
