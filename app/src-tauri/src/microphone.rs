//! The microphone of the phone app: the phone's own, a headset or an audio
//! interface.
//!
//! It is open only while the user records or tries out its sound before that
//! (the *sound check*, where the input and its channels are chosen). Opening
//! it changes the sound of the whole phone, so the song is paused and opened
//! again, at the same place.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::{SongView, load_song_blocking};
use crate::devices;
use crate::error::{ApiError, ApiResult};
use crate::native::{self, AudioInput};
use crate::recorder;
use crate::settings::PhoneInput;
use crate::state::{AppState, lock};
use crate::takes::{blocking, refuse_while_recording};

/// Time the system gets to change the sound route before devices are opened
/// again: it reports the change to streams that are already running.
const SETTLE: Duration = Duration::from_millis(300);
/// The system changes to an input that was picked from its list within this.
const PICKED_WITHIN: Duration = Duration::from_millis(1_500);
/// How long the microphone and the output may take to start (Bluetooth is
/// slow).
const FIRST_SOUND: Duration = Duration::from_secs(10);
/// Changes of the route this soon still come from opening the microphone.
pub const STARTING: Duration = Duration::from_secs(1);
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Below this sample rate a recording sounds like a phone call.
const LOW_QUALITY_BELOW: u32 = 32_000;

/// What the open microphone hears.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listening {
    /// Everything that is connected; the active one is open.
    pub inputs: Vec<AudioInput>,
    /// Channels of the active input.
    pub channels: u16,
    /// The ones that are recorded.
    pub first_channel: u16,
    pub stereo: bool,
    /// The microphone sounds like a phone call (Bluetooth headsets).
    pub low_quality: bool,
    /// The input the user wanted, if the system stayed with the active one.
    pub refused: Option<String>,
    /// The system has a list of its own to choose from ([`pick_input`]).
    pub can_pick: bool,
}

/// The open song and where its playhead is.
#[derive(Debug)]
pub struct Place {
    pub song_id: String,
    pub secs: f64,
    pub playing: bool,
}

impl Place {
    pub fn of(state: &AppState) -> ApiResult<Self> {
        let shared = state.shared().ok();
        let current = lock(&state.current);
        let song = current.as_ref().ok_or_else(ApiError::no_song)?;
        let position = shared.as_ref().map_or(0, |s| s.position());
        let secs = position as f64 / f64::from(song.session_rate.max(1));
        // Playing at the very end starts over, and so does recording.
        let secs = if secs >= song.project.duration_secs - 0.01 { 0.0 } else { secs };
        Ok(Self { song_id: song.project.id.clone(), secs, playing: shared.is_some_and(|s| s.is_playing()) })
    }

    /// Loads the song again with the playhead where it was.
    pub fn reopen(&self, app: &AppHandle, state: &AppState) -> ApiResult<SongView> {
        let view = load_song_blocking(app, &self.song_id)?;
        let rate = lock(&state.current).as_ref().map_or(0, |s| s.session_rate);
        if let Ok(shared) = state.shared() {
            shared.seek((self.secs * f64::from(rate)) as i64);
        }
        Ok(view)
    }
}

// ── Opening and closing ─────────────────────────────────────────────────────

/// Opens the microphone, unless it is open. Asks the user for it the first
/// time. After an error it is closed.
pub fn open(app: &AppHandle, state: &AppState, place: &Place) -> ApiResult<Listening> {
    if let Some(listening) = lock(&state.takes.microphone).clone() {
        return Ok(listening);
    }
    if !native::request_microphone(app)? {
        return Err(ApiError::new("microphone_denied", "the microphone is not allowed"));
    }
    let listening = start(app, state, place).inspect_err(|e| {
        log::warn!("could not open the microphone: {e}");
        close(app, state);
        if let Err(e) = place.reopen(app, state) {
            log::warn!("could not open the song again: {e}");
        }
    })?;
    *lock(&state.takes.microphone) = Some(listening.clone());
    Ok(listening)
}

/// Changes the system's sound to recording and opens the microphone. The
/// output starts again too: its rate and latency may be others now.
fn start(app: &AppHandle, state: &AppState, place: &Place) -> ApiResult<Listening> {
    if let Ok(shared) = state.shared() {
        shared.pause();
    }
    let chosen = lock(&state.settings).phone_input.clone();
    let change = native::set_recording_session(app, true, chosen.as_deref())?;
    log::info!("input: {}", change.steps.join("; "));
    std::thread::sleep(SETTLE);
    state.start_engine();
    place.reopen(app, state)?;
    // One after the other: the system does not like to open both at once. And
    // the song would stand still while its output opens, which looks like a
    // recording that the phone interrupted.
    state.player.keep_output_open();
    wait_until(|| sounds(state), ApiError::no_audio)?;
    let inputs = native::audio_inputs(app)?;
    let active = inputs.iter().find(|i| i.active);
    let (channels, sample_rate) = devices::open_system_input(state, active.map(|i| i.id.as_str()))?;
    wait_until(|| hears(state), || ApiError::new("no_input", "the microphone delivers no sound"))?;
    log::info!("listening to {channels} channels at {sample_rate} Hz");
    let known = active.and_then(|a| lock(&state.settings).phone_inputs.iter().find(|i| i.id == a.id).cloned());
    let (first_channel, stereo) = fitting(known.as_ref(), channels);
    let low_quality = sample_rate < LOW_QUALITY_BELOW;
    let (refused, can_pick) = (change.refused, change.can_pick);
    let listening = Listening { inputs, channels, first_channel, stereo, low_quality, refused, can_pick };
    record_from(state, &listening);
    Ok(listening)
}

