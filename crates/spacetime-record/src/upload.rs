//! Background upload of a recording to the host.
//!
//! The upload never touches the recording: it *follows* it. The writer appends
//! to local files and notes each finished chunk in an [`Outbox`]; a separate
//! task reads those chunks back from disk and sends them. A dead network
//! therefore costs no memory and can't slow or stop the recording, and the
//! backlog drains whenever a connection exists.

use crate::Starts;
use anyhow::{Result, anyhow};
use iroh::EndpointAddr;
use spacetime_core::Chunk;
use spacetime_core::manifest::{AudioParams, ChunkMeta, TrackId};
use spacetime_storage::track::read_data;
use spacetime_wormhole::{
    Ack, BlobNode, ChunkCounts, Hello, Recorded, TransferProgress, UploadError,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

const FIRST_RETRY: Duration = Duration::from_millis(250);
const MAX_RETRY: Duration = Duration::from_secs(5);
const DIAL_TIMEOUT: Duration = Duration::from_secs(15);
/// How often the host hears how much there is to come.
const REPORT_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadStatus {
    /// Trying to reach the host. Carries why the last attempt ended, if any.
    Connecting(Option<String>),
    Sending,
    /// The host has every track, complete.
    Complete,
    /// Gave up for a reason retrying can't fix. The local files are unaffected.
    Failed(String),
}

impl UploadStatus {
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Complete | Self::Failed(_))
    }
}

struct OutboxTrack {
    id: TrackId,
    path: PathBuf,
    audio: Option<AudioParams>,
    chunks: Vec<ChunkMeta>,
    acked: u64,
}

struct State {
    tracks: BTreeMap<u32, OutboxTrack>,
    ended: bool,
}

/// Finished chunks awaiting upload, shared by the writer and the uploader.
pub(crate) struct Outbox {
    chunk_size: usize,
    starts: Arc<Starts>,
    state: Mutex<State>,
    changed: watch::Sender<()>,
}

impl Outbox {
    pub(crate) fn new(
        chunk_size: usize,
        starts: Arc<Starts>,
        tracks: impl IntoIterator<Item = (TrackId, PathBuf, Option<AudioParams>)>,
    ) -> Self {
        let tracks = tracks
            .into_iter()
            .map(|(id, path, audio)| {
                let track = OutboxTrack {
                    id,
                    path,
                    audio,
                    chunks: Vec::new(),
                    acked: 0,
                };
                (track.id.source, track)
            })
            .collect();
        Self {
            chunk_size,
            starts,
            state: Mutex::new(State {
                tracks,
                ended: false,
            }),
            changed: watch::Sender::new(()),
        }
    }

    /// Announce a chunk whose bytes are already in the track's file.
    pub(crate) fn push(&self, source: u32, meta: ChunkMeta) {
        if let Some(t) = self.state.lock().unwrap().tracks.get_mut(&source) {
            t.chunks.push(meta);
        }
        self.changed.send_replace(());
    }

    /// No more chunks will follow.
    pub(crate) fn end(&self) {
        self.state.lock().unwrap().ended = true;
        self.changed.send_replace(());
    }

    fn ack(&self, source: u32, chunks: u64) {
        if let Some(t) = self.state.lock().unwrap().tracks.get_mut(&source) {
            t.acked = chunks.min(t.chunks.len() as u64);
        }
    }

    /// Per source: bytes the host has, out of those recorded.
    fn tracks(&self) -> BTreeMap<u32, TransferProgress> {
        let state = self.state.lock().unwrap();
        // Every chunk but a track's last is full-sized, so there is no need to
        // add up hours of them.
        let bytes = |chunks: &[ChunkMeta]| match chunks {
            [] => 0,
            [full @ .., last] => (full.len() * self.chunk_size) as u64 + u64::from(last.len),
        };
        let progress = |t: &OutboxTrack| TransferProgress {
            total_bytes: bytes(&t.chunks),
            sent_bytes: bytes(&t.chunks[..t.acked as usize]),
        };
        state
            .tracks
            .iter()
            .map(|(s, t)| (*s, progress(t)))
            .collect()
    }

    fn recorded(&self) -> Recorded {
        let tracks = self.tracks();
        Recorded {
            bytes: tracks.iter().map(|(s, p)| (*s, p.total_bytes)).collect(),
            starts_at_ms: (tracks.keys())
                .filter_map(|s| Some((*s, self.starts.at_ms(*s)?)))
                .collect(),
            ended: self.state.lock().unwrap().ended,
        }
    }

