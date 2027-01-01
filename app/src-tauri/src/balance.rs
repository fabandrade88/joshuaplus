//! The automatic balance of recorded takes against the original instruments,
//! and the tone match. Only the desktop app has them.

use joshua_core::balance::{Profile, plan, timeline_frames};
use joshua_core::decode::decode_file;
use joshua_core::project::{MAX_TAKE_DB, SongProject};
use joshua_core::security::resolve_within;
use joshua_core::separation::StemKind;
use joshua_core::tone::{TONE_BANDS, ToneProfile, match_take};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::{flush_and_project, with_song};
use crate::error::{ApiError, ApiResult};
use crate::level::{make_room, turn_down};
use crate::mix::MixView;
use crate::player::{apply_mix, build_session};
use crate::state::AppState;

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

/// Balances takes against the original instruments: each take matched to
/// the stem it plays gets that stem's level (with the gain the user gave the
/// stem and the song) and place in the stereo field, and that stem is muted.
/// Other stems, mutes the user chose and takes left out keep their settings;
/// if the peaks need room, the song and all takes go down by the same amount. `takes`: the takes to balance (after recording, the
/// new ones), all when `None`. Analyses the song's files (a few seconds).
#[tauri::command]
pub async fn auto_balance(app: AppHandle, takes: Option<Vec<String>>) -> ApiResult<BalanceResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, rate) = flush_and_project(&state)?;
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
        let plan = plan(&stems, &profiles);
        // Tone match of each balanced take against the stem it replaces.
        let chosen = |id: &str| takes.as_ref().is_none_or(|ids| ids.iter().any(|t| t == id));
        let curves = project
            .takes
            .iter()
            .zip(&plan.takes)
            .map(|(t, tp)| match tp.stem.and_then(|i| stem_tones.get(i)) {
                Some(stem) if chosen(&t.id) => {
                    let buffer = decode_file(&resolve_within(&song_dir, &t.file)?, &limits)?;
                    Ok(Some(match_take(&buffer, t.offset_secs, duration, stem)))
                }
                _ => Ok(None),
            })
            .collect::<ApiResult<Vec<_>>>()?;

        // A take that much louder needs room in the mix.
        let mut balanced = project.clone();
        apply_plan(&mut balanced, &plan, &curves, takes.as_deref());
        let (session, _) = build_session(&ws, &balanced, rate)?;
        let (_, down) = make_room(Box::new(session), &mut balanced, (0.0, duration))?;

        let shared = state.shared().ok();
        with_song(&state, |song| {
            let p = &mut song.project;
            let same = p.id == project.id
                && p.takes.len() == project.takes.len()
                && p.takes.iter().zip(&project.takes).all(|(a, b)| a.id == b.id);
            if !same {
                return Err(ApiError::invalid("the song changed while it was analysed"));
            }
            let report = apply_plan(p, &plan, &curves, takes.as_deref());
            turn_down(p, down);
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
        // The take stands in for the stem as the user hears it: through the
        // stem's own fader and the song's.
        let stem_gain = tp.stem.and_then(|i| p.tracks.get(i)).map_or(0.0, |s| s.gain_db);
        let gain = (tp.gain_db + stem_gain + p.song_gain_db).clamp(-96.0, MAX_TAKE_DB);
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
    use crate::mix::tests::project;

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
        assert_eq!(p.takes[0].gain_db, MAX_TAKE_DB);
    }
}
