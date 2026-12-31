//! Backend side of the video studio. The webview records the webcam and
//! composes the final clips (crop per format, overlay); the backend provides
//! the audio — the real mix of the song and the takes, never the click — and
//! saves the encoded files into `<workspace>/Exports`.
//!
//! The camera recording itself is written to the song's `video` folder while
//! it is filmed, so closing the studio or the app never loses it: the studio
//! reopens it for review. Filming again replaces it once the new one is
//! complete.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use joshua_core::mixer::METRONOME;
use joshua_core::project::SongProject;
use joshua_core::security::{atomic_write, create_exclusive, open_regular, random_suffix};
use joshua_core::workspace::{VIDEO_DIR, Workspace};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State};

use crate::commands::flush_and_project;
use crate::error::{ApiError, ApiResult};
use crate::film_video::Scratch;
use crate::player::{apply_mix, open_session};
use crate::state::{AppState, lock};

/// Longest clip the studio renders audio for.
const MAX_CLIP_SECS: f64 = 30.0 * 60.0;
/// Largest video file accepted (a 30-minute 4K clip stays well below this).
const MAX_VIDEO_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// Clips that can be saved at the same time (one per export format).
const MAX_OPEN_SAVES: usize = 8;
/// Timing of a song's saved camera recording, next to it.
const CLIP_META: &str = "clip.json";
/// Largest `clip.json` read back.
const MAX_META_BYTES: u64 = 64 * 1024;
/// Largest piece of a saved recording handed back to the studio at once.
const MAX_CLIP_READ: u64 = 16 * 1024 * 1024;

/// Video files being written.
#[derive(Debug, Default)]
pub struct VideoSaves {
    next: AtomicU32,
    open: Mutex<HashMap<u32, OpenSave>>,
}

#[derive(Debug)]
struct OpenSave {
    file: File,
    part: PathBuf,
    path: PathBuf,
    /// Size of the file so far (writes never leave a hole past it).
    len: u64,
    /// What the file is made from, if that lies on the disk too.
    sound: Option<Sound>,
}

/// A WAV file in a folder that goes with it.
pub type Sound = (Scratch, PathBuf);

impl VideoSaves {
    /// Opens the sound that a file is made from.
    pub fn sound(&self, handle: u32) -> ApiResult<File> {
        let open = lock(&self.open);
        let sound = open.get(&handle).and_then(|s| s.sound.as_ref());
        let (_, path) = sound.ok_or_else(|| ApiError::invalid("unknown handle"))?;
        Ok(open_regular(path)?)
    }
}

impl OpenSave {
    /// Writes `bytes` at `offset` (`None` appends). The muxer goes back to
    /// fill in box sizes once the media is written, so earlier bytes can be
    /// rewritten, but never past the end: the file stays dense and bounded.
    fn write_at(&mut self, offset: Option<u64>, bytes: &[u8]) -> ApiResult<()> {
        let at = offset.unwrap_or(self.len);
        if at > self.len {
            return Err(ApiError::invalid("write past the end"));
        }
        let end = at.checked_add(bytes.len() as u64).ok_or_else(|| ApiError::invalid("bad offset"))?;
        if end > MAX_VIDEO_BYTES {
            return Err(ApiError::new("too_large", "video too large"));
        }
        let io = |e: std::io::Error| ApiError::new("io", e.kind().to_string());
        self.file.seek(SeekFrom::Start(at)).map_err(io)?;
        self.file.write_all(bytes).map_err(io)?;
        self.len = self.len.max(end);
        Ok(())
    }
}

/// Renders `duration_secs` of the open song's mix starting at song time
/// `start_secs` as a WAV the webview can decode. See [`render_clip`].
#[tauri::command]
pub async fn render_clip_audio(
    app: AppHandle,
    start_secs: f64,
    duration_secs: f64,
    song_from: Option<f64>,
) -> ApiResult<Response> {
    let clip =
        ClipSound { start_secs, duration_secs, song_from: song_from.unwrap_or(0.0), fade_in: 0.0, fade_out: 0.0 };
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, rate) = flush_and_project(&state)?;
        let mut bytes = Cursor::new(Vec::new());
        let never = AtomicBool::new(false);
        render_clip(&ws, &project, rate, state.phone, clip, &|_| {}, &never, &mut bytes)?;
        Ok(Response::new(bytes.into_inner()))
    })
    .await
    .map_err(|_| ApiError::new("internal", "audio render crashed"))?
}

