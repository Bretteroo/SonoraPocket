// SPDX-License-Identifier: AGPL-3.0-only

//! The beams of impossible (../lanes/lattice.c): three sets of them, each
//! over the next and under the one before. Where a place is across a set and
//! along it goes evenly along a row, so a row only needs to know where it
//! begins; the colors along each beam are worked out once a frame.

use std::f64::consts::TAU;

use crate::eights::Held;
use crate::fours::Four;
use crate::glsl::*;
use crate::whole;
use crate::{Row, Stage};

pub const SETS: usize = 3;
/// How far it is from beam to beam, and half as wide as one is.
pub const APART: f32 = 118.0;
pub const HALF: f32 = 22.0;
/// A color is worked out so often along a beam.
const EVERY: f32 = 8.0;
/// So far off an edge, the line along it can't be seen any more.
const SEEN: f32 = 2.0;

/// The color of one side of a beam, and how much of the light that runs along
/// it is in that.
type Side = Four;

/// The colors along a beam.
pub struct Ring {
    /// Five of them, and the first two again.
    pub inks: [[f32; 4]; 7],
    /// Of the lower side of a beam and of the upper one of each set, how much
    /// of such a color there is, and how much white.
    pub sides: [[[[f32; 4]; 2]; 2]; SETS],
}

/// Where a beam has which color: how far round the ring it is at some place,
/// and how far round the run of light is, once in 6.28; and how much further
/// they are with every unit along.
pub struct Way {
    pub ring: f64,
    pub run: f64,
}
pub const RING: f64 = 0.0042;
pub const RUN: f64 = 0.011;

#[repr(C)]
struct Beams {
    ramp: [i16; 8],
    samples: [i16; 4],
    colors: *const [Side; 2],
    many: i32,
    on: i32,
    along: i32,
    zones: [u8; 256],
}

#[repr(C)]
struct Told {
    sets: [Beams; SETS],
    kinds: [u8; 512],
    ground: [Four; 2],
}

#[repr(C)]
struct Start {
    at: i32,
    along: i32,
}

unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn sonora_lattice_colors(inks: *const [f32; 4], sides: *const [[f32; 4]; 2], on: f32, on_more: f32, round: f32, round_more: f32, many: i32, out: *mut [Side; 2]);
    #[allow(clippy::too_many_arguments)]
    fn sonora_lattice_row(lattice: *const Told, starts: *const Start, veil: *const i16, veiled: i32, shown: *const u8, held: *const i16, knee: i32, n: i32, rgba: *mut u8);
}

/// A number that goes evenly over the screen.
#[derive(Clone, Copy)]
pub struct Even {
    pub right: f64,
    pub down: f64,
    pub from: f64,
}

impl Even {
    fn at(self, x: f32, y: f32) -> f64 {
        self.from + self.right * f64::from(x) + self.down * f64::from(y)
    }

