//! "Export audio": the mix of the open song as one file to share, mastered
//! for streaming.
//!
//! A 24-bit WAV is written here. The small file, an M4A with AAC sound, needs
//! an encoder, and those belong to the system. A phone's is asked directly
//! (`native::encode_sound`). On a computer the web view has one, which makes
//! the sound of the videos too: the interface fetches the mix piece by piece
//! ([`mix_sound_begin`], [`mix_sound_read`]) and hands back the encoded file
//! through the commands of the videos.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use joshua_core::CoreError;
use joshua_core::export::{BlockSink, render_mastered};
use joshua_core::mixer::METRONOME;
use joshua_core::project::SongProject;
use joshua_core::security::create_exclusive;
use joshua_core::wav::StereoWavWriter;
use joshua_core::workspace::{Workspace, new_export_path_in};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};

use crate::commands::flush_and_project;
use crate::error::{ApiError, ApiResult};
use crate::film_video::{Scratch, publish, reporter, sound_rate};
use crate::native;
use crate::player::{apply_mix, open_session};
use crate::state::AppState;
use crate::video::{begin_save, read_range, to_i16};

/// Goes into the name of the file.
const TAG: &str = "mix";
/// Part of the work that is making the sound, where it is encoded afterwards.
/// The interface counts on from here (`mixEncoder.ts`).
const SOUND_SHARE: f32 = 0.5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MixFormat {
    /// 24 bit, nothing lost.
    #[default]
    Wav,
    /// AAC, about a seventh of the size.
    M4a,
}

/// A WAV has the rate the song plays at, but never less than music needs: a
/// headset for calls plays at 8 to 24 kHz, and the file must not lose its
/// highs because of what somebody listens with.
fn wav_rate(playing: u32) -> u32 {
    if playing < 44_100 { sound_rate(playing) } else { playing }
}

/// What is exported.
struct Mix {
    ws: Workspace,
    project: SongProject,
    /// What the song plays at.
    rate: u32,
    phone: bool,
    /// Whatever the mixer has the click set to while playing; `None` leaves
    /// it as it is there.
    click: Option<bool>,
}

impl Mix {
    fn new(state: &AppState, click: Option<bool>) -> ApiResult<Self> {
        let (ws, project, rate) = flush_and_project(state)?;
        Ok(Self { ws, project, rate, phone: state.phone, click })
    }

    fn render(&self, rate: u32, sink: &mut BlockSink<'_>, progress: &dyn Fn(f32)) -> ApiResult<()> {
        let (session, _) = open_session(&self.ws, &self.project, rate, self.phone)?;
        let end = session.length;
        let configure = |shared: &joshua_core::mixer::SharedState| {
            apply_mix(shared, &self.project);
            if let Some(on) = self.click {
                shared.channels[METRONOME].set_mute(!on);
            }
        };
        let never = AtomicBool::new(false);
        let mastered = render_mastered(Box::new(session), &configure, 0, end, sink, progress, &never)?;
        log::info!("export mastered: {mastered:?}");
        Ok(())
    }

    fn wav(&self, exports: &Path, progress: &dyn Fn(f32)) -> ApiResult<PathBuf> {
        let path = new_export_path_in(exports, &self.project.title, TAG, "wav")?;
        let rate = wav_rate(self.rate);
        let mut writer = StereoWavWriter::create(&path, rate)?;
        self.render(rate, &mut |l, r| writer.write(l, r), progress)?;
        Ok(writer.finish()?)
    }

    /// The mix as the encoders take it: a 16-bit WAV at a rate that AAC and
    /// every player know, as for the videos. Encoding costs far more than the
    /// bits that are missing.
    fn for_encoder(&self, to: &Path, progress: &dyn Fn(f32)) -> ApiResult<()> {
        let rate = sound_rate(self.rate);
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let failed = |e: hound::Error| CoreError::InvalidAudio(e.to_string());
        let mut out = hound::WavWriter::new(BufWriter::new(create_exclusive(to, false)?), spec).map_err(failed)?;
        let mut sink = |l: &[f32], r: &[f32]| {
            for (a, b) in l.iter().zip(r) {
                out.write_sample(to_i16(*a)).map_err(failed)?;
                out.write_sample(to_i16(*b)).map_err(failed)?;
            }
            Ok(())
        };
        self.render(rate, &mut sink, progress)?;
        Ok(out.finalize().map_err(failed)?)
    }
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&AppHandle, &AppState) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tauri::async_runtime::spawn_blocking(move || work(&app, &app.state::<AppState>()))
        .await
        .map_err(|_| ApiError::new("internal", "export crashed"))?
}

