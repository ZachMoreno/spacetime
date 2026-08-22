//! Camera capture through the `spacetime-encoder` helper process.
//!
//! The app deliberately links no FFmpeg. LiveKit's `libwebrtc.a` statically
//! contains one and exports its symbols globally, so a second FFmpeg in this
//! binary would lose the resolution and the encoder would end up calling into
//! WebRTC's decode-only copy — compiled from different headers, with no H.264
//! encoder in it. Running the encoder as its own process removes the question.
//!
//! From the pipeline's point of view nothing changes: this is a [`Source`] like
//! any other, handing fMP4 bytes to a [`FrameSink`]. They arrive over a pipe
//! rather than from a callback in the same address space.

use spacetime_capture::{CaptureError, FrameSink, Source, SourceHandle, SourceInfo};
use spacetime_core::manifest::VideoParams;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often the stopper checks whether capture should end. Closing the
/// helper's stdin is what actually stops it, so this is the delay between
/// asking to stop and the helper being told.
const STOP_POLL: Duration = Duration::from_millis(50);

/// A camera, encoded by the helper process.
pub struct SidecarCameraSource {
    exe: PathBuf,
    params: VideoParams,
}

impl SidecarCameraSource {
    /// Ask the helper what the camera will produce. Fails when there is no
    /// helper next to the app (an audio-only build) or no usable camera.
    pub fn probe(exe: impl Into<PathBuf>) -> Result<Self, CaptureError> {
        let exe = exe.into();
        if !exe.exists() {
            return Err(CaptureError::Backend(format!(
                "no encoder helper at {}",
                exe.display()
            )));
        }
        let out = Command::new(&exe)
            .arg("probe")
            .output()
            .map_err(|e| CaptureError::Backend(format!("running {}: {e}", exe.display())))?;
        if !out.status.success() {
            return Err(CaptureError::Backend(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        let json = String::from_utf8_lossy(&out.stdout);
        let geometry: serde_json::Value = serde_json::from_str(json.trim())
            .map_err(|e| CaptureError::Backend(format!("unreadable probe output {json:?}: {e}")))?;
        let number = |key: &str| -> Result<f64, CaptureError> {
            geometry
                .get(key)
                .and_then(|v| v.as_f64())
                .ok_or_else(|| CaptureError::Backend(format!("probe output has no {key}: {json}")))
        };
        Ok(Self {
            exe,
            params: VideoParams {
                width: number("width")? as u32,
                height: number("height")? as u32,
                frame_rate: number("fps")? as f32,
                codec: "h264".into(),
                container: "fmp4".into(),
            },
        })
    }

    /// Where the helper lives beside an installed app, falling back to the
    /// build directory so `cargo run` works too.
    pub fn locate(resource_dir: Option<&Path>) -> PathBuf {
        let name = if cfg!(windows) {
            "spacetime-encoder.exe"
        } else {
            "spacetime-encoder"
        };
        if let Some(dir) = resource_dir {
            let bundled = dir.join(name);
            if bundled.exists() {
                return bundled;
            }
        }
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join(name)))
            .unwrap_or_else(|| PathBuf::from(name))
    }
}

impl Source for SidecarCameraSource {
    fn info(&self) -> SourceInfo {
        SourceInfo::video(self.params.clone())
    }

    fn start(self: Box<Self>, mut sink: FrameSink) -> Result<SourceHandle, CaptureError> {
        let mut child = Command::new(&self.exe)
            .arg("stream")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| CaptureError::Backend(format!("starting {}: {e}", self.exe.display())))?;

        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| CaptureError::Backend("helper has no stdout".into()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| CaptureError::Backend("helper has no stdin".into()))?;
        if let Some(stderr) = child.stderr.take() {
            log_helper_output(stderr);
        }

        let stop = Arc::new(AtomicBool::new(false));

        // Closing the helper's stdin is the stop signal — it flushes the last
        // fragment and writes the container trailer, which killing it would
        // skip. A separate thread does it so the reader below never has to
        // wake up to notice.
        let stop_watcher = stop.clone();
        std::thread::spawn(move || {
            let stdin = stdin;
            while !stop_watcher.load(Ordering::SeqCst) {
                std::thread::sleep(STOP_POLL);
            }
            drop(stdin);
        });

        let join = std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match stdout.read(&mut buf) {
                    // The helper closed its output: it has finished flushing.
                    Ok(0) => break,
                    Ok(n) => sink(buf[..n].to_vec()),
                    Err(e) => {
                        log::error!("encoder helper read error: {e}");
                        break;
                    }
                }
            }
            reap(child);
        });

        Ok(SourceHandle::new(stop, join))
    }
}

/// Forward the helper's stderr to the log, so an encoder failure says why
/// instead of vanishing into a closed pipe.
fn log_helper_output(stderr: std::process::ChildStderr) {
    std::thread::spawn(move || {
        let reader = std::io::BufReader::new(stderr);
        for line in std::io::BufRead::lines(reader).map_while(Result::ok) {
            log::info!("encoder: {line}");
        }
    });
}

fn reap(mut child: Child) {
    match child.wait() {
        Ok(status) if status.success() => {}
        Ok(status) => log::error!("encoder helper exited with {status}"),
        Err(e) => log::error!("waiting for encoder helper: {e}"),
    }
}
