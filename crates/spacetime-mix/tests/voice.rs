//! What a listener would actually hear.

use spacetime_core::manifest::{AudioParams, SampleFormat};
use spacetime_mix::{LiveAudio, TICK, VoiceReceiver, VoiceSender};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Deterministic noise in -1..1.
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Speech-like: a buzzing voice with syllables, pitched at `f0`.
fn speech(f0: f32, i: usize) -> f32 {
    let t = i as f32 / 48_000.0;
    let syllable = (std::f32::consts::TAU * 3.0 * t).sin().max(0.0);
    let pitch = f0 * (1.0 + 0.05 * (std::f32::consts::TAU * 0.7 * t).sin());
    let voice: f32 = (1..12)
        .map(|h| (std::f32::consts::TAU * pitch * h as f32 * t).sin() / h as f32)
        .sum();
    0.12 * voice * syllable
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Correlation of loudness over time, at the best lag up to `max` frames. The
/// waveform itself is no guide: cleaning up a voice changes it on purpose.
fn same_rhythm(said: &[f32], heard: &[f32], max: usize) -> f32 {
    let envelope = |x: &[f32]| x.chunks_exact(TICK).map(rms).collect::<Vec<_>>();
    let (a, b) = (envelope(said), envelope(heard));
    let n = a.len() - max;
    (0..max)
        .map(|lag| {
            let (a, b) = (&a[..n], &b[lag..lag + n]);
            let mean = |x: &[f32]| x.iter().sum::<f32>() / n as f32;
            let (ma, mb) = (mean(a), mean(b));
            let dot = |x: &[f32], mx: f32, y: &[f32], my: f32| {
                x.iter()
                    .zip(y)
                    .map(|(x, y)| (x - mx) * (y - my))
                    .sum::<f32>()
            };
            dot(a, ma, b, mb) / (dot(a, ma, a, ma) * dot(b, mb, b, mb)).sqrt()
        })
        .fold(0.0, f32::max)
}

/// Send four seconds of speech through a link; returns what was said and heard.
fn through_a_link(delivery: impl Fn(u32) -> Option<u64>) -> (Vec<f32>, Vec<f32>, f32) {
    let mut sender = VoiceSender::new().unwrap();
    let mut receiver = VoiceReceiver::new().unwrap();
    let mut in_flight = BTreeMap::new();
    let (mut said, mut heard) = (Vec::new(), Vec::new());
    let mut seq = 0;
    for tick in 0..400usize {
        let now = tick as u64 * 10;
        let mic: [f32; TICK] = std::array::from_fn(|i| speech(140.0, tick * TICK + i));
        said.extend(mic);
        if let Some(packet) = sender.speak(&mic).unwrap() {
            if let Some(delay) = delivery(seq) {
                in_flight.insert((now + delay, seq), packet);
            }
            seq += 1;
        }
        while let Some(e) = in_flight.first_entry().filter(|e| e.key().0 <= now) {
            receiver.receive(&e.remove(), now);
        }
        let mut out = [0f32; TICK];
        receiver.play_into(&mut out);
        heard.extend(out);
    }
    (said, heard, receiver.loss())
}

#[test]
fn speech_arrives_recognizable() {
    let (said, heard, loss) = through_a_link(|_| Some(30));
    let m = same_rhythm(&said[48_000..], &heard[48_000..], 20);
    assert!(m > 0.9, "similarity {m}");
    assert_eq!(loss, 0.0);
}

#[test]
fn scattered_packet_loss_is_fully_repaired() {
    let (_, intact, _) = through_a_link(|_| Some(30));
    // One packet in five vanishes; its successor carries a copy.
    let (_, heard, loss) = through_a_link(|seq| (seq % 5 != 3).then_some(30));
    assert_eq!(loss, 0.0);
    let m = same_rhythm(&intact[48_000..], &heard[48_000..], 20);
    assert!(m > 0.98, "similarity to a perfect link {m}");
}

/// Laptop speakers and no headphones: the far end must not hear itself.
#[test]
fn echo_is_removed_and_the_local_voice_kept() {
    let mut sender = VoiceSender::new().unwrap();
    let mut far_end = VoiceReceiver::new().unwrap();
    let mut room = Noise(7);
    let delay = 40 * 48; // 40 ms from speaker to microphone
    let mut played = vec![0f32; delay];
    let (mut echo_only, mut both) = (Vec::new(), Vec::new());
    let mut mic_echo = Vec::new();
    for tick in 0..1200usize {
        let playback: [f32; TICK] = std::array::from_fn(|i| speech(210.0, tick * TICK + i));
        sender.heard(&playback);
        played.extend(playback);
        // For the last four seconds the local person talks too.
        let talking = tick >= 800;
        let mic: [f32; TICK] = std::array::from_fn(|i| {
            let n = tick * TICK + i;
            let echo = 0.4 * played[n];
            let voice = if talking { speech(110.0, n) } else { 0.0 };
            echo + voice + 0.0005 * room.next()
        });
        if (400..800).contains(&tick) {
            mic_echo.extend(mic);
        }
        if let Some(packet) = sender.speak(&mic).unwrap() {
            far_end.receive(&packet, tick as u64 * 10);
        }
        let mut out = [0f32; TICK];
        far_end.play_into(&mut out);
        match tick {
            // Four seconds to learn the room.
            400..800 => echo_only.extend(out),
            850.. => both.extend(out),
            _ => {}
        }
    }
    let removed = 20.0 * (rms(&mic_echo) / rms(&echo_only)).log10();
    println!(
        "echo reduced by {removed:.1} dB; voice at {:.3}",
        rms(&both)
    );
    assert!(removed > 20.0, "only {removed:.1} dB of echo removed");
    assert!(
        rms(&both) > 10.0 * rms(&echo_only),
        "voice was suppressed too"
    );
}

/// Two engines wired back to back in real time, at mismatched device rates.
#[test]
fn a_whole_call_runs_in_real_time() {
    type Slot = Arc<Mutex<Option<LiveAudio<u8>>>>;
    let (a, b): (Slot, Slot) = Default::default();
    let wire = |to: &Slot, from: u8| {
        let to = to.clone();
        move |p| {
            if let Some(engine) = to.lock().unwrap().as_ref() {
                engine.receive(from, p);
            }
        }
    };
    let engine_a = LiveAudio::start(wire(&b, b'a')).unwrap();
    let engine_b = LiveAudio::start(wire(&a, b'b')).unwrap();
    let mut mic = engine_a.microphone(AudioParams {
        sample_rate: 44_100,
        channels: 2,
        format: SampleFormat::I16,
    });
    let mut speaker = engine_b.speaker(44_100, 2);
    *a.lock().unwrap() = Some(engine_a);
    *b.lock().unwrap() = Some(engine_b);

    let started = std::time::Instant::now();
    let mut heard = Vec::new();
    for n in 0..300usize {
        let pcm: Vec<u8> = (0..441)
            .flat_map(|i| {
                let t = (n * 441 + i) as f32 / 44_100.0;
                let s = speech(150.0, (t * 48_000.0) as usize);
                let s = ((s * 32767.0) as i16).to_le_bytes();
                [s[0], s[1], s[0], s[1]]
            })
            .collect();
        mic.push(&pcm);
        let mut out = [0f32; 882];
        speaker.fill(&mut out);
        heard.extend(out.iter().step_by(2));
        let next = Duration::from_millis(10 * (n as u64 + 1));
        std::thread::sleep(next.saturating_sub(started.elapsed()));
    }
    assert!(rms(&heard[44_100..]) > 0.02, "{}", rms(&heard[44_100..]));
    let stats = b.lock().unwrap().as_ref().unwrap().stats()[&b'a'];
    assert!(stats.loss < 0.05, "{stats:?}");
    assert!(stats.delay_ms <= 160, "{stats:?}");

    // Muting stops the packets, and the listener's meter falls.
    a.lock().unwrap().as_ref().unwrap().set_muted(true);
    for _ in 0..60 {
        speaker.fill(&mut [0f32; 882]);
        std::thread::sleep(Duration::from_millis(10));
    }
    let stats = b.lock().unwrap().as_ref().unwrap().stats()[&b'a'];
    assert!(stats.level < 0.001, "{stats:?}");
    // Break the reference cycle through the closures.
    drop(a.lock().unwrap().take());
    drop(b.lock().unwrap().take());
}
