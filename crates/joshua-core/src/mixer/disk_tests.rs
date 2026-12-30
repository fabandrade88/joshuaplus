//! A song read from disk has to sound exactly like the same song in memory.

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use symphonia::core::io::MediaSource;

use super::*;
use crate::decode::decode_file;
use crate::export::{render_mastered, render_mix};
use crate::flac::StereoFlacWriter;
use crate::metronome::plan_count_in;
use crate::resample::resample;
use crate::security::Limits;
use crate::stream::StreamTrack;
use crate::tempo::BeatAnalysis;
use crate::wav::write_stereo_wav;

const OUT: u32 = 48_000;
/// 200 BPM: a bar lasts 1.2 s.
const BAR: i64 = 57_600;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n.max(1) as u64) as usize
    }
}

fn beats() -> BeatAnalysis {
    BeatAnalysis {
        bpm: 200.0,
        beats: (0..60).map(|k| 0.1 + f64::from(k) * 0.3).collect(),
        beats_per_bar: 4,
        downbeat_phase: 0,
        confidence: 1.0,
        variable_tempo: false,
    }
}

/// Never repeats, so a frame played in the wrong place shows.
fn sound(rate: u32, frames: usize, seed: u64) -> StereoBuffer {
    let mut rng = Rng(seed);
    let mut side =
        || (0..frames).map(|i| (i as f32 * 0.01).sin() * 0.1 + rng.below(4096) as f32 / 40_960.0 - 0.05).collect();
    let (left, right) = (side(), side());
    StereoBuffer::new(rate, left, right).unwrap()
}

fn write(path: &Path, audio: &StereoBuffer) {
    if path.extension().is_some_and(|e| e == "flac") {
        let mut w = StereoFlacWriter::create(path, audio.sample_rate()).unwrap();
        w.write(audio.left(), audio.right()).unwrap();
        w.finish().unwrap();
    } else {
        write_stereo_wav(path, audio).unwrap();
    }
}

/// The files of a song: instruments, and recordings with their place in it.
struct Song {
    _dir: tempfile::TempDir,
    stems: Vec<PathBuf>,
    takes: Vec<(PathBuf, i64)>,
}

impl Song {
    /// Instruments at 44.1 kHz, one of them shorter, and two recordings.
    fn separated(extension: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut stems = Vec::new();
        for (k, frames) in [500_000, 500_000, 210_000].into_iter().enumerate() {
            stems.push(dir.path().join(format!("{k}.{extension}")));
            write(&stems[k], &sound(44_100, frames, k as u64 + 1));
        }
        let take = |name: &str, frames, seed| {
            let path = dir.path().join(name);
            write(&path, &sound(OUT, frames, seed));
            path
        };
        // The first one starts before the song and the last one outlasts it.
        let takes = vec![
            (take("a.wav", 90_000, 7), -20_001),
            (take("b.wav", 90_000, 8), 100_001),
            (take("c.wav", 400_000, 9), 300_000),
        ];
        Self { _dir: dir, stems, takes }
    }

    fn whole(extension: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny").with_extension(extension);
        Self { _dir: tempfile::tempdir().unwrap(), stems: vec![path], takes: Vec::new() }
    }

    fn in_memory(&self) -> Box<Session> {
        let decode = |p: &PathBuf| resample(decode_file(p, &Limits::default()).unwrap(), OUT).unwrap();
        let stems: Vec<_> = self.stems.iter().map(decode).collect();
        let length = stems.iter().map(StereoBuffer::frames).max().unwrap();
        let placed = self.takes.iter().map(|(path, start)| {
            let (_, left, right) = decode(path).into_parts();
            let pad = |side: Vec<f32>| {
                let (before, skip) = (vec![0.0; (*start).max(0) as usize], (-start).max(0) as usize);
                let mut placed = [&before, &side[skip..]].concat();
                placed.truncate(length);
                placed
            };
            StereoBuffer::new(OUT, pad(left), pad(right)).unwrap()
        });
        let takes = placed.collect();
        let session = Session::with_takes(OUT, stems, takes, ClickTrack::from_analysis(&beats(), OUT));
        Box::new(session.for_practice(keeps_its_key))
    }

