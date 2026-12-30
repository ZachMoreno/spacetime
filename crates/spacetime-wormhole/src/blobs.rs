//! Progressive, resumable, content-verified recording transfer over iroh QUIC.
//!
//! This is Wormhole's **Blobs** responsibility: move recording chunks from a
//! guest to the host *while recording is still happening*, and survive the
//! connection dropping at any point.
//!
//! One QUIC bi-directional stream carries one attempt at one recording:
//!
//! ```text
//! guest -> host   Hello      recording id, participant, tracks and formats
//! host  -> guest  HelloReply how many chunks of each track it already has
//! guest -> host   CHUNK*     source, seq, BLAKE3 hash, bytes
//! host  -> guest  ack*       (source, chunks now held), after each write
//! guest -> host   END        total chunks per track
//! host  -> guest  complete   everything arrived and the files are finalized
//! ```
//!
//! Beside it, a unidirectional stream carries [`Recorded`] whenever it changes:
//! how much there is to come, which only the guest knows. It is for display and
//! nothing depends on it; hosts that don't know it never look.
//!
//! Resuming is not a special case. Every connection starts by asking the host
//! what it holds, so a reconnect simply sends less. The end is an explicit frame
//! rather than end-of-stream, because QUIC also ends a stream cleanly when its
//! sender is merely dropped, and that must not pass for a finished recording.
//!
//! Everything a peer sends is untrusted: frame sizes are bounded before
//! allocating, and each chunk must match its hash before the receiver sees it.
//!
//! Two reachability modes:
//! - [`BlobNode::bind`] — production: the n0 discovery + relay preset, so peers
//!   hole-punch (or fall back to relay) across the open internet.
//! - [`BlobNode::bind_local`] — relays disabled, direct loopback/LAN addressing.
//!   Hermetic and offline, so tests and CI never touch the network.

use anyhow::{Context, Result, anyhow};
use iroh::endpoint::presets;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use spacetime_core::Chunk;
use spacetime_core::manifest::{ChunkMeta, TrackId, TrackManifest};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

/// ALPN identifying the Spacetime blob-transfer protocol.
pub const BLOB_ALPN: &[u8] = b"spacetime/blobs/1";

/// Largest chunk accepted from a peer. Recorders use far smaller ones.
pub const MAX_CHUNK_LEN: usize = 4 * 1024 * 1024;
/// Largest JSON control frame accepted from a peer.
const MAX_CONTROL_LEN: usize = 256 * 1024;

const FRAME_CHUNK: u8 = 1;
const FRAME_END: u8 = 2;
/// Ack `source` meaning "recording complete" rather than naming a track.
const ACK_COMPLETE: u32 = u32::MAX;

/// Chunks held per source index.
pub type ChunkCounts = BTreeMap<u32, u64>;

/// Opens (or reopens) the transfer of one recording.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub recording_id: String,
    pub participant: String,
    pub started_at_ms: u64,
    /// Track formats. Their chunk lists are empty; chunks follow as frames.
    pub tracks: Vec<TrackManifest>,
    /// From the host, for people it let in. Older versions have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<String>,
}

/// How much a guest has recorded, sent or not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recorded {
    /// Bytes per source index.
    pub bytes: BTreeMap<u32, u64>,
    /// Nothing more will be recorded.
    pub ended: bool,
    /// When each source's track begins, in Unix milliseconds by the host's
    /// clock. Gets more accurate as the clocks are compared; older versions
    /// don't say.
    #[serde(default)]
    pub starts_at_ms: BTreeMap<u32, u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum HelloReply {
    Resume(ChunkCounts),
    /// Retrying won't help, e.g. the host refuses these tracks.
    Rejected(String),
}

/// The host's side of a transfer. Called on blocking threads, so it may do disk
/// I/O. `peer` is authenticated by the transport.
pub trait ChunkReceiver: Send + Sync + 'static {
    /// Start or resume a recording, returning the chunks already held. An error
    /// is reported to the guest as a permanent rejection.
    fn hello(&self, peer: EndpointId, hello: &Hello) -> Result<ChunkCounts>;
    /// Persist a verified chunk, returning how many of its track are now held.
    /// Chunks already held must be accepted and ignored.
    fn chunk(&self, peer: EndpointId, recording_id: &str, chunk: &Chunk) -> Result<u64>;
    /// The guest has sent everything; finalize, or fail if chunks are missing.
    fn end(&self, peer: EndpointId, recording_id: &str, totals: &ChunkCounts) -> Result<()>;
    /// The guest says how much it has recorded so far.
    fn recorded(&self, _peer: EndpointId, _recording_id: &str, _so_far: Recorded) {}
}

