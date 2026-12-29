//! The latest picture of each person, for a UI to fetch at its own speed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Default)]
struct Picture {
    jpeg: Arc<Vec<u8>>,
    seen: bool,
}

/// Holds only the newest JPEG per person. A slow viewer skips frames rather
/// than falling behind.
#[derive(Clone, Default)]
pub struct Pictures(Arc<(Mutex<HashMap<String, Picture>>, Notify)>);

impl Pictures {
    pub(crate) fn show(&self, who: &str, jpeg: Vec<u8>) {
        let picture = Picture {
            jpeg: Arc::new(jpeg),
            seen: false,
        };
        self.0.0.lock().unwrap().insert(who.to_string(), picture);
        self.0.1.notify_waiters();
    }

    pub(crate) fn clear(&self, who: &str) {
        self.0.0.lock().unwrap().remove(who);
    }

    /// The next picture of `who` not yet returned, waiting up to `timeout`.
    pub async fn next(&self, who: &str, timeout: Duration) -> Option<Arc<Vec<u8>>> {
        let fresh = async {
            loop {
                // Registered before looking, so nothing slips in between.
                let changed = self.0.1.notified();
                if let Some(p) = self.0.0.lock().unwrap().get_mut(who)
                    && !std::mem::replace(&mut p.seen, true)
                {
                    return p.jpeg.clone();
                }
                changed.await;
            }
        };
        tokio::time::timeout(timeout, fresh).await.ok()
    }
}