    fn on_disk(&self) -> Box<Session> {
        let open = |p: &PathBuf| StreamTrack::open(p, &Limits::default(), OUT, None).unwrap();
        let mut tracks: Vec<_> = self.stems.iter().map(open).collect();
        let length = tracks.iter().map(StreamTrack::frames).max().unwrap();
        tracks.extend(self.takes.iter().map(|(path, start)| open(path).placed(*start, length)));
        from_tracks(tracks, self.stems.len(), length)
    }
}

fn from_tracks(tracks: Vec<StreamTrack>, stems: usize, length: u64) -> Box<Session> {
    let stream = Stream::start(tracks, length).unwrap();
    let session = Session::from_disk(OUT, stream, stems, ClickTrack::from_analysis(&beats(), OUT));
    Box::new(session.for_practice(keeps_its_key))
}

/// An instrument and a recording are drums.
fn keeps_its_key(track: usize) -> bool {
    track == 1 || track == 4
}

struct Player {
    mixer: Mixer,
    shared: SharedState,
}

impl Player {
    fn new(session: Box<Session>) -> Self {
        let mut mixer = Mixer::new();
        mixer.swap_session(Some(session));
        let shared = SharedState::default();
        // Takes have an echo and a tone: both remember what was played.
        shared.channels[3].set_send(0.5);
        shared.channels[5].set_tone(&[4.0; TONE_BANDS]);
        Self { mixer, shared }
    }

    /// Renders as the audio callback does, whatever has been read.
    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        self.mixer.render(&self.shared, &mut out, 2);
        self.hold_pages(false);
        out
    }

    /// Like an offline render: what [`let_it_read`](Self::let_it_read) has
    /// waited for cannot be replaced before it is rendered.
    fn hold_pages(&mut self, hold: bool) {
        if let Some(Sound::Disk(stream)) = self.mixer.session.as_deref_mut().map(|s| &mut s.sound) {
            stream.hold(hold);
        }
    }

    /// Gives the reader time until the next `frames` can be rendered.
    fn let_it_read(&mut self, frames: usize) {
        self.hold_pages(false);
        let region = self.shared.loop_region();
        let session = self.mixer.session.as_deref_mut().unwrap();
        let length = session.length;
        let position = self.shared.position().min(length);
        session.follow(position, region);
        let region = region.map(|(a, b)| (a, b.min(length))).filter(|(a, b)| a < b);
        let start = Instant::now();
        // A little more than asked for: playback does not start with less, and
        // practising reads ahead.
        let (mut at, mut left) = (position, frames * 3 / 2 + 12_000);
        while left > 0 {
            if let Some((a, _)) = region.filter(|(_, b)| at >= *b) {
                at = a;
            }
            if at >= length {
                break;
            }
            let end = region.map_or(length, |(_, b)| b);
            if let Some((_, n)) = session.part(at, left.min((end - at) as usize)) {
                at += n as i64;
                left -= n;
                continue;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "frame {at} never arrives");
            std::thread::sleep(Duration::from_micros(200));
            let Sound::Disk(stream) = &mut session.sound else { return };
            stream.receive();
            // What arrived may have taken the place of what was there.
            (at, left) = (position, frames * 3 / 2 + 12_000);
        }
        self.hold_pages(true);
    }

    /// What would play next stays, wherever the song jumps to.
    fn keep_what_plays(&mut self) {
        self.let_it_read(1_000);
        let (position, region) = (self.shared.position(), self.shared.loop_region());
        let Some(Sound::Disk(stream)) = self.mixer.session.as_deref_mut().map(|s| &mut s.sound) else { return };
        // Practising has read ahead, around the loop if there is one.
        let from = region.filter(|(_, b)| position + 12_000 >= *b).map_or(position, |(a, _)| a.min(position));
        stream.keep(from.max(0) as u64, (position.max(0) as u64 + 13_500).min(stream.length()));
    }
}