/// Receives recordings on a participant's shared endpoint; see
/// [`Node`](crate::node). Dropping connections is safe, as uploads resume.
#[derive(Clone)]
pub struct BlobReceiver(pub Arc<dyn ChunkReceiver>);

impl std::fmt::Debug for BlobReceiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlobReceiver")
    }
}

impl ProtocolHandler for BlobReceiver {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        receive_or_close(&conn, self.0.clone()).await;
        Ok(())
    }
}

async fn receive_or_close(conn: &Connection, receiver: Arc<dyn ChunkReceiver>) {
    if let Err(e) = receive(conn, receiver).await {
        log::warn!("transfer from {} interrupted: {e:#}", conn.remote_id());
        conn.close(1u32.into(), b"transfer failed");
    }
}

/// How a node is reachable, which decides what address it advertises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// n0 relay + discovery: advertise the full address (relay URL + direct).
    Relay,
    /// Relays disabled: advertise a loopback direct address.
    LocalDirect,
}

/// One endpoint that can both receive chunks (host role) and send them (guest
/// role). A session participant binds one of these.
#[derive(Debug, Clone)]
pub struct BlobNode {
    endpoint: Endpoint,
    reach: Reach,
}

impl BlobNode {
    /// Bind a production endpoint using the n0 relay + discovery preset. Peers
    /// hole-punch across NATs and fall back to a relay when they can't, so a
    /// guest anywhere on the internet can reach the host.
    pub async fn bind() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::N0)
            .alpns(vec![BLOB_ALPN.to_vec()])
            .bind()
            .await
            .map_err(|e| anyhow!("bind endpoint: {e}"))?;
        Ok(Self {
            endpoint,
            reach: Reach::Relay,
        })
    }

    /// Bind an offline endpoint with relays disabled, reachable by direct
    /// loopback/LAN address. Used by tests and CI so they never hit the network.
    pub async fn bind_local() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal)
            .alpns(vec![BLOB_ALPN.to_vec()])
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .map_err(|e| anyhow!("bind endpoint: {e}"))?;
        Ok(Self {
            endpoint,
            reach: Reach::LocalDirect,
        })
    }

    /// This node's identity.
    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// An address a guest can dial to stream chunks here.
    ///
    /// In [`Relay`](Reach::Relay) mode this waits until the endpoint is online
    /// (a relay is assigned) and returns the full address — relay URL plus any
    /// discovered direct addresses — so it works from anywhere. In local mode it
    /// returns a loopback direct address.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        match self.reach {
            Reach::Relay => {
                // Wait for a relay home so the advertised address is reachable.
                self.endpoint.online().await;
                Ok(self.endpoint.addr())
            }
            Reach::LocalDirect => {
                let port = self
                    .endpoint
                    .bound_sockets()
                    .first()
                    .map(|s| s.port())
                    .context("endpoint has no bound socket")?;
                let sock = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
                Ok(EndpointAddr::new(self.id()).with_ip_addr(sock))
            }
        }
    }

    /// Serve incoming transfers. The returned task runs until the endpoint
    /// closes; abort it to stop accepting new ones.
    pub fn serve(&self, receiver: Arc<dyn ChunkReceiver>) -> tokio::task::JoinHandle<()> {
        let endpoint = self.endpoint.clone();
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let receiver = receiver.clone();
                tokio::spawn(async move {
                    let conn = match incoming.await {
                        Ok(conn) => conn,
                        Err(e) => return log::warn!("accepting transfer: {e}"),
                    };
                    receive_or_close(&conn, receiver).await;
                });
            }
        })
    }

    /// Dial `host` and open a transfer. Returns the sending half, the ack half,
    /// and the chunks the host already holds.
    pub async fn open_upload(
        &self,
        host: EndpointAddr,
        hello: &Hello,
    ) -> Result<(ChunkSender, AckReader, ChunkCounts), UploadError> {
        let conn = self
            .endpoint
            .connect(host, BLOB_ALPN)
            .await
            .map_err(|e| anyhow!("connect: {e}"))?;
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| anyhow!("open_bi: {e}"))?;
        write_json(&mut send, hello).await?;
        match read_json(&mut recv).await? {
            HelloReply::Resume(held) => Ok((
                ChunkSender {
                    conn: conn.clone(),
                    send,
                },
                AckReader { _conn: conn, recv },
                held,
            )),
            HelloReply::Rejected(why) => Err(UploadError::Rejected(why)),
        }
    }

    /// Close the endpoint, terminating any in-flight transfers.
    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