    /// The least and the most of it from one corner to the other.
    fn ends(self, from: V2, to: V2) -> (f64, f64) {
        let all = [self.at(from.x, from.y), self.at(to.x, from.y), self.at(from.x, to.y), self.at(to.x, to.y)];
        (all.iter().copied().fold(f64::INFINITY, f64::min), all.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    }
}

/// Where a set of beams lies.
#[derive(Clone, Copy)]
pub struct Set {
    /// How far across it a place is, a whole number being the middle of a
    /// beam, and how far along.
    pub across: Even,
    pub along: Even,
    /// How far across it from a pixel's middle its four samples are, in units.
    pub samples: [f32; 4],
}

/// All of them, for one frame.
pub struct Lattice {
    told: Told,
    sets: [Set; SETS],
    /// The first beam of each set that there is a color for, and where along
    /// it those begin.
    from: [(f64, f64); SETS],
    /// What the pointers go to, and how many points of a row there is room
    /// for.
    colors: [Vec<[Side; 2]>; SETS],
    reach: (V2, V2),
}

// SAFETY: the pointers in it go to what it holds itself and never changes.
unsafe impl Send for Lattice {}
unsafe impl Sync for Lattice {}

impl Lattice {
    /// For rows from one corner to the other, with points `step` apart.
    /// `way` says for a set and a beam where along the ring it is at a place
    /// along it.
    pub fn new(sets: [Set; SETS], ground: [Four; 2], from: V2, to: V2, step: f32, ring: &Ring, way: impl Fn(usize, f64, f64) -> Way) -> Lattice {
        // (Rows are gone along in whole eights, and one color further.)
        let reach = (from, v2(to.x + 16.0 * step, to.y));
        let unit = 65536.0 / APART;
        let every = f64::from(EVERY);
        let laid = sets.map(|set| {
            let (low, high) = set.across.ends(reach.0, reach.1);
            let first = (low + 0.5).floor();
            let beams = ((high + 0.5).floor() - first) as usize + 1;
            let (low, high) = set.along.ends(reach.0, reach.1);
            ((first, low - every), beams, (((high - low) / every) as usize + 4).next_multiple_of(4))
        });
        let colors: [Vec<[Side; 2]>; SETS] = std::array::from_fn(|k| {
            let ((first, start), beams, many) = laid[k];
            let mut all = vec![[[0; 4]; 2]; beams * many];
            for (i, beam) in all.chunks_exact_mut(many).enumerate() {
                let way = way(k, first + i as f64, start);
                let (on, round) = (way.ring.rem_euclid(5.0) as f32, way.run.rem_euclid(TAU) as f32);
                // SAFETY: it reads seven inks and what there is of two sides,
                // and writes as many places as there are, a whole number of
                // fours.
                unsafe { sonora_lattice_colors(ring.inks.as_ptr(), ring.sides[k].as_ptr(), on, (RING * every) as f32, round, (RUN * every) as f32, many as i32, beam.as_mut_ptr()) };
            }
            all
        });
        let told = Told {
            sets: std::array::from_fn(|k| {
                let slope = sets[k].across.right * f64::from(step);
                let ramp: [i16; 8] = std::array::from_fn(|i| (slope * i as f64 * 65536.0).round() as i16);
                // What the eight can lie on, wherever the first of them is
                // within a 256th of the way from beam to beam.
                let last = i32::from(ramp[7]);
                let (low, high) = (last.min(0), 255 + last.max(0));
                let sample = (sets[k].samples.iter().fold(0.0, |most: f32, v| most.max(v.abs())) * unit) as i32 + 2;
                let half = (HALF * unit) as i32;
                let seen = (SEEN * unit) as i32;
                Beams {
                    ramp,
                    samples: sets[k].samples.map(|v| ((HALF + v) * unit).round() as i16),
                    colors: colors[k].as_ptr(),
                    many: laid[k].2 as i32,
                    on: (slope * 8.0 * 16777216.0).round() as i32,
                    along: (sets[k].along.right * f64::from(step) * 8.0 / every * 65536.0).round() as i32,
                    zones: std::array::from_fn(|i| {
                        let at = (i as u8 as i8 as i32) << 8;
                        let (low, high) = (at + low, at + high);
                        // (There is no beam on the other side: they are
                        // far enough apart.)
                        if low - sample > half && high + sample < 65536 - half || high + sample < -half && low - sample > half - 65536 {
                            return 0;
                        }
                        let sides = u8::from(low - sample < 0 || high + sample > 65536 - half) | u8::from(high + sample >= 0 || low - sample < half - 65536) << 1;
                        let clear = low - seen > -half && high + seen < 0 || low - seen > 0 && high + seen < half;
                        if clear { sides } else { sides | 4 }
                    }),
                }
            }),
            // Each set lies over the next.
            kinds: std::array::from_fn(|zones| {
                let zone = |k: usize| zones >> (3 * (k % SETS)) & 7;
                let there = (0..SETS).filter(|&k| zone(k) > 0).count();
                match (0..SETS).find(|&k| matches!(zone(k), 1 | 2) && zone(k + SETS - 1) == 0) {
                    Some(k) => (2 * k + zone(k)) as u8,
                    None if there == 0 => 0,
                    None if there == 1 => 8 + (0..SETS).find(|&k| zone(k) > 0).unwrap_or(0) as u8,
                    None if there == 2 => 11 + (0..SETS).find(|&k| zone(k) > 0 && zone(k + 1) > 0).unwrap_or(0) as u8,
                    None => 7,
                }
            }),
            ground,
        };
        Lattice { told, sets, from: laid.map(|(from, ..)| from), colors, reach }
    }

    /// Paint a row, and lay over it so much of the ground as `veil` says for
    /// each point, times `much`.
    pub fn show(&self, stage: &Stage, held: &Held, veil: Option<(&[i16], f32)>, row: &mut Row) {
        let n = row.rgba.len() / 4;
        let (from, to) = self.reach;
        assert!(row.x >= from.x && row.x + n.next_multiple_of(8) as f32 * row.step <= to.x && row.y >= from.y && row.y <= to.y);
        assert!(self.colors.iter().all(|colors| !colors.is_empty()));
        assert!(veil.is_none_or(|(veil, _)| veil.len() >= n.next_multiple_of(8)));
        let starts: [Start; SETS] = std::array::from_fn(|k| {
            let (first, start) = self.from[k];
            let set = &self.sets[k];
            Start { at: ((set.across.at(row.x, row.y) - first) * 16777216.0).round() as i32, along: ((set.along.at(row.x, row.y) - start) / f64::from(EVERY) * 65536.0).round() as i32 }
        });
        let (veil, much) = veil.map_or((std::ptr::null(), 0.0), |(veil, much)| (veil.as_ptr(), much));
        // SAFETY: the row lies within what the colors were laid out for, so
        // that every beam and every place along it that it comes by is there;
        // it writes only the points of the row, and reads the veil in whole
        // eights, for which there is room.
        unsafe { sonora_lattice_row(&self.told, starts.as_ptr(), veil, i32::from(whole::part(much)), whole::shown(stage), held.table().as_ptr(), held.knee(), n as i32, row.rgba.as_mut_ptr()) }
    }
}
