//! Plays a song from disk, for devices without the memory to hold it: six
//! instruments of a 4-minute song take 550 MB decoded, and about 15 MB here.
//!
//! One thread (the *reader*) decodes all the tracks of a song into *pages*. A
//! page holds the same stretch of the timeline of every track, at the output
//! rate, so the tracks cannot drift apart: a page is there for all of them or
//! for none, and then the whole timeline waits.
//!
//! The reader and the audio thread share no samples. A page belongs to one
//! of them at a time and changes hands through wait-free rings:
//!
//! ```text
//! reader ── page for slot n ──▶ audio thread (Stream::receive)
//!        ◀── page it replaces ──
//! ```
//!
//! The audio thread publishes where the playhead is and which region loops
//! ([`Needs`]). The reader works out which pages come next, loop included,
//! reads the first one that is missing and gives up one that is not needed:
//! seeks and loops need no messages, and a page already read is never read
//! again while it can be of use. The reader looks every few milliseconds,
//! because waking it from the audio thread would be a system call there.
//!
//! An offline render uses the same pages, but waits for them ([`Stream::wait`]).

mod source;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::error::{CoreError, Result};
use crate::practice::are_drums;
use crate::resample::StreamResampler;
use crate::security::Limits;
use source::Source;

/// Frames in a page: 85 ms at 48 kHz. What a seek has to read before the
/// sound returns.
const PAGE: usize = 4_096;
/// What has to be here before the sound starts, or starts again: a seek to
/// the last frames of a page would stop once more right after them.
const HEAD_START: usize = PAGE / 2;
/// Pages kept ready ahead of the playhead: about 4 s.
const AHEAD: usize = 48;
/// Pages kept ready after the end of a loop, for when it is switched off.
const PAST_LOOP: u64 = 2;
/// Pages the audio thread holds. The ones that are not ahead of the playhead
/// were just played: the start of a loop set while playing is often there.
const SLOTS: usize = 64;
/// All pages: one more is being read while another one is on its way back.
const PAGES: usize = SLOTS + 2;
/// How often the reader looks for something to do.
const IDLE: Duration = Duration::from_millis(5);

/// A track to be read from disk: an instrument, a whole song or a recording.
pub struct StreamTrack {
    /// `None` is a silent track.
    source: Option<Source>,
    resampler: Option<StreamResampler>,
    /// Where it starts on the timeline, what is left out of its beginning,
    /// and its length (output frames).
    start: u64,
    skip: u64,
    frames: u64,
}

impl std::fmt::Debug for StreamTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamTrack").field("start", &self.start).field("frames", &self.frames).finish_non_exhaustive()
    }
}

impl StreamTrack {
    /// Opens `path`, to be played at `target_rate`. `expected_secs` is the
    /// length found when the file was decoded before, if it was: formats
    /// that do not tell their exact length would have to be read whole.
    ///
    /// # Errors
    /// As [`crate::decode::decode_file`]. Damage further inside the file is
    /// found while it plays: it is logged, and the track is silent there.
    pub fn open(path: &Path, limits: &Limits, target_rate: u32, expected_secs: Option<f64>) -> Result<Self> {
        Self::new(Source::open_file(path, limits, expected_secs)?, target_rate)
    }

    /// Reads from something else than a file on disk.
    #[cfg(test)]
    pub(crate) fn from_media(
        media: &dyn Fn() -> Box<dyn symphonia::core::io::MediaSource>,
        extension: &str,
        target_rate: u32,
    ) -> Result<Self> {
        let source = Source::open(&|| Ok(media()), "test", Some(extension), &Limits::default(), None)?;
        Self::new(source, target_rate)
    }

    fn new(source: Source, target_rate: u32) -> Result<Self> {
        let (rate, frames) = (source.rate(), source.frames());
        let resampler = if rate == target_rate { None } else { Some(StreamResampler::new(rate, target_rate)?) };
        let frames = resampler.as_ref().map_or(frames, |r| r.output_frames(frames));
        Ok(Self { source: Some(source), resampler, start: 0, skip: 0, frames })
    }

    /// Stands for a track that cannot be opened, so the others keep their
    /// channels.
    #[must_use]
    pub fn silent() -> Self {
        Self { source: None, resampler: None, start: 0, skip: 0, frames: 0 }
    }

