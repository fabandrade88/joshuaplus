//! IPC commands. Every argument coming from the webview is treated as
//! untrusted: IDs are re-validated by the core, numbers are checked for
//! finiteness and range, collections are size-capped.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use joshua_ai::HTDEMUCS_6S;
#[cfg(desktop)]
use joshua_ai::cloud::LalalSeparator;
use joshua_core::folders::Folder;
use joshua_core::metronome::{ClickSound, ClickTrack, plan_count_in};
use joshua_core::mixer::{MAX_TRACKS, METRONOME};
use joshua_core::project::{MAX_TAKE_DB, SongProject};
use joshua_core::separation::StemFormat;
use joshua_core::tempo::{BeatAnalysis, TempoEdit, TempoMode};
use joshua_core::workspace::{SongSummary, Workspace};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::{ApiError, ApiResult};
use crate::jobs::{MAX_FILES_PER_REQUEST, Origin};
use crate::library;
use crate::limits::Limits;
use crate::player::{apply_mix, open_session};
use crate::practice::play_as_it_is;
use crate::settings::{LOCALES, SeparatorChoice};
use crate::state::{AppState, LoadedSong, lock};
use crate::ticker::flush_dirty;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: &'static str,
    pub locale: Option<String>,
    pub workspace: Option<String>,
    pub inbox: Option<String>,
    pub separator: SeparatorChoice,
    /// Studio engine model present on disk.
    pub model_installed: bool,
    pub model_size_mb: u64,
    /// A cloud API key is stored (the key itself never leaves the backend).
    pub cloud_configured: bool,
    pub audio: Option<AudioInfo>,
    pub audio_error: Option<String>,
    pub output_device: Option<String>,
    /// Effective export folder, and whether the user chose it.
    pub export_dir: Option<String>,
    pub export_dir_custom: bool,
    /// Recommended library location (`<Music>/Joshua+`) and the Music folder.
    pub suggested_workspace: Option<String>,
    pub music_dir: Option<String>,
    /// The user is told about new releases.
    pub update_check: bool,
    /// Takes are balanced automatically after recording.
    pub auto_balance: bool,
    /// How the instruments of new separations are stored.
    pub stem_format: StemFormat,
    pub lyrics_auto: bool,
    /// Running as the phone app.
    pub phone: bool,
    pub limits: Limits,
    /// No other app sees the library, so exports are only there to be shared
    /// (Android; see [`crate::phone::clear_exports`]).
    pub private_library: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongView {
    pub project: SongProject,
    pub peaks: Vec<Vec<u8>>,
    pub audio_ready: bool,
    /// Album cover as a `data:` URL.
    pub cover: Option<String>,
}

/// Library entry with its cover thumbnail (`data:` URL).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongListItem {
    #[serde(flatten)]
    pub summary: SongSummary,
    pub cover: Option<String>,
    /// Space the separated instruments take (phone app).
    pub stems_bytes: u64,
}

fn cover_url(ws: &Workspace, id: &str, thumbnail: bool) -> Option<String> {
    let path = ws.cover_path(id, thumbnail).ok().flatten()?;
    joshua_core::metadata::jpeg_data_url(&path).ok()
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrackPatch {
    pub gain_db: Option<f32>,
    pub pan: Option<f32>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
    /// Room send, recorded takes only (`0..=1`).
    pub room: Option<f32>,
    /// How much of the tone match is heard, recorded takes only (`0..=1`).
    pub tone: Option<f32>,
    /// Extra low end, recorded takes only (`0..=1`).
    pub body: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetronomePatch {
    pub gain_db: Option<f32>,
    pub muted: Option<bool>,
    pub count_in: Option<bool>,
    pub count_in_bars: Option<u8>,
    pub sound: Option<ClickSound>,
}

fn checked_db(v: Option<f32>) -> ApiResult<Option<f32>> {
    level_up_to(12.0, v)
}

fn level_up_to(max: f32, v: Option<f32>) -> ApiResult<Option<f32>> {
    match v {
        Some(db) if !db.is_finite() => Err(ApiError::invalid("gain must be finite")),
        Some(db) => Ok(Some(db.clamp(-96.0, max))),
        None => Ok(None),
    }
}

fn checked_secs(secs: f64) -> ApiResult<f64> {
    if secs.is_finite() && secs >= 0.0 { Ok(secs) } else { Err(ApiError::invalid("time must be ≥ 0")) }
}

#[tauri::command]
pub fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let settings = lock(&state.settings).clone();
    let ws = state.workspace().ok();
    let music = app.path().audio_dir().ok();
    let audio = lock(&state.engine).as_ref().map(|e| {
        let i = e.info();
        AudioInfo { device: i.device_name.clone(), sample_rate: i.sample_rate, channels: i.channels }
    });
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        locale: settings.locale,
        workspace: ws.as_ref().map(|w| w.root().display().to_string()),
        inbox: ws.as_ref().map(|w| w.inbox_dir().display().to_string()),
        separator: settings.separator,
        model_installed: state.model_installed(),
        model_size_mb: HTDEMUCS_6S.size / 1_000_000,
        cloud_configured: settings.cloud_key.is_some(),
        audio,
        audio_error: lock(&state.engine_error).clone(),
        output_device: settings.output_device,
        export_dir: state.export_dir().ok().map(|d| d.display().to_string()),
        export_dir_custom: settings.export_dir.is_some(),
        suggested_workspace: music.as_ref().map(|m| m.join("Joshua+").display().to_string()),
        music_dir: music.map(|m| m.display().to_string()),
        update_check: settings.update_check,
        auto_balance: settings.auto_balance,
        stem_format: settings.stem_format,
        lyrics_auto: settings.lyrics_auto,
        phone: state.phone,
        limits: Limits::of(state.phone),
        private_library: cfg!(target_os = "android"),
    }
}

