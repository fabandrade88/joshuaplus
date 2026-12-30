//! Plays sound slower or faster without changing its key, and in another key
//! without changing its speed, while it runs.
//!
//! The sound is cut into overlapping frames that are laid out again with
//! another spacing (a *phase vocoder*). What makes that sound metallic is that
//! the parts of a frame no longer fit together, so every frame gets new phases
//! by *phase gradient heap integration* (Průša & Holighaus, "Phase vocoder done
//! right", 2017): from the loudest bin outwards, along time where a tone goes
//! on and along frequency where a sound begins, both sides of the stereo image
//! turned alike. Another key is the same with a resampler behind it.
//!
//! An attack cannot be stretched: it is over in a few milliseconds, and a frame
//! ten times as long would spread it. So the sound is also cut in front of
//! every attack. The first moments after a cut are the original, sample by
//! sample; what follows is stretched a little more, so that the next attack
//! comes in time. Frames on one side of a cut hear nothing of the other side.
//!
//! All buffers are allocated when a [`Stretcher`] is built.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::attack::{Ear, Hearing};
use super::resample::{Kernel, REACH};

/// Frames per window: four of them overlap everywhere.
const OVERLAP: usize = 4;
/// Quieter bins than this (compared to the loudest one) follow their own
/// frequency: they are too weak to carry phases on to their neighbours.
const FAINT: f32 = 1e-5;
/// Cuts the stretcher can know of at once. There is never more than one per
/// [`Ear`] pause in a window.
const CUTS: usize = 32;

/// What a stretcher is made for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sort {
    /// Length of a window.
    pub window_secs: f64,
    /// How long the original is played after an attack.
    pub direct_secs: f64,
    pub hearing: Hearing,
}

/// The sound before and after a cut has nothing to do with each other.
#[derive(Debug, Clone, Copy)]
struct Cut {
    /// First frame of the song after it.
    from: i64,
    /// Frames from there to the attack.
    lead: i64,
    /// Where that frame is laid down. Known once the output comes near it.
    at: Option<i64>,
}

/// A bin that can hand its phase on. The loudest one goes first.
#[derive(Debug, Clone, Copy)]
struct Known {
    loudness: f32,
    bin: usize,
    /// It is from the frame before, not from this one.
    before: bool,
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Known {}
impl PartialOrd for Known {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Known {
    fn cmp(&self, other: &Self) -> Ordering {
        self.loudness.total_cmp(&other.loudness)
    }
}

/// What the phases of a frame are worked out from, bin by bin.
#[derive(Debug, Clone)]
struct Measured {
    loudness: Vec<f32>,
    phase: Vec<f32>,
    /// Frequency of what is in the bin (radians per frame).
    pitch: Vec<f32>,
    /// Where in the window it sounds (frames from its middle).
    place: Vec<f32>,
    /// The phase it gets.
    laid: Vec<f32>,
}

impl Measured {
    fn new(bins: usize) -> Self {
        let zero = vec![0.0; bins];
        Self { loudness: zero.clone(), phase: zero.clone(), pitch: zero.clone(), place: zero.clone(), laid: zero }
    }
}

/// See the [module](self).
pub(crate) struct Stretcher {
    window: usize,
    hop: usize,
    direct: f64,
    /// Length of the attack itself: later frames keep off it.
    attack: i64,
    /// Length of the crossfade at a cut.
    fade: i64,

    hann: Vec<f32>,
    /// Slope of the window, and the window times its frame number: with them
    /// the transform tells the frequency and the place of what is in a bin.
    slope: Vec<f32>,
    ramp: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex32>,
    /// Transforms of the frame with the three windows, left side in the real
    /// and right side in the imaginary part.
    sound: Vec<Complex32>,
    sloped: Vec<Complex32>,
    ramped: Vec<Complex32>,
    now: Measured,
    before: Measured,
    done: Vec<bool>,
    known: BinaryHeap<Known>,
    /// Running sum of the energy over the bins, and the levels made of it.
    summed: Vec<f64>,
    levels: Vec<f32>,

