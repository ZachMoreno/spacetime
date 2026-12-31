//! Wormhole: the connection layer between session participants.
//!
//! Everything runs peer to peer over iroh. [`node`] gives each participant one
//! endpoint, and the protocols on it are:
//! - **Call** — live voice, video and presence, in [`call`].
//! - **Blobs** — content-verified recording transfer, in [`blobs`].
//!
//! [`gossip`], [`sync`] and [`rpc`] are standalone building blocks the app
//! doesn't currently use: the call's own connections carry its presence.

pub mod blobs;
pub mod call;
pub mod gossip;
pub mod node;
pub mod presence;
pub mod rpc;
pub mod servers;
pub mod sync;
pub use blobs::{
    Ack, AckReader, BLOB_ALPN, BlobNode, BlobReceiver, ChunkCounts, ChunkReceiver, ChunkSender,
    Hello, MAX_CHUNK_LEN, ProgressSender, Recorded, UploadError,
};
pub use call::{
    Call, CallEvent, CallSink, ChatItem, Knock, PeerLink, VideoFrame, Vouch, clean_name,
};
pub use gossip::{GossipNode, topic_for};
pub use iroh::{Endpoint, EndpointAddr, EndpointId};
pub use node::{Node, NodeConfig, bind_endpoint, bind_endpoint_as, bind_relayed, dialable};
pub use presence::{
    DeviceInfo, LinkQuality, Presence, PresenceConfig, PresenceEvent, PresenceState,
    PresenceTracker, TransferProgress,
};
pub use rpc::{Prompt, PromptResponse, RpcNode};
pub use servers::Servers;
pub use sync::SyncDoc;
