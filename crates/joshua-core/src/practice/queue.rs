//! The order in which the bins of a frame get their phases.

/// Steps of 1.5 dB. The quietest ones that count are 100 dB down.
const LEVELS: u32 = 128;
const NONE: u32 = u32::MAX;

/// Numbers with an energy, the loudest first. Within a step of 1.5 dB any
/// order is as good, and it takes no sorting: this runs for every bin of every
/// frame.
#[derive(Debug)]
pub(crate) struct Queue {
    /// First number of every level, and the one after each number.
    first: [u32; LEVELS as usize],
    next: Vec<u32>,
    /// Levels that have any, one bit each.
    waiting: u128,
    top: u32,
}

impl Queue {
    /// For the numbers below `numbers`, each of them once.
    pub(crate) fn new(numbers: usize) -> Self {
        Self { first: [NONE; LEVELS as usize], next: vec![NONE; numbers], waiting: 0, top: 0 }
    }

    /// Empties it. No energy will be above `loudest`.
    pub(crate) fn restart(&mut self, loudest: f32) {
        self.first = [NONE; LEVELS as usize];
        self.waiting = 0;
        self.top = step(loudest);
    }

    pub(crate) fn push(&mut self, number: usize, energy: f32) {
        let level = (LEVELS - 1).saturating_sub(self.top.saturating_sub(step(energy)));
        self.next[number] = std::mem::replace(&mut self.first[level as usize], number as u32);
        self.waiting |= 1 << level;
    }

    pub(crate) fn pop(&mut self) -> Option<usize> {
        let level = 127u32.checked_sub(self.waiting.leading_zeros())?;
        let number = self.first[level as usize];
        let next = self.next[number as usize];
        self.first[level as usize] = next;
        if next == NONE {
            self.waiting &= !(1 << level);
        }
        Some(number as usize)
    }
}

/// Two steps for every doubling: the exponent of the number and the first bit
/// after it.
fn step(energy: f32) -> u32 {
    energy.max(0.0).to_bits() >> 22
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_comes_first_and_none_is_lost() {
        let energies: Vec<f32> = (0..500).map(|i| ((i * 7_919) % 500) as f32 * 0.01).collect();
        let mut queue = Queue::new(500);
        for _ in 0..2 {
            queue.restart(5.0);
            energies.iter().enumerate().for_each(|(i, e)| queue.push(i, *e));
            let order: Vec<usize> = std::iter::from_fn(|| queue.pop()).collect();
            assert!(order.windows(2).all(|w| energies[w[1]] <= energies[w[0]] * 1.51));
            let mut all = order;
            all.sort_unstable();
            assert!(all.into_iter().eq(0..500));
        }
        assert_eq!(queue.pop(), None);
    }
}
