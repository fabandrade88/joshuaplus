//! Every take of a song: the one that is heard and the earlier ones.
//!
//! `project.json` lists only the takes that play with the song. What this
//! module adds sits next to their files, in `takes/history.json`: the takes
//! that are kept but not heard, and how far the user moved each one in time.
//! `project.json` itself does not change, so versions of the app without a
//! history open the song as before and leave the other files alone.
//!
//! Nothing here can lose a take unless the user deletes it:
//!
//! * The history is written before the project and names every take, so a
//!   crash between the two leaves each take in at least one of them.
//! * Kept files are called `rec-<time>-<start>-<id>.wav`. Other versions only
//!   ever write `take-<n>.wav`, so they never write over one.
//! * That name says when the take was recorded and where it starts. Takes
//!   missing from a damaged history are found by their files.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, RejectReason, Result};
use crate::project::{MAX_TAKES, SongProject, TakeSettings};
use crate::recording::AlignedTake;
use crate::security::{
    Limits, atomic_write, flush_to_disk, open_regular, random_suffix, resolve_within, sanitize_title,
};
use crate::take_video::{self, Film};
use crate::wav::{wav_length, write_stereo_wav};
use crate::workspace::{TAKES_DIR, Workspace, real_dir};

const HISTORY_FILE: &str = "history.json";
const HISTORY_VERSION: u32 = 1;
/// Most takes read. The app stops recording far below (see its `limits.rs`);
/// recordings saved after a crash, or by a version with another limit, may
/// exceed that.
const MAX_READ_TAKES: usize = 200;
const SAVED_TOGETHER_SECS: u64 = 5;
/// Farthest a take can be moved by hand, in milliseconds.
pub const MAX_SHIFT_MS: f32 = 500.0;
/// Longest name of a take.
const MAX_NAME_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StoredTake {
    settings: TakeSettings,
    /// Moved by hand, in milliseconds (positive: earlier).
    #[serde(default)]
    shift_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StoredHistory {
    version: u32,
    takes: Vec<StoredTake>,
}

impl StoredHistory {
    fn is_valid(&self) -> bool {
        self.version == HISTORY_VERSION
            && self.takes.len() <= MAX_READ_TAKES
            && self.takes.iter().enumerate().all(|(i, t)| {
                t.settings.is_valid()
                    && t.settings.file.ends_with(".wav")
                    && t.shift_ms.is_finite()
                    && t.shift_ms.abs() <= MAX_SHIFT_MS
                    && self.takes[..i]
                        .iter()
                        .all(|o| o.settings.id != t.settings.id && o.settings.file != t.settings.file)
            })
    }

    /// `None` if the song has no history yet.
    fn load(song_dir: &Path, limits: &Limits) -> Result<Option<Self>> {
        let dir = song_dir.join(TAKES_DIR);
        if !real_dir(&dir) || std::fs::symlink_metadata(dir.join(HISTORY_FILE)).is_err() {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        open_regular(&dir.join(HISTORY_FILE))?.take(limits.max_project_bytes + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limits.max_project_bytes {
            return Err(RejectReason::TooLarge.into());
        }
        let history: Self = serde_json::from_slice(&bytes).map_err(|e| CoreError::Project(e.to_string()))?;
        if history.is_valid() { Ok(Some(history)) } else { Err(RejectReason::InvalidProject.into()) }
    }
}

/// A take as it is listed.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeEntry {
    #[serde(flatten)]
    pub settings: TakeSettings,
    /// Plays with the song.
    pub active: bool,
    pub shift_ms: f32,
    pub length_secs: f64,
    pub bytes: u64,
    /// Size of the film that was made with it.
    pub film_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
struct Take {
    settings: TakeSettings,
    shift_ms: f32,
    active: bool,
}

/// The takes of one song. Changes are on disk when a method returns.
#[derive(Debug)]
pub struct TakeHistory<'a> {
    ws: &'a Workspace,
    project: SongProject,
    song_dir: PathBuf,
    takes: Vec<Take>,
    file: HistoryState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryState {
    Missing,
    Read,
    /// Not readable by this version: set aside before a new one is written.
    Damaged,
}

/// When a take was recorded, the frame it starts at and the recording it
/// comes from, as its file name says.
struct RecordedFile<'a> {
    created_unix: u64,
    start: u64,
    recording: &'a str,
}

fn recorded_name(created_unix: u64, start: u64, recording: &str) -> String {
    format!("{TAKES_DIR}/rec-{created_unix}-{start}-{recording}.wav")
}

fn parse_recorded(file: &str) -> Option<RecordedFile<'_>> {
    let mut parts = file.strip_prefix(TAKES_DIR)?.strip_prefix("/rec-")?.strip_suffix(".wav")?.splitn(3, '-');
    let created_unix = parts.next()?.parse().ok()?;
    let start = parts.next()?.parse().ok()?;
    let recording = parts.next().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))?;
    Some(RecordedFile { created_unix, start, recording })
}

