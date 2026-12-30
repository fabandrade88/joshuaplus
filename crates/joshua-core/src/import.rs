//! Import pipeline: validate → copy → decode → analyse tempo → separate
//! (unless that is left for later, see [`crate::stems`]) → publish. Work
//! happens in a hidden staging directory that is atomically renamed into
//! `songs/<id>` only on success, so the library never shows a half-imported
//! song, and failures clean up after themselves.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::decode::decode_file;
use crate::error::{CoreError, RejectReason, Result};
use crate::project::{MetronomeSettings, NOT_SEPARATED, SCHEMA_VERSION, SongProject, TrackSettings};
use crate::security::{
    Limits, allowed_extension, create_exclusive, open_audio_file, random_suffix, resolve_within, sanitize_title,
    slugify, sniff_container,
};
use crate::separation::{SeparationJob, Separator, StemFormat, StemKind, StemOutput};
use crate::tempo;
use crate::workspace::{STAGING_PREFIX, Workspace};

/// Pipeline stage reported to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportStage {
    /// First run only: fetching the studio engine model.
    DownloadingModel,
    Validating,
    Decoding,
    AnalyzingTempo,
    Separating,
    Finalizing,
}

/// Collaborators of one import.
pub struct ImportOptions<'a> {
    /// `None` adds the song without separating its instruments.
    pub separator: Option<&'a dyn Separator>,
    pub stem_format: StemFormat,
    /// Folder to file the song into (must exist).
    pub folder: Option<String>,
    pub progress: &'a (dyn Fn(ImportStage, f32) + Sync),
    pub cancel: &'a AtomicBool,
}

impl std::fmt::Debug for ImportOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportOptions").field("separator", &self.separator.map(Separator::id)).finish_non_exhaustive()
    }
}

/// Removes staging/scratch directories unless the import succeeded.
#[derive(Debug)]
pub(crate) struct Cleanup {
    pub paths: Vec<PathBuf>,
    pub armed: bool,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.armed {
            for p in &self.paths {
                let _ = std::fs::remove_dir_all(p);
            }
        }
    }
}

/// Unpredictable song ID: `<slug>-<8 hex>`.
#[must_use]
pub fn new_song_id(title: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u32(std::process::id());
    format!("{}-{:08x}", slugify(title), h.finish() & 0xFFFF_FFFF)
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(CoreError::Cancelled) } else { Ok(()) }
}

/// Tempo analysis of the drums (+ bass) stems, if present.
pub(crate) fn rhythm_analysis(
    song_dir: &Path,
    stems: &[StemOutput],
    limits: &Limits,
    mode: tempo::TempoMode,
) -> Option<tempo::BeatAnalysis> {
    let load = |kind: StemKind| {
        let out = stems.iter().find(|s| s.kind == kind)?;
        decode_file(&resolve_within(song_dir, &out.relative_path).ok()?, limits).ok()
    };
    let drums = load(StemKind::Drums)?;
    let mut mono = drums.to_mono();
    if let Some(bass) = load(StemKind::Bass).filter(|b| b.sample_rate() == drums.sample_rate()) {
        for (m, b) in mono.iter_mut().zip(bass.to_mono()) {
            *m += 0.5 * b;
        }
    }
    let rhythm = crate::StereoBuffer::from_mono(drums.sample_rate(), mono).ok()?;
    Some(tempo::analyze_with(&rhythm, mode))
}

/// Re-runs tempo detection for an existing song (rhythm stems first, the
/// original mix as fallback). Used to upgrade songs imported earlier.
///
/// # Errors
/// Invalid song directory or undecodable source.
pub fn reanalyze_tempo(ws: &Workspace, project: &SongProject, mode: tempo::TempoMode) -> Result<tempo::BeatAnalysis> {
    let dir = ws.song_dir(&project.id)?;
    let mix = tempo::analyze_with(&decode_file(&resolve_within(&dir, &project.source_file)?, ws.limits())?, mode);
    let stems: Vec<StemOutput> =
        project.tracks.iter().map(|t| StemOutput { kind: t.stem, relative_path: t.file.clone() }).collect();
    Ok(rhythm_analysis(&dir, &stems, ws.limits(), mode).filter(|r| better_than(r, &mix)).unwrap_or(mix))
}

/// Prefers the rhythm-section analysis unless it is clearly worse
/// (e.g. a song without drums).
pub(crate) fn better_than(rhythm: &tempo::BeatAnalysis, mix: &tempo::BeatAnalysis) -> bool {
    rhythm.beats.len() >= 8 && rhythm.confidence >= 0.6 * mix.confidence
}

