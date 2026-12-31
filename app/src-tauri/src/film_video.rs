//! The video to share that is made from the film of a take: its pictures, as
//! they were filmed or in another shape and with texts
//! (`joshua_core::video_edit`), and the song's mix as it is now, mastered and
//! without the click.
//!
//! Film and take never change; every video starts from them again. It is made
//! in a folder of its own among the temporary files, which are cleared when
//! the app starts, and only a finished one moves to the exports.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use joshua_core::project::SongProject;
use joshua_core::security::{create_exclusive, flush_to_disk, random_suffix, resolve_within};
use joshua_core::take_video::{Film, FilmTiming};
use joshua_core::takes::{TakeHistory, heard_from_secs};
use joshua_core::video_edit::{Look, Part, SongTexts, VideoChoices, VideoEdit, look};
use joshua_core::wav::wav_outline;
use joshua_core::workspace::{Workspace, new_export_path_in};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::commands::flush_and_project;
use crate::error::{ApiError, ApiResult};
use crate::native::{self, FilmShape, VideoParts};
use crate::state::{AppState, lock};
use crate::takes::{blocking, refuse_while_recording};
use crate::video::{ClipSound, render_clip};

/// Longest side of the picture that is shown before the video is made.
const STILL_SIDE: u32 = 1_000;
/// Steps of the recording's outline that a part of it is chosen on.
const OUTLINE: usize = 160;
/// Every picture of a film is shown for that long.
const PICTURE_SECS: f64 = 1.0 / 30.0;
/// A video from the beginning of the take shows a moment of the musician
/// before the music, as on the desktop.
const LEAD_IN: f64 = 0.5;
/// Where the user cut the music it rises just before the cut, so that the beat
/// on it is untouched, and falls at the end. Nothing else fades.
const FADE_IN: f64 = 0.02;
const FADE_OUT: f64 = 0.06;
/// Shorter than that is no cut, only the way through the interface.
const NO_CUT: f64 = 1e-3;
/// Part of the work that is making the sound, when the pictures are copied
/// and when they are drawn.
const SOUND_SHARE: (f32, f32) = (0.9, 0.3);
/// How often a video is begun again after the app left the screen.
const ATTEMPTS: usize = 5;
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Name of the video until it is finished.
const VIDEO: &str = "video.mp4";

/// The sound of a video has one of these rates, whatever the song plays at
/// now: a headset for calls has less, and AAC as good as ours does not exist
/// there; an audio interface may have more than the other apps take.
pub fn sound_rate(playing: u32) -> u32 {
    if playing == 44_100 { playing } else { 48_000 }
}

/// The video that is being made: one at a time.
#[derive(Debug, Default)]
pub struct Making {
    busy: Mutex<()>,
    cancel: Arc<AtomicBool>,
}

fn cancelled() -> ApiError {
    ApiError::new("cancelled", "cancelled")
}

fn check(cancel: &AtomicBool) -> ApiResult<()> {
    if cancel.load(Ordering::Relaxed) { Err(cancelled()) } else { Ok(()) }
}

// ── What a video shows ──────────────────────────────────────────────────────

/// The part of the song that was filmed.
fn filmed(timing: FilmTiming, film_secs: f64) -> Part {
    Part { from: timing.song_from.max(timing.song_at_start).max(0.0), to: timing.song_at_start + film_secs }
}

/// Which moments of film and song belong into a video, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    /// Of the film: the picture that is shown then comes first.
    film_from: f64,
    film_to: f64,
    /// Song time where the sound begins, and how it does.
    song_from: f64,
    fade_in: f64,
    fade_out: f64,
}

impl Plan {
    /// `None` if `cut` leaves no video. If the pictures are `copied`, the
    /// video begins at one of a few, so none are added before the music.
    fn new(timing: FilmTiming, film_secs: f64, song_secs: f64, cut: Option<Part>, copied: bool) -> Option<Self> {
        let whole = filmed(timing, film_secs);
        let part = whole.cut(cut)?;
        let (begins_later, ends_earlier) = (part.from > whole.from + NO_CUT, part.to < whole.to - NO_CUT);
        let song_from =
            if begins_later { (part.from - FADE_IN).max(timing.song_at_start).max(0.0) } else { whole.from };
        let lead_in = if begins_later || copied { 0.0 } else { LEAD_IN };
        Some(Self {
            film_from: (song_from.min(part.from - lead_in) - timing.song_at_start).max(0.0),
            film_to: part.to - timing.song_at_start,
            song_from,
            fade_in: if begins_later && song_from > 0.0 { FADE_IN } else { 0.0 },
            fade_out: if ends_earlier && part.to < song_secs { FADE_OUT } else { 0.0 },
        })
    }
}

