// SPDX-License-Identifier: AGPL-3.0-only

//! The controller's sounds: a tick under each key, a brighter one for a
//! key of the on-screen keyboard, a small one for each detent of the
//! wheel, a struck-out sound for a track removed from the queue, a knock
//! for the charger going in or out, and the chord the controller comes on
//! with.
//!
//! They are Sonora's (its CR300 theme, sound.js), made the same way:
//! noise or a single pulse through narrow filters with fast decays, and
//! for the chord, oscillators and struck sines. Sonora makes them with a
//! browser's audio graph; this makes the same graph by hand, so the
//! numbers here are that file's numbers. Nothing is recorded.

use std::f32::consts::TAU;

/// Samples a second of everything made here. One channel.
pub const RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    /// A key on the case.
    Key,
    /// A key of the keyboard on the screen.
    Typed,
    /// One detent of the wheel; `soft` when it comes on the heels of
    /// another, so that a fast turn purrs.
    Detent { soft: bool },
    /// A track struck out of the queue.
    Delete,
    /// The charger going in, or with `lift` coming out. Sonora's
    /// controller makes it going into its cradle.
    Seat { lift: bool },
    /// The controller coming on.
    Boot,
}

/// Which sounds the owner wants: Sonora's three choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    On,
    KeyboardOnly,
    Off,
}

impl Wanted {
    pub fn from_setting(text: &str) -> Wanted {
        match text {
            "off" | "0" => Wanted::Off,
            "keyboard" => Wanted::KeyboardOnly,
            _ => Wanted::On,
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Wanted::On => "on",
            Wanted::KeyboardOnly => "keyboard",
            Wanted::Off => "off",
        }
    }

    pub fn next(self) -> Wanted {
        match self {
            Wanted::On => Wanted::KeyboardOnly,
            Wanted::KeyboardOnly => Wanted::Off,
            Wanted::Off => Wanted::On,
        }
    }

    /// True if `sound` is to be heard.
    pub fn allows(self, sound: Sound) -> bool {
        match self {
            Wanted::On => true,
            Wanted::KeyboardOnly => sound == Sound::Typed,
            Wanted::Off => false,
        }
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Band,
    Low,
}

/// A browser's second-order filter, one sample at a time.
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Filter {
    fn new(pass: Pass, freq: f32, q: f32) -> Filter {
        let mut filter = Filter { b: [0.0; 3], a: [0.0; 2], x: [0.0; 2], y: [0.0; 2] };
        filter.tune(pass, freq, q);
        filter
    }

    fn tune(&mut self, pass: Pass, freq: f32, q: f32) {
        let w = TAU * freq / RATE as f32;
        let (sin, cos) = w.sin_cos();
        let (b, a0, a) = match pass {
            Pass::Band => {
                let alpha = sin / (2.0 * q);
                ([alpha, 0.0, -alpha], 1.0 + alpha, [-2.0 * cos, 1.0 - alpha])
            }
            // A low-pass filter's Q is in decibels there.
            Pass::Low => {
                let alpha = sin / (2.0 * 10f32.powf(q / 20.0));
                ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], 1.0 + alpha, [-2.0 * cos, 1.0 - alpha])
            }
        };
        self.b = b.map(|v| v / a0);
        self.a = a.map(|v| v / a0);
    }

    fn step(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// A value that goes from point to point along exponential curves, as a
/// browser's `exponentialRampToValueAtTime` does. Before the first point
/// and after the last it holds.
fn ramp(points: &[(f32, f32)], t: f32) -> f32 {
    if t <= points[0].0 {
        return points[0].1;
    }
    for pair in points.windows(2) {
        let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
        if t < t1 {
            return v0 * (v1 / v0).powf((t - t0) / (t1 - t0));
        }
    }
    points[points.len() - 1].1
}

/// The same 60 ms of noise every sound is cut from.
fn noise() -> Vec<f32> {
    let mut state = 0x2545_f491u32;
    (0..(RATE as f32 * 0.06).round() as usize)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 * 2.0 - 1.0
        })
        .collect()
}

struct Mix {
    samples: Vec<f32>,
}

impl Mix {
    fn new(seconds: f32) -> Mix {
        Mix { samples: vec![0.0; (seconds * RATE as f32).ceil() as usize] }
    }

