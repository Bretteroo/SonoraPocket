// SPDX-License-Identifier: AGPL-3.0-only

//! The sky that lights has worked out in C (../../lanes/lights.c).

use super::*;
use crate::spread::{self, Grid, Looks};

/// How many curtains hang there.
pub const CURTAINS: usize = 3;

/// How many parts of the way from one row to the next a hem's place is told
/// by.
const PARTS: usize = 64;

/// What a curtain is from its hem up, at each row of a grid, for a hem at
/// each part of the way from one row to the next: how much green light there
/// is in it, and how much violet.
pub struct Hung {
    /// How far apart the rows are, and how many of them there are from the
    /// first to a hem at the most.
    apart: f32,
    above: usize,
    length: usize,
    all: Vec<i16>,
}

impl Hung {
    /// For rows so far apart, of which there are no more than so many, and a
    /// hem no further than `tall` below the first of them. `of` is what there
    /// is of a curtain so far above its hem.
    pub fn new(apart: f32, rows: usize, tall: f32, of: impl Fn(f32) -> [f32; 2]) -> Hung {
        let above = (tall / apart) as usize + 2;
        let length = above + whole(rows) + 1;
        let mut all = vec![0; PARTS * 2 * length];
        for (part, both) in all.chunks_mut(2 * length).enumerate() {
            let (green, violet) = both.split_at_mut(length);
            for (n, (green, violet)) in green.iter_mut().zip(violet).enumerate() {
                let high = (above as f32 - n as f32 + (part as f32 + 0.5) / PARTS as f32) * apart;
                [*green, *violet] = of(high).map(|v| (v * 32767.0) as i16);
            }
        }
        Hung { apart, above, length, all }
    }

    /// Where the first row finds a curtain whose hem is so far below it.
    fn from(&self, high: f32) -> i32 {
        let on = (high / self.apart).clamp(0.0, self.above as f32);
        let part = ((on - on.floor()) * PARTS as f32) as usize;
        (part * 2 * self.length + self.above - on as usize) as i32
    }
}

/// One column of the sky (`struct column`).
#[repr(C)]
pub struct Column {
    from: [i32; CURTAINS],
    much: [i16; 4],
}

impl Column {
    /// How far below the first row each hem is, and how strong its rays are,
    /// as a part of the strongest that all of them can be together.
    pub fn new(hung: &Hung, folds: [(f32, f32); CURTAINS]) -> Column {
        let much = folds.map(|(_, rays)| (rays * 32767.0) as i16);
        Column { from: folds.map(|(high, _)| hung.from(high)), much: [much[0], much[1], much[2], 0] }
    }
}

/// The sky as it is shown at every place of a grid.
pub struct Sky {
    grid: Grid,
    all: Vec<i16>,
}

impl Sky {
    /// `dark` is what there is at each row without the lights, and `colors`
    /// the green and the violet of the strongest rays.
    pub fn new(grid: Grid, looks: &Looks, hung: &Hung, columns: &[Column], dark: impl Fn(f32) -> V3, colors: [V3; 2]) -> Sky {
        let high = whole(grid.high);
        let rows: Vec<_> = (0..high).map(|n| looks.parts(dark(grid.y + n as f32 * grid.on.y))).collect();
        let dark: Vec<i16> = (0..3).flat_map(|of| rows.iter().map(move |c| c[of])).collect();
        let mut all = vec![0; 3 * grid.wide * high];
        assert!(columns.len() == grid.wide && grid.wide % 8 == 0 && hung.length > hung.above + high);
        // SAFETY: there is a column for each place across, each of which finds
        // as many rows in the table as there are from where it begins, and
        // there are three numbers for every place to write.
        unsafe { sonora_lights_sky(&looks.told(), hung.all.as_ptr(), hung.length as i32, columns.as_ptr(), dark.as_ptr(), colors.map(|c| looks.parts(c)).as_ptr(), grid.wide as i32, high as i32, all.as_mut_ptr()) };
        Sky { grid, all }
    }

    /// Fill a row of pixels with it.
    pub fn row(&self, n: usize, rgba: &mut [u8]) {
        self.grid.row(&self.all, n, rgba);
    }
}

unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn sonora_lights_sky(looks: *const spread::Told, table: *const i16, length: i32, columns: *const Column, dark: *const i16, colors: *const [i16; 4], wide: i32, high: i32, out: *mut i16);
}