    /// The song, by frame number modulo the length.
    song: Vec<[f32; 2]>,
    fed: i64,
    ear: Ear,
    cuts: VecDeque<Cut>,

    /// Overlapping frames being added up, with their weights, and the finished
    /// sound. All by output frame number modulo the length.
    sum: Vec<([f32; 2], f32)>,
    ready: Vec<[f32; 2]>,
    /// Middle of the next frame.
    middle: i64,
    /// Where in the song the last frame was taken from.
    taken: f64,
    /// How far the frames are ahead of the song after an attack, and how much
    /// of that every frame gives back.
    ahead: f64,
    give_back: f64,

    kernel: Kernel,
    /// Next output position to be read. Between two frames after a change of
    /// key.
    read: f64,
}

impl std::fmt::Debug for Stretcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stretcher").field("window", &self.window).field("fed", &self.fed).finish_non_exhaustive()
    }
}

impl Stretcher {
    pub(crate) fn new(rate: u32, sort: &Sort) -> Self {
        let rate_f = f64::from(rate);
        let frames = |secs: f64| (secs * rate_f).round() as usize;
        // A length the transform is fast at.
        let quarter = frames(sort.window_secs).div_ceil(256) * (256 / OVERLAP);
        let window = quarter * OVERLAP;
        let mut planner = FftPlanner::new();
        let (fft, inverse) = (planner.plan_fft_forward(window), planner.plan_fft_inverse(window));
        let scratch = fft.get_inplace_scratch_len().max(inverse.get_inplace_scratch_len());
        let bins = window / 2 + 1;
        let from_middle = |i: usize| i as f32 - (window / 2) as f32;
        let turn = |i: usize| TAU * from_middle(i) / window as f32;
        let hann: Vec<f32> = (0..window).map(|i| 0.5 + 0.5 * turn(i).cos()).collect();
        let space = vec![Complex32::default(); window];
        let ring = (window * 4).next_power_of_two();
        Self {
            window,
            hop: window / OVERLAP,
            direct: sort.direct_secs * rate_f,
            attack: frames(0.0075) as i64,
            fade: frames(0.0015).max(1) as i64,
            slope: (0..window).map(|i| -PI / window as f32 * turn(i).sin()).collect(),
            ramp: (0..window).map(|i| from_middle(i) * hann[i]).collect(),
            hann,
            fft,
            inverse,
            scratch: vec![Complex32::default(); scratch],
            sound: space.clone(),
            sloped: space.clone(),
            ramped: space,
            now: Measured::new(bins),
            before: Measured::new(bins),
            done: vec![false; bins],
            known: BinaryHeap::with_capacity(2 * bins),
            summed: vec![0.0; bins + 1],
            levels: vec![0.0; bins],
            song: vec![[0.0; 2]; ring],
            fed: 0,
            ear: Ear::new(rate, sort.hearing),
            cuts: VecDeque::with_capacity(CUTS),
            sum: vec![([0.0; 2], 0.0); ring],
            ready: vec![[0.0; 2]; ring],
            middle: 0,
            taken: 0.0,
            ahead: 0.0,
            give_back: 0.0,
            kernel: Kernel::new(),
            read: 0.0,
        }
    }

    /// How many output frames ahead the way through the song has to be known,
    /// at the lowest key.
    pub(crate) fn reach(&self, pitch: f64) -> f64 {
        (self.window + self.hop + REACH) as f64 / pitch.min(1.0)
    }

    /// Frames of the song that have to be kept for [`feed`](Self::feed).
    pub(crate) fn memory(&self) -> usize {
        self.song.len()
    }

