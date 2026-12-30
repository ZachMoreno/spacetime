//! Recording orchestration: the glue that turns live capture into files on disk
//! and chunks on the wire, at the same time.
//!
//! ```text
//!   Source(s) ──raw bytes──▶ writer thread ──▶ TrackFile (.wav / .mp4)
//!   (capture)                     │                   │ read back
//!                                 └─chunk hashes─▶ Outbox ──▶ Upload ──▶ host
//! ```
//!
//! Two properties define the design:
//!
//! - **Recording never waits for the network.** The writer thread owns the local
//!   files and does nothing else. The upload follows behind, reading finished
//!   chunks back from disk, and may fail, retry or lag as it likes.
//! - **Transfer is progressive.** A chunk is offered to the host the instant it
//!   is complete, not after recording stops.

use anyhow::{Context, Result, anyhow};
use spacetime_capture::{Source, SourceHandle, rms_level};
use spacetime_core::manifest::{AudioParams, SampleFormat, TrackId, TrackKind, TrackManifest};
use spacetime_core::{Chunker, DEFAULT_CHUNK_SIZE, RecordingSession, SessionManifest};
use spacetime_storage::track::read_data;
use spacetime_storage::{TrackFile, manifest as manifest_io};
use spacetime_wormhole::{Hello, MAX_CHUNK_LEN, TransferProgress};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::task::JoinHandle;

pub use iroh::EndpointAddr;

mod host;
mod upload;
pub use host::{Collector, CollectorHandle, Received};
use upload::Outbox;
pub use upload::{Pace, Upload, UploadStatus};

/// How often files are made playable and forced to disk: the most a crash or
/// power cut can cost.
const CHECKPOINT_EVERY: Duration = Duration::from_secs(1);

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

/// When each track began.
///
/// Kept by our own clock until asked for, so that a better idea of how far it
/// is from the host's also corrects what has already begun. Someone who joins
/// during a recording starts before the clocks have been compared at all.
pub(crate) struct Starts {
    /// The host's clock minus ours.
    ahead_us: AtomicI64,
    /// By source, in Unix microseconds. 0 until something arrives.
    first_us: Vec<AtomicI64>,
}

impl Starts {
    fn new(sources: usize, ahead_ms: i64) -> Self {
        Self {
            ahead_us: AtomicI64::new(ahead_ms.saturating_mul(1000)),
            first_us: (0..sources).map(|_| AtomicI64::new(0)).collect(),
        }
    }

    /// Something has arrived that took `lasting_us` to record.
    fn arrived(&self, source: usize, lasting_us: i64) {
        let first = &self.first_us[source];
        if first.load(Ordering::Relaxed) == 0 {
            first.store(now_us() - lasting_us, Ordering::Relaxed);
        }
    }

    /// By the host's clock.
    pub(crate) fn at_ms(&self, source: u32) -> Option<u64> {
        let first = self.first_us.get(source as usize)?.load(Ordering::Relaxed);
        let at = first + self.ahead_us.load(Ordering::Relaxed);
        (first != 0).then(|| (at / 1000).max(0) as u64)
    }
}

fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as i64)
}

/// How long a buffer of sound lasts. Video comes as it is encoded, starting
/// with a header as the first picture is taken.
fn lasting_us(bytes: usize, audio: Option<&AudioParams>) -> i64 {
    audio.map_or(0, |a| {
        let second =
            u64::from(a.sample_rate) * u64::from(a.channels) * a.format.bytes_per_sample() as u64;
        (bytes as u64 * 1_000_000 / second.max(1)) as i64
    })
}

/// Reduce an untrusted name to something that is one plain path component.
fn safe_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() { "_".into() } else { safe }
}

