//! The live call: a full mesh of direct iroh connections, one per pair.
//!
//! There is no media server. Each participant sends its voice and camera
//! preview straight to every other one, over a connection of its own so that
//! recording uploads never share a stream with speech. iroh hole-punches a
//! direct path and falls back to an encrypted relay when it can't.
//!
//! Each kind of media gets the QUIC primitive that fails the right way:
//!
//! - **Voice** is unreliable datagrams. Late audio is useless, so nothing is
//!   ever retransmitted; packets carry their own redundancy instead.
//! - **Video** is one stream per group of pictures. Frames only make sense in
//!   order and from a keyframe on, so when a peer falls behind, its stream is
//!   reset and it resumes at a fresh keyframe rather than seconds in the past.
//! - **Control** is one bidirectional stream: presence, chat, introductions, pings,
//!   keyframe requests. The pings double as liveness and as a clock comparison
//!   between machines.
//!
//! Guests only know the host, from the session code. That lets them knock: until
//! the host [admits](Call::admit) them they hear nothing and aren't heard. The
//! host then introduces them to each other, and they connect directly from then on.
//!
//! Media is opaque here; encoding, jitter and mixing live in `spacetime-mix`.

use crate::presence::PresenceState;
use anyhow::{Context, Result, anyhow, ensure};
use bytes::Bytes;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Notify, mpsc};

/// ALPN for the live call.
pub const CALL_ALPN: &[u8] = b"spacetime/call/1";

/// Each participant sends to every other, so uplink cost grows with the room.
pub const MAX_PEERS: usize = 7;

const MAX_CONTROL_LEN: usize = 32 * 1024;
const MAX_VIDEO_FRAME: usize = 1024 * 1024;
/// Frames a peer may fall behind before skipping ahead to a keyframe.
const MAX_VIDEO_BACKLOG: usize = 12;

const PING_EVERY: Duration = Duration::from_millis(1000);
/// Silence on the control stream that means the peer is gone.
const PEER_TIMEOUT: Duration = Duration::from_secs(6);
const REDIAL_MIN: Duration = Duration::from_millis(250);
const REDIAL_MAX: Duration = Duration::from_secs(3);
const GIVE_UP_ON_GUEST: Duration = Duration::from_secs(120);

const CLOSE_LEFT: u32 = 0;
const CLOSE_REPLACED: u32 = 1;
const CLOSE_NOT_EXPECTED: u32 = 2;
const CLOSE_BROKEN: u32 = 3;
const CLOSE_DENIED: u32 = 4;

/// People who may wait to be let in at once.
const MAX_KNOCKS: usize = 20;
/// Longer than versions that can't wait take to call again after giving up.
const KNOCK_LINGERS: Duration = Duration::from_secs(12);

/// What happens on the call. Delivered on network tasks, so handlers must
/// return promptly.
#[derive(Clone, Debug)]
pub enum CallEvent {
    /// We're outside, until `host` lets us in.
    Waiting {
        host: String,
    },
    /// The host won't let us in.
    Denied,
    /// Connected, or reconnected.
    Joined {
        peer: EndpointId,
        name: String,
    },
    /// Disconnected. Unless they hung up, they may be back.
    Left {
        peer: EndpointId,
        hung_up: bool,
    },
    Audio {
        peer: EndpointId,
        packet: Bytes,
    },
    Video {
        peer: EndpointId,
        frame: VideoFrame,
    },
    /// Someone can't show our video until they get a keyframe.
    KeyframeWanted,
    /// What `peer` says about itself: levels, recording, muting, uploads.
    State {
        peer: EndpointId,
        state: Box<PresenceState>,
    },
    Chat {
        peer: EndpointId,
        item: ChatItem,
    },
}

/// Something said in the chat. Whoever sent it is who said it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatItem {
    Message {
        /// Which of the sender's messages this is.
        number: u64,
        text: String,
        /// How long ago it was written, since clocks differ.
        age_ms: u64,
    },
    Reaction {
        /// Whose message it is to, and which of theirs.
        author: EndpointId,
        number: u64,
        emoji: String,
        /// False to take it back.
        on: bool,
    },
}

/// One encoded video frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFrame {
    /// Decodable without any earlier frame.
    pub key: bool,
    pub data: Bytes,
}

pub type CallSink = Arc<dyn Fn(CallEvent) + Send + Sync>;

/// The state of the connection to one peer.
#[derive(Clone, Debug)]
pub struct PeerLink {
    pub peer: EndpointId,
    pub name: String,
    pub rtt: Duration,
    /// Through a relay rather than a direct path.
    pub relayed: bool,
    /// Packets sent to them so far, and how many of those were lost.
    pub sent: u64,
    pub lost: u64,
    /// Their clock minus ours, in microseconds, once measured.
    pub clock_offset_us: Option<i64>,
    /// Their app is recent enough to have a chat.
    pub chats: bool,
}

