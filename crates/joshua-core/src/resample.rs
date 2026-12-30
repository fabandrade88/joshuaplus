//! Sample-rate conversion (used when the audio device runs at a different
//! rate than the song): of a whole buffer, or piece by piece while it plays.

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Resampler};

use crate::audio::StereoBuffer;
use crate::error::{CoreError, Result};

fn converter(rate: u32, target_rate: u32) -> Result<Fft<f32>> {
    Fft::new(rate as usize, target_rate as usize, 1024, 2, FixedSync::Both).map_err(|e| failed(&e))
}

fn failed(e: &dyn std::fmt::Display) -> CoreError {
    CoreError::InvalidAudio(format!("resampler: {e}"))
}

/// Converts `buffer` to `target_rate` with an FFT resampler.
/// Returns the input untouched when the rates already match.
///
/// # Errors
/// [`CoreError::InvalidAudio`] if the resampler cannot be built.
pub fn resample(buffer: StereoBuffer, target_rate: u32) -> Result<StereoBuffer> {
    if buffer.sample_rate() == target_rate || buffer.is_empty() {
        let (_, l, r) = buffer.into_parts();
        return StereoBuffer::new(target_rate, l, r);
    }
    let frames = buffer.frames();
    let (rate, left, right) = buffer.into_parts();
    let mut resampler = converter(rate, target_rate)?;
    let input = [left, right];
    let adapter = SequentialSliceOfVecs::new(&input, 2, frames).map_err(|e| failed(&e))?;
    let out = resampler.process_all(&adapter, frames, None).map_err(|e| failed(&e))?;
    let data = out.take_data();
    let mut l = Vec::with_capacity(data.len() / 2);
    let mut r = Vec::with_capacity(data.len() / 2);
    for frame in data.chunks_exact(2) {
        l.push(frame[0]);
        r.push(frame[1]);
    }
    StereoBuffer::new(target_rate, l, r)
}

/// Converts any part of a long recording without holding all of it, to the
/// very samples [`resample`] gives for the whole.
///
/// The converter works in chunks and adds the end of each one to the start of
/// the next, so a chunk depends only on its own input and on the chunk
/// before: starting one chunk early is enough to begin anywhere.
pub(crate) struct StreamResampler {
    fft: Fft<f32>,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    /// Number of the chunk in `output`.
    chunk: Option<u64>,
}

impl StreamResampler {
    pub(crate) fn new(rate: u32, target_rate: u32) -> Result<Self> {
        let fft = converter(rate, target_rate)?;
        let input = vec![0.0; fft.input_frames_next()];
        let output = vec![0.0; fft.output_frames_next()];
        Ok(Self { input: [input.clone(), input], output: [output.clone(), output], fft, chunk: None })
    }