/// Folder name prefix of the copies made by [`copy_stream`] and [`take_copy`].
pub const PICKED_PREFIX: &str = "picked-";

/// Copies a song that the system hands over as an open stream (a phone's
/// file picker) into a folder of its own in the workspace's scratch area, so
/// it can be imported like any other file. `name` is the best name known for
/// it; without a usable extension, the content decides.
///
/// # Errors
/// Not an audio file, larger than allowed, or I/O errors.
pub fn copy_stream(ws: &Workspace, mut source: impl Read, name: &str) -> Result<PathBuf> {
    let mut header = Vec::new();
    source.by_ref().take(12).read_to_end(&mut header)?;
    let container = sniff_container(&header).ok_or(RejectReason::UnrecognizedSignature)?;
    let name = Path::new(name);
    let extension = allowed_extension(name).unwrap_or_else(|_| container.extension().to_owned());

    let place = PendingCopy::new(ws, name, &extension)?;
    let mut copy = create_exclusive(place.path(), false)?;
    let max = ws.limits().max_file_bytes;
    let copied = std::io::copy(&mut header.as_slice().chain(source).take(max + 1), &mut copy)?;
    if copied > max {
        return Err(RejectReason::TooLarge.into());
    }
    copy.flush()?;
    Ok(place.keep())
}

/// Moves a temporary copy that the system made of a picked song into the
/// workspace's scratch area. The system can delete its copy at any moment,
/// and a song may wait minutes for its turn to be imported.
///
/// # Errors
/// Not a regular audio file by its name, or I/O errors.
pub fn take_copy(ws: &Workspace, source: &Path) -> Result<PathBuf> {
    let extension = allowed_extension(source)?;
    if !std::fs::symlink_metadata(source)?.is_file() {
        return Err(RejectReason::NotARegularFile.into());
    }
    let place = PendingCopy::new(ws, source, &extension)?;
    std::fs::rename(source, place.path())?;
    Ok(place.keep())
}

/// Where a picked song waits for its import: a file that does not exist yet,
/// in a new folder of its own that is removed again unless the copy is kept.
#[derive(Debug)]
pub struct PendingCopy {
    path: PathBuf,
    cleanup: Cleanup,
}