#[tauri::command]
pub fn set_locale(state: State<'_, AppState>, locale: String) -> ApiResult<()> {
    if !LOCALES.contains(&locale.as_str()) {
        return Err(ApiError::invalid("unsupported locale"));
    }
    lock(&state.settings).locale = Some(locale);
    state.save_settings()
}

#[tauri::command]
pub fn set_separator(state: State<'_, AppState>, separator: SeparatorChoice) -> ApiResult<()> {
    lock(&state.settings).separator = separator;
    state.save_settings()
}

/// Switches the library folder. With `move_library`, the songs, folders,
/// inbox and exports of the current library are moved there first (the
/// destination must be empty); otherwise the folder is opened as it is (an
/// existing Joshua+ library, or a new empty one).
#[tauri::command]
pub async fn set_workspace(app: AppHandle, path: String, move_library: Option<bool>) -> ApiResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let path = PathBuf::from(path);
        if !path.is_absolute() || path.parent().is_none() {
            return Err(ApiError::invalid("choose a folder other than the filesystem root"));
        }
        if crate::recorder::is_recording(&state) {
            return Err(ApiError::new("recording", "stop the recording first"));
        }
        let _loading = lock(&state.load_lock);
        flush_dirty(&state);
        // Nothing may keep using the old files while they move.
        *lock(&state.current) = None;
        if let Some(engine) = lock(&state.engine).as_mut() {
            engine.shared().pause();
            let _ = engine.load(None);
        }
        let ws = match (move_library.unwrap_or(false), state.workspace().ok()) {
            (true, Some(old)) => joshua_core::workspace::move_library(&old, &path)?,
            _ => Workspace::open(&path, joshua_core::security::Limits::default())?,
        };
        let root = ws.root().display().to_string();
        *state.workspace.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ws.clone());
        lock(&state.settings).workspace = Some(ws.root().to_path_buf());
        state.save_settings()?;
        crate::backfill::start(app.clone());
        #[cfg(desktop)]
        crate::lyrics_lookup::wake();
        Ok(root)
    })
    .await
    .map_err(|_| ApiError::new("internal", "workspace change crashed"))?
}

/// Sets (or, with `None`, resets) the export folder. It must be an existing
/// real folder; files are only ever created inside it, never overwritten.
#[tauri::command]
pub fn set_export_dir(state: State<'_, AppState>, path: Option<String>) -> ApiResult<Option<String>> {
    let dir = match path {
        None => None,
        Some(p) => {
            let p = PathBuf::from(p);
            let real = std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
            if !p.is_absolute() || p.parent().is_none() || !real {
                return Err(ApiError::invalid("choose an existing folder"));
            }
            Some(p.canonicalize().map_err(|e| ApiError::new("io", e.kind().to_string()))?)
        }
    };
    lock(&state.settings).export_dir = dir;
    state.save_settings()?;
    Ok(state.export_dir().ok().map(|d| d.display().to_string()))
}

#[tauri::command]
pub fn list_songs(state: State<'_, AppState>) -> ApiResult<Vec<SongListItem>> {
    let ws = state.workspace()?;
    Ok(ws
        .list_songs()?
        .into_iter()
        .map(|summary| {
            let cover = if summary.has_cover { cover_url(&ws, &summary.id, true) } else { None };
            let stems_bytes = if state.phone { joshua_core::stems::stems_bytes(&ws, &summary.id) } else { 0 };
            SongListItem { summary, cover, stems_bytes }
        })
        .collect())
}

#[tauri::command]
pub fn rename_song(state: State<'_, AppState>, id: String, title: String) -> ApiResult<String> {
    if title.chars().count() > 200 {
        return Err(ApiError::invalid("title too long"));
    }
    flush_dirty(&state);
    library::rename_song(&state, &id, &title)
}

#[tauri::command]
pub fn import_files(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    folder: Option<String>,
) -> ApiResult<Vec<u64>> {
    let ws = state.workspace()?;
    if paths.len() > MAX_FILES_PER_REQUEST {
        return Err(ApiError::invalid("too many files at once"));
    }
    if let Some(f) = &folder
        && !ws.list_folders()?.iter().any(|x| &x.id == f)
    {
        return Err(ApiError::new("not_found", "folder not found"));
    }
    Ok(paths
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .filter_map(|p| state.jobs.enqueue(&app, p, folder.clone(), Origin::Chosen))
        .collect())
}

