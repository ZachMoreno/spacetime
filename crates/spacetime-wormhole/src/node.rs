//! One participant's presence on the network.
//!
//! Every protocol shares a single iroh endpoint, told apart by ALPN. That gives
//! each participant one identity, so the host's id alone (the session code) is
//! enough to reach both its call and its upload receiver. Each
//! protocol still gets its own connections and congestion control: bulk
//! transfer and speech never share a pipe.

use crate::blobs::{BLOB_ALPN, BlobReceiver, ChunkCounts, ChunkReceiver, Hello, Recorded};
use crate::call::{CALL_ALPN, Call, CallSink, Vouch};
use crate::servers;
use anyhow::{Context, Result, anyhow, ensure};
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use spacetime_core::Chunk;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// How long to wait for a relay before carrying on with direct paths only.
const ONLINE_TIMEOUT: Duration = Duration::from_secs(15);

/// Bind an endpoint that is reachable from anywhere, or
/// with `local` only from this machine, for tests.
pub async fn bind_endpoint(local: bool) -> Result<Endpoint> {
    bind_endpoint_as(SecretKey::generate(), Vec::new(), local).await
}

/// [`bind_endpoint`], reachable under a key of your choosing. `alpns` are the
/// protocols to answer, for an endpoint without a [`Router`].
pub async fn bind_endpoint_as(
    key: SecretKey,
    alpns: Vec<Vec<u8>>,
    local: bool,
) -> Result<Endpoint> {
    let builder = if local {
        Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
    } else {
        servers::builder()
    };
    builder
        .secret_key(key)
        .alpns(alpns)
        .bind()
        .await
        .map_err(|e| anyhow!("bind endpoint: {e}"))
}

/// An endpoint that only ever talks through a relay, for small things said to
/// devices that mustn't learn each other's network address by it. With `local`,
/// it has no relay and only reaches this machine.
pub async fn bind_relayed(key: SecretKey, alpns: Vec<Vec<u8>>, local: bool) -> Result<Endpoint> {
    if local {
        return bind_endpoint_as(key, alpns, true).await;
    }
    servers::builder()
        .clear_ip_transports()
        .secret_key(key)
        .alpns(alpns)
        .bind()
        .await
        .map_err(|e| anyhow!("bind endpoint: {e}"))
}

/// An address others can dial. Waits for a relay if there is one to be had.
pub async fn dialable(endpoint: &Endpoint, local: bool) -> Result<EndpointAddr> {
    if local {
        let port = endpoint
            .bound_sockets()
            .first()
            .map(|s| s.port())
            .context("endpoint has no bound socket")?;
        let sock = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
        return Ok(EndpointAddr::new(endpoint.id()).with_ip_addr(sock));
    }
    tokio::time::timeout(ONLINE_TIMEOUT, endpoint.online())
        .await
        .context("can't reach the network")?;
    Ok(endpoint.addr())
}

/// What a participant does with what others send it.
pub struct NodeConfig {
    /// Name shown to others.
    pub name: String,
    pub on_call: CallSink,
    /// Receives recordings, from people who were let in. Only hosts have one, and
    /// only hosts can be knocked on.
    pub recordings: Option<BlobReceiver>,
    /// Lets us and a friend recognize each other when one knocks on the other.
    pub friends: Option<Arc<dyn Vouch>>,
}

/// Recordings from people who were let in, and nobody else's.
struct Guarded {
    call: Call,
    inner: Arc<dyn ChunkReceiver>,
}

impl ChunkReceiver for Guarded {
    // Nothing else is of any use without this first.
    fn hello(&self, peer: EndpointId, hello: &Hello) -> Result<ChunkCounts> {
        ensure!(
            self.call.may_send(hello.pass.as_deref()),
            "the host hasn't let you in"
        );
        self.inner.hello(peer, hello)
    }

    fn chunk(&self, peer: EndpointId, recording_id: &str, chunk: &Chunk) -> Result<u64> {
        self.inner.chunk(peer, recording_id, chunk)
    }

    fn end(&self, peer: EndpointId, recording_id: &str, totals: &ChunkCounts) -> Result<()> {
        self.inner.end(peer, recording_id, totals)
    }

    fn recorded(&self, peer: EndpointId, recording_id: &str, so_far: Recorded) {
        self.inner.recorded(peer, recording_id, so_far);
    }
}

/// A participant, reachable on every protocol the session uses.
///
/// Call [`close`](Self::close) when done; merely dropping it looks to everyone
/// else like a crash.
#[derive(Debug)]
pub struct Node {
    endpoint: Endpoint,
    router: Router,
    call: Call,
    local: bool,
}

impl Node {
    pub fn spawn(endpoint: Endpoint, local: bool, cfg: NodeConfig) -> Self {
        let call = Call::new(
            endpoint.clone(),
            cfg.name,
            cfg.recordings.is_some(),
            cfg.friends,
            cfg.on_call,
        );
        let mut router = Router::builder(endpoint.clone()).accept(CALL_ALPN, call.clone());
        if let Some(BlobReceiver(inner)) = cfg.recordings {
            let call = call.clone();
            router = router.accept(BLOB_ALPN, BlobReceiver(Arc::new(Guarded { call, inner })));
        }
        Self {
            router: router.spawn(),
            endpoint,
            call,
            local,
        }
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// An address others can dial. Waits for a relay if there is one to be had.
    pub async fn addr(&self) -> Result<EndpointAddr> {
        dialable(&self.endpoint, self.local).await
    }

    pub fn call(&self) -> &Call {
        &self.call
    }

    /// Say goodbye and close every connection.
    pub async fn close(&self) {
        self.call.hang_up();
        if let Err(e) = self.router.shutdown().await {
            log::warn!("shutting down: {e}");
        }
        self.endpoint.close().await;
    }
}
