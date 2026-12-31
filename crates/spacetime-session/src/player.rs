//! Plays recordings back, on the host.
//!
//! Webviews can't be relied on to play media: on Linux it depends on which
//! system packages happen to be there. Everything needed is already in the app
//! for the call, so playback uses that. Sound goes to the speakers, pictures
//! to [`Pictures`] under [`PLAYER`], and the sound card keeps the time.

use crate::film::Film;
use crate::mix::{Mixer, Span, join};
use crate::pictures::Pictures;
use anyhow::{Context, Result};
use serde::Serialize;
use spacetime_core::manifest::{AudioParams, SampleFormat};
use spacetime_mix::FilmDecoder;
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

/// One file to play, or two: a camera and its sound.
pub(crate) struct Reel {
    pub file: String,
    pub video: Option<PathBuf>,
    pub audio: Option<(PathBuf, AudioParams)>,
}

impl Reel {
    fn open(self) -> Result<Program> {
        let whole = |seconds: f64| {
            vec![Span {
                at: 0.0,
                from: 0.0,
                to: seconds,
            }]
        };
        let film = match &self.video {
            Some(path) => Some(Film::open(path).context("Can't play this video")?),
            None => None,
        };
        let sound = match self.audio {
            Some((path, params)) => Some(Wave::open(path, params).context("Can't play this")?),
            None => None,
        };
        Ok(Program {
            file: self.file,
            edit: None,
            seconds: (film.as_ref().map_or(0.0, |f| f.seconds))
                .max(sound.as_ref().map_or(0.0, Wave::seconds)),
            films: (film.into_iter())
                .map(|f| (PLAYER.to_string(), whole(f.seconds), f))
                .map(|(key, spans, f)| (key, f, spans))
                .collect(),
            sounds: (sound.into_iter())
                .map(|s| (whole(s.seconds()), s))
                .map(|(spans, s)| (s, spans))
                .collect(),
        })
    }
}

/// Any number of recordings, and when each is seen and heard.
pub(crate) struct Program {
    pub file: String,
    /// The recording this is an edit of.
    pub edit: Option<usize>,
    /// With what to show each as.
    pub films: Vec<(String, Film, Vec<Span>)>,
    pub sounds: Vec<(Wave, Vec<Span>)>,
    pub seconds: f64,
}