// ── Folders ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>) -> ApiResult<Vec<Folder>> {
    Ok(state.workspace()?.list_folders()?)
}

// Changing folders writes a file for every song they hold. That happens off
// the main thread, which draws the interface.

#[tauri::command(async)]
pub fn create_folder(state: State<'_, AppState>, name: String, color: String) -> ApiResult<Folder> {
    let _changing = lock(&state.folder_lock);
    let ws = state.workspace()?;
    Limits::of(state.phone).allow_list(ws.list_folders()?.len())?;
    Ok(ws.create_folder(&name, &color)?)
}

#[tauri::command(async)]
pub fn update_folder(
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    color: Option<String>,
) -> ApiResult<Folder> {
    let _changing = lock(&state.folder_lock);
    Ok(state.workspace()?.update_folder(&id, name.as_deref(), color.as_deref())?)
}

#[tauri::command(async)]
pub fn delete_folder(state: State<'_, AppState>, id: String) -> ApiResult<()> {
    library::delete_folder(&state, &id)
}

/// Saves the playlist order of a folder; returns the order actually stored.
#[tauri::command(async)]
pub fn reorder_folder(state: State<'_, AppState>, id: String, order: Vec<String>) -> ApiResult<Vec<String>> {
    if order.len() > joshua_core::folders::MAX_PLAYLIST {
        return Err(ApiError::invalid("playlist too long"));
    }
    let _changing = lock(&state.folder_lock);
    Ok(state.workspace()?.reorder_folder(&id, &order)?)
}

#[tauri::command(async)]
pub fn move_song(state: State<'_, AppState>, id: String, folder: Option<String>) -> ApiResult<()> {
    library::move_song(&state, &id, folder.as_deref())
}

// ── Engines ─────────────────────────────────────────────────────────────────

/// Downloads the studio engine model now (instead of on the first import).
/// Progress is reported through `model-progress` events (0..1).
#[tauri::command]
pub async fn download_model(app: AppHandle) -> ApiResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        crate::phone::check_memory(&app)?;
        let report = |p: f32| {
            let _ = app.emit("model-progress", p);
        };
        state.ensure_model(&report, &AtomicBool::new(false))
    })
    .await
    .map_err(|_| ApiError::new("internal", "download crashed"))?
}

/// Validates a LALAL.AI key against the service and stores it.
/// Returns the processing minutes left on the account.
#[cfg(desktop)]
#[tauri::command]
pub async fn set_cloud_key(app: AppHandle, key: String) -> ApiResult<f64> {
    tauri::async_runtime::spawn_blocking(move || {
        let client = LalalSeparator::new(&key).map_err(|_| ApiError::new("cloud_key_invalid", "invalid key"))?;
        let minutes = client.minutes_left().map_err(|e| ApiError::new("cloud_key_invalid", e.to_string()))?;
        let state = app.state::<AppState>();
        lock(&state.settings).cloud_key = Some(key.trim().to_owned());
        state.save_settings()?;
        Ok(minutes)
    })
    .await
    .map_err(|_| ApiError::new("internal", "validation crashed"))?
}

#[cfg(desktop)]
#[tauri::command]
pub fn clear_cloud_key(state: State<'_, AppState>) -> ApiResult<()> {
    {
        let mut s = lock(&state.settings);
        s.cloud_key = None;
        if s.separator == SeparatorChoice::Cloud {
            s.separator = SeparatorChoice::Studio;
        }
    }
    state.save_settings()
}

#[tauri::command]
pub fn cancel_job(app: AppHandle, state: State<'_, AppState>, id: u64) -> bool {
    state.jobs.cancel(&app, id)
}

#[tauri::command]
pub fn delete_song(app: AppHandle, state: State<'_, AppState>, id: String) -> ApiResult<()> {
    let ws = state.workspace()?;
    if state.phone {
        crate::takes::forget_song(&state, &ws, &id)?;
    }
    state.jobs.cancel_separation(&app, &id);
    {
        let mut current = lock(&state.current);
        if current.as_ref().is_some_and(|s| s.project.id == id) {
            *current = None;
            if let Some(engine) = lock(&state.engine).as_mut() {
                engine.load(None)?;
            }
        }
    }
    Ok(ws.delete_song(&id)?)
}

/// Decodes the song's stems and installs them in the audio engine.
#[tauri::command]
pub async fn load_song(app: AppHandle, id: String) -> ApiResult<SongView> {
    tauri::async_runtime::spawn_blocking(move || load_song_blocking(&app, &id))
        .await
        .map_err(|_| ApiError::new("internal", "loader crashed"))?
}

