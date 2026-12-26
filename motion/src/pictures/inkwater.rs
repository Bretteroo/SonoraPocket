// SPDX-License-Identifier: AGPL-3.0-only

//! Ink let into clear water: three plumes that fall, spread, and are torn by
//! the stir of it, with light through the tank from behind.
//!
//! Five eddies say where the water at a point comes from, each finer than the
//! one before and carried by it. The first two are worked out at every fourth
//! point of every fourth row, and the next two at every other one of every
//! other row, where the last and the ink are, too, and how all of it is shown
//! (`halves`). What is shown goes between those by a curve, but for the eights
//! where it bends much: those have the last eddy and the ink worked out at
//! every point. The folds of a plume are noise that stands still in the water
//! and only falls with it, so they are read from a square of it that is kept,
//! of which a row is made anew now and then.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use crate::eights::inkwater::{self as eights, DEEP, DOWN, EDDIES, ENDS, Eddy, FINE, INK, PLACES, Plume, SQUARE, Slopes, TAKES, TOP, Water};
use crate::eights::{self as every, Left, Shared, Spare, whole};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where each plume falls, how quick it is, and how far beside the first two
/// the third is read.
const FALLS: [f32; 3] = [-0.62, 0.95, 0.2];
const PACE: [f32; 3] = [1.0, 1.1, 0.9];
const BESIDE: [f32; 3] = [0.0, 0.0, 0.05];
/// How far from where it falls a plume may be seen.
const REACH: f32 = 2.43;
/// Where what is shown bends by more than so many steps every point is worked
/// out; and so it is everywhere if points are further apart than this.
const BENDS: f32 = 24.0;
const FINE_ENOUGH: f32 = 1.6;
/// How many points apart it is known how far off the light is.
const FAR: usize = 16;

/// The folds of the plumes: for each what its noise begins with, and which rows
/// of it there are.
#[derive(Clone)]
struct Folds {
    seeds: [f32; 3],
    rows: [Range<i64>; 3],
    of: [Vec<u8>; 3],
}

struct Frame {
    /// Where the first point is in the water, and how far apart points are.
    first: V2,
    on: f32,
    /// How many of every other point a row has.
    many: usize,
    slopes: Arc<Slopes>,
    eddies: [Eddy; EDDIES],
    middles: Vec<[i16; 4]>,
    ends: Vec<[i16; 4]>,
    folds: Arc<Folds>,
    /// Where in the folds the middle of the picture is, and in the threads.
    places: [[(f64, f64); 2]; 3],
    takes: Arc<[Vec<[i16; 4]>; 3]>,
    much: f32,
    clear: [i16; 4],
    further: [i16; 4],
    /// How far off the light is, in rows of so many.
    far: Vec<i16>,
    across: usize,
    fours: Shared<Vec<i16>>,
    halves: Shared<Vec<i16>>,
    sharp: Shared<Vec<u8>>,
}

static ROOM: Spare<Room> = Spare::new();

#[derive(Default)]
struct Room {
    far: Vec<i16>,
    between: Vec<i16>,
    sharp: Vec<u8>,
}

/// What so much ink leaves of the light, by its color.
fn takes(ink: V3) -> Vec<[i16; 4]> {
    (0..TAKES).map(|i| {
        let much = 1.9 * 1.08 * (1.0 - (-1.5 * i as f32 / INK).exp());
        let left = |of: f32| ((-much * of).exp() * 32767.0) as i16;
        [left(ink.x), left(ink.y), left(ink.z), 0]
    }).collect()
}

/// The folds for this frame, those rows made that weren't there.
fn folds(s: &Stage, seeds: [f32; 3]) -> Arc<Folds> {
    static KEPT: Mutex<Option<Arc<Folds>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.is_none() {
        keeping(&KEPT);
    }
    let mut now = kept.take().filter(|kept| kept.seeds == seeds).unwrap_or_else(|| {
        Arc::new(Folds { seeds, rows: [0..0, 0..0, 0..0], of: std::array::from_fn(|_| vec![0; SQUARE * (SQUARE + 1) + 1]) })
    });
    for k in 0..3 {
        let from = fold_down(k, seeds[k], s.time) + 1.5 * TOP;
        let from = (from * FINE).floor() as i64 - 1;
        let needed = from..from + (1.5 * DEEP as f64 / DOWN * FINE) as i64 + 4;
        if needed == now.rows[k] {
            continue;
        }
        let all = Arc::make_mut(&mut now);
        // (Time goes one way: what is missing is at one end, or it is all.)
        let had = &all.rows[k];
        let new = if had.contains(&needed.start) { had.end..needed.end } else if had.contains(&(needed.end - 1)) { needed.start..had.start } else { needed.clone() };
        eights::folds(s, 2.3 * (FALLS[k] - REACH) + seeds[k], new, &mut all.of[k]);
        all.rows[k] = needed;
    }
    *kept = Some(now.clone());
    now
}

