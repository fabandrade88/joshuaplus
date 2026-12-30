//! Audio decoding with Symphonia (pure Rust, no FFmpeg, no `unsafe`).
//!
//! Untrusted media is decoded defensively:
//! * duration is capped while decoding (memory bomb protection),
//! * corrupt packets are skipped but a stream of only garbage is an error,
//! * decoder panics are caught and converted to errors so a malicious file
//!   can never take down a worker thread.

use std::io::{Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_PCM_F32LE, CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S32LE,
};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::well_known::{FORMAT_ID_FLAC, FORMAT_ID_WAVE};
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::Timestamp;

use crate::audio::{MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, StereoBuffer};
use crate::error::{CoreError, RejectReason, Result};
use crate::security::Limits;

/// Give up after this many consecutive undecodable packets.
const MAX_CONSECUTIVE_ERRORS: u32 = 64;

/// Decodes a file from disk into stereo `f32`.
///
/// # Errors
/// [`CoreError::Decode`] for unsupported/corrupt media,
/// [`RejectReason::TooLong`] when exceeding `limits.max_duration_secs`.
pub fn decode_file(path: &Path, limits: &Limits) -> Result<StereoBuffer> {
    let file = crate::security::open_regular(path)?;
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    decode_source(Box::new(file), ext.as_deref(), limits)
}

/// Decodes any media source (file, in-memory cursor, …).
///
/// # Errors
/// See [`decode_file`].
pub fn decode_source(
    source: Box<dyn MediaSource>,
    extension_hint: Option<&str>,
    limits: &Limits,
) -> Result<StereoBuffer> {
    catch_unwind(AssertUnwindSafe(|| decode_inner(source, extension_hint, limits)))
        .unwrap_or_else(|_| Err(CoreError::Decode("decoder panicked on malformed input".into())))
}

fn decode_inner(source: Box<dyn MediaSource>, extension_hint: Option<&str>, limits: &Limits) -> Result<StereoBuffer> {
    let mut file = PacketDecoder::open(source, extension_hint)?;
    let mut left: Vec<f32> = Vec::new();
    let mut right: Vec<f32> = Vec::new();
    let mut max_frames = None;
    while let Some(packet) = file.next_packet()? {
        file.decode(&packet, &mut left, &mut right)?;
        let Some(rate) = file.rate() else { continue };
        let max_frames = *max_frames.get_or_insert_with(|| {
            left.reserve(rate as usize * 60);
            right.reserve(rate as usize * 60);
            max_frames_at(rate, limits)
        });
        if left.len() as u64 > max_frames {
            return Err(RejectReason::TooLong.into());
        }
    }
    let rate = file.rate().filter(|_| !left.is_empty()).ok_or_else(no_audio)?;
    StereoBuffer::new(rate, left, right)
}

/// Longest audio accepted, in frames. The budget does not depend on the rate
/// (duration × 48 kHz), so a tiny file of high-rate silence cannot allocate
/// gigabytes.
pub(crate) fn max_frames_at(rate: u32, limits: &Limits) -> u64 {
    u64::from(limits.max_duration_secs) * u64::from(rate.min(48_000))
}

pub(crate) fn no_audio() -> CoreError {
    CoreError::Decode("no decodable audio".into())
}

/// The audio track of a media file, decoded packet by packet.
pub(crate) struct PacketDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    extension: Option<String>,
    /// Known from the first decoded packet on.
    rate: Option<u32>,
    interleaved: Vec<f32>,
    consecutive_errors: u32,
}

impl PacketDecoder {
    pub(crate) fn open(source: Box<dyn MediaSource>, extension_hint: Option<&str>) -> Result<Self> {
        Self::probe(MediaSourceStream::new(source, Default::default()), extension_hint.map(str::to_owned))
    }