/// Writes the mix of the open song (stems, takes, click unless muted) to the
/// exports folder and returns the file. Progress: `export-progress` (0..1).
/// Without a `format` it is a WAV; only a phone can be asked for an M4A.
#[tauri::command]
pub async fn export_mix(app: AppHandle, include_click: Option<bool>, format: Option<MixFormat>) -> ApiResult<String> {
    blocking(app, move |app, state| {
        let mix = Mix::new(state, include_click)?;
        let exports = state.export_dir()?;
        let path = match format.unwrap_or_default() {
            MixFormat::Wav => mix.wav(&exports, &reporter(app, 0.0, 1.0))?,
            MixFormat::M4a if !state.phone => return Err(ApiError::invalid("the interface encodes it")),
            MixFormat::M4a => {
                let _awake = native::stay_awake(app);
                let scratch = Scratch::new(&mix.ws.tmp_dir())?;
                let (sound, encoded) = (scratch.0.join("mix.wav"), scratch.0.join("mix.m4a"));
                mix.for_encoder(&sound, &reporter(app, 0.0, SOUND_SHARE))?;
                native::encode_sound(app, &sound, &encoded, reporter(app, SOUND_SHARE, 1.0))?;
                publish(&encoded, &exports, &mix.project.title, TAG, "m4a")?
            }
        };
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

/// A mix that waits to be encoded by the interface.
#[derive(Debug, Serialize)]
pub struct MixSound {
    /// For [`mix_sound_read`] and, with the encoded file, for
    /// `video_save_chunk` and `video_save_end`, which also deletes the sound.
    handle: u32,
    /// Bytes of the WAV file.
    size: u64,
}

/// Makes the sound of an M4A and opens its file among the exports. Progress:
/// `export-progress`, up to the part that is left for the encoder.
#[tauri::command]
pub async fn mix_sound_begin(app: AppHandle, include_click: bool) -> ApiResult<MixSound> {
    blocking(app, move |app, state| {
        let mix = Mix::new(state, Some(include_click))?;
        let scratch = Scratch::new(&mix.ws.tmp_dir())?;
        let sound = scratch.0.join("mix.wav");
        mix.for_encoder(&sound, &reporter(app, 0.0, SOUND_SHARE))?;
        let size = std::fs::metadata(&sound).map_err(|e| ApiError::new("io", e.kind().to_string()))?.len();
        let handle = begin_save(state, &mix.project.title, TAG, "m4a", Some((scratch, sound)))?;
        Ok(MixSound { handle, size })
    })
    .await
}

/// A piece of that sound (at most 16 MB).
#[tauri::command]
pub fn mix_sound_read(state: State<'_, AppState>, handle: u32, offset: u64, len: u64) -> ApiResult<Response> {
    Ok(Response::new(read_range(state.videos.sound(handle)?, offset, len)?))
}

#[cfg(test)]
mod tests {
    use joshua_core::StereoBuffer;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::separation::StemFormat;
    use joshua_core::wav::write_stereo_wav;

    use super::*;

    const SECS: u32 = 3;

    /// A song that plays through an audio interface at 96 kHz.
    fn mix(dir: &Path) -> Mix {
        let ws = Workspace::open(&dir.join("ws"), Default::default()).unwrap();
        let tone = (0..48_000 * SECS).map(|i| (i as f32 * 0.06).sin() * 0.4).collect();
        let song = dir.join("Asa Branca.wav");
        write_stereo_wav(&song, &StereoBuffer::from_mono(48_000, tone).unwrap()).unwrap();
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &AtomicBool::new(false),
        };
        let project = import_song(&ws, &song, &opts).unwrap();
        Mix { ws, project, rate: 96_000, phone: true, click: Some(false) }
    }

    fn spec(path: &Path) -> (u32, u16, u32) {
        let wav = hound::WavReader::open(path).unwrap();
        (wav.spec().sample_rate, wav.spec().bits_per_sample, wav.duration())
    }

    #[test]
    fn a_wav_keeps_everything_and_an_encoder_gets_what_it_can_take() {
        let dir = tempfile::tempdir().unwrap();
        let mix = mix(dir.path());
        let wav = mix.wav(dir.path(), &|_| {}).unwrap();
        assert_eq!(wav.file_name().unwrap(), "Asa Branca mix.wav");
        assert_eq!(spec(&wav), (96_000, 24, 96_000 * SECS));

        let sound = dir.path().join("sound.wav");
        mix.for_encoder(&sound, &|_| {}).unwrap();
        assert_eq!(spec(&sound), (48_000, 16, 48_000 * SECS));
        // The same mix, not another one: as loud at the same moment.
        let loudest = |path: &Path, full: f32| {
            let mut wav = hound::WavReader::open(path).unwrap();
            let samples = wav.samples::<i32>().map(|s| (s.unwrap() as f32 / full).abs());
            samples.fold(0.0, f32::max)
        };
        let (a, b) = (loudest(&wav, 8_388_607.0), loudest(&sound, 32_767.0));
        assert!((a - b).abs() < 0.01 && a > 0.1, "{a} against {b}");
        assert!(mix.for_encoder(&sound, &|_| {}).is_err(), "it never writes over a file");

        // Heard through a headset for calls.
        let wav = Mix { rate: 8_000, ..mix }.wav(dir.path(), &|_| {}).unwrap();
        assert_eq!(spec(&wav), (48_000, 24, 48_000 * SECS));
        assert_eq!([16_000, 24_000, 44_100, 48_000, 96_000].map(wav_rate), [48_000, 48_000, 44_100, 48_000, 96_000]);
    }
}