#[test]
fn whatever_the_player_does_it_sounds_like_the_song_in_memory() {
    let songs = [
        Song::separated("flac"),
        Song::separated("wav"),
        Song::whole("mp3"),
        Song::whole("m4a"),
        Song::whole("ogg"),
        Song::whole("aiff"),
    ];
    for (k, song) in songs.iter().enumerate() {
        let mut players = [Player::new(song.in_memory()), Player::new(song.on_disk())];
        let length = players[0].mixer.session().unwrap().length;
        assert_eq!(length, players[1].mixer.session().unwrap().length, "song {k}");
        let mut rng = Rng(77 + k as u64);
        for step in 0..500 {
            let (action, a, b) =
                (rng.below(18), rng.below(length as usize + 100) as i64, 2_400 + rng.below(BAR as usize) as i64);
            // A practised song fades out where it was when it jumps.
            players[1].keep_what_plays();
            for player in &mut players {
                let shared = &player.shared;
                match action {
                    0 | 1 => shared.seek(a),
                    2 | 3 => shared.set_loop(Some((a, a + b))),
                    // Around the playhead, as somebody practising a bar does.
                    4 => shared.set_loop(Some(((shared.position() - b / 2).max(0), shared.position() + b / 2))),
                    5 => shared.set_loop(None),
                    6 => shared.pause(),
                    7 => shared.channels[(a % 7) as usize].set_gain_db(-(b as f32) / 5_000.0),
                    8 => shared.channels[(a % 7) as usize].set_solo(b % 2 == 0),
                    9 => shared.arm_count_in(&plan_count_in(&beats(), OUT, shared.position(), 1).unwrap()),
                    10 => shared.set_speed([1.0, 1.0, 0.5, 0.7, 0.95, 1.3, 1.5][(a % 7) as usize]),
                    11 => shared.set_key([0, 0, -6, 3, 6][(a % 5) as usize]),
                    _ => shared.play(),
                }
            }
            let frames = 1 + rng.below(9_000);
            players[1].let_it_read(frames);
            let [memory, disk] = [0, 1].map(|p| players[p].render(frames));
            assert!(memory == disk, "song {k}, step {step}: action {action} at {a}");
            let [memory, disk] = &players;
            assert_eq!(memory.shared.position(), disk.shared.position());
            assert_eq!(memory.shared.is_playing(), disk.shared.is_playing());
            assert_eq!(memory.shared.take_ended(), disk.shared.take_ended());
            for (m, d) in memory.shared.channels.iter().zip(&disk.shared.channels) {
                assert_eq!(m.meter.take(), d.meter.take(), "meters");
            }
        }
        assert_eq!(players[1].shared.underruns(), 0);
    }
}

#[test]
fn a_song_plays_to_its_end_and_starts_again() {
    let song = Song::separated("flac");
    let mut player = Player::new(song.on_disk());
    let length = player.mixer.session().unwrap().length;
    player.shared.seek(length - 3_000);
    player.shared.play();
    player.let_it_read(4_000);
    player.render(4_000);
    assert!(player.shared.take_ended() && !player.shared.is_playing());
    assert_eq!(player.shared.position(), length);
    // The beginning is read ahead, so playing it again starts at once.
    player.let_it_read(1);
    std::thread::sleep(Duration::from_millis(100));
    player.render(1);
    player.shared.seek(0);
    player.shared.play();
    player.render(512);
    assert_eq!((player.shared.position(), player.shared.underruns()), (512, 0));
}

