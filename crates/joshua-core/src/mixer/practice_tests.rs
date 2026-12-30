//! Practising at another speed or in another key.

use super::*;
use crate::metronome::plan_count_in;
use crate::practice::STEP;
use crate::tempo::BeatAnalysis;

const SR: u32 = 48_000;
const SPEEDS: [f32; 6] = [0.5, 0.7, 0.85, 1.15, 1.3, 1.5];

/// A beat every 0.4 s from 0.2 s on.
fn beats(secs: f64) -> BeatAnalysis {
    BeatAnalysis {
        bpm: 150.0,
        beats: (0..(secs / 0.4) as usize).map(|k| 0.2 + k as f64 * 0.4).collect(),
        beats_per_bar: 4,
        downbeat_phase: 0,
        confidence: 1.0,
        variable_tempo: false,
    }
}

fn frames(secs: f64) -> usize {
    (secs * f64::from(SR)) as usize
}

fn tone(hz: f64, secs: f64) -> Vec<f32> {
    let turn = std::f64::consts::TAU * hz / f64::from(SR);
    (0..frames(secs)).map(|i| (0.25 * (turn * i as f64).sin()) as f32).collect()
}

/// A short stroke on every beat.
fn strokes(secs: f64) -> Vec<f32> {
    let mut out = vec![0.0; frames(secs)];
    for beat in beats(secs).beats {
        for (i, s) in out[(beat * f64::from(SR)).round() as usize..].iter_mut().take(1_500).enumerate() {
            *s = 0.5 * (-(i as f32) / 250.0).exp() * (i as f32 * 0.9).cos();
        }
    }
    out
}

struct Player {
    mixer: Mixer,
    shared: SharedState,
}

impl Player {
    /// The tracks of a song; the ones in `steady` keep their key.
    fn new(tracks: Vec<Vec<f32>>, steady: &[usize]) -> Self {
        let secs = tracks[0].len() as f64 / f64::from(SR);
        let tracks = tracks.into_iter().map(|t| StereoBuffer::new(SR, t.clone(), t).unwrap()).collect();
        let session = Session::new(SR, tracks, ClickTrack::from_analysis(&beats(secs), SR));
        let mut mixer = Mixer::new();
        mixer.swap_session(Some(Box::new(session.for_practice(|i| steady.contains(&i)))));
        let shared = SharedState::default();
        shared.safety_clip.store(false, Ordering::Relaxed);
        shared.channels[METRONOME].set_mute(true);
        shared.play();
        Self { mixer, shared }
    }

    /// The left side of the next frames, in blocks as a phone asks for them.
    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * frames];
        out.chunks_mut(2 * 480).for_each(|block| self.mixer.render(&self.shared, block, 2));
        out.into_iter().step_by(2).collect()
    }

    fn click_only(mut self) -> Self {
        self.shared.channels[0].set_mute(true);
        self.shared.channels[METRONOME].set_mute(false);
        self.shared.set_click_voice(2);
        // The levels have settled when the song starts.
        self.shared.set_speed(1.0);
        self.render(480);
        self.shared.seek(0);
        self
    }
}

/// Level of a tone in `x`.
fn level(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im, mut weights) = (0.0, 0.0, 0.0);
    for (i, s) in x.iter().enumerate() {
        let along = std::f64::consts::TAU * i as f64;
        let weight = 0.5 - 0.5 * (along / x.len() as f64).cos();
        let phase = along * hz / f64::from(SR);
        re += weight * f64::from(*s) * phase.cos();
        im += weight * f64::from(*s) * phase.sin();
        weights += weight;
    }
    2.0 * re.hypot(im) / weights
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

