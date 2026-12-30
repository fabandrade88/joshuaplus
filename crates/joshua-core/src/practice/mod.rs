//! Practising: a song slower or faster, or in another key, while it plays.
//!
//! The mixer plays a song as it is unless something else is asked for; then it
//! mixes ahead into two buses and a [`Practice`] turns them into the output:
//!
//! ```text
//! tracks ─ levels ─┬─ sings along with the key ─ Stretcher ─┬─▶ output
//!                  └─ keeps its own (drums)    ─ Stretcher ─┤
//! beats ──────────────── click, made anew at the new speed ─┘
//! ```
//!
//! A drum does not play in a key, and its attacks want shorter windows than a
//! chord does; more than two buses would only cost battery. The click is never
//! stretched. Both buses and the click follow the same [`Clock`].

mod attack;
mod clock;
mod drums;
mod queue;
mod resample;
mod stretch;

use attack::Hearing;
use clock::Clock;
pub(crate) use clock::STEP;
pub(crate) use drums::are_drums;
use stretch::{Sort, Stretcher};

use crate::metronome::{ClickSounds, ClickTrack, mix_sound};

/// Slowest and fastest speed (1 is the song's own).
pub const SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=1.5;
/// Furthest key in semitones, up and down.
pub const MAX_KEY: i32 = 6;

/// Long windows keep chords and voices smooth.
const TONES: Sort = Sort { window_secs: 0.053, direct_secs: 0.02, hearing: Hearing { bright: 4.0, full: 4.0 } };
/// Drums have more attacks, softer ones too, and little that goes on.
const DRUMS: Sort = Sort { window_secs: 0.0425, direct_secs: 0.03, hearing: Hearing { bright: 3.0, full: 3.0 } };
/// How fast the key moves to a new one.
const GLIDE_SECS: f64 = 0.02;
/// Clicks that can sound at once.
const STROKES: usize = 8;
/// Frames of the crossfade after a jump.
pub(crate) const FADE: usize = 512;
/// Timeline frame of what lies outside the song.
const NOWHERE: i64 = i64::MIN;

/// Index of a bus.
pub(crate) const TONAL: usize = 0;
pub(crate) const STEADY: usize = 1;

/// A click that sounds.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stroke {
    /// Output frame it starts at, counted from the next one to be rendered.
    pub start: i64,
    pub accent: bool,
    /// It belongs to the count-in, which is heard with a muted click too.
    pub counting: bool,
}

/// How far a count-in is.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Counting {
    /// Song frames until the music starts.
    pub left: f64,
    /// Number of the click that comes next.
    pub next: usize,
}

/// Which tracks keep their key, one bit each.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Steady(u32);

impl Steady {
    /// The bus of track `i`.
    pub(crate) fn bus(self, i: usize) -> usize {
        if i < 32 && self.0 >> i & 1 == 1 { STEADY } else { TONAL }
    }
}

/// Everything that is needed to play a song at another speed or in another
/// key. Allocated with the song.
#[derive(Debug)]
pub(crate) struct Practice {
    pub steady: Steady,
    tones: Stretcher,
    drums: Option<Stretcher>,
    clock: Clock,
    /// Key as a factor, on its way to the one that is asked for.
    pitch: f64,
    glide: f64,

    /// Timeline frame of every frame that was fed, by number modulo length.
    places: Vec<i64>,
    /// Frames fed so far.
    fed: i64,
    /// Number of the first frame after the end of the song.
    end: Option<i64>,
    /// Output frames of the song so far.
    played: i64,

    strokes: [Option<Stroke>; STROKES],
    /// Next frame that has to be looked at for a click.
    listened: i64,
    /// What is read from the two stretchers.
    heard: Vec<[f32; 2]>,

    /// What the mixer keeps here, so it is allocated with the song: the two
    /// buses while they are mixed…
    pub mixed: [Vec<[f32; 2]>; 2],
    /// …the timeline frame that is mixed next…
    pub next: i64,
    /// …whether the frames before it are being heard, and whether the disk was
    /// late since…
    pub flowing: bool,
    pub waited: bool,
    pub counting: Counting,
    /// …and what was playing before a jump or a change to or from practising,
    /// with how much of it has faded out.
    pub tail: Vec<f32>,
    pub faded: usize,
}

