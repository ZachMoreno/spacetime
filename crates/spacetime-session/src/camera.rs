//! The camera, by way of the `spacetime-encoder` helper process, or on phones,
//! of the app's own [`CameraSystem`].
//!
//! The helper owns the device and FFmpeg; see its documentation for the
//! protocol. One runs for as long as the camera is on, supplying the live
//! picture throughout and recordings on request, so starting a recording never
//! has to reopen the camera or interrupt the call.
//!
//! A [`CameraSystem`] speaks the same protocol over a pair of pipes. It can
//! also send these, which leave to us what phones make awkward:
//!
//! - `Q` — a live picture as the sensor sees it: `u16` width, height and
//!   clockwise rotation, then full-range I420 planes.
//! - `C` — a recording begins: `u16` width, height and rotation, then H.264
//!   parameter sets.
//! - `N` — one encoded picture: `i64` microseconds, `u8` 1 for a keyframe, then
//!   H.264. Both in Annex B form.
//! - `X` — the camera has failed; its content is why.

use crate::fmp4::{Fmp4, Frame};
use serde::{Deserialize, Serialize};
use spacetime_capture::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::VideoParams;
use spacetime_mix::Picture;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Opening a camera can take seconds; hanging forever is a fault.
const OPEN_TIMEOUT: Duration = Duration::from_secs(12);
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);
/// Larger than any frame the helper sends.
const MAX_MESSAGE: usize = 64 * 1024 * 1024;

fn backend(e: impl std::fmt::Display) -> CaptureError {
    CaptureError::Backend(e.to_string())
}

/// A camera that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraName {
    pub index: u32,
    pub name: String,
}

/// Cameras reached through the app itself, where there are no helper processes.
pub trait CameraSystem: std::fmt::Debug + Send + Sync {
    fn list(&self) -> Vec<CameraName>;

    /// Open a camera, or the preferred one. It sends messages to `output`, and
    /// takes commands from `commands` until that closes, which also closes the
    /// camera. Problems can be returned, or sent later.
    fn open(
        &self,
        index: Option<u32>,
        output: PipeWriter,
        commands: PipeReader,
    ) -> Result<(), String>;
}