pub(crate) fn load_song_blocking(app: &AppHandle, id: &str) -> ApiResult<SongView> {
    let state = app.state::<AppState>();
    if crate::recorder::is_recording(&state) {
        return Err(ApiError::new("recording", "stop the recording first"));
    }
    // One load at a time: two overlapping loads could leave the engine
    // playing one song while `current` (and the UI) refer to the other.
    let _loading = lock(&state.load_lock);
    flush_dirty(&state);
    let ws = state.workspace()?;
    let mut project = ws.load_project(id)?;
    if state.phone {
        state.ensure_engine();
    }
    let rate = lock(&state.engine).as_ref().map_or(project.sample_rate, |e| e.info().sample_rate);
    let (session, peaks) = open_session(&ws, &project, rate, state.phone)?;

    let mut audio_ready = false;
    let another = lock(&state.current).as_ref().is_none_or(|open| open.project.id != id);
    if let Some(engine) = lock(&state.engine).as_mut() {
        if another {
            play_as_it_is(engine.shared());
        }
        apply_mix(engine.shared(), &project);
        engine.shared().set_loop(None);
        engine.shared().seek(0);
        engine.load(Some(Box::new(session)))?;
        let _ = engine.shared().take_ended(); // stale "ended" of the previous song
        audio_ready = true;
    }
    let mut current = lock(&state.current);
    // Edits made to the previous song while this one was decoding.
    if let Some(old) = current.as_ref().filter(|s| s.dirty)
        && let Err(e) = crate::ticker::save(&ws, old)
    {
        log::warn!("could not save previous song: {e}");
    }
    // Renamed or moved to another folder while it was being opened.
    if let Ok(saved) = ws.load_project(id) {
        (project.title, project.title_edited, project.folder) = (saved.title, saved.title_edited, saved.folder);
    }
    *current = Some(LoadedSong { project: project.clone(), dirty: false, superseded: false, session_rate: rate });
    Ok(song_view(&ws, project, peaks, audio_ready))
}

pub(crate) fn song_view(ws: &Workspace, project: SongProject, peaks: Vec<Vec<u8>>, audio_ready: bool) -> SongView {
    let cover = if project.has_cover { cover_url(ws, &project.id, false) } else { None };
    SongView { project, peaks, audio_ready, cover }
}

pub(crate) fn with_song<T>(state: &AppState, f: impl FnOnce(&mut LoadedSong) -> ApiResult<T>) -> ApiResult<T> {
    lock(&state.current).as_mut().map_or_else(|| Err(ApiError::no_song()), f)
}

#[tauri::command]
pub fn play(state: State<'_, AppState>) -> ApiResult<()> {
    start_playback(&state)
}

/// Starts playback (with the count-in, if enabled). Shared with recording.
pub(crate) fn start_playback(state: &AppState) -> ApiResult<()> {
    let shared = state.shared()?;
    with_song(state, |song| {
        if shared.is_playing() {
            return Ok(());
        }
        // Pressing play at the very end starts over (or at the loop start).
        #[allow(clippy::cast_possible_truncation)]
        let end = (song.project.duration_secs * f64::from(song.session_rate)) as i64;
        if shared.position() >= end - i64::from(song.session_rate / 100) {
            shared.seek(0);
        }
        let m = &song.project.metronome;
        if m.count_in {
            // Count-in continues the song's own grid, so the music enters on time.
            if let Some(plan) =
                plan_count_in(&song.project.analysis, song.session_rate, shared.position(), m.count_in_bars)
            {
                shared.arm_count_in(&plan);
            }
        }
        shared.play();
        state.player.started();
        Ok(())
    })
}

#[tauri::command]
pub fn pause(state: State<'_, AppState>) -> ApiResult<()> {
    state.shared()?.pause();
    Ok(())
}

#[tauri::command]
pub fn seek(state: State<'_, AppState>, seconds: f64) -> ApiResult<()> {
    let secs = checked_secs(seconds)?;
    let shared = state.shared()?;
    with_song(&state, |song| {
        #[allow(clippy::cast_possible_truncation)]
        shared.seek((secs * f64::from(song.session_rate)) as i64);
        Ok(())
    })
}

#[tauri::command]
pub fn set_loop(state: State<'_, AppState>, start: Option<f64>, end: Option<f64>) -> ApiResult<()> {
    let shared = state.shared()?;
    with_song(&state, |song| {
        let rate = f64::from(song.session_rate);
        let region = match (start, end) {
            (Some(a), Some(b)) => {
                let (a, b) = (checked_secs(a)?, checked_secs(b)?.min(song.project.duration_secs));
                if b - a < 0.05 {
                    return Err(ApiError::invalid("loop too short"));
                }
                #[allow(clippy::cast_possible_truncation)]
                Some(((a * rate) as i64, (b * rate) as i64))
            }
            _ => None,
        };
        shared.set_loop(region);
        Ok(())
    })
}

#[tauri::command]
pub fn update_track(state: State<'_, AppState>, index: usize, patch: TrackPatch) -> ApiResult<()> {
    let gain = checked_db(patch.gain_db)?;
    if patch.pan.is_some_and(|p| !p.is_finite()) {
        return Err(ApiError::invalid("pan must be finite"));
    }
    let shared = state.shared().ok();
    with_song(&state, |song| {
        let track = song.project.tracks.get_mut(index).ok_or_else(|| ApiError::invalid("no such track"))?;
        let ch = shared.as_ref().map(|s| &s.channels[index]);
        if let Some(db) = gain {
            track.gain_db = db;
            ch.inspect(|c| c.set_gain_db(db));
        }
        if let Some(pan) = patch.pan.map(|p| p.clamp(-1.0, 1.0)) {
            track.pan = pan;
            ch.inspect(|c| c.set_pan(pan));
        }
        if let Some(m) = patch.muted {
            track.muted = m;
            ch.inspect(|c| c.set_mute(m));
        }
        if let Some(s) = patch.solo {
            track.solo = s;
            ch.inspect(|c| c.set_solo(s));
        }
        song.dirty = true;
        Ok(())
    })
}

