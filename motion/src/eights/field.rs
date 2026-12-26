// SPDX-License-Identifier: AGPL-3.0-only

//! What field has worked out in C (../../lanes/field.c).

use std::ops::Range;

use super::*;
use crate::glsl::fbm3;
use crate::spread::{self, Grid, Looks};

/// A noise of several sizes, each half as large as the one before and half as
/// much of it: how much nearer to each other two places are in it than they
/// are on Sonora's screen, where in it the corner of that is, and how far all
/// of what stirs it moves it.
#[derive(Clone, Copy)]
pub struct Noise {
    pub near: f64,
    pub from: [f64; 2],
    pub stir: f64,
}

/// One size of it over a grid (`struct size`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    x: Even,
    y: Even,
    down: [i32; 2],
    stir: [i16; 4],
    much: i32,
}

impl Noise {
    /// Some of its five sizes, at every `apart`th place of a grid and as far
    /// before the first.
    fn sizes<const N: usize>(&self, grid: &Grid, apart: f64, which: Range<usize>) -> [Size; N] {
        let turned = |[x, y]: [f64; 2]| [1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y];
        let on = f64::from(grid.on.x);
        let first = [grid.x, grid.y].map(|v| f64::from(v) - if which.start == 0 { apart * on } else { 0.0 });
        // (What stirs it has had a half taken from it.)
        let mut at = [0, 1].map(|k| self.from[k] + first[k] * self.near + 0.5 * self.stir);
        let (mut across, mut down) = ([apart * on * self.near, 0.0], [0.0, apart * on * self.near]);
        let (mut one, mut other) = ([self.stir, 0.0], [0.0, self.stir]);
        let mut much: f64 = 0.5 / 0.96875;
        let mut all = Vec::with_capacity(N);
        for k in 0..which.end {
            if k >= which.start {
                // (Half of the last of their bits more, as what is past it is cut off.)
                let of = |k: usize| Even::place(at[k] + 0.5 / 256.0, across[k]);
                let far = |v: f64| (v * 256.0 * 32768.0 / f64::from(ALL_NOISE)).round() as i16;
                all.push(Size { x: of(0), y: of(1), down: [0, 1].map(|k| Even::place(0.0, down[k]).on), stir: [far(one[0]), far(one[1]), far(other[0]), far(other[1])], much: (much * 32768.0).round() as i32 });
            }
            at = turned(at).map(|v| v + 11.3);
            (across, down, one, other) = (turned(across), turned(down), turned(one), turned(other));
            much *= 0.5;
        }
        all.try_into().unwrap_or_else(|_| unreachable!("as many as asked for"))
    }
}

/// A noise of three sizes that nothing stirs, so that it only drifts: where
/// among those it is kept at the places are at which it is wanted, which are
/// every other one of a grid both ways.
pub struct Drift {
    /// The first of those it is kept at, by eights, and how many past it is
    /// the first of the sixteen about the first one wanted.
    pub first: [i32; 2],
    past: [usize; 2],
    part: [f32; 2],
    apart: f64,
}

impl Drift {
    pub fn new(noise: &Noise, grid: &Grid) -> Drift {
        let on = 2.0 * f64::from(grid.on.x);
        let (at, apart) = ([grid.x, grid.y].map(f64::from), on * noise.near);
        let at = [0, 1].map(|k| (noise.from[k] + (at[k] - on) * noise.near) / apart - 1.0);
        let whole = at.map(|v| v.floor() as i32);
        Drift { first: whole.map(|v| v.div_euclid(8)), past: whole.map(|v| v.rem_euclid(8) as usize), part: [0, 1].map(|k| (at[k] - f64::from(whole[k])) as f32), apart }
    }

    /// How many it is kept at, across and down: eight more than are wanted.
    fn places(grid: &Grid) -> [usize; 2] {
        [grid.wide / 2 + 8 + 8 + 8, (grid.high - 1) / 2 + 4 + 3 + 8]
    }

