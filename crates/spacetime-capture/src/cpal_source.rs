//! Real microphone capture via cpal.
//!
//! Feature-gated (`cpal-backend`) because it needs a platform audio backend at
//! build time. The cpal `Stream` is not `Send` on every platform, so the stream
//! is built and kept alive entirely inside a dedicated thread that parks until
//! the [`SourceHandle`] signals stop — keeping the handle itself `Send`.

use crate::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use spacetime_core::manifest::{AudioParams, SampleFormat};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How often open devices look for something to do.
const POLL: Duration = Duration::from_millis(100);

/// Counts calls to [`restart_audio`].
static RESTARTS: AtomicUsize = AtomicUsize::new(0);

/// Start every open device again. Phones stop them all for a phone call, and
/// leave them stopped.
pub fn restart_audio() {
    RESTARTS.fetch_add(1, Ordering::SeqCst);
}

/// Restart `stream` if that has been asked for since `seen`.
fn restart_if_asked(stream: &cpal::Stream, seen: &mut usize) -> bool {
    let asked = RESTARTS.load(Ordering::SeqCst);
    if asked == *seen {
        return false;
    }
    *seen = asked;
    // Pausing first, since it still believes it's playing.
    let _ = stream.pause();
    if let Err(e) = stream.play() {
        log::error!("restarting audio: {e}");
    }
    true
}

/// Buffers per second asked of devices: latency is felt on a call.
const BUFFERS_PER_SECOND: u32 = 50;

/// Microphones, the system default first.
pub fn input_names() -> Vec<String> {
    let host = cpal::default_host();
    names(host.default_input_device(), host.input_devices().ok())
}

/// Speakers and headphones, the system default first.
pub fn output_names() -> Vec<String> {
    let host = cpal::default_host();
    names(host.default_output_device(), host.output_devices().ok())
}

fn names(
    default: Option<cpal::Device>,
    all: Option<impl Iterator<Item = cpal::Device>>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for device in default.into_iter().chain(all.into_iter().flatten()) {
        if let Ok(name) = device.name()
            && !names.contains(&name)
            && is_real(&name)
        {
            names.push(name);
        }
    }
    names
}

/// ALSA lists every plugin and channel layout as if it were a device.
fn is_real(name: &str) -> bool {
    !cfg!(target_os = "linux")
        || matches!(name, "default" | "pipewire" | "pulse")
        || name.starts_with("sysdefault:")
}

/// The named device, or the default when `name` is `None`. Naming one that is
/// gone is an error: silently recording the wrong microphone is worse.
fn find(
    name: Option<&str>,
    default: Option<cpal::Device>,
    mut all: impl Iterator<Item = cpal::Device>,
) -> Result<cpal::Device, CaptureError> {
    match name {
        None => default,
        Some(name) => all.find(|d| d.name().is_ok_and(|n| n == name)),
    }
    .ok_or(CaptureError::NoDevice)
}

fn backend(e: impl std::fmt::Display) -> CaptureError {
    CaptureError::Backend(e.to_string())
}

/// The device's own configuration, with the smallest comfortable buffer it
/// accepts. What drivers advertise and what they accept differ, so `works` is
/// asked to actually open each candidate.
fn low_latency(
    config: &cpal::SupportedStreamConfig,
    works: impl Fn(&cpal::StreamConfig) -> bool,
) -> cpal::StreamConfig {
    let mut stream = config.config();
    let want = config.sample_rate().0 / BUFFERS_PER_SECOND;
    if let cpal::SupportedBufferSize::Range { min, max } = *config.buffer_size()
        && min <= max
    {
        let tidy = want.next_power_of_two();
        for size in [want, tidy, 2 * tidy, 4 * tidy] {
            stream.buffer_size = cpal::BufferSize::Fixed(size.clamp(min, max));
            if works(&stream) {
                return stream;
            }
        }
    }
    stream.buffer_size = cpal::BufferSize::Default;
    stream
}

