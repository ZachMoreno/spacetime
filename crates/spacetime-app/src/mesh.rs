//! Tauri commands for the session mesh: presence, shared track list, and prompts.
//!
//! Joining a session joins a gossip mesh (presence + sync) and binds an RPC
//! endpoint. Presence carries per-participant awareness — mic level, recording
//! state, active devices (equipment visibility), and upload progress — forwarded
//! to the UI as `presence-event` / `sync-event`. The host can send a guest a
//! `Prompt` over RPC ("switch device", "start recording"); the guest's UI shows
//! it as a `prompt-event` and answers via `respond_prompt`.

use crate::recording::RecordingState;
use serde::Serialize;
use spacetime_record::parse_ticket;
use spacetime_wormhole::{
    DeviceInfo, GossipNode, Presence, PresenceConfig, PresenceState, Prompt, PromptResponse,
    RpcNode, SyncDoc, topic_for,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::{Mutex, oneshot};

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<PromptResponse>>>>;

#[derive(Default)]
pub struct MeshState {
    node: Mutex<Option<GossipNode>>,
    presence: Mutex<Option<Presence>>,
    sync: Mutex<Option<Arc<SyncDoc>>>,
    rpc: Mutex<Option<RpcNode>>,
    /// Prompts awaiting a local accept/decline decision, by request id.
    pending: Pending,
}

/// One entry of the shared track list, forwarded to the UI.
#[derive(Serialize, Clone)]
struct TrackInfo {
    id: String,
    meta: String,
}

/// A prompt awaiting the local user's decision, forwarded to the UI.
#[derive(Serialize, Clone)]
struct PromptRequest {
    id: String,
    prompt: Prompt,
}

fn emit_tracks(app: &AppHandle, sync: &SyncDoc) {
    let tracks: Vec<TrackInfo> = sync
        .tracks()
        .into_iter()
        .map(|(id, meta)| TrackInfo { id, meta })
        .collect();
    app.emit("sync-event", tracks).ok();
}

fn local_devices() -> Vec<DeviceInfo> {
    let mut devices = Vec::new();
    #[cfg(feature = "_video")]
    {
        // A camera name would go here; kept simple for now.
    }
    if let Some(name) = spacetime_capture::default_input_name() {
        devices.push(DeviceInfo {
            kind: "audio".into(),
            name,
        });
    }
    devices
}

/// Join the session mesh under `session_code`, participating as `identity`.
#[tauri::command]
pub async fn join_mesh(
    session_code: String,
    identity: String,
    state: State<'_, MeshState>,
    app: AppHandle,
) -> Result<(), String> {
    let mut node_guard = state.node.lock().await;
    if node_guard.is_some() {
        return Err("already in a session mesh".into());
    }

    let node = GossipNode::bind().await.map_err(|e| e.to_string())?;
    let topic = topic_for(&session_code);

    // Bootstrap from the host's id (the session code), unless that's us.
    let mut bootstrap = Vec::new();
    if let Ok(addr) = parse_ticket(&session_code)
        && addr.id != node.id()
    {
        bootstrap.push(addr.id);
    }

    // RPC endpoint for receiving prompts. Its id is broadcast via presence so a
    // host can reach us.
    let rpc = RpcNode::bind().await.map_err(|e| e.to_string())?;
    let rpc_addr = rpc.id().to_string();
    {
        let app = app.clone();
        let pending = state.pending.clone();
        let counter = Arc::new(AtomicU64::new(0));
        rpc.serve(move |prompt| {
            let app = app.clone();
            let pending = pending.clone();
            let counter = counter.clone();
            async move {
                let id = format!("p{}", counter.fetch_add(1, Ordering::Relaxed));
                let (tx, rx) = oneshot::channel();
                pending.lock().await.insert(id.clone(), tx);
                app.emit(
                    "prompt-event",
                    PromptRequest {
                        id: id.clone(),
                        prompt,
                    },
                )
                .ok();
                // Wait for the user's decision, defaulting to decline on timeout.
                match tokio::time::timeout(Duration::from_secs(30), rx).await {
                    Ok(Ok(resp)) => resp,
                    _ => {
                        pending.lock().await.remove(&id);
                        PromptResponse::Declined
                    }
                }
            }
        });
    }

    // Presence, seeded with our devices + RPC address.
    let mut initial = PresenceState::new(identity);
    initial.devices = local_devices();
    initial.rpc_addr = Some(rpc_addr);
    let (presence, mut events) = Presence::join(
        &node,
        topic,
        bootstrap.clone(),
        initial,
        PresenceConfig::default(),
    )
    .await
    .map_err(|e| e.to_string())?;
    {
        let app = app.clone();
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                app.emit("presence-event", &event).ok();
            }
        });
    }

    // Sync: re-emit the shared track list on every change.
    let (sync, mut changes) = SyncDoc::join(&node, topic, bootstrap)
        .await
        .map_err(|e| e.to_string())?;
    let sync = Arc::new(sync);
    {
        let app = app.clone();
        let sync = sync.clone();
        tokio::spawn(async move {
            emit_tracks(&app, &sync);
            while changes.recv().await.is_some() {
                emit_tracks(&app, &sync);
            }
        });
    }

    *node_guard = Some(node);
    *state.presence.lock().await = Some(presence);
    *state.sync.lock().await = Some(sync);
    *state.rpc.lock().await = Some(rpc);
    Ok(())
}

