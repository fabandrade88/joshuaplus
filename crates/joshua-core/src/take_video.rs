//! The film that belongs to a take: what the phone's camera saw while the
//! take was recorded, without sound.
//!
//! While it is being made it lies in the folder of its recording
//! ([`crate::capture`]); then it moves to the song's `video` folder as
//! `take-<recording>.mov`. Next to it, `take-<recording>.json` says where in
//! the song it starts. The name of the take's own file ends with the same
//! `<recording>`, so nothing else has to know that they belong together, and
//! versions of the app without films leave both files alone.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::capture::Capture;
use crate::error::{CoreError, RejectReason, Result};
use crate::security::{atomic_write, flush_to_disk, open_regular, read_limited};
use crate::workspace::{VIDEO_DIR, Workspace, real_dir};

pub(crate) const MAX_TIMING_BYTES: u64 = 4 * 1024;
/// Farther from the song's start than any recording can be.
const MAX_SECS: f64 = 24.0 * 3600.0;

/// How a film and its song meet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FilmTiming {
    /// Song time (seconds) the musician heard when the first picture was
    /// taken. Negative if it was taken during the count-in of a take from the
    /// beginning of the song.
    pub song_at_start: f64,
    /// Song time the recording started from: before that, only the count-in
    /// was heard.
    pub song_from: f64,
}

impl FilmTiming {
    #[must_use]
    pub fn is_valid(&self) -> bool {
        [self.song_at_start, self.song_from].iter().all(|s| s.is_finite() && s.abs() <= MAX_SECS)
    }

    pub(crate) fn to_json(self) -> Result<Vec<u8>> {
        if !self.is_valid() {
            return Err(RejectReason::InvalidProject.into());
        }
        serde_json::to_vec(&self).map_err(|e| CoreError::Project(e.to_string()))
    }

    pub(crate) fn load(path: &Path) -> Result<Self> {
        let timing: Self = serde_json::from_slice(&read_limited(path, MAX_TIMING_BYTES)?)
            .map_err(|e| CoreError::Project(e.to_string()))?;
        if timing.is_valid() { Ok(timing) } else { Err(RejectReason::InvalidProject.into()) }
    }
}

/// The film of a take.
#[derive(Debug, Clone, PartialEq)]
pub struct Film {
    pub path: PathBuf,
    pub timing: FilmTiming,
}

fn name(recording: &str, ext: &str) -> String {
    format!("take-{recording}.{ext}")
}

/// Moves the film of a finished recording to its song. `false` if there is
/// none, or none that can be lined up with the song.
///
/// # Errors
/// I/O errors: the film is then still with the recording.
pub fn keep(ws: &Workspace, song_id: &str, capture: &Capture) -> Result<bool> {
    let from = capture.film_path();
    let (Ok(_), Ok(timing)) = (open_regular(&from), capture.film_timing()) else { return Ok(false) };
    flush_to_disk(&from)?;
    let dir = ws.video_dir(song_id)?;
    atomic_write(&dir, &name(capture.id(), "json"), &timing.to_json()?, false)?;
    std::fs::rename(from, dir.join(name(capture.id(), "mov")))?;
    Ok(true)
}

/// The film that was made with a recording of the song in `song_dir`.
#[must_use]
pub fn find(song_dir: &Path, recording: &str) -> Option<Film> {
    let dir = song_dir.join(VIDEO_DIR);
    if !real_dir(&dir) {
        return None;
    }
    let path = dir.join(name(recording, "mov"));
    let timing = FilmTiming::load(&dir.join(name(recording, "json"))).ok()?;
    std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()).then_some(Film { path, timing })
}