#[derive(Debug, Serialize, Deserialize)]
enum Control {
    Hello {
        name: String,
        addr: EndpointAddr,
        /// Understands [`Control::Chat`]. Versions without it hang up on any
        /// message they don't know.
        #[serde(default)]
        chats: bool,
        /// Understands [`Control::Wait`]. Versions without it wait a few
        /// seconds for a greeting, then call again.
        #[serde(default)]
        waits: bool,
        /// From the host, for sending it recordings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pass: Option<String>,
        /// From someone knocking, for a host who [knows](Vouch) them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proof: Option<String>,
    },
    /// From the host in place of a greeting, every so often: it hasn't decided yet.
    Wait {
        host: String,
    },
    State(Box<PresenceState>),
    /// From the host: everyone else on the call.
    Introduce(Vec<EndpointAddr>),
    Ping {
        sent_us: i64,
    },
    Pong {
        sent_us: i64,
        theirs_us: i64,
    },
    WantKeyframe,
    Chat(ChatItem),
}

fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as i64)
        .unwrap_or(0)
}

/// Estimates how far a peer's clock is from ours. The fastest recent round trip
/// bounds the error best, so that is the one believed.
#[derive(Debug, Default)]
struct ClockSync {
    samples: VecDeque<(i64, i64)>,
}

impl ClockSync {
    const KEEP: usize = 30;

    fn observe(&mut self, sent_us: i64, theirs_us: i64, received_us: i64) {
        let round_trip = received_us - sent_us;
        if round_trip < 0 {
            return; // our own clock was stepped mid-flight
        }
        if self.samples.len() == Self::KEEP {
            self.samples.pop_front();
        }
        self.samples
            .push_back((round_trip, theirs_us - (sent_us + round_trip / 2)));
    }

    fn offset_us(&self) -> Option<i64> {
        self.samples.iter().min().map(|(_, offset)| *offset)
    }
}

/// Frames waiting to go to one peer.
#[derive(Debug, Default)]
struct VideoQueue {
    frames: Mutex<VideoBacklog>,
    ready: Notify,
    overrun: Notify,
}

#[derive(Debug, Default)]
struct VideoBacklog {
    frames: VecDeque<VideoFrame>,
    /// Joined mid-stream or dropped frames: nothing is usable until a keyframe.
    started: bool,
}

impl VideoQueue {
    /// Returns false when the peer now needs a keyframe.
    fn push(&self, frame: VideoFrame) -> bool {
        let mut q = self.frames.lock().unwrap();
        if frame.key {
            // Everything older is superseded.
            if q.frames.len() > MAX_VIDEO_BACKLOG / 2 {
                q.frames.clear();
                self.overrun.notify_one();
            }
            q.started = true;
        } else if !q.started {
            return true; // already asked for
        } else if q.frames.len() >= MAX_VIDEO_BACKLOG {
            q.frames.clear();
            q.started = false;
            self.overrun.notify_one();
            return false;
        }
        q.frames.push_back(frame);
        self.ready.notify_one();
        true
    }

    async fn pop(&self) -> VideoFrame {
        loop {
            if let Some(frame) = self.frames.lock().unwrap().frames.pop_front() {
                return frame;
            }
            self.ready.notified().await;
        }
    }
}

#[derive(Debug)]
struct Peer {
    conn: Connection,
    name: String,
    addr: EndpointAddr,
    chats: bool,
    control: mpsc::UnboundedSender<Control>,
    video: Arc<VideoQueue>,
    clock: Arc<Mutex<ClockSync>>,
}

/// Someone at the door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Knock {
    pub peer: EndpointId,
    /// What they call themselves.
    pub name: String,
    /// Which friend of the host's they've proven to be.
    pub friend: Option<String>,
}

/// Lets friends recognize each other at the door. Endpoints are new for every
/// session, so by themselves they don't say who anyone is.
pub trait Vouch: std::fmt::Debug + Send + Sync {
    /// Something for `guest`, which is us, to show `host`. It must mean nothing
    /// to a host who isn't a friend, and be of no use to them either.
    fn prove(&self, host: EndpointId, guest: EndpointId) -> Option<String>;

    /// Which friend of ours `guest` is, going by the `proof` they showed `host`,
    /// which is us.
    fn recognize(&self, host: EndpointId, guest: EndpointId, proof: &str) -> Option<String>;
}

