// SPDX-License-Identifier: AGPL-3.0-only

//! What maelstrom has worked out in C (../../lanes/maelstrom.c).

use super::*;
use crate::kept::shared;

/// How many strips a sheet of folds is laid out in, how many numbers a
/// row of one has, and how many a row of the noise.
const STRIPS: usize = 17;
const ACROSS: usize = 72;
const GRAINS: usize = 520;
/// How many numbers are kept of each point.
const KEPT: usize = 9;

/// What the water is told, once a frame.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Water {
    pub wound: [u32; 2],
    pub wound9: [u32; 2],
    pub wound23: [u32; 2],
    pub back: [i32; 2],
    pub ahead: [i32; 2],
    pub seen: [i32; 2],
    pub gone: u32,
    pub gone9: u32,
    pub gone23: u32,
    pub up: u32,
    pub foams: i32,
    pub lamp: f32,
    pub blown: f32,
    pub colors: [[i16; 3]; 5],
}

/// The water as it is laid out once, while it is still: the folds of its
/// two turns, the noise they are made of, and the drops of the spindrift.
pub struct Still {
    rows: usize,
    folds: [Vec<i16>; 2],
    grain: [Vec<u8>; 2],
    drops: Vec<u8>,
}

impl Still {
    /// `rows` of the folds down, which has to be more than 63 of them.
    pub fn new(stage: &Stage, rows: usize) -> Still {
        let mut folds = [0, 1].map(|_| vec![0; STRIPS * rows * ACROSS]);
        shared(folds.iter_mut().zip(0..).flat_map(|(folds, layer)| folds.chunks_exact_mut(rows * ACROSS).zip(0..).map(move |(strip, n)| (layer, n, strip))), |(layer, n, strip)| {
            // SAFETY: it writes `rows` times `ACROSS` numbers.
            unsafe { sonora_maelstrom_folds(&Told::of(stage), layer, n, rows as i32, strip.as_mut_ptr()) }
        });
        let mut grain = [0, 1].map(|_| vec![0; (rows / 2 + 1) * GRAINS]);
        shared(grain.iter_mut().zip(0..).flat_map(|(grain, layer)| grain.chunks_mut(16 * GRAINS).zip((0..).step_by(16)).map(move |(rows, first)| (layer, first, rows))), |(layer, first, rows)| {
            for (row, n) in rows.chunks_exact_mut(GRAINS).zip(first..) {
                // SAFETY: it writes `GRAINS` of them.
                unsafe { sonora_maelstrom_grain(&Told::of(stage), layer, n, row.as_mut_ptr()) }
            }
        });
        let told = Told::of(stage);
        let down = Still::drops_down(rows);
        let mut drops = vec![0; down * (64 + 2 * 256)];
        // SAFETY: it writes 64 and two times 256 bytes for each row.
        unsafe { sonora_maelstrom_drops(&told, down as i32, drops.as_mut_ptr()) }
        Still { rows, folds, grain, drops }
    }

    /// How many rows of drops there are beside so many of the folds.
    fn drops_down(rows: usize) -> usize {
        (rows - 63) * 7 / 100 + 2
    }
}

/// Where a row's points are about the pool's middle, given with half its
/// size, and all that hangs on that alone.
pub fn places(from: [f32; 3], pool: [f32; 3], lamp: [f32; 2], many: usize) -> (Vec<i16>, Vec<f32>) {
    let (mut kept, mut wind) = (vec![0; KEPT * many], vec![0.0; many]);
    assert!(many % 8 == 0);
    // SAFETY: it writes `KEPT` times `many` numbers to the one, and `many`
    // to the other.
    unsafe { sonora_maelstrom_places(from[0], from[1], from[2], pool.as_ptr(), lamp.as_ptr(), many as i32, kept.as_mut_ptr(), wind.as_mut_ptr()) }
    (kept, wind)
}

/// A row of it.
pub fn row(stage: &Stage, water: &Water, still: &Still, kept: &(Vec<i16>, Vec<f32>), rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(kept.0.len() == KEPT * many && kept.1.len() == many);
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_maelstrom(shown_table().as_ptr(), &bound(stage, &held), water, [0, 1].map(|n| still.folds[n].as_ptr()).as_ptr(), still.rows as i32, [0, 1].map(|n| still.grain[n].as_ptr()).as_ptr(), corners().as_ptr(), still.drops.as_ptr(), Still::drops_down(still.rows) as i32, kept.0.as_ptr(), kept.1.as_ptr(), many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_maelstrom_places(x: f32, y: f32, step: f32, pool: *const f32, lamp: *const f32, many: i32, kept: *mut i16, wind: *mut f32);
    fn sonora_maelstrom_folds(told: *const Told, layer: i32, strip: i32, rows: i32, folds: *mut i16);
    fn sonora_maelstrom_grain(told: *const Told, layer: i32, row: i32, to: *mut u8);
    fn sonora_maelstrom_drops(told: *const Told, rows: i32, drops: *mut u8);
    fn sonora_maelstrom(shown: *const u8, bound: *const Bound, water: *const Water, folds: *const *const i16, rows: i32, grains: *const *const u8, corners: *const u32, drops: *const u8, drops_down: i32, kept: *const i16, wind: *const f32, many: i32, rgba: *mut u8);
}