#[test]
fn exports_are_the_same_from_memory_and_from_disk() {
    let song = Song::separated("flac");
    let configure = |s: &SharedState| s.channels[3].set_send(0.7);
    let never = AtomicBool::new(false);
    let export = |session: Box<Session>, master: bool| {
        let (mut out, end) = (Vec::new(), session.length);
        let mut sink = |l: &[f32], r: &[f32]| {
            out.extend(l.iter().zip(r).flat_map(|(l, r)| [*l, *r]));
            Ok(())
        };
        if master {
            render_mastered(session, &configure, 1_000, end, &mut sink, &|_| {}, &never).unwrap();
        } else {
            render_mix(session, &configure, 0, end, &mut sink, &|_| {}, &never).unwrap();
        }
        out
    };
    for master in [false, true] {
        let (memory, disk) = (export(song.in_memory(), master), export(song.on_disk(), master));
        assert!(memory.len() > 900_000 && memory == disk, "mastered: {master}");
    }
    let mut sink = |_: &[f32], _: &[f32]| Ok(());
    let cancelled = render_mix(song.on_disk(), &configure, 0, 9_000, &mut sink, &|_| {}, &AtomicBool::new(true));
    assert!(matches!(cancelled, Err(crate::CoreError::Cancelled)));
}

/// Called before every read, with the place in the file.
type Hold = Arc<dyn Fn(u64) + Send + Sync>;

/// A disk that takes its time.
#[derive(Clone)]
struct SlowDisk {
    file: Cursor<Vec<u8>>,
    hold: Hold,
}

impl Read for SlowDisk {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        (self.hold)(self.file.position());
        self.file.read(buf)
    }
}

impl Seek for SlowDisk {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for SlowDisk {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
    }
}

#[test]
fn when_the_disk_is_late_the_whole_song_waits_and_nothing_is_lost() {
    // The left sides of the two tracks cancel out, but only frame by frame.
    let dir = tempfile::tempdir().unwrap();
    let audio = sound(44_100, 200_000, 4);
    let opposite = StereoBuffer::new(44_100, audio.left().iter().map(|s| -s).collect(), vec![0.0; 200_000]).unwrap();
    // Nothing from this byte on can be read yet.
    let gate = Arc::new(AtomicU64::new(u64::MAX));
    let closed = Arc::clone(&gate);
    let hold: Hold = Arc::new(move |at| {
        let start = Instant::now();
        while at >= closed.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_micros(200));
        }
    });
    let tracks: Vec<_> = [audio, opposite]
        .iter()
        .map(|audio| {
            let path = dir.path().join("x.flac");
            write(&path, audio);
            let disk = SlowDisk { file: Cursor::new(std::fs::read(&path).unwrap()), hold: Arc::clone(&hold) };
            StreamTrack::from_media(&|| Box::new(disk.clone()), "flac", OUT).unwrap()
        })
        .collect();
    gate.store(100_000, Ordering::Relaxed);
    let length = tracks[0].frames();
    let mut player = Player::new(from_tracks(tracks, 2, length));
    player.shared.channels[METRONOME].set_mute(true);
    player.shared.play();
    let (mut waits, mut after_wait) = (0, true);
    let mut played = Vec::new();
    while player.shared.is_playing() {
        assert!(waits < 200_000, "stuck at {}", player.shared.position());
        let from = player.shared.position();
        let out = player.render(480);
        let advanced = (player.shared.position() - from) as usize;
        assert!(out.chunks(2).all(|f| f[0] == 0.0), "the tracks are not together at {from}");
        assert!(out[advanced * 2..].iter().all(|s| *s == 0.0), "silent while it waits");
        // Frames that fade in after a wait are not compared.
        played.extend(out[..advanced * 2].chunks(2).map(|f| (f[1], after_wait)));
        after_wait = advanced < 480;
        if after_wait {
            waits += 1;
            std::thread::sleep(Duration::from_micros(100));
        }
        // The disk goes on once the song has been waiting for a while.
        if waits % 200 == 199 {
            waits += 1;
            gate.fetch_add(100_000, Ordering::Relaxed);
        }
    }
    assert!(player.shared.underruns() > 2, "the disk was never late");
    assert_eq!(played.len() as u64, length, "every frame was played once");
    let expected = resample(sound(44_100, 200_000, 4), OUT).unwrap();
    let differ = played.iter().zip(expected.right()).filter(|((s, fades), e)| !fades && (s - *e).abs() > 1e-4).count();
    assert_eq!(differ, 0);
    assert!(played.iter().filter(|(_, fades)| !fades).count() > 100_000);
}