/// An open output device. Plays until dropped.
pub struct Speakers {
    pub name: String,
    stop: mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Speakers {
    /// Open the named device, or the default. `make_fill` is told the sample
    /// rate and channel count, and returns what fills each interleaved buffer.
    pub fn open<F>(
        name: Option<&str>,
        make_fill: impl FnOnce(u32, u16) -> F,
    ) -> Result<Self, CaptureError>
    where
        F: FnMut(&mut [f32]) + Send + 'static,
    {
        let host = cpal::default_host();
        let device = find(
            name,
            host.default_output_device(),
            host.output_devices().map_err(backend)?,
        )?;
        let config = device.default_output_config().map_err(backend)?;
        let format = config.sample_format();
        if !matches!(format, cpal::SampleFormat::F32 | cpal::SampleFormat::I16) {
            return Err(CaptureError::UnsupportedFormat);
        }
        let name = device.name().unwrap_or_default();
        let mut fill = make_fill(config.sample_rate().0, config.channels());
        let stream_config = low_latency(&config, |c| {
            let quiet = |out: &mut cpal::Data, _: &cpal::OutputCallbackInfo| {
                out.bytes_mut().fill(0);
            };
            device
                .build_output_stream_raw(c, format, quiet, |_| {}, None)
                .is_ok()
        });
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel();
        // The stream can't leave the thread that made it on every platform.
        let thread = std::thread::spawn(move || {
            let on_error = |e| log::error!("speaker error: {e}");
            let stream = if format == cpal::SampleFormat::F32 {
                let play = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| fill(out);
                device.build_output_stream(&stream_config, play, on_error, None)
            } else {
                let mut float = Vec::new();
                let play = move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                    float.resize(out.len(), 0.0);
                    fill(&mut float);
                    for (o, s) in out.iter_mut().zip(&float) {
                        *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                };
                device.build_output_stream(&stream_config, play, on_error, None)
            };
            let started = stream
                .map_err(backend)
                .and_then(|s| s.play().map_err(backend).map(|()| s));
            match started {
                Ok(stream) => {
                    let _ = ready_tx.send(Ok(()));
                    let mut restarts = RESTARTS.load(Ordering::SeqCst);
                    while stopped.recv_timeout(POLL) == Err(mpsc::RecvTimeoutError::Timeout) {
                        restart_if_asked(&stream, &mut restarts);
                    }
                }
                Err(e) => drop(ready_tx.send(Err(e))),
            }
        });
        ready_rx
            .recv()
            .map_err(|_| backend("speaker thread died"))??;
        Ok(Self {
            name,
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Captures from an input device.
pub struct CpalSource {
    params: AudioParams,
    config: cpal::SupportedStreamConfig,
    device: cpal::Device,
}

impl CpalSource {
    /// Open the named input device, or the default, in its own configuration.
    pub fn open(name: Option<&str>) -> Result<Self, CaptureError> {
        let host = cpal::default_host();
        let device = find(
            name,
            host.default_input_device(),
            host.input_devices().map_err(backend)?,
        )?;
        let config = device.default_input_config().map_err(backend)?;

        let format = match config.sample_format() {
            cpal::SampleFormat::I16 => SampleFormat::I16,
            cpal::SampleFormat::F32 => SampleFormat::F32,
            other => {
                log::warn!("unsupported input sample format {other:?}");
                return Err(CaptureError::UnsupportedFormat);
            }
        };

        let params = AudioParams {
            sample_rate: config.sample_rate().0,
            channels: config.channels(),
            format,
        };
        Ok(Self {
            params,
            config,
            device,
        })
    }

    pub fn name(&self) -> String {
        self.device.name().unwrap_or_default()
    }
}

impl Source for CpalSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::audio(self.params.clone())
    }

    fn start(self: Box<Self>, mut sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let CpalSource {
            params,
            config,
            device,
        } = *self;

        // The cpal callback forwards raw little-endian PCM bytes over an mpsc
        // channel; the worker thread drains it into the sink. This keeps the
        // audio callback allocation-light and off the sink's code path.
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let config = low_latency(&config, |c| {
            device
                .build_input_stream_raw(c, config.sample_format(), |_, _| {}, |_| {}, None)
                .is_ok()
        });

        let join = std::thread::spawn(move || {
            let err_fn = |e| log::error!("cpal stream error: {e}");
            let stream = match params.format {
                SampleFormat::I16 => device.build_input_stream(
                    &config,
                    move |data: &[i16], _| {
                        let mut buf = Vec::with_capacity(data.len() * 2);
                        for s in data {
                            buf.extend_from_slice(&s.to_le_bytes());
                        }
                        let _ = tx.send(buf);
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::F32 => device.build_input_stream(
                    &config,
                    move |data: &[f32], _| {
                        let mut buf = Vec::with_capacity(data.len() * 4);
                        for s in data {
                            buf.extend_from_slice(&s.to_le_bytes());
                        }
                        let _ = tx.send(buf);
                    },
                    err_fn,
                    None,
                ),
            };

            let stream = match stream {
                Ok(s) => match s.play() {
                    Ok(()) => {
                        let _ = ready_tx.send(Ok(()));
                        s
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                },
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };

            let sample = match params.format {
                SampleFormat::I16 => 2,
                SampleFormat::F32 => 4,
            };
            let frame_bytes = usize::from(params.channels) * sample;
            let bytes_per_second = params.sample_rate as usize * frame_bytes;
            let mut restarts = RESTARTS.load(Ordering::SeqCst);
            let mut last = Instant::now();
            while !stop_thread.load(Ordering::SeqCst) {
                if restart_if_asked(&stream, &mut restarts) {
                    // Silence for the time missed, so what follows stays in step
                    // with everyone else's recordings.
                    let frames = last.elapsed().as_secs_f64() * f64::from(params.sample_rate);
                    let mut missed = frames as usize * frame_bytes;
                    while missed > 0 {
                        let some = missed.min(bytes_per_second);
                        sink(vec![0; some]);
                        missed -= some;
                    }
                    last = Instant::now();
                }
                match rx.recv_timeout(POLL) {
                    Ok(buf) => {
                        last = Instant::now();
                        sink(buf);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            // Drain anything already captured before tearing down the stream.
            while let Ok(buf) = rx.try_recv() {
                sink(buf);
            }
            drop(stream);
        });

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(SourceHandle::new(stop, join)),
            Ok(Err(e)) => Err(CaptureError::Backend(e)),
            Err(_) => Err(CaptureError::Backend("capture thread died".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays silence. `cargo test -p spacetime-capture --features cpal-backend
    /// -- --ignored`.
    #[test]
    #[ignore = "needs an output device"]
    fn speakers_run_at_real_time_in_small_blocks() {
        println!("inputs {:?}\noutputs {:?}", input_names(), output_names());
        let (frames, largest) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (count, max) = (frames.clone(), largest.clone());
        let mut rate = 0;
        let speakers = Speakers::open(None, |hz, channels| {
            rate = hz as usize;
            move |out: &mut [f32]| {
                out.fill(0.0);
                let n = out.len() / channels as usize;
                count.fetch_add(n, Ordering::Relaxed);
                max.fetch_max(n, Ordering::Relaxed);
            }
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let before = frames.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_secs(2));
        let played = frames.load(Ordering::Relaxed) - before;
        let largest = largest.load(Ordering::Relaxed);
        println!(
            "{}: {rate} Hz, {played} frames in 2 s, blocks up to {largest}",
            speakers.name
        );
        assert!((played as f32 / (2 * rate) as f32 - 1.0).abs() < 0.1);
        assert!(largest <= rate / 10);
        assert!(Speakers::open(Some("no such device"), |_, _| |_: &mut [f32]| {}).is_err());
    }
}