    fn add(&mut self, at: f32, mut value: impl FnMut(f32) -> f32, length: f32) {
        let first = (at * RATE as f32).round() as usize;
        for n in 0..(length * RATE as f32) as usize {
            if let Some(sample) = self.samples.get_mut(first + n) {
                *sample += value(n as f32 / RATE as f32);
            }
        }
    }

    /// Noise through one filter with a fast rise and a decay.
    fn burst(&mut self, at: f32, pass: Pass, freq: f32, q: f32, peak: f32, rise: f32, decay: f32, length: f32) {
        let noise = noise();
        let mut filter = Filter::new(pass, freq, q);
        let envelope = [(0.0, 0.0001), (rise, peak), (decay, 0.0001)];
        let mut n = 0;
        self.add(
            at,
            |t| {
                let x = noise.get(n).copied().unwrap_or(0.0);
                n += 1;
                filter.step(x) * ramp(&envelope, t)
            },
            length,
        );
    }

    fn finish(self) -> Vec<i16> {
        self.samples.into_iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    }
}

fn saw(phase: f32) -> f32 {
    2.0 * (phase - (phase + 0.5).floor())
}

fn triangle(phase: f32) -> f32 {
    2.0 * saw(phase + 0.25).abs() - 1.0
}

fn boot() -> Mix {
    const E3: f32 = 164.81;
    const B3: f32 = 246.94;
    const E6: f32 = 1318.51;
    let start = 0.05;
    let mut mix = Mix::new(3.5);
    // Five voices swell in, the third making the chord major.
    let voices: [(f32, f32, f32, f32, bool); 5] =
        [(E3, 0.55, 0.0, -6.0, true), (E3, 0.55, 0.0, 6.0, true), (B3, 0.45, 0.15, 0.0, true), (E3 / 2.0, 0.6, 0.0, 0.0, false), (E3 * 2.0 * 1.26, 0.4, 0.9, 0.0, true)];
    let mut phases = [0.0f32; 5];
    // A filter opens over the lot.
    let mut filter = Filter::new(Pass::Low, 200.0, 0.7);
    let cutoff = [(0.0, 200.0), (2.1, 3000.0)];
    let level = [(0.0, 0.0001), (1.5, 0.13), (2.24, 0.078), (3.2, 0.0001)];
    let mut n = 0u32;
    mix.add(
        start,
        |t| {
            if n % 32 == 0 {
                filter.tune(Pass::Low, ramp(&cutoff, t), 0.7);
            }
            n += 1;
            let mut sum = 0.0;
            for (voice, phase) in voices.iter().zip(phases.iter_mut()) {
                let (freq, peak, at, cents, is_saw) = *voice;
                if t < at {
                    continue;
                }
                *phase += freq * 2f32.powf(cents / 1200.0) / RATE as f32;
                let wave = if is_saw { saw(*phase) } else { triangle(*phase) };
                sum += wave * ramp(&[(at, 0.0001), (at + 0.45, peak)], t);
            }
            filter.step(sum) * ramp(&level, t)
        },
        3.3,
    );
    // A glitter of small bells falls and rises across it.
    for (i, freq) in [1975.53, E6 * 1.26, E6, 987.77, E6, E6 * 1.26, 1975.53, 2637.02].into_iter().enumerate() {
        let at = start + 1.3 + i as f32 * 0.085;
        for (mul, k) in [(1.0f32, 1.0f32), (2.76, 0.28), (5.4, 0.1)] {
            let length = 0.5 / if mul > 1.0 { 2.0 } else { 1.0 };
            let envelope = [(0.0, 0.0001), (0.005, 0.036 * k), (0.005 + length, 0.0001)];
            mix.add(at, |t| (TAU * freq * mul * t).sin() * ramp(&envelope, t), 0.6);
        }
    }
    mix
}