impl PendingCopy {
    /// # Errors
    /// I/O errors.
    pub fn new(ws: &Workspace, name: &Path, extension: &str) -> Result<Self> {
        let dir = ws.tmp_dir().join(format!("{PICKED_PREFIX}{}", random_suffix()));
        std::fs::create_dir(&dir)?;
        let cleanup = Cleanup { paths: vec![dir.clone()], armed: true };
        Ok(Self { path: dir.join(copy_name(name, extension)), cleanup })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The copy is complete and now belongs to the caller.
    #[must_use]
    pub fn keep(mut self) -> PathBuf {
        self.cleanup.armed = false;
        std::mem::take(&mut self.path)
    }
}

/// File name of a picked song's copy. It is the song's title when it has no
/// tags, so it stays readable; 60 characters fit in a file name in any
/// script. The name of a copy gives the same name again.
pub(crate) fn copy_name(name: &Path, extension: &str) -> String {
    let stem = sanitize_title(&name.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default());
    let stem: String = stem.chars().take(60).map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    format!("{}.{extension}", stem.trim_end())
}

/// The only track of a song that is not separated: the imported file.
pub(crate) fn whole_song(source_file: &str) -> TrackSettings {
    TrackSettings::new(StemKind::Other, source_file.to_owned())
}

/// Imports one audio file into the workspace.
///
/// # Errors
/// Security rejections, decode/separation failures or [`CoreError::Cancelled`].
pub fn import_song(ws: &Workspace, source: &Path, opts: &ImportOptions<'_>) -> Result<SongProject> {
    let progress = opts.progress;
    progress(ImportStage::Validating, 0.0);
    if let Some(f) = &opts.folder {
        if !ws.list_folders()?.iter().any(|x| &x.id == f) {
            return Err(CoreError::NotFound);
        }
    }
    let validated = open_audio_file(source, ws.limits())?;
    let raw_title = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let title = sanitize_title(&raw_title);
    let id = new_song_id(&title);

    let staging = ws.songs_dir().join(format!("{STAGING_PREFIX}{id}"));
    let scratch = ws.tmp_dir().join(&id);
    let mut cleanup = Cleanup { paths: vec![staging.clone(), scratch.clone()], armed: true };
    std::fs::create_dir(&staging)?;
    std::fs::create_dir_all(&scratch)?;

    // Copy from the *validated handle* with a hard size cap.
    let source_file = format!("source.{}", validated.extension);
    let source_copy = staging.join(&source_file);
    {
        let max = ws.limits().max_file_bytes;
        let mut dst = std::fs::File::create(&source_copy)?;
        let copied = std::io::copy(&mut validated.file.take(max + 1), &mut dst)?;
        if copied > max {
            return Err(RejectReason::TooLarge.into());
        }
        dst.flush()?;
    }
    check_cancel(opts.cancel)?;

    // Tags and cover art (best effort: a file without tags is fine).
    let tags = crate::metadata::read_tags(&source_copy).unwrap_or_default();
    let has_cover = tags.picture.as_deref().is_some_and(|p| crate::metadata::write_cover(p, &staging).unwrap_or(false));
    let title = tags.metadata.title.clone().unwrap_or(title);

    progress(ImportStage::Decoding, 0.0);
    let audio = decode_file(&source_copy, ws.limits())?;
    check_cancel(opts.cancel)?;

    progress(ImportStage::AnalyzingTempo, 0.0);
    let analysis = tempo::analyze(&audio);
    check_cancel(opts.cancel)?;

    let (analysis, tracks) = if let Some(separator) = opts.separator {
        progress(ImportStage::Separating, 0.0);
        let stem_progress = |p: f32| progress(ImportStage::Separating, p);
        let stems = separator.separate(&SeparationJob {
            source_path: &source_copy,
            audio: &audio,
            stems_dir: &staging.join("stems"),
            format: opts.stem_format,
            scratch_dir: &scratch,
            progress: &stem_progress,
            cancel: opts.cancel,
        })?;
        check_cancel(opts.cancel)?;

        // The separated rhythm section gives far cleaner onsets than the full
        // mix (no vocals or pads smearing the transients): re-analyse on it.
        progress(ImportStage::AnalyzingTempo, 0.5);
        let analysis = rhythm_analysis(&staging, &stems, ws.limits(), tempo::TempoMode::Auto)
            .filter(|r| better_than(r, &analysis))
            .unwrap_or(analysis);
        (analysis, stems.into_iter().map(|s| TrackSettings::new(s.kind, s.relative_path)).collect())
    } else {
        (analysis, vec![whole_song(&source_file)])
    };

    progress(ImportStage::Finalizing, 0.0);
    let project = SongProject {
        schema_version: SCHEMA_VERSION,
        id: id.clone(),
        title,
        source_file,
        sample_rate: audio.sample_rate(),
        duration_secs: audio.duration_secs(),
        separator: opts.separator.map_or_else(|| NOT_SEPARATED.to_owned(), Separator::id),
        created_unix: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        analysis,
        tracks,
        metronome: MetronomeSettings::default(),
        master_gain_db: 0.0,
        song_gain_db: 0.0,
        song_muted: false,
        metadata: tags.metadata,
        has_cover,
        metadata_scanned: true,
        title_edited: false,
        folder: opts.folder.clone(),
        takes: Vec::new(),
        typed_bpm: None,
        freed_tracks: Vec::new(),
    };
    project.save(&staging)?;
    std::fs::rename(&staging, ws.song_dir(&id)?)?;
    cleanup.paths.retain(|p| p != &staging);
    drop(cleanup); // removes scratch only
    progress(ImportStage::Finalizing, 1.0);
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StereoBuffer;
    use crate::security::Limits;
    use crate::separation::spectral::SpectralSeparator;
    use crate::wav::write_stereo_wav;

    fn workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        (dir, ws)
    }

