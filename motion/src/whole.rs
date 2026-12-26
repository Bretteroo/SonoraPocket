// SPDX-License-Identifier: AGPL-3.0-only

//! A row's light in whole numbers.
//!
//! The vector unit of a small ARM works out four fractions in the time its
//! core takes for four, and eight whole numbers of sixteen bits in the time
//! of two. So a picture with much to do at every point of a row keeps the
//! row's light in these, and has it finished from them, which takes a third
//! of the time.

use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::eights::Held;
use crate::glsl::{V2, V3, fract, v2};
use crate::lines::Dots;
use crate::{Row, Stage, shown_table};

/// How many of them full light is. (There is room for twice that, and for
/// less than nothing.)
pub const FULL: f32 = 16384.0;
/// And how many the whole of something is, of which there is a part.
pub const ALL: f32 = 32767.0;

/// Light, in them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Light {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

/// A part of a number.
#[inline(always)]
pub fn times(a: i32, part: i32) -> i32 {
    (a * part + 0x4000) >> 15
}

/// A part of one, as so many of `ALL`.
#[inline(always)]
pub fn part(v: f32) -> i16 {
    (v * ALL + 0.5) as i16
}

impl Light {
    pub const NONE: Light = Light { x: 0, y: 0, z: 0 };

    #[inline(always)]
    pub fn of(v: V3) -> Light {
        let whole = |v: f32| (v * FULL + if v < 0.0 { -0.5 } else { 0.5 }) as i16;
        Light { x: whole(v.x), y: whole(v.y), z: whole(v.z) }
    }

    /// Some of the way to another, `much` of `ALL`.
    #[inline(always)]
    pub fn mix(self, o: Light, much: i32) -> Light {
        let one = |a: i16, b: i16| (i32::from(a) + times(i32::from(b) - i32::from(a), much)) as i16;
        Light { x: one(self.x, o.x), y: one(self.y, o.y), z: one(self.z, o.z) }
    }
}

/// A row being painted in them (`Strip`, with its light in whole numbers).
pub struct Whole {
    pub y: f32,
    pub x: f32,
    pub step: f32,
    over: f32,
    /// How many pixels there are.
    pub many: usize,
    /// The light of each, with room for a whole number of eights.
    pub light: Vec<Light>,
    there: Vec<u16>,
}

impl Whole {
    pub fn new(row: &Row) -> Whole {
        let many = row.rgba.len() / 4;
        let (room, mut light) = (many.next_multiple_of(8), Vec::with_capacity(many.next_multiple_of(8) + 1));
        light.resize(room, Light::NONE);
        Whole { y: row.y, x: row.x, step: row.step, over: 1.0 / row.step, many, light, there: Vec::new() }
    }

    /// Where a pixel is across.
    #[inline(always)]
    pub fn at(&self, i: usize) -> f32 {
        self.x + i as f32 * self.step
    }

    /// The first pixel at a place or past it.
    #[inline(always)]
    pub fn from(&self, x: f32) -> usize {
        let v = (x - self.x) * self.over;
        let whole = v as i32;
        let i = if (whole as f32) < v { whole + 1 } else { whole };
        (i.max(0) as usize).min(self.many)
    }

    /// The pixels from one place up to another.
    #[inline(always)]
    pub fn within(&self, from: f32, to: f32) -> Range<usize> {
        let (from, to) = (self.from(from), self.from(to));
        from..to.max(from)
    }

    /// Lay the pixels of thin lines, each run of them that has one ink in the
    /// color given for it. Of two of a run that lie over each other, there is
    /// as much as of the one there is more of.
    pub fn dots(&mut self, dots: Dots, inks: &[Light]) {
        assert!(self.light.capacity() > self.light.len() && dots.wide <= self.light.len());
        self.there.resize(dots.wide, 0);
        for dots in dots.all.chunk_by(|a, b| a.ink() == b.ink()) {
            let color = inks[dots[0].ink()];
            let color = [color.x, color.y, color.z, 0];
            // SAFETY: every dot is at one of the points there are, after which
            // there is room for one more.
            unsafe { sonora_whole_dots(self.light.as_mut_ptr().cast(), color.as_ptr(), dots.as_ptr().cast(), self.there.as_mut_ptr(), dots.len() as i32) }
        }
    }
}

