// SPDX-License-Identifier: AGPL-3.0-only

//! Lines of light: a bright line, and a glow to both sides of it that falls
//! off evenly.
//!
//! Along a row, how far a point is from a straight line goes in even steps,
//! and of a glow that falls off evenly there is as much less at each point as
//! at the one before. So all that is needed of a line in a row is where it is
//! crossed, and from there on it takes one multiplication a point. The glow
//! is soft beside the line itself, and is worked out at every second point of
//! every second row.

use std::sync::OnceLock;

use crate::fours::{Four, Fours, four, room};
use crate::glsl::*;
use crate::whole::ALL;

/// A line as it lights a row.
#[repr(C)]
pub struct Side {
    slope: i32,
    powers: [i16; 4],
    fourth: i16,
    spare: i16,
    glow: Four,
    core: Four,
    spark: Four,
}

impl Side {
    /// How much further from the line each point of a row is than the last,
    /// in pixels; how much of the glow there is a pixel further from it; and
    /// the light of the glow, of the bright line, and of what of that the
    /// bound leaves alone.
    pub fn new(slope: f32, fade: f32, glow: V3, core: V3, spark: V3) -> Side {
        // (The glow goes by twos. Between them it comes out a little too
        // light, since it falls off along a curve, so all of it is less.)
        let less = fade.powf(2.0 * slope.abs());
        let glow = glow * (FINE / (1.0 + 0.25 * fade.ln() * fade.ln()));
        let part = |v: f32| (v * ALL + 0.5) as i16;
        let (second, fourth) = (less * less, less * less * less * less);
        Side { slope: (slope * 65536.0) as i32, powers: [1.0, less, second, less * second].map(part), fourth: part(fourth), spare: 0, glow: four(glow), core: four(core), spark: four(spark) }
    }
}

impl Side {
    /// How much further from it each point is than the last, in 65536ths.
    #[inline(always)]
    pub fn slope(&self) -> i32 {
        self.slope
    }
}

/// A stretch of a row that is lit by one.
#[repr(C)]
pub struct Stretch {
    pub from: u16,
    /// The first point past the line, or whichever end is nearest to it, and
    /// how far that is from it, in 65536ths of a pixel.
    pub cross: u16,
    pub to: u16,
    pub side: u16,
    pub off: i32,
}

/// How a line's light falls off.
pub struct Beam {
    fades: Vec<i16>,
    cores: Vec<i16>,
}

impl Beam {
    /// `glow` and `core` of how far from the line it is, in pixels, and how
    /// far each is seen.
    pub fn new(glow: impl Fn(f32) -> f32, reach: f32, core: impl Fn(f32) -> f32, near: f32) -> Beam {
        let table = |of: &dyn Fn(f32) -> f32, fine: f32, reach: f32| (0..(reach * fine) as usize + 2).map(|i| (of((i as f32 + 0.5) / fine) * ALL + 0.5) as i16).collect();
        Beam { fades: table(&glow, 64.0, reach), cores: table(&core, 256.0, near) }
    }
}

/// How many more points there is room for at either end of a row.
const ROOM: usize = 4;

/// How many times as finely as other light the glow is kept, since much of it
/// comes together from many lines.
const FINE: f32 = 4.0;

/// Every second point of every second row, each row worked out by whoever
/// needs it first.
pub struct Glow {
    wide: usize,
    rows: Vec<OnceLock<Vec<Four>>>,
}

impl Glow {
    pub fn new(wide: usize, high: usize) -> Glow {
        Glow { wide: wide.div_ceil(2) + 1, rows: (0..high.div_ceil(2) + 1).map(|_| OnceLock::new()).collect() }
    }

    /// How many points a row of it has.
    pub fn wide(&self) -> usize {
        self.wide
    }

    /// The light of a row, given what lights each that is needed for it:
    /// `of` lists that for a row of the screen, by twos.
    pub fn light(&self, y: usize, ground: V3, beam: &Beam, sides: &[Side], of: impl Fn(usize, &mut Vec<Stretch>)) -> Fours {
        let row = |n: usize| {
            self.rows[n].get_or_init(|| {
                let mut stretches = Vec::with_capacity(256);
                of(2 * n, &mut stretches);
                let mut light = vec![four(ground * FINE); self.wide + 2 * ROOM];
                check(&stretches, self.wide, sides);
                let far = beam.fades.len() as i32;
                assert!(stretches.iter().all(|s| (s.off.abs() >> 10) + 128 < far));
                // SAFETY: every stretch is within the row, which has four more
                // points at either end, and lit by one of `sides`; and it
                // begins near enough to its line for the table.
                unsafe { sonora_beams_glow(light[ROOM..].as_mut_ptr(), sides.as_ptr(), stretches.as_ptr(), stretches.len() as i32, beam.fades.as_ptr()) }
                light
            })
        };
        let (above, below) = (row(y / 2), row(y.div_ceil(2)));
        let many = 2 * (self.wide - 1);
        let mut light = vec![[0; 4]; room(many)];
        // SAFETY: both have one point more than half as many as it writes.
        unsafe { sonora_beams_spread(light.as_mut_ptr(), above[ROOM..].as_ptr(), below[ROOM..].as_ptr(), many as i32) }
        Fours { spark: vec![[0; 4]; light.len()], light }
    }
}

/// Whether every stretch is within a row of so many points, and by a side
/// there is.
fn check(stretches: &[Stretch], many: usize, sides: &[Side]) {
    assert!(stretches.iter().all(|s| s.from <= s.cross && s.cross <= s.to && usize::from(s.to) <= many && usize::from(s.side) < sides.len()));
}

unsafe extern "C" {
    fn sonora_beams_glow(light: *mut Four, sides: *const Side, stretches: *const Stretch, n: i32, fades: *const i16);
    #[allow(clippy::too_many_arguments)]
    fn sonora_beams_core(light: *mut Four, spark: *mut Four, sides: *const Side, stretches: *const Stretch, n: i32, cores: *const i16, reach: i32);
    fn sonora_beams_spread(light: *mut Four, above: *const Four, below: *const Four, n: i32);
}

impl Fours {
    /// Add the bright lines that come into the row.
    pub fn lines(&mut self, beam: &Beam, sides: &[Side], stretches: &[Stretch]) {
        assert!(self.spark.len() == self.light.len());
        check(stretches, self.light.len(), sides);
        // SAFETY: as for the glow, and it stops where the table does.
        unsafe { sonora_beams_core(self.light.as_mut_ptr(), self.spark.as_mut_ptr(), sides.as_ptr(), stretches.as_ptr(), stretches.len() as i32, beam.cores.as_ptr(), beam.cores.len() as i32) }
    }
}
