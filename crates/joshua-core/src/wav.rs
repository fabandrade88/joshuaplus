//! WAV output: recordings, exports and, if the user prefers it, separated
//! instruments. 24-bit PCM goes through a streaming writer, so separation
//! never needs to hold every stem in memory. Files are written to
//! a temporary name and atomically renamed on success, so a crash never
//! leaves a half-written stem that looks valid.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

use crate::audio::StereoBuffer;
use crate::error::{CoreError, Result};

const BITS: u16 = 24;
const FULL_SCALE: f32 = 8_388_607.0; // 2^23 - 1

/// Creates `<path>.part`, which becomes `path` once it is complete.
pub(crate) fn create_part(path: &Path) -> Result<(PathBuf, File)> {
    let mut tmp_path = path.as_os_str().to_owned();
    tmp_path.push(".part");
    let tmp_path = PathBuf::from(tmp_path);
    // Exclusive create: never write through a planted symlink.
    let _ = std::fs::remove_file(&tmp_path);
    let file = crate::security::create_exclusive(&tmp_path, false)?;
    Ok((tmp_path, file))
}

/// Streaming stereo 24-bit WAV writer with atomic publish.
pub struct StereoWavWriter {
    writer: Option<WavWriter<BufWriter<File>>>,
    tmp_path: PathBuf,
    final_path: PathBuf,
}

impl std::fmt::Debug for StereoWavWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StereoWavWriter").field("final_path", &self.final_path).finish_non_exhaustive()
    }
}

impl StereoWavWriter {
    /// Creates `<path>.part`; the final name appears only on [`finish`](Self::finish).
    ///
    /// # Errors
    /// I/O errors creating the file.
    pub fn create(path: &Path, sample_rate: u32) -> Result<Self> {
        let spec = WavSpec { channels: 2, sample_rate, bits_per_sample: BITS, sample_format: SampleFormat::Int };
        let (tmp_path, file) = create_part(path)?;
        let writer = WavWriter::new(BufWriter::new(file), spec).map_err(hound_err)?;
        Ok(Self { writer: Some(writer), tmp_path, final_path: path.to_path_buf() })
    }

    /// Appends planar samples (equal lengths).
    ///
    /// # Errors
    /// I/O errors, or mismatched lengths.
    pub fn write(&mut self, left: &[f32], right: &[f32]) -> Result<()> {
        if left.len() != right.len() {
            return Err(CoreError::InvalidAudio("channel length mismatch".into()));
        }
        let writer = self.writer.as_mut().ok_or_else(|| CoreError::InvalidAudio("writer closed".into()))?;
        for (l, r) in left.iter().zip(right) {
            writer.write_sample(to_i24(*l)).map_err(hound_err)?;
            writer.write_sample(to_i24(*r)).map_err(hound_err)?;
        }
        Ok(())
    }

    /// Makes everything written so far a complete WAV file (still under its
    /// `.part` name), so it can be read if the app is closed before
    /// [`finish`](Self::finish).
    ///
    /// # Errors
    /// I/O errors.
    pub fn checkpoint(&mut self) -> Result<()> {
        self.writer.as_mut().map_or(Ok(()), |w| w.flush().map_err(hound_err))
    }

    /// Stops writing without deleting the `.part` file, for sound that must
    /// not be lost because the disk is full.
    pub fn leave(mut self) {
        drop(self.writer.take()); // still writes what it can
    }

    /// Finalises the header and renames the file into place.
    ///
    /// # Errors
    /// I/O errors.
    pub fn finish(mut self) -> Result<PathBuf> {
        if let Some(w) = self.writer.take() {
            w.finalize().map_err(hound_err)?;
        }
        std::fs::rename(&self.tmp_path, &self.final_path)?;
        Ok(self.final_path.clone())
    }
}

impl Drop for StereoWavWriter {
    fn drop(&mut self) {
        // Not finished → discard the partial file.
        if self.writer.take().is_some() {
            let _ = std::fs::remove_file(&self.tmp_path);
        }
    }
}

/// Writes a whole buffer in one go.
///
/// # Errors
/// I/O errors.
pub fn write_stereo_wav(path: &Path, buffer: &StereoBuffer) -> Result<PathBuf> {
    let mut w = StereoWavWriter::create(path, buffer.sample_rate())?;
    w.write(buffer.left(), buffer.right())?;
    w.finish()
}

/// Sample rate and frames of a WAV file, from its header.
///
/// # Errors
/// Not a WAV file, or I/O errors.
pub fn wav_length(path: &Path) -> Result<(u32, u32)> {
    let file = crate::security::open_regular(path)?;
    let reader = WavReader::new(BufReader::new(file)).map_err(hound_err)?;
    Ok((reader.spec().sample_rate, reader.duration()))
}

