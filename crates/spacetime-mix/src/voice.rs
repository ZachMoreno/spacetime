//! Speech in and out of packets.

use crate::jitter::{JitterBuffer, Playout};
use crate::resample::Resampler;
use crate::{CALL_RATE, CodecError, TICK};
use bytes::{BufMut, Bytes, BytesMut};
use opusic_c::{Application, Bitrate, Channels, Decoder, Encoder, SampleRate, Signal};
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, NoiseSuppression,
};
use sonora::{AudioProcessing, Config, StreamConfig};

/// Samples per packet.
const FRAME: usize = 2 * TICK;
/// Transparent for speech.
const BITRATE: u32 = 48_000;
/// Fits a QUIC datagram alongside a second copy of the previous frame.
const MAX_FRAME_BYTES: usize = 480;
const KIND_AUDIO: u8 = 1;

/// The microphone's way out: cleaned up, encoded and packed.
pub struct VoiceSender {
    processing: AudioProcessing,
    encoder: Encoder,
    frame: Vec<f32>,
    previous: Bytes,
    seq: u32,
    muted: bool,
}

impl VoiceSender {
    pub fn new() -> Result<Self, CodecError> {
        let mut encoder = Encoder::new(Channels::Mono, SampleRate::Hz48000, Application::Voip)?;
        encoder.set_bitrate(Bitrate::Value(BITRATE))?;
        encoder.set_signal(Signal::Voice)?;
        encoder.set_complexity(7)?;
        let processing = AudioProcessing::builder()
            .config(Config {
                high_pass_filter: Some(HighPassFilter::default()),
                echo_canceller: Some(EchoCanceller::default()),
                noise_suppression: Some(NoiseSuppression::default()),
                gain_controller2: Some(GainController2 {
                    adaptive_digital: Some(AdaptiveDigital {
                        // Start neutral rather than booming.
                        initial_gain_db: 3.0,
                        max_gain_db: 24.0,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .capture_config(StreamConfig::new(CALL_RATE, 1))
            .render_config(StreamConfig::new(CALL_RATE, 1))
            .build();
        Ok(Self {
            processing,
            encoder,
            frame: Vec::with_capacity(FRAME),
            previous: Bytes::new(),
            seq: 0,
            muted: false,
        })
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.frame.clear();
        self.previous = Bytes::new();
    }

    /// Forget the previous hardware route or a discontinuous echo reference,
    /// without resetting the packet encoder, sequence number, or mute state.
    pub fn reset_processing(&mut self) {
        let stream = StreamConfig::new(CALL_RATE, 1);
        self.processing.initialize(stream, stream, stream, stream);
    }

    /// Tell the echo canceller what was handed to the speaker device.
    pub fn heard(&mut self, playback: &[f32; TICK]) {
        let mut ignored = [0f32; TICK];
        if let Err(e) = self
            .processing
            .process_render_f32(&[playback], &mut [&mut ignored])
        {
            log::debug!("echo reference: {e:?}");
        }
    }

    /// Feed 10 ms from the microphone. Every other call yields a packet, unless
    /// muted.
    pub fn speak(&mut self, mic: &[f32; TICK]) -> Result<Option<Bytes>, CodecError> {
        let mut clean = [0f32; TICK];
        // Even while muted, so the canceller stays adapted to the room.
        if let Err(e) = self
            .processing
            .process_capture_f32(&[mic], &mut [&mut clean])
        {
            log::debug!("voice processing: {e:?}");
            clean = *mic;
        }
        if self.muted {
            return Ok(None);
        }
        self.frame.extend_from_slice(&clean);
        if self.frame.len() < FRAME {
            return Ok(None);
        }
        let mut encoded = [0u8; MAX_FRAME_BYTES];
        let n = self
            .encoder
            .encode_float_to_slice(&self.frame, &mut encoded)?;
        self.frame.clear();
        let current = Bytes::copy_from_slice(&encoded[..n]);
        let packet = pack(self.seq, &self.previous, &current);
        self.previous = current;
        self.seq = self.seq.wrapping_add(1);
        Ok(Some(packet))
    }
}

/// `kind, seq, len(previous), previous, current`. Carrying the previous frame
/// again costs 48 kbit/s and makes any single lost packet unnoticeable.
fn pack(seq: u32, previous: &[u8], current: &[u8]) -> Bytes {
    let mut out = BytesMut::with_capacity(7 + previous.len() + current.len());
    out.put_u8(KIND_AUDIO);
    out.put_u32(seq);
    out.put_u16(previous.len() as u16);
    out.put_slice(previous);
    out.put_slice(current);
    out.freeze()
}

/// Untrusted input: anything malformed is `None`.
fn unpack(packet: &Bytes) -> Option<(u32, Bytes, Bytes)> {
    if packet.len() < 7 || packet[0] != KIND_AUDIO {
        return None;
    }
    let seq = u32::from_be_bytes(packet[1..5].try_into().ok()?);
    let split = 7 + u16::from_be_bytes([packet[5], packet[6]]) as usize;
    if split > packet.len() {
        return None;
    }
    Some((seq, packet.slice(7..split), packet.slice(split..)))
}

/// One remote speaker's way in.
pub struct VoiceReceiver {
    jitter: JitterBuffer,
    decoder: Decoder,
    stretch: Resampler,
    ready: Vec<f32>,
    level: f32,
}

impl VoiceReceiver {
    pub fn new() -> Result<Self, CodecError> {
        Ok(Self {
            jitter: JitterBuffer::new(),
            decoder: Decoder::new(Channels::Mono, SampleRate::Hz48000)?,
            stretch: Resampler::new(CALL_RATE, CALL_RATE),
            ready: Vec::with_capacity(4 * FRAME),
            level: 0.0,
        })
    }

    pub fn receive(&mut self, packet: &Bytes, now_ms: u64) {
        let Some((seq, previous, current)) = unpack(packet) else {
            return;
        };
        if !current.is_empty() {
            self.jitter.insert(seq, current, now_ms, false);
        }
        if !previous.is_empty() && seq > 0 {
            self.jitter.insert(seq - 1, previous, now_ms, true);
        }
    }

    /// Add this speaker's next 10 ms to `mix`.
    pub fn play_into(&mut self, mix: &mut [f32; TICK]) {
        while self.ready.len() < TICK {
            let mut pcm = [0f32; FRAME];
            let decoded = match self.jitter.pop() {
                Playout::Packet(p) => self.decoder.decode_float_to_slice(&p, &mut pcm, false),
                Playout::Conceal => self.decoder.decode_float_to_slice(&[], &mut pcm, false),
                Playout::Silence => Ok(FRAME),
            };
            // A corrupt packet plays as silence; the next one recovers.
            if decoded != Ok(FRAME) {
                pcm = [0f32; FRAME];
            }
            let speed = self.jitter.speed();
            self.stretch.process(&pcm, speed, &mut self.ready);
        }
        let mut energy = 0.0;
        for (out, s) in mix.iter_mut().zip(self.ready.drain(..TICK)) {
            *out += s;
            energy += s * s;
        }
        let rms = (energy / TICK as f32).sqrt();
        // Quick to rise, slow to fall, so a meter is readable.
        self.level = rms.max(self.level * 0.85);
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn loss(&self) -> f32 {
        self.jitter.loss()
    }

    /// How far behind live this speaker is played, in ms.
    pub fn delay_ms(&self) -> u32 {
        (self.jitter.depth() as u32) * crate::jitter::FRAME_MS
    }
}

/// Keep several people talking at once from clipping, without touching anything
/// below 80% of full scale.
pub fn soft_limit(mix: &mut [f32]) {
    const KNEE: f32 = 0.8;
    for s in mix {
        let a = s.abs();
        if a > KNEE {
            let over = (a - KNEE) / (1.0 - KNEE);
            *s = s.signum() * (KNEE + (1.0 - KNEE) * over / (1.0 + over));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_roundtrip_and_garbage_is_refused() {
        let p = pack(7, b"before", b"now");
        let (seq, previous, current) = unpack(&p).unwrap();
        assert_eq!(
            (seq, &previous[..], &current[..]),
            (7, &b"before"[..], &b"now"[..])
        );
        for bad in [&[][..], &[1, 0, 0], &[2; 40], &[1, 0, 0, 0, 0, 255, 255, 1]] {
            assert!(unpack(&Bytes::copy_from_slice(bad)).is_none());
        }
    }

    #[test]
    fn garbage_audio_is_survivable() {
        let mut r = VoiceReceiver::new().unwrap();
        for seq in 0..50u32 {
            let junk: Vec<u8> = (0..60).map(|i| (i * 37 + seq as u8 as i32) as u8).collect();
            r.receive(&pack(seq, &junk, &junk), seq as u64 * 20);
            for _ in 0..2 {
                let mut mix = [0f32; TICK];
                r.play_into(&mut mix);
                assert!(mix.iter().all(|s| s.is_finite()));
            }
        }
    }

    #[test]
    fn limiter_leaves_normal_levels_alone_and_never_clips() {
        let mut x = [0.5, -0.8, 0.95, 3.0, -40.0];
        soft_limit(&mut x);
        assert_eq!(&x[..2], &[0.5, -0.8]);
        assert!(x.iter().all(|s| s.abs() < 1.0));
        assert!(x[3] > x[2]);
    }
}
