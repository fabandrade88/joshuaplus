//! Random access to the audio of one file, at the file's own sample rate.
//!
//! Reading on from the last place is cheap; anywhere else costs a jump:
//! * FLAC and WAV say in every packet which frame it starts at, so the format
//!   reader finds the place. This is how separated instruments and
//!   recordings are stored.
//! * In other formats a packet's place is only certain after decoding all the
//!   packets before it (a damaged one adds nothing). An [`Index`] is made in
//!   the reader's spare time, and a jump counts packets from the start of the
//!   file, which takes milliseconds: they are read, not decoded.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use symphonia::core::io::MediaSource;

use crate::decode::{PacketDecoder, max_frames_at, no_audio};
use crate::error::{CoreError, RejectReason, Result};
use crate::security::{Limits, open_regular};

/// Packets decoded before the one wanted: compressed formats build each
/// packet on what the ones before left behind.
const PREROLL_PACKETS: usize = 32;
/// Seconds to start earlier when a jump lands after the place. A FLAC file
/// has no table of its blocks, and a stretch of sound can look like the
/// start of one.
const RETRY_SECS: [u64; 3] = [0, 1, 5];
/// Packets indexed at a time.
const INDEX_STEP: usize = 64;

/// Opens the file; called once more when it needs an index.
pub(super) type Open<'a> = dyn Fn() -> Result<Box<dyn MediaSource>> + 'a;

pub(super) struct Source {
    /// Only empty after a failed jump.
    file: Option<PacketDecoder>,
    /// For the log.
    name: String,
    rate: u32,
    frames: u64,
    index: Option<Index>,
    /// Number of the next packet of the file (used with the index).
    packet: usize,
    /// The packet decoded last, and the frame it starts at.
    start: u64,
    left: Vec<f32>,
    right: Vec<f32>,
    /// Where the last read ended.
    next: u64,
    /// A damaged block was found, and the log says so.
    damaged: bool,
    /// Reading failed here: there is silence from this frame on.
    lost_from: u64,
}

impl Source {
    /// `expected`: the length in seconds, if known. An unseparated song has
    /// it from the import, which decoded all of it.
    pub(super) fn open_file(path: &Path, limits: &Limits, expected: Option<f64>) -> Result<Self> {
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Self::open(&|| Ok(Box::new(open_regular(path)?)), &name, extension.as_deref(), limits, expected)
    }

