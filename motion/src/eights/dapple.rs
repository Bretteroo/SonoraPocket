// SPDX-License-Identifier: AGPL-3.0-only

//! What dapple has worked out in C (../../lanes/dapple.c).

use super::*;

/// Lengths are told in so many parts of one of Sonora's.
pub const PARTS: f32 = 32.0;
/// How finely a leaf is known along it, from a little before its foot to a
/// little past its tip, and the light by how clear it is.
pub const LEAF: usize = 512;
pub const LIGHT: usize = 1024;

/// One leaf where a row crosses it: from which point to which (whole eights),
/// where it grows from the stem, on which side, how it is turned, how long it
/// is, and what brings how far along it a point is to a place in the table.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Leaf {
    pub from: i16,
    pub to: i16,
    pub at: i16,
    pub side: i16,
    pub cos: i16,
    pub sin: i16,
    pub wide: i16,
    pub over: i16,
}

/// A spray in a row: how far along it and aside from it the first point is
/// and each after that, how much it bends, how long it is and its leaves are,
/// how far aside they go, how soft its edge is, how dark it all is, and from
/// which point to which it is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Spray {
    pub x: Even,
    pub y: Even,
    pub bend: i16,
    pub length: i16,
    pub size: i16,
    pub aside: i16,
    pub soft: i16,
    pub dark: i16,
    pub from: i32,
    pub to: i32,
}

/// Takes the shade of a spray from what light there is.
pub fn shade(spray: &Spray, leaves: &[Leaf], leaf: &[[i16; 2]], clear: &mut [i16]) {
    let (from, to) = (spray.from as usize, spray.to as usize);
    let whole = |n: i16| n % 8 == 0 && (from..=to).contains(&(n as usize));
    assert!(from <= to && to <= clear.len() && from % 8 == 0 && to % 8 == 0 && leaf.len() == LEAF);
    assert!(leaves.iter().all(|leaf| whole(leaf.from) && whole(leaf.to)));
    // SAFETY: all of what it reads and writes is as long as it takes it to be.
    unsafe { sonora_dapple_spray(spray, leaves.as_ptr(), leaves.len() as i32, leaf.as_ptr().cast(), clear.as_mut_ptr()) }
}

pub fn row(stage: &Stage, light: &[[i16; 4]], clear: &[i16], suns: Option<&[i16]>, wall: &[i16], rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(light.len() == LIGHT && clear.len() == many && wall.len() == many && suns.is_none_or(|suns| suns.len() == many));
        // SAFETY: all of what it reads is as long as it takes it to be, and
        // none of `clear` is less than nothing.
        unsafe { sonora_dapple(shown_table().as_ptr(), &bound(stage, &held), light.as_ptr().cast(), clear.as_ptr(), suns.map_or(std::ptr::null(), |suns| suns.as_ptr()), wall.as_ptr(), many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_dapple_spray(spray: *const Spray, leaves: *const Leaf, many: i32, leaf: *const i16, clear: *mut i16);
    fn sonora_dapple(shown: *const u8, bound: *const Bound, light: *const i16, clear: *const i16, suns: *const i16, wall: *const i16, n: i32, rgba: *mut u8);
}
