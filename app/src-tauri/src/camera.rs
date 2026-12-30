//! Filming with the phone's camera while a take is recorded.
//!
//! The camera only delivers pictures; the sound is the take's, from whatever
//! input records it. To put them together, the song time that is heard and
//! the camera's clock are compared all the way through the recording. The
//! film stays with its take (`joshua_core::take_video`), and a video to share
//! is made from it with the mix as it is then.

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use joshua_core::capture::Capture;
use joshua_core::security::random_suffix;
use joshua_core::take_video::FilmTiming;
use joshua_core::takes::TakeHistory;
use joshua_core::workspace::new_export_path_in;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::{export_file, flush_and_project};
use crate::error::{ApiError, ApiResult};
use crate::native::{self, CameraView, SoundDelay};
use crate::recorder;
use crate::state::{AppState, lock};
use crate::takes::{TakeList, blocking, refuse_while_recording, take_list};
use crate::video::{ClipSound, render_clip};

const COMPARE_EVERY: Duration = Duration::from_millis(50);
/// Comparisons before the timing is written down for the first time, and
/// between the times after that, in case the app is closed.
const WRITE_EVERY: usize = 40;
/// Part of the work of an export that is making its sound.
const SOUND_SHARE: f32 = 0.9;

#[derive(Debug, Default)]
pub struct Camera {
    filming: Mutex<Option<Filming>>,
}

#[derive(Debug)]
struct Filming {
    capture: Capture,
    over: Arc<AtomicBool>,
    comparing: JoinHandle<()>,
}

// ── Filming ─────────────────────────────────────────────────────────────────

/// Films from now on, with the recording that is about to start playing at
/// `song_from` seconds. Returns once the first picture is there.
pub fn start(app: &AppHandle, state: &AppState, song_from: f64) -> ApiResult<()> {
    let id = recorder::active_capture(state).ok_or_else(|| ApiError::invalid("nothing is recorded"))?;
    let capture = Capture::find(&state.workspace()?, &id)?;
    let clock = CameraClock::read(app)?;
    let first_picture = native::start_filming(app, &capture.film_path())?;
    let over = Arc::new(AtomicBool::new(false));
    let comparing = {
        let (app, capture, over) = (app.clone(), capture.clone(), Arc::clone(&over));
        std::thread::Builder::new()
            .name("joshua-film-sync".into())
            .spawn(move || compare(&app, &capture, &over, &clock, first_picture, song_from))
    };
    let comparing = comparing.map_err(|e| {
        let _ = native::stop_filming(app);
        ApiError::new("recording", e.to_string())
    })?;
    *lock(&state.camera.filming) = Some(Filming { capture, over, comparing });
    Ok(())
}

/// Ends the film, if there is one, and says whether there was.
pub fn stop(app: &AppHandle, state: &AppState) -> bool {
    let Some(filming) = lock(&state.camera.filming).take() else { return false };
    filming.over.store(true, Ordering::Relaxed);
    if filming.comparing.join().is_err() {
        log::error!("comparing film and song crashed");
    }
    match native::stop_filming(app) {
        Ok(count) => log::info!("filmed {} pictures, {} left out", count.pictures, count.left_out),
        Err(e) => {
            log::warn!("the film is lost: {e}");
            let _ = std::fs::remove_file(filming.capture.film_path());
        }
    }
    true
}

/// The camera ended the film by itself.
pub fn has_stopped(state: &AppState) -> bool {
    lock(&state.camera.filming).is_some() && native::camera_stopped()
}

/// The clock of the pictures. It runs with ours, from another beginning.
#[derive(Debug, Clone, Copy)]
struct CameraClock {
    at: Instant,
    secs: f64,
}

impl CameraClock {
    fn read(app: &AppHandle) -> ApiResult<Self> {
        // The question travels through two languages. The quickest answer
        // says best when it was given: within half its way.
        let mut best: Option<(Duration, Self)> = None;
        for _ in 0..10 {
            let asked = Instant::now();
            let secs = native::host_time(app)?;
            let took = asked.elapsed();
            if best.is_none_or(|(quickest, _)| took < quickest) {
                best = Some((took, Self { at: asked + took / 2, secs }));
            }
        }
        best.map(|(_, clock)| clock).ok_or_else(|| ApiError::new("internal", "no clock"))
    }

    fn secs_at(&self, at: Instant) -> f64 {
        self.secs + at.saturating_duration_since(self.at).as_secs_f64()
    }
}

/// Compares the song that is heard with the pictures until the film is over.
fn compare(app: &AppHandle, capture: &Capture, over: &AtomicBool, clock: &CameraClock, first: f64, song_from: f64) {
    let state = app.state::<AppState>();
    let mut delay = None;
    let mut meeting = Meeting::default();
    let write = |meeting: &mut Meeting| {
        if let Some(song_at_start) = meeting.song_at_start()
            && let Err(e) = capture.set_film_timing(FilmTiming { song_at_start, song_from })
        {
            log::warn!("could not write the timing of the film: {e}");
        }
    };
    while !over.load(Ordering::Relaxed) {
        // Asked again until the sound flows: before that it may be another device's.
        if meeting.differences.is_empty() {
            delay = native::sound_delay(app);
        }
        let now = clock.secs_at(Instant::now());
        if let Some(song_secs) = heard_at(&state, now, delay.as_ref()) {
            meeting.add(song_secs, now - first);
            if meeting.differences.len().is_multiple_of(WRITE_EVERY) {
                write(&mut meeting);
            }
        }
        std::thread::sleep(COMPARE_EVERY);
    }
    write(&mut meeting);
}

