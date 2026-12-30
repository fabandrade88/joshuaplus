//! Recording and takes in the phone app.
//!
//! A phone has one input, takes the sound away for a call and closes apps
//! without asking. So the microphone is open only while recording, a thread
//! watches over the recording and saves it when the phone ends it, and what
//! was on its way when the app was closed is saved at the next start. The
//! recording itself is [`recorder`]'s, as on the desktop, and the list of
//! takes is [`joshua_core::takes`]'.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use joshua_core::capture::{Capture, unfinished};
use joshua_core::recording::Marker;
use joshua_core::takes::{TakeEntry, TakeHistory};
use joshua_core::workspace::Workspace;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::{SongView, load_song_blocking};
use crate::error::{ApiError, ApiResult};
use crate::phone::phone_state;
use crate::recorder::{self, finish_take};
use crate::state::{AppState, lock};
use crate::ticker::flush_dirty;
use crate::{devices, native};

/// Time the system gets to change the sound route before devices are opened
/// again: it reports the change to streams that are already running.
const SETTLE: Duration = Duration::from_millis(300);
/// How long the microphone and the output may take to start (Bluetooth is
/// slow).
const FIRST_SOUND: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Without sound for this long, something took the microphone away.
const STALLED: Duration = Duration::from_millis(1_500);
/// Changes of the route this soon still come from opening the microphone.
const STARTING: Duration = Duration::from_secs(1);
/// What is played at the end of the song arrives this much later at most.
const TAIL: Duration = Duration::from_millis(300);
/// Below this sample rate a recording sounds like a phone call.
const LOW_QUALITY_BELOW: u32 = 32_000;

/// State of recording in the phone app.
#[derive(Debug, Default)]
pub struct PhoneTakes {
    /// Held while a recording starts, is saved or while takes change.
    busy: Mutex<()>,
    /// Takes saved at the start, until the interface has shown them.
    recovered: Mutex<Vec<SavedTake>>,
    /// How often the song had waited for the disk when the recording began.
    waits: AtomicU64,
}

/// A recording that became a take.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTake {
    pub id: String,
    pub name: String,
    pub song_id: String,
    /// Of the song.
    pub title: String,
    /// The microphone was overdriven: the level (dBFS) its loudest sounds
    /// were squashed at. The take is saved as it arrived.
    pub saturated_db: Option<f32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeStarted {
    /// Song time (seconds) the recording starts from.
    pub from_secs: f64,
    pub sample_rate: u32,
    /// The microphone sounds like a phone call (Bluetooth headsets).
    pub low_quality: bool,
}

/// Why a recording ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Ending {
    Stopped,
    SongEnded,
    /// A call, or the system stopped the app.
    Interrupted,
    /// Headphones or a microphone were connected or removed.
    InputChanged,
    DiskFull,
}

/// Sent as `take-finished`, however the recording ended.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TakeFinished {
    ending: Ending,
    /// `None` if the song never started, or with an `error`.
    take: Option<SavedTake>,
    /// The recording could not be saved as a take; it is still there (see
    /// [`get_left_recordings`]).
    error: Option<ApiError>,
    /// Some sound was lost because the disk could not keep up.
    overflowed: bool,
    /// The song stopped for a moment because the disk was late, and the
    /// musician played on: a part of the take is out of time.
    waited: bool,
    /// The song with the new take, open again.
    song: Option<SongView>,
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&AppHandle, &AppState) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = phone_state(&app)?;
        work(&app, &state)
    })
    .await
    .map_err(|_| ApiError::new("internal", "takes crashed"))?
}

// ── Recording ───────────────────────────────────────────────────────────────

/// Records the microphone while the song plays from where it is (with the
/// count-in). Asks for the microphone the first time.
#[tauri::command]
pub async fn start_take(app: AppHandle) -> ApiResult<TakeStarted> {
    blocking(app, |app, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        let place = Place::of(state)?;
        if !TakeHistory::open(&state.workspace()?, &place.song_id)?.has_room() {
            return Err(ApiError::new("too_many_takes", "delete some takes first"));
        }
        if !native::request_microphone(app)? {
            return Err(ApiError::new("microphone_denied", "the microphone is not allowed"));
        }
        let started = open_microphone(app, state, &place).and_then(|rate| {
            state.takes.waits.store(waits(state), Ordering::Relaxed);
            recorder::start(state, false)?;
            Ok(rate)
        });
        let sample_rate = started.inspect_err(|_| {
            close_microphone(app, state);
            if let Err(e) = place.reopen(app, state) {
                log::warn!("could not open the song again: {e}");
            }
        })?;
        if let Some(capture) = recorder::active_capture(state) {
            watch_over(app.clone(), capture);
        }
        Ok(TakeStarted { from_secs: place.secs, sample_rate, low_quality: sample_rate < LOW_QUALITY_BELOW })
    })
    .await
}

