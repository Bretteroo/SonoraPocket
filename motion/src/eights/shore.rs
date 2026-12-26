// SPDX-License-Identifier: AGPL-3.0-only

//! What shore has worked out in C (../../lanes/shore.c).

use super::*;

/// How far down the beach a point is is told in so many parts of one.
pub const PARTS: f32 = 8192.0;
/// How many places there are along the beach.
pub const PLACES_ALONG: usize = 4096;
/// How many there are by how far a point is past the wave's edge, and past
/// the sea's: from so far before it on, and so many to one.
pub const PAST_WAVE: usize = 1688;
pub const PAST_SEA: usize = 520;
pub const BEFORE_WAVE: f32 = 0.012;
pub const BEFORE_SEA: f32 = 0.007;
pub const PAST: f32 = 4096.0;

/// What a row is told: the sand's color, and how far from it to the wet
/// sand's; the same of the shallow sea and the deep; the foam's; how dark the
/// sand this wave has wet is, and the last wave's; how much of the wave there
/// is to see; and where the row is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Shore {
    pub sand: [i16; 3],
    pub to_wet: [i16; 3],
    pub shallow: [i16; 3],
    pub to_deep: [i16; 3],
    pub foam: [i16; 3],
    pub wet: i16,
    pub before: i16,
    pub seen: i16,
    pub down: Even,
    pub along: Even,
}

/// What stays as it is all the time: what there is of the wave by how far a
/// point is past its edge (its rim, the foam trailing behind, the water, and
/// the wave at all), and of the sea (the faint line of foam, and the water).
pub struct Edges {
    pub wave: Vec<[i16; 4]>,
    pub sea: Vec<[i16; 2]>,
}

/// What a row of its own has: how the sand is grained, how deep the sea is
/// besides, how the foam is broken up, and the sun's glints.
pub struct Line<'a> {
    pub grain: &'a [i16],
    pub broad: &'a [i16],
    pub lace: &'a [i16],
    pub light: Option<&'a [i16]>,
    /// Up to where it is dry sand, and from where on open sea.
    pub from: usize,
    pub to: usize,
}

pub fn row(stage: &Stage, told: &Shore, along: &[[i16; 4]], edges: &Edges, line: &Line, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(along.len() == PLACES_ALONG && edges.wave.len() == PAST_WAVE && edges.sea.len() == PAST_SEA);
        assert!(line.grain.len() == many && line.lace.len() == many && line.broad.len() > many / 8 && line.light.is_none_or(|light| light.len() == many));
        // SAFETY: all of what it reads is as long as it takes it to be. (A
        // place along the beach is sixteen bits less three, whatever it is.)
        unsafe {
            sonora_shore(
                shown_table().as_ptr(), &bound(stage, &held), told, along.as_ptr().cast(), edges.wave.as_ptr().cast(), edges.sea.as_ptr().cast(), line.grain.as_ptr(), line.broad.as_ptr(),
                line.lace.as_ptr(), line.light.map_or(std::ptr::null(), |light| light.as_ptr()), line.from as i32, line.to as i32, many as i32, rgba.as_mut_ptr(),
            )
        }
    });
}

unsafe extern "C" {
    fn sonora_shore(
        shown: *const u8, bound: *const Bound, told: *const Shore, edges: *const i16, wave: *const i16, sea: *const i16, grain: *const i16, broad: *const i16, lace: *const i16, light: *const i16,
        from: i32, to: i32, n: i32, rgba: *mut u8,
    );
}
