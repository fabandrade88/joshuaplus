//! Background queues. Imports are CPU-heavy, so they run one at a time on a
//! dedicated worker thread and report progress through events. The phone app
//! adds songs without separating them, which takes a second; separating the
//! ones the user asks for has a queue of its own, so it holds nothing back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use joshua_core::CoreError;
use joshua_core::import::{ImportOptions, ImportStage, PICKED_PREFIX, import_song};
use joshua_core::project::{NOT_SEPARATED, SongProject};
use joshua_core::stems::{SeparatedStems, separate_song};
use joshua_core::workspace::Workspace;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{ApiError, ApiResult};
use crate::limits::Limits;
use crate::state::{AppState, lock};

/// Most files accepted by a single drop.
pub const MAX_FILES_PER_REQUEST: usize = 100;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// A file becomes a song of the library.
    Import,
    /// The same for a song the user tapped in one of their folders (see
    /// `catalog`), which shows on that song and not as a job.
    FolderImport,
    /// The instruments of a song of the library are separated.
    Separation,
}

/// Event payload of `job-update`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobUpdate {
    pub id: u64,
    pub kind: JobKind,
    /// The imported file, or the title of the song being separated.
    pub file_name: String,
    pub status: JobStatus,
    pub stage: Option<ImportStage>,
    pub progress: f32,
    pub error: Option<ApiError>,
    /// The song being separated; for an import, known once it is done.
    pub song_id: Option<String>,
    pub folder: Option<String>,
    /// What the job cost, once it is done.
    pub report: Option<JobReport>,
}

impl JobUpdate {
    fn queued(id: u64, kind: JobKind, name: &str) -> Self {
        Self {
            id,
            kind,
            file_name: name.to_owned(),
            status: JobStatus::Queued,
            stage: None,
            progress: 0.0,
            error: None,
            song_id: None,
            folder: None,
            report: None,
        }
    }
}

/// Time and memory one job took.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobReport {
    pub song_secs: f64,
    pub separating_secs: f64,
    pub total_secs: f64,
    /// Most memory the app has held since it started (not known on Windows).
    pub peak_memory_mb: Option<u64>,
}

/// Where a queued file comes from, which decides what happens to it after
/// the import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The user's own file: never touched.
    Chosen,
    /// Dropped in the inbox: archived there.
    Inbox,
    /// A temporary copy of ours or of the system's file picker: removed.
    Copy,
    /// A temporary copy of a song in one of the user's folders: removed.
    Folder,
}

impl Origin {
    fn kind(self) -> JobKind {
        if self == Self::Folder { JobKind::FolderImport } else { JobKind::Import }
    }
}

#[derive(Debug)]
struct Job {
    id: u64,
    path: PathBuf,
    folder: Option<String>,
    origin: Origin,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug)]
struct Separation {
    id: u64,
    song_id: String,
    title: String,
    cancel: Arc<AtomicBool>,
}

impl Separation {
    fn update(&self) -> JobUpdate {
        JobUpdate {
            song_id: Some(self.song_id.clone()),
            ..JobUpdate::queued(self.id, JobKind::Separation, &self.title)
        }
    }
}

/// A song in the separation queue.
#[derive(Debug, Clone)]
struct Queued {
    job: u64,
    update: JobUpdate,
    started: bool,
}

/// Jobs waiting for the worker that takes the receiver.
#[derive(Debug)]
struct Lane<T> {
    tx: Mutex<Sender<T>>,
    rx: Mutex<Option<Receiver<T>>>,
}

impl<T> Default for Lane<T> {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { tx: Mutex::new(tx), rx: Mutex::new(Some(rx)) }
    }
}

#[derive(Debug, Default)]
pub struct JobQueue {
    imports: Lane<Job>,
    separations: Lane<Separation>,
    cancels: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    pending: Mutex<HashSet<PathBuf>>,
    /// Songs waiting to be separated or being separated.
    separating: Mutex<HashMap<String, Queued>>,
    last_id: AtomicU64,
}

fn file_name(path: &Path) -> String {
    joshua_core::security::sanitize_title(&path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())
}

fn emit(app: &AppHandle, update: &JobUpdate) {
    let _ = app.emit("job-update", update);
}

