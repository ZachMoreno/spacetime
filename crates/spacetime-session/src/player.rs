//! Plays recordings back, on the host.
//!
//! Webviews can't be relied on to play media: on Linux it depends on which
//! system packages happen to be there. Everything needed is already in the app
//! for the call, so playback uses that. Sound goes to the speakers, pictures
//! to [`Pictures`] under [`PLAYER`], and the sound card keeps the time.

use crate::film::Film;
use crate::pictures::Pictures;
use anyhow::{Context, Result};
use serde::Serialize;
use spacetime_core::manifest::{AudioParams, SampleFormat};
use spacetime_mix::{FilmDecoder, Resampler};
use spacetime_storage::track::{data_offset, read_data};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Key for the picture being played.
pub const PLAYER: &str = "player";
/// Sound decoded ahead, in seconds.
const AHEAD: f64 = 0.25;
/// A picture this late isn't worth drawing.
const LATE: f64 = 0.1;

/// What to play.
pub(crate) struct Reel {
    pub file: String,
    pub video: Option<PathBuf>,
    pub audio: Option<(PathBuf, AudioParams)>,
}

/// What a UI shows of it.
#[derive(Clone, Debug, Serialize)]
pub struct Playback {
    pub file: String,
    pub has_video: bool,
    pub has_sound: bool,
    pub playing: bool,
    pub at: f64,
    pub seconds: f64,
    pub problem: Option<String>,
}

struct State {
    playing: bool,
    at: f64,
    seconds: f64,
    /// Counts jumps, so work begun before one is recognizably stale.
    jump: u64,
    /// Interleaved stereo at the speaker's rate, starting at `at`.
    sound: VecDeque<[f32; 2]>,
    /// No more sound will come: silence is right, not a delay.
    silent: bool,
    /// Without a sound card keeping time, when `at` was last brought up to date.
    ticked: Option<Instant>,
    problem: Option<String>,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap();
        if let Some(ticked) = state.ticked.as_mut() {
            let elapsed = ticked.elapsed();
            *ticked = Instant::now();
            if state.playing {
                state.advance(elapsed.as_secs_f64());
            }
        }
        state
    }

    fn wait(&self, state: MutexGuard<'_, State>, seconds: f64) {
        let limit = Duration::from_secs_f64(seconds.clamp(0.001, 0.25));
        let _ = self.changed.wait_timeout(state, limit);
    }

    /// Fill a speaker's buffer, and move time along by what was played.
    #[cfg_attr(not(feature = "devices"), allow(dead_code))]
    fn fill(&self, out: &mut [f32], channels: usize, rate: f64) {
        out.fill(0.0);
        let mut state = self.lock();
        if !state.playing {
            return;
        }
        let mut played = 0;
        for frame in out.chunks_exact_mut(channels.max(1)) {
            let Some([l, r]) = state.sound.pop_front() else {
                if state.silent {
                    played = out.len() / channels.max(1);
                }
                break;
            };
            match frame {
                [one] => *one = (l + r) / 2.0,
                [left, right, ..] => (*left, *right) = (l, r),
                [] => {}
            }
            played += 1;
        }
        state.advance(played as f64 / rate);
        drop(state);
        self.changed.notify_all();
    }
}

impl State {
    fn advance(&mut self, seconds: f64) {
        self.at += seconds;
        if self.at >= self.seconds {
            self.at = self.seconds;
            self.playing = false;
        }
    }

    fn jump_to(&mut self, at: f64) {
        self.at = at.clamp(0.0, self.seconds);
        self.jump += 1;
        self.sound.clear();
        self.silent = false;
    }
}

/// One thing being played. Stops when dropped.
pub(crate) struct Player {
    file: String,
    has_video: bool,
    has_sound: bool,
    shared: Arc<Shared>,
    pictures: Pictures,
    #[cfg(feature = "devices")]
    _speakers: Option<spacetime_capture::Speakers>,
}