/// Number of a song's next take: one more than its highest.
pub fn next_take_number<'t>(takes: impl Iterator<Item = &'t TakeSettings> + Clone) -> u32 {
    let highest = takes.clone().filter_map(|t| t.id.strip_prefix("take-")?.parse::<u32>().ok()).max().unwrap_or(0);
    highest.checked_add(1).unwrap_or_else(|| {
        // Only a tampered project gets here: the first number that is free.
        (1..u32::MAX).find(|n| takes.clone().all(|t| t.id != format!("take-{n}"))).unwrap_or(1)
    })
}

/// Song time (seconds) at which the file of a take starts to be heard. It is
/// negative if the user moved the take so far ahead that its beginning lies
/// before the song.
#[must_use]
pub fn heard_from_secs(song_dir: &Path, take: &TakeSettings, limits: &Limits) -> f64 {
    let history = StoredHistory::load(song_dir, limits).ok().flatten();
    let shift_ms = history.and_then(|h| h.takes.iter().find(|t| t.settings.file == take.file).map(|t| t.shift_ms));
    take.offset_secs - f64::from(shift_ms.unwrap_or(0.0)) / 1_000.0
}

impl<'a> TakeHistory<'a> {
    /// # Errors
    /// Unknown song or I/O errors. A damaged history is not an error.
    pub fn open(ws: &'a Workspace, song_id: &str) -> Result<Self> {
        let project = ws.load_project(song_id)?;
        let song_dir = ws.song_dir(song_id)?;
        let (stored, file) = match StoredHistory::load(&song_dir, ws.limits()) {
            Ok(Some(history)) => (history.takes, HistoryState::Read),
            Ok(None) => (Vec::new(), HistoryState::Missing),
            Err(_) => (Vec::new(), HistoryState::Damaged),
        };
        let shift_of = |file: &str| stored.iter().find(|t| t.settings.file == file).map_or(0.0, |t| t.shift_ms);
        let takes = project
            .takes
            .iter()
            .map(|t| Take { settings: t.clone(), shift_ms: shift_of(&t.file), active: true })
            .collect();
        let mut history = Self { ws, project, song_dir, takes, file };
        for t in stored {
            history.keep_known(t);
        }
        history.find_missing();
        Ok(history)
    }

    /// Adds a take of the history file, unless it plays (the project knows
    /// better) or its file is gone.
    fn keep_known(&mut self, stored: StoredTake) {
        let StoredTake { mut settings, shift_ms } = stored;
        if self.has_file(&settings.file) || !self.is_file(&settings.file) {
            return;
        }
        // Another version numbers new takes without knowing this one.
        if self.takes.iter().any(|t| t.settings.id == settings.id) {
            settings.id = self.next_id();
        }
        self.takes.push(Take { settings, shift_ms, active: false });
    }

    /// Adds the recordings that neither the project nor the history names.
    fn find_missing(&mut self) {
        let dir = self.song_dir.join(TAKES_DIR);
        if !real_dir(&dir) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<String> =
            entries.flatten().filter_map(|e| Some(format!("{TAKES_DIR}/{}", e.file_name().to_str()?))).collect();
        files.sort();
        for file in files {
            if self.takes.len() >= MAX_READ_TAKES {
                return;
            }
            let Some(name) = parse_recorded(&file).filter(|_| !self.has_file(&file) && self.is_file(&file)) else {
                continue;
            };
            let Ok((rate, _)) = wav_length(&self.song_dir.join(&file)) else { continue };
            let (created_unix, offset_secs) = (name.created_unix, name.start as f64 / f64::from(rate.max(1)));
            let settings = self.new_settings(file, offset_secs, created_unix);
            if settings.is_valid() {
                self.takes.push(Take { settings, shift_ms: 0.0, active: false });
            }
        }
    }

    fn has_file(&self, file: &str) -> bool {
        self.takes.iter().any(|t| t.settings.file == file)
    }

