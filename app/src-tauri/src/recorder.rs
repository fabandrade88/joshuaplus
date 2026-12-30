//! Recording takes: every armed input is captured to its own file while the
//! song plays, then aligned to the song (latency + clock drift) and added to
//! the project as a take track.
//!
//! Capture never touches the audio threads: input callbacks push into
//! wait-free rings, and one writer thread per input drains them to a raw
//! 24-bit WAV in the workspace's private temp folder. The phone app writes
//! to a [`Capture`] instead, which survives the app being closed, and keeps
//! earlier takes (see `takes`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use joshua_core::audio::StereoBuffer;
use joshua_core::capture::{Capture, CaptureInfo, MarkerWriter};
use joshua_core::decode::decode_file;
use joshua_core::mixer::MAX_TRACKS;
use joshua_core::project::{MAX_TAKES, TakeSettings};
use joshua_core::recording::{AlignedTake, Marker, center_one_sided, fit_alignment, render_take};
use joshua_core::saturation::{self, Saturation};
use joshua_core::security::random_suffix;
use joshua_core::takes::next_take_number;
use joshua_core::wav::StereoWavWriter;
use joshua_engine::input::{InputControls, RecordRx};
use tauri::AppHandle;

use crate::error::{ApiError, ApiResult};
use crate::native;
use crate::state::{AppState, lock};

/// Longest take (safety net against a recording left running).
const MAX_TAKE_SECS: u64 = 60 * 60;
/// Writer wake-up interval (rings hold ~2.7 s).
const DRAIN_EVERY: Duration = Duration::from_millis(20);
/// At most this fraction of a second is lost when the phone closes the app.
const CHECKPOINTS_PER_SEC: u64 = 2;

/// A recording in progress.
#[derive(Debug)]
pub struct ActiveRecording {
    pub song_id: String,
    /// Song position (session frames) when recording started.
    pub start_pos: i64,
    inputs: Vec<ActiveInput>,
}

#[derive(Debug)]
struct ActiveInput {
    name: String,
    rate: u32,
    controls: Arc<InputControls>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Result<RawTake, String>>,
    /// Where the phone app's recording is kept.
    capture: Option<Capture>,
    /// [`note_latency`] is done.
    latency_noted: bool,
}

/// What a writer thread captured.
#[derive(Debug)]
struct RawTake {
    path: PathBuf,
    frames: u64,
    markers: Vec<Marker>,
}

/// Drains one input's rings to `path` until `stop` (then drains the rest).
/// With a `marker_file`, what arrived is readable on disk at any moment and
/// stays there whatever happens.
fn write_raw(
    rx: &Mutex<RecordRx>,
    path: PathBuf,
    rate: u32,
    stop: &AtomicBool,
    mut marker_file: Option<MarkerWriter>,
) -> Result<RawTake, String> {
    let mut writer = StereoWavWriter::create(&path, rate).map_err(|e| e.to_string())?;
    match drain(&mut lock(rx), &mut writer, rate, stop, marker_file.as_mut()) {
        Ok((frames, markers)) => {
            let path = writer.finish().map_err(|e| e.to_string())?;
            Ok(RawTake { path, frames, markers })
        }
        Err(e) => {
            if marker_file.is_some() {
                writer.leave();
            }
            Err(e.to_string())
        }
    }
}

