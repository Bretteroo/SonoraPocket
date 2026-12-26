// SPDX-License-Identifier: AGPL-3.0-only

//! What lava has worked out in C (../../lanes/lava.c).

use super::*;

pub const LUMPS: usize = 8;
/// What the lumps come to is told in 1024ths, and past `MOST` of those it is
/// all one.
pub const PARTS: f32 = 1024.0;
pub const MOST: usize = 2816;

/// One lump of wax: where it is across, how much of it there is, and what a
/// row is off it by, squared.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Lump {
    pub x: f32,
    pub much: f32,
    pub off: f32,
}

/// What a row is told.
#[repr(C)]
pub struct Lava {
    pub lumps: [Lump; LUMPS],
    pub pooled: f32,
    pub liquid: [i16; 3],
    pub lamp: [i16; 3],
}

pub fn row(stage: &Stage, told: &Lava, look: &[[i16; 4]], lit: Option<&[i16]>, x: f32, step: f32, rgba: &mut [u8]) {
    let held = Held::of(stage);
    assert!(look.len() > MOST);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(lit.is_none_or(|lit| lit.len() == many));
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_lava(shown_table().as_ptr(), &bound(stage, &held), told, look.as_ptr().cast(), lit.map_or(std::ptr::null(), |lit| lit.as_ptr()), x, step, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_lava(shown: *const u8, bound: *const Bound, told: *const Lava, look: *const i16, lit: *const i16, x: f32, step: f32, n: i32, rgba: *mut u8);
}
