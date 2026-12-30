//! Synthetic sine-wave audio source.
//!
//! Always available (no platform audio libraries), so it drives unit tests and
//! serves as a smoke-test signal when no real device is present. It emits the
//! same interleaved-PCM byte stream a real microphone would, so anything
//! downstream can be exercised end-to-end without hardware.

use crate::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::{AudioParams, SampleFormat};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Generates a constant-frequency sine tone as interleaved PCM.
#[derive(Clone, Debug)]
pub struct SineSource {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: SampleFormat,
    pub freq_hz: f32,
    /// Frames per delivered buffer.
    pub buffer_frames: usize,
    /// Stop automatically after this many frames. `None` runs until stopped.
    pub max_frames: Option<u64>,
    /// When true, sleep between buffers to emit in real time (like a device).
    /// Tests set this false to run flat-out.
    pub paced: bool,
}

impl SineSource {
    /// A real-time-paced 440 Hz mono tone at the given sample rate — the
    /// default "there's no mic, use this" signal.
    pub fn tone(sample_rate: u32, format: SampleFormat) -> Self {
        Self {
            sample_rate,
            channels: 1,
            format,
            freq_hz: 440.0,
            buffer_frames: 1024,
            max_frames: None,
            paced: true,
        }
    }

    /// An unpaced source that emits exactly `total_frames` frames then stops.
    /// Deterministic and fast — for tests.
    pub fn test(sample_rate: u32, channels: u16, format: SampleFormat, total_frames: u64) -> Self {
        Self {
            sample_rate,
            channels,
            format,
            freq_hz: 440.0,
            buffer_frames: 512,
            max_frames: Some(total_frames),
            paced: false,
        }
    }

    fn params(&self) -> AudioParams {
        AudioParams {
            sample_rate: self.sample_rate,
            channels: self.channels,
            format: self.format,
        }
    }

    fn encode_sample(&self, value: f32, out: &mut Vec<u8>) {
        match self.format {
            SampleFormat::I16 => {
                let v = (value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                out.extend_from_slice(&v.to_le_bytes());
            }
            SampleFormat::F32 => out.extend_from_slice(&value.to_le_bytes()),
        }
    }
}

impl Source for SineSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::audio(self.params())
    }

    fn start(self: Box<Self>, mut sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let src = *self;
        let frame_bytes = src.format.bytes_per_sample() * src.channels as usize;
        let buffer_period =
            Duration::from_secs_f64(src.buffer_frames as f64 / src.sample_rate.max(1) as f64);

        let join = std::thread::spawn(move || {
            if src.paced {
                hurry();
            }
            let mut frame_idx: u64 = 0;
            let mut due = Instant::now();
            let step = TAU * src.freq_hz / src.sample_rate as f32;
            while !stop_thread.load(Ordering::SeqCst) {
                let remaining = src
                    .max_frames
                    .map(|m| m.saturating_sub(frame_idx))
                    .unwrap_or(src.buffer_frames as u64);
                if remaining == 0 {
                    break;
                }
                let this_buf = (src.buffer_frames as u64).min(remaining) as usize;
                let mut buf = Vec::with_capacity(this_buf * frame_bytes);
                for _ in 0..this_buf {
                    let value = (frame_idx as f32 * step).sin();
                    for _ in 0..src.channels {
                        src.encode_sample(value, &mut buf);
                    }
                    frame_idx += 1;
                }
                sink(buf);
                if src.paced {
                    // By the clock, as a microphone would, however long the
                    // work in between took.
                    due += buffer_period;
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                }
            }
        });

        Ok(SourceHandle::new(stop, join))
    }
}

/// Go ahead of ordinary threads, as those of real microphones do. A busy
/// Windows machine otherwise keeps this one waiting for a second at a time.
fn hurry() {
    #[cfg(windows)]
    {
        const TIME_CRITICAL: i32 = 15;
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        // SAFETY: the handle stands for the calling thread, and is always valid.
        unsafe { SetThreadPriority(GetCurrentThread(), TIME_CRITICAL) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::manifest::TrackKind;
    use std::sync::Mutex;

    #[test]
    fn info_reports_declared_params() {
        let s = SineSource::test(48_000, 2, SampleFormat::I16, 100);
        let info = s.info();
        assert_eq!(info.kind, TrackKind::Audio);
        let a = info.audio.unwrap();
        assert_eq!(a.sample_rate, 48_000);
        assert_eq!(a.channels, 2);
        assert_eq!(a.format, SampleFormat::I16);
    }

    #[test]
    fn emits_exact_byte_count_for_bounded_source() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let sink_out = out.clone();
        // 1000 frames, stereo, i16 => 1000 * 2ch * 2bytes = 4000 bytes.
        let s = SineSource::test(48_000, 2, SampleFormat::I16, 1000);
        let handle = Box::new(s)
            .start(Box::new(move |buf| sink_out.lock().unwrap().extend(buf)))
            .unwrap();
        handle.join();
        assert_eq!(out.lock().unwrap().len(), 4000);
    }

    #[test]
    fn f32_source_produces_four_bytes_per_sample() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let sink_out = out.clone();
        let s = SineSource::test(8_000, 1, SampleFormat::F32, 200);
        let handle = Box::new(s)
            .start(Box::new(move |buf| sink_out.lock().unwrap().extend(buf)))
            .unwrap();
        handle.join();
        assert_eq!(out.lock().unwrap().len(), 200 * 4);
    }

    #[test]
    fn paced_source_stops_promptly_on_handle_stop() {
        let out = Arc::new(Mutex::new(0usize));
        let sink_out = out.clone();
        let s = SineSource::tone(48_000, SampleFormat::I16);
        let handle = Box::new(s)
            .start(Box::new(move |buf| *sink_out.lock().unwrap() += buf.len()))
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        handle.stop();
        // Some audio was produced and the thread joined without hanging.
        assert!(*out.lock().unwrap() > 0);
    }
}