    /// Starts anew. The next frame fed is frame 0, and it is read next.
    pub(crate) fn restart(&mut self) {
        self.song.fill([0.0; 2]);
        self.sum.fill(([0.0; 2], 0.0));
        self.ready.fill([0.0; 2]);
        self.fed = 0;
        self.ear.restart();
        self.cuts.clear();
        self.cuts.push_back(Cut { from: 0, lead: 0, at: Some(0) });
        self.middle = 0;
        self.taken = 0.0;
        self.ahead = 0.0;
        self.give_back = 0.0;
        self.read = 0.0;
    }

    /// The song goes on somewhere else from the next frame on.
    pub(crate) fn cut(&mut self) {
        self.ear.restart();
        self.add_cut(self.fed, 0);
    }

    fn add_cut(&mut self, from: i64, lead: i64) {
        let after_last = self.cuts.back().is_none_or(|c| from > c.from);
        if after_last && self.cuts.len() < CUTS {
            self.cuts.push_back(Cut { from, lead, at: None });
        }
    }

    /// Takes in the next frames of the song.
    pub(crate) fn feed(&mut self, frames: &[[f32; 2]]) {
        for frame in frames {
            let slot = self.fed.rem_euclid(self.song.len() as i64) as usize;
            self.song[slot] = *frame;
            self.fed += 1;
            if let Some(ago) = self.ear.hears(*frame) {
                self.add_cut(self.fed - ago - self.ear.lead(), self.ear.lead());
            }
        }
    }

    /// How many frames of the song have to be fed before `frames` more frames
    /// can be [read](Self::read) while the key moves from one factor to the
    /// other. `way(w)` is where in the song output position `w` belongs.
    pub(crate) fn needs(&self, frames: usize, pitch: [f64; 2], way: &impl Fn(f64) -> f64) -> i64 {
        let last = self.last_middle(frames, pitch);
        if last < self.middle {
            return i64::MIN;
        }
        // At a low speed the frames run ahead after an attack.
        let last = last as f64;
        let ahead = (self.direct - (way(last) - way(last - self.direct))).max(self.ahead).max(0.0);
        (way(last) + ahead).ceil() as i64 + (self.window / 2) as i64 + self.ear.delay()
    }

    /// Middle of the last frame that sounds within the next `frames` frames.
    fn last_middle(&self, frames: usize, pitch: [f64; 2]) -> i64 {
        let end = self.read + frames as f64 * pitch[0].max(pitch[1]) + REACH as f64;
        let hop = self.hop as i64;
        (end.ceil() as i64 + (self.window / 2) as i64).div_euclid(hop) * hop
    }

    /// Fills `out` with the next frames, or adds them to it.
    pub(crate) fn read(&mut self, out: &mut [[f32; 2]], pitch: [f64; 2], add: bool, way: &impl Fn(f64) -> f64) {
        let last = self.last_middle(out.len(), pitch);
        while self.middle <= last {
            self.lay_frame(pitch[1], way);
        }
        let ready = &self.ready;
        let len = ready.len() as i64;
        let sample = |w: i64| ready[w.rem_euclid(len) as usize];
        let step = (pitch[1] - pitch[0]) / out.len().max(1) as f64;
        for (i, frame) in out.iter_mut().enumerate() {
            let pitch = pitch[0] + step * i as f64;
            let [l, r] = self.kernel.read(self.read, pitch, &sample);
            *frame = if add { [frame[0] + l, frame[1] + r] } else { [l, r] };
            self.read += pitch;
        }
    }

    /// Position of the output that is read next.
    pub(crate) fn position(&self) -> f64 {
        self.read
    }

