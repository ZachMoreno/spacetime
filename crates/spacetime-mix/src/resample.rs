//! Streaming mono resampler.
//!
//! Bridges devices that don't run at the call's rate, and bends playback by a
//! fraction of a percent to track a remote microphone whose clock runs slightly
//! fast or slow. Recordings never pass through it.

use std::collections::VecDeque;

/// Filter taps either side of the interpolated point.
const HALF: usize = 16;
/// Precomputed positions between two input samples.
const PHASES: usize = 256;

pub struct Resampler {
    /// Input samples consumed per output sample.
    step: f64,
    /// Offset of the next output from `history[HALF - 1]`, in input samples.
    pos: f64,
    history: VecDeque<f32>,
    /// `PHASES + 1` windowed-sinc kernels of `2 * HALF` taps.
    kernels: Vec<[f32; 2 * HALF]>,
}

impl Resampler {
    pub fn new(from_hz: u32, to_hz: u32) -> Self {
        let step = from_hz as f64 / to_hz as f64;
        // Going down in rate, filter what the output can't represent.
        let cutoff = (1.0 / step).min(1.0) * if from_hz == to_hz { 1.0 } else { 0.94 };
        let kernels = (0..=PHASES)
            .map(|p| {
                let frac = p as f64 / PHASES as f64;
                let mut k = [0f32; 2 * HALF];
                for (i, tap) in k.iter_mut().enumerate() {
                    let x = i as f64 - (HALF as f64 - 1.0) - frac;
                    let window = 0.5 + 0.5 * (std::f64::consts::PI * x / HALF as f64).cos();
                    *tap = if x.abs() < HALF as f64 {
                        (cutoff * sinc(cutoff * x) * window) as f32
                    } else {
                        0.0
                    };
                }
                let sum: f32 = k.iter().sum();
                k.map(|t| t / sum)
            })
            .collect();
        Self {
            step,
            pos: 0.0,
            history: VecDeque::from(vec![0.0; HALF - 1]),
            kernels,
        }
    }

    /// Convert `input`, consuming it `speed` times faster than real time.
    /// `speed` should stay very close to 1.
    pub fn process(&mut self, input: &[f32], speed: f64, out: &mut Vec<f32>) {
        self.history.extend(input);
        let samples = self.history.make_contiguous();
        let mut start = self.pos as usize;
        while start + 2 * HALF <= samples.len() {
            let phase = self.pos.fract() * PHASES as f64;
            let (p, mix) = (phase as usize, phase.fract() as f32);
            let (a, b) = (&self.kernels[p], &self.kernels[p + 1]);
            let window = &samples[start..start + 2 * HALF];
            let mut acc = 0.0;
            for ((s, a), b) in window.iter().zip(a).zip(b) {
                acc += s * (a + (b - a) * mix);
            }
            out.push(acc);
            self.pos += self.step * speed;
            start = self.pos as usize;
        }
        let done = (self.pos as usize).min(self.history.len());
        self.history.drain(..done);
        self.pos -= done as f64;
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() as f32 * 0.5)
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Convert in uneven blocks and compare against the ideal sine.
    fn error_db(from: u32, to: u32, hz: f64) -> f32 {
        let input = sine(hz, from, from as usize);
        let mut r = Resampler::new(from, to);
        let mut out = Vec::new();
        for block in input.chunks(441) {
            r.process(block, 1.0, &mut out);
        }
        assert!((out.len() as i64 - to as i64).abs() < 64, "{}", out.len());
        let ideal = sine(hz, to, out.len());
        let diff: Vec<_> = out.iter().zip(&ideal).map(|(a, b)| a - b).collect();
        20.0 * (rms(&diff[200..]) / rms(&ideal)).log10()
    }

    #[test]
    fn common_device_rates_convert_cleanly() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (16_000, 48_000),
        ] {
            let e = error_db(from, to, 1000.0);
            assert!(e < -50.0, "{from}->{to}: {e} dB");
        }
        assert!(error_db(48_000, 48_000, 1000.0) < -80.0);
    }

    #[test]
    fn downsampling_does_not_alias() {
        let input = sine(30_000.0, 96_000, 96_000);
        let mut out = Vec::new();
        Resampler::new(96_000, 48_000).process(&input, 1.0, &mut out);
        assert!(rms(&out[200..]) < 0.01, "{}", rms(&out[200..]));
    }

    #[test]
    fn speed_changes_how_much_input_is_used() {
        let mut out = Vec::new();
        Resampler::new(48_000, 48_000).process(&vec![0.0; 48_000], 1.01, &mut out);
        assert!((out.len() as i64 - 47_525).abs() < 64, "{}", out.len());
    }
}