/// How far down in the noise of its folds the middle of the picture is.
fn fold_down(k: usize, seed: f32, t: f32) -> f64 {
    f64::from(1.5 * BESIDE[k] + seed) - f64::from(t * PACE[k]) * 0.12
}

pub fn prepare(s: &Stage) -> Prep {
    static TAKES: Once<[V3; 3], [Vec<[i16; 4]>; 3]> = Once::new();
    static LEFT: [Left<Vec<i16>>; 2] = [const { Left::new() }; 2];
    static MARKS: Left<Vec<u8>> = Left::new();
    let t = s.time;
    let corner = s.to_sonora(0.0, 0.0);
    let step = s.to_sonora(1.0, 0.0).x - corner.x;
    let first = (corner + v2(0.5, 0.5) * step - v2(400.0, 225.0) + 0.3 * s.pan) * (1.0 / 225.0);
    let on = step / 225.0;
    let many = every::halves(whole(s.screen.0 as usize));
    let own = s.own(2.0);
    let seeds = [3.0 + own.x.floor(), 11.0 + own.y.floor(), 23.0];

    // The plumes, by how far down a place is.
    let (mut middles, mut ends) = (Vec::with_capacity(DEEP), Vec::with_capacity(DEEP));
    for i in 0..DEEP {
        let y = (TOP + (i as f64 + 0.5) / DOWN) as f32;
        let down = |k: usize| y + BESIDE[k] + 1.15;
        let middle = |k: usize| ((FALLS[k] - BESIDE[k] + 0.121 * (1.4 * down(k) - 0.07 * t * PACE[k] + seeds[k]).sin() * down(k)) * PLACES as f32) as i16;
        let over = |k: usize| eights::over(f64::from(0.1 + 0.27 * down(k)));
        let end = |k: usize, much: f32| (32767.0 * much / ENDS * smoothstep(-0.1, 0.25, down(k)) * (1.25 - 0.32 * down(k)).max(0.0)) as i16;
        middles.push([middle(0), middle(1), middle(2), over(0)]);
        ends.push([end(0, 1.0), end(2, 0.55), over(2), 0]);
    }
    let places = std::array::from_fn(|k| {
        let (seed, beside, t) = (f64::from(seeds[k]), f64::from(BESIDE[k]), f64::from(t * PACE[k]));
        [(-2.3 * f64::from(FALLS[k] - BESIDE[k] - REACH), fold_down(k, seeds[k], s.time)), (5.5 * beside + 3.0 * seed, 3.2 * beside - 0.17 * t + 3.0 * seed)]
    });

    // How far off the light is: from eight points before the first on, and a
    // row before the first one.
    let across = whole(many / 8 + 2);
    let far = (0..s.screen.1 as usize / FAR + 4).flat_map(|row| (0..across).map(move |n| (n, row))).map(|(n, row)| {
        let q = first + v2((FAR * n) as f32 - 8.0, (FAR * row) as f32 - FAR as f32) * on;
        ((0.25 + 0.275 * (q - v2(0.3, -0.3)).length()) * 32768.0).min(32767.0) as i16
    }).collect();
    let light = |c: V3| [(c.x * 16384.0) as i16, (c.y * 16384.0) as i16, (c.z * 16384.0) as i16, 0];
    let inks = [s.c[1], s.c[2], s.c[4]];
    prepared(Frame {
        first, on, many, middles, ends, places, far, across,
        slopes: eights::slopes(),
        eddies: std::array::from_fn(|k| Eddy::new(k as i32, t)),
        folds: folds(s, seeds),
        takes: TAKES.get(inks, || inks.map(takes)),
        much: 1.0 + 0.4 * s.mv[3],
        clear: light(s.c[0]),
        further: light(s.c[3] - s.c[0]),
        fours: Shared::new(&LEFT[0]),
        halves: Shared::new(&LEFT[1]),
        sharp: Shared::new(&MARKS),
    })
}

