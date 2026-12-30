//! The phone app: the same backend with a library of its own, a lighter AI
//! session and songs that come from the system's file picker.

use std::path::{Path, PathBuf};

use joshua_core::import::{copy_stream, take_copy};
use joshua_core::peaks::{MAX_BUCKETS, loudness_of_file};
use joshua_core::security::resolve_within;
use joshua_core::stems::free_stems;
use joshua_core::workspace::Workspace;
use tauri::{AppHandle, Manager};
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::error::{ApiError, ApiResult};
use crate::jobs::{MAX_FILES_PER_REQUEST, Origin};
use crate::state::{AppState, lock};

/// Steps per second of a song's loudness: a few for every beat.
const LOUDNESS_RATE: f64 = 10.0;

/// Bundle identifier of the phone app.
const IDENTIFIER: &str = "app.joshuaplus.mobile";

/// Whether this is the phone app: on a phone, or in a phone-sized window on
/// a computer (`pnpm phone`), where it can be tried without a phone.
pub fn is_phone(app: &AppHandle) -> bool {
    cfg!(mobile) || app.config().identifier == IDENTIFIER
}

/// The phone app's library. Phones have no folder to choose: it is the app's
/// own documents folder, which the iPhone also shows in its Files app. It is
/// looked up on every start because an app update can move it.
pub fn library_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    if cfg!(mobile) { app.path().document_dir() } else { Ok(app.path().app_data_dir()?.join("library")) }
}

/// Imports what the system's file picker returned: a path, a `file://`
/// address (iPhone) or a `content://` one (Android).
#[tauri::command]
pub async fn import_picked(app: AppHandle, files: Vec<String>) -> ApiResult<Vec<u64>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let ws = state.workspace()?;
        if !state.phone || files.len() > MAX_FILES_PER_REQUEST {
            return Err(ApiError::invalid("cannot import these files"));
        }
        let mut ids = Vec::with_capacity(files.len());
        let mut failed = None;
        for picked in &files {
            match local_file(&app, &ws, picked) {
                Ok((path, origin)) => ids.extend(state.jobs.enqueue(&app, path, None, origin)),
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        // One bad file does not hold back the others, but it is reported.
        failed.map_or(Ok(ids), Err)
    })
    .await
    .map_err(|_| ApiError::new("internal", "import crashed"))?
}

/// Separates the instruments of a song of the library.
#[tauri::command]
pub async fn separate_song(app: AppHandle, id: String) -> ApiResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = phone_state(&app)?;
        if state.needs_model() {
            return Err(ApiError::new("model_missing", "studio engine not installed"));
        }
        let song = state.workspace()?.load_project(&id)?;
        if !song.is_separated() {
            state.jobs.enqueue_separation(&app, &song);
        }
        Ok(())
    })
    .await
    .map_err(|_| ApiError::new("internal", "separation crashed"))?
}

/// Deletes the separated instruments of a song to free their space. The
/// song, its recordings and its mix stay (see [`joshua_core::stems`]).
#[tauri::command]
pub async fn free_song_space(app: AppHandle, id: String) -> ApiResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = phone_state(&app)?;
        if crate::recorder::is_recording(&state) {
            return Err(ApiError::new("recording", "stop the recording first"));
        }
        let ws = state.workspace()?;
        // Not while a song is being loaded from those files.
        let _loading = lock(&state.load_lock);
        crate::ticker::flush_dirty(&state);
        let mut current = lock(&state.current);
        free_stems(&ws, &id)?;
        if let Some(open) = current.as_mut().filter(|s| s.project.id == id) {
            open.superseded = true; // the app opens it again
        }
        Ok(())
    })
    .await
    .map_err(|_| ApiError::new("internal", "freeing space crashed"))?
}

/// How loud a song is from its start to its end, in equal steps, for the
/// chart of its bars. It describes the imported file, whatever the mixer is
/// set to: that one is there for every song and has to be read only once.
#[tauri::command]
pub async fn song_loudness(app: AppHandle, id: String) -> ApiResult<Vec<u8>> {
    tauri::async_runtime::spawn_blocking(move || {
        let ws = phone_state(&app)?.workspace()?;
        let song = ws.load_project(&id)?;
        let source = resolve_within(&ws.song_dir(&id)?, &song.source_file)?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (song.duration_secs * LOUDNESS_RATE).ceil() as usize;
        Ok(loudness_of_file(&source, ws.limits(), song.duration_secs, steps.min(MAX_BUCKETS))?)
    })
    .await
    .map_err(|_| ApiError::new("internal", "reading the song crashed"))?
}