#[tauri::command]
pub fn update_metronome(state: State<'_, AppState>, patch: MetronomePatch) -> ApiResult<()> {
    let gain = checked_db(patch.gain_db)?;
    let shared = state.shared().ok();
    with_song(&state, |song| {
        let m = &mut song.project.metronome;
        let ch = shared.as_ref().map(|s| &s.channels[METRONOME]);
        if let Some(db) = gain {
            m.gain_db = db;
            ch.inspect(|c| c.set_gain_db(db));
        }
        if let Some(muted) = patch.muted {
            m.muted = muted;
            ch.inspect(|c| c.set_mute(muted));
        }
        if let Some(ci) = patch.count_in {
            m.count_in = ci;
        }
        if let Some(bars) = patch.count_in_bars {
            if !(1..=4).contains(&bars) {
                return Err(ApiError::invalid("count-in must be 1–4 bars"));
            }
            m.count_in_bars = bars;
        }
        if let Some(sound) = patch.sound {
            m.sound = sound;
            if let Some(s) = shared.as_ref() {
                s.set_click_voice(sound.index());
            }
        }
        song.dirty = true;
        Ok(())
    })
}

/// Group level / mute of the whole song (all stems).
#[tauri::command]
pub fn update_song_bus(state: State<'_, AppState>, gain_db: Option<f32>, muted: Option<bool>) -> ApiResult<()> {
    let gain = checked_db(gain_db)?;
    let shared = state.shared().ok();
    with_song(&state, |song| {
        if let Some(db) = gain {
            song.project.song_gain_db = db;
            shared.as_ref().inspect(|s| s.song_bus.set_gain_db(db));
        }
        if let Some(m) = muted {
            song.project.song_muted = m;
            shared.as_ref().inspect(|s| s.song_bus.set_mute(m));
        }
        song.dirty = true;
        Ok(())
    })
}

/// Detects the tempo again with the current algorithm.
#[tauri::command]
pub async fn reanalyze_tempo(app: AppHandle, mode: Option<TempoMode>) -> ApiResult<BeatAnalysis> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let ws = state.workspace()?;
        let project = with_song(&state, |song| Ok(song.project.clone()))?;
        let analysis = joshua_core::import::reanalyze_tempo(&ws, &project, mode.unwrap_or(TempoMode::Auto))?;
        let rate = with_song(&state, |song| {
            // The user may have opened another song during the analysis.
            if song.project.id != project.id {
                return Err(ApiError::new("cancelled", "song changed during analysis"));
            }
            song.project.analysis = analysis.clone();
            song.dirty = true;
            Ok(song.session_rate)
        })?;
        if let Some(engine) = lock(&state.engine).as_mut() {
            engine.set_click(ClickTrack::from_analysis(&analysis, rate))?;
        }
        Ok(analysis)
    })
    .await
    .map_err(|_| ApiError::new("internal", "analysis crashed"))?
}

/// Applies a manual tempo correction and swaps the click track live.
#[tauri::command]
pub fn edit_tempo(state: State<'_, AppState>, edit: TempoEdit) -> ApiResult<BeatAnalysis> {
    let (analysis, rate) = with_song(&state, |song| {
        let edited =
            song.project.analysis.edited(edit.clone()).ok_or_else(|| ApiError::invalid("tempo out of range"))?;
        song.project.analysis = edited.clone();
        // A typed tempo is remembered: detecting again offers it back.
        if let TempoEdit::SetBpm { bpm, .. } = edit {
            song.project.typed_bpm = Some(bpm);
        }
        song.dirty = true;
        Ok((edited, song.session_rate))
    })?;
    if let Some(engine) = lock(&state.engine).as_mut() {
        engine.set_click(ClickTrack::from_analysis(&analysis, rate))?;
    }
    Ok(analysis)
}

/// Forgets the tempo the user typed (the reminder under the BPM goes away).
#[tauri::command]
pub fn forget_typed_bpm(state: State<'_, AppState>) -> ApiResult<()> {
    with_song(&state, |song| {
        song.project.typed_bpm = None;
        song.dirty = true;
        Ok(())
    })
}

#[tauri::command]
pub fn set_master_gain(state: State<'_, AppState>, gain_db: f32) -> ApiResult<()> {
    let db = checked_db(Some(gain_db))?.unwrap_or(0.0);
    if let Ok(shared) = state.shared() {
        shared.master_gain.store(joshua_core::audio::db_to_gain(db));
    }
    with_song(&state, |song| {
        song.project.master_gain_db = db;
        song.dirty = true;
        Ok(())
    })
}

#[tauri::command]
pub fn list_output_devices() -> Vec<DeviceView> {
    joshua_engine::list_output_devices()
        .into_iter()
        .map(|d| DeviceView { id: d.id, name: d.name, is_default: d.is_default })
        .collect()
}