/// How loud a WAV file of ours is between `from` and `to` seconds, in
/// `columns` equal steps: 255 is its loudest moment there. Silent where the
/// file has no sound. Reads the file piece by piece.
///
/// # Errors
/// Not a WAV file with whole numbers, or I/O errors.
pub fn wav_outline(path: &Path, from: f64, to: f64, columns: usize) -> Result<Vec<u8>> {
    let columns = columns.clamp(1, crate::peaks::MAX_BUCKETS);
    let file = crate::security::open_regular(path)?;
    let mut reader = WavReader::new(BufReader::new(file)).map_err(hound_err)?;
    let (rate, frames, channels) =
        (f64::from(reader.spec().sample_rate), reader.duration(), usize::from(reader.spec().channels));
    let edge = |column: usize| {
        let secs = from + (to - from) * column as f64 / columns as f64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frame = (secs * rate).clamp(0.0, f64::from(frames)) as u32;
        frame
    };
    reader.seek(edge(0)).map_err(CoreError::Io)?;
    let mut samples = reader.samples::<i32>();
    let mut loud = vec![0u32; columns];
    for (column, loudest) in loud.iter_mut().enumerate() {
        let count = edge(column + 1).saturating_sub(edge(column)) as usize * channels;
        for sample in samples.by_ref().take(count) {
            *loudest = (*loudest).max(sample.map_err(hound_err)?.unsigned_abs());
        }
    }
    let loudest = loud.iter().copied().max().unwrap_or(0).max(1);
    #[allow(clippy::cast_possible_truncation)]
    let outline = loud.into_iter().map(|l| (u64::from(l) * 255 / u64::from(loudest)) as u8).collect();
    Ok(outline)
}

fn to_i24(sample: f32) -> i32 {
    // Truncation is intended: the value is clamped to the 24-bit range first.
    #[allow(clippy::cast_possible_truncation)]
    let v = (sample.clamp(-1.0, 1.0) * FULL_SCALE).round() as i32;
    v
}

fn hound_err(e: hound::Error) -> CoreError {
    match e {
        hound::Error::IoError(io) => CoreError::Io(io),
        other => CoreError::InvalidAudio(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode_file;
    use crate::security::Limits;

    #[test]
    fn round_trip_preserves_audio_within_24bit_precision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.wav");
        let left: Vec<f32> = (0..4410).map(|i| (i as f32 * 0.01).sin() * 0.8).collect();
        let right: Vec<f32> = left.iter().map(|s| -s).collect();
        let buf = StereoBuffer::new(44_100, left, right).unwrap();
        write_stereo_wav(&path, &buf).unwrap();
        let back = decode_file(&path, &Limits::default()).unwrap();
        assert_eq!(back.frames(), buf.frames());
        let max_err = back.left().iter().zip(buf.left()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(max_err < 1e-6, "max error {max_err}");
        assert!(!dir.path().join("x.wav.part").exists());
    }

    #[test]
    fn a_checkpoint_can_be_read_while_the_file_is_still_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("take.wav");
        let mut w = StereoWavWriter::create(&path, 44_100).unwrap();
        w.write(&[0.25; 1_000], &[-0.25; 1_000]).unwrap();
        w.checkpoint().unwrap();
        let part = dir.path().join("take.wav.part");
        assert_eq!(wav_length(&part).unwrap(), (44_100, 1_000));
        w.write(&[0.5; 500], &[0.5; 500]).unwrap();
        w.finish().unwrap();
        let back = decode_file(&path, &Limits::default()).unwrap();
        assert_eq!(back.frames(), 1_500);
        assert!((back.left()[999] - 0.25).abs() < 1e-6 && (back.left()[1_000] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_file_left_behind_keeps_its_sound() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = StereoWavWriter::create(&dir.path().join("take.wav"), 44_100).unwrap();
        w.write(&[0.25; 100], &[0.25; 100]).unwrap();
        w.leave();
        assert_eq!(wav_length(&dir.path().join("take.wav.part")).unwrap(), (44_100, 100));
    }

    #[test]
    fn the_outline_shows_where_a_recording_is_loud() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("take.wav");
        // Silence, quiet, loud, silence: a second each.
        let sound: Vec<f32> = [0.0, 0.1, -0.4, 0.0].iter().flat_map(|v| vec![*v; 8_000]).collect();
        write_stereo_wav(&path, &StereoBuffer::from_mono(8_000, sound).unwrap()).unwrap();
        assert_eq!(wav_outline(&path, 0.0, 4.0, 4).unwrap(), [0, 63, 255, 0]);
        assert_eq!(wav_outline(&path, 1.0, 3.0, 2).unwrap(), [63, 255]);
        // Before and after the file nothing sounds.
        assert_eq!(wav_outline(&path, -2.0, 6.0, 8).unwrap(), [0, 0, 0, 63, 255, 0, 0, 0]);
        for (from, to) in [(f64::NAN, 1.0), (3.0, 1.0), (50.0, 60.0), (0.0, f64::INFINITY)] {
            assert_eq!(wav_outline(&path, from, to, 3).unwrap().len(), 3, "{from}..{to}");
        }
        std::fs::write(&path, "no sound").unwrap();
        assert!(wav_outline(&path, 0.0, 1.0, 3).is_err());
    }

    #[test]
    fn clips_out_of_range_samples() {
        assert_eq!(to_i24(2.0), 8_388_607);
        assert_eq!(to_i24(-2.0), -8_388_607);
    }

    #[test]
    fn unfinished_writer_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("y.wav");
        {
            let mut w = StereoWavWriter::create(&path, 48_000).unwrap();
            w.write(&[0.1], &[0.1]).unwrap();
        }
        assert!(!path.exists());
        assert!(!dir.path().join("y.wav.part").exists());
    }
}
