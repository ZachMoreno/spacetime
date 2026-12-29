//! Turning a network's idea of timing back into speech.
//!
//! Packets leave the speaker every 20 ms and arrive whenever they like. The
//! buffer holds just enough of them that playback rarely runs dry. How much is
//! enough is measured, not configured: a steady link gets a short buffer and a
//! bad one a longer buffer, continuously.

use bytes::Bytes;
use std::collections::{BTreeMap, VecDeque};

/// Milliseconds of audio in each packet.
pub const FRAME_MS: u32 = 20;

const MIN_DEPTH: usize = 2;
const MAX_DEPTH: usize = 20;
/// Never hold more than this, whatever happens.
const HARD_CAP: usize = 50;
/// Arrivals that inform the depth: five seconds of speech.
const WINDOW: usize = 250;
/// Consecutive missing frames worth disguising. Beyond this it's a real gap.
const MAX_CONCEALED: u32 = 4;

/// What to play for the next 20 ms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Playout {
    Packet(Bytes),
    /// The packet is lost, but its successor carries a coarse copy or the
    /// decoder can extrapolate.
    Conceal,
    /// Not talking, or not enough buffered yet.
    Silence,
}

#[derive(Debug, Default)]
pub struct JitterBuffer {
    packets: BTreeMap<u32, Bytes>,
    /// Next sequence number to play; `None` while filling.
    next: Option<u32>,
    concealed: u32,
    /// Arrival time minus send time, up to a constant, in ms.
    delays: VecDeque<i64>,
    target: usize,
    played: u64,
    lost: u64,
}

impl JitterBuffer {
    pub fn new() -> Self {
        Self {
            target: MIN_DEPTH + 1,
            ..Self::default()
        }
    }

    /// Store a packet that arrived at `now_ms` on any steady clock.
    /// `redundant` packets are second copies, and say nothing about timing.
    pub fn insert(&mut self, seq: u32, packet: Bytes, now_ms: u64, redundant: bool) {
        if let Some(next) = self.next {
            if seq < next {
                // Hopelessly behind means the sender started over.
                if next - seq < 500 || redundant {
                    return;
                }
                self.restart();
            } else if seq - next > 500 {
                self.restart();
            }
        }
        if !redundant {
            self.observe_delay(now_ms as i64 - seq as i64 * FRAME_MS as i64);
        }
        self.packets.entry(seq).or_insert(packet);
        while self.packets.len() > HARD_CAP {
            self.packets.pop_first();
            self.next = self
                .packets
                .keys()
                .next()
                .copied()
                .filter(|_| self.next.is_some());
        }
    }

    fn restart(&mut self) {
        self.packets.clear();
        self.delays.clear();
        self.next = None;
        self.concealed = 0;
    }

    fn observe_delay(&mut self, delay: i64) {
        // A pause in sending shifts the baseline: start measuring afresh.
        if self
            .delays
            .back()
            .is_some_and(|d| (delay - d).abs() > 2_000)
        {
            self.delays.clear();
        }
        if self.delays.len() == WINDOW {
            self.delays.pop_front();
        }
        self.delays.push_back(delay);
        let mut sorted: Vec<_> = self.delays.iter().copied().collect();
        sorted.sort_unstable();
        // Tolerate the slowest 2% being late; concealment covers those.
        let slow = sorted[(sorted.len() - 1) * 98 / 100];
        let spread = (slow - sorted[0]).max(0) as usize;
        self.target = (spread.div_ceil(FRAME_MS as usize) + 1).clamp(MIN_DEPTH, MAX_DEPTH);
    }

    /// Frames of audio from the playback position to the newest packet.
    pub fn depth(&self) -> usize {
        match (self.next, self.packets.keys().next_back()) {
            (Some(next), Some(last)) => (last + 1).saturating_sub(next) as usize,
            _ => self.packets.len(),
        }
    }

    pub fn target(&self) -> usize {
        self.target
    }

    /// Fraction of played frames whose packet never arrived in time.
    pub fn loss(&self) -> f32 {
        if self.played == 0 {
            0.0
        } else {
            self.lost as f32 / self.played as f32
        }
    }

    /// How much faster than real time to play so the depth drifts back to its
    /// target. Small enough to be inaudible.
    pub fn speed(&self) -> f64 {
        if self.next.is_none() {
            return 1.0;
        }
        let excess = self.depth() as f64 - self.target as f64;
        // A frame either way is noise from arrivals landing between playouts.
        let excess = excess.signum() * (excess.abs() - 1.0).max(0.0);
        1.0 + (excess * 0.004).clamp(-0.01, 0.015)
    }