/// Stops the recording and saves the take. The result comes with
/// `take-finished`, as when the recording ends by itself.
#[tauri::command]
pub async fn stop_take(app: AppHandle) -> ApiResult<()> {
    blocking(app, |app, state| {
        if let Some(capture) = recorder::active_capture(state) {
            finish(app, state, &capture, Ending::Stopped);
        }
        Ok(())
    })
    .await
}

fn refuse_while_recording(state: &AppState) -> ApiResult<()> {
    if recorder::is_recording(state) { Err(ApiError::new("recording", "stop the recording first")) } else { Ok(()) }
}

/// The open song and where its playhead is.
#[derive(Debug)]
struct Place {
    song_id: String,
    secs: f64,
    playing: bool,
}

impl Place {
    fn of(state: &AppState) -> ApiResult<Self> {
        let shared = state.shared().ok();
        let current = lock(&state.current);
        let song = current.as_ref().ok_or_else(ApiError::no_song)?;
        let position = shared.as_ref().map_or(0, |s| s.position());
        let secs = position as f64 / f64::from(song.session_rate.max(1));
        // Playing at the very end starts over, and so does recording.
        let secs = if secs >= song.project.duration_secs - 0.01 { 0.0 } else { secs };
        Ok(Self { song_id: song.project.id.clone(), secs, playing: shared.is_some_and(|s| s.is_playing()) })
    }

    /// Loads the song again with the playhead where it was.
    fn reopen(&self, app: &AppHandle, state: &AppState) -> ApiResult<SongView> {
        let view = load_song_blocking(app, &self.song_id)?;
        let rate = lock(&state.current).as_ref().map_or(0, |s| s.session_rate);
        if let Ok(shared) = state.shared() {
            shared.seek((self.secs * f64::from(rate)) as i64);
        }
        Ok(view)
    }
}

