// SPDX-License-Identifier: AGPL-3.0-only

//! The cover in a kaleidoscope: a wedge of it between two mirrors, twelve
//! times round, the tube turning slowly one way and the glass at its end
//! the other.

use crate::motion::glsl::*;
use crate::motion::{Stage, LX, WY};
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    // About the middle of the left half, and nearer the cover where one
    // stands on the page.
    let mid = v2(LX + 40.0, WY).mix(v2(s.art[0], s.art[1]), 0.6 * s.art[3]);
    let d = p - mid + 0.3 * s.pan;
    let r = d.length();
    let wedge = TAU / 12.0;
    let a = (modf(atan2(d.y, d.x) + t * 0.085, 2.0 * wedge) - wedge).abs();
    let mut q = r * v2(a.fcos(), a.fsin()) / 400.0;
    q = turn(q, s.own(2.0).x - t * 0.06) + 0.5 + 0.22 * v2((t * 0.083 + s.own(3.0).x).fsin(), (t * 0.101).fcos());
    let mut c = s.sleeve_at(q);
    // Where two mirrors meet, a seam a little darker than the glass.
    c *= 0.84 + 0.16 * smoothstep(0.0, 0.014, a) * smoothstep(0.0, 0.014, wedge - a);
    c *= (0.5 + 0.5 * (-r / 560.0).fexp()) * (1.0 + 0.5 * s.mv[3]);
    (s.c[0] + c, spark)
}
