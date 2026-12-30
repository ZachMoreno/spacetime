//! How well our own connection is doing.
//!
//! Each person's link depends on both ends. If ours is bad then all of them
//! are, so ours is taken to be as good as the best of them.

use serde::Serialize;
use spacetime_wormhole::PeerLink;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// Loss is measured over this long.
const WINDOW: Duration = Duration::from_secs(5);
/// Fewer packets than this say nothing about loss.
const ENOUGH: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct LinkView {
    pub rtt_ms: u32,
    pub relayed: bool,
    /// Fraction of what we send that never arrives.
    pub loss: f32,
}

/// Packets sent and lost so far, at some moment.
type Count = (Instant, u64, u64);

pub struct Outgoing<P>(BTreeMap<P, VecDeque<Count>>);

impl<P> Default for Outgoing<P> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<P: Ord + Copy> Outgoing<P> {
    /// Take a reading. `None` with nobody to measure against.
    pub fn measure<'a>(
        &mut self,
        links: impl IntoIterator<Item = &'a PeerLink>,
        id: impl Fn(&PeerLink) -> P,
        now: Instant,
    ) -> Option<LinkView> {
        let links: Vec<_> = links.into_iter().collect();
        self.0.retain(|who, _| links.iter().any(|l| id(l) == *who));
        links
            .into_iter()
            .map(|link| {
                let counts = self.0.entry(id(link)).or_default();
                LinkView {
                    rtt_ms: link.rtt.as_millis() as u32,
                    relayed: link.relayed,
                    loss: loss(counts, (now, link.sent, link.lost)),
                }
            })
            .reduce(|a, b| LinkView {
                rtt_ms: a.rtt_ms.min(b.rtt_ms),
                relayed: a.relayed && b.relayed,
                loss: a.loss.min(b.loss),
            })
    }
}

fn loss(counts: &mut VecDeque<Count>, latest: Count) -> f32 {
    let (now, sent, lost) = latest;
    // They start again when someone reconnects, or a path is given up.
    if counts.back().is_some_and(|c| c.1 > sent || c.2 > lost) {
        counts.clear();
    }
    counts.push_back(latest);
    while counts.len() > 2 && now.duration_since(counts[1].0) >= WINDOW {
        counts.pop_front();
    }
    let (_, sent_then, lost_then) = counts[0];
    match sent - sent_then {
        few if few < ENOUGH => 0.0,
        sent => ((lost - lost_then) as f32 / sent as f32).min(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(counts: &mut VecDeque<Count>, start: Instant, secs: u64, sent: u64, lost: u64) -> f32 {
        loss(counts, (start + Duration::from_secs(secs), sent, lost))
    }

    #[test]
    fn loss_is_recent_and_survives_reconnecting() {
        let (mut counts, start) = (VecDeque::new(), Instant::now());
        assert_eq!(after(&mut counts, start, 0, 10_000, 9_000), 0.0);
        assert_eq!(after(&mut counts, start, 1, 10_010, 9_010), 0.0); // Too few to say.
        assert_eq!(after(&mut counts, start, 2, 10_200, 9_020), 0.1);
        // Once it's over, it's forgotten.
        for second in 3..9 {
            after(&mut counts, start, second, 10_200 + 100 * second, 9_020);
        }
        assert_eq!(after(&mut counts, start, 9, 11_100, 9_020), 0.0);
        assert!(counts.len() < 10);
        // A new connection counts from nothing.
        assert_eq!(after(&mut counts, start, 10, 5, 0), 0.0);
        assert_eq!(after(&mut counts, start, 11, 105, 50), 0.5);
    }
}