    fn probe(stream: MediaSourceStream<'static>, extension: Option<String>) -> Result<Self> {
        let mut hint = Hint::new();
        if let Some(ext) = &extension {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| CoreError::Decode(format!("unrecognised format: {e}")))?;

        let track = format.default_track(TrackType::Audio).ok_or_else(|| CoreError::Decode("no audio track".into()))?;
        let track_id = track.id;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| CoreError::Decode("missing audio codec parameters".into()))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|e| CoreError::Decode(format!("unsupported codec: {e}")))?;
        Ok(Self { format, decoder, track_id, extension, rate: None, interleaved: Vec::new(), consecutive_errors: 0 })
    }

    pub(crate) fn rate(&self) -> Option<u32> {
        self.rate
    }

    /// Length of a file whose packets say exactly which frame they start at
    /// (FLAC, uncompressed WAV): any place in it can be reached with
    /// [`seek`](Self::seek). `None` for other formats.
    pub(crate) fn exact_frames(&self) -> Option<u64> {
        let track = self.format.default_track(TrackType::Audio)?;
        let codec = track.codec_params.as_ref()?.audio()?.codec;
        let exact = match self.format.format_info().format {
            FORMAT_ID_FLAC => true,
            FORMAT_ID_WAVE => {
                [CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S32LE, CODEC_ID_PCM_F32LE].contains(&codec)
            }
            _ => false,
        };
        track.num_frames.filter(|_| exact)
    }

    /// The next packet of the audio track, `None` at the end of the file.
    pub(crate) fn next_packet(&mut self) -> Result<Option<Packet>> {
        loop {
            match self.format.next_packet() {
                Ok(Some(p)) if p.track_id == self.track_id => return Ok(Some(p)),
                Ok(Some(_)) => {}
                Ok(None) => return Ok(None),
                // Chained streams / truncated tails: keep what we have.
                Err(SymError::ResetRequired | SymError::IoError(_)) => return Ok(None),
                Err(e) => return Err(CoreError::Decode(e.to_string())),
            }
        }
    }

    /// Decodes `packet` and appends its audio. A corrupt one adds nothing.
    pub(crate) fn decode(&mut self, packet: &Packet, left: &mut Vec<f32>, right: &mut Vec<f32>) -> Result<()> {
        let decoded = match self.decoder.decode(packet) {
            Ok(buf) => {
                self.consecutive_errors = 0;
                buf
            }
            Err(SymError::DecodeError(_) | SymError::IoError(_)) => {
                self.consecutive_errors += 1;
                if self.consecutive_errors > MAX_CONSECUTIVE_ERRORS {
                    return Err(CoreError::Decode("too many corrupt packets".into()));
                }
                return Ok(());
            }
            Err(e) => return Err(CoreError::Decode(e.to_string())),
        };

        let spec = decoded.spec();
        let rate = spec.rate();
        let channels = spec.channels().count();
        if channels == 0 || !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate) {
            return Err(CoreError::Decode("invalid stream parameters".into()));
        }
        if *self.rate.get_or_insert(rate) != rate {
            return Err(CoreError::Decode("sample rate changes mid-stream".into()));
        }

        self.interleaved.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut self.interleaved);
        let from = left.len();
        downmix_into(&self.interleaved, channels, left, right);
        sanitize_samples(&mut left[from..]);
        sanitize_samples(&mut right[from..]);
        Ok(())
    }

    /// Moves to the packet that holds `frame`, or near it: the next packet
    /// tells. Only for files with [`exact_frames`](Self::exact_frames), and
    /// before anything was read since [`rewind`](Self::rewind): Symphonia's
    /// FLAC reader can remember the last block it read, and then it takes the
    /// earlier ones for damaged.
    pub(crate) fn seek(&mut self, frame: u64) -> Result<()> {
        let ts = i64::try_from(frame).map_err(|_| CoreError::InvalidAudio("position out of range".into()))?;
        self.format
            .seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::from(ts), track_id: self.track_id })
            .map_err(|e| CoreError::Decode(e.to_string()))?;
        Ok(())
    }

    /// Back to the first packet.
    pub(crate) fn rewind(self) -> Result<Self> {
        let mut stream = self.format.into_inner();
        stream.seek(SeekFrom::Start(0))?;
        Self::probe(stream, self.extension)
    }

    /// The next packet does not follow the last one decoded.
    pub(crate) fn forget(&mut self) {
        self.decoder.reset();
        self.consecutive_errors = 0;
    }
}