impl Frame {
    fn water(&self) -> Water<'_> {
        Water {
            slopes: &self.slopes,
            eddies: &self.eddies,
            middles: &self.middles,
            ends: &self.ends,
            plumes: std::array::from_fn(|k| Plume::new(&self.folds.of[k], &self.takes[k], self.places[k][0], self.places[k][1])),
            much: self.much,
            clear: self.clear,
            further: self.further,
        }
    }

    /// How far off the light is in the nth row.
    fn far(&self, n: i32, out: &mut Vec<i16>) {
        let at = (n + FAR as i32) as usize;
        let row = |k: usize| &self.far[k * self.across..(k + 1) * self.across];
        out.resize(self.across, 0);
        every::between([row(at / FAR), row(at / FAR + 1)], (at % FAR) as f32 / FAR as f32, out);
    }

    /// Where the water of every fourth point comes from, in every fourth row.
    fn fours(&self, n: i32) -> Arc<Vec<i16>> {
        self.fours.get((n + 2) as usize, |made| {
            let mut out = made.unwrap_or_default();
            out.resize(2 * eights::fours(self.many), 0);
            let at = |k: i32| f64::from(self.first.x) + f64::from(k) * f64::from(self.on);
            eights::line(&self.slopes, &self.eddies, (at(-16), at(4) - at(0)), f64::from(self.first.y + (4 * n) as f32 * self.on), &mut out);
            out
        })
    }

    /// Every other point of every other row.
    fn halves(&self, s: &Stage, n: i32) -> Arc<Vec<i16>> {
        self.halves.get((n + 1) as usize, |made| {
            let mut out = made.unwrap_or_default();
            out.resize(5 * self.many, 0);
            let of = n.div_euclid(2);
            let rows: Vec<Arc<Vec<i16>>> = if n % 2 == 0 { vec![self.fours(of)] } else { (of - 1..of + 3).map(|n| self.fours(n)).collect() };
            let rows: [&[i16]; 4] = std::array::from_fn(|k| rows.get(k).map_or(&[][..], |row| row));
            ROOM.with(|room| {
                self.far(2 * n, &mut room.far);
                self.water().halves(s, &rows[..if n % 2 == 0 { 1 } else { 4 }], &room.far, &mut out);
            });
            out
        })
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let points = row.rgba.len() / 4;
    let n = ((row.y - s.to_sonora(0.0, 0.0).y) / row.step).max(0.0) as i32;
    let (of, odd) = (n / 2, n % 2 == 1);
    // This row of every other point, or two before it and two after.
    let kept: [Option<Arc<Vec<i16>>>; 4] = std::array::from_fn(|k| if odd { Some(frame.halves(s, of + k as i32 - 1)) } else { (k == 0).then(|| frame.halves(s, of)) });
    let rows: [&[i16]; 4] = std::array::from_fn(|k| kept[k].as_ref().map_or(&[][..], |row| row));
    let rows = &rows[..if odd { 4 } else { 1 }];
    let eights_ = points.div_ceil(8);
    let sharp = |n: i32| frame.sharp.get(n as usize, |made| {
        let mut out = made.unwrap_or_default();
        out.resize(eights_, 0);
        let rows = [n - 1, n, n + 1].map(|n| frame.halves(s, n));
        eights::sharp(rows.each_ref().map(|row| &row[..]), BENDS, &mut out);
        out
    });
    ROOM.with(|room| {
        if row.step > FINE_ENOUGH {
            room.sharp.clear();
            room.sharp.resize(eights_, 1);
        } else {
            // (What bends on the way down shows only between two rows.)
            room.sharp.clone_from(&sharp(of));
            if odd {
                room.sharp.iter_mut().zip(sharp(of + 1).iter()).for_each(|(here, below)| *here |= below);
            } else {
                room.sharp.iter_mut().for_each(|here| *here &= 1);
            }
        }
        every::from_halves(rows, frame.many, &room.sharp, &mut room.between, row.rgba);
        if room.sharp.iter().any(|sharp| *sharp != 0) {
            frame.far(n, &mut room.far);
            frame.water().row(s, rows, &room.far, &room.sharp, row.rgba);
        }
    });
}
