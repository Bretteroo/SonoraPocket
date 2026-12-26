// SPDX-License-Identifier: AGPL-3.0-only

//! The rows of pointillist (../../lanes/pointillist.c, which says what each of
//! these is).

use super::*;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Dab {
    pub x: i32,
    pub y: i32,
    pub first: i32,
    pub rows: i32,
    pub reach: i32,
    pub sixty_fourth: i32,
    pub apart: i32,
    pub edge: i32,
    pub bend: [i16; 2],
    pub takes: [i16; 3],
    /// How many lines it stops at, to the left and to the right of it
    /// (which `Dabs::push` sees to).
    pub lines: [i16; 2],
    pub none: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Halfway {
    pub at: i32,
    pub by: i32,
}

#[repr(C)]
struct DabsAt {
    dabs: *const Dab,
    lines: *const Halfway,
    many: i32,
}

#[repr(C)]
struct PaperAt {
    color: [i16; 3],
    least: i16,
    grain: *const u8,
}

/// Dabs with their lines, one dab's after the other's.
#[derive(Default)]
pub struct Dabs {
    dabs: Vec<Dab>,
    lines: Vec<Halfway>,
}

impl Dabs {
    pub fn push(&mut self, mut dab: Dab, left: &[Halfway], right: &[Halfway]) {
        dab.lines = [left.len() as i16, right.len() as i16];
        self.dabs.push(dab);
        self.lines.extend_from_slice(left);
        self.lines.extend_from_slice(right);
    }
}

pub struct Paper<'a> {
    pub color: [i16; 3],
    pub least: i16,
    pub grain: &'a [u8],
}

pub fn row(stage: &Stage, paper: &Paper, dabs: &[&Dabs], n: usize, rgba: &mut [u8]) {
    static CHORD: OnceLock<Vec<u16>> = OnceLock::new();
    let chord = CHORD.get_or_init(|| (0..128).map(|i| ((1.0 - (i as f32 / 64.0).powi(2)).max(0.0).sqrt() * 256.0).ceil() as u16).collect());
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        // (A dab may go past the end by less than eight points.)
        let (many, next) = (rgba.len() / 4, rgba.len() / 4 + 8);
        let mut taken = vec![0i16; 3 * next];
        assert!(paper.grain.len() >= many);
        for dabs in dabs {
            let at = DabsAt { dabs: dabs.dabs.as_ptr(), lines: dabs.lines.as_ptr(), many: dabs.dabs.len() as i32 };
            // SAFETY: there are as many lines as the dabs say, and what is
            // taken is written up to seven past the last of `many`.
            unsafe { sonora_pointillist_dabs(&at, chord.as_ptr(), n as i32, many as i32, taken.as_mut_ptr(), next as i32) }
        }
        let paper = PaperAt { color: paper.color, least: paper.least, grain: paper.grain.as_ptr() };
        // SAFETY: the paper's grain and what is taken from it are as long
        // as the row, whose every point it writes four bytes for.
        unsafe { sonora_pointillist(shown_table().as_ptr(), &bound(stage, &held), &paper, taken.as_ptr(), next as i32, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_pointillist_dabs(all: *const DabsAt, chord: *const u16, row: i32, many: i32, taken: *mut i16, next: i32);
    fn sonora_pointillist(shown: *const u8, bound: *const Bound, paper: *const PaperAt, taken: *const i16, next: i32, many: i32, rgba: *mut u8);
}