fn texts(ws: &Workspace, project: &SongProject) -> ApiResult<SongTexts> {
    Ok(SongTexts {
        cover: ws.cover_path(&project.id, false)?,
        title: project.title.clone(),
        artist: project.metadata.artist.clone().unwrap_or_default(),
    })
}

/// A film of the open song, and its shape.
fn film(app: &AppHandle, ws: &Workspace, song: &str, id: &str) -> ApiResult<(Film, FilmShape)> {
    let film = TakeHistory::open(ws, song)?.film(id)?;
    let shape = native::film_shape(app, &film.path)?;
    Ok((film, shape))
}

// ── Making it ───────────────────────────────────────────────────────────────

/// A folder that is gone when it is not needed any more.
#[derive(Debug)]
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(parent: &Path) -> ApiResult<Self> {
        let dir = parent.join(format!("export-{}", random_suffix()));
        std::fs::create_dir(&dir).map_err(io)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn io(e: std::io::Error) -> ApiError {
    ApiError::new("io", e.kind().to_string())
}

/// Tells the interface how far it is, about fifty times.
pub fn reporter(app: &AppHandle, from: f32, to: f32) -> impl Fn(f32) + Send + Sync + 'static {
    let (app, last) = (app.clone(), Mutex::new(-1.0f32));
    move |done| {
        let mut last = lock(&last);
        if done - *last >= 0.02 {
            *last = done;
            let _ = app.emit("export-progress", from + done.clamp(0.0, 1.0) * (to - from));
        }
    }
}

fn make(app: &AppHandle, state: &AppState, id: &str, edit: &VideoEdit) -> ApiResult<PathBuf> {
    let cancel = &state.film_video.cancel;
    let (ws, project, playing_rate) = flush_and_project(state)?;
    let take = project.takes.iter().find(|t| t.id == id);
    let take = take.ok_or_else(|| ApiError::invalid("the take does not play with the song"))?;
    let (film, shape) = film(app, &ws, &project.id, id)?;
    let look = look(shape.width, shape.height, edit, &texts(&ws, &project)?);
    let plan = Plan::new(film.timing, shape.secs, project.duration_secs, edit.cut, look.is_none())
        .ok_or_else(|| ApiError::invalid("nothing is left of the film"))?;
    let range = native::film_range(app, &film.path, plan.film_from, look.is_none())?;
    let film_to = plan.film_to.min(range.to);

    let scratch = Scratch::new(&ws.tmp_dir())?;
    let sound = scratch.0.join("sound.wav");
    let share = if look.is_none() { SOUND_SHARE.0 } else { SOUND_SHARE.1 };
    let clip = ClipSound {
        start_secs: film.timing.song_at_start + range.from,
        duration_secs: film_to - range.from,
        song_from: plan.song_from,
        fade_in: plan.fade_in,
        fade_out: plan.fade_out,
    };
    let file = BufWriter::new(create_exclusive(&sound, false)?);
    render_clip(&ws, &project, sound_rate(playing_rate), state.phone, clip, &reporter(app, 0.0, share), cancel, file)?;

    let parts = VideoParts { film: &film.path, from: range.from, to: film_to, sound: &sound, look: look.as_ref() };
    let video = join(app, &parts, &scratch, share, cancel)?;
    let name = format!("{} {}", take.name, edit.choices.format.tag());
    publish(&video.0.join(VIDEO), &state.export_dir()?, &project.title, &name, "mp4")
}

/// Puts pictures and sound together. iOS only lets an app draw while it is
/// seen: if it is not, the pictures wait for it, and begin again. Returns the
/// folder with the [`VIDEO`]. Every attempt has its own, because one that
/// ended early leaves pieces next to its file.
fn join(
    app: &AppHandle,
    parts: &VideoParts<'_>,
    scratch: &Scratch,
    from: f32,
    cancel: &Arc<AtomicBool>,
) -> ApiResult<Scratch> {
    for _ in 0..ATTEMPTS {
        while parts.look.is_some() && native::in_background() {
            check(cancel)?;
            std::thread::sleep(LOOK_EVERY);
        }
        check(cancel)?;
        let report = reporter(app, from, 1.0);
        let (app_too, cancel_too) = (app.clone(), Arc::clone(cancel));
        let folder = Scratch::new(&scratch.0)?;
        let made = native::make_video(app, parts, &folder.0.join(VIDEO), move |done| {
            report(done);
            // Cancelled just before the system knew about the video.
            if cancel_too.load(Ordering::Relaxed) {
                let _ = native::cancel_video(&app_too);
            }
        });
        match made {
            Err(e) if e.code == "interrupted" => log::info!("the video begins again: {e}"),
            other => {
                other?;
                check(cancel)?;
                return Ok(folder);
            }
        }
    }
    Err(ApiError::new("interrupted", "the app left the screen too often"))
}