/// Switches the output device and reloads the open song at the new rate.
#[tauri::command]
pub async fn set_output_device(app: AppHandle, id: Option<String>) -> ApiResult<()> {
    if id.as_ref().is_some_and(|d| d.len() > 512) {
        return Err(ApiError::invalid("device id too long"));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        lock(&state.settings).output_device = id;
        state.save_settings()?;
        state.start_engine();
        crate::devices::restart_inputs(&state);
        let current_id = lock(&state.current).as_ref().map(|s| s.project.id.clone());
        if let Some(id) = current_id {
            load_song_blocking(&app, &id)?;
        }
        Ok(())
    })
    .await
    .map_err(|_| ApiError::new("internal", "device switch crashed"))?
}

// ── Recording, takes and export ─────────────────────────────────────────────

/// Result of a finished recording.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingResult {
    pub song: SongView,
    /// Takes added to the song.
    pub added: usize,
    /// Audio was lost because the disk could not keep up.
    pub overflowed: bool,
    /// An input arrived overdriven: the level (dBFS) its loudest hits were
    /// squashed at before reaching the computer. Its take is saved as it arrived.
    pub saturated_db: Option<f32>,
}

/// Starts recording every armed input and plays the song (with count-in).
/// `video`: the video studio is filming, so no armed input is required.
/// Returns the song time (seconds) the music starts from after the count-in.
#[tauri::command]
pub fn start_recording(state: State<'_, AppState>, video: Option<bool>) -> ApiResult<f64> {
    let start = crate::recorder::start(&state, video.unwrap_or(false))?;
    let rate = lock(&state.current).as_ref().map_or(0, |s| s.session_rate);
    Ok(if rate > 0 { start as f64 / f64::from(rate) } else { 0.0 })
}

/// Stops, aligns and saves the takes, then reloads the song with them and
/// puts the playhead back where the recording started.
#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> ApiResult<RecordingResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let stopped = crate::recorder::stop(&state)?;
        let song = load_song_blocking(&app, &stopped.song_id)?;
        if let Ok(shared) = state.shared() {
            shared.seek(stopped.start_pos);
        }
        Ok(RecordingResult {
            song,
            added: stopped.added,
            overflowed: stopped.overflowed,
            saturated_db: stopped.saturated_db,
        })
    })
    .await
    .map_err(|_| ApiError::new("internal", "recorder crashed"))?
}

/// Level, pan, mute and solo of a take.
#[tauri::command]
pub fn update_take(state: State<'_, AppState>, id: String, patch: TrackPatch) -> ApiResult<()> {
    let gain = level_up_to(MAX_TAKE_DB, patch.gain_db)?;
    if patch.pan.is_some_and(|p| !p.is_finite()) {
        return Err(ApiError::invalid("pan must be finite"));
    }
    if [patch.room, patch.tone, patch.body].iter().flatten().any(|v| !v.is_finite()) {
        return Err(ApiError::invalid("room and tone must be finite"));
    }
    let shared = state.shared().ok();
    with_song(&state, |song| {
        let stems = song.project.tracks.len();
        let j = song.project.takes.iter().position(|t| t.id == id).ok_or_else(|| ApiError::invalid("no such take"))?;
        let take = &mut song.project.takes[j];
        let ch = shared.as_ref().and_then(|s| s.channels.get(stems + j).filter(|_| stems + j < MAX_TRACKS));
        if let Some(db) = gain {
            take.gain_db = db;
            ch.inspect(|c| c.set_gain_db(db));
        }
        if let Some(pan) = patch.pan.map(|p| p.clamp(-1.0, 1.0)) {
            take.pan = pan;
            ch.inspect(|c| c.set_pan(pan));
        }
        if let Some(m) = patch.muted {
            take.muted = m;
            ch.inspect(|c| c.set_mute(m));
        }
        if let Some(s) = patch.solo {
            take.solo = s;
            ch.inspect(|c| c.set_solo(s));
        }
        if let Some(room) = patch.room.map(|r| r.clamp(0.0, 1.0)) {
            take.room = room;
            ch.inspect(|c| c.set_send(room));
        }
        if let Some(tone) = patch.tone.map(|t| t.clamp(0.0, 1.0)) {
            take.tone = tone;
        }
        if let Some(body) = patch.body.map(|b| b.clamp(0.0, 1.0)) {
            take.body = body;
        }
        if patch.tone.is_some() || patch.body.is_some() {
            ch.inspect(|c| c.set_tone(&take.heard_tone()));
        }
        song.dirty = true;
        Ok(())
    })
}

