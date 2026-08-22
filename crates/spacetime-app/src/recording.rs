//! Tauri commands for local recording and progressive host transfer.
//!
//! Guest side: [`start_recording`] opens the default microphone, records to a
//! local-first copy, and — if given a join code — streams every chunk to the
//! host as it is captured. Host side: [`host_session`] binds a collector and
//! returns a short session code to hand to guests.
//!
//! The code is the host's endpoint id; guests dial it and n0 discovery resolves
//! the host's current addresses (no rendezvous server, per the no-cloud
//! principle). Exchanging it out of band (paste/QR) is intended.

use crate::sidecar::SidecarCameraSource;
use serde::Serialize;
use spacetime_capture::{CpalSource, Source};
use spacetime_record::{
    Collector, CollectorHandle, Recorder, RecorderConfig, parse_ticket, ticket_for,
};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Manager, State};
use tokio::sync::Mutex;

/// Recording-related app state. Registered alongside the room `AppState`.
#[derive(Default)]
pub struct RecordingState {
    recorder: Mutex<Option<Recorder>>,
    collector: Mutex<Option<CollectorHandle>>,
}

impl RecordingState {
    /// Current upload progress to the host, if recording and transferring.
    pub async fn transfer_progress(&self) -> Option<spacetime_wormhole::TransferProgress> {
        self.recorder
            .lock()
            .await
            .as_ref()
            .and_then(|r| r.transfer_progress())
    }
}

/// Summary returned to the UI when a recording stops.
#[derive(Serialize)]
pub struct RecordingSummary {
    pub session_id: String,
    pub tracks: usize,
    pub total_bytes: u64,
}

fn new_session_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("session-{ms}")
}

/// Host role: start a session listening for guests' chunk streams into
/// `out_dir`. Returns a short session code guests use to join. This waits for
/// the endpoint to come online (a relay is assigned), so the code is dialable
/// the moment it's returned.
#[tauri::command]
pub async fn host_session(
    out_dir: String,
    state: State<'_, RecordingState>,
) -> Result<String, String> {
    let mut guard = state.collector.lock().await;
    if guard.is_some() {
        return Err("already hosting".into());
    }
    let collector = Collector::bind(PathBuf::from(&out_dir))
        .await
        .map_err(|e| e.to_string())?;
    let addr = collector.addr().await.map_err(|e| e.to_string())?;
    let code = ticket_for(&addr);
    *guard = Some(collector.serve());
    Ok(code)
}

/// Stop hosting and flush received tracks to disk.
#[tauri::command]
pub async fn stop_hosting(state: State<'_, RecordingState>) -> Result<(), String> {
    let mut guard = state.collector.lock().await;
    if let Some(handle) = guard.take() {
        handle.finalize().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Record the default microphone into `out_dir`. If `join_code` is set (a code
/// from another peer's [`host_session`]), stream each chunk to that host
/// progressively while recording; otherwise record locally only (the host's own
/// tracks).
#[tauri::command]
pub async fn start_recording(
    out_dir: String,
    join_code: Option<String>,
    state: State<'_, RecordingState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let mut guard = state.recorder.lock().await;
    if guard.is_some() {
        return Err("already recording".into());
    }

    let mut cfg = RecorderConfig::new(new_session_id(), "local", PathBuf::from(out_dir));
    if let Some(code) = join_code {
        let addr = parse_ticket(&code).map_err(|e| e.to_string())?;
        cfg = cfg.with_host(addr);
    }

    let mic = CpalSource::default_input().map_err(|e| e.to_string())?;
    let mut sources: Vec<Box<dyn Source>> = vec![Box::new(mic)];

    // Camera is best-effort and out of process: record audio-only when the
    // build ships no encoder helper, or the helper finds no usable camera.
    let resource_dir = app.path().resource_dir().ok();
    let helper = SidecarCameraSource::locate(resource_dir.as_deref());
    match SidecarCameraSource::probe(&helper) {
        Ok(camera) => sources.push(Box::new(camera)),
        Err(e) => log::info!("no camera, recording audio only: {e}"),
    }

    let recorder = Recorder::start(cfg, sources)
        .await
        .map_err(|e| e.to_string())?;
    *guard = Some(recorder);
    Ok(())
}

/// Current input level (RMS, 0.0..=1.0) while recording, for a live meter.
/// Returns 0.0 when not recording.
#[tauri::command]
pub async fn recording_level(state: State<'_, RecordingState>) -> Result<f32, String> {
    Ok(state
        .recorder
        .lock()
        .await
        .as_ref()
        .map(|r| r.audio_level())
        .unwrap_or(0.0))
}

/// Stop recording, finalize the local files, and (if streaming) confirm the
/// host received everything. Returns a summary of what was recorded.
#[tauri::command]
pub async fn stop_recording(state: State<'_, RecordingState>) -> Result<RecordingSummary, String> {
    let mut guard = state.recorder.lock().await;
    let recorder = guard.take().ok_or("not recording")?;
    let manifest = recorder.stop().await.map_err(|e| e.to_string())?;
    let total_bytes = manifest.tracks.values().map(|t| t.total_bytes).sum();
    Ok(RecordingSummary {
        session_id: manifest.session_id,
        tracks: manifest.tracks.len(),
        total_bytes,
    })
}