/// Who the host has let in, and who is waiting.
struct Door {
    /// Lets admitted guests send recordings, which come from another endpoint.
    pass: String,
    /// In order of arrival, and when each last called.
    knocks: Vec<(Knock, Instant)>,
    admitted: HashSet<EndpointId>,
    denied: HashSet<EndpointId>,
    /// Someone from before there were passes was let in.
    without_pass: bool,
}

impl Door {
    fn new() -> Self {
        Self {
            // Random, and as hard to guess as any key.
            pass: SecretKey::generate().public().to_string(),
            knocks: Vec::new(),
            admitted: HashSet::new(),
            denied: HashSet::new(),
            without_pass: false,
        }
    }

    /// Whoever called too long ago has gone.
    fn waiting(&mut self) -> &[(Knock, Instant)] {
        self.knocks.retain(|(_, at)| at.elapsed() < KNOCK_LINGERS);
        &self.knocks
    }

    fn knock(&mut self, knock: Knock) -> Result<()> {
        self.waiting();
        let peer = knock.peer;
        let knock = (knock, Instant::now());
        match self.knocks.iter_mut().find(|(k, _)| k.peer == peer) {
            Some(known) => *known = knock,
            None => {
                ensure!(self.knocks.len() < MAX_KNOCKS, "too many people waiting");
                self.knocks.push(knock);
            }
        }
        Ok(())
    }

    fn answer(&mut self, peer: EndpointId, admit: bool) {
        self.knocks.retain(|(k, _)| k.peer != peer);
        let (into, out_of) = if admit {
            (&mut self.admitted, &mut self.denied)
        } else {
            (&mut self.denied, &mut self.admitted)
        };
        into.insert(peer);
        out_of.remove(&peer);
    }
}

struct Shared {
    endpoint: Endpoint,
    name: String,
    /// Anyone holding the session code can knock on the host's. Guests have none,
    /// and only take calls from people the session has introduced.
    door: Option<Mutex<Door>>,
    /// The host answered a knock.
    answered: Notify,
    /// What the host gave us for sending it recordings.
    pass: Mutex<Option<String>>,
    friends: Option<Arc<dyn Vouch>>,
    sink: CallSink,
    expected: Mutex<HashSet<EndpointId>>,
    peers: Mutex<HashMap<EndpointId, Peer>>,
    /// Whose introductions a guest trusts.
    host: Mutex<Option<EndpointId>>,
    state: Mutex<Option<PresenceState>>,
    dialers: Mutex<HashMap<EndpointId, tokio::task::JoinHandle<()>>>,
}

/// One participant's side of the call. Cheap to clone.
#[derive(Clone)]
pub struct Call(Arc<Shared>);

impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Call({})", self.0.endpoint.id().fmt_short())
    }
}

/// A name someone else chose, made safe to show.
pub fn clean_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(64).collect()
}

impl Call {
    /// Route [`CALL_ALPN`] on `endpoint` to the result.
    pub fn new(
        endpoint: Endpoint,
        name: impl Into<String>,
        open: bool,
        friends: Option<Arc<dyn Vouch>>,
        sink: CallSink,
    ) -> Self {
        Self(Arc::new(Shared {
            endpoint,
            name: name.into(),
            door: open.then(|| Mutex::new(Door::new())),
            answered: Notify::new(),
            pass: Mutex::default(),
            friends,
            sink,
            expected: Mutex::default(),
            peers: Mutex::default(),
            host: Mutex::default(),
            state: Mutex::default(),
            dialers: Mutex::default(),
        }))
    }

    /// Join the call `host` is holding, and through it everyone else on it.
    pub fn join(&self, host: EndpointAddr) {
        *self.0.host.lock().unwrap() = Some(host.id);
        self.dial(host);
    }

    /// As host, who is waiting to be let in.
    pub fn knocks(&self) -> Vec<Knock> {
        let Some(door) = &self.0.door else {
            return Vec::new();
        };
        let mut door = door.lock().unwrap();
        door.waiting().iter().map(|(k, _)| k.clone()).collect()
    }

    /// As host, let someone in, from now until the session ends.
    pub fn admit(&self, peer: EndpointId) -> Result<()> {
        ensure!(
            self.0.peers.lock().unwrap().len() < MAX_PEERS,
            "The session is full."
        );
        self.answer(peer, true);
        Ok(())
    }

    /// As host, turn someone away.
    pub fn deny(&self, peer: EndpointId) {
        self.answer(peer, false);
    }

    fn answer(&self, peer: EndpointId, admit: bool) {
        if let Some(door) = &self.0.door {
            door.lock().unwrap().answer(peer, admit);
            self.0.answered.notify_waiters();
        }
    }

