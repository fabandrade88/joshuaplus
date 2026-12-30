//! The mixer at another speed or in another key: see [`crate::practice`].
//!
//! The song is mixed ahead of what is heard, so a fader is heard a moment
//! later here than at the song's own speed. Everything else is worked out for
//! the output: the click, the count-in, the position and the end of the song.

use super::*;
use crate::practice::{Counting, FADE, STEADY, STEP, Stroke, TONAL};

impl Mixer {
    /// Adds the song as it is asked for, from frame `pos` on if it just jumped
    /// there. A song that was not made for practising plays as it is.
    pub(super) fn render_practice(
        &mut self,
        shared: &SharedState,
        pos: i64,
        jumped: bool,
        out: &mut [f32],
        channels: usize,
    ) -> usize {
        let Some(mut practice) = self.session.as_deref_mut().and_then(|s| s.practice.take()) else {
            return self.render_song(shared, pos, out, channels);
        };
        let p = &mut *practice;
        let counting = shared.counting_in();
        let leaves = self.practising && shared.is_original() && (jumped || !counting);
        if !self.practising || jumped || leaves {
            self.keep_tail(p, shared, pos);
            // The tail is what would have come next; the song did not go on.
            shared.position.store(pos, Ordering::Relaxed);
            p.restart(pos, shared.key());
        }
        let frames = if leaves {
            self.practising = false;
            self.flowing = false;
            self.render_song(shared, pos, out, channels)
        } else {
            self.practising = true;
            self.practise(p, shared, out, channels)
        };
        let fading = fade_tail(p, out, channels);
        if let Some(session) = self.session.as_deref_mut() {
            session.practice = Some(practice);
        }
        frames.max(fading)
    }

    /// Renders a little more of what has been playing, to fade it out under
    /// what comes next.
    fn keep_tail(&mut self, p: &mut Practice, shared: &SharedState, pos: i64) {
        let Some(session) = self.session.as_deref() else { return };
        let ends = if self.practising {
            p.ends()
        } else {
            shared.loop_region().is_none() && pos + FADE as i64 >= session.length
        };
        if ends || shared.counting_in() || !(self.practising || self.flowing) {
            return;
        }
        let mut tail = std::mem::take(&mut p.tail);
        tail.fill(0.0);
        if self.practising {
            // Should its pages be gone, that is no underrun.
            p.flowing = false;
            self.practise(p, shared, &mut tail, 2);
        } else {
            self.render_song(shared, pos, &mut tail, 2);
        }
        p.tail = tail;
        p.faded = 0;
    }

    /// Adds the next frames, as many as there are.
    fn practise(&mut self, p: &mut Practice, shared: &SharedState, out: &mut [f32], channels: usize) -> usize {
        let frames = out.len() / channels;
        let mut done = 0;
        while done < frames {
            let n = p.step(frames - done);
            // The count-in too starts once the music can follow it in time.
            if !self.feed(p, shared, n) {
                break;
            }
            let Some(session) = self.session.as_deref() else { break };
            let counted = count_in(p, shared, session, n);
            let rendered = counted.unwrap_or_else(|| {
                let heard = p.read(n, shared.key());
                for (i, [l, r]) in heard.iter().enumerate() {
                    write_frame(out, channels, done + i, *l, *r);
                }
                heard.len()
            });
            if counted.is_none() {
                p.pass(rendered, &session.click);
            }
            add_clicks(p, shared, session, &mut out[done * channels..(done + rendered) * channels], channels);
            done += rendered;
            if counted.is_none() && rendered < n {
                shared.playing.store(false, Ordering::Release);
                shared.ended.store(true, Ordering::Release);
                shared.position.store(session.length, Ordering::Relaxed);
                self.practising = false;
                return done;
            }
        }
        if let Some(pos) = p.position() {
            shared.position.store(pos, Ordering::Relaxed);
        }
        if let Some(session) = self.session.as_deref() {
            session.follow(p.next, shared.loop_region());
        }
        done
    }

    /// Mixes ahead until the next `frames` frames can be read. `false` if the
    /// disk is late: then the whole timeline waits.
    fn feed(&mut self, p: &mut Practice, shared: &SharedState, frames: usize) -> bool {
        while p.hungry(frames, shared.speed(), shared.key()) {
            if !self.mix_ahead(p, shared) {
                if p.flowing {
                    shared.underruns.fetch_add(1, Ordering::Relaxed);
                }
                p.flowing = false;
                p.waited = true;
                return false;
            }
        }
        if std::mem::take(&mut p.waited) {
            // After a wait the sound fades in.
            p.tail.fill(0.0);
            p.faded = 0;
        }
        p.flowing = true;
        true
    }

