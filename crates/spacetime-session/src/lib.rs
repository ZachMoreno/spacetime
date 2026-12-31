//! A whole recording studio, minus the window.
//!
//! [`Studio`] ties the pieces together: devices, the live call, recording, and
//! collecting everyone's files on the host. The app is a thin layer of buttons
//! over it, and because it needs no window, tests can run entire sessions.
//!
//! ```text
//!   microphone ─┬─▶ recording ──▶ disk ──▶ upload to host
//!               └─▶ call audio ─▶ everyone
//!   camera ─────┬─▶ recording (full quality)
//!               └─▶ call video (small)
//! ```
//!
//! The two branches share a device and nothing else. Whatever the call goes
//! through, the recording doesn't notice.
//!
//! Recording follows the host: its "recording" state reaches every guest, and
//! their studios start and stop to match, including anyone who joins late.

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
#[cfg(feature = "devices")]
use spacetime_capture::{CpalSource, Speakers};
use spacetime_capture::{Mic, MicTap, SineSource, Source};
use spacetime_core::manifest::SampleFormat;
use spacetime_mix::LiveAudio;
use spacetime_record::{
    Collector, CollectorHandle, Pace, Received, RecordedTrack, Recorder, RecorderConfig, Upload,
    UploadStatus,
};
use spacetime_wormhole::{
    CallEvent, ChatItem, DeviceInfo, EndpointAddr, EndpointId, Node, NodeConfig, PresenceState,
    TransferProgress, Vouch, bind_endpoint, clean_name,
};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

pub mod camera;
mod chat;
mod edit;
mod film;
mod fmp4;
mod mix;
mod outgoing;
mod past;
mod pictures;
mod player;
mod previews;
#[cfg(feature = "devices")]
mod ringtone;
mod shelf;
mod video;
pub use camera::{Camera, CameraName, CameraSystem, locate_helper};
use chat::Chat;
pub use chat::{MessageView, ReactionView};
pub use edit::{Clip, Edit, EditorView, LaneView, TrackView};
pub use mix::Span;
use outgoing::{LinkView, Outgoing};
pub use past::PastSession;
pub use pictures::Pictures;
use player::Player;
pub use player::{PLAYER, Playback};
use previews::Previews;
use shelf::Take;
pub use shelf::{FileState, FileView};
#[cfg(feature = "devices")]
pub use spacetime_capture::restart_audio;
pub use video::ME;
use video::{VideoIn, VideoOut};

/// How often presence is refreshed and the network's health considered.
const HEARTBEAT: Duration = Duration::from_millis(100);
/// How long someone who dropped out stays on screen, in case they're back.
const MISSED_FOR: Duration = Duration::from_secs(20);
/// Extra round-trip time that means our own upload is hurting the call.
const SUFFERING: Duration = Duration::from_millis(120);

#[derive(Clone, Debug)]
pub struct Options {
    /// Recordings go here, in a folder per hosted session.
    pub out_dir: PathBuf,
    /// The `spacetime-encoder` helper. Without one there is no camera.
    pub encoder: PathBuf,
    /// Used instead of the helper, where the app reaches cameras itself.
    pub cameras: Option<Arc<dyn CameraSystem>>,
    /// Stay on this machine: no relays, no discovery. For tests.
    pub local: bool,
    /// Use a generated tone and test pattern instead of real devices.
    pub synthetic: bool,
    /// Recognizes friends who knock, and us when we do.
    pub friends: Option<Arc<dyn Vouch>>,
}

/// Which camera to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraChoice {
    /// The first that works.
    #[default]
    Auto,
    Off,
    Index(u32),
}

/// Devices to use. `None` means the system default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    pub camera: CameraChoice,
}

/// Devices there are to choose from.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Available {
    pub microphones: Vec<String>,
    pub speakers: Vec<String>,
    pub cameras: Vec<CameraName>,
}

/// Someone else in the session.
#[derive(Clone, Debug, Serialize)]
pub struct PersonView {
    pub id: String,
    pub name: String,
    pub is_host: bool,
    /// False while they've dropped out and may return.
    pub connected: bool,
    pub level: f32,
    pub muted: bool,
    pub camera_on: bool,
    pub recording: bool,
    pub devices: Vec<DeviceInfo>,
    pub rtt_ms: u32,
    pub relayed: bool,
    /// Fraction of their voice lost on the way here.
    pub loss: f32,
    /// Their app is recent enough to have a chat.
    pub chats: bool,
}

/// Everything a UI shows.
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    /// `None` outside a session.
    pub session: Option<SessionView>,
    pub microphone: Option<String>,
    pub level: f32,
    /// On the call, or for the next one.
    pub muted: bool,
    pub camera_on: bool,
    /// Why a device isn't working, by kind.
    pub device_problems: BTreeMap<&'static str, String>,
    pub recording: bool,
    /// What has gone wrong with the recording under way.
    pub recording_problems: Vec<String>,
    /// Our own uploads that haven't finished, and why if they are stuck.
    pub uploading: Option<TransferProgress>,
    pub upload_problem: Option<String>,
    pub saved: Option<Saved>,
    /// Everything recorded in this session, or in the last one until another
    /// begins. Everyone's for the host; for a guest, only their own.
    pub files: Vec<FileView>,
    /// They are from a session of our own.
    pub hosted: bool,
    pub playback: Option<Playback>,
}

/// How far we've got into a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Entry {
    Connecting,
    /// Until `host` lets us in.
    Waiting {
        host: String,
    },
    /// The host turned us away.
    Denied,
    Inside,
}