fn drain(
    rx: &mut RecordRx,
    writer: &mut StereoWavWriter,
    rate: u32,
    stop: &AtomicBool,
    mut marker_file: Option<&mut MarkerWriter>,
) -> joshua_core::Result<(u64, Vec<Marker>)> {
    let mut markers = Vec::new();
    let mut frames = 0u64;
    let (mut safe_frames, mut safe_markers) = (0u64, 0);
    let (mut l, mut r) = (Vec::with_capacity(8_192), Vec::with_capacity(8_192));
    let max_frames = MAX_TAKE_SECS * u64::from(rate);
    loop {
        let stopping = stop.load(Ordering::Acquire);
        // Markers first: a marker is pushed after its samples, so every
        // marker read here describes samples that are already in the ring.
        while let Ok(m) = rx.markers.pop() {
            markers.push(m);
        }
        let n = rx.samples.slots() & !1;
        if n > 0
            && let Ok(chunk) = rx.samples.read_chunk(n)
        {
            l.clear();
            r.clear();
            let (a, b) = chunk.as_slices();
            let mut samples = a.iter().chain(b);
            while let (Some(left), Some(right)) = (samples.next(), samples.next()) {
                l.push(*left);
                r.push(*right);
            }
            chunk.commit_all();
            if frames < max_frames {
                writer.write(&l, &r)?;
                frames += l.len() as u64;
            }
        }
        if let Some(file) = marker_file.as_mut()
            && (stopping || frames - safe_frames >= u64::from(rate) / CHECKPOINTS_PER_SEC)
        {
            file.write(&markers[safe_markers..])?;
            writer.checkpoint()?;
            (safe_frames, safe_markers) = (frames, markers.len());
        }
        if stopping {
            return Ok((frames, markers));
        }
        std::thread::sleep(DRAIN_EVERY);
    }
}

/// Arms capture on every armed input and starts playback (with count-in).
/// A video recording may run without armed inputs (camera + song only).
/// Returns where the music starts after the count-in (frames, session rate).
pub fn start(state: &AppState, allow_no_inputs: bool) -> ApiResult<i64> {
    let start_pos = arm(state, allow_no_inputs)?;
    crate::commands::start_playback(state)?;
    Ok(start_pos)
}

/// The first half of [`start`]: the inputs are being recorded, and the song
/// does not play yet.
pub fn arm(state: &AppState, allow_no_inputs: bool) -> ApiResult<i64> {
    let ws = state.workspace()?;
    let shared = state.shared()?;
    let mut active = lock(&state.recording);
    if active.is_some() {
        return Err(ApiError::new("recording", "already recording"));
    }
    let (song_id, take_names, stems) = lock(&state.current)
        .as_ref()
        .map(|s| {
            let names: Vec<String> = s.project.takes.iter().map(|t| t.name.clone()).collect();
            (s.project.id.clone(), names, s.project.tracks.len())
        })
        .ok_or_else(ApiError::no_song)?;
    let existing_takes = take_names.len();

    let inputs = lock(&state.devices.inputs);
    let armed: Vec<_> = inputs
        .iter()
        .filter(|i| i.config.armed)
        .filter_map(|i| i.stream.as_ref().and_then(|s| s.recorder.clone().map(|rx| (i, s, rx))))
        .collect();
    if armed.is_empty() && !allow_no_inputs {
        return Err(ApiError::new("no_armed_input", "arm at least one input to record"));
    }
    // Replaced takes are silenced while recording (the song reload afterwards
    // restores the mix) and do not count against the limit.
    let armed_names: Vec<&str> = armed.iter().map(|(i, _, _)| i.config.name.as_str()).collect();
    let replaced = replaced_takes(state.phone, &take_names, &armed_names);
    let kept = existing_takes - replaced.len();
    if kept + armed.len() > MAX_TAKES || stems + kept + armed.len() > MAX_TRACKS {
        return Err(ApiError::new("too_many_takes", "delete some takes first"));
    }
    for j in &replaced {
        if let Some(ch) = shared.channels.get(stems + j).filter(|_| stems + j < MAX_TRACKS) {
            ch.set_mute(true);
        }
    }

    let mut started = Vec::with_capacity(armed.len());
    for (input, stream, rx) in armed {
        // Stale data from an earlier take (should be empty).
        {
            let mut rx = lock(&rx);
            while rx.samples.pop().is_ok() {}
            while rx.markers.pop().is_ok() {}
        }
        stream.controls.overflowed.store(false, Ordering::Relaxed);
        let rate = stream.info.sample_rate;
        let capture = if state.phone { Some(create_capture(state, &song_id, rate)?) } else { None };
        let marker_file = capture.as_ref().map(Capture::marker_writer).transpose()?;
        let scratch = || ws.tmp_dir().join(format!("rec-{}.wav", random_suffix()));
        let path = capture.as_ref().map_or_else(scratch, Capture::audio_path);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("joshua-take-writer".into())
            .spawn(move || write_raw(&rx, path, rate, &stop_t, marker_file))
            .map_err(|e| ApiError::new("recording", e.to_string()))?;
        stream.controls.set_recording(true);
        started.push(ActiveInput {
            name: input.config.name.clone(),
            rate,
            controls: Arc::clone(&stream.controls),
            stop,
            thread,
            capture,
            latency_noted: false,
        });
    }
    drop(inputs);
    // Takes are lined up with the song as it is (see `practice`).
    crate::practice::play_as_it_is(&shared);
    let start_pos = shared.position();
    *active = Some(ActiveRecording { song_id, start_pos, inputs: started });
    Ok(start_pos)
}

