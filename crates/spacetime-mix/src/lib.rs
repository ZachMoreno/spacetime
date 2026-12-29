//! The sound and picture of the live call.
//!
//! ```text
//!  mic ─▶ echo cancel, denoise, level ─▶ Opus ─▶ packets ─▶ network
//!                  ▲ reference
//!  speakers ◀─ limit ◀─ sum ◀─ jitter buffer + Opus, per person ◀─ network
//! ```
//!
//! This is only what people hear live. Recordings take the microphone's
//! untouched samples by another route and never pass through here.
//!
//! [`LiveAudio`] runs all of it on one thread and knows nothing of devices or
//! networks: samples and packets go in and out through plain functions, so the
//! whole path is testable without either.

mod jitter;
mod live;
mod resample;
mod video;
mod voice;

pub use jitter::{JitterBuffer, Playout};
pub use live::{LiveAudio, Microphone, SpeakerFeed, SpeakerStats};
pub use resample::Resampler;
pub use video::{FilmDecoder, Look, Picture, VideoReceiver, VideoSender, jpeg};
pub use voice::{VoiceReceiver, VoiceSender, soft_limit};

/// Sample rate of everything between the devices.
pub const CALL_RATE: u32 = 48_000;
/// Samples in the 10 ms the engine works in.
pub const TICK: usize = 480;

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("call codec: {0}")]
    Codec(String),
}

impl From<opusic_c::ErrorCode> for CodecError {
    fn from(e: opusic_c::ErrorCode) -> Self {
        Self::Codec(format!("{e:?}"))
    }
}