/// Someone who would like to be let in.
#[derive(Clone, Debug, Serialize)]
pub struct KnockView {
    pub id: String,
    /// What they call themselves, which could be anything.
    pub name: String,
    /// Which friend they've proven to be.
    pub friend: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionView {
    pub code: String,
    pub hosting: bool,
    pub name: String,
    /// A guest whose host has ended the session.
    pub over: bool,
    pub entry: Entry,
    /// For the host to [answer](Studio::answer), longest waiting first.
    pub knocks: Vec<KnockView>,
    pub people: Vec<PersonView>,
    /// Our own connection, while there's someone to measure it with.
    pub link: Option<LinkView>,
    /// Changes whenever [`Studio::chat`] does.
    pub chat_revision: u64,
}

/// The last finished recording.
#[derive(Clone, Debug, Serialize)]
pub struct Saved {
    pub folder: PathBuf,
    pub tracks: usize,
    pub bytes: u64,
    pub problems: Vec<String>,
}

#[derive(Default)]
struct Devices {
    choice: Choice,
    mic: Option<Mic>,
    camera: Option<Camera>,
    problems: BTreeMap<&'static str, String>,
}

struct Person {
    name: String,
    state: PresenceState,
    lost_at: Option<Instant>,
}

type People = Arc<Mutex<BTreeMap<EndpointId, Person>>>;
type Audio = LiveAudio<EndpointId>;

struct Session {
    node: Node,
    name: String,
    code: String,
    /// The host, if that isn't us.
    host: Option<EndpointAddr>,
    over: Arc<Mutex<bool>>,
    entry: Arc<Mutex<Entry>>,
    people: People,
    outgoing: Mutex<Outgoing<EndpointId>>,
    chat: Arc<Mutex<Chat>>,
    collector: Option<CollectorHandle>,
    dir: PathBuf,
    audio: Arc<Audio>,
    mic_tap: Option<MicTap>,
    #[cfg(feature = "devices")]
    speakers: Option<Speakers>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.tasks.iter().for_each(|t| t.abort());
    }
}

struct Inner {
    options: Options,
    pictures: Pictures,
    video: VideoOut,
    muted: AtomicBool,
    /// Locked in this order, when more than one is needed.
    session: AsyncMutex<Option<Session>>,
    recorder: AsyncMutex<Option<Recorder>>,
    devices: AsyncMutex<Devices>,
    /// Our own finished recordings, and their uploads.
    takes: Mutex<Vec<Take>>,
    /// What guests had sent when the last session we hosted ended.
    received: Mutex<Vec<Received>>,
    /// The folder of the session we host, or last hosted.
    hosted: Mutex<Option<PathBuf>>,
    player: AsyncMutex<Option<Player>>,
    #[cfg(feature = "devices")]
    ringing: AsyncMutex<Option<spacetime_capture::Speakers>>,
    previews: Previews,
    saved: Mutex<Option<Saved>>,
    pace: Pace,
}

/// The app's one studio. Cheap to clone; must be created inside a tokio
/// runtime.
#[derive(Clone)]
pub struct Studio(Arc<Inner>);

/// Readable and unique, so two people pressing record at once don't collide.
fn new_id() -> String {
    let nonce = RandomState::new().hash_one(0u8) as u16;
    let now = chrono::Local::now().format("%Y%m%d-%H%M%S");
    format!("{now}-{nonce:04x}")
}

/// What the host reads out to guests: its id, or `id@ip:port` when there is no
/// discovery to look the address up.
fn code_for(addr: &EndpointAddr, local: bool) -> String {
    match addr.ip_addrs().next().filter(|_| local) {
        Some(ip) => format!("{}@{ip}", addr.id),
        None => addr.id.to_string(),
    }
}

fn parse_code(code: &str) -> Result<EndpointAddr> {
    let code = code.trim();
    let (id, ip) = match code.split_once('@') {
        Some((id, ip)) => (id, Some(ip)),
        None => (code, None),
    };
    let wrong = "That invite code isn't right. Paste the whole code from the host.";
    let mut addr = EndpointAddr::new(id.parse().map_err(|_| anyhow!(wrong))?);
    if let Some(ip) = ip {
        addr = addr.with_ip_addr(ip.parse().map_err(|_| anyhow!(wrong))?);
    }
    Ok(addr)
}

impl Studio {
    pub fn new(options: Options) -> Self {
        let pictures = Pictures::default();
        let studio = Self(Arc::new(Inner {
            video: VideoOut::start(pictures.clone()),
            muted: AtomicBool::new(false),
            pictures,
            options,
            session: AsyncMutex::default(),
            recorder: AsyncMutex::default(),
            devices: AsyncMutex::default(),
            takes: Mutex::default(),
            received: Mutex::default(),
            hosted: Mutex::default(),
            player: AsyncMutex::default(),
            #[cfg(feature = "devices")]
            ringing: AsyncMutex::default(),
            previews: Previews::default(),
            saved: Mutex::default(),
            pace: Pace::default(),
        }));
        tokio::spawn(heartbeat(Arc::downgrade(&studio.0)));
        studio
    }

    pub fn pictures(&self) -> &Pictures {
        &self.0.pictures
    }

    /// Devices to choose from.
    pub async fn available(&self) -> Available {
        let options = self.0.options.clone();
        blocking(move || {
            let mut found = Available {
                cameras: match &options.cameras {
                    Some(system) => system.list(),
                    None => camera::list(&options.encoder),
                },
                ..Default::default()
            };
            #[cfg(feature = "devices")]
            if !options.synthetic {
                found.microphones = spacetime_capture::input_names();
                found.speakers = spacetime_capture::output_names();
            }
            if options.synthetic {
                found.microphones = vec!["Synthetic tone".into()];
                found.cameras = vec![CameraName {
                    index: 0,
                    name: "Synthetic pattern".into(),
                }];
            }
            Ok(found)
        })
        .await
        .unwrap_or_default()
    }