/// Deletes a take (file and track) and reloads the song.
#[tauri::command]
pub async fn delete_take(app: AppHandle, id: String) -> ApiResult<SongView> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if crate::recorder::is_recording(&state) {
            return Err(ApiError::new("recording", "stop the recording first"));
        }
        flush_dirty(&state);
        let ws = state.workspace()?;
        let song_id = lock(&state.current).as_ref().map(|s| s.project.id.clone()).ok_or_else(ApiError::no_song)?;
        let mut project = ws.load_project(&song_id)?;
        let j = project.takes.iter().position(|t| t.id == id).ok_or_else(|| ApiError::invalid("no such take"))?;
        let take = project.takes.remove(j);
        ws.save_project(&project)?;
        if let Ok(path) = joshua_core::security::resolve_within(&ws.song_dir(&song_id)?, &take.file) {
            let _ = std::fs::remove_file(path);
        }
        let pos = state.shared().map(|s| s.position()).unwrap_or(0);
        let view = load_song_blocking(&app, &song_id)?;
        if let Ok(shared) = state.shared() {
            shared.seek(pos);
        }
        Ok(view)
    })
    .await
    .map_err(|_| ApiError::new("internal", "delete crashed"))?
}

/// Manual alignment fine-tuning for future takes (milliseconds).
#[tauri::command]
pub fn set_record_offset(state: State<'_, AppState>, ms: f32) -> ApiResult<()> {
    if !ms.is_finite() {
        return Err(ApiError::invalid("offset must be finite"));
    }
    lock(&state.settings).record_offset_ms = ms.clamp(-500.0, 500.0);
    state.save_settings()
}

/// Saves pending mixer edits and returns the workspace, the open song's
/// project and the session sample rate (for offline renders).
pub(crate) fn flush_and_project(state: &AppState) -> ApiResult<(Workspace, SongProject, u32)> {
    flush_dirty(state);
    let ws = state.workspace()?;
    let (project, rate) =
        lock(&state.current).as_ref().map(|s| (s.project.clone(), s.session_rate)).ok_or_else(ApiError::no_song)?;
    Ok((ws, project, rate))
}

/// Renders the current song's mix (stems, takes, click unless muted) to a
/// 24-bit WAV in `<workspace>/Exports`. Progress: `export-progress` (0..1).
#[tauri::command]
pub async fn export_mix(app: AppHandle, include_click: Option<bool>) -> ApiResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, rate) = flush_and_project(&state)?;
        let (session, _) = open_session(&ws, &project, rate, state.phone)?;
        let end = session.length;
        let path = joshua_core::workspace::new_export_path_in(&state.export_dir()?, &project.title, "mix", "wav")?;
        let mut writer = joshua_core::wav::StereoWavWriter::create(&path, rate)?;
        // ~50 updates per export, not one per rendered block.
        let last = std::cell::Cell::new(-1.0f32);
        let report = |p: f32| {
            if p - last.get() >= 0.02 || p >= 1.0 {
                last.set(p);
                let _ = app.emit("export-progress", p);
            }
        };
        // Mastered for sharing: streaming loudness, no clipped hits.
        let mastered = joshua_core::export::render_mastered(
            Box::new(session),
            &|shared| {
                apply_mix(shared, &project);
                // The export dialog decides about the click, whatever the
                // mixer has it set to while playing.
                if let Some(on) = include_click {
                    shared.channels[METRONOME].set_mute(!on);
                }
            },
            0,
            end,
            &mut |l, r| writer.write(l, r),
            &report,
            &AtomicBool::new(false),
        )?;
        log::info!("export mastered: {mastered:?}");
        let path = writer.finish()?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|_| ApiError::new("internal", "export crashed"))?
}

/// An exported mix or video, for the Exports view.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFile {
    pub name: String,
    pub path: String,
    /// "audio" or "video".
    pub kind: &'static str,
    pub size: u64,
    pub modified_unix: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportList {
    pub dir: String,
    pub files: Vec<ExportFile>,
}

/// Most files listed in the Exports view.
const MAX_LISTED_EXPORTS: usize = 500;

fn export_kind(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "wav" => Some("audio"),
        "mp4" | "webm" => Some("video"),
        _ => None,
    }
}

/// Exported files in the export folder, newest first. Unfinished `.part`
/// files, folders and symlinks are left out.
#[tauri::command]
pub fn list_exports(state: State<'_, AppState>) -> ApiResult<ExportList> {
    let dir = state.export_dir()?;
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let path = entry.path();
            let Some(kind) = export_kind(&path).filter(|_| meta.is_file()) else { continue };
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            files.push(ExportFile {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                kind,
                size: meta.len(),
                modified_unix,
            });
        }
    }
    files.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix).then_with(|| a.name.cmp(&b.name)));
    files.truncate(MAX_LISTED_EXPORTS);
    Ok(ExportList { dir: dir.to_string_lossy().into_owned(), files })
}

/// An exported file, checked to be inside the current export folder.
pub(crate) fn export_file(state: &AppState, path: &str) -> ApiResult<PathBuf> {
    let dir = state.export_dir()?;
    let canon = PathBuf::from(path).canonicalize().map_err(|_| ApiError::new("not_found", "file not found"))?;
    joshua_core::security::ensure_inside(&dir, &canon)?;
    if !canon.is_file() || export_kind(&canon).is_none() {
        return Err(ApiError::new("not_found", "file not found"));
    }
    Ok(canon)
}

/// Shows an exported file in Finder / Explorer. Only files inside the
/// current export folder are accepted.
#[tauri::command]
pub fn reveal_export(state: State<'_, AppState>, path: String) -> ApiResult<()> {
    let canon = export_file(&state, &path)?;
    tauri_plugin_opener::reveal_item_in_dir(&canon).map_err(|e| ApiError::new("io", e.to_string()))
}

