//! Converts instruments that were stored as WAV to FLAC, when the user asks
//! for it. The sound stays the same to the ear and takes a quarter of the
//! space.

use std::sync::atomic::{AtomicBool, Ordering};

use joshua_core::stems::{copy_to_flac, rename_tracks, wav_stems_bytes};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, lock};

/// Only one conversion runs at a time.
static CONVERTING: AtomicBool = AtomicBool::new(false);

/// Instruments stored as WAV.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WavStems {
    pub songs: usize,
    pub bytes: u64,
}

/// Payload of `convert-progress`.
#[derive(Debug, Clone, Copy, Serialize)]
struct Progress {
    done: usize,
    total: usize,
}

/// Songs with WAV instruments, and the space these take.
fn wav_songs(state: &AppState) -> ApiResult<Vec<(String, u64)>> {
    let ws = state.workspace()?;
    let songs = ws.list_songs()?;
    let sizes = songs.into_iter().filter_map(|s| {
        let bytes = ws.load_project(&s.id).map_or(0, |p| wav_stems_bytes(&ws, &p));
        (bytes > 0).then_some((s.id, bytes))
    });
    Ok(sizes.collect())
}

#[tauri::command]
pub async fn get_wav_stems(app: AppHandle) -> ApiResult<WavStems> {
    tauri::async_runtime::spawn_blocking(move || {
        let songs = wav_songs(&app.state::<AppState>())?;
        Ok(WavStems { songs: songs.len(), bytes: songs.iter().map(|(_, b)| b).sum() })
    })
    .await
    .map_err(|_| ApiError::new("internal", "storage scan crashed"))?
}

/// Converts the instruments of every song. Stops before the next song if a
/// recording starts; what is left can be converted later.
#[tauri::command]
pub async fn convert_wav_stems(app: AppHandle) -> ApiResult<()> {
    if CONVERTING.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let result = tauri::async_runtime::spawn_blocking(move || convert_all(&app)).await;
    CONVERTING.store(false, Ordering::Release);
    result.map_err(|_| ApiError::new("internal", "conversion crashed"))?
}

fn convert_all(app: &AppHandle) -> ApiResult<()> {
    let state = app.state::<AppState>();
    let songs = wav_songs(&state)?;
    let total = songs.len();
    let mut problem = None;
    for (done, (id, _)) in songs.iter().enumerate() {
        let _ = app.emit("convert-progress", Progress { done, total });
        if crate::recorder::is_recording(&state) {
            break;
        }
        // One damaged song does not hold back the others.
        if let Err(e) = convert(&state, id) {
            log::warn!("could not convert a song: {}", e.message);
            problem.get_or_insert(e);
        }
    }
    let _ = app.emit("library-changed", ());
    problem.map_or(Ok(()), Err)
}

fn convert(state: &AppState, id: &str) -> ApiResult<()> {
    let ws = state.workspace()?;
    let Some(copies) = copy_to_flac(&ws, id)? else { return Ok(()) };
    // Not while a song is being loaded from those files.
    let _loading = lock(&state.load_lock);
    crate::ticker::flush_dirty(state);
    let mut current = lock(&state.current);
    let files = copies.publish(&ws)?;
    if let Some(open) = current.as_mut().filter(|s| s.project.id == id) {
        rename_tracks(&mut open.project, &files);
    }
    Ok(())
}
