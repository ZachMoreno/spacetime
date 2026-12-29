//! The threads that code and decode the live picture.

use crate::pictures::Pictures;
use spacetime_mix::{Picture, VideoReceiver, VideoSender};
use spacetime_wormhole::{Call, EndpointId, VideoFrame};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};

/// Shared across everyone being sent to, in bits per second.
const TOTAL_BITRATE: u32 = 1_800_000;
const MAX_BITRATE: u32 = 1_000_000;
/// One second of frames.
const BACKLOG: usize = 30;

/// Key for our own picture.
pub const ME: &str = "me";

/// Sends our camera to the call, and shows it to ourselves.
#[derive(Clone)]
pub(crate) struct VideoOut {
    pictures: SyncSender<Picture>,
    call: Arc<Mutex<Option<Call>>>,
    want_key: Arc<AtomicBool>,
}

impl VideoOut {
    pub fn start(show: Pictures) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Picture>(2);
        let this = Self {
            pictures: tx,
            call: Arc::default(),
            want_key: Arc::default(),
        };
        let (call, want_key) = (this.call.clone(), this.want_key.clone());
        std::thread::spawn(move || {
            let mut sender: Option<VideoSender> = None;
            for picture in rx {
                match picture.to_jpeg() {
                    Ok(jpeg) => show.show(ME, jpeg),
                    Err(e) => log::warn!("own picture: {e}"),
                }
                let call = call.lock().unwrap().clone();
                let Some((call, people)) = call.map(|c| (c.links().len(), c)).map(|(n, c)| (c, n))
                else {
                    sender = None;
                    continue;
                };
                if people == 0 {
                    continue;
                }
                let bitrate = (TOTAL_BITRATE / people as u32).min(MAX_BITRATE);
                let result = (|| {
                    let encoder = match &mut sender {
                        Some(encoder) => {
                            encoder.set_bitrate(bitrate)?;
                            encoder
                        }
                        None => sender.insert(VideoSender::new(bitrate)?),
                    };
                    if want_key.swap(false, Ordering::Relaxed) {
                        encoder.want_keyframe();
                    }
                    encoder.encode(&picture)
                })();
                match result {
                    Ok(Some((key, data))) => call.send_video(&VideoFrame {
                        key,
                        data: data.into(),
                    }),
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("sending video: {e}");
                        sender = None;
                    }
                }
            }
        });
        this
    }

    /// Never waits: a busy moment costs a preview frame.
    pub fn picture(&self, picture: Picture) {
        let _ = self.pictures.try_send(picture);
    }

    pub fn set_call(&self, call: Option<Call>) {
        *self.call.lock().unwrap() = call;
    }

    pub fn want_keyframe(&self) {
        self.want_key.store(true, Ordering::Relaxed);
    }
}

/// Decodes everyone else's, on a thread each.
pub(crate) struct VideoIn {
    show: Pictures,
    people: Mutex<HashMap<EndpointId, SyncSender<VideoFrame>>>,
}

impl VideoIn {
    pub fn new(show: Pictures) -> Self {
        Self {
            show,
            people: Mutex::default(),
        }
    }

    /// Queue a frame from `peer`. Returns false if they must send a keyframe
    /// before anything more can be shown.
    pub fn receive(&self, peer: EndpointId, frame: VideoFrame, call: &Call) -> bool {
        let mut people = self.people.lock().unwrap();
        let queue = people.entry(peer).or_insert_with(|| {
            let (tx, rx) = mpsc::sync_channel::<VideoFrame>(BACKLOG);
            let (show, call) = (self.show.clone(), call.clone());
            std::thread::spawn(move || decode(rx, peer, show, call));
            tx
        });
        match queue.try_send(frame) {
            Ok(()) => true,
            // Too slow to keep up. Start over rather than show the past.
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                people.remove(&peer);
                false
            }
        }
    }

    pub fn left(&self, peer: EndpointId) {
        self.people.lock().unwrap().remove(&peer);
        self.show.clear(&peer.to_string());
    }
}

fn decode(frames: mpsc::Receiver<VideoFrame>, peer: EndpointId, show: Pictures, call: Call) {
    let who = peer.to_string();
    let mut receiver = match VideoReceiver::new() {
        Ok(r) => r,
        Err(e) => return log::error!("can't decode video: {e}"),
    };
    for frame in frames {
        match receiver.decode(frame.key, &frame.data) {
            Ok(Some(jpeg)) => show.show(&who, jpeg),
            Ok(None) => {}
            Err(e) => {
                log::info!("video from {}: {e}", peer.fmt_short());
                call.want_keyframe(peer);
            }
        }
    }
}