/// Indices of the takes a new recording replaces: those of the same inputs,
/// which are deleted. On a phone it is all that are heard, and they stay in
/// the song's history.
fn replaced_takes(phone: bool, take_names: &[String], armed: &[&str]) -> Vec<usize> {
    let is_replaced = |name: &str| phone || armed.iter().any(|input| take_name(input) == name);
    (0..take_names.len()).filter(|i| is_replaced(&take_names[*i])).collect()
}

/// Makes the folder of a phone recording. The latency is not known yet: see
/// [`note_latency`].
fn create_capture(state: &AppState, song_id: &str, input_rate: u32) -> ApiResult<Capture> {
    let song_rate = lock(&state.current).as_ref().map(|s| s.session_rate).ok_or_else(ApiError::no_song)?;
    let created_unix = unix_now();
    let info = CaptureInfo { song_id: song_id.to_owned(), created_unix, input_rate, song_rate, latency_frames: 0.0 };
    Ok(Capture::create(&state.workspace()?, &info)?)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether a recording is running.
pub fn is_recording(state: &AppState) -> bool {
    lock(&state.recording).is_some()
}

/// How the phone app's recording is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Frames the microphone delivered since it was opened.
    pub frames: u64,
    /// Nothing more is written (the disk is full).
    pub writer_gone: bool,
    /// The system changed the microphone since the last look.
    pub device_changed: bool,
}

/// Progress of the recording kept in `capture`, unless it is over.
pub fn progress(state: &AppState, capture: &str) -> Option<Progress> {
    let recording = lock(&state.recording);
    let input = recording.as_ref()?.inputs.iter().find(|i| i.is_kept_in(capture))?;
    Some(Progress {
        frames: input.controls.frames(),
        writer_gone: input.thread.is_finished(),
        device_changed: input.controls.take_device_changed(),
    })
}

/// Writes the latency down with the phone app's recording, so that it can be
/// aligned even if the app is closed. The devices report it once the sound
/// flows. Changes after that belong to another device and are not followed.
pub fn note_latency(app: &AppHandle, state: &AppState) {
    let Some((song_rate, output)) = engine_clock(state) else { return };
    for input in lock(&state.recording).iter_mut().flat_map(|r| &mut r.inputs) {
        if input.latency_noted {
            continue;
        }
        let Some(capture) = &input.capture else { continue };
        let Ok(info) = capture.info() else { continue };
        let latency_frames = match native::sound_delay(app) {
            // The markers say what left the phone while each block came in:
            // only the devices themselves are missing.
            Some(delay) => {
                log::info!("recording with {delay:?}: {:.1} ms", delay.total() * 1000.0);
                delay.total() * f64::from(song_rate)
            }
            None => output + input_latency(&input.controls, song_rate),
        };
        // An iPhone answers 0 until it knows better; on Android it is the answer.
        input.latency_noted = latency_frames != 0.0 || cfg!(target_os = "android");
        if let Err(e) = capture.set_info(&CaptureInfo { latency_frames, ..info }) {
            log::warn!("could not note the latency of the recording: {e}");
        }
    }
}