/// What has to be worked out before any row, and only once it is known how
/// the rows lie (`Whole`), in `N` parts, so that those who draw the first
/// rows do it between them.
pub struct Before<T, const N: usize> {
    begun: AtomicUsize,
    parts: [OnceLock<T>; N],
}

impl<T, const N: usize> Before<T, N> {
    pub const fn new() -> Before<T, N> {
        Before { begun: AtomicUsize::new(0), parts: [const { OnceLock::new() }; N] }
    }

    /// All parts, once `of` has worked them out. (The one that takes longest
    /// is best the first.)
    pub fn all(&self, of: impl Fn(usize) -> T) -> [&T; N] {
        let part = |n: usize| self.parts[n].get_or_init(|| of(n));
        while self.begun.load(Relaxed) < N {
            let n = self.begun.fetch_add(1, Relaxed);
            if n < N {
                part(n);
            }
        }
        std::array::from_fn(part)
    }
}

/// Rows that a few rows of the screen need, one after another: each is worked
/// out by whoever needs it first, and its room is used again once nobody does
/// any more.
pub struct Shared<T>([Mutex<(usize, Arc<T>)>; 16]);

impl<T: Default> Shared<T> {
    pub fn new() -> Shared<T> {
        Shared(std::array::from_fn(|_| Mutex::new((usize::MAX, Arc::default()))))
    }

    /// One of them: `of` works it out, given what was there before.
    pub fn row(&self, n: usize, of: impl FnOnce(&mut T)) -> Arc<T> {
        let mut kept = self.0[n % self.0.len()].lock().unwrap_or_else(PoisonError::into_inner);
        if kept.0 != n {
            if Arc::get_mut(&mut kept.1).is_none() {
                kept.1 = Arc::default();
            }
            of(Arc::get_mut(&mut kept.1).expect("nobody else has it"));
            kept.0 = n;
        }
        kept.1.clone()
    }
}