    /// As host, whether a recording that comes with `pass` is from someone who
    /// was let in.
    pub fn may_send(&self, pass: Option<&str>) -> bool {
        self.0.door.as_ref().is_some_and(|door| {
            let door = door.lock().unwrap();
            pass.map_or(door.without_pass, |pass| pass == door.pass)
        })
    }

    /// As guest, what the host wants to see with our recordings.
    pub fn pass(&self) -> Option<String> {
        self.0.pass.lock().unwrap().clone()
    }

    /// Update what others see about us.
    pub fn set_state(&self, state: PresenceState) {
        for peer in self.0.peers.lock().unwrap().values() {
            let _ = peer.control.send(Control::State(Box::new(state.clone())));
        }
        *self.0.state.lock().unwrap() = Some(state);
    }

    /// Exactly one of each pair of guests places the call.
    fn meet(&self, people: Vec<EndpointAddr>) {
        let me = self.0.endpoint.id();
        for addr in people.into_iter().take(MAX_PEERS) {
            if me < addr.id {
                self.dial(addr);
            } else if me != addr.id {
                self.expect(addr.id);
            }
        }
    }

    /// As host, make sure everyone knows of everyone.
    fn introduce_everyone(&self) {
        let peers = self.0.peers.lock().unwrap();
        for (id, peer) in peers.iter() {
            let others = peers
                .iter()
                .filter(|(other, _)| *other != id)
                .map(|(_, p)| p.addr.clone())
                .collect();
            let _ = peer.control.send(Control::Introduce(others));
        }
    }

    /// Accept a call from `peer`.
    fn expect(&self, peer: EndpointId) {
        self.0.expected.lock().unwrap().insert(peer);
    }

    /// Connect to a peer and stay connected until it leaves. Does nothing if
    /// already trying.
    fn dial(&self, addr: EndpointAddr) {
        let peer = addr.id;
        self.expect(peer);
        let mut dialers = self.0.dialers.lock().unwrap();
        if dialers.get(&peer).is_some_and(|task| !task.is_finished()) {
            return;
        }
        let call = self.clone();
        dialers.insert(
            peer,
            tokio::spawn(async move { call.keep_dialed(addr).await }),
        );
    }