/// Moves a finished file to the exports, under a name that is not taken.
pub fn publish(file: &Path, exports: &Path, title: &str, name: &str, ext: &str) -> ApiResult<PathBuf> {
    flush_to_disk(file).map_err(io)?;
    let path = new_export_path_in(exports, title, name, ext)?;
    std::fs::rename(file, &path).map_err(io)?;
    Ok(path)
}

// ── Commands ────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct OpenFilm {
    width: u32,
    height: u32,
    /// The part of the song that was filmed.
    part: Part,
    /// How loud the take is over that part, from 0 to 255.
    outline: Vec<u8>,
    /// Those of the last video.
    choices: VideoChoices,
}

/// What the user can choose from for a video of a take's film.
#[tauri::command]
pub async fn open_film(app: AppHandle, id: String) -> ApiResult<OpenFilm> {
    blocking(app, move |app, state| {
        let (ws, project, _) = flush_and_project(state)?;
        let (film, shape) = film(app, &ws, &project.id, &id)?;
        let part = filmed(film.timing, shape.secs);
        // Without it, a part can still be chosen.
        let outline = outline(&ws, &project.id, &id, part).unwrap_or_else(|e| {
            log::warn!("no outline of the take: {e}");
            Vec::new()
        });
        let choices = lock(&state.settings).phone_video.clone();
        Ok(OpenFilm { width: shape.width, height: shape.height, part, outline, choices })
    })
    .await
}

/// The musician's own playing shows best where a video should begin and end.
/// It lies on the disk as plain sound; the song would have to be decoded.
fn outline(ws: &Workspace, song: &str, id: &str, part: Part) -> ApiResult<Vec<u8>> {
    let takes = TakeHistory::open(ws, song)?.entries();
    let take = takes.into_iter().find(|t| t.settings.id == id).ok_or_else(|| ApiError::invalid("no such take"))?;
    let dir = ws.song_dir(song)?;
    let begins = heard_from_secs(&dir, &take.settings, ws.limits());
    let file = resolve_within(&dir, &take.settings.file)?;
    Ok(wav_outline(&file, part.from - begins, part.to - begins, OUTLINE)?)
}

/// What the video shows at song time `at` (seconds), as a `data:` address.
#[tauri::command]
pub async fn film_still(app: AppHandle, id: String, edit: VideoEdit, at: f64) -> ApiResult<String> {
    if !at.is_finite() {
        return Err(ApiError::invalid("the time must be finite"));
    }
    blocking(app, move |app, state| {
        let edit = cleaned(edit);
        let (ws, project, _) = flush_and_project(state)?;
        let (film, shape) = film(app, &ws, &project.id, &id)?;
        let look: Option<Look> = look(shape.width, shape.height, &edit, &texts(&ws, &project)?);
        let at = (at - film.timing.song_at_start).min(shape.secs - PICTURE_SECS).max(0.0);
        native::film_still(app, &film.path, at, look.as_ref(), STILL_SIDE)
    })
    .await
}

fn cleaned(edit: VideoEdit) -> VideoEdit {
    VideoEdit { choices: edit.choices.cleaned(), ..edit }
}