    /// Adds one frame to the output.
    fn lay_frame(&mut self, pitch: f64, way: &impl Fn(f64) -> f64) {
        let begins = self.pass_cuts(way);
        let (Some(cut), next) = (self.cuts.front().copied(), self.cuts.get(1).copied()) else { return };
        let since = (self.middle - cut.at.unwrap_or(self.middle)) as f64;
        let here = way(self.middle as f64);
        // The direct part always has one frame, for its phases to go on from.
        let direct = begins || since < self.direct;
        let from = if direct {
            let from = cut.from as f64 + since;
            self.ahead = from - here;
            self.give_back = self.ahead / (3.0 * self.direct / self.hop as f64).max(1.0);
            from
        } else {
            let left = self.ahead - self.give_back;
            self.ahead = if left * self.ahead > 0.0 { left } else { 0.0 };
            here + self.ahead
        };
        let from = next.map_or(from, |n| from.min(n.from as f64));
        let silent = !self.take_frame(from.round() as i64, cut.from, next.map(|n| n.from), direct);
        if silent {
            // A muted instrument costs nothing.
            self.now.loudness.fill(0.0);
            self.now.laid.fill(0.0);
        } else {
            self.measure();
            if direct {
                self.now.laid.copy_from_slice(&self.now.phase);
            } else {
                let stretched = self.hop as f64 / (from - self.taken).max(1.0);
                self.lay_phases(stretched.min(16.0) as f32);
            }
            if (pitch - 1.0).abs() > 1e-6 {
                self.keep_timbre(pitch as f32);
            }
            self.turn();
        }
        self.add_frame(cut.at.unwrap_or(0), next.and_then(|n| n.at), direct);
        self.taken = from;
        std::mem::swap(&mut self.now, &mut self.before);
        self.finish_to(self.middle + self.hop as i64 - (self.window / 2) as i64);
        self.middle += self.hop as i64;
    }

    /// Finds out where the next cuts are in the output and goes on to the last
    /// one the frame is behind. Tells whether that is a new one.
    fn pass_cuts(&mut self, way: &impl Fn(f64) -> f64) -> bool {
        let reach = self.middle + (self.window / 2) as i64 + 2 * self.fade;
        for cut in self.cuts.iter_mut().filter(|c| c.at.is_none()) {
            if way(reach as f64) < (cut.from + cut.lead) as f64 {
                break;
            }
            // The attack is what has to be in time.
            cut.at = Some(arrival(way, cut.from + cut.lead, self.middle - self.hop as i64, reach) - cut.lead);
        }
        let mut new = false;
        while self.cuts.get(1).and_then(|c| c.at).is_some_and(|at| at <= self.middle) {
            self.cuts.pop_front();
            new = true;
        }
        new
    }

    /// Copies the frame around `middle` with the three windows. What lies
    /// beyond a cut is replaced by the mirror image of this side: silence there
    /// would sound like a stop. Tells whether there is any sound.
    fn take_frame(&mut self, middle: i64, cut: i64, next: Option<i64>, direct: bool) -> bool {
        let (len, half) = (self.song.len() as i64, (self.window / 2) as i64);
        let first = if direct { i64::MIN } else { cut + self.attack };
        let end = next.map_or(i64::MAX, |n| n - self.fade);
        let mut sounds = false;
        for i in 0..self.window {
            let mut at = middle + i as i64 - half;
            if at >= end {
                at = 2 * end - 1 - at;
            }
            if at < first {
                at = 2 * first - at;
            }
            let inside = at < end.min(self.fed) && at > self.fed - len;
            let [l, r] = if inside { self.song[at.rem_euclid(len) as usize] } else { [0.0; 2] };
            sounds |= l != 0.0 || r != 0.0;
            let sample = Complex32::new(l, r);
            // The middle of the window at 0, so phases are those of the middle.
            let to = (i + self.window / 2) % self.window;
            self.sound[to] = sample * self.hann[i];
            self.sloped[to] = sample * self.slope[i];
            self.ramped[to] = sample * self.ramp[i];
        }
        if sounds {
            for frame in [&mut self.sound, &mut self.sloped, &mut self.ramped] {
                self.fft.process_with_scratch(frame, &mut self.scratch);
            }
        }
        sounds
    }