/// Changes the system's sound to recording and opens the microphone. The
/// output starts again too: its rate and latency may be others now.
fn open_microphone(app: &AppHandle, state: &AppState, place: &Place) -> ApiResult<u32> {
    if let Ok(shared) = state.shared() {
        shared.pause();
    }
    native::set_recording_session(app, true)?;
    std::thread::sleep(SETTLE);
    state.start_engine();
    place.reopen(app, state)?;
    let rate = devices::open_system_input(state)?;
    let opened = Instant::now();
    // The song would stand still while its output opens, which looks like a
    // recording that the phone interrupted.
    while !(hears(state) && sounds(state)) {
        if opened.elapsed() > FIRST_SOUND {
            return Err(if hears(state) {
                ApiError::no_audio()
            } else {
                ApiError::new("no_input", "the microphone delivers no sound")
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(rate)
}

fn waits(state: &AppState) -> u64 {
    state.shared().map_or(0, |s| s.underruns())
}

fn hears(state: &AppState) -> bool {
    lock(&state.devices.inputs).iter().filter_map(|i| i.stream.as_ref()).any(|s| s.controls.frames() > 0)
}

/// The output runs (see `phone_player`, which opens it).
fn sounds(state: &AppState) -> bool {
    lock(&state.engine).as_ref().is_some_and(|e| !e.is_resting() && e.heartbeat() > 0)
}

fn close_microphone(app: &AppHandle, state: &AppState) {
    devices::close_inputs(state);
    if let Err(e) = native::set_recording_session(app, false) {
        log::warn!("could not leave the recording session: {e}");
    }
    std::thread::sleep(SETTLE);
    state.start_engine();
}

/// Ends a recording, saves it and tells the interface. Does nothing if it is
/// over: the user and the phone can end it at the same moment.
fn finish(app: &AppHandle, state: &AppState, capture: &str, ending: Ending) {
    let _busy = lock(&state.takes.busy);
    recorder::note_latency(state);
    let Some(ended) = recorder::stop_capture(state, capture) else { return };
    // The phone may be locked, and nothing plays any more.
    let _awake = native::stay_awake(app);
    let waited = waits(state) > state.takes.waits.load(Ordering::Relaxed);
    let rate = lock(&state.current).as_ref().map_or(1, |s| s.session_rate.max(1));
    let place = Place { song_id: ended.song_id, secs: ended.start_pos as f64 / f64::from(rate), playing: false };
    let saved = save(state, ended.capture);
    if let Err(e) = &saved {
        log::warn!("could not save the take: {e}");
    }
    close_microphone(app, state);
    let song = place.reopen(app, state).inspect_err(|e| log::warn!("could not open the song again: {e}")).ok();
    let (take, error) = saved.map_or_else(|e| (None, Some(e)), |take| (take, None));
    let finished = TakeFinished { ending, take, error, overflowed: ended.overflowed, waited, song };
    let _ = app.emit("take-finished", finished);
}

/// Saves a recording as the take that is heard, exactly as it arrived (see
/// [`finish_take`]). Its folder goes away once the take is on disk, and stays
/// if anything fails. `None` if the song never started: there is nothing to
/// save then.
fn save(state: &AppState, capture: Capture) -> ApiResult<Option<SavedTake>> {
    let ws = state.workspace()?;
    let info = capture.info()?;
    let song = ws.load_project(&info.song_id)?;
    let markers = capture.markers()?;
    if capture.length_secs() == 0.0 || never_played(&markers) {
        capture.delete()?;
        return Ok(None);
    }
    let audio = capture.audio(ws.limits())?;
    let song_len = (song.duration_secs * f64::from(info.song_rate)) as i64;
    let done = finish_take(&audio, &markers, info.input_rate, info.song_rate, info.latency_frames, song_len)?
        .ok_or_else(|| ApiError::new("take_not_aligned", "nothing of the recording lies within the song"))?;
    drop(audio);
    // How far the user moves takes on this phone. It stays apart from the
    // sound, so it can be changed later.
    let shift_ms = lock(&state.settings).record_offset_ms;
    let take = edit(state, &info.song_id, |takes| takes.add(capture.id(), info.created_unix, &done.take, shift_ms))?;
    if let Err(e) = capture.delete() {
        log::warn!("could not remove a saved recording: {e}");
    }
    let saturated_db = done.saturated.map(|s| s.ceiling_db());
    Ok(Some(SavedTake { id: take.id, name: take.name, song_id: info.song_id, title: song.title, saturated_db }))
}

/// The recording ended during the count-in.
fn never_played(markers: &[Marker]) -> bool {
    markers.first().is_some_and(|first| markers.iter().all(|m| m.song_pos == first.song_pos))
}

// ── Watching over a recording ───────────────────────────────────────────────

fn watch_over(app: AppHandle, capture: String) {
    let watching = std::thread::Builder::new().name("joshua-take-watch".into()).spawn(move || {
        let state = app.state::<AppState>();
        let started = Instant::now();
        let mut watch = Watch::default();
        while let Some(seen) = Seen::now(&state, &capture) {
            let elapsed = started.elapsed();
            if let Some(ending) = watch.judge(elapsed, &seen) {
                if ending == Ending::SongEnded {
                    std::thread::sleep(TAIL);
                }
                return finish(&app, &state, &capture, ending);
            }
            if elapsed > STARTING {
                recorder::note_latency(&state);
            }
            std::thread::sleep(LOOK_EVERY);
        }
    });
    if let Err(e) = watching {
        log::error!("nobody watches over the recording: {e}");
    }
}

/// One look at a recording.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    playing: bool,
    /// Where the song is; `None` during the count-in.
    position: Option<i64>,
    recording: recorder::Progress,
}

impl Seen {
    fn now(state: &AppState, capture: &str) -> Option<Self> {
        let recording = recorder::progress(state, capture)?;
        let shared = state.shared().ok();
        Some(Self {
            playing: shared.as_ref().is_some_and(|s| s.is_playing()),
            position: shared.filter(|s| !s.counting_in()).map(|s| s.position()),
            recording,
        })
    }
}

/// Decides when a recording is over.
#[derive(Debug, Default)]
struct Watch {
    /// When it last looked, and when microphone and song last moved.
    looked: Duration,
    heard: (u64, Duration),
    moved: (Option<i64>, Duration),
}

impl Watch {
    fn judge(&mut self, now: Duration, seen: &Seen) -> Option<Ending> {
        // The phone may have stopped the whole app for a while.
        let slept = now.saturating_sub(self.looked) > 2 * STALLED;
        self.looked = now;
        if seen.recording.frames != self.heard.0 {
            self.heard = (seen.recording.frames, now);
        }
        if seen.position.is_none() || seen.position != self.moved.0 {
            self.moved = (seen.position, now);
        }
        if seen.recording.writer_gone {
            Some(Ending::DiskFull)
        } else if !seen.playing {
            Some(Ending::SongEnded)
        } else if slept || now.saturating_sub(self.heard.1.min(self.moved.1)) > STALLED {
            Some(Ending::Interrupted)
        } else if seen.recording.device_changed && now > STARTING {
            Some(Ending::InputChanged)
        } else {
            None
        }
    }
}

// ── After a closed app ──────────────────────────────────────────────────────

/// A recording that is not a take yet.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftRecording {
    pub id: String,
    pub song_id: Option<String>,
    /// `None` if the song is gone.
    pub title: Option<String>,
    pub created_unix: u64,
    pub length_secs: f64,
    pub bytes: u64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftRecordings {
    /// Saved when the app started; reported once.
    pub recovered: Vec<SavedTake>,
    /// Kept until the user tries again or deletes them.
    pub unsaved: Vec<LeftRecording>,
}

/// Saves the recordings that were in progress when the app was closed. Call
/// it once, before anything can record.
pub fn recover(app: &AppHandle) {
    let left = app.state::<AppState>().workspace().map(|ws| unfinished(&ws)).unwrap_or_default();
    if left.is_empty() {
        return;
    }
    let app = app.clone();
    let recovering = std::thread::Builder::new()
        .name("joshua-take-recovery".into())
        .spawn(move || save_left(&app.state::<AppState>(), left));
    if let Err(e) = recovering {
        log::error!("could not recover recordings: {e}");
    }
}

fn save_left(state: &AppState, left: Vec<Capture>) {
    let _busy = lock(&state.takes.busy);
    for capture in left {
        if !capture.first_try() {
            continue; // the user decides
        }
        match save(state, capture) {
            Ok(Some(take)) => lock(&state.takes.recovered).push(take),
            Ok(None) => {}
            Err(e) => log::warn!("a recording could not be recovered yet: {e}"),
        }
    }
}

fn left_recordings(state: &AppState) -> ApiResult<LeftRecordings> {
    let _busy = lock(&state.takes.busy); // until they are recovered
    let ws = state.workspace()?;
    let active = recorder::active_capture(state);
    let unsaved = unfinished(&ws).into_iter().filter(|c| Some(c.id()) != active.as_deref()).map(|c| {
        let info = c.info().ok();
        LeftRecording {
            id: c.id().to_owned(),
            title: info.as_ref().and_then(|i| Some(ws.load_project(&i.song_id).ok()?.title)),
            created_unix: info.as_ref().map_or(0, |i| i.created_unix),
            length_secs: c.length_secs(),
            bytes: c.bytes(),
            song_id: info.map(|i| i.song_id),
        }
    });
    Ok(LeftRecordings { unsaved: unsaved.collect(), recovered: std::mem::take(&mut *lock(&state.takes.recovered)) })
}

/// What became of recordings that were in progress when the app was closed.
#[tauri::command]
pub async fn get_left_recordings(app: AppHandle) -> ApiResult<LeftRecordings> {
    blocking(app, |_, state| left_recordings(state)).await
}

/// Tries again to save a recording as a take.
#[tauri::command]
pub async fn save_left_recording(app: AppHandle, id: String) -> ApiResult<Option<SavedTake>> {
    blocking(app, move |_, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        save(state, Capture::find(&state.workspace()?, &id)?)
    })
    .await
}

/// Deletes a recording that is not a take. Only the user asks for this.
#[tauri::command]
pub async fn discard_recording(app: AppHandle, id: String) -> ApiResult<()> {
    blocking(app, move |_, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        Ok(Capture::find(&state.workspace()?, &id)?.delete()?)
    })
    .await
}

/// Before a song is deleted: refuses while it may be recording, and deletes
/// its recordings that are not takes yet. Runs on the main thread, so it
/// never waits.
pub fn forget_song(state: &AppState, ws: &Workspace, id: &str) -> ApiResult<()> {
    let _busy = match state.takes.busy.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => PoisonError::into_inner(e),
        Err(TryLockError::WouldBlock) => return Err(ApiError::new("recording", "a recording is being saved")),
    };
    refuse_while_recording(state)?;
    for capture in unfinished(ws) {
        if capture.info().is_ok_and(|i| i.song_id == id) {
            capture.delete()?;
        }
    }
    Ok(())
}