impl Player {
    /// Begin playing. `aloud` is off where nobody asked to hear it. Blocks
    /// while files and the speaker open.
    pub fn start(
        reel: Reel,
        from: f64,
        speaker: Option<String>,
        aloud: bool,
        pictures: Pictures,
    ) -> Result<Self> {
        let film = match &reel.video {
            Some(path) => Some(Film::open(path).context("Can't play this video")?),
            None => None,
        };
        let sound = match reel.audio {
            Some((path, params)) => Some(Wave::open(path, params).context("Can't play this")?),
            None => None,
        };
        let seconds = (film.as_ref().map_or(0.0, |f| f.seconds))
            .max(sound.as_ref().map_or(0.0, |s| s.seconds()));
        let (has_video, has_sound) = (film.is_some(), sound.is_some());
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                playing: true,
                at: seconds
                    * if from.is_finite() {
                        from.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                seconds,
                jump: 0,
                sound: VecDeque::new(),
                silent: false,
                ticked: None,
                problem: None,
                stop: false,
            }),
            changed: Condvar::new(),
        });

        let mut rate = None;
        #[cfg(feature = "devices")]
        let mut speakers = None;
        #[cfg(feature = "devices")]
        if has_sound && aloud {
            let fill = shared.clone();
            let opened = spacetime_capture::Speakers::open(speaker.as_deref(), |hz, channels| {
                rate = Some(hz);
                move |out: &mut [f32]| fill.fill(out, channels.into(), hz.into())
            });
            match opened {
                Ok(open) => speakers = Some(open),
                Err(e) => {
                    rate = None;
                    shared.state.lock().unwrap().problem = Some(format!("No sound: {e}"));
                }
            }
        }
        #[cfg(not(feature = "devices"))]
        let _ = (speaker, aloud, &mut rate);

        match (sound, rate) {
            (Some(sound), Some(rate)) => {
                let shared = shared.clone();
                std::thread::spawn(move || read_sound(sound, rate, &shared));
            }
            // Nothing to keep time but the clock.
            _ => shared.state.lock().unwrap().ticked = Some(Instant::now()),
        }
        pictures.clear(PLAYER);
        if let Some(film) = film {
            let (shared, pictures) = (shared.clone(), pictures.clone());
            std::thread::spawn(move || {
                if let Err(e) = show_film(film, &shared, &pictures) {
                    log::error!("playing video: {e:#}");
                    shared.lock().problem = Some(format!("The video can't be played: {e:#}"));
                }
            });
        }
        Ok(Self {
            file: reel.file,
            has_video,
            has_sound,
            shared,
            pictures,
            #[cfg(feature = "devices")]
            _speakers: speakers,
        })
    }

    pub fn set_playing(&self, playing: bool) {
        let mut state = self.shared.lock();
        if playing && state.at >= state.seconds {
            state.jump_to(0.0);
        }
        state.playing = playing;
        drop(state);
        self.shared.changed.notify_all();
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            self.shared.lock().jump_to(seconds);
            self.shared.changed.notify_all();
        }
    }

    pub fn view(&self) -> Playback {
        let state = self.shared.lock();
        Playback {
            file: self.file.clone(),
            has_video: self.has_video,
            has_sound: self.has_sound,
            playing: state.playing,
            at: state.at,
            seconds: state.seconds,
            problem: state.problem.clone(),
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.changed.notify_all();
        self.pictures.clear(PLAYER);
    }
}

/// A recorded microphone.
pub(crate) struct Wave {
    path: PathBuf,
    pub params: AudioParams,
    /// Bytes per moment in time, across channels.
    block: u64,
    /// How many of those there are.
    pub len: u64,
}

