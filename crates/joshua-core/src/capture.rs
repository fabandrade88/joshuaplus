//! A recording on disk while it is being made.
//!
//! A phone closes apps without warning. What the microphone delivers, and
//! what is needed to line it up with the song, is therefore written as it
//! arrives to a folder of its own (`.joshua/recordings/<id>/`):
//!
//! * `info.json`: the song, both sample rates and the latency.
//! * `audio.wav.part`: the sound, a readable WAV file at every checkpoint.
//! * `markers.bin`: the [`Marker`]s, 16 bytes each.
//! * `film.mov` and `film.json`, if the camera filmed: see
//!   [`crate::take_video`].
//!
//! The folder goes away only when its sound is saved as a take, or when the
//! user deletes it.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::audio::{MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, StereoBuffer};
use crate::decode::decode_file;
use crate::error::{CoreError, RejectReason, Result};
use crate::recording::Marker;
use crate::security::{Limits, atomic_write, create_exclusive, is_valid_song_id, random_suffix, read_limited};
use crate::take_video::FilmTiming;
use crate::wav::wav_length;
use crate::workspace::{Workspace, real_dir};

const RECORDINGS_DIR: &str = "recordings";
const INFO_FILE: &str = "info.json";
const AUDIO_FILE: &str = "audio.wav";
const MARKERS_FILE: &str = "markers.bin";
const FILM_FILE: &str = "film.mov";
const FILM_TIMING_FILE: &str = "film.json";
/// Left by the first attempt to save the recording after a restart.
const TRIED_FILE: &str = "tried";
const MARKER_BYTES: usize = 16;
const MAX_INFO_BYTES: u64 = 4 * 1024;
/// Over an hour of the shortest input blocks.
const MAX_MARKER_BYTES: u64 = 64 * 1024 * 1024;
/// A recording is longer than its song by the count-in.
const COUNT_IN_SECS: u32 = 5 * 60;

/// What a recording needs, besides its sound, to become a take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CaptureInfo {
    pub song_id: String,
    pub created_unix: u64,
    /// Sample rate of the input.
    pub input_rate: u32,
    /// Sample rate the song played at: its positions in the markers count
    /// these frames.
    pub song_rate: u32,
    /// Round-trip latency, in song frames.
    pub latency_frames: f64,
}

impl CaptureInfo {
    fn is_valid(&self) -> bool {
        let rates = MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE;
        is_valid_song_id(&self.song_id)
            && rates.contains(&self.input_rate)
            && rates.contains(&self.song_rate)
            && self.latency_frames.is_finite()
            && self.latency_frames.abs() <= f64::from(self.song_rate) * 10.0
    }
}

/// The folder of one recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    id: String,
    dir: PathBuf,
}