    async fn keep_dialed(&self, addr: EndpointAddr) {
        let is_host = *self.0.host.lock().unwrap() == Some(addr.id);
        let mut wait = REDIAL_MIN;
        let mut last_seen = Instant::now();
        loop {
            match self.dial_once(addr.clone()).await {
                Ok(Ended::TheyLeft) => return,
                Ok(Ended::Denied) if is_host => {
                    (self.0.sink)(CallEvent::Denied);
                    return;
                }
                Ok(Ended::Denied) => return,
                Ok(Ended::Broken) => {
                    wait = REDIAL_MIN;
                    last_seen = Instant::now();
                }
                Err(e) => log::info!("calling {}: {e:#}", addr.id.fmt_short()),
            }
            // The host will introduce another guest again if they come back.
            if !is_host && last_seen.elapsed() > GIVE_UP_ON_GUEST {
                return;
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(REDIAL_MAX);
        }
    }

    /// One connection, from dialing until it ends.
    async fn dial_once(&self, addr: EndpointAddr) -> Result<Ended> {
        let (me, them) = (self.0.endpoint.id(), addr.id);
        // Other guests have no door to knock on.
        let is_host = *self.0.host.lock().unwrap() == Some(them);
        let proof = match is_host {
            true => self.ask_friends(move |f| f.prove(them, me)).await,
            false => None,
        };
        let conn = tokio::time::timeout(
            Duration::from_secs(15),
            self.0.endpoint.connect(addr, CALL_ALPN),
        )
        .await
        .context("no answer")??;
        let (mut send, mut recv) = conn.open_bi().await?;
        // Speech is in datagrams; among streams, control must not wait on video.
        send.set_priority(1).ok();
        write_control(&mut send, &self.hello(None, proof)).await?;
        loop {
            let first = tokio::time::timeout(PEER_TIMEOUT, read_control(&mut recv)).await;
            match first {
                Ok(Ok(Control::Wait { host })) => {
                    let host = clean_name(&host);
                    (self.0.sink)(CallEvent::Waiting { host });
                }
                Ok(Ok(first)) => return self.run(conn, send, recv, first).await,
                _ if closed_with(&conn, CLOSE_DENIED) => return Ok(Ended::Denied),
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err(anyhow!("no greeting")),
            }
        }
    }

    /// With many friends this takes a while, so it's done where it holds nobody up.
    async fn ask_friends(
        &self,
        ask: impl FnOnce(&dyn Vouch) -> Option<String> + Send + 'static,
    ) -> Option<String> {
        let friends = self.0.friends.clone()?;
        let asked = tokio::task::spawn_blocking(move || ask(&*friends)).await;
        asked.ok().flatten()
    }

    fn hello(&self, pass: Option<String>, proof: Option<String>) -> Control {
        Control::Hello {
            name: self.0.name.clone(),
            addr: self.0.endpoint.addr(),
            chats: true,
            waits: true,
            pass,
            proof,
        }
    }

    /// Take a call: from anyone we expect, or as host, from whoever we let in.
    async fn answer_call(&self, conn: Connection) -> Result<()> {
        let (mut send, mut recv) = conn.accept_bi().await?;
        send.set_priority(1).ok();
        let first = tokio::time::timeout(PEER_TIMEOUT, read_control(&mut recv))
            .await
            .context("no greeting")??;
        let mut pass = None;
        if let Some(door) = &self.0.door {
            let Control::Hello {
                name, waits, proof, ..
            } = &first
            else {
                return Err(anyhow!("expected a greeting"));
            };
            if !self
                .let_in(door, &conn, &mut send, (name, proof.clone()), *waits)
                .await?
            {
                conn.close(CLOSE_DENIED.into(), b"denied");
                return Ok(());
            }
            let mut door = door.lock().unwrap();
            door.without_pass |= !waits;
            pass = Some(door.pass.clone());
        }
        write_control(&mut send, &self.hello(pass, None)).await?;
        self.run(conn, send, recv, first).await.map(drop)
    }

    /// Keep someone waiting for as long as they and the host like. True if they
    /// may come in.
    async fn let_in(
        &self,
        door: &Mutex<Door>,
        conn: &Connection,
        send: &mut SendStream,
        (name, proof): (&str, Option<String>),
        waits: bool,
    ) -> Result<bool> {
        let (me, id) = (self.0.endpoint.id(), conn.remote_id());
        let mut knock = Knock {
            peer: id,
            name: clean_name(name),
            friend: None,
        };
        let decided = {
            let door = door.lock().unwrap();
            door.admitted.contains(&id) || door.denied.contains(&id)
        };
        if !decided && let Some(proof) = proof {
            let friend = self.ask_friends(move |f| f.recognize(me, id, &proof));
            knock.friend = friend.await;
        }
        let mut tick = tokio::time::interval(PING_EVERY);
        loop {
            let answered = self.0.answered.notified();
            tokio::pin!(answered);
            // From here on, so that an answer right after we look isn't missed.
            answered.as_mut().enable();
            {
                let mut door = door.lock().unwrap();
                if door.admitted.contains(&id) {
                    return Ok(true);
                }
                if door.denied.contains(&id) {
                    return Ok(false);
                }
                door.knock(knock.clone())?;
            }
            tokio::select! {
                _ = answered => {}
                _ = tick.tick() => if waits {
                    let host = self.0.name.clone();
                    write_control(send, &Control::Wait { host }).await?;
                },
                why = conn.closed() => {
                    // Those that can't wait will be back in a moment.
                    if waits {
                        door.lock().unwrap().knocks.retain(|(k, _)| k.peer != id);
                    }
                    return Err(why.into());
                }
            }
        }
    }

    /// Send one voice packet to everyone.
    pub fn send_audio(&self, packet: Bytes) {
        for peer in self.0.peers.lock().unwrap().values() {
            // Fails only when the path can't take it, and then late is no use.
            let _ = peer.conn.send_datagram(packet.clone());
        }
    }

    /// Queue one video frame for everyone.
    pub fn send_video(&self, frame: &VideoFrame) {
        let mut need_key = false;
        for peer in self.0.peers.lock().unwrap().values() {
            need_key |= !peer.video.push(frame.clone());
        }
        if need_key {
            (self.0.sink)(CallEvent::KeyframeWanted);
        }
    }

    /// Ask `peer` to make its video decodable again.
    pub fn want_keyframe(&self, peer: EndpointId) {
        if let Some(p) = self.0.peers.lock().unwrap().get(&peer) {
            let _ = p.control.send(Control::WantKeyframe);
        }
    }

    /// Say something in the chat, to one person or everyone.
    pub fn send_chat(&self, to: Option<EndpointId>, item: &ChatItem) {
        let peers = self.0.peers.lock().unwrap();
        for (id, peer) in peers.iter() {
            if peer.chats && to.is_none_or(|to| to == *id) {
                let _ = peer.control.send(Control::Chat(item.clone()));
            }
        }
    }

    /// Everyone currently connected.
    pub fn links(&self) -> Vec<PeerLink> {
        let peers = self.0.peers.lock().unwrap();
        let mut links: Vec<_> = peers
            .iter()
            .map(|(id, p)| {
                let paths = p.conn.paths();
                let path = paths.iter().find(|path| path.is_selected());
                let stats = p.conn.stats();
                PeerLink {
                    peer: *id,
                    name: p.name.clone(),
                    rtt: path.as_ref().map(|p| p.rtt()).unwrap_or_default(),
                    relayed: path.is_some_and(|p| p.is_relay()),
                    sent: stats.udp_tx.datagrams,
                    lost: stats.lost_packets,
                    clock_offset_us: p.clock.lock().unwrap().offset_us(),
                    chats: p.chats,
                }
            })
            .collect();
        links.sort_by_key(|l| l.peer);
        links
    }

    /// Leave, telling everyone so they don't try to reconnect.
    pub fn hang_up(&self) {
        for (_, task) in self.0.dialers.lock().unwrap().drain() {
            task.abort();
        }
        self.0.expected.lock().unwrap().clear();
        *self.0.host.lock().unwrap() = None;
        for (_, peer) in self.0.peers.lock().unwrap().drain() {
            peer.conn.close(CLOSE_LEFT.into(), b"left");
        }
    }

    async fn run(
        &self,
        conn: Connection,
        mut send: SendStream,
        mut recv: RecvStream,
        first: Control,
    ) -> Result<Ended> {
        let id = conn.remote_id();
        let Control::Hello {
            name,
            addr,
            chats,
            pass,
            ..
        } = first
        else {
            return Err(anyhow!("expected a greeting"));
        };
        if pass.is_some() && *self.0.host.lock().unwrap() == Some(id) {
            *self.0.pass.lock().unwrap() = pass;
        }
        // Others will dial this on our word, so it had better be theirs.
        ensure!(addr.id == id, "greeting carries someone else's address");
        let name = clean_name(&name);

        let (control, mut outgoing) = mpsc::unbounded_channel();
        let video = Arc::new(VideoQueue::default());
        let clock = Arc::new(Mutex::new(ClockSync::default()));
        {
            let mut peers = self.0.peers.lock().unwrap();
            ensure!(
                peers.contains_key(&id) || peers.len() < MAX_PEERS,
                "the call is full"
            );
            let peer = Peer {
                conn: conn.clone(),
                name: name.clone(),
                addr,
                chats,
                control: control.clone(),
                video: video.clone(),
                clock: clock.clone(),
            };
            // A peer that reconnects has given up on its old connection.
            if let Some(old) = peers.insert(id, peer) {
                old.conn.close(CLOSE_REPLACED.into(), b"replaced");
            }
        }
        let sink = self.0.sink.clone();
        sink(CallEvent::Joined { peer: id, name });
        sink(CallEvent::KeyframeWanted);
        if let Some(state) = self.0.state.lock().unwrap().clone() {
            let _ = control.send(Control::State(Box::new(state)));
        }
        if self.0.door.is_some() {
            self.introduce_everyone();
        }

        let write = async {
            let mut ping = tokio::time::interval(PING_EVERY);
            loop {
                let msg = tokio::select! {
                    _ = ping.tick() => Control::Ping { sent_us: now_us() },
                    Some(msg) = outgoing.recv() => msg,
                };
                write_control(&mut send, &msg).await?;
            }
        };
        let read = async {
            loop {
                let msg = tokio::time::timeout(PEER_TIMEOUT, read_control(&mut recv))
                    .await
                    .context("peer went silent")??;
                match msg {
                    Control::Ping { sent_us } => {
                        let theirs_us = now_us();
                        let _ = control.send(Control::Pong { sent_us, theirs_us });
                    }
                    Control::Pong { sent_us, theirs_us } => {
                        clock.lock().unwrap().observe(sent_us, theirs_us, now_us());
                    }
                    Control::WantKeyframe => sink(CallEvent::KeyframeWanted),
                    Control::State(mut state) => {
                        // Who it's from is not theirs to claim.
                        state.identity = id.to_string();
                        sink(CallEvent::State { peer: id, state });
                    }
                    Control::Introduce(people) => {
                        if *self.0.host.lock().unwrap() == Some(id) {
                            self.meet(people);
                        }
                    }
                    Control::Chat(item) => sink(CallEvent::Chat { peer: id, item }),
                    Control::Hello { .. } | Control::Wait { .. } => {}
                }
            }
        };
        let voice = async {
            loop {
                let packet = conn.read_datagram().await?;
                sink(CallEvent::Audio { peer: id, packet });
            }
        };
        // Whichever ends first ends the call with this peer.
        let result: Result<()> = tokio::select! {
            r = write => r,
            r = read => r,
            r = voice => r,
            r = send_video(&conn, &video) => r,
            r = receive_video(&conn, id, &sink) => r,
        };

        // Read this before closing our side, which replaces the reason.
        let ended = if closed_with(&conn, CLOSE_LEFT) {
            Ended::TheyLeft
        } else {
            Ended::Broken
        };
        let was_current = {
            let mut peers = self.0.peers.lock().unwrap();
            let current = peers
                .get(&id)
                .is_some_and(|p| p.conn.stable_id() == conn.stable_id());
            if current {
                peers.remove(&id);
            }
            current
        };
        conn.close(CLOSE_BROKEN.into(), b"broken");
        if was_current {
            let hung_up = matches!(ended, Ended::TheyLeft);
            sink(CallEvent::Left { peer: id, hung_up });
        }
        if let Err(e) = result {
            log::info!("call with {} ended: {e:#}", id.fmt_short());
        }
        Ok(ended)
    }
}

fn closed_with(conn: &Connection, code: u32) -> bool {
    matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(c)) if c.error_code == code.into())
}

