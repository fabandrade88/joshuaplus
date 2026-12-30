//! Looks up lyrics on LRCLIB (lrclib.net, an open lyrics database with no key
//! and time-synced lines), only when the user switches lyrics on: the song's
//! title, artist, album and length are sent, nothing else. With "download
//! lyrics automatically" on, a background worker looks up every song of the
//! library that has none yet (one request a second), and tries again later
//! when offline.
//!
//! Only the desktop app has this. The phone app shows what the user pastes: a
//! store asks for the consent of every service an app uses (App Store
//! guideline 5.2.2).

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use joshua_core::lyrics::{Lyrics, parse_lrc};
use joshua_core::project::SongProject;
use joshua_core::workspace::Workspace;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::ApiResult;
use crate::guide::{LYRICS_FILE, now, read_json, sanitise, save_lyrics};
use crate::state::{AppState, lock};

const LRCLIB: &str = "https://lrclib.net/api";
/// A recording found online this much longer or shorter is another edit.
const DURATION_TOLERANCE_SECS: f64 = 4.0;
/// A song whose lyrics were not found is looked up again after this long.
const MISS_RETRY_SECS: u64 = 14 * 24 * 3600;
/// LRCLIB bans clients that ignore its `Retry-After`. A longer one ends the
/// lookup.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(10);
/// Background pass: pause between songs, and between passes.
const PREFETCH_GAP: Duration = Duration::from_secs(1);
const PREFETCH_EVERY: Duration = Duration::from_secs(30 * 60);
/// After a network failure, try again sooner.
const PREFETCH_OFFLINE_RETRY: Duration = Duration::from_secs(5 * 60);

/// One LRCLIB record (fields we use).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(joshua_ai::tls())
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .user_agent(concat!("Joshua+/", env!("CARGO_PKG_VERSION"), " (https://github.com/fabandrade88/joshuaplus)"))
        .build()
        .into()
}

/// How long a busy server is left alone before the next try: as long as we
/// planned to, or as long as it asks for. `None`: longer than the user waits.
fn pause(planned: Duration, retry_after: Option<&str>) -> Option<Duration> {
    let asked = retry_after.and_then(|s| s.trim().parse().ok()).map_or(Duration::ZERO, Duration::from_secs);
    (asked <= MAX_RETRY_AFTER).then(|| planned.max(asked))
}

/// GET with the query; a busy server (it often is, briefly) gets two more
/// tries, a little further apart each time.
fn get(agent: &ureq::Agent, path: &str, query: &[(&str, String)]) -> Result<Option<String>, String> {
    let mut backoff = [1500u64, 4000].into_iter();
    loop {
        let mut req = agent.get(&format!("{LRCLIB}/{path}"));
        for (k, v) in query {
            req = req.query(*k, v);
        }
        let mut res = req.call().map_err(|e| e.to_string())?;
        match res.status().as_u16() {
            200 => {
                let body =
                    res.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
                return Ok(Some(body));
            }
            404 => return Ok(None),
            503 | 502 | 429 => {
                let asked = res.headers().get("retry-after").and_then(|v| v.to_str().ok());
                match backoff.next().and_then(|ms| pause(Duration::from_millis(ms), asked)) {
                    Some(wait) => std::thread::sleep(wait),
                    None => return Err("server busy".to_owned()),
                }
            }
            s => return Err(format!("HTTP {s}")),
        }
    }
}

/// "Paparazzi - triple j Like A Version" → "Paparazzi"; "Song (Live)" → "Song".
fn core_title(title: &str) -> &str {
    let cut = [" - ", " (", " ["].iter().filter_map(|s| title.find(s)).min().unwrap_or(title.len());
    title[..cut].trim()
}

/// The record that best fits the user's file: closest length, synced first.
fn pick(records: Vec<Record>, duration: f64) -> Option<Record> {
    records
        .into_iter()
        .filter(|r| r.instrumental || r.plain_lyrics.as_deref().is_some_and(|t| !t.trim().is_empty()))
        .filter(|r| r.duration <= 0.0 || (r.duration - duration).abs() <= DURATION_TOLERANCE_SECS)
        .min_by(|a, b| {
            let key = |r: &Record| (r.synced_lyrics.is_none(), ((r.duration - duration).abs() * 10.0) as i64);
            key(a).cmp(&key(b))
        })
}

