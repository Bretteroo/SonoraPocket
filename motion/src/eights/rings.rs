// SPDX-License-Identifier: AGPL-3.0-only

//! The rings a cover sends out while the music plays (`rings` in the lanes),
//! for the few styles that have them.

use super::*;
use crate::glsl::{clamp, max, smoothstep};

/// How much there is of them by how far off the cover it is, in quarters
/// of one; and how far off a point can be that gets any.
const REACH: f32 = 320.0;
const BY: usize = (REACH * 4.0) as usize;

/// Those of one cover, as they are now.
struct Ring {
    /// The cover, and how round what goes out from it is.
    art: [f32; 4],
    round: f32,
    much: Vec<i16>,
}

/// All there are, worked out once a frame.
pub struct Rings(Vec<Ring>);

impl Rings {
    pub fn new(stage: &Stage) -> Rings {
        let strength = stage.look[1] * stage.page[2];
        let ring = |art: [f32; 4], circle: f32, much: f32| {
            let large = smoothstep(84.0, 150.0, art[2]);
            let much = much * strength * art[3] * (1.0 - 0.3 * large);
            (art[3] > 1e-4 && strength > 1e-4).then(|| {
                let at = |n: usize| {
                    let d = n as f32 / 4.0;
                    let swell = 0.5 + 0.5 * ((d - stage.time * 12.0) / 15.0).sin();
                    let last = 1.0 - smoothstep(REACH - 40.0, REACH, d);
                    (much * swell.powi(4) * (-d / 58.0).exp() * smoothstep(5.0, 34.0, d) * last * 16384.0) as i16
                };
                Ring { art, round: max(circle, 0.5 * large), much: (0..=BY).map(at).collect() }
            })
        };
        Rings([ring(stage.art, 0.0, 1.0), ring(stage.ring, 1.0, 0.7)].into_iter().flatten().collect())
    }

    /// How much there is of them at a row's points, in 16384ths, if there
    /// are any there.
    pub fn row(&self, stage: &Stage, row: &Row) -> Option<Vec<i16>> {
        let many = whole(row.rgba.len() / 4);
        let mut out: Option<Vec<i16>> = None;
        for ring in &self.0 {
            // How far off, for every eighth point.
            let far: Vec<i16> = (0..many / 8 + 2).map(|n| {
                let p = crate::glsl::v2(row.x + n as f32 * 8.0 * row.step, row.y);
                let edge = stage.edge_of(p, ring.art, 0.0);
                let round = (p - crate::glsl::v2(ring.art[0], ring.art[1])).length() - ring.art[2] * 1.16;
                (clamp(edge + (round - edge) * ring.round, 0.0, REACH) * 4.0) as i16
            }).collect();
            if far.iter().all(|&d| d as usize >= BY) {
                continue;
            }
            let out = out.get_or_insert_with(|| vec![0; many]);
            // SAFETY: there is one more of `far` than eights of points, and
            // `much` has a number for each it can be.
            unsafe { sonora8_rings(far.as_ptr(), ring.much.as_ptr(), many as i32, out.as_mut_ptr()) }
        }
        out
    }
}

unsafe extern "C" {
    fn sonora8_rings(far: *const i16, much: *const i16, many: i32, out: *mut i16);
}