    pub(super) fn open(
        media: &Open<'_>,
        name: &str,
        extension: Option<&str>,
        limits: &Limits,
        expected: Option<f64>,
    ) -> Result<Self> {
        guarded(|| {
            let mut source = Self {
                file: Some(PacketDecoder::open(media()?, extension)?),
                name: name.to_owned(),
                rate: 0,
                frames: 0,
                index: None,
                packet: 0,
                start: 0,
                left: Vec::new(),
                right: Vec::new(),
                next: 0,
                damaged: false,
                lost_from: u64::MAX,
            };
            // The rate is certain once something was decoded.
            source.rate = loop {
                if !source.decode_next()? {
                    return Err(no_audio());
                }
                if let Some(rate) = source.file.as_ref().and_then(PacketDecoder::rate) {
                    break rate;
                }
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let expected = expected.map(|secs| (secs * f64::from(source.rate)).round() as u64);
            let exact = source.file.as_ref().and_then(PacketDecoder::exact_frames);
            source.frames = match (exact, expected) {
                // Not the length the import found: some blocks are damaged.
                (Some(n), Some(expected)) if n != expected => source.make_index(media, extension, Some(expected))?,
                (Some(n), _) => n,
                (None, expected) => source.make_index(media, extension, expected)?,
            };
            if source.frames > max_frames_at(source.rate, limits) {
                return Err(RejectReason::TooLong.into());
            }
            Ok(source)
        })
    }

    /// Prepares an index and returns the length, looking for it if unknown.
    fn make_index(&mut self, media: &Open<'_>, extension: Option<&str>, frames: Option<u64>) -> Result<u64> {
        let mut index = Index::new(PacketDecoder::open(media()?, extension)?);
        let frames = match frames {
            Some(frames) => frames,
            None => {
                while index.step()? {}
                index.frames
            }
        };
        self.index = Some(index);
        // The packet decoded so far is the first one that has any audio.
        self.start = 0;
        Ok(frames)
    }

    pub(super) fn rate(&self) -> u32 {
        self.rate
    }

    pub(super) fn frames(&self) -> u64 {
        self.frames
    }

    /// Fills `left` and `right` with the audio from frame `at` on. There is
    /// silence where the file has none, or cannot be read.
    pub(super) fn read(&mut self, at: u64, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        if at >= self.frames.min(self.lost_from) {
            return;
        }
        if let Err(e) = guarded(|| self.fill(at, left, right)) {
            self.lost_from = self.next;
            let secs = self.next as f64 / f64::from(self.rate);
            log::error!("{} cannot be read from {secs:.1} s on, it stays silent there: {e}", self.name);
        }
    }

    fn fill(&mut self, at: u64, left: &mut [f32], right: &mut [f32]) -> Result<()> {
        let end = (at + left.len() as u64).min(self.frames);
        let jump = at != self.next && !(self.start..=self.end()).contains(&at);
        self.next = at;
        if jump {
            self.go_to(at)?;
        }
        while self.next < end {
            if self.next >= self.end() {
                if !self.decode_next()? {
                    return Err(CoreError::Decode("the file ends early".into()));
                }
            } else if self.next < self.start {
                // A damaged block is silent; what follows stays in its place.
                if !self.damaged {
                    self.damaged = true;
                    log::error!("{} is damaged at {:.1} s", self.name, self.next as f64 / f64::from(self.rate));
                }
                self.next = self.start.min(end);
            } else {
                #[allow(clippy::cast_possible_truncation)] // both are inside a buffer
                let (from, to) = ((self.next - self.start) as usize, (self.next - at) as usize);
                let n = (self.left.len() - from).min(left.len() - to);
                left[to..to + n].copy_from_slice(&self.left[from..from + n]);
                right[to..to + n].copy_from_slice(&self.right[from..from + n]);
                self.next += n as u64;
            }
        }
        Ok(())
    }

    /// End of the packet decoded last.
    fn end(&self) -> u64 {
        self.start + self.left.len() as u64
    }

    fn file(&mut self) -> Result<&mut PacketDecoder> {
        self.file.as_mut().ok_or_else(|| CoreError::Decode("the file is closed".into()))
    }

    fn rewind(&mut self) -> Result<()> {
        self.file = Some(self.file.take().ok_or_else(no_audio)?.rewind()?);
        self.packet = 0;
        Ok(())
    }

    /// Decodes one more packet; `false` at the end of the file.
    fn decode_next(&mut self) -> Result<bool> {
        let follows = self.end();
        self.left.clear();
        self.right.clear();
        self.start = follows;
        let file = self.file.as_mut().ok_or_else(no_audio)?;
        let Some(packet) = file.next_packet()? else { return Ok(false) };
        file.decode(&packet, &mut self.left, &mut self.right)?;
        self.start = match &self.index {
            Some(index) => index.starts.get(self.packet).copied().unwrap_or(follows),
            None => u64::try_from(packet.pts.get()).unwrap_or(0),
        };
        self.packet += 1;
        Ok(true)
    }

    /// Makes the packets from frame `at` on, or a little before, the next
    /// ones to be decoded.
    fn go_to(&mut self, at: u64) -> Result<()> {
        if self.index.is_some() {
            return self.count_to(at);
        }
        let mut landed = Ok(());
        for secs in RETRY_SECS {
            let from = at.saturating_sub(secs * u64::from(self.rate));
            self.rewind()?;
            landed = self.file()?.seek(from).and_then(|()| self.decode_next()).map(|_| ());
            if landed.is_ok() && self.start <= at {
                break;
            }
        }
        landed
    }

    fn count_to(&mut self, at: u64) -> Result<()> {
        let Some(index) = &mut self.index else { return Ok(()) };
        while index.frames <= at && index.step()? {}
        let first = index.packet_at(at).saturating_sub(PREROLL_PACKETS);
        let start = index.starts.get(first).copied().unwrap_or(0);
        if first < self.packet {
            self.rewind()?;
        }
        while self.packet < first && self.file()?.next_packet()?.is_some() {
            self.packet += 1;
        }
        self.file()?.forget();
        self.start = start;
        self.left.clear();
        self.right.clear();
        Ok(())
    }

    /// Does a little work for later jumps; `false` when there is none left.
    pub(super) fn prepare(&mut self) -> bool {
        let Some(index) = &mut self.index else { return false };
        // An error here is met, and reported, when the place is played.
        guarded(|| {
            for _ in 0..INDEX_STEP {
                if !index.step()? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .unwrap_or(false)
    }
}

/// Runs a decoder, which could panic on a malicious file.
fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(CoreError::Decode("decoder panicked on malformed input".into())))
}

/// The frame at which every packet of a file starts.
struct Index {
    /// Decodes the file once, ahead of playback. Gone at the end of the file.
    scan: Option<PacketDecoder>,
    starts: Vec<u64>,
    /// Frames in the packets seen so far.
    frames: u64,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Index {
    fn new(file: PacketDecoder) -> Self {
        Self { scan: Some(file), starts: Vec::new(), frames: 0, left: Vec::new(), right: Vec::new() }
    }

    /// Adds one packet; `false` when all are known.
    fn step(&mut self) -> Result<bool> {
        // Taken out, so that a file that fails is not tried again.
        let Some(mut file) = self.scan.take() else { return Ok(false) };
        let Some(packet) = file.next_packet()? else { return Ok(false) };
        self.left.clear();
        self.right.clear();
        file.decode(&packet, &mut self.left, &mut self.right)?;
        self.starts.push(self.frames);
        self.frames += self.left.len() as u64;
        self.scan = Some(file);
        Ok(true)
    }

    /// The packet that holds `frame`.
    fn packet_at(&self, frame: u64) -> usize {
        self.starts.partition_point(|start| *start <= frame).saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StereoBuffer;
    use crate::decode::decode_source;
    use crate::flac::StereoFlacWriter;
    use crate::wav::write_stereo_wav;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n.max(1) as u64) as usize
        }
    }

    fn fixture(extension: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny").with_extension(extension);
        std::fs::read(path).unwrap()
    }

    fn open_bytes(bytes: &[u8], extension: &str, expected: Option<f64>) -> Result<Source> {
        let media = || Ok(Box::new(Cursor::new(bytes.to_vec())) as Box<dyn MediaSource>);
        Source::open(&media, extension, Some(extension), &Limits::default(), expected)
    }

    fn whole(bytes: &[u8], extension: &str) -> StereoBuffer {
        decode_source(Box::new(Cursor::new(bytes.to_vec())), Some(extension), &Limits::default()).unwrap()
    }

    fn noise(frames: usize) -> StereoBuffer {
        let mut rng = Rng(9);
        let mut wave = || (0..frames).map(|i| (i as f32 * 0.03).sin() * 0.4 + rng.below(1000) as f32 / 5e3).collect();
        let (left, right) = (wave(), wave());
        StereoBuffer::new(44_100, left, right).unwrap()
    }

    fn flac(audio: &StereoBuffer) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.flac");
        let mut w = StereoFlacWriter::create(&path, audio.sample_rate()).unwrap();
        w.write(audio.left(), audio.right()).unwrap();
        std::fs::read(w.finish().unwrap()).unwrap()
    }