/// Opens the system's share sheet for an exported file.
#[tauri::command]
pub async fn share_export(app: AppHandle, path: String) -> ApiResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = crate::commands::export_file(&*phone_state(&app)?, &path)?;
        crate::native::share_file(&app, &file)
    })
    .await
    .map_err(|_| ApiError::new("internal", "sharing crashed"))?
}

/// The desktop app separates every song it imports and has more ways to
/// change an open one, so these commands are the phone app's only.
pub fn phone_state(app: &AppHandle) -> ApiResult<tauri::State<'_, AppState>> {
    let state = app.state::<AppState>();
    if state.phone { Ok(state) } else { Err(ApiError::invalid("only in the phone app")) }
}

/// A picked song as a file that can be opened by its path.
fn local_file(app: &AppHandle, ws: &Workspace, picked: &str) -> ApiResult<(PathBuf, Origin)> {
    if let Some(path) = file_path(picked) {
        if is_picker_copy(app, &path) {
            return Ok((take_copy(ws, &path)?, Origin::Copy));
        }
        return Ok((path, Origin::Chosen));
    }
    let url = tauri::Url::parse(picked).map_err(|_| ApiError::invalid("not a file"))?;
    let name = shared_name(&url);
    let mut read = OpenOptions::new();
    read.read(true);
    let file = app.fs().open(url, read).map_err(|e| ApiError::new("io", e.kind().to_string()))?;
    Ok((copy_stream(ws, file, &name)?, Origin::Copy))
}

/// The path in `picked`, if it is one (plain or as a `file://` address).
fn file_path(picked: &str) -> Option<PathBuf> {
    let path = Path::new(picked);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    tauri::Url::parse(picked).ok().filter(|u| u.scheme() == "file")?.to_file_path().ok()
}

/// The iPhone's picker hands over a copy in the app's temporary folder, and
/// iOS deletes it when it likes, so it is taken at once. On a computer the
/// picker returns the user's own file, which is never touched.
fn is_picker_copy(app: &AppHandle, path: &Path) -> bool {
    let temporary = [Some(std::env::temp_dir()), app.path().cache_dir().ok()];
    cfg!(mobile) && temporary.iter().flatten().any(|dir| joshua_core::security::ensure_inside(dir, path).is_ok())
}

/// File name at the end of a `content://` address, whose document id is
/// percent-encoded as a whole (`primary%3AMusic%2FSong.mp3`).
fn shared_name(url: &tauri::Url) -> String {
    let id = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let id = percent_encoding::percent_decode_str(id).decode_utf8_lossy();
    id.rsplit(['/', ':']).next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::shared_name;

    #[cfg(unix)]
    #[test]
    fn picked_files_are_recognised_as_paths_or_addresses() {
        use super::file_path;
        use std::path::Path;
        let song = Some(Path::new("/tmp/Minha Canção.mp3"));
        assert_eq!(file_path("/tmp/Minha Canção.mp3").as_deref(), song);
        assert_eq!(file_path("file:///tmp/Minha%20Can%C3%A7%C3%A3o.mp3").as_deref(), song);
        assert_eq!(file_path("content://media/external/audio/12"), None);
        assert_eq!(file_path("song.mp3"), None);
        assert_eq!(file_path("https://example.com/song.mp3"), None);
    }

    #[test]
    fn shared_songs_keep_their_file_name() {
        let name = |url: &str| shared_name(&tauri::Url::parse(url).unwrap());
        assert_eq!(
            name("content://com.android.externalstorage.documents/document/primary%3AMusic%2FAsa%20Branca.mp3"),
            "Asa Branca.mp3"
        );
        assert_eq!(name("content://com.android.providers.media.documents/document/audio%3A1234"), "1234");
        assert_eq!(name("content://media"), "");
    }
}
