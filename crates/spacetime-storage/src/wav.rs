//! WAV muxing for audio tracks.
//!
//! Recording moves *raw PCM* over the wire (the reassembled [`SegmentFile`] for
//! an audio track is a headerless PCM stream). This turns that PCM into a proper
//! `.wav` using the track's [`AudioParams`] — the deliverable a human opens.
//!
//! [`SegmentFile`]: crate::SegmentFile

use crate::StorageError;
use spacetime_core::manifest::{AudioParams, SampleFormat};
use std::path::Path;

/// Write `pcm` (interleaved little-endian samples in `params.format`) to a WAV
/// file at `path`. A trailing partial sample, if any, is dropped.
pub fn write_wav_from_pcm(
    path: impl AsRef<Path>,
    params: &AudioParams,
    pcm: &[u8],
) -> Result<(), StorageError> {
    let spec = hound::WavSpec {
        channels: params.channels,
        sample_rate: params.sample_rate,
        bits_per_sample: params.format.bits_per_sample(),
        sample_format: match params.format {
            SampleFormat::I16 => hound::SampleFormat::Int,
            SampleFormat::F32 => hound::SampleFormat::Float,
        },
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    match params.format {
        SampleFormat::I16 => {
            for frame in pcm.chunks_exact(2) {
                let s = i16::from_le_bytes([frame[0], frame[1]]);
                writer.write_sample(s)?;
            }
        }
        SampleFormat::F32 => {
            for frame in pcm.chunks_exact(4) {
                let s = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
                writer.write_sample(s)?;
            }
        }
    }
    writer.finalize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i16_pcm_becomes_readable_wav() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.wav");
        let params = AudioParams {
            sample_rate: 48_000,
            channels: 1,
            format: SampleFormat::I16,
        };
        // Three samples: 0, 1000, -1000.
        let mut pcm = Vec::new();
        for s in [0i16, 1000, -1000] {
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        write_wav_from_pcm(&path, &params, &pcm).unwrap();

        let mut reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().sample_rate, 48_000);
        assert_eq!(reader.spec().channels, 1);
        let samples: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(samples, vec![0, 1000, -1000]);
    }

    #[test]
    fn trailing_partial_sample_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.wav");
        let params = AudioParams {
            sample_rate: 8_000,
            channels: 1,
            format: SampleFormat::I16,
        };
        // 5 bytes = two whole i16 samples + one stray byte.
        let pcm = [1u8, 0, 2, 0, 0xFF];
        write_wav_from_pcm(&path, &params, &pcm).unwrap();
        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.len(), 2);
    }
}
