// SPDX-License-Identifier: AGPL-3.0-only

//! The cloth that curtain has worked out in C (../../lanes/curtain.c).

use super::*;
use crate::spread::{self, Grid};

/// How many waves the folds are made of.
pub const WAVES: usize = 5;

/// What stands still on a grid.
pub struct Still {
    waves: Vec<i16>,
    beside: Vec<i16>,
    sun: Vec<i16>,
    /// At every pixel across.
    threads: Vec<i16>,
}

/// Sines and cosines of numbers, by eights of each.
fn turns(of: impl Iterator<Item = f32>) -> Vec<i16> {
    let all: Vec<_> = of.collect();
    let part = |v: f32| (v * 32767.0).round() as i16;
    all.chunks(8).flat_map(|eight| eight.iter().map(move |v| part(v.sin())).chain(eight.iter().map(move |v| part(v.cos())))).collect()
}

impl Still {
    /// How far round each wave goes, and the weave, in one of Sonora's units;
    /// how far a place across is beside an upright of the window, as parts of
    /// how far the shadow of that goes; and how much sun there is at one.
    pub fn new(grid: &Grid, paces: [f32; WAVES], weave: f32, beside: impl Fn(f32) -> f32, sun: impl Fn(V2) -> f32) -> Still {
        let columns: Vec<_> = grid.columns().collect();
        let waves = columns.chunks(8).flat_map(|eight| paces.iter().flat_map(move |pace| turns(eight.iter().map(move |x| x * pace)))).collect();
        Still {
            waves,
            beside: columns.iter().map(|x| parts(beside(*x))).collect(),
            sun: grid.places().map(|p| (sun(p) * 32767.0) as i16).collect(),
            threads: turns((0..grid.wide * grid.across).map(|i| (grid.x + grid.on.x * (1.0 + i as f32 / grid.across as f32)) * weave)),
        }
    }
}

/// By 8192ths, as far as there is room for.
fn parts(v: f32) -> i16 {
    (v * 8192.0) as i16
}

/// The cloth at one height (`struct folds`).
#[repr(C)]
pub struct Folds {
    waves: [[i16; 4]; WAVES],
    below: i16,
}

impl Folds {
    /// How high each wave is, how much of its slope is light, and how far on
    /// it is where a place across is nothing; and how far this is below the
    /// crossbar of the window, as parts of how far the shadow of that goes.
    pub fn new(waves: [(f32, f32, f32); WAVES], below: f32) -> Folds {
        let waves = waves.map(|(high, light, on)| {
            let (sine, cosine) = on.sin_cos();
            let (high, light) = (high * 8192.0, light * 16384.0);
            [high * cosine, high * sine, light * cosine, -light * sine].map(|v| v.round() as i16)
        });
        Folds { waves, below: parts(below) }
    }
}

/// How the light of the cloth is shown in a style: for each 2048th of full
/// light, what the bound leaves of it, how much of that the weave takes and
/// gives, and by what the screen shows it.
pub struct Looks {
    held: Vec<[i16; 2]>,
    shown: Vec<i16>,
    light: bool,
}

impl Looks {
    /// `weave` is how much of the light the weave takes and gives.
    pub fn new(look: [f32; 4], weave: f32) -> Looks {
        let light = look[3] >= 0.5;
        let (_, held) = spread::held(look);
        // What comes of so much gray.
        let shown = |l: f32| spread::curve(if light { 1.0 - (1.0 - l) * held(1.0 - l) } else { l * held(l) });
        let grain = |l: f32| (shown(l * (1.0 + weave)) - shown(l * (1.0 - weave))) / (2.0 * shown(l));
        let at = |i: i32| i as f32 / 2048.0;
        Looks {
            held: (0..4096).map(at).map(|l| [held(l), grain(if light { (1.0 - l).max(0.0) } else { l })].map(|v| (v * 32767.0) as i16)).collect(),
            shown: (0..4096).map(at).map(|v| (spread::curve(v) * 255.0 * 64.0 + 0.5) as i16).collect(),
            light,
        }
    }
}

/// The colors: of the cloth in the shade, of how much lighter it is in the
/// light, of where it lies doubled, of all of the sun, and of the frame of
/// the window.
pub type Colors = [V3; 5];

/// The cloth as it is shown, at every place of a grid.
pub struct Cloth {
    grid: Grid,
    still: Arc<Still>,
    all: Vec<i16>,
}

/// What the C is told of it (`struct cloth`).
#[repr(C)]
struct Told {
    sixteens: i32,
    high: i32,
    waves: *const i16,
    beside: *const i16,
    sun: *const i16,
    color: [[i16; 4]; 5],
    held: *const [i16; 2],
    shown: *const i16,
    day: i32,
    turn: i32,
}

impl Cloth {
    /// `folds` has one for each row of the grid, and `on` is how far on the
    /// weave is where a place across is nothing.
    pub fn new(grid: Grid, still: Arc<Still>, folds: &[Folds], colors: Colors, on: f32, looks: &Looks) -> Cloth {
        let wide = grid.wide;
        assert!(wide % 16 == 0 && folds.len() == grid.high && still.waves.len() == 2 * WAVES * wide && still.beside.len() == wide && still.sun.len() == wide * grid.high);
        let told = Told {
            sixteens: wide as i32 / 16,
            high: grid.high as i32,
            waves: still.waves.as_ptr(),
            beside: still.beside.as_ptr(),
            sun: still.sun.as_ptr(),
            color: colors.map(|c| { let [x, y, z] = part14(c); [x, y, z, 0] }),
            held: looks.held.as_ptr(),
            shown: looks.shown.as_ptr(),
            day: looks.light as i32,
            turn: ((on / std::f32::consts::TAU).fract() * 65536.0) as i32,
        };
        let mut all = vec![0; 4 * wide * grid.high];
        // SAFETY: it reads as many of each as there are, both tables at no
        // more than 4095, and writes four numbers for each place.
        unsafe { sonora_curtain_cloth(&told, folds.as_ptr(), all.as_mut_ptr()) };
        Cloth { grid, still, all }
    }

    /// Fill a row of pixels with it. `weave` is how that goes here from row
    /// to row, as a part of one.
    pub fn row(&self, n: usize, weave: f32, rgba: &mut [u8]) {
        let ((above, part), Grid { across, wide, .. }, pixels) = (self.grid.above(n), self.grid, rgba.len() / 4);
        let row = |k: usize| self.all[k * 4 * wide..][..4 * wide].as_ptr();
        assert!(wide >= pixels.div_ceil(8 * across) * 8 + 2 && self.still.threads.len() == 2 * wide * across);
        // SAFETY: both rows have four numbers for each place across, there are
        // more places than the pixels take, and the weave is given at every
        // pixel up to the last place.
        unsafe { sonora_curtain_row(row(above), row(above + 1), wide as i32, part as i32, (weave * 32767.0) as i32, across as i32, self.still.threads.as_ptr(), pixels as i32, rgba.as_mut_ptr()) }
    }
}

unsafe extern "C" {
    fn sonora_curtain_cloth(told: *const Told, folds: *const Folds, out: *mut i16);
    #[allow(clippy::too_many_arguments)]
    fn sonora_curtain_row(above: *const i16, below: *const i16, wide: i32, part: i32, down: i32, apart: i32, threads: *const i16, pixels: i32, rgba: *mut u8);
}
