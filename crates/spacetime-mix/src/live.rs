//! The engine thread that keeps the call sounding.

use crate::resample::Resampler;
use crate::voice::{VoiceReceiver, VoiceSender, soft_limit};
use crate::{CALL_RATE, CodecError, TICK};
use bytes::Bytes;
use spacetime_core::manifest::{AudioParams, SampleFormat};
use std::collections::{BTreeMap, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const TICK_TIME: Duration = Duration::from_millis(10);
/// The least audio kept ready for the speakers.
const MIN_QUEUED: Duration = Duration::from_millis(20);
/// If the microphone gets this far ahead the engine was stalled; skip to live.
const MAX_MIC_BACKLOG: usize = 50 * TICK;

enum Input<P> {
    Mic(Vec<f32>),
    Packet(P, Bytes),
    Gone(P),
    Muted(bool),
    Speaker(Option<Arc<Speaker>>),
}

/// How one remote speaker is coming through.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeakerStats {
    /// RMS, 0.0..=1.0.
    pub level: f32,
    /// Fraction of audio that had to be concealed.
    pub loss: f32,
    pub delay_ms: u32,
}

struct Speaker {
    rate: u32,
    queue: Mutex<VecDeque<f32>>,
    /// Largest block the device has asked for, in frames.
    block: AtomicU32,
}

/// Hands mixed audio to an output device's callback.
pub struct SpeakerFeed {
    speaker: Arc<Speaker>,
    channels: usize,
}

impl SpeakerFeed {
    /// Fill an interleaved output buffer. Never waits for audio that isn't
    /// ready: that would glitch every other sound on the device too.
    pub fn fill(&mut self, out: &mut [f32]) {
        let frames = out.len() / self.channels;
        self.speaker
            .block
            .fetch_max(frames as u32, Ordering::Relaxed);
        let mut queue = self.speaker.queue.lock().unwrap();
        for frame in out.chunks_mut(self.channels) {
            frame.fill(queue.pop_front().unwrap_or(0.0));
        }
    }
}

/// Feeds raw device buffers to the engine.
pub struct Microphone<P> {
    tx: mpsc::Sender<Input<P>>,
    params: AudioParams,
    resampler: Resampler,
}

impl<P> Microphone<P> {
    /// Accept interleaved little-endian PCM in the declared format.
    pub fn push(&mut self, pcm: &[u8]) {
        let channels = self.params.channels.max(1) as usize;
        let samples: Vec<f32> = match self.params.format {
            SampleFormat::I16 => pcm
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                .collect(),
            SampleFormat::F32 => pcm
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect(),
        };
        let mono: Vec<f32> = samples
            .chunks_exact(channels)
            .map(|f| f.iter().sum::<f32>() / channels as f32)
            .collect();
        let mut out = Vec::with_capacity(mono.len() * 2);
        self.resampler.process(&mono, 1.0, &mut out);
        let _ = self.tx.send(Input::Mic(out));
    }
}

