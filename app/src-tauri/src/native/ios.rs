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
    AudioInput, Event, FolderFile, MAX_DEPTH, MAX_ENTRIES, MAX_FILES, NowPlaying, PickedFolder, QUIET, RemoteCommand,
    SILENT, known_code, max_bytes, unavailable,
};
use crate::error::{ApiError, ApiResult};

static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);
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
    #[derive(Deserialize)]
    struct Answer {
        value: bool,
    }
    call::<Answer>(app, "requestMicrophone", json!({})).map(|a| a.value)
}

pub fn set_recording_session(app: &AppHandle, recording: bool, input: Option<&str>) -> ApiResult<()> {
    call(app, "setRecordingSession", json!({ "on": recording, "input": input }))
}

pub fn audio_inputs(app: &AppHandle) -> ApiResult<Vec<AudioInput>> {
    call(app, "audioInputs", json!({}))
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
