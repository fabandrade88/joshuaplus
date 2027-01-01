//! # joshua-engine
//!
//! Real-time audio output on top of [`joshua_core::mixer`].
//!
//! Threading model:
//! * A dedicated `joshua-audio` thread owns the `cpal` stream (streams are
//!   not `Send` on every platform).
//! * The device callback runs [`Processor`], which never allocates, locks or
//!   blocks. New sessions arrive through a wait-free SPSC ring buffer, and
//!   replaced sessions travel back through a second ring buffer so their
//!   (large) memory is freed on a control thread, not the audio thread.
//! * Mixer parameters and transport live in lock-free atomics
//!   ([`SharedState`]).
//!
//! The same structure will host audio *input* (recording) later: the
//! callback is the single place where device buffers meet the mixer.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use joshua_core::master::PeakLimiter;
use joshua_core::metronome::ClickTrack;
use joshua_core::mixer::{MAX_MONITORS, Mixer, Session, SharedState};

mod clock;
pub mod input;
pub mod monitor;

use clock::BlockClock;
use monitor::MonitorReader;

pub use joshua_core::mixer;

/// Errors from the audio engine.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("no audio output device available")]
    NoDevice,
    #[error("audio device error: {0}")]
    Device(String),
    #[error("unsupported sample format: {0}")]
    UnsupportedFormat(String),
    #[error("audio thread terminated unexpectedly")]
    ThreadDied,
    #[error("the system does not finish with the audio device")]
    Stuck,
}

/// Description of an output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Parameters of the running stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    /// Backend id of the output device, when the host reports one.
    pub device_id: Option<String>,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

enum Command {
    Load(Option<Box<Session>>),
    /// Replace only the click track (tempo edited) without reloading stems.
    SetClick(Box<ClickTrack>),
    /// Attach (`Some`) or detach (`None`) the monitor ring of input `slot`.
    SetMonitor(usize, Option<rtrb::Consumer<f32>>),
}

