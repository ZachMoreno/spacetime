//! One open microphone, heard by several listeners.
//!
//! The call, the recording and the level meter all want the same samples.
//! Opening the device once per listener fails outright on some systems and lets
//! the listeners disagree on others, so it is opened once and fanned out.

use crate::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo, rms_level};
use spacetime_core::manifest::AudioParams;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Shared {
    name: String,
    params: AudioParams,
    listeners: Mutex<Vec<(u64, FrameSink)>>,
    next_id: AtomicU64,
    level: AtomicU32,
    /// Keeps the device open. Cleared by the last [`Mic`] or tap to go.
    capture: Mutex<Option<SourceHandle>>,
}

/// A microphone that is open for as long as this, or anything listening to it,
/// exists.
#[derive(Clone)]
pub struct Mic(Arc<Shared>);

impl Mic {
    pub fn open(name: impl Into<String>, source: Box<dyn Source>) -> Result<Self, CaptureError> {
        let params = source.info().audio.ok_or(CaptureError::UnsupportedFormat)?;
        let shared = Arc::new(Shared {
            name: name.into(),
            params: params.clone(),
            listeners: Mutex::default(),
            next_id: AtomicU64::new(0),
            level: AtomicU32::new(0),
            capture: Mutex::default(),
        });
        // Weak, or the capture would keep itself alive.
        let to = Arc::downgrade(&shared);
        let handle = source.start(Box::new(move |pcm| {
            let Some(to) = to.upgrade() else { return };
            let level = rms_level(&pcm, params.format);
            to.level.store(level.to_bits(), Ordering::Relaxed);
            for (_, sink) in to.listeners.lock().unwrap().iter_mut() {
                sink(pcm.clone());
            }
        }))?;
        *shared.capture.lock().unwrap() = Some(handle);
        Ok(Self(shared))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn params(&self) -> &AudioParams {
        &self.0.params
    }

    /// RMS of the latest buffer, 0.0..=1.0.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.level.load(Ordering::Relaxed))
    }

    /// Hand every buffer to `sink` until the tap is dropped. `sink` must return
    /// promptly: other listeners wait for it.
    pub fn listen(&self, sink: FrameSink) -> MicTap {
        let id = self.0.next_id.fetch_add(1, Ordering::Relaxed);
        self.0.listeners.lock().unwrap().push((id, sink));
        MicTap {
            mic: self.clone(),
            id,
        }
    }

    /// This microphone as something to record.
    pub fn source(&self) -> Box<dyn Source> {
        Box::new(MicSource(self.clone()))
    }
}

/// A listener's hold on a [`Mic`].
pub struct MicTap {
    mic: Mic,
    id: u64,
}

impl Drop for MicTap {
    fn drop(&mut self) {
        let mut listeners = self.mic.0.listeners.lock().unwrap();
        listeners.retain(|(id, _)| *id != self.id);
    }
}

struct MicSource(Mic);

impl Source for MicSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::audio(self.0.params().clone())
    }

    fn start(self: Box<Self>, sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let tap = self.0.listen(sink);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let join = std::thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            drop(tap);
        });
        Ok(SourceHandle::new(stop, join))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SineSource;
    use spacetime_core::manifest::SampleFormat;

    #[test]
    fn everyone_hears_the_same_and_leaving_is_clean() {
        let mic = Mic::open(
            "tone",
            Box::new(SineSource::tone(48_000, SampleFormat::F32)),
        )
        .unwrap();
        let heard: [Arc<Mutex<Vec<u8>>>; 2] = Default::default();
        let sink = |to: &Arc<Mutex<Vec<u8>>>| -> FrameSink {
            let to = to.clone();
            Box::new(move |pcm| to.lock().unwrap().extend(pcm))
        };
        let tap = mic.listen(sink(&heard[0]));
        let recording = mic.source().start(sink(&heard[1])).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(mic.level() > 0.01);
        drop(tap);
        let first = heard[0].lock().unwrap().len();
        // The recording holds the device open by itself.
        drop(mic);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(heard[0].lock().unwrap().len(), first);
        assert!(heard[1].lock().unwrap().len() > first);
        recording.stop();
        let end = heard[1].lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(heard[1].lock().unwrap().len(), end);
    }
}
