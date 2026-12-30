//! What a recording looks like at a glance: loudness for sound, a row of
//! pictures for video.
//!
//! Files are looked at while they grow, so each keeps what was worked out last
//! time and only reads what is new.

use crate::film::Film;
use crate::player::Wave;
use anyhow::Result;
use spacetime_core::manifest::AudioParams;
use spacetime_mix::{FilmDecoder, jpeg};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Bars in a waveform.
const BARS: usize = 48;
/// Loudness measurements a second.
const DETAIL: u32 = 20;
/// Decibels between the shortest bar and the tallest.
const RANGE: f32 = 42.0;
/// A recording quieter than this doesn't get full-height bars.
const QUIET: f32 = -36.0;

/// The quietest that [`Previews::loudness`] tells from silence.
const FLOOR: f32 = -54.0;

/// Pictures in a filmstrip, and the size of each.
const CELLS: usize = 8;
const CELL: (usize, usize) = (80, 96);

#[derive(Default)]
struct Loudness {
    /// Moments of sound read.
    read: u64,
    /// Mean square of each stretch.
    power: Vec<f32>,
}

/// By frame number, one RGB cell each.
type Cells = BTreeMap<usize, Vec<u8>>;

#[derive(Default)]
struct Known {
    sound: HashMap<PathBuf, Loudness>,
    video: HashMap<PathBuf, Cells>,
}

/// One at a time, behind a lock: a call may be going on, and this can wait.
#[derive(Clone, Default)]
pub(crate) struct Previews(Arc<Mutex<Known>>);

impl Previews {
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Known::default();
    }

    pub fn waveform(&self, path: PathBuf, params: AudioParams) -> Vec<u8> {
        self.listen(path, params, bars)
    }

    /// Every measurement, from 0 at `FLOOR` decibels to 255 at full scale.
    pub fn loudness(&self, path: PathBuf, params: AudioParams) -> Vec<u8> {
        self.listen(path, params, |power| {
            let db = power.iter().map(|p| 10.0 * p.max(1e-12).log10());
            db.map(|db| ((1.0 - db / FLOOR).clamp(0.0, 1.0) * 255.0) as u8)
                .collect()
        })
    }

    /// Measure whatever is new, and show all of it to `see`.
    fn listen(&self, path: PathBuf, params: AudioParams, see: fn(&[f32]) -> Vec<u8>) -> Vec<u8> {
        let stretch = u64::from(params.sample_rate / DETAIL).max(1);
        // Nothing there yet.
        let Ok(wave) = Wave::open(path.clone(), params) else {
            return Vec::new();
        };
        let mut known = self.0.lock().unwrap();
        let seen = known.sound.entry(path).or_default();
        while seen.read + stretch <= wave.len {
            // A second at a time.
            let whole = ((wave.len - seen.read) / stretch).min(DETAIL.into());
            let Ok([left, right]) = wave.read(seen.read, whole * stretch) else {
                break;
            };
            for (l, r) in (left.chunks(stretch as usize)).zip(right.chunks(stretch as usize)) {
                let sum: f32 = l.iter().zip(r).map(|(l, r)| l * l + r * r).sum();
                seen.power.push(sum / (2 * l.len()) as f32);
            }
            seen.read += whole * stretch;
        }
        see(&seen.power)
    }

    pub fn filmstrip(&self, path: PathBuf) -> Result<Vec<u8>> {
        let mut known = self.0.lock().unwrap();
        let cells = known.video.entry(path.clone()).or_default();
        // Nothing there yet.
        let Ok(mut film) = Film::open(&path) else {
            return Ok(Vec::new());
        };
        look(&mut film, &path, cells);
        strip(cells)
    }
}

fn bars(power: &[f32]) -> Vec<u8> {
    let count = BARS.min(power.len());
    let level: Vec<f32> = (0..count)
        .map(|i| {
            let part = &power[i * power.len() / count..(i + 1) * power.len() / count];
            let mean = part.iter().sum::<f32>() / part.len() as f32;
            10.0 * mean.max(1e-12).log10()
        })
        .collect();
    let top = level.iter().copied().fold(QUIET, f32::max);
    level
        .iter()
        .map(|db| ((1.0 + (db - top) / RANGE).clamp(0.0, 1.0) * 255.0) as u8)
        .collect()
}

