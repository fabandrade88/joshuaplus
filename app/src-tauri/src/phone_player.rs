//! What the phone app does while a song plays and nobody looks at it.
//!
//! The interface sleeps as soon as the phone is locked, so everything playing
//! needs happens here, on a thread of its own: the lock screen and its
//! buttons, the next song of the list, and the sound output, which is open
//! only while something is heard. An open output keeps the app running in the
//! background, and Apple allows that for playing only (App Review Guideline
//! 2.5.4).

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use joshua_core::security::is_valid_song_id;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{self, SongView};
use crate::error::{ApiError, ApiResult};
use crate::native::{self, NowPlaying, RemoteCommand};
use crate::recorder::is_recording;
use crate::state::{AppState, lock};

/// How often the lock screen and the output are compared with the player.
const CHECK_EVERY: Duration = Duration::from_millis(200);
/// The output stays open this long after the sound stopped, so that a short
/// pause is not a restart.
const REST_AFTER: Duration = Duration::from_secs(2);
/// An output that has delivered nothing for this long is dead, and is opened
/// again. One that still plays never is, whatever errors it reports: a gap
/// would ruin a take.
const DEAD_AFTER: Duration = Duration::from_secs(1);
/// A new output may need longer for its first sound (Bluetooth headphones
/// that wake up). Opening it once more would only start the wait again.
const DEAD_FROM_THE_START: Duration = Duration::from_secs(5);
/// Longer than this, the user notices that the sound output has to open.
const SLOW_OUTPUT: Duration = Duration::from_millis(500);
/// The system counts the seconds on the lock screen by itself. Further off
/// than this, the song was moved.
const MAX_DRIFT_SECS: f64 = 1.0;
/// "Previous" goes back to the start of the song, unless it just started.
const RESTART_AFTER_SECS: f64 = 3.0;
/// Most songs in a list.
const MAX_QUEUE: usize = 20_000;
/// Songs that cannot be opened are skipped, but not a whole library of them.
const MAX_SKIPPED: usize = 5;

/// What wakes the player thread.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Message {
    Remote(RemoteCommand),
    /// The song played to its end.
    Ended,
    /// Something started to play.
    Started,
}

/// The part of the phone player that other threads reach. On the desktop
/// nobody listens and nothing happens.
#[derive(Debug, Default)]
pub struct PhonePlayer {
    inbox: Mutex<Option<Sender<Message>>>,
    queue: Mutex<Queue>,
    /// The system's sound is prepared for recording.
    recording: AtomicBool,
    /// The output stays open although nothing plays, so that a take starts
    /// at once.
    ready: AtomicBool,
}

impl PhonePlayer {
    /// To be called after everything that starts to play: opens the sound
    /// output at once if it rests. Without the call it still opens, up to
    /// [`CHECK_EVERY`] later.
    pub fn started(&self) {
        self.send(Message::Started);
    }

    pub fn ended(&self) {
        self.send(Message::Ended);
    }

    /// Afterwards the output rests until something plays, or until
    /// [`PhonePlayer::keep_output_open`].
    pub fn set_recording(&self, on: bool) {
        self.recording.store(on, Ordering::Relaxed);
        self.ready.store(false, Ordering::Relaxed);
    }

    /// Opens the output while the system's sound is prepared for recording.
    /// To be called once the song is loaded: the engine that plays it must
    /// not be replaced while the system opens its output.
    pub fn keep_output_open(&self) {
        self.ready.store(self.recording.load(Ordering::Relaxed), Ordering::Relaxed);
        self.started();
    }

    fn send(&self, message: Message) {
        if let Some(inbox) = lock(&self.inbox).as_ref() {
            let _ = inbox.send(message);
        }
    }
}

/// The songs of the list being played, in order.
#[derive(Debug, Default)]
struct Queue {
    songs: Vec<String>,
    auto_advance: bool,
}

impl Queue {
    fn place(&self, id: &str) -> Option<usize> {
        self.songs.iter().position(|s| s == id)
    }

    fn after(&self, id: &str) -> &[String] {
        self.place(id).map_or(&[], |i| &self.songs[i + 1..])
    }

