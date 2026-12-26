// SPDX-License-Identifier: AGPL-3.0-only

//! The rows of scales (../../lanes/scales.c, which says what each of these is).

use super::*;

/// How many steps there are from one scale of a row to the next, and how
/// many random numbers to a row of them.
pub const CELL: f32 = 2048.0;
pub const OWN: usize = 64;
/// How long the tables are.
pub const DOWN: usize = 1025;
pub const ACROSS: usize = 1440;
pub const INSIDE: usize = 1025;
pub const SHADOW: usize = 1024;
pub const FACING: usize = 2048;
pub const ROUND: usize = 1024;

pub struct Tables {
    pub down: Vec<[i16; 4]>,
    pub across: Vec<[i16; 4]>,
    pub inside: Vec<[i16; 4]>,
    pub shadow: Vec<i16>,
    pub facing: Vec<[i16; 2]>,
    pub grain: Vec<i16>,
    pub band: Vec<i16>,
}

pub struct Skin<'a> {
    pub tables: &'a Tables,
    pub film: &'a [[i16; 4]],
    /// So many rows of `OWN`.
    pub own: &'a [i16],
    pub light: [i16; 3],
    pub halfway: [i16; 3],
    pub colors: [[i16; 3]; 3],
}

#[repr(C)]
struct SkinAt {
    down: *const i16,
    across: *const i16,
    inside: *const i16,
    shadow: *const i16,
    facing: *const i16,
    film: *const i16,
    grain: *const i16,
    band: *const i16,
    own: *const i16,
    light: [i16; 3],
    halfway: [i16; 3],
    colors: [[i16; 3]; 3],
}

#[repr(C)]
struct RowAt {
    along: Even,
    bend: *const i32,
    across: i32,
    slope: i32,
    sweep: Even,
    band: [u32; 2],
    many: i32,
}

pub struct Row8<'a> {
    /// How far along the body its points are, from one on and so far
    /// apart; and how far across, at every eighth one and for the row as a
    /// whole. All of it stays where there are random numbers for.
    pub along: [f64; 2],
    pub bend: &'a [f32],
    pub across: f32,
    pub slope: f32,
    /// Where in the colors, and in the band, in rounds.
    pub sweep: [f64; 2],
    pub band: [f64; 2],
}

pub fn row(stage: &Stage, skin: &Skin, row: &Row8, rgba: &mut [u8]) {
    let (held, t) = (Held::of(stage), skin.tables);
    assert!(t.down.len() == DOWN && t.across.len() == ACROSS && t.inside.len() == INSIDE && t.shadow.len() == SHADOW && t.facing.len() == FACING);
    assert!(t.grain.len() == ROUND && t.band.len() == ROUND && skin.film.len() == ROUND);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(row.bend.len() > many / 8);
        // (A scale's middle is no farther from a point than one of them.)
        let (low, high) = row.bend.iter().fold((f32::MAX, f32::MIN), |(low, high), bend| (low.min(row.across + bend), high.max(row.across + bend)));
        assert!(row.along[0] >= 1.0 && row.along[0] + row.along[1] * many as f64 <= OWN as f64 / 2.0 - 1.0 && low >= 1.0 && ((high + 1.0) * 2.0) as usize * OWN < skin.own.len() && high < 15.0);
        // (They are cut off to whole steps, so half a one is added.)
        let fixed = |v: f32| (v * CELL * 65536.0) as i32;
        let bend: Vec<i32> = row.bend.iter().map(|bend| fixed(*bend)).collect();
        let round = |v: f64| ((v - v.floor()) * 4_294_967_296.0) as u64 as u32;
        let at = RowAt {
            along: Even::new(row.along[0] * f64::from(CELL) + 0.5, row.along[1] * f64::from(CELL)),
            bend: bend.as_ptr(),
            across: fixed(row.across) + 32768,
            slope: (row.slope * 8192.0) as i32,
            sweep: Even::new((row.sweep[0] - row.sweep[0].floor()) * 65536.0, row.sweep[1] * 65536.0),
            band: [round(row.band[0]), round(row.band[1] * 8.0)],
            many: many as i32,
        };
        let skin = SkinAt {
            down: t.down.as_ptr().cast(),
            across: t.across.as_ptr().cast(),
            inside: t.inside.as_ptr().cast(),
            shadow: t.shadow.as_ptr(),
            facing: t.facing.as_ptr().cast(),
            film: skin.film.as_ptr().cast(),
            grain: t.grain.as_ptr(),
            band: t.band.as_ptr(),
            own: skin.own.as_ptr(),
            light: skin.light,
            halfway: skin.halfway,
            colors: skin.colors,
        };
        // SAFETY: the tables are as long as it takes them to be, every
        // scale it comes to has a random number, and it writes four bytes
        // for each point.
        unsafe { sonora_scales(shown_table().as_ptr(), &bound(stage, &held), &skin, &at, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_scales(shown: *const u8, bound: *const Bound, skin: *const SkinAt, row: *const RowAt, rgba: *mut u8);
}
