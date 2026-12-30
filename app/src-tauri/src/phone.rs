//! The phone app: the same backend with a library of its own, a lighter AI
//! session and songs that come from the system's file picker.

use std::path::{Path, PathBuf};
use std::time::Duration;

use joshua_core::import::take_copy;
use joshua_core::peaks::{MAX_BUCKETS, loudness_of_file};
use joshua_core::security::resolve_within;
use joshua_core::stems::free_stems;
use joshua_core::workspace::Workspace;
use tauri::{AppHandle, Manager};

use crate::error::{ApiError, ApiResult};
use crate::jobs::{MAX_FILES_PER_REQUEST, Origin};
use crate::limits::Limits;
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

/// The phone app's library. Phones have no folder to choose. On an iPhone it is
/// the app's own documents folder, which its Files app shows too, and which is
/// looked up on every start because an app update can move it. Android has no
/// such folder: what other apps may see there is on slower storage that can be
/// missing, so the library is in the app's private files.
pub fn library_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    let own = app.path().app_data_dir();
    if cfg!(target_os = "ios") {
        app.path().document_dir()
    } else if cfg!(target_os = "android") {
        Ok(own?.join("files").join("library")) // `SharedFiles` shares from here
    } else {
        Ok(own?.join("library"))
    }
}

/// How long an export stays where nobody can see it. An app that it was shared
/// with, such as a mail waiting to be sent, may read it later.
const EXPORTS_STAY: Duration = Duration::from_secs(24 * 3600);

/// Deletes old exports on Android. Nobody can see the Exports folder there, and
/// it would only grow: what the user wants to keep is saved from the share
/// sheet.
pub fn clear_exports(state: &AppState) {
    if !cfg!(target_os = "android") {
        return;
    }
    let Ok(dir) = state.export_dir() else { return };
    if let Err(e) = delete_older(&dir, EXPORTS_STAY) {
        log::warn!("could not delete old exports: {}", e.kind());
    }
}

fn delete_older(dir: &Path, age: Duration) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let old = entry.metadata()?.modified()?.elapsed().is_ok_and(|passed| passed > age);
        if old && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Imports what the system's file picker returned: a path, a `file://`
/// address (iPhone) or a `content://` one (Android).
#[tauri::command]
pub async fn import_picked(app: AppHandle, files: Vec<String>) -> ApiResult<Vec<u64>> {
    tauri::async_runtime::spawn_blocking(move || import_all(&app, &files))
        .await
        .map_err(|_| ApiError::new("internal", "import crashed"))?
}

fn import_all(app: &AppHandle, files: &[String]) -> ApiResult<Vec<u64>> {
    let state = app.state::<AppState>();
    let ws = state.workspace()?;
    if !state.phone || files.len() > MAX_FILES_PER_REQUEST {
        return Err(ApiError::invalid("cannot import these files"));
    }
    let mut ids = Vec::with_capacity(files.len());
    let mut failed = None;
    for picked in files {
        match local_file(app, &ws, picked) {
            Ok((path, origin)) => ids.extend(state.jobs.enqueue(app, path, None, origin)),
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    // One bad file does not hold back the others, but it is reported.
    failed.map_or(Ok(ids), Err)
}

/// Imports songs that another app handed over ("Share", "Open with").
#[cfg(mobile)]
pub fn import_opened(app: &AppHandle, addresses: Vec<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        for address in addresses {
            if let Err(e) = import_all(&app, std::slice::from_ref(&address)) {
                log::warn!("a song from another app was not imported: {e}");
                let name = crate::native::file_name(&app, &address).unwrap_or_default();
                app.state::<AppState>().jobs.refuse(&app, &name, e);
            }
        }
    });
}

/// What separating takes at its peak (1.67 GB measured on an iPhone, with a
/// 4:10 song), less what the app has in use before.
const SEPARATION_BYTES: u64 = 1_550_000_000;

/// Refuses to separate where the system would close the app for the memory it
/// takes. Everything else works there.
pub fn check_memory(app: &AppHandle) -> ApiResult<()> {
    if !app.state::<AppState>().phone {
        return Ok(());
    }
    let free = crate::native::free_memory(app)?;
    log::info!("memory for separating: {} MB", free / 1_000_000);
    if free < SEPARATION_BYTES { Err(ApiError::new("low_memory", "not enough memory to separate")) } else { Ok(()) }
}

/// Separates the instruments of a song of the library.
#[tauri::command]
pub async fn separate_song(app: AppHandle, id: String) -> ApiResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = phone_state(&app)?;
        check_memory(&app)?;
        if state.needs_model() {
            return Err(ApiError::new("model_missing", "studio engine not installed"));
        }
        let ws = state.workspace()?;
        let song = ws.load_project(&id)?;
        if song.is_separated() {
            return Ok(());
        }
        state.jobs.enqueue_separation(&app, &ws, &song, Limits::of(state.phone))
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
    Ok((crate::native::take_picked(app, ws, picked)?, Origin::Copy))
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

#[cfg(test)]
mod tests {
    use super::delete_older;
    use std::time::Duration;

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
    fn only_old_exports_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old.wav"), dir.path().join("new.wav"));
        let then = std::time::SystemTime::now() - Duration::from_secs(100);
        std::fs::File::create(&old).unwrap().set_modified(then).unwrap();
        std::fs::write(&new, b"x").unwrap();
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        delete_older(dir.path(), Duration::from_secs(50)).unwrap();
        assert!(!old.exists() && new.exists() && dir.path().join("folder").exists());
    }
}