/// File name for a track, e.g. `zach_mic0_session-1700000000000.wav`. Unique per
/// recording, so takes accumulate side by side.
pub(crate) fn track_file_name(id: &TrackId, kind: TrackKind, recording_id: &str) -> String {
    let (what, ext) = match kind {
        TrackKind::Audio => ("mic", "wav"),
        TrackKind::Video => ("camera", "mp4"),
    };
    format!(
        "{}_{what}{}_{}.{ext}",
        safe_name(&id.participant),
        id.source,
        safe_name(recording_id)
    )
}

pub(crate) fn manifest_name(participant: &str, recording_id: &str) -> String {
    format!(
        "{}_{}.json",
        safe_name(participant),
        safe_name(recording_id)
    )
}

/// Configuration for a recording.
#[derive(Clone, Debug)]
pub struct RecorderConfig {
    /// Identifies this recording; must be unique per take.
    pub session_id: String,
    /// This participant's Wormhole identity; namespaces its tracks.
    pub participant: String,
    /// Directory for the local-first copy: one media file per track + manifest.
    pub out_dir: PathBuf,
    /// If set, stream chunks progressively to this host as they are captured.
    pub host: Option<EndpointAddr>,
    /// Chunk size in bytes. Smaller = lower transfer latency, more overhead.
    pub chunk_size: usize,
    /// Use the offline loopback transport instead of relay + discovery. For
    /// tests and same-host use; production leaves this false.
    pub local_transport: bool,
    /// The host's clock minus ours, so tracks from every machine are stamped on
    /// one timeline and line up.
    pub clock_offset_ms: i64,
    /// Limits how hard the upload competes with everything else.
    pub pace: Pace,
    /// What the host gave us to show that it let us in.
    pub pass: Option<String>,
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
            clock_offset_ms: 0,
            pace: Pace::default(),
            pass: None,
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

/// A finished recording. The files are complete on this machine; `upload` may
/// still be catching up, and stops if dropped.
pub struct Finished {
    pub manifest: SessionManifest,
    /// Tracks that were cut short, and why. Empty when all is well.
    pub problems: Vec<String>,
    pub upload: Option<Upload>,
}

/// One track of a recording, as it is on disk.
#[derive(Clone, Debug)]
pub struct RecordedTrack {
    pub source: u32,
    pub kind: TrackKind,
    pub audio: Option<AudioParams>,
    /// Within the recording's folder.
    pub file: String,
    pub bytes: u64,
    /// Unix milliseconds of its first moment, by the host's clock. `None` until
    /// there is one, or if a guest's version is too old to say.
    pub starts_at_ms: Option<u64>,
}

struct WriterTrack {
    id: TrackId,
    written: Arc<AtomicU64>,
    file: TrackFile,
    chunker: Option<Chunker>,
    meter: Option<SampleFormat>,
    failed: bool,
}

/// Everything the writer thread owns.
struct Writer {
    tracks: Vec<WriterTrack>,
    session: RecordingSession,
    starts: Arc<Starts>,
    manifest_path: PathBuf,
    outbox: Option<Arc<Outbox>>,
    level: Arc<AtomicU32>,
    problems: Arc<Mutex<Vec<String>>>,
}

impl Writer {
    fn run(mut self, rx: mpsc::Receiver<(usize, Vec<u8>)>) -> Result<SessionManifest> {
        let mut checkpointed = Instant::now();
        loop {
            match rx.recv_timeout(CHECKPOINT_EVERY) {
                Ok((idx, data)) => self.write(idx, &data),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if checkpointed.elapsed() >= CHECKPOINT_EVERY {
                self.checkpoint();
                checkpointed = Instant::now();
            }
        }
        // Every source has stopped: flush the partial last chunks.
        for idx in 0..self.tracks.len() {
            let tail = self.tracks[idx].chunker.take().and_then(Chunker::finish);
            if let Some(chunk) = tail {
                self.commit(idx, chunk)?;
            }
        }
        self.checkpoint();
        if let Some(outbox) = &self.outbox {
            outbox.end();
        }
        let mut manifest = self.session.stop()?.clone();
        for track in manifest.tracks.values_mut() {
            track.starts_at_ms = self.starts.at_ms(track.track_id.source);
        }
        manifest_io::save(&self.manifest_path, &manifest)?;
        Ok(manifest)
    }

    fn write(&mut self, idx: usize, data: &[u8]) {
        let track = &mut self.tracks[idx];
        if let Some(format) = track.meter {
            self.level
                .store(rms_level(data, format).to_bits(), Ordering::Relaxed);
        }
        if track.failed {
            return;
        }
        // Straight to disk; chunking is only bookkeeping for the upload.
        if let Err(e) = track.file.append(data) {
            return self.fail(idx, e);
        }
        track
            .written
            .store(track.file.data_len(), Ordering::Relaxed);
        let chunks = match &mut self.tracks[idx].chunker {
            Some(chunker) => chunker.push(data),
            None => return,
        };
        for chunk in chunks {
            if let Err(e) = self.commit(idx, chunk) {
                return self.fail(idx, e);
            }
        }
    }

    fn commit(&mut self, idx: usize, chunk: spacetime_core::Chunk) -> Result<()> {
        self.session.record_chunk(&chunk)?;
        if let Some(outbox) = &self.outbox {
            outbox.push(self.tracks[idx].id.source, chunk.meta);
        }
        Ok(())
    }

    fn checkpoint(&mut self) {
        for idx in 0..self.tracks.len() {
            if let Err(e) = self.tracks[idx].file.checkpoint() {
                self.fail(idx, e);
            }
        }
    }

    /// Give up on one track, keeping what it has and every other track going.
    fn fail(&mut self, idx: usize, error: impl std::fmt::Display) {
        let track = &mut self.tracks[idx];
        if !std::mem::replace(&mut track.failed, true) {
            let problem = format!("{} stopped recording: {error}", track.id);
            log::error!("{problem}");
            self.problems.lock().unwrap().push(problem);
        }
    }
}

/// A running recording.
pub struct Recorder {
    handles: Vec<SourceHandle>,
    writer: JoinHandle<Result<SessionManifest>>,
    /// Live RMS level (f32 bits) of the most recent audio buffer, 0.0..=1.0.
    level: Arc<AtomicU32>,
    problems: Arc<Mutex<Vec<String>>>,
    upload: Option<Upload>,
    folder: PathBuf,
    started_at_ms: u64,
    starts: Arc<Starts>,
    tracks: Vec<(RecordedTrack, Arc<AtomicU64>)>,
}

impl Recorder {
    /// Begin recording the given sources. Source `i` becomes track
    /// `participant/i`. The host, if any, is contacted in the background and
    /// need not be reachable.
    pub async fn start(cfg: RecorderConfig, sources: Vec<Box<dyn Source>>) -> Result<Self> {
        anyhow::ensure!(
            (1..=MAX_CHUNK_LEN).contains(&cfg.chunk_size),
            "chunk size must be between 1 and {MAX_CHUNK_LEN} bytes"
        );
        let started_at_ms = now_ms().saturating_add_signed(cfg.clock_offset_ms);
        let starts = Arc::new(Starts::new(sources.len(), cfg.clock_offset_ms));
        let mut session = RecordingSession::new(cfg.session_id.clone(), started_at_ms);
        let mut tracks = Vec::new();
        let mut watched = Vec::new();
        for (idx, src) in sources.iter().enumerate() {
            let id = TrackId::new(&cfg.participant, idx as u32);
            let info = src.info();
            let mut track = match info.kind {
                TrackKind::Audio => TrackManifest::audio(
                    id.clone(),
                    info.audio.clone().context("audio source missing params")?,
                ),
                TrackKind::Video => TrackManifest::video(
                    id.clone(),
                    info.video.clone().context("video source missing params")?,
                ),
            };
            let name = track_file_name(&id, info.kind, &cfg.session_id);
            let file = TrackFile::create(cfg.out_dir.join(&name), info.audio.as_ref())
                .with_context(|| format!("creating {name}"))?;
            let written = Arc::new(AtomicU64::new(0));
            let seen = RecordedTrack {
                source: idx as u32,
                kind: info.kind,
                audio: info.audio.clone(),
                file: name.clone(),
                bytes: 0,
                starts_at_ms: None,
            };
            watched.push((seen, written.clone()));
            track.file = Some(name);
            session.register_track(track)?;
            tracks.push(WriterTrack {
                chunker: Some(Chunker::with_chunk_size(id.clone(), cfg.chunk_size)),
                id,
                written,
                file,
                meter: info.audio.map(|a| a.format),
                failed: false,
            });
        }
        session.start()?;

        // Saved up front so even a crashed recording has a manifest beside it.
        let manifest_path = cfg
            .out_dir
            .join(manifest_name(&cfg.participant, &cfg.session_id));
        manifest_io::save(&manifest_path, session.manifest())?;

        let offered: Vec<_> = session.manifest().tracks.values().cloned().collect();
        let outbox = cfg.host.is_some().then(|| {
            Arc::new(Outbox::new(
                cfg.chunk_size,
                starts.clone(),
                offered.iter().map(|t| {
                    let path = cfg.out_dir.join(t.file.as_deref().unwrap_or_default());
                    (t.track_id.clone(), path, t.audio.clone())
                }),
            ))
        });

        // Devices next: if one refuses to start, nothing else is running yet.
        let (tx, rx) = mpsc::channel::<(usize, Vec<u8>)>();
        let mut handles = Vec::with_capacity(sources.len());
        let problems = Arc::new(Mutex::new(Vec::new()));
        for (idx, src) in sources.into_iter().enumerate() {
            let info = src.info();
            let kind = info.kind;
            let (tx, starts) = (tx.clone(), starts.clone());
            let sink = Box::new(move |buf: Vec<u8>| {
                starts.arrived(idx, lasting_us(buf.len(), info.audio.as_ref()));
                let _ = tx.send((idx, buf));
            });
            match src.start(sink) {
                Ok(handle) => handles.push(handle),
                // A missing camera is no reason to lose the conversation.
                Err(e) if kind == TrackKind::Video => {
                    log::error!("camera did not start: {e}");
                    problems
                        .lock()
                        .unwrap()
                        .push(format!("camera did not start: {e}"));
                }
                Err(e) => return Err(e.into()),
            }
        }
        drop(tx); // so the channel closes once all source threads end

        let level = Arc::new(AtomicU32::new(0));
        let writer = Writer {
            tracks,
            session,
            starts: starts.clone(),
            manifest_path,
            outbox: outbox.clone(),
            level: level.clone(),
            problems: problems.clone(),
        };
        let writer = tokio::task::spawn_blocking(move || writer.run(rx));

        let upload = cfg.host.zip(outbox).map(|(host, outbox)| {
            let hello = Hello {
                recording_id: cfg.session_id,
                participant: cfg.participant,
                started_at_ms,
                tracks: offered,
                pass: cfg.pass,
            };
            Upload::start(outbox, host, hello, cfg.local_transport, cfg.pace)
        });

        Ok(Self {
            handles,
            writer,
            level,
            problems,
            upload,
            folder: cfg.out_dir,
            started_at_ms,
            starts,
            tracks: watched,
        })
    }