/// Memory handed back by the audio thread to be freed elsewhere.
enum Garbage {
    Session(#[allow(dead_code)] Box<Session>),
    Click(#[allow(dead_code)] Box<ClickTrack>),
    Monitor(#[allow(dead_code)] rtrb::Consumer<f32>),
}

const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// How long the system may take to open or close a device. A phone whose USB
/// devices change may never finish, and everything that waits for it would
/// freeze too. A computer is given all the time it wants.
const PATIENCE: Duration = Duration::from_secs(if PHONE { 5 } else { 120 });

/// Waits for a thread that closes its device. If the system does not let it,
/// the thread is left behind.
pub(crate) fn see_off(thread: JoinHandle<()>) {
    let since = Instant::now();
    while !thread.is_finished() {
        if since.elapsed() > PATIENCE {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = thread.join();
}

const COMMAND_CAPACITY: usize = 16;
/// Largest block rendered at once when the device format is not `f32`.
const SCRATCH_FRAMES: usize = 4_096;

/// Audio-thread side: drains commands and renders blocks. Kept free of any
/// `cpal` types so it can be unit-tested without a sound card.
pub struct Processor {
    mixer: Mixer,
    shared: Arc<SharedState>,
    commands: rtrb::Consumer<Command>,
    garbage: rtrb::Producer<Garbage>,
    scratch: Vec<f32>,
    monitors: [Option<MonitorReader>; MAX_MONITORS],
    /// Where the last block left [`SharedState::cue_gain`].
    cue: f32,
    /// In place of the soft clipper, see [`Processor::with_limiter`].
    limiter: Option<PeakLimiter>,
}

impl std::fmt::Debug for Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Processor").finish_non_exhaustive()
    }
}

/// Control side of the command channel.
pub struct Controller {
    shared: Arc<SharedState>,
    commands: rtrb::Producer<Command>,
    garbage: rtrb::Consumer<Garbage>,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller").finish_non_exhaustive()
    }
}

/// Creates a connected controller/processor pair.
#[must_use]
pub fn channel(channels: usize) -> (Controller, Processor) {
    let shared = Arc::new(SharedState::default());
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
    let (gc_tx, gc_rx) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
    let controller = Controller { shared: Arc::clone(&shared), commands: cmd_tx, garbage: gc_rx };
    let processor = Processor {
        mixer: Mixer::new(),
        shared,
        commands: cmd_rx,
        garbage: gc_tx,
        scratch: vec![0.0; SCRATCH_FRAMES * channels.max(1)],
        monitors: std::array::from_fn(|_| None),
        cue: 1.0,
        limiter: None,
    };
    (controller, processor)
}

impl Controller {
    #[must_use]
    pub fn shared(&self) -> &Arc<SharedState> {
        &self.shared
    }

    /// Queues a session swap (`None` unloads). Frees sessions the audio
    /// thread has handed back.
    ///
    /// # Errors
    /// [`EngineError::ThreadDied`] if the queue stays full (audio thread gone).
    pub fn load(&mut self, session: Option<Box<Session>>) -> Result<(), EngineError> {
        self.shared.pause();
        self.send(Command::Load(session))
    }

    /// Creates a monitor ring for input `slot` and hands its consumer to the
    /// audio thread. Feed the returned producer to the input stream.
    ///
    /// # Errors
    /// [`EngineError::ThreadDied`] if the audio thread is gone.
    pub fn attach_monitor(&mut self, slot: usize, sample_rate: u32) -> Result<rtrb::Producer<f32>, EngineError> {
        // Half a second of stereo audio: plenty of slack, latency is trimmed on read.
        let (tx, rx) = rtrb::RingBuffer::new(sample_rate as usize);
        self.send(Command::SetMonitor(slot, Some(rx)))?;
        Ok(tx)
    }

    /// Stops mixing input `slot` into the output.
    ///
    /// # Errors
    /// [`EngineError::ThreadDied`] if the audio thread is gone.
    pub fn detach_monitor(&mut self, slot: usize) -> Result<(), EngineError> {
        self.send(Command::SetMonitor(slot, None))
    }

    /// Swaps the click track of the running session (no audio dropout).
    ///
    /// # Errors
    /// [`EngineError::ThreadDied`] if the audio thread is gone.
    pub fn set_click(&mut self, click: ClickTrack) -> Result<(), EngineError> {
        self.send(Command::SetClick(Box::new(click)))
    }

    fn send(&mut self, mut cmd: Command) -> Result<(), EngineError> {
        self.collect_garbage();
        for _ in 0..200 {
            match self.commands.push(cmd) {
                Ok(()) => return Ok(()),
                Err(rtrb::PushError::Full(back)) => {
                    cmd = back;
                    std::thread::sleep(Duration::from_millis(5));
                    self.collect_garbage();
                }
            }
        }
        Err(EngineError::ThreadDied)
    }

    /// Drops sessions returned by the audio thread.
    pub fn collect_garbage(&mut self) {
        while self.garbage.pop().is_ok() {}
    }
}

impl Processor {
    fn drain_commands(&mut self) {
        // If the return queue is full the old value is dropped here; this
        // cannot happen with a well-behaved controller.
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                Command::Load(session) => {
                    if let Some(old) = self.mixer.swap_session(session) {
                        let _ = self.garbage.push(Garbage::Session(old));
                    }
                }
                Command::SetClick(click) => {
                    let old = self.mixer.swap_click(click);
                    let _ = self.garbage.push(Garbage::Click(old));
                }
                Command::SetMonitor(slot, ring) => {
                    if let Some(entry) = self.monitors.get_mut(slot) {
                        if let Some(old) = std::mem::replace(entry, ring.map(MonitorReader::new)) {
                            let _ = self.garbage.push(Garbage::Monitor(old.into_ring()));
                        }
                    }
                }
            }
        }
    }

    /// Turns peaks down instead of bending them, as the exports do. For this
    /// the sound comes [`Processor::delay`] frames later.
    #[must_use]
    pub fn with_limiter(mut self, rate: u32) -> Self {
        self.shared.safety_clip.store(false, Ordering::Relaxed);
        self.limiter = Some(PeakLimiter::new(rate, LIMIT_DB));
        self
    }