/// The part of a song that is heard in a video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipSound {
    /// Song time at which the clip starts.
    pub start_secs: f64,
    pub duration_secs: f64,
    /// Where the music started after the count-in. Before it the clip is
    /// silent: the musician heard only the click there.
    pub song_from: f64,
    /// Seconds in which the sound rises after `song_from`, and falls before
    /// the end of the clip, where the video is cut out of the music.
    pub fade_in: f64,
    pub fade_out: f64,
}

/// Renders the sound of a clip: the mix without the click, mastered like
/// audio exports (streaming loudness, look-ahead limiter), as a 16-bit stereo
/// WAV that is exactly as long as the clip.
#[allow(clippy::too_many_arguments)]
pub fn render_clip(
    ws: &Workspace,
    project: &SongProject,
    rate: u32,
    phone: bool,
    clip: ClipSound,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
    out: impl Write + Seek,
) -> ApiResult<()> {
    let ClipSound { start_secs, duration_secs, song_from, fade_in, fade_out } = clip;
    let finite = [start_secs, duration_secs, song_from, fade_in, fade_out].iter().all(|v| v.is_finite());
    if !finite || duration_secs <= 0.0 || duration_secs > MAX_CLIP_SECS {
        return Err(ApiError::invalid("bad clip range"));
    }
    let (session, _) = open_session(ws, project, rate, phone)?;
    let ClipWindow { total, lead, from, to } = clip_window(start_secs, duration_secs, song_from, rate);
    let spec =
        hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let wav = |e: hound::Error| ApiError::new("io", e.to_string());
    let mut w = hound::WavWriter::new(out, spec).map_err(wav)?;
    let mut frames = lead;
    let fade = |secs: f64| (secs.max(0.0) * f64::from(rate)) as usize;
    let (fade_in, fade_out) = (fade(fade_in), fade(fade_out));
    for _ in 0..lead * 2 {
        w.write_sample(0i16).map_err(wav)?;
    }
    joshua_core::export::render_mastered(
        Box::new(session),
        &|shared| {
            apply_mix(shared, project);
            shared.channels[METRONOME].set_mute(true); // videos never carry the click
        },
        from,
        to,
        &mut |l, r| {
            let failed = |e: hound::Error| joshua_core::CoreError::InvalidAudio(e.to_string());
            for (a, b) in l.iter().zip(r) {
                let gain = rising(frames - lead, fade_in) * rising(total.saturating_sub(frames + 1), fade_out);
                w.write_sample(to_i16(a * gain)).map_err(failed)?;
                w.write_sample(to_i16(b * gain)).map_err(failed)?;
                frames += 1;
            }
            Ok(())
        },
        progress,
        cancel,
    )?;
    // Past the song's end: silence up to the clip length.
    for _ in frames * 2..total * 2 {
        w.write_sample(0i16).map_err(wav)?;
    }
    w.finalize().map_err(wav)
}

/// From silence to full level in `over` frames, without a corner.
fn rising(frame: usize, over: usize) -> f32 {
    if frame >= over { 1.0 } else { 0.5 - 0.5 * (std::f32::consts::PI * frame as f32 / over as f32).cos() }
}

/// Where a clip's sound comes from, in frames at the session rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ClipWindow {
    /// Frames in the clip.
    total: usize,
    /// Silent frames first (before the music started).
    lead: usize,
    /// Song range rendered after them.
    from: i64,
    to: i64,
}

/// The clip starts at song time `start` and lasts `duration` seconds; the
/// music started at `song_from` (never before the song itself).
fn clip_window(start: f64, duration: f64, song_from: f64, rate: u32) -> ClipWindow {
    let r = f64::from(rate);
    let floor = song_from.max(0.0);
    let total = (duration * r) as usize;
    let lead = if start < floor { (((floor - start) * r) as usize).min(total) } else { 0 };
    let from = (start.max(floor) * r) as i64;
    ClipWindow { total, lead, from, to: from + (total - lead) as i64 }
}

/// When the camera recording and the song meet, measured while filming.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTiming {
    pub duration_secs: f64,
    /// Song time at video time 0.
    pub song_at_start: f64,
    /// Song time the music started from, after the count-in.
    pub song_from: f64,
}