    /// Length in output frames.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Puts the track `start` frames into the song and cuts it at frame `end`.
    /// One that starts before the song loses its beginning.
    #[must_use]
    pub fn placed(mut self, start: i64, end: u64) -> Self {
        self.start = u64::try_from(start).unwrap_or(0).min(end);
        self.skip = if start < 0 { start.unsigned_abs().min(self.frames) } else { 0 };
        self.frames = (self.frames - self.skip).min(end - self.start);
        self
    }

    /// Whether it is a recording of drums, worked out from a few places in it
    /// (a few hundredths of a second).
    #[must_use]
    pub fn are_drums(&mut self, rate: u32) -> bool {
        let start = self.start;
        self.source.is_some() && are_drums(rate, self.frames, |at, left, right| self.read(start + at, left, right))
    }

    /// Fills `left` and `right` with the timeline from frame `at` on.
    fn read(&mut self, at: u64, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        let from = at.max(self.start);
        let to = (at + left.len() as u64).min(self.start + self.frames);
        let Some(source) = self.source.as_mut().filter(|_| from < to) else { return };
        #[allow(clippy::cast_possible_truncation)] // both are inside a page
        let part = (from - at) as usize..(to - at) as usize;
        let (left, right) = (&mut left[part.clone()], &mut right[part]);
        let from = from - self.start + self.skip;
        let read = match &mut self.resampler {
            None => {
                source.read(from, left, right);
                Ok(())
            }
            Some(resampler) => resampler.read(from, left, right, |at, l, r| source.read(at, l, r)),
        };
        if let Err(e) = read {
            log::error!("a track is silent for a moment: {e}");
        }
    }
}

/// The same stretch of the timeline of every track.
#[derive(Debug)]
pub(crate) struct Page {
    /// It starts at frame `number * PAGE`.
    number: u64,
    /// For each track, `PAGE` samples of the left side and `PAGE` of the right.
    samples: Box<[f32]>,
}

impl Page {
    /// Both sides of track `i`, from frame `from` of the page on.
    pub(crate) fn track(&self, i: usize, from: usize) -> (&[f32], &[f32]) {
        let both = self.samples.get(i * 2 * PAGE..(i + 1) * 2 * PAGE).unwrap_or_default();
        let (left, right) = both.split_at(both.len() / 2);
        (left.get(from..).unwrap_or_default(), right.get(from..).unwrap_or_default())
    }
}

/// What the reader has to know, written by the audio thread.
#[derive(Debug)]
struct Needs {
    position: AtomicI64,
    /// The region that loops; none when they are equal.
    loop_start: AtomicI64,
    loop_end: AtomicI64,
    stop: AtomicBool,
}

type Sent = (usize, Page);

/// The audio side of a song read from disk.
pub struct Stream {
    slots: Vec<Option<Page>>,
    arriving: rtrb::Consumer<Sent>,
    leaving: rtrb::Producer<Page>,
    needs: Arc<Needs>,
    tracks: usize,
    length: u64,
    /// An offline render: pages arrive in [`wait`](Self::wait) only.
    offline: bool,
    reader: Option<JoinHandle<()>>,
    /// See [`keep`](Self::keep).
    #[cfg(test)]
    kept: Vec<Page>,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream").field("tracks", &self.tracks).field("length", &self.length).finish_non_exhaustive()
    }
}

impl Stream {
    /// Starts reading `tracks`, from the beginning of a song of `length`
    /// output frames.
    ///
    /// # Errors
    /// If the thread cannot be started.
    pub fn start(tracks: Vec<StreamTrack>, length: u64) -> Result<Self> {
        let (sender, arriving) = rtrb::RingBuffer::new(PAGES);
        let (leaving, returned) = rtrb::RingBuffer::new(PAGES);
        let needs = Arc::new(Needs {
            position: AtomicI64::new(0),
            loop_start: AtomicI64::new(0),
            loop_end: AtomicI64::new(0),
            stop: AtomicBool::new(false),
        });
        let count = tracks.len();
        let reader = Reader {
            tracks,
            length,
            needs: Arc::clone(&needs),
            sender,
            returned,
            spare: Vec::new(),
            made: 0,
            held: vec![None; SLOTS],
            sent: 0,
            wanted: Vec::with_capacity(AHEAD),
        };
        let reader = std::thread::Builder::new().name("joshua-reader".into()).spawn(move || reader.run())?;
        Ok(Self {
            slots: std::iter::repeat_with(|| None).take(SLOTS).collect(),
            arriving,
            leaving,
            needs,
            tracks: count,
            length,
            offline: false,
            reader: Some(reader),
            #[cfg(test)]
            kept: Vec::new(),
        })
    }

