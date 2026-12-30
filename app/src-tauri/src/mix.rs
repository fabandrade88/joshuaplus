//! Whole-mix actions: back to the song's original balance, and the
//! automatic balance of recorded takes against the original instruments.

use joshua_core::balance::{Profile, plan, timeline_frames};
use joshua_core::decode::decode_file;
use joshua_core::project::{DEFAULT_TAKE_ROOM, SongProject, TakeSettings, TrackSettings};
use joshua_core::security::resolve_within;
use joshua_core::separation::StemKind;
use joshua_core::tone::{TONE_BANDS, ToneProfile, match_take};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::{flush_and_project, with_song};
use crate::error::{ApiError, ApiResult};
use crate::player::apply_mix;
use crate::state::AppState;

/// The open song's mixer levels after a whole-mix change.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MixView {
    pub tracks: Vec<TrackSettings>,
    pub takes: Vec<TakeSettings>,
    pub song_gain_db: f32,
    pub song_muted: bool,
    pub master_gain_db: f32,
}

impl MixView {
    fn of(p: &SongProject) -> Self {
        Self {
            tracks: p.tracks.clone(),
            takes: p.takes.clone(),
            song_gain_db: p.song_gain_db,
            song_muted: p.song_muted,
            master_gain_db: p.master_gain_db,
        }
    }
}

/// What the automatic balance did with one take.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalancedTake {
    pub id: String,
    /// The original instrument it replaces (now muted), if one matched.
    pub stem: Option<StemKind>,
    pub gain_db: f32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceResult {
    pub mix: MixView,
    pub takes: Vec<BalancedTake>,
}

/// Every level back to the song as it came out of separation: stems, song,
/// takes and master at 0 dB, centred, nothing muted or soloed (takes get
/// `room`). The metronome is left alone.
fn reset(p: &mut SongProject, room: f32) {
    for t in &mut p.tracks {
        t.gain_db = 0.0;
        t.pan = 0.0;
        t.muted = false;
        t.solo = false;
    }
    for t in &mut p.takes {
        t.gain_db = 0.0;
        t.pan = 0.0;
        t.muted = false;
        t.solo = false;
        t.room = room;
        // As recorded; the tone match found earlier stays one knob away.
        t.tone = 0.0;
        t.body = 0.0;
    }
    p.song_gain_db = 0.0;
    p.song_muted = false;
    p.master_gain_db = 0.0;
}

#[tauri::command]
pub fn reset_mix(state: State<'_, AppState>) -> ApiResult<MixView> {
    let shared = state.shared().ok();
    with_song(&state, |song| {
        // On a phone takes begin dry, as they were recorded.
        reset(&mut song.project, if state.phone { 0.0 } else { DEFAULT_TAKE_ROOM });
        song.dirty = true;
        if let Some(s) = &shared {
            apply_mix(s, &song.project);
        }
        Ok(MixView::of(&song.project))
    })
}