impl ClipTiming {
    fn is_valid(&self) -> bool {
        [self.duration_secs, self.song_at_start, self.song_from].iter().all(|v| v.is_finite())
            && self.duration_secs > 0.0
            && self.duration_secs <= MAX_CLIP_SECS
    }
}

/// `clip.json`: which file holds the song's recording, and its timing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClipMeta {
    file: String,
    #[serde(flatten)]
    timing: ClipTiming,
    #[serde(default)]
    exported: bool,
}

/// A song's saved camera recording, for the studio to reopen.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedClip {
    #[serde(flatten)]
    pub timing: ClipTiming,
    /// `mp4` or `webm`.
    pub ext: String,
    pub size: u64,
    /// Exported at least once since it was filmed.
    pub exported: bool,
}

/// Recording file names: `clip-<random>.<mp4|webm>`. Returns the extension.
fn clip_file_ext(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    let id = stem.strip_prefix("clip-")?;
    let ok = (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(ext, "mp4" | "webm");
    ok.then_some(ext)
}

fn io_err(e: std::io::Error) -> ApiError {
    ApiError::new("io", e.kind().to_string())
}

fn add_save(state: &AppState, save: OpenSave) -> ApiResult<u32> {
    let mut open = lock(&state.videos.open);
    if open.len() >= MAX_OPEN_SAVES {
        let _ = std::fs::remove_file(&save.part);
        return Err(ApiError::invalid("too many files at once"));
    }
    let id = state.videos.next.fetch_add(1, Ordering::Relaxed);
    open.insert(id, save);
    Ok(id)
}

/// The song's `video` folder if it exists (never created, never a link).
fn existing_video_dir(state: &AppState, song_id: &str) -> ApiResult<Option<PathBuf>> {
    let dir = state.workspace()?.song_dir(song_id)?.join(VIDEO_DIR);
    let real = std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    Ok(real.then_some(dir))
}

fn read_meta(dir: &Path) -> Option<ClipMeta> {
    let file = open_regular(&dir.join(CLIP_META)).ok()?;
    let mut text = String::new();
    file.take(MAX_META_BYTES).read_to_string(&mut text).ok()?;
    let meta: ClipMeta = serde_json::from_str(&text).ok()?;
    (clip_file_ext(&meta.file).is_some() && meta.timing.is_valid()).then_some(meta)
}

fn write_meta(dir: &Path, meta: &ClipMeta) -> ApiResult<()> {
    let json = serde_json::to_vec_pretty(meta).map_err(|e| ApiError::new("io", e.to_string()))?;
    atomic_write(dir, CLIP_META, &json, false)?;
    Ok(())
}

/// The saved recording in `dir`, if there is a complete one.
fn saved_clip(dir: &Path) -> Option<(SavedClip, File)> {
    let meta = read_meta(dir)?;
    let file = open_regular(&dir.join(&meta.file)).ok()?;
    let size = file.metadata().ok()?.len();
    let ext = clip_file_ext(&meta.file)?.to_owned();
    (size > 0).then_some((SavedClip { timing: meta.timing, ext, size, exported: meta.exported }, file))
}

/// Makes a finished recording the song's clip: renamed into place, its
/// timing written, and only then the previous recording removed. A crash at
/// any step leaves either the old clip or the new one, complete.
fn finish_clip(save: OpenSave, timing: ClipTiming) -> ApiResult<()> {
    if save.len == 0 || !timing.is_valid() {
        let _ = std::fs::remove_file(&save.part);
        return Err(ApiError::invalid("empty recording"));
    }
    let OpenSave { file, part, path, .. } = save;
    let synced = file.sync_all();
    drop(file);
    if let Err(e) = synced.and_then(|()| std::fs::rename(&part, &path)) {
        let _ = std::fs::remove_file(&part);
        return Err(io_err(e));
    }
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Err(ApiError::invalid("bad clip path"));
    };
    if let Err(e) = write_meta(dir, &ClipMeta { file: name.to_owned(), timing, exported: false }) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let other = entry.file_name();
            let other = other.to_string_lossy();
            let old_clip = clip_file_ext(&other).is_some() && other != name;
            let old_part = other.starts_with(".clip-") && other.ends_with(".part");
            if old_clip || old_part {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

/// Bytes `offset..offset+len` of `file` (fewer at its end).
pub fn read_range(mut file: File, offset: u64, len: u64) -> ApiResult<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
    let mut bytes = Vec::new();
    file.take(len.min(MAX_CLIP_READ)).read_to_end(&mut bytes).map_err(io_err)?;
    Ok(bytes)
}

/// Opens the file the camera is recorded into while filming, in the open
/// song's `video` folder (`mp4` or `webm`). Chunks go to `video_save_chunk`;
/// `clip_save_end` makes it the song's clip, `video_save_end` drops it.
#[tauri::command]
pub fn clip_save_begin(state: State<'_, AppState>, ext: String) -> ApiResult<u32> {
    if !matches!(ext.as_str(), "mp4" | "webm") {
        return Err(ApiError::invalid("unsupported container"));
    }
    let song_id = lock(&state.current).as_ref().map(|s| s.project.id.clone()).ok_or_else(ApiError::no_song)?;
    let dir = state.workspace()?.video_dir(&song_id)?;
    let name = format!("clip-{}.{ext}", random_suffix());
    let part = dir.join(format!(".{name}.part"));
    let file = create_exclusive(&part, false)?;
    add_save(&state, OpenSave { file, part, path: dir.join(name), len: 0, sound: None })
}

/// The camera recording is complete: it becomes the song's clip, replacing
/// the previous one.
#[tauri::command]
pub fn clip_save_end(state: State<'_, AppState>, handle: u32, timing: ClipTiming) -> ApiResult<()> {
    let save = lock(&state.videos.open).remove(&handle).ok_or_else(|| ApiError::invalid("unknown handle"))?;
    finish_clip(save, timing)
}

/// The song's saved camera recording, if any.
#[tauri::command]
pub fn clip_load(state: State<'_, AppState>, song_id: String) -> ApiResult<Option<SavedClip>> {
    Ok(existing_video_dir(&state, &song_id)?.and_then(|dir| saved_clip(&dir)).map(|(clip, _)| clip))
}

/// A piece of the song's saved camera recording (at most 16 MB).
#[tauri::command]
pub fn clip_read(state: State<'_, AppState>, song_id: String, offset: u64, len: u64) -> ApiResult<Response> {
    let dir = existing_video_dir(&state, &song_id)?.ok_or_else(|| ApiError::new("not_found", "no saved clip"))?;
    let (_, file) = saved_clip(&dir).ok_or_else(|| ApiError::new("not_found", "no saved clip"))?;
    Ok(Response::new(read_range(file, offset, len)?))
}

/// Notes that the song's saved recording was exported (filming again then
/// replaces it without asking).
#[tauri::command]
pub fn clip_mark_exported(state: State<'_, AppState>, song_id: String) -> ApiResult<()> {
    let Some(dir) = existing_video_dir(&state, &song_id)? else { return Ok(()) };
    match read_meta(&dir) {
        Some(meta) if !meta.exported => write_meta(&dir, &ClipMeta { exported: true, ..meta }),
        _ => Ok(()),
    }
}

/// Format tags become part of a file name: short, ASCII letters, digits and
/// dashes only. Containers are limited to what the studio produces.
fn check_clip_name(tag: &str, ext: &str) -> ApiResult<()> {
    if tag.is_empty() || tag.len() > 32 || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(ApiError::invalid("bad format tag"));
    }
    if !matches!(ext, "mp4" | "webm") {
        return Err(ApiError::invalid("unsupported container"));
    }
    Ok(())
}

