// SPDX-License-Identifier: AGPL-3.0-only

//! A fine day: a little high cloud going over slowly, and under it heaped
//! clouds at three depths, the far ones small, low, and hazed with blue, the
//! near ones large and going over quickest, each with firm edges, white
//! where the sun is on it and gray-blue beneath, in front of the ones behind
//! it and throwing a little shadow on them, with blue sky between.

use crate::motion::glsl::*;
use crate::motion::{Stage, H};

// One depth of heaped cloud: how much of it there is at a point (0 to 1), and how far into its
// shaded side the point is.
fn heaped(b: V2, thin: f32) -> V2 {
    let w = v2(fbm3(b * 1.7 + 3.0), fbm3(b * 1.7 - 2.0)) * 0.34;
    // A firm edge, heaped in small round billows along it.
    let heap = 0.07 * (fbm3(b * 4.5 + 7.0) - 0.5);
    let body = smoothstep(0.575 + thin, 0.625 + thin, fbm(b + w) + heap);
    // Toward the sun the cloud thins: where it does, this side of it is lit.
    let sunward = smoothstep(0.575 + thin, 0.7 + thin, fbm(b + w + v2(-0.1, -0.14)) + heap);
    v2(body, smoothstep(0.15, 1.0, sunward) * smoothstep(0.0, 0.5, body))
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let spark = V3::default();
    let q = p / 225.0;
    let y = p.y / H;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 1.0, y));
    col += s.c[5] * (0.35 * (-p.distance(v2(110.0, 20.0)) / 260.0).exp());
    let a = (q + s.pan * 0.2 / 225.0) * v2(1.05, 2.5) + v2(t * 0.011, 0.0) + 5.0 + s.own(1.0);
    col = col.mix(s.c[2], 0.3 * smoothstep(0.56, 0.86, fbm(a)));
    for i in 0..3 {
        let f = i as f32;
        let near = f / 2.0;
        // Far clouds are smaller and lie lower in the sky, toward where it pales.
        let size = mix(2.1, 0.5, near);
        // Each depth goes at a pace of its own, and on a slightly different heading: the far ones
        // hardly moving, the near ones going over several times as quickly.
        let drift = if i == 0 { v2(0.0055, 0.0004) } else if i == 1 { v2(0.015, -0.0012) } else { v2(0.034, 0.0008) };
        let b = (q + s.pan * mix(0.25, 0.75, near) / 225.0) * size * v2(1.0, 2.1 - 0.2 * near) + drift * (t * size) + s.own(2.0 + 3.0 * f) + 11.0 * f;
        let band = mix(smoothstep(0.25, 0.75, y), smoothstep(-0.2, 0.5, y) * smoothstep(1.3, 0.7, y), near);
        // The far ones fewer, so the blue shows between them.
        let thin = 0.05 * (1.0 - near);
        let c = heaped(b, thin);
        let body = c.x * mix(0.5, 1.0, band);
        // The shadow this depth throws on what is behind it.
        let shade = heaped(b + v2(0.05, -0.09) * size, thin).x * mix(0.5, 1.0, band);
        col *= 1.0 - 0.1 * shade * (1.0 - body);
        let mut lit = s3(1.0).mix(s.c[3], 0.85 * c.y);
        // Haze between the far clouds and the eye: bluer and paler the farther they are.
        lit = lit.mix(s.c[1].mix(s.c[0], 0.3), 0.45 * (1.0 - near));
        col = col.mix(lit, body);
    }
    (col, spark)
}
