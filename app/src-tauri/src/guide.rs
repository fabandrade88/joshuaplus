//! Play-along guides for the open song: lyrics for singers, chords for
//! players.
//!
//! Lyrics are what the user pastes; the desktop app also looks them up (see
//! [`crate::lyrics_lookup`]). They are kept in the song's directory
//! (`lyrics.json`). Chords never leave the machine: they are recognised from
//! the stems and kept in `chords.json`.

use std::time::{SystemTime, UNIX_EPOCH};

use joshua_core::chords::{ChordChart, detect};
use joshua_core::decode::decode_file;
use joshua_core::lyrics::{LyricLine, Lyrics, MAX_LYRICS_BYTES, parse_lrc};
use joshua_core::security::{atomic_write, resolve_within};
use joshua_core::separation::StemKind;
use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::commands::flush_and_project;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub const LYRICS_FILE: &str = "lyrics.json";
const CHORDS_FILE: &str = "chords.json";

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Keeps text and line counts sane, whatever the source.
pub fn sanitise(mut l: Lyrics) -> ApiResult<Lyrics> {
    if l.plain.len() > MAX_LYRICS_BYTES || l.synced.iter().map(|x| x.text.len()).sum::<usize>() > MAX_LYRICS_BYTES {
        return Err(ApiError::invalid("lyrics too long"));
    }
    l.plain = l.plain.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    l.offset_secs = if l.offset_secs.is_finite() { l.offset_secs.clamp(-30.0, 30.0) } else { 0.0 };
    Ok(l)
}

pub fn read_json<T: for<'de> Deserialize<'de>>(dir: &std::path::Path, name: &str) -> Option<T> {
    let path = dir.join(name);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn save_lyrics(dir: &std::path::Path, l: &Lyrics) -> ApiResult<()> {
    let bytes = serde_json::to_vec_pretty(l).map_err(|e| ApiError::new("io", e.to_string()))?;
    Ok(atomic_write(dir, LYRICS_FILE, &bytes, false)?)
}

/// The open song's lyrics: the stored ones, else (on a computer, with
/// `online`) looked up and stored. `None`: there are none.
#[tauri::command]
pub async fn get_lyrics(app: AppHandle, online: bool, refresh: Option<bool>) -> ApiResult<Option<Lyrics>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        let dir = ws.song_dir(&project.id)?;
        let stored = read_json::<Lyrics>(&dir, LYRICS_FILE);
        #[cfg(desktop)]
        if online && !state.phone && (refresh.unwrap_or(false) || crate::lyrics_lookup::is_due(stored.as_ref())) {
            return crate::lyrics_lookup::look_up(&dir, &project).map_err(|e| {
                log::info!("lyrics lookup: {e}");
                ApiError::new("offline", "could not reach the lyrics service")
            });
        }
        #[cfg(mobile)]
        let _ = (online, refresh);
        Ok(stored.filter(|l| !l.is_miss()))
    })
    .await
    .map_err(|e| ApiError::new("internal", e.to_string()))?
}

/// Lyrics typed or pasted by the user (plain text or LRC with time stamps).
#[tauri::command]
pub async fn set_lyrics(app: AppHandle, text: String) -> ApiResult<Option<Lyrics>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        let dir = ws.song_dir(&project.id)?;
        if text.trim().is_empty() {
            match std::fs::remove_file(dir.join(LYRICS_FILE)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(ApiError::new("io", e.to_string())),
            }
            return Ok(None);
        }
        let synced = parse_lrc(&text);
        let plain = if synced.is_empty() {
            text.clone()
        } else {
            synced.iter().map(|l: &LyricLine| l.text.as_str()).collect::<Vec<_>>().join("\n")
        };
        let l = sanitise(Lyrics {
            source: "user".to_owned(),
            synced,
            plain,
            instrumental: false,
            offset_secs: 0.0,
            checked_unix: now(),
        })?;
        save_lyrics(&dir, &l)?;
        Ok(Some(l))
    })
    .await
    .map_err(|e| ApiError::new("internal", e.to_string()))?
}

/// Shifts the synced lines (seconds), when they run early or late.
#[tauri::command]
pub async fn set_lyrics_offset(app: AppHandle, offset_secs: f64) -> ApiResult<Option<Lyrics>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        let dir = ws.song_dir(&project.id)?;
        let Some(mut l) = read_json::<Lyrics>(&dir, LYRICS_FILE).filter(|l| !l.is_miss()) else { return Ok(None) };
        l.offset_secs = offset_secs;
        let l = sanitise(l)?;
        save_lyrics(&dir, &l)?;
        Ok(Some(l))
    })
    .await
    .map_err(|e| ApiError::new("internal", e.to_string()))?
}

/// The open song's chord chart, recognised from its stems (once per beat
/// grid; kept in `chords.json`).
#[tauri::command]
pub async fn get_chords(app: AppHandle) -> ApiResult<ChordChart> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (ws, project, _) = flush_and_project(&state)?;
        let dir = ws.song_dir(&project.id)?;
        if let Some(chart) = read_json::<ChordChart>(&dir, CHORDS_FILE).filter(|c| c.is_current(&project.analysis)) {
            return Ok(chart);
        }
        let limits = *ws.limits();
        let (mut harmony, mut bass, mut rate) = (Vec::<f32>::new(), Vec::<f32>::new(), project.sample_rate);
        let mut add = |target: &mut Vec<f32>, file: &str| -> ApiResult<()> {
            let buffer = decode_file(&resolve_within(&dir, file)?, &limits)?;
            rate = buffer.sample_rate();
            let mono = buffer.to_mono();
            if target.len() < mono.len() {
                target.resize(mono.len(), 0.0);
            }
            for (o, x) in target.iter_mut().zip(mono) {
                *o += x;
            }
            Ok(())
        };
        let harmonic: Vec<_> =
            project.tracks.iter().filter(|t| !matches!(t.stem, StemKind::Drums | StemKind::Vocals)).collect();
        for t in &harmonic {
            if t.stem == StemKind::Bass {
                add(&mut bass, &t.file)?;
            } else {
                add(&mut harmony, &t.file)?;
            }
        }
        if harmony.is_empty() {
            // No separated instruments: the whole record.
            add(&mut harmony, &project.source_file)?;
        }
        let chart = detect(&harmony, &bass, rate, &project.analysis, project.duration_secs);
        let bytes = serde_json::to_vec(&chart).map_err(|e| ApiError::new("io", e.to_string()))?;
        atomic_write(&dir, CHORDS_FILE, &bytes, false)?;
        Ok(chart)
    })
    .await
    .map_err(|e| ApiError::new("internal", e.to_string()))?
}
