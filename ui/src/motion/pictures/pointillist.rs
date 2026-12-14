// SPDX-License-Identifier: AGPL-3.0-only

//! The cover in dabs of paint, as the pointillists laid it: each dab one
//! color, purer than what it stands for, with the paper showing between;
//! each jitters about its own place, as a mote does in water.

use crate::motion::glsl::*;
use crate::motion::Stage;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let q = (p + s.pan * 0.3) / 11.0;
    let g = q.floor();
    let f = q.fract();
    let mut d1 = 9.0;
    let mut site = V2::default();
    let mut own1 = V2::default();
    for j in -1..=1 {
        for i in -1..=1 {
            let o = v2(i as f32, j as f32);
            let h = hash22(g + o + 3.0);
            // Each dab wanders about its own place, never far and never the
            // same way twice running.
            let walk = v2(noise(v2(t * 0.85 + 31.0 * h.x, 17.0 * h.y)), noise(v2(13.0 * h.x, t * 0.85 + 29.0 * h.y))) - 0.5;
            let d = (o + 0.2 + h * 0.6 + walk * 0.36 - f).length();
            if d < d1 {
                d1 = d;
                site = g + o + 0.2 + h * 0.6;
                own1 = h;
            }
        }
    }
    let mut c = s.sleeve_ink((site * 11.0 - v2(400.0, 225.0)) / 800.0 + 0.5 + v2((t * 0.07).sin(), (t * 0.06).cos()) * 0.03);
    c = c.mix(c / c.x.max(c.y).max(c.z).max(0.05), 0.35);
    c = s3(luma(c)).mix(c, 1.4 + 0.6 * (own1.y - 0.5)).maxs(0.0);
    // Each swells and shrinks a little in its own time as well.
    let r = 0.33 + 0.08 * own1.x + 0.04 * (t * (0.9 + 1.2 * own1.y) + TAU * own1.x).sin();
    let dab = smoothstep(r + 0.07, r - 0.07, d1);
    (s.c[0] * (0.98 + 0.03 * noise(p * 0.8)) * s3(1.0).mix(s3(1.0).mix(c, 0.8), dab), spark)
}
