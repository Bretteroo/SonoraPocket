// SPDX-License-Identifier: AGPL-3.0-only

//! What loxodrome has worked out in C (../../lanes/loxodrome.c).

use super::*;

/// How many places the shape of a line is known at, by how far off it is, and
/// how many to how wide it is; and how many the light that runs is.
pub const SHAPES: usize = 1024;
pub const TO_ONE: f32 = 32.0;
pub const RUNS: usize = 2048;

/// What a row is told: where the poles are from its first point, across and
/// down; how far apart its points are, and one over how far apart the poles
/// are; how far the two sets of lines have turned; the point from which on
/// the angle has come round; from which to which there is anything of the
/// light of either pole; how far the light has run along each; whether a
/// line that is counted even is odd; and the colors, in 16384ths.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Loxodrome {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub step: f32,
    pub over: f32,
    pub turned: [f32; 2],
    pub round: i32,
    pub near: [[i32; 2]; 2],
    pub run: [u16; 2],
    pub odd: i32,
    pub ground: [f32; 3],
    pub poles: [[f32; 3]; 2],
    pub ink: [[f32; 3]; 5],
}

/// What is soft at every eighth point of a row: how wide a winding is there,
/// the ground's light, and the inks.
pub type Soft = [i16; 24];

/// Up to sixteen numbers, the lower and the upper byte of each apart.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Few {
    low: [u8; 16],
    high: [u8; 16],
}

impl Few {
    pub fn new(of: impl Iterator<Item = u16>) -> Few {
        let mut all = Few::default();
        for (n, v) in of.take(16).enumerate() {
            [all.low[n], all.high[n]] = v.to_le_bytes();
        }
        all
    }
}

/// What stays as it is all the time: a line by how far off it a point is (how
/// much of it there is, and of the glow about it); how light it is where the
/// light runs; and where that begins on each line of either set.
pub struct Lines {
    pub shape: Vec<[i16; 2]>,
    pub run: Vec<i16>,
    pub begins: [Few; 2],
}

/// What is soft along a row, for one of so many points.
pub fn soft(told: &Loxodrome, many: usize) -> Vec<Soft> {
    let mut soft = vec![[0; 24]; (whole(many) / 8).next_multiple_of(4)];
    // SAFETY: it writes as many as it is told there are, four at a time.
    unsafe { sonora_loxodrome_soft(told, soft.len() as i32, soft.as_mut_ptr()) }
    soft
}

/// A row, `down` of the way from the one soft row to the other.
pub fn row(stage: &Stage, told: &Loxodrome, [upper, lower]: [&[Soft]; 2], down: f32, lines: &Lines, rgba: &mut [u8]) {
    let held = Held::of(stage);
    assert!(lines.shape.len() == SHAPES && lines.run.len() == RUNS);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(upper.len() >= many / 8 && lower.len() >= many / 8);
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe {
            sonora_loxodrome(
                shown_table().as_ptr(), &bound(stage, &held), told, upper.as_ptr(), lower.as_ptr(), (down * 32767.0) as i16, lines.shape.as_ptr().cast(), lines.run.as_ptr(), lines.begins.as_ptr(), many as i32,
                rgba.as_mut_ptr(),
            )
        }
    });
}

unsafe extern "C" {
    fn sonora_loxodrome_soft(told: *const Loxodrome, nodes: i32, soft: *mut Soft);
    fn sonora_loxodrome(
        shown: *const u8, bound: *const Bound, told: *const Loxodrome, upper: *const Soft, lower: *const Soft, down: i16, shape: *const i16, run: *const i16, begins: *const Few, n: i32, rgba: *mut u8,
    );
}