/// Opens an exported mix or video in the system's default player.
#[tauri::command]
pub fn open_export(state: State<'_, AppState>, path: String) -> ApiResult<()> {
    let canon = export_file(&state, &path)?;
    tauri_plugin_opener::open_path(canon, None::<&str>).map_err(|e| ApiError::new("io", e.to_string()))
}

/// Opens the export folder in Finder / Explorer.
#[tauri::command]
pub fn open_export_dir(state: State<'_, AppState>) -> ApiResult<()> {
    let dir = state.export_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| ApiError::new("io", e.to_string()))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| ApiError::new("io", e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::export_kind;
    use std::path::Path;

    #[test]
    fn only_finished_mixes_and_videos_are_listed() {
        assert_eq!(export_kind(Path::new("/x/Song mix.wav")), Some("audio"));
        assert_eq!(export_kind(Path::new("/x/Song youtube.MP4")), Some("video"));
        assert_eq!(export_kind(Path::new("/x/Song vertical.webm")), Some("video"));
        assert_eq!(export_kind(Path::new("/x/Song mix.wav.part")), None);
        assert_eq!(export_kind(Path::new("/x/notes.txt")), None);
        assert_eq!(export_kind(Path::new("/x/no-extension")), None);
    }
}

// ── Linux application menu (AppImage) ───────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopEntryStatus {
    /// Running as a Linux AppImage, so a menu entry can be added.
    pub available: bool,
    pub installed: bool,
    /// The user already answered the "add to the menu" question.
    pub asked: bool,
}

#[tauri::command]
pub fn desktop_entry_status(state: State<'_, AppState>) -> DesktopEntryStatus {
    let asked = lock(&state.settings).desktop_entry.is_some();
    let installed = crate::desktop_entry::Dirs::for_user().is_some_and(|d| crate::desktop_entry::is_installed(&d));
    DesktopEntryStatus { available: crate::desktop_entry::running_appimage().is_some(), installed, asked }
}

/// Adds Joshua+ to (or removes it from) the application menu, and remembers
/// the answer so the question is not asked again.
#[tauri::command]
pub fn set_desktop_entry(state: State<'_, AppState>, install: bool) -> ApiResult<DesktopEntryStatus> {
    let dirs = crate::desktop_entry::Dirs::for_user().ok_or_else(|| ApiError::new("io", "no home folder"))?;
    if install {
        let (image, appdir) =
            crate::desktop_entry::running_appimage().ok_or_else(|| ApiError::invalid("not running as an AppImage"))?;
        crate::desktop_entry::install(&dirs, &image, appdir.as_deref())
            .map_err(|e| ApiError::new("io", e.to_string()))?;
    } else {
        crate::desktop_entry::remove(&dirs).map_err(|e| ApiError::new("io", e.to_string()))?;
    }
    lock(&state.settings).desktop_entry = Some(install);
    state.save_settings()?;
    Ok(desktop_entry_status(state))
}

// ── New version notice ──────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    /// e.g. "0.6.0"
    pub version: String,
    /// The release page (notes and downloads).
    pub url: String,
}

/// A newer published release, unless checks are off or the user skipped it.
/// Network problems are not errors: there is simply nothing to show.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> ApiResult<Option<UpdateInfo>> {
    let (enabled, skipped) = {
        let state = app.state::<AppState>();
        let s = lock(&state.settings);
        (s.update_check, s.skipped_version.clone())
    };
    if !enabled {
        return Ok(None);
    }
    let tag = match tauri::async_runtime::spawn_blocking(crate::updates::latest_tag).await {
        Ok(Ok(tag)) => tag,
        Ok(Err(e)) => {
            log::info!("update check: {e}");
            return Ok(None);
        }
        Err(_) => return Ok(None),
    };
    let version = tag.trim_start_matches('v').to_owned();
    if skipped.as_deref() == Some(version.as_str()) || !crate::updates::is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    Ok(Some(UpdateInfo { url: format!("{}/tag/{tag}", crate::updates::RELEASES_URL), version }))
}

/// "Not now" for this version: no notice until a newer one comes out.
#[tauri::command]
pub fn skip_update(state: State<'_, AppState>, version: String) -> ApiResult<()> {
    if crate::updates::parse_version(&version).is_none() {
        return Err(ApiError::invalid("not a version"));
    }
    lock(&state.settings).skipped_version = Some(version);
    state.save_settings()
}

#[tauri::command]
pub fn set_stem_format(state: State<'_, AppState>, format: StemFormat) -> ApiResult<()> {
    lock(&state.settings).stem_format = format;
    state.save_settings()
}

#[tauri::command]
pub fn set_auto_balance(state: State<'_, AppState>, enabled: bool) -> ApiResult<()> {
    lock(&state.settings).auto_balance = enabled;
    state.save_settings()
}

#[tauri::command]
pub fn set_update_check(state: State<'_, AppState>, enabled: bool) -> ApiResult<()> {
    lock(&state.settings).update_check = enabled;
    state.save_settings()
}
