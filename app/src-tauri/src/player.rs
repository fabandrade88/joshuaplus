//! Turns a song project into an engine session.

use joshua_core::decode::decode_file;
use joshua_core::metronome::ClickTrack;
use joshua_core::mixer::{MAX_TRACKS, METRONOME, Session, SharedState};
use joshua_core::peaks::compute_peaks;
use joshua_core::project::SongProject;
use joshua_core::resample::resample;
use joshua_core::security::resolve_within;
use joshua_core::separation::StemKind;
use joshua_core::stream::{Stream, StreamTrack};
use joshua_core::takes::heard_from_secs;
use joshua_core::workspace::Workspace;
use joshua_core::{Result, StereoBuffer};

/// Waveform resolution sent to the UI.
pub const PEAK_BUCKETS: usize = 2_000;

/// The session of a song and, on a computer, the waveforms of its tracks. A
/// phone has no memory to spare and shows no waveforms: it reads the song
/// from disk while it plays.
pub fn open_session(
    ws: &Workspace,
    project: &SongProject,
    target_rate: u32,
    phone: bool,
) -> Result<(Session, Vec<Vec<u8>>)> {
    if phone {
        Ok((stream_session(ws, project, target_rate)?, Vec::new()))
    } else {
        build_session(ws, project, target_rate)
    }
}

/// Opens the files of a song without decoding them. Sounds the same as
/// [`build_session`].
fn stream_session(ws: &Workspace, project: &SongProject, target_rate: u32) -> Result<Session> {
    let song_dir = ws.song_dir(&project.id)?;
    let limits = ws.limits();
    // The import measured the whole song; instruments know their own length.
    let expected = (!project.is_separated()).then_some(project.duration_secs);
    let mut tracks = Vec::with_capacity(project.tracks.len() + project.takes.len());
    for track in project.tracks.iter().take(MAX_TRACKS) {
        let path = resolve_within(&song_dir, &track.file)?;
        tracks.push(StreamTrack::open(&path, limits, target_rate, expected)?);
    }
    let stems = tracks.len();
    let mut steady: Vec<bool> = project.tracks.iter().take(stems).map(|t| t.stem == StemKind::Drums).collect();
    let length = tracks.iter().map(StreamTrack::frames).max().unwrap_or(0);
    let rate = f64::from(target_rate);
    // As in `load_takes`: one that cannot be read is silent.
    for take in project.takes.iter().take(MAX_TRACKS - stems) {
        let opened = resolve_within(&song_dir, &take.file)
            .and_then(|path| StreamTrack::open(&path, limits, target_rate, None))
            .map(|t| {
                t.placed(
                    (heard_from_secs(&song_dir, take, limits) * rate) as i64,
                    (project.duration_secs * rate) as u64,
                )
            });
        let mut track = opened.unwrap_or_else(|e| {
            log::warn!("take {} unavailable: {e}", take.id);
            StreamTrack::silent()
        });
        steady.push(track.are_drums(target_rate));
        tracks.push(track);
    }
    let click = ClickTrack::from_analysis(&project.analysis, target_rate);
    let session = Session::from_disk(target_rate, Stream::start(tracks, length)?, stems, click);
    // Drums stay as they are when the song gets another key.
    Ok(session.for_practice(|track| steady.get(track) == Some(&true)))
}

/// Decodes all stems in parallel, resamples them to `target_rate` and builds
/// the click track. Returns the session and per-track waveform peaks.
pub fn build_session(ws: &Workspace, project: &SongProject, target_rate: u32) -> Result<(Session, Vec<Vec<u8>>)> {
    let song_dir = ws.song_dir(&project.id)?;
    let limits = *ws.limits();
    // Decode at most 3 stems at once: bounds peak memory on long songs and
    // tampered projects while keeping most of the speed-up.
    let decode = |track: &joshua_core::project::TrackSettings| -> Result<(StereoBuffer, Vec<u8>)> {
        let path = resolve_within(&song_dir, &track.file)?;
        let buffer = decode_file(&path, &limits)?;
        let peaks = compute_peaks(&buffer, PEAK_BUCKETS);
        Ok((resample(buffer, target_rate)?, peaks))
    };
    let tracks_in: Vec<_> = project.tracks.iter().take(MAX_TRACKS).collect();
    let mut results: Vec<Result<(StereoBuffer, Vec<u8>)>> = Vec::with_capacity(tracks_in.len());
    for batch in tracks_in.chunks(3) {
        let batch_results: Vec<_> = std::thread::scope(|scope| {
            let handles: Vec<_> = batch.iter().map(|t| scope.spawn(|| decode(t))).collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err(joshua_core::CoreError::Decode("worker panicked".into()))))
                .collect()
        });
        results.extend(batch_results);
    }
    let mut tracks = Vec::with_capacity(results.len());
    let mut peaks = Vec::with_capacity(results.len());
    for r in results {
        let (buffer, p) = r?;
        tracks.push(buffer);
        peaks.push(p);
    }
    let takes = load_takes(&song_dir, project, &limits, target_rate)?;
    let click = ClickTrack::from_analysis(&project.analysis, target_rate);
    Ok((Session::with_takes(target_rate, tracks, takes, click), peaks))
}

