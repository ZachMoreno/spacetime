//! Audio level metering.
//!
//! Computes the RMS (root-mean-square) amplitude of a raw PCM buffer, normalized
//! to `0.0..=1.0`, for driving a live input meter. Pure and allocation-free, so
//! it's cheap to call on every captured buffer and unit-tested directly.

use spacetime_core::manifest::SampleFormat;

/// RMS amplitude of an interleaved PCM buffer, in `0.0..=1.0`.
///
/// `0.0` is silence; `1.0` is a full-scale constant signal. A full-scale sine
/// reads ~`0.707`, which is the expected RMS of a sinusoid.
pub fn rms_level(pcm: &[u8], format: SampleFormat) -> f32 {
    let (sum_sq, count) = match format {
        SampleFormat::I16 => {
            let mut sum = 0.0f64;
            let mut n = 0u64;
            for c in pcm.chunks_exact(2) {
                let s = i16::from_le_bytes([c[0], c[1]]) as f64 / i16::MAX as f64;
                sum += s * s;
                n += 1;
            }
            (sum, n)
        }
        SampleFormat::F32 => {
            let mut sum = 0.0f64;
            let mut n = 0u64;
            for c in pcm.chunks_exact(4) {
                let s = f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64;
                sum += s * s;
                n += 1;
            }
            (sum, n)
        }
    };
    if count == 0 {
        0.0
    } else {
        ((sum_sq / count as f64).sqrt() as f32).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i16_pcm(samples: &[i16]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    #[test]
    fn silence_is_zero() {
        assert_eq!(rms_level(&i16_pcm(&[0; 64]), SampleFormat::I16), 0.0);
        assert_eq!(rms_level(&[], SampleFormat::I16), 0.0);
    }

    #[test]
    fn full_scale_dc_is_one() {
        let level = rms_level(&i16_pcm(&[i16::MAX; 64]), SampleFormat::I16);
        assert!((level - 1.0).abs() < 1e-3, "level was {level}");
    }

    #[test]
    fn half_scale_is_half() {
        let half = i16::MAX / 2;
        let level = rms_level(&i16_pcm(&[half; 64]), SampleFormat::I16);
        assert!((level - 0.5).abs() < 1e-2, "level was {level}");
    }

    #[test]
    fn f32_full_scale_dc_is_one() {
        let pcm: Vec<u8> = [1.0f32; 32].iter().flat_map(|s| s.to_le_bytes()).collect();
        let level = rms_level(&pcm, SampleFormat::F32);
        assert!((level - 1.0).abs() < 1e-3, "level was {level}");
    }
}