/// For the log, while the song still plays: how far what is rendered was
/// ahead of what left the phone.
pub fn log_lead(state: &AppState) {
    let Some((song_rate, _)) = engine_clock(state) else { return };
    for input in lock(&state.recording).iter().flat_map(|r| &r.inputs) {
        let ahead = input.controls.playhead_ahead() as f64 * 1000.0 / f64::from(song_rate);
        log::info!("song at {song_rate} Hz, input at {} Hz, playhead {ahead:.1} ms ahead", input.rate);
    }
}

/// Sample rate the song plays at and output latency in its frames.
pub fn engine_clock(state: &AppState) -> Option<(u32, f64)> {
    lock(&state.engine).as_ref().map(|e| (e.info().sample_rate, e.output_latency_frames()))
}

fn input_latency(controls: &InputControls, song_rate: u32) -> f64 {
    controls.latency_us.load(Ordering::Relaxed) as f64 * f64::from(song_rate) / 1e6
}

/// A phone recording that is over and on disk, not saved as a take yet.
#[derive(Debug)]
pub struct EndedCapture {
    pub song_id: String,
    /// Song position (session frames) when recording started.
    pub start_pos: i64,
    pub capture: Capture,
    pub overflowed: bool,
}

/// The id of the phone recording in progress.
pub fn active_capture(state: &AppState) -> Option<String> {
    let recording = lock(&state.recording);
    recording.as_ref()?.inputs.iter().find_map(|i| i.capture.as_ref()).map(|c| c.id().to_owned())
}

/// Ends the recording kept in `capture` and the playback, and waits until
/// everything that arrived is on disk. `None` if it is over already.
pub fn stop_capture(state: &AppState, capture: &str) -> Option<EndedCapture> {
    let rec = lock(&state.recording).take_if(|r| r.inputs.iter().any(|i| i.is_kept_in(capture)))?;
    end_playback(state, &rec);
    let mut ended = None;
    for mut input in rec.inputs {
        let kept = input.capture.take();
        let overflowed = input.controls.overflowed.load(Ordering::Relaxed);
        input.finish_writing(); // what it says about the file is read from the disk
        ended = ended.or(kept.map(|c| (c, overflowed)));
    }
    let (capture, overflowed) = ended?;
    Some(EndedCapture { song_id: rec.song_id, start_pos: rec.start_pos, capture, overflowed })
}

fn end_playback(state: &AppState, rec: &ActiveRecording) {
    for input in &rec.inputs {
        input.controls.set_recording(false);
    }
    if let Ok(shared) = state.shared() {
        shared.pause();
    }
}

impl ActiveInput {
    fn is_kept_in(&self, capture: &str) -> bool {
        self.capture.as_ref().is_some_and(|c| c.id() == capture)
    }

    /// Waits until the writer has written the rest. `None` if it failed.
    fn finish_writing(self) -> Option<RawTake> {
        self.stop.store(true, Ordering::Release);
        match self.thread.join() {
            Ok(Ok(raw)) => Some(raw),
            Ok(Err(e)) => {
                log::warn!("take writer failed: {e}");
                None
            }
            Err(_) => None,
        }
    }
}

/// Outcome of [`stop`].
#[derive(Debug, Default)]
pub struct Stopped {
    pub song_id: String,
    pub start_pos: i64,
    pub added: usize,
    /// Some input's writer fell behind and audio was lost.
    pub overflowed: bool,
    /// Some input arrived overdriven: the lowest level (dBFS) its hits were
    /// squashed at before reaching the computer. Takes are saved as they arrived.
    pub saturated_db: Option<f32>,
}