    /// Open these devices and close any others. Problems with individual
    /// devices are reported in the snapshot, since the rest still work.
    pub async fn choose(&self, choice: Choice) -> Result<()> {
        let mut session = self.0.session.lock().await;
        let recording = self.0.recorder.lock().await.is_some();
        let mut devices = self.0.devices.lock().await;
        let new_mic = devices.mic.is_none() || choice.microphone != devices.choice.microphone;
        let dead_camera = devices
            .camera
            .as_ref()
            .is_some_and(|c| c.failure().is_some());
        let new_camera = choice.camera != devices.choice.camera
            || dead_camera
            || (devices.camera.is_none() && choice.camera != CameraChoice::Off);
        ensure!(
            !recording || !(new_mic || new_camera),
            "Stop recording before changing the microphone or camera."
        );

        if new_mic {
            if let Some(session) = session.as_mut() {
                session.mic_tap = None;
            }
            // Closed first: some systems won't open a device twice.
            devices.mic = None;
            let (name, synthetic) = (choice.microphone.clone(), self.0.options.synthetic);
            let opened = blocking(move || open_mic(name.as_deref(), synthetic)).await;
            devices.mic = keep(&mut devices.problems, "microphone", opened);
        }
        if new_camera {
            devices.camera = None;
            self.0.pictures.clear(ME);
            devices.problems.remove("camera");
            let index = match choice.camera {
                CameraChoice::Off => None,
                CameraChoice::Auto => Some(None),
                CameraChoice::Index(n) => Some(Some(n)),
            };
            if let Some(index) = index {
                let (options, video) = (self.0.options.clone(), self.0.video.clone());
                let opened = blocking(move || {
                    let show = move |picture| video.picture(picture);
                    if let Some(system) = &options.cameras {
                        return Ok(Camera::open_builtin(system.as_ref(), index, show)?);
                    }
                    ensure!(options.encoder.exists(), "this build has no video support");
                    Ok(Camera::open(
                        &options.encoder,
                        index,
                        options.synthetic,
                        show,
                    )?)
                })
                .await;
                devices.camera = keep(&mut devices.problems, "camera", opened);
            }
        }
        let new_speaker = choice.speaker != devices.choice.speaker;
        devices.choice = choice;
        if let Some(session) = session.as_mut() {
            connect_devices(session, &mut devices, new_mic, new_speaker).await;
        }
        Ok(())
    }

    /// Start a session of our own. Returns the code that lets others in.
    pub async fn host(&self, name: String) -> Result<String> {
        self.enter(name, None).await
    }

    /// Knock on the session `code` belongs to. We're in once the host says so.
    pub async fn join(&self, name: String, code: &str) -> Result<()> {
        let host = parse_code(code)?;
        self.enter(name, Some(host)).await.map(drop)
    }

    async fn enter(&self, name: String, host: Option<EndpointAddr>) -> Result<String> {
        let name = name.trim().to_string();
        ensure!(!name.is_empty(), "Enter your name first.");
        let mut session = self.0.session.lock().await;
        ensure!(session.is_none(), "Already in a session.");

        let options = &self.0.options;
        let mut dir = options.out_dir.clone();
        let (mut collector, mut recordings) = (None, None);
        if host.is_none() {
            dir = dir.join(format!("{}{}", past::PREFIX, new_id()));
            let (handle, receiver) = Collector::shared(&dir)?;
            (collector, recordings) = (Some(handle), Some(receiver));
        }

        // The engine needs the call to send to, which needs the engine to
        // deliver to. The call holds it weakly, so leaving frees both.
        let call = Arc::new(OnceLock::<spacetime_wormhole::Call>::new());
        let audio = {
            let call = call.clone();
            Arc::new(LiveAudio::start(move |packet| {
                if let Some(call) = call.get() {
                    call.send_audio(packet);
                }
            })?)
        };
        audio.set_muted(self.0.muted.load(Ordering::Relaxed));
        let people = People::default();
        let (events_tx, events) = mpsc::unbounded_channel();
        let on_call = {
            let audio = Arc::downgrade(&audio);
            let (video_out, call) = (self.0.video.clone(), Arc::downgrade(&call));
            let video_in = VideoIn::new(self.0.pictures.clone());
            Arc::new(move |event: CallEvent| match event {
                CallEvent::Audio { peer, packet } => {
                    if let Some(audio) = audio.upgrade() {
                        audio.receive(peer, packet);
                    }
                }
                CallEvent::Video { peer, frame } => {
                    let call = call.upgrade();
                    if let Some(call) = call.as_ref().and_then(|c| c.get())
                        && !video_in.receive(peer, frame, call)
                    {
                        call.want_keyframe(peer);
                    }
                }
                CallEvent::KeyframeWanted => video_out.want_keyframe(),
                other => {
                    if let CallEvent::Left { peer, .. } = &other {
                        video_in.left(*peer);
                        if let Some(audio) = audio.upgrade() {
                            audio.left(*peer);
                        }
                    }
                    let _ = events_tx.send(other);
                }
            })
        };
        let endpoint = bind_endpoint(options.local).await?;
        let node = Node::spawn(
            endpoint,
            options.local,
            NodeConfig {
                name: name.clone(),
                on_call,
                recordings,
                friends: options.friends.clone(),
            },
        );
        let _ = call.set(node.call().clone());
        let code = match &host {
            Some(host) => code_for(host, options.local),
            None => match node.addr().await {
                Ok(addr) => code_for(&addr, options.local),
                Err(e) => {
                    node.close().await;
                    let _ = std::fs::remove_dir(&dir);
                    return Err(e.context("Couldn't start a session"));
                }
            },
        };

        let over = Arc::new(Mutex::new(false));
        let entry = Arc::new(Mutex::new(match host {
            Some(_) => Entry::Connecting,
            None => Entry::Inside,
        }));
        let chat = Arc::new(Mutex::new(Chat::new(node.id(), &name)));
        let follow = tokio::spawn(follow(
            Arc::downgrade(&self.0),
            host.as_ref().map(|h| h.id),
            people.clone(),
            (over.clone(), entry.clone()),
            (chat.clone(), node.call().clone()),
            events,
        ));
        let mut new = Session {
            node,
            name,
            code: code.clone(),
            host: host.clone(),
            over,
            entry,
            people,
            outgoing: Mutex::default(),
            chat,
            collector,
            dir,
            audio,
            mic_tap: None,
            #[cfg(feature = "devices")]
            speakers: None,
            // Keeps the call reachable from the callbacks until we leave.
            tasks: vec![
                follow,
                tokio::spawn(async move {
                    let _call = call;
                    std::future::pending::<()>().await
                }),
            ],
        };
        connect_devices(&mut new, &mut *self.0.devices.lock().await, true, true).await;
        self.0.video.set_call(Some(new.node.call().clone()));
        if let Some(host) = host {
            new.node.call().join(host);
        }
        // The last session's files make way, except what is still being sent.
        *self.0.player.lock().await = None;
        self.0.received.lock().unwrap().clear();
        self.0.previews.clear();
        self.0.takes.lock().unwrap().retain(Take::is_sending);
        *self.0.hosted.lock().unwrap() = new.collector.is_some().then(|| new.dir.clone());
        *session = Some(new);
        Ok(code)
    }