/// How a connection to a peer finished.
enum Ended {
    /// They hung up.
    TheyLeft,
    /// They won't have us.
    Denied,
    /// Anything else; worth reconnecting.
    Broken,
}

impl ProtocolHandler for Call {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let id = conn.remote_id();
        if self.0.door.is_none() && !self.0.expected.lock().unwrap().contains(&id) {
            // They retry, by which time we may have been introduced.
            conn.close(CLOSE_NOT_EXPECTED.into(), b"not expected");
            return Ok(());
        }
        if let Err(e) = self.answer_call(conn.clone()).await {
            log::info!("call from {}: {e:#}", id.fmt_short());
            conn.close(CLOSE_BROKEN.into(), b"broken");
        }
        Ok(())
    }

    async fn shutdown(&self) {
        self.hang_up();
    }
}

async fn send_video(conn: &Connection, queue: &VideoQueue) -> Result<()> {
    let mut stream: Option<SendStream> = None;
    loop {
        let frame = queue.pop().await;
        if frame.key {
            if let Some(mut old) = stream.take() {
                old.finish().ok();
            }
            stream = Some(conn.open_uni().await?);
        }
        // Without one, this frame belongs to a group already abandoned.
        let Some(s) = &mut stream else { continue };
        tokio::select! {
            biased;
            _ = queue.overrun.notified() => {
                s.reset(0u32.into()).ok();
                stream = None;
                // The keyframe that caused the overrun must still go out.
                if frame.key {
                    let mut s = conn.open_uni().await?;
                    write_video(&mut s, &frame).await?;
                    stream = Some(s);
                }
            }
            r = write_video(s, &frame) => r?,
        }
    }
}

