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

/// A capture device a participant currently has active.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// "audio" or "video".
    pub kind: String,
    /// Human-readable device name, e.g. "MacBook Pro Microphone".
    pub name: String,
}

/// How far along a participant's upload of their tracks to the host is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferProgress {
    pub sent_bytes: u64,
    pub total_bytes: u64,
}

impl TransferProgress {
    /// Fraction transferred, 0.0..=1.0 (1.0 when nothing is pending).
    pub fn fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            1.0
        } else {
            (self.sent_bytes as f64 / self.total_bytes as f64).min(1.0) as f32
        }
    }

    pub fn is_complete(&self) -> bool {
        self.sent_bytes >= self.total_bytes
    }
}

/// A coarse view of a participant's connection quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkQuality {
    /// Round-trip time to the host, milliseconds.
    pub rtt_ms: u32,
    /// True if traffic is going through a relay rather than a direct path.
    pub relayed: bool,
}

impl LinkQuality {
    /// A 0–3 strength bucket for a signal-bars UI (3 = best).
    pub fn bars(&self) -> u8 {
        match (self.rtt_ms, self.relayed) {
            (0..=80, false) => 3,
            (0..=160, false) => 2,
            (0..=160, true) => 2,
            (161..=400, _) => 1,
            _ => 0,
        }
    }
}

/// A participant's live, ephemeral state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresenceState {
    /// The participant's endpoint id: unique, unlike names.
    pub identity: String,
    #[serde(default)]
    pub name: String,
    /// Input level, 0.0..=1.0, for a live mic meter.
    pub mic_level: f32,
    pub is_recording: bool,
    /// Capture devices this participant currently has active (equipment
    /// visibility — the host can see what everyone is using).
    #[serde(default)]
    pub devices: Vec<DeviceInfo>,
    /// Upload progress of this participant's tracks to the host, if transferring.
    #[serde(default)]
    pub transfer: Option<TransferProgress>,
    /// Connection quality to the host, if known.
    #[serde(default)]
    pub link: Option<LinkQuality>,
    /// Muted on the call. Recording is unaffected.
    #[serde(default)]
    pub muted: bool,
    /// Sending video to the call.
    #[serde(default)]
    pub camera_on: bool,
}

impl PresenceState {
    pub fn new(identity: impl Into<String>) -> Self {
        Self {
            identity: identity.into(),
            name: String::new(),
            mic_level: 0.0,
            is_recording: false,
            devices: Vec::new(),
            transfer: None,
            link: None,
            muted: false,
            camera_on: false,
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
        let mut s = PresenceState::new(id);
        s.is_recording = rec;
        s
    }

    #[test]
    fn transfer_progress_fraction_and_completion() {
        let p = TransferProgress {
            sent_bytes: 50,
            total_bytes: 100,
        };
        assert!((p.fraction() - 0.5).abs() < 1e-6);
        assert!(!p.is_complete());
        let done = TransferProgress {
            sent_bytes: 100,
            total_bytes: 100,
        };
        assert!(done.is_complete());
        assert_eq!(done.fraction(), 1.0);
        // Empty transfer is trivially complete.
        let empty = TransferProgress {
            sent_bytes: 0,
            total_bytes: 0,
        };
        assert!(empty.is_complete());
        assert_eq!(empty.fraction(), 1.0);
    }

    #[test]
    fn link_quality_bars() {
        assert_eq!(
            LinkQuality {
                rtt_ms: 30,
                relayed: false
            }
            .bars(),
            3
        );
        assert_eq!(
            LinkQuality {
                rtt_ms: 120,
                relayed: false
            }
            .bars(),
            2
        );
        assert_eq!(
            LinkQuality {
                rtt_ms: 300,
                relayed: true
            }
            .bars(),
            1
        );
        assert_eq!(
            LinkQuality {
                rtt_ms: 900,
                relayed: true
            }
            .bars(),
            0
        );
    }

    #[test]
    fn richer_state_change_is_detected() {
        let mut t = PresenceTracker::new(3000);
        let mut s = state("alice", true);
        assert!(t.observe(s.clone(), 0));
        // Transfer progress changing counts as a change worth reporting.
        s.transfer = Some(TransferProgress {
            sent_bytes: 10,
            total_bytes: 100,
        });
        assert!(t.observe(s.clone(), 100));
        // Same again is a keep-alive.
        assert!(!t.observe(s, 200));
    }

    #[test]
    fn new_peer_and_change_are_reported_keepalive_is_not() {
        let mut t = PresenceTracker::new(3000);
        assert!(t.observe(state("alice", false), 0)); // new
        assert!(!t.observe(state("alice", false), 1000)); // identical keep-alive
        assert!(t.observe(state("alice", true), 2000)); // changed (started recording)
        assert_eq!(t.len(), 1);
        assert!(t.get("alice").unwrap().is_recording);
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