    fn before(&self, id: &str) -> Option<&String> {
        self.songs.get(self.place(id)?.checked_sub(1)?)
    }
}

/// Tells the player which songs come before and after the open one, and
/// whether to go on by itself when a song ends.
#[tauri::command]
pub fn set_play_queue(state: State<'_, AppState>, songs: Vec<String>, auto_advance: bool) -> ApiResult<()> {
    if !state.phone || songs.len() > MAX_QUEUE || !songs.iter().all(|id| is_valid_song_id(id)) {
        return Err(ApiError::invalid("not a list of songs"));
    }
    *lock(&state.player.queue) = Queue { songs, auto_advance };
    Ok(())
}

/// The song that is open now. It is not always the one the interface opened:
/// the list goes on while the phone is locked. Not on the main thread, which
/// must not wait for the engine.
#[tauri::command(async)]
pub fn current_song(state: State<'_, AppState>) -> ApiResult<Option<SongView>> {
    let Some(project) = lock(&state.current).as_ref().map(|s| s.project.clone()) else { return Ok(None) };
    let audio_ready = lock(&state.engine).is_some();
    // A phone shows no waveforms.
    Ok(Some(commands::song_view(&state.workspace()?, project, Vec::new(), audio_ready)))
}

pub fn start(app: AppHandle) {
    let (tx, rx) = channel();
    *lock(&app.state::<AppState>().player.inbox) = Some(tx.clone());
    let spawned = std::thread::Builder::new().name("joshua-phone-player".into()).spawn(move || {
        if let Err(e) = native::on_remote_command(&app, move |c| {
            let _ = tx.send(Message::Remote(c));
        }) {
            log::error!("no lock screen: {e}");
        }
        run(&app, &rx);
    });
    if let Err(e) = spawned {
        log::error!("could not start the phone player: {e}");
    }
}

fn run(app: &AppHandle, inbox: &Receiver<Message>) {
    let state = app.state::<AppState>();
    let mut output = Output::default();
    let mut lock_screen = LockScreen::default();
    loop {
        let message = match inbox.recv_timeout(CHECK_EVERY) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // A button on the lock screen wakes an app that iOS had suspended,
        // and would suspend again before the output is open.
        let awake = message.filter(|m| *m != Message::Started).map(|_| native::stay_awake(app));
        if let Some(message) = message {
            output.follow(message);
            if let Err(e) = follow(app, &state, message, inbox) {
                log::warn!("could not follow {message:?}: {e}");
            }
        }
        output.check(app, &state);
        lock_screen.check(app, &state);
        drop(awake);
    }
}

fn follow(app: &AppHandle, state: &State<'_, AppState>, message: Message, inbox: &Receiver<Message>) -> ApiResult<()> {
    let playing = state.shared().is_ok_and(|s| s.is_playing());
    // A take is one straight pass through the song. It can be cut short, for
    // example by a phone call, and the recording ends with it.
    let recording = is_recording(state) || state.player.recording.load(Ordering::Relaxed);
    if recording && !may_interrupt_a_take(message, playing) {
        return Ok(());
    }
    let command = match message {
        Message::Started => return Ok(()),
        Message::Ended if !lock(&state.player.queue).auto_advance => return Ok(()),
        Message::Ended => return go_to_next(app, state, true, inbox),
        Message::Remote(RemoteCommand::Toggle) if playing => RemoteCommand::Pause,
        Message::Remote(RemoteCommand::Toggle) => RemoteCommand::Play,
        Message::Remote(command) => command,
    };
    match command {
        RemoteCommand::Play | RemoteCommand::Toggle => commands::play(state.clone()),
        RemoteCommand::Pause => commands::pause(state.clone()),
        RemoteCommand::Seek(seconds) => commands::seek(state.clone(), seconds.max(0.0)),
        RemoteCommand::Next => go_to_next(app, state, playing, inbox),
        RemoteCommand::Previous => {
            let just_started = open_song(state).filter(|(_, position)| *position <= RESTART_AFTER_SECS);
            let previous = just_started.and_then(|(id, _)| lock(&state.player.queue).before(&id).cloned());
            match previous {
                Some(id) => open(app, state, &id, playing, inbox),
                None => commands::seek(state.clone(), 0.0),
            }
        }
    }
}

