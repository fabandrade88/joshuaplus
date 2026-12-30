//! Application state shared by commands and background threads.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

#[cfg(desktop)]
use joshua_ai::cloud::LalalSeparator;
use joshua_ai::separator::{Accelerator, Footprint};
use joshua_ai::{HTDEMUCS_6S, ModelStore, NeuralSeparator};
use joshua_core::mixer::SharedState;
use joshua_core::project::SongProject;
use joshua_core::separation::spectral::SpectralSeparator;
use joshua_core::separation::{Separator, StemFormat};
use joshua_core::workspace::Workspace;
use joshua_engine::Engine;

use crate::error::{ApiError, ApiResult};
use crate::jobs::JobQueue;
use crate::settings::{SeparatorChoice, Settings};

/// The song currently open in the mixer.
#[derive(Debug)]
pub struct LoadedSong {
    pub project: SongProject,
    /// Mixer changes not yet written to disk.
    pub dirty: bool,
    /// The song's instruments were separated or deleted since it was opened:
    /// the engine still plays the old tracks, and they must not be saved
    /// over the new ones.
    pub superseded: bool,
    /// Sample rate of the engine session (frames ↔ seconds).
    pub session_rate: u32,
}

#[derive(Debug)]
pub struct AppState {
    /// Running as the phone app (see `phone`).
    pub phone: bool,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub models: ModelStore,
    pub workspace: RwLock<Option<Workspace>>,
    pub engine: Mutex<Option<Engine>>,
    pub engine_error: Mutex<Option<String>>,
    /// Transport/mixer atomics of the running engine (read by the ticker).
    pub shared: RwLock<Option<Arc<SharedState>>>,
    pub current: Mutex<Option<LoadedSong>>,
    pub jobs: JobQueue,
    /// Kept alive between imports so the model loads only once.
    neural: Mutex<Option<Arc<NeuralSeparator>>>,
    /// Serialises model downloads (import worker vs. settings button).
    model_lock: Mutex<()>,
    /// Audio inputs and MIDI e-drums.
    pub devices: crate::devices::Devices,
    /// Serialises song loads so engine and `current` always match.
    pub load_lock: Mutex<()>,
    /// Serialises changes to the user's folders.
    pub folder_lock: Mutex<()>,
    /// The take recording in progress, if any.
    pub recording: Mutex<Option<crate::recorder::ActiveRecording>>,
    /// Recording and takes in the phone app.
    pub takes: crate::takes::PhoneTakes,
    pub camera: crate::camera::Camera,
    /// The video that is made from the film of a take (phone app).
    pub film_video: crate::film_video::Making,
    /// Video clips being saved by the video studio.
    pub videos: crate::video::VideoSaves,
    /// Songs on their way from the user's folders (phone app).
    pub catalog: crate::catalog::FolderImports,
    /// Playing on with the phone locked.
    pub player: crate::phone_player::PhonePlayer,
}

