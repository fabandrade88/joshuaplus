//! What the phone app asks the operating system for: the controls on the lock
//! screen, the share sheet, the microphone, and folders of other apps.
//!
//! On an iPhone these calls go to Swift. Anywhere else a stand-in answers, so
//! that the phone app can be tried in a window on a computer. Every function
//! may block: never call one from the main thread or the audio thread.
// Not everything here has a caller yet.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::{ApiError, ApiResult};

/// What the lock screen and Control Center show.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub title: String,
    pub artist: Option<String>,
    /// Image file of the cover.
    pub cover: Option<PathBuf>,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub playing: bool,
}

/// A button on the lock screen, on headphones or in a car, or an event the
/// system wants an audio app to follow.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "command", content = "seconds")]
pub enum RemoteCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    /// Jump to this position.
    Seek(f64),
}

/// A folder of another app that the user let Joshua+ read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedFolder {
    /// Opens the folder again after a restart. Means nothing to a person, and
    /// must not reach the log.
    pub bookmark: String,
    pub name: String,
}

/// An audio file in a picked folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderFile {
    /// Path inside the folder, with `/` between its parts.
    pub path: String,
    pub bytes: u64,
    pub modified_unix: u64,
}

fn unavailable() -> ApiError {
    ApiError::new("unavailable", "not available on this system")
}

/// Shows a song on the lock screen, or nothing.
pub fn set_now_playing(_app: &AppHandle, _song: Option<&NowPlaying>) -> ApiResult<()> {
    Ok(())
}

/// Registers who answers the buttons outside the app. Call it once.
pub fn on_remote_command(_app: &AppHandle, _handler: impl Fn(RemoteCommand) + Send + Sync + 'static) -> ApiResult<()> {
    Ok(())
}

/// Opens the system's share sheet for a file of the library.
pub fn share_file(_app: &AppHandle, _path: &Path) -> ApiResult<()> {
    Err(unavailable())
}

/// Whether the app may use the microphone. Asks the user the first time.
pub fn request_microphone(_app: &AppHandle) -> ApiResult<bool> {
    Ok(!cfg!(mobile))
}

/// Prepares the system's sound for recording while playing, or puts it back
/// to playing only.
pub fn set_recording_session(_app: &AppHandle, _recording: bool) -> ApiResult<()> {
    Ok(())
}

/// Lets the user choose a folder. `None` if they gave up.
pub fn pick_folder(_app: &AppHandle) -> ApiResult<Option<PickedFolder>> {
    Err(unavailable())
}

/// Audio files in a picked folder and the folders inside it.
pub fn list_folder(_app: &AppHandle, _bookmark: &str) -> ApiResult<Vec<FolderFile>> {
    Err(unavailable())
}

/// Copies one file of a picked folder to `to`, which must not exist yet.
/// Downloads it first if it is only in the cloud.
pub fn copy_from_folder(_app: &AppHandle, _bookmark: &str, _path: &str, _to: &Path) -> ApiResult<()> {
    Err(unavailable())
}