impl JobQueue {
    fn new_job(&self) -> (u64, Arc<AtomicBool>) {
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.cancels).insert(id, Arc::clone(&cancel));
        (id, cancel)
    }

    /// Queues a file; returns `None` if it is already queued.
    pub fn enqueue(&self, app: &AppHandle, path: PathBuf, folder: Option<String>, origin: Origin) -> Option<u64> {
        if !lock(&self.pending).insert(path.clone()) {
            return None;
        }
        let (id, cancel) = self.new_job();
        let update = JobUpdate { folder: folder.clone(), ..JobUpdate::queued(id, origin.kind(), &file_name(&path)) };
        if lock(&self.imports.tx).send(Job { id, path: path.clone(), folder, origin, cancel }).is_err() {
            lock(&self.pending).remove(&path);
            return None;
        }
        emit(app, &update);
        Some(id)
    }

    /// Reports a song that could not even be queued.
    #[cfg(mobile)]
    pub fn refuse(&self, app: &AppHandle, name: &str, error: ApiError) {
        let (id, _) = self.new_job();
        lock(&self.cancels).remove(&id);
        let name = joshua_core::security::sanitize_title(name);
        let queued = JobUpdate::queued(id, JobKind::Import, &name);
        emit(app, &JobUpdate { status: JobStatus::Failed, error: Some(error), ..queued });
    }

    /// Queues the separation of a song, unless it is queued already.
    pub fn enqueue_separation(
        &self,
        app: &AppHandle,
        ws: &Workspace,
        song: &SongProject,
        limits: Limits,
    ) -> ApiResult<()> {
        // Held to the end: two requests at once must not both be the last one
        // that fits, and no separation finishes between the two counts.
        let mut separating = lock(&self.separating);
        if separating.contains_key(&song.id) {
            return Ok(());
        }
        let mut others: HashSet<String> = separating.keys().cloned().collect();
        others.extend(ws.list_songs()?.into_iter().filter(|s| s.separator != NOT_SEPARATED).map(|s| s.id));
        limits.allow_separation(&song.id, &others)?;
        let (id, cancel) = self.new_job();
        let job = Separation { id, song_id: song.id.clone(), title: song.title.clone(), cancel };
        let update = job.update();
        emit(app, &update);
        lock(&self.separations.tx).send(job).map_err(|_| ApiError::new("internal", "separation is not running"))?;
        separating.insert(song.id.clone(), Queued { job: id, update, started: false });
        Ok(())
    }

    /// Cancels the separation of a song, if there is one.
    pub fn cancel_separation(&self, app: &AppHandle, song_id: &str) {
        let id = lock(&self.separating).get(song_id).map(|q| q.job);
        if let Some(id) = id {
            self.cancel(app, id);
        }
    }

    /// Marks a song's job as started; `false` if it was cancelled while it
    /// waited.
    fn start_separation(&self, job: &Separation) -> bool {
        lock(&self.separating).get_mut(&job.song_id).filter(|q| q.job == job.id).is_some_and(|q| {
            q.started = true;
            true
        })
    }

    /// Forgets a finished job; `true` if no other song is waiting.
    fn finish_separation(&self, job: &Separation) -> bool {
        lock(&self.cancels).remove(&job.id);
        let mut separating = lock(&self.separating);
        if separating.get(&job.song_id).is_some_and(|q| q.job == job.id) {
            separating.remove(&job.song_id);
        }
        separating.is_empty()
    }

    pub fn is_pending(&self, path: &Path) -> bool {
        lock(&self.pending).contains(path)
    }

    /// Requests cancellation; returns whether the job existed. A song still
    /// waiting to be separated leaves the queue at once: its turn may be
    /// minutes away.
    pub fn cancel(&self, app: &AppHandle, id: u64) -> bool {
        let waiting = {
            let mut separating = lock(&self.separating);
            let song = separating.iter().find(|(_, q)| q.job == id && !q.started).map(|(song, _)| song.clone());
            song.and_then(|song| separating.remove(&song))
        };
        if let Some(q) = waiting {
            emit(app, &JobUpdate { status: JobStatus::Cancelled, ..q.update });
        }
        lock(&self.cancels).get(&id).is_some_and(|c| {
            c.store(true, Ordering::Relaxed);
            true
        })
    }

    /// Spawns the import worker thread (once).
    pub fn start_worker(&self, app: AppHandle) {
        let Some(rx) = lock(&self.imports.rx).take() else { return };
        spawn("joshua-import", move || {
            for job in rx {
                run_job(&app, &job);
                if matches!(job.origin, Origin::Copy | Origin::Folder) {
                    remove_copy(&job.path);
                }
                let state = app.state::<AppState>();
                lock(&state.jobs.cancels).remove(&job.id);
                lock(&state.jobs.pending).remove(&job.path);
            }
        });
    }

    /// Spawns the worker thread that separates songs of the library (once).
    pub fn start_separation_worker(&self, app: AppHandle) {
        let Some(rx) = lock(&self.separations.rx).take() else { return };
        spawn("joshua-separation", move || {
            for job in rx {
                let state = app.state::<AppState>();
                if state.jobs.start_separation(&job) {
                    run_separation(&app, &job);
                }
                // A phone needs that memory to play the song.
                if state.jobs.finish_separation(&job) {
                    state.release_separator();
                }
            }
        });
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        log::error!("could not start {name}: {e}");
    }
}