impl Wave {
    pub fn open(path: PathBuf, params: AudioParams) -> Result<Self> {
        let block = u64::from(params.channels) * params.format.bytes_per_sample() as u64;
        anyhow::ensure!(block > 0 && params.sample_rate > 0, "unknown sound format");
        let bytes = std::fs::metadata(&path)?.len();
        let data = bytes.saturating_sub(data_offset(Some(&params)));
        anyhow::ensure!(data >= block, "nothing recorded yet");
        Ok(Self {
            path,
            params,
            block,
            len: data / block,
        })
    }

    fn seconds(&self) -> f64 {
        self.len as f64 / f64::from(self.params.sample_rate)
    }

    /// Up to `count` moments from `start`, as left and right.
    pub fn read(&self, start: u64, count: u64) -> Result<[Vec<f32>; 2]> {
        let count = count.min(self.len.saturating_sub(start));
        let bytes = read_data(
            &self.path,
            Some(&self.params),
            start * self.block,
            (count * self.block) as usize,
        )?;
        let samples: Vec<f32> = match self.params.format {
            SampleFormat::I16 => (bytes.chunks_exact(2))
                .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
                .collect(),
            SampleFormat::F32 => (bytes.chunks_exact(4))
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .map(|s| if s.is_finite() { s } else { 0.0 })
                .collect(),
        };
        let channels = usize::from(self.params.channels);
        let side = |n: usize| (samples.chunks_exact(channels).map(|c| c[n])).collect();
        Ok([side(0), side(1.min(channels - 1))])
    }
}

/// Keep a little sound ready, from wherever playback is.
fn read_sound(wave: Wave, rate: u32, shared: &Shared) {
    let from = wave.params.sample_rate;
    let resamplers = || [(); 2].map(|()| Resampler::new(from, rate));
    let mut convert = resamplers();
    let (mut jump, mut next) = (None, 0);
    loop {
        let state = shared.lock();
        if state.stop {
            return;
        }
        if jump != Some(state.jump) {
            jump = Some(state.jump);
            next = (state.at * f64::from(from)) as u64;
            convert = resamplers();
        }
        if state.silent || state.sound.len() as f64 > AHEAD * f64::from(rate) {
            shared.wait(state, AHEAD / 4.0);
            continue;
        }
        drop(state);

        let block = u64::from(from / 20).max(1);
        let read = wave.read(next, block);
        next += block;
        let [mut left, mut right] = [Vec::new(), Vec::new()];
        let done = match read {
            Ok([l, r]) => {
                convert[0].process(&l, 1.0, &mut left);
                convert[1].process(&r, 1.0, &mut right);
                next >= wave.len
            }
            Err(e) => {
                log::error!("reading sound: {e:#}");
                true
            }
        };
        let mut state = shared.lock();
        if jump == Some(state.jump) {
            state
                .sound
                .extend(left.into_iter().zip(right).map(|(l, r)| [l, r]));
            state.silent = done;
        }
    }
}

