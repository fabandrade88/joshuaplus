//! Separated instruments of songs that are already in the library: made when
//! the user asks for them ([`separate_song`]) and deleted to free space
//! ([`free_stems`]). The imported file, the recordings and the mix stay.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::audio::StereoBuffer;
use crate::decode::decode_file;
use crate::error::{CoreError, Result};
use crate::import::{Cleanup, ImportStage, better_than, check_cancel, rhythm_analysis, whole_song};
use crate::project::{NOT_SEPARATED, SongProject, TrackSettings};
use crate::security::{open_audio_file, random_suffix, resolve_within};
use crate::separation::{SeparationJob, Separator, StemFormat, StemOutput, StemWriter};
use crate::tempo::{self, BeatAnalysis};
use crate::workspace::Workspace;

/// Folder of the separated instruments inside a song's directory.
pub(crate) const STEMS_DIR: &str = "stems";

/// Instruments separated for a song but not in it yet. The user may keep
/// using the song meanwhile; [`Self::publish`] is the short step that
/// changes it. Dropping this value removes the files.
pub struct SeparatedStems {
    song_id: String,
    separator: String,
    stems: Vec<StemOutput>,
    /// Beats found in the whole song, and better ones found in its rhythm
    /// section.
    beats: Option<(BeatAnalysis, BeatAnalysis)>,
    work_dir: PathBuf,
    /// Removes `work_dir`, with whatever was not moved out of it.
    _cleanup: Cleanup,
}

impl std::fmt::Debug for SeparatedStems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeparatedStems").field("song_id", &self.song_id).finish_non_exhaustive()
    }
}

/// Separates the instruments of a song of the library. The song itself does
/// not change until the result is published.
///
/// # Errors
/// Unknown song, missing source, separation failures or
/// [`CoreError::Cancelled`].
pub fn separate_song(
    ws: &Workspace,
    id: &str,
    separator: &dyn Separator,
    format: StemFormat,
    progress: &(dyn Fn(ImportStage, f32) + Sync),
    cancel: &AtomicBool,
) -> Result<SeparatedStems> {
    progress(ImportStage::Decoding, 0.0);
    let project = ws.load_project(id)?;
    let source = resolve_within(&ws.song_dir(id)?, &project.source_file)?;
    let audio = decode_file(&source, ws.limits())?;
    check_cancel(cancel)?;

    let work_dir = ws.tmp_dir().join(format!("separate-{}", random_suffix()));
    let cleanup = Cleanup { paths: vec![work_dir.clone()], armed: true };
    let scratch = work_dir.join("scratch");
    std::fs::create_dir_all(&scratch)?;

    progress(ImportStage::Separating, 0.0);
    let stem_progress = |p: f32| progress(ImportStage::Separating, p);
    let stems = separator.separate(&SeparationJob {
        source_path: &source,
        audio: &audio,
        stems_dir: &work_dir.join(STEMS_DIR),
        format,
        scratch_dir: &scratch,
        progress: &stem_progress,
        cancel,
    })?;
    check_cancel(cancel)?;

    // As in an import, the rhythm section gives cleaner beats. A song that
    // was separated before already has them.
    progress(ImportStage::AnalyzingTempo, 0.5);
    let beats = if project.freed_tracks.is_empty() {
        let mix = tempo::analyze(&audio);
        drop(audio);
        rhythm_analysis(&work_dir, &stems, ws.limits(), tempo::TempoMode::Auto)
            .filter(|rhythm| better_than(rhythm, &mix))
            .map(|rhythm| (mix, rhythm))
    } else {
        None
    };
    check_cancel(cancel)?;
    Ok(SeparatedStems { song_id: id.to_owned(), separator: separator.id(), stems, beats, work_dir, _cleanup: cleanup })
}

impl SeparatedStems {
    #[must_use]
    pub fn song_id(&self) -> &str {
        &self.song_id
    }