/// Why a transfer couldn't be opened.
#[derive(Debug)]
pub enum UploadError {
    /// The host refused; trying again would get the same answer.
    Rejected(String),
    /// The host couldn't be reached, or the connection broke. Worth retrying.
    Interrupted(anyhow::Error),
}

impl From<anyhow::Error> for UploadError {
    fn from(e: anyhow::Error) -> Self {
        Self::Interrupted(e)
    }
}

/// Guest side: sends chunks to the host.
pub struct ChunkSender {
    // Held so the connection outlives the stream.
    conn: Connection,
    send: SendStream,
}

impl ChunkSender {
    /// Open the side stream that says how much there is to come.
    pub async fn progress(&self) -> Result<ProgressSender> {
        Ok(ProgressSender(self.conn.open_uni().await?))
    }

    /// Send one chunk. Returns once the transport has accepted the bytes; the
    /// host having them is reported by [`AckReader`].
    pub async fn send_chunk(&mut self, chunk: &Chunk) -> Result<()> {
        let hash = blake3::Hash::from_hex(&chunk.meta.hash)
            .map_err(|e| anyhow!("bad chunk hash hex: {e}"))?;
        let mut head = Vec::with_capacity(49);
        head.push(FRAME_CHUNK);
        head.extend_from_slice(&chunk.track_id.source.to_be_bytes());
        head.extend_from_slice(&chunk.meta.seq.to_be_bytes());
        head.extend_from_slice(hash.as_bytes());
        head.extend_from_slice(&(chunk.bytes.len() as u32).to_be_bytes());
        self.send.write_all(&head).await?;
        self.send.write_all(&chunk.bytes).await?;
        Ok(())
    }

    /// Declare the recording finished, with the total chunks in each track.
    pub async fn end(&mut self, totals: &ChunkCounts) -> Result<()> {
        self.send.write_all(&[FRAME_END]).await?;
        write_json(&mut self.send, totals).await
    }
}

/// Guest side: keeps the host's progress bars honest.
pub struct ProgressSender(SendStream);

impl ProgressSender {
    pub async fn send(&mut self, recorded: &Recorded) -> Result<()> {
        write_json(&mut self.0, recorded).await
    }
}

/// What the host reports back during a transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ack {
    /// The host has written this many chunks of `source`.
    Held { source: u32, chunks: u64 },
    /// The host has the whole recording.
    Complete,
}

/// Guest side: receives the host's acknowledgements.
pub struct AckReader {
    _conn: Connection,
    recv: RecvStream,
}

impl AckReader {
    /// The next ack. Not cancel-safe: await it from a task of its own.
    pub async fn next(&mut self) -> Result<Ack> {
        let source = read_u32(&mut self.recv).await?;
        let chunks = read_u64(&mut self.recv).await?;
        Ok(match source {
            ACK_COMPLETE => Ack::Complete,
            source => Ack::Held { source, chunks },
        })
    }
}

async fn write_ack(send: &mut SendStream, source: u32, chunks: u64) -> Result<()> {
    let mut frame = [0u8; 12];
    frame[..4].copy_from_slice(&source.to_be_bytes());
    frame[4..].copy_from_slice(&chunks.to_be_bytes());
    send.write_all(&frame).await?;
    Ok(())
}

