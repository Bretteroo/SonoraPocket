// SPDX-License-Identifier: AGPL-3.0-only

//! What seasparkle has worked out in C (../../lanes/seasparkle.c).

use super::*;

/// A place in noise, or whatever else goes by three things: how far along
/// the row a point is, how far the waves bend there, and which wave it is
/// in.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Place {
    pub along: Even,
    pub bend: i32,
    pub wave: i32,
}

/// What a row of the sea is told, or of the beach (field for field, and
/// said there).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Sea {
    pub wide: Even,
    pub narrow: Even,
    pub wave: Place,
    pub out: Place,
    pub breaks: Place,
    pub water: [Place; 2],
    pub lace: [[Place; 2]; 3],
    pub fine: [Place; 2],
    pub sparks: [Place; 2],
    pub grain: Even,
    pub grain_down: i32,
    pub first: i32,
    pub down: i32,
    pub more: i32,
    pub time: f32,
    pub water_here: i32,
    pub breaks_here: i32,
    pub far: i32,
    pub beach_here: i32,
    pub base: [i16; 3],
    pub other: [i16; 3],
    pub blue: [i16; 3],
    pub light: [i16; 3],
    pub sand: [i16; 3],
}

/// What never changes: how a wave is lit, by 1024ths of it, and its
/// crest, by 4096ths from both ends; the light and the wet about where a
/// wave has run to; and where in each cell of a grid there is a spark.
pub struct Tables {
    pub waves: Vec<i16>,
    pub fades: Vec<i16>,
    pub crests: Vec<i16>,
    pub shore: Vec<i16>,
    pub sparks: Vec<u16>,
    pub spots: Vec<i16>,
}

#[repr(C)]
struct Told8 {
    wide: *const i16,
    narrow: *const i16,
    waves: *const i16,
    fades: *const i16,
    crests: *const i16,
    shore: *const i16,
    sparks: *const u16,
    spots: *const i16,
    pairs: *const f32,
    corners: *const u32,
}

/// A row of it. `bends` is the noise the waves bend by, the wide and the
/// narrow, at each of 256 corners and the next; `run` how far up the
/// beach the last wave has come at each point, in 64ths, and `froth` how
/// light its edge is there.
pub fn row(stage: &Stage, sea: &Sea, tables: &Tables, bends: &[Vec<i16>; 2], run: &[i16], froth: &[i16], rgba: &mut [u8]) {
    let held = Held::of(stage);
    assert!(bends.iter().all(|bend| bend.len() == 512) && tables.waves.len() == 4096 && tables.fades.len() == 1024 && tables.crests.len() == 1024);
    assert!(tables.shore.len() == 2 * 208 * 16 && tables.sparks.len() == 65536 && tables.spots.len() == 6711 / 8 + 1);
    let told = Told8 {
        wide: bends[0].as_ptr(),
        narrow: bends[1].as_ptr(),
        waves: tables.waves.as_ptr(),
        fades: tables.fades.as_ptr(),
        crests: tables.crests.as_ptr(),
        shore: tables.shore.as_ptr(),
        sparks: tables.sparks.as_ptr(),
        spots: tables.spots.as_ptr(),
        pairs: Told::of(stage).pairs(),
        corners: corners().as_ptr(),
    };
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(run.len() == many && froth.len() == many);
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_seasparkle(shown_table().as_ptr(), &bound(stage, &held), sea, &told, run.as_ptr(), froth.as_ptr(), many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_seasparkle(shown: *const u8, bound: *const Bound, sea: *const Sea, tables: *const Told8, run: *const i16, froth: *const i16, many: i32, rgba: *mut u8);
}