/// Where the helper lives beside an installed app, falling back to the build
/// directory so `cargo run` works too.
pub fn locate_helper(resource_dir: Option<&Path>) -> PathBuf {
    let name = format!("spacetime-encoder{}", std::env::consts::EXE_SUFFIX);
    if let Some(bundled) = resource_dir.map(|d| d.join(&name)).filter(|p| p.exists()) {
        return bundled;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

fn command(helper: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(helper);
    #[cfg(windows)]
    {
        // Or it gets a console window of its own.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

/// Cameras the helper can see. Empty without a helper: an audio-only build.
pub fn list(helper: &Path) -> Vec<CameraName> {
    let Ok(out) = command(helper).arg("list").output() else {
        return Vec::new();
    };
    serde_json::from_slice(&out.stdout).unwrap_or_default()
}

#[derive(Default)]
struct State {
    params: Option<VideoParams>,
    recording: Option<FrameSink>,
    writer: Option<Fmp4>,
    /// Why the helper is gone, once it is.
    ended: Option<String>,
}

struct Shared {
    child: Option<Mutex<Child>>,
    stdin: Mutex<Option<Box<dyn Write + Send>>>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn command(&self, byte: u8) -> std::io::Result<()> {
        match self.stdin.lock().unwrap().as_mut() {
            Some(stdin) => stdin.write_all(&[byte]).and_then(|()| stdin.flush()),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    /// Wait for `done`, or for the helper to end, or for `timeout`.
    fn wait(&self, timeout: Duration, mut done: impl FnMut(&State) -> bool) {
        let state = self.state.lock().unwrap();
        let _ = self
            .changed
            .wait_timeout_while(state, timeout, |s| s.ended.is_none() && !done(s))
            .unwrap();
    }
}

/// An open camera. Closes when this and any recording of it are dropped.
#[derive(Clone)]
pub struct Camera(Arc<Handle>);

struct Handle(Arc<Shared>);

impl Drop for Handle {
    fn drop(&mut self) {
        // Closing stdin asks the helper to finish up and exit by itself. Its
        // reader thread reaps it.
        self.0.stdin.lock().unwrap().take();
    }
}

impl Camera {
    /// Start the helper and wait for the camera to come up. `on_picture` gets
    /// each live picture and must return promptly: the recording comes down the
    /// same pipe.
    pub fn open(
        helper: &Path,
        index: Option<u32>,
        synthetic: bool,
        on_picture: impl FnMut(Picture) + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let mut command = command(helper);
        command.arg("run");
        if let Some(index) = index {
            command.args(["--camera", &index.to_string()]);
        }
        if synthetic {
            command.arg("--synthetic");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| backend(format!("starting {}: {e}", helper.display())))?;
        let stdout = child.stdout.take().ok_or_else(|| backend("no stdout"))?;
        let stderr = child.stderr.take().ok_or_else(|| backend("no stderr"))?;
        let stdin = child.stdin.take().ok_or_else(|| backend("no stdin"))?;
        let last_words = std::thread::spawn(move || {
            let mut last = String::new();
            let lines = std::io::BufRead::lines(std::io::BufReader::new(stderr));
            for line in lines.map_while(Result::ok) {
                log::info!("encoder: {line}");
                last = line;
            }
            last
        });
        Self::talk(stdin, stdout, Some((child, last_words)), on_picture)
    }

    /// Open one of the app's own cameras. As for [`open`](Self::open).
    pub fn open_builtin(
        system: &dyn CameraSystem,
        index: Option<u32>,
        on_picture: impl FnMut(Picture) + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let (from_camera, output) = std::io::pipe().map_err(backend)?;
        let (commands, to_camera) = std::io::pipe().map_err(backend)?;
        system.open(index, output, commands).map_err(backend)?;
        Self::talk(to_camera, from_camera, None, on_picture)
    }

    fn talk(
        to: impl Write + Send + 'static,
        from: impl Read + Send + 'static,
        helper: Option<(Child, JoinHandle<String>)>,
        on_picture: impl FnMut(Picture) + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let (child, last_words) = helper.unzip();
        let shared = Arc::new(Shared {
            child: child.map(Mutex::new),
            stdin: Mutex::new(Some(Box::new(to))),
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let reading = shared.clone();
        std::thread::spawn(move || {
            let result = read_messages(from, &reading, on_picture);
            if let Some(child) = &reading.child {
                let _ = child.lock().unwrap().wait();
            }
            let said = last_words.and_then(|w| w.join().ok()).unwrap_or_default();
            let why = match result {
                Err(e) => e.to_string(),
                Ok(()) if said.is_empty() => "the camera stopped".into(),
                Ok(()) => said,
            };
            let mut state = reading.state.lock().unwrap();
            state.ended = Some(why);
            state.recording = None;
            reading.changed.notify_all();
        });

        let camera = Self(Arc::new(Handle(shared)));
        camera.0.0.wait(OPEN_TIMEOUT, |s| s.params.is_some());
        let state = camera.0.0.state.lock().unwrap();
        match (&state.params, &state.ended) {
            (Some(_), None) => {}
            (_, Some(why)) => return Err(backend(why)),
            (None, None) => {
                if let Some(child) = &camera.0.0.child {
                    let _ = child.lock().unwrap().kill();
                }
                return Err(backend("the camera did not start"));
            }
        }
        drop(state);
        Ok(camera)
    }

    /// Why there's no more picture, if the camera has failed.
    pub fn failure(&self) -> Option<String> {
        self.0.0.state.lock().unwrap().ended.clone()
    }

    /// The camera at full quality, as something to record.
    pub fn source(&self) -> Box<dyn Source> {
        Box::new(self.clone())
    }
}

fn shorts(body: &[u8]) -> [u16; 3] {
    [0, 2, 4].map(|i| u16::from_be_bytes([body[i], body[i + 1]]))
}

/// Turn a sensor's picture upright, and from full to studio range, which is
/// what the rest of the call uses.
fn upright(width: u16, height: u16, rotation: u16, i420: &[u8]) -> Option<Picture> {
    let (w, h) = (usize::from(width), usize::from(height));
    if !w.is_multiple_of(2) || !h.is_multiple_of(2) || i420.len() != w * h * 3 / 2 {
        return None;
    }
    let luma: [u8; 256] = std::array::from_fn(|v| (16 + (v * 219 + 127) / 255) as u8);
    let chroma: [u8; 256] =
        std::array::from_fn(|v| (128 + ((v as i32 - 128) * 224) / 255).clamp(16, 240) as u8);
    let mut out = Vec::with_capacity(i420.len());
    let (y, uv) = i420.split_at(w * h);
    let (u, v) = uv.split_at(w * h / 4);
    for (plane, w, h, range) in [
        (y, w, h, &luma),
        (u, w / 2, h / 2, &chroma),
        (v, w / 2, h / 2, &chroma),
    ] {
        let mut put = |x: usize, y: usize| out.push(range[usize::from(plane[y * w + x])]);
        match rotation {
            90 => (0..w).for_each(|x| (0..h).rev().for_each(|y| put(x, y))),
            180 => (0..h)
                .rev()
                .for_each(|y| (0..w).rev().for_each(|x| put(x, y))),
            270 => (0..w).rev().for_each(|x| (0..h).for_each(|y| put(x, y))),
            _ => (0..h).for_each(|y| (0..w).for_each(|x| put(x, y))),
        }
    }
    let (w, h) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    Picture::new(w, h, out)
}

/// Dispatch what the helper sends until it closes its output.
fn read_messages(
    mut from: impl Read,
    shared: &Shared,
    mut on_picture: impl FnMut(Picture),
) -> std::io::Result<()> {
    let invalid = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what);
    loop {
        let mut head = [0u8; 5];
        match from.read_exact(&mut head) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            other => other?,
        }
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        if len > MAX_MESSAGE {
            return Err(invalid("nonsense from the encoder helper"));
        }
        let mut body = vec![0u8; len];
        from.read_exact(&mut body)?;
        match head[0] {
            b'P' if len >= 4 => {
                let width = u16::from_be_bytes([body[0], body[1]]) as usize;
                let height = u16::from_be_bytes([body[2], body[3]]) as usize;
                if let Some(picture) = Picture::new(width, height, body.split_off(4)) {
                    on_picture(picture);
                }
            }
            b'M' => {
                if let Some(sink) = &mut shared.state.lock().unwrap().recording {
                    sink(body);
                }
            }
            b'Q' if len >= 6 => {
                let [width, height, rotation] = shorts(&body);
                if let Some(picture) = upright(width, height, rotation, &body[6..]) {
                    on_picture(picture);
                }
            }
            b'C' if len >= 6 => {
                let [width, height, rotation] = shorts(&body);
                let frame = Frame {
                    width,
                    height,
                    rotation,
                };
                let (writer, header) = Fmp4::new(frame, &body[6..])
                    .ok_or_else(|| invalid("the camera described its video badly"))?;
                let mut state = shared.state.lock().unwrap();
                state.writer = Some(writer);
                if let Some(sink) = &mut state.recording {
                    sink(header);
                }
            }
            b'N' if len >= 9 => {
                let us = i64::from_be_bytes(body[..8].try_into().unwrap());
                let state = &mut *shared.state.lock().unwrap();
                if let (Some(sink), Some(writer)) = (&mut state.recording, &mut state.writer)
                    && let Some(fragment) = writer.push(us, body[8] == 1, &body[9..])
                {
                    sink(fragment);
                }
            }
            b'X' => return Err(std::io::Error::other(String::from_utf8_lossy(&body))),
            b'E' => {
                if !body.is_empty() {
                    log::error!("video recording: {}", String::from_utf8_lossy(&body));
                }
                let mut state = shared.state.lock().unwrap();
                let last = state.writer.take().and_then(Fmp4::finish);
                if let (Some(mut sink), Some(last)) = (state.recording.take(), last) {
                    sink(last);
                }
                drop(state);
                shared.changed.notify_all();
            }
            b'I' => {
                #[derive(Deserialize)]
                struct Geometry {
                    width: u32,
                    height: u32,
                    fps: f32,
                }
                let g: Geometry =
                    serde_json::from_slice(&body).map_err(|e| invalid(&e.to_string()))?;
                shared.state.lock().unwrap().params = Some(VideoParams {
                    width: g.width,
                    height: g.height,
                    frame_rate: g.fps,
                    codec: "h264".into(),
                    container: "fmp4".into(),
                });
                shared.changed.notify_all();
            }
            _ => return Err(invalid("unexpected message from the encoder helper")),
        }
    }
}

impl Source for Camera {
    fn info(&self) -> SourceInfo {
        let params = self.0.0.state.lock().unwrap().params.clone();
        SourceInfo::video(params.expect("an open camera has reported its geometry"))
    }

    fn start(self: Box<Self>, sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let shared = self.0.0.clone();
        {
            let mut state = shared.state.lock().unwrap();
            if let Some(why) = &state.ended {
                return Err(backend(why));
            }
            if state.recording.is_some() {
                return Err(backend("the camera is already being recorded"));
            }
            state.recording = Some(sink);
        }
        shared.command(b'r').map_err(backend)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let join = std::thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst)
                && shared.state.lock().unwrap().recording.is_some()
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            // The last fragment arrives before the helper says it's finished.
            if shared.command(b's').is_ok() {
                shared.wait(FINISH_TIMEOUT, |s| s.recording.is_none());
            }
            shared.state.lock().unwrap().recording = None;
            drop(self);
        });
        Ok(SourceHandle::new(stop, join))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_mix::VideoSender;
    use std::sync::mpsc;

    /// A stand-in phone. Speaks the protocol as Kotlin does.
    #[derive(Debug)]
    struct Phone;

    fn say(out: &mut PipeWriter, tag: u8, parts: &[&[u8]]) {
        let body = parts.concat();
        let head = [&[tag][..], &(body.len() as u32).to_be_bytes()].concat();
        // Fails once the studio has let go of the camera.
        let _ = out.write_all(&[head, body].concat());
    }

    impl CameraSystem for Phone {
        fn list(&self) -> Vec<CameraName> {
            Vec::new()
        }

        fn open(
            &self,
            index: Option<u32>,
            mut out: PipeWriter,
            mut commands: PipeReader,
        ) -> Result<(), String> {
            if index == Some(9) {
                return Err("no such camera".into());
            }
            std::thread::spawn(move || {
                let size = [0x02, 0x80, 0x01, 0x68, 0, 90];
                say(&mut out, b'I', &[br#"{"width":640,"height":360,"fps":30}"#]);
                say(&mut out, b'Q', &[&size, &[255; 640 * 360 * 3 / 2]]);
                let mut command = [0];
                commands.read_exact(&mut command).unwrap();
                assert_eq!(command, *b"r");
                let picture = Picture::new(640, 360, vec![90; 640 * 360 * 3 / 2]).unwrap();
                let mut encoder = VideoSender::new(500_000).unwrap();
                for n in 0..10i64 {
                    let Some((key, data)) = encoder.encode(&picture).unwrap() else {
                        continue;
                    };
                    if n == 0 {
                        say(&mut out, b'C', &[&size, &data]);
                    }
                    let at = (n * 33_333).to_be_bytes();
                    say(&mut out, b'N', &[&at, &[u8::from(key)], &data]);
                }
                commands.read_exact(&mut command).unwrap();
                assert_eq!(command, *b"s");
                say(&mut out, b'E', &[]);
                say(&mut out, b'X', &[b"another app took the camera"]);
            });
            Ok(())
        }
    }

    #[test]
    fn a_builtin_camera_shows_records_and_fails() {
        let (tx, pictures) = mpsc::channel();
        let show = move |p| drop(tx.send(p));
        let camera = Camera::open_builtin(&Phone, None, show).unwrap();
        let picture = pictures.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((picture.width, picture.height), (360, 640));
        assert_eq!((picture.i420[0], picture.i420[360 * 640]), (235, 239));

        let (tx, file) = mpsc::channel();
        let handle = camera
            .source()
            .start(Box::new(move |bytes| drop(tx.send(bytes))))
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        handle.stop();
        let file: Vec<Vec<u8>> = file.iter().collect();
        assert_eq!(file.len(), 2, "a header and one fragment");
        assert_eq!(&file[0][4..8], b"ftyp");
        assert_eq!(&file[1][4..8], b"moof");

        camera.0.0.wait(Duration::from_secs(5), |_| false);
        assert_eq!(camera.failure().unwrap(), "another app took the camera");
        let missing = Camera::open_builtin(&Phone, Some(9), |_| {}).err().unwrap();
        assert!(missing.to_string().contains("no such camera"));
    }

    #[test]
    fn pictures_turn_clockwise() {
        // Four by two, numbered in reading order; chroma two by one.
        let sensor = [0, 1, 2, 3, 4, 5, 6, 7, 0, 255, 0, 255];
        let turned = |r| upright(4, 2, r, &sensor).unwrap().i420;
        let ranged = |v: [usize; 8]| v.map(|v| (16 + (v * 219 + 127) / 255) as u8);
        assert_eq!(turned(0)[..8], ranged([0, 1, 2, 3, 4, 5, 6, 7]));
        assert_eq!(turned(90)[..8], ranged([4, 0, 5, 1, 6, 2, 7, 3]));
        assert_eq!(turned(180)[..8], ranged([7, 6, 5, 4, 3, 2, 1, 0]));
        assert_eq!(turned(270)[..8], ranged([3, 7, 2, 6, 1, 5, 0, 4]));
        assert_eq!(turned(270)[8..], [239, 16, 239, 16]);
        assert!(upright(4, 2, 90, &sensor[1..]).is_none());
    }
}
