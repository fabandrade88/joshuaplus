//! What the phone app asks the operating system for: the controls on the lock
//! screen, the share sheet, the microphone, the camera, and folders of other
//! apps.
//!
//! On a phone these calls go to Swift or Kotlin (`crates/joshua-phone`).
//! Anywhere else a stand-in answers, so that the phone app can be tried in a
//! window on a computer. Every function may block, and on a phone some need the
//! main thread to answer: never call one from the main thread or the audio
//! thread.
//!
//! Errors of picked folders have codes of their own: `folder_denied` (choose
//! the folder again), `folder_offline` (try again later) and `file_gone`.
// The limits and events that only a phone needs.
#![cfg_attr(not(mobile), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::time::Duration;

use joshua_core::import::PendingCopy;
use joshua_core::security::{Limits, allowed_extension, ensure_inside, open_regular};
use joshua_core::video_edit::Look;
use joshua_core::workspace::Workspace;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, lock};

#[cfg(mobile)]
#[path = "native/bridge.rs"]
mod system;
#[cfg(not(mobile))]
#[path = "native/stand_in.rs"]
mod system;

/// How deep [`list_folder`] looks: files directly in the picked folder are 0
/// folders deep.
const MAX_DEPTH: usize = 12;
/// Most files [`list_folder`] returns.
const MAX_FILES: usize = 5_000;
/// Most files and folders [`list_folder`] looks at.
const MAX_ENTRIES: usize = 50_000;
/// A file provider with which nothing has moved for so long counts as
/// offline. There is no limit to the whole time a file may take.
const QUIET: Duration = Duration::from_secs(60);
/// The same for a file whose provider does not say how far the download is:
/// nothing tells a slow one from a stuck one.
const SILENT: Duration = Duration::from_secs(5 * 60);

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
    /// Seconds of the song that pass in one second while it plays.
    pub speed: f32,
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

/// What the phone sends without being asked.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
enum Event {
    Remote(RemoteCommand),
    /// Somebody can see the app, or not any more.
    Visibility {
        visible: bool,
    },
    Camera {
        camera: CameraEvent,
    },
    /// An input was connected or is gone (Android; an iPhone moves the open
    /// input to it by itself).
    Inputs {
        inputs: InputsEvent,
    },
    /// Another app handed over songs (Android).
    Opened {
        opened: Vec<String>,
    },
    /// A line for the log.
    Note {
        note: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CameraEvent {
    /// A film ended without being asked to.
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum InputsEvent {
    Changed,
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
    /// 0 if a file that is only in the cloud does not say.
    pub bytes: u64,
    pub modified_unix: u64,
}

fn unavailable() -> ApiError {
    ApiError::new("unavailable", "not available on this system")
}

/// The codes a phone may answer with.
fn known_code(code: Option<&str>) -> &'static str {
    const CODES: [&str; 11] = [
        "camera_denied",
        "no_camera",
        "folder_denied",
        "folder_offline",
        "file_gone",
        "not_a_regular_file",
        "too_large",
        "nested_workspace",
        "unavailable",
        "cancelled",
        "interrupted",
    ];
    CODES.into_iter().find(|known| Some(*known) == code).unwrap_or("io")
}

// ── Playing ─────────────────────────────────────────────────────────────────

/// Shows a song on the lock screen, or nothing.
pub fn set_now_playing(app: &AppHandle, song: Option<&NowPlaying>) -> ApiResult<()> {
    system::set_now_playing(app, song)
}

/// Whether the lock screen offers a next song.
pub fn set_has_next(app: &AppHandle, has_next: bool) -> ApiResult<()> {
    system::set_has_next(app, has_next)
}

/// Registers who answers the buttons outside the app. Call it once, before
/// anything else here: it also prepares the system's sound for playing.
pub fn on_remote_command(app: &AppHandle, handler: impl Fn(RemoteCommand) + Send + Sync + 'static) -> ApiResult<()> {
    system::on_remote_command(app, handler)
}

/// Tells the system that the sound output is about to open, or has closed.
/// Nothing keeps the app awake in the background while it is closed.
pub fn set_output(app: &AppHandle, open: bool) -> ApiResult<()> {
    system::set_output(app, open)
}

/// Nobody sees the app: the phone is locked or shows another one.
pub fn in_background() -> bool {
    system::in_background()
}

/// Keeps the app from being suspended until it is dropped, for a few seconds
/// at most.
pub fn stay_awake(app: &AppHandle) -> StayAwake {
    StayAwake { app: app.clone(), task: system::begin_task(app) }
}

#[derive(Debug)]
pub struct StayAwake {
    app: AppHandle,
    task: Option<u32>,
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        if let Some(task) = self.task {
            system::end_task(&self.app, task);
        }
    }
}

// ── Sharing and recording ───────────────────────────────────────────────────

/// Opens the system's share sheet for a file of the library, and returns when
/// the user closes it.
pub fn share_file(app: &AppHandle, path: &Path) -> ApiResult<()> {
    let library = crate::phone::library_dir(app).map_err(|_| ApiError::no_workspace())?;
    ensure_inside(&library, path)?;
    open_regular(path)?;
    system::share_file(app, path)
}

/// Whether the app may use the microphone. Asks the user the first time.
pub fn request_microphone(app: &AppHandle) -> ApiResult<bool> {
    system::request_microphone(app)
}

/// How many bytes the app may still take before the system closes it.
pub fn free_memory(app: &AppHandle) -> ApiResult<u64> {
    system::free_memory(app)
}

/// Something to record from: the phone's microphone, a headset, an audio
/// interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInput {
    pub id: String,
    /// As the system calls it, in the user's language.
    pub name: String,
    /// The one that would be recorded now.
    pub active: bool,
    /// What the audio engine calls it, where that is not the `id`: Android
    /// numbers its devices anew whenever one is connected.
    #[serde(default, skip_serializing)]
    pub device: Option<String>,
}