    /// Puts the instruments into the song, with the mixer settings they had
    /// before if their space was freed, and returns the changed song.
    ///
    /// # Errors
    /// [`CoreError::NotFound`] if the song was deleted meanwhile, I/O errors.
    pub fn publish(self, ws: &Workspace) -> Result<SongProject> {
        let mut project = ws.load_project(&self.song_id)?;
        if project.is_separated() {
            return Ok(project);
        }
        let stems_dir = ws.song_dir(&project.id)?.join(STEMS_DIR);
        remove_dir(&stems_dir)?; // unused files of an interrupted run
        std::fs::rename(self.work_dir.join(STEMS_DIR), &stems_dir)?;

        let before = std::mem::take(&mut project.freed_tracks);
        project.tracks = self
            .stems
            .iter()
            .map(|s| {
                let kept = before.iter().find(|t| t.stem == s.kind).cloned();
                let new = TrackSettings::new(s.kind, s.relative_path.clone());
                kept.map_or(new, |t| TrackSettings { file: s.relative_path.clone(), ..t })
            })
            .collect();
        project.separator.clone_from(&self.separator);
        if let Some((mix, rhythm)) = &self.beats {
            // Beats the user corrected are theirs.
            if project.typed_bpm.is_none() && same_beats(&project.analysis, mix) {
                project.analysis = rhythm.clone();
            }
        }
        if let Err(e) = ws.save_project(&project) {
            let _ = remove_dir(&stems_dir);
            return Err(e);
        }
        Ok(project)
    }
}

/// Deletes the separated instruments of a song, which stays in the library
/// as the imported file. Their mixer settings are kept for the next
/// separation.
///
/// # Errors
/// Unknown song, a source file that could not be separated again, I/O errors.
pub fn free_stems(ws: &Workspace, id: &str) -> Result<SongProject> {
    let mut project = ws.load_project(id)?;
    if !project.is_separated() {
        return Ok(project);
    }
    let dir = ws.song_dir(id)?;
    // The instruments can only be made again from the imported file.
    drop(open_audio_file(&resolve_within(&dir, &project.source_file)?, ws.limits())?);
    project.freed_tracks = std::mem::replace(&mut project.tracks, vec![whole_song(&project.source_file)]);
    NOT_SEPARATED.clone_into(&mut project.separator);
    // First the song, then the files: if this stops in between, the song
    // still opens and only unused files are left.
    ws.save_project(&project)?;
    remove_dir(&dir.join(STEMS_DIR))?;
    Ok(project)
}

/// Space the separated instruments of a song take, in bytes.
#[must_use]
pub fn stems_bytes(ws: &Workspace, id: &str) -> u64 {
    let Ok(dir) = ws.song_dir(id) else { return 0 };
    let Ok(entries) = std::fs::read_dir(dir.join(STEMS_DIR)) else { return 0 };
    entries.flatten().filter_map(|e| e.metadata().ok()).filter(std::fs::Metadata::is_file).map(|m| m.len()).sum()
}

/// FLAC copies of a song's WAV instruments, not in the song yet. Dropping
/// this value removes them.
#[derive(Debug)]
pub struct FlacCopies {
    song_id: String,
    /// Names in the song's directory: the WAV file and its copy.
    files: Vec<(String, String)>,
    work_dir: PathBuf,
    _cleanup: Cleanup,
}

/// The separated instruments of a song that are stored as WAV.
fn wav_stems(project: &SongProject) -> impl Iterator<Item = &TrackSettings> {
    project.tracks.iter().filter(|t| wav_copy_name(&t.file).is_some())
}

/// `stems/drums.wav` → `stems/drums.flac`.
fn wav_copy_name(file: &str) -> Option<String> {
    let stem = file.strip_prefix(STEMS_DIR)?.strip_prefix('/')?.strip_suffix(".wav")?;
    Some(format!("{STEMS_DIR}/{stem}.{}", StemFormat::Flac.extension()))
}