async fn write_video(send: &mut SendStream, frame: &VideoFrame) -> Result<()> {
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&(frame.data.len() as u32).to_be_bytes());
    head[4] = frame.key as u8;
    send.write_all(&head).await?;
    send.write_all(&frame.data).await?;
    Ok(())
}

async fn receive_video(conn: &Connection, peer: EndpointId, sink: &CallSink) -> Result<()> {
    loop {
        // One group at a time: the sender ends or resets each before the next.
        let mut stream = conn.accept_uni().await?;
        loop {
            match read_video(&mut stream).await {
                Ok(Some(frame)) => sink(CallEvent::Video { peer, frame }),
                Ok(None) => break,
                Err(e) => {
                    log::debug!("video group from {} cut short: {e:#}", peer.fmt_short());
                    break;
                }
            }
        }
    }
}

/// The next frame, or `None` at the end of the group.
async fn read_video(recv: &mut RecvStream) -> Result<Option<VideoFrame>> {
    let mut head = [0u8; 5];
    match recv.read_exact(&mut head).await {
        Ok(()) => {}
        Err(iroh::endpoint::ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    ensure!(len <= MAX_VIDEO_FRAME, "{len}-byte video frame");
    let mut data = vec![0u8; len];
    recv.read_exact(&mut data).await?;
    Ok(Some(VideoFrame {
        key: head[4] != 0,
        data: data.into(),
    }))
}

async fn write_control(send: &mut SendStream, msg: &Control) -> Result<()> {
    let json = serde_json::to_vec(msg)?;
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&(json.len() as u32).to_be_bytes());
    frame.extend_from_slice(&json);
    send.write_all(&frame).await?;
    Ok(())
}

async fn read_control(recv: &mut RecvStream) -> Result<Control> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= MAX_CONTROL_LEN, "{len}-byte control message");
    let mut json = vec![0u8; len];
    recv.read_exact(&mut json).await?;
    Ok(serde_json::from_slice(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(key: bool) -> VideoFrame {
        VideoFrame {
            key,
            data: Bytes::from_static(b"x"),
        }
    }

    #[test]
    fn clock_offset_trusts_the_fastest_round_trip() {
        let mut clock = ClockSync::default();
        assert_eq!(clock.offset_us(), None);
        // Their clock is 5000 ahead. A slow, lopsided trip misjudges it...
        clock.observe(0, 5_000 + 90_000, 100_000);
        assert_eq!(clock.offset_us(), Some(45_000));
        // ...and a quick symmetric one corrects it.
        clock.observe(200_000, 206_000, 202_000);
        assert_eq!(clock.offset_us(), Some(5_000));
        // A clock stepped backwards mid-flight is ignored.
        clock.observe(300_000, 0, 200_000);
        assert_eq!(clock.offset_us(), Some(5_000));
    }

    #[tokio::test]
    async fn greetings_work_with_versions_that_have_no_chat() {
        #[derive(Serialize, Deserialize)]
        enum Before {
            Hello { name: String, addr: EndpointAddr },
        }
        let addr = crate::bind_endpoint(true).await.unwrap().addr();
        let name = "Ana".to_string();
        let theirs = Before::Hello {
            name: name.clone(),
            addr: addr.clone(),
        };
        let theirs = serde_json::from_slice(&serde_json::to_vec(&theirs).unwrap()).unwrap();
        assert!(matches!(theirs, Control::Hello { chats: false, .. }));
        let chats = true;
        let ours = Control::Hello {
            name,
            addr,
            chats,
            waits: true,
            pass: Some("pass".into()),
            proof: None,
        };
        let ours = serde_json::to_vec(&ours).unwrap();
        assert!(serde_json::from_slice::<Before>(&ours).is_ok());
    }

    /// They give up on a greeting after a few seconds, and call again.
    #[tokio::test(flavor = "multi_thread")]
    async fn versions_that_cannot_wait_still_have_to_knock() {
        let host = crate::bind_endpoint(true).await.unwrap();
        let call = Call::new(host.clone(), "Hana", true, None, Arc::new(|_| {}));
        let router = iroh::protocol::Router::builder(host.clone())
            .accept(CALL_ALPN, call.clone())
            .spawn();
        let port = host.bound_sockets()[0].port();
        let addr = EndpointAddr::new(host.id())
            .with_ip_addr(std::net::SocketAddr::from(([127, 0, 0, 1], port)));
        let old = crate::bind_endpoint(true).await.unwrap();
        let dial = async || {
            let conn = old.connect(addr.clone(), CALL_ALPN).await.unwrap();
            let (mut send, recv) = conn.open_bi().await.unwrap();
            let hello = serde_json::json!({ "Hello": { "name": "Olu", "addr": old.addr() } });
            let json = serde_json::to_vec(&hello).unwrap();
            let len = (json.len() as u32).to_be_bytes();
            send.write_all(&[&len[..], &json].concat()).await.unwrap();
            (conn, send, recv)
        };
        let (conn, _send, mut recv) = dial().await;
        let silence = tokio::time::timeout(Duration::from_millis(1500), read_control(&mut recv));
        assert!(silence.await.is_err(), "it would hang up on anything else");
        conn.close(CLOSE_BROKEN.into(), b"broken");
        tokio::time::sleep(Duration::from_millis(300)).await;
        // It's still at the door, though not connected.
        assert_eq!(call.knocks()[0].name, "Olu");
        assert!(!call.may_send(None));
        call.admit(old.id()).unwrap();
        let (_conn, _send, mut recv) = dial().await;
        let greeting = read_control(&mut recv).await.unwrap();
        assert!(matches!(greeting, Control::Hello { .. }));
        // It has no pass to show.
        assert!(call.may_send(None) && !call.may_send(Some("guess")));
        router.shutdown().await.unwrap();
    }

    #[test]
    fn video_starts_at_a_keyframe_and_skips_when_behind() {
        let q = VideoQueue::default();
        assert!(q.push(frame(false)));
        assert!(q.frames.lock().unwrap().frames.is_empty());

        assert!(q.push(frame(true)));
        for _ in 1..MAX_VIDEO_BACKLOG {
            assert!(q.push(frame(false)));
        }
        // One too many: drop it all and ask for a keyframe, once.
        assert!(!q.push(frame(false)));
        assert!(q.push(frame(false)));
        assert!(q.frames.lock().unwrap().frames.is_empty());
        assert!(q.push(frame(true)));
        assert_eq!(q.frames.lock().unwrap().frames.len(), 1);
    }
}