/// What a UI shows of it.
#[derive(Clone, Debug, Serialize)]
pub struct Playback {
    pub file: String,
    /// Which recording it's an edit of, if it's not just a file.
    pub edit: Option<usize>,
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
    edit: Option<usize>,
    has_video: bool,
    has_sound: bool,
    /// Pictures shown as these.
    keys: Vec<String>,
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
        let program = reel.open()?;
        let from = if from.is_finite() { from } else { 0.0 };
        let at = program.seconds * from.clamp(0.0, 1.0);
        Self::run(program, at, true, speaker, aloud, pictures)
    }

    /// As for [`start`](Self::start), from `at` seconds.
    pub fn run(
        program: Program,
        at: f64,
        playing: bool,
        speaker: Option<String>,
        aloud: bool,
        pictures: Pictures,
    ) -> Result<Self> {
        let Program {
            file,
            edit,
            films,
            sounds,
            seconds,
        } = program;
        let (has_video, has_sound) = (!films.is_empty(), !sounds.is_empty());
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                playing,
                at: if at.is_finite() {
                    at.clamp(0.0, seconds)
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

        match rate {
            Some(rate) => {
                let shared = shared.clone();
                std::thread::spawn(move || read_sound(Mixer::new(sounds, rate), rate, &shared));
            }
            // Nothing to keep time but the clock.
            _ => shared.state.lock().unwrap().ticked = Some(Instant::now()),
        }
        let keys: Vec<_> = films.iter().map(|(key, ..)| key.clone()).collect();
        for (key, film, spans) in films {
            pictures.clear(&key);
            let (shared, pictures) = (shared.clone(), pictures.clone());
            let spans = join(spans);
            std::thread::spawn(move || {
                if let Err(e) = show_film(film, &spans, &key, &shared, &pictures) {
                    log::error!("playing video: {e:#}");
                    shared.lock().problem = Some(format!("The video can't be played: {e:#}"));
                }
            });
        }
        Ok(Self {
            file,
            edit,
            has_video,
            has_sound,
            keys,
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
            edit: self.edit,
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
        for key in &self.keys {
            self.pictures.clear(key);
        }
    }
}

/// A recorded microphone.
#[derive(Clone)]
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

    pub fn seconds(&self) -> f64 {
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
fn read_sound(mut mixer: Mixer, rate: u32, shared: &Shared) {
    let mut jump = None;
    loop {
        let state = shared.lock();
        if state.stop {
            return;
        }
        if jump != Some(state.jump) {
            jump = Some(state.jump);
            mixer.seek(state.at);
        }
        if state.silent || state.sound.len() as f64 > AHEAD * f64::from(rate) {
            shared.wait(state, AHEAD / 4.0);
            continue;
        }
        drop(state);

        let read = mixer.read((rate / 20).max(1) as usize);
        let mut state = shared.lock();
        if jump == Some(state.jump) {
            state.sound.extend(read);
            state.silent = mixer.is_over();
        }
    }
}

/// Show each picture when its time comes, skipping any it is too late for, and
/// none where `spans` has a gap.
fn show_film(
    mut film: Film,
    spans: &[Span],
    key: &str,
    shared: &Shared,
    pictures: &Pictures,
) -> Result<()> {
    let mut decoder = FilmDecoder::new()?;
    // The next frame to decode, the last to come out, and the last one drawn.
    let (mut next, mut out, mut drawn) = (0, None, None);
    let mut jump = None;
    loop {
        let state = shared.lock();
        if state.stop {
            return Ok(());
        }
        let playing = state.playing;
        // At the very end, stay on the last picture.
        let end = state.at >= state.seconds;
        let now = spans.iter().position(|s| {
            s.at <= state.at && (state.at < s.end() || end && state.at < s.end() + 0.001)
        });
        let Some(now) = now else {
            if jump.take().is_some() {
                pictures.clear(key);
            }
            let ahead = (spans.iter().map(|s| s.at - state.at)).filter(|s| *s > 0.0);
            let until = ahead.fold(1.0, f64::min);
            shared.wait(state, if playing { until } else { 1.0 });
            continue;
        };
        let at = spans[now].from + state.at - spans[now].at;
        if jump != Some((state.jump, now)) {
            jump = Some((state.jump, now));
            (out, drawn) = (None, None);
            next = film.key_before(film.frame_at(at));
            decoder.restart()?;
        }
        let due = film.frame_at(at);
        if out >= Some(due) {
            let until = film.frames.get(due + 1).map_or(1.0, |f| f.at - at);
            shared.wait(state, if playing { until } else { 1.0 });
            continue;
        }
        drop(state);

        // Far behind, starting over from a later keyframe is quicker.
        next = next.max(film.key_before(due));
        // Everything leading up to a picture must be decoded, but not drawn.
        let frame = (next < film.frames.len())
            .then(|| film.read(next))
            .transpose()?;
        let look = |n: usize| {
            let soon = || at - film.frames[n].at < LATE && playing && drawn.is_some();
            (n == due || n < due && soon()).then_some(film.look)
        };
        let shown = match frame {
            Some(frame) => decoder.decode(next, &frame, look)?,
            // One may have been held back for a frame that isn't coming.
            None => decoder.finish(look)?.or(Some((due, None))),
        };
        next += 1;
        let Some((n, jpeg)) = shown else { continue };
        out = Some(n);
        if let Some(jpeg) = jpeg {
            // Unless we've since jumped elsewhere.
            let state = shared.lock();
            if jump.is_some_and(|(jump, _)| jump == state.jump) && !state.stop {
                pictures.show(key, jpeg);
            }
            drawn = out;
        }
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
            let whole = Span {
                at: 0.0,
                from: 0.0,
                to: wave.seconds(),
            };
            let mixer = Mixer::new(vec![(wave, vec![whole])], 48_000);
            std::thread::spawn(move || read_sound(mixer, 48_000, &shared))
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

    /// Apple's encoder makes the decoder hold pictures back. Recorded by the
    /// helper on an Intel Mac.
    #[tokio::test(flavor = "multi_thread")]
    async fn every_picture_of_a_macs_video_is_shown() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/apple.mp4");
        let film = Film::open(path.as_ref()).unwrap();
        let (times, seconds): (Vec<_>, _) =
            (film.frames.iter().map(|f| f.at).collect(), film.seconds);
        assert!(times.len() > 8);
        let whole = Span {
            at: 0.0,
            from: 0.0,
            to: seconds,
        };
        let program = Program {
            file: "it".into(),
            edit: None,
            films: vec![(PLAYER.into(), film, vec![whole])],
            sounds: Vec::new(),
            seconds,
        };
        let pictures = Pictures::default();
        let second = Duration::from_secs(5);
        let player = Player::run(program, 0.0, false, None, false, pictures.clone()).unwrap();
        let mut stills = Vec::new();
        // Paused at each in turn, and then backwards.
        for at in times.iter().chain(times.iter().rev()) {
            player.seek(at + 0.001);
            let still = pictures.next(PLAYER, second).await;
            stills.push(still.unwrap_or_else(|| panic!("nothing at {at}: {:?}", player.view())));
        }
        // The same ones either way, and no two alike.
        let (there, back) = stills.split_at(times.len());
        assert!(there.iter().eq(back.iter().rev()));
        assert!(there.windows(2).all(|w| w[0] != w[1]));

        // Playing gets to the end, and stays on the last.
        player.seek(0.0);
        player.set_playing(true);
        let (mut last, mut shown) = (None, 0);
        while let Some(p) = pictures.next(PLAYER, Duration::from_millis(700)).await {
            (last, shown) = (Some(p), shown + 1);
        }
        assert!(player.view().problem.is_none(), "{:?}", player.view());
        assert!(shown > times.len() / 2, "{shown}");
        assert_eq!(last.as_ref(), there.last());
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