async fn receive(conn: &Connection, receiver: Arc<dyn ChunkReceiver>) -> Result<()> {
    let peer = conn.remote_id();
    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| anyhow!("accept_bi: {e}"))?;

    let hello: Hello = read_json(&mut recv).await?;
    let id: Arc<str> = hello.recording_id.as_str().into();
    let participant = hello.participant.clone();
    let r = receiver.clone();
    match blocking(move || r.hello(peer, &hello)).await {
        Ok(held) => write_json(&mut send, &HelloReply::Resume(held)).await?,
        Err(e) => {
            write_json(&mut send, &HelloReply::Rejected(format!("{e:#}"))).await?;
            send.finish().ok();
            let _ = send.stopped().await;
            return Err(e.context("rejected"));
        }
    }

    let progress = async {
        if let Ok(mut recv) = conn.accept_uni().await {
            while let Ok(so_far) = read_json(&mut recv).await {
                receiver.recorded(peer, &id, so_far);
            }
        }
        std::future::pending().await
    };
    let chunks = receive_chunks(peer, &participant, id.clone(), &receiver, send, recv);
    tokio::select! {
        done = chunks => done,
        never = progress => never,
    }
}

async fn receive_chunks(
    peer: EndpointId,
    participant: &str,
    id: Arc<str>,
    receiver: &Arc<dyn ChunkReceiver>,
    mut send: SendStream,
    mut recv: RecvStream,
) -> Result<()> {
    loop {
        let mut tag = [0u8; 1];
        recv.read_exact(&mut tag).await?;
        match tag[0] {
            FRAME_CHUNK => {
                let chunk = read_chunk(&mut recv, participant).await?;
                let source = chunk.track_id.source;
                let (r, id) = (receiver.clone(), id.clone());
                let held = blocking(move || {
                    if !chunk.verify() {
                        return Err(anyhow!(
                            "chunk {} of {} failed verification",
                            chunk.meta.seq,
                            chunk.track_id
                        ));
                    }
                    r.chunk(peer, &id, &chunk)
                })
                .await?;
                write_ack(&mut send, source, held).await?;
            }
            FRAME_END => {
                let totals: ChunkCounts = read_json(&mut recv).await?;
                let (r, id) = (receiver.clone(), id.clone());
                blocking(move || r.end(peer, &id, &totals)).await?;
                write_ack(&mut send, ACK_COMPLETE, 0).await?;
                send.finish().map_err(|e| anyhow!("finish: {e}"))?;
                // Let the guest read it before the connection drops.
                let _ = send.stopped().await;
                return Ok(());
            }
            other => return Err(anyhow!("unknown frame {other}")),
        }
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| anyhow!("receiver panicked: {e}"))?
}

async fn read_chunk(recv: &mut RecvStream, participant: &str) -> Result<Chunk> {
    let source = read_u32(recv).await?;
    let seq = read_u64(recv).await?;
    let mut hash = [0u8; 32];
    recv.read_exact(&mut hash).await?;
    let bytes = read_bounded(recv, MAX_CHUNK_LEN).await?;
    Ok(Chunk {
        track_id: TrackId::new(participant, source),
        meta: ChunkMeta {
            seq,
            hash: blake3::Hash::from(hash).to_hex().to_string(),
            len: bytes.len() as u32,
        },
        bytes,
    })
}

async fn write_json<T: Serialize>(send: &mut SendStream, value: &T) -> Result<()> {
    let json = serde_json::to_vec(value)?;
    send.write_all(&(json.len() as u32).to_be_bytes()).await?;
    send.write_all(&json).await?;
    Ok(())
}

async fn read_json<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T> {
    Ok(serde_json::from_slice(
        &read_bounded(recv, MAX_CONTROL_LEN).await?,
    )?)
}

/// Read a length-prefixed frame, refusing absurd lengths before allocating.
async fn read_bounded(recv: &mut RecvStream, max: usize) -> Result<Vec<u8>> {
    let len = read_u32(recv).await? as usize;
    if len > max {
        return Err(anyhow!("peer sent a {len}-byte frame; the limit is {max}"));
    }
    let mut bytes = vec![0u8; len];
    recv.read_exact(&mut bytes).await?;
    Ok(bytes)
}

async fn read_u32(recv: &mut RecvStream) -> Result<u32> {
    let mut buf = [0u8; 4];
    recv.read_exact(&mut buf).await?;
    Ok(u32::from_be_bytes(buf))
}