    /// Frames between a sample of the song and its way out.
    #[must_use]
    pub fn delay(&self) -> usize {
        self.limiter.as_ref().map_or(0, PeakLimiter::latency)
    }

    /// Turns the song down for a musician who hears the instrument straight
    /// from the interface. A new level is reached within the block: no click.
    fn apply_cue(&mut self, out: &mut [f32], channels: usize) {
        let to = self.shared.cue_gain.load().clamp(0.0, 1.0);
        let from = std::mem::replace(&mut self.cue, to);
        if from == 1.0 && to == 1.0 {
            return;
        }
        let channels = channels.max(1);
        let step = (to - from) / (out.len() / channels).max(1) as f32;
        for (i, frame) in out.chunks_exact_mut(channels).enumerate() {
            let gain = from + step * (i + 1) as f32;
            for s in frame {
                *s *= gain;
            }
        }
    }

    /// Adds the monitored live inputs to a rendered block, then keeps it
    /// within what the device can play.
    fn mix_monitors(&mut self, out: &mut [f32], channels: usize) {
        for (slot, reader) in self.monitors.iter_mut().enumerate() {
            let Some(reader) = reader else { continue };
            let gain = self.shared.monitor_gain[slot].load();
            reader.mix_into(out, channels, gain);
        }
        let Some(limiter) = &mut self.limiter else {
            for s in out.iter_mut() {
                *s = joshua_core::audio::soft_clip(*s);
            }
            return;
        };
        for frame in out.chunks_exact_mut(channels.max(1)) {
            // Only the first two channels carry sound.
            if let [l, r, ..] = frame {
                (*l, *r) = limiter.process(*l, *r);
            } else if let [mono] = frame {
                *mono = limiter.process(*mono, *mono).0;
            }
        }
    }

    /// Renders an `f32` device buffer.
    pub fn process_f32(&mut self, out: &mut [f32], channels: usize) {
        self.drain_commands();
        self.mixer.render(&self.shared, out, channels);
        self.apply_cue(out, channels);
        self.mix_monitors(out, channels);
    }

    /// Renders into any device sample format via the scratch buffer.
    pub fn process<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        self.drain_commands();
        let channels = channels.max(1);
        let chunk = (self.scratch.len() / channels) * channels;
        for block in out.chunks_mut(chunk.max(channels)) {
            let len = block.len().min(chunk);
            let mut scratch = std::mem::take(&mut self.scratch);
            self.mixer.render(&self.shared, &mut scratch[..len], channels);
            self.apply_cue(&mut scratch[..len], channels);
            self.mix_monitors(&mut scratch[..len], channels);
            for (o, s) in block.iter_mut().zip(scratch[..len].iter()) {
                *o = T::from_sample(*s);
            }
            self.scratch = scratch;
        }
    }
}