    fn song(dir: &Path, name: &str) -> PathBuf {
        let sr = 22_050;
        let samples: Vec<f32> = (0..sr * 3)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let beat = (t * 2.0).fract();
                0.3 * (std::f32::consts::TAU * 220.0 * t).sin() + if beat < 0.02 { 0.8 } else { 0.0 }
            })
            .collect();
        let path = dir.join(name);
        write_stereo_wav(&path, &StereoBuffer::from_mono(sr as u32, samples).unwrap()).unwrap();
        path
    }

    fn opts<'a>(sep: &'a SpectralSeparator, cancel: &'a AtomicBool) -> ImportOptions<'a> {
        ImportOptions {
            separator: Some(sep),
            stem_format: StemFormat::default(),
            folder: None,
            progress: &|_, _| {},
            cancel,
        }
    }

    #[test]
    fn imports_a_song_end_to_end() {
        let (dir, ws) = workspace();
        let src = song(dir.path(), "Minha Canção.wav");
        let sep = SpectralSeparator::default();
        let cancel = AtomicBool::new(false);
        let project = import_song(&ws, &src, &opts(&sep, &cancel)).unwrap();

        assert_eq!(project.title, "Minha Canção");
        assert!(project.id.starts_with("minha-cancao-"));
        assert_eq!(project.tracks.len(), 4);
        let song_dir = ws.song_dir(&project.id).unwrap();
        for t in &project.tracks {
            assert!(song_dir.join(&t.file).is_file());
        }
        assert_eq!(ws.list_songs().unwrap().len(), 1);
        assert!(src.exists(), "original must stay untouched");
        // No leftovers.
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(ws.songs_dir()).unwrap().count(), 1);
    }

    #[test]
    fn failed_or_cancelled_imports_leave_no_trace() {
        let (dir, ws) = workspace();
        let sep = SpectralSeparator::default();

        let cancel = AtomicBool::new(true);
        let src = song(dir.path(), "a.wav");
        assert!(matches!(import_song(&ws, &src, &opts(&sep, &cancel)), Err(CoreError::Cancelled)));

        let fake = dir.path().join("fake.mp3");
        std::fs::write(&fake, b"ID3\x04\x00\x00\x00\x00\x00\x00garbage-not-audio").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(import_song(&ws, &fake, &opts(&sep, &cancel)).is_err());

        let exe = dir.path().join("evil.wav");
        std::fs::write(&exe, b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00").unwrap();
        assert!(matches!(
            import_song(&ws, &exe, &opts(&sep, &cancel)),
            Err(CoreError::Rejected(RejectReason::UnrecognizedSignature))
        ));

        assert_eq!(std::fs::read_dir(ws.songs_dir()).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0);
    }

    #[test]
    fn a_streamed_song_becomes_a_file_named_after_its_content() {
        let (dir, ws) = workspace();
        let bytes = std::fs::read(song(dir.path(), "a.wav")).unwrap();

        // A phone may only give a number for a name.
        let path = copy_stream(&ws, bytes.as_slice(), "1234").unwrap();
        assert_eq!(path.file_name().unwrap(), "1234.wav");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(path.starts_with(ws.tmp_dir()));
        let sep = SpectralSeparator::default();
        import_song(&ws, &path, &opts(&sep, &AtomicBool::new(false))).unwrap();

        let path = copy_stream(&ws, bytes.as_slice(), "../../Minha Canção.WAV").unwrap();
        assert_eq!(path.file_name().unwrap(), "Minha Canção.wav");
        assert!(path.starts_with(ws.tmp_dir()));
    }

    #[test]
    fn a_picked_song_survives_the_system_deleting_its_copies() {
        let (dir, ws) = workspace();
        let inbox = dir.path().join("Inbox");
        std::fs::create_dir(&inbox).unwrap();
        let picked = song(&inbox, "Minha Canção.wav");

        let waiting = take_copy(&ws, &picked).unwrap();
        assert!(!picked.exists());
        std::fs::remove_dir_all(&inbox).unwrap();
        assert_eq!(waiting.file_name().unwrap(), "Minha Canção.wav");
        let sep = SpectralSeparator::default();
        import_song(&ws, &waiting, &opts(&sep, &AtomicBool::new(false))).unwrap();
    }

    #[test]
    fn only_regular_audio_files_are_taken() {
        let (dir, ws) = workspace();
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "text").unwrap();
        assert!(take_copy(&ws, &text).is_err());
        let folder = dir.path().join("folder.wav");
        std::fs::create_dir(&folder).unwrap();
        assert!(take_copy(&ws, &folder).is_err());
        assert!(take_copy(&ws, &dir.path().join("gone.wav")).is_err());
        assert!(text.exists() && folder.exists());
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0);
    }

    #[test]
    fn a_rejected_stream_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits { max_file_bytes: 100, ..Limits::default() };
        let ws = Workspace::open(&dir.path().join("ws"), limits).unwrap();
        assert!(matches!(
            copy_stream(&ws, b"not audio at all".as_slice(), "a.mp3"),
            Err(CoreError::Rejected(RejectReason::UnrecognizedSignature))
        ));
        let mut long = b"fLaC".to_vec();
        long.resize(101, 0);
        assert!(matches!(
            copy_stream(&ws, long.as_slice(), "a.flac"),
            Err(CoreError::Rejected(RejectReason::TooLarge))
        ));
        assert_eq!(std::fs::read_dir(ws.tmp_dir()).unwrap().count(), 0);
    }

    #[test]
    fn ids_are_unique_and_valid() {
        let ids: std::collections::HashSet<_> = (0..1000).map(|_| new_song_id("Song")).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|id| crate::security::is_valid_song_id(id)));
    }
}
