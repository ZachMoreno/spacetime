//! Wormhole: the connection layer between session participants.
//!
//! Two of Wormhole's responsibilities live here today:
//! - **MediaTransport** ("the call") — [`RoomManager`], backed by LiveKit. Gated
//!   behind the default `livekit` feature.
//! - **Blobs** — content-addressed recording chunk transfer over iroh, in
//!   [`blobs`]. Always available, so it builds and tests without the heavy
//!   webrtc-sys prebuilt that LiveKit pulls in.

pub mod blobs;
pub mod gossip;
pub mod presence;
pub mod rpc;
pub mod sync;
pub use blobs::{BLOB_ALPN, BlobNode, ChunkSink};
pub use gossip::{GossipNode, topic_for};
pub use presence::{
    DeviceInfo, LinkQuality, Presence, PresenceConfig, PresenceEvent, PresenceState,
    PresenceTracker, TransferProgress,
};
pub use rpc::{Prompt, PromptResponse, RpcNode};
pub use sync::SyncDoc;

use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg(feature = "livekit")]
mod room;
#[cfg(feature = "livekit")]
pub use room::RoomManager;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct ParticipantInfo {
    pub identity: String,
    pub name: String,
    pub is_local: bool,
}

#[derive(Clone, Serialize, Debug)]
#[serde(tag = "type", content = "data")]
pub enum SpacetimeEvent {
    Connected { local_identity: String },
    ConnectionFailed(String),
    Disconnected,
    ParticipantJoined(ParticipantInfo),
    ParticipantLeft(String),
}

pub type EventSink = Arc<dyn Fn(SpacetimeEvent) + Send + Sync>;