/// Folds an interleaved frame of any channel count into stereo.
/// Even channels feed the left side and odd channels the right side, which
/// matches the common FL/FR/FC/LFE/BL/BR order closely enough for practice.
fn downmix_into(interleaved: &[f32], channels: usize, left: &mut Vec<f32>, right: &mut Vec<f32>) {
    match channels {
        1 => {
            left.extend_from_slice(interleaved);
            right.extend_from_slice(interleaved);
        }
        2 => {
            for frame in interleaved.chunks_exact(2) {
                left.push(frame[0]);
                right.push(frame[1]);
            }
        }
        n => {
            let even = n.div_ceil(2) as f32;
            let odd = (n / 2) as f32;
            for frame in interleaved.chunks_exact(n) {
                let (mut l, mut r) = (0.0, 0.0);
                for (i, s) in frame.iter().enumerate() {
                    if i % 2 == 0 { l += s } else { r += s }
                }
                left.push(l / even);
                right.push(r / odd);
            }
        }
    }
}

/// Replaces NaN/inf (possible with crafted float WAVs) and clamps extremes so
/// downstream DSP never sees non-finite values.
fn sanitize_samples(samples: &mut [f32]) {
    for s in samples {
        *s = if s.is_finite() { s.clamp(-4.0, 4.0) } else { 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn wav_bytes(channels: u16, rate: u32, samples: &[f32]) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut w = hound::WavWriter::new(&mut cursor, spec).unwrap();
            for s in samples {
                w.write_sample(*s).unwrap();
            }
            w.finalize().unwrap();
        }
        cursor.into_inner()
    }

    fn decode_bytes(bytes: Vec<u8>, limits: &Limits) -> Result<StereoBuffer> {
        decode_source(Box::new(Cursor::new(bytes)), Some("wav"), limits)
    }

    #[test]
    fn decodes_stereo_wav() {
        let samples: Vec<f32> = (0..2000).map(|i| if i % 2 == 0 { 0.25 } else { -0.5 }).collect();
        let buf = decode_bytes(wav_bytes(2, 44_100, &samples), &Limits::default()).unwrap();
        assert_eq!(buf.sample_rate(), 44_100);
        assert_eq!(buf.frames(), 1000);
        assert!(buf.left().iter().all(|s| (*s - 0.25).abs() < 1e-6));
        assert!(buf.right().iter().all(|s| (*s + 0.5).abs() < 1e-6));
    }

    #[test]
    fn mono_is_duplicated_and_surround_is_folded() {
        let buf = decode_bytes(wav_bytes(1, 22_050, &[0.5; 100]), &Limits::default()).unwrap();
        assert_eq!(buf.left(), buf.right());

        let six: Vec<f32> = (0..600).map(|i| if i % 2 == 0 { 0.3 } else { 0.6 }).collect();
        let buf = decode_bytes(wav_bytes(6, 48_000, &six), &Limits::default()).unwrap();
        assert_eq!(buf.frames(), 100);
        assert!((buf.left()[0] - 0.3).abs() < 1e-6 && (buf.right()[0] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn non_finite_samples_are_neutralised() {
        let bytes = wav_bytes(2, 8_000, &[f32::NAN, f32::INFINITY, 1e30, -1e30]);
        let buf = decode_bytes(bytes, &Limits::default()).unwrap();
        assert_eq!(buf.left()[0], 0.0);
        assert_eq!(buf.right()[0], 0.0);
        assert_eq!(buf.left()[1], 4.0);
        assert_eq!(buf.right()[1], -4.0);
    }

    #[test]
    fn enforces_duration_limit() {
        let limits = Limits { max_duration_secs: 1, ..Limits::default() };
        let bytes = wav_bytes(1, 8_000, &vec![0.0; 8_000 * 3]);
        assert!(matches!(decode_bytes(bytes, &limits), Err(CoreError::Rejected(RejectReason::TooLong))));
    }

    #[test]
    fn garbage_and_truncated_input_fail_gracefully() {
        let limits = Limits::default();
        assert!(decode_bytes(vec![], &limits).is_err());
        assert!(decode_bytes(b"RIFF\xff\xff\xff\xffWAVEjunkjunkjunk".to_vec(), &limits).is_err());
        let mut bytes = wav_bytes(2, 44_100, &[0.1; 64]);
        bytes.truncate(50);
        let _ = decode_bytes(bytes, &limits); // must not panic
        // Header claiming absurd channel counts / rates.
        let mut evil = wav_bytes(2, 44_100, &[0.1; 64]);
        evil[22] = 0xFF;
        evil[23] = 0xFF;
        let _ = decode_bytes(evil, &limits);
    }
}
