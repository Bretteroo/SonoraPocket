// SPDX-License-Identifier: AGPL-3.0-only

//! The screen's own beat.
//!
//! A panel shows a new frame only at one of its refreshes, and few refresh
//! exactly sixty times a second (the Y2's does 64.9 times). Frames drawn at
//! any other pace are shown now one refresh long and now two, and what moves
//! on them stumbles. So time is counted here in the screen's refreshes: a
//! frame is begun as one comes, is seen at the next, and shows how things
//! stand at that moment.

use std::time::{Duration, Instant};

/// A frame is begun this much before it is due, since the wait for it is in
/// whole milliseconds.
const EARLY: f64 = 0.001;
/// Frames no further apart than this say how long a refresh is.
const NEAR: f64 = 0.04;
/// How many of them running have to say it is another than was thought.
const SURE: u32 = 8;
/// How much of a refresh a wait may be over a whole number of them and still
/// be that many.
const SLACK: f64 = 0.02;

pub struct Beat {
    /// A refresh at which a frame came on, and which one that was. The others
    /// are counted from there.
    at: Instant,
    nth: i64,
    /// Whether one did there: the first are counted from no refresh at all.
    known: bool,
    /// Seconds from one refresh to the next.
    every: f64,
    /// How many times running it was another time, and the shortest.
    other: (u32, f64),
    /// The refresh the last tick was begun in, and the one it was for.
    begun: i64,
    seen: i64,
}

impl Beat {
    /// From now on, with the time from one refresh to the next as the screen
    /// says it is, in seconds.
    pub fn new(now: Instant, every: f64) -> Beat {
        let every = if (0.004..0.1).contains(&every) { every } else { 1.0 / 60.0 };
        Beat { at: now, nth: 0, known: false, every, other: (0, f64::MAX), begun: -1, seen: 0 }
    }

    /// Seconds from one refresh to the next, as measured.
    pub fn every(&self) -> f32 {
        self.every as f32
    }

    /// How many refreshes each frame is shown for when there are to be no more
    /// than `most` frames a second.
    pub fn each(&self, most: u8) -> i64 {
        ((1.0 / self.every / f64::from(most.max(1)) + 0.1) as i64).max(1)
    }

    /// A frame came on the screen: at one of its refreshes, or, where the
    /// screen was only just turned on, at some time by `now`.
    pub fn shown(&mut self, at: Option<Instant>, now: Instant) {
        let (known, at) = (at.is_some(), at.unwrap_or(now));
        let gap = at.saturating_duration_since(self.at).as_secs_f64();
        let many = (gap / self.every).round().max(1.0);
        if known && self.known && gap < NEAR {
            let one = gap / many;
            if (one / self.every - 1.0).abs() < 0.03 {
                self.every += (one - self.every) / 16.0;
                self.other = (0, f64::MAX);
            } else {
                self.other = (self.other.0 + 1, self.other.1.min(one));
                if self.other.0 >= SURE {
                    (self.every, self.other) = (self.other.1, (0, f64::MAX));
                }
            }
        }
        (self.at, self.nth, self.known) = (at, self.nth + many as i64, known);
    }

    /// Which refresh is the last by now.
    fn last(&self, now: Instant) -> i64 {
        self.nth + ((now.saturating_duration_since(self.at).as_secs_f64() + EARLY) / self.every) as i64
    }

    /// Begin a tick if one is due, with each frame shown for `each` refreshes:
    /// how much later than the last one's its frame is seen, in seconds.
    pub fn tick(&mut self, now: Instant, each: i64) -> Option<f32> {
        let last = self.last(now);
        if last < self.begun + each {
            return None;
        }
        self.begun = last;
        let passed = (last + 1 - self.seen).max(0);
        self.seen = last + 1;
        Some((passed as f64 * self.every) as f32)
    }

