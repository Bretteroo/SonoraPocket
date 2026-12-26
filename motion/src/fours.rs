// SPDX-License-Identifier: AGPL-3.0-only

//! A row's light in whole numbers (whole.rs), four for each point, of which
//! the last is nothing: for pictures that go over a row from place to place
//! rather than from one end to the other, since a point can then be read and
//! written in one step.

use crate::eights::Held;
use crate::glsl::V3;
use crate::whole::{self, ALL, FULL};
use crate::{Row, Stage};

pub type Four = [i16; 4];

/// A light in them.
#[inline(always)]
pub fn four(v: V3) -> Four {
    [v.x, v.y, v.z, 0.0].map(|v| (v * FULL + if v < 0.0 { -0.5 } else { 0.5 }).min(ALL) as i16)
}

/// How long a row is made for so many points.
pub fn room(many: usize) -> usize {
    many.next_multiple_of(8)
}

/// A row being painted.
pub struct Fours {
    /// The light of each point, with room for a whole number of eights.
    pub light: Vec<Four>,
    /// What of it the bound leaves alone: as many, or none at all.
    pub spark: Vec<Four>,
}

unsafe extern "C" {
    fn sonora_fours_spread(light: *mut Four, above: *const Four, below: *const Four, n: i32);
    fn sonora_fours_lay(light: *mut Four, color: *const i16, much: *const i16, n: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_fours_show(shown: *const u8, held: *const i16, knee: i32, day: i32, light: *const Four, spark: *const Four, grain: *const i16, n: i32, rgba: *mut u8);
}

impl Fours {
    /// A row that is all of one color.
    pub fn new(many: usize, color: V3) -> Fours {
        Fours { light: vec![four(color); room(many)], spark: Vec::new() }
    }

    /// Lay a color over the points from one on, `much` of it at each, of
    /// `ALL`.
    pub fn lay(&mut self, from: usize, color: V3, much: &[i16]) {
        let light = &mut self.light[from..][..much.len()];
        // SAFETY: both are as long as it is told.
        unsafe { sonora_fours_lay(light.as_mut_ptr(), four(color).as_ptr(), much.as_ptr(), much.len() as i32) }
    }

    /// Finish the row (`whole::show`).
    pub fn show(&self, stage: &Stage, row: &mut Row) {
        self.finish(stage, Held::of(stage).knee(), None, row);
    }

    /// Finish a row whose light the bound leaves alone, or would never take
    /// hold of: `grain` is how much of its own light each point has added to
    /// it first, of `ALL`.
    pub fn show_free(&self, stage: &Stage, grain: Option<&[i16]>, row: &mut Row) {
        self.finish(stage, i32::from(i16::MAX), grain, row);
    }

    fn finish(&self, stage: &Stage, knee: i32, grain: Option<&[i16]>, row: &mut Row) {
        let n = row.rgba.len() / 4;
        assert!(self.light.len() >= room(n) && (self.spark.is_empty() || self.spark.len() == self.light.len()) && grain.is_none_or(|v| v.len() >= room(n)));
        let held = Held::of(stage);
        let (spark, grain) = (if self.spark.is_empty() { std::ptr::null() } else { self.spark.as_ptr() }, grain.map_or(std::ptr::null(), <[i16]>::as_ptr));
        // SAFETY: it reads a whole number of eights, for which there is room,
        // and writes four bytes for each of `n` points.
        unsafe { sonora_fours_show(whole::shown(stage), held.table().as_ptr(), knee, i32::from(stage.look[3] >= 0.5), self.light.as_ptr(), spark, grain, n as i32, row.rgba.as_mut_ptr()) }
    }
}

/// Fill points from two rows that have every second one of them, and one more
/// at the end: the row above and the one below, or one of them twice.
pub fn spread(light: &mut [Four], above: &[Four], below: &[Four]) {
    let n = light.len();
    assert!(n % 2 == 0 && above.len() > n / 2 && below.len() > n / 2);
    // SAFETY: both have one point more than half as many as it writes.
    unsafe { sonora_fours_spread(light.as_mut_ptr(), above.as_ptr(), below.as_ptr(), n as i32) }
}