    /// Loudness, phase, frequency and place of what is in every bin.
    fn measure(&mut self) {
        let (n, half) = (self.window, self.window as f32 / 2.0);
        for bin in 0..=n / 2 {
            let [left, right] = sides(&self.sound, bin);
            let energy = left.norm_sqr() + right.norm_sqr();
            // Both sides together stand for the bin, or the louder one where
            // they cancel each other out.
            let both = left + right;
            let (l, r) = if both.norm_sqr() > 0.5 * energy {
                (1.0, 1.0)
            } else if left.norm_sqr() >= right.norm_sqr() {
                (1.0, 0.0)
            } else {
                (0.0, 1.0)
            };
            let of = |frame: &[Complex32]| {
                let [left, right] = sides(frame, bin);
                left * l + right * r
            };
            let sound = of(&self.sound);
            let power = sound.norm_sqr().max(1e-24);
            self.now.loudness[bin] = energy.sqrt();
            self.now.phase[bin] = sound.arg();
            let pitch = TAU * bin as f32 / n as f32 - (of(&self.sloped) * sound.conj()).im / power;
            self.now.pitch[bin] = pitch.clamp(0.0, PI);
            self.now.place[bin] = ((of(&self.ramped) * sound.conj()).re / power).clamp(-half, half);
        }
    }

    /// Works out the phases of a frame that is laid down `hop` after the last
    /// one, with its content spread by the factor `stretched`.
    fn lay_phases(&mut self, stretched: f32) {
        let hop = self.hop as f32;
        let (now, before) = (&mut self.now, &self.before);
        let loudest = now.loudness.iter().chain(&before.loudness).fold(0.0f32, |a, b| a.max(*b));
        self.known.clear();
        for bin in 0..now.loudness.len() {
            let faint = now.loudness[bin] <= loudest * FAINT;
            self.done[bin] = faint;
            if faint {
                now.laid[bin] = before.laid[bin] + hop * now.pitch[bin];
            } else {
                self.known.push(Known { loudness: before.loudness[bin], bin, before: true });
            }
        }
        let spread = TAU / self.window as f32 * (stretched - 1.0);
        while let Some(Known { bin, before: old, .. }) = self.known.pop() {
            if old {
                if !self.done[bin] {
                    now.laid[bin] = before.laid[bin] + hop * 0.5 * (before.pitch[bin] + now.pitch[bin]);
                    self.done[bin] = true;
                    self.known.push(Known { loudness: now.loudness[bin], bin, before: false });
                }
                continue;
            }
            for (to, up) in [(bin.wrapping_sub(1), -1.0), (bin + 1, 1.0)] {
                if self.done.get(to) == Some(&false) {
                    let place = 0.5 * (now.place[bin] + now.place[to]);
                    now.laid[to] = now.laid[bin] + (now.phase[to] - now.phase[bin]) - up * spread * place;
                    self.done[to] = true;
                    self.known.push(Known { loudness: now.loudness[to], bin: to, before: false });
                }
            }
        }
        // Large numbers would lose their decimals.
        for phase in &mut now.laid {
            *phase -= (*phase / TAU).round() * TAU;
        }
    }