/// What the phone can record from. Complete only while the system's sound is
/// prepared for recording.
pub fn audio_inputs(app: &AppHandle) -> ApiResult<Vec<AudioInput>> {
    system::audio_inputs(app)
}

/// Whether an input was connected or went away since the last call, where the
/// audio engine does not notice.
pub fn take_inputs_changed() -> bool {
    system::take_inputs_changed()
}

/// Prepares the system's sound for recording while playing, or puts it back
/// to playing only, and returns once the change is in effect. Open inputs
/// after switching it on and close them before switching it off. While it is
/// on, the lock screen cannot leave the song. `input` is what the user chose
/// to record from; without it, or while it is not connected, an interface
/// that also plays the song comes first, and then the system chooses.
pub fn set_recording_session(app: &AppHandle, recording: bool, input: Option<&str>) -> ApiResult<InputChange> {
    let state = app.state::<AppState>();
    if !state.phone {
        return Ok(InputChange::default());
    }
    // The output does not survive the change. The phone player opens it again
    // afterwards, and not in the middle of it (see `keep_output_open`).
    state.player.set_recording(false);
    if let Some(engine) = lock(&state.engine).as_mut() {
        engine.rest()?;
    }
    let change = system::set_recording_session(app, recording, input)?;
    state.player.set_recording(recording);
    Ok(change)
}

/// How the change to an input went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InputChange {
    /// The input that was asked for, if the system stayed with another one.
    pub refused: Option<String>,
}

// ── Filming ─────────────────────────────────────────────────────────────────

/// The camera that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraView {
    /// It looks at the user.
    pub front: bool,
    /// There is another one, on the other side.
    pub can_flip: bool,
}

/// How many pictures a film has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmCount {
    pub pictures: u32,
    /// The phone could not keep up with them.
    pub left_out: u32,
}

/// Shows what a camera sees behind the interface, instead of the one that is
/// open. Asks the user the first time (`camera_denied`).
pub fn open_camera(app: &AppHandle, front: bool) -> ApiResult<CameraView> {
    system::open_camera(app, front)
}

pub fn close_camera(app: &AppHandle) -> ApiResult<()> {
    system::close_camera(app)
}

/// Films what the open camera sees, without sound, into a new file. Returns
/// when the first picture was taken, on the clock of [`host_time`].
pub fn start_filming(app: &AppHandle, to: &Path) -> ApiResult<f64> {
    system::start_filming(app, to)
}

/// Ends the film. After an error the file holds nothing that can be used.
pub fn stop_filming(app: &AppHandle) -> ApiResult<FilmCount> {
    system::stop_filming(app)
}

/// Whether the last film has ended by itself, for example because of a call.
/// What was filmed until then stays: [`stop_filming`] completes it.
pub fn camera_stopped() -> bool {
    system::camera_stopped()
}

/// How long the sound devices themselves take, in seconds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SoundDelay {
    pub input: f64,
    pub output: f64,
    /// Length of a block of sound. For the log, like the names.
    pub block: f64,
    pub from: String,
    pub to: String,
    /// The song is heard through what is connected to the phone's socket.
    pub wired: bool,
}