    /// Leave, or as host, end the session. Finishes any recording first. Our
    /// own uploads carry on; guests' uploads to us can't.
    pub async fn leave(&self) -> Result<()> {
        // Its controls are in the session.
        self.close_player().await;
        let stopped = self.stop_recording().await;
        let Some(mut session) = self.0.session.lock().await.take() else {
            return stopped;
        };
        self.0.video.set_call(None);
        session.mic_tap = None;
        session.node.close().await;
        if let Some(collector) = session.collector.take() {
            let received = collector.finalize().await?;
            *self.0.received.lock().unwrap() = received;
            // Only succeeds if nothing was ever recorded.
            let _ = std::fs::remove_dir(&session.dir);
        }
        stopped
    }

    /// Ring for a call, or stop. Quiet is no reason to miss one, so a speaker
    /// that can't be opened is only noted.
    #[cfg(feature = "devices")]
    pub async fn ring(&self, on: bool) {
        let mut ringing = self.0.ringing.lock().await;
        if !on {
            *ringing = None;
        } else if ringing.is_none() && !self.0.options.synthetic {
            let speaker = self.0.devices.lock().await.choice.speaker.clone();
            let open = move || {
                let speakers =
                    spacetime_capture::Speakers::open(speaker.as_deref(), ringtone::fill);
                speakers.map_err(anyhow::Error::from)
            };
            match blocking(open).await {
                Ok(open) => *ringing = Some(open),
                Err(e) => log::warn!("ringing: {e:#}"),
            }
        }
    }

    #[cfg(not(feature = "devices"))]
    pub async fn ring(&self, _: bool) {}

    /// Which guest of the session we are.
    pub async fn id(&self) -> Option<String> {
        let session = self.0.session.lock().await;
        session.as_ref().map(|s| s.node.id().to_string())
    }

    /// As host, let someone in, or turn them away. They needn't have knocked yet.
    pub async fn answer(&self, id: &str, admit: bool) -> Result<()> {
        let session = self.0.session.lock().await;
        let session = session.as_ref().context("Not in a session.")?;
        let peer = id.parse().context("There's nobody by that id.")?;
        let call = session.node.call();
        if admit {
            call.admit(peer)
        } else {
            call.deny(peer);
            Ok(())
        }
    }

    /// Change our name in this session. A recording under way keeps the old one.
    pub async fn rename(&self, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter your name first.");
        let mut session = self.0.session.lock().await;
        let session = session.as_mut().context("Not in a session.")?;
        session.name = name.to_string();
        let mut chat = session.chat.lock().unwrap();
        let me = chat.me();
        chat.name(me, name);
        Ok(())
    }

    /// Everything said in this session's chat, oldest first.
    pub async fn chat(&self) -> Vec<MessageView> {
        let session = self.0.session.lock().await;
        session
            .as_ref()
            .map(|s| s.chat.lock().unwrap().view())
            .unwrap_or_default()
    }

    /// Say something in the chat.
    pub async fn say(&self, text: &str) -> Result<()> {
        self.tell(|chat| chat.say(text)).await
    }

    /// React to a message in the chat, or take that back.
    pub async fn react(&self, message: &str, emoji: &str, on: bool) -> Result<()> {
        self.tell(|chat| chat.react(message, emoji, on)).await
    }

    async fn tell(&self, change: impl FnOnce(&mut Chat) -> Result<ChatItem>) -> Result<()> {
        let session = self.0.session.lock().await;
        let session = session.as_ref().context("Not in a session.")?;
        // Kept first, so that whoever connects meanwhile is told one way or the other.
        let item = change(&mut session.chat.lock().unwrap())?;
        session.node.call().send_chat(None, &item);
        Ok(())
    }

    /// Outside a session, this is how the next one starts.
    pub async fn mute(&self, muted: bool) {
        let session = self.0.session.lock().await;
        self.0.muted.store(muted, Ordering::Relaxed);
        if let Some(session) = session.as_ref() {
            session.audio.set_muted(muted);
        }
    }

