//! The latest picture of each person, for a UI to fetch at its own speed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Default)]
struct Picture {
    jpeg: Arc<Vec<u8>>,
    /// Viewers that have it.
    seen: Vec<u32>,
}

/// Holds only the newest JPEG per person. A slow viewer skips frames rather
/// than falling behind.
#[derive(Clone, Default)]
pub struct Pictures(Arc<(Mutex<HashMap<String, Picture>>, Notify)>);

impl Pictures {
    pub(crate) fn show(&self, who: &str, jpeg: Vec<u8>) {
        let picture = Picture {
            jpeg: Arc::new(jpeg),
            seen: Vec::new(),
        };
        self.0.0.lock().unwrap().insert(who.to_string(), picture);
        self.0.1.notify_waiters();
    }

    pub(crate) fn clear(&self, who: &str) {
        self.0.0.lock().unwrap().remove(who);
    }

    /// The next picture of `who` not yet returned, waiting up to `timeout`.
    pub async fn next(&self, who: &str, timeout: Duration) -> Option<Arc<Vec<u8>>> {
        self.next_for(0, who, timeout).await
    }

    /// The same for one viewer of several. One that has gone away may still be
    /// waiting here, and mustn't take the only picture there'll be from another.
    pub async fn next_for(
        &self,
        viewer: u32,
        who: &str,
        timeout: Duration,
    ) -> Option<Arc<Vec<u8>>> {
        let fresh = async {
            loop {
                // Registered before looking, so nothing slips in between.
                let changed = self.0.1.notified();
                if let Some(p) = self.0.0.lock().unwrap().get_mut(who)
                    && !p.seen.contains(&viewer)
                {
                    p.seen.push(viewer);
                    return p.jpeg.clone();
                }
                changed.await;
            }
        };
        tokio::time::timeout(timeout, fresh).await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn each_viewer_gets_every_picture_once() {
        let pictures = Pictures::default();
        let (long, short) = (Duration::from_secs(5), Duration::from_millis(20));
        let gone = tokio::spawn({
            let pictures = pictures.clone();
            async move { pictures.next_for(1, "ana", long).await }
        });
        tokio::time::sleep(short).await;
        pictures.show("ana", vec![1]);
        assert!(gone.await.unwrap().is_some());
        assert!(pictures.next_for(2, "ana", short).await.is_some());
        assert!(pictures.next_for(2, "ana", short).await.is_none());
        pictures.show("ana", vec![2]);
        assert_eq!(*pictures.next_for(2, "ana", short).await.unwrap(), [2]);
        pictures.clear("ana");
        assert!(pictures.next_for(3, "ana", short).await.is_none());
    }
}
