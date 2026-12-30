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
/// Keep at most half a second of speaker reference if the engine stalls.
const MAX_RENDER_BACKLOG: Duration = Duration::from_millis(500);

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
    buffers: Mutex<SpeakerBuffers>,
    /// Largest block the device has asked for, in frames.
    block: AtomicU32,
}

struct SpeakerBuffers {
    queued: VecDeque<f32>,
    rendered: VecDeque<f32>,
    reference_lost: bool,
}

impl Speaker {
    fn new(rate: u32) -> Self {
        let reference_capacity = (rate as f64 * MAX_RENDER_BACKLOG.as_secs_f64()) as usize;
        Self {
            rate,
            buffers: Mutex::new(SpeakerBuffers {
                queued: VecDeque::new(),
                // Reserve this before the device callback starts, not in it.
                rendered: VecDeque::with_capacity(reference_capacity.max(1)),
                reference_lost: false,
            }),
            block: AtomicU32::new(0),
        }
    }
}

/// The engine's two rate conversions: to the device, and back from the samples
/// actually handed to its output callback. The latter is the echo reference.
struct SpeakerPlayback {
    device: Arc<Speaker>,
    output: Resampler,
    reference: Resampler,
    partial: VecDeque<f32>,
}

impl SpeakerPlayback {
    fn new(device: Arc<Speaker>) -> Self {
        Self {
            output: Resampler::new(CALL_RATE, device.rate),
            reference: Resampler::new(device.rate, CALL_RATE),
            partial: VecDeque::new(),
            device,
        }
    }

    /// Drain only rendered frames; a queued but not yet consumed frame is not
    /// a reference. Return complete 10 ms ticks, resampled off the device thread.
    fn take_reference(&mut self) -> (bool, Vec<[f32; TICK]>) {
        let (lost, rendered) = {
            let mut buffers = self.device.buffers.lock().unwrap();
            let lost = std::mem::take(&mut buffers.reference_lost);
            (lost, buffers.rendered.drain(..).collect::<Vec<_>>())
        };
        if lost {
            self.reference = Resampler::new(self.device.rate, CALL_RATE);
            self.partial.clear();
        }
        if self.device.rate == CALL_RATE {
            self.partial.extend(rendered);
        } else {
            let mut converted = Vec::new();
            self.reference.process(&rendered, 1.0, &mut converted);
            self.partial.extend(converted);
        }
        let mut ticks = Vec::new();
        while self.partial.len() >= TICK {
            let mut tick = [0.0; TICK];
            for (t, s) in tick.iter_mut().zip(self.partial.drain(..TICK)) {
                *t = s;
            }
            ticks.push(tick);
        }
        (lost, ticks)
    }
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
        let mut buffers = self.speaker.buffers.lock().unwrap();
        let limit = ((self.speaker.rate as f64 * MAX_RENDER_BACKLOG.as_secs_f64()) as usize).max(1);
        for frame in out.chunks_mut(self.channels) {
            let sample = buffers.queued.pop_front().unwrap_or(0.0);
            frame.fill(sample);
            // Include underrun silence and exactly one sample per frame, not
            // copies for each channel. Keep this bounded even after a stall.
            if buffers.rendered.len() == limit {
                buffers.rendered.pop_front();
                buffers.reference_lost = true;
            }
            buffers.rendered.push_back(sample);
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
        let speaker = Arc::new(Speaker::new(rate));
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
    speaker: Option<SpeakerPlayback>,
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
            // Refill playback first, but give AEC only the frames pulled by
            // the output callback, not audio sitting in the software queue.
            if self.speaker.is_some() {
                while self.speaker_wants_more() {
                    self.play();
                }
                self.hear_rendered();
                silent_until = Instant::now();
            } else {
                silent_until = silent_until.max(Instant::now() - TICK_TIME * 10);
                while silent_until <= Instant::now() {
                    self.play();
                    self.voice.heard(&[0.0; TICK]);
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
                // A new physical output means a different acoustic path.
                self.voice.reset_processing();
                self.speaker = speaker.map(SpeakerPlayback::new);
            }
        }
    }

    fn speaker_wants_more(&self) -> bool {
        let Some(playback) = &self.speaker else {
            return false;
        };
        let speaker = &playback.device;
        let floor = (speaker.rate as f32 * MIN_QUEUED.as_secs_f32()) as usize;
        let block = speaker.block.load(Ordering::Relaxed) as usize;
        speaker.buffers.lock().unwrap().queued.len() < floor.max(block + block / 2 + floor / 2)
    }

    /// Mix and queue the next 10 ms.
    fn play(&mut self) {
        let mut mix = [0f32; TICK];
        for voice in self.people.values_mut() {
            voice.play_into(&mut mix);
        }
        soft_limit(&mut mix);
        if let Some(playback) = &mut self.speaker {
            let mut out = Vec::with_capacity(TICK * 2);
            playback.output.process(&mix, 1.0, &mut out);
            playback.device.buffers.lock().unwrap().queued.extend(out);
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

    fn hear_rendered(&mut self) {
        let Some(playback) = &mut self.speaker else {
            return;
        };
        let (lost, ticks) = playback.take_reference();
        if lost {
            self.voice.reset_processing();
        }
        for tick in ticks {
            self.voice.heard(&tick);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_reference_tracks_callback_instead_of_the_software_queue() {
        let device = Arc::new(Speaker::new(CALL_RATE));
        let mut playback = SpeakerPlayback::new(device.clone());
        let mut feed = SpeakerFeed {
            speaker: device.clone(),
            channels: 2,
        };
        // More than one callback's worth of audio waiting, as happens with
        // different output buffer sizes. Queuing alone must not advance AEC.
        device
            .buffers
            .lock()
            .unwrap()
            .queued
            .extend(vec![0.25; TICK + TICK / 2]);
        assert!(playback.take_reference().1.is_empty());
        // Uneven stereo callbacks with an underrun halfway through the second tick.
        let mut first = [0.0; TICK];
        feed.fill(&mut first);
        assert!(first.iter().all(|&s| s == 0.25));
        assert!(playback.take_reference().1.is_empty());
        let mut second = [0.0; 3 * TICK];
        feed.fill(&mut second);
        let (lost, ticks) = playback.take_reference();
        assert!(!lost);
        assert_eq!(ticks.len(), 2);
        assert_eq!(ticks[0], [0.25; TICK]);
        assert_eq!(&ticks[1][..TICK / 2], &[0.25; TICK / 2]);
        assert_eq!(&ticks[1][TICK / 2..], &[0.0; TICK / 2]);
        assert!(playback.take_reference().1.is_empty());
    }

    #[test]
    fn echo_reference_resamples_44100_hz_and_is_bounded() {
        let device = Arc::new(Speaker::new(44_100));
        let mut playback = SpeakerPlayback::new(device.clone());
        let mut feed = SpeakerFeed {
            speaker: device.clone(),
            channels: 1,
        };
        device
            .buffers
            .lock()
            .unwrap()
            .queued
            .extend(vec![0.2; 44_100]);
        feed.fill(&mut [0.0; 44_100]);
        let (lost, ticks) = playback.take_reference();
        assert!(
            lost,
            "a stalled engine must not accumulate unbounded callback history"
        );
        assert!(
            (48..=50).contains(&ticks.len()),
            "got {} 10ms reference ticks",
            ticks.len()
        );
        assert!(
            ticks[10..]
                .iter()
                .flatten()
                .all(|&s| (s - 0.2).abs() < 0.001)
        );
    }
}