/// Looks the song up on LRCLIB: exact match first, then a search.
fn fetch(project: &SongProject) -> Result<Option<Lyrics>, String> {
    let agent = agent();
    let duration = project.duration_secs;
    let artist = project.metadata.artist.clone().unwrap_or_default();
    let title = project.title.clone();
    let mut found: Option<Record> = None;
    if !artist.is_empty() {
        let mut q = vec![("track_name", title.clone()), ("artist_name", artist.clone())];
        if let Some(album) = &project.metadata.album {
            q.push(("album_name", album.clone()));
        }
        #[allow(clippy::cast_possible_truncation)]
        q.push(("duration", format!("{}", duration.round() as i64)));
        if let Some(body) = get(&agent, "get", &q)? {
            found = serde_json::from_str::<Record>(&body).ok().and_then(|r| pick(vec![r], duration));
        }
    }
    let searches: Vec<Vec<(&str, String)>> = if artist.is_empty() {
        vec![vec![("q", title.clone())], vec![("q", core_title(&title).to_owned())]]
    } else {
        vec![
            vec![("track_name", title.clone()), ("artist_name", artist.clone())],
            vec![("q", format!("{} {artist}", core_title(&title)))],
        ]
    };
    for q in searches {
        if found.is_some() {
            break;
        }
        if let Some(body) = get(&agent, "search", &q)? {
            found = pick(serde_json::from_str::<Vec<Record>>(&body).unwrap_or_default(), duration);
        }
    }
    Ok(found.map(|r| Lyrics {
        source: "lrclib".to_owned(),
        synced: r.synced_lyrics.as_deref().map(parse_lrc).unwrap_or_default(),
        plain: r.plain_lyrics.unwrap_or_default(),
        instrumental: r.instrumental,
        offset_secs: 0.0,
        checked_unix: now(),
    }))
}

/// Looks the song up and stores what was found, or that nothing was.
pub fn look_up(dir: &std::path::Path, project: &SongProject) -> Result<Option<Lyrics>, String> {
    match fetch(project)? {
        Some(l) => {
            let l = sanitise(l).map_err(|e| e.message)?;
            save_lyrics(dir, &l).map_err(|e| e.message)?;
            Ok(Some(l))
        }
        None => {
            let miss = Lyrics { source: "lrclib".to_owned(), checked_unix: now(), ..Lyrics::default() };
            save_lyrics(dir, &miss).map_err(|e| e.message)?;
            Ok(None)
        }
    }
}

/// The song has no lyrics yet, or the last lookup found none long ago.
pub fn is_due(stored: Option<&Lyrics>) -> bool {
    match stored {
        None => true,
        Some(l) => l.is_miss() && now().saturating_sub(l.checked_unix) > MISS_RETRY_SECS,
    }
}

fn wake_signal() -> &'static (Mutex<bool>, Condvar) {
    static WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
    WAKE.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

/// Asks the background worker for a pass now (new song, setting switched on).
pub fn wake() {
    let (flag, cv) = wake_signal();
    *flag.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
    cv.notify_all();
}

fn wait(timeout: Duration) {
    let (flag, cv) = wake_signal();
    let guard = flag.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut guard, _) =
        cv.wait_timeout_while(guard, timeout, |woken| !*woken).unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard = false;
}

/// One pass over the library. `Err`: the network failed, try again soon.
fn prefetch_pass(app: &AppHandle, ws: &Workspace) -> Result<(), String> {
    let songs = ws.list_songs().map_err(|e| e.to_string())?;
    for song in songs {
        if !lock(&app.state::<AppState>().settings).lyrics_auto {
            return Ok(());
        }
        let Ok(dir) = ws.song_dir(&song.id) else { continue };
        if !is_due(read_json::<Lyrics>(&dir, LYRICS_FILE).as_ref()) {
            continue;
        }
        let Ok(project) = ws.load_project(&song.id) else { continue };
        if look_up(&dir, &project)?.is_some() {
            log::info!("lyrics found for {}", song.id);
            let _ = app.emit("lyrics-ready", &song.id);
        }
        std::thread::sleep(PREFETCH_GAP);
    }
    Ok(())
}

