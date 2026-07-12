//! Persist and load the [`SessionManifest`] as JSON.
//!
//! The manifest is the map from a pile of content-addressed chunks back to
//! playable files. It is written atomically so a crash mid-write can never
//! leave a truncated, unparseable manifest next to a complete recording.

use crate::StorageError;
use spacetime_core::SessionManifest;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

/// Write `manifest` to `path` as pretty JSON, atomically (temp + rename).
pub fn save(path: impl AsRef<Path>, manifest: &SessionManifest) -> Result<(), StorageError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_vec_pretty(manifest)?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Load a [`SessionManifest`] from `path`.
pub fn load(path: impl AsRef<Path>) -> Result<SessionManifest, StorageError> {
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::manifest::{AudioParams, SampleFormat, TrackId, TrackManifest};

    #[test]
    fn manifest_save_load_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        let mut m = SessionManifest::new("sess-1", 42);
        m.upsert_track(TrackManifest::audio(
            TrackId::new("alice", 0),
            AudioParams {
                sample_rate: 48_000,
                channels: 2,
                format: SampleFormat::F32,
            },
        ));
        save(&path, &m).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(m, back);
    }
}