/// The running audio side of a call. `P` identifies a remote participant.
/// Stops when dropped.
pub struct LiveAudio<P> {
    tx: mpsc::Sender<Input<P>>,
    stats: Arc<Mutex<BTreeMap<P, SpeakerStats>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl<P: Copy + Ord + Hash + Send + 'static> LiveAudio<P> {
    /// Start the engine. `send` is given each outgoing packet.
    pub fn start(send: impl Fn(Bytes) + Send + 'static) -> Result<Self, CodecError> {
        let (tx, rx) = mpsc::channel();
        let stats = Arc::new(Mutex::new(BTreeMap::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let engine = Engine {
            rx,
            send: Box::new(send),
            voice: VoiceSender::new()?,
            mic: VecDeque::new(),
            people: BTreeMap::new(),
            speaker: None,
            stats: stats.clone(),
            started: Instant::now(),
        };
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("live-audio".into())
            .spawn(move || engine.run(&stopping))
            .map_err(|e| CodecError::Codec(e.to_string()))?;
        Ok(Self {
            tx,
            stats,
            stop,
            thread: Some(thread),
        })
    }

    /// An inlet for a microphone delivering `params`.
    pub fn microphone(&self, params: AudioParams) -> Microphone<P> {
        Microphone {
            tx: self.tx.clone(),
            resampler: Resampler::new(params.sample_rate, CALL_RATE),
            params,
        }
    }

    /// Play the call through a device, replacing any previous one.
    pub fn speaker(&self, rate: u32, channels: u16) -> SpeakerFeed {
        let speaker = Arc::new(Speaker {
            rate,
            queue: Mutex::default(),
            block: AtomicU32::new(0),
        });
        let _ = self.tx.send(Input::Speaker(Some(speaker.clone())));
        SpeakerFeed {
            speaker,
            channels: channels.max(1) as usize,
        }
    }

    pub fn no_speaker(&self) {
        let _ = self.tx.send(Input::Speaker(None));
    }

    /// A packet arrived. Cheap; callable from network tasks.
    pub fn receive(&self, from: P, packet: Bytes) {
        let _ = self.tx.send(Input::Packet(from, packet));
    }

    pub fn left(&self, who: P) {
        let _ = self.tx.send(Input::Gone(who));
    }

    /// Stop sending the microphone to the call.
    pub fn set_muted(&self, muted: bool) {
        let _ = self.tx.send(Input::Muted(muted));
    }

    pub fn stats(&self) -> BTreeMap<P, SpeakerStats> {
        self.stats.lock().unwrap().clone()
    }
}

impl<P> Drop for LiveAudio<P> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Engine<P> {
    rx: mpsc::Receiver<Input<P>>,
    send: Box<dyn Fn(Bytes) + Send>,
    voice: VoiceSender,
    mic: VecDeque<f32>,
    people: BTreeMap<P, VoiceReceiver>,
    speaker: Option<(Arc<Speaker>, Resampler)>,
    stats: Arc<Mutex<BTreeMap<P, SpeakerStats>>>,
    started: Instant,
}

impl<P: Copy + Ord> Engine<P> {
    fn run(mut self, stop: &AtomicBool) {
        // With no speaker, time still has to pass for everyone's meters.
        let mut silent_until = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            match self.rx.recv_timeout(TICK_TIME / 2) {
                Ok(input) => {
                    self.take(input);
                    while let Ok(more) = self.rx.try_recv() {
                        self.take(more);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            // Playback first, so the echo canceller knows of it by the time
            // the microphone picks it up.
            if self.speaker.is_some() {
                while self.speaker_wants_more() {
                    self.play();
                }
                silent_until = Instant::now();
            } else {
                silent_until = silent_until.max(Instant::now() - TICK_TIME * 10);
                while silent_until <= Instant::now() {
                    self.play();
                    silent_until += TICK_TIME;
                }
            }
            self.listen();
        }
    }

    fn take(&mut self, input: Input<P>) {
        match input {
            Input::Mic(samples) => {
                self.mic.extend(samples);
                if self.mic.len() > MAX_MIC_BACKLOG {
                    self.mic.drain(..self.mic.len() - 2 * TICK);
                }
            }
            Input::Packet(from, packet) => {
                let now = self.started.elapsed().as_millis() as u64;
                if let std::collections::btree_map::Entry::Vacant(slot) = self.people.entry(from) {
                    match VoiceReceiver::new() {
                        Ok(v) => drop(slot.insert(v)),
                        Err(e) => return log::error!("can't decode a participant: {e}"),
                    }
                }
                if let Some(voice) = self.people.get_mut(&from) {
                    voice.receive(&packet, now);
                }
            }
            Input::Gone(who) => {
                self.people.remove(&who);
                self.stats.lock().unwrap().remove(&who);
            }
            Input::Muted(muted) => self.voice.set_muted(muted),
            Input::Speaker(speaker) => {
                self.speaker = speaker.map(|s| {
                    let resampler = Resampler::new(CALL_RATE, s.rate);
                    (s, resampler)
                });
            }
        }
    }

    fn speaker_wants_more(&self) -> bool {
        let Some((speaker, _)) = &self.speaker else {
            return false;
        };
        let floor = (speaker.rate as f32 * MIN_QUEUED.as_secs_f32()) as usize;
        let block = speaker.block.load(Ordering::Relaxed) as usize;
        speaker.queue.lock().unwrap().len() < floor.max(block + block / 2 + floor / 2)
    }

    /// Mix and queue the next 10 ms.
    fn play(&mut self) {
        let mut mix = [0f32; TICK];
        for voice in self.people.values_mut() {
            voice.play_into(&mut mix);
        }
        soft_limit(&mut mix);
        self.voice.heard(&mix);
        if let Some((speaker, resampler)) = &mut self.speaker {
            let mut out = Vec::with_capacity(TICK * 2);
            resampler.process(&mix, 1.0, &mut out);
            speaker.queue.lock().unwrap().extend(out);
        }
        let mut stats = self.stats.lock().unwrap();
        for (who, voice) in &self.people {
            stats.insert(
                *who,
                SpeakerStats {
                    level: voice.level(),
                    loss: voice.loss(),
                    delay_ms: voice.delay_ms(),
                },
            );
        }
    }

    fn listen(&mut self) {
        while self.mic.len() >= TICK {
            let mut tick = [0f32; TICK];
            for (t, s) in tick.iter_mut().zip(self.mic.drain(..TICK)) {
                *t = s;
            }
            match self.voice.speak(&tick) {
                Ok(Some(packet)) => (self.send)(packet),
                Ok(None) => {}
                Err(e) => log::warn!("encoding voice: {e}"),
            }
        }
    }
}