/// Pick keyframes throughout, and decode those not already known. They are a
/// power of two apart, so as a recording grows the ones in hand stay useful.
fn look(film: &mut Film, path: &Path, cells: &mut Cells) {
    let keys: Vec<usize> = (0..film.frames.len())
        .filter(|n| film.frames[*n].key)
        .collect();
    let mut apart = 1;
    while keys.len().div_ceil(apart) > CELLS {
        apart *= 2;
    }
    let wanted: Vec<usize> = keys.into_iter().step_by(apart).collect();
    cells.retain(|n, _| wanted.contains(n));
    for n in wanted {
        if cells.contains_key(&n) {
            continue;
        }
        // A fresh decoder each time: these don't follow on from one another.
        let cell = (|| {
            let frame = film.read(n)?;
            anyhow::Ok(FilmDecoder::new()?.thumbnail(&frame, film.look, CELL)?)
        })();
        match cell {
            Ok(Some(cell)) => drop(cells.insert(n, cell)),
            Ok(None) => {}
            Err(e) => log::warn!("picture {n} of {}: {e:#}", path.display()),
        }
    }
}

/// Side by side, repeating where there are too few.
fn strip(cells: &Cells) -> Result<Vec<u8>> {
    let cells: Vec<_> = cells.values().collect();
    if cells.is_empty() {
        return Ok(Vec::new());
    }
    let row = CELL.0 * 3;
    let mut rgb = Vec::with_capacity(CELLS * row * CELL.1);
    for y in 0..CELL.1 {
        for i in 0..CELLS {
            rgb.extend(&cells[i * cells.len() / CELLS][y * row..][..row]);
        }
    }
    Ok(jpeg(&rgb, CELL.0 * CELLS, CELL.1)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetime_core::manifest::SampleFormat;
    use spacetime_storage::TrackFile;

    #[test]
    fn a_growing_file_gets_the_same_waveform_as_a_finished_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        let params = AudioParams {
            sample_rate: 48_000,
            channels: 1,
            format: SampleFormat::I16,
        };
        let mut file = TrackFile::create(&path, Some(&params)).unwrap();
        let previews = Previews::default();
        assert!(previews.waveform(path.clone(), params.clone()).is_empty());
        // Loud, then silent, then half as loud.
        for loudness in [8000i16, 0, 4000] {
            for _ in 0..30 {
                let part: Vec<u8> = (0..4_801)
                    .flat_map(|n| if n % 2 == 0 { loudness } else { -loudness }.to_le_bytes())
                    .collect();
                file.append(&part).unwrap();
                previews.waveform(path.clone(), params.clone());
            }
        }
        let grown = previews.waveform(path.clone(), params.clone());
        assert_eq!(grown, Previews::default().waveform(path, params));
        assert_eq!(grown.len(), BARS);
        let (loud, silent, half) = (grown[8], grown[24], grown[40]);
        assert!(loud >= 254 && silent == 0, "{grown:?}");
        // Half as loud is 6 dB down.
        assert!((210..225).contains(&half), "{half}");
    }

    /// `SPACETIME_PLAY=video.mp4 SPACETIME_SOUND=its.wav SPACETIME_STILL=out.jpg`
    #[test]
    #[ignore = "needs a recording"]
    fn a_real_recording_at_a_glance() {
        let path = |name| PathBuf::from(std::env::var_os(name).unwrap());
        let previews = Previews::default();
        let begun = std::time::Instant::now();
        let strip = previews.filmstrip(path("SPACETIME_PLAY")).unwrap();
        println!("filmstrip in {:?}", begun.elapsed());
        std::fs::write(path("SPACETIME_STILL"), strip).unwrap();
        let begun = std::time::Instant::now();
        let params = AudioParams {
            sample_rate: 44_100,
            channels: 2,
            format: SampleFormat::F32,
        };
        let bars = previews.waveform(path("SPACETIME_SOUND"), params);
        println!("waveform in {:?}\n{bars:?}", begun.elapsed());
    }
}
