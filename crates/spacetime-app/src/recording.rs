//! Tauri commands for local recording and progressive host transfer.
//!
//! Guest side: [`start_recording`] opens the default microphone, records to a
//! local-first copy, and — if given a host ticket — streams every chunk to the
//! host as it is captured. Host side: [`blob_listen`] binds a collector and
//! returns a ticket to hand to guests.
//!
//! The ticket is a JSON-serialized [`EndpointAddr`]; exchanging it out of band
//! (paste/QR) is a deliberate stop-gap until the Sync transport carries it.

use serde::Serialize;
use spacetime_capture::{CpalSource, Source};
use spacetime_record::{Collector, CollectorHandle, EndpointAddr, Recorder, RecorderConfig};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;
use tokio::sync::Mutex;

/// Recording-related app state. Registered alongside the room `AppState`.
#[derive(Default)]
pub struct RecordingState {
    recorder: Mutex<Option<Recorder>>,
    collector: Mutex<Option<CollectorHandle>>,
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

/// Host role: start listening for incoming chunk streams into `out_dir`.
/// Returns a ticket (JSON [`EndpointAddr`]) for guests to stream to.
#[tauri::command]
pub async fn blob_listen(
    out_dir: String,
    state: State<'_, RecordingState>,
) -> Result<String, String> {
    let mut guard = state.collector.lock().await;
    if guard.is_some() {
        return Err("already listening".into());
    }
    let collector = Collector::bind(PathBuf::from(&out_dir))
        .await
        .map_err(|e| e.to_string())?;
    let addr = collector.addr().await.map_err(|e| e.to_string())?;
    let ticket = serde_json::to_string(&addr).map_err(|e| e.to_string())?;
    *guard = Some(collector.serve());
    Ok(ticket)
}

/// Stop the host collector and flush received tracks to disk.
#[tauri::command]
pub async fn stop_listening(state: State<'_, RecordingState>) -> Result<(), String> {
    let mut guard = state.collector.lock().await;
    if let Some(handle) = guard.take() {
        handle.finalize().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Guest role: record the default microphone into `out_dir`. If `host_ticket`
/// is set, stream each chunk to that host progressively while recording.
#[tauri::command]
pub async fn start_recording(
    out_dir: String,
    host_ticket: Option<String>,
    state: State<'_, RecordingState>,
) -> Result<(), String> {
    let mut guard = state.recorder.lock().await;
    if guard.is_some() {
        return Err("already recording".into());
    }

    let mut cfg = RecorderConfig::new(new_session_id(), "local", PathBuf::from(out_dir));
    if let Some(ticket) = host_ticket {
        let addr: EndpointAddr = serde_json::from_str(&ticket)
            .map_err(|e| format!("invalid host ticket: {e}"))?;
        cfg = cfg.with_host(addr);
    }

    let mic = CpalSource::default_input().map_err(|e| e.to_string())?;
    #[allow(unused_mut)]
    let mut sources: Vec<Box<dyn Source>> = vec![Box::new(mic)];

    // Camera (video feature) is best-effort: record audio-only if there's no
    // usable camera or the build is audio-only.
    #[cfg(feature = "video")]
    match spacetime_encode::EncodedCameraSource::default_camera() {
        Ok(cam) => sources.push(Box::new(cam)),
        Err(e) => log::info!("no camera, recording audio only: {e}"),
    }

    let recorder = Recorder::start(cfg, sources)
        .await
        .map_err(|e| e.to_string())?;
    *guard = Some(recorder);
    Ok(())
}

/// Stop recording, finalize the local files, and (if streaming) confirm the
/// host received everything. Returns a summary of what was recorded.
#[tauri::command]
pub async fn stop_recording(
    state: State<'_, RecordingState>,
) -> Result<RecordingSummary, String> {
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
