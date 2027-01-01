//! A recording starts as loud as the song it was played to.
//!
//! A record is mastered and a recording is not: drums through an interface
//! came in 20 to 25 dB under the songs they were played to, and could hardly
//! be heard next to them. Only the faders of the mix are set, where the
//! musician sees and changes them. The recording itself stays as it arrived.
//!
//! Hits that loud need room that a mastered record does not leave. A
//! computer's output has no limiter, which would delay live instruments, so
//! the whole mix goes down as far as its peaks need: the song and its takes
//! by the same amount.

use std::sync::atomic::{AtomicBool, Ordering};

use joshua_core::Result;
use joshua_core::export::render_mix;
use joshua_core::master::LoudnessMeter;
use joshua_core::mixer::{METRONOME, Session};
use joshua_core::project::{MAX_TAKE_DB, SongProject};
use joshua_core::takes::TakeHistory;
use joshua_core::workspace::Workspace;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::{SongView, flush_and_project, load_song_blocking, load_song_with, with_song};
use crate::error::{ApiError, ApiResult};
use crate::mix::MixView;
use crate::player::{apply_mix, build_session};
use crate::recorder::Stopped;
use crate::state::{AppState, lock};

/// Under this loudness (LUFS) nothing was played: an input that was armed and
/// left alone would only bring its noise up.
const NOTHING_LUFS: f32 = -55.0;
/// A take goes down at most this far.
const MIN_TAKE_DB: f32 = -30.0;
/// The mix makes at most this much room. What is over that is left to the
/// soft clipper of the output.
const MAX_ROOM_DB: f32 = 12.0;

/// A part of the song in seconds.
type Span = (f64, f64);

/// What a part of the mix sounds like.
struct Heard {
    /// LUFS, `None` for silence.
    loudness: Option<f32>,
    /// Highest sample, 1 is full scale.
    peak: f32,
}

/// Plays `span` of the song with the faders of `mix`, without the click.
fn hear(session: Box<Session>, mix: &SongProject, span: Span) -> Result<(Box<Session>, Heard)> {
    let rate = session.sample_rate;
    #[allow(clippy::cast_possible_truncation)]
    let frame = |secs: f64| (secs * f64::from(rate)) as i64;
    let mut meter = LoudnessMeter::new(rate);
    let mut peak = 0.0f32;
    let session = render_mix(
        session,
        &|shared| {
            apply_mix(shared, mix);
            shared.channels[METRONOME].set_mute(true);
            shared.safety_clip.store(false, Ordering::Relaxed);
        },
        frame(span.0),
        frame(span.1),
        &mut |l, r| {
            meter.add(l, r);
            peak = l.iter().chain(r).fold(peak, |p, x| p.max(x.abs()));
            Ok(())
        },
        &|_| {},
        &AtomicBool::new(false),
    )?;
    Ok((session, Heard { loudness: meter.integrated(), peak }))
}

/// The song as the user hears it, without any take.
fn song_alone(project: &SongProject) -> SongProject {
    let mut mix = project.clone();
    mix.master_gain_db = 0.0;
    for take in &mut mix.takes {
        (take.muted, take.solo) = (true, false);
    }
    mix
}

/// Take `j` alone at 0 dB, with its room and tone.
fn take_alone(project: &SongProject, j: usize) -> SongProject {
    let mut mix = song_alone(project);
    for track in &mut mix.tracks {
        (track.muted, track.solo) = (true, false);
    }
    if let Some(take) = mix.takes.get_mut(j) {
        (take.muted, take.gain_db) = (false, 0.0);
    }
    mix
}

/// Sets the takes `ids` as loud as the song is while they play, and makes
/// room for them. Returns how far the song went down for that (dB), `None` if
/// there was nothing to set.
pub fn match_song(
    mut session: Box<Session>,
    project: &mut SongProject,
    ids: &[(String, Span)],
) -> Result<(Box<Session>, Option<f32>)> {
    let mut whole: Option<Span> = None;
    for (id, span) in ids {
        let Some(j) = project.takes.iter().position(|t| t.id == *id) else { continue };
        let (song, take);
        (session, song) = hear(session, &song_alone(project), *span)?;
        (session, take) = hear(session, &take_alone(project, j), *span)?;
        let (Some(song), Some(take)) = (song.loudness, take.loudness.filter(|l| *l > NOTHING_LUFS)) else { continue };
        project.takes[j].gain_db = tenth((song - take).clamp(MIN_TAKE_DB, MAX_TAKE_DB));
        whole = Some(whole.map_or(*span, |w| (w.0.min(span.0), w.1.max(span.1))));
    }
    let Some(span) = whole else { return Ok((session, None)) };
    let (session, down) = make_room(session, project, span)?;
    Ok((session, Some(down)))
}

