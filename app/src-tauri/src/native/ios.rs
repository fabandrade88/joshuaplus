//! The iPhone's answers: each one is a method of `PhonePlugin.swift`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use joshua_core::security::ALLOWED_EXTENSIONS;
use joshua_phone::Phone;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tauri::ipc::Channel;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::{AppHandle, Manager, Wry};

use super::{
    AudioInput, CameraEvent, CameraView, Event, FilmCount, FilmRange, FolderFile, MAX_DEPTH, MAX_ENTRIES, MAX_FILES,
    NowPlaying, PickedFolder, QUIET, RemoteCommand, SILENT, SoundDelay, known_code, max_bytes, unavailable,
};
use crate::error::{ApiError, ApiResult};

static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);
static CAMERA_STOPPED: AtomicBool = AtomicBool::new(false);
static LAST_TASK: AtomicU32 = AtomicU32::new(0);

fn call<T: DeserializeOwned>(app: &AppHandle, command: &str, arguments: serde_json::Value) -> ApiResult<T> {
    let phone = app.try_state::<Phone<Wry>>().ok_or_else(unavailable)?;
    phone.call(command, arguments).map_err(|e| match e {
        PluginInvokeError::InvokeRejected(r) => {
            ApiError::new(known_code(r.code.as_deref()), r.message.unwrap_or_default())
        }
        other => ApiError::new("internal", other.to_string()),
    })
}

/// Swift can only answer with an object.
#[derive(Deserialize)]
struct Answer<T> {
    value: T,
}

/// For answers that only matter to the log.
fn tell(app: &AppHandle, command: &str, arguments: serde_json::Value) {
    if let Err(e) = call::<()>(app, command, arguments) {
        log::warn!("{command}: {e}");
    }
}

pub fn set_now_playing(app: &AppHandle, song: Option<&NowPlaying>) -> ApiResult<()> {
    call(app, "setNowPlaying", json!({ "song": song }))
}

pub fn set_has_next(app: &AppHandle, has_next: bool) -> ApiResult<()> {
    call(app, "setHasNext", json!({ "on": has_next }))
}

pub fn on_remote_command(app: &AppHandle, handler: impl Fn(RemoteCommand) + Send + Sync + 'static) -> ApiResult<()> {
    let events = Channel::<serde_json::Value>::new(move |body| {
        match body.deserialize::<Event>() {
            Ok(Event::Remote(command)) => handler(command),
            Ok(Event::Visibility { visible }) => IN_BACKGROUND.store(!visible, Ordering::Relaxed),
            Ok(Event::Camera { camera: CameraEvent::Stopped }) => CAMERA_STOPPED.store(true, Ordering::Relaxed),
            Err(e) => log::warn!("unknown event from Swift: {e}"),
        }
        Ok(())
    });
    call(app, "listen", json!({ "events": events }))
}

pub fn set_output(app: &AppHandle, open: bool) -> ApiResult<()> {
    call(app, "setOutput", json!({ "on": open }))
}

pub fn in_background() -> bool {
    IN_BACKGROUND.load(Ordering::Relaxed)
}

pub fn begin_task(app: &AppHandle) -> Option<u32> {
    let id = LAST_TASK.fetch_add(1, Ordering::Relaxed);
    tell(app, "beginTask", json!({ "id": id }));
    Some(id)
}

pub fn end_task(app: &AppHandle, id: u32) {
    tell(app, "endTask", json!({ "id": id }));
}

pub fn share_file(app: &AppHandle, path: &Path) -> ApiResult<()> {
    call(app, "shareFile", json!({ "path": path }))
}

pub fn request_microphone(app: &AppHandle) -> ApiResult<bool> {
    call::<Answer<bool>>(app, "requestMicrophone", json!({})).map(|a| a.value)
}

pub fn set_recording_session(app: &AppHandle, recording: bool, input: Option<&str>) -> ApiResult<()> {
    call(app, "setRecordingSession", json!({ "on": recording, "input": input }))
}

pub fn audio_inputs(app: &AppHandle) -> ApiResult<Vec<AudioInput>> {
    call(app, "audioInputs", json!({}))
}

pub fn open_camera(app: &AppHandle, front: bool) -> ApiResult<CameraView> {
    call(app, "openCamera", json!({ "front": front }))
}

pub fn close_camera(app: &AppHandle) -> ApiResult<()> {
    call(app, "closeCamera", json!({}))
}

pub fn start_filming(app: &AppHandle, to: &Path) -> ApiResult<f64> {
    CAMERA_STOPPED.store(false, Ordering::Relaxed);
    call::<Answer<f64>>(app, "startFilming", json!({ "path": to })).map(|a| a.value)
}

pub fn stop_filming(app: &AppHandle) -> ApiResult<FilmCount> {
    call(app, "stopFilming", json!({}))
}

pub fn camera_stopped() -> bool {
    CAMERA_STOPPED.load(Ordering::Relaxed)
}

pub fn sound_delay(app: &AppHandle) -> Option<SoundDelay> {
    call(app, "soundDelay", json!({})).inspect_err(|e| log::warn!("no delay of the sound devices: {e}")).ok()
}

pub fn host_time(app: &AppHandle) -> ApiResult<f64> {
    call::<Answer<f64>>(app, "hostTime", json!({})).map(|a| a.value)
}

pub fn film_range(app: &AppHandle, film: &Path, at: f64) -> ApiResult<FilmRange> {
    call(app, "filmRange", json!({ "film": film, "at": at }))
}

pub fn join_video(app: &AppHandle, film: &Path, from: f64, sound: &Path, to: &Path) -> ApiResult<()> {
    call(app, "joinVideo", json!({ "film": film, "from": from, "sound": sound, "to": to }))
}

pub fn play_video(app: &AppHandle, path: &Path) -> ApiResult<()> {
    call(app, "playVideo", json!({ "path": path }))
}

pub fn pick_folder(app: &AppHandle) -> ApiResult<Option<PickedFolder>> {
    call(app, "pickFolder", json!({}))
}

pub fn renew_folder(app: &AppHandle, bookmark: &str) -> ApiResult<Option<PickedFolder>> {
    call(app, "renewFolder", json!({ "bookmark": bookmark }))
}

pub fn list_folder(app: &AppHandle, bookmark: &str) -> ApiResult<Vec<FolderFile>> {
    let arguments = json!({
        "bookmark": bookmark,
        "extensions": ALLOWED_EXTENSIONS,
        "maxDepth": MAX_DEPTH,
        "maxFiles": MAX_FILES,
        "maxEntries": MAX_ENTRIES,
        "quietSecs": QUIET.as_secs(),
    });
    call(app, "listFolder", arguments)
}

pub fn copy_from_folder(app: &AppHandle, bookmark: &str, path: &str, to: &Path) -> ApiResult<()> {
    let arguments = json!({
        "bookmark": bookmark,
        "path": path,
        "to": to,
        "maxBytes": max_bytes(),
        "quietSecs": QUIET.as_secs(),
        "silentSecs": SILENT.as_secs(),
    });
    call(app, "copyFromFolder", arguments)
}
