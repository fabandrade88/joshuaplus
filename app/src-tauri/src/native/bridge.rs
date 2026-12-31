//! A phone's answers: each one is a method of `PhonePlugin.swift` on an iPhone
//! and of `PhonePlugin.kt` on Android.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use joshua_core::security::ALLOWED_EXTENSIONS;
use joshua_core::video_edit::Look;
use joshua_phone::Phone;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tauri::ipc::Channel;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::{AppHandle, Manager, Wry};

use super::{
    AudioInput, CameraEvent, CameraView, Event, FilmCount, FilmRange, FilmShape, FolderFile, InputChange, InputsEvent,
    MAX_DEPTH, MAX_ENTRIES, MAX_FILES, NowPlaying, PickedFolder, QUIET, RemoteCommand, SILENT, SoundDelay, VideoParts,
    known_code, max_bytes, unavailable,
};
use crate::error::{ApiError, ApiResult};

/// Worth a line in the log.
const SLOW_SOUND: Duration = Duration::from_millis(1_500);

static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);
static CAMERA_STOPPED: AtomicBool = AtomicBool::new(false);
static INPUTS_CHANGED: AtomicBool = AtomicBool::new(false);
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

/// The system's sound may take this long to answer. Longer than that it does
/// not come back at all, and waiting on would freeze the app.
const SOUND_WITHIN: Duration = Duration::from_secs(8);
/// The same once it has failed to answer.
const STUCK_WITHIN: Duration = Duration::from_millis(500);
static STUCK: AtomicBool = AtomicBool::new(false);

/// Like [`call`], for what the system's sound has to do.
fn call_sound<T: DeserializeOwned + Send + 'static>(
    app: &AppHandle,
    command: &'static str,
    arguments: serde_json::Value,
) -> ApiResult<T> {
    let limit = if STUCK.load(Ordering::Relaxed) { STUCK_WITHIN } else { SOUND_WITHIN };
    let (done, answer) = mpsc::channel();
    let asked = Instant::now();
    let app = app.clone();
    std::thread::Builder::new()
        .name("joshua-sound-call".into())
        .spawn(move || {
            let _ = done.send(call(&app, command, arguments));
        })
        .map_err(|e| ApiError::new("internal", e.to_string()))?;
    let answered = answer.recv_timeout(limit);
    STUCK.store(answered.is_err(), Ordering::Relaxed);
    if asked.elapsed() > SLOW_SOUND {
        log::warn!("{command} took {} ms", asked.elapsed().as_millis());
    }
    answered.unwrap_or_else(|_| Err(ApiError::new("sound_stuck", "the system's sound does not answer")))
}

/// Both can only answer with an object.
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
    let opener = app.clone();
    let events = Channel::<serde_json::Value>::new(move |body| {
        match body.deserialize::<Event>() {
            Ok(Event::Remote(command)) => handler(command),
            Ok(Event::Note { note }) => log::info!("sound: {note}"),
            Ok(Event::Visibility { visible }) => IN_BACKGROUND.store(!visible, Ordering::Relaxed),
            Ok(Event::Camera { camera: CameraEvent::Stopped }) => CAMERA_STOPPED.store(true, Ordering::Relaxed),
            Ok(Event::Inputs { inputs: InputsEvent::Changed }) => INPUTS_CHANGED.store(true, Ordering::Relaxed),
            Ok(Event::Opened { opened }) => crate::phone::import_opened(&opener, opened),
            Err(e) => log::warn!("unknown event from the phone: {e}"),
        }
        Ok(())
    });
    call(app, "listen", json!({ "events": events }))
}

pub fn set_output(app: &AppHandle, open: bool) -> ApiResult<()> {
    call_sound(app, "setOutput", json!({ "on": open }))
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

pub fn free_memory(app: &AppHandle) -> ApiResult<u64> {
    call::<Answer<u64>>(app, "freeMemory", json!({})).map(|a| a.value)
}

pub fn set_recording_session(app: &AppHandle, recording: bool, input: Option<&str>) -> ApiResult<InputChange> {
    call_sound(app, "setRecordingSession", json!({ "on": recording, "input": input }))
}

pub fn audio_inputs(app: &AppHandle) -> ApiResult<Vec<AudioInput>> {
    call_sound(app, "audioInputs", json!({}))
}

pub fn take_inputs_changed() -> bool {
    INPUTS_CHANGED.swap(false, Ordering::Relaxed)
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
    call_sound(app, "soundDelay", json!({})).inspect_err(|e| log::warn!("no delay of the sound devices: {e}")).ok()
}

pub fn host_time(app: &AppHandle) -> ApiResult<f64> {
    call::<Answer<f64>>(app, "hostTime", json!({})).map(|a| a.value)
}

pub fn play_video(app: &AppHandle, path: &Path) -> ApiResult<()> {
    call(app, "playVideo", json!({ "path": path }))
}

pub fn film_shape(app: &AppHandle, film: &Path) -> ApiResult<FilmShape> {
    call(app, "filmShape", json!({ "film": film }))
}

pub fn film_range(app: &AppHandle, film: &Path, at: f64, copied: bool) -> ApiResult<FilmRange> {
    call(app, "filmRange", json!({ "film": film, "at": at, "copied": copied }))
}

pub fn film_still(app: &AppHandle, film: &Path, at: f64, look: Option<&Look>, side: u32) -> ApiResult<String> {
    let arguments = json!({ "film": film, "at": at, "look": look, "side": side });
    call::<Answer<String>>(app, "filmStill", arguments).map(|a| format!("data:image/jpeg;base64,{}", a.value))
}

pub fn make_video(
    app: &AppHandle,
    parts: &VideoParts<'_>,
    to: &Path,
    progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    call(app, "makeVideo", json!({ "parts": parts, "to": to, "progress": told(progress) }))
}

pub fn encode_sound(
    app: &AppHandle,
    sound: &Path,
    to: &Path,
    progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    call(app, "encodeSound", json!({ "sound": sound, "to": to, "progress": told(progress) }))
}

fn told(progress: impl Fn(f32) + Send + Sync + 'static) -> Channel<serde_json::Value> {
    Channel::new(move |body| {
        if let Ok(done) = body.deserialize::<Answer<f32>>() {
            progress(done.value);
        }
        Ok(())
    })
}

pub fn cancel_video(app: &AppHandle) -> ApiResult<()> {
    call(app, "cancelVideo", json!({}))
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

pub fn file_name(app: &AppHandle, address: &str) -> ApiResult<String> {
    call::<Answer<String>>(app, "fileName", json!({ "address": address })).map(|a| a.value)
}

pub fn copy_file(app: &AppHandle, address: &str, to: &Path) -> ApiResult<()> {
    let arguments = json!({
        "address": address,
        "to": to,
        "maxBytes": max_bytes(),
        "quietSecs": QUIET.as_secs(),
        "silentSecs": SILENT.as_secs(),
    });
    call(app, "copyFile", arguments)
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