/// Turns the song and its takes down together until the peaks of `span` fit,
/// and returns how far (dB).
pub fn make_room(session: Box<Session>, project: &mut SongProject, span: Span) -> Result<(Box<Session>, f32)> {
    let (session, heard) = hear(session, project, span)?;
    let over = 20.0 * heard.peak.max(1e-6).log10();
    let down = (over * 10.0).ceil().clamp(0.0, MAX_ROOM_DB * 10.0) / 10.0;
    turn_down(project, down);
    Ok((session, down))
}

/// The song and its takes `down` dB lower, as they stand to each other.
pub fn turn_down(project: &mut SongProject, down: f32) {
    for gain in std::iter::once(&mut project.song_gain_db).chain(project.takes.iter_mut().map(|t| &mut t.gain_db)) {
        *gain = tenth(*gain - down).max(-96.0);
    }
}

fn tenth(db: f32) -> f32 {
    (db * 10.0).round() / 10.0
}

/// Where in the song each take that plays lies.
pub fn spans(ws: &Workspace, song_id: &str) -> Result<Vec<(String, Span)>> {
    let takes = TakeHistory::open(ws, song_id)?.entries();
    Ok(takes
        .into_iter()
        .filter(|t| t.active)
        .map(|t| {
            let from = t.settings.offset_secs - f64::from(t.shift_ms) / 1_000.0;
            (t.settings.id, (from.max(0.0), from + t.length_secs))
        })
        .collect())
}

/// Opens the song again with what was just recorded, as loud as the song, and
/// says how far the song went down for it (see [`match_song`]). The automatic
/// balance, if it is on, gives the takes another level afterwards.
pub fn load_recorded(app: &AppHandle, state: &AppState, stopped: &Stopped) -> ApiResult<(SongView, Option<f32>)> {
    if !stopped.takes.is_empty() && !lock(&state.settings).auto_balance {
        let mut down = None;
        let levelled = load_song_with(app, &stopped.song_id, |ws, session, project| {
            let mut fresh = spans(ws, &project.id)?;
            fresh.retain(|(id, _)| stopped.takes.contains(id));
            let (session, by) = match_song(session, project, &fresh)?;
            down = by;
            Ok(session)
        });
        match levelled {
            Ok(song) => return Ok((song, down)),
            Err(e) => log::warn!("could not set the level of the recording: {e}"),
        }
    }
    Ok((load_song_blocking(app, &stopped.song_id)?, None))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelResult {
    pub mix: MixView,
    /// How far the song went down to make room (dB), `None` if no take has
    /// anything to hear.
    pub song_down_db: Option<f32>,
}

/// Sets every take that plays as loud as the song, as after recording.
#[tauri::command]
pub async fn level_takes(app: AppHandle) -> ApiResult<LevelResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, mut project, rate) = flush_and_project(&state)?;
        let before = project.clone();
        let heard: Vec<_> = spans(&ws, &project.id)?
            .into_iter()
            .filter(|(id, _)| project.takes.iter().any(|t| t.id == *id && !t.muted))
            .collect();
        let (session, _) = build_session(&ws, &project, rate)?;
        let (_, song_down_db) = match_song(Box::new(session), &mut project, &heard)?;
        let shared = state.shared().ok();
        with_song(&state, |song| {
            let p = &mut song.project;
            let same = p.id == before.id && p.takes.iter().map(|t| &t.id).eq(before.takes.iter().map(|t| &t.id));
            if !same {
                return Err(ApiError::invalid("the song changed while it was analysed"));
            }
            p.song_gain_db = project.song_gain_db;
            for (take, levelled) in p.takes.iter_mut().zip(&project.takes) {
                take.gain_db = levelled.gain_db;
            }
            song.dirty = true;
            if let Some(s) = &shared {
                apply_mix(s, &song.project);
            }
            Ok(LevelResult { mix: MixView::of(&song.project), song_down_db })
        })
    })
    .await
    .map_err(|_| ApiError::new("internal", "level crashed"))?
}

#[cfg(test)]
mod tests {
    use joshua_core::StereoBuffer;
    use joshua_core::metronome::ClickTrack;

    use super::*;
    use crate::mix::tests::project;

    const RATE: u32 = 48_000;
    const SECS: u32 = 6;
    const SPAN: Span = (0.0, SECS as f64);