    /// Record our microphone and camera. When hosting, everyone else's studio
    /// follows.
    pub async fn start_recording(&self) -> Result<()> {
        let session = self.0.session.lock().await;
        let mut recorder = self.0.recorder.lock().await;
        if recorder.is_some() {
            return Ok(());
        }
        let session = session.as_ref().context("Not in a session.")?;
        let devices = self.0.devices.lock().await;
        let mic = devices
            .mic
            .as_ref()
            .context("There is no microphone to record.")?;
        let mut sources = vec![mic.source()];
        if let Some(camera) = devices.camera.as_ref().filter(|c| c.failure().is_none()) {
            sources.push(camera.source());
        }
        // It would end up in the recording.
        *self.0.player.lock().await = None;
        let mut cfg = RecorderConfig::new(new_id(), &session.name, &session.dir)
            .local_transport(self.0.options.local);
        cfg.pace = self.0.pace.clone();
        if let Some(host) = &session.host {
            let links = session.node.call().links();
            cfg.clock_offset_ms = links
                .iter()
                .find(|l| l.peer == host.id)
                .and_then(|l| l.clock_offset_us)
                .map_or(0, |us| us / 1000);
            cfg = cfg.with_host(host.clone());
            cfg.pass = session.node.call().pass();
        }
        *recorder = Some(Recorder::start(cfg, sources).await?);
        *self.0.saved.lock().unwrap() = None;
        Ok(())
    }

    /// Stop and finalize the files. Uploading continues in the background.
    pub async fn stop_recording(&self) -> Result<()> {
        // Held throughout, so nothing starts another until this one is saved.
        let mut slot = self.0.recorder.lock().await;
        let Some(recorder) = slot.take() else {
            return Ok(());
        };
        let (mut take, folder) = (Take::of(&recorder), recorder.folder().to_path_buf());
        let finished = recorder.stop().await?;
        take.finish(&finished.manifest, finished.upload);
        *self.0.saved.lock().unwrap() = Some(Saved {
            folder,
            tracks: take.tracks.len(),
            bytes: take.tracks.iter().map(|t| t.bytes).sum(),
            problems: finished.problems,
        });
        self.0.takes.lock().unwrap().push(take);
        Ok(())
    }

    /// Sessions we hosted before, newest first.
    pub async fn past(&self) -> Result<Vec<PastSession>> {
        let dir = self.0.options.out_dir.clone();
        blocking(move || Ok(past::list(&dir))).await
    }

    /// Go back to the recordings of a session we hosted before, as if it had
    /// just ended.
    pub async fn reopen(&self, id: &str) -> Result<()> {
        // Held, so that another can't begin meanwhile.
        let session = self.0.session.lock().await;
        ensure!(session.is_none(), "Leave this session first.");
        let dir = past::folder(&self.0.options.out_dir, id)?;
        let from = dir.clone();
        let (ours, received) = blocking(move || past::open(&from)).await?;
        *self.0.player.lock().await = None;
        self.0.previews.clear();
        let mut takes = self.0.takes.lock().unwrap();
        takes.retain(Take::is_sending);
        takes.extend(ours);
        *self.0.received.lock().unwrap() = received;
        *self.0.hosted.lock().unwrap() = Some(dir);
        *self.0.saved.lock().unwrap() = None;
        Ok(())
    }

    /// Play one of the files from the session we host, or last hosted. A
    /// camera comes with the sound of the same person's microphone. Starts
    /// `from` this far through, between 0 and 1.
    pub async fn play(&self, file: &str, from: f64) -> Result<()> {
        let session = self.0.session.lock().await;
        let recorder = self.0.recorder.lock().await;
        ensure!(
            recorder.is_none(),
            "Stop recording first, or it would record the playback."
        );
        let dir = self.0.hosted.lock().unwrap().clone();
        let dir = dir.context("Only the host can play files here.")?;
        let reel = {
            let takes = self.0.takes.lock().unwrap();
            let received = self.received(session.as_ref());
            shelf::reel(file, &dir, &takes, &received).context("That file isn't here.")?
        };
        let devices = self.0.devices.lock().await;
        let (speaker, pictures) = (devices.choice.speaker.clone(), self.0.pictures.clone());
        let aloud = !self.0.options.synthetic;
        let mut player = self.0.player.lock().await;
        // Closed first: some systems won't open a device twice.
        *player = None;
        *player =
            Some(blocking(move || Player::start(reel, from, speaker, aloud, pictures)).await?);
        Ok(())
    }

    /// How loud a listed microphone file is throughout, as bars from 0 to 255.
    /// Covers what is here so far; empty if that's nothing.
    pub async fn waveform(&self, file: &str) -> Result<Vec<u8>> {
        let (path, track) = self.locate(file).await?;
        let params = track.audio.context("That file has no sound.")?;
        let previews = self.0.previews.clone();
        blocking(move || Ok(previews.waveform(path, params))).await
    }

    /// Pictures from throughout a listed camera file, side by side in a JPEG.
    /// Covers what is here so far; empty if that's nothing.
    pub async fn filmstrip(&self, file: &str) -> Result<Vec<u8>> {
        let (path, track) = self.locate(file).await?;
        ensure!(track.audio.is_none(), "That file has no pictures.");
        let previews = self.0.previews.clone();
        blocking(move || previews.filmstrip(path)).await
    }

    /// How loud a listed microphone file is, 20 times a second. Each is a byte:
    /// 0 for -54 dB and below, 255 for full scale.
    pub async fn loudness(&self, file: &str) -> Result<Vec<u8>> {
        let (path, track) = self.locate(file).await?;
        let params = track.audio.context("That file has no sound.")?;
        let previews = self.0.previews.clone();
        blocking(move || Ok(previews.loudness(path, params))).await
    }

    /// Everyone's part of recording `take`, lined up, with the edit made of it
    /// so far. Only for the session we host, or last hosted.
    pub async fn open_edit(&self, take: usize) -> Result<EditorView> {
        let (files, dir) = self.lanes(take).await?;
        blocking(move || {
            let lanes = edit::lanes(&files, &dir);
            ensure!(!lanes.is_empty(), "There's nothing in that recording.");
            // One that can't be read is left alone, until there's another.
            let saved = std::fs::read(edit::edit_path(&dir, take)).ok();
            let saved = saved.and_then(|json| serde_json::from_slice::<Edit>(&json).ok());
            let saved = saved.filter(|e| e.check(&lanes).is_ok());
            Ok(EditorView {
                take,
                edit: saved.unwrap_or_else(|| edit::untouched(&lanes)),
                lanes,
            })
        })
        .await
    }