/// The song time (seconds) that is heard at `now`, on the clock of the
/// pictures, once the count-in is over. The take is lined up with the song in
/// the same way.
fn heard_at(state: &AppState, now: f64, delay: Option<&SoundDelay>) -> Option<f64> {
    let shared = state.shared().ok().filter(|s| s.is_playing() && !s.counting_in())?;
    let (rate, latency) = recorder::engine_clock(state)?;
    let frame = match delay {
        // Sound and pictures have the same clock on the iPhone.
        Some(delay) => shared.song_at(((now - delay.output) * 1e9) as i64)? as f64,
        None => shared.position() as f64 - latency,
    };
    Some(frame / f64::from(rate))
}

/// Finds where film and song meet from many comparisons: each one is off by
/// up to half a block of sound, and a few by more when the phone is busy.
#[derive(Debug, Default)]
struct Meeting {
    differences: Vec<f64>,
}

impl Meeting {
    fn add(&mut self, song_secs: f64, film_secs: f64) {
        self.differences.push(song_secs - film_secs);
    }

    /// Song time of the first picture.
    fn song_at_start(&mut self) -> Option<f64> {
        let middle = self.differences.len() / 2;
        (!self.differences.is_empty()).then(|| *self.differences.select_nth_unstable_by(middle, f64::total_cmp).1)
    }
}

// ── Commands ────────────────────────────────────────────────────────────────

/// Shows the camera behind the interface, or changes to the other one. Asks
/// the user for it the first time.
#[tauri::command]
pub async fn open_camera(app: AppHandle, front: bool) -> ApiResult<CameraView> {
    blocking(app, move |app, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        native::open_camera(app, front)
    })
    .await
}

#[tauri::command]
pub async fn close_camera(app: AppHandle) -> ApiResult<()> {
    blocking(app, |app, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        native::close_camera(app)
    })
    .await
}

/// Makes a video to share from the film of a take that plays with the song:
/// the pictures as they were filmed, and the mix as it is now, mastered and
/// without the click. Returns its path in the exports folder. Progress:
/// `export-progress` (0..1).
#[tauri::command]
pub async fn export_take_video(app: AppHandle, id: String) -> ApiResult<String> {
    blocking(app, move |app, state| {
        let _awake = native::stay_awake(app);
        let (ws, project, rate) = flush_and_project(state)?;
        let take = project.takes.iter().find(|t| t.id == id);
        let take = take.ok_or_else(|| ApiError::invalid("the take does not play with the song"))?;
        let film = TakeHistory::open(&ws, &project.id)?.film(&id)?;
        let timing = film.timing;
        let range = native::film_range(app, &film.path, timing.song_from - timing.song_at_start)?;

        let sound = Temporary(ws.tmp_dir().join(format!("video-{}.wav", random_suffix())));
        let clip = ClipSound {
            start_secs: timing.song_at_start + range.from,
            duration_secs: range.to - range.from,
            song_from: timing.song_from,
        };
        let last = std::cell::Cell::new(-1.0f32);
        let report = |p: f32| {
            if p - last.get() >= 0.02 {
                last.set(p);
                let _ = app.emit("export-progress", p * SOUND_SHARE);
            }
        };
        let file = BufWriter::new(joshua_core::security::create_exclusive(&sound.0, false)?);
        render_clip(&ws, &project, rate, state.phone, clip, &report, file)?;

        let path = new_export_path_in(&state.export_dir()?, &project.title, &take.name, "mp4")?;
        let part = Temporary(PathBuf::from(format!("{}.part", path.display())));
        let _ = std::fs::remove_file(&part.0);
        native::join_video(app, &film.path, range.from, &sound.0, &part.0)?;
        let io = |e: std::io::Error| ApiError::new("io", e.kind().to_string());
        File::open(&part.0).and_then(|f| f.sync_all()).map_err(io)?;
        std::fs::rename(&part.0, &path).map_err(io)?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

/// A file that is gone when it is not needed any more.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Plays an exported video in the system's player.
#[tauri::command]
pub async fn watch_export(app: AppHandle, path: String) -> ApiResult<()> {
    blocking(app, move |app, state| {
        if let Ok(shared) = state.shared() {
            shared.pause();
        }
        native::play_video(app, &export_file(state, &path)?)
    })
    .await
}

/// Deletes the film of a take. Its sound stays in the song.
#[tauri::command]
pub async fn remove_take_film(app: AppHandle, id: String) -> ApiResult<TakeList> {
    blocking(app, move |_, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        let song = lock(&state.current).as_ref().map(|s| s.project.id.clone()).ok_or_else(ApiError::no_song)?;
        TakeHistory::open(&state.workspace()?, &song)?.delete_film(&id)?;
        take_list(state)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_and_song_meet_in_spite_of_blocks_and_hiccups() {
        // The song started 2.4 s into the film, at 0:30.
        let (truth, block) = (30.0 - 2.4, 1024.0 / 48_000.0);
        let mut meeting = Meeting::default();
        assert_eq!(meeting.song_at_start(), None);
        for n in 0..400 {
            let film = 2.4 + f64::from(n) * 0.0503;
            let heard = film + truth;
            // The playhead moves in blocks; half of one is already taken off.
            let seen = (heard / block).ceil() * block - block / 2.0;
            let hiccup = if n % 9 == 0 { 0.08 } else { 0.0 };
            meeting.add(seen - hiccup, film);
        }
        let found = meeting.song_at_start().unwrap();
        assert!((found - truth).abs() < 0.004, "{} ms off", (found - truth) * 1e3);
    }

    #[test]
    fn the_clock_of_the_camera_goes_on_from_where_it_was_read() {
        let at = Instant::now();
        let clock = CameraClock { at, secs: 1_000.0 };
        assert!((clock.secs_at(at + Duration::from_millis(1_500)) - 1_001.5).abs() < 1e-9);
    }
}
