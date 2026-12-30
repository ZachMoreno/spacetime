//! What a call sounds like. Webviews can't be relied on to play it.

use std::f32::consts::TAU;

/// Seconds from one ring to the next.
const EVERY: f32 = 2.0;
/// When each note of a ring begins, and its pitch.
const NOTES: [(f32, f32); 2] = [(0.0, 660.0), (0.25, 880.0)];
const NOTE: f32 = 0.5;
const ATTACK: f32 = 0.02;

/// How it sounds `seconds` after it began: two soft notes, over and over.
fn at(seconds: f32) -> f32 {
    let notes = NOTES.iter().map(|(from, pitch)| {
        let t = seconds - from;
        if !(0.0..NOTE).contains(&t) {
            return 0.0;
        }
        let fade = (1.0 - t / NOTE).powi(2);
        (TAU * pitch * t).sin() * (t / ATTACK).min(1.0) * fade * 0.15
    });
    notes.sum()
}

/// Fills a speaker's buffers with it.
pub(crate) fn fill(rate: u32, channels: u16) -> impl FnMut(&mut [f32]) + Send + 'static {
    let mut frame = 0;
    move |out| {
        for all in out.chunks_exact_mut(usize::from(channels.max(1))) {
            all.fill(at(frame as f32 / rate as f32));
            frame = (frame + 1) % (EVERY * rate as f32) as u32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_and_pauses_without_clicks() {
        let mut out = vec![0.0; 2 * 48_000 * 4];
        // As a speaker asks for it, a little at a time.
        let mut fill = fill(48_000, 2);
        out.chunks_mut(960).for_each(&mut fill);
        let left: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        assert!(out.chunks(2).all(|f| f[0] == f[1]));
        let loudest = |s: &[f32]| s.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((0.1..0.35).contains(&loudest(&left[..48_000])));
        assert_eq!(loudest(&left[48_000..96_000]), 0.0);
        assert_eq!(left[..96_000], left[96_000..]);
        assert!(left.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05));
    }
}
