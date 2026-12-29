//! The on-disk file for one track, playable at every moment it exists.
//!
//! Media is appended straight into its final container. Video arrives already
//! containerized (fMP4), so its file is the byte stream. Audio arrives as raw
//! PCM, so its file is a WAV whose header is re-patched at every
//! [`checkpoint`](TrackFile::checkpoint): a crash costs at most the audio since
//! the last checkpoint, never the file.
//!
//! WAV sizes are 32-bit, which stereo float at 48 kHz exhausts in about three
//! hours. The header therefore reserves room for a `ds64` chunk and becomes
//! RF64 (EBU Tech 3306) once a recording outgrows plain RIFF.

use crate::StorageError;
use spacetime_core::manifest::{AudioParams, SampleFormat};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// `RIFF`(12) + `JUNK`/`ds64`(36) + `fmt `(24) + `data` header(8).
const WAV_HEADER_LEN: u64 = 80;

/// Where a track's media bytes begin within its file.
pub fn data_offset(audio: Option<&AudioParams>) -> u64 {
    if audio.is_some() { WAV_HEADER_LEN } else { 0 }
}

fn wav_header(params: &AudioParams, data_len: u64) -> Vec<u8> {
    let block = params.channels as u64 * params.format.bytes_per_sample() as u64;
    // Never advertise a partially written frame.
    let data_len = data_len - data_len % block.max(1);
    let riff_len = data_len + WAV_HEADER_LEN - 8;
    let large = riff_len > u32::MAX as u64;
    let size32 = |n: u64| if large { u32::MAX } else { n as u32 };

    let mut h = Vec::with_capacity(WAV_HEADER_LEN as usize);
    h.extend_from_slice(if large { b"RF64" } else { b"RIFF" });
    h.extend_from_slice(&size32(riff_len).to_le_bytes());
    h.extend_from_slice(b"WAVE");

    h.extend_from_slice(if large { b"ds64" } else { b"JUNK" });
    h.extend_from_slice(&28u32.to_le_bytes());
    if large {
        h.extend_from_slice(&riff_len.to_le_bytes());
        h.extend_from_slice(&data_len.to_le_bytes());
        h.extend_from_slice(&(data_len / block.max(1)).to_le_bytes());
        h.extend_from_slice(&0u32.to_le_bytes());
    } else {
        h.extend_from_slice(&[0; 28]);
    }

    let tag: u16 = match params.format {
        SampleFormat::I16 => 1,
        SampleFormat::F32 => 3,
    };
    h.extend_from_slice(b"fmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&tag.to_le_bytes());
    h.extend_from_slice(&params.channels.to_le_bytes());
    h.extend_from_slice(&params.sample_rate.to_le_bytes());
    h.extend_from_slice(&((params.sample_rate as u64 * block) as u32).to_le_bytes());
    h.extend_from_slice(&(block as u16).to_le_bytes());
    h.extend_from_slice(&params.format.bits_per_sample().to_le_bytes());

    h.extend_from_slice(b"data");
    h.extend_from_slice(&size32(data_len).to_le_bytes());
    debug_assert_eq!(h.len() as u64, WAV_HEADER_LEN);
    h
}

/// An append-only track file.
#[derive(Debug)]
pub struct TrackFile {
    file: File,
    audio: Option<AudioParams>,
    data_len: u64,
}

impl TrackFile {
    /// Create the file. Fails if `path` already exists: a recording must never
    /// be able to replace an earlier one.
    pub fn create(
        path: impl AsRef<Path>,
        audio: Option<&AudioParams>,
    ) -> Result<Self, StorageError> {
        if let Some(parent) = path.as_ref().parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut track = Self {
            file,
            audio: audio.cloned(),
            data_len: 0,
        };
        track.write_header()?;
        Ok(track)
    }

    pub fn append(&mut self, bytes: &[u8]) -> Result<(), StorageError> {
        // Seek explicitly so a failed write that is retried can't leave a gap.
        let end = data_offset(self.audio.as_ref()) + self.data_len;
        self.file.seek(SeekFrom::Start(end))?;
        self.file.write_all(bytes)?;
        self.data_len += bytes.len() as u64;
        Ok(())
    }

    /// Make the header describe everything appended so far.
    pub fn write_header(&mut self) -> Result<(), StorageError> {
        if let Some(params) = &self.audio {
            let header = wav_header(params, self.data_len);
            self.file.seek(SeekFrom::Start(0))?;
            self.file.write_all(&header)?;
        }
        Ok(())
    }

    /// Update the header and force everything to disk.
    pub fn checkpoint(&mut self) -> Result<(), StorageError> {
        self.write_header()?;
        self.file.sync_data()?;
        Ok(())
    }

    /// Media bytes written, excluding any header.
    pub fn data_len(&self) -> u64 {
        self.data_len
    }
}

/// Read `len` media bytes starting `offset` bytes into the track.
pub fn read_data(
    path: impl AsRef<Path>,
    audio: Option<&AudioParams>,
    offset: u64,
    len: usize,
) -> Result<Vec<u8>, StorageError> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(data_offset(audio) + offset))?;
    let mut buf = vec![0; len];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(channels: u16, format: SampleFormat) -> AudioParams {
        AudioParams {
            sample_rate: 48_000,
            channels,
            format,
        }
    }

    #[test]
    fn wav_is_readable_mid_recording_without_finalizing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let mut t = TrackFile::create(&path, Some(&params(1, SampleFormat::I16))).unwrap();
        for s in [0i16, 1000, -1000] {
            t.append(&s.to_le_bytes()).unwrap();
        }
        t.checkpoint().unwrap();
        t.append(&7i16.to_le_bytes()).unwrap(); // after the checkpoint: a "crash"

        let mut r = hound::WavReader::open(&path).unwrap();
        assert_eq!(r.spec().sample_rate, 48_000);
        let got: Vec<i16> = r.samples().map(|s| s.unwrap()).collect();
        assert_eq!(got, [0, 1000, -1000]);
    }

    #[test]
    fn float_stereo_drops_a_torn_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let mut t = TrackFile::create(&path, Some(&params(2, SampleFormat::F32))).unwrap();
        for s in [0.5f32, -0.5, 0.25] {
            t.append(&s.to_le_bytes()).unwrap();
        }
        t.checkpoint().unwrap();
        let mut r = hound::WavReader::open(&path).unwrap();
        let got: Vec<f32> = r.samples().map(|s| s.unwrap()).collect();
        assert_eq!(got, [0.5, -0.5]);
    }

    #[test]
    fn past_four_gigabytes_the_header_becomes_rf64() {
        let data = 5_000_000_000u64;
        let h = wav_header(&params(2, SampleFormat::F32), data);
        assert_eq!(&h[0..4], b"RF64");
        assert_eq!(&h[12..16], b"ds64");
        assert_eq!(u64::from_le_bytes(h[20..28].try_into().unwrap()), data + 72);
        assert_eq!(u64::from_le_bytes(h[28..36].try_into().unwrap()), data);
        assert_eq!(&h[76..80], &[0xFF; 4]);
        assert_eq!(h.len() as u64, WAV_HEADER_LEN);
    }

    #[test]
    fn refuses_to_replace_an_existing_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        let mut t = TrackFile::create(&path, None).unwrap();
        t.append(b"take one").unwrap();
        assert!(TrackFile::create(&path, None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"take one");
        assert_eq!(read_data(&path, None, 5, 3).unwrap(), b"one");
    }
}