/// Balances takes against the original instruments: each take matched to
/// the stem it plays gets that stem's level (with the gain the user gave the
/// stem and the song) and place in the stereo field, and that stem is muted.
/// Nothing else changes: other stems, mutes the user chose and takes left out
/// keep their settings. `takes`: the takes to balance (after recording, the
/// new ones), all when `None`. Analyses the song's files (a few seconds).
///
/// The phone app changes levels only, never the tone, and makes room: a take
/// that is too quiet for its fader gets the song turned down instead.
#[tauri::command]
pub async fn auto_balance(app: AppHandle, takes: Option<Vec<String>>) -> ApiResult<BalanceResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        if project.takes.is_empty() {
            return Err(ApiError::invalid("no takes to balance"));
        }
        let song_dir = ws.song_dir(&project.id)?;
        let limits = *ws.limits();
        let frames = timeline_frames(project.duration_secs);
        // One file at a time: only the small profiles stay in memory.
        let profile = |file: &str, offset: f64| -> ApiResult<Profile> {
            let buffer = decode_file(&resolve_within(&song_dir, file)?, &limits)?;
            Ok(Profile::analyse(&buffer, offset, frames))
        };
        let duration = project.duration_secs;
        let (stems, stem_tones) = stem_profiles(&song_dir, &limits, &project)?;
        let profiles = project.takes.iter().map(|t| profile(&t.file, t.offset_secs)).collect::<ApiResult<Vec<_>>>()?;
        let mut plan = plan(&stems, &profiles);
        if !state.phone {
            // The song's level stays the user's, so a take gets what its fader has.
            plan.takes.iter_mut().for_each(|t| t.gain_db = t.gain_db.min(MAX_TAKE_DB));
        }
        // Tone match of each balanced take against the stem it replaces.
        let chosen = |id: &str| takes.as_ref().is_none_or(|ids| ids.iter().any(|t| t == id));
        let curves = project
            .takes
            .iter()
            .zip(&plan.takes)
            .map(|(t, tp)| match tp.stem.and_then(|i| stem_tones.get(i)) {
                Some(stem) if chosen(&t.id) && !state.phone => {
                    let buffer = decode_file(&resolve_within(&song_dir, &t.file)?, &limits)?;
                    Ok(Some(match_take(&buffer, t.offset_secs, duration, stem)))
                }
                _ => Ok(None),
            })
            .collect::<ApiResult<Vec<_>>>()?;

        let shared = state.shared().ok();
        with_song(&state, |song| {
            let p = &mut song.project;
            let same = p.id == project.id
                && p.takes.len() == project.takes.len()
                && p.takes.iter().zip(&project.takes).all(|(a, b)| a.id == b.id);
            if !same {
                return Err(ApiError::invalid("the song changed while it was analysed"));
            }
            if state.phone {
                make_room(p, &plan, takes.as_deref());
            }
            let report = apply_plan(p, &plan, &curves, takes.as_deref());
            song.dirty = true;
            if let Some(s) = &shared {
                apply_mix(s, p);
            }
            Ok(BalanceResult { mix: MixView::of(p), takes: report })
        })
    })
    .await
    .map_err(|_| ApiError::new("internal", "balance crashed"))?
}

/// Balance and tone profiles of every stem (one file decoded at a time).
fn stem_profiles(
    song_dir: &std::path::Path,
    limits: &joshua_core::security::Limits,
    project: &SongProject,
) -> ApiResult<(Vec<Profile>, Vec<ToneProfile>)> {
    let frames = timeline_frames(project.duration_secs);
    Ok(project
        .tracks
        .iter()
        .map(|t| {
            let buffer = decode_file(&resolve_within(song_dir, &t.file)?, limits)?;
            Ok((Profile::analyse(&buffer, 0.0, frames), ToneProfile::analyse(&buffer, 0.0, project.duration_secs)))
        })
        .collect::<ApiResult<Vec<_>>>()?
        .into_iter()
        .unzip())
}

/// Finds the tone match of one take (the instrument it plays, as Balance
/// does) and switches it on, changing nothing else: level, pan and mutes
/// stay as the user set them. For takes recorded before tone matching.
#[tauri::command]
pub async fn match_tone(app: AppHandle, take: String) -> ApiResult<MixView> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        let t = project.takes.iter().find(|t| t.id == take).ok_or_else(|| ApiError::invalid("no such take"))?;
        let song_dir = ws.song_dir(&project.id)?;
        let limits = *ws.limits();
        let (stems, stem_tones) = stem_profiles(&song_dir, &limits, &project)?;
        let buffer = decode_file(&resolve_within(&song_dir, &t.file)?, &limits)?;
        let profile = Profile::analyse(&buffer, t.offset_secs, timeline_frames(project.duration_secs));
        let stem = plan(&stems, &[profile]).takes[0]
            .stem
            .ok_or_else(|| ApiError::new("no_match", "the take plays none of the song's instruments clearly"))?;
        let curve = match_take(&buffer, t.offset_secs, project.duration_secs, &stem_tones[stem]);
        let shared = state.shared().ok();
        with_song(&state, |song| {
            let p = &mut song.project;
            let stems = p.tracks.len();
            let j = p.takes.iter().position(|x| x.id == take).filter(|_| p.id == project.id);
            let j = j.ok_or_else(|| ApiError::invalid("the song changed while it was analysed"))?;
            p.takes[j].tone_eq = curve;
            p.takes[j].tone = 1.0;
            if let Some(ch) = shared.as_ref().and_then(|s| s.channels.get(stems + j)) {
                ch.set_tone(&p.takes[j].heard_tone());
            }
            song.dirty = true;
            Ok(MixView::of(p))
        })
    })
    .await
    .map_err(|_| ApiError::new("internal", "tone match crashed"))?
}