/// Space a song's WAV instruments take, in bytes.
#[must_use]
pub fn wav_stems_bytes(ws: &Workspace, project: &SongProject) -> u64 {
    let Ok(dir) = ws.song_dir(&project.id) else { return 0 };
    wav_stems(project).filter_map(|t| std::fs::metadata(dir.join(&t.file)).ok()).map(|m| m.len()).sum()
}

/// Copies a song's WAV instruments to FLAC and reads every copy back.
/// Returns `None` if the song has none. The song does not change until the
/// result is published.
///
/// # Errors
/// Unknown song, unreadable instruments, a copy that does not match,
/// I/O errors.
pub fn copy_to_flac(ws: &Workspace, id: &str) -> Result<Option<FlacCopies>> {
    let project = ws.load_project(id)?;
    let dir = ws.song_dir(id)?;
    let work_dir = ws.tmp_dir().join(format!("flac-{}", random_suffix()));
    let cleanup = Cleanup { paths: vec![work_dir.clone()], armed: true };
    let mut files = Vec::new();
    for track in wav_stems(&project) {
        let Some(name) = wav_copy_name(&track.file) else { continue };
        std::fs::create_dir_all(work_dir.join(STEMS_DIR))?;
        let audio = decode_file(&resolve_within(&dir, &track.file)?, ws.limits())?;
        let copy = work_dir.join(&name);
        let mut writer = StemWriter::create(&copy, audio.sample_rate(), StemFormat::Flac)?;
        writer.write(audio.left(), audio.right())?;
        writer.finish()?;
        // The WAV file will be deleted: only a copy that was read back and
        // compared may replace it.
        if !is_16_bit_copy(&decode_file(&copy, ws.limits())?, &audio) {
            return Err(CoreError::InvalidAudio("the FLAC copy does not match".into()));
        }
        files.push((track.file.clone(), name));
    }
    Ok((!files.is_empty()).then(|| FlacCopies { song_id: id.to_owned(), files, work_dir, _cleanup: cleanup }))
}

impl FlacCopies {
    #[must_use]
    pub fn song_id(&self) -> &str {
        &self.song_id
    }

    /// Puts the copies into the song and deletes the WAV files. Returns the
    /// old and new names, or none if the song's instruments changed
    /// meanwhile.
    ///
    /// # Errors
    /// [`CoreError::NotFound`] if the song was deleted meanwhile, I/O errors.
    pub fn publish(self, ws: &Workspace) -> Result<Vec<(String, String)>> {
        let mut project = ws.load_project(&self.song_id)?;
        if !self.files.iter().all(|(old, _)| project.tracks.iter().any(|t| t.file == *old)) {
            return Ok(Vec::new());
        }
        let dir = ws.song_dir(&project.id)?;
        for (_, new) in &self.files {
            std::fs::rename(self.work_dir.join(new), dir.join(new))?;
        }
        rename_tracks(&mut project, &self.files);
        if let Err(e) = ws.save_project(&project) {
            for (_, new) in &self.files {
                let _ = std::fs::remove_file(dir.join(new));
            }
            return Err(e);
        }
        for (old, _) in &self.files {
            std::fs::remove_file(dir.join(old))?;
        }
        Ok(self.files.clone())
    }
}

/// Points a song's tracks at files that got another name.
pub fn rename_tracks(project: &mut SongProject, files: &[(String, String)]) {
    for track in &mut project.tracks {
        if let Some((_, new)) = files.iter().find(|(old, _)| *old == track.file) {
            track.file.clone_from(new);
        }
    }
}

/// Whether two buffers are the same sound, apart from rounding to 16 bits.
fn is_16_bit_copy(copy: &StereoBuffer, original: &StereoBuffer) -> bool {
    const TOLERANCE: f32 = 1.01 / 32_768.0;
    let same = |a: &[f32], b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= TOLERANCE);
    copy.sample_rate() == original.sample_rate()
        && same(copy.left(), original.left())
        && same(copy.right(), original.right())
}

fn remove_dir(dir: &std::path::Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(CoreError::from(e)),
        _ => Ok(()),
    }
}