pub fn to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32_767.0).round() as i16
}

/// Opens a new export file for a clip. `tag` names the format (e.g.
/// "youtube"), `ext` is `mp4` or `webm`. Returns a handle for the chunks.
#[tauri::command]
pub fn video_save_begin(state: State<'_, AppState>, tag: String, ext: String) -> ApiResult<u32> {
    check_clip_name(&tag, &ext)?;
    let title = lock(&state.current).as_ref().map(|s| s.project.title.clone()).ok_or_else(ApiError::no_song)?;
    begin_save(&state, &title, &tag, &ext, None)
}

/// A new file among the exports, written with `video_save_chunk`. It is there
/// once `video_save_end` was told to keep it.
pub fn begin_save(state: &AppState, title: &str, tag: &str, ext: &str, sound: Option<Sound>) -> ApiResult<u32> {
    let path = joshua_core::workspace::new_export_path_in(&state.export_dir()?, title, tag, ext)?;
    let part = PathBuf::from(format!("{}.part", path.display()));
    let _ = std::fs::remove_file(&part);
    let file = create_exclusive(&part, false)?;
    add_save(state, OpenSave { file, part, path, len: 0, sound })
}

/// Writes one encoded chunk (raw request body; handle in `x-handle`, and
/// optionally the byte position in `x-offset`, else it is appended).
#[tauri::command]
pub fn video_save_chunk(state: State<'_, AppState>, request: Request<'_>) -> ApiResult<()> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    let id: u32 = header("x-handle").and_then(|v| v.parse().ok()).ok_or_else(|| ApiError::invalid("missing handle"))?;
    let offset = match header("x-offset") {
        Some(v) => Some(v.parse::<u64>().map_err(|_| ApiError::invalid("bad offset"))?),
        None => None,
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(ApiError::invalid("expected binary body"));
    };
    let mut open = lock(&state.videos.open);
    let save = open.get_mut(&id).ok_or_else(|| ApiError::invalid("unknown handle"))?;
    let result = save.write_at(offset, bytes);
    if matches!(&result, Err(e) if e.code == "too_large")
        && let Some(s) = open.remove(&id)
    {
        let _ = std::fs::remove_file(&s.part);
    }
    result
}