/// Decodes the song's takes, resampled to `target_rate` and padded with
/// silence up to their offset, so they line up with the stems (one that was
/// moved to before the song loses its beginning). A missing or
/// broken take becomes silence (keeping channel indices stable) instead of
/// failing the whole song.
fn load_takes(
    song_dir: &std::path::Path,
    project: &SongProject,
    limits: &joshua_core::security::Limits,
    target_rate: u32,
) -> Result<Vec<StereoBuffer>> {
    let song_len = (project.duration_secs * f64::from(target_rate)) as usize;
    let mut out = Vec::with_capacity(project.takes.len());
    for take in &project.takes {
        let decoded = resolve_within(song_dir, &take.file)
            .and_then(|p| decode_file(&p, limits))
            .and_then(|b| resample(b, target_rate));
        let buffer = match decoded {
            Ok(b) => b,
            Err(e) => {
                log::warn!("take {} unavailable: {e}", take.id);
                out.push(StereoBuffer::silent(target_rate, 1)?);
                continue;
            }
        };
        let from = heard_from_secs(song_dir, take, limits) * f64::from(target_rate);
        let (offset, skip) = ((from.max(0.0) as usize).min(song_len), (-from).max(0.0) as usize);
        let (_, l, r) = buffer.into_parts();
        let keep = song_len.saturating_sub(offset).min(l.len().saturating_sub(skip));
        let pad = |src: &[f32]| {
            let mut v = vec![0.0f32; offset];
            v.extend(src.iter().skip(skip).take(keep));
            v
        };
        out.push(StereoBuffer::new(target_rate, pad(&l), pad(&r))?);
    }
    Ok(out)
}
/// Pushes the project's mixer settings into the real-time controls.
pub fn apply_mix(shared: &SharedState, project: &SongProject) {
    for (i, ch) in shared.channels.iter().enumerate().take(MAX_TRACKS) {
        match project.tracks.get(i) {
            Some(t) => {
                ch.set_gain_db(t.gain_db);
                ch.set_pan(t.pan);
                ch.set_mute(t.muted);
                ch.set_solo(t.solo);
                ch.set_send(0.0);
            }
            None => {
                ch.set_gain_db(0.0);
                ch.set_pan(0.0);
                ch.set_mute(false);
                ch.set_solo(false);
                ch.set_send(0.0);
            }
        }
    }
    let stems = project.tracks.len().min(MAX_TRACKS);
    for (j, t) in project.takes.iter().enumerate() {
        if let Some(ch) = shared.channels.get(stems + j).filter(|_| stems + j < MAX_TRACKS) {
            ch.set_gain_db(t.gain_db);
            ch.set_pan(t.pan);
            ch.set_mute(t.muted);
            ch.set_solo(t.solo);
            ch.set_send(t.room);
            ch.set_tone(&t.heard_tone());
        }
    }
    let click = &shared.channels[METRONOME];
    click.set_gain_db(project.metronome.gain_db);
    click.set_mute(project.metronome.muted);
    click.set_pan(0.0);
    shared.set_click_voice(project.metronome.sound.index());
    shared.song_bus.set_gain_db(project.song_gain_db);
    shared.song_bus.set_mute(project.song_muted);
    shared.master_gain.store(joshua_core::audio::db_to_gain(project.master_gain_db));
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::AtomicBool;

    use joshua_core::export::render_mix;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::project::TakeSettings;
    use joshua_core::security::Limits;
    use joshua_core::separation::spectral::SpectralSeparator;
    use joshua_core::separation::{Separator, StemFormat};
    use joshua_core::wav::write_stereo_wav;

    use super::*;

    fn noise(rate: u32, secs: u32) -> StereoBuffer {
        let mut seed = 7u32;
        let mut side = || {
            let mut next = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 65_536.0 * 0.4 - 0.2
            };
            (0..rate * secs).map(|_| next()).collect()
        };
        let (left, right) = (side(), side());
        StereoBuffer::new(rate, left, right).unwrap()
    }

    fn take(n: u32, offset_secs: f64) -> TakeSettings {
        let json = format!(
            r#"{{"id":"take-{n}","name":"Take {n}","file":"takes/{n}.wav","offsetSecs":{offset_secs},"createdUnix":1,
                "gainDb":-3.0,"pan":0.2,"muted":false,"solo":false,"room":0.5}}"#
        );
        serde_json::from_str(&json).unwrap()
    }

    fn import(ws: &Workspace, file: &Path, separator: Option<&dyn Separator>) -> SongProject {
        let opts = ImportOptions {
            separator,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &AtomicBool::new(false),
        };
        import_song(ws, file, &opts).unwrap()
    }

    /// The whole song as it comes out of the mixer.
    fn heard(ws: &Workspace, project: &SongProject, rate: u32, phone: bool) -> Vec<f32> {
        let (session, peaks) = open_session(ws, project, rate, phone).unwrap();
        assert_eq!(peaks.len(), if phone { 0 } else { project.tracks.len() });
        let (mut out, end) = (vec![session.tracks() as f32, session.stems as f32], session.length);
        let mut sink = |l: &[f32], r: &[f32]| {
            out.extend(l.iter().chain(r));
            Ok(())
        };
        let mix = |shared: &SharedState| apply_mix(shared, project);
        render_mix(Box::new(session), &mix, 0, end, &mut sink, &|_| {}, &AtomicBool::new(false)).unwrap();
        out
    }

    #[test]
    fn a_song_sounds_the_same_on_a_phone_and_on_a_computer() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let wav = dir.path().join("song.wav");
        write_stereo_wav(&wav, &noise(44_100, 4)).unwrap();
        let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/joshua-core/tests/fixtures/tiny.mp3");
        for mut project in
            [import(&ws, &wav, Some(&SpectralSeparator::default())), import(&ws, &wav, None), import(&ws, &mp3, None)]
        {
            let takes = ws.song_dir(&project.id).unwrap().join("takes");
            std::fs::create_dir_all(&takes).unwrap();
            write_stereo_wav(&takes.join("1.wav"), &noise(48_000, 3)).unwrap();
            write_stereo_wav(&takes.join("3.wav"), &noise(44_100, 1)).unwrap();
            // The second one is missing, the first one outlasts the song.
            project.takes = vec![take(1, 1.7), take(2, 0.0), take(3, 0.0001)];
            for rate in [44_100, 48_000] {
                let (computer, phone) = (heard(&ws, &project, rate, false), heard(&ws, &project, rate, true));
                assert!(computer.iter().skip(2).any(|s| s.abs() > 0.05));
                assert!(computer == phone, "{} at {rate} Hz", project.source_file);
            }
        }
    }

    #[test]
    fn in_another_key_recorded_drums_stay_as_they_are() {
        const RATE: u32 = 48_000;
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let wav = dir.path().join("song.wav");
        write_stereo_wav(&wav, &noise(RATE, 6)).unwrap();
        let mut project = import(&ws, &wav, None);
        let takes = ws.song_dir(&project.id).unwrap().join("takes");
        std::fs::create_dir_all(&takes).unwrap();
        let hiss = noise(RATE, 6);
        let decay = |i: usize, every: usize, by: f32| (-((i % every) as f32) / RATE as f32 * by).exp();
        let drums = hiss.left().iter().enumerate().map(|(i, s)| s * decay(i, 9_600, 40.0)).collect();
        let chord =
            |i: usize| [1_400.0, 2_100.0, 2_800.0].map(|w: f32| (i as f32 / RATE as f32 * w).sin()).iter().sum::<f32>();
        let guitar = (0..RATE as usize * 6).map(|i| 0.2 * decay(i, 24_000, 3.0) * chord(i)).collect();
        write_stereo_wav(&takes.join("1.wav"), &StereoBuffer::from_mono(RATE, drums).unwrap()).unwrap();
        write_stereo_wav(&takes.join("2.wav"), &StereoBuffer::from_mono(RATE, guitar).unwrap()).unwrap();
        project.takes = vec![take(1, 0.0), take(2, 0.0)];

        let alone = |channel: usize, key: i32| {
            let (session, _) = open_session(&ws, &project, RATE, true).unwrap();
            let (mut out, end) = (Vec::new(), session.length);
            let mut sink = |l: &[f32], _: &[f32]| {
                out.extend_from_slice(l);
                Ok(())
            };
            let mix = |shared: &SharedState| {
                shared.channels[channel].set_solo(true);
                shared.channels[METRONOME].set_mute(true);
                shared.set_key(key);
            };
            render_mix(Box::new(session), &mix, 0, end, &mut sink, &|_| {}, &AtomicBool::new(false)).unwrap();
            out
        };
        for (channel, stays) in [(1, true), (2, false)] {
            let (as_it_is, higher) = (alone(channel, 0), alone(channel, 3));
            let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
            let energy = product(&as_it_is, &as_it_is);
            assert!(energy > 1.0, "channel {channel} is heard");
            let alike = product(&as_it_is, &higher) / (energy * product(&higher, &higher)).sqrt();
            assert_eq!(alike > 0.99, stays, "channel {channel}: {alike}");
            assert_eq!(alike.abs() < 0.2, !stays, "channel {channel}: {alike}");
        }
    }

    #[test]
    fn a_song_without_its_files_is_an_error_on_a_phone_too() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let wav = dir.path().join("song.wav");
        write_stereo_wav(&wav, &noise(44_100, 3)).unwrap();
        let mut project = import(&ws, &wav, None);
        project.tracks[0].file = "../../song.wav".into();
        assert!(open_session(&ws, &project, 48_000, true).is_err());
        project.tracks[0].file = "gone.wav".into();
        assert!(open_session(&ws, &project, 48_000, true).is_err());
    }
}
