// SPDX-License-Identifier: AGPL-3.0-only

//! What holofoil has worked out in C (../../lanes/holofoil.c).

use super::*;

/// How finely the tables go round, or out.
pub const FINE: usize = 1024;
/// How the sheet leans is told in so many parts of one.
pub const LEAN: f32 = 4096.0;

/// The silver in the shade and in the light, and a crease in the light and
/// in the shade.
#[repr(C)]
pub struct Colors {
    pub dim: [i16; 3],
    pub bright: [i16; 3],
    pub lip: [i16; 3],
    pub dent: [i16; 3],
}

/// What stays as it is of a row while the wheel does: how each point leans,
/// across and down, how much of a crease it is on, and how much lighter the
/// brush of the foil's rolling makes it.
pub struct Sheet {
    pub x: Vec<i16>,
    pub y: Vec<i16>,
    pub lip: Vec<i16>,
    pub brush: Vec<i16>,
}

/// What the light does: to each color by the angle, how much of that there
/// is, and how a face flares.
pub struct Light {
    pub hues: Vec<[i16; 4]>,
    pub vivid: Vec<i16>,
    pub glare: Vec<i16>,
}

pub fn row(stage: &Stage, colors: &Colors, sheet: &Sheet, light: &Light, tip: &[[i16; 2]], place: Even, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!([&sheet.x, &sheet.y, &sheet.lip, &sheet.brush].iter().all(|v| v.len() == many) && tip.len() > many / 8);
        assert!(light.hues.len() == FINE && light.vivid.len() == FINE && light.glare.len() == FINE);
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe {
            sonora_holofoil(
                shown_table().as_ptr(), &bound(stage, &held), colors, sheet.x.as_ptr(), sheet.y.as_ptr(), sheet.lip.as_ptr(), sheet.brush.as_ptr(), tip.as_ptr(), place,
                light.hues.as_ptr().cast(), light.vivid.as_ptr(), light.glare.as_ptr(), many as i32, rgba.as_mut_ptr(),
            )
        }
    });
}

unsafe extern "C" {
    fn sonora_holofoil(
        shown: *const u8, bound: *const Bound, colors: *const Colors, x: *const i16, y: *const i16, lip: *const i16, brush: *const i16, tip: *const [i16; 2], place: Even,
        hues: *const i16, vivid: *const i16, glare: *const i16, n: i32, rgba: *mut u8,
    );
}