/// Stops capture and playback, aligns every take and saves it to the song.
pub fn stop(state: &AppState) -> ApiResult<Stopped> {
    let Some(rec) = lock(&state.recording).take() else {
        return Err(ApiError::new("recording", "not recording"));
    };
    end_playback(state, &rec);
    let ws = state.workspace()?;
    let (out_rate, out_latency) = engine_clock(state).ok_or_else(ApiError::no_audio)?;
    let offset_ms = f64::from(lock(&state.settings).record_offset_ms);

    let mut outcome = Stopped { song_id: rec.song_id.clone(), start_pos: rec.start_pos, ..Stopped::default() };
    let mut new_takes = Vec::new();
    let mut project = ws.load_project(&rec.song_id)?;
    let song_len = (project.duration_secs * f64::from(out_rate)) as i64;
    let takes_dir = ws.takes_dir(&rec.song_id)?;
    let mut next_id = next_take_number(project.takes.iter());

    for input in rec.inputs {
        outcome.overflowed |= input.controls.overflowed.load(Ordering::Relaxed);
        let (name, rate, controls) = (input.name.clone(), input.rate, Arc::clone(&input.controls));
        let Some(raw) = input.finish_writing() else { continue };
        let result = (|| -> ApiResult<Option<(TakeSettings, Option<f32>)>> {
            if raw.frames < 16 {
                return Ok(None);
            }
            let audio = decode_file(&raw.path, ws.limits())?;
            let in_latency = input_latency(&controls, out_rate);
            let latency = out_latency + in_latency + offset_ms * f64::from(out_rate) / 1000.0;
            let Some(done) = finish_take(&audio, &raw.markers, rate, out_rate, latency, song_len)? else {
                return Ok(None);
            };
            let saturated_db = done.saturated.map(|found| {
                log::warn!(
                    "input {:?} arrived overdriven: {} stretches squashed at {:.1} dBFS",
                    name,
                    found.tops,
                    found.ceiling_db()
                );
                found.ceiling_db()
            });
            let take = done.take;
            let id = format!("take-{next_id}");
            let file = format!("takes/{id}.wav");
            let mut w = StereoWavWriter::create(&takes_dir.join(format!("{id}.wav")), out_rate)?;
            w.write(take.audio.left(), take.audio.right())?;
            w.finish()?;
            next_id += 1;
            let settings = TakeSettings {
                id,
                name: take_name(&name),
                file,
                offset_secs: take.start as f64 / f64::from(out_rate),
                created_unix: unix_now(),
                gain_db: 0.0,
                pan: 0.0,
                muted: false,
                solo: false,
                room: joshua_core::project::DEFAULT_TAKE_ROOM,
                tone: 0.0,
                tone_eq: [0.0; joshua_core::tone::TONE_BANDS],
                body: 0.0,
            };
            Ok(Some((settings, saturated_db)))
        })();
        let _ = std::fs::remove_file(&raw.path);
        match result {
            Ok(Some((t, saturated_db))) => {
                new_takes.push(t);
                outcome.saturated_db = match (outcome.saturated_db, saturated_db) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
            Ok(None) => {}
            Err(e) => log::warn!("could not save take: {e}"),
        }
    }

    outcome.added = new_takes.len();
    if !new_takes.is_empty() {
        // Keep the in-memory mixer edits, then add the takes.
        crate::ticker::flush_dirty(state);
        project = ws.load_project(&rec.song_id)?;
        let old_files = merge_takes(&mut project.takes, new_takes);
        ws.save_project(&project)?;
        if let Ok(dir) = ws.song_dir(&rec.song_id) {
            for file in old_files {
                let _ = std::fs::remove_file(dir.join(file));
            }
        }
    }
    Ok(outcome)
}

/// What becomes of one input's recording.
#[derive(Debug)]
pub struct FinishedTake {
    /// The recording on the song's clock, as it is saved.
    pub take: AlignedTake,
    /// Set when its loudest hits arrived squashed.
    pub saturated: Option<Saturation>,
}

/// Everything that happens to a recording between the raw capture and the
/// take on disk: it is moved onto the song's clock (latency and clock drift)
/// and a source on one side of a stereo pair is centred. Nothing else.
///
/// The take is what the musician played, as it arrived: it is never
/// levelled, repaired or sweetened here. Shaping the sound belongs to the
/// mix, where the musician chooses it and can take it back. An input that
/// arrives overdriven is reported, not corrected (0.5.6 corrected it, and
/// made kicks up to 8 dB louder than they were played).
///
/// `None` when the song never played, or nothing of the take falls inside it.
pub fn finish_take(
    audio: &StereoBuffer,
    markers: &[Marker],
    in_rate: u32,
    out_rate: u32,
    latency: f64,
    song_len: i64,
) -> ApiResult<Option<FinishedTake>> {
    let Some(align) = fit_alignment(markers, f64::from(out_rate) / f64::from(in_rate)) else {
        return Ok(None);
    };
    let Some(take) = render_take(audio, align, latency, out_rate, song_len)? else {
        return Ok(None);
    };
    // A mic or guitar on one input of a stereo pair: centre it.
    let take = AlignedTake { start: take.start, audio: center_one_sided(take.audio) };
    Ok(Some(FinishedTake { take, saturated: saturation::detect(audio) }))
}

/// Name of the take recorded from an input (also how a new take finds the
/// one it replaces).
fn take_name(input_name: &str) -> String {
    joshua_core::security::sanitize_title(input_name).chars().take(80).collect()
}

/// Adds freshly recorded takes to a song. A take from an input that already
/// has one replaces it in place, keeping its level, pan, room and solo, so
/// recording again is "record over"; older extra takes of that input (from
/// before takes were replaced) go too. Returns the replaced files (relative
/// to the song folder) to delete once the project is saved.
fn merge_takes(takes: &mut Vec<TakeSettings>, new: Vec<TakeSettings>) -> Vec<String> {
    let mut old_files = Vec::new();
    for mut t in new {
        let Some(first) = takes.iter().position(|o| o.name == t.name) else {
            takes.push(t);
            continue;
        };
        let old = &takes[first];
        (t.gain_db, t.pan, t.room, t.solo) = (old.gain_db, old.pan, old.room, old.solo);
        // Same input, same instrument: its tone match still applies.
        (t.tone, t.tone_eq, t.body) = (old.tone, old.tone_eq, old.body);
        let name = t.name.clone();
        old_files.push(std::mem::replace(&mut takes[first], t).file);
        let mut j = 0;
        takes.retain(|o| {
            let extra = j != first && o.name == name;
            j += 1;
            if extra {
                old_files.push(o.file.clone());
            }
            !extra
        });
    }
    old_files
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use joshua_core::mixer::SharedState;
    use joshua_engine::input::InputTap;

    fn take(id: u32, name: &str) -> TakeSettings {
        TakeSettings {
            id: format!("take-{id}"),
            name: name.into(),
            file: format!("takes/take-{id}.wav"),
            offset_secs: 0.0,
            created_unix: 0,
            gain_db: 0.0,
            pan: 0.0,
            muted: false,
            solo: false,
            room: 0.3,
            tone: 0.0,
            tone_eq: [0.0; joshua_core::tone::TONE_BANDS],
            body: 0.0,
        }
    }

    #[test]
    fn recording_again_replaces_the_take_of_the_same_input() {
        let mut old_drums = take(1, "Yamaha AG06MK2");
        old_drums.gain_db = -4.0;
        old_drums.room = 0.5;
        old_drums.muted = true;
        // take-5 is an older duplicate of the same input.
        let mut takes = vec![old_drums, take(2, "SPD-SX PRO"), take(5, "Yamaha AG06MK2")];
        let removed = merge_takes(&mut takes, vec![take(3, "Yamaha AG06MK2"), take(4, "Guitar DI")]);
        assert_eq!(removed, ["takes/take-1.wav", "takes/take-5.wav"]);
        let ids: Vec<_> = takes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["take-3", "take-2", "take-4"], "replaced in place, duplicates gone, new input appended");
        // The new drums take keeps the old mix but is heard.
        assert_eq!((takes[0].gain_db, takes[0].room, takes[0].muted), (-4.0, 0.5, false));
    }

    fn capture_info() -> CaptureInfo {
        let song_id = "song".into();
        CaptureInfo { song_id, created_unix: 1, input_rate: 8_000, song_rate: 8_000, latency_frames: 0.0 }
    }

    #[test]
    fn a_phone_recording_ends_once_and_keeps_what_arrived() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = crate::jobs::JobQueue::default();
        let state = AppState::new(dir.path().join("settings.json"), dir.path().join("models"), jobs, true);
        state.open_phone_library(&dir.path().join("ws")).unwrap();
        let ws = state.workspace().unwrap();
        let capture = Capture::create(&ws, &capture_info()).unwrap();
        let controls = Arc::new(InputControls::default());
        let (mut tap, rx) = InputTap::new(Arc::clone(&controls), None).with_recorder(Arc::new(SharedState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (stop_t, path, markers) = (Arc::clone(&stop), capture.audio_path(), capture.marker_writer().unwrap());
        let input = ActiveInput {
            name: "iPhone".into(),
            rate: 8_000,
            controls: Arc::clone(&controls),
            stop,
            thread: std::thread::spawn(move || write_raw(&Mutex::new(rx), path, 8_000, &stop_t, Some(markers))),
            capture: Some(capture.clone()),
            latency_noted: false,
        };
        let inputs = vec![input];
        *lock(&state.recording) = Some(ActiveRecording { song_id: "song".into(), start_pos: 77, inputs });
        controls.set_recording(true);
        tap.process(&[0.5f32; 800], 1);

        assert_eq!(active_capture(&state).as_deref(), Some(capture.id()));
        let running = Progress { frames: 800, writer_gone: false, device_changed: false };
        assert_eq!(progress(&state, capture.id()), Some(running));
        assert!(progress(&state, "another").is_none() && stop_capture(&state, "another").is_none());
        assert!(is_recording(&state), "a recording that is over does not end the next one");

        let ended = stop_capture(&state, capture.id()).unwrap();
        assert_eq!((ended.capture.id(), ended.start_pos, ended.overflowed), (capture.id(), 77, false));
        assert_eq!(ended.capture.audio(ws.limits()).unwrap().frames(), 800, "the last block is on disk");
        assert!(stop_capture(&state, capture.id()).is_none() && !is_recording(&state));
    }

    #[test]
    fn only_a_phone_replaces_the_takes_of_other_inputs() {
        let takes = ["Yamaha AG06MK2".to_owned(), "SPD-SX PRO".to_owned()];
        assert_eq!(replaced_takes(false, &takes, &["SPD-SX PRO", "Guitar DI"]), [1]);
        assert!(replaced_takes(false, &takes, &[]).is_empty());
        assert_eq!(replaced_takes(true, &takes, &["iPhone"]), [0, 1]);
    }

    #[test]
    fn a_take_is_saved_as_it_arrived() {
        // The recording that showed "repairing" was a mistake: the first
        // swing of every kick arrives flat at 0.33, the rest is round.
        const RATE: u32 = 48_000;
        let mut played = vec![0.0f32; 25 * RATE as usize];
        for hit in 0..30 {
            let start = RATE as usize / 2 + hit * (RATE as usize * 3 / 4);
            let (freq, level, decay) = if hit % 2 == 0 { (200.0, 0.9, 350.0) } else { (190.0, 0.25, 30.0) };
            for k in 0..RATE as usize / 4 {
                let t = k as f32 / RATE as f32;
                let v: f32 = level * (-t * decay).exp() * (std::f32::consts::TAU * freq * t).sin();
                played[start + k] += v.clamp(-0.33, 0.33);
            }
        }
        let recording = StereoBuffer::from_mono(RATE, played.clone()).unwrap();
        // The input ran in step with the song, from its first frame.
        let markers: Vec<_> = (1..=(played.len() / 512) as u64)
            .map(|i| Marker { input_frames: i * 512, song_pos: (i * 512) as i64 })
            .collect();
        let done = finish_take(&recording, &markers, RATE, RATE, 0.0, played.len() as i64).unwrap().unwrap();

        // The musician is told the hits arrive flattened, and at what level...
        let found = done.saturated.expect("flattened hits are reported");
        assert!((found.ceiling - 0.33).abs() < 0.012, "ceiling {}", found.ceiling);
        // ...and the take is what arrived: no hit rebuilt, louder or softer.
        let take = done.take;
        let start = usize::try_from(take.start).unwrap();
        assert!(start <= 1 && take.audio.frames() + 2 >= played.len());
        for (side, saved) in [take.audio.left(), take.audio.right()].into_iter().enumerate() {
            for (j, (s, p)) in saved.iter().zip(&played[start..]).enumerate() {
                assert!((s - p).abs() < 1e-4, "side {side}, frame {j}: saved {s}, played {p}");
            }
        }
    }

    #[test]
    fn writer_captures_every_frame_and_marker_until_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let controls = Arc::new(InputControls::default());
        controls.set_routing(0, true);
        let clock = Arc::new(SharedState::default());
        let (mut tap, rx) = InputTap::new(Arc::clone(&controls), None).with_recorder(Arc::clone(&clock));
        let rx = Arc::new(Mutex::new(rx));
        let stop = Arc::new(AtomicBool::new(false));
        let (rx_t, stop_t, path) = (Arc::clone(&rx), Arc::clone(&stop), dir.path().join("raw.wav"));
        let writer = std::thread::spawn(move || write_raw(&rx_t, path, 48_000, &stop_t, None));

        controls.set_recording(true);
        let buffer: Vec<f32> = (0..512).flat_map(|i| [i as f32 / 1024.0, -0.5]).collect();
        // Feed blocks at a realistic pace (512 frames ≈ 10.7 ms at 48 kHz;
        // here ~5× faster than real time). Pushing as fast as the CPU can
        // would overflow the ring on slow CI machines — that is the input
        // outrunning any real device, not something the writer must absorb.
        for k in 0..400 {
            clock.seek(k * 512);
            tap.process(&buffer, 2);
            std::thread::sleep(Duration::from_millis(2));
        }
        controls.set_recording(false);
        stop.store(true, Ordering::Release);
        let raw = writer.join().unwrap().unwrap();
        assert_eq!(raw.frames, 400 * 512);
        assert_eq!(raw.markers.len(), 400);
        assert_eq!(raw.markers.last().map(|m| (m.input_frames, m.song_pos)), Some((400 * 512, 399 * 512)));
        let audio = decode_file(&raw.path, &joshua_core::security::Limits::default()).unwrap();
        assert_eq!(audio.frames(), 400 * 512);
        assert!((audio.right()[1000] + 0.5).abs() < 1e-4);
        assert!(!controls.overflowed.load(Ordering::Relaxed));
    }

    #[test]
    fn a_phone_recording_is_readable_on_disk_while_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        let ws = joshua_core::workspace::Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let capture = Capture::create(&ws, &capture_info()).unwrap();
        let controls = Arc::new(InputControls::default());
        let (mut tap, rx) = InputTap::new(Arc::clone(&controls), None).with_recorder(Arc::new(SharedState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (stop_t, path, markers) = (Arc::clone(&stop), capture.audio_path(), capture.marker_writer().unwrap());
        let wait_for = |secs: f64| {
            let waiting = std::time::Instant::now();
            while capture.length_secs() < secs {
                assert!(waiting.elapsed() < Duration::from_secs(10), "not readable on disk: {secs} s");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        controls.set_recording(true);
        let mut one_second = || (0..10).for_each(|_| tap.process(&[0.5f32; 800], 1));
        // The first second is there before the writer looks for it.
        one_second();
        let writer = std::thread::spawn(move || write_raw(&Mutex::new(rx), path, 8_000, &stop_t, Some(markers)));
        wait_for(1.0);
        assert_eq!(capture.markers().unwrap().len(), 10);
        // The app could be closed at any moment. However the writer finds the
        // next second, less than half of one is not on the disk yet.
        one_second();
        wait_for(1.5);
        stop.store(true, Ordering::Release);
        assert_eq!(writer.join().unwrap().unwrap().frames, 16_000);
        let audio = capture.audio(ws.limits()).unwrap();
        assert!(audio.frames() == 16_000 && audio.left().iter().all(|s| (s - 0.5).abs() < 1e-6));
    }
}