#[test]
fn a_practised_song_waits_for_a_late_disk_and_goes_on_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.wav");
    let steady = StereoBuffer::new(OUT, vec![0.25; 300_000], vec![0.25; 300_000]).unwrap();
    write(&path, &steady);
    let gate = Arc::new(AtomicU64::new(300_000));
    let closed = Arc::clone(&gate);
    let hold: Hold = Arc::new(move |at| {
        let start = Instant::now();
        while at >= closed.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_micros(200));
        }
    });
    let disk = SlowDisk { file: Cursor::new(std::fs::read(&path).unwrap()), hold };
    let track = StreamTrack::from_media(&|| Box::new(disk.clone()), "wav", OUT).unwrap();
    let mut player = Player::new(from_tracks(vec![track], 1, 300_000));
    player.shared.channels[METRONOME].set_mute(true);
    player.shared.set_speed(1.5);
    player.shared.play();
    let (mut heard, mut waits) = (0i64, 0);
    while player.shared.is_playing() {
        assert!(waits < 100_000, "stuck at {}", player.shared.position());
        let from = player.shared.position();
        let out = player.render(480);
        heard += out.chunks(2).filter(|f| f[0] != 0.0).count() as i64;
        if player.shared.position() == from {
            waits += 1;
            std::thread::sleep(Duration::from_micros(100));
            if waits % 100 == 0 {
                gate.fetch_add(200_000, Ordering::Relaxed);
            }
        }
    }
    assert!(player.shared.underruns() > 1, "the disk was never late");
    assert!((200_000 - heard).abs() < 50, "every frame is heard once: {heard}");
}

