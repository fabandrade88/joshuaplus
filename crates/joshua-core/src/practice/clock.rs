//! Where in the song the output is, at any speed.

/// Output frames between two entries. The speed changes only there.
pub(crate) const STEP: usize = 256;

/// The way through the song: which frame of it belongs to an output frame. It
/// is worked out a little ahead of the sound and does not change any more, so
/// everything that follows it (both stretchers, the click, the position on the
/// screen) agrees, also while the speed changes.
#[derive(Debug)]
pub(crate) struct Clock {
    /// Song frame at every [`STEP`]th output frame, by number modulo length.
    marks: Vec<f64>,
    /// Number of the last entry.
    last: i64,
}

impl Clock {
    /// For a sound that has to know the way `reach` output frames ahead.
    pub(crate) fn new(reach: usize) -> Self {
        let marks = (2 * reach / STEP + 8).next_power_of_two();
        Self { marks: vec![0.0; marks], last: 0 }
    }

    pub(crate) fn restart(&mut self) {
        self.marks.fill(0.0);
        self.last = 0;
    }

    fn mark(&self, number: i64) -> f64 {
        self.marks[number.rem_euclid(self.marks.len() as i64) as usize]
    }

    /// Goes on at `speed` until the way is known up to output frame `to`.
    pub(crate) fn extend(&mut self, to: f64, speed: f64) {
        while ((self.last * STEP as i64) as f64) < to {
            let next = self.mark(self.last) + speed * STEP as f64;
            self.last += 1;
            let slot = self.last.rem_euclid(self.marks.len() as i64) as usize;
            self.marks[slot] = next;
        }
    }

    /// The song frame that belongs to output frame `at`.
    pub(crate) fn at(&self, at: f64) -> f64 {
        let step = STEP as f64;
        let number = ((at / step).floor() as i64).min(self.last - 1);
        let (from, to) = (self.mark(number), self.mark(number + 1));
        from + (to - from) * (at / step - number as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_is_exact_for_hours_and_known_parts_never_change() {
        let mut clock = Clock::new(8_000);
        let frames = 48_000 * 3_600;
        let mut at = 0;
        while at < frames {
            clock.extend((at + 8_000) as f64, 0.7);
            at += 512;
        }
        assert!((clock.at(at as f64) - at as f64 * 0.7).abs() < 0.01);
        clock.extend((at + 8_000) as f64, 0.7);
        let known: Vec<f64> = (0..8_000).map(|i| clock.at((at + i) as f64)).collect();
        clock.extend((at + 12_000) as f64, 1.4);
        for (i, before) in known.iter().enumerate() {
            assert_eq!(*before, clock.at((at + i as i32) as f64));
        }
    }
}