    fn is_file(&self, file: &str) -> bool {
        resolve_within(&self.song_dir, file).is_ok_and(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
    }

    /// Number of the next take.
    #[must_use]
    pub fn number(&self) -> u32 {
        next_take_number(self.takes.iter().map(|t| &t.settings))
    }

    fn next_id(&self) -> String {
        format!("take-{}", self.number())
    }

    fn new_settings(&self, file: String, offset_secs: f64, created_unix: u64) -> TakeSettings {
        let n = self.number();
        TakeSettings::as_recorded(format!("take-{n}"), format!("Take {n}"), file, offset_secs, created_unix)
    }

    fn index(&self, id: &str) -> Result<usize> {
        self.takes.iter().position(|t| t.settings.id == id).ok_or(CoreError::NotFound)
    }

    /// Every take, the newest first.
    #[must_use]
    pub fn entries(&self) -> Vec<TakeEntry> {
        let mut entries: Vec<TakeEntry> = self
            .takes
            .iter()
            .map(|t| {
                let path = self.song_dir.join(&t.settings.file);
                let film = parse_recorded(&t.settings.file).and_then(|f| take_video::find(&self.song_dir, f.recording));
                TakeEntry {
                    settings: t.settings.clone(),
                    active: t.active,
                    shift_ms: t.shift_ms,
                    length_secs: wav_length(&path).map_or(0.0, |(rate, n)| f64::from(n) / f64::from(rate.max(1))),
                    bytes: std::fs::symlink_metadata(&path).map_or(0, |m| m.len()),
                    film_bytes: film.map(|f| std::fs::symlink_metadata(f.path).map_or(0, |m| m.len())),
                }
            })
            .collect();
        let number = |t: &TakeEntry| t.settings.id[5..].parse::<u64>().unwrap_or(0);
        entries.sort_by_key(|t| std::cmp::Reverse((t.settings.created_unix, number(t))));
        entries
    }

    /// How many takes the song has.
    #[must_use]
    pub fn count(&self) -> usize {
        self.takes.len()
    }

    /// How many times the song was recorded. Takes of several inputs that were
    /// recorded together count once; versions before 0.6 noted the time of each
    /// one as it was saved, moments apart.
    #[must_use]
    pub fn recordings(&self) -> usize {
        let mut times: Vec<u64> = self.takes.iter().map(|t| t.settings.created_unix).collect();
        times.sort_unstable();
        times.dedup_by(|time, first| *time - *first <= SAVED_TOGETHER_SECS);
        times.len()
    }

    /// Adds takes that are in the song's folder already, one for each input
    /// that was recorded. Each is heard in place of the one of its input, with
    /// the level, place, room and tone the user gave that one, which is kept.
    ///
    /// # Errors
    /// I/O errors.
    pub fn record_over(&mut self, new: Vec<TakeSettings>) -> Result<()> {
        for mut settings in new {
            if let Some(old) = self.takes.iter().find(|t| t.active && t.settings.name == settings.name) {
                let old = &old.settings;
                (settings.gain_db, settings.pan, settings.room, settings.solo) =
                    (old.gain_db, old.pan, old.room, old.solo);
                // Same input, same instrument: its tone match still applies.
                (settings.tone, settings.tone_eq, settings.body) = (old.tone, old.tone_eq, old.body);
            }
            self.takes.push(Take { settings, shift_ms: 0.0, active: false });
            self.replace_heard(self.takes.len() - 1);
        }
        self.settle()
    }

    /// Hears a kept take in place of the one of the same input, as the user
    /// left it. The takes of other inputs play on.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn choose(&mut self, id: &str) -> Result<()> {
        let i = self.index(id)?;
        self.replace_heard(i);
        if self.takes.iter().filter(|t| t.active).count() > MAX_TAKES {
            return Err(RejectReason::InvalidProject.into());
        }
        self.settle()
    }

