//! Presence: ephemeral, never-persisted awareness of who's in the session.
//!
//! Each participant broadcasts a small heartbeat over the gossip mesh carrying
//! its live state — online, mic level, "is recording". Peers track the latest
//! state per participant and expire anyone whose heartbeat stops (a timeout,
//! not an explicit leave), which is what makes presence robust to crashes and
//! dropped connections.
//!
//! The bug-prone part — the last-seen/timeout/change bookkeeping — lives in the
//! pure [`PresenceTracker`], which is unit-tested with a virtual clock. The
//! gossip wiring around it is a thin transport layer.

use crate::gossip::GossipNode;
use anyhow::Result;
use iroh_gossip::api::Event;
use iroh_gossip::proto::TopicId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, mpsc};

/// A participant's live, ephemeral state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresenceState {
    pub identity: String,
    /// Input level, 0.0..=1.0, for a live mic meter.
    pub mic_level: f32,
    pub is_recording: bool,
}

impl PresenceState {
    pub fn new(identity: impl Into<String>) -> Self {
        Self {
            identity: identity.into(),
            mic_level: 0.0,
            is_recording: false,
        }
    }
}

/// What changed on the mesh.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "data")]
pub enum PresenceEvent {
    /// A peer appeared or updated its state.
    Updated(PresenceState),
    /// A peer's heartbeat stopped; it's considered gone.
    Left(String),
}

struct Peer {
    state: PresenceState,
    last_seen_ms: u64,
}

/// Pure bookkeeping over peer heartbeats. No I/O, no clock of its own — the
/// caller passes a monotonic `now_ms`, which makes timeout behavior
/// deterministically testable.
pub struct PresenceTracker {
    timeout_ms: u64,
    peers: BTreeMap<String, Peer>,
}

impl PresenceTracker {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout_ms,
            peers: BTreeMap::new(),
        }
    }

    /// Record a heartbeat. Returns `true` if this is a new peer or its state
    /// changed (i.e. worth emitting an `Updated`), `false` if it's an identical
    /// keep-alive.
    pub fn observe(&mut self, state: PresenceState, now_ms: u64) -> bool {
        match self.peers.get_mut(&state.identity) {
            Some(peer) => {
                peer.last_seen_ms = now_ms;
                if peer.state == state {
                    false
                } else {
                    peer.state = state;
                    true
                }
            }
            None => {
                self.peers.insert(
                    state.identity.clone(),
                    Peer {
                        state,
                        last_seen_ms: now_ms,
                    },
                );
                true
            }
        }
    }

    /// Drop peers not heard from within the timeout. Returns their identities,
    /// in sorted order.
    pub fn expire(&mut self, now_ms: u64) -> Vec<String> {
        let cutoff = now_ms.saturating_sub(self.timeout_ms);
        let gone: Vec<String> = self
            .peers
            .iter()
            .filter(|(_, p)| p.last_seen_ms < cutoff)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            self.peers.remove(id);
        }
        gone
    }

    pub fn get(&self, identity: &str) -> Option<&PresenceState> {
        self.peers.get(identity).map(|p| &p.state)
    }

    pub fn peers(&self) -> impl Iterator<Item = &PresenceState> {
        self.peers.values().map(|p| &p.state)
    }

    pub fn len(&self) -> usize {
        self.peers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }
}

/// Tuning for the live service.
#[derive(Clone, Copy, Debug)]
pub struct PresenceConfig {
    pub heartbeat: Duration,
    pub timeout: Duration,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        // Beat ~2x per timeout so a single dropped heartbeat doesn't evict.
        Self {
            heartbeat: Duration::from_millis(1000),
            timeout: Duration::from_millis(3000),
        }
    }
}

/// Guards spawned tasks so they're aborted when the service is dropped.
struct AbortOnDrop(Vec<tokio::task::JoinHandle<()>>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        for h in &self.0 {
            h.abort();
        }
    }
}

/// The live presence service over a gossip topic.
pub struct Presence {
    sender: iroh_gossip::api::GossipSender,
    local: Arc<Mutex<PresenceState>>,
    _tasks: AbortOnDrop,
}