fn is_capture_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Capture {
    /// Makes the folder of a new recording.
    ///
    /// # Errors
    /// Invalid `info`, I/O errors.
    pub fn create(ws: &Workspace, info: &CaptureInfo) -> Result<Self> {
        if !info.is_valid() {
            return Err(RejectReason::InvalidProject.into());
        }
        let recordings = recordings_dir(ws);
        std::fs::create_dir_all(&recordings)?;
        if !real_dir(&recordings) {
            return Err(RejectReason::OutsideWorkspace.into());
        }
        let id = random_suffix();
        let dir = recordings.join(&id);
        std::fs::create_dir(&dir)?;
        let capture = Self { id, dir };
        capture.set_info(info)?;
        Ok(capture)
    }

    /// Finds the recording `id`, which may come from the interface.
    ///
    /// # Errors
    /// [`CoreError::NotFound`], or an invalid id.
    pub fn find(ws: &Workspace, id: &str) -> Result<Self> {
        if !is_capture_id(id) {
            return Err(RejectReason::InvalidName.into());
        }
        let dir = recordings_dir(ws).join(id);
        if !real_dir(&recordings_dir(ws)) || !real_dir(&dir) {
            return Err(CoreError::NotFound);
        }
        Ok(Self { id: id.to_owned(), dir })
    }

    /// Also part of the name of the take this recording becomes.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Where the sound goes ([`crate::wav::StereoWavWriter`] adds `.part`
    /// until it is complete).
    #[must_use]
    pub fn audio_path(&self) -> PathBuf {
        self.dir.join(AUDIO_FILE)
    }

    fn part_path(&self) -> PathBuf {
        self.dir.join(format!("{AUDIO_FILE}.part"))
    }

    /// # Errors
    /// I/O errors.
    pub fn marker_writer(&self) -> Result<MarkerWriter> {
        Ok(MarkerWriter { file: create_exclusive(&self.dir.join(MARKERS_FILE), false)?, bytes: Vec::new() })
    }

    /// Replaces the information: the latency is known only once the sound
    /// flows.
    ///
    /// # Errors
    /// Invalid `info`, I/O errors.
    pub fn set_info(&self, info: &CaptureInfo) -> Result<()> {
        if !info.is_valid() {
            return Err(RejectReason::InvalidProject.into());
        }
        let json = serde_json::to_vec(info).map_err(|e| CoreError::Project(e.to_string()))?;
        atomic_write(&self.dir, INFO_FILE, &json, false)
    }

    /// # Errors
    /// A missing or invalid file.
    pub fn info(&self) -> Result<CaptureInfo> {
        let bytes = read_limited(&self.dir.join(INFO_FILE), MAX_INFO_BYTES)?;
        let info: CaptureInfo = serde_json::from_slice(&bytes).map_err(|e| CoreError::Project(e.to_string()))?;
        if info.is_valid() { Ok(info) } else { Err(RejectReason::InvalidProject.into()) }
    }

    /// # Errors
    /// A missing or oversized file.
    pub fn markers(&self) -> Result<Vec<Marker>> {
        let bytes = read_limited(&self.dir.join(MARKERS_FILE), MAX_MARKER_BYTES)?;
        // The last one may be cut short.
        Ok(bytes.chunks_exact(MARKER_BYTES).filter_map(marker_from).collect())
    }

    /// The sound as it arrived, up to where the app was closed.
    ///
    /// # Errors
    /// Nothing readable was recorded.
    pub fn audio(&self, limits: &Limits) -> Result<StereoBuffer> {
        let path = self.audio_path();
        if std::fs::symlink_metadata(&path).is_err() {
            std::fs::rename(self.part_path(), &path)?;
        }
        let limits = Limits { max_duration_secs: limits.max_duration_secs.saturating_add(COUNT_IN_SECS), ..*limits };
        decode_file(&path, &limits)
    }

    /// Where the film goes.
    #[must_use]
    pub fn film_path(&self) -> PathBuf {
        self.dir.join(FILM_FILE)
    }

    /// Writes down how the film and the song meet, again whenever it is known
    /// better.
    ///
    /// # Errors
    /// An invalid `timing`, I/O errors.
    pub fn set_film_timing(&self, timing: FilmTiming) -> Result<()> {
        atomic_write(&self.dir, FILM_TIMING_FILE, &timing.to_json()?, false)
    }

    pub(crate) fn film_timing(&self) -> Result<FilmTiming> {
        FilmTiming::load(&self.dir.join(FILM_TIMING_FILE))
    }

    /// Length of the sound in seconds (0 if there is none).
    #[must_use]
    pub fn length_secs(&self) -> f64 {
        let length = wav_length(&self.audio_path()).or_else(|_| wav_length(&self.part_path()));
        length.map_or(0.0, |(rate, frames)| f64::from(frames) / f64::from(rate.max(1)))
    }

    #[must_use]
    pub fn bytes(&self) -> u64 {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return 0 };
        entries.flatten().filter_map(|e| e.metadata().ok()).filter(std::fs::Metadata::is_file).map(|m| m.len()).sum()
    }

    /// Notes that the recording is about to be saved after a restart.
    /// Returns `false` if that was tried before: should it be what closes
    /// the app, it is not tried again without the user asking.
    #[must_use]
    pub fn first_try(&self) -> bool {
        create_exclusive(&self.dir.join(TRIED_FILE), false).is_ok()
    }

    /// Deletes the recording: its sound is saved, or the user said so.
    ///
    /// # Errors
    /// I/O errors.
    pub fn delete(self) -> Result<()> {
        Ok(std::fs::remove_dir_all(self.dir)?)
    }
}

/// Appends markers while recording.
#[derive(Debug)]
pub struct MarkerWriter {
    file: File,
    bytes: Vec<u8>,
}

impl MarkerWriter {
    /// # Errors
    /// I/O errors.
    pub fn write(&mut self, markers: &[Marker]) -> Result<()> {
        if markers.is_empty() {
            return Ok(());
        }
        self.bytes.clear();
        for m in markers {
            self.bytes.extend_from_slice(&m.input_frames.to_le_bytes());
            self.bytes.extend_from_slice(&m.song_pos.to_le_bytes());
        }
        Ok(self.file.write_all(&self.bytes)?)
    }
}

fn marker_from(bytes: &[u8]) -> Option<Marker> {
    let (frames, pos) = bytes.split_at_checked(MARKER_BYTES / 2)?;
    let input_frames = u64::from_le_bytes(frames.try_into().ok()?);
    let song_pos = i64::from_le_bytes(pos.try_into().ok()?);
    // Counts no recording can reach would overflow the alignment.
    let sane = i64::try_from(input_frames).is_ok_and(|f| f < 1 << 48) && (Marker::STILL..1 << 48).contains(&song_pos);
    sane.then_some(Marker { input_frames, song_pos })
}

fn recordings_dir(ws: &Workspace) -> PathBuf {
    ws.private_dir().join(RECORDINGS_DIR)
}

