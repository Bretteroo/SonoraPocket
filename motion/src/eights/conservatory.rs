// SPDX-License-Identifier: AGPL-3.0-only

//! What conservatory has worked out in C (../../lanes/conservatory.c).

use std::ops::Range;

use super::*;

/// How many places along a leaf its width is kept at, eight 16384ths of
/// its length apart, and how many of them are before its stalk.
pub const PLACES: usize = 3585;
pub const BEFORE: usize = 1024;

/// What is the same in every frame.
pub struct Shapes {
    /// How wide each kind of leaf is, in 32768ths of its length, and one
    /// over that, in 256ths.
    pub wide: [Vec<[i16; 2]>; 3],
    /// Which strips of a banana leaf are torn (all bits), by which strip
    /// it is, and 24 more; those of its other half from 64 on.
    pub torn: Vec<i16>,
    /// The square root of each 1024th.
    pub root: Vec<i16>,
}

/// A leaf in this frame: where a point of the screen is along it and
/// across it, in its own length, and what color it is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Leaf {
    pub at: [f32; 2],
    pub across: [f32; 2],
    pub down: [f32; 2],
    pub bend: f32,
    pub off: [f32; 2],
    pub long: f32,
    /// Which of the three kinds it is.
    pub kind: i32,
    pub shade: i16,
    pub lit: [i16; 2],
    pub shine: [i16; 2],
    pub green: [i16; 3],
}

/// A leaf in a row: which blocks of eight points it and its shade come
/// into, and the sun through it at every fourth point from the first of
/// them on, above the row and below it.
pub struct OnRow<'a> {
    pub leaf: &'a Leaf,
    pub blocks: Range<usize>,
    pub shade: Range<usize>,
    pub sun: [&'a [i16]; 2],
    pub between: f32,
}

/// The rest of what a row is told.
pub struct Air<'a> {
    pub through: [i16; 3],
    pub pale: [i16; 3],
    pub sun: [i16; 3],
    pub ground: [i16; 3],
    /// How much noise there is in the shafts at each block, and after the
    /// last.
    pub shafts: &'a [i16],
    pub down: f32,
    pub hush: Option<&'a [i16]>,
}

/// The house in a row, before anything is in front of it: how far on it
/// is from one bar to the next, how far from the middle (in parts of 400),
/// and how far on from one arch to the next in the middle; how much green
/// is far behind it; and its colors, in the shade and how much more in the
/// light, its iron, and that green.
#[repr(C)]
pub struct Walls {
    pub bar: Even,
    pub aside: Even,
    pub arch: i32,
    pub much: i32,
    pub dim: [i16; 3],
    pub more: [i16; 3],
    pub iron: [i16; 3],
    pub green: [i16; 3],
}

#[repr(C)]
struct ShapesAt {
    wide: [*const [i16; 2]; 3],
    torn: *const i16,
    root: *const i16,
}

#[repr(C)]
struct RowAt {
    leaf: *const Leaf,
    from: i32,
    to: i32,
    shade_from: i32,
    shade_to: i32,
    sun: [*const i16; 2],
    between: i32,
}

#[repr(C)]
struct AirAt {
    through: [i16; 3],
    pale: [i16; 3],
    sun: [i16; 3],
    ground: [i16; 3],
    shafts: *const i16,
    down: i32,
    hush: *const i16,
}

/// The house's light along a row: `day` is how bright it is at every
/// eighth point, `glass` how clear each point's pane is, and `far` the
/// noise its green is made of, at every fourth.
pub fn house(walls: &Walls, day: &[i16], glass: &[i16], far: &[i16]) -> Vec<i16> {
    let many = glass.len();
    assert!(many % 8 == 0 && day.len() > many / 8 && far.len() > many / 4);
    let mut out = vec![0; 3 * many];
    // SAFETY: all are as long as it takes them to be.
    unsafe { sonora_conservatory_house(walls, day.as_ptr(), glass.as_ptr(), far.as_ptr(), many as i32, out.as_mut_ptr()) }
    out
}

/// A row, with its leaves from the nearest to the farthest over the house,
/// of which `light` is as `house` leaves it, and `plain` what is shown
/// where there is nothing else.
pub fn row(stage: &Stage, shapes: &Shapes, air: &Air, leaves: &[OnRow], motes: &[Mote], light: &[i16], plain: Option<&[u8]>, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!(light.len() == 3 * many && plain.is_none_or(|plain| plain.len() == 4 * many) && air.shafts.len() > many / 8 && air.hush.is_none_or(|hush| hush.len() == many) && motes.iter().all(|mote| usize::from(mote.at) < many));
    assert!(shapes.wide.iter().all(|wide| wide.len() == PLACES) && shapes.torn.len() == 128 && shapes.root.len() == 1024);
    let leaves: Vec<RowAt> = leaves.iter().map(|on| {
        assert!(on.blocks.end <= many / 8 && on.shade.end <= many / 8 && on.sun.iter().all(|sun| sun.len() > 2 * on.blocks.len()));
        let between = (on.between * 32768.0) as i32;
        RowAt { leaf: on.leaf, from: on.blocks.start as i32, to: on.blocks.end as i32, shade_from: on.shade.start as i32, shade_to: on.shade.end as i32, sun: on.sun.map(<[i16]>::as_ptr), between }
    }).collect();
    let shapes = ShapesAt { wide: [0, 1, 2].map(|k| shapes.wide[k].as_ptr()), torn: shapes.torn.as_ptr(), root: shapes.root.as_ptr() };
    let air = AirAt { through: air.through, pale: air.pale, sun: air.sun, ground: air.ground, shafts: air.shafts.as_ptr(), down: (air.down * 32767.0) as i32, hush: air.hush.map_or(std::ptr::null(), <[i16]>::as_ptr) };
    // (It fills in what it reads of it.)
    let mut room = Vec::<i16>::with_capacity(6 * many);
    let (x, y, step) = (row.x, row.y, row.step);
    fill(row.rgba, |rgba| {
        // SAFETY: all of what it reads is as long as it takes it to be,
        // there is room for five numbers of each point and a few more, and
        // it writes four bytes for each.
        unsafe { sonora_conservatory(shown_table().as_ptr().cast(), &bound(stage, &held), &shapes, &air, leaves.as_ptr(), leaves.len() as i32, motes.as_ptr(), motes.len() as i32, light.as_ptr(), plain.map_or(std::ptr::null(), <[u8]>::as_ptr), x, y, step, many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_conservatory_house(walls: *const Walls, day: *const i16, glass: *const i16, far: *const i16, n: i32, out: *mut i16);
    fn sonora_conservatory(shown: *const u8, bound: *const Bound, shapes: *const ShapesAt, air: *const AirAt, leaves: *const RowAt, many: i32, motes: *const Mote, many_motes: i32, house: *const i16, plain: *const u8, x: f32, y: f32, step: f32, n: i32, room: *mut i16, rgba: *mut u8);
}
