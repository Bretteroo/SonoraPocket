// SPDX-License-Identifier: AGPL-3.0-only

//! What saturn has worked out in C (../../lanes/saturn.c).

use std::ops::Range;

use super::*;

/// How many places the waves of a shore are kept at, how many of them come
/// before the moon, and which quarters of one out they die away over.
pub const WAVES: usize = 5760;
pub const BEFORE: usize = 2880;
pub const WAVED: Range<usize> = 540 * 4..770 * 4;

/// Something small in a row: which point it comes into, and how bright it
/// is there, in 16384ths.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Speck {
    pub at: u16,
    pub much: i16,
}

/// What is worked out once for a style: by every eighth of one out, the
/// color of the ice and how it glints, and how much of it there is.
pub struct Ice {
    pub ice: Vec<[i16; 4]>,
    pub much: Vec<i16>,
}

/// And what is the same for every style: the waves of the two shores, and
/// how they die away.
pub struct Waves {
    pub waves: Vec<i16>,
    pub dying: Vec<i16>,
}

/// What is told once a frame.
#[derive(Clone, Default)]
pub struct Turn {
    /// How far round each ringlet has gone, in 65536ths of a turn.
    pub gone: Vec<u16>,
    /// Where in their noise the spokes are, in its 256ths.
    pub spokes: [i32; 2],
    pub moon: i32,
    pub stir: i32,
    pub ground: [i16; 3],
    pub glint: [i16; 3],
    pub way: [f32; 2],
    pub middle: [f32; 2],
    pub moon_at: [f32; 2],
}

#[repr(C)]
struct Saturn {
    gone: *const u16,
    ice: *const [i16; 4],
    much: *const i16,
    waves: *const i16,
    dying: *const i16,
    spokes: [i32; 2],
    moon: i32,
    stir: i32,
    ground: [i16; 3],
    glint: [i16; 3],
    way: [f32; 2],
    middle: [f32; 2],
    moon_at: [f32; 2],
}

/// A row of it: how far out and how far round each of its points is, and
/// the stars and the glitter in it.
pub fn row(stage: &Stage, turn: &Turn, ice: &Ice, waves: &Waves, places: (&[u16], &[u16]), specks: [&[Speck]; 2], row: &mut Row) {
    let held = Held::of(stage);
    let (x, y, step) = (row.x, row.y, row.step);
    fill(row.rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(places.0.len() == many && places.1.len() == many);
        assert!(turn.gone.len() * 7 >= 1024 && ice.ice.len() == 8193 && ice.much.len() == 8193);
        assert!(waves.waves.len() == 2 * WAVES && waves.dying.len() == WAVED.len() + 1);
        let told = Saturn {
            gone: turn.gone.as_ptr(),
            ice: ice.ice.as_ptr(),
            much: ice.much.as_ptr(),
            waves: waves.waves.as_ptr(),
            dying: waves.dying.as_ptr(),
            spokes: turn.spokes,
            moon: turn.moon,
            stir: turn.stir,
            ground: turn.ground,
            glint: turn.glint,
            way: turn.way,
            middle: turn.middle,
            moon_at: turn.moon_at,
        };
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_saturn(&Told::of(stage), &bound(stage, &held), &told, corners().as_ptr(), places.0.as_ptr(), places.1.as_ptr(), specks[0].as_ptr(), specks[0].len() as i32, specks[1].as_ptr(), specks[1].len() as i32, x, y, step, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_saturn(told: *const Told, bound: *const Bound, saturn: *const Saturn, corners: *const u32, far: *const u16, about: *const u16, stars: *const Speck, many_stars: i32, glitter: *const Speck, many_glitter: i32, x: f32, y: f32, step: f32, many: i32, rgba: *mut u8);
}
