//! The mix as a whole, and back to the song's original levels.

use joshua_core::project::{DEFAULT_TAKE_ROOM, SongProject, TakeSettings, TrackSettings};
use serde::Serialize;
use tauri::State;

use crate::commands::with_song;
use crate::error::ApiResult;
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
    pub fn of(p: &SongProject) -> Self {
        Self {
            tracks: p.tracks.clone(),
            takes: p.takes.clone(),
            song_gain_db: p.song_gain_db,
            song_muted: p.song_muted,
            master_gain_db: p.master_gain_db,
        }
    }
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

#[cfg(test)]
pub mod tests {
    use joshua_core::separation::StemKind;

    use super::*;

    pub fn project() -> SongProject {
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