/// Finishes (`keep`) or discards a clip. Returns the saved file's path.
/// `mark_priming`: the clip's muxer skips the AAC priming with an edit list
/// that Apple's players need marked (see `mp4_priming`).
#[tauri::command]
pub fn video_save_end(
    state: State<'_, AppState>,
    handle: u32,
    keep: bool,
    mark_priming: Option<bool>,
) -> ApiResult<Option<String>> {
    let save = lock(&state.videos.open).remove(&handle).ok_or_else(|| ApiError::invalid("unknown handle"))?;
    if !keep || save.len == 0 {
        let _ = std::fs::remove_file(&save.part);
        return Ok(None);
    }
    save.file.sync_all().map_err(|e| ApiError::new("io", e.kind().to_string()))?;
    drop(save.file);
    if mark_priming == Some(true) {
        // Without it the clip still plays, 44 ms early on Apple's players.
        if let Err(e) = crate::mp4_priming::mark_aac_priming(&save.part) {
            log::warn!("could not mark AAC priming: {e}");
        }
    }
    std::fs::rename(&save.part, &save.path).map_err(|e| ApiError::new("io", e.kind().to_string()))?;
    Ok(Some(save.path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_names_cannot_escape_or_smuggle_types() {
        assert!(check_clip_name("youtube", "mp4").is_ok());
        assert!(check_clip_name("vertical", "webm").is_ok());
        for (tag, ext) in [
            ("../../x", "mp4"),
            ("a/b", "mp4"),
            ("a\\b", "mp4"),
            ("", "mp4"),
            ("youtube", "exe"),
            ("youtube", "mp4/../../x"),
            ("youtube", "html"),
            ("x\u{0}", "mp4"),
            ("ç", "mp4"),
        ] {
            assert!(check_clip_name(tag, ext).is_err(), "{tag:?}.{ext:?} accepted");
        }
        assert!(check_clip_name(&"a".repeat(33), "mp4").is_err());
    }

    #[test]
    fn chunks_append_or_patch_but_never_leave_holes() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("clip.mp4.part");
        let file = File::create(&part).unwrap();
        let mut save = OpenSave { file, part: part.clone(), path: dir.path().join("clip.mp4"), len: 0, sound: None };
        save.write_at(None, b"headerXXXXmedia").unwrap();
        save.write_at(Some(6), b"1234").unwrap(); // the muxer fills in a size
        save.write_at(None, b"!").unwrap();
        assert!(save.write_at(Some(17), b"gap").is_err());
        assert!(save.write_at(Some(u64::MAX), b"x").is_err());
        assert!(save.write_at(Some(MAX_VIDEO_BYTES), b"x").is_err());
        save.write_at(Some(16), b"?").unwrap(); // exactly at the end: appends
        assert_eq!(save.len, 17);
        assert_eq!(std::fs::read(&part).unwrap(), b"header1234media!?");
    }

    #[test]
    fn the_sound_a_file_is_made_from_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = Scratch::new(dir.path()).unwrap();
        let (folder, sound) = (scratch.0.clone(), scratch.0.join("mix.wav"));
        std::fs::write(&sound, b"RIFF1234").unwrap();
        let saves = VideoSaves::default();
        let with = |sound| OpenSave { sound, ..recording(dir.path(), "mp4", b"") };
        lock(&saves.open).extend([(1, with(Some((scratch, sound)))), (2, with(None))]);
        assert_eq!(read_range(saves.sound(1).unwrap(), 4, 100).unwrap(), b"1234");
        assert_eq!([2, 3].map(|n| saves.sound(n).unwrap_err().code), ["invalid_argument", "invalid_argument"]);
        lock(&saves.open).remove(&1);
        assert!(!folder.exists());
    }

    #[test]
    fn a_clip_is_silent_until_the_music_started() {
        // Filmed from the song's start: the count-in before it is silent.
        let w = clip_window(-2.5, 10.0, 0.0, 1000);
        assert_eq!(w, ClipWindow { total: 10_000, lead: 2_500, from: 0, to: 7_500 });
        // Filmed from the middle: the song before that point was never heard.
        let w = clip_window(39.5, 10.0, 40.0, 1000);
        assert_eq!(w, ClipWindow { total: 10_000, lead: 500, from: 40_000, to: 49_500 });
        // Past the start: plain song.
        let w = clip_window(41.0, 2.0, 40.0, 1000);
        assert_eq!(w, ClipWindow { total: 2_000, lead: 0, from: 41_000, to: 43_000 });
        // Never more silence than the clip, never before the song itself.
        assert_eq!(clip_window(-50.0, 1.0, -3.0, 1000).lead, 1_000);
        assert_eq!(clip_window(-1.0, 3.0, -3.0, 1000).from, 0);
    }

    #[test]
    fn a_clip_out_of_the_music_begins_and_ends_without_a_click() {
        use joshua_core::StereoBuffer;
        use joshua_core::import::{ImportOptions, import_song};
        use joshua_core::separation::StemFormat;

        const RATE: u32 = 22_050;
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let tone = (0..RATE * 6).map(|i| (i as f32 * 0.06).cos() * 0.4).collect();
        let song = dir.path().join("song.wav");
        joshua_core::wav::write_stereo_wav(&song, &StereoBuffer::from_mono(RATE, tone).unwrap()).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &cancel,
        };
        let project = import_song(&ws, &song, &opts).unwrap();
        let render = |fade_in, fade_out, cancel: &AtomicBool| {
            let clip = ClipSound { start_secs: 1.5, duration_secs: 3.0, song_from: 2.0, fade_in, fade_out };
            let mut bytes = Cursor::new(Vec::new());
            render_clip(&ws, &project, RATE, true, clip, &|_| {}, cancel, &mut bytes)?;
            let wav = hound::WavReader::new(Cursor::new(bytes.into_inner())).unwrap();
            ApiResult::Ok(wav.into_samples::<i16>().step_by(2).map(Result::unwrap).collect::<Vec<_>>())
        };
        let (hard, soft) = (render(0.0, 0.0, &cancel).unwrap(), render(0.02, 0.06, &cancel).unwrap());
        let at = |secs: f64| (secs * f64::from(RATE)) as usize;
        assert_eq!((hard.len(), soft.len()), (at(3.0), at(3.0)));
        assert!(soft[..at(0.5)].iter().all(|s| *s == 0), "silent before the music");
        let (faded_in, faded_out) = (at(0.5) + at(0.02), at(3.0) - at(0.06));
        assert_eq!(soft[faded_in..faded_out], hard[faded_in..faded_out], "nothing else changes");
        // A click is a jump that the tone itself never makes.
        let jump = |s: &[i16]| s.windows(2).map(|w| (i32::from(w[1]) - i32::from(w[0])).abs()).max().unwrap();
        let steepest = jump(&hard[faded_in..faded_out]);
        assert!(jump(&soft) <= steepest + 8, "{} against {steepest}", jump(&soft));
        assert!(i32::from(soft[at(3.0) - 1]).abs() < 8, "it ends in silence");
        assert!(hard[at(0.5)].unsigned_abs() > 1_000 && soft[at(0.5)] == 0, "it began in the middle of the tone");

        cancel.store(true, Ordering::Relaxed);
        assert_eq!(render(0.0, 0.0, &cancel).unwrap_err().code, "cancelled");
    }

    fn timing(duration_secs: f64) -> ClipTiming {
        ClipTiming { duration_secs, song_at_start: -2.4, song_from: 0.0 }
    }

    fn recording(dir: &Path, ext: &str, bytes: &[u8]) -> OpenSave {
        let name = format!("clip-{}.{ext}", random_suffix());
        let part = dir.join(format!(".{name}.part"));
        let mut file = create_exclusive(&part, false).unwrap();
        file.write_all(bytes).unwrap();
        OpenSave { file, part, path: dir.join(name), len: bytes.len() as u64, sound: None }
    }

    #[test]
    fn a_new_recording_replaces_the_old_one_only_when_complete() {
        let dir = tempfile::tempdir().unwrap();
        finish_clip(recording(dir.path(), "mp4", b"first take"), timing(10.0)).unwrap();
        let (first, _) = saved_clip(dir.path()).unwrap();
        assert_eq!((first.ext.as_str(), first.size, first.exported), ("mp4", 10, false));
        assert_eq!(first.timing, timing(10.0));

        // Filming again but it fails (nothing recorded): the first stays.
        assert!(finish_clip(recording(dir.path(), "mp4", b""), timing(3.0)).is_err());
        assert!(finish_clip(recording(dir.path(), "mp4", b"x"), timing(f64::NAN)).is_err());
        let (still, file) = saved_clip(dir.path()).unwrap();
        assert_eq!(still, first);
        assert_eq!(read_range(file, 0, 100).unwrap(), b"first take");

        // A complete one replaces it, in another container too; leftovers go.
        std::fs::write(dir.path().join(".clip-dead.mp4.part"), b"crashed").unwrap();
        finish_clip(recording(dir.path(), "webm", b"second"), timing(20.0)).unwrap();
        let (second, file) = saved_clip(dir.path()).unwrap();
        assert_eq!((second.ext.as_str(), second.size), ("webm", 6));
        assert_eq!(read_range(file, 2, 3).unwrap(), b"con");
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "only the clip and its timing: {names:?}");
        assert!(names.contains(&CLIP_META.to_owned()));
    }

    #[test]
    fn being_exported_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        finish_clip(recording(dir.path(), "mp4", b"take"), timing(1.0)).unwrap();
        let meta = read_meta(dir.path()).unwrap();
        write_meta(dir.path(), &ClipMeta { exported: true, ..meta }).unwrap();
        assert!(saved_clip(dir.path()).unwrap().0.exported);
        // Filming again starts unexported.
        finish_clip(recording(dir.path(), "mp4", b"take 2"), timing(1.0)).unwrap();
        assert!(!saved_clip(dir.path()).unwrap().0.exported);
    }

    #[test]
    fn a_saved_clip_never_points_outside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(saved_clip(dir.path()).is_none());
        std::fs::write(dir.path().join("secret.mp4"), b"x").unwrap();
        for file in ["../secret.mp4", "secret.mp4", "clip-.mp4", "clip-zz.mp4", "clip-ab.exe", "clip-ab/../x.mp4"] {
            let meta = ClipMeta { file: file.to_owned(), timing: timing(1.0), exported: false };
            write_meta(dir.path(), &meta).unwrap();
            assert!(saved_clip(dir.path()).is_none(), "{file} accepted");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret.mp4"), dir.path().join("clip-ab.mp4")).unwrap();
            write_meta(dir.path(), &ClipMeta { file: "clip-ab.mp4".into(), timing: timing(1.0), exported: false })
                .unwrap();
            assert!(saved_clip(dir.path()).is_none(), "symlinked recording refused");
        }
        std::fs::write(dir.path().join(CLIP_META), b"{ not json").unwrap();
        assert!(saved_clip(dir.path()).is_none());
    }

    #[test]
    fn reads_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, b"0123456789").unwrap();
        assert_eq!(read_range(File::open(&path).unwrap(), 8, 100).unwrap(), b"89");
        assert!(read_range(File::open(&path).unwrap(), 50, 10).unwrap().is_empty());
        assert_eq!(clip_file_ext("clip-0a1b.webm"), Some("webm"));
        assert_eq!(clip_file_ext("clip-0a1b.mov"), None);
    }

    #[test]
    fn samples_are_clamped_to_16_bit() {
        assert_eq!(to_i16(2.0), i16::MAX);
        assert_eq!(to_i16(-2.0), -i16::MAX);
        assert_eq!(to_i16(0.0), 0);
        assert_eq!(to_i16(f32::NAN), 0);
    }
}