fn may_interrupt_a_take(message: Message, playing: bool) -> bool {
    match message {
        Message::Remote(RemoteCommand::Pause) => true,
        Message::Remote(RemoteCommand::Toggle) => playing,
        _ => false,
    }
}

/// Id and position of the open song.
fn open_song(state: &AppState) -> Option<(String, f64)> {
    let position = state.shared().ok()?.position();
    let current = lock(&state.current);
    let song = current.as_ref()?;
    Some((song.project.id.clone(), position as f64 / f64::from(song.session_rate.max(1))))
}

fn go_to_next(app: &AppHandle, state: &AppState, play: bool, inbox: &Receiver<Message>) -> ApiResult<()> {
    let Some((id, _)) = open_song(state) else { return Ok(()) };
    let next: Vec<String> = lock(&state.player.queue).after(&id).iter().take(MAX_SKIPPED).cloned().collect();
    let mut result = Ok(());
    for id in &next {
        result = open(app, state, id, play, inbox);
        if result.is_ok() {
            break;
        }
    }
    result
}

/// Opens a song like the interface does, and tells it to show that song.
fn open(app: &AppHandle, state: &AppState, id: &str, play: bool, inbox: &Receiver<Message>) -> ApiResult<()> {
    commands::load_song_blocking(app, id)?;
    let _ = app.emit("song-changed", id);
    // Pressed while the song was loading: it stays silent.
    let paused = inbox.try_iter().any(|m| matches!(m, Message::Remote(RemoteCommand::Pause | RemoteCommand::Toggle)));
    // The user may have opened yet another one meanwhile.
    let still_open = open_song(state).is_some_and(|(open, _)| open == id);
    if play && !paused && still_open { commands::start_playback(state) } else { Ok(()) }
}

/// Opens the sound output when something is to be heard and closes it
/// afterwards.
#[derive(Debug, Default)]
struct Output {
    /// The system was told that the output is open. The engine may have
    /// closed it since, for example to change to recording.
    announced: bool,
    last_needed: Option<Instant>,
    pulse: Option<Pulse>,
    /// iOS did not let the app play. Only playing tries again.
    refused: bool,
}

/// What was heard of the open output.
#[derive(Debug, Clone, Copy)]
struct Pulse {
    /// The engine's heartbeat, and when it last moved.
    beat: u64,
    moved: Instant,
    /// It moved since the output was opened.
    started: bool,
}

impl Pulse {
    /// Takes in the heartbeat of this moment.
    fn feel(last: Option<Self>, beat: u64, now: Instant) -> Self {
        match last {
            Some(last) if last.beat == beat => last,
            _ => Self { beat, moved: now, started: last.is_some() },
        }
    }

    fn is_dead(&self, now: Instant) -> bool {
        let patience = if self.started { DEAD_AFTER } else { DEAD_FROM_THE_START };
        now.duration_since(self.moved) > patience
    }
}

impl Output {
    fn follow(&mut self, message: Message) {
        match message {
            Message::Started => self.refused = false,
            // Headphones were unplugged or a call came in: the old output is
            // of no use, so it is closed without waiting.
            Message::Remote(RemoteCommand::Pause) => self.last_needed = None,
            _ => {}
        }
    }

    fn check(&mut self, app: &AppHandle, state: &AppState) {
        let Some((resting, beat)) = lock(&state.engine).as_ref().map(|e| (e.is_resting(), e.heartbeat())) else {
            return;
        };
        let playing = state.shared().is_ok_and(|s| s.is_playing());
        let needed = playing || (is_listening(state) && !self.refused);
        if needed {
            self.last_needed = Some(Instant::now());
        }
        let now = Instant::now();
        let pulse = Pulse::feel(self.pulse, beat, now);
        self.pulse = Some(pulse);
        let idle = self.last_needed.is_none_or(|t| t.elapsed() > REST_AFTER);
        if needed && (resting || pulse.is_dead(now)) {
            self.open(app, state);
        } else if !needed && idle && (self.announced || !resting) {
            self.announced = false;
            if let Err(e) = close_output(app, state) {
                log::warn!("could not close the sound output: {e}");
            }
        }
    }

