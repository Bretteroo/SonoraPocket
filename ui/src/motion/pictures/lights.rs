// SPDX-License-Identifier: AGPL-3.0-only

//! The northern lights over a line of hills: three curtains, green at the
//! hem and violet above, each a fold of light with rays in it, and stars
//! behind.

use crate::motion::glsl::*;
use crate::motion::Stage;

/// `o1` is `own(1.0).x`, the same for every curtain, worked out once.
fn curtain(q: V2, t: f32, seed: f32, o1: f32) -> V2 {
    let x = q.x + seed * 3.1 + o1;
    let hem = -0.3 + 0.22 * (x * 1.1 + t * 0.21 + seed * 5.0).sin() + 0.14 * (x * 2.7 - t * 0.16 + seed).sin()
        + 0.3 * (noise(v2(x * 0.7 + seed * 9.0, t * 0.08)) - 0.5);
    let y = q.y - hem;
    let mut rays = 0.4 + 0.6 * noise(v2(x * 9.0 + 2.5 * hem, t * 0.22 + seed * 7.0));
    rays *= 0.72 + 0.28 * noise(v2(x * 31.0 + seed, t * 0.45));
    v2(smoothstep(-0.03, 0.07, y) * (-2.4 * y.max(0.0)).exp() * rays, y)
}

fn glow(s: &Stage, c: V2) -> V3 {
    s.c[2].mix(s.c[3], smoothstep(0.08, 0.8, c.y)) * c.x
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let q = v2((p.x - 400.0) / 225.0, (225.0 - p.y) / 225.0);
    let mut col = s.c[1].mix(s.c[0], smoothstep(-0.95, 0.7, q.y));
    let far = q.x + 0.5 * s.pan.x / 225.0 + s.own(2.0).x;
    let ridge = -0.74 + 0.16 * (fbm3(v2(far * 1.3, 3.0)) - 0.5) + 0.018 * noise(v2(far * 26.0, 1.0));
    let land = smoothstep(ridge + 0.006, ridge - 0.006, q.y);
    let g = (p + s.pan * 0.12) / 6.0;
    let cell = g.floor();
    let h = hash22(cell + s.seed);
    let mut star = step(0.93, h.x) * smoothstep(0.3, 0.0, g.fract().distance(0.3 + 0.4 * hash22(cell + 7.0)));
    star *= 0.6 + 0.4 * (t * (0.5 + 1.4 * h.y) + 40.0 * h.x).sin();
    let spark = v3(0.6, 0.68, 0.8) * (star * 0.22 * smoothstep(-0.7, 0.3, q.y) * (1.0 - land));
    // A new song, and the lights flare before they settle to it.
    let flare = 1.0 + 0.7 * s.mv[3];
    let sky = q + v2(0.25 * s.pan.x, -0.12 * s.pan.y) / 225.0;
    let o1 = s.own(1.0).x;
    col += glow(s, curtain(sky, t, 0.0, o1)) * (0.9 * flare);
    col += glow(s, curtain(sky * v2(0.8, 1.0) + v2(0.4, -0.14), t * 1.2, 1.7, o1)) * (0.6 * flare);
    col += glow(s, curtain(sky * v2(1.3, 1.0) + v2(-0.2, 0.22), t * 0.8, 3.3, o1)) * (0.5 * flare);
    // The lights on the snow of the hills, faintly.
    col = col.mix(s.c[4] + (s.c[2] + s.c[3]) * (0.06 * (0.5 + 0.5 * noise(v2(q.x * 3.0, t * 0.1)))), land);
    (col, spark)
}
