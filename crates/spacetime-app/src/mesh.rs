//! Tauri commands for the session mesh: presence + shared track list.
//!
//! When a participant hosts or joins a session, they also join a gossip mesh
//! keyed by the session code. Presence heartbeats (mic level, "is recording")
//! and the shared track list (a yrs CRDT) flow over it and are forwarded to the
//! UI as `presence-event` / `sync-event` events.

use serde::Serialize;
use spacetime_record::parse_ticket;
use spacetime_wormhole::{
    GossipNode, Presence, PresenceConfig, PresenceState, SyncDoc, topic_for,
};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Mutex;

#[derive(Default)]
pub struct MeshState {
    node: Mutex<Option<GossipNode>>,
    presence: Mutex<Option<Presence>>,
    sync: Mutex<Option<Arc<SyncDoc>>>,
}

/// One entry of the shared track list, forwarded to the UI.
#[derive(Serialize, Clone)]
struct TrackInfo {
    id: String,
    /// Opaque JSON metadata the publisher wrote (kind, participant, …).
    meta: String,
}

fn emit_tracks(app: &AppHandle, sync: &SyncDoc) {
    let tracks: Vec<TrackInfo> = sync
        .tracks()
        .into_iter()
        .map(|(id, meta)| TrackInfo { id, meta })
        .collect();
    app.emit("sync-event", tracks).ok();
}

/// Join the session mesh under `session_code`, participating as `identity`.
/// Bootstraps presence + sync from the host (the code's endpoint id).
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

    // Presence: forward peer events to the UI.
    let (presence, mut events) = Presence::join(
        &node,
        topic,
        bootstrap.clone(),
        PresenceState::new(identity),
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
            emit_tracks(&app, &sync); // initial (possibly empty) state
            while changes.recv().await.is_some() {
                emit_tracks(&app, &sync);
            }
        });
    }

    *node_guard = Some(node);
    *state.presence.lock().await = Some(presence);
    *state.sync.lock().await = Some(sync);
    Ok(())
}

/// Update this participant's broadcast presence (mic level / recording state).
#[tauri::command]
pub async fn set_presence(
    mic_level: f32,
    is_recording: bool,
    state: State<'_, MeshState>,
) -> Result<(), String> {
    if let Some(presence) = state.presence.lock().await.as_ref() {
        presence
            .update(|s| {
                s.mic_level = mic_level;
                s.is_recording = is_recording;
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Publish (or update) a track in the shared session list. Called as tracks
/// start recording so every peer sees them appear.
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

/// Leave the mesh, tearing down presence + sync.
#[tauri::command]
pub async fn leave_mesh(state: State<'_, MeshState>) -> Result<(), String> {
    state.presence.lock().await.take();
    state.sync.lock().await.take();
    state.node.lock().await.take();
    Ok(())
}