    /// In another key a voice stays the same voice: the resampler moves its
    /// timbre with the notes, so the timbre is moved back beforehand. The
    /// loudness of the frame does not change.
    fn keep_timbre(&mut self, pitch: f32) {
        let bins = self.now.loudness.len();
        let mut sum = 0.0f64;
        for (energy, loudness) in self.summed.iter_mut().zip(&self.now.loudness) {
            *energy = sum;
            sum += f64::from(loudness * loudness);
        }
        self.summed[bins] = sum;
        // Averages wide enough to see no single harmonics.
        let narrow = self.window as f32 * 0.0045;
        let floor = sum / bins as f64 * 1e-7 + 1e-20;
        for (i, level) in self.levels.iter_mut().enumerate() {
            let wide = narrow.max(i as f32 * 0.12) as usize;
            let (from, to) = (i.saturating_sub(wide), (i + wide + 1).min(bins));
            *level = ((self.summed[to] - self.summed[from]) / (to - from) as f64 + floor) as f32;
        }
        let gain = |bin: usize| {
            let there = ((bin as f32 * pitch) as usize).min(bins - 1);
            (self.levels[there] / self.levels[bin]).sqrt().clamp(0.1, 4.0)
        };
        let after: f32 = self.now.loudness.iter().enumerate().map(|(i, l)| (l * gain(i)).powi(2)).sum();
        let even = if after > 0.0 { (sum as f32 / after).sqrt() } else { 1.0 };
        for bin in 0..bins {
            let gain = gain(bin) * even;
            self.sound[bin] *= gain;
            if bin > 0 && 2 * bin < self.window {
                self.sound[self.window - bin] *= gain;
            }
        }
    }

    /// Gives every bin its new phase, the same turn left and right, and goes
    /// back to sound.
    fn turn(&mut self) {
        let n = self.window;
        for bin in 0..=n / 2 {
            let turn = Complex32::from_polar(1.0, self.now.laid[bin] - self.now.phase[bin]);
            let [left, right] = sides(&self.sound, bin).map(|side| side * turn);
            let i = Complex32::new(0.0, 1.0);
            self.sound[bin] = left + i * right;
            if bin > 0 && 2 * bin < n {
                self.sound[n - bin] = left.conj() + i * right.conj();
            }
        }
        self.inverse.process_with_scratch(&mut self.sound, &mut self.scratch);
    }

    /// Adds the frame to the output between its two cuts.
    fn add_frame(&mut self, cut: i64, next: Option<i64>, direct: bool) {
        let (n, len) = (self.window, self.sum.len() as i64);
        let from = if direct { cut } else { cut + self.attack };
        let fade = self.fade as f32;
        let scale = 1.0 / n as f32;
        for i in 0..n {
            let at = self.middle + i as i64 - (n / 2) as i64;
            let rise = ((at - from) as f32 / fade + 1.0).clamp(0.0, 1.0);
            let fall = next.map_or(1.0, |next| ((next - at) as f32 / fade).clamp(0.0, 1.0));
            let weight = self.hann[i] * rise * fall;
            if weight > 0.0 {
                let sample = self.sound[(i + n / 2) % n] * (scale * weight);
                let (sum, weights) = &mut self.sum[at.rem_euclid(len) as usize];
                sum[0] += sample.re;
                sum[1] += sample.im;
                *weights += self.hann[i] * weight;
            }
        }
    }

    /// No later frame reaches the output before `end`.
    fn finish_to(&mut self, end: i64) {
        let len = self.sum.len() as i64;
        for at in end - self.hop as i64..end {
            let slot = at.rem_euclid(len) as usize;
            let (sum, weights) = std::mem::take(&mut self.sum[slot]);
            self.ready[slot] = if weights > 1e-6 { sum.map(|s| s / weights) } else { [0.0; 2] };
        }
    }
}

/// Both sides of a transform that carries them in its real and imaginary part.
fn sides(frame: &[Complex32], bin: usize) -> [Complex32; 2] {
    let (a, b) = (frame[bin], frame[(frame.len() - bin) % frame.len()].conj());
    [(a + b) * 0.5, (a - b) * Complex32::new(0.0, -0.5)]
}

/// The output frame at which `way` reaches frame `to` of the song.
fn arrival(way: &impl Fn(f64) -> f64, to: i64, from: i64, until: i64) -> i64 {
    let (mut low, mut high) = (from as f64, until as f64);
    while high - low > 0.01 {
        let middle = 0.5 * (low + high);
        if way(middle) < to as f64 {
            low = middle;
        } else {
            high = middle;
        }
    }
    high.round() as i64
}