impl Presence {
    /// Join the presence mesh for `topic`, bootstrapping from `bootstrap` peer
    /// ids (typically the host). Returns the service and a stream of events.
    pub async fn join(
        node: &GossipNode,
        topic: TopicId,
        bootstrap: Vec<iroh::EndpointId>,
        initial: PresenceState,
        config: PresenceConfig,
    ) -> Result<(Self, mpsc::Receiver<PresenceEvent>)> {
        let gossip_topic = node.subscribe(topic, bootstrap).await?;
        let (sender, mut receiver) = gossip_topic.split();
        let local = Arc::new(Mutex::new(initial));
        let identity = local.lock().await.identity.clone();
        let (tx, rx) = mpsc::channel(64);
        let start = Instant::now();
        let now_ms = move || start.elapsed().as_millis() as u64;

        // Heartbeat: rebroadcast our current state on a fixed interval.
        let heartbeat = {
            let sender = sender.clone();
            let local = local.clone();
            let period = config.heartbeat;
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(period);
                loop {
                    ticker.tick().await;
                    let bytes = {
                        let state = local.lock().await;
                        serde_json::to_vec(&*state).expect("presence state serializes")
                    };
                    if sender.broadcast(bytes.into()).await.is_err() {
                        break;
                    }
                }
            })
        };

        // Receive peers' heartbeats and expire the silent ones.
        let timeout_ms = config.timeout.as_millis() as u64;
        let receive = {
            let tx = tx.clone();
            tokio::spawn(async move {
                use futures_lite::StreamExt;
                let mut tracker = PresenceTracker::new(timeout_ms);
                let mut expiry = tokio::time::interval(Duration::from_millis(500));
                loop {
                    tokio::select! {
                        _ = expiry.tick() => {
                            for id in tracker.expire(now_ms()) {
                                if tx.send(PresenceEvent::Left(id)).await.is_err() {
                                    return;
                                }
                            }
                        }
                        item = receiver.next() => match item {
                            Some(Ok(Event::Received(msg))) => {
                                if let Ok(state) =
                                    serde_json::from_slice::<PresenceState>(&msg.content)
                                {
                                    // Ignore our own echoed heartbeats.
                                    if state.identity != identity
                                        && tracker.observe(state.clone(), now_ms())
                                        && tx.send(PresenceEvent::Updated(state)).await.is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                            Some(Ok(_)) => {}
                            Some(Err(_)) | None => return,
                        }
                    }
                }
            })
        };

        Ok((
            Self {
                sender,
                local,
                _tasks: AbortOnDrop(vec![heartbeat, receive]),
            },
            rx,
        ))
    }

    /// Mutate local state and broadcast it immediately (in addition to the
    /// periodic heartbeat) — e.g. mic level ticks or a recording toggle.
    pub async fn update(&self, mutate: impl FnOnce(&mut PresenceState)) -> Result<()> {
        let bytes = {
            let mut state = self.local.lock().await;
            mutate(&mut state);
            serde_json::to_vec(&*state)?
        };
        self.sender.broadcast(bytes.into()).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: &str, rec: bool) -> PresenceState {
        PresenceState {
            identity: id.into(),
            mic_level: 0.0,
            is_recording: rec,
        }
    }

    #[test]
    fn new_peer_and_change_are_reported_keepalive_is_not() {
        let mut t = PresenceTracker::new(3000);
        assert!(t.observe(state("alice", false), 0)); // new
        assert!(!t.observe(state("alice", false), 1000)); // identical keep-alive
        assert!(t.observe(state("alice", true), 2000)); // changed (started recording)
        assert_eq!(t.len(), 1);
        assert_eq!(t.get("alice").unwrap().is_recording, true);
    }

    #[test]
    fn silent_peer_expires_after_timeout() {
        let mut t = PresenceTracker::new(3000);
        t.observe(state("alice", false), 0);
        t.observe(state("bob", false), 0);
        // At t=2000 both still fresh.
        assert!(t.expire(2000).is_empty());
        // Bob keeps beating; alice goes quiet.
        t.observe(state("bob", false), 3500);
        let gone = t.expire(4000); // alice last seen 0, cutoff 1000
        assert_eq!(gone, vec!["alice".to_string()]);
        assert_eq!(t.len(), 1);
        assert!(t.get("bob").is_some());
    }

    #[test]
    fn fresh_heartbeat_prevents_expiry() {
        let mut t = PresenceTracker::new(3000);
        t.observe(state("alice", false), 0);
        t.observe(state("alice", false), 2500); // refreshed
        assert!(t.expire(3000).is_empty()); // cutoff 0, last_seen 2500 -> kept
    }
}