    fn tone(level: f32) -> StereoBuffer {
        let wave = (0..RATE * SECS).map(|k| level * (std::f32::consts::TAU * 440.0 * k as f32 / RATE as f32).sin());
        StereoBuffer::from_mono(RATE, wave.collect()).unwrap()
    }

    /// Hits: loud and short, far under the song on average.
    fn hits(level: f32) -> StereoBuffer {
        let wave = (0..RATE * SECS).map(|k| {
            let t = (k % (RATE / 4)) as f32 / RATE as f32;
            level * (-t * 30.0).exp() * (std::f32::consts::TAU * 200.0 * t).sin()
        });
        StereoBuffer::from_mono(RATE, wave.collect()).unwrap()
    }

    fn session(p: &SongProject, stem: f32, takes: Vec<StereoBuffer>) -> Box<Session> {
        let stems = p.tracks.iter().map(|_| tone(stem)).collect();
        Box::new(Session::with_takes(RATE, stems, takes, ClickTrack::from_analysis(&p.analysis, RATE)))
    }

    fn dry(mut p: SongProject) -> SongProject {
        p.takes[0].room = 0.0;
        p
    }

    fn level_of(session: Box<Session>, mix: &SongProject) -> (Box<Session>, f32) {
        let (session, heard) = hear(session, mix, SPAN).unwrap();
        (session, heard.loudness.unwrap())
    }

    #[test]
    fn a_quiet_recording_starts_as_loud_as_a_loud_song() {
        let mut p = dry(project());
        p.takes[0].gain_db = 6.0; // what an earlier take left behind
        p.metronome.gain_db = -4.0;
        let ids = [(p.takes[0].id.clone(), SPAN)];
        let (session, down) = match_song(session(&p, 0.1, vec![hits(0.1)]), &mut p, &ids).unwrap();
        let down = down.unwrap();
        assert!(down > 1.0, "the hits need room: {down}");
        assert_eq!(p.song_gain_db, -down);
        assert!(p.tracks.iter().all(|t| t.gain_db == 0.0 && !t.muted), "the instruments are left alone");
        assert_eq!((p.master_gain_db, p.metronome.gain_db), (0.0, -4.0), "and so are the master and the click");

        let (session, song) = level_of(session, &song_alone(&p));
        let mut take = take_alone(&p, 0);
        take.takes[0].gain_db = p.takes[0].gain_db;
        let (session, take) = level_of(session, &take);
        assert!((song - take).abs() < 0.3, "song {song}, take {take}");
        let (session, all) = hear(session, &p, SPAN).unwrap();
        assert!(all.peak <= 1.0 && all.peak > 0.9, "peak {}", all.peak);

        // Nothing is left to do a second time.
        let once = p.clone();
        let (_, again) = match_song(session, &mut p, &ids).unwrap();
        assert!(again.unwrap() <= 0.1, "{again:?}");
        assert!((p.takes[0].gain_db - once.takes[0].gain_db).abs() <= 0.2);
    }

    #[test]
    fn a_song_that_leaves_room_stays_where_it_is() {
        let mut p = dry(project());
        p.song_gain_db = -20.0;
        let ids = [(p.takes[0].id.clone(), SPAN)];
        let (_, down) = match_song(session(&p, 0.3, vec![hits(0.5)]), &mut p, &ids).unwrap();
        assert_eq!((down, p.song_gain_db), (Some(0.0), -20.0));
        assert!(p.takes[0].gain_db < 0.0, "a recording that is louder goes down: {}", p.takes[0].gain_db);
    }

    #[test]
    fn an_input_nobody_played_and_a_silent_song_change_nothing() {
        let mut p = dry(project());
        let ids = [(p.takes[0].id.clone(), SPAN)];
        let before = p.clone();
        let (_, down) = match_song(session(&p, 0.3, vec![tone(0.000_5)]), &mut p, &ids).unwrap();
        assert_eq!((down, &p), (None, &before), "noise is not brought up");
        p.song_muted = true;
        let before = p.clone();
        let (_, down) = match_song(session(&p, 0.3, vec![hits(0.1)]), &mut p, &ids).unwrap();
        assert_eq!((down, &p), (None, &before), "there is nothing to be as loud as");
    }

    #[test]
    fn making_room_keeps_what_the_user_set_in_proportion() {
        let mut p = dry(project());
        (p.song_gain_db, p.takes[0].gain_db) = (-2.0, 9.0);
        turn_down(&mut p, 5.5);
        assert_eq!((p.song_gain_db, p.takes[0].gain_db), (-7.5, 3.5));
        p.takes[0].gain_db = -95.0;
        turn_down(&mut p, 5.5);
        assert_eq!(p.takes[0].gain_db, -96.0, "silent stays silent");
    }
}