// ── The takes of the open song ──────────────────────────────────────────────

/// Changes the takes of a song that may be open: what the user changed is
/// saved first, and the engine keeps playing the old takes until the song is
/// opened again.
fn edit<T>(
    state: &AppState,
    song_id: &str,
    change: impl FnOnce(&mut TakeHistory<'_>) -> joshua_core::Result<T>,
) -> ApiResult<T> {
    let ws = state.workspace()?;
    let _loading = lock(&state.load_lock);
    flush_dirty(state);
    let mut current = lock(&state.current);
    let mut takes = TakeHistory::open(&ws, song_id)?;
    if let Some(open) = current.as_mut().filter(|s| s.project.id == song_id) {
        open.superseded = true;
    }
    Ok(change(&mut takes)?)
}

/// Changes the takes of the open song and opens it again, playing on from
/// where it was.
fn change_open_song(
    app: &AppHandle,
    state: &AppState,
    change: impl FnOnce(&mut TakeHistory<'_>) -> joshua_core::Result<()>,
) -> ApiResult<SongView> {
    let _busy = lock(&state.takes.busy);
    refuse_while_recording(state)?;
    let place = Place::of(state)?;
    let changed = edit(state, &place.song_id, change);
    let view = place.reopen(app, state)?;
    if place.playing
        && let Ok(shared) = state.shared()
    {
        shared.play();
        state.player.started();
    }
    changed.map(|()| view)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeList {
    /// Every take of the open song, the newest first.
    pub takes: Vec<TakeEntry>,
    /// How far new takes are moved, in milliseconds (`set_record_offset`).
    pub new_shift_ms: f32,
}

#[tauri::command]
pub async fn list_takes(app: AppHandle) -> ApiResult<TakeList> {
    blocking(app, |_, state| {
        let _busy = lock(&state.takes.busy);
        let takes = TakeHistory::open(&state.workspace()?, &Place::of(state)?.song_id)?.entries();
        Ok(TakeList { takes, new_shift_ms: lock(&state.settings).record_offset_ms })
    })
    .await
}

/// Makes a take the one that is heard with the song.
#[tauri::command]
pub async fn use_take(app: AppHandle, id: String) -> ApiResult<SongView> {
    blocking(app, move |app, state| change_open_song(app, state, |takes| takes.activate(&id))).await
}

/// Moves a take in time, in milliseconds (positive: earlier).
#[tauri::command]
pub async fn shift_take(app: AppHandle, id: String, ms: f32) -> ApiResult<SongView> {
    if !ms.is_finite() {
        return Err(ApiError::invalid("the shift must be finite"));
    }
    blocking(app, move |app, state| change_open_song(app, state, |takes| takes.set_shift(&id, ms))).await
}

/// Deletes a take for good.
#[tauri::command]
pub async fn remove_take(app: AppHandle, id: String) -> ApiResult<SongView> {
    blocking(app, move |app, state| change_open_song(app, state, |takes| takes.delete(&id))).await
}

/// Renames a take. The song plays on.
#[tauri::command]
pub async fn rename_take(app: AppHandle, id: String, name: String) -> ApiResult<()> {
    blocking(app, move |_, state| {
        let _busy = lock(&state.takes.busy);
        rename(state, &id, &name)
    })
    .await
}

fn rename(state: &AppState, id: &str, name: &str) -> ApiResult<()> {
    let ws = state.workspace()?;
    let _loading = lock(&state.load_lock);
    flush_dirty(state);
    let mut current = lock(&state.current);
    let open = current.as_mut().ok_or_else(ApiError::no_song)?;
    let mut takes = TakeHistory::open(&ws, &open.project.id)?;
    takes.rename(id, name)?;
    let entries = takes.entries();
    // The open song is saved again later: it must know the new name.
    for take in &mut open.project.takes {
        if let Some(entry) = entries.iter().find(|e| e.settings.id == take.id) {
            take.name.clone_from(&entry.settings.name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use joshua_core::StereoBuffer;
    use joshua_core::capture::CaptureInfo;
    use joshua_core::decode::decode_file;
    use joshua_core::export::render_mix;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::mixer::{METRONOME, SharedState};
    use joshua_core::recording::AlignedTake;
    use joshua_core::separation::StemFormat;
    use joshua_core::wav::{StereoWavWriter, write_stereo_wav};

    use super::*;
    use crate::jobs::JobQueue;
    use crate::player::open_session;
    use crate::state::LoadedSong;

    const RATE: u32 = 22_050;

    /// The phone app with one song of three seconds, open in the mixer.
    fn phone() -> (tempfile::TempDir, AppState, Workspace, String) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let path = dir.path().join("song.wav");
        let tone = (0..RATE * 3).map(|i| (i as f32 * 0.06).sin() * 0.4).collect();
        write_stereo_wav(&path, &StereoBuffer::from_mono(RATE, tone).unwrap()).unwrap();
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &false.into(),
        };
        let project = import_song(&ws, &path, &opts).unwrap();
        let id = project.id.clone();
        let state = start_app(dir.path());
        *lock(&state.current) = Some(LoadedSong { project, dirty: false, superseded: false, session_rate: RATE });
        (dir, state, ws, id)
    }

    fn start_app(dir: &std::path::Path) -> AppState {
        let state = AppState::new(dir.join("settings.json"), dir.join("models"), JobQueue::default(), true);
        state.open_phone_library(&dir.join("ws")).unwrap();
        state
    }

    fn played(frames: usize) -> Vec<f32> {
        (0..frames).map(|i| (i as f32 * 0.31).sin() * if i % 5_000 < 900 { 0.9 } else { 0.02 }).collect()
    }

    /// A recording as the writer leaves it when the app is closed: one second
    /// of count-in, then `secs` of the song.
    fn recording(ws: &Workspace, song: &str, created_unix: u64, secs: u32) -> (Capture, Vec<f32>) {
        let info = CaptureInfo {
            song_id: song.to_owned(),
            created_unix,
            input_rate: RATE,
            song_rate: RATE,
            latency_frames: 100.0,
        };
        let capture = Capture::create(ws, &info).unwrap();
        let sound = played((RATE * (secs + 1)) as usize);
        let mut audio = StereoWavWriter::create(&capture.audio_path(), RATE).unwrap();
        audio.write(&sound, &sound).unwrap();
        audio.checkpoint().unwrap();
        std::mem::forget(audio);
        let blocks = sound.len() as u64 / 441;
        let markers: Vec<_> = (1..=blocks)
            .map(|b| Marker { input_frames: b * 441, song_pos: (b * 441).saturating_sub(u64::from(RATE)) as i64 })
            .collect();
        capture.marker_writer().unwrap().write(&markers).unwrap();
        (capture, sound)
    }

    fn takes(ws: &Workspace, song: &str) -> Vec<TakeEntry> {
        TakeHistory::open(ws, song).unwrap().entries()
    }

    #[test]
    fn a_recording_left_by_a_closed_app_becomes_a_take_exactly_as_it_arrived() {
        let (dir, state, ws, song) = phone();
        let (_, sound) = recording(&ws, &song, 60, 2);
        drop(state);

        let state = start_app(dir.path());
        save_left(&state, unfinished(&ws));
        let left = left_recordings(&state).unwrap();
        assert!(left.unsaved.is_empty());
        assert_eq!((left.recovered.len(), left.recovered[0].song_id.as_str()), (1, song.as_str()));
        assert!(left_recordings(&state).unwrap().recovered.is_empty(), "reported once");

        let take = takes(&ws, &song).remove(0);
        assert!(take.active);
        let s = &take.settings;
        assert_eq!((s.gain_db, s.room, s.tone, s.body, s.pan), (0.0, 0.0, 0.0, 0.0, 0.0));
        // Moved by the count-in and the latency, and nothing else.
        let saved = decode_file(&ws.song_dir(&song).unwrap().join(&s.file), ws.limits()).unwrap();
        let skipped = RATE as usize + 100;
        assert!(saved.frames() + skipped >= sound.len() - 1);
        for (side, samples) in [saved.left(), saved.right()].into_iter().enumerate() {
            for (i, (saved, played)) in samples.iter().zip(&sound[skipped..]).enumerate() {
                assert!((saved - played).abs() < 1e-3, "side {side}, frame {i}: saved {saved}, played {played}");
            }
        }
    }

    #[test]
    fn a_recording_that_cannot_be_saved_stays_until_the_user_decides() {
        let (dir, state, ws, song) = phone();
        let (kept, _) = recording(&ws, "a-song-that-is-gone", 60, 2);
        let (stuck, _) = recording(&ws, &song, 70, 2);
        assert!(stuck.first_try()); // saving it is what closed the app
        save_left(&state, unfinished(&ws));
        assert!(takes(&ws, &song).is_empty());

        for _ in 0..2 {
            let state = start_app(dir.path());
            save_left(&state, unfinished(&ws));
            let left = left_recordings(&state).unwrap();
            assert!(left.recovered.is_empty());
            let unsaved: Vec<_> = left.unsaved.iter().map(|l| (l.id.as_str(), l.title.is_some())).collect();
            assert_eq!(unsaved, [(kept.id(), false), (stuck.id(), true)]);
            assert!((left.unsaved[1].length_secs - 3.0).abs() < 1e-6 && left.unsaved[1].bytes > 100_000);
        }
        // "Try again" works for the one whose song exists.
        assert!(save(&state, kept).is_err());
        assert!(save(&state, stuck).unwrap().is_some());
        assert_eq!((takes(&ws, &song).len(), unfinished(&ws).len()), (1, 1));
    }

    #[test]
    fn stopping_in_the_count_in_leaves_nothing_behind() {
        let (_dir, state, ws, song) = phone();
        let (capture, _) = recording(&ws, &song, 60, 0);
        assert_eq!(save(&state, capture).unwrap(), None);
        assert!(unfinished(&ws).is_empty() && takes(&ws, &song).is_empty());
    }

    #[test]
    fn recording_again_keeps_the_earlier_take_and_the_open_song_does_not_undo_it() {
        let (_dir, state, ws, song) = phone();
        lock(&state.settings).record_offset_ms = 35.0;
        for minute in 1..=2 {
            // The musician changed the mix; it is saved with the old takes.
            crate::commands::with_song(&state, |open| {
                (open.dirty, open.project.master_gain_db) = (true, -3.0);
                Ok(())
            })
            .unwrap();
            let (capture, _) = recording(&ws, &song, minute * 60, 1);
            save(&state, capture).unwrap().unwrap();
            flush_dirty(&state);
        }
        let list = takes(&ws, &song);
        assert_eq!(
            list.iter().map(|t| (t.settings.created_unix, t.active)).collect::<Vec<_>>(),
            [(120, true), (60, false)]
        );
        assert!(list.iter().all(|t| t.shift_ms == 35.0), "moved apart from the sound, so it can be undone");
        assert_eq!(ws.load_project(&song).unwrap().master_gain_db, -3.0);

        // A new name survives the next save of the open song.
        *lock(&state.current) = Some(LoadedSong {
            project: ws.load_project(&song).unwrap(),
            dirty: false,
            superseded: false,
            session_rate: RATE,
        });
        let id = list[0].settings.id.clone();
        rename(&state, &id, "Solo").unwrap();
        lock(&state.current).as_mut().unwrap().dirty = true;
        flush_dirty(&state);
        assert_eq!(takes(&ws, &song)[0].settings.name, "Solo");
        assert!(rename(&state, "take-99", "x").is_err() && rename(&state, "../x", "x").is_err());
    }

    /// The left side of the song with nothing but its take.
    fn take_alone(ws: &Workspace, song: &str, phone: bool) -> Vec<f32> {
        let (session, _) = open_session(ws, &ws.load_project(song).unwrap(), RATE, phone).unwrap();
        let (mut sound, end) = (Vec::new(), session.length);
        let mute = |s: &SharedState| [0, METRONOME].into_iter().for_each(|i| s.channels[i].set_mute(true));
        let mut sink = |left: &[f32], _: &[f32]| {
            sound.extend_from_slice(left);
            Ok(())
        };
        render_mix(Box::new(session), &mute, 0, end, &mut sink, &|_| {}, &false.into()).unwrap();
        sound
    }

    #[test]
    fn a_moved_take_is_heard_earlier_or_later() {
        let (_dir, state, ws, song) = phone();
        let audio = StereoBuffer::new(RATE, vec![0.5; 2_000], vec![0.5; 2_000]).unwrap();
        for (recording, start) in [("aa", 10_000), ("bb", 0)] {
            let take = AlignedTake { start, audio: audio.clone() };
            let id = edit(&state, &song, |takes| takes.add(recording, 1, &take, 0.0)).unwrap().id;
            for (ms, moved) in [(0.0, 0i64), (20.0, -441), (-20.0, 441), (500.0, -11_025)] {
                edit(&state, &song, |takes| takes.set_shift(&id, ms)).unwrap();
                for phone in [false, true] {
                    let sound = take_alone(&ws, &song, phone);
                    let heard = |i: i64| sound.get(i as usize).copied().unwrap_or(0.0) > 0.4;
                    let (from, to) = (start + moved, start + moved + 2_000);
                    for i in [from - 2, from + 1, to - 2, to + 1].into_iter().filter(|i| *i >= 0) {
                        assert_eq!(heard(i), (from..to).contains(&i), "take at {start} moved by {ms} ms, frame {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn freeing_or_replacing_instruments_does_not_touch_any_take() {
        let (_dir, state, ws, song) = phone();
        for minute in 1..=3 {
            save(&state, recording(&ws, &song, minute * 60, 1).0).unwrap().unwrap();
        }
        let before = takes(&ws, &song);
        let sep = joshua_core::separation::spectral::SpectralSeparator::default();
        for format in [StemFormat::Wav, StemFormat::Flac] {
            let stems = joshua_core::stems::separate_song(&ws, &song, &sep, format, &|_, _| {}, &false.into()).unwrap();
            stems.publish(&ws).unwrap();
            assert_eq!(takes(&ws, &song), before);
            joshua_core::stems::free_stems(&ws, &song).unwrap();
            assert_eq!(takes(&ws, &song), before);
        }
    }

    #[test]
    fn deleting_a_song_takes_its_unsaved_recordings_along_but_not_while_busy() {
        let (_dir, state, ws, song) = phone();
        recording(&ws, &song, 60, 1);
        let (other, _) = recording(&ws, "another-song", 60, 1);
        {
            let _busy = lock(&state.takes.busy);
            assert!(forget_song(&state, &ws, &song).is_err());
            assert_eq!(unfinished(&ws).len(), 2);
        }
        forget_song(&state, &ws, &song).unwrap();
        assert_eq!(unfinished(&ws), [other]);
    }

    fn seen(frames: u64, position: Option<i64>) -> Seen {
        let recording = recorder::Progress { frames, writer_gone: false, device_changed: false };
        Seen { playing: true, position, recording }
    }

    /// Looks every 250 ms; returns how a recording ends and when.
    fn watch(looks: impl IntoIterator<Item = Seen>) -> Option<(Ending, u64)> {
        let mut watch = Watch::default();
        looks.into_iter().enumerate().find_map(|(i, seen)| {
            let ms = i as u64 * 250;
            Some((watch.judge(Duration::from_millis(ms), &seen)?, ms))
        })
    }

    #[test]
    fn a_recording_ends_when_the_phone_takes_the_sound_away() {
        let running = |i: u64| seen(100 + i, Some(i as i64));
        // A long count-in does not count as a stopped song.
        let count_in = (0..60).map(|i| seen(100 + i, None));
        assert_eq!(watch(count_in.chain((60..200).map(running))), None);

        // A call: neither microphone nor song move any more.
        let call = (0..10).map(running).chain((0..20).map(|_| running(9)));
        assert_eq!(watch(call), Some((Ending::Interrupted, 9 * 250 + 1_750)));
        let output_gone = (0..30).map(|i| seen(100 + i, Some(5)));
        assert_eq!(watch(output_gone).map(|e| e.0), Some(Ending::Interrupted));

        // The end of the song, or pause on the lock screen.
        let ended = (0..10).map(running).chain([Seen { playing: false, ..running(10) }]);
        assert_eq!(watch(ended), Some((Ending::SongEnded, 2_500)));

        let with = |i: u64, writer_gone, device_changed| {
            let recording = recorder::Progress { frames: 100 + i, writer_gone, device_changed };
            Seen { recording, ..running(i) }
        };
        // Opening the microphone changes the route too; later changes count.
        assert_eq!(watch((0..4).map(|i| with(i, false, true)).chain((4..50).map(running))), None);
        assert_eq!(watch((0..50).map(|i| with(i, false, i == 20))), Some((Ending::InputChanged, 5_000)));
        assert_eq!(watch((0..50).map(|i| with(i, i == 8, false))), Some((Ending::DiskFull, 2_000)));

        // The whole app was stopped in the background.
        let mut watch = Watch::default();
        assert_eq!(watch.judge(Duration::from_millis(250), &running(1)), None);
        assert_eq!(watch.judge(Duration::from_secs(60), &running(2)), Some(Ending::Interrupted));
    }
}