/// Removes a temporary copy, and the folder made for it if it had one.
fn remove_copy(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        log::warn!("could not remove a temporary copy: {}", e.kind());
    }
    if let Some(dir) = path.parent()
        && dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PICKED_PREFIX))
    {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Most memory this process has held since it started, in MB.
#[cfg(unix)]
fn peak_memory_mb() -> Option<u64> {
    use nix::sys::resource::{UsageWho, getrusage};
    let peak = u64::try_from(getrusage(UsageWho::RUSAGE_SELF).ok()?.max_rss()).ok()?;
    // Apple's systems count bytes, the others kilobytes.
    Some(if cfg!(target_vendor = "apple") { peak / 1_000_000 } else { peak / 1_000 })
}

#[cfg(not(unix))]
fn peak_memory_mb() -> Option<u64> {
    None
}

/// Reports the progress of one running job, and how it ended.
struct Reporter<'a> {
    app: &'a AppHandle,
    /// The job as it is while it runs.
    base: JobUpdate,
    started: Instant,
    last: Mutex<(Instant, ImportStage)>,
    /// When the separation started, and how long it took.
    separating: Mutex<(Option<Instant>, Duration)>,
}

impl<'a> Reporter<'a> {
    fn new(app: &'a AppHandle, queued: JobUpdate) -> Self {
        let base = JobUpdate { status: JobStatus::Running, stage: Some(ImportStage::Validating), ..queued };
        let now = Instant::now();
        Self {
            app,
            base,
            started: now,
            last: Mutex::new((now, ImportStage::Validating)),
            separating: Mutex::new((None, Duration::ZERO)),
        }
    }

    fn running(&self) {
        emit(self.app, &self.base);
    }

    fn progress(&self, stage: ImportStage, p: f32) {
        {
            let mut s = lock(&self.separating);
            match (stage, s.0) {
                (ImportStage::Separating, None) => s.0 = Some(Instant::now()),
                (ImportStage::Separating, Some(start)) => s.1 = start.elapsed(),
                _ => {}
            }
        }
        let mut last = lock(&self.last);
        if last.1 != stage || last.0.elapsed() >= PROGRESS_INTERVAL {
            *last = (Instant::now(), stage);
            emit(self.app, &JobUpdate { stage: Some(stage), progress: p.clamp(0.0, 1.0), ..self.base.clone() });
        }
    }

    fn failed(&self, error: ApiError) {
        let status = if error.code == "cancelled" { JobStatus::Cancelled } else { JobStatus::Failed };
        if status == JobStatus::Failed {
            log::warn!("{:?} failed: {}", self.base.kind, error.message);
        }
        emit(self.app, &JobUpdate { status, error: Some(error), ..self.base.clone() });
    }