    /// Length of `frames` input frames after the conversion.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn output_frames(&self, frames: u64) -> u64 {
        (self.fft.resample_ratio() * frames as f64).ceil() as u64
    }

    /// Fills `left` and `right` with converted audio from output frame `start`
    /// on. `source(at, left, right)` gives the input from input frame `at` on,
    /// and silence past its end.
    pub(crate) fn read(
        &mut self,
        start: u64,
        left: &mut [f32],
        right: &mut [f32],
        mut source: impl FnMut(u64, &mut [f32], &mut [f32]),
    ) -> Result<()> {
        let size = self.output[0].len() as u64;
        let delayed = start + self.fft.output_delay() as u64;
        let mut done = 0;
        while done < left.len() {
            let at = delayed + done as u64;
            self.go_to(at / size, &mut source)?;
            #[allow(clippy::cast_possible_truncation)] // less than a chunk
            let from = (at % size) as usize;
            let n = (self.output[0].len() - from).min(left.len() - done);
            left[done..done + n].copy_from_slice(&self.output[0][from..from + n]);
            right[done..done + n].copy_from_slice(&self.output[1][from..from + n]);
            done += n;
        }
        Ok(())
    }

    fn go_to(&mut self, chunk: u64, source: &mut impl FnMut(u64, &mut [f32], &mut [f32])) -> Result<()> {
        if self.chunk == Some(chunk) {
            return Ok(());
        }
        let before = chunk.checked_sub(1);
        if self.chunk != before {
            self.fft.reset();
            if let Some(before) = before {
                self.convert(before, source)?;
            }
        }
        self.convert(chunk, source)
    }

    fn convert(&mut self, chunk: u64, source: &mut impl FnMut(u64, &mut [f32], &mut [f32])) -> Result<()> {
        let [left, right] = &mut self.input;
        let (frames_in, frames_out) = (left.len(), self.output[0].len());
        source(chunk * frames_in as u64, left, right);
        let input = SequentialSliceOfVecs::new(&self.input, 2, frames_in).map_err(|e| failed(&e))?;
        let mut output = SequentialSliceOfVecs::new_mut(&mut self.output, 2, frames_out).map_err(|e| failed(&e))?;
        self.fft.process_into_buffer(&input, &mut output, None).map_err(|e| failed(&e))?;
        self.chunk = Some(chunk);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_length_and_preserves_tone() {
        let sine: Vec<f32> = (0..44_100).map(|i| (std::f32::consts::TAU * 441.0 * i as f32 / 44_100.0).sin()).collect();
        let buf = StereoBuffer::from_mono(44_100, sine).unwrap();
        let out = resample(buf, 48_000).unwrap();
        assert_eq!(out.sample_rate(), 48_000);
        assert!((out.frames() as i64 - 48_000).abs() <= 2, "frames {}", out.frames());
        // Zero crossings ≈ 2 × 441 per second.
        let crossings = out.left().windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((crossings as i64 - 441).abs() <= 2, "crossings {crossings}");
    }

    #[test]
    fn same_rate_is_identity() {
        let buf = StereoBuffer::new(48_000, vec![0.1, 0.2], vec![0.3, 0.4]).unwrap();
        assert_eq!(resample(buf.clone(), 48_000).unwrap(), buf);
    }

    #[test]
    fn piece_by_piece_gives_the_samples_of_the_whole() {
        let mut x = 3_u32;
        let mut noise = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        };
        for (rate, target, frames) in
            [(44_100, 48_000, 30_000), (48_000, 44_100, 30_000), (22_050, 48_000, 700), (96_000, 48_000, 1_024)]
        {
            let left: Vec<f32> = (0..frames).map(|_| noise()).collect();
            let right: Vec<f32> = (0..frames).map(|_| noise()).collect();
            let whole = resample(StereoBuffer::new(rate, left.clone(), right.clone()).unwrap(), target).unwrap();
            let mut stream = StreamResampler::new(rate, target).unwrap();
            assert_eq!(stream.output_frames(frames as u64), whole.frames() as u64);
            let source = |at: u64, l: &mut [f32], r: &mut [f32]| {
                for (i, (l, r)) in l.iter_mut().zip(r).enumerate() {
                    *l = left.get(at as usize + i).copied().unwrap_or(0.0);
                    *r = right.get(at as usize + i).copied().unwrap_or(0.0);
                }
            };
            // Forwards in uneven pieces, then jumps back and ahead.
            let n = whole.frames();
            let pieces =
                (0..n).step_by(777).map(|at| (at, 777)).chain([(n / 2, 100), (0, 50), (n - 10, 10), (n / 3, 1)]);
            for (at, len) in pieces {
                let len = len.min(n - at);
                let (mut l, mut r) = (vec![9.0; len], vec![9.0; len]);
                stream.read(at as u64, &mut l, &mut r, source).unwrap();
                assert!(
                    l == whole.left()[at..at + len] && r == whole.right()[at..at + len],
                    "{rate} to {target}, {at}"
                );
            }
        }
    }
}
