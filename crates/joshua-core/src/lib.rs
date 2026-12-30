//! # joshua-core
//!
//! Platform-independent heart of Joshua+. Everything in this crate is pure
//! Rust, free of `unsafe`, and does not talk to audio devices or the UI, which
//! keeps it fully unit-testable:
//!
//! * [`security`] – input validation (paths, names, file signatures, limits).
//! * [`decode`] / [`wav`] / [`flac`] – audio file I/O.
//! * [`tempo`] – BPM detection and beat tracking.
//! * [`separation`] – stem separation back-ends (built-in DSP, Demucs).
//! * [`metronome`] – click track synthesis aligned to detected beats.
//! * [`mixer`] – real-time safe mixing core used by the audio engine.
//! * [`stream`] – reads a song from disk while it plays (phones).
//! * [`saturation`] – tells when a take arrived from an overdriven input.
//! * [`project`] / [`workspace`] / [`import`] – on-disk song projects.
//! * [`catalog`] – songs in folders of other apps, listed without copying them.
//! * [`stems`] – separates a song of the library later, or frees its space.
//! * [`capture`] – a recording on disk while it is being made.
//! * [`takes`] – every take of a song: the one that is heard and earlier ones.
//! * [`video_edit`] – the shape, the texts and the cut of a video to share.
//! * [`test_card`] – pictures in place of a film, where there is no camera.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod audio;
pub mod balance;
pub mod capture;
pub mod catalog;
pub mod chords;
pub mod decode;
pub mod error;
pub mod export;
pub mod flac;
pub mod folders;
pub mod import;
pub mod lyrics;
pub mod master;
pub mod metadata;
pub mod metronome;
pub mod mixer;
pub mod peaks;
pub mod practice;
pub mod project;
pub mod recording;
pub mod resample;
pub mod room;
pub mod saturation;
pub mod security;
pub mod separation;
pub mod stems;
pub mod stft;
pub mod stream;
pub mod take_video;
pub mod takes;
pub mod tempo;
pub mod test_card;
pub mod tone;
pub mod video_edit;
pub mod wav;
pub mod workspace;

pub use audio::StereoBuffer;
pub use error::{CoreError, RejectReason, Result};
