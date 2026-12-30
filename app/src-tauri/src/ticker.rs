//! ~30 Hz transport/meter updates for the UI, plus mixer autosave.

use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use joshua_core::mixer::MAX_TRACKS;
use joshua_core::workspace::Workspace;

use crate::state::{AppState, LoadedSong, lock};

const TICK: Duration = Duration::from_millis(33);
const AUTOSAVE_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportTick {
    pub position_secs: f64,
    /// 1 is the song's own speed. Another one, or another key in semitones,
    /// is for practising (see `practice`).
    pub speed: f32,
    pub key: i32,
    pub playing: bool,
    pub counting_in: bool,
    pub meters: Vec<f32>,
    pub master: [f32; 2],
    pub song_meter: f32,
    /// The song just played to its end (drives playlist advance).
    pub ended: bool,
    pub device_error: bool,
    /// Takes are being recorded.
    pub recording: bool,
}

pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("joshua-ticker".into()).spawn(move || {
        let mut last_save = Instant::now();
        let mut underruns = 0;
        loop {
            std::thread::sleep(TICK);
            let state = app.state::<AppState>();
            tick(&app, &state);
            if last_save.elapsed() >= AUTOSAVE_EVERY {
                last_save = Instant::now();
                flush_dirty(&state);
                note_underruns(&state, &mut underruns);
            }
        }
    });
    if let Err(e) = spawned {
        log::error!("could not start ticker: {e}");
    }
}

fn tick(app: &AppHandle, state: &AppState) {
    let ended = state.shared().is_ok_and(|s| s.take_ended());
    if ended {
        state.player.ended();
    }
    if state.phone
        && let Some(engine) = lock(&state.engine).as_mut()
    {
        engine.collect_garbage();
    }
    // Events would pile up for an interface that sleeps.
    if crate::native::in_background() {
        return;
    }
    if crate::microphone::is_sound_check(state) {
        let _ = app.emit("channel-levels", crate::devices::take_channel_levels(state));
    }
    let levels = crate::devices::take_input_levels(state);
    if !levels.is_empty() {
        let _ = app.emit("input-levels", levels);
    }
    let Ok(shared) = state.shared() else { return };
    let (rate, tracks) = match lock(&state.current).as_ref() {
        Some(song) => (song.session_rate, (song.project.tracks.len() + song.project.takes.len()).min(MAX_TRACKS)),
        None => return,
    };
    // A phone reports every change of route here, and plays on.
    let device_error =
        !state.phone && lock(&state.engine).as_ref().is_some_and(joshua_engine::Engine::has_device_error);
    let payload = TransportTick {
        position_secs: shared.position() as f64 / f64::from(rate.max(1)),
        speed: shared.speed(),
        key: shared.key(),
        playing: shared.is_playing(),
        counting_in: shared.counting_in(),
        meters: shared.channels[..tracks].iter().map(|c| c.meter.take()).collect(),
        master: [shared.master_meter[0].take(), shared.master_meter[1].take()],
        song_meter: shared.song_bus.meter.take(),
        ended,
        device_error,
        recording: crate::recorder::is_recording(state),
    };
    let _ = app.emit("transport", payload);
}

/// Says in the log when the song had to wait for the disk since the last
/// look (`seen`). The count starts again with the audio engine.
fn note_underruns(state: &AppState, seen: &mut u64) {
    let count = state.shared().map_or(0, |shared| shared.underruns());
    if count > *seen {
        log::warn!("the disk was late {} times: the song waited", count - *seen);
    }
    *seen = count;
}

/// Writes pending mixer changes of the current song to disk.
pub fn flush_dirty(state: &AppState) {
    let Ok(ws) = state.workspace() else { return };
    let mut current = lock(&state.current);
    if let Some(song) = current.as_mut().filter(|s| s.dirty) {
        match save(&ws, song) {
            Ok(()) => song.dirty = false,
            Err(e) => log::warn!("autosave failed: {e}"),
        }
    }
}

/// Writes the open song to disk. Of a superseded one, only what does not
/// belong to its old tracks.
pub fn save(ws: &Workspace, song: &LoadedSong) -> joshua_core::Result<()> {
    if !song.superseded {
        return ws.save_project(&song.project);
    }
    let mut project = ws.load_project(&song.project.id)?;
    project.metronome = song.project.metronome.clone();
    project.master_gain_db = song.project.master_gain_db;
    project.song_gain_db = song.project.song_gain_db;
    project.song_muted = song.project.song_muted;
    ws.save_project(&project)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use joshua_core::StereoBuffer;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::security::Limits;
    use joshua_core::separation::StemFormat;
    use joshua_core::separation::spectral::SpectralSeparator;
    use joshua_core::stems::separate_song;
    use joshua_core::wav::write_stereo_wav;

    use super::*;

    #[test]
    fn an_open_song_does_not_lose_instruments_that_arrived_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let path = dir.path().join("song.wav");
        let tone = (0..22_050 * 3).map(|i| (i as f32 * 0.06).sin() * 0.4).collect();
        write_stereo_wav(&path, &StereoBuffer::from_mono(22_050, tone).unwrap()).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &cancel,
        };
        let project = import_song(&ws, &path, &opts).unwrap();
        let mut open = LoadedSong { project, dirty: true, superseded: false, session_rate: 22_050 };

        let sep = SpectralSeparator::default();
        let stems = separate_song(&ws, &open.project.id, &sep, StemFormat::Flac, &|_, _| {}, &cancel).unwrap();
        let separated = stems.publish(&ws).unwrap();
        open.superseded = true;
        open.project.metronome.gain_db = -11.0;
        open.project.master_gain_db = -2.0;
        save(&ws, &open).unwrap();

        let saved = ws.load_project(&open.project.id).unwrap();
        assert!(saved.is_separated());
        assert_eq!(saved.tracks, separated.tracks);
        assert_eq!((saved.metronome.gain_db, saved.master_gain_db), (-11.0, -2.0));
    }
}
