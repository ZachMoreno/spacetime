mod mesh;
mod recording;
pub mod sidecar;
use mesh::MeshState;
use recording::RecordingState;

use spacetime_wormhole::{EventSink, RoomManager, SpacetimeEvent};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};
use tokio::sync::Mutex;

struct AppState {
    room: Mutex<Option<RoomManager>>,
}

#[tauri::command]
async fn connect_room(
    url: String,
    token: String,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    {
        let guard = state.room.lock().await;
        if guard.is_some() {
            app.emit(
                "room-event",
                SpacetimeEvent::ConnectionFailed("already connected".into()),
            )
            .ok();
            return Err("already connected".into());
        }
    }

    // Spawn so the command returns immediately — on Linux/WebKitGTK the IPC
    // response mechanism is unreliable when two app instances share the same
    // identifier. All state transitions go through app.emit (evaluate_script),
    // which is a separate code path and works correctly.
    tokio::spawn(async move {
        let sink: EventSink = Arc::new({
            let app = app.clone();
            move |event: SpacetimeEvent| {
                app.emit("room-event", &event).ok();
            }
        });

        match RoomManager::connect(&url, &token, sink).await {
            Ok(manager) => {
                let local_identity = manager.local_identity();
                let existing = manager.remote_participants();
                let state = app.state::<AppState>();
                *state.room.lock().await = Some(manager);
                app.emit("room-event", SpacetimeEvent::Connected { local_identity })
                    .ok();
                for p in existing {
                    app.emit("room-event", SpacetimeEvent::ParticipantJoined(p))
                        .ok();
                }
            }
            Err(e) => {
                app.emit(
                    "room-event",
                    SpacetimeEvent::ConnectionFailed(e.to_string()),
                )
                .ok();
            }
        }
    });

    Ok(())
}

#[tauri::command]
async fn sync_room_state(state: State<'_, AppState>, app: tauri::AppHandle) -> Result<(), ()> {
    let guard = state.room.lock().await;
    if let Some(manager) = guard.as_ref() {
        let local_identity = manager.local_identity();
        let existing = manager.remote_participants();
        drop(guard);
        app.emit("room-event", SpacetimeEvent::Connected { local_identity })
            .ok();
        for p in existing {
            app.emit("room-event", SpacetimeEvent::ParticipantJoined(p))
                .ok();
        }
    }
    Ok(())
}

#[tauri::command]
async fn disconnect_room(state: State<'_, AppState>, app: tauri::AppHandle) -> Result<(), String> {
    let mut guard = state.room.lock().await;
    if let Some(manager) = guard.take() {
        manager.close().await;
    }
    // Emit Disconnected so the frontend transitions back to Lobby.
    // The event loop is already cancelled by close(), so we emit manually.
    app.emit("room-event", SpacetimeEvent::Disconnected).ok();
    Ok(())
}

pub fn run() {
    env_logger::init();
    tauri::Builder::default()
        .manage(AppState {
            room: Mutex::new(None),
        })
        .manage(RecordingState::default())
        .manage(MeshState::default())
        .invoke_handler(tauri::generate_handler![
            connect_room,
            disconnect_room,
            sync_room_state,
            recording::host_session,
            recording::stop_hosting,
            recording::start_recording,
            recording::stop_recording,
            recording::recording_level,
            mesh::join_mesh,
            mesh::set_presence,
            mesh::publish_track,
            mesh::leave_mesh,
            mesh::send_prompt,
            mesh::respond_prompt,
        ])
        .setup(|app| {
            let window = app.get_webview_window("main").unwrap();

            #[cfg(target_os = "linux")]
            window
                .with_webview(|webview| {
                    use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};
                    let wv = webview.inner();
                    if let Some(settings) = wv.settings() {
                        settings.set_enable_media_stream(true);
                        settings.set_enable_media_capabilities(true);
                    }
                    wv.connect_permission_request(|_, request| {
                        request.allow();
                        true
                    });
                })
                .unwrap();

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