async fn read_u64(recv: &mut RecvStream) -> Result<u64> {
    let mut buf = [0u8; 8];
    recv.read_exact(&mut buf).await?;
    Ok(u64::from_be_bytes(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::Chunker;
    use std::sync::Mutex;

    /// Holds one track in memory, in order.
    #[derive(Default)]
    struct Memory(Mutex<Vec<Chunk>>);

    impl ChunkReceiver for Memory {
        fn hello(&self, _: EndpointId, hello: &Hello) -> Result<ChunkCounts> {
            if hello.recording_id == "forbidden" {
                return Err(anyhow!("not welcome"));
            }
            Ok([(0, self.0.lock().unwrap().len() as u64)].into())
        }
        fn chunk(&self, _: EndpointId, _: &str, chunk: &Chunk) -> Result<u64> {
            let mut held = self.0.lock().unwrap();
            assert_eq!(chunk.meta.seq, held.len() as u64);
            held.push(chunk.clone());
            Ok(held.len() as u64)
        }
        fn end(&self, _: EndpointId, _: &str, totals: &ChunkCounts) -> Result<()> {
            let held = self.0.lock().unwrap().len() as u64;
            (totals[&0] == held)
                .then_some(())
                .ok_or_else(|| anyhow!("incomplete"))
        }
    }

    fn hello(id: &str) -> Hello {
        Hello {
            recording_id: id.into(),
            participant: "alice".into(),
            started_at_ms: 0,
            tracks: vec![],
            pass: None,
        }
    }

    fn chunks(bytes: &[u8]) -> Vec<Chunk> {
        let mut c = Chunker::with_chunk_size(TrackId::new("alice", 0), 256);
        let mut out = c.push(bytes);
        out.extend(c.finish());
        out
    }

    #[tokio::test]
    async fn a_second_connection_continues_where_the_first_stopped() {
        let host = BlobNode::bind_local().await.unwrap();
        let guest = BlobNode::bind_local().await.unwrap();
        let memory = Arc::new(Memory::default());
        host.serve(memory.clone());
        let addr = host.addr().await.unwrap();
        let input: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
        let all = chunks(&input);

        let (mut tx, mut acks, held) = guest.open_upload(addr.clone(), &hello("r")).await.unwrap();
        assert_eq!(held[&0], 0);
        for (i, c) in all[..5].iter().enumerate() {
            tx.send_chunk(c).await.unwrap();
            let chunks = i as u64 + 1;
            assert_eq!(acks.next().await.unwrap(), Ack::Held { source: 0, chunks });
        }
        drop((tx, acks)); // connection lost, no END

        let (mut tx, mut acks, held) = guest.open_upload(addr, &hello("r")).await.unwrap();
        assert_eq!(held[&0], 5);
        for c in &all[5..] {
            tx.send_chunk(c).await.unwrap();
        }
        tx.end(&[(0, all.len() as u64)].into()).await.unwrap();
        while acks.next().await.unwrap() != Ack::Complete {}

        let got: Vec<u8> = memory
            .0
            .lock()
            .unwrap()
            .iter()
            .flat_map(|c| c.bytes.clone())
            .collect();
        assert_eq!(got, input);
    }

    #[tokio::test]
    async fn corrupt_chunks_never_reach_the_receiver() {
        let host = BlobNode::bind_local().await.unwrap();
        let guest = BlobNode::bind_local().await.unwrap();
        let memory = Arc::new(Memory::default());
        host.serve(memory.clone());
        let addr = host.addr().await.unwrap();
        let (mut tx, mut acks, _) = guest.open_upload(addr, &hello("r")).await.unwrap();
        let mut bad = chunks(&[1, 2, 3]).remove(0);
        bad.bytes[0] ^= 0xFF;
        tx.send_chunk(&bad).await.unwrap();
        assert!(acks.next().await.is_err());
        assert!(memory.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejection_is_reported_as_permanent() {
        let host = BlobNode::bind_local().await.unwrap();
        let guest = BlobNode::bind_local().await.unwrap();
        host.serve(Arc::new(Memory::default()));
        let addr = host.addr().await.unwrap();
        match guest.open_upload(addr, &hello("forbidden")).await {
            Err(UploadError::Rejected(why)) => assert_eq!(why, "not welcome"),
            Err(e) => panic!("{e:?}"),
            Ok(_) => panic!("accepted"),
        }
    }
}
