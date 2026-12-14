// SPDX-License-Identifier: AGPL-3.0-only

//! Silk laid in folds and moving as if a door were open somewhere: each
//! fold lit along its ridge.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

/// `o1` is `own(1.0)`, the same for every point, worked out once.
fn cloth(q: V2, t: f32, o1: V2) -> f32 {
    // The folds run from the top left to the bottom right, and no two are
    // the same width.
    let along = v2(0.56, 0.83);
    let across = v2(0.83, -0.56);
    let mut u = q.dot(across);
    let v = q.dot(along);
    u += 0.2 * (v * 1.3 + t * 0.17).fsin() + 0.12 * (noise(v2(v * 0.9, t * 0.05) + o1) - 0.5);
    let mut h = 0.5 * (u * 3.1 + 0.8 * (v * 0.7 - t * 0.11).fsin()).fsin();
    h += 0.26 * (u * 6.7 + t * 0.13 + 1.6 * (v * 1.1 + t * 0.09).fsin()).fsin();
    h += 0.12 * (u * 13.0 - t * 0.16 + 2.0 * (v * 1.9).fsin()).fsin();
    h + 0.16 * noise(q * 1.3 + v2(t * 0.04, -t * 0.03))
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let spark = V3::default();
    let q = (p - v2(400.0, 225.0) + s.pan * 0.4) / 225.0;
    let o1 = s.own(1.0);
    let e = 0.01;
    let h = cloth(q, t, o1);
    let n = v3(h - cloth(q + v2(e, 0.0), t, o1), h - cloth(q + v2(0.0, e), t, o1), e * 5.5).normalize();
    let light = v3(-0.5, -0.62, 0.6).normalize();
    let lit = n.dot(light).clamp(0.0, 1.0);
    let sheen = n.dot((light + v3(0.0, 0.0, 1.0)).normalize()).clamp(0.0, 1.0).powi(26);
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.1, 0.95, lit));
    let r = (1.0 - n.z).max(0.0);
    col = col.mix(s.c[3], 0.55 * r * r.sqrt());
    col += s.c[2] * (sheen * 0.8);
    // The cover of what plays lies on the cloth, and darkens it a little to
    // one side.
    col *= 1.0 - 0.6 * s.art[3] * smoothstep(24.0, -6.0, s.cover_edge(p - v2(8.0, 12.0), 0.0));
    (col, spark)
}