    /// Deletes a take of one input among several. If it was heard, the newest
    /// that is left of that input takes its place.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn delete_choice(&mut self, id: &str) -> Result<()> {
        let take = &self.takes[self.index(id)?];
        if take.active {
            let name = take.settings.name.clone();
            let left = (0..self.takes.len()).filter(|i| !self.takes[*i].active && self.takes[*i].settings.name == name);
            if let Some(newest) = left.max_by_key(|i| self.takes[*i].settings.created_unix) {
                self.replace_heard(newest);
                self.settle()?;
            }
        }
        self.delete(id)
    }

    /// Makes a take the one heard of its input, in the same place of the mixer.
    fn replace_heard(&mut self, chosen: usize) {
        let name = self.takes[chosen].settings.name.clone();
        let place = self.takes.iter().position(|t| t.active && t.settings.name == name);
        for take in self.takes.iter_mut().filter(|t| t.settings.name == name) {
            take.active = false;
        }
        self.takes[chosen].active = true;
        self.takes[chosen].settings.muted = false;
        if let Some(place) = place {
            self.takes.swap(place, chosen);
        }
    }

    /// Saves a recording as the take that is heard; the others are kept.
    /// `recording` is the id of the [`crate::capture::Capture`] it comes
    /// from: saving the same one again after a crash adds nothing. Returns
    /// the take.
    ///
    /// # Errors
    /// I/O errors; the takes are then as they were.
    pub fn add(
        &mut self,
        recording: &str,
        created_unix: u64,
        take: &AlignedTake,
        shift_ms: f32,
    ) -> Result<TakeSettings> {
        let saved = self
            .takes
            .iter()
            .position(|t| parse_recorded(&t.settings.file).is_some_and(|name| name.recording == recording));
        if let Some(i) = saved {
            self.play_only(Some(i))?;
            return Ok(self.takes[i].settings.clone());
        }
        let start = u64::try_from(take.start).unwrap_or(0);
        let file = recorded_name(created_unix, start, recording);
        self.ws.takes_dir(&self.project.id)?;
        let path = resolve_within(&self.song_dir, &file)?;
        write_stereo_wav(&path, &take.audio)?;
        // The raw recording is deleted next: this must be on the disk first.
        flush_to_disk(&path)?;
        let offset_secs = start as f64 / f64::from(take.audio.sample_rate());
        let settings = self.new_settings(file, offset_secs, created_unix);
        self.takes.push(Take { settings: settings.clone(), shift_ms: clamp_shift(shift_ms), active: false });
        self.play_only(Some(self.takes.len() - 1))?;
        Ok(settings)
    }

    /// Makes one take the only one that is heard.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn activate(&mut self, id: &str) -> Result<()> {
        let i = self.index(id)?;
        self.play_only(Some(i))
    }

    fn play_only(&mut self, chosen: Option<usize>) -> Result<()> {
        for (i, take) in self.takes.iter_mut().enumerate() {
            take.active = Some(i) == chosen;
            if take.active {
                (take.settings.muted, take.settings.solo) = (false, false);
            }
        }
        self.settle()
    }

    /// Saves which takes are heard. The files of the others that another
    /// version could write over get a name of their own first; the old name
    /// goes away once nothing refers to it.
    fn settle(&mut self) -> Result<()> {
        let mut renamed = Vec::new();
        for i in 0..self.takes.len() {
            if !self.takes[i].active && parse_recorded(&self.takes[i].settings.file).is_none() {
                let old = self.takes[i].settings.file.clone();
                if let Some(new) = self.second_name(&self.takes[i].settings)? {
                    self.takes[i].settings.file.clone_from(&new);
                    renamed.push((old, new));
                }
            }
        }
        let saved = self.save();
        for (old, new) in renamed {
            let unused = if saved.is_ok() { old } else { new };
            let _ = std::fs::remove_file(self.song_dir.join(unused));
        }
        saved
    }

    /// Gives a take's file a second name (or a copy, on disks without
    /// links). `None` if the file is gone.
    fn second_name(&self, take: &TakeSettings) -> Result<Option<String>> {
        if !self.is_file(&take.file) {
            return Ok(None);
        }
        let from = resolve_within(&self.song_dir, &take.file)?;
        let rate = wav_length(&from).map_or(self.project.sample_rate, |(rate, _)| rate);
        let start = (take.offset_secs * f64::from(rate)).round() as u64;
        let name = recorded_name(take.created_unix, start, &random_suffix());
        let to = resolve_within(&self.song_dir, &name)?;
        if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to)?;
        }
        Ok(Some(name))
    }

    /// # Errors
    /// Unknown take, an empty name, I/O errors.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let i = self.index(id)?;
        let clean = sanitize_title(name);
        if clean == "Untitled" && name.trim() != "Untitled" {
            return Err(RejectReason::InvalidName.into());
        }
        self.takes[i].settings.name = clean.chars().take(MAX_NAME_CHARS).collect();
        self.save()
    }

    /// Moves a take in time, in milliseconds from where it was recorded
    /// (positive: earlier). Its file does not change.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn set_shift(&mut self, id: &str, ms: f32) -> Result<()> {
        let i = self.index(id)?;
        self.takes[i].shift_ms = clamp_shift(ms);
        self.save()
    }

    /// The film that was made with a take, moved in time as the take is.
    ///
    /// # Errors
    /// Unknown take, or one without a film.
    pub fn film(&self, id: &str) -> Result<Film> {
        let take = &self.takes[self.index(id)?];
        let recorded = parse_recorded(&take.settings.file).ok_or(CoreError::NotFound)?;
        let mut film = take_video::find(&self.song_dir, recorded.recording).ok_or(CoreError::NotFound)?;
        let shift = f64::from(take.shift_ms) / 1_000.0;
        film.timing.song_at_start -= shift;
        film.timing.song_from -= shift;
        Ok(film)
    }

    /// Deletes the film of a take, and only that.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn delete_film(&self, id: &str) -> Result<()> {
        let file = &self.takes[self.index(id)?].settings.file;
        parse_recorded(file).map_or(Ok(()), |f| take_video::delete(&self.song_dir, f.recording))
    }

    /// Deletes a take with its files. This is the only thing that does. The
    /// others stay as they are: if it was the one heard, none is.
    ///
    /// # Errors
    /// Unknown take or I/O errors.
    pub fn delete(&mut self, id: &str) -> Result<()> {
        let i = self.index(id)?;
        let path = resolve_within(&self.song_dir, &self.takes[i].settings.file)?;
        let take = self.takes.remove(i);
        self.save()?;
        if let Some(recorded) = parse_recorded(&take.settings.file) {
            take_video::delete(&self.song_dir, recorded.recording)?;
        }
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// First the history, then the project: see the module's description.
    fn save(&mut self) -> Result<()> {
        // A song with nothing but the takes it plays needs no history.
        let needed = self.takes.iter().any(|t| !t.active || t.shift_ms != 0.0);
        if needed || self.file != HistoryState::Missing {
            self.write_history()?;
        }
        self.project.takes = self.takes.iter().filter(|t| t.active).map(|t| t.settings.clone()).collect();
        self.ws.save_project(&self.project)
    }

    fn write_history(&mut self) -> Result<()> {
        let dir = self.ws.takes_dir(&self.project.id)?;
        if self.file == HistoryState::Damaged {
            // A newer version may still understand it.
            std::fs::rename(dir.join(HISTORY_FILE), dir.join(format!("history-{}.json", random_suffix())))?;
            self.file = HistoryState::Missing;
        }
        let takes = self.takes.iter().map(|t| StoredTake { settings: t.settings.clone(), shift_ms: t.shift_ms });
        let history = StoredHistory { version: HISTORY_VERSION, takes: takes.collect() };
        let json = serde_json::to_vec_pretty(&history).map_err(|e| CoreError::Project(e.to_string()))?;
        atomic_write(&dir, HISTORY_FILE, &json, false)?;
        self.file = HistoryState::Read;
        Ok(())
    }
}

