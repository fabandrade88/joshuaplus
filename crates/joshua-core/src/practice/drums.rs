//! Tells whether a recording is of drums. Drums keep their key when the song
//! gets another one; a guitar or a voice that did not follow would be wrong.
//!
//! In a picture of the sound over time and pitch, a note is a line along time
//! and a stroke is a line across the pitches. Every point is compared with its
//! neighbours both ways, which gives the share of the strokes in the energy.
//! The low strings of a bass come close to drums there, but have no cymbals.
//!
//! Tried on the separated instruments of six songs and three recordings: drums
//! have a share of 0.58 or more and the highs are 15 to 22 dB below the whole.
//! Guitars, keys and voices reach 0.46, a bass has its highs 50 dB below.

use rustfft::num_complex::Complex32;

use crate::stft::{Stft, hann, windowed_frame};

const SHARE: f32 = 0.52;
/// Energy of the highs, compared to the whole (-27 dB).
const HIGHS: f32 = 0.002;
const HIGHS_HZ: f32 = 5_400.0;
/// Notes and strokes are told apart between these.
const FROM_HZ: f32 = 280.0;
const TO_HZ: f32 = 11_500.0;

const FFT: usize = 2_048;
const HOP: usize = 512;
/// Places all over the recording that are looked at, and frames in each.
const PLACES: u64 = 10;
const FRAMES: usize = 32;
const LENGTH: usize = FFT + HOP * (FRAMES - 1);
/// Neighbours in time and in pitch, on either side.
const LATER: usize = 4;
const HIGHER: usize = 8;
/// Places this much below the loudest one are pauses (-30 dB).
const PAUSE: f32 = 1e-3;

/// Whether `frames` frames of sound are drums. `read(at, left, right)` gives
/// the sound from frame `at` on.
pub(crate) fn are_drums(rate: u32, frames: u64, mut read: impl FnMut(u64, &mut [f32], &mut [f32])) -> bool {
    let mut looks = Looks::new(rate);
    let (mut left, mut right) = (vec![0.0; LENGTH], vec![0.0; LENGTH]);
    let last = frames.saturating_sub(LENGTH as u64);
    let places = if last == 0 { 1 } else { PLACES };
    let seen: Vec<Seen> = (0..places)
        .map(|k| {
            read(last * k / (PLACES - 1), &mut left, &mut right);
            left.iter_mut().zip(&right).for_each(|(l, r)| *l = 0.5 * (*l + r));
            looks.at(&left)
        })
        .collect();
    let loudest = seen.iter().map(|s| s.energy).fold(0.0, f32::max);
    let heard: Vec<&Seen> = seen.iter().filter(|s| s.energy > loudest * PAUSE).collect();
    let share = heard.iter().map(|s| s.share).sum::<f32>() / heard.len().max(1) as f32;
    let sum = |of: fn(&Seen) -> f32| heard.iter().map(|s| of(s)).sum::<f32>();
    share > SHARE && sum(|s| s.highs) > HIGHS * sum(|s| s.energy)
}

/// One place of a recording.
struct Seen {
    energy: f32,
    highs: f32,
    /// Strokes in the energy.
    share: f32,
}

struct Looks {
    stft: Stft,
    window: Vec<f32>,
    frame: Vec<f32>,
    spectrum: Vec<Complex32>,
    /// Loudness of every bin, frame after frame.
    picture: Vec<Vec<f32>>,
    from: usize,
    to: usize,
    highs: usize,
}

impl Looks {
    fn new(rate: u32) -> Self {
        let stft = Stft::new(FFT);
        let bins = stft.bins();
        let bin = |hz: f32| (hz * FFT as f32 / rate as f32) as usize;
        Self {
            window: hann(FFT),
            frame: vec![0.0; FFT],
            spectrum: vec![Complex32::default(); bins],
            picture: vec![vec![0.0; bins]; FRAMES],
            from: bin(FROM_HZ).max(HIGHER),
            to: bin(TO_HZ).min(bins - 1 - HIGHER),
            highs: bin(HIGHS_HZ),
            stft,
        }
    }

    fn at(&mut self, sound: &[f32]) -> Seen {
        let (mut energy, mut highs) = (0.0, 0.0);
        for (k, row) in self.picture.iter_mut().enumerate() {
            windowed_frame(sound, (k * HOP) as isize, &self.window, &mut self.frame);
            self.stft.forward(&self.frame, &mut self.spectrum);
            for (bin, (loudness, s)) in row.iter_mut().zip(&self.spectrum).enumerate() {
                *loudness = s.norm();
                energy += s.norm_sqr();
                highs += if bin > self.highs { s.norm_sqr() } else { 0.0 };
            }
        }
        let (mut notes, mut strokes) = (0.0, 0.0);
        // Every third bin tells as much as all of them.
        for bin in (self.from..self.to).step_by(3) {
            for k in LATER..FRAMES - LATER {
                let note = middle::<{ 2 * LATER + 1 }>(|i| self.picture[k - LATER + i][bin]);
                let stroke = middle::<{ 2 * HIGHER + 1 }>(|i| self.picture[k][bin - HIGHER + i]);
                notes += note * note;
                strokes += stroke * stroke;
            }
        }
        Seen { energy, highs, share: strokes / (notes + strokes).max(f32::MIN_POSITIVE) }
    }
}

/// Median of `N` values.
fn middle<const N: usize>(value: impl Fn(usize) -> f32) -> f32 {
    let mut values: [f32; N] = std::array::from_fn(value);
    *values.select_nth_unstable_by(N / 2, f32::total_cmp).1
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    const RATE: u32 = 48_000;

    fn noise(i: usize) -> f32 {
        ((i as u32).wrapping_mul(2_654_435_761).rotate_left(13).wrapping_mul(1_597_334_677) >> 8) as f32 / 8_388_608.0
            - 1.0
    }

    /// A kick, a snare and a hi-hat in turn, five strokes a second.
    fn drums(i: usize) -> f32 {
        let (stroke, since) = (i / 9_600, (i % 9_600) as f32 / RATE as f32);
        match stroke % 4 {
            0 => (-since * 20.0).exp() * (since * 380.0).cos() + 0.2 * (-since * 300.0).exp() * noise(i),
            2 => (-since * 25.0).exp() * (0.5 * noise(i) + 0.3 * (since * 1_200.0).cos()),
            _ => 0.3 * (-since * 60.0).exp() * noise(i),
        }
    }

    /// Plucked chords, or a single string.
    fn strings(i: usize, notes: &[f32]) -> f32 {
        let since = (i % 24_000) as f32 / RATE as f32;
        let harmonic = |hz: f32, h: f32| (-since * (1.0 + h)).exp() / h * (since * hz * h * TAU).sin();
        notes.iter().flat_map(|hz| (1..20).map(move |h| harmonic(*hz, h as f32))).sum::<f32>() * 0.2
    }

    fn told(sound: impl Fn(usize) -> f32, frames: u64) -> bool {
        are_drums(RATE, frames, |at, left, right| {
            for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
                let at = at as usize + i;
                *l = if (at as u64) < frames { sound(at) } else { 0.0 };
                *r = *l;
            }
        })
    }

    #[test]
    fn drums_are_told_from_what_plays_notes() {
        assert!(told(drums, 20 * 48_000));
        assert!(told(drums, 3 * 48_000));
        assert!(!told(|i| strings(i, &[110.0, 164.8, 220.0, 277.2]), 20 * 48_000));
        assert!(!told(|i| strings(i, &[41.2]), 20 * 48_000));
        assert!(!told(|_| 0.0, 20 * 48_000) && !told(drums, 0) && !told(drums, 100));
    }
}