/// Show each picture when its time comes, skipping any it is too late for.
fn show_film(mut film: Film, shared: &Shared, pictures: &Pictures) -> Result<()> {
    let mut decoder = FilmDecoder::new()?;
    // The next frame to decode, and the last one drawn.
    let (mut next, mut drawn) = (0, None);
    let mut jump = None;
    loop {
        let state = shared.lock();
        if state.stop {
            return Ok(());
        }
        if jump != Some(state.jump) {
            jump = Some(state.jump);
            drawn = None;
            next = film.key_before(film.frame_at(state.at));
        }
        let (at, playing) = (state.at, state.playing);
        let due = film.frame_at(at);
        if next > due || drawn == Some(due) {
            let until = film.frames.get(next).map_or(1.0, |f| f.at - at);
            shared.wait(state, if playing { until } else { 1.0 });
            continue;
        }
        drop(state);

        // Far behind, starting over from a later keyframe is quicker.
        let key = film.key_before(due);
        next = next.max(key);
        // Everything leading up to a picture must be decoded, but not drawn.
        let wanted = next == due || at - film.frames[next].at < LATE && playing && drawn.is_some();
        let look = wanted.then_some(film.look);
        if let Some(jpeg) = decoder.decode(&film.read(next)?, look)? {
            // Unless we've since jumped elsewhere.
            let state = shared.lock();
            if jump == Some(state.jump) && !state.stop {
                pictures.show(PLAYER, jpeg);
            }
            drawn = Some(next);
        }
        next += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(seconds: u32) -> (tempfile::TempDir, Wave) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let params = AudioParams {
            sample_rate: 44_100,
            channels: 1,
            format: SampleFormat::F32,
        };
        let mut file = spacetime_storage::TrackFile::create(&path, Some(&params)).unwrap();
        // Each sample says when it is, up to 1.
        let end = 44_100 * seconds;
        let data = (0..end).flat_map(|n| (n as f32 / end as f32).to_le_bytes());
        file.append(&data.collect::<Vec<_>>()).unwrap();
        drop(file);
        (dir, Wave::open(path, params).unwrap())
    }

    /// The sound card is the clock, through seeks and to the very end.
    #[test]
    fn sound_heard_matches_the_time_shown() {
        let (_dir, wave) = wave(4);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                playing: true,
                at: 0.0,
                seconds: wave.seconds(),
                jump: 0,
                sound: VecDeque::new(),
                silent: false,
                ticked: None,
                problem: None,
                stop: false,
            }),
            changed: Condvar::new(),
        });
        let reader = {
            let shared = shared.clone();
            std::thread::spawn(move || read_sound(wave, 48_000, &shared))
        };
        let mut out = [0.0; 960];
        let mut hear = |n: usize| {
            for _ in 0..n {
                // As a sound card would, but as fast as the reader allows.
                while {
                    let s = shared.lock();
                    s.sound.len() < 480 && !s.silent
                } {
                    std::thread::sleep(Duration::from_millis(1));
                }
                let before = shared.lock().at;
                shared.fill(&mut out, 2, 48_000.0);
                let expected = before / 4.0;
                let heard = f64::from(out[200]);
                assert!(
                    (heard - expected).abs() < 0.002 || !(0.01..=3.95).contains(&before),
                    "at {before}: heard {heard}, expected {expected}"
                );
            }
        };
        hear(50);
        assert!((shared.lock().at - 0.5).abs() < 0.001);
        shared.lock().jump_to(3.0);
        hear(105);
        let state = shared.lock();
        assert!(!state.playing && state.at == state.seconds);
        drop(state);
        shared.lock().stop = true;
        shared.changed.notify_all();
        reader.join().unwrap();
    }

    /// `SPACETIME_PLAY=video.mp4 [SPACETIME_SOUND=its.wav]`, silently.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a recording"]
    async fn a_real_recording_keeps_up() {
        let video = PathBuf::from(std::env::var_os("SPACETIME_PLAY").unwrap());
        let pictures = Pictures::default();
        let reel = Reel {
            file: "it".into(),
            video: Some(video),
            audio: None,
        };
        let player = Player::start(reel, 0.0, None, false, pictures.clone()).unwrap();
        for from in [0.0, 30.7] {
            player.seek(from);
            let begun = Instant::now();
            let mut last = pictures.next(PLAYER, Duration::from_secs(5)).await.unwrap();
            println!(
                "first picture {:?} after seeking to {from}",
                begun.elapsed()
            );
            let (begun, mut shown) = (Instant::now(), 0);
            while begun.elapsed() < Duration::from_secs(5) {
                if let Some(p) = pictures.next(PLAYER, Duration::from_secs(1)).await {
                    (last, shown) = (p, shown + 1);
                }
            }
            println!("{} pictures a second, {} KB", shown / 5, last.len() / 1024);
            if let Some(out) = std::env::var_os("SPACETIME_STILL") {
                std::fs::write(out, &**last).unwrap();
            }
        }
        assert!(player.view().problem.is_none());
    }
}
