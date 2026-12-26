// SPDX-License-Identifier: AGPL-3.0-only

//! What snowglobe has painted in C (../../lanes/snowglobe.c).

use std::sync::Arc;

use super::*;
use crate::whole::shown;

/// A row being painted: the light of its points, reds, greens, and blues
/// apart, and what of it is too small to matter to the type over it.
pub struct Paint {
    /// How many points there are, and how many there is room for, which is
    /// at least eight more: things are painted by eights.
    many: usize,
    wide: usize,
    /// The one after the other.
    all: Vec<i16>,
}

/// The same as the C is told of it.
#[repr(C)]
struct Told {
    col: *mut i16,
    spark: *mut i16,
    wide: i32,
}

/// Some points of a row, from one on.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Points {
    pub from: i32,
    pub many: i32,
}

/// A hill's snow: its color where it is darkest, what is added to that, the
/// light along the top of it, and the light that what is behind it has to have
/// for some to come through.
#[repr(C)]
pub struct Slope {
    pub dark: [i16; 3],
    pub more: [i16; 3],
    pub top: [i16; 3],
    pub behind: [i16; 3],
}

/// A row of a fir: how far each point is from the middle of it, and how wide
/// it is there, in 128ths; where in noise it is; and how much snow there would
/// be on it were that nothing, in 8192nds.
#[repr(C)]
pub struct Needles {
    pub across: Even,
    pub x: Even,
    pub snow: Even,
    pub y: i32,
    pub wide: i32,
    pub on: Points,
}

/// A row of a house, in 128ths of its own units: how far each point is from
/// the middle of it, and where in the waves of the snow on it, 65536 being
/// once round; the light of its walls, its snow, and what is behind its panes,
/// and what shines from them; and how far out all of it goes.
#[repr(C)]
#[derive(Default)]
pub struct Walls {
    pub across: Even,
    pub waves: Even,
    pub wall: [i16; 3],
    pub white: [i16; 3],
    pub dim: [i16; 3],
    pub lamp: [i16; 3],
    pub wide: i16,
    pub foot: i16,
    pub roof: i16,
    pub high: i16,
    pub chimney: i16,
    pub stack: i16,
    pub cap: i16,
    pub snowy: i16,
    pub side: i16,
    pub pane: i16,
    pub bar: i16,
    pub lit: [i16; 2],
    pub from: i32,
    pub many: i32,
}

/// Smoke over a row: how far each point is from the middle of it, in 4096ths
/// of how wide it is, where in noise it is, its color, and how strong it is.
#[repr(C)]
pub struct Smoke {
    pub part: Even,
    pub x: Even,
    pub y: i32,
    pub on: Points,
    pub color: [i16; 3],
    pub strong: i16,
}

/// How much light there is along the top of a hill, by how far below it a
/// point is, 16ths of a unit from -52/64 on.
fn top() -> &'static [i16] {
    static TOP: OnceLock<Vec<i16>> = OnceLock::new();
    TOP.get_or_init(|| (0..528).map(|n| (0.05 * (-(n as f32 * 4.0 - 50.0) / 320.0).exp() * 32768.0 + 0.5) as i16).collect())
}

/// How much there is of what goes off softly to either side, by 128ths of how
/// wide it is.
fn bell() -> &'static [i16] {
    static BELL: OnceLock<Vec<i16>> = OnceLock::new();
    BELL.get_or_init(|| (0..640).map(|n| (n as f32 + 0.5) / 128.0).map(|x| ((-x * x).exp() * 32767.0) as i16).collect())
}

impl Paint {
    /// A row with the sky in it and nothing else: two rows of light at every
    /// eighth point, all reds, then greens, and then blues of either, and how
    /// much of the way from the one to the other this row is, in 32768ths.
    pub fn sky(many: usize, two: &[i16], part: usize) -> Paint {
        let wide = Paint::wide(many);
        let mut paint = Paint { many, wide, all: Vec::with_capacity(6 * wide) };
        let places = paint.places(two, 3);
        // SAFETY: there are three numbers in both rows for each place, more
        // places than the row has eights, and it fills all there is room for.
        unsafe {
            sonora_snowglobe_sky(&paint.told(), two.as_ptr(), two[3 * places..].as_ptr(), part as i32, places as i32);
            paint.all.set_len(6 * wide);
        }
        paint
    }