    fn done(&self, song: &SongProject) {
        let report = JobReport {
            song_secs: song.duration_secs,
            separating_secs: lock(&self.separating).1.as_secs_f64(),
            total_secs: self.started.elapsed().as_secs_f64(),
            peak_memory_mb: peak_memory_mb(),
        };
        log::info!("{:?} finished: {report:?}", self.base.kind);
        emit(
            self.app,
            &JobUpdate {
                status: JobStatus::Done,
                stage: Some(ImportStage::Finalizing),
                progress: 1.0,
                song_id: Some(song.id.clone()),
                report: Some(report),
                ..self.base.clone()
            },
        );
        let _ = self.app.emit("library-changed", ());
    }
}

fn run_job(app: &AppHandle, job: &Job) {
    let queued = JobUpdate::queued(job.id, job.origin.kind(), &file_name(&job.path));
    let reporter = Reporter::new(app, JobUpdate { folder: job.folder.clone(), ..queued });
    let result = import(app, job, &reporter);
    crate::catalog::import_finished(&app.state::<AppState>(), &job.path, result.as_ref());
    match result {
        Ok(song) => {
            reporter.done(&song);
            #[cfg(desktop)]
            crate::lyrics_lookup::wake();
        }
        Err(e) => reporter.failed(e),
    }
}

fn import(app: &AppHandle, job: &Job, reporter: &Reporter<'_>) -> Result<SongProject, ApiError> {
    let state = app.state::<AppState>();
    if job.cancel.load(Ordering::Relaxed) {
        return Err(CoreError::Cancelled.into());
    }
    let ws = state.workspace()?;
    let progress = |stage: ImportStage, p: f32| reporter.progress(stage, p);
    // A phone adds the song and separates it when the user asks.
    let separator = if state.phone {
        None
    } else {
        // First studio import: fetch the engine model (once, verified).
        if state.needs_model() {
            progress(ImportStage::DownloadingModel, 0.0);
            state.ensure_model(&|p| progress(ImportStage::DownloadingModel, p), &job.cancel)?;
        }
        Some(state.separator()?)
    };
    reporter.running();

    let opts = ImportOptions {
        separator: separator.as_deref(),
        stem_format: state.stem_format(),
        folder: job.folder.clone(),
        progress: &progress,
        cancel: &job.cancel,
    };
    let result = import_song(&ws, &job.path, &opts);
    if job.origin == Origin::Inbox
        && let Err(e) = ws.archive_inbox_file(&job.path, result.is_ok())
    {
        log::warn!("could not archive inbox file: {e}");
    }
    Ok(result?)
}

fn run_separation(app: &AppHandle, job: &Separation) {
    let state = app.state::<AppState>();
    let reporter = Reporter::new(app, job.update());
    let separate = || -> Result<SongProject, ApiError> {
        let ws = state.workspace()?;
        // The engine is only downloaded when the user agrees (App Review
        // Guideline 4.2.3): without it this fails with `model_missing`.
        let separator = state.separator()?;
        reporter.running();
        let progress = |stage: ImportStage, p: f32| {
            wait_until_seen(&job.cancel);
            reporter.progress(stage, p);
        };
        let stems = separate_song(&ws, &job.song_id, separator.as_ref(), state.stem_format(), &progress, &job.cancel)?;
        publish(&state, &ws, stems)
    };
    match separate() {
        Ok(song) => reporter.done(&song),
        // The song was deleted meanwhile, or the user changed their mind.
        Err(_) if job.cancel.load(Ordering::Relaxed) => reporter.failed(CoreError::Cancelled.into()),
        Err(e) => reporter.failed(e),
    }
}

/// A phone that plays a song while it is locked keeps the app running, but
/// only for the song: iOS closes apps that work this hard in the background,
/// and the music would stop with it.
fn wait_until_seen(cancel: &AtomicBool) {
    while crate::native::in_background() && !cancel.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Puts new instruments into a song that may be open: what the user changed
/// is saved first, and the engine keeps playing the old tracks until the
/// song is opened again.
fn publish(state: &AppState, ws: &Workspace, stems: SeparatedStems) -> Result<SongProject, ApiError> {
    let _loading = lock(&state.load_lock);
    crate::ticker::flush_dirty(state);
    let mut current = lock(&state.current);
    let song = stems.publish(ws)?;
    if let Some(open) = current.as_mut().filter(|s| s.project.id == song.id) {
        open.superseded = true;
    }
    Ok(song)
}