    pub(crate) fn tracks(&self) -> usize {
        self.tracks
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    /// Takes in the pages that have arrived. Real-time safe: every page that
    /// is replaced goes back to the reader, whose ring has room for them all.
    pub(crate) fn receive(&mut self) {
        if !self.offline {
            self.take_pages();
        }
    }

    fn take_pages(&mut self) {
        while let Ok((slot, page)) = self.arriving.pop() {
            if let Some(old) = self.slots.get_mut(slot).and_then(|s| s.replace(page)) {
                let _ = self.leaving.push(old);
            }
        }
    }

    /// Tells the reader where the playhead is and what loops.
    pub(crate) fn follow(&self, position: i64, region: Option<(i64, i64)>) {
        let (start, end) = region.unwrap_or_default();
        self.needs.position.store(position, Ordering::Relaxed);
        self.needs.loop_start.store(start, Ordering::Relaxed);
        self.needs.loop_end.store(end, Ordering::Relaxed);
    }

    /// The page that holds frame `position`, where it is inside the page, and
    /// the frames left in it from there. `None` while it has not arrived.
    pub(crate) fn page(&self, position: u64) -> Option<(&Page, usize, usize)> {
        let number = position / PAGE as u64;
        let here = self.slots.iter().flatten();
        #[cfg(test)]
        let here = here.chain(&self.kept);
        let page = here.into_iter().find(|p| p.number == number)?;
        #[allow(clippy::cast_possible_truncation)] // less than a page
        let from = (position % PAGE as u64) as usize;
        Some((page, from, PAGE - from))
    }

    /// Whether the song can start to play at `position`, with `region` as its
    /// loop.
    pub(crate) fn ready(&self, position: u64, region: Option<(u64, u64)>) -> bool {
        let region = region.filter(|(_, end)| position < *end);
        let end = region.map_or(self.length, |(_, end)| end);
        let (mut at, mut left) = (position, HEAD_START as u64);
        // A few times around a very short loop are enough.
        for _ in 0..4 {
            if at >= end {
                let Some((start, _)) = region else { return true };
                at = start;
            }
            let Some((_, _, in_page)) = self.page(at) else { return false };
            let n = (in_page as u64).min(end - at);
            if n >= left {
                return true;
            }
            left -= n;
            at += n;
        }
        true
    }

    /// Keeps the pages that are here now, or lets new ones take their place.
    #[cfg(test)]
    pub(crate) fn hold(&mut self, hold: bool) {
        self.offline = hold;
    }

    /// Holds on to the pages with the frames `from..to`, and to no others. A
    /// jump reaches the reader when it is rendered, so what played before it
    /// is still there then. A test that waits for the new place first would
    /// lose it.
    #[cfg(test)]
    pub(crate) fn keep(&mut self, from: u64, to: u64) {
        let copy = |p: &Page| Page { number: p.number, samples: p.samples.clone() };
        let here = |number: u64| self.slots.iter().flatten().find(|p| p.number == number).map(copy);
        self.kept = pages(from, to).filter_map(here).collect();
    }

    /// Waits until the `frames` from `position` on are here, for a render
    /// that does not happen in real time.
    ///
    /// # Errors
    /// [`CoreError::Cancelled`], or [`CoreError::Decode`] if the reader is gone.
    pub(crate) fn wait(&mut self, position: u64, frames: usize, cancel: &AtomicBool) -> Result<()> {
        // From here on, a page can only be replaced below: what was waited
        // for is still there when it is rendered.
        self.offline = true;
        self.follow(i64::try_from(position).unwrap_or(i64::MAX), None);
        let end = (position + frames.max(HEAD_START) as u64).min(self.length);
        loop {
            self.take_pages();
            if pages(position, end).all(|p| self.slots.iter().flatten().any(|s| s.number == p)) {
                return Ok(());
            }
            let reader = self.reader.as_ref().filter(|r| !r.is_finished());
            let reader = reader.ok_or_else(|| CoreError::Decode("the reader stopped".into()))?;
            if cancel.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            reader.thread().unpark();
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

impl Drop for Stream {
    /// Ends the reader and closes its files. It is at most a page away from
    /// noticing.
    fn drop(&mut self) {
        self.needs.stop.store(true, Ordering::Relaxed);
        if let Some(reader) = self.reader.take() {
            reader.thread().unpark();
            let _ = reader.join();
        }
    }
}

/// Numbers of the pages with the frames `from..to`.
fn pages(from: u64, to: u64) -> impl Iterator<Item = u64> {
    let first = from / PAGE as u64;
    first..if from < to { to.div_ceil(PAGE as u64) } else { first }
}

/// The reader's side: decodes pages and decides which slot each one takes.
struct Reader {
    tracks: Vec<StreamTrack>,
    length: u64,
    needs: Arc<Needs>,
    sender: rtrb::Producer<Sent>,
    returned: rtrb::Consumer<Page>,
    spare: Vec<Page>,
    /// Pages allocated so far, up to [`PAGES`].
    made: usize,
    /// The page sent for each slot, and when (a running number).
    held: Vec<Option<(u64, u64)>>,
    sent: u64,
    wanted: Vec<u64>,
}

impl Reader {
    fn run(mut self) {
        while !self.stopping() {
            if !self.read_next() && !self.prepare() {
                std::thread::park_timeout(IDLE);
            }
        }
    }

    fn stopping(&self) -> bool {
        self.needs.stop.load(Ordering::Relaxed)
    }

    /// Reads the most urgent page that is missing; `false` if there is none.
    fn read_next(&mut self) -> bool {
        self.plan();
        let missing = self.wanted.iter().find(|p| !self.held.iter().flatten().any(|(held, _)| held == *p));
        let Some(number) = missing.copied() else { return false };
        let Some(mut page) = self.blank_page() else { return false };
        page.number = number;
        for (track, both) in self.tracks.iter_mut().zip(page.samples.chunks_exact_mut(2 * PAGE)) {
            if self.needs.stop.load(Ordering::Relaxed) {
                return true;
            }
            let (left, right) = both.split_at_mut(PAGE);
            track.read(number * PAGE as u64, left, right);
        }
        // The playhead moved on, or somewhere else, in the meantime.
        self.plan();
        let slot = self.free_slot();
        self.held[slot] = Some((number, self.sent));
        self.sent += 1;
        // There is room: the ring holds every page there is.
        let _ = self.sender.push((slot, page));
        true
    }

    fn blank_page(&mut self) -> Option<Page> {
        while let Ok(page) = self.returned.pop() {
            self.spare.push(page);
        }
        if self.spare.is_empty() && self.made < PAGES {
            self.made += 1;
            let samples = vec![0.0; self.tracks.len() * 2 * PAGE].into_boxed_slice();
            return Some(Page { number: 0, samples });
        }
        self.spare.pop()
    }

    /// An empty slot, or the one whose page is not needed for longest.
    fn free_slot(&self) -> usize {
        let age = |slot: &Option<(u64, u64)>| match slot {
            None => 0,
            Some((page, _)) if self.wanted.contains(page) => u64::MAX,
            Some((_, sent)) => sent + 1,
        };
        self.held.iter().enumerate().min_by_key(|(_, slot)| age(slot)).map_or(0, |(i, _)| i)
    }

    /// Lists the pages the playhead comes to next, the most urgent first.
    fn plan(&mut self) {
        let frame = |f: &AtomicI64| u64::try_from(f.load(Ordering::Relaxed)).unwrap_or(0).min(self.length);
        let position = frame(&self.needs.position);
        let (start, end) = (frame(&self.needs.loop_start), frame(&self.needs.loop_end));
        let length = self.length;
        let wanted = &mut self.wanted;
        wanted.clear();
        let mut add = |from: u64, to: u64| {
            for page in pages(from, to) {
                if wanted.len() == AHEAD {
                    break;
                }
                if !wanted.contains(&page) {
                    wanted.push(page);
                }
            }
        };
        if start < end {
            // Up to the end of the loop, a little more in case it is switched
            // off there, and once around.
            if position < end {
                add(position, end);
                add(end, length.min(end + PAST_LOOP * PAGE as u64));
            }
            add(start, end);
            add(end, length);
        }
        add(position, length);
        // Near the end of the song: playing it again starts here.
        add(0, length);
    }

    /// Spare time goes into making later jumps fast.
    fn prepare(&mut self) -> bool {
        self.tracks.iter_mut().filter_map(|t| t.source.as_mut()).any(Source::prepare)
    }
}
