// SPDX-License-Identifier: AGPL-3.0-only

//! What patchwork has worked out in C (../../lanes/patchwork.c).

use super::*;

/// How many points a square has across.
pub const SHEET: usize = 256;

/// What is taken from the light before it is written as a byte, in
/// 16384ths, and how much finer than that a byte is, in 32768ths.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Shades {
    least: i16,
    times: i16,
}

impl Shades {
    /// For a byte that is nothing at some light, and so much finer than 1.
    pub const fn new(darkest: f32, finer: f32) -> Shades {
        Shades { least: (darkest * 16384.0 + 0.5) as i16, times: (finer * 2.0) as i16 }
    }
}

/// Noise along so many rows of its corners, SHEET points of each: from
/// what place on, how far apart, and the first row.
pub fn threads(from: f32, apart: f32, first: i32, rows: usize) -> Vec<i16> {
    assert!(apart > 0.0 && apart * (SHEET as f32) < 90.0);
    let mut all = vec![0; rows * SHEET];
    let whole = |v: f32| (f64::from(v) * 65536.0) as i64 as i32;
    // SAFETY: it reads the table by numbers of eight bits, which is as
    // many as it has, has room for 96 corners along a row, and writes
    // SHEET numbers for each.
    unsafe { sonora_patchwork_threads(corners().as_ptr(), whole(from), whole(apart), first, rows as i32, all.as_mut_ptr()) }
    all
}

/// How light a row of a square is: two rows of the threads across and how
/// far it is from the one to the other, and the same of those down; what
/// the seams leave of the light, in 16384ths, with the highest bit set
/// where a stitch may be; where there is one, with that bit; and how
/// light is written, away from the stitches and by them, those from
/// `stitch` on.
pub fn light(rows: [&[i16]; 4], part: [f32; 2], seams: &[u16], sewn: &[u16; SHEET], shades: &[Shades; 2], stitch: usize, out: &mut [u8]) {
    assert!(rows.iter().all(|row| row.len() == SHEET) && seams.len() == SHEET && out.len() == SHEET);
    // SAFETY: it reads and writes SHEET of each.
    unsafe { sonora_patchwork_light(&rows.map(<[i16]>::as_ptr), &part.map(|part| (part * 32767.0) as i16), seams.as_ptr(), sewn.as_ptr(), shades, stitch as i32, out.as_mut_ptr()) }
}

unsafe extern "C" {
    fn sonora_patchwork_threads(corners: *const u32, x: i32, on: i32, y: i32, rows: i32, out: *mut i16);
    fn sonora_patchwork_light(rows: *const [*const i16; 4], part: *const [i16; 2], seams: *const u16, sewn: *const u16, shades: *const [Shades; 2], stitch: i32, out: *mut u8);
}
