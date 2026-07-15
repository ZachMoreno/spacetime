//! Progressive, content-addressed chunk transfer over iroh QUIC.
//!
//! This is Wormhole's **Blobs** responsibility: move recording chunks from a
//! guest to the host *while recording is still happening*. Each finalized
//! [`Chunk`] is framed and streamed the instant it exists, so the host's copy
//! trails the guest's by at most one chunk instead of waiting for a
//! stop-and-upload at the end.
//!
//! The protocol is deliberately small and rides one QUIC bi-directional stream
//! per track transfer:
//!
//! ```text
//! guest -> host, repeated per chunk:
//!   u32  participant length      u32  source index
//!   u64  seq                     [32] blake3 hash (raw)
//!   u32  payload length          [..] payload bytes
//! guest finishes the send stream (clean EOF)
//! host -> guest: one ACK byte once every chunk is received and verified
//! ```
//!
//! Every chunk is verified against its advertised BLAKE3 hash on arrival, so the
//! transfer is **content-addressed** and a corrupt or truncated frame is caught
//! at the door rather than surfacing as a broken file later. Because the host
//! side is expected to persist by hash (see [`spacetime_storage::ChunkStore`]),
//! re-sending an already-seen chunk is **idempotent**.
//!
//! Two reachability modes:
//! - [`BlobNode::bind`] — production: the n0 discovery + relay preset, so peers
//!   hole-punch (or fall back to relay) across the open internet. The address
//!   handed to a guest carries the relay URL, so it works from anywhere.
//! - [`BlobNode::bind_local`] — relays disabled, direct loopback/LAN addressing.
//!   Hermetic and offline, so tests and CI never touch the network.

use anyhow::{Context, Result, anyhow};
use iroh::endpoint::presets;
use iroh::endpoint::{RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use spacetime_core::Chunk;
use spacetime_core::manifest::{ChunkMeta, TrackId};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

/// ALPN identifying the Spacetime blob-transfer protocol.
pub const BLOB_ALPN: &[u8] = b"spacetime/blobs/0";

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

    /// Start serving incoming chunk streams. `handler` is invoked once per
    /// verified chunk, in arrival order within a track. The returned task runs
    /// until the endpoint closes; abort it to stop early.
    pub fn serve<F>(&self, handler: F) -> tokio::task::JoinHandle<()>
    where
        F: Fn(Chunk) + Send + Sync + 'static,
    {
        let endpoint = self.endpoint.clone();
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let handler = handler.clone();
                tokio::spawn(async move {
                    if let Err(e) = recv_connection(incoming, handler).await {
                        log::warn!("blob connection ended with error: {e:#}");
                    }
                });
            }
        })
    }

    /// Open a sender to `host` for streaming chunks progressively.
    pub async fn sender(&self, host: EndpointAddr) -> Result<ChunkSink> {
        let conn = self
            .endpoint
            .connect(host, BLOB_ALPN)
            .await
            .map_err(|e| anyhow!("connect: {e}"))?;
        let (send, recv) = conn.open_bi().await.map_err(|e| anyhow!("open_bi: {e}"))?;
        Ok(ChunkSink {
            _conn: conn,
            send,
            recv,
        })
    }

    /// Close the endpoint, terminating any in-flight transfers.
    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

/// A guest-side handle that streams chunks to a host over one QUIC stream.
pub struct ChunkSink {
    // Held so the connection outlives the streams.
    _conn: iroh::endpoint::Connection,
    send: SendStream,
    recv: RecvStream,
}

impl ChunkSink {
    /// Frame and send a single chunk. Returns once the bytes are handed to the
    /// transport (QUIC handles reliability/ordering).
    pub async fn send_chunk(&mut self, chunk: &Chunk) -> Result<()> {
        let participant = chunk.track_id.participant.as_bytes();
        self.send
            .write_all(&(participant.len() as u32).to_be_bytes())
            .await?;
        self.send.write_all(participant).await?;
        self.send
            .write_all(&chunk.track_id.source.to_be_bytes())
            .await?;
        self.send.write_all(&chunk.meta.seq.to_be_bytes()).await?;
        let hash = blake3::Hash::from_hex(&chunk.meta.hash)
            .map_err(|e| anyhow!("bad chunk hash hex: {e}"))?;
        self.send.write_all(hash.as_bytes()).await?;
        self.send
            .write_all(&(chunk.bytes.len() as u32).to_be_bytes())
            .await?;
        self.send.write_all(&chunk.bytes).await?;
        Ok(())
    }

    /// Finish the stream and wait for the host's ACK, guaranteeing every chunk
    /// was received and verified before returning.
    pub async fn finish(mut self) -> Result<()> {
        self.send.finish().map_err(|e| anyhow!("finish: {e}"))?;
        let mut ack = [0u8; 1];
        self.recv
            .read_exact(&mut ack)
            .await
            .map_err(|e| anyhow!("awaiting ack: {e}"))?;
        if ack[0] != ACK {
            return Err(anyhow!("unexpected ack byte {}", ack[0]));
        }
        Ok(())
    }
}

