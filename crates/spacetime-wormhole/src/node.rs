//! One participant's presence on the network.
//!
//! Every protocol shares a single iroh endpoint, told apart by ALPN. That gives
//! each participant one identity, so the host's id alone (the session code) is
//! enough to reach both its call and its upload receiver. Each
//! protocol still gets its own connections and congestion control: bulk
//! transfer and speech never share a pipe.

use crate::blobs::{BLOB_ALPN, BlobReceiver};
use crate::call::{CALL_ALPN, Call, CallSink};
use anyhow::{Context, Result, anyhow};
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

/// How long to wait for a relay before carrying on with direct paths only.
const ONLINE_TIMEOUT: Duration = Duration::from_secs(15);

/// Bind an endpoint that is reachable from anywhere (n0 relay + discovery), or
/// with `local` only from this machine, for tests.
pub async fn bind_endpoint(local: bool) -> Result<Endpoint> {
    let builder = if local {
        Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
    } else {
        Endpoint::builder(presets::N0)
    };
    builder
        .bind()
        .await
        .map_err(|e| anyhow!("bind endpoint: {e}"))
}

/// What a participant does with what others send it.
pub struct NodeConfig {
    /// Name shown to others.
    pub name: String,
    pub on_call: CallSink,
    /// Receives recordings. Only hosts have one, and only hosts take calls from
    /// people they weren't introduced to.
    pub recordings: Option<BlobReceiver>,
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
            cfg.on_call,
        );
        let mut router = Router::builder(endpoint.clone()).accept(CALL_ALPN, call.clone());
        if let Some(recordings) = cfg.recordings {
            router = router.accept(BLOB_ALPN, recordings);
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
        if self.local {
            let port = self
                .endpoint
                .bound_sockets()
                .first()
                .map(|s| s.port())
                .context("endpoint has no bound socket")?;
            let sock = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port);
            return Ok(EndpointAddr::new(self.id()).with_ip_addr(sock));
        }
        tokio::time::timeout(ONLINE_TIMEOUT, self.endpoint.online())
            .await
            .context("can't reach the network")?;
        Ok(self.endpoint.addr())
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