/// Where a sound louder than `level` starts after at least 50 ms without.
fn starts(x: &[f32], level: f32) -> Vec<usize> {
    let mut quiet = usize::MAX / 2;
    let mut found = Vec::new();
    for (i, s) in x.iter().enumerate() {
        if s.abs() > level {
            if quiet > frames(0.05) {
                found.push(i);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    found
}

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_tone_keeps_its_pitch_and_level_at_every_speed() {
    for speed in SPEEDS {
        let mut player = Player::new(vec![tone(440.0, 6.0)], &[]);
        player.shared.set_speed(speed);
        let out = &player.render(frames(3.0))[frames(0.5)..];
        let (whole, tone) = (rms(out), level(out, 440.0) / 2f64.sqrt());
        assert!((whole / (0.25 / 2f64.sqrt()) - 1.0).abs() < 0.02, "speed {speed}: level {whole}");
        // What is not the tone is at least 40 dB below it.
        assert!((whole / tone - 1.0).abs() < 5e-5, "speed {speed}: {whole} and {tone}");
    }
}

#[test]
fn the_key_moves_by_semitones_and_drums_keep_theirs() {
    for (key, speed) in [(-6, 1.0), (-1, 0.7), (2, 1.0), (6, 1.3), (6, 0.5)] {
        let factor = 2f64.powf(f64::from(key) / 12.0);
        let mut player = Player::new(vec![tone(440.0, 8.0), tone(3_000.0, 8.0)], &[1]);
        player.shared.set_speed(speed);
        player.shared.set_key(key);
        let out = &player.render(frames(3.0))[frames(0.5)..];
        assert!((level(out, 440.0 * factor) / 0.25 - 1.0).abs() < 0.03, "key {key}: {}", level(out, 440.0 * factor));
        assert!((level(out, 3_000.0) / 0.25 - 1.0).abs() < 0.02, "key {key}");
        assert!(level(out, 440.0) < 0.002 && level(out, 3_000.0 * factor) < 0.002, "key {key}");
    }
}

#[test]
fn an_attack_keeps_its_shape_and_its_place() {
    for speed in SPEEDS {
        for steady in [&[0][..], &[]] {
            let mut player = Player::new(vec![strokes(8.0)], steady);
            player.shared.set_speed(speed);
            let out = player.render((frames(7.0) as f32 / speed) as usize);
            for (k, at) in starts(&out, 0.01).into_iter().enumerate() {
                let beat = (0.2 + 0.4 * k as f64) * f64::from(SR);
                let expected = beat / f64::from(speed);
                assert!((at as f64 - expected).abs() < 12.0, "speed {speed}, beat {k}: {at} not {expected}");
                let original = &strokes(8.0)[beat.round() as usize..][..480];
                let apart: Vec<f32> = original.iter().zip(&out[at..]).map(|(a, b)| a - b).collect();
                // The first 5 ms are the original, then comes what is stretched.
                assert!(
                    rms(&apart[..240]) < 0.01 * rms(original) && rms(&apart) < 0.08 * rms(original),
                    "speed {speed}, beat {k}: {}",
                    rms(&apart)
                );
            }
        }
    }
}

#[test]
fn the_click_is_on_the_beat_to_the_frame_over_a_whole_song() {
    let secs = 240.0;
    for speed in SPEEDS {
        let mut player = Player::new(vec![vec![0.0; frames(secs)]], &[]).click_only();
        player.shared.set_speed(speed);
        let out = player.render((frames(secs) as f64 / f64::from(speed)) as usize);
        let found = starts(&out, 0.0);
        assert_eq!(found.len(), beats(secs).beats.len(), "speed {speed}");
        // The click itself begins with a few quiet frames.
        let quiet = found[0] as f64 - 0.2 * f64::from(SR) / f64::from(speed);
        for (at, beat) in found.iter().zip(beats(secs).beats) {
            let expected = beat * f64::from(SR) / f64::from(speed) + quiet;
            assert!((*at as f64 - expected).abs() <= 1.5, "speed {speed}, {beat} s: {at} not {expected}");
        }
    }
}

#[test]
fn the_position_is_the_one_that_is_heard() {
    for (speed, key) in [(0.5, 0), (0.7, 3), (1.0, -4), (1.4, 0), (1.5, 6)] {
        let mut player = Player::new(vec![strokes(8.0)], &[]);
        player.shared.set_speed(speed);
        player.shared.set_key(key);
        let mut heard = Vec::new();
        for block in 0..frames(4.0) / 64 {
            let before = player.shared.position();
            let out = player.render(64);
            let at = out.iter().position(|s| s.abs() > 0.02);
            if let Some(at) = at.filter(|_| heard.last().is_none_or(|(b, _)| block > b + 100)) {
                heard.push((block, before as f64 + at as f64 * f64::from(speed)));
            }
        }
        assert!(heard.len() > 4, "speed {speed}");
        for (k, (_, position)) in heard.iter().enumerate() {
            let beat = (0.2 + 0.4 * k as f64) * f64::from(SR);
            // In another key an attack is heard up to 2 ms before.
            let early = if key == 0 { 24.0 } else { 110.0 };
            assert!(
                position - beat < 24.0 && beat - position < early,
                "speed {speed}, beat {k}: {position} not {beat}"
            );
        }
    }
}

#[test]
fn the_song_ends_when_its_last_frame_has_been_heard() {
    for (speed, key) in [(0.5, 0), (0.7, 6), (1.0, -6), (1.5, 0)] {
        let mut player = Player::new(vec![tone(300.0, 2.0)], &[]);
        player.shared.set_speed(speed);
        player.shared.set_key(key);
        let out = player.render(frames(5.0));
        let last = out.iter().rposition(|s| *s != 0.0).unwrap() as f64;
        assert!((last - frames(2.0) as f64 / f64::from(speed)).abs() < 4.0, "speed {speed}: {last}");
        assert!(player.shared.take_ended() && !player.shared.is_playing());
        assert_eq!(player.shared.position(), frames(2.0) as i64);
        // From the beginning again.
        player.shared.seek(0);
        player.shared.play();
        assert!(rms(&player.render(4_800)) > 0.1);
        assert!(!player.shared.take_ended());
    }
}

#[test]
fn a_loop_comes_around_at_the_new_speed_with_its_first_stroke_whole() {
    // Two beats, from just before one.
    let region = (frames(1.0) as i64 - 9, frames(1.8) as i64 - 9);
    for speed in SPEEDS {
        let mut player = Player::new(vec![strokes(8.0)], &[0]);
        player.shared.set_speed(speed);
        player.shared.set_loop(Some(region));
        player.shared.seek(region.0);
        let out = player.render(frames(9.0));
        let found = starts(&out, 0.01);
        let beat = 0.4 * f64::from(SR) / f64::from(speed);
        assert_eq!(found.len(), (frames(9.0) as f64 / beat).ceil() as usize, "speed {speed}");
        for (k, at) in found.iter().enumerate() {
            assert!((*at as f64 - 9.0 / f64::from(speed) - k as f64 * beat).abs() < 24.0, "speed {speed}, stroke {k}");
        }
        let position = player.shared.position();
        assert!((region.0..region.1).contains(&position), "{position}");
    }
}

#[test]
fn loops_past_the_end_behind_the_playhead_and_very_short_ones_go_on() {
    let mut player = Player::new(vec![tone(300.0, 3.0)], &[]);
    player.shared.set_speed(0.8);
    player.shared.set_loop(Some((frames(2.5) as i64, frames(9.0) as i64)));
    player.shared.seek(frames(2.4) as i64);
    assert!(rms(&player.render(frames(4.0))) > 0.1);
    player.shared.set_loop(Some((frames(0.5) as i64, frames(0.9) as i64)));
    player.render(frames(0.5));
    assert!((frames(0.5)..frames(0.9)).contains(&(player.shared.position() as usize)));
    player.shared.set_loop(Some((1_000, 1_003)));
    player.render(frames(0.5));
    assert!((1_000..1_003).contains(&player.shared.position()) && player.shared.is_playing());
    player.shared.set_loop(None);
    player.render(frames(0.5));
    assert!(player.shared.position() > 10_000, "it leaves the loop: {}", player.shared.position());
}

#[test]
fn the_count_in_has_the_new_speed_and_leads_into_the_music() {
    for speed in SPEEDS {
        let mut player = Player::new(vec![strokes(8.0)], &[0]).click_only();
        player.shared.channels[0].set_mute(false);
        player.shared.set_speed(speed);
        let start = frames(1.0) as i64;
        player.shared.seek(start);
        player.shared.arm_count_in(&plan_count_in(&beats(8.0), SR, start, 1).unwrap());
        let beat = 0.4 * f64::from(SR) / f64::from(speed);
        let counted = player.render((3.9 * beat) as usize);
        assert_eq!(player.shared.position(), start, "the song waits");
        assert!(player.shared.counting_in());
        let out = [counted, player.render((4.0 * beat) as usize)].concat();
        let found = starts(&out, 0.01);
        assert_eq!(found.len(), 8, "speed {speed}: four counted and four in the song");
        for (k, at) in found.iter().enumerate() {
            assert!((*at as f64 - found[0] as f64 - k as f64 * beat).abs() < 24.0, "speed {speed}, beat {k}");
        }
        assert!(!player.shared.counting_in());
    }
}

#[test]
fn changes_while_it_plays_make_no_gap_and_no_click() {
    let mut player = Player::new(vec![tone(220.0, 60.0), tone(330.0, 60.0)], &[1]);
    let usual = largest_step(&player.render(frames(0.5)));
    let mut out = Vec::new();
    // In and out of the song's own speed and key, and up and down between.
    let changes =
        [(0.7, 0), (0.75, 0), (0.75, 3), (1.0, 3), (1.0, 0), (1.3, 0), (1.3, -5), (0.5, 6), (1.0, 0), (1.05, 1)];
    for (speed, key) in changes.into_iter().cycle().take(30) {
        player.shared.set_speed(speed);
        player.shared.set_key(key);
        out.extend(player.render(9_000));
    }
    // Six semitones up, a tone moves faster by the factor 1.41.
    assert!(largest_step(&out) < 1.6 * usual, "{} and {usual}", largest_step(&out));
    // Two tones beat: 10 ms can be quiet, 30 ms cannot.
    let quietest = out.chunks(1_440).map(rms).fold(f64::MAX, f64::min);
    assert!(quietest > 0.05, "{quietest}");
    assert_eq!(player.shared.underruns(), 0);
}

#[test]
fn a_dragged_slider_never_loses_the_place() {
    let mut player = Player::new(vec![strokes(60.0)], &[0]).click_only();
    player.shared.channels[0].set_mute(false);
    let mut out = Vec::new();
    for k in 0..2_000 {
        player.shared.set_speed(1.0 + 0.5 * (k as f32 * 0.05).sin());
        out.extend(player.render(480));
    }
    // The stroke and the click of a beat are heard as one.
    let found = starts(&out, 0.01);
    let beats = (player.shared.position() as f64 / f64::from(SR) - 0.2) / 0.4;
    assert!((found.len() as f64 - beats).abs() < 1.5, "{} strokes in {beats} beats", found.len());
}

#[test]
fn levels_are_heard_a_moment_later_and_jumps_at_once() {
    let mut player = Player::new(vec![tone(440.0, 20.0)], &[]);
    player.shared.set_speed(0.7);
    player.render(frames(0.5));
    player.shared.channels[0].set_mute(true);
    player.render(frames(0.13));
    assert!(rms(&player.render(480)) < 1e-4);
    player.shared.channels[0].set_mute(false);
    player.render(frames(0.13));
    assert!(rms(&player.render(4_800)) > 0.17);
    // A jump and a pause are immediate.
    player.shared.seek(frames(9.0) as i64);
    player.render(480);
    let expected = frames(9.0) as f64 + 480.0 * 0.7;
    assert!((player.shared.position() as f64 - expected).abs() <= 1.0);
    player.shared.pause();
    assert!(player.render(480).iter().all(|s| *s == 0.0));
    let paused = player.shared.position();
    player.shared.play();
    assert!(rms(&player.render(480)) > 0.1, "it goes on at once");
    assert!((player.shared.position() - paused - 336).abs() <= 1);
}

#[test]
fn recordings_get_no_place_in_a_song_at_another_speed() {
    let mut player = Player::new(vec![tone(440.0, 3.0)], &[]);
    for (speed, key, known) in [(1.0, 0, true), (0.7, 0, false), (1.0, 2, false), (1.0, 0, true)] {
        player.shared.set_speed(speed);
        player.shared.set_key(key);
        player.render(4_800);
        let from = player.shared.position();
        player.render(480);
        player.shared.note_output(from, 480, 1_000_000_000, SR);
        assert_eq!(player.shared.song_at(1_000_000_000).is_some(), known, "speed {speed}, key {key}");
    }
}

#[test]
fn only_a_song_made_for_it_can_be_practised() {
    let session =
        || Session::new(SR, vec![StereoBuffer::new(SR, tone(440.0, 1.0), tone(440.0, 1.0)).unwrap()], no_click());
    let render = |speed: f32, key: i32| {
        let (mut mixer, shared) = (Mixer::new(), SharedState::default());
        mixer.swap_session(Some(Box::new(session())));
        shared.set_speed(speed);
        shared.set_key(key);
        shared.play();
        let mut out = vec![0.0; 2 * STEP * 9];
        mixer.render(&shared, &mut out, 2);
        out
    };
    assert!(render(1.0, 0) == render(0.6, 5));
}

fn no_click() -> ClickTrack {
    ClickTrack::from_analysis(&BeatAnalysis { beats: Vec::new(), ..beats(1.0) }, SR)
}

#[test]
fn settings_are_kept_in_range() {
    let shared = SharedState::default();
    assert!(shared.is_original());
    for (asked, set) in [(0.1, 0.5), (9.0, 1.5), (f32::NAN, 1.0), (f32::INFINITY, 1.0), (0.85, 0.85)] {
        shared.set_speed(asked);
        assert_eq!(shared.speed(), set);
    }
    for (asked, set) in [(-99, -6), (i32::MAX, 6), (3, 3)] {
        shared.set_key(asked);
        assert_eq!(shared.key(), set);
    }
}