const ACK: u8 = 1;

async fn recv_connection<F>(incoming: iroh::endpoint::Incoming, handler: Arc<F>) -> Result<()>
where
    F: Fn(Chunk) + Send + Sync + 'static,
{
    let conn = incoming
        .await
        .map_err(|e| anyhow!("accept connection: {e}"))?;
    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| anyhow!("accept_bi: {e}"))?;

    while let Some(chunk) = read_chunk(&mut recv).await? {
        if !chunk.verify() {
            return Err(anyhow!(
                "chunk {} for {} failed verification",
                chunk.meta.seq,
                chunk.track_id
            ));
        }
        handler(chunk);
    }

    // Signal the sender that everything arrived and verified.
    send.write_all(&[ACK]).await?;
    send.finish().map_err(|e| anyhow!("finish ack: {e}"))?;
    // Give the peer a chance to read the ACK before the connection drops.
    let _ = send.stopped().await;
    Ok(())
}

/// Read one framed chunk, or `None` at a clean end-of-stream.
async fn read_chunk(recv: &mut RecvStream) -> Result<Option<Chunk>> {
    let participant_len = match read_u32_or_eof(recv).await? {
        Some(n) => n as usize,
        None => return Ok(None),
    };
    let mut participant = vec![0u8; participant_len];
    recv.read_exact(&mut participant).await?;
    let participant =
        String::from_utf8(participant).map_err(|e| anyhow!("participant not utf8: {e}"))?;

    let source = read_u32(recv).await?;
    let seq = read_u64(recv).await?;

    let mut hash_raw = [0u8; 32];
    recv.read_exact(&mut hash_raw).await?;
    let hash = blake3::Hash::from(hash_raw).to_hex().to_string();

    let len = read_u32(recv).await? as usize;
    let mut bytes = vec![0u8; len];
    recv.read_exact(&mut bytes).await?;

    Ok(Some(Chunk {
        track_id: TrackId::new(participant, source),
        meta: ChunkMeta {
            seq,
            hash,
            len: len as u32,
        },
        bytes,
    }))
}

/// Read a big-endian u32, or `None` if the stream ends cleanly at the boundary.
async fn read_u32_or_eof(recv: &mut RecvStream) -> Result<Option<u32>> {
    let mut buf = [0u8; 4];
    let mut filled = 0;
    while filled < buf.len() {
        // iroh/quinn RecvStream::read yields None at end of stream.
        match recv.read(&mut buf[filled..]).await? {
            None => {
                if filled == 0 {
                    return Ok(None);
                }
                return Err(anyhow!("stream ended mid-frame"));
            }
            Some(n) => filled += n,
        }
    }
    Ok(Some(u32::from_be_bytes(buf)))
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

    fn make_chunks(participant: &str, bytes: &[u8], size: usize) -> Vec<Chunk> {
        let mut c = Chunker::with_chunk_size(TrackId::new(participant, 0), size);
        let mut out = c.push(bytes);
        out.extend(c.finish());
        out
    }

    #[tokio::test]
    async fn loopback_transfer_reassembles_exactly() {
        let host = BlobNode::bind_local().await.unwrap();
        let guest = BlobNode::bind_local().await.unwrap();

        let received: Arc<Mutex<Vec<Chunk>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = received.clone();
        let _server = host.serve(move |chunk| sink.lock().unwrap().push(chunk));

        let host_addr = host.addr().await.unwrap();
        let input: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
        let chunks = make_chunks("alice", &input, 256);

        let mut sender = guest.sender(host_addr).await.unwrap();
        for c in &chunks {
            sender.send_chunk(c).await.unwrap();
        }
        sender.finish().await.unwrap();

        let mut got = received.lock().unwrap().clone();
        got.sort_by_key(|c| c.meta.seq);
        assert_eq!(got.len(), chunks.len());
        let mut reassembled = Vec::new();
        for (i, c) in got.iter().enumerate() {
            assert_eq!(c.meta.seq, i as u64);
            assert!(c.verify());
            assert_eq!(c.track_id, TrackId::new("alice", 0));
            reassembled.extend_from_slice(&c.bytes);
        }
        assert_eq!(reassembled, input);
    }

    #[tokio::test]
    async fn empty_transfer_still_acks() {
        let host = BlobNode::bind_local().await.unwrap();
        let guest = BlobNode::bind_local().await.unwrap();
        let _server = host.serve(move |_chunk| {});
        let host_addr = host.addr().await.unwrap();
        let sender = guest.sender(host_addr).await.unwrap();
        // No chunks; finish must still complete the handshake.
        sender.finish().await.unwrap();
    }
}