    /// How long it is until the next tick, `wake` seconds at the least after
    /// the last one as the app counts them.
    pub fn wait(&self, now: Instant, wake: f32, each: i64) -> Duration {
        let ahead = ((f64::from(wake.min(1.0e6)) / self.every - SLACK).ceil() as i64).max(each);
        let due = (self.begun + ahead - self.nth) as f64 * self.every;
        Duration::from_secs_f64((due - now.saturating_duration_since(self.at).as_secs_f64()).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const Y2: f64 = 0.015_407;

    fn after(start: Instant, seconds: f64) -> Instant {
        start + Duration::from_secs_f64(seconds)
    }

    /// The loop, on a screen that refreshes every `real` seconds and says it
    /// does every `said`: each tick draws a frame, which takes `takes`
    /// seconds, and the app wants the next `wake` seconds after. For each
    /// frame, at which refresh it came on and what time it showed.
    fn run(real: f64, said: f64, each: impl Fn(&Beat) -> i64, wake: f32, takes: impl Fn(usize) -> f64) -> (Vec<(i64, f64)>, Beat) {
        let start = Instant::now();
        let mut beat = Beat::new(start, said);
        let (mut now, mut clock, mut frames) = (0.0f64, 0.0f64, Vec::new());
        while frames.len() < 400 {
            let each = each(&beat);
            if let Some(dt) = beat.tick(after(start, now), each) {
                clock += f64::from(dt);
                let shown = ((now + takes(frames.len())) / real).ceil().max(1.0);
                now = shown * real;
                beat.shown(Some(after(start, now)), after(start, now));
                frames.push((shown as i64, clock));
            }
            // The wait is in whole milliseconds, and ends a little late.
            let wait = beat.wait(after(start, now), wake, each);
            now += if wait.is_zero() { 0.0 } else { (wait.as_millis().max(1) as f64) / 1000.0 + 0.0002 } + 0.0003;
        }
        (frames, beat)
    }

    #[test]
    fn each_refresh_has_its_frame_and_each_frame_its_moment() {
        let (frames, beat) = run(Y2, Y2, |b| b.each(60), 0.0, |_| 0.009);
        assert_eq!((beat.each(60), beat.each(30), beat.each(15)), (1, 2, 4));
        for pair in frames[1..].windows(2) {
            assert_eq!(pair[1].0 - pair[0].0, 1, "no refresh repeats a frame");
            assert!((pair[1].1 - pair[0].1 - Y2).abs() < 1e-5, "and each is a refresh on from the last");
        }
    }

    #[test]
    fn fewer_frames_come_at_even_refreshes() {
        for (most, each) in [(30, 2), (15, 4)] {
            let (frames, _) = run(Y2, Y2, |b| b.each(most), 0.0, |_| 0.009);
            assert!(frames[1..].windows(2).all(|pair| pair[1].0 - pair[0].0 == each), "{most}");
        }
        // So do those the app asks for itself.
        let (frames, _) = run(Y2, Y2, |b| b.each(60), 3.0 * Y2 as f32, |_| 0.009);
        assert!(frames[1..].windows(2).all(|pair| pair[1].0 - pair[0].0 == 3));
        // A screen of sixty a second has thirty and fifteen just so.
        let sixty = Beat::new(Instant::now(), 1.0 / 59.94);
        assert_eq!((sixty.each(60), sixty.each(30), sixty.each(15)), (1, 2, 4));
    }

    #[test]
    fn after_a_late_frame_the_next_shows_the_moment_it_is_seen_at() {
        let (frames, _) = run(Y2, Y2, |b| b.each(60), 0.0, |n| if n % 50 == 49 { 0.020 } else { 0.009 });
        let late = frames.windows(2).filter(|pair| pair[1].0 - pair[0].0 == 2).count();
        assert!((7..=8).contains(&late), "{late}");
        // Every frame but a late one itself stands for the refresh it came at.
        let off = frames.iter().skip(1).filter(|(shown, clock)| (*shown as f64 * Y2 - clock - (frames[1].0 as f64 * Y2 - frames[1].1)).abs() > 1e-3).count();
        assert!(off <= late, "{off} of {late}");
    }

    #[test]
    fn the_beat_is_found_when_the_screen_says_another() {
        for (real, said) in [(Y2, 1.0 / 60.0), (1.0 / 60.0, Y2), (1.0 / 60.0, 1.0 / 60.0)] {
            let (_, beat) = run(real, said, |b| b.each(60), 0.0, |_| 0.008);
            assert!((f64::from(beat.every()) / real - 1.0).abs() < 0.002, "{} for {real}", beat.every());
        }
    }

    #[test]
    fn neither_a_start_out_of_step_nor_a_late_word_changes_the_beat() {
        let start = Instant::now();
        let mut beat = Beat::new(start, Y2);
        // The screen comes on at any time, and its first refresh soon after.
        beat.shown(None, after(start, 0.3));
        beat.shown(Some(after(start, 0.306)), after(start, 0.306));
        assert_eq!(f64::from(beat.every()), f64::from(Y2 as f32));
        // The word of one refresh is five milliseconds late, twice.
        for n in 1..100 {
            let at = after(start, 0.306 + n as f64 * Y2 + if n % 40 == 20 { 0.005 } else { 0.0 });
            beat.shown(Some(at), at);
            assert!((f64::from(beat.every()) / Y2 - 1.0).abs() < 0.001, "{} at {n}", beat.every());
        }
    }

    #[test]
    fn a_tick_that_draws_nothing_does_not_run_on() {
        let start = Instant::now();
        let mut beat = Beat::new(start, Y2);
        // A second of a loop that looks every millisecond, as when events come.
        let ticks: Vec<f32> = (0..1000).filter_map(|ms| beat.tick(after(start, ms as f64 / 1000.0), 1)).collect();
        assert!((64..=66).contains(&ticks.len()), "{}", ticks.len());
        let all: f32 = ticks.iter().sum();
        assert!((all - 1.0).abs() < 0.04, "{all}");
        // Long after, all of the time has passed at once.
        let dt = beat.tick(after(start, 100.0), 1).unwrap();
        assert!((dt - 99.0).abs() < 0.05, "{dt}");
    }
}