/// The samples of a sound, 16 bits each, `RATE` a second, one channel.
pub fn render(sound: Sound) -> Vec<i16> {
    let mix = match sound {
        Sound::Key => {
            let mut mix = Mix::new(0.06);
            mix.burst(0.0, Pass::Band, 2900.0, 1.4, 0.22, 0.002, 0.055, 0.06);
            mix
        }
        Sound::Typed => {
            let mut mix = Mix::new(0.027);
            mix.burst(0.0, Pass::Band, 5800.0, 1.1, 0.22, 0.002, 0.022, 0.027);
            mix
        }
        Sound::Detent { soft } => {
            // One sample at full height, through two sharp resonances.
            let level = if soft { 0.6 } else { 1.0 };
            let mut mix = Mix::new(0.05);
            for (freq, q, gain) in [(3600.0, 14.0, 2.6), (1800.0, 7.0, 1.1)] {
                let mut filter = Filter::new(Pass::Band, freq, q);
                let mut first = true;
                mix.add(0.0, |_| filter.step(if std::mem::take(&mut first) { 1.0 } else { 0.0 }) * gain * level, 0.05);
            }
            mix
        }
        Sound::Delete => {
            let mut mix = Mix::new(0.23);
            mix.burst(0.0, Pass::Band, 2600.0, 2.0, 0.1, 0.003, 0.03, 0.04);
            mix.burst(0.07, Pass::Band, 1400.0, 1.2, 0.34, 0.003, 0.055, 0.058);
            mix.burst(0.16, Pass::Band, 900.0, 1.6, 0.08, 0.003, 0.05, 0.058);
            mix
        }
        Sound::Seat { lift } => {
            let mut mix = Mix::new(0.11);
            if !lift {
                mix.burst(0.0, Pass::Low, 220.0, 0.8, 0.9, 0.003, 0.05, 0.058);
            }
            mix.burst(if lift { 0.0 } else { 0.03 }, Pass::Band, 3100.0, 2.2, if lift { 0.18 } else { 0.32 }, 0.003, 0.035, 0.045);
            mix.burst(if lift { 0.012 } else { 0.045 }, Pass::Band, 1500.0, 3.0, if lift { 0.08 } else { 0.16 }, 0.003, 0.045, 0.055);
            mix
        }
        Sound::Boot => boot(),
    };
    mix.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(samples: &[i16]) -> i32 {
        samples.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0)
    }

    #[test]
    fn every_sound_is_heard_ends_in_silence_and_never_clips() {
        for sound in [Sound::Key, Sound::Typed, Sound::Detent { soft: false }, Sound::Detent { soft: true }, Sound::Delete, Sound::Seat { lift: false }, Sound::Seat { lift: true }, Sound::Boot] {
            let samples = render(sound);
            let top = peak(&samples);
            assert!(top > 300, "{sound:?} is too quiet: {top}");
            assert!(top < 32767, "{sound:?} clips");
            let tail = &samples[samples.len() - samples.len() / 20..];
            assert!(peak(tail) < top / 8, "{sound:?} does not die away");
        }
    }

    #[test]
    fn the_sounds_are_as_long_and_as_bright_as_sonoras() {
        // Zero crossings a second, halved, is near the pitch of a narrow band.
        let pitch = |samples: &[i16]| {
            let crossings = samples.windows(2).filter(|p| (p[0] < 0) != (p[1] < 0)).count();
            crossings as f32 / 2.0 / (samples.len() as f32 / RATE as f32)
        };
        let key = render(Sound::Key);
        let typed = render(Sound::Typed);
        assert!((0.05..0.07).contains(&(key.len() as f32 / RATE as f32)));
        assert!(typed.len() * 2 < key.len(), "a typed key is a third as long");
        assert!(pitch(&typed) > pitch(&key) * 1.4, "and brighter");
        let boot = render(Sound::Boot);
        assert!((3.2..3.6).contains(&(boot.len() as f32 / RATE as f32)));
        assert!(peak(&render(Sound::Detent { soft: true })) < peak(&render(Sound::Detent { soft: false })));
    }

    #[test]
    fn the_setting_chooses_what_is_heard() {
        assert!(Wanted::On.allows(Sound::Detent { soft: false }) && Wanted::On.allows(Sound::Typed));
        assert!(Wanted::KeyboardOnly.allows(Sound::Typed) && !Wanted::KeyboardOnly.allows(Sound::Key));
        assert!(!Wanted::Off.allows(Sound::Typed));
        assert_eq!(Wanted::from_setting(Wanted::On.next().setting()), Wanted::KeyboardOnly);
        assert_eq!(Wanted::from_setting("nonsense"), Wanted::On);
    }
}
