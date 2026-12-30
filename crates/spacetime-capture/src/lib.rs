//! Capture sources.
//!
//! A [`Source`] is anything that produces a raw media byte stream from a local
//! device. Every source delivers bytes the same way — through a [`FrameSink`]
//! callback — so the recording pipeline is oblivious to whether the bytes came
//! from a real microphone, a webcam, or a synthetic generator. That uniformity
//! is what lets the chunk/transfer machinery downstream stay source-agnostic.
//!
//! Backends that need platform libraries are feature-gated so this crate (and
//! everything above it) builds and tests without audio/FFmpeg headers present:
//! - [`SineSource`] — synthetic audio, always available, drives tests.
//! - `CpalSource` — real microphone, behind the `cpal-backend` feature.

use spacetime_core::manifest::{AudioParams, TrackKind, VideoParams};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use thiserror::Error;

mod level;
mod mic;
mod sine;
pub use level::rms_level;
pub use mic::{Mic, MicTap};
pub use sine::SineSource;

#[cfg(feature = "cpal-backend")]
mod cpal_source;
#[cfg(feature = "cpal-backend")]
pub use cpal_source::{CpalSource, Speakers, input_names, output_names, restart_audio};

/// A callback the source invokes with each raw byte buffer it captures. For
/// audio, buffers are interleaved PCM in the source's declared [`SampleFormat`].
///
/// [`SampleFormat`]: spacetime_core::manifest::SampleFormat
pub type FrameSink = Box<dyn FnMut(Vec<u8>) + Send>;

/// Describes what a source will produce, so the pipeline can build the track
/// manifest before a single byte is captured.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInfo {
    pub kind: TrackKind,
    pub audio: Option<AudioParams>,
    pub video: Option<VideoParams>,
}

impl SourceInfo {
    pub fn audio(params: AudioParams) -> Self {
        Self {
            kind: TrackKind::Audio,
            audio: Some(params),
            video: None,
        }
    }

    pub fn video(params: VideoParams) -> Self {
        Self {
            kind: TrackKind::Video,
            audio: None,
            video: Some(params),
        }
    }
}

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("no capture device available")]
    NoDevice,
    #[error("device does not support a usable format")]
    UnsupportedFormat,
    #[error("capture backend error: {0}")]
    Backend(String),
}

/// A source of raw media captured from a local device.
///
/// `start` consumes the source (a source is started once) and returns a
/// [`SourceHandle`]; capture runs until that handle is stopped or dropped.
pub trait Source: Send {
    /// The stream this source will produce. Available before `start`.
    fn info(&self) -> SourceInfo;

    /// Begin capturing, delivering each raw buffer to `sink`.
    fn start(self: Box<Self>, sink: FrameSink) -> Result<SourceHandle, CaptureError>;
}

/// Owns a running capture. Stops on [`stop`](Self::stop) or on drop, so a
/// forgotten handle can never leak a live device stream.
#[derive(Debug)]
pub struct SourceHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl SourceHandle {
    /// Construct a handle from a stop flag and the worker thread it controls.
    /// Backends build this after spawning their capture thread.
    pub fn new(stop: Arc<AtomicBool>, join: JoinHandle<()>) -> Self {
        Self {
            stop,
            join: Some(join),
        }
    }

    /// Signal the capture thread to stop and wait for it to drain.
    pub fn stop(mut self) {
        self.shutdown();
    }

    /// Wait for the source to finish on its own *without* signalling stop.
    /// Only meaningful for bounded sources (e.g. a [`SineSource`] with
    /// `max_frames`); on an unbounded source this blocks forever.
    pub fn join(mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The capture thread itself may drop the last reference to a source.
        if let Some(join) = self.join.take()
            && join.thread().id() != std::thread::current().id()
        {
            let _ = join.join();
        }
    }
}

impl Drop for SourceHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}