/// Lists output devices of the default host.
#[must_use]
pub fn list_output_devices() -> Vec<DeviceInfo> {
    let host = cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| d.id().ok()).map(|id| id.to_string());
    host.output_devices()
        .map(|devices| {
            devices
                .filter_map(|d| {
                    let id = d.id().ok()?.to_string();
                    let name = d.description().map(|desc| desc.name().to_owned()).unwrap_or_else(|_| id.clone());
                    Some(DeviceInfo { is_default: Some(&id) == default_id.as_ref(), id, name })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An output device with the stream that plays on it. The stream can rest:
/// it is closed, and nothing keeps the device (on a phone: the app) awake,
/// but the song stays loaded.
pub struct Engine {
    controller: Controller,
    info: StreamInfo,
    device_error: Arc<AtomicBool>,
    timing: Arc<OutputTiming>,
    resting: bool,
    errands: Option<Sender<Errand>>,
    thread: Option<JoinHandle<()>>,
}

/// What the thread that owns the stream is asked to do. It answers when it
/// is done.
enum Errand {
    Rest(Sender<()>),
    Resume(Sender<Result<(), EngineError>>),
    /// Take in the commands while no callback does.
    Drain(Sender<()>),
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").field("info", &self.info).finish_non_exhaustive()
    }
}

impl Engine {
    /// Opens `device_id` (or the system default) and starts streaming silence.
    ///
    /// # Errors
    /// When no device exists or the stream cannot be built.
    pub fn start(device_id: Option<&str>) -> Result<Self, EngineError> {
        Self::open(device_id, false)
    }

    /// Like [`Engine::start`], but the stream is only opened by the first
    /// [`Engine::resume`].
    ///
    /// # Errors
    /// When no device exists.
    pub fn start_resting(device_id: Option<&str>) -> Result<Self, EngineError> {
        Self::open(device_id, true)
    }

    fn open(device_id: Option<&str>, resting: bool) -> Result<Self, EngineError> {
        let device_error = Arc::new(AtomicBool::new(false));
        let timing = Arc::new(OutputTiming::default());
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(StreamInfo, Controller), EngineError>>();
        let (errands, errands_rx) = mpsc::channel();
        let device_id = device_id.map(str::to_owned);
        let (err_t, timing_t) = (Arc::clone(&device_error), Arc::clone(&timing));

        let thread = std::thread::Builder::new()
            .name("joshua-audio".into())
            .spawn(move || {
                let opened = Output::open(device_id.as_deref(), err_t, timing_t).and_then(|(mut output, ready)| {
                    if !resting {
                        output.resume()?;
                    }
                    Ok((output, ready))
                });
                match opened {
                    Ok((output, ready)) => {
                        if ready_tx.send(Ok(ready)).is_ok() {
                            output.serve(&errands_rx);
                        }
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| EngineError::Device(e.to_string()))?;

        let (info, controller) = answer(&ready_rx)??;
        Ok(Self { controller, info, device_error, timing, resting, errands: Some(errands), thread: Some(thread) })
    }

    fn ask<T>(&self, errand: impl FnOnce(Sender<T>) -> Errand) -> Result<T, EngineError> {
        let (done, reply) = mpsc::channel();
        self.errands
            .as_ref()
            .ok_or(EngineError::ThreadDied)?
            .send(errand(done))
            .map_err(|_| EngineError::ThreadDied)?;
        answer(&reply)
    }

    /// Closes the stream; the song and the playhead stay. Also frees what
    /// the audio thread has handed back.
    ///
    /// # Errors
    /// If the audio thread is gone.
    pub fn rest(&mut self) -> Result<(), EngineError> {
        self.ask(Errand::Rest)?;
        self.resting = true;
        self.controller.collect_garbage();
        Ok(())
    }

    /// Opens the stream again after [`Engine::rest`]. A stream that is
    /// already open is replaced, which also helps after a device error.
    ///
    /// # Errors
    /// When the stream cannot be built; the engine is then resting.
    pub fn resume(&mut self) -> Result<(), EngineError> {
        let opened = self.ask(Errand::Resume)?;
        self.resting = opened.is_err();
        opened
    }

    #[must_use]
    pub fn is_resting(&self) -> bool {
        self.resting
    }

    /// Counts up while the stream delivers sound, silence included. A stream
    /// that stopped without saying so stands still.
    #[must_use]
    pub fn heartbeat(&self) -> u64 {
        self.timing.blocks.load(Ordering::Relaxed)
    }

    /// While the stream rests, no callback takes the commands in: without
    /// this, every song opened meanwhile would stay in memory.
    fn drain_if_resting(&mut self) -> Result<(), EngineError> {
        if self.resting {
            self.ask(Errand::Drain)?;
            self.controller.collect_garbage();
        }
        Ok(())
    }

    #[must_use]
    pub fn info(&self) -> &StreamInfo {
        &self.info
    }

    #[must_use]
    pub fn shared(&self) -> &Arc<SharedState> {
        self.controller.shared()
    }

    /// Frames between rendering a frame and hearing it: the device-reported
    /// output latency plus half a block (the playhead is published at the
    /// end of each rendered block).
    #[must_use]
    pub fn output_latency_frames(&self) -> f64 {
        let us = self.timing.latency_us.load(Ordering::Relaxed) as f64;
        let block = self.timing.block_frames.load(Ordering::Relaxed) as f64;
        us * f64::from(self.info.sample_rate) / 1e6 + block / 2.0
    }

    /// `true` once the device reported a fatal error (e.g. unplugged).
    #[must_use]
    pub fn has_device_error(&self) -> bool {
        self.device_error.load(Ordering::Relaxed)
    }

    /// Replaces the playing session.
    ///
    /// # Errors
    /// If the audio thread is gone.
    pub fn load(&mut self, session: Option<Box<Session>>) -> Result<(), EngineError> {
        self.controller.load(session)?;
        self.drain_if_resting()
    }

    /// See [`Controller::attach_monitor`].
    ///
    /// # Errors
    /// If the audio thread is gone.
    pub fn attach_monitor(&mut self, slot: usize) -> Result<rtrb::Producer<f32>, EngineError> {
        let rate = self.info.sample_rate;
        let ring = self.controller.attach_monitor(slot, rate)?;
        self.drain_if_resting()?;
        Ok(ring)
    }

    /// See [`Controller::detach_monitor`].
    ///
    /// # Errors
    /// If the audio thread is gone.
    pub fn detach_monitor(&mut self, slot: usize) -> Result<(), EngineError> {
        self.controller.detach_monitor(slot)?;
        self.drain_if_resting()
    }

    /// Frees what the audio thread has handed back. Call it now and then: a
    /// song that is read from disk keeps a thread and its files until then.
    pub fn collect_garbage(&mut self) {
        self.controller.collect_garbage();
    }

    /// Replaces the click track (after a tempo correction).
    ///
    /// # Errors
    /// If the audio thread is gone.
    pub fn set_click(&mut self, click: ClickTrack) -> Result<(), EngineError> {
        self.controller.set_click(click)?;
        self.drain_if_resting()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.errands = None; // the thread closes the stream and ends
        if let Some(t) = self.thread.take() {
            see_off(t);
        }
    }
}

/// The answer of a thread that opens or closes a device.
pub(crate) fn answer<T>(reply: &Receiver<T>) -> Result<T, EngineError> {
    reply.recv_timeout(PATIENCE).map_err(|e| match e {
        RecvTimeoutError::Timeout => EngineError::Stuck,
        RecvTimeoutError::Disconnected => EngineError::ThreadDied,
    })
}

/// Whether the system says when each block of sound is played and was
/// captured, on one clock for output and input. Phones do (see [`clock`]).
/// There a recording is lined up with the song by these times, and what is
/// left to add is the delay of the device itself. Elsewhere the playhead and
/// the delays reported with the blocks are used.
pub const HOST_TIMES: bool = PHONE;

/// Whether the output has a look-ahead limiter. On a phone a take can be
/// turned up until its hits are far above what a device can play. It costs
/// 5 ms, which recordings make up for. Computers keep the soft clipper.
const LIMITED: bool = PHONE;

/// Where that limiter begins. A record's own peaks stay as they are.
const LIMIT_DB: f32 = -0.1;

/// Output timing measured in the audio callback.
#[derive(Debug, Default)]
struct OutputTiming {
    /// Callbacks so far.
    blocks: AtomicU64,
    latency_us: AtomicU64,
    block_frames: AtomicU64,
}

/// The processor while a stream plays it. It comes home when the stream is
/// closed, which happens on the thread that owns the stream and never in the
/// callback.
struct Lent {
    processor: Option<Processor>,
    home: Sender<Processor>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(processor) = self.processor.take() {
            let _ = self.home.send(processor);
        }
    }
}

/// The side of the engine that lives on the `joshua-audio` thread.
struct Output {
    device: cpal::Device,
    format: SampleFormat,
    config: StreamConfig,
    device_error: Arc<AtomicBool>,
    timing: Arc<OutputTiming>,
    shared: Arc<SharedState>,
    stream: Option<cpal::Stream>,
    /// Here while no stream is open.
    processor: Option<Processor>,
    home: (Sender<Processor>, Receiver<Processor>),
}

impl Output {
    fn open(
        device_id: Option<&str>,
        device_error: Arc<AtomicBool>,
        timing: Arc<OutputTiming>,
    ) -> Result<(Self, (StreamInfo, Controller)), EngineError> {
        let host = cpal::default_host();
        let device = match device_id {
            Some(id) => {
                let parsed = id.parse().map_err(|_| EngineError::NoDevice)?;
                host.device_by_id(&parsed)
            }
            None => host.default_output_device(),
        }
        .ok_or(EngineError::NoDevice)?;
        let device_name = device.description().map(|d| d.name().to_owned()).unwrap_or_else(|_| "Audio".to_owned());
        let supported = device.default_output_config().map_err(|e| EngineError::Device(e.to_string()))?;
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let device_id = device.id().ok().map(|id| id.to_string());
        let info = StreamInfo { device_id, device_name, sample_rate: config.sample_rate, channels: config.channels };
        let (controller, mut processor) = channel(usize::from(config.channels));
        if LIMITED {
            processor = processor.with_limiter(config.sample_rate);
        }
        let output = Self {
            device,
            format,
            config,
            device_error,
            timing,
            shared: Arc::clone(controller.shared()),
            stream: None,
            processor: Some(processor),
            home: mpsc::channel(),
        };
        Ok((output, (info, controller)))
    }

    /// Does what the engine asks until it is dropped.
    fn serve(mut self, errands: &Receiver<Errand>) {
        while let Ok(errand) = errands.recv() {
            match errand {
                Errand::Rest(done) => {
                    self.rest();
                    let _ = done.send(());
                }
                Errand::Resume(done) => {
                    let _ = done.send(self.resume());
                }
                Errand::Drain(done) => {
                    if let Some(processor) = &mut self.processor {
                        processor.drain_commands();
                    }
                    let _ = done.send(());
                }
            }
        }
    }

    fn rest(&mut self) {
        if self.stream.take().is_some() {
            self.processor = self.home.1.recv_timeout(Duration::from_secs(2)).ok();
        }
        // It was about the stream that is gone.
        self.device_error.store(false, Ordering::Relaxed);
    }

    fn resume(&mut self) -> Result<(), EngineError> {
        self.rest();
        let processor = self.processor.take().ok_or(EngineError::ThreadDied)?;
        match self.play(processor) {
            Ok(stream) => {
                self.stream = Some(stream);
                Ok(())
            }
            Err(e) => {
                self.processor = self.home.1.recv_timeout(Duration::from_secs(2)).ok();
                Err(e)
            }
        }
    }

    fn play(&self, processor: Processor) -> Result<cpal::Stream, EngineError> {
        let lent = Lent { processor: Some(processor), home: self.home.0.clone() };
        let stream = match self.format {
            SampleFormat::F32 => self.build::<f32>(lent)?,
            SampleFormat::F64 => self.build::<f64>(lent)?,
            SampleFormat::I16 => self.build::<i16>(lent)?,
            SampleFormat::I32 => self.build::<i32>(lent)?,
            SampleFormat::U16 => self.build::<u16>(lent)?,
            SampleFormat::I8 => self.build::<i8>(lent)?,
            SampleFormat::U8 => self.build::<u8>(lent)?,
            other => return Err(EngineError::UnsupportedFormat(other.to_string())),
        };
        stream.play().map_err(|e| EngineError::Device(e.to_string()))?;
        Ok(stream)
    }

    fn build<T: SizedSample + FromSample<f32> + 'static>(&self, mut lent: Lent) -> Result<cpal::Stream, EngineError> {
        let channels = usize::from(self.config.channels);
        let err_flag = Arc::clone(&self.device_error);
        let timing = Arc::clone(&self.timing);
        let (shared, rate) = (Arc::clone(&self.shared), self.config.sample_rate);
        let limiter_frames = lent.processor.as_ref().map_or(0, Processor::delay);
        let limiter_delay = Duration::from_secs_f64(limiter_frames as f64 / f64::from(rate.max(1)));
        let mut clock = BlockClock::new(rate);
        self.device
            .build_output_stream(
                self.config,
                move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                    let ts = info.timestamp();
                    if let Some(lat) = ts.playback.checked_duration_since(ts.callback) {
                        // With host times the limiter's delay is in `note_output`.
                        let lat = if HOST_TIMES { lat } else { lat + limiter_delay };
                        timing.latency_us.store(u64::try_from(lat.as_micros()).unwrap_or(0), Ordering::Relaxed);
                    }
                    timing.blocks.fetch_add(1, Ordering::Relaxed);
                    timing.block_frames.store((data.len() / channels.max(1)) as u64, Ordering::Relaxed);
                    let from = shared.position();
                    if let Some(processor) = &mut lent.processor {
                        processor.process(data, channels);
                    }
                    let frames = data.len() / channels.max(1);
                    if HOST_TIMES && let Some(at) = clock.leaves(&ts, frames) {
                        let at = at + i64::try_from(limiter_delay.as_nanos()).unwrap_or(0);
                        shared.note_output(from, frames, at, rate);
                    }
                },
                move |_err| err_flag.store(true, Ordering::Relaxed),
                None,
            )
            .map_err(|e| EngineError::Device(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use joshua_core::StereoBuffer;
    use joshua_core::metronome::ClickTrack;
    use joshua_core::tempo::BeatAnalysis;

    fn session(level: f32) -> Box<Session> {
        let click = ClickTrack::from_analysis(
            &BeatAnalysis {
                bpm: 120.0,
                beats: vec![],
                beats_per_bar: 4,
                downbeat_phase: 0,
                confidence: 0.0,
                variable_tempo: false,
            },
            48_000,
        );
        let track = StereoBuffer::new(48_000, vec![level; 48_000], vec![level; 48_000]).unwrap();
        Box::new(Session::new(48_000, vec![track], click))
    }

    #[test]
    fn a_phone_turns_loud_peaks_down_and_leaves_the_rest_alone() {
        let play = |level: f32, gain_db: f32| {
            let (mut ctl, proc) = channel(2);
            let mut proc = proc.with_limiter(48_000);
            ctl.load(Some(session(level))).unwrap();
            ctl.shared().channels[0].set_gain_db(gain_db);
            ctl.shared().play();
            let mut out = vec![0.0f32; 48_000];
            for block in out.chunks_mut(512) {
                proc.process_f32(block, 2);
            }
            (out, proc.delay())
        };
        let ceiling = 10f32.powf(LIMIT_DB / 20.0);
        let (loud, delay) = play(0.5, 30.0);
        assert_eq!(delay, 240, "5 ms");
        assert!(loud.iter().all(|s| s.abs() <= ceiling + 1e-6));
        let end = &loud[40_000..];
        assert!(end.iter().all(|s| (s - ceiling).abs() < 0.01), "turned down, not off: {:?}", &end[..4]);
        // As loud as a record gets: what goes in comes out.
        let (record, _) = play(0.98, 0.0);
        assert!(record[40_000..].iter().all(|s| (s - 0.98).abs() < 1e-4), "{:?}", &record[40_000..40_004]);
    }

    #[test]
    fn sessions_are_swapped_and_returned_for_off_thread_drop() {
        let (mut ctl, mut proc) = channel(2);
        ctl.load(Some(session(0.5))).unwrap();
        ctl.shared().play();
        let mut out = vec![0.0f32; 256];
        proc.process_f32(&mut out, 2);
        proc.process_f32(&mut out, 2);
        assert!((out[0] - 0.5).abs() < 1e-6);

        ctl.load(Some(session(0.25))).unwrap();
        proc.process_f32(&mut out, 2);
        assert!(ctl.garbage.pop().is_ok(), "old session returned to the controller");
    }

    #[test]
    fn converts_to_integer_device_formats() {
        let (mut ctl, mut proc) = channel(2);
        ctl.load(Some(session(0.5))).unwrap();
        ctl.shared().play();
        let mut out = vec![0i16; 20_000]; // larger than the scratch buffer
        proc.process(&mut out, 2);
        proc.process(&mut out, 2);
        assert!(out.iter().all(|s| (i32::from(*s) - 16_384).abs() < 2));
    }

    #[test]
    fn monitored_input_is_mixed_even_when_stopped_and_limited() {
        let (mut ctl, mut proc) = channel(2);
        let mut ring = ctl.attach_monitor(0, 48_000).unwrap();
        ctl.shared().monitor_gain[0].store(0.5);
        for _ in 0..4_000 {
            ring.push(0.8).unwrap();
            ring.push(-0.4).unwrap();
        }
        let mut out = vec![0.0f32; 256];
        for _ in 0..4 {
            proc.process_f32(&mut out, 2);
        }
        assert!(out.chunks(2).all(|f| (f[0] - 0.4).abs() < 1e-4 && (f[1] + 0.2).abs() < 1e-4), "{:?}", &out[..4]);
        // Hot input is softly limited, never above full scale.
        ctl.shared().monitor_gain[0].store(4.0);
        proc.process_f32(&mut out, 2);
        assert!(out.iter().all(|s| s.abs() <= 1.0) && out[0] > 0.95);
    }

    #[test]
    fn the_song_makes_way_for_an_instrument_the_interface_plays() {
        let (mut ctl, mut proc) = channel(2);
        let mut ring = ctl.attach_monitor(0, 48_000).unwrap();
        ctl.shared().monitor_gain[0].store(1.0);
        ctl.load(Some(session(0.5))).unwrap();
        ctl.shared().play();
        let mut out = vec![0.0f32; 1_024];
        proc.process_f32(&mut out, 2);
        proc.process_f32(&mut out, 2);
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6), "untouched unless asked");

        ctl.shared().cue_gain.store(0.25);
        proc.process_f32(&mut out, 2);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        assert!(left.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.002), "a slope, not a step");
        assert!(ctl.shared().master_meter[0].load() > 0.49, "the mix itself is as it was");
        proc.process_f32(&mut out, 2);
        assert!(out.iter().all(|s| (s - 0.125).abs() < 1e-6), "{:?}", &out[..4]);

        // Another instrument, that the app plays, keeps its own level.
        ctl.shared().pause();
        for _ in 0..8_000 {
            ring.push(0.4).unwrap();
        }
        for _ in 0..3 {
            proc.process_f32(&mut out, 2);
        }
        assert!(out.iter().all(|s| (s - 0.4).abs() < 1e-3), "{:?}", &out[..4]);

        // Whatever is asked for, it never gets louder than the mix.
        ctl.shared().cue_gain.store(f32::INFINITY);
        ctl.shared().play();
        for _ in 0..40 {
            proc.process_f32(&mut out, 2);
        }
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6), "{:?}", &out[..4]);
    }

    #[test]
    fn a_processor_comes_home_from_a_closed_stream_with_its_song() {
        let (mut ctl, proc) = channel(2);
        let (home, back) = mpsc::channel();
        let mut lent = Lent { processor: Some(proc), home };
        ctl.load(Some(session(0.5))).unwrap();
        ctl.shared().play();
        let mut out = vec![0.0f32; 256];
        lent.processor.as_mut().unwrap().process_f32(&mut out, 2);
        drop(lent);

        let mut proc = back.try_recv().unwrap();
        proc.process_f32(&mut out, 2);
        assert_eq!(ctl.shared().position(), 256, "it goes on where it stopped");
        // A song opened while no stream plays does not pile up in memory.
        ctl.load(Some(session(0.25))).unwrap();
        proc.drain_commands();
        assert!(ctl.garbage.pop().is_ok());
    }

    #[test]
    fn load_pauses_transport() {
        let (mut ctl, _proc) = channel(2);
        ctl.shared().play();
        ctl.load(None).unwrap();
        assert!(!ctl.shared().is_playing());
    }
}