    /// What there is to keep, for as long as `first` is the same.
    pub fn keep(&self, grid: &Grid) -> Vec<i16> {
        let [wide, high] = Drift::places(grid);
        let at = |first: i32, n: usize| ((f64::from(first) * 8.0 + n as f64) * self.apart) as f32;
        (0..high).flat_map(|k| (0..wide).map(move |i| (i, k))).map(|(i, k)| ((fbm3(V2 { x: at(self.first[0], i), y: at(self.first[1], k) }) - 0.5) * ALL_NOISE).round() as i16).collect()
    }

    fn told(&self, grid: &Grid, kept: &[i16]) -> Drifts {
        let [wide, high] = Drift::places(grid);
        assert!(kept.len() == wide * high);
        // Through four places, in a curve that has no corners.
        let four = |t: f32| [t * (t * (1.0 - 0.5 * t) - 0.5), 1.0 + t * t * (1.5 * t - 2.5), t * (0.5 + t * (2.0 - 1.5 * t)), t * t * (0.5 * t - 0.5)].map(|v| (v * 32767.0).round() as i16);
        Drifts { kept: kept[self.past[1] * wide + self.past[0]..].as_ptr(), wide: wide as i32, across: four(self.part[0]), down: four(self.part[1]) }
    }
}

/// What the C is told of one (`struct drift`).
#[repr(C)]
struct Drifts {
    kept: *const i16,
    wide: i32,
    across: [i16; 4],
    down: [i16; 4],
}

/// What the clouds are made of: what stirs the gases, across and down, and
/// the dust before them, each with what is kept of it; and the gases.
pub struct Made {
    pub drifts: [(Drift, Arc<Vec<i16>>); 3],
    pub gases: [Noise; 2],
    /// The color of the sky, and of all of either gas and of the cover's
    /// light.
    pub colors: [V3; 4],
}

/// The clouds as they are shown, at every place of a grid.
pub struct Clouds {
    grid: Grid,
    all: Vec<i16>,
}

/// What the C is told of them (`struct clouds`).
#[repr(C)]
struct Told {
    sixteens: i32,
    high: i32,
    drifts: [Drifts; 3],
    large: [[Size; 3]; 2],
    small: [[Size; 2]; 2],
    color: [[i16; 4]; 4],
    looks: spread::Told,
}

impl Clouds {
    /// `glow` is how much there is of the cover's light at each place.
    pub fn new(grid: Grid, made: &Made, looks: &Looks, glow: Option<&[i16]>) -> Clouds {
        let told = Told {
            sixteens: grid.wide as i32 / 16,
            high: grid.high as i32,
            drifts: made.drifts.each_ref().map(|(drift, kept)| drift.told(&grid, kept)),
            large: made.gases.map(|noise| noise.sizes(&grid, 2.0, 0..3)),
            small: made.gases.map(|noise| noise.sizes(&grid, 1.0, 3..5)),
            color: made.colors.map(|c| looks.parts(c)),
            looks: looks.told(),
        };
        let places = grid.wide * grid.high;
        assert!(grid.wide % 16 == 0 && grid.on.x == grid.on.y && glow.is_none_or(|glow| glow.len() == places));
        let mut all = vec![0; 3 * places];
        // SAFETY: there are three numbers for every place to write, and one to
        // read of the cover's light if there is any.
        unsafe { sonora_field_clouds(corners().as_ptr(), &told, glow.map_or(std::ptr::null(), <[i16]>::as_ptr), all.as_mut_ptr()) };
        Clouds { grid, all }
    }

    /// Fill a row of pixels with them.
    pub fn row(&self, n: usize, rgba: &mut [u8]) {
        self.grid.row(&self.all, n, rgba);
    }
}

unsafe extern "C" {
    fn sonora_field_clouds(corners: *const u32, told: *const Told, glow: *const i16, out: *mut i16);
}
