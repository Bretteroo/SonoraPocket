// SPDX-License-Identifier: AGPL-3.0-only

//! What windowcat has worked out in C (../../lanes/windowcat.c).

use std::ops::Range;

use super::*;

/// How many numbers each of the tables has.
pub const SINES: usize = 4096;
pub const SUN: usize = 1760;
pub const RIMS: usize = 1025;
pub const SPRIG: usize = 800;
/// How many corners the fur's two kinds of noise have, across and down.
pub const FINE: [usize; 2] = [136, 52];
pub const WIDE: [usize; 2] = [24, 21];
/// How much is worked out for each point across, and where in that the
/// corners of the two are.
pub const COLUMNS: usize = 21;
const FINE_AT: usize = 15;
const WIDE_AT: usize = 17;

/// The sines of a round of turns; what there is of the sun by how far
/// across its light a point is, in 8ths; how far in from the rim of
/// something round, by how far from its middle times itself; how much
/// there is of a sprig's dot, and after that of the small ones; and what
/// noise is at its corners.
pub struct Tables {
    pub sines: Vec<i16>,
    pub sun: Vec<i16>,
    pub rims: Vec<i16>,
    pub sprig: Vec<i16>,
    pub fine: Vec<i16>,
    pub wide: Vec<i16>,
}

/// What is the same for every row at a point across, one after another.
pub struct Columns {
    all: Vec<i16>,
    many: usize,
}

impl Columns {
    pub fn new(many: usize, of: impl Fn(usize) -> [i16; COLUMNS]) -> Columns {
        let mut all = vec![0; COLUMNS * many];
        for i in 0..many {
            for (n, of) in of(i).into_iter().enumerate() {
                all[n * many + i] = of;
            }
        }
        let within = |n: usize, wide: usize| all[n * many..][..many].iter().all(|&at| (0..wide as i16 - 1).contains(&at));
        assert!(many.is_multiple_of(8) && within(FINE_AT, FINE[0]) && within(WIDE_AT, WIDE[0]));
        Columns { all, many }
    }
}

/// A rod with round ends: where it begins, how far it goes from there, one
/// over that times itself, how thick it is, and how much more at its other
/// end.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rod {
    pub at: [f32; 2],
    pub to: [f32; 2],
    pub over: f32,
    pub thick: f32,
    pub more: f32,
}

/// A thing by its middle and how it is turned, and its color.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Turned {
    pub at: [f32; 2],
    pub cos: f32,
    pub sin: f32,
    pub color: [i16; 4],
}

/// A spot of light among the leaves of the garden: its middle, how far it
/// goes, the square it is in, how much lower than others it begins to
/// show, how sharp its edge is, and its color.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Disc {
    pub at: [f32; 2],
    pub r: f32,
    pub across: [f32; 2],
    pub down: [f32; 2],
    pub low: f32,
    pub sharp: i16,
    pub color: [i16; 3],
}

/// The bird on the branch: where, which way it looks, and how its head is
/// turned.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bird {
    pub at: [f32; 2],
    pub way: f32,
    pub cos: f32,
    pub sin: f32,
}

/// One that flies over, and how its wings are.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Flyer {
    pub at: [f32; 2],
    pub flap: f32,
}

/// The cat: one over how large it is, breathing; where it looks, and how
/// far its head is turned; how that and its ears (the left one, and the
/// right) are turned; where its muzzle and its nose are, and how much of
/// the nose can be seen; its neck; and its tail.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cat {
    pub over: f32,
    pub look: f32,
    pub turned: f32,
    pub cos: f32,
    pub sin: f32,
    pub ear_cos: [f32; 2],
    pub ear_sin: [f32; 2],
    pub muzzle: f32,
    pub nose: f32,
    pub nosed: f32,
    pub neck: Rod,
    pub tail: [Rod; 16],
}

/// All that is in the picture. The row's first point, and how far apart
/// they are; how far the wall and the garden have moved; how the branch
/// sways, and between which heights it is; how far the curtains are in
/// breathing and in folding; how many points a row has; the colors; and the
/// things themselves.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Things {
    pub left: f32,
    pub step: f32,
    pub wall: [f32; 2],
    pub garden: [f32; 2],
    pub sway: f32,
    pub limb: [f32; 2],
    pub breath: f32,
    pub folding: f32,
    pub many: i32,
    pub paper: [i16; 4],
    pub sprig: [i16; 4],
    pub sky: [i16; 4],
    pub ground: [i16; 4],
    pub plain: [i16; 4],
    pub cloth: [i16; 4],
    pub fold: [i16; 4],
    pub coat: [i16; 4],
    pub grain: [i16; 4],
    pub stripe: [i16; 4],
    pub inner: [i16; 4],
    pub leaves: [Turned; 9],
    pub greens: [Turned; 7],
    pub flowers: [Turned; 4],
    pub bird: Bird,
    pub flyers: [Flyer; 3],
    pub cat: Cat,
}

#[repr(C)]
struct TablesAt {
    sines: *const i16,
    sun: *const i16,
    rims: *const i16,
    sprig: *const i16,
    fine: *const i16,
    wide: *const i16,
}

/// Eight numbers, where C wants them.
#[repr(C, align(16))]
struct Eight([i16; 8]);

/// Some blocks of eight points of a row at a height, as bytes of `rgba`,
/// which has the whole of the row: without the cat, if `still`. `which` are
/// the discs that may come into the row.
pub fn blocks(stage: &Stage, tables: &Tables, things: &Things, columns: &Columns, discs: &[Disc], which: &[u32], y: f32, blocks: Range<usize>, still: bool, rgba: &mut [u8]) {
    if blocks.is_empty() {
        return;
    }
    let held = Held::of(stage);
    assert!([tables.sines.len(), tables.sun.len(), tables.rims.len(), tables.sprig.len()] == [SINES, SUN, RIMS, 2 * SPRIG]);
    assert!([tables.fine.len(), tables.wide.len()] == [FINE[0] * FINE[1], WIDE[0] * WIDE[1]]);
    assert!(columns.many == things.many as usize && columns.all.len() == COLUMNS * columns.many && 8 * blocks.end <= columns.many && rgba.len() >= 4 * columns.many);
    assert!(things.step > 0.0 && which.iter().all(|&n| (n as usize) < discs.len()));
    let at = TablesAt {
        sines: tables.sines.as_ptr(),
        sun: tables.sun.as_ptr(),
        rims: tables.rims.as_ptr(),
        sprig: tables.sprig.as_ptr(),
        fine: tables.fine.as_ptr(),
        wide: tables.wide.as_ptr(),
    };
    let mut room = Vec::<Eight>::with_capacity(3 * columns.many / 8);
    // SAFETY: the blocks are within the columns, the bytes, and the room;
    // every place in a table is kept to what it has, by what was seen of
    // the columns when they were made and by the row's own bounds.
    unsafe { sonora_windowcat_row(shown_table().as_ptr().cast(), &bound(stage, &held), &at, things, columns.all.as_ptr(), discs.as_ptr(), which.as_ptr(), which.len() as i32, y, blocks.start as i32, blocks.end as i32, still as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) }
}

/// Have the whole of a row's pixels filled in.
pub fn fill_row(row: &mut Row, of: impl FnOnce(&mut [u8])) {
    fill(row.rgba, of);
}

unsafe extern "C" {
    fn sonora_windowcat_row(shown: *const u8, bound: *const Bound, tables: *const TablesAt, things: *const Things, columns: *const i16, discs: *const Disc, which: *const u32, many: i32, y: f32, from: i32, to: i32, still: i32, room: *mut Eight, rgba: *mut u8);
}