    /// How many points there is room for.
    pub fn wide(many: usize) -> usize {
        whole(many) + 8
    }

    fn told(&mut self) -> Told {
        let col = self.all.as_mut_ptr();
        // SAFETY: there is room for as many of both.
        Told { col, spark: unsafe { col.add(3 * self.wide) }, wide: self.wide as i32 }
    }

    /// Whether some points of a row, taken up to whole eights, are all where
    /// there is room for them.
    fn holds(&self, on: Points) -> bool {
        on.from >= 0 && on.many >= 0 && on.from as usize + whole(on.many as usize) <= self.wide
    }

    /// Of two rows of places at every eighth point, one after another.
    fn places(&self, two: &[i16], of: usize) -> usize {
        let places = two.len() / (2 * of);
        assert!(places % 8 == 0 && two.len() == 2 * of * places && places > self.wide.next_multiple_of(64) / 8);
        places
    }

    /// The light about the windows, in the same way.
    pub fn glow(&mut self, two: &[i16], part: usize, color: [i16; 3]) {
        let places = self.places(two, 1);
        // SAFETY: as for the sky, with one number for each place.
        unsafe { sonora_snowglobe_glow(&self.told(), two.as_ptr(), two[places..].as_ptr(), part as i32, places as i32, &color) }
    }

    /// The snow on a hill: how far down its line is at each point, at the least
    /// and at the most in each eight of them, and how far the row is, in 64ths;
    /// and how uneven it is at every eighth, in 32768ths.
    pub fn snow(&mut self, hill: &Slope, line: &[i16], ends: &[[i16; 2]], y: i16, uneven: &[i16]) {
        assert!(line.len() >= self.wide && ends.len() >= self.wide / 8 && uneven.len() > self.wide / 8);
        // SAFETY: it reads the line at each point there is room for, one more
        // place than there are eights of those, and the table by a number
        // that is less than 525.
        unsafe { sonora_snowglobe_snow(&self.told(), hill, line.as_ptr(), ends.as_ptr(), y.into(), uneven.as_ptr(), top().as_ptr()) }
    }

    pub fn fir(&mut self, green: [i16; 3], white: [i16; 3], fir: &Needles) {
        assert!(self.holds(fir.on));
        // SAFETY: it paints as many eights as there is room for, and reads the
        // corners by sixteen bits, which is how many there are.
        unsafe { sonora_snowglobe_fir(&self.told(), corners().as_ptr(), &[green, white], fir) }
    }

    pub fn house(&mut self, house: &Walls) {
        assert!(self.holds(Points { from: house.from, many: house.many }));
        // SAFETY: it paints as many eights as there is room for.
        unsafe { sonora_snowglobe_house(&self.told(), house) }
    }

    pub fn smoke(&mut self, smoke: &Smoke) {
        assert!(self.holds(smoke.on));
        // SAFETY: as for a fir. The table is read by no more than 639.
        unsafe { sonora_snowglobe_smoke(&self.told(), corners().as_ptr(), bell().as_ptr(), smoke) }
    }

    /// The light from the windows of a house on what is below a hill's line,
    /// `part` being how far each point is from the middle of it, in 4096ths of
    /// how wide it is.
    pub fn spill(&mut self, color: [i16; 3], part: Even, line: &[i16], y: i16, on: Points) {
        assert!(self.holds(on) && line.len() >= self.wide);
        // SAFETY: as for smoke, and there is a line at each point.
        unsafe { sonora_snowglobe_spill(&self.told(), bell().as_ptr(), &color, part, line.as_ptr(), y.into(), on.from, on.many) }
    }

    /// The light of a point.
    #[inline(always)]
    pub fn point(&self, i: usize) -> Point {
        let of = |plane: usize| i32::from(self.all[plane * self.wide + i]);
        Point { col: [of(0), of(1), of(2)], spark: [of(3), of(4), of(5)] }
    }
    #[inline(always)]
    pub fn change(&mut self, i: usize, by: impl FnOnce(&mut Point)) {
        let mut point = self.point(i);
        by(&mut point);
        for c in 0..3 {
            self.all[c * self.wide + i] = point.col[c] as i16;
            self.all[(c + 3) * self.wide + i] = point.spark[c].min(32767) as i16;
        }
    }

