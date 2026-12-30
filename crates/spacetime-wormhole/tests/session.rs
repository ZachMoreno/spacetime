//! Whole participants talking over loopback QUIC.

use bytes::Bytes;
use spacetime_core::Chunk;
use spacetime_wormhole::{
    BlobReceiver, CallEvent, ChunkCounts, ChunkReceiver, EndpointId, Hello, Node, NodeConfig,
    PresenceState, VideoFrame, bind_endpoint,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

struct NoRecordings;
impl ChunkReceiver for NoRecordings {
    fn hello(&self, _: EndpointId, _: &Hello) -> anyhow::Result<ChunkCounts> {
        anyhow::bail!("not in this test")
    }
    fn chunk(&self, _: EndpointId, _: &str, _: &Chunk) -> anyhow::Result<u64> {
        anyhow::bail!("not in this test")
    }
    fn end(&self, _: EndpointId, _: &str, _: &ChunkCounts) -> anyhow::Result<()> {
        anyhow::bail!("not in this test")
    }
}

struct Person {
    node: Node,
    events: UnboundedReceiver<CallEvent>,
}

impl Person {
    async fn new(name: &str, host: bool) -> Self {
        let (tx, events) = unbounded_channel();
        let cfg = NodeConfig {
            name: name.into(),
            on_call: Arc::new(move |e| {
                let _ = tx.send(e);
            }),
            recordings: host.then(|| BlobReceiver(Arc::new(NoRecordings))),
        };
        let node = Node::spawn(bind_endpoint(true).await.unwrap(), true, cfg);
        Self { node, events }
    }

    /// The next event `pick` accepts, skipping others.
    async fn until<T>(&mut self, mut pick: impl FnMut(CallEvent) -> Option<T>) -> T {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let event = self.events.recv().await.expect("node is running");
                if let Some(t) = pick(event) {
                    return t;
                }
            }
        })
        .await
        .expect("expected event never came")
    }

    async fn joined(&mut self) -> String {
        self.until(|e| match e {
            CallEvent::Joined { name, .. } => Some(name),
            _ => None,
        })
        .await
    }

    async fn left(&mut self) -> EndpointId {
        self.until(|e| match e {
            CallEvent::Left { peer, hung_up } => {
                assert!(hung_up);
                Some(peer)
            }
            _ => None,
        })
        .await
    }

    async fn video(&mut self) -> VideoFrame {
        self.until(|e| match e {
            CallEvent::Video { frame, .. } => Some(frame),
            _ => None,
        })
        .await
    }
}

fn frame(key: bool, fill: u8, len: usize) -> VideoFrame {
    VideoFrame {
        key,
        data: vec![fill; len].into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn voice_and_video_cross_the_call_both_ways() {
    let mut host = Person::new("Hana", true).await;
    let mut guest = Person::new("Gus", false).await;
    guest.node.call().join(host.node.addr().await.unwrap());
    assert_eq!(host.joined().await, "Gus");
    assert_eq!(guest.joined().await, "Hana");

    host.node.call().send_audio(Bytes::from_static(b"hello"));
    let heard = guest
        .until(|e| match e {
            CallEvent::Audio { packet, .. } => Some(packet),
            _ => None,
        })
        .await;
    assert_eq!(&heard[..], b"hello");
    guest.node.call().send_audio(Bytes::from_static(b"hi"));
    host.until(|e| {
        matches!(e, CallEvent::Audio { packet, .. } if &packet[..] == b"hi").then_some(())
    })
    .await;

    // Frames before a keyframe are useless and never sent.
    let call = guest.node.call();
    let sent = [
        frame(true, 1, 60_000),
        frame(false, 2, 900),
        frame(true, 3, 60_000),
        frame(false, 4, 0),
    ];
    call.send_video(&frame(false, 9, 10));
    sent.iter().for_each(|f| call.send_video(f));
    for expected in &sent {
        assert_eq!(host.video().await, *expected);
    }

    // The clocks are the same clock here, so the measured offset is tiny.
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let links = host.node.call().links();
    assert_eq!(links.len(), 1);
    assert!(!links[0].relayed);
    assert!(links[0].sent > 0 && links[0].lost < links[0].sent);
    assert!(links[0].clock_offset_us.unwrap().abs() < 20_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_on_purpose_is_not_mistaken_for_a_dropped_call() {
    let mut host = Person::new("Hana", true).await;
    let mut guest = Person::new("Gus", false).await;
    let addr = host.node.addr().await.unwrap();
    guest.node.call().join(addr.clone());
    host.joined().await;
    guest.joined().await;

    host.node.call().hang_up();
    assert_eq!(guest.left().await, host.node.id());

    // The host left on purpose, so the guest stops calling.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(host.node.call().links().is_empty());

    // Dialing again works.
    guest.node.call().join(addr);
    host.joined().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_only_take_calls_from_people_they_know_of() {
    let guest = Person::new("Gus", false).await;
    let other = Person::new("Olu", false).await;
    other.node.call().join(guest.node.addr().await.unwrap());
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(guest.node.call().links().is_empty());
    assert!(other.node.call().links().is_empty());
}

/// The session code is only the host's id, so guests must find each other
/// through it.
#[tokio::test(flavor = "multi_thread")]
async fn guests_meet_through_the_host_and_outlive_it() {
    let host = Person::new("Hana", true).await;
    let mut a = Person::new("Ana", false).await;
    let mut b = Person::new("Ben", false).await;
    let addr = host.node.addr().await.unwrap();
    let mut state = PresenceState::new("whoever I say I am");
    state.is_recording = true;
    a.node.call().set_state(state);
    a.node.call().join(addr.clone());
    b.node.call().join(addr);

    let named = |want: &'static str| {
        move |e: CallEvent| {
            matches!(e, CallEvent::Joined { name, .. } if name == want).then_some(())
        }
    };
    a.until(named("Ben")).await;
    b.until(named("Ana")).await;
    // Presence comes too, under an identity that can't be faked.
    let state = b
        .until(|e| match e {
            CallEvent::State { state, .. } => Some(state),
            _ => None,
        })
        .await;
    assert_eq!(state.identity, a.node.id().to_string());
    assert!(state.is_recording);

    // The host vanishing doesn't end the guests' conversation.
    host.node.close().await;
    assert_eq!(a.left().await, host.node.id());
    a.node.call().send_audio(Bytes::from_static(b"still here?"));
    b.until(|e| matches!(e, CallEvent::Audio { .. }).then_some(()))
        .await;
}
