//! The audio callback must never allocate or free memory: an allocation can
//! take a lock inside the OS allocator and cause an audible dropout. This
//! test installs an allocator that aborts on any allocation inside
//! `assert_no_alloc` and drives the processor through every feature.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::time::Duration;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use joshua_core::StereoBuffer;
use joshua_core::flac::StereoFlacWriter;
use joshua_core::metronome::{ClickTrack, plan_count_in};
use joshua_core::mixer::Session;
use joshua_core::security::Limits;
use joshua_core::stream::{Stream, StreamTrack};
use joshua_core::tempo::BeatAnalysis;
use joshua_engine::channel;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn analysis() -> BeatAnalysis {
    BeatAnalysis {
        bpm: 120.0,
        beats: (0..400).map(|k| 0.25 + f64::from(k) * 0.5).collect(),
        beats_per_bar: 4,
        downbeat_phase: 0,
        confidence: 1.0,
        variable_tempo: false,
    }
}

/// Five stems and two recorded takes (room send, tone equaliser).
const STEMS: usize = 5;

fn tracks(rate: usize) -> Vec<StereoBuffer> {
    (0..7)
        .map(|k| {
            let s: Vec<f32> = (0..rate * 20).map(|i| ((i * (k + 3)) % 200) as f32 / 400.0 - 0.25).collect();
            StereoBuffer::new(rate as u32, s.clone(), s).unwrap()
        })
        .collect()
}

fn session() -> Box<Session> {
    let mut stems = tracks(48_000);
    let takes = stems.split_off(STEMS);
    let session = Session::with_takes(48_000, stems, takes, ClickTrack::from_analysis(&analysis(), 48_000));
    Box::new(session.for_practice(|i| i == 1 || i == STEMS))
}

/// The same song in files, at another rate, read while it plays.
fn session_on_disk(dir: &Path) -> Box<Session> {
    let open = |(k, track): (usize, StereoBuffer)| {
        let path = dir.join(format!("{k}.flac"));
        if !path.exists() {
            let mut file = StereoFlacWriter::create(&path, track.sample_rate()).unwrap();
            file.write(track.left(), track.right()).unwrap();
            file.finish().unwrap();
        }
        StreamTrack::open(&path, &Limits::default(), 48_000, None).unwrap()
    };
    let tracks: Vec<StreamTrack> = tracks(44_100).into_iter().enumerate().map(open).collect();
    let length = tracks[0].frames();
    let stream = Stream::start(tracks, length).unwrap();
    let session = Session::from_disk(48_000, stream, STEMS, ClickTrack::from_analysis(&analysis(), 48_000));
    Box::new(session.for_practice(|i| i == 1 || i == STEMS))
}

#[test]
fn audio_callback_never_allocates() {
    drive(&session, false, false);
    drive(&session, false, true);
}

#[test]
fn audio_callback_never_allocates_with_a_song_read_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    // As fast as it can: it often has to wait for the disk.
    drive(&|| session_on_disk(dir.path()), false, false);
    drive(&|| session_on_disk(dir.path()), true, false);
}

/// `paced` gives a reader the time to keep up, `limited` is the output of a
/// phone.
fn drive(session: &dyn Fn() -> Box<Session>, paced: bool, limited: bool) {
    let (mut ctl, mut processor) = channel(2);
    if limited {
        processor = processor.with_limiter(48_000);
        ctl.shared().channels[6].set_gain_db(30.0);
    }
    let mut monitor = ctl.attach_monitor(0, 48_000).unwrap();
    ctl.load(Some(session())).unwrap();
    ctl.set_click(ClickTrack::from_analysis(&analysis(), 48_000)).unwrap();

    let shared = ctl.shared().clone();
    shared.play();
    shared.channels[0].set_solo(true);
    shared.channels[1].set_mute(true);
    shared.channels[2].set_pan(-0.5);
    shared.monitor_gain[0].store(0.7);
    shared.set_click_voice(5);
    shared.arm_count_in(&plan_count_in(&analysis(), 48_000, 0, 2).unwrap());
    shared.set_loop(Some((48_000, 96_000)));

    let mut out_f32 = vec![0.0f32; 512 * 2];
    let mut out_i16 = vec![0i16; 37 * 2];
    for block in 0..2_000 {
        for _ in 0..512 {
            let _ = monitor.push(0.3);
            let _ = monitor.push(-0.3);
        }
        if block % 50 == 0 {
            shared.cue_gain.store([1.0, 0.1, 0.4][(block / 50) % 3]);
        }
        if block == 500 {
            shared.seek(10 * 48_000);
        }
        if block == 900 {
            shared.set_loop(None);
        }
        // The user moves a take's tone knob while it plays: the filters are
        // rebuilt inside the callback.
        if block % 300 == 0 {
            let g = (block / 300) as f32;
            shared.channels[5].set_send(0.4);
            shared.channels[5].set_tone(&[g, -g, 2.0, 0.0, -3.0, 1.0, 0.0, 4.0, 6.0, 0.0]);
            shared.channels[6].set_tone(&[0.0; 10]);
        }
        // Practising: slower, faster, in another key and back, in the loop and
        // after it, with a count-in and a jump on the way.
        if block > 200 && block % 40 == 0 {
            let step = block / 40;
            shared.set_speed([1.0, 0.7, 0.72, 1.3, 1.5, 0.5][step % 6]);
            shared.set_key([0, 0, 3, -6, 6, 0, 0][step % 7]);
        }
        if block == 1_210 {
            shared.arm_count_in(&plan_count_in(&analysis(), 48_000, shared.position(), 1).unwrap());
        }
        if block == 1_500 {
            shared.seek(5 * 48_000);
        }
        assert_no_alloc(|| {
            processor.process_f32(&mut out_f32, 2);
            processor.process(&mut out_i16, 2); // odd block size, integer device
        });
        if paced {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(!paced || shared.position() > 7 * 48_000, "it never played: {}", shared.position());
    // Commands (session swap, click swap, monitor detach) are processed
    // inside the callback too: they must hand memory back, not free it.
    ctl.load(Some(session())).unwrap();
    ctl.set_click(ClickTrack::from_analysis(&analysis(), 48_000)).unwrap();
    ctl.detach_monitor(0).unwrap();
    assert_no_alloc(|| processor.process_f32(&mut out_f32, 2));
    assert!(out_f32.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
}

#[test]
fn recording_input_callback_never_allocates() {
    use joshua_engine::input::{InputControls, InputTap};
    use std::sync::Arc;
    let controls = Arc::new(InputControls::default());
    controls.set_routing(0, true);
    let (mon_tx, _mon_rx) = rtrb::RingBuffer::new(48_000);
    let clock = Arc::new(joshua_core::mixer::SharedState::default());
    let (mut tap, mut rx) = InputTap::new(Arc::clone(&controls), Some(mon_tx)).with_recorder(clock);
    controls.set_recording(true);
    let f32_buf = vec![0.25f32; 512 * 2];
    let i16_buf = vec![1_000i16; 333 * 8];
    for _ in 0..200 {
        assert_no_alloc(|| {
            tap.process(&f32_buf, 2);
            tap.process(&i16_buf, 8);
        });
        // The writer drains between callbacks.
        while rx.samples.pop().is_ok() {}
        while rx.markers.pop().is_ok() {}
    }
}