unsafe extern "C" {
    fn sonora_whole_lay(light: *mut i16, color: *const i16, much: *const i16, n: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_whole_ruled(light: *mut i16, ground: *const [i16; 6], wave: *const i16, rest: *const i16, at: i32, lift: i32, low: i32, gain: i32, n: i32);
    fn sonora_whole_back(light: *mut i16, ground: *const [i16; 6], rest: *const i16, n: i32);
    fn sonora_whole_dots(light: *mut i16, color: *const i16, dots: *const u32, there: *mut u16, n: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_cells(shown: *const u8, held: *const i16, knee: i32, day: i32, cells: *const Cell, n: i32, much: *const i16, lit: *const i16, eights: i32, part: i32, bare: *const u8, step: i32, rgba: *mut u8);
    #[allow(clippy::too_many_arguments)]
    fn sonora_whole_show(shown: *const u8, held: *const i16, knee: i32, day: i32, light: *const i16, spark: *const i16, grain: *const i16, n: i32, rgba: *mut u8);
}

/// The table from light to what a screen shows (`shown_table`). For a light
/// style it is one an eighth as long: what is light needs it no finer, and
/// what a row reads has to fit in the smallest cache.
pub fn shown(stage: &Stage) -> *const u8 {
    static DAY: OnceLock<Vec<u8>> = OnceLock::new();
    if stage.look[3] < 0.5 {
        return shown_table().as_ptr();
    }
    DAY.get_or_init(|| shown_table()[4..].iter().step_by(8).copied().collect()).as_ptr()
}

/// Lay a color over a row, `much` of it at each point.
pub fn lay(light: &mut [Light], color: Light, much: &[i16]) {
    assert_eq!(light.len(), much.len());
    // SAFETY: a `Light` is three numbers one after another, and it goes by
    // how many there are of both.
    unsafe { sonora_whole_lay(light.as_mut_ptr().cast(), (&raw const color).cast(), much.as_ptr(), light.len() as i32) }
}

/// Finish a row, for a picture that has no rings of sound: `spark` is what
/// the bound leaves alone, and `grain` how much of its own light each point
/// has added to it first, of `ALL`.
pub fn show(stage: &Stage, light: &[Light], spark: Option<&[Light]>, grain: Option<&[i16]>, row: &mut Row) {
    let n = row.rgba.len() / 4;
    assert!(light.len() >= n && spark.is_none_or(|v| v.len() >= n) && grain.is_none_or(|v| v.len() >= n));
    let held = Held::of(stage);
    let (spark, grain) = (spark.map_or(std::ptr::null(), |v| v.as_ptr().cast()), grain.map_or(std::ptr::null(), <[i16]>::as_ptr));
    // SAFETY: it reads three numbers (one of `grain`) for each of `n` points,
    // writes four bytes for each, and reads both tables no further than
    // sixteen bits, taken down to their size, reach.
    unsafe { sonora_whole_show(shown(stage), held.table().as_ptr(), held.knee(), i32::from(stage.look[3] >= 0.5), light.as_ptr().cast(), spark, grain, n as i32, row.rgba.as_mut_ptr()) }
}

/// Fill a row with parts of one that go so softly from pixel to pixel that
/// they are worked out at every fourth.
pub fn between(out: &mut [i16], of: impl Fn(usize) -> f32) {
    let mut from = i32::from(part(of(0)));
    for (n, four) in out.chunks_mut(4).enumerate() {
        let to = i32::from(part(of(4 * n + 4)));
        for (k, out) in four.iter_mut().enumerate() {
            *out = (from + ((to - from) * k as i32 >> 2)) as i16;
        }
        from = to;
    }
}

/// What is so far on from one row to the next, where both have it.
pub fn mix_rows(a: &[i16], b: &[i16], on: f32, out: &mut Vec<i16>) {
    let on = i32::from(part(on));
    out.clear();
    out.extend(a.iter().zip(b).map(|(a, b)| (i32::from(*a) + ((i32::from(*b) - i32::from(*a)) * on >> 15)) as i16));
}

/// How far apart the places are, in pixels, that a soft ground is given at.
pub const APART: usize = 32;

/// How many of those a row has.
pub fn places(many: usize) -> usize {
    many.div_ceil(APART) + 1
}

/// What is soft enough to be worked out every `APART` pixels across, and
/// every so many of Sonora's down, once a frame: `N` lights at each place.
pub struct Ground<const N: usize> {
    top: f32,
    over: f32,
    wide: usize,
    places: Vec<[Light; N]>,
}

impl<const N: usize> Ground<N> {
    /// For rows such as this one.
    pub fn new(stage: &Stage, row: &Whole, down: f32, of: impl Fn(V2) -> [V3; N]) -> Ground<N> {
        let (top, end) = (stage.to_sonora(0.0, 0.0).y, stage.to_sonora(0.0, stage.screen.1 as f32).y);
        let (wide, high) = (places(row.light.len()), ((end - top) / down) as usize + 2);
        let places = (0..high).flat_map(|k| (0..wide).map(move |i| v2(row.at(i * APART), top + k as f32 * down))).map(|p| of(p).map(Light::of)).collect();
        Ground { top, over: 1.0 / down, wide, places }
    }

    /// What there is at a height.
    pub fn row(&self, y: f32) -> Vec<[Light; N]> {
        let v = ((y - self.top) * self.over).clamp(0.0, (self.places.len() / self.wide - 1) as f32 - 1e-3);
        let (k, much) = (v as usize, i32::from(part(fract(v))));
        let (above, below) = self.places[k * self.wide..(k + 2) * self.wide].split_at(self.wide);
        above.iter().zip(below).map(|(a, b)| std::array::from_fn(|n| a[n].mix(b[n], much))).collect()
    }
}

/// Fine lines ruled over a soft ground.
pub struct Ruled {
    /// How far on in its turn from one line to the next a row begins, and
    /// how many turns `wave` lifts it at the most (under two).
    pub at: f32,
    pub lift: f32,
    /// How far from halfway between two lines there begins to be one, and is
    /// all of one, in turns.
    pub low: f32,
    pub high: f32,
}

impl Ruled {
    /// Fill a row with them: `ground` has the light at each place, and what a
    /// line adds to it, and `rest` how much of the lines is left at each
    /// point, if it is not all.
    pub fn fill(&self, light: &mut [Light], ground: &[[Light; 2]], wave: &[i16], rest: Option<&[i16]>) {
        let n = light.len();
        assert!(n % 8 == 0 && ground.len() >= places(n) && wave.len() >= n && rest.is_none_or(|v| v.len() >= n));
        let turns = |v: f32| (v * 65536.0) as i32;
        let (at, lift) = (turns(self.at - self.at.floor()) - 32768, (self.lift * 16384.0) as i32);
        let gain = (0.125 / (self.high - self.low) * 32768.0) as i32;
        // SAFETY: it writes three numbers for each of `n` points, a whole
        // number of eights, reads one for each from the others, and as many
        // places as `places` says.
        unsafe { sonora_whole_ruled(light.as_mut_ptr().cast(), ground.as_ptr().cast(), wave.as_ptr(), rest.map_or(std::ptr::null(), <[i16]>::as_ptr), at, lift, turns(self.low), gain, n as i32) }
    }
}

/// Bring a row back to its ground (`Ruled::fill`): `rest` is how much is left
/// of what is there now.
pub fn back(light: &mut [Light], ground: &[[Light; 2]], rest: &[i16]) {
    let n = light.len();
    assert!(n % 8 == 0 && ground.len() >= places(n) && rest.len() >= n);
    // SAFETY: as in `Ruled::fill`.
    unsafe { sonora_whole_back(light.as_mut_ptr().cast(), ground.as_ptr().cast(), rest.as_ptr(), n as i32) }
}

/// A cell of a grid, for one row (`struct cell` in the C): its light where
/// nothing is drawn, what the bound leaves alone there, and how much more
/// there is of either where its shape is, of which `color` has the number
/// last (less than nothing for a bare one).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Cell {
    pub color: [i16; 4],
    pub spark: [i16; 4],
    pub base: [i16; 4],
    pub glow: [i16; 4],
}

/// How much of a cell's colors there is at each pixel of one row of it, for
/// each shape one after another, all of them as many eights wide.
pub struct Shapes {
    pub eights: usize,
    pub much: Vec<i16>,
    pub lit: Vec<i16>,
}

/// Finish some cells of a row, each `step` pixels after the last: `light` is
/// how light the row is, of all it could be, and `bare` eight finished pixels
/// of a cell with nothing in it.
pub fn cells(stage: &Stage, cells: &[Cell], shapes: &Shapes, light: f32, bare: &[u8; 32], step: usize, rgba: &mut [u8]) {
    let Some(before) = cells.len().checked_sub(1) else { return };
    let most = shapes.much.len() / (8 * shapes.eights);
    assert!(shapes.lit.len() == shapes.much.len() && cells.iter().all(|cell| (cell.color[3] as usize) < most || cell.color[3] < 0));
    assert!(rgba.len() >= 4 * (before * step + 8 * shapes.eights));
    let held = Held::of(stage);
    // SAFETY: every cell has a shape there is, and all it writes is within
    // the row.
    unsafe { sonora_cells(shown(stage), held.table().as_ptr(), held.knee(), i32::from(stage.look[3] >= 0.5), cells.as_ptr(), cells.len() as i32, shapes.much.as_ptr(), shapes.lit.as_ptr(), shapes.eights as i32, i32::from(part(light)), bare.as_ptr(), step as i32, rgba.as_mut_ptr()) }
}