impl SoundDelay {
    /// What a recording lies behind the song that left the phone while it
    /// came in, in seconds.
    ///
    /// What iOS says of an interface already holds half a block that is in
    /// the times of the blocks as well. Measured on an iPhone with a Yamaha
    /// AG06MK2 (blocks of 23 ms), by the trace the song leaves in a quiet
    /// take: without this it came 11 ms early.
    pub fn total(&self) -> f64 {
        let twice = if self.wired { self.block / 2.0 } else { 0.0 };
        (self.input + self.output - twice).max(0.0)
    }
}

/// The delay of the devices in use, where recordings are lined up by the
/// times the system gives ([`joshua_engine::HOST_TIMES`]).
pub fn sound_delay(app: &AppHandle) -> Option<SoundDelay> {
    system::sound_delay(app).filter(|d| [d.input, d.output, d.block].iter().all(|secs| (0.0..2.0).contains(secs)))
}

/// Now, in seconds, on the clock that says when a picture was taken.
pub fn host_time(app: &AppHandle) -> ApiResult<f64> {
    system::host_time(app)
}

/// Shows a video in the system's player.
pub fn play_video(app: &AppHandle, path: &Path) -> ApiResult<()> {
    system::play_video(app, path)
}

// ── Videos of a film ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct FilmShape {
    pub width: u32,
    pub height: u32,
    pub secs: f64,
}

/// A part of a film, in seconds from its first picture.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct FilmRange {
    pub from: f64,
    pub to: f64,
}

/// What a video is made of.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct VideoParts<'a> {
    pub film: &'a Path,
    /// The part of the film, in seconds. It has to begin where
    /// [`film_range`] says.
    pub from: f64,
    pub to: f64,
    /// A WAV file that starts with the first picture and is as long as the part.
    pub sound: &'a Path,
    /// How to draw the pictures. Without it they are copied as they are.
    pub look: Option<&'a Look>,
}

pub fn film_shape(app: &AppHandle, film: &Path) -> ApiResult<FilmShape> {
    let shape = system::film_shape(app, film)?;
    let sizes = 16..=8_192;
    let sane = sizes.contains(&shape.width) && sizes.contains(&shape.height) && shape.secs > 0.0;
    if sane && shape.secs.is_finite() { Ok(shape) } else { Err(ApiError::new("io", "an empty film")) }
}

/// The part of a film from the last moment before `at` where a video can
/// begin: at any picture, or only at some of them if they are to be `copied`.
pub fn film_range(app: &AppHandle, film: &Path, at: f64, copied: bool) -> ApiResult<FilmRange> {
    let range = system::film_range(app, film, at, copied)?;
    let sane = range.from >= 0.0 && range.to > range.from && range.to.is_finite();
    if sane { Ok(range) } else { Err(ApiError::new("io", "an empty film")) }
}

/// What a video shows at `at` seconds of the film, as a `data:` address of a
/// JPEG picture with `side` pixels at most.
pub fn film_still(app: &AppHandle, film: &Path, at: f64, look: Option<&Look>, side: u32) -> ApiResult<String> {
    system::film_still(app, film, at, look, side)
}

/// Makes an MP4 file. After an error there is none: `interrupted` if the
/// system took away what it needs because nobody sees the app. `progress`
/// goes from 0 to 1.
pub fn make_video(
    app: &AppHandle,
    parts: &VideoParts<'_>,
    to: &Path,
    progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    system::make_video(app, parts, to, progress)
}

/// Ends the video that is being made with the error `cancelled`.
pub fn cancel_video(app: &AppHandle) -> ApiResult<()> {
    system::cancel_video(app)
}

/// Writes the sound of a 16-bit WAV file to an M4A file (AAC, 320 kbit/s).
/// After an error there is none. `progress` goes from 0 to 1.
pub fn encode_sound(
    app: &AppHandle,
    sound: &Path,
    to: &Path,
    progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    system::encode_sound(app, sound, to, progress)
}

// ── Folders of other apps ───────────────────────────────────────────────────

/// Lets the user choose a folder. `None` if they gave up.
pub fn pick_folder(app: &AppHandle) -> ApiResult<Option<PickedFolder>> {
    system::pick_folder(app)
}

/// The folder with a new bookmark and name, if the old ones are out of date
/// because it was moved or renamed. The old bookmark still works, but may
/// stop doing so: store the new one instead.
pub fn renew_folder(app: &AppHandle, bookmark: &str) -> ApiResult<Option<PickedFolder>> {
    system::renew_folder(app, bookmark)
}