    /// Mixes the next few frames into the two buses. `false` if they have not
    /// been read from disk.
    fn mix_ahead(&mut self, p: &mut Practice, shared: &SharedState) -> bool {
        let Some(session) = self.session.as_deref() else { return false };
        let region = shared.loop_region().map(|(a, b)| (a, b.min(session.length))).filter(|(a, b)| a < b);
        if let Some((a, b)) = region.filter(|(_, b)| p.next >= *b) {
            // Past the end, not at it: the loop was set behind the playhead.
            p.flowing &= p.next == b;
            p.next = a;
            p.cut();
        }
        if !p.flowing && !session.ready(p.next, region) {
            return false;
        }
        let end = region.map_or(session.length, |(_, b)| b);
        let left = usize::try_from(end - p.next).unwrap_or(0);
        if left == 0 {
            p.feed_end();
            return true;
        }
        // In steps of the timeline, so a page from disk never splits one.
        let step = STEP - p.next.rem_euclid(STEP as i64) as usize;
        let Some((part, n)) = session.part(p.next, left.min(step)) else { return false };

        let levels = Levels::asked(shared, session);
        let ramp = Ramp { start: &self.gains, end: &levels.gains, frames: n };
        let (send_l, send_r) = (&mut self.send_l[..n], &mut self.send_r[..n]);
        send_l.fill(0.0);
        send_r.fill(0.0);
        let active = self.sends.iter().chain(&levels.sends).any(|s| *s > 0.0);
        let mut sends = Sends { start: &self.sends, end: &levels.sends, frames: n, l: send_l, r: send_r, active };
        let (steady, mixed) = (p.steady, &mut p.mixed);
        mixed.iter_mut().for_each(|bus| bus.fill([0.0; 2]));
        mix_tracks(shared, session, &part, &ramp, &mut sends, &mut self.tone, 0, n, |i, frame, l, r| {
            let sum = &mut mixed[steady.bus(i)][frame];
            *sum = [sum[0] + l, sum[1] + r];
        });
        // The room of drums keeps its key as they do.
        let drums_only = (session.stems..session.tracks()).all(|i| steady.bus(i) == STEADY);
        let room = &mut mixed[if session.stems < session.tracks() && drums_only { STEADY } else { TONAL }];
        self.room.process(&mut self.send_l[..n], &mut self.send_r[..n]);
        for (sum, (l, r)) in room.iter_mut().zip(self.send_l[..n].iter().zip(&self.send_r[..n])) {
            *sum = [sum[0] + l, sum[1] + r];
        }
        self.gains = levels.gains;
        self.sends = levels.sends;
        p.feed(n);
        true
    }
}

/// Counts in for up to `frames` frames, at the speed the music will have.
/// `None` once there is nothing to count.
fn count_in(p: &mut Practice, shared: &SharedState, session: &Session, frames: usize) -> Option<usize> {
    let remaining = shared.count_in_remaining.load(Ordering::Relaxed);
    if remaining <= 0 {
        return None;
    }
    let start = shared.position.load(Ordering::Relaxed) as f64;
    let speed = f64::from(shared.speed());
    let clicks = &shared.count_in_clicks[..shared.count_in_len.load(Ordering::Relaxed).min(MAX_COUNT_IN_CLICKS)];
    let click = |i: usize| clicks.get(i).map(|c| c.load(Ordering::Relaxed));
    if p.counting.left.ceil() as i64 != remaining {
        // Just armed, or it began at the song's own speed.
        let gone = start as i64 - remaining - session.click.longest();
        let next = (0..clicks.len()).find(|i| click(*i) >= Some(gone)).unwrap_or(clicks.len());
        p.counting = Counting { left: remaining as f64, next };
    }
    let Counting { left, next } = &mut p.counting;
    let here = start - *left;
    let n = frames.min((*left / speed).ceil() as usize).max(1);
    let accents = shared.count_in_accents.load(Ordering::Relaxed);
    let mut found = [None; 4];
    for slot in &mut found {
        let ahead = click(*next).map(|c| ((c as f64 - here) / speed).round() as i64);
        *slot = ahead.filter(|a| *a < n as i64).map(|start| Stroke {
            start,
            accent: accents >> *next & 1 == 1,
            counting: true,
        });
        *next += usize::from(slot.is_some());
    }
    *left = (*left - n as f64 * speed).max(0.0);
    let after = (*left - 1e-6).ceil() as i64;
    found.into_iter().flatten().for_each(|stroke| p.strike(stroke));
    // CAS so a concurrent pause() (which zeroes it) is not overwritten.
    let _ = shared.count_in_remaining.compare_exchange(remaining, after, Ordering::AcqRel, Ordering::Relaxed);
    if after == 0 {
        shared.count_in_active.store(false, Ordering::Release);
    }
    Some(n)
}

/// Adds the clicks that sound in `out`.
fn add_clicks(p: &mut Practice, shared: &SharedState, session: &Session, out: &mut [f32], channels: usize) {
    let lane = shared.channels[METRONOME].target(false);
    // The count-in stays audible even when the metronome lane is muted.
    let count = if lane == [0.0, 0.0] { [0.8, 0.8] } else { lane };
    let sounds = session.click.voice(shared.click_voice.load(Ordering::Relaxed) as usize);
    let n = out.len() / channels;
    let (mut l, mut r) = ([0.0f32; STEP], [0.0f32; STEP]);
    p.add_clicks(sounds, [lane, count], &mut l[..n], &mut r[..n]);
    for i in 0..n {
        write_frame(out, channels, i, l[i], r[i]);
    }
}

/// Fades out what was playing before, under the new sound, which fades in.
/// Returns the frames this took of `out`.
fn fade_tail(p: &mut Practice, out: &mut [f32], channels: usize) -> usize {
    let n = (FADE - p.faded).min(out.len() / channels);
    for i in 0..n {
        let t = (p.faded + i) as f32 / FADE as f32;
        let new = t * t * (3.0 - 2.0 * t);
        out[i * channels..(i + 1) * channels].iter_mut().for_each(|s| *s *= new);
        let at = 2 * (p.faded + i);
        write_frame(out, channels, i, p.tail[at] * (1.0 - new), p.tail[at + 1] * (1.0 - new));
    }
    p.faded += n;
    n
}