    /// The current input level (RMS, `0.0..=1.0`) of the most recent audio
    /// buffer, for driving a live meter while recording.
    pub fn audio_level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Tracks that have stopped recording, and why. Show these immediately.
    pub fn problems(&self) -> Vec<String> {
        self.problems.lock().unwrap().clone()
    }

    /// Where the files are being written.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// By the host's clock, near enough.
    pub fn started_at_ms(&self) -> u64 {
        self.started_at_ms
    }

    /// The host's clock minus ours, now that it's better known. Tracks already
    /// under way are corrected too.
    pub fn set_clock_offset_us(&self, ahead: i64) {
        self.starts.ahead_us.store(ahead, Ordering::Relaxed);
    }

    /// Every track, with what has been written of it so far.
    pub fn tracks(&self) -> Vec<RecordedTrack> {
        let now = |(track, written): &(RecordedTrack, Arc<AtomicU64>)| RecordedTrack {
            bytes: written.load(Ordering::Relaxed),
            starts_at_ms: self.starts.at_ms(track.source),
            ..track.clone()
        };
        self.tracks.iter().map(now).collect()
    }

    pub fn upload(&self) -> Option<&Upload> {
        self.upload.as_ref()
    }

    /// Bytes confirmed by the host, or `None` when recording locally only.
    pub fn transfer_progress(&self) -> Option<TransferProgress> {
        self.upload.as_ref().map(Upload::progress)
    }

