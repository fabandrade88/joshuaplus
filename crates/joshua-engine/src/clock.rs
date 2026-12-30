//! When a block of sound leaves the device and when it was captured, on one
//! clock for output and input, in nanoseconds.
//!
//! On an iPhone the time of a callback is that moment. Android (AAudio) says
//! with every block how far it is away from it: `playback` is when the first
//! frame of the block is heard, and `capture` when its *last* one was
//! recorded, because AAudio counts a block as read before it hands it over.
//! (cpal's documentation says "first" for both.)

use std::time::Duration;

use cpal::{InputStreamTimestamp, OutputStreamTimestamp, StreamInstant};

/// While AAudio does not know the time of a block, cpal answers with the
/// present, read a moment after the time of the callback. No device is so
/// fast.
const TOO_FAST: Duration = Duration::from_micros(200);
/// A new stream knows its times after a few blocks. One that does not after
/// this much sound never will, and then the time of the callback has to do:
/// a take is late by the delay of the device, instead of lost.
const GIVE_UP_AFTER: Duration = Duration::from_secs(3);

/// The times of one stream. Used in its callback: never allocates or waits.
#[derive(Debug)]
pub(crate) struct BlockClock {
    android: bool,
    rate: u32,
    /// Between the callback and the device, when it was last known.
    away: Option<Duration>,
    /// Frames that passed without a time.
    unknown: u64,
}

impl BlockClock {
    pub fn new(rate: u32) -> Self {
        Self { android: cfg!(target_os = "android"), rate: rate.max(1), away: None, unknown: 0 }
    }

    /// When the first of `frames` frames leaves the device.
    pub fn leaves(&mut self, ts: &OutputStreamTimestamp, frames: usize) -> Option<i64> {
        if !self.android {
            return Some(nanos(ts.callback));
        }
        let away = self.away(ts.playback.checked_duration_since(ts.callback), frames)?;
        Some(nanos(ts.callback) + length(away))
    }

    /// When the last of `frames` frames was captured.
    pub fn captured(&mut self, ts: &InputStreamTimestamp, frames: usize) -> Option<i64> {
        if !self.android {
            return Some(nanos(ts.callback) + frames as i64 * 1_000_000_000 / i64::from(self.rate));
        }
        let away = self.away(ts.callback.checked_duration_since(ts.capture), frames)?;
        Some(nanos(ts.callback) - length(away))
    }

    /// What the system says now, or said last.
    fn away(&mut self, now: Option<Duration>, frames: usize) -> Option<Duration> {
        if let Some(known) = now.filter(|away| *away > TOO_FAST) {
            self.away = Some(known);
        } else if self.away.is_none() {
            self.unknown += frames as u64;
            if self.unknown > GIVE_UP_AFTER.as_secs() * u64::from(self.rate) {
                self.away = Some(Duration::ZERO);
            }
        }
        self.away
    }
}

fn nanos(at: StreamInstant) -> i64 {
    i64::try_from(at.as_nanos()).unwrap_or(0)
}

fn length(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn clock(android: bool) -> BlockClock {
        BlockClock { android, ..BlockClock::new(48_000) }
    }

    fn output(callback: u64, playback: u64) -> OutputStreamTimestamp {
        OutputStreamTimestamp {
            callback: StreamInstant::from_nanos(callback),
            playback: StreamInstant::from_nanos(playback),
        }
    }

    fn input(callback: u64, capture: u64) -> InputStreamTimestamp {
        InputStreamTimestamp {
            callback: StreamInstant::from_nanos(callback),
            capture: StreamInstant::from_nanos(capture),
        }
    }

    #[test]
    fn an_iphone_calls_back_at_the_time_of_the_block() {
        let mut clock = clock(false);
        assert_eq!(clock.leaves(&output(1_000 * MS, 1_050 * MS), 480), Some(1_000 * MS as i64));
        assert_eq!(clock.captured(&input(1_000 * MS, 980 * MS), 480), Some(1_010 * MS as i64));
    }

    #[test]
    fn android_says_how_far_away_the_device_is() {
        let mut out = clock(true);
        assert_eq!(out.leaves(&output(1_000 * MS, 1_050 * MS), 960), Some(1_050 * MS as i64));
        let mut heard = clock(true);
        assert_eq!(heard.captured(&input(1_000 * MS, 994 * MS), 960), Some(994 * MS as i64));
    }

    #[test]
    fn a_time_that_is_missing_is_not_made_up() {
        let mut out = clock(true);
        let unknown = |at: u64| output(at, at + 2_000);
        assert_eq!(out.leaves(&unknown(0), 960), None, "a stream that just started");
        assert_eq!(out.leaves(&output(20 * MS, 70 * MS), 960), Some(70 * MS as i64));
        assert_eq!(out.leaves(&unknown(40 * MS), 960), Some(90 * MS as i64), "as far away as before");
        // The device is late: `playback` lies in the past.
        assert_eq!(out.leaves(&output(60 * MS, 55 * MS), 960), Some(110 * MS as i64));
    }

    #[test]
    fn a_device_that_never_knows_the_time_still_records() {
        let mut heard = clock(true);
        let mut at = 0;
        while heard.captured(&input(at, at + 1_000), 960).is_none() {
            at += 20 * MS;
            assert!(at < 4_000 * MS);
        }
        assert!(at >= 3_000 * MS);
        assert_eq!(heard.captured(&input(at, at + 1_000), 960), Some(at as i64));
    }
}