    fn open(&mut self, app: &AppHandle, state: &AppState) {
        let asked = Instant::now();
        let opened = open_output(app, state);
        if asked.elapsed() > SLOW_OUTPUT {
            log::warn!("the sound output took {} ms to open", asked.elapsed().as_millis());
        }
        self.announced = true;
        self.pulse = None;
        self.refused = opened.is_err();
        if let Err(e) = opened {
            // For example during a phone call. The user can try again.
            log::warn!("could not open the sound output: {e}");
            if let Ok(shared) = state.shared() {
                shared.pause();
            }
        }
    }
}

/// The output is needed although no song plays: to hear an input, or to start
/// a take without a delay. Not with the phone locked: nothing but playing may
/// keep the app running then.
fn is_listening(state: &AppState) -> bool {
    let monitored = state.shared().is_ok_and(|s| s.monitor_gain.iter().any(|gain| gain.load() > 0.0));
    (monitored || state.player.ready.load(Ordering::Relaxed)) && !native::in_background()
}

// Neither of these holds the engine while iOS answers: iOS may need the main
// thread for that, and the main thread may be waiting for the engine.

fn open_output(app: &AppHandle, state: &AppState) -> ApiResult<()> {
    native::set_output(app, true)?;
    if let Some(engine) = lock(&state.engine).as_mut() {
        engine.resume()?;
    }
    Ok(())
}

fn close_output(app: &AppHandle, state: &AppState) -> ApiResult<()> {
    if let Some(engine) = lock(&state.engine).as_mut() {
        engine.rest()?;
    }
    native::set_output(app, false)
}

/// Keeps the lock screen in step. It shows a song from the first time one is
/// played until none is open.
#[derive(Debug, Default)]
struct LockScreen {
    shown: Option<Shown>,
    has_next: bool,
}

#[derive(Debug, Clone)]
struct Shown {
    song_id: String,
    song: NowPlaying,
    since: Instant,
}

impl Shown {
    /// Whether the lock screen says the same by itself at `now`.
    fn covers(&self, song: &NowPlaying, now: Instant) -> bool {
        let passed = if self.song.playing { now.duration_since(self.since).as_secs_f64() } else { 0.0 };
        let position_secs = self.song.position_secs + passed * f64::from(self.song.speed);
        let same = NowPlaying { position_secs: song.position_secs, ..self.song.clone() } == *song;
        same && (position_secs - song.position_secs).abs() <= MAX_DRIFT_SECS
    }
}

impl LockScreen {
    fn check(&mut self, app: &AppHandle, state: &AppState) {
        let now = Instant::now();
        let open = self.open(state);
        let unchanged = match (&self.shown, &open) {
            (None, None) => true,
            (Some(shown), Some((_, song))) => shown.covers(song, now),
            _ => false,
        };
        if !unchanged {
            if let Err(e) = native::set_now_playing(app, open.as_ref().map(|(_, song)| song)) {
                log::warn!("could not update the lock screen: {e}");
            }
            self.shown = open.map(|(song_id, song)| Shown { song_id, song, since: now });
        }
        let id = self.shown.as_ref().map(|s| s.song_id.as_str());
        let has_next = id.is_some_and(|id| !lock(&state.player.queue).after(id).is_empty());
        if has_next != self.has_next {
            self.has_next = has_next;
            if let Err(e) = native::set_has_next(app, has_next) {
                log::warn!("could not update the lock screen: {e}");
            }
        }
    }

    /// The open song, unless nothing was played yet.
    fn open(&self, state: &AppState) -> Option<(String, NowPlaying)> {
        let shared = state.shared().ok()?;
        let playing = shared.is_playing();
        if !playing && self.shown.is_none() {
            return None;
        }
        let current = lock(&state.current);
        let open = current.as_ref()?;
        let project = &open.project;
        let song = NowPlaying {
            title: project.title.clone(),
            artist: project.metadata.artist.clone(),
            cover: self.cover(state, &project.id, project.has_cover),
            duration_secs: project.duration_secs,
            position_secs: shared.position() as f64 / f64::from(open.session_rate.max(1)),
            speed: shared.speed(),
            playing,
        };
        Some((project.id.clone(), song))
    }

