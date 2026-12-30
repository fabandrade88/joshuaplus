//! Waveform overview data for the UI.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use crate::audio::StereoBuffer;
use crate::decode::{PacketDecoder, max_frames_at, no_audio};
use crate::error::{CoreError, RejectReason, Result};
use crate::security::{Limits, open_regular};

/// Upper bound on buckets requested through the IPC boundary.
pub const MAX_BUCKETS: usize = 8_192;

/// Peak amplitude (max of `|L|`, `|R|`) for `buckets` equal slices of the
/// buffer, quantised to `0..=255` to keep IPC payloads small.
#[must_use]
pub fn compute_peaks(buffer: &StereoBuffer, buckets: usize) -> Vec<u8> {
    let buckets = buckets.clamp(1, MAX_BUCKETS);
    let frames = buffer.frames();
    if frames == 0 {
        return vec![0; buckets];
    }
    (0..buckets)
        .map(|b| {
            let lo = b * frames / buckets;
            let hi = ((b + 1) * frames / buckets).max(lo + 1).min(frames);
            let peak = buffer.left()[lo..hi]
                .iter()
                .zip(&buffer.right()[lo..hi])
                .fold(0.0f32, |m, (l, r)| m.max(l.abs()).max(r.abs()));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let q = (peak.min(1.0) * 255.0).round() as u8;
            q
        })
        .collect()
}

/// How loud each of `buckets` equal slices of a song is, from silence (0) to
/// its loudest slice (255). The file is read packet by packet, so a long song
/// takes no more memory than a short one. `duration_secs` is the length the
/// import measured; anything after it is left out.
///
/// # Errors
/// As [`crate::decode::decode_file`].
pub fn loudness_of_file(path: &Path, limits: &Limits, duration_secs: f64, buckets: usize) -> Result<Vec<u8>> {
    let buckets = buckets.clamp(1, MAX_BUCKETS);
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let read = || slice_powers(path, extension.as_deref(), limits, duration_secs, buckets);
    let powers = catch_unwind(AssertUnwindSafe(read))
        .unwrap_or_else(|_| Err(CoreError::Decode("decoder panicked on malformed input".into())))?;
    let loudest = powers.iter().copied().fold(0.0f64, f64::max);
    if loudest <= 0.0 {
        return Ok(vec![0; buckets]);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 255
    Ok(powers.into_iter().map(|p| ((p / loudest).sqrt() * 255.0).round() as u8).collect())
}

/// Mean power of `buckets` equal slices of the first `duration_secs`.
fn slice_powers(
    path: &Path,
    extension: Option<&str>,
    limits: &Limits,
    duration_secs: f64,
    buckets: usize,
) -> Result<Vec<f64>> {
    let mut file = PacketDecoder::open(Box::new(open_regular(path)?), extension)?;
    let mut slices = vec![(0.0f64, 0u64); buckets];
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut frame = 0u64;
    while let Some(packet) = file.next_packet()? {
        left.clear();
        right.clear();
        file.decode(&packet, &mut left, &mut right)?;
        let Some(rate) = file.rate() else { continue };
        if frame + left.len() as u64 > max_frames_at(rate, limits) {
            return Err(RejectReason::TooLong.into());
        }
        let per_frame = buckets as f64 / (duration_secs * f64::from(rate)).max(1.0);
        for (l, r) in left.iter().zip(&right) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            if let Some((power, frames)) = slices.get_mut((frame as f64 * per_frame) as usize) {
                *power += f64::from(l * l + r * r);
                *frames += 1;
            }
            frame += 1;
        }
    }
    if frame == 0 {
        return Err(no_audio());
    }
    Ok(slices.into_iter().map(|(power, frames)| power / frames.max(1) as f64).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::write_stereo_wav;

    #[test]
    fn peaks_capture_maxima_per_bucket() {
        let mut left = vec![0.0; 100];
        left[10] = 1.0;
        left[60] = -0.5;
        let buf = StereoBuffer::new(8_000, left, vec![0.0; 100]).unwrap();
        let p = compute_peaks(&buf, 4);
        assert_eq!(p, vec![255, 0, 128, 0]);
    }

    #[test]
    fn handles_degenerate_sizes() {
        let empty = StereoBuffer::silent(8_000, 0).unwrap();
        assert_eq!(compute_peaks(&empty, 0).len(), 1);
        let small = StereoBuffer::silent(8_000, 3).unwrap();
        assert_eq!(compute_peaks(&small, 10).len(), 10);
        assert_eq!(compute_peaks(&small, usize::MAX).len(), MAX_BUCKETS);
    }
    #[test]
    fn loudness_follows_the_song_and_not_its_loudest_samples() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.wav");
        // A quiet second, a loud one, silence with a single click, a loud one.
        let rate = 22_050usize;
        let level = |i: usize| [0.1, 0.8, 0.0, 0.8][i / rate];
        let mut samples: Vec<f32> = (0..rate * 4).map(|i| (i as f32 * 0.2).sin() * level(i)).collect();
        samples[rate * 2 + 500] = 1.0;
        write_stereo_wav(&path, &StereoBuffer::from_mono(rate as u32, samples).unwrap()).unwrap();
        let limits = Limits::default();

        let loudness = loudness_of_file(&path, &limits, 4.0, 4).unwrap();
        assert!((30..=34).contains(&loudness[0]), "an eighth of the loudest: {loudness:?}");
        assert!(loudness[1] >= 254 && loudness[3] >= 254);
        assert!(loudness[2] < 5, "a click is not a loud second: {loudness:?}");
        // What comes after the length the import measured does not count.
        assert_eq!(loudness_of_file(&path, &limits, 1.0, 2).unwrap().len(), 2);
        assert!(loudness_of_file(&path, &limits, 1.0, 2).unwrap().iter().all(|l| *l > 240));
        // A length that makes no sense is no reason to fail.
        for secs in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(loudness_of_file(&path, &limits, secs, usize::MAX).unwrap().len(), MAX_BUCKETS);
        }
    }

    #[test]
    fn a_file_that_is_no_song_has_no_loudness() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.wav");
        assert!(loudness_of_file(&path, &Limits::default(), 1.0, 4).is_err(), "missing");
        std::fs::write(&path, b"RIFF but not really").unwrap();
        assert!(loudness_of_file(&path, &Limits::default(), 1.0, 4).is_err());
        write_stereo_wav(&path, &StereoBuffer::silent(22_050, 22_050 * 3).unwrap()).unwrap();
        assert_eq!(loudness_of_file(&path, &Limits::default(), 3.0, 4).unwrap(), [0, 0, 0, 0]);
        let short = Limits { max_duration_secs: 1, ..Limits::default() };
        assert!(loudness_of_file(&path, &short, 3.0, 4).is_err());
    }
}