/// Makes a video to share from the film of a take that plays with the song
/// and returns its path in the exports folder. Progress: `export-progress`
/// (0..1).
#[tauri::command]
pub async fn export_take_video(app: AppHandle, id: String, edit: VideoEdit) -> ApiResult<String> {
    blocking(app, move |app, state| {
        refuse_while_recording(state)?;
        let _one = state.film_video.busy.try_lock().map_err(|_| ApiError::invalid("a video is being made"))?;
        state.film_video.cancel.store(false, Ordering::Relaxed);
        let _awake = native::stay_awake(app);
        let edit = cleaned(edit);
        remember(state, &edit.choices);
        let path = make(app, state, &id, &edit).inspect_err(|e| log::warn!("no video: {e}"))?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

/// The next video begins with these choices.
fn remember(state: &AppState, choices: &VideoChoices) {
    lock(&state.settings).phone_video = choices.clone();
    if let Err(e) = state.save_settings() {
        log::warn!("could not save the choices for videos: {e}");
    }
}

/// Ends the video that is being made with the error `cancelled`.
#[tauri::command]
pub async fn cancel_take_video(app: AppHandle, state: State<'_, AppState>) -> ApiResult<()> {
    state.film_video.cancel.store(true, Ordering::Relaxed);
    blocking(app, |app, _| native::cancel_video(app)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film that began 2.4 s before the song reached 30 s.
    const TIMING: FilmTiming = FilmTiming { song_at_start: 27.6, song_from: 30.0 };
    const SONG: f64 = 200.0;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_video_of_everything_begins_where_the_take_does_and_its_sound_is_left_alone() {
        // The interface may name the whole part, give or take a rounding.
        for cut in [None, Some(Part { from: 30.0, to: 87.6 }), Some(Part { from: 30.0004, to: 87.5996 })] {
            let copied = Plan::new(TIMING, 60.0, SONG, cut, true).unwrap();
            assert!((copied.film_from - 2.4).abs() < NO_CUT && (copied.film_to - 60.0).abs() < NO_CUT);
            assert!(close(copied.song_from, 30.0));
            assert_eq!((copied.fade_in, copied.fade_out), (0.0, 0.0), "the user cut nothing");
            let drawn = Plan::new(TIMING, 60.0, SONG, cut, false).unwrap();
            assert!((drawn.film_from - 1.9).abs() < NO_CUT, "half a second of the musician first");
            assert!(close(drawn.song_from, 30.0), "in silence");
            assert_eq!((drawn.fade_in, drawn.fade_out), (0.0, 0.0));
        }
    }

    #[test]
    fn nothing_is_faded_where_the_song_itself_begins_and_ends() {
        let timing = FilmTiming { song_at_start: -2.0, song_from: 0.0 };
        let plan = Plan::new(timing, 210.0, SONG, None, true).unwrap();
        assert_eq!((plan.film_from, plan.song_from), (2.0, 0.0));
        assert_eq!((plan.fade_in, plan.fade_out), (0.0, 0.0));
        // The film goes on for 8 seconds after the song: only those are cut.
        let silence = Plan::new(timing, 210.0, SONG, Some(Part { from: 0.0, to: 204.0 }), true).unwrap();
        assert_eq!((silence.fade_in, silence.fade_out), (0.0, 0.0));
    }

    #[test]
    fn a_cut_shows_that_part_of_film_and_song() {
        let cut = Some(Part { from: 40.0, to: 55.5 });
        for copied in [true, false] {
            let plan = Plan::new(TIMING, 60.0, SONG, cut, copied).unwrap();
            assert!(close(plan.film_from, 12.38), "no moment before the music: it is in the middle of playing");
            assert!(close(plan.film_to, 27.9) && close(plan.song_from, 39.98));
            assert_eq!((plan.fade_in, plan.fade_out), (FADE_IN, FADE_OUT));
        }
        // Only the end is cut: it begins as if nothing were.
        let end = Plan::new(TIMING, 60.0, SONG, Some(Part { from: 0.0, to: 40.0 }), false).unwrap();
        assert!(close(end.film_from, 1.9) && close(end.film_to, 12.4));
        assert_eq!((end.fade_in, end.fade_out), (0.0, FADE_OUT));
    }

    #[test]
    fn times_from_the_interface_that_make_no_video_are_refused() {
        for (from, to) in [(f64::NAN, 50.0), (40.0, f64::INFINITY), (50.0, 40.0), (40.0, 41.0), (500.0, 600.0)] {
            assert_eq!(Plan::new(TIMING, 60.0, SONG, Some(Part { from, to }), true), None, "{from}..{to}");
        }
    }

    #[test]
    fn a_film_that_began_late_never_asks_for_pictures_before_it() {
        let late = FilmTiming { song_at_start: 30.5, song_from: 30.0 };
        for copied in [true, false] {
            let plan = Plan::new(late, 60.0, SONG, None, copied).unwrap();
            assert_eq!((plan.film_from, plan.song_from), (0.0, 30.5));
        }
    }

    #[test]
    fn the_sound_has_a_rate_that_every_app_takes() {
        assert_eq!([8_000, 16_000, 24_000, 44_100, 48_000, 96_000].map(sound_rate), {
            [48_000, 48_000, 48_000, 44_100, 48_000, 48_000]
        });
    }

    #[test]
    fn a_finished_video_never_replaces_another_one() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let exports = ws.exports_dir().unwrap();
        let mut names = Vec::new();
        for n in 0..2 {
            let scratch = Scratch::new(&ws.tmp_dir()).unwrap();
            let video = scratch.0.join(VIDEO);
            std::fs::write(&video, format!("video {n}")).unwrap();
            let path = publish(&video, &exports, "Asa Branca", "Take 1 vertical", "mp4").unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("video {n}"));
            names.push(path);
        }
        assert_ne!(names[0], names[1]);
        assert_eq!(std::fs::read_to_string(&names[0]).unwrap(), "video 0");
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0, "nothing is left over");
    }

    #[test]
    fn a_video_that_was_not_finished_is_cleared_when_the_app_starts() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let scratch = Scratch::new(&ws.tmp_dir()).unwrap();
        std::fs::write(scratch.0.join(VIDEO), "half").unwrap();
        std::mem::forget(scratch); // the app was closed
        ws.clear_unfinished_imports();
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(ws.exports_dir().unwrap()).unwrap().count(), 0);
    }
}
