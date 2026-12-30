//! Practising in the phone app: the open song slower or faster, or in another
//! key, while it plays (the sound is made in [`joshua_core::practice`]).
//!
//! Speed and key stay while the song is open. Another song begins as it is,
//! and nothing is written into the project: exports, videos and the desktop
//! app never hear of it.
//!
//! A recording is lined up with the song as it is. So the song goes back to
//! its own speed and key when one starts, and keeps them until it ends.

use joshua_core::mixer::SharedState;
use joshua_core::practice::{MAX_KEY, SPEEDS};
use tauri::AppHandle;

use crate::commands::with_song;
use crate::error::{ApiError, ApiResult};
use crate::phone::phone_state;
use crate::state::{AppState, lock};

/// Plays the open song at `speed` (1 is its own) and `key` semitones higher.
/// What is in force comes back with every `transport` event.
#[tauri::command]
pub fn set_practice(app: AppHandle, speed: f32, key: i32) -> ApiResult<()> {
    practise(&*phone_state(&app)?, speed, key)
}

fn practise(state: &AppState, speed: f32, key: i32) -> ApiResult<()> {
    if !SPEEDS.contains(&speed) || !(-MAX_KEY..=MAX_KEY).contains(&key) {
        return Err(ApiError::invalid("no such speed or key"));
    }
    let shared = state.shared()?;
    with_song(state, |_| Ok(()))?;
    // Held until the values are set: a recording may start at this moment.
    let recording = lock(&state.recording);
    if recording.is_some() {
        return Err(ApiError::new("recording", "stop the recording first"));
    }
    shared.set_speed(speed);
    shared.set_key(key);
    Ok(())
}

/// The song at its own speed and key.
pub fn play_as_it_is(shared: &SharedState) {
    shared.set_speed(1.0);
    shared.set_key(0);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use joshua_core::audio::StereoBuffer;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::separation::StemFormat;
    use joshua_core::wav::write_stereo_wav;

    use super::*;
    use crate::jobs::JobQueue;
    use crate::recorder;
    use crate::state::LoadedSong;

    /// The phone app with a song open.
    fn phone(dir: &std::path::Path) -> (AppState, Arc<SharedState>) {
        let state = AppState::new(dir.join("settings.json"), dir.join("models"), JobQueue::default(), true);
        state.open_phone_library(&dir.join("ws")).unwrap();
        let shared = Arc::new(SharedState::default());
        *state.shared.write().unwrap() = Some(Arc::clone(&shared));
        assert!(practise(&state, 0.7, 0).is_err() && shared.is_original(), "no song is open");
        let wav = dir.join("song.wav");
        write_stereo_wav(&wav, &StereoBuffer::silent(8_000, 16_000).unwrap()).unwrap();
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &false.into(),
        };
        let project = import_song(&state.workspace().unwrap(), &wav, &opts).unwrap();
        *lock(&state.current) = Some(LoadedSong { project, dirty: false, superseded: false, session_rate: 8_000 });
        (state, shared)
    }

    #[test]
    fn only_speeds_and_keys_that_exist_are_taken() {
        let dir = tempfile::tempdir().unwrap();
        let (state, shared) = phone(dir.path());
        for (speed, key) in [(0.5, -6), (1.5, 6), (0.73, 2)] {
            practise(&state, speed, key).unwrap();
            assert_eq!((shared.speed(), shared.key()), (speed, key));
        }
        for (speed, key) in
            [(0.49, 0), (1.51, 0), (-1.0, 0), (f32::NAN, 0), (f32::INFINITY, 0), (1.0, 7), (1.0, i32::MIN)]
        {
            assert!(practise(&state, speed, key).is_err());
            assert_eq!((shared.speed(), shared.key()), (0.73, 2), "nothing changes");
        }
    }

    #[test]
    fn a_recording_is_always_at_the_speed_and_key_of_the_song() {
        let dir = tempfile::tempdir().unwrap();
        let (state, shared) = phone(dir.path());
        practise(&state, 0.7, 3).unwrap();
        recorder::arm(&state, true).unwrap();
        assert!(shared.is_original());
        assert_eq!(practise(&state, 0.7, 0).unwrap_err().code, "recording");
        assert!(shared.is_original(), "until it ends");
        *lock(&state.recording) = None;
        practise(&state, 0.7, 0).unwrap();
    }
}