    /// Looked up once per song.
    fn cover(&self, state: &AppState, song_id: &str, has_cover: bool) -> Option<PathBuf> {
        match &self.shown {
            Some(shown) if shown.song_id == song_id => shown.song.cover.clone(),
            _ if has_cover => state.workspace().ok()?.cover_path(song_id, false).ok().flatten(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(songs: &[&str]) -> Queue {
        Queue { songs: songs.iter().map(|s| (*s).to_owned()).collect(), auto_advance: true }
    }

    #[test]
    fn a_new_output_gets_more_time_than_one_that_stopped() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // Headphones that need three seconds to wake up are not cut off.
        let opened = Pulse::feel(None, 40, at(0));
        assert!(!Pulse::feel(Some(opened), 40, at(3_000)).is_dead(at(3_000)));
        assert!(Pulse::feel(Some(opened), 40, at(5_100)).is_dead(at(5_100)));
        // A stream that played and stands still is.
        let playing = Pulse::feel(Some(opened), 41, at(3_200));
        assert!(!playing.is_dead(at(4_000)));
        assert!(Pulse::feel(Some(playing), 41, at(4_300)).is_dead(at(4_300)));
    }

    #[test]
    fn a_list_knows_what_comes_before_and_after() {
        let q = queue(&["a", "b", "c"]);
        assert_eq!(q.after("a"), ["b", "c"]);
        assert!(q.after("c").is_empty());
        assert_eq!(q.before("b").map(String::as_str), Some("a"));
        assert_eq!(q.before("a"), None);
        // A song that is not in the list plays alone.
        assert!(q.after("x").is_empty());
        assert_eq!(q.before("x"), None);
    }

    #[test]
    fn nothing_but_a_pause_gets_into_a_take() {
        let remote = Message::Remote;
        assert!(may_interrupt_a_take(remote(RemoteCommand::Pause), true));
        assert!(may_interrupt_a_take(remote(RemoteCommand::Toggle), true));
        // It would start the song again in the middle of the recording.
        assert!(!may_interrupt_a_take(remote(RemoteCommand::Toggle), false));
        for command in [RemoteCommand::Play, RemoteCommand::Next, RemoteCommand::Previous, RemoteCommand::Seek(1.0)] {
            assert!(!may_interrupt_a_take(remote(command), true), "{command:?}");
        }
        assert!(!may_interrupt_a_take(Message::Ended, false));
    }

    #[test]
    fn the_lock_screen_changes_only_when_it_would_be_wrong() {
        let start = Instant::now();
        let at = |secs: f64| start + Duration::from_secs_f64(secs);
        let song = NowPlaying {
            title: "Asa Branca".into(),
            artist: None,
            cover: None,
            duration_secs: 180.0,
            position_secs: 10.0,
            speed: 1.0,
            playing: true,
        };
        let shown = Shown { song_id: "a".into(), song: song.clone(), since: start };
        let with = |position_secs: f64, playing: bool| NowPlaying { position_secs, playing, ..song.clone() };
        assert!(shown.covers(&with(40.2, true), at(30.0)), "it counts by itself");
        assert!(!shown.covers(&with(90.0, true), at(30.0)), "the user jumped");
        assert!(!shown.covers(&with(10.0, true), at(4.0)), "a loop or a count-in held it back");
        assert!(!shown.covers(&with(40.0, false), at(30.0)), "paused");
        let renamed = NowPlaying { title: "Assum Preto".into(), ..with(40.0, true) };
        assert!(!shown.covers(&renamed, at(30.0)));
        let slow = |position_secs: f64| NowPlaying { speed: 0.5, ..with(position_secs, true) };
        assert!(!shown.covers(&slow(25.0), at(15.0)), "it counts at another speed from now on");
        let slower = Shown { song: slow(10.0), ..shown.clone() };
        assert!(slower.covers(&slow(25.0), at(30.0)) && !slower.covers(&slow(40.0), at(30.0)));
        let paused = Shown { song: with(10.0, false), ..shown };
        assert!(paused.covers(&with(10.0, false), at(3_600.0)));
    }
}
