//! Reads a sound between its samples, at a rate that may change all the time.

/// Zero crossings of the kernel on either side of its middle.
const CROSSINGS: usize = 14;
/// Frames the kernel reaches on either side of its middle, at up to six
/// semitones above the original key.
pub(crate) const REACH: usize = 24;
/// Entries of the table between two zero crossings.
const STEPS: usize = 256;

/// A windowed sinc.
#[derive(Debug)]
pub(crate) struct Kernel(Vec<f32>);

impl Kernel {
    pub(crate) fn new() -> Self {
        let last = CROSSINGS * STEPS;
        let value = |i: usize| {
            let x = i as f64 / STEPS as f64 * std::f64::consts::PI;
            let sinc = if i == 0 { 1.0 } else { x.sin() / x };
            let along = i as f64 / last as f64 * std::f64::consts::PI;
            // Blackman window.
            let window = 0.42 + 0.5 * along.cos() + 0.08 * (2.0 * along).cos();
            (sinc * window) as f32
        };
        Self((0..=last).map(value).chain([0.0]).collect())
    }

    fn at(&self, x: f64) -> f32 {
        let x = x.abs() * STEPS as f64;
        let i = x as usize;
        match self.0.get(i..i + 2) {
            Some([a, b]) => a + (b - a) * (x - i as f64) as f32,
            _ => 0.0,
        }
    }

    /// The sound at position `at`. Read faster than it was made (`speed` above
    /// one), it loses the highs that would turn into other notes.
    pub(crate) fn read(&self, at: f64, speed: f64, sample: &impl Fn(i64) -> [f32; 2]) -> [f32; 2] {
        let whole = at.floor();
        let first = whole as i64;
        if speed == 1.0 && at == whole {
            return sample(first);
        }
        let narrow = 1.0 / speed.max(1.0);
        let reach = ((CROSSINGS as f64 / narrow) as i64).min(REACH as i64);
        let mut out = [0.0f32; 2];
        for i in first - reach + 1..=first + reach {
            let weight = self.at((i as f64 - at) * narrow) * narrow as f32;
            let [l, r] = sample(i);
            out[0] += l * weight;
            out[1] += r * weight;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_read_exactly_and_what_would_fold_is_left_out() {
        let kernel = Kernel::new();
        let read = |turn: f64, speed: f64| {
            let tone = |i: i64| [(turn * i as f64).sin() as f32; 2];
            let error = |i: i32| {
                let at = 1_000.0 + f64::from(i) * speed;
                (f64::from(kernel.read(at, speed, &tone)[0]), (turn * at).sin())
            };
            (0..500).map(error).fold((0.0, 0.0f64), |(error, loudest), (read, exact): (f64, f64)| {
                (f64::max(error, (read - exact).abs()), loudest.max(read.abs()))
            })
        };
        for speed in [0.71, 0.9, 1.0001, 1.2, 1.41] {
            assert!(read(0.4, speed).0 < 1e-3, "{speed}: {:?}", read(0.4, speed));
        }
        // Higher than half the rate once it is read this much faster.
        assert!(read(2.9, 1.41).1 < 2e-3, "{:?}", read(2.9, 1.41));
    }
}