/// Deletes a film. Only the user asks for this.
///
/// # Errors
/// I/O errors. A film that does not exist is not one.
pub(crate) fn delete(song_dir: &Path, recording: &str) -> Result<()> {
    let dir = song_dir.join(VIDEO_DIR);
    if !real_dir(&dir) {
        return Ok(());
    }
    for ext in ["mov", "json"] {
        match std::fs::remove_file(dir.join(name(recording, ext))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::StereoBuffer;
    use crate::capture::CaptureInfo;
    use crate::project::tests::sample_project;
    use crate::recording::AlignedTake;
    use crate::security::Limits;
    use crate::takes::TakeHistory;

    const TIMING: FilmTiming = FilmTiming { song_at_start: -1.25, song_from: 0.0 };

    fn library() -> (tempfile::TempDir, Workspace, String) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let song = sample_project();
        std::fs::create_dir_all(ws.song_dir(&song.id).unwrap()).unwrap();
        ws.save_project(&song).unwrap();
        (dir, ws, song.id)
    }

    /// Records a take, filmed if there is a `timing`, and saves it.
    fn record(ws: &Workspace, song: &str, film: bool, timing: Option<FilmTiming>) -> (String, bool) {
        let info = CaptureInfo {
            song_id: song.to_owned(),
            created_unix: 1,
            input_rate: 48_000,
            song_rate: 48_000,
            latency_frames: 0.0,
        };
        let capture = Capture::create(ws, &info).unwrap();
        if film {
            std::fs::write(capture.film_path(), b"pictures").unwrap();
        }
        if let Some(timing) = timing {
            capture.set_film_timing(timing).unwrap();
        }
        let audio = StereoBuffer::new(48_000, vec![0.5; 4_800], vec![0.5; 4_800]).unwrap();
        let take =
            TakeHistory::open(ws, song).unwrap().add(capture.id(), 1, &AlignedTake { start: 0, audio }, 0.0).unwrap();
        let kept = keep(ws, song, &capture).unwrap();
        assert!(!keep(ws, song, &capture).unwrap(), "saving it again after a crash changes nothing");
        capture.delete().unwrap();
        (take.id, kept)
    }

    #[test]
    fn a_film_stays_with_its_take_until_the_user_deletes_it() {
        let (_dir, ws, song) = library();
        let (filmed, kept) = record(&ws, &song, true, Some(TIMING));
        let (other, other_kept) = record(&ws, &song, true, Some(TIMING));
        let (heard, none) = record(&ws, &song, false, None);
        assert_eq!((kept, other_kept, none), (true, true, false));

        let mut takes = TakeHistory::open(&ws, &song).unwrap();
        let bytes: Vec<_> = takes.entries().into_iter().map(|t| (t.settings.id, t.film_bytes)).collect();
        assert_eq!(bytes, [(heard.clone(), None), (other.clone(), Some(8)), (filmed.clone(), Some(8))]);
        takes.set_shift(&filmed, 40.0).unwrap();
        let film = takes.film(&filmed).unwrap();
        assert_eq!(std::fs::read(&film.path).unwrap(), b"pictures");
        assert!((film.timing.song_at_start + 1.29).abs() < 1e-6, "it moves with the take: {:?}", film.timing);
        assert!((film.timing.song_from + 0.04).abs() < 1e-6);
        assert!(takes.film(&heard).is_err());

        takes.delete_film(&filmed).unwrap();
        assert!(takes.film(&filmed).is_err());
        assert_eq!(takes.entries().len(), 3, "the sound stays");
        let path = takes.film(&other).unwrap().path;
        takes.delete(&other).unwrap();
        assert!(!path.exists() && !path.with_extension("json").exists());
        takes.delete(&heard).unwrap();
    }

    #[test]
    fn a_film_that_cannot_be_lined_up_is_not_kept() {
        let (_dir, ws, song) = library();
        assert!(!record(&ws, &song, true, None).1);
        let far = FilmTiming { song_at_start: 1e9, song_from: 0.0 };
        assert!(far.to_json().is_err());
        assert!(FilmTiming { song_from: f64::NAN, ..TIMING }.to_json().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let (dir, ws, song) = library();
        let (id, _) = record(&ws, &song, true, Some(TIMING));
        let film = TakeHistory::open(&ws, &song).unwrap().film(&id).unwrap().path;
        let secret = dir.path().join("secret");
        std::fs::write(&secret, b"secret").unwrap();
        std::fs::remove_file(&film).unwrap();
        std::os::unix::fs::symlink(&secret, &film).unwrap();
        assert!(TakeHistory::open(&ws, &song).unwrap().film(&id).is_err());
        TakeHistory::open(&ws, &song).unwrap().delete(&id).unwrap();
        assert!(secret.exists());
    }
}
