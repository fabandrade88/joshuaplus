//! Stem separation back-ends.
//!
//! The [`Separator`] trait decouples the import pipeline from *how* stems
//! are produced. Shipped implementations:
//!
//! * [`spectral::SpectralSeparator`] – built-in, offline, dependency-free DSP
//!   (HPSS + stereo-image analysis). Always available, fast, lower quality.
//! * `joshua_ai::NeuralSeparator` – the built-in studio engine (HT-Demucs,
//!   6 stems, ONNX Runtime). Default; highest offline quality.
//! * `joshua_ai::cloud::LalalSeparator` – optional cloud service for users
//!   who want extra stems (acoustic vs electric guitar).

pub mod spectral;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::audio::StereoBuffer;
use crate::error::Result;
use crate::flac::StereoFlacWriter;
use crate::wav::StereoWavWriter;

/// How separated instruments are stored. Songs can use either: each track
/// names its own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StemFormat {
    /// 16-bit FLAC: a quarter of the space, and the difference is far below
    /// what can be heard.
    #[default]
    Flac,
    /// 24-bit WAV: studio quality, about 95 MB per minute for six stems.
    Wav,
}

impl StemFormat {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }
}

/// Writes one stem in the chosen format. The file appears under its name
/// only when it is finished.
#[derive(Debug)]
pub enum StemWriter {
    Flac(Box<StereoFlacWriter>),
    Wav(StereoWavWriter),
}

impl StemWriter {
    /// # Errors
    /// I/O errors creating the file.
    pub fn create(path: &Path, sample_rate: u32, format: StemFormat) -> Result<Self> {
        Ok(match format {
            StemFormat::Flac => Self::Flac(Box::new(StereoFlacWriter::create(path, sample_rate)?)),
            StemFormat::Wav => Self::Wav(StereoWavWriter::create(path, sample_rate)?),
        })
    }

    /// Appends planar samples (equal lengths).
    ///
    /// # Errors
    /// I/O errors, or mismatched lengths.
    pub fn write(&mut self, left: &[f32], right: &[f32]) -> Result<()> {
        match self {
            Self::Flac(w) => w.write(left, right),
            Self::Wav(w) => w.write(left, right),
        }
    }

    /// Completes the file.
    ///
    /// # Errors
    /// I/O errors.
    pub fn finish(self) -> Result<()> {
        match self {
            Self::Flac(w) => w.finish(),
            Self::Wav(w) => w.finish(),
        }
        .map(drop)
    }
}

/// Instrument stems understood by the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum StemKind {
    Vocals,
    Drums,
    Bass,
    /// Electric guitar (or all guitars when the engine cannot tell them apart).
    Guitar,
    /// Acoustic guitar ("violão").
    Acoustic,
    Piano,
    Other,
}

impl StemKind {
    pub const ALL: [Self; 7] =
        [Self::Vocals, Self::Drums, Self::Bass, Self::Guitar, Self::Acoustic, Self::Piano, Self::Other];

    /// Lower-case identifier, also the stem's file name without extension.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vocals => "vocals",
            Self::Drums => "drums",
            Self::Bass => "bass",
            Self::Guitar => "guitar",
            Self::Acoustic => "acoustic",
            Self::Piano => "piano",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }

    /// Relative path of the stem inside a song directory.
    #[must_use]
    pub fn file_name(self, format: StemFormat) -> String {
        format!("stems/{}.{}", self.as_str(), format.extension())
    }
}

/// Everything a separator needs for one song.
pub struct SeparationJob<'a> {
    /// The imported source file (inside the song directory).
    pub source_path: &'a Path,
    /// Decoded audio of the source.
    pub audio: &'a StereoBuffer,
    /// Directory (`<song>/stems`) where stems must be written.
    pub stems_dir: &'a Path,
    /// How they are written: use [`Self::writer`] and [`Self::output`].
    pub format: StemFormat,
    /// Scratch directory exclusively owned by this job.
    pub scratch_dir: &'a Path,
    /// Progress callback, `0.0..=1.0`.
    pub progress: &'a (dyn Fn(f32) + Sync),
    /// Cooperative cancellation flag.
    pub cancel: &'a AtomicBool,
}

impl std::fmt::Debug for SeparationJob<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeparationJob")
            .field("source_path", &self.source_path)
            .field("stems_dir", &self.stems_dir)
            .finish_non_exhaustive()
    }
}

impl SeparationJob<'_> {
    /// Opens the file of one stem.
    ///
    /// # Errors
    /// I/O errors creating the file.
    pub fn writer(&self, kind: StemKind, sample_rate: u32) -> Result<StemWriter> {
        let name = format!("{}.{}", kind.as_str(), self.format.extension());
        StemWriter::create(&self.stems_dir.join(name), sample_rate, self.format)
    }

    /// Describes the finished file of one stem.
    #[must_use]
    pub fn output(&self, kind: StemKind) -> StemOutput {
        StemOutput { kind, relative_path: kind.file_name(self.format) }
    }
}

/// Receives separated audio in order: `(stem_index, left, right)`.
pub type StemSink<'a> = dyn FnMut(usize, &[f32], &[f32]) -> Result<()> + 'a;

/// A stem file produced by a separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StemOutput {
    pub kind: StemKind,
    /// Path relative to the song directory, e.g. `stems/vocals.flac`.
    pub relative_path: String,
}

/// A stem separation strategy.
pub trait Separator: Send + Sync {
    /// Stable identifier stored in project files (`"spectral"`, `"neural:htdemucs_6s"`, `"cloud:lalal"`).
    fn id(&self) -> String;

    /// Stems this back-end produces, in display order.
    fn stems(&self) -> Vec<StemKind>;

    /// Runs separation, writing one file per stem into `job.stems_dir`.
    ///
    /// # Errors
    /// Back-end specific failures, or [`crate::CoreError::Cancelled`].
    fn separate(&self, job: &SeparationJob<'_>) -> Result<Vec<StemOutput>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stem_names_round_trip_and_are_safe_paths() {
        for k in StemKind::ALL {
            assert_eq!(StemKind::parse(k.as_str()), Some(k));
            for format in [StemFormat::Flac, StemFormat::Wav] {
                assert!(crate::security::is_safe_relative_name(&k.file_name(format)));
            }
        }
        assert_eq!(StemKind::parse("../vocals"), None);
    }
}
