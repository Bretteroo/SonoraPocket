// SPDX-License-Identifier: AGPL-3.0-only

//! What is soft, worked out at some of the pixels as it is shown there, so
//! that all others only have to be between them (../lanes/spread.h).
//!
//! The bound of a style and the curve a screen shows light by take most of
//! the time a soft picture has. Both are soft themselves, so they may as well
//! be done before what is between two places is worked out as after.

use std::sync::{Arc, OnceLock};

use crate::glsl::{V2, V3};
use crate::kept::Once;
use crate::{Row, SHOWN_STEPS, Stage, shown_table};

/// Where something soft is worked out: at every so many pixels across and
/// down, with one place before the first pixel each way, and as many after
/// the last as it takes.
#[derive(Clone, Copy, PartialEq)]
pub struct Grid {
    /// The first place, and how far on the next is each way.
    pub x: f32,
    pub y: f32,
    pub on: V2,
    pub across: usize,
    pub down: usize,
    pub wide: usize,
    pub high: usize,
}

impl Grid {
    /// For rows such as this one, of which there are so many. `whole` is what
    /// the places across are a whole number of times: 8, or 16.
    pub fn new(row: &Row, rows: usize, [across, down]: [usize; 2], whole: usize) -> Grid {
        let on = V2 { x: across as f32, y: down as f32 } * row.step;
        // (Places are read by eights, and the one after each.)
        let wide = ((row.rgba.len() / 4).div_ceil(8 * across) * 8 + 2).next_multiple_of(whole);
        Grid { x: row.x - on.x, y: 0.5 * row.step - on.y, on, across, down, wide, high: (rows - 1) / down + 4 }
    }

    /// How far across each of its places is, and how far down.
    pub fn columns(&self) -> impl Iterator<Item = f32> + use<> {
        let (x, on) = (self.x, self.on.x);
        (0..self.wide).map(move |i| x + i as f32 * on)
    }
    pub fn rows(&self) -> impl Iterator<Item = f32> + use<> {
        let (y, on) = (self.y, self.on.y);
        (0..self.high).map(move |k| y + k as f32 * on)
    }

    /// All of them, row after row.
    pub fn places(&self) -> impl Iterator<Item = V2> + use<> {
        let on = *self;
        on.rows().flat_map(move |y| on.columns().map(move |x| V2 { x, y }))
    }

    /// Which row is above a row of pixels, and how much of the way to the one
    /// after it that is, in 32768ths.
    pub fn above(&self, n: usize) -> (usize, usize) {
        (n / self.down + 1, n % self.down * 32768 / self.down)
    }

    /// Fill a row of pixels from what is shown at each place: each row of
    /// that has all its reds, then its greens, and then its blues.
    pub fn row(&self, all: &[i16], n: usize, rgba: &mut [u8]) {
        self.stretch(all, n, 0, rgba);
    }

    /// The same for a stretch of one, whose first pixel is that of the
    /// `from`th place.
    pub fn stretch(&self, all: &[i16], n: usize, from: usize, rgba: &mut [u8]) {
        let ((above, part), pixels) = (self.above(n), rgba.len() / 4);
        let row = |k: usize| all[k * 3 * self.wide..][..3 * self.wide].as_ptr();
        assert!(self.wide >= from + pixels.div_ceil(8 * self.across) * 8 + 2 && matches!(self.across, 2 | 4 | 8));
        // SAFETY: there are as many of each as it is told, and more places
        // than the pixels take.
        unsafe { sonora_spread(row(above), row(above + 1), self.wide as i32, part as i32, self.across as i32, from as i32, pixels as i32, rgba.as_mut_ptr()) }
    }
}

/// The bound of a style: how light a point is (how dark, in a light style)
/// before any is taken from it, and how much is left of so much.
pub fn held(look: [f32; 4]) -> (f32, impl Fn(f32) -> f32) {
    let most = if look[3] >= 0.5 { 1.0 - look[0] } else { look[0] };
    let knee = 0.55 * most;
    (knee, move |l: f32| if l <= knee { 1.0 } else { (knee + (most - knee) * (1.0 - (-(l - knee) / (most - knee)).exp())) / l })
}

/// The curve a screen shows light by, which goes on past full light.
pub fn curve(v: f32) -> f32 {
    if v < 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// How light is shown: what the bound leaves of it, and how that comes out,
/// for light up to so much.
pub struct Looks {
    most: f32,
    knee: f32,
    light: bool,
    held: Vec<i16>,
    shown: Vec<i16>,
}

/// The same as the C is told of it (`struct looks`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Told {
    held: *const i16,
    shown: *const i16,
    knee: i32,
    day: i32,
}