    fn wav(audio: &StereoBuffer) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.wav");
        write_stereo_wav(&path, audio).unwrap();
        std::fs::read(path).unwrap()
    }

    fn read(source: &mut Source, at: usize, len: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![9.0; len], vec![9.0; len]);
        source.read(at as u64, &mut l, &mut r);
        (l, r)
    }

    /// The largest difference from `audio` in some reads all over the file.
    fn largest_error(source: &mut Source, audio: &StereoBuffer) -> f32 {
        let mut rng = Rng(5);
        let mut worst = 0.0f32;
        let mut at = 0;
        for i in 0..300 {
            // Mostly on from the last place, sometimes a jump, also past the end.
            if i % 5 == 0 {
                at = rng.below(audio.frames() + 500);
            }
            let len = 1 + rng.below(3000);
            let (l, r) = read(source, at, len);
            for k in 0..len {
                let frame = |side: &[f32]| side.get(at + k).copied().unwrap_or(0.0);
                worst = worst.max((l[k] - frame(audio.left())).abs()).max((r[k] - frame(audio.right())).abs());
            }
            at += len;
        }
        worst
    }

    #[test]
    fn any_place_has_the_samples_of_the_whole_file() {
        let audio = noise(100_000);
        let made = [("flac", flac(&audio)), ("wav", wav(&audio))];
        let fixtures = ["mp3", "ogg", "m4a", "aiff", "flac", "wav"].map(|e| (e, fixture(e)));
        for (extension, bytes) in made.into_iter().chain(fixtures) {
            let audio = whole(&bytes, extension);
            // As an instrument, and as a song whose length the import found.
            for expected in [None, Some(audio.duration_secs())] {
                let mut source = open_bytes(&bytes, extension, expected).unwrap();
                assert_eq!(
                    (source.frames(), source.rate()),
                    (audio.frames() as u64, audio.sample_rate()),
                    "{extension}"
                );
                let exact = matches!(extension, "flac" | "wav");
                assert_eq!(source.index.is_none(), exact, "{extension}: how it finds a place");
                assert_eq!(largest_error(&mut source, &audio), 0.0, "{extension}");
                while source.prepare() {}
                assert_eq!(largest_error(&mut source, &audio), 0.0, "{extension}, with the whole index");
                assert!(!source.damaged && source.lost_from == u64::MAX, "{extension}");
            }
        }
    }

    #[test]
    fn a_damaged_block_of_an_instrument_is_silent_and_the_rest_stays_in_place() {
        let audio = noise(4096 * 20);
        let mut bytes = flac(&audio);
        let sound = whole(&bytes, "flac");
        let middle = bytes.len() / 2;
        bytes[middle..middle + 40].fill(0x55);
        let mut source = open_bytes(&bytes, "flac", None).unwrap();
        let (l, _) = read(&mut source, 0, audio.frames());
        let wrong: Vec<usize> = (0..l.len()).filter(|i| l[*i] != sound.left()[*i]).map(|i| i / 4096).collect();
        assert!(!wrong.is_empty() && wrong.iter().all(|block| (9..=10).contains(block)), "{:?}", wrong.first());
        assert!((0..l.len()).all(|i| l[i] == sound.left()[i] || l[i] == 0.0));
        // Jumping into the hole and behind it.
        for at in [wrong[0] * 4096 + 100, 4096 * 11, 4096 * 17] {
            assert_eq!(read(&mut source, at, 3 * 4096).0[2 * 4096..], l[at + 2 * 4096..][..4096], "{at}");
        }
        assert!(source.damaged && source.lost_from == u64::MAX);
    }

    #[test]
    fn a_damaged_song_keeps_the_timeline_the_import_analysed() {
        // The import skips what it cannot decode, so everything after it is
        // earlier; the beats were found on that timeline.
        for (extension, bytes) in [("flac", flac(&noise(4096 * 20))), ("mp3", fixture("mp3"))] {
            let mut bytes = bytes;
            let sound = whole(&bytes, extension);
            let middle = bytes.len() / 2;
            bytes[middle..middle + 40].fill(0xFF);
            let analysed = whole(&bytes, extension);
            let mut source = open_bytes(&bytes, extension, Some(analysed.duration_secs())).unwrap();
            assert_eq!(largest_error(&mut source, &analysed), 0.0, "{extension}, {} frames", sound.frames());
        }
    }

    #[test]
    fn a_truncated_file_ends_in_silence_and_its_beginning_still_plays() {
        let audio = noise(4096 * 20);
        for (extension, bytes) in [("flac", flac(&audio)), ("wav", wav(&audio))] {
            let sound = whole(&bytes, extension);
            let mut source = open_bytes(&bytes[..bytes.len() / 2], extension, None).unwrap();
            let (l, _) = read(&mut source, 0, audio.frames());
            assert_eq!(l[..4096 * 9], sound.left()[..4096 * 9], "{extension}");
            assert!(l[4096 * 11..].iter().all(|s| *s == 0.0), "{extension}");
            assert!((4096 * 9..=4096 * 11).contains(&(source.lost_from as usize)), "{extension}: {}", source.lost_from);
            assert_eq!(read(&mut source, 5_000, 5_000).0, sound.left()[5_000..10_000], "{extension}");
            assert!(read(&mut source, 4096 * 15, 5_000).0.iter().all(|s| *s == 0.0), "{extension}");
        }
    }

    #[test]
    fn too_long_or_unreadable_files_are_refused() {
        let short = Limits { max_duration_secs: 1, ..Limits::default() };
        let bytes = flac(&noise(4096 * 20));
        let media = || Ok(Box::new(Cursor::new(bytes.clone())) as Box<dyn MediaSource>);
        assert!(matches!(
            Source::open(&media, "x", Some("flac"), &short, None),
            Err(CoreError::Rejected(RejectReason::TooLong))
        ));
        assert!(open_bytes(&fixture("mp3"), "mp3", Some(1e12)).is_err());
        assert!(open_bytes(b"not music at all, just a line of text", "mp3", None).is_err());
        assert!(open_bytes(&[], "flac", None).is_err());
    }

    #[test]
    fn mutated_files_never_panic_or_hang() {
        let mut rng = Rng(0x4A6F_7368);
        for extension in ["flac", "wav", "mp3", "ogg", "m4a", "aiff"] {
            let valid = fixture(extension);
            for round in 0..150 {
                let mut bytes = valid.clone();
                match round % 3 {
                    0 => (0..1 + rng.below(16)).for_each(|_| {
                        let at = rng.below(bytes.len());
                        bytes[at] ^= 1 << rng.below(8);
                    }),
                    1 => bytes.truncate(rng.below(valid.len())),
                    _ => {
                        let (at, value) = (rng.below(bytes.len() - 4), [0, 0x7F, 0xFF][rng.below(3)]);
                        bytes[at..at + 4].fill(value);
                    }
                }
                let start = Instant::now();
                let expected = [None, Some(1.0)][rng.below(2)];
                let Ok(mut source) = open_bytes(&bytes, extension, expected) else { continue };
                for _ in 0..20 {
                    let at = rng.below(source.frames() as usize + 100);
                    let (l, r) = read(&mut source, at, 1 + rng.below(9000));
                    assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() <= 4.0));
                }
                while source.prepare() {}
                assert!(start.elapsed() < Duration::from_secs(3), "{extension}, round {round}");
            }
        }
    }
}