/// Whether two analyses are the same one. Saved numbers can lose their last
/// digit.
fn same_beats(a: &BeatAnalysis, b: &BeatAnalysis) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() < 1e-6;
    close(a.bpm, b.bpm)
        && a.beats_per_bar == b.beats_per_bar
        && a.downbeat_phase == b.downbeat_phase
        && a.beats.len() == b.beats.len()
        && a.beats.iter().zip(&b.beats).all(|(x, y)| close(*x, *y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{ImportOptions, import_song};
    use crate::security::Limits;
    use crate::separation::StemKind;
    use crate::separation::spectral::SpectralSeparator;
    use crate::wav::write_stereo_wav;

    fn library() -> (tempfile::TempDir, Workspace, SongProject) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let rate = 22_050;
        let samples: Vec<f32> = (0..rate * 8)
            .map(|i| {
                let t = i as f32 / rate as f32;
                0.3 * (std::f32::consts::TAU * 220.0 * t).sin() + if (t * 2.0).fract() < 0.02 { 0.8 } else { 0.0 }
            })
            .collect();
        let path = dir.path().join("Canção.wav");
        write_stereo_wav(&path, &StereoBuffer::from_mono(rate as u32, samples).unwrap()).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &cancel,
        };
        let project = import_song(&ws, &path, &opts).unwrap();
        (dir, ws, project)
    }

    fn separate(ws: &Workspace, id: &str) -> Result<SeparatedStems> {
        separate_as(ws, id, StemFormat::Flac)
    }

    fn separate_as(ws: &Workspace, id: &str, format: StemFormat) -> Result<SeparatedStems> {
        separate_song(ws, id, &SpectralSeparator::default(), format, &|_, _| {}, &AtomicBool::new(false))
    }

    /// The same song, apart from the last digit that saving can cost.
    fn assert_same(a: &SongProject, b: &SongProject) {
        assert!(same_beats(&a.analysis, &b.analysis));
        assert_eq!(a, &SongProject { analysis: a.analysis.clone(), ..b.clone() });
    }

    fn scratch_is_empty(ws: &Workspace) -> bool {
        std::fs::read_dir(ws.tmp_dir()).unwrap().count() == 0
    }

    #[test]
    fn a_song_can_be_added_without_separating_it() {
        let (_dir, ws, project) = library();
        assert!(!project.is_separated());
        assert_eq!(project.tracks.len(), 1);
        assert_eq!(project.tracks[0].file, project.source_file);
        assert!(!project.analysis.beats.is_empty(), "the metronome works right away");
        assert_eq!(stems_bytes(&ws, &project.id), 0);
        assert_eq!(ws.list_songs().unwrap()[0].separator, NOT_SEPARATED);
        assert!(scratch_is_empty(&ws));
    }

    #[test]
    fn separating_later_changes_the_song_only_when_published() {
        let (_dir, ws, project) = library();
        let stems = separate(&ws, &project.id).unwrap();
        assert_same(&ws.load_project(&project.id).unwrap(), &project);

        // What the user does meanwhile is kept.
        let mut edited = project.clone();
        edited.metronome.gain_db = -9.0;
        ws.save_project(&edited).unwrap();

        let done = stems.publish(&ws).unwrap();
        assert!(done.is_separated());
        assert_eq!(done.tracks.len(), 4);
        assert_eq!(done.metronome.gain_db, -9.0);
        let dir = ws.song_dir(&project.id).unwrap();
        assert!(done.tracks.iter().all(|t| dir.join(&t.file).is_file()));
        assert!(stems_bytes(&ws, &project.id) > 0);
        assert_eq!(ws.load_project(&project.id).unwrap().tracks, done.tracks);
        assert!(scratch_is_empty(&ws));
    }

    #[test]
    fn freeing_space_keeps_the_song_the_takes_and_the_mix() {
        let (_dir, ws, project) = library();
        let mut mixed = separate(&ws, &project.id).unwrap().publish(&ws).unwrap();
        mixed.tracks[1].gain_db = -7.5;
        mixed.tracks[2].muted = true;
        ws.save_project(&mixed).unwrap();
        let dir = ws.song_dir(&project.id).unwrap();
        std::fs::create_dir(dir.join("takes")).unwrap();
        std::fs::write(dir.join("takes/take-1.wav"), "recorded").unwrap();
        let source = std::fs::read(dir.join(&project.source_file)).unwrap();

        let freed = free_stems(&ws, &project.id).unwrap();
        assert!(!freed.is_separated());
        assert!(same_beats(&freed.analysis, &mixed.analysis));
        assert!(!dir.join(STEMS_DIR).exists());
        assert_eq!(std::fs::read(dir.join(&project.source_file)).unwrap(), source);
        assert_eq!(std::fs::read(dir.join("takes/take-1.wav")).unwrap(), b"recorded");
        assert_same(&free_stems(&ws, &project.id).unwrap(), &freed);

        let again = separate(&ws, &project.id).unwrap().publish(&ws).unwrap();
        assert_eq!(again.tracks, mixed.tracks);
        assert!(same_beats(&again.analysis, &mixed.analysis));
        assert!(again.freed_tracks.is_empty());
    }

    #[test]
    fn instruments_are_not_deleted_when_they_could_not_be_made_again() {
        let (_dir, ws, project) = library();
        let separated = separate(&ws, &project.id).unwrap().publish(&ws).unwrap();
        std::fs::remove_file(ws.song_dir(&project.id).unwrap().join(&project.source_file)).unwrap();
        assert!(free_stems(&ws, &project.id).is_err());
        assert!(stems_bytes(&ws, &project.id) > 0);
        assert_eq!(ws.load_project(&project.id).unwrap().tracks, separated.tracks);
    }

    #[test]
    fn beats_corrected_by_the_user_survive_the_separation() {
        let (_dir, ws, project) = library();
        let mut stems = separate(&ws, &project.id).unwrap();
        let mut better = project.analysis.clone();
        better.confidence = 1.0;
        stems.beats = Some((project.analysis.clone(), better));
        let mut corrected = project.clone();
        corrected.analysis.downbeat_phase = (corrected.analysis.downbeat_phase + 1) % corrected.analysis.beats_per_bar;
        ws.save_project(&corrected).unwrap();
        assert_eq!(stems.publish(&ws).unwrap().analysis.downbeat_phase, corrected.analysis.downbeat_phase);
    }

    #[test]
    fn a_cancelled_or_orphaned_separation_leaves_nothing_behind() {
        let (_dir, ws, project) = library();
        let cancelled = AtomicBool::new(true);
        let sep = SpectralSeparator::default();
        let result = separate_song(&ws, &project.id, &sep, StemFormat::Flac, &|_, _| {}, &cancelled);
        assert!(matches!(result, Err(CoreError::Cancelled)));
        assert!(scratch_is_empty(&ws));

        let stems = separate(&ws, &project.id).unwrap();
        ws.delete_song(&project.id).unwrap();
        assert!(matches!(stems.publish(&ws), Err(CoreError::NotFound)));
        assert!(scratch_is_empty(&ws));
        assert!(separate(&ws, "gone-song").is_err());
    }

    #[test]
    fn unused_instruments_are_cleared_at_the_next_start() {
        let (_dir, ws, project) = library();
        let dir = ws.song_dir(&project.id).unwrap();
        std::fs::create_dir(dir.join(STEMS_DIR)).unwrap();
        std::fs::write(dir.join("stems/drums.flac"), "x").unwrap();
        ws.clear_unfinished_imports();
        assert!(!dir.join(STEMS_DIR).exists());
        assert_same(&ws.load_project(&project.id).unwrap(), &project);

        separate(&ws, &project.id).unwrap().publish(&ws).unwrap();
        ws.clear_unfinished_imports();
        assert!(dir.join("stems/drums.flac").is_file(), "instruments in use stay");
    }

    #[test]
    fn wav_instruments_become_flac_with_the_same_sound() {
        let (_dir, ws, project) = library();
        let mut wav = separate_as(&ws, &project.id, StemFormat::Wav).unwrap().publish(&ws).unwrap();
        wav.tracks[0].gain_db = -5.0;
        ws.save_project(&wav).unwrap();
        let dir = ws.song_dir(&project.id).unwrap();
        let sound = |p: &SongProject, i: usize| decode_file(&dir.join(&p.tracks[i].file), ws.limits()).unwrap();
        let before: Vec<_> = (0..wav.tracks.len()).map(|i| sound(&wav, i)).collect();
        let bytes = stems_bytes(&ws, &project.id);
        assert_eq!(wav_stems_bytes(&ws, &wav), bytes);

        let files = copy_to_flac(&ws, &project.id).unwrap().unwrap().publish(&ws).unwrap();
        assert_eq!(files.len(), 4);
        let flac = ws.load_project(&project.id).unwrap();
        for (i, original) in before.iter().enumerate() {
            assert!(flac.tracks[i].file.ends_with(".flac"));
            assert!(is_16_bit_copy(&sound(&flac, i), original));
        }
        assert_eq!(flac.tracks[0].gain_db, -5.0);
        assert!(stems_bytes(&ws, &project.id) < bytes / 2, "the WAV files are gone");
        assert_eq!(wav_stems_bytes(&ws, &flac), 0);
        assert!(copy_to_flac(&ws, &project.id).unwrap().is_none(), "nothing left to convert");
        assert!(scratch_is_empty(&ws));
    }

    #[test]
    fn a_conversion_never_costs_an_instrument() {
        let (_dir, ws, project) = library();
        let wav = separate_as(&ws, &project.id, StemFormat::Wav).unwrap().publish(&ws).unwrap();
        let dir = ws.song_dir(&project.id).unwrap();

        // Given up before it was published.
        drop(copy_to_flac(&ws, &project.id).unwrap().unwrap());
        assert!(wav.tracks.iter().all(|t| dir.join(&t.file).is_file()));
        assert!(scratch_is_empty(&ws));

        // The instruments changed meanwhile.
        let copies = copy_to_flac(&ws, &project.id).unwrap().unwrap();
        free_stems(&ws, &project.id).unwrap();
        assert!(copies.publish(&ws).unwrap().is_empty());
        assert!(!ws.load_project(&project.id).unwrap().is_separated());

        // One of them cannot be read.
        let wav = separate_as(&ws, &project.id, StemFormat::Wav).unwrap().publish(&ws).unwrap();
        std::fs::write(dir.join(&wav.tracks[2].file), "broken").unwrap();
        assert!(copy_to_flac(&ws, &project.id).is_err());
        assert_eq!(ws.load_project(&project.id).unwrap().tracks, wav.tracks);
        assert!(wav.tracks.iter().all(|t| dir.join(&t.file).is_file()));
        assert!(scratch_is_empty(&ws));
    }

    #[test]
    fn only_wav_instruments_are_converted() {
        assert_eq!(wav_copy_name("stems/drums.wav").as_deref(), Some("stems/drums.flac"));
        for other in ["stems/drums.flac", "takes/take-1.wav", "source.wav", "stems.wav"] {
            assert_eq!(wav_copy_name(other), None, "{other}");
        }
    }

    #[test]
    fn the_kind_decides_which_settings_come_back() {
        let (_dir, ws, project) = library();
        let mut stems = separate(&ws, &project.id).unwrap();
        let mut freed = project.clone();
        freed.freed_tracks =
            vec![TrackSettings { gain_db: -3.0, ..TrackSettings::new(StemKind::Vocals, "stems/vocals.wav".into()) }];
        ws.save_project(&freed).unwrap();
        stems.stems.reverse();
        let done = stems.publish(&ws).unwrap();
        for t in &done.tracks {
            assert_eq!(t.gain_db, if t.stem == StemKind::Vocals { -3.0 } else { 0.0 });
        }
    }
}
