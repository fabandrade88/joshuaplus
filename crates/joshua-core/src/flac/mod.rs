//! FLAC output for separated instruments: 16 bits, about a quarter of the
//! space of the 24-bit WAV files.
//!
//! The encoder is small and has no dependencies. It writes what RFC 9639
//! calls fixed-size blocks: each one is predicted from its own past (linear
//! prediction), and what the prediction misses is stored in Rice codes.

mod block;

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};

const FULL_SCALE: f32 = 32_768.0; // 2^15
/// Frames per block.
const BLOCK: u16 = 4096;
/// `fLaC`, a block header and the stream information.
const HEADER_BYTES: usize = 4 + 4 + 34;

/// Streaming stereo 16-bit FLAC writer with atomic publish, like
/// [`crate::wav::StereoWavWriter`].
pub struct StereoFlacWriter {
    /// `None` once finished.
    file: Option<BufWriter<File>>,
    tmp_path: PathBuf,
    final_path: PathBuf,
    /// Samples waiting for a full block.
    left: Vec<i32>,
    right: Vec<i32>,
    frames: u64,
    blocks: u32,
    /// Smallest and largest encoded block, in bytes.
    sizes: Option<(u32, u32)>,
    sample_rate: u32,
}

impl std::fmt::Debug for StereoFlacWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StereoFlacWriter").field("final_path", &self.final_path).finish_non_exhaustive()
    }
}

impl StereoFlacWriter {
    /// Creates `<path>.part`; the final name appears only on [`finish`](Self::finish).
    ///
    /// # Errors
    /// I/O errors creating the file.
    pub fn create(path: &Path, sample_rate: u32) -> Result<Self> {
        let (tmp_path, file) = crate::wav::create_part(path)?;
        let mut writer = Self {
            file: Some(BufWriter::new(file)),
            tmp_path,
            final_path: path.to_path_buf(),
            left: Vec::with_capacity(usize::from(BLOCK)),
            right: Vec::with_capacity(usize::from(BLOCK)),
            frames: 0,
            blocks: 0,
            sizes: None,
            sample_rate,
        };
        // The real header is written at the end, over this one.
        writer.output()?.write_all(&[0; HEADER_BYTES])?;
        Ok(writer)
    }

    fn output(&mut self) -> Result<&mut BufWriter<File>> {
        self.file.as_mut().ok_or_else(|| CoreError::InvalidAudio("writer closed".into()))
    }

    /// Appends planar samples (equal lengths).
    ///
    /// # Errors
    /// I/O errors, or mismatched lengths.
    pub fn write(&mut self, left: &[f32], right: &[f32]) -> Result<()> {
        if left.len() != right.len() {
            return Err(CoreError::InvalidAudio("channel length mismatch".into()));
        }
        for (l, r) in left.iter().zip(right) {
            self.left.push(to_i16(*l));
            self.right.push(to_i16(*r));
            if self.left.len() == usize::from(BLOCK) {
                self.encode_pending()?;
            }
        }
        Ok(())
    }

    fn encode_pending(&mut self) -> Result<()> {
        let bytes = block::encode(self.blocks, &self.left, &self.right);
        self.frames += self.left.len() as u64;
        self.blocks += 1;
        self.left.clear();
        self.right.clear();
        // A block is at most a little larger than its samples: 16 kB.
        #[allow(clippy::cast_possible_truncation)]
        let size = bytes.len() as u32;
        let (min, max) = self.sizes.unwrap_or((size, size));
        self.sizes = Some((min.min(size), max.max(size)));
        self.output()?.write_all(&bytes)?;
        Ok(())
    }

    /// Encodes what is left, writes the header and renames the file into
    /// place.
    ///
    /// # Errors
    /// I/O errors.
    pub fn finish(mut self) -> Result<PathBuf> {
        if !self.left.is_empty() {
            self.encode_pending()?;
        }
        let header = self.header();
        let file = self.output()?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header)?;
        file.flush()?;
        std::fs::rename(&self.tmp_path, &self.final_path)?;
        self.file = None;
        Ok(self.final_path.clone())
    }

    /// The stream marker and its `STREAMINFO` block (RFC 9639, section 8.2).
    fn header(&self) -> Vec<u8> {
        let (min, max) = self.sizes.unwrap_or_default();
        let mut h = Vec::with_capacity(HEADER_BYTES);
        h.extend(b"fLaC");
        h.extend([0x80, 0, 0, 34]); // the only metadata block, and its length
        h.extend(BLOCK.to_be_bytes()); // every block has this length, except the last
        h.extend(BLOCK.to_be_bytes());
        h.extend(&min.to_be_bytes()[1..]);
        h.extend(&max.to_be_bytes()[1..]);
        // 20 bits of sample rate, 3 of channels - 1, 5 of bits - 1, and 36 of
        // the number of frames.
        let packed = (u64::from(self.sample_rate) << 44) | (1 << 41) | (15 << 36) | (self.frames & 0xF_FFFF_FFFF);
        h.extend(packed.to_be_bytes());
        // No checksum of the whole stream: every block has its own.
        h.extend([0; 16]);
        h
    }
}

impl Drop for StereoFlacWriter {
    fn drop(&mut self) {
        // Not finished → discard the partial file.
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.tmp_path);
        }
    }
}