/// Locks ignoring poisoning: a panicked holder never leaves our data in an
/// inconsistent state (all updates are single assignments).
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(settings_path: PathBuf, models_dir: PathBuf, jobs: JobQueue, phone: bool) -> Self {
        let settings = Settings::load(&settings_path);
        let workspace = settings
            .workspace
            .as_deref()
            .and_then(|p| Workspace::open(p, joshua_core::security::Limits::default()).ok());
        Self {
            phone,
            settings: Mutex::new(settings),
            settings_path,
            models: ModelStore::new(models_dir),
            workspace: RwLock::new(workspace),
            engine: Mutex::new(None),
            engine_error: Mutex::new(None),
            shared: RwLock::new(None),
            current: Mutex::new(None),
            jobs,
            neural: Mutex::new(None),
            model_lock: Mutex::new(()),
            devices: crate::devices::Devices::default(),
            load_lock: Mutex::new(()),
            folder_lock: Mutex::new(()),
            recording: Mutex::new(None),
            takes: crate::takes::PhoneTakes::default(),
            camera: crate::camera::Camera::default(),
            film_video: crate::film_video::Making::default(),
            videos: crate::video::VideoSaves::default(),
            catalog: crate::catalog::FolderImports::default(),
            player: crate::phone_player::PhonePlayer::default(),
        }
    }

    /// Opens the phone app's library and clears what an import left behind
    /// when the phone closed the app in the middle of it. Call before
    /// anything can import.
    pub fn open_phone_library(&self, dir: &std::path::Path) -> ApiResult<()> {
        let ws = Workspace::open(dir, joshua_core::security::Limits::default())?;
        ws.clear_unfinished_imports();
        *self.workspace.write().unwrap_or_else(PoisonError::into_inner) = Some(ws);
        Ok(())
    }

    pub fn workspace(&self) -> ApiResult<Workspace> {
        self.workspace.read().unwrap_or_else(PoisonError::into_inner).clone().ok_or_else(ApiError::no_workspace)
    }

    /// Folder for exports: the one chosen in Settings if it still exists (a
    /// real directory), otherwise `<workspace>/Exports`.
    pub fn export_dir(&self) -> ApiResult<PathBuf> {
        let custom = lock(&self.settings).export_dir.clone();
        if let Some(dir) = custom
            && std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            && let Ok(dir) = dir.canonicalize()
        {
            return Ok(dir);
        }
        Ok(self.workspace()?.exports_dir()?)
    }

    pub fn shared(&self) -> ApiResult<Arc<SharedState>> {
        self.shared.read().unwrap_or_else(PoisonError::into_inner).clone().ok_or_else(ApiError::no_audio)
    }

    pub fn save_settings(&self) -> ApiResult<()> {
        lock(&self.settings).save(&self.settings_path).map_err(|e| ApiError::new("io", e.kind().to_string()))
    }

    pub fn model_installed(&self) -> bool {
        self.models.is_installed(&HTDEMUCS_6S)
    }

    /// Downloads and verifies the studio model unless already present.
    pub fn ensure_model(&self, progress: &dyn Fn(f32), cancel: &AtomicBool) -> ApiResult<()> {
        let _guard = lock(&self.model_lock);
        self.models.install(&HTDEMUCS_6S, progress, cancel).map(|_| ()).map_err(|e| match e {
            joshua_ai::AiError::Cancelled => ApiError::new("cancelled", "cancelled"),
            other => ApiError::new("model_download", other.to_string()),
        })
    }

    /// Whether imports need the studio model first.
    pub fn needs_model(&self) -> bool {
        lock(&self.settings).separator == SeparatorChoice::Studio && !self.model_installed()
    }

    /// Phones look for the sound output with the first song instead of with
    /// the app, and open it when something plays (see `phone_player`).
    pub fn ensure_engine(&self) {
        // The phone player replaces a stream that broke.
        let running = lock(&self.engine).as_ref().is_some_and(|e| self.phone || !e.has_device_error());
        if !running {
            self.start_engine();
        }
    }

    /// Starts (or restarts) the audio engine with the configured device.
    pub fn start_engine(&self) {
        let device = lock(&self.settings).output_device.clone();
        let mut engine = lock(&self.engine);
        *engine = None; // stop the old stream first
        let start = if self.phone { Engine::start_resting } else { Engine::start };
        let result = start(device.as_deref()).or_else(|e| {
            log::warn!("output device unavailable ({e}), falling back to default");
            start(None)
        });
        match result {
            Ok(e) => {
                log::info!("audio: {:?}", e.info());
                // The song that is practised goes on as before.
                if let Ok(before) = self.shared() {
                    e.shared().set_speed(before.speed());
                    e.shared().set_key(before.key());
                }
                *self.shared.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(e.shared()));
                *lock(&self.engine_error) = None;
                *engine = Some(e);
            }
            Err(e) => {
                log::error!("audio engine failed: {e}");
                *self.shared.write().unwrap_or_else(PoisonError::into_inner) = None;
                *lock(&self.engine_error) = Some(e.to_string());
            }
        }
    }

    /// How new instruments are stored. A phone has no choice to make: FLAC.
    pub fn stem_format(&self) -> StemFormat {
        if self.phone { StemFormat::Flac } else { lock(&self.settings).stem_format }
    }

    /// The separator chosen in the settings. The studio engine requires the
    /// model to be installed (the import worker downloads it first).
    pub fn separator(&self) -> ApiResult<Arc<dyn Separator>> {
        let choice = lock(&self.settings).separator;
        match choice {
            SeparatorChoice::Quick => Ok(Arc::new(SpectralSeparator::default())),
            #[cfg(mobile)]
            SeparatorChoice::Cloud => Err(ApiError::new("cloud", "not on a phone")),
            #[cfg(desktop)]
            SeparatorChoice::Cloud => {
                let key = lock(&self.settings).cloud_key.clone();
                let key = key.ok_or_else(|| ApiError::new("cloud_key_missing", "no cloud API key"))?;
                Ok(Arc::new(LalalSeparator::new(&key).map_err(|e| ApiError::new("cloud", e.to_string()))?))
            }
            SeparatorChoice::Studio => {
                if !self.model_installed() {
                    return Err(ApiError::new("model_missing", "studio engine not installed"));
                }
                let mut cached = lock(&self.neural);
                let sep = cached
                    .get_or_insert_with(|| {
                        let footprint = if self.phone { Footprint::Small } else { Footprint::Fast };
                        Arc::new(
                            NeuralSeparator::new(self.models.path(&HTDEMUCS_6S), Accelerator::Auto)
                                .with_footprint(footprint),
                        )
                    })
                    .clone();
                Ok(sep)
            }
        }
    }

    /// Frees the studio engine's memory; the next import loads it again.
    pub fn release_separator(&self) {
        *lock(&self.neural) = None;
    }
}