    /// Keep an edit, beside the recordings. They are never changed.
    pub async fn save_edit(&self, take: usize, edit: Edit) -> Result<()> {
        let (files, dir) = self.lanes(take).await?;
        blocking(move || {
            edit.check(&edit::lanes(&files, &dir))?;
            let path = edit::edit_path(&dir, take);
            let unfinished = path.with_extension("json.tmp");
            std::fs::write(&unfinished, serde_json::to_vec_pretty(&edit)?)?;
            Ok(std::fs::rename(unfinished, path)?)
        })
        .await
        .context("Can't save the edit")
    }

    /// Play an edit from `at` seconds, or have it ready there.
    pub async fn play_edit(&self, take: usize, edit: Edit, at: f64, playing: bool) -> Result<()> {
        let (files, dir) = self.lanes(take).await?;
        // Held, so that a recording can't begin meanwhile.
        let recorder = self.0.recorder.lock().await;
        ensure!(
            recorder.is_none(),
            "Stop recording first, or it would record the playback."
        );
        let devices = self.0.devices.lock().await;
        let (speaker, pictures) = (devices.choice.speaker.clone(), self.0.pictures.clone());
        let aloud = !self.0.options.synthetic;
        let mut player = self.0.player.lock().await;
        let program = blocking(move || {
            let lanes = edit::lanes(&files, &dir);
            edit.program(take, &lanes, &files, &dir)
        })
        .await?;
        // Closed first: some systems won't open a device twice.
        *player = None;
        let start = move || Player::run(program, at, playing, speaker, aloud, pictures);
        *player = Some(blocking(start).await?);
        Ok(())
    }

    /// Mix an edit's sound down to a new WAV file, and say where it is.
    pub async fn export_edit(&self, take: usize, edit: Edit) -> Result<PathBuf> {
        let (files, dir) = self.lanes(take).await?;
        blocking(move || {
            let lanes = edit::lanes(&files, &dir);
            edit.check(&lanes)?;
            let sounds = edit.sounds(&lanes, &files, &dir)?;
            ensure!(!sounds.is_empty(), "There's no sound in this edit.");
            let path = edit::export_path(&dir, take);
            mix::export(sounds, edit.seconds(), &path)?;
            Ok(path)
        })
        .await
    }

    /// The files of one of our recordings, and the folder they're in.
    async fn lanes(&self, take: usize) -> Result<(Vec<edit::LaneFiles>, PathBuf)> {
        let session = self.0.session.lock().await;
        let recorder = self.0.recorder.lock().await;
        ensure!(recorder.is_none(), "Stop recording first.");
        let dir = self.0.hosted.lock().unwrap().clone();
        let dir = dir.context("Only the host can edit recordings.")?;
        let takes = self.0.takes.lock().unwrap();
        let received = self.received(session.as_ref());
        Ok((shelf::lanes(take, &takes, &received), dir))
    }

    async fn locate(&self, file: &str) -> Result<(PathBuf, RecordedTrack)> {
        let session = self.0.session.lock().await;
        let recorder = self.0.recorder.lock().await;
        let hosted = self.0.hosted.lock().unwrap().clone();
        let takes = self.0.takes.lock().unwrap();
        let received = self.received(session.as_ref());
        shelf::locate(
            file,
            hosted.as_deref(),
            &takes,
            recorder.as_ref(),
            &received,
        )
        .context("That file isn't here.")
    }

    /// Resume or pause what is being played.
    pub async fn set_playing(&self, playing: bool) {
        if let Some(player) = &*self.0.player.lock().await {
            player.set_playing(playing);
        }
    }

    pub async fn seek(&self, seconds: f64) {
        if let Some(player) = &*self.0.player.lock().await {
            player.seek(seconds);
        }
    }

    pub async fn close_player(&self) {
        *self.0.player.lock().await = None;
    }

    fn received(&self, session: Option<&Session>) -> Vec<Received> {
        match session.and_then(|s| s.collector.as_ref()) {
            Some(collector) => collector.received(),
            None => self.0.received.lock().unwrap().clone(),
        }
    }

    pub async fn snapshot(&self) -> Snapshot {
        let session = self.0.session.lock().await;
        let recorder = self.0.recorder.lock().await;
        let devices = self.0.devices.lock().await;
        let mut device_problems = devices.problems.clone();
        let camera_failure = devices.camera.as_ref().map(Camera::failure);
        if let Some(Some(why)) = &camera_failure {
            device_problems.insert("camera", why.clone());
        }
        let current = recorder.as_ref().and_then(Recorder::upload);
        let playback = self.0.player.lock().await.as_ref().map(Player::view);
        let received = self.received(session.as_ref());
        let takes = self.0.takes.lock().unwrap();
        let uploads = || {
            takes
                .iter()
                .filter_map(|t| t.upload.as_ref())
                .chain(current)
        };
        let files = shelf::list(&shelf::Shelf {
            me: session.as_ref().map(|s| s.name.as_str()),
            takes: &takes,
            recording: recorder.as_ref(),
            received: &received,
            hosting: self.0.hosted.lock().unwrap().is_some(),
            open: session.is_some(),
        });
        let mut upload_problem = None;
        for upload in uploads() {
            match upload.status() {
                UploadStatus::Connecting(Some(why)) | UploadStatus::Failed(why) => {
                    upload_problem.get_or_insert(why);
                }
                _ => {}
            }
        }
        Snapshot {
            session: session.as_ref().map(Session::view),
            microphone: devices.mic.as_ref().map(|m| m.name().to_string()),
            level: devices.mic.as_ref().map_or(0.0, Mic::level),
            muted: self.0.muted.load(Ordering::Relaxed),
            camera_on: camera_failure == Some(None),
            device_problems,
            recording: recorder.is_some(),
            recording_problems: recorder
                .as_ref()
                .map(Recorder::problems)
                .unwrap_or_default(),
            uploading: total(uploads()),
            upload_problem,
            saved: self.0.saved.lock().unwrap().clone(),
            files,
            hosted: self.0.hosted.lock().unwrap().is_some(),
            playback,
        }
    }
}

