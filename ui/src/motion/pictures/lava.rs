// SPDX-License-Identifier: AGPL-3.0-only

//! A lava lamp: wax rising and sinking in its liquid, joining where two
//! come near, lit from its foot.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let q = (p - v2(400.0, 225.0) + s.pan * 0.3) / 225.0;
    // The wax takes most of a minute to a minute and a half to rise and
    // sink again while the music plays.
    let t = s.time * 0.12;
    let mut f = 0.0;
    for i in 0..8 {
        let k = i as f32;
        let h = hash22(v2(k, 4.0 + s.seed));
        let ph = TAU * h.x;
        let pace = 0.55 + 0.9 * h.y;
        let c = v2(-1.75 + 3.5 * fract(0.618 * k + 0.21) + 0.22 * (t * 0.6 * pace + 2.0 * ph).fsin(), 1.05 * (t * pace + ph).fsin());
        let r = (0.115 + 0.1 * h.y) * (1.0 + 0.1 * (t * 2.1 + k).fsin());
        let mut d = q - c;
        d.y *= 1.0 - 0.14 * (t * pace + ph).fcos();
        f += r * r / (d.dot(d) + 0.001);
    }
    // What has pooled at the foot of the lamp, and gathered at its head.
    f += 0.95 * smoothstep(0.74, 1.2, q.y) + 0.55 * smoothstep(-0.8, -1.25, q.y);
    let wax = smoothstep(0.97, 1.06, f);
    let heat = smoothstep(0.35, 1.0, f);
    let core = smoothstep(1.1, 2.6 - 1.2 * s.mv[3], f);
    let mut col = s.c[0].mix(s.c[1], 0.5 + 0.5 * q.y);
    col = col.mix(s.c[2], 0.42 * heat * heat * heat * (1.0 - wax));
    col = col.mix(s.c[3], wax);
    col = col.mix(s.c[4], wax * core);
    // The lamp's own light, behind the cover of what plays.
    col += s.c[2] * 0.55 * s.art[3] * (-s.cover_edge(p, 0.0).max(0.0) / 70.0).fexp();
    (col, spark)
}