fn to_i16(sample: f32) -> i32 {
    // Truncation is intended: the value is clamped to the 16-bit range.
    #[allow(clippy::cast_possible_truncation)]
    let v = (sample * FULL_SCALE).round().clamp(-FULL_SCALE, FULL_SCALE - 1.0) as i32;
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StereoBuffer;
    use crate::decode::decode_file;
    use crate::security::Limits;

    fn noise(frames: usize) -> StereoBuffer {
        let mut x = 1_u32;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32).mul_add(1.8, -0.9)
        };
        let left: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.02).sin().mul_add(0.5, 0.1 * next())).collect();
        let right = left.iter().map(|l| l * 0.4 + 0.3 * next()).collect();
        StereoBuffer::new(44_100, left, right).unwrap()
    }

    fn written(audio: &StereoBuffer, chunk: usize) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.flac");
        let mut w = StereoFlacWriter::create(&path, audio.sample_rate()).unwrap();
        for (l, r) in audio.left().chunks(chunk).zip(audio.right().chunks(chunk)) {
            w.write(l, r).unwrap();
        }
        assert_eq!(w.finish().unwrap(), path);
        (dir, path)
    }

    #[test]
    fn every_sample_comes_back_within_16_bits() {
        // Whole blocks, a short last block, and less than one block.
        for (frames, chunk) in [(4096 * 3, 4096), (30_001, 777), (100, 100), (4097, 5000), (1, 1)] {
            let audio = noise(frames);
            let (_dir, path) = written(&audio, chunk);
            let back = decode_file(&path, &Limits::default()).unwrap();
            assert_eq!((back.frames(), back.sample_rate()), (frames, 44_100));
            for (a, b) in [(back.left(), audio.left()), (back.right(), audio.right())] {
                let max_err = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
                assert!(max_err <= 0.5 / FULL_SCALE + 1e-7, "{frames} frames: max error {max_err}");
            }
        }
    }

    #[test]
    fn hostile_signals_come_back_exactly() {
        let mut x = 7_u32;
        let mut random = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        let sample = |v: i32| v as f32 / FULL_SCALE;
        let mut signals: Vec<(Vec<f32>, Vec<f32>)> = Vec::new();
        for frames in [2, 5, 13, 49, 64, 1000, 4096, 9001] {
            let full = |i: usize| sample(if i % 2 == 0 { 32_767 } else { -32_768 });
            // Full scale and out of phase: the largest differences there are.
            signals.push(((0..frames).map(full).collect(), (0..frames).map(|i| full(i + 1)).collect()));
            // White noise against silence, and against a single click.
            let noise: Vec<f32> = (0..frames).map(|_| sample((random() >> 16) as i32 - 32_768)).collect();
            signals.push((noise.clone(), vec![0.0; frames]));
            signals.push((noise, (0..frames).map(|i| if i == frames / 2 { -1.0 } else { 0.0 }).collect()));
            // Loud and quiet parts in the same block, and a steady level.
            let bursts = (0..frames).map(|i| sample((random() >> (17 + (i / 100) % 14)) as i32)).collect();
            signals.push((bursts, vec![sample(-3); frames]));
            // A pure tone, which is predicted almost perfectly.
            let tone: Vec<f32> = (0..frames).map(|i| sample(((i as f32 * 0.3).sin() * 32_000.0) as i32)).collect();
            signals.push((tone.clone(), tone));
        }
        for (i, (left, right)) in signals.into_iter().enumerate() {
            let audio = StereoBuffer::new(44_100, left, right).unwrap();
            let (_dir, path) = written(&audio, 512);
            let back = decode_file(&path, &Limits::default()).unwrap();
            assert!(back.left() == audio.left() && back.right() == audio.right(), "signal {i}");
        }
    }

    #[test]
    fn the_header_describes_the_stream() {
        let audio = noise(4096 * 2 + 10);
        let (_dir, path) = written(&audio, 1000);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], b"fLaC\x80\0\0\x22");
        // The short last block does not count.
        assert_eq!(&bytes[8..12], &[0x10, 0, 0x10, 0]);
        let packed = u64::from_be_bytes(bytes[18..26].try_into().unwrap());
        assert_eq!(packed >> 44, 44_100);
        assert_eq!((packed >> 41) & 7, 1);
        assert_eq!((packed >> 36) & 31, 15);
        assert_eq!(packed & 0xF_FFFF_FFFF, audio.frames() as u64);
    }

    #[test]
    fn silence_and_every_supported_rate_can_be_written() {
        for rate in [crate::audio::MIN_SAMPLE_RATE, 22_050, 48_000, 96_000, 192_000, crate::audio::MAX_SAMPLE_RATE] {
            let (_dir, path) = written(&StereoBuffer::silent(rate, 10_000).unwrap(), 10_000);
            assert!(std::fs::metadata(&path).unwrap().len() < 200);
            let back = decode_file(&path, &Limits::default()).unwrap();
            assert_eq!((back.frames(), back.sample_rate()), (10_000, rate));
        }
    }

    #[test]
    fn out_of_range_samples_are_clipped() {
        assert_eq!((to_i16(2.0), to_i16(-2.0)), (32_767, -32_768));
        assert_eq!(to_i16(f32::NAN), 0);
    }

    #[test]
    fn an_unfinished_writer_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = StereoFlacWriter::create(&dir.path().join("y.flac"), 48_000).unwrap();
        w.write(&[0.1; 5000], &[0.1; 5000]).unwrap();
        assert!(w.write(&[0.1], &[]).is_err());
        drop(w);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