    /// Take the next 20 ms.
    pub fn pop(&mut self) -> Playout {
        let next = match self.next {
            Some(next) => next,
            None => match self.packets.keys().next() {
                Some(&first) if self.packets.len() >= self.target => {
                    self.next = Some(first);
                    first
                }
                _ => return Playout::Silence,
            },
        };
        // A burst after an outage: jump to near-live instead of playing the
        // past for minutes.
        let excess = self.depth().saturating_sub(self.target + 10);
        let next = next + excess as u32;
        if excess > 0 {
            self.packets = self.packets.split_off(&next);
        }

        self.next = Some(next + 1);
        self.played += 1;
        if let Some(packet) = self.packets.remove(&next) {
            self.concealed = 0;
            return Playout::Packet(packet);
        }
        self.concealed += 1;
        if self.packets.is_empty() && self.concealed > MAX_CONCEALED {
            // They stopped talking (or the link died). Refill before resuming.
            self.played -= self.concealed as u64;
            self.lost -= self.concealed as u64 - 1;
            self.next = None;
            self.concealed = 0;
            return Playout::Silence;
        }
        self.lost += 1;
        Playout::Conceal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(seq: u32) -> Bytes {
        Bytes::copy_from_slice(&seq.to_be_bytes())
    }

    /// Send `n` packets with the given per-packet delay (`None` = lost) and play
    /// in real time. Returns the buffer and what was played.
    fn simulate(n: u32, delay_ms: impl Fn(u32) -> Option<u64>) -> (JitterBuffer, Vec<Playout>) {
        let mut arrivals: Vec<_> = (0..n)
            .filter_map(|seq| Some((seq as u64 * 20 + delay_ms(seq)?, seq)))
            .collect();
        arrivals.sort_unstable();
        let mut arrivals = arrivals.into_iter().peekable();
        let mut buffer = JitterBuffer::new();
        let mut played = Vec::new();
        for now in 0..n as u64 * 20 {
            while let Some((at, seq)) = arrivals.next_if(|(at, _)| *at <= now) {
                buffer.insert(seq, packet(seq), at, false);
            }
            if now % 20 == 0 {
                played.push(buffer.pop());
            }
        }
        (buffer, played)
    }

    fn count(played: &[Playout], what: &Playout) -> usize {
        played.iter().filter(|p| *p == what).count()
    }

    #[test]
    fn a_steady_link_plays_everything_in_order_with_little_delay() {
        let (buffer, played) = simulate(500, |_| Some(40));
        assert_eq!(buffer.target(), MIN_DEPTH);
        assert_eq!(count(&played, &Playout::Conceal), 0);
        let packets: Vec<_> = played
            .iter()
            .filter(|p| matches!(p, Playout::Packet(_)))
            .collect();
        for (i, p) in packets.iter().enumerate() {
            assert_eq!(**p, Playout::Packet(packet(i as u32)));
        }
        assert!(packets.len() > 490);
    }

    #[test]
    fn jitter_deepens_the_buffer_until_it_stops_mattering() {
        // 0..=90 ms of pseudo-random jitter, reordering included.
        let jitter = |seq: u32| Some(40 + (seq as u64 * 7919) % 91);
        let (buffer, played) = simulate(1500, jitter);
        assert!((4..=7).contains(&buffer.target()), "{}", buffer.target());
        let settled = &played[500..];
        assert!(
            count(settled, &Playout::Conceal) < 20,
            "{}",
            count(settled, &Playout::Conceal)
        );
    }

    #[test]
    fn lost_packets_are_concealed_one_for_one() {
        let (buffer, played) = simulate(1000, |seq| (seq % 10 != 5).then_some(40));
        let concealed = count(&played, &Playout::Conceal);
        assert!((95..=105).contains(&concealed), "{concealed}");
        assert!((buffer.loss() - 0.1).abs() < 0.02, "{}", buffer.loss());
    }

    #[test]
    fn going_quiet_is_not_loss_and_speech_resumes() {
        let mut b = JitterBuffer::new();
        for seq in 0..20 {
            b.insert(seq, packet(seq), seq as u64 * 20, false);
        }
        while b.pop() != Playout::Silence {}
        assert!(b.loss() < 0.2, "{}", b.loss());
        // Muted for ten seconds, then speaking again with the next number.
        for i in 0..5 {
            b.insert(20 + i, packet(20 + i), 10_000 + i as u64 * 20, false);
        }
        assert_eq!(b.pop(), Playout::Packet(packet(20)));
        assert_eq!(b.target(), MIN_DEPTH);
    }

    #[test]
    fn a_burst_after_an_outage_catches_up_to_live() {
        let mut b = JitterBuffer::new();
        for seq in 0..45 {
            b.insert(seq, packet(seq), 1000, false);
        }
        b.pop();
        assert!(b.depth() <= b.target() + 10);
        for seq in 45..10_000 {
            b.insert(seq, packet(seq), 1000, false);
            assert!(b.packets.len() <= HARD_CAP);
        }
    }

    #[test]
    fn a_restarted_sender_is_followed() {
        let mut b = JitterBuffer::new();
        for seq in 5000..5010 {
            b.insert(seq, packet(seq), seq as u64 * 20, false);
        }
        b.pop();
        for seq in 0..5 {
            b.insert(seq, packet(seq), 200_000 + seq as u64 * 20, false);
        }
        assert_eq!(b.pop(), Playout::Packet(packet(0)));
    }

    #[test]
    fn speed_leans_toward_the_target_gently() {
        let mut b = JitterBuffer::new();
        for seq in 0..12 {
            b.insert(seq, packet(seq), seq as u64 * 20, false);
        }
        b.pop();
        assert!(b.speed() > 1.0 && b.speed() <= 1.015, "{}", b.speed());
    }
}