/// The highest level of a take.
const MAX_TAKE_DB: f32 = 12.0;

/// The level a take needs to stand in for its stem as the user hears it:
/// through the stem's own fader and the song's.
fn needed_db(p: &SongProject, tp: &joshua_core::balance::TakePlan) -> f32 {
    tp.gain_db + tp.stem.and_then(|i| p.tracks.get(i)).map_or(0.0, |s| s.gain_db) + p.song_gain_db
}

/// Turns the song down by what the chosen takes need beyond the highest level
/// of their faders.
fn make_room(p: &mut SongProject, plan: &joshua_core::balance::Plan, only: Option<&[String]>) {
    let chosen = |id: &String| only.is_none_or(|ids| ids.contains(id));
    let most = p.takes.iter().zip(&plan.takes).filter(|(t, _)| chosen(&t.id)).map(|(_, tp)| needed_db(p, tp));
    let missing = most.fold(0.0f32, |most, needed| most.max(needed - MAX_TAKE_DB));
    p.song_gain_db = (p.song_gain_db - missing).max(-96.0);
}

/// Applies a balance plan to the chosen takes (all when `only` is `None`).
/// Only those takes' level and pan change, and the stems they replace are
/// muted; nothing is ever unmuted or reset.
fn apply_plan(
    p: &mut SongProject,
    plan: &joshua_core::balance::Plan,
    curves: &[Option<[f32; TONE_BANDS]>],
    only: Option<&[String]>,
) -> Vec<BalancedTake> {
    let mut report = Vec::new();
    for (j, tp) in plan.takes.iter().enumerate() {
        let Some(take) = p.takes.get(j) else { break };
        if only.is_some_and(|ids| !ids.contains(&take.id)) {
            continue;
        }
        let gain = needed_db(p, tp).clamp(-96.0, MAX_TAKE_DB);
        let id = take.id.clone();
        let take = &mut p.takes[j];
        take.gain_db = gain;
        take.pan = tp.pan;
        // Matched: it also takes on the original instrument's tone.
        if let Some(curve) = curves.get(j).copied().flatten() {
            take.tone_eq = curve;
            take.tone = 1.0;
        }
        if let Some(stem) = tp.stem.and_then(|i| p.tracks.get_mut(i)) {
            stem.muted = true;
        }
        report.push(BalancedTake { id, stem: tp.stem.and_then(|i| p.tracks.get(i)).map(|s| s.stem), gain_db: gain });
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> SongProject {
        let track = |k| TrackSettings::new(k, format!("stems/{}.wav", k.as_str()));
        SongProject {
            schema_version: joshua_core::project::SCHEMA_VERSION,
            id: "song-0123abcd".into(),
            title: "Song".into(),
            source_file: "source.mp3".into(),
            sample_rate: 44_100,
            duration_secs: 60.0,
            separator: "spectral".into(),
            created_unix: 0,
            analysis: joshua_core::tempo::BeatAnalysis {
                bpm: 120.0,
                beats: vec![0.5, 1.0],
                beats_per_bar: 4,
                downbeat_phase: 0,
                confidence: 0.5,
                variable_tempo: false,
            },
            tracks: vec![track(StemKind::Vocals), track(StemKind::Drums), track(StemKind::Bass)],
            metronome: joshua_core::project::MetronomeSettings::default(),
            master_gain_db: 0.0,
            song_gain_db: 0.0,
            song_muted: false,
            metadata: joshua_core::metadata::SongMetadata::default(),
            has_cover: false,
            metadata_scanned: true,
            title_edited: false,
            folder: None,
            takes: vec![TakeSettings {
                id: "take-1".into(),
                name: "SPD-SX PRO".into(),
                file: "takes/take-1.wav".into(),
                offset_secs: 0.0,
                created_unix: 0,
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                room: DEFAULT_TAKE_ROOM,
                tone: 0.0,
                tone_eq: [0.0; joshua_core::tone::TONE_BANDS],
                body: 0.0,
            }],
            typed_bpm: None,
            freed_tracks: Vec::new(),
        }
    }

    #[test]
    fn balancing_never_unmutes_or_resets_what_the_user_set() {
        use joshua_core::balance::{Plan, TakePlan};
        let mut p = project();
        let mut second = p.takes[0].clone();
        second.id = "take-2".into();
        second.file = "takes/take-2.wav".into();
        second.muted = true;
        second.gain_db = -9.0;
        p.takes.push(second);
        p.tracks[0].muted = true; // the user muted the vocals
        p.tracks[1].gain_db = -4.0; // and turned the drums down
        p.tracks[2].gain_db = -2.0;
        p.song_gain_db = -1.0;
        let plan = Plan {
            stem_muted: vec![false, true, false],
            takes: vec![
                TakePlan { stem: Some(1), gain_db: 6.0, pan: -0.2 },
                TakePlan { stem: Some(2), gain_db: 3.0, pan: 0.0 },
            ],
        };
        // After recording, only the new take is balanced.
        let curve = [3.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0];
        let report = apply_plan(&mut p, &plan, &[Some(curve), Some(curve)], Some(&["take-1".to_string()]));
        assert_eq!((p.takes[0].tone_eq, p.takes[0].tone), (curve, 1.0), "the tone match is switched on");
        assert_eq!(p.takes[1].tone, 0.0, "not for takes left out");
        assert_eq!(report.len(), 1);
        assert_eq!(p.takes[0].gain_db, 6.0 - 4.0 - 1.0, "stem and song faders count");
        assert_eq!(p.takes[0].pan, -0.2);
        assert!(p.tracks[0].muted, "a stem the user muted stays muted");
        assert!(p.tracks[1].muted, "the replaced drums are muted");
        assert_eq!(p.tracks[1].gain_db, -4.0, "stem levels are left alone");
        assert!(!p.tracks[2].muted, "a stem no balanced take replaces is untouched");
        assert!(p.takes[1].muted && p.takes[1].gain_db == -9.0, "takes left out keep everything");
        // A huge correction stays within the channel limit.
        let loud = Plan { stem_muted: vec![false; 3], takes: vec![TakePlan { stem: None, gain_db: 40.0, pan: 0.0 }] };
        apply_plan(&mut p, &loud, &[None], None);
        assert_eq!(p.takes[0].gain_db, 12.0);
    }

    #[test]
    fn a_take_too_quiet_for_its_fader_gets_the_song_turned_down() {
        use joshua_core::balance::{Plan, TakePlan};
        let plan = |gain_db| Plan {
            stem_muted: vec![false, true, false],
            takes: vec![TakePlan { stem: Some(1), gain_db, pan: 0.0 }],
        };
        let mut p = project();
        // Pressed twice, it does not go on turning the song down.
        for _ in 0..2 {
            make_room(&mut p, &plan(18.0), None);
            apply_plan(&mut p, &plan(18.0), &[None], None);
            assert_eq!((p.song_gain_db, p.takes[0].gain_db), (-6.0, 12.0), "18 dB more than the song");
        }
        assert_eq!(p.takes[0].tone, 0.0);
        let mut p = project();
        make_room(&mut p, &plan(5.0), None);
        assert_eq!(p.song_gain_db, 0.0, "the fader is enough");
        make_room(&mut p, &plan(30.0), Some(&["another".to_string()]));
        assert_eq!(p.song_gain_db, 0.0, "not for takes left out");
    }

    #[test]
    fn reset_puts_every_level_back_but_leaves_the_click_alone() {
        let mut p = project();
        p.tracks[0].gain_db = -12.0;
        p.tracks[1].muted = true;
        p.tracks[2].solo = true;
        p.takes[0].gain_db = 6.0;
        p.takes[0].room = 0.9;
        p.takes[0].tone = 1.0;
        p.song_gain_db = -3.0;
        p.master_gain_db = -6.0;
        p.metronome.gain_db = -20.0;
        reset(&mut p, DEFAULT_TAKE_ROOM);
        assert!(p.tracks.iter().all(|t| t.gain_db == 0.0 && t.pan == 0.0 && !t.muted && !t.solo));
        assert!(p.takes.iter().all(|t| t.gain_db == 0.0 && t.room == DEFAULT_TAKE_ROOM && t.tone == 0.0));
        assert_eq!((p.song_gain_db, p.master_gain_db), (0.0, 0.0));
        assert_eq!(p.metronome.gain_db, -20.0);
    }
}