    /// Stop capture and finalize the local files. Does not wait for the host;
    /// use [`Finished::upload`] for that.
    pub async fn stop(self) -> Result<Finished> {
        let handles = self.handles;
        // Joins device threads, which may take a moment to drain.
        tokio::task::spawn_blocking(move || handles.into_iter().for_each(SourceHandle::stop))
            .await
            .map_err(|e| anyhow!("capture thread panicked: {e}"))?;
        let manifest = self
            .writer
            .await
            .map_err(|e| anyhow!("writer panicked: {e}"))??;
        let problems = self.problems.lock().unwrap().clone();
        Ok(Finished {
            manifest,
            problems,
            upload: self.upload,
        })
    }
}

/// Read a track's media bytes (without any WAV header) from a recording
/// directory, given its manifest entry.
pub fn read_track_data(out_dir: impl AsRef<Path>, track: &TrackManifest) -> Result<Vec<u8>> {
    let name = track.file.as_ref().context("track has no file")?;
    Ok(read_data(
        out_dir.as_ref().join(name),
        track.audio.as_ref(),
        0,
        track.total_bytes as usize,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_capture::SineSource;
    use std::time::Duration;

    fn sine(frames: u64) -> Vec<Box<dyn Source>> {
        vec![Box::new(SineSource::test(
            48_000,
            1,
            SampleFormat::I16,
            frames as _,
        ))]
    }

    fn cfg(id: &str, who: &str, dir: &Path) -> RecorderConfig {
        RecorderConfig::new(id, who, dir)
            .with_chunk_size(4096)
            .local_transport(true)
    }

    fn track<'a>(m: &'a SessionManifest, who: &str) -> &'a TrackManifest {
        m.track(&TrackId::new(who, 0)).unwrap()
    }

    async fn finish(rec: Recorder) -> SessionManifest {
        let mut done = rec.stop().await.unwrap();
        assert_eq!(done.problems, Vec::<String>::new());
        if let Some(upload) = &mut done.upload {
            tokio::time::timeout(Duration::from_secs(20), upload.wait())
                .await
                .expect("upload timed out")
                .unwrap();
        }
        done.manifest
    }

    #[tokio::test]
    async fn records_a_playable_wav_locally() {
        let dir = tempfile::tempdir().unwrap();
        let rec = Recorder::start(cfg("s1", "alice", dir.path()), sine(24_000))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let manifest = finish(rec).await;
        let t = track(&manifest, "alice");
        assert_eq!(t.total_bytes, 48_000);
        assert!(t.is_contiguous());
        let wav = hound::WavReader::open(dir.path().join(t.file.as_ref().unwrap())).unwrap();
        assert_eq!(wav.len(), 24_000);
    }

    #[tokio::test]
    async fn a_second_take_leaves_the_first_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut takes = Vec::new();
        for (id, frames) in [("take-1", 24_000), ("take-2", 100)] {
            let rec = Recorder::start(cfg(id, "alice", dir.path()), sine(frames))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            takes.push(finish(rec).await);
        }
        let first = read_track_data(dir.path(), track(&takes[0], "alice")).unwrap();
        assert_eq!(first.len(), 48_000);
        // Even reusing an id is refused rather than overwriting.
        assert!(
            Recorder::start(cfg("take-1", "alice", dir.path()), sine(1))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn guests_arrive_at_the_host_as_separate_playable_files() {
        let host_dir = tempfile::tempdir().unwrap();
        let collector = Collector::bind_local(host_dir.path()).await.unwrap();
        let addr = collector.addr().await.unwrap();
        let handle = collector.serve();

        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // Same recording id on purpose: guests don't coordinate them.
        let ra = Recorder::start(
            cfg("s1", "ana", a.path()).with_host(addr.clone()),
            sine(24_000),
        );
        let rb = Recorder::start(cfg("s1", "bob", b.path()).with_host(addr), sine(12_345));
        let (ra, rb) = (ra.await.unwrap(), rb.await.unwrap());
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (ma, mb) = (finish(ra).await, finish(rb).await);

        let received = handle.finalize().await.unwrap();
        assert_eq!(received.len(), 2);
        assert!(received.iter().all(|r| r.complete), "{received:?}");
        for (m, who, dir, frames) in [(&ma, "ana", &a, 24_000), (&mb, "bob", &b, 12_345)] {
            let t = track(m, who);
            assert_eq!(
                read_track_data(host_dir.path(), t).unwrap(),
                read_track_data(dir.path(), t).unwrap()
            );
            let path = host_dir.path().join(t.file.as_ref().unwrap());
            assert_eq!(hound::WavReader::open(path).unwrap().len(), frames);
        }
    }

    #[tokio::test]
    async fn recording_works_with_the_host_unreachable() {
        let host_dir = tempfile::tempdir().unwrap();
        let collector = Collector::bind_local(host_dir.path()).await.unwrap();
        let addr = collector.addr().await.unwrap();
        collector.serve().finalize().await.unwrap(); // gone

        let dir = tempfile::tempdir().unwrap();
        let rec = Recorder::start(cfg("s1", "ana", dir.path()).with_host(addr), sine(24_000))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let done = tokio::time::timeout(Duration::from_secs(5), rec.stop())
            .await
            .expect("stop must not wait for the host")
            .unwrap();
        let t = track(&done.manifest, "ana");
        assert_eq!(read_track_data(dir.path(), t).unwrap().len(), 48_000);
        let upload = done.upload.unwrap();
        assert!(!upload.status().is_final(), "{:?}", upload.status());
        assert_eq!(upload.progress().sent_bytes, 0);
        assert_eq!(upload.progress().total_bytes, 48_000);
    }

    /// Forwards UDP between one guest and the host, and can drop everything:
    /// a network outage that neither endpoint is told about.
    async fn flaky_link(host: std::net::SocketAddr) -> (std::net::SocketAddr, Arc<AtomicU32>) {
        let guest_side = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let host_side = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        host_side.connect(host).await.unwrap();
        let addr = guest_side.local_addr().unwrap();
        let down = Arc::new(AtomicU32::new(0));
        let is_down = down.clone();
        tokio::spawn(async move {
            let (mut a, mut b) = (vec![0; 65_536], vec![0; 65_536]);
            let mut guest = None;
            loop {
                tokio::select! {
                    Ok((n, from)) = guest_side.recv_from(&mut a) => {
                        guest = Some(from);
                        if is_down.load(Ordering::SeqCst) == 0 {
                            let _ = host_side.send(&a[..n]).await;
                        }
                    }
                    Ok(n) = host_side.recv(&mut b) => {
                        if let (0, Some(to)) = (is_down.load(Ordering::SeqCst), guest) {
                            let _ = guest_side.send_to(&b[..n], to).await;
                        }
                    }
                }
            }
        });
        (addr, down)
    }

    #[tokio::test]
    async fn an_outage_mid_recording_loses_nothing() {
        let host_dir = tempfile::tempdir().unwrap();
        let collector = Collector::bind_local(host_dir.path()).await.unwrap();
        let addr = collector.addr().await.unwrap();
        let (link, down) = flaky_link(*addr.ip_addrs().next().unwrap()).await;
        let via_link = EndpointAddr::new(addr.id).with_ip_addr(link);
        let handle = collector.serve();

        let dir = tempfile::tempdir().unwrap();
        let rec = Recorder::start(
            cfg("s1", "ana", dir.path()).with_host(via_link),
            vec![Box::new(SineSource::tone(48_000, SampleFormat::I16))],
        )
        .await
        .unwrap();
        let sent = |r: &Recorder| r.transfer_progress().unwrap();
        while sent(&rec).sent_bytes == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        down.store(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let before = sent(&rec);
        tokio::time::sleep(Duration::from_secs(2)).await;
        let during = sent(&rec);
        assert_eq!(during.sent_bytes, before.sent_bytes, "link wasn't down");
        assert!(during.total_bytes > before.total_bytes, "recording stalled");
        down.store(0, Ordering::SeqCst);

        let manifest = finish(rec).await;
        assert!(handle.finalize().await.unwrap()[0].complete);
        let t = track(&manifest, "ana");
        assert_eq!(
            read_track_data(host_dir.path(), t).unwrap(),
            read_track_data(dir.path(), t).unwrap()
        );
    }

    #[tokio::test]
    async fn a_dead_connection_is_replaced_and_the_upload_resumes() {
        let host_dir = tempfile::tempdir().unwrap();
        let collector = Collector::bind_local(host_dir.path()).await.unwrap();
        let addr = collector.addr().await.unwrap();
        let handle = collector.serve();
        handle.break_connection_at(5);

        let dir = tempfile::tempdir().unwrap();
        let rec = Recorder::start(cfg("s1", "ana", dir.path()).with_host(addr), sine(24_000))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let manifest = finish(rec).await;

        assert!(handle.has_broken());
        assert!(handle.finalize().await.unwrap()[0].complete);
        let t = track(&manifest, "ana");
        assert_eq!(
            read_track_data(host_dir.path(), t).unwrap(),
            read_track_data(dir.path(), t).unwrap()
        );
    }

    #[test]
    fn hostile_names_stay_inside_the_folder() {
        let id = TrackId::new("../../.ssh/authorized keys", 0);
        let name = track_file_name(&id, TrackKind::Audio, "..\\x/y");
        assert!(!name.contains(['/', '\\', '.']) || name.matches('.').count() == 1);
        assert_eq!(Path::new(&name).components().count(), 1);
    }

    #[tokio::test]
    async fn session_code_round_trips() {
        let node = spacetime_wormhole::BlobNode::bind_local().await.unwrap();
        let addr = node.addr().await.unwrap();
        let code = ticket_for(&addr);
        assert_eq!(parse_ticket(&code).unwrap().id, addr.id);
        // Whitespace around a pasted code is tolerated.
        assert_eq!(parse_ticket(&format!("  {code}\n")).unwrap().id, addr.id);
        assert!(parse_ticket("not-a-real-code").is_err());
    }

    #[tokio::test]
    async fn audio_level_reflects_input_while_recording() {
        let dir = tempfile::tempdir().unwrap();
        let src = Box::new(SineSource::tone(48_000, SampleFormat::I16));
        let rec = Recorder::start(cfg("s1", "alice", dir.path()), vec![src])
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        // A full-scale sine reads ~0.707 RMS; assert it's clearly non-silent.
        assert!(rec.audio_level() > 0.3, "level was {}", rec.audio_level());
        rec.stop().await.unwrap();
    }
}