fn wait_until(ready: impl Fn() -> bool, otherwise: impl FnOnce() -> ApiError) -> ApiResult<()> {
    let started = Instant::now();
    while !ready() {
        if started.elapsed() > FIRST_SOUND {
            return Err(otherwise());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// The channels that were chosen for an input, or its first two.
fn fitting(known: Option<&PhoneInput>, channels: u16) -> (u16, bool) {
    let there = |first: u16, stereo: bool| first.saturating_add(u16::from(stereo)) < channels;
    known
        .map(|i| (i.first_channel, i.stereo))
        .filter(|&(first, stereo)| there(first, stereo))
        .unwrap_or((0, there(0, true)))
}

/// Records the chosen channels from now on, and the next time.
fn record_from(state: &AppState, listening: &Listening) {
    let (first_channel, stereo) = (listening.first_channel, listening.stereo);
    devices::route_input(state, first_channel, stereo);
    let Some(active) = listening.inputs.iter().find(|i| i.active) else { return };
    let input = PhoneInput {
        id: active.id.clone(),
        name: active.name.clone(),
        channels: listening.channels,
        first_channel,
        stereo,
    };
    lock(&state.settings).remember_phone_input(input);
    if let Err(e) = state.save_settings() {
        log::warn!("could not remember the input: {e}");
    }
}

fn hears(state: &AppState) -> bool {
    lock(&state.devices.inputs).iter().filter_map(|i| i.stream.as_ref()).any(|s| s.controls.frames() > 0)
}

/// The output runs (see `phone_player`, which opens it).
fn sounds(state: &AppState) -> bool {
    lock(&state.engine).as_ref().is_some_and(|e| !e.is_resting() && e.heartbeat() > 0)
}

/// Closes the microphone and gives the phone its normal sound back. The song
/// has to be opened again afterwards.
pub fn close(app: &AppHandle, state: &AppState) {
    *lock(&state.takes.microphone) = None;
    devices::close_inputs(state);
    if let Err(e) = native::set_recording_session(app, false, None) {
        log::warn!("could not leave the recording session: {e}");
    }
    std::thread::sleep(SETTLE);
    state.start_engine();
}

/// Somebody listens to the microphone and nothing is recorded.
pub fn is_sound_check(state: &AppState) -> bool {
    lock(&state.takes.microphone).is_some() && !recorder::is_recording(state)
}

// ── The sound check ─────────────────────────────────────────────────────────

/// Opens the microphone to try out its sound. The levels of its channels
/// come as `channel-levels`, and `microphone` tells what changed without the
/// user: another input, or `null` when it was closed.
#[tauri::command]
pub async fn open_microphone(app: AppHandle) -> ApiResult<Listening> {
    blocking(app, |app, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        let listening = open(app, state, &Place::of(state)?)?;
        if !state.takes.watched.swap(true, Ordering::Relaxed) {
            watch_over(app.clone());
        }
        Ok(listening)
    })
    .await
}

/// Closes the microphone, if nothing is recorded.
#[tauri::command]
pub async fn close_microphone(app: AppHandle) -> ApiResult<()> {
    blocking(app, |app, state| {
        let _busy = lock(&state.takes.busy);
        end_check(app, state)
    })
    .await
}

fn end_check(app: &AppHandle, state: &AppState) -> ApiResult<()> {
    if !is_sound_check(state) {
        return Ok(());
    }
    let place = Place::of(state);
    close(app, state);
    place?.reopen(app, state).map(|_| ())
}

/// Records from another input, now and whenever it is connected.
#[tauri::command]
pub async fn choose_input(app: AppHandle, id: String) -> ApiResult<Listening> {
    blocking(app, move |app, state| {
        let _busy = lock(&state.takes.busy);
        let open = lock(&state.takes.microphone).clone().filter(|_| is_sound_check(state));
        let open = open.ok_or_else(|| ApiError::invalid("the microphone is not open"))?;
        if !open.inputs.iter().any(|i| i.id == id) {
            return Err(ApiError::invalid("unknown input"));
        }
        lock(&state.settings).phone_input = Some(id);
        listen_again(app, state)
    })
    .await
}

/// Lets the user choose the input from the system's own list, which it obeys
/// where it may ignore the app's.
#[tauri::command]
pub async fn pick_input(app: AppHandle) -> ApiResult<Listening> {
    blocking(app, |app, state| {
        let before = lock(&state.takes.microphone).clone().filter(|_| is_sound_check(state));
        let before = before.ok_or_else(|| ApiError::invalid("the microphone is not open"))?;
        state.takes.picking.store(true, Ordering::Relaxed);
        let picked = native::pick_input(app).and_then(|()| {
            let _busy = lock(&state.takes.busy);
            take_picked(app, state, before)
        });
        state.takes.picking.store(false, Ordering::Relaxed);
        picked
    })
    .await
}

/// Opens what the user picked from the system's list, if it is another input
/// than `before`.
fn take_picked(app: &AppHandle, state: &AppState, before: Listening) -> ApiResult<Listening> {
    if !is_sound_check(state) {
        return Err(ApiError::invalid("the microphone was closed meanwhile"));
    }
    let was = before.inputs.iter().find(|i| i.active).map(|i| i.id.as_str());
    let closed = Instant::now();
    // The system changes a moment after its list is gone.
    let now = loop {
        let now = native::audio_inputs(app)?.into_iter().find(|i| i.active).map(|i| i.id);
        if now.is_some() && now.as_deref() != was {
            break now;
        }
        if closed.elapsed() > PICKED_WITHIN {
            return Ok(before); // nothing else was chosen
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    lock(&state.settings).phone_input = now;
    listen_again(app, state)
}

/// Chooses the channels of the open input that are recorded.
#[tauri::command]
pub async fn choose_channels(app: AppHandle, first_channel: u16, stereo: bool) -> ApiResult<Listening> {
    blocking(app, move |_, state| {
        let _busy = lock(&state.takes.busy);
        refuse_while_recording(state)?;
        let mut open = lock(&state.takes.microphone);
        let listening = open.as_mut().ok_or_else(|| ApiError::invalid("the microphone is not open"))?;
        if first_channel.saturating_add(u16::from(stereo)) >= listening.channels {
            return Err(ApiError::invalid("no such channel"));
        }
        (listening.first_channel, listening.stereo) = (first_channel, stereo);
        record_from(state, listening);
        Ok(listening.clone())
    })
    .await
}

/// Opens what is connected now, or what the user chose.
fn listen_again(app: &AppHandle, state: &AppState) -> ApiResult<Listening> {
    let place = Place::of(state)?;
    *lock(&state.takes.microphone) = None;
    devices::close_inputs(state);
    open(app, state, &place)
}

/// Follows an interface that comes or goes during the sound check, and ends
/// it when nobody sees the app: a microphone that is open for nothing must
/// not keep it running (App Review Guideline 2.5.4).
fn watch_over(app: AppHandle) {
    let watching = std::thread::Builder::new().name("joshua-sound-check".into()).spawn(move || {
        let state = app.state::<AppState>();
        let mut opened = Instant::now();
        loop {
            std::thread::sleep(LOOK_EVERY);
            // Not in the middle of a change of the input.
            let _busy = lock(&state.takes.busy);
            if lock(&state.takes.microphone).is_none() {
                state.takes.watched.store(false, Ordering::Relaxed);
                break;
            }
            if recorder::is_recording(&state) {
                continue; // it watches over itself
            }
            let changed = !state.takes.picking.load(Ordering::Relaxed)
                && lock(&state.devices.inputs)
                    .iter()
                    .filter_map(|i| i.stream.as_ref())
                    .any(|s| s.controls.take_device_changed());
            let now = if native::in_background() {
                end_check(&app, &state).map(|()| None)
            } else if changed && opened.elapsed() > STARTING {
                opened = Instant::now();
                listen_again(&app, &state).map(Some)
            } else {
                continue;
            };
            let now = now.unwrap_or_else(|e| {
                log::warn!("the sound check ended: {e}");
                None
            });
            let _ = app.emit("microphone", now);
        }
    });
    if let Err(e) = watching {
        log::error!("nobody watches over the microphone: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_channels_of_an_input_are_the_ones_chosen_if_it_still_has_them() {
        let input = |first_channel, stereo| PhoneInput {
            id: "usb".into(),
            name: "AG06".into(),
            channels: 2,
            first_channel,
            stereo,
        };
        assert_eq!(fitting(None, 1), (0, false), "the phone's microphone");
        assert_eq!(fitting(None, 2), (0, true));
        assert_eq!(fitting(Some(&input(1, false)), 2), (1, false));
        assert_eq!(fitting(Some(&input(2, true)), 4), (2, true));
        assert_eq!(fitting(Some(&input(2, true)), 2), (0, true), "it had more channels before");
        assert_eq!(fitting(Some(&input(0, true)), 1), (0, false));
        assert_eq!(fitting(Some(&input(u16::MAX, true)), 2), (0, true));
    }
}