/// Recordings that did not become a take, oldest first. The one being made
/// right now is among them.
#[must_use]
pub fn unfinished(ws: &Workspace) -> Vec<Capture> {
    let dir = recordings_dir(ws);
    if !real_dir(&dir) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(u64, Capture)> = entries
        .flatten()
        .filter_map(|e| Capture::find(ws, e.file_name().to_str()?).ok())
        .map(|c| (c.info().map_or(0, |i| i.created_unix), c))
        .collect();
    found.sort_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.id.cmp(&y.id)));
    found.into_iter().map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::StereoWavWriter;

    fn info() -> CaptureInfo {
        CaptureInfo {
            song_id: "my-song-0123abcd".into(),
            created_unix: 1_767_000_000,
            input_rate: 16_000,
            song_rate: 48_000,
            latency_frames: 1_234.5,
        }
    }

    fn library() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        (dir, ws)
    }

    #[test]
    fn a_recording_can_be_read_after_the_app_was_closed() {
        let (_dir, ws) = library();
        let capture = Capture::create(&ws, &info()).unwrap();
        let mut audio = StereoWavWriter::create(&capture.audio_path(), 16_000).unwrap();
        let mut markers = capture.marker_writer().unwrap();
        audio.write(&[0.25; 4_000], &[0.25; 4_000]).unwrap();
        markers
            .write(&[Marker { input_frames: 512, song_pos: 0 }, Marker { input_frames: 1_024, song_pos: 1_536 }])
            .unwrap();
        markers.write(&[]).unwrap();
        markers
            .write(&[
                Marker { input_frames: 1_536, song_pos: Marker::STILL },
                Marker { input_frames: 2_048, song_pos: -300 },
            ])
            .unwrap();
        audio.checkpoint().unwrap();
        // Closed here: no destructor runs, and the last marker is cut short.
        std::mem::forget(audio);
        markers.file.write_all(&[7; 5]).unwrap();

        let found = unfinished(&ws);
        assert_eq!(found, std::slice::from_ref(&capture));
        assert_eq!(found[0].info().unwrap(), info());
        assert!((found[0].length_secs() - 0.25).abs() < 1e-9);
        assert_eq!(found[0].audio(ws.limits()).unwrap().frames(), 4_000);
        assert_eq!(found[0].audio(ws.limits()).unwrap().sample_rate(), 16_000, "read twice");
        let positions: Vec<_> = found[0].markers().unwrap().iter().map(|m| m.song_pos).collect();
        assert_eq!(positions, [0, 1_536, Marker::STILL, -300]);
        assert!(found[0].bytes() > 24_000);

        assert!(capture.first_try());
        assert!(!capture.first_try(), "a second start does not repeat it");
        capture.delete().unwrap();
        assert!(unfinished(&ws).is_empty());
    }

    #[test]
    fn a_file_shorter_than_its_header_says_is_read_to_its_end() {
        let (_dir, ws) = library();
        let capture = Capture::create(&ws, &info()).unwrap();
        let mut audio = StereoWavWriter::create(&capture.audio_path(), 16_000).unwrap();
        audio.write(&[0.5; 16_000], &[0.5; 16_000]).unwrap();
        audio.finish().unwrap();
        // The disk was full: half of the sound never reached it.
        let file = std::fs::OpenOptions::new().write(true).open(capture.audio_path()).unwrap();
        file.set_len(48_001).unwrap();
        let read = capture.audio(ws.limits()).unwrap();
        assert!((6_000..=8_000).contains(&read.frames()), "{} frames", read.frames());
        assert!(read.left().iter().all(|s| (s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn hostile_recordings_are_refused_and_never_followed() {
        let (dir, ws) = library();
        assert!(unfinished(&ws).is_empty(), "no folder yet");
        for id in ["..", "../../songs", "", "0123456789ABCDEF", "0123456789abcde", "0123456789abcdeg"] {
            assert!(Capture::find(&ws, id).is_err(), "{id}");
        }
        let bad = [
            CaptureInfo { song_id: "../escape".into(), ..info() },
            CaptureInfo { input_rate: 0, ..info() },
            CaptureInfo { song_rate: u32::MAX, ..info() },
            CaptureInfo { latency_frames: f64::NAN, ..info() },
            CaptureInfo { latency_frames: 1e12, ..info() },
        ];
        for info in &bad {
            assert!(Capture::create(&ws, info).is_err(), "{info:?}");
        }
        let capture = Capture::create(&ws, &info()).unwrap();
        for text in
            ["", "{}", "[]", r#"{"songId":"../x","createdUnix":0,"inputRate":1,"songRate":1,"latencyFrames":0}"#]
        {
            std::fs::write(capture.dir.join(INFO_FILE), text).unwrap();
            assert!(capture.info().is_err(), "{text}");
        }
        std::fs::write(capture.dir.join(INFO_FILE), vec![b' '; 10_000]).unwrap();
        assert!(capture.info().is_err());
        std::fs::write(capture.dir.join(MARKERS_FILE), [0xff; 64]).unwrap();
        assert!(capture.markers().unwrap().is_empty(), "impossible counts are dropped");
        assert_eq!(unfinished(&ws).len(), 1, "still listed, so that the user can delete it");

        #[cfg(unix)]
        {
            let outside = dir.path().join("outside");
            std::fs::create_dir(&outside).unwrap();
            std::os::unix::fs::symlink(&outside, recordings_dir(&ws).join("aaaaaaaaaaaaaaaa")).unwrap();
            assert!(Capture::find(&ws, "aaaaaaaaaaaaaaaa").is_err());
            assert_eq!(unfinished(&ws).len(), 1);
        }
        let _ = dir;
    }
}