impl Session {
    fn view(&self) -> SessionView {
        let links: BTreeMap<_, _> = self
            .node
            .call()
            .links()
            .into_iter()
            .map(|l| (l.peer, l))
            .collect();
        let link =
            self.outgoing
                .lock()
                .unwrap()
                .measure(links.values(), |l| l.peer, Instant::now());
        let heard = self.audio.stats();
        let people = self.people.lock().unwrap();
        let mut people: Vec<_> = people
            .iter()
            .map(|(id, p)| {
                let link = links.get(id);
                let heard = heard.get(id).copied().unwrap_or_default();
                PersonView {
                    id: id.to_string(),
                    name: p.name.clone(),
                    is_host: self.host.as_ref().is_some_and(|h| h.id == *id),
                    connected: p.lost_at.is_none(),
                    level: heard.level,
                    muted: p.state.muted,
                    camera_on: p.state.camera_on,
                    recording: p.state.is_recording,
                    devices: p.state.devices.clone(),
                    rtt_ms: link.map_or(0, |l| l.rtt.as_millis() as u32),
                    relayed: link.is_some_and(|l| l.relayed),
                    loss: heard.loss,
                    chats: link.is_none_or(|l| l.chats),
                }
            })
            .collect();
        people.sort_by(|a, b| (!a.is_host, &a.name, &a.id).cmp(&(!b.is_host, &b.name, &b.id)));
        SessionView {
            code: self.code.clone(),
            hosting: self.host.is_none(),
            name: self.name.clone(),
            over: *self.over.lock().unwrap(),
            entry: self.entry.lock().unwrap().clone(),
            knocks: (self.node.call().knocks().into_iter())
                .map(|k| KnockView {
                    id: k.peer.to_string(),
                    name: k.name,
                    friend: k.friend,
                })
                .collect(),
            people,
            link,
            chat_revision: self.chat.lock().unwrap().revision(),
        }
    }
}

fn total<'a>(uploads: impl Iterator<Item = &'a Upload>) -> Option<TransferProgress> {
    uploads
        .filter(|u| u.status() != UploadStatus::Complete)
        .map(Upload::progress)
        .reduce(|a, b| TransferProgress {
            sent_bytes: a.sent_bytes + b.sent_bytes,
            total_bytes: a.total_bytes + b.total_bytes,
        })
}

fn keep<T>(
    problems: &mut BTreeMap<&'static str, String>,
    kind: &'static str,
    opened: Result<T>,
) -> Option<T> {
    match opened {
        Ok(device) => {
            problems.remove(kind);
            Some(device)
        }
        Err(e) => {
            log::warn!("{kind}: {e:#}");
            problems.insert(kind, format!("{e:#}"));
            None
        }
    }
}

fn open_mic(name: Option<&str>, synthetic: bool) -> Result<Mic> {
    if synthetic {
        let tone: Box<dyn Source> = Box::new(SineSource::tone(48_000, SampleFormat::F32));
        return Ok(Mic::open("Synthetic tone", tone)?);
    }
    #[cfg(feature = "devices")]
    {
        let device = CpalSource::open(name)?;
        let name = device.name();
        Ok(Mic::open(name, Box::new(device))?)
    }
    #[cfg(not(feature = "devices"))]
    {
        let _ = name;
        anyhow::bail!("this build has no audio support")
    }
}

/// Plug whatever has changed into the call.
async fn connect_devices(
    session: &mut Session,
    devices: &mut Devices,
    new_mic: bool,
    new_speaker: bool,
) {
    if new_mic {
        session.mic_tap = devices.mic.as_ref().map(|mic| {
            let mut inlet = session.audio.microphone(mic.params().clone());
            mic.listen(Box::new(move |pcm| inlet.push(&pcm)))
        });
    }
    #[cfg(feature = "devices")]
    if new_speaker {
        session.speakers = None;
        let (audio, name) = (session.audio.clone(), devices.choice.speaker.clone());
        let opened = blocking(move || {
            let opened = Speakers::open(name.as_deref(), |rate, channels| {
                let mut feed = audio.speaker(rate, channels);
                move |out: &mut [f32]| feed.fill(out)
            });
            if opened.is_err() {
                audio.no_speaker();
            }
            Ok(opened?)
        });
        // The synthetic studio is silent: nobody asked to hear a tone.
        session.speakers = if devices.is_synthetic() {
            None
        } else {
            keep(&mut devices.problems, "speaker", opened.await)
        };
    }
    #[cfg(not(feature = "devices"))]
    let _ = new_speaker;
}

impl Devices {
    #[cfg(feature = "devices")]
    fn is_synthetic(&self) -> bool {
        self.mic
            .as_ref()
            .is_some_and(|m| m.name() == "Synthetic tone")
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| anyhow!("device thread panicked: {e}"))?
}