impl Practice {
    /// For a song at `rate` whose track `i` keeps its key if `steady(i)`.
    pub(crate) fn new(rate: u32, tracks: usize, steady: impl Fn(usize) -> bool) -> Self {
        let steady = Steady((0..tracks.min(32)).filter(|i| steady(*i)).fold(0, |bits, i| bits | 1 << i));
        let tones = Stretcher::new(rate, &TONES);
        let lowest = 2f64.powf(-f64::from(MAX_KEY) / 12.0);
        Self {
            steady,
            drums: (steady.0 != 0).then(|| Stretcher::new(rate, &DRUMS)),
            clock: Clock::new(tones.reach(lowest) as usize + 2 * STEP),
            pitch: 1.0,
            glide: 1.0 / (GLIDE_SECS * f64::from(rate)),
            places: vec![NOWHERE; tones.memory()],
            fed: 0,
            end: None,
            played: 0,
            strokes: [None; STROKES],
            listened: 0,
            heard: vec![[0.0; 2]; STEP],
            mixed: [vec![[0.0; 2]; STEP], vec![[0.0; 2]; STEP]],
            next: 0,
            flowing: false,
            waited: false,
            counting: Counting::default(),
            tail: vec![0.0; 2 * FADE],
            faded: FADE,
            tones,
        }
    }

    /// How far ahead of what is heard the song is read, at most, at its own
    /// speed.
    pub(crate) fn ahead(&self) -> usize {
        self.tones.reach(factor(-MAX_KEY)).ceil() as usize + 2 * STEP
    }

    /// Starts anew at timeline frame `from`.
    pub(crate) fn restart(&mut self, from: i64, key: i32) {
        self.tones.restart();
        if let Some(drums) = &mut self.drums {
            drums.restart();
        }
        self.clock.restart();
        self.pitch = factor(key);
        self.places.fill(NOWHERE);
        self.fed = 0;
        self.end = None;
        self.played = 0;
        self.strokes = [None; STROKES];
        self.listened = 0;
        self.next = from;
        self.flowing = false;
        self.waited = false;
        self.counting = Counting::default();
    }

    /// What is fed next does not follow from what was fed last.
    pub(crate) fn cut(&mut self) {
        self.end = None;
        self.tones.cut();
        if let Some(drums) = &mut self.drums {
            drums.cut();
        }
    }

    /// Takes in the next `n` [mixed](Self::mixed) frames.
    pub(crate) fn feed(&mut self, n: usize) {
        for i in 0..n as i64 {
            self.note(self.next + i);
        }
        self.next += n as i64;
        self.hand_on(n);
    }

    /// Takes in silence after the end of the song.
    pub(crate) fn feed_end(&mut self) {
        self.end.get_or_insert(self.fed);
        self.mixed.iter_mut().for_each(|bus| bus.fill([0.0; 2]));
        for _ in 0..STEP {
            self.note(NOWHERE);
        }
        self.hand_on(STEP);
    }

    fn hand_on(&mut self, n: usize) {
        self.tones.feed(&self.mixed[TONAL][..n]);
        if let Some(drums) = &mut self.drums {
            drums.feed(&self.mixed[STEADY][..n]);
        }
    }

    fn note(&mut self, place: i64) {
        let slot = self.fed.rem_euclid(self.places.len() as i64) as usize;
        self.places[slot] = place;
        self.fed += 1;
    }

    fn place(&self, frame: i64) -> i64 {
        self.places[frame.rem_euclid(self.places.len() as i64) as usize]
    }

    /// Whether the end of the song is about to be heard.
    pub(crate) fn ends(&self) -> bool {
        self.end.is_some()
    }

    /// Timeline frame that is heard next; `None` after the end.
    pub(crate) fn position(&self) -> Option<i64> {
        Some(self.place(self.clock.at(self.played as f64) as i64)).filter(|p| *p != NOWHERE)
    }

    /// How many of the next frames (at most `frames`) can be read at once.
    pub(crate) fn step(&self, frames: usize) -> usize {
        frames.min(STEP - (self.played % STEP as i64) as usize)
    }

    /// Whether more has to be fed before the next `frames` frames can be read.
    pub(crate) fn hungry(&mut self, frames: usize, speed: f32, key: i32) -> bool {
        let pitch = self.pitch.min(factor(key));
        let reach = self.tones.reach(pitch) + frames as f64;
        self.clock.extend(self.played as f64 + reach, f64::from(speed));
        let next = self.next_pitch(frames, key);
        let need = |s: &Stretcher, pitch: [f64; 2]| s.needs(frames, pitch, &self.way(s, pitch[1]));
        let tones = need(&self.tones, [self.pitch, next]);
        let drums = self.drums.as_ref().map_or(i64::MIN, |d| need(d, [1.0; 2]));
        self.fed < tones.max(drums)
    }

