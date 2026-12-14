// SPDX-License-Identifier: AGPL-3.0-only

//! The cover as a printer's screen of dots on black: each as big as the
//! cover is light there, and in its color; a slow swell goes across them.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let cell = 13.0;
    let q = turn(p - v2(400.0, 225.0) + 0.3 * s.pan, 0.26) / cell;
    let g = q.floor();
    let f = q - g - 0.5;
    let at = turn((g + 0.5) * cell, -0.26);
    let c = s.sleeve_ink(at / 760.0 + 0.5 + 0.07 * v2((t * 0.09 + s.own(1.0).x).fsin(), (t * 0.075).fcos()));
    let swell = 1.0 + 0.24 * (t * 0.9 + 0.4 * (g.x + g.y)).fsin();
    let r = 0.62 * clamp(luma(c), 0.0, 1.0).sqrt() * swell;
    let dot1 = smoothstep(r + 0.07, r - 0.07, f.length());
    let ink = c / c.x.max(c.y).max(c.z).max(0.05);
    (s.c[0] + ink * (1.2 * s.look[0] * dot1 * (1.0 + 0.5 * s.mv[3])), spark)
}