/// Keep track of who is here, and record when the host does.
async fn follow(
    studio: std::sync::Weak<Inner>,
    host: Option<EndpointId>,
    people: People,
    (over, entry): (Arc<Mutex<bool>>, Arc<Mutex<Entry>>),
    (chat, call): (Arc<Mutex<Chat>>, spacetime_wormhole::Call),
    mut events: mpsc::UnboundedReceiver<CallEvent>,
) {
    let mut host_recording = false;
    while let Some(event) = events.recv().await {
        let mut recording = host_recording;
        match event {
            CallEvent::Waiting { host } => *entry.lock().unwrap() = Entry::Waiting { host },
            CallEvent::Denied => *entry.lock().unwrap() = Entry::Denied,
            CallEvent::Joined { peer, name } => {
                if Some(peer) == host {
                    *entry.lock().unwrap() = Entry::Inside;
                }
                let ours = {
                    let mut chat = chat.lock().unwrap();
                    chat.name(peer, &name);
                    chat.ours()
                };
                for item in &ours {
                    call.send_chat(Some(peer), item);
                }
                let mut people = people.lock().unwrap();
                let state = people
                    .remove(&peer)
                    .map_or_else(|| PresenceState::new(peer.to_string()), |p| p.state);
                let person = Person {
                    name,
                    state,
                    lost_at: None,
                };
                people.insert(peer, person);
            }
            CallEvent::Left { peer, hung_up } => {
                if hung_up {
                    people.lock().unwrap().remove(&peer);
                    if Some(peer) == host {
                        *over.lock().unwrap() = true;
                        recording = false;
                    }
                } else if let Some(p) = people.lock().unwrap().get_mut(&peer) {
                    // Losing the host's connection is no reason to stop.
                    p.lost_at = Some(Instant::now());
                }
            }
            CallEvent::State { peer, state } => {
                if Some(peer) == host {
                    recording = state.is_recording;
                }
                if let Some(p) = people.lock().unwrap().get_mut(&peer) {
                    // They may have changed it since they joined.
                    let name = clean_name(&state.name);
                    if !name.trim().is_empty() {
                        chat.lock().unwrap().name(peer, &name);
                        p.name = name;
                    }
                    p.state = *state;
                }
            }
            CallEvent::Chat { peer, item } => chat.lock().unwrap().receive(peer, item),
            _ => {}
        }
        if recording != host_recording {
            host_recording = recording;
            let Some(studio) = studio.upgrade().map(Studio) else {
                return;
            };
            let result = if recording {
                studio.start_recording().await
            } else {
                studio.stop_recording().await
            };
            if let Err(e) = result {
                log::error!("following the host's recording: {e:#}");
                *studio.0.saved.lock().unwrap() = Some(Saved {
                    folder: studio.0.options.out_dir.clone(),
                    tracks: 0,
                    bytes: 0,
                    problems: vec![format!("{e:#}")],
                });
            }
        }
    }
}

/// Tell everyone how we're doing, and keep our upload from spoiling the call.
async fn heartbeat(studio: std::sync::Weak<Inner>) {
    let mut tick = tokio::time::interval(HEARTBEAT);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut told = None;
    // The quickest round trip to each person: what the path is capable of.
    let mut best: BTreeMap<EndpointId, Duration> = BTreeMap::new();
    let mut sent: std::collections::VecDeque<u64> = Default::default();
    loop {
        tick.tick().await;
        let Some(studio) = studio.upgrade() else {
            return;
        };
        let session = studio.session.lock().await;
        let recorder = studio.recorder.lock().await;
        let transfer = {
            let takes = studio.takes.lock().unwrap();
            let current = recorder.as_ref().and_then(Recorder::upload);
            total(
                takes
                    .iter()
                    .filter_map(|t| t.upload.as_ref())
                    .chain(current),
            )
        };
        let Some(session) = session.as_ref() else {
            told = None;
            best.clear();
            studio.pace.adjust(false, 0);
            continue;
        };

        let devices = studio.devices.lock().await;
        let camera_on = devices
            .camera
            .as_ref()
            .is_some_and(|c| c.failure().is_none());
        let mut state = PresenceState::new(session.node.id().to_string());
        state.name = session.name.clone();
        state.is_recording = recorder.is_some();
        state.muted = studio.muted.load(Ordering::Relaxed);
        state.camera_on = camera_on;
        state.devices = devices
            .mic
            .iter()
            .map(|m| DeviceInfo {
                kind: "audio".into(),
                name: m.name().to_string(),
            })
            .collect();
        drop(devices);
        if told.as_ref() != Some(&state) {
            session.node.call().set_state(state.clone());
            told = Some(state);
        }

        let links = session.node.call().links();
        // Compared again every second, for as long as there's a recording.
        if let (Some(recorder), Some(host)) = (recorder.as_ref(), &session.host)
            && let Some(link) = links.iter().find(|l| l.peer == host.id)
            && let Some(ahead) = link.clock_offset_us
        {
            recorder.set_clock_offset_us(ahead);
        }
        let mut suffering = false;
        for link in links.iter().filter(|l| !l.rtt.is_zero()) {
            let best = best.entry(link.peer).or_insert(link.rtt);
            *best = (*best).min(link.rtt);
            suffering |= link.rtt > *best * 2 && link.rtt > *best + SUFFERING;
        }
        sent.push_back(transfer.map_or(0, |t| t.sent_bytes));
        if sent.len() > 20 {
            sent.pop_front();
        }
        let moved = sent
            .back()
            .unwrap_or(&0)
            .saturating_sub(*sent.front().unwrap_or(&0));
        studio
            .pace
            .adjust(suffering, moved * 10 / sent.len() as u64);

        let mut people = session.people.lock().unwrap();
        people.retain(|_, p| p.lost_at.is_none_or(|at| at.elapsed() < MISSED_FOR));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn codes_roundtrip_and_bad_ones_are_explained() {
        let id = bind_endpoint(true).await.unwrap().id();
        let addr = EndpointAddr::new(id).with_ip_addr("127.0.0.1:4000".parse().unwrap());
        assert_eq!(
            parse_code(&format!(" {}\n", code_for(&addr, true))).unwrap(),
            addr
        );
        assert_eq!(
            parse_code(&code_for(&addr, false)).unwrap(),
            EndpointAddr::new(id)
        );
        for bad in ["", "hello", &format!("{id}@nowhere"), &id.to_string()[1..]] {
            assert!(
                parse_code(bad)
                    .unwrap_err()
                    .to_string()
                    .contains("isn't right")
            );
        }
    }
}