/// Starts the background lyrics worker (idle while the setting is off).
pub fn start_prefetch(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("joshua-lyrics".into()).spawn(move || {
        // Let the app finish starting first.
        wait(Duration::from_secs(10));
        loop {
            let state = app.state::<AppState>();
            let enabled = lock(&state.settings).lyrics_auto && !state.phone;
            let next = match (enabled, state.workspace()) {
                (true, Ok(ws)) => match prefetch_pass(&app, &ws) {
                    Ok(()) => PREFETCH_EVERY,
                    Err(e) => {
                        log::info!("lyrics prefetch paused: {e}");
                        PREFETCH_OFFLINE_RETRY
                    }
                },
                _ => PREFETCH_EVERY,
            };
            wait(next);
        }
    });
    if let Err(e) = spawned {
        log::error!("could not start the lyrics worker: {e}");
    }
}

/// Download lyrics for the whole library in the background.
#[tauri::command]
pub fn set_lyrics_auto(state: State<'_, AppState>, enabled: bool) -> ApiResult<()> {
    lock(&state.settings).lyrics_auto = enabled;
    state.save_settings()?;
    if enabled {
        wake();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(duration: f64, synced: bool) -> Record {
        Record {
            duration,
            instrumental: false,
            plain_lyrics: Some("words".to_owned()),
            synced_lyrics: synced.then(|| "[00:01.00]words".to_owned()),
        }
    }

    #[test]
    fn the_closest_synced_recording_wins() {
        let got = pick(vec![rec(248.0, true), rec(216.0, false), rec(215.0, true), rec(219.0, true)], 215.5).unwrap();
        assert!((got.duration - 215.0).abs() < 1e-9 && got.synced_lyrics.is_some());
        assert!(pick(vec![rec(248.0, true)], 215.5).is_none(), "another edit of the song");
        assert!(pick(vec![Record { plain_lyrics: None, ..rec(215.0, true) }], 215.0).is_none());
    }

    /// Live lookup: `cargo test -p joshua-app lrclib -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn lrclib_finds_a_known_song() {
        let mut p: SongProject = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1, "id": "x-00000000", "title": "Paparazzi - triple j Like A Version",
            "sourceFile": "source.mp3", "sampleRate": 44100, "durationSecs": 243.2, "separator": "spectral",
            "createdUnix": 0, "analysis": {"bpm": 105.0, "beats": [], "beatsPerBar": 4, "downbeatPhase": 0, "confidence": 0.0},
            "tracks": [], "metronome": {"gainDb": 0.0, "muted": false, "countIn": false, "countInBars": 1, "sound": "woodblock"},
            "masterGainDb": 0.0
        }))
        .unwrap();
        p.metadata.artist = Some("Thornhill".to_owned());
        let l = fetch(&p).unwrap().unwrap();
        assert!(l.synced.len() > 20, "{} synced lines", l.synced.len());
        println!("{:?}", &l.synced[..3]);
    }

    #[test]
    fn a_busy_server_is_left_alone_as_long_as_it_asks() {
        let planned = Duration::from_millis(1500);
        assert_eq!(pause(planned, None), Some(planned));
        assert_eq!(pause(planned, Some("1")), Some(planned));
        assert_eq!(pause(planned, Some("7")), Some(Duration::from_secs(7)));
        assert_eq!(pause(planned, Some("120")), None);
        assert_eq!(pause(planned, Some("Wed, 30 Dec 2026 18:00:00 GMT")), Some(planned));
    }

    #[test]
    fn titles_lose_their_version_notes() {
        assert_eq!(core_title("Paparazzi - triple j Like A Version"), "Paparazzi");
        assert_eq!(core_title("Song (Live) [Remastered]"), "Song");
        assert_eq!(core_title("Plain"), "Plain");
    }
}
