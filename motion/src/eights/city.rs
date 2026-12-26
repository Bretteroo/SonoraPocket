// SPDX-License-Identifier: AGPL-3.0-only

//! What city has worked out in C (../../lanes/city.c).

use std::ops::Range;

use super::*;

/// How many steps there are from a light's middle to its rim, by how far
/// it is times itself.
pub const RIM: usize = 2048;

/// One of the lights that a row crosses.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Disc {
    across: Even,
    down: i32,
    from: i32,
    to: i32,
    color: [i16; 4],
}

impl Disc {
    /// How far its points are from its middle, in 8192ths of how large it
    /// is, from the first of its blocks of eight points on; how far down
    /// it the row is, of the same, times itself; its blocks; and its
    /// color.
    pub fn new(across: Even, down: f32, blocks: Range<usize>, color: [i16; 3]) -> Disc {
        let [r, g, b] = color;
        Disc { across, down: (down * RIM as f32 + 0.5) as i32, from: blocks.start as i32, to: blocks.end as i32, color: [r, g, b, 0] }
    }
}

pub fn row(stage: &Stage, much: &[i16], back: [i16; 3], discs: &[Disc], row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!(much.len() == RIM + 1);
    assert!(discs.iter().all(|disc| disc.down >= 0 && disc.from >= 0 && disc.to as usize <= many / 8));
    let (mut room, mut lit) = (Vec::<i16>::with_capacity(3 * many), Vec::<u8>::with_capacity(many / 8));
    fill(row.rgba, |rgba| {
        // SAFETY: each light's blocks are in the row, for which there is
        // room, and it writes four bytes for each point.
        unsafe { sonora_city(shown_table().as_ptr().cast(), &bound(stage, &held), much.as_ptr(), back.as_ptr(), discs.as_ptr(), discs.len() as i32, many as i32, room.as_mut_ptr(), lit.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_city(shown: *const u8, bound: *const Bound, much: *const i16, back: *const i16, discs: *const Disc, many: i32, n: i32, room: *mut i16, lit: *mut u8, rgba: *mut u8);
}