impl Looks {
    /// For a style, and colors no lighter than so much in any part: taken up
    /// to a power of two, so that it is seldom another one while they change.
    pub fn of(stage: &Stage, most: f32) -> Arc<Looks> {
        static KEPT: Once<([f32; 4], f32), Looks> = Once::new();
        let light = stage.look[3] >= 0.5;
        let mut power = if light { 2.0 } else { 1.0 / 16.0 };
        while power < most * 1.01 && power < 64.0 {
            power *= 2.0;
        }
        KEPT.get((stage.look, power), || Looks::new(stage.look, light, power))
    }

    fn new(look: [f32; 4], light: bool, most: f32) -> Looks {
        let (knee, held) = held(look);
        let at = |i: f32| i / 2048.0 * most;
        Looks { most, knee, light, held: (0..2048).map(|i| (held(at(i as f32 + 0.5)) * 32767.0) as i16).collect(), shown: (0..2050).map(|i| (curve(at(i as f32).min(1.0)) * 255.0 * 128.0 + 0.5) as i16).collect() }
    }

    /// A color in the parts it is kept in.
    pub fn parts(&self, c: V3) -> [i16; 4] {
        let part = |v: f32| (v / self.most * 32768.0 + 0.5) as i16;
        [part(c.x), part(c.y), part(c.z), 0]
    }

    /// The light at the places of a row of a grid as it is shown there, which
    /// is what `Grid::row` fills the pixels from: whole eights of them.
    pub fn row(&self, light: &[V3], out: &mut [i16]) {
        assert!(light.len() % 8 == 0 && out.len() == 3 * light.len());
        // SAFETY: a `V3` is three numbers one after another, and it reads as
        // many of them as there are, and writes three numbers for each.
        unsafe { sonora_spread_shown(&self.told(), light.as_ptr().cast(), 1.0 / self.most, light.len() as i32, out.as_mut_ptr()) }
    }

    /// The most light it is for, which colors are given in parts of.
    pub fn most(&self) -> f32 {
        self.most
    }

    pub fn told(&self) -> Told {
        Told { held: self.held.as_ptr(), shown: self.shown.as_ptr(), knee: (self.knee / self.most * 32768.0) as i32, day: if self.light { (32768.0 / self.most) as i32 } else { 0 } }
    }
}

unsafe extern "C" {
    fn sonora_spread_shown(looks: *const Told, light: *const f32, part: f32, wide: i32, out: *mut i16);
    fn sonora_spread(above: *const i16, below: *const i16, wide: i32, part: i32, apart: i32, from: i32, pixels: i32, rgba: *mut u8);
}

/// Adding light to pixels that are painted already: the light that every byte
/// of a screen stands for, by 16384ths, and the byte for so much.
pub struct Adding {
    lights: [u16; 256],
    shown: &'static [u8; SHOWN_STEPS + 1],
}

pub fn adding() -> &'static Adding {
    static ADDING: OnceLock<Adding> = OnceLock::new();
    ADDING.get_or_init(|| {
        let shown = shown_table();
        let first = |n: usize| shown.partition_point(|v| usize::from(*v) < n);
        Adding { lights: std::array::from_fn(|n| ((first(n) + first(n + 1)) / 2) as u16), shown }
    })
}

impl Adding {
    /// The light of a pixel, and the pixel of a light.
    pub fn light(&self, pixel: &[u8]) -> V3 {
        let [x, y, z] = [0, 1, 2].map(|k| f32::from(self.lights[usize::from(pixel[k])]) / SHOWN_STEPS as f32);
        V3 { x, y, z }
    }
    pub fn pixel(&self, light: V3) -> [u8; 4] {
        let [r, g, b] = [light.x, light.y, light.z].map(|v| self.shown[((v * SHOWN_STEPS as f32 + 0.5) as usize).min(SHOWN_STEPS)]);
        [r, g, b, 255]
    }

    /// A pixel so much of the way, by 32768ths, to a light, by 16384ths.
    #[inline(always)]
    pub fn mix(&self, pixel: &mut [u8], to: &[i32; 3], much: i32) {
        for (at, to) in pixel.iter_mut().zip(to) {
            let from = i32::from(self.lights[usize::from(*at)]);
            *at = self.shown[(from + ((to - from) * much >> 15)) as usize];
        }
    }

    /// So much of a color, which is given in 32768ths, to one pixel.
    #[inline(always)]
    pub fn put(&self, pixel: &mut [u8], much: i32, hue: &[i32; 3]) {
        for (to, hue) in pixel.iter_mut().zip(hue) {
            *to = self.shown[((i32::from(self.lights[usize::from(*to)]) + (much * hue >> 15)) as usize).min(SHOWN_STEPS)];
        }
    }
}
