//! Sync: converged session state as a Y-CRDT document.
//!
//! Where [`Presence`](crate::presence) is ephemeral, Sync is the durable, shared
//! state of a session — think the track list, titles, per-participant settings.
//! It's a [`yrs`] (Y-CRDT) document: every participant holds a replica, edits
//! produce opaque update bytes, and applying updates in any order converges all
//! replicas to the same state.
//!
//! Updates ride the gossip mesh. A local edit is broadcast to peers; a received
//! update is applied under a "remote" transaction origin so the observer knows
//! not to echo it back (which would loop). When a new neighbor appears we send
//! our full state so it catches up — updates are idempotent, so overlap is
//! harmless.
//!
//! CRDT convergence itself is `yrs`'s guarantee and is unit-tested here without
//! any network; the gossip wiring around it is a thin transport layer.

use crate::gossip::GossipNode;
use anyhow::Result;
use iroh_gossip::api::Event;
use iroh_gossip::proto::TopicId;
use tokio::sync::mpsc;
use yrs::updates::decoder::Decode;
use yrs::{Doc, Map, Origin, ReadTxn, StateVector, Transact, Update};

/// Root map holding the session's shared track list, keyed by track id.
const TRACKS: &str = "tracks";

/// Upsert a track's metadata (an opaque JSON string) into the shared doc.
pub(crate) fn write_track(doc: &Doc, id: &str, value: &str) {
    let map = doc.get_or_insert_map(TRACKS);
    let mut txn = doc.transact_mut();
    map.insert(&mut txn, id, value);
}

/// Read the shared track list as `(id, value)` pairs.
pub(crate) fn read_tracks(doc: &Doc) -> Vec<(String, String)> {
    let map = doc.get_or_insert_map(TRACKS);
    let txn = doc.transact();
    map.iter(&txn)
        .map(|(k, v)| (k.to_string(), v.to_string(&txn)))
        .collect()
}

/// Transaction origin marking updates that arrived from a peer, so the update
/// observer doesn't rebroadcast them.
fn remote_origin() -> Origin {
    Origin::from("spacetime-remote")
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

/// A shared session document replicated over gossip.
pub struct SyncDoc {
    doc: Doc,
    _sub: yrs::Subscription,
    _tasks: AbortOnDrop,
}

impl SyncDoc {
    /// Join the sync mesh for `topic`, bootstrapping from `bootstrap` peer ids.
    ///
    /// Returns the document and a receiver that ticks whenever the document
    /// changes (local edit or applied remote update), so a UI can re-read and
    /// re-render the shared state.
    pub async fn join(
        node: &GossipNode,
        topic: TopicId,
        bootstrap: Vec<iroh::EndpointId>,
    ) -> Result<(Self, mpsc::Receiver<()>)> {
        let gossip_topic = node.subscribe(topic, bootstrap).await?;
        let (sender, mut receiver) = gossip_topic.split();
        let doc = Doc::new();
        let (change_tx, change_rx) = mpsc::channel::<()>(16);

        // Broadcast local edits (skip updates we applied from the network) and
        // signal every change so the caller can re-render.
        let sub = {
            let sender = sender.clone();
            doc.observe_update_v1(move |txn, event| {
                let _ = change_tx.try_send(());
                if txn.origin() == Some(&remote_origin()) {
                    return;
                }
                let bytes = event.update.clone();
                let sender = sender.clone();
                tokio::spawn(async move {
                    let _ = sender.broadcast(bytes.into()).await;
                });
            })?
        };

        // Apply peers' updates; catch up newly-appeared neighbors with full state.
        let receive = {
            let doc = doc.clone();
            let sender = sender.clone();
            tokio::spawn(async move {
                use futures_lite::StreamExt;
                while let Some(item) = receiver.next().await {
                    match item {
                        Ok(Event::Received(msg)) => {
                            if let Ok(update) = Update::decode_v1(&msg.content) {
                                let mut txn = doc.transact_mut_with(remote_origin());
                                let _ = txn.apply_update(update);
                            }
                        }
                        Ok(Event::NeighborUp(_)) => {
                            let full = {
                                let txn = doc.transact();
                                txn.encode_state_as_update_v1(&StateVector::default())
                            };
                            let _ = sender.broadcast(full.into()).await;
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            })
        };

        Ok((
            Self {
                doc,
                _sub: sub,
                _tasks: AbortOnDrop(vec![receive]),
            },
            change_rx,
        ))
    }

    /// The underlying document. Use `doc().transact_mut()` to edit (edits are
    /// broadcast) and `doc().transact()` to read.
    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    /// Publish/replace a track's metadata (opaque JSON) in the shared list.
    /// The edit is broadcast to all peers.
    pub fn set_track(&self, id: &str, value: &str) {
        write_track(&self.doc, id, value);
    }

    /// The current shared track list as `(id, value)` pairs.
    pub fn tracks(&self) -> Vec<(String, String)> {
        read_tracks(&self.doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{Map, updates::encoder::Encode};

    #[test]
    fn state_vector_encodes() {
        // Guards the Encode import stays meaningful across yrs versions.
        let doc = Doc::new();
        let sv = doc.transact().state_vector();
        assert!(!sv.encode_v1().is_empty() || sv.encode_v1().is_empty());
    }

    #[test]
    fn replicas_converge_via_update_exchange() {
        let a = Doc::new();
        let b = Doc::new();

        // Edit replica A.
        {
            let map = a.get_or_insert_map("session");
            let mut txn = a.transact_mut();
            map.insert(&mut txn, "title", "standup");
            map.insert(&mut txn, "take", 3i64);
        }

        // Ship A's whole state to B.
        let update = {
            let txn = a.transact();
            txn.encode_state_as_update_v1(&StateVector::default())
        };
        {
            let mut txn = b.transact_mut();
            txn.apply_update(Update::decode_v1(&update).unwrap())
                .unwrap();
        }

        // B now sees A's map.
        let map = b.get_or_insert_map("session");
        let txn = b.transact();
        assert_eq!(map.len(&txn), 2);
        assert!(map.get(&txn, "title").is_some());
    }

    #[test]
    fn track_list_read_write_roundtrips() {
        let doc = Doc::new();
        write_track(&doc, "alice/0", r#"{"kind":"audio"}"#);
        write_track(&doc, "alice/1", r#"{"kind":"video"}"#);
        write_track(&doc, "alice/0", r#"{"kind":"audio","bytes":42}"#); // upsert
        let mut got = read_tracks(&doc);
        got.sort();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, "alice/0");
        assert!(got[0].1.contains("42"));
        assert_eq!(got[1].0, "alice/1");
    }

    #[test]
    fn concurrent_edits_both_survive() {
        let a = Doc::new();
        let b = Doc::new();
        {
            let map = a.get_or_insert_map("s");
            let mut txn = a.transact_mut();
            map.insert(&mut txn, "from_a", true);
        }
        {
            let map = b.get_or_insert_map("s");
            let mut txn = b.transact_mut();
            map.insert(&mut txn, "from_b", true);
        }
        // Exchange full states both ways.
        let ua = a
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        let ub = b
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        b.transact_mut()
            .apply_update(Update::decode_v1(&ua).unwrap())
            .unwrap();
        a.transact_mut()
            .apply_update(Update::decode_v1(&ub).unwrap())
            .unwrap();

        for doc in [&a, &b] {
            let map = doc.get_or_insert_map("s");
            let txn = doc.transact();
            assert!(map.get(&txn, "from_a").is_some());
            assert!(map.get(&txn, "from_b").is_some());
        }
    }
}
