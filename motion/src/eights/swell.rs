// SPDX-License-Identifier: AGPL-3.0-only

//! What swell has worked out in C (../../lanes/swell.c).

use super::*;

/// How many lines a row looks at, and how many numbers there are of each
/// eight columns of one.
pub const LINES: usize = 17;
const EACH: usize = 25;
/// How long the tables are, in the numbers each has for one place.
pub const FAR: usize = 2048;
pub const SLOPES: usize = 512;
pub const LAID: usize = 928;
pub const INKS: usize = 512;

/// A wave by how far off a place is, and how it lies by how steep it is.
pub struct Waves {
    pub waves: Vec<[i16; 2]>,
    pub slopes: Vec<[i16; 2]>,
}

/// Where a line begins and how far apart its columns are; where each of
/// the two waves does, and how far down from there the line is; and how
/// far the highest lifts it.
pub struct Along {
    pub x: f32,
    pub step: f32,
    pub begins: [[f32; 2]; 2],
    pub lift: i32,
}

/// One line, over so many columns.
pub fn line(waves: &Waves, at: &Along, many: usize) -> Vec<i16> {
    assert!(waves.waves.len() == FAR && waves.slopes.len() == SLOPES && many % 8 == 0);
    let mut line = vec![0; many / 8 * EACH];
    // SAFETY: the tables are as long as it takes them to be, and it writes
    // `EACH` numbers for each eight columns.
    unsafe { sonora_swell_line(waves.waves.as_ptr().cast(), waves.slopes.as_ptr().cast(), at.x, at.step, at.begins.as_ptr(), at.lift, many as i32, line.as_mut_ptr()) }
    line
}

#[repr(C)]
struct Told8 {
    lines: [*const i16; LINES],
    laid: *const i16,
    inks: *const i16,
    words: *const i16,
    pale: i32,
    eights: i32,
    down: [i32; LINES],
    paper: [i16; 3],
}

pub struct Row8<'a> {
    pub lines: [&'a [i16]; LINES],
    pub down: [i32; LINES],
    pub laid: &'a [[i16; 4]],
    pub inks: &'a [[i16; 4]],
    pub words: &'a [i16],
    pub pale: i32,
    pub paper: [i16; 3],
}

pub fn row(stage: &Stage, row: &Row8, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let eights = rgba.len() / 32;
        assert!(row.lines.iter().all(|line| line.len() == eights * EACH) && row.words.len() == eights * 8);
        assert!(row.laid.len() == LAID && row.inks.len() == INKS);
        let told = Told8 { lines: row.lines.map(|line| line.as_ptr()), laid: row.laid.as_ptr().cast(), inks: row.inks.as_ptr().cast(), words: row.words.as_ptr(), pale: row.pale, eights: eights as i32, down: row.down, paper: row.paper };
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_swell(shown_table().as_ptr(), &bound(stage, &held), &told, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_swell_line(waves: *const i16, slopes: *const i16, x: f32, step: f32, begins: *const [f32; 2], lift: i32, n: i32, line: *mut i16);
    fn sonora_swell(shown: *const u8, bound: *const Bound, told: *const Told8, rgba: *mut u8);
}