    /// The song frame that belongs to a position in the output of a stretcher.
    fn way(&self, stretcher: &Stretcher, pitch: f64) -> impl Fn(f64) -> f64 + use<'_> {
        way(&self.clock, self.played, stretcher.position(), pitch)
    }

    fn next_pitch(&self, frames: usize, key: i32) -> f64 {
        let most = self.glide * frames as f64;
        self.pitch + (factor(key) - self.pitch).clamp(-most, most)
    }

    /// The next `frames` frames of the song, without the click: at most one
    /// [`step`](Self::step), and only when not [`hungry`](Self::hungry). It is
    /// shorter at the end of the song.
    pub(crate) fn read(&mut self, frames: usize, key: i32) -> &[[f32; 2]] {
        let next = self.next_pitch(frames, key);
        let heard = &mut self.heard[..frames];
        let along = way(&self.clock, self.played, self.tones.position(), next);
        self.tones.read(heard, [self.pitch, next], false, &along);
        if let Some(drums) = &mut self.drums {
            let along = way(&self.clock, self.played, drums.position(), 1.0);
            drums.read(heard, [1.0; 2], true, &along);
        }
        self.pitch = next;
        let left = self.end.map_or(frames, |end| {
            let past = |i: &usize| self.clock.at((self.played + *i as i64) as f64) >= end as f64;
            (0..frames).find(past).unwrap_or(frames)
        });
        &self.heard[..left]
    }

    /// Goes on by `frames` frames, those that were [read](Self::read) last,
    /// and starts the clicks that belong to them.
    pub(crate) fn pass(&mut self, frames: usize, click: &ClickTrack) {
        let from = self.clock.at(self.played as f64);
        let slope = (self.clock.at((self.played + frames as i64) as f64) - from) / frames.max(1) as f64;
        // The output frame nearest to the beat.
        let until = (from + (frames as f64 - 0.5) * slope).ceil() as i64;
        while self.listened < until {
            let first = self.listened;
            let place = self.place(first);
            let mut n = 1;
            while first + n < until && self.place(first + n) == place + n {
                n += 1;
            }
            self.listened += n;
            if place == NOWHERE {
                continue;
            }
            // After a jump, a click that would still sound does.
            let jumped = first == 0 || self.place(first - 1) != place - 1;
            let begin = if jumped { place - click.longest() } else { place };
            for (at, accent) in click.between(begin, place + n) {
                let start = ((first + at - place) as f64 - from) / slope;
                self.strike(Stroke { start: start.round() as i64, accent, counting: false });
            }
        }
        self.played += frames as i64;
    }

    pub(crate) fn strike(&mut self, stroke: Stroke) {
        let free = self.strokes.iter().position(Option::is_none);
        // With too many at once the oldest one ends.
        let oldest = || (0..STROKES).min_by_key(|i| self.strokes[*i].map(|s| s.start));
        if let Some(slot) = free.or_else(oldest) {
            self.strokes[slot] = Some(stroke);
        }
    }

    /// Adds the clicks to the frames they were started for, with their levels
    /// in the song and in a count-in.
    pub(crate) fn add_clicks(
        &mut self,
        sounds: &ClickSounds,
        gains: [[f32; 2]; 2],
        left: &mut [f32],
        right: &mut [f32],
    ) {
        for slot in &mut self.strokes {
            let Some(stroke) = slot else { continue };
            let sound = sounds.get(stroke.accent);
            let [l, r] = gains[usize::from(stroke.counting)];
            mix_sound(sound, stroke.start, left, right, l, r);
            stroke.start -= left.len() as i64;
            if stroke.start + sound.len() as i64 <= 0 {
                *slot = None;
            }
        }
    }
}

/// Frequency ratio of `key` semitones.
fn factor(key: i32) -> f64 {
    2f64.powf(f64::from(key) / 12.0)
}

/// The song frame for every position in the output of a stretcher, which is at
/// `position` when `played` frames of the song have been heard.
fn way(clock: &Clock, played: i64, position: f64, pitch: f64) -> impl Fn(f64) -> f64 + use<'_> {
    move |at| clock.at(played as f64 + (at - position) / pitch)
}