/// Update broadcast presence: mic level, recording state, and (read from the
/// recorder) upload progress.
#[tauri::command]
pub async fn set_presence(
    mic_level: f32,
    is_recording: bool,
    mesh: State<'_, MeshState>,
    recording: State<'_, RecordingState>,
) -> Result<(), String> {
    let transfer = recording.transfer_progress().await;
    if let Some(presence) = mesh.presence.lock().await.as_ref() {
        presence
            .update(|s| {
                s.mic_level = mic_level;
                s.is_recording = is_recording;
                s.transfer = transfer;
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Host action: send a prompt to a guest at `rpc_addr` (from their presence).
#[tauri::command]
pub async fn send_prompt(
    rpc_addr: String,
    prompt: Prompt,
    mesh: State<'_, MeshState>,
) -> Result<PromptResponse, String> {
    let addr = parse_ticket(&rpc_addr).map_err(|e| e.to_string())?;
    let guard = mesh.rpc.lock().await;
    let rpc = guard.as_ref().ok_or("not in a session mesh")?;
    rpc.send(addr, &prompt).await.map_err(|e| e.to_string())
}

/// Guest action: answer a prompt previously surfaced as a `prompt-event`.
#[tauri::command]
pub async fn respond_prompt(
    id: String,
    accepted: bool,
    mesh: State<'_, MeshState>,
) -> Result<(), String> {
    if let Some(tx) = mesh.pending.lock().await.remove(&id) {
        let resp = if accepted {
            PromptResponse::Accepted
        } else {
            PromptResponse::Declined
        };
        let _ = tx.send(resp);
    }
    Ok(())
}

/// Publish (or update) a track in the shared session list.
#[tauri::command]
pub async fn publish_track(
    id: String,
    meta: String,
    state: State<'_, MeshState>,
) -> Result<(), String> {
    if let Some(sync) = state.sync.lock().await.as_ref() {
        sync.set_track(&id, &meta);
    }
    Ok(())
}

/// Leave the mesh, tearing down presence, sync, and RPC.
#[tauri::command]
pub async fn leave_mesh(state: State<'_, MeshState>) -> Result<(), String> {
    state.presence.lock().await.take();
    state.sync.lock().await.take();
    state.rpc.lock().await.take();
    state.node.lock().await.take();
    state.pending.lock().await.clear();
    Ok(())
}
