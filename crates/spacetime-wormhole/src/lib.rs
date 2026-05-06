use livekit::{Room, RoomEvent, RoomOptions};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::oneshot;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct ParticipantInfo {
    pub identity: String,
    pub name: String,
    pub is_local: bool,
}

#[derive(Clone, Serialize, Debug)]
#[serde(tag = "type", content = "data")]
pub enum SpacetimeEvent {
    Connected { local_identity: String },
    ConnectionFailed(String),
    Disconnected,
    ParticipantJoined(ParticipantInfo),
    ParticipantLeft(String),
}

pub type EventSink = Arc<dyn Fn(SpacetimeEvent) + Send + Sync>;

pub struct RoomManager {
    room: Arc<Room>,
    _cancel: oneshot::Sender<()>,
}

impl RoomManager {
    pub async fn connect(
        url: &str,
        token: &str,
        on_event: EventSink,
    ) -> Result<Self, livekit::RoomError> {
        let (room, mut events) = Room::connect(url, token, RoomOptions::default()).await?;
        let room = Arc::new(room);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            log::debug!("room event loop started");
            loop {
                tokio::select! {
                    event = events.recv() => {
                        match event {
                            Some(e) => { log::debug!("room event: {e:?}"); dispatch(&on_event, e) }
                            None => { log::debug!("room event loop: channel closed"); break }
                        }
                    }
                    _ = &mut cancel_rx => { log::debug!("room event loop: cancelled"); break }
                }
            }
            log::debug!("room event loop ended");
        });

        Ok(Self {
            room,
            _cancel: cancel_tx,
        })
    }

    pub fn local_identity(&self) -> String {
        self.room.local_participant().identity().to_string()
    }

    pub fn remote_participants(&self) -> Vec<ParticipantInfo> {
        self.room
            .remote_participants()
            .values()
            .map(|p| ParticipantInfo {
                identity: p.identity().to_string(),
                name: p.name().to_string(),
                is_local: false,
            })
            .collect()
    }

    pub async fn close(self) {
        drop(self._cancel);
        let _ = self.room.close().await;
    }
}

fn dispatch(sink: &EventSink, event: RoomEvent) {
    match event {
        RoomEvent::ParticipantConnected(p) | RoomEvent::ParticipantActive(p) => {
            sink(SpacetimeEvent::ParticipantJoined(ParticipantInfo {
                identity: p.identity().to_string(),
                name: p.name().to_string(),
                is_local: false,
            }));
        }
        RoomEvent::ParticipantDisconnected(p) => {
            sink(SpacetimeEvent::ParticipantLeft(p.identity().to_string()));
        }
        RoomEvent::Disconnected { .. } => {
            sink(SpacetimeEvent::Disconnected);
        }
        _ => {}
    }
}