    /// The next unsent chunk, choosing the track that is furthest behind so
    /// audio isn't queued behind hours of video.
    fn next(&self, sent: &ChunkCounts) -> Next {
        let state = self.state.lock().unwrap();
        let pending = state
            .tracks
            .iter()
            .filter_map(|(source, t)| {
                let seq = sent.get(source).copied().unwrap_or(0);
                let meta = t.chunks.get(seq as usize)?;
                Some((seq as f64 / t.chunks.len() as f64, t, meta))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match pending {
            Some((_, t, meta)) => Next::Chunk {
                id: t.id.clone(),
                path: t.path.clone(),
                audio: t.audio.clone(),
                meta: meta.clone(),
            },
            None if state.ended => Next::End(
                state
                    .tracks
                    .iter()
                    .map(|(s, t)| (*s, t.chunks.len() as u64))
                    .collect(),
            ),
            None => Next::Wait,
        }
    }
}

/// A speed limit for uploads that can change while they run. Clones share it.
///
/// Uploading flat out fills the home router's queue, and everyone's voice then
/// waits in it. Whoever can see the call suffering turns this down.
#[derive(Clone, Debug)]
pub struct Pace(Arc<AtomicU64>);

impl Default for Pace {
    fn default() -> Self {
        Self(Arc::new(AtomicU64::new(Self::MAX)))
    }
}

impl Pace {
    /// Effectively unlimited.
    pub const MAX: u64 = 100_000_000;
    /// Never stop entirely, or recordings would pile up unsent.
    pub const MIN: u64 = 50_000;

    pub fn bytes_per_second(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Call regularly, about ten times a second. Backs off quickly while the
    /// call is suffering and creeps back up once it isn't, like TCP does.
    /// `sending` is the rate actually achieved lately.
    pub fn adjust(&self, call_is_suffering: bool, sending: u64) {
        let now = self.bytes_per_second();
        let next = if call_is_suffering {
            now.min(sending.max(Self::MIN)) * 8 / 10
        } else {
            now + now / 50 + 1_000
        };
        self.0
            .store(next.clamp(Self::MIN, Self::MAX), Ordering::Relaxed);
    }

    async fn sent(&self, bytes: usize) {
        let seconds = bytes as f64 / self.bytes_per_second() as f64;
        if seconds > 0.001 {
            tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
        }
    }
}

enum Next {
    Chunk {
        id: TrackId,
        path: PathBuf,
        audio: Option<AudioParams>,
        meta: ChunkMeta,
    },
    End(ChunkCounts),
    Wait,
}

/// A running upload. Outlives the recording if the host is behind.
pub struct Upload {
    outbox: Arc<Outbox>,
    status: watch::Receiver<UploadStatus>,
    task: JoinHandle<()>,
}

impl Upload {
    pub(crate) fn start(
        outbox: Arc<Outbox>,
        host: EndpointAddr,
        hello: Hello,
        local_transport: bool,
        pace: Pace,
    ) -> Self {
        let (tx, status) = watch::channel(UploadStatus::Connecting(None));
        let task = tokio::spawn(run(outbox.clone(), host, hello, local_transport, pace, tx));
        Self {
            outbox,
            status,
            task,
        }
    }

    pub fn status(&self) -> UploadStatus {
        self.status.borrow().clone()
    }

    /// Bytes the host has confirmed writing, out of those recorded so far.
    pub fn progress(&self) -> TransferProgress {
        let zero = TransferProgress {
            sent_bytes: 0,
            total_bytes: 0,
        };
        self.tracks().values().fold(zero, |a, b| TransferProgress {
            sent_bytes: a.sent_bytes + b.sent_bytes,
            total_bytes: a.total_bytes + b.total_bytes,
        })
    }

    /// The same for each track, by source index.
    pub fn tracks(&self) -> BTreeMap<u32, TransferProgress> {
        self.outbox.tracks()
    }

    /// Wait until the host has everything, or the upload fails for good.
    pub async fn wait(&mut self) -> Result<()> {
        let last = self
            .status
            .wait_for(UploadStatus::is_final)
            .await
            .map_err(|_| anyhow!("upload task died"))?;
        match &*last {
            UploadStatus::Failed(why) => Err(anyhow!("upload failed: {why}")),
            _ => Ok(()),
        }
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn run(
    outbox: Arc<Outbox>,
    host: EndpointAddr,
    hello: Hello,
    local_transport: bool,
    pace: Pace,
    status: watch::Sender<UploadStatus>,
) {
    // One endpoint for the whole upload: the host ties the recording to its key.
    let mut node = None;
    let mut delay = FIRST_RETRY;
    loop {
        let result = async {
            if node.is_none() {
                node = Some(if local_transport {
                    BlobNode::bind_local().await?
                } else {
                    BlobNode::bind().await?
                });
            }
            attempt(
                node.as_ref().unwrap(),
                &outbox,
                &host,
                &hello,
                &pace,
                &status,
            )
            .await
        }
        .await;
        let error = match result {
            Ok(()) => {
                status.send_replace(UploadStatus::Complete);
                break;
            }
            Err(UploadError::Rejected(why)) => {
                log::error!("upload cannot continue: {why}");
                status.send_replace(UploadStatus::Failed(why));
                break;
            }
            Err(UploadError::Interrupted(e)) => e,
        };
        // An attempt that got through resets the backoff.
        let previous = status.send_replace(UploadStatus::Connecting(Some(format!("{error:#}"))));
        if previous == UploadStatus::Sending {
            delay = FIRST_RETRY;
        }
        log::warn!("upload interrupted, retrying in {delay:?}: {error:#}");
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(MAX_RETRY);
    }
    if let Some(node) = node {
        node.close().await;
    }
}

/// One connection's worth of uploading, from wherever the host left off.
async fn attempt(
    node: &BlobNode,
    outbox: &Arc<Outbox>,
    host: &EndpointAddr,
    hello: &Hello,
    pace: &Pace,
    status: &watch::Sender<UploadStatus>,
) -> Result<(), UploadError> {
    let (mut sender, mut acks, mut sent) =
        tokio::time::timeout(DIAL_TIMEOUT, node.open_upload(host.clone(), hello))
            .await
            .map_err(|_| anyhow!("host did not answer"))??;
    status.send_replace(UploadStatus::Sending);
    for (&source, &chunks) in &sent {
        outbox.ack(source, chunks);
    }

    let mut reports = sender.progress().await?;
    let report = async {
        let mut told = None;
        let mut tick = tokio::time::interval(REPORT_EVERY);
        loop {
            tick.tick().await;
            let now = outbox.recorded();
            if told.as_ref() != Some(&now) {
                reports.send(&now).await?;
                told = Some(now);
            }
        }
    };

    let read_acks = async {
        loop {
            match acks.next().await? {
                Ack::Held { source, chunks } => outbox.ack(source, chunks),
                Ack::Complete => return Ok::<_, UploadError>(()),
            }
        }
    };

    let send = async {
        let mut changed = outbox.changed.subscribe();
        loop {
            // Mark seen before looking, so a chunk pushed in between wakes us.
            changed.borrow_and_update();
            match outbox.next(&sent) {
                Next::Chunk {
                    id,
                    path,
                    audio,
                    meta,
                } => {
                    let offset = meta.seq * outbox.chunk_size as u64;
                    let len = meta.len as usize;
                    let bytes = tokio::task::spawn_blocking(move || {
                        read_data(&path, audio.as_ref(), offset, len)
                    })
                    .await
                    .map_err(|e| anyhow!("reading recording: {e}"))?
                    .map_err(|e| anyhow!("reading recording: {e}"))?;
                    let chunk = Chunk {
                        track_id: id,
                        meta,
                        bytes,
                    };
                    if !chunk.verify() {
                        return Err(UploadError::Rejected(format!(
                            "the local file for {} changed while uploading",
                            chunk.track_id
                        )));
                    }
                    sender.send_chunk(&chunk).await?;
                    sent.insert(chunk.track_id.source, chunk.meta.seq + 1);
                    pace.sent(chunk.bytes.len()).await;
                }
                Next::End(totals) => {
                    sender.end(&totals).await?;
                    // The ack reader finishes the attempt from here.
                    std::future::pending::<()>().await;
                }
                Next::Wait => {
                    changed
                        .changed()
                        .await
                        .map_err(|e| anyhow!("outbox closed: {e}"))?;
                }
            }
        }
    };

    // `read_acks` is polled in place, not recreated, so it is never cancelled
    // halfway through a frame except when the attempt itself is over.
    tokio::select! {
        done = read_acks => done,
        failed = send => failed,
        failed = report => failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_yields_fast_recovers_slowly_and_never_stops() {
        let pace = Pace::default();
        // From flat out, one step lands below what was really being sent.
        pace.adjust(true, 2_000_000);
        assert_eq!(pace.bytes_per_second(), 1_600_000);
        for _ in 0..100 {
            pace.clone().adjust(true, 0);
        }
        assert_eq!(pace.bytes_per_second(), Pace::MIN);
        pace.adjust(false, 0);
        assert!(pace.bytes_per_second() < 2 * Pace::MIN);
        for _ in 0..1000 {
            pace.adjust(false, 0);
        }
        assert_eq!(pace.bytes_per_second(), Pace::MAX);
    }
}
