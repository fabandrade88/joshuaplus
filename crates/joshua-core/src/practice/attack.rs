//! Hears where something is struck.

/// How sudden a sound has to be to count as an attack.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hearing {
    /// Growth of the energy of the fast movements (a stick, a consonant).
    pub bright: f32,
    /// Growth of the whole energy (a kick drum without a click).
    pub full: f32,
}

/// The energy is compared in steps of this many seconds…
const STEP_SECS: f64 = 0.0015;
/// …with the loudest of the steps before. Together they are longer than one
/// swing of a low note.
const PAST: usize = 16;
/// Energy per sample below which nothing counts (about -66 dB).
const SILENCE: f32 = 2.5e-7;
/// A cut lies this much before the sound that was found.
const LEAD_SECS: f64 = 0.0006;

/// Listens to a sound frame by frame.
#[derive(Debug)]
pub(crate) struct Ear {
    hearing: Hearing,
    step: usize,
    lead: i64,
    last: [f32; 2],
    /// Energy of every frame of the current step: bright, full.
    frames: Vec<[f32; 2]>,
    past: [[f32; 2]; PAST],
    at: usize,
}

impl Ear {
    pub(crate) fn new(rate: u32, hearing: Hearing) -> Self {
        let frames = |secs: f64| (secs * f64::from(rate)).round() as usize;
        let step = frames(STEP_SECS).max(8);
        Self {
            hearing,
            step,
            lead: frames(LEAD_SECS) as i64,
            last: [0.0; 2],
            frames: Vec::with_capacity(step),
            past: [[0.0; 2]; PAST],
            at: 0,
        }
    }

    pub(crate) fn restart(&mut self) {
        self.last = [0.0; 2];
        self.frames.clear();
        // Whatever comes first is no attack: the sound is cut there anyway.
        self.past = [[f32::MAX; 2]; PAST];
    }

    /// The sound has to be cut this many frames before the attack.
    pub(crate) fn lead(&self) -> i64 {
        self.lead
    }

    /// Frames that may pass between the cut and [`hears`](Self::hears).
    pub(crate) fn delay(&self) -> i64 {
        self.step as i64 + self.lead + 1
    }

    /// Takes in one frame. After an attack it tells how many frames ago that
    /// was.
    pub(crate) fn hears(&mut self, frame: [f32; 2]) -> Option<i64> {
        let moved = [frame[0] - self.last[0], frame[1] - self.last[1]];
        self.last = frame;
        let energy = |x: [f32; 2]| x[0] * x[0] + x[1] * x[1];
        self.frames.push([energy(moved), energy(frame)]);
        if self.frames.len() < self.step {
            return None;
        }
        let total = |k: usize| self.frames.iter().map(|f| f[k]).sum::<f32>();
        let step = [total(0), total(1)];
        let before = |k: usize| self.past.iter().map(|p| p[k]).fold(0.0, f32::max);
        let floor = SILENCE * self.step as f32;
        let sudden = |k: usize, by: f32| step[k] > by * before(k) + floor;
        let found = if sudden(0, self.hearing.bright) {
            Some(0)
        } else if sudden(1, self.hearing.full) {
            Some(1)
        } else {
            None
        };
        let back = found.map(|k| {
            let loudest = self.frames.iter().map(|f| f[k]).fold(0.0, f32::max);
            let first = self.frames.iter().position(|f| f[k] >= 0.05 * loudest).unwrap_or(0);
            (self.step - first) as i64
        });
        self.past[self.at] = step;
        self.at = (self.at + 1) % PAST;
        self.frames.clear();
        back
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEARING: Hearing = Hearing { bright: 4.0, full: 4.0 };

    /// Frames at which `sound` has attacks.
    fn attacks(sound: impl Iterator<Item = f32>) -> Vec<i64> {
        let mut ear = Ear::new(48_000, HEARING);
        ear.restart();
        sound.enumerate().filter_map(|(i, s)| ear.hears([s, s]).map(|ago| i as i64 + 1 - ago)).collect()
    }

    #[test]
    fn strokes_are_found_at_their_first_frame_and_only_once() {
        let strokes = (0..96_000).map(|i| {
            let since = (i % 12_000) as f32;
            0.5 * (-since / 2_000.0).exp() * (since * 0.7).cos()
        });
        let found = attacks(strokes);
        assert_eq!(found.len(), 7);
        for (k, at) in found.iter().enumerate() {
            assert!((at - (k as i64 + 1) * 12_000).abs() <= 1, "{at}");
        }
    }

    #[test]
    fn what_goes_on_is_no_attack() {
        // The lowest note of a bass, a tone that swells, and very quiet noise.
        assert!(attacks((0..96_000).map(|i| 0.5 * (i as f32 * 0.0054).sin())).is_empty());
        assert!(attacks((0..96_000).map(|i| i as f32 / 96_000.0 * (i as f32 * 0.05).sin())).len() <= 1);
        assert!(attacks((0..96_000).map(|i| 1e-4 * (i as f32 * i as f32).sin())).is_empty());
    }
}
