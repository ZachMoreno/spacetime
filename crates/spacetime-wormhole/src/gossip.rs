//! Shared gossip endpoint for the ephemeral-awareness transports.
//!
//! Both [`Presence`](crate::presence) and [`Sync`](crate::sync) ride an
//! iroh-gossip mesh: peers subscribe to a topic and messages flood the mesh.
//! This wraps the boilerplate — an iroh endpoint that speaks the gossip ALPN, a
//! [`Gossip`] instance, and a [`Router`] to dispatch inbound gossip
//! connections — behind a small handle.
//!
//! A session's topic is derived from its session code, so everyone who has the
//! code lands on the same mesh; the host's endpoint id is the bootstrap peer,
//! and n0 discovery resolves its address.

use anyhow::{Result, anyhow};
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId};
use iroh_gossip::api::GossipTopic;
use iroh_gossip::net::{GOSSIP_ALPN, Gossip};
use iroh_gossip::proto::TopicId;

/// Derive the gossip topic for a session from its session code, so all
/// participants that share the code share the mesh.
pub fn topic_for(session_code: &str) -> TopicId {
    TopicId::from_bytes(*blake3::hash(session_code.as_bytes()).as_bytes())
}

/// An iroh endpoint wired for gossip.
#[derive(Debug, Clone)]
pub struct GossipNode {
    endpoint: Endpoint,
    gossip: Gossip,
    _router: Router,
}

impl GossipNode {
    /// Bind a production gossip node (n0 relay + discovery).
    pub async fn bind() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::N0)
            .alpns(vec![GOSSIP_ALPN.to_vec()])
            .bind()
            .await
            .map_err(|e| anyhow!("bind gossip endpoint: {e}"))?;
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let router = Router::builder(endpoint.clone())
            .accept(GOSSIP_ALPN, gossip.clone())
            .spawn();
        Ok(Self {
            endpoint,
            gossip,
            _router: router,
        })
    }

    /// This node's identity — the bootstrap id peers use to reach it.
    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// Wait until online and return a dialable address (relay + direct).
    pub async fn addr(&self) -> EndpointAddr {
        self.endpoint.online().await;
        self.endpoint.addr()
    }

    /// Subscribe to a topic, bootstrapping from the given peer ids.
    pub async fn subscribe(
        &self,
        topic: TopicId,
        bootstrap: Vec<EndpointId>,
    ) -> Result<GossipTopic> {
        self.gossip
            .subscribe(topic, bootstrap)
            .await
            .map_err(|e| anyhow!("gossip subscribe: {e}"))
    }
}