/// Audio files in a picked folder and the folders inside it, sorted by path.
/// Hidden files and links are left out, and so is what lies deeper than
/// [`MAX_DEPTH`] folders or beyond [`MAX_FILES`].
pub fn list_folder(app: &AppHandle, bookmark: &str) -> ApiResult<Vec<FolderFile>> {
    let mut files = system::list_folder(app, bookmark)?;
    files.retain(|f| check_folder_path(&f.path).is_ok());
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// The name of a file at a `content://` address.
pub fn file_name(app: &AppHandle, address: &str) -> ApiResult<String> {
    system::file_name(app, address)
}

/// Copies a song that Android's file picker returned, or that another app
/// handed over, into the library's scratch area. `address` is a `content://`
/// one, which nothing but Android itself can open.
pub fn take_picked(app: &AppHandle, ws: &Workspace, address: &str) -> ApiResult<PathBuf> {
    let name = file_name(app, address)?;
    let extension = allowed_extension(Path::new(&name))?;
    let place = PendingCopy::new(ws, Path::new(&name), &extension)?;
    system::copy_file(app, address, place.path())?;
    Ok(place.keep())
}

/// Copies one file of a picked folder to `to`, which must not exist yet and
/// does not exist after an error. Downloads it first if it is only in the
/// cloud, for as long as that moves. Different files may be copied at the same
/// time.
pub fn copy_from_folder(app: &AppHandle, bookmark: &str, path: &str, to: &Path) -> ApiResult<()> {
    check_folder_path(path)?;
    system::copy_from_folder(app, bookmark, path, to)
}

/// Only paths [`list_folder`] can return: relative, not hidden, an audio type
/// and no way out of the folder.
fn check_folder_path(path: &str) -> ApiResult<()> {
    let parts = path.split('/').count();
    let plain = path.split('/').all(|part| !part.is_empty() && !part.starts_with('.') && !part.contains('\0'));
    let inside = Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if !plain || !inside || parts > MAX_DEPTH + 1 || path.len() > 4_096 {
        return Err(ApiError::invalid("not a file of the folder"));
    }
    allowed_extension(Path::new(path))?;
    Ok(())
}

/// Largest file taken from a folder: more than that is not imported either.
fn max_bytes() -> u64 {
    Limits::default().max_file_bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_of_a_phone_are_understood() {
        let event = |json: &str| serde_json::from_str::<Event>(json).unwrap();
        assert_eq!(event(r#"{"command":"play"}"#), Event::Remote(RemoteCommand::Play));
        assert_eq!(event(r#"{"command":"previous"}"#), Event::Remote(RemoteCommand::Previous));
        assert_eq!(event(r#"{"command":"seek","seconds":12.5}"#), Event::Remote(RemoteCommand::Seek(12.5)));
        assert_eq!(event(r#"{"visible":false}"#), Event::Visibility { visible: false });
        assert_eq!(event(r#"{"camera":"stopped"}"#), Event::Camera { camera: CameraEvent::Stopped });
        let opened = vec!["content://media/1".to_owned()];
        assert_eq!(event(r#"{"opened":["content://media/1"]}"#), Event::Opened { opened });
        assert!(serde_json::from_str::<Event>(r#"{"command":"explode"}"#).is_err());
    }

    #[test]
    fn only_codes_the_interface_knows_get_through() {
        assert_eq!(known_code(Some("folder_offline")), "folder_offline");
        assert_eq!(known_code(Some("interrupted")), "interrupted");
        assert_eq!(known_code(Some("<b>surprise</b>")), "io");
        assert_eq!(known_code(None), "io");
    }

    #[test]
    fn an_interface_does_not_count_half_a_block_twice() {
        let delay = |wired| SoundDelay {
            input: 0.0015,
            output: 0.0184,
            block: 0.023,
            from: String::new(),
            to: String::new(),
            wired,
        };
        assert!((delay(false).total() - 0.0199).abs() < 1e-9);
        assert!((delay(true).total() - 0.0084).abs() < 1e-9);
        assert_eq!(SoundDelay { output: 0.0, ..delay(true) }.total(), 0.0, "never ahead of the song");
    }

    #[test]
    fn folder_paths_cannot_leave_the_folder() {
        for good in ["Asa Branca.mp3", "Banda/Ensaio 2/Só Hoje.FLAC"] {
            assert!(check_folder_path(good).is_ok(), "{good}");
        }
        // A drive on Windows, a name on a phone.
        assert_eq!(check_folder_path("a:b.wav").is_ok(), cfg!(unix));
        let deep = format!("{}song.mp3", "a/".repeat(MAX_DEPTH + 1));
        for bad in ["", "/etc/song.mp3", "../song.mp3", "a/../b.mp3", "a//b.mp3", ".hidden.mp3", ".git/a.mp3"] {
            assert!(check_folder_path(bad).is_err(), "{bad}");
        }
        assert!(check_folder_path(&deep).is_err());
        assert_eq!(check_folder_path("notes.txt").unwrap_err().code, "unsupported_extension");
    }
}