#[test]
fn closing_a_song_ends_its_reader_and_closes_its_files_at_once() {
    let mut bytes = Cursor::new(Vec::new());
    let spec =
        hound::WavSpec { channels: 2, sample_rate: OUT, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut wav = hound::WavWriter::new(&mut bytes, spec).unwrap();
    (0..OUT * 40).for_each(|i| wav.write_sample(i as i16).unwrap());
    wav.finalize().unwrap();
    let hold: Hold = Arc::new(|_| std::thread::sleep(Duration::from_millis(5)));
    let disk = SlowDisk { file: bytes, hold: Arc::clone(&hold) };
    let open = |_| StreamTrack::from_media(&|| Box::new(disk.clone()), "wav", OUT).unwrap();
    let session = from_tracks((0..6).map(open).collect(), 6, u64::from(OUT) * 20);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(Arc::strong_count(&hold), 2 + 6, "the reader has its files open");
    // Reading on to the end would take more than three seconds.
    let start = Instant::now();
    drop(session);
    assert_eq!(Arc::strong_count(&hold), 2);
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
}

#[test]
fn a_seek_is_a_wait_but_not_an_underrun() {
    let song = Song::separated("flac");
    let mut player = Player::new(song.on_disk());
    player.shared.play();
    player.let_it_read(1_000);
    player.render(1_000);
    // The last one is ten frames before the end of a page.
    for at in [400_000, 20_000, 300_000, 0, 80 * 4_096 - 10] {
        player.shared.seek(at);
        let start = Instant::now();
        while player.shared.position() == at {
            assert!(player.render(8).len() == 16 && start.elapsed() < Duration::from_secs(5));
        }
        player.render(1_000);
        assert_eq!(player.shared.position(), at + 1_008, "no second wait right after the first");
    }
    assert_eq!(player.shared.underruns(), 0);
}

#[test]
fn a_bar_loops_without_a_gap_also_when_it_is_set_while_playing() {
    let song = Song::separated("flac");
    let mut player = Player::new(song.on_disk());
    player.shared.play();
    player.let_it_read(1_000);
    let play = |player: &mut Player, frames: i64| {
        for _ in 0..frames / 512 {
            player.render(512);
        }
        assert_eq!(player.shared.underruns(), 0, "a gap before {}", player.shared.position());
    };
    player.let_it_read(100_000);
    play(&mut player, 100_000);
    // The bar that is playing, one that was played a while ago, and one ahead.
    for start in [player.shared.position() - BAR / 2, 10_000, 400_000] {
        if start == 400_000 {
            player.shared.set_loop(None);
            player.shared.seek(start - 5_000);
            player.render(1);
        }
        player.shared.set_loop(Some((start, start + BAR)));
        // Once around was read; from there on nothing has to be read again.
        for _ in 0..2 {
            // A page chosen just before the loop was set may still arrive.
            player.let_it_read(5_000 + 2 * BAR as usize);
            std::thread::sleep(Duration::from_millis(20));
        }
        play(&mut player, 20 * BAR);
        assert!((start..=start + BAR).contains(&player.shared.position()));
    }
    // Off again: the song goes on after the bar.
    player.shared.set_loop(None);
    player.let_it_read(2 * BAR as usize);
    play(&mut player, 2 * BAR);
    assert!(player.shared.position() > 400_000 + BAR);
}

#[test]
fn files_deleted_cut_or_overwritten_while_playing_do_no_harm() {
    let song = Song::separated("flac");
    let sound_of = |player: &mut Player, at: i64| {
        player.shared.seek(at);
        player.let_it_read(5_000);
        player.render(5_000)[5_000..].to_vec() // the gains have settled
    };
    let mut memory = Player::new(song.in_memory());
    let mut disk = Player::new(song.on_disk());
    for player in [&mut memory, &mut disk] {
        player.shared.play();
        for other in [0, 2, 3, 4, 5, METRONOME] {
            player.shared.channels[other].set_mute(true);
        }
    }
    // Instruments that were replaced or freed play on: the file is still open.
    #[cfg(unix)]
    std::fs::remove_file(&song.stems[0]).unwrap();
    // A file cut in half in place is silent from there on.
    let half = std::fs::metadata(&song.stems[1]).unwrap().len() / 2;
    std::fs::OpenOptions::new().write(true).open(&song.stems[1]).unwrap().set_len(half).unwrap();
    // One that turns into something else is silent as well. (The first four
    // seconds may have been read before.)
    let size = std::fs::metadata(&song.stems[2]).unwrap().len() as usize;
    std::fs::write(&song.stems[2], vec![0xF8; size]).unwrap();
    disk.shared.channels[2].set_mute(false);
    disk.shared.channels[1].set_mute(true);
    assert!(sound_of(&mut disk, 210_000).iter().all(|s| *s == 0.0));
    disk.shared.channels[2].set_mute(true);
    disk.shared.channels[1].set_mute(false);
    assert!(sound_of(&mut disk, 210_000) == sound_of(&mut memory, 210_000));
    assert!(sound_of(&mut disk, 450_000).iter().all(|s| *s == 0.0));
    assert!(sound_of(&mut disk, 100_000) == sound_of(&mut memory, 100_000));
    #[cfg(unix)]
    {
        for player in [&mut memory, &mut disk] {
            player.shared.channels[0].set_mute(false);
            player.shared.channels[1].set_mute(true);
        }
        assert!(sound_of(&mut disk, 450_000) == sound_of(&mut memory, 450_000));
    }
    assert!(disk.shared.is_playing());
}
