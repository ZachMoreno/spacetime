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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// The name of the system default input device, for equipment visibility.
pub fn default_input_name() -> Option<String> {
    cpal::default_host()
        .default_input_device()
        .and_then(|d| d.name().ok())
}

/// Captures from the system default input device.
pub struct CpalSource {
    params: AudioParams,
    config: cpal::SupportedStreamConfig,
    device: cpal::Device,
}

impl CpalSource {
    /// Open the default input device in its default configuration.
    pub fn default_input() -> Result<Self, CaptureError> {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or(CaptureError::NoDevice)?;
        let config = device
            .default_input_config()
            .map_err(|e| CaptureError::Backend(e.to_string()))?;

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

        let join = std::thread::spawn(move || {
            let err_fn = |e| log::error!("cpal stream error: {e}");
            let stream = match params.format {
                SampleFormat::I16 => device.build_input_stream(
                    &config.into(),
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
                    &config.into(),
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

            while !stop_thread.load(Ordering::SeqCst) {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(buf) => sink(buf),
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