    /// Fill the row. `keep` is what each point there is room for has of its
    /// light besides all of it, in 32768ths, and after all of those what it
    /// has so of the light apart.
    pub fn show(&mut self, stage: &Stage, keep: Option<&[i16]>, row: &mut Row) {
        assert!(row.rgba.len() == 4 * self.many && keep.is_none_or(|keep| keep.len() == 2 * self.wide));
        let held: Arc<Held> = Held::of(stage);
        let bound = bound(stage, &held);
        let keep = keep.map_or(std::ptr::null(), <[i16]>::as_ptr);
        let (told, many) = (self.told(), whole(self.many) as i32);
        // SAFETY: there is room for all the points, and `fill` has whole
        // eights of pixels. The tables are read as `whole::show` does it.
        fill(row.rgba, |rgba| unsafe { sonora_snowglobe_show(&told, keep, shown(stage), bound.held, bound.knee, bound.day, many, rgba.as_mut_ptr()) });
    }
}

/// The light of one point: its own, and what is apart from it.
pub struct Point {
    col: [i32; 3],
    spark: [i32; 3],
}

impl Point {
    /// Lay a light over it, so much of that, in 32768ths.
    #[inline(always)]
    pub fn lay(&mut self, color: [i16; 3], much: i32) {
        self.col.iter_mut().zip(color).for_each(|(col, color)| *col += (i32::from(color) - *col) * much >> 15);
    }

    /// Add so much of a light apart from its own.
    #[inline(always)]
    pub fn shine(&mut self, color: [i16; 3], much: i32) {
        self.spark.iter_mut().zip(color).for_each(|(spark, color)| *spark += i32::from(color) * much >> 15);
    }
}

/// What finishes points one by one as `Paint::show` does a row.
pub struct Finish {
    held: Arc<Held>,
    day: bool,
}

impl Finish {
    pub fn new(stage: &Stage) -> Finish {
        Finish { held: Held::of(stage), day: stage.look[3] >= 0.5 }
    }

    #[inline(always)]
    pub fn point(&self, point: &Point, keep: [i16; 2], rgb: &mut [u8]) {
        const FULL: i32 = 16384;
        let kept = |v: [i32; 3], keep: i16| v.map(|v| v + (v * i32::from(keep) >> 15));
        let turned = |v: [i32; 3]| if self.day { v.map(|v| FULL - v) } else { v };
        let mut col = turned(kept(point.col, keep[0]));
        let light = (col[0] * 6966 + col[1] * 23436 + col[2] * 2366) >> 15;
        if light > self.held.knee() {
            let held = i32::from(self.held.table()[(light >> 3) as usize & 4095]);
            col = col.map(|v| v * held >> 15);
        }
        let shown = shown_table();
        for ((out, col), spark) in rgb.iter_mut().zip(turned(col)).zip(kept(point.spark, keep[1])) {
            *out = shown[(col + spark).clamp(0, FULL) as usize];
        }
    }
}

unsafe extern "C" {
    fn sonora_snowglobe_sky(to: *const Told, above: *const i16, below: *const i16, part: i32, places: i32);
    fn sonora_snowglobe_glow(to: *const Told, above: *const i16, below: *const i16, part: i32, places: i32, color: *const [i16; 3]);
    fn sonora_snowglobe_snow(to: *const Told, hill: *const Slope, line: *const i16, ends: *const [i16; 2], y: i32, uneven: *const i16, top: *const i16);
    fn sonora_snowglobe_fir(to: *const Told, corners: *const u32, colors: *const [[i16; 3]; 2], fir: *const Needles);
    fn sonora_snowglobe_house(to: *const Told, house: *const Walls);
    fn sonora_snowglobe_smoke(to: *const Told, corners: *const u32, bell: *const i16, smoke: *const Smoke);
    #[allow(clippy::too_many_arguments)]
    fn sonora_snowglobe_spill(to: *const Told, bell: *const i16, color: *const [i16; 3], part: Even, line: *const i16, y: i32, from: i32, many: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_snowglobe_show(to: *const Told, keep: *const i16, shown: *const u8, held: *const i16, knee: i32, day: i32, n: i32, rgba: *mut u8);
}
