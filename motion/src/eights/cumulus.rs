// SPDX-License-Identifier: AGPL-3.0-only

//! What cumulus has worked out in C (../../lanes/cumulus.c).

use std::ops::Range;

use super::*;
use crate::drift::{Lies, Places, ROUND, Spot, fill, pairs, part15, sides, sixteens, turned};

/// One depth of cloud: what bends it, what heaps its edge, and itself.
#[repr(C)]
pub struct Heaps {
    bent: [[Places; 3]; 2],
    heaped: [Places; 3],
    cloud: [Places; 5],
    turned: [[i16; 2]; 5],
    sunward: [[i32; 2]; 5],
    edge: i32,
}

impl Heaps {
    /// `edge` is how much of its noise it takes for there to be any.
    pub fn new(bent: [[Places; 3]; 2], heaped: [Places; 3], cloud: [Places; 5], edge: f64) -> Heaps {
        // How a step in the first size goes on in each: one across, and
        // the one toward the sun.
        let mut on = [[1.0, 0.0], [-0.1, -0.14]];
        let by = [(); 5].map(|()| {
            let here = on;
            on = on.map(turned);
            here
        });
        Heaps {
            bent,
            heaped,
            cloud,
            turned: by.map(|[by, _]| by.map(|v| (v * 256.0).round() as i16)),
            sunward: by.map(|[_, by]| by.map(|v| (v * 16_777_216.0).round() as i32)),
            edge: (edge * 32767.0).round() as i32,
        }
    }
}

/// These columns of so many rows of a depth, from one row on: how far up
/// its edge the cloud is, and how far into its shaded side a place is.
pub fn heaps(of: &Heaps, columns: Range<i64>, row: i64, out: &mut [[u8; 2]]) {
    let [wide, high] = sides(&columns, out);
    // SAFETY: it writes two bytes for each place.
    unsafe { sonora_cumulus_heaps(pairs().as_ptr().cast(), of, columns.start, row, wide, high, out.as_mut_ptr().cast()) }
}
/// Past this far up its edge there is some cloud (EDGE there).
pub const EDGE: u8 = 64;

/// A depth of cloud: how the screen lies over it, and over what throws
/// its shadow; what color it is where the sun is on it, and how much less
/// there is of that in the shade.
pub struct Depth {
    pub here: Lies<[u8; 2]>,
    pub shadow: Lies<[u8; 2]>,
    pub lit: [i16; 3],
    pub less: [i16; 3],
}

/// The most there is of the sun's glow, and the high cloud with its color
/// and the most there is of it.
pub struct Above {
    pub glow: V3,
    pub high: Lies<u8>,
    pub cloud: V3,
    pub most: f32,
}

#[repr(C)]
struct Laid<'a> {
    here: Spot<'a>,
    shadow: Spot<'a>,
    much: i16,
    shade: i16,
    lit: [i16; 3],
    less: [i16; 3],
    unused: [i16; 2],
}

#[repr(C)]
struct Sky<'a> {
    depth: [Laid<'a>; 3],
    high: Spot<'a>,
    plain: [i16; 3],
    glow: [i16; 3],
    cloud: [i16; 3],
    most: i16,
}

/// The row so many down of the screen, of which `plain` is the sky's color.
/// `glow` is how much there is of the sun's glow at every eighth point, and
/// how much more at the next; `much`, how much of each depth there is at
/// this height, and how much light its shadow takes. `wide` is how many
/// points wide a place is.
pub fn row(stage: &Stage, above: &Above, depths: &[Depth; 3], n: usize, plain: V3, glow: &[[i16; 2]], much: [[f32; 2]; 3], wide: usize, held: &Held, row: &mut Row) {
    let many = sixteens(row.rgba.len() / 4);
    assert!(glow.len() >= many / 8 && depths.iter().flat_map(|depth| [&depth.here, &depth.shadow]).all(|of| of.reaches(many, wide)) && above.high.reaches(many, wide));
    let laid = |i: usize| {
        let depth = &depths[i];
        Laid { here: depth.here.row(n), shadow: depth.shadow.row(n), much: part15(much[i][0]), shade: part15(much[i][1]), lit: depth.lit, less: depth.less, unused: [0; 2] }
    };
    let sky = Sky { depth: [laid(0), laid(1), laid(2)], high: above.high.row(n), plain: part14(plain), glow: [above.glow.x, above.glow.y, above.glow.z].map(part15), cloud: part14(above.cloud), most: part15(above.most * ROUND) };
    let bound = bound(stage, held);
    let mut room = Vec::<i16>::with_capacity(3 * many);
    // SAFETY: a spot has as many places of both rows as it takes for that
    // many points, there is room for three numbers at each, and it writes
    // four bytes for each point.
    fill(row.rgba, |rgba| unsafe { sonora_cumulus(shown_table().as_ptr(), &bound, &sky, glow.as_ptr(), (wide == 2) as i32, many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) });
}

unsafe extern "C" {
    fn sonora_cumulus_heaps(pairs: *const i16, of: *const Heaps, column: i64, row: i64, wide: i32, high: i32, out: *mut u8);
    fn sonora_cumulus(shown: *const u8, bound: *const Bound, sky: *const Sky, glow: *const [i16; 2], twice: i32, n: i32, room: *mut i16, rgba: *mut u8);
}