fn clamp_shift(ms: f32) -> f32 {
    if ms.is_finite() { ms.clamp(-MAX_SHIFT_MS, MAX_SHIFT_MS) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::StereoBuffer;
    use crate::project::tests::{sample_project, sample_take};

    const RATE: u32 = 8_000;

    fn library() -> (tempfile::TempDir, Workspace, String) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let project = sample_project();
        std::fs::create_dir_all(ws.song_dir(&project.id).unwrap()).unwrap();
        ws.save_project(&project).unwrap();
        (dir, ws, project.id)
    }

    fn sound(level: f32, frames: usize) -> StereoBuffer {
        StereoBuffer::new(RATE, vec![level; frames], vec![level; frames]).unwrap()
    }

    /// Records take number `n` at minute `n`: `n` seconds long, starting at
    /// second 2.
    fn record(ws: &Workspace, song: &str, n: u32) -> String {
        let take = AlignedTake { start: 2 * i64::from(RATE), audio: sound(n as f32 / 100.0, (RATE * n) as usize) };
        let recording = format!("{n:016x}");
        TakeHistory::open(ws, song).unwrap().add(&recording, u64::from(n) * 60, &take, 0.0).unwrap().id
    }

    fn list(ws: &Workspace, song: &str) -> Vec<TakeEntry> {
        TakeHistory::open(ws, song).unwrap().entries()
    }

    fn count(ws: &Workspace, song: &str) -> usize {
        list(ws, song).len()
    }

    fn ids(ws: &Workspace, song: &str) -> Vec<String> {
        list(ws, song).into_iter().map(|t| t.settings.id).collect()
    }

    fn heard(ws: &Workspace, song: &str) -> Vec<String> {
        ws.load_project(song).unwrap().takes.into_iter().map(|t| t.id).collect()
    }

    fn history_path(ws: &Workspace, song: &str) -> PathBuf {
        ws.song_dir(song).unwrap().join("takes/history.json")
    }

    #[test]
    fn a_new_take_is_heard_and_the_earlier_ones_are_kept() {
        let (_dir, ws, song) = library();
        assert!(list(&ws, &song).is_empty());
        for n in 1..=3 {
            record(&ws, &song, n);
            assert_eq!(heard(&ws, &song), [format!("take-{n}")], "one take is heard at a time");
        }
        let takes = list(&ws, &song);
        assert_eq!(ids(&ws, &song), ["take-3", "take-2", "take-1"], "newest first");
        assert_eq!(count(&ws, &song), 3);
        assert_eq!(takes.iter().map(|t| t.active).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(takes.iter().map(|t| t.length_secs).collect::<Vec<_>>(), [3.0, 2.0, 1.0]);
        assert!(takes[0].bytes > takes[1].bytes && takes[1].bytes > takes[2].bytes);
        // Nothing shapes the sound of a take until the musician does.
        let t = &takes[0].settings;
        assert_eq!((t.gain_db, t.pan, t.room, t.tone, t.body, t.muted), (0.0, 0.0, 0.0, 0.0, 0.0, false));
        assert_eq!((t.name.as_str(), t.offset_secs, t.created_unix), ("Take 3", 2.0, 180));
    }

    #[test]
    fn a_restored_take_comes_back_as_it_was_left() {
        let (_dir, ws, song) = library();
        record(&ws, &song, 1);
        // The musician works on the first take, then records again.
        let mut project = ws.load_project(&song).unwrap();
        (project.takes[0].gain_db, project.takes[0].muted) = (-4.5, true);
        ws.save_project(&project).unwrap();
        TakeHistory::open(&ws, &song).unwrap().rename("take-1", "  Refrão\u{202E} bom ").unwrap();
        TakeHistory::open(&ws, &song).unwrap().set_shift("take-1", 20.0).unwrap();
        record(&ws, &song, 2);

        TakeHistory::open(&ws, &song).unwrap().activate("take-1").unwrap();
        assert_eq!(heard(&ws, &song), ["take-1"]);
        let first = list(&ws, &song).pop().unwrap();
        assert_eq!((first.settings.name.as_str(), first.settings.gain_db, first.shift_ms), ("Refrão bom", -4.5, 20.0));
        assert!(!first.settings.muted, "a take is restored to be heard");
        assert_eq!(first.settings.offset_secs, 2.0, "where it was recorded does not change");
        assert_eq!(ids(&ws, &song), ["take-2", "take-1"], "the order is by date, not by use");

        let dir = ws.song_dir(&song).unwrap();
        let project = ws.load_project(&song).unwrap();
        assert!((heard_from_secs(&dir, &project.takes[0], ws.limits()) - 1.98).abs() < 1e-6);

        let mut history = TakeHistory::open(&ws, &song).unwrap();
        assert!(history.rename("take-1", "\u{200B}").is_err());
        assert!(history.rename("take-9", "x").is_err() && history.activate("../x").is_err());
        history.set_shift("take-1", 9_000.0).unwrap();
        assert_eq!(list(&ws, &song)[1].shift_ms, MAX_SHIFT_MS);
        TakeHistory::open(&ws, &song).unwrap().set_shift("take-1", f32::NAN).unwrap();
        assert_eq!(list(&ws, &song)[1].shift_ms, 0.0);
    }

    #[test]
    fn only_a_delete_removes_a_take_and_only_that_one() {
        let (_dir, ws, song) = library();
        (1..=3).for_each(|n| drop(record(&ws, &song, n)));
        let files = || std::fs::read_dir(ws.takes_dir(&song).unwrap()).unwrap().count();
        assert_eq!(files(), 4, "three takes and the history");

        TakeHistory::open(&ws, &song).unwrap().delete("take-1").unwrap();
        assert_eq!(
            (ids(&ws, &song), heard(&ws, &song)),
            (vec!["take-3".into(), "take-2".into()], vec!["take-3".into()])
        );
        assert_eq!(files(), 3);
        // Without the one that was heard, none is: nothing starts to sound by itself.
        TakeHistory::open(&ws, &song).unwrap().delete("take-3").unwrap();
        assert_eq!(ids(&ws, &song), ["take-2"]);
        assert!(heard(&ws, &song).is_empty());
        assert!(TakeHistory::open(&ws, &song).unwrap().delete("take-3").is_err());
        TakeHistory::open(&ws, &song).unwrap().delete("take-2").unwrap();
        assert_eq!((count(&ws, &song), files()), (0, 1));
    }

    #[test]
    fn a_recording_is_saved_however_many_there_are() {
        let (_dir, ws, song) = library();
        record(&ws, &song, 1);
        let mut history = TakeHistory::open(&ws, &song).unwrap();
        let first = history.takes[0].clone();
        for n in 2..=100_u32 {
            let mut take = first.clone();
            take.active = false;
            (take.settings.id, take.settings.file) = (format!("take-{n}"), recorded_name(1, 0, &format!("{n:016x}")));
            std::fs::copy(
                ws.song_dir(&song).unwrap().join(&first.settings.file),
                history.song_dir.join(&take.settings.file),
            )
            .unwrap();
            history.takes.push(take);
        }
        history.save().unwrap();
        // One that a crash left behind, for instance.
        record(&ws, &song, 101);
        assert_eq!(TakeHistory::open(&ws, &song).unwrap().count(), 101);
    }

    /// What the desktop app does: the sound of each input is in the song's
    /// folder as `take-<n>.wav`, then the takes are added.
    fn record_inputs(ws: &Workspace, song: &str, minute: u64, inputs: &[&str]) {
        let mut history = TakeHistory::open(ws, song).unwrap();
        let first = history.number();
        let dir = ws.takes_dir(song).unwrap();
        let new = inputs.iter().zip(first..).map(|(input, n)| {
            write_stereo_wav(&dir.join(format!("take-{n}.wav")), &sound(n as f32 / 100.0, 800)).unwrap();
            let file = format!("{TAKES_DIR}/take-{n}.wav");
            TakeSettings::as_recorded(format!("take-{n}"), (*input).to_owned(), file, 0.0, minute * 60)
        });
        history.record_over(new.collect()).unwrap();
    }

    fn level(ws: &Workspace, song: &str, id: &str) -> u32 {
        let take = list(ws, song).into_iter().find(|t| t.settings.id == id).unwrap();
        let mut wav = hound::WavReader::open(ws.song_dir(song).unwrap().join(take.settings.file)).unwrap();
        let first = wav.samples::<i32>().next().unwrap().unwrap();
        (f64::from(first) / 83_886.08).round() as u32
    }

    #[test]
    fn recording_over_an_input_keeps_what_was_there() {
        let (_dir, ws, song) = library();
        record_inputs(&ws, &song, 1, &["Drums", "Guitar"]);
        let mut project = ws.load_project(&song).unwrap();
        (project.takes[0].gain_db, project.takes[0].room, project.takes[0].muted) = (-4.0, 0.5, true);
        project.takes[1].muted = true;
        ws.save_project(&project).unwrap();
        record_inputs(&ws, &song, 2, &["Drums"]);

        assert_eq!(heard(&ws, &song), ["take-3", "take-2"], "in its place, and the guitar plays on");
        let takes = ws.load_project(&song).unwrap().takes;
        assert_eq!((takes[0].gain_db, takes[0].room, takes[0].muted), (-4.0, 0.5, false), "the mix of its input");
        assert!(takes[1].muted, "nothing happens to another input");
        let history = TakeHistory::open(&ws, &song).unwrap();
        assert_eq!((history.count(), history.recordings()), (3, 2), "drums and guitar were recorded together");
        // The first take has a name that an older version cannot write over.
        let first = list(&ws, &song).into_iter().find(|t| t.settings.id == "take-1").unwrap();
        assert!(!first.active && parse_recorded(&first.settings.file).is_some(), "{}", first.settings.file);
        assert_eq!([1, 2, 3].map(|n| level(&ws, &song, &format!("take-{n}"))), [1, 2, 3], "each has its own sound");
    }

    #[test]
    fn any_kept_take_of_an_input_can_be_heard_again() {
        let (_dir, ws, song) = library();
        for minute in 1..=3 {
            record_inputs(&ws, &song, minute, &["Drums", "Guitar"]);
        }
        assert_eq!(heard(&ws, &song), ["take-5", "take-6"]);
        TakeHistory::open(&ws, &song).unwrap().choose("take-1").unwrap();
        assert_eq!(heard(&ws, &song), ["take-1", "take-6"]);
        // Deleting the one that is heard brings back the newest that is left.
        TakeHistory::open(&ws, &song).unwrap().delete_choice("take-1").unwrap();
        assert_eq!(heard(&ws, &song), ["take-5", "take-6"]);
        TakeHistory::open(&ws, &song).unwrap().delete_choice("take-3").unwrap();
        assert_eq!(heard(&ws, &song), ["take-5", "take-6"], "a kept one goes without a trace in the mixer");
        TakeHistory::open(&ws, &song).unwrap().delete_choice("take-5").unwrap();
        assert_eq!(heard(&ws, &song), ["take-6"], "the last drums are gone");
        assert_eq!([2, 4, 6].map(|n| level(&ws, &song, &format!("take-{n}"))), [2, 4, 6]);
        let files = std::fs::read_dir(ws.takes_dir(&song).unwrap()).unwrap().count();
        assert_eq!(files, 4, "three guitars and the history");
    }

    #[test]
    fn two_takes_of_one_input_from_an_old_version_are_kept() {
        let (_dir, ws, song) = library();
        record_inputs(&ws, &song, 1, &["Drums", "Drums 2"]);
        let mut project = ws.load_project(&song).unwrap();
        project.takes[1].name = "Drums".into();
        ws.save_project(&project).unwrap();
        record_inputs(&ws, &song, 2, &["Drums"]);
        assert_eq!((heard(&ws, &song), count(&ws, &song)), (vec!["take-3".to_owned()], 3));
    }

    #[test]
    fn a_crash_between_the_two_files_loses_no_take() {
        let (_dir, ws, song) = library();
        record(&ws, &song, 1);
        record(&ws, &song, 2);
        // Closed after the history was written and before the project was.
        let mut history = TakeHistory::open(&ws, &song).unwrap();
        history.takes.iter_mut().for_each(|t| t.active = !t.active);
        history.write_history().unwrap();
        assert_eq!(
            (ids(&ws, &song), heard(&ws, &song)),
            (vec!["take-2".into(), "take-1".into()], vec!["take-2".into()])
        );

        // Closed after the sound was written: saving the recording again
        // finds it instead of adding a second one.
        let take = AlignedTake { start: 4_000, audio: sound(0.5, 800) };
        let file = recorded_name(500, 4_000, "00000000000000ff");
        write_stereo_wav(&ws.song_dir(&song).unwrap().join(&file), &take.audio).unwrap();
        for _ in 0..2 {
            let id = TakeHistory::open(&ws, &song).unwrap().add("00000000000000ff", 500, &take, 0.0).unwrap().id;
            assert_eq!(id, "take-3");
            assert_eq!((count(&ws, &song), heard(&ws, &song)), (3, vec![id]));
        }
        assert_eq!(list(&ws, &song)[0].settings.offset_secs, 0.5);
    }

    #[test]
    fn a_damaged_or_hostile_history_costs_no_take() {
        let (_dir, ws, song) = library();
        (1..=3).for_each(|n| drop(record(&ws, &song, n)));
        let path = history_path(&ws, &song);
        let good = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&good).unwrap();
        type Tamper = fn(&mut serde_json::Value);
        let cases: [Tamper; 9] = [
            |v| v["takes"][1]["settings"]["file"] = "../../../etc/passwd".into(),
            |v| v["takes"][1]["settings"]["file"] = "takes/history.json".into(),
            |v| v["takes"][1]["settings"]["id"] = "take-../x".into(),
            |v| v["takes"][1] = v["takes"][0].clone(),
            |v| v["takes"][1]["shiftMs"] = 1e9.into(),
            |v| v["takes"][1]["settings"]["gainDb"] = 500.into(),
            |v| v["takes"] = vec![v["takes"][0].clone(); MAX_READ_TAKES + 1].into(),
            |v| v["version"] = 2.into(),
            |v| v["surprise"] = 1.into(),
        ];
        let mut texts: Vec<String> = cases
            .iter()
            .map(|tamper| {
                let mut v = value.clone();
                tamper(&mut v);
                v.to_string()
            })
            .collect();
        texts.extend(["".into(), "null".into(), "[".repeat(100_000)]);
        for text in &texts {
            std::fs::write(&path, text).unwrap();
            let takes = list(&ws, &song);
            let found: Vec<_> = takes.iter().map(|t| (t.settings.created_unix, t.settings.offset_secs)).collect();
            assert_eq!(found, [(180, 2.0), (120, 2.0), (60, 2.0)], "{:.60}", text);
            assert_eq!(heard(&ws, &song), ["take-3"]);
        }
        // The next change sets the damaged file aside and starts a new one.
        let last = std::fs::read(&path).unwrap();
        TakeHistory::open(&ws, &song).unwrap().rename("take-3", "Best").unwrap();
        assert_eq!(count(&ws, &song), 3);
        let aside = std::fs::read_dir(ws.takes_dir(&song).unwrap())
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("history-")));
        assert_eq!(std::fs::read(aside.unwrap().path()).unwrap(), last);

        // A take whose file is gone is not listed.
        let gone = list(&ws, &song).pop().unwrap();
        std::fs::remove_file(ws.song_dir(&song).unwrap().join(gone.settings.file)).unwrap();
        assert_eq!(count(&ws, &song), 2);
    }

    #[cfg(unix)]
    #[test]
    fn links_in_the_takes_folder_are_not_followed() {
        let (dir, ws, song) = library();
        record(&ws, &song, 1);
        let outside = dir.path().join("private.wav");
        write_stereo_wav(&outside, &sound(0.1, 100)).unwrap();
        let link = ws.takes_dir(&song).unwrap().join("rec-5-0-00000000000000aa.wav");
        std::os::unix::fs::symlink(&outside, link).unwrap();
        assert_eq!(count(&ws, &song), 1);

        // The whole folder as a link.
        let takes = ws.song_dir(&song).unwrap().join("takes");
        std::fs::rename(&takes, dir.path().join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), &takes).unwrap();
        let mut history = TakeHistory::open(&ws, &song).unwrap();
        assert!(history.delete("take-1").is_err());
        assert_eq!(std::fs::read_dir(dir.path().join("elsewhere")).unwrap().count(), 2, "the take and the link");
        assert_eq!(heard(&ws, &song), ["take-1"], "a refused delete changes nothing");
    }

    #[test]
    fn other_versions_open_the_song_and_cannot_write_over_a_kept_take() {
        let (_dir, ws, song) = library();
        let dir = ws.song_dir(&song).unwrap();
        // A song with two takes from the desktop app.
        let mut project = ws.load_project(&song).unwrap();
        project.takes = vec![sample_take(1), sample_take(2)];
        ws.save_project(&project).unwrap();
        ws.takes_dir(&song).unwrap();
        for n in 1..=2 {
            write_stereo_wav(&dir.join(format!("takes/take-{n}.wav")), &sound(n as f32 / 10.0, 80 * n)).unwrap();
        }
        assert_eq!(list(&ws, &song).iter().filter(|t| t.active).count(), 2);
        assert!(!history_path(&ws, &song).exists(), "a song without earlier takes gets no history");

        record(&ws, &song, 3);
        TakeHistory::open(&ws, &song).unwrap().set_shift("take-3", 12.0).unwrap();
        assert_eq!(ids(&ws, &song), ["take-3", "take-2", "take-1"]);
        assert_eq!(list(&ws, &song)[2].settings.room, sample_take(1).room, "its settings are kept");

        // Those versions refuse a field they do not know.
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("project.json")).unwrap()).unwrap();
        let known = [
            "id",
            "name",
            "file",
            "offsetSecs",
            "createdUnix",
            "gainDb",
            "pan",
            "muted",
            "solo",
            "room",
            "tone",
            "toneEq",
            "body",
        ];
        for key in json["takes"][0].as_object().unwrap().keys() {
            assert!(known.contains(&key.as_str()), "{key}");
        }
        let before = serde_json::to_value(sample_project()).unwrap();
        for key in json.as_object().unwrap().keys().filter(|k| *k != "takes") {
            assert!(before.get(key).is_some(), "{key}");
        }

        // They number the next take from the project alone, and delete the
        // files of takes they replace.
        for n in 1..=4 {
            std::fs::write(dir.join(format!("takes/take-{n}.wav")), "another version was here").unwrap();
            std::fs::remove_file(dir.join(format!("takes/take-{n}.wav"))).unwrap();
        }
        let lengths: Vec<_> = list(&ws, &song).iter().map(|t| (t.length_secs * f64::from(RATE)) as usize).collect();
        assert_eq!(lengths, [24_000, 160, 80]);

        // A take they add with a number that is in use here keeps it.
        let mut project = ws.load_project(&song).unwrap();
        project.takes = vec![sample_take(2)];
        ws.save_project(&project).unwrap();
        write_stereo_wav(&dir.join("takes/take-2.wav"), &sound(0.7, 40)).unwrap();
        let takes = list(&ws, &song);
        assert_eq!(takes.len(), 4);
        assert_eq!(takes.iter().find(|t| t.active).unwrap().settings.id, "take-2");
        assert!(takes.iter().enumerate().all(|(i, t)| takes[..i].iter().all(|o| o.settings.id != t.settings.id)));
    }

    #[test]
    fn take_numbers_go_up_and_survive_tampering() {
        let take = |id: &str| TakeSettings { id: id.into(), ..sample_take(1) };
        assert_eq!(next_take_number([].iter()), 1);
        assert_eq!(next_take_number([take("take-2"), take("take-7")].iter()), 8);
        assert_eq!(next_take_number([take("take-1"), take("take-4294967295")].iter()), 2);
        assert_eq!(next_take_number([take("take-99999999999999999999")].iter()), 1);
    }

    #[test]
    fn only_file_names_of_recordings_are_recognised() {
        let name = recorded_name(1_767_000_000, 96_000, "0123456789abcdef");
        let parsed = parse_recorded(&name).unwrap();
        assert_eq!((parsed.created_unix, parsed.start, parsed.recording), (1_767_000_000, 96_000, "0123456789abcdef"));
        for other in [
            "takes/take-1.wav",
            "takes/rec-1-2-.wav",
            "takes/rec-1-x-aa.wav",
            "rec-1-2-aa.wav",
            "takes/rec-1-2-aa.wav.part",
        ] {
            assert!(parse_recorded(other).is_none(), "{other}");
        }
    }
}
