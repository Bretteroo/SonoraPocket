// SPDX-License-Identifier: AGPL-3.0-only

//! The sky a long way out: three depths of stars drifting past at three
//! paces, the brightest with the glint a lens gives them, and gas and dust
//! behind.

use crate::motion::glsl::*;
use crate::motion::Stage;

fn stars(s: &Stage, p: V2, size: f32, seed: f32, t: f32, glint: f32) -> V3 {
    let g = p / size;
    let cell = g.floor();
    let f = g.fract();
    let h = hash22(cell + seed + s.seed);
    let at = 0.22 + 0.56 * hash22(cell + seed + 19.0);
    let h2 = h.x * h.x;
    let h4 = h2 * h2;
    let mag = h4 * h4;
    let d = (f - at) * size;
    let r = 1.15 + 1.5 * mag;
    let core = smoothstep(r, 0.0, d.length());
    let rays = glint * mag * mag * ((-d.x.abs() * 2.2 - d.y.abs() * 0.16).exp() + (-d.y.abs() * 2.2 - d.x.abs() * 0.16).exp());
    let twinkle = 0.72 + 0.28 * (t * (0.35 + 1.3 * h.y) + 50.0 * h.y).sin();
    let hue = v3(0.72, 0.82, 1.0).mix(v3(1.0, 0.84, 0.66), step(0.72, h.y));
    // One cell in five holds a star, so the sky keeps its dark and the
    // stars fall unevenly.
    let there = step(0.8, hash2(cell + seed + 57.0 + s.seed));
    hue * (there * (core * (0.07 + 0.93 * mag) + 0.5 * rays) * twinkle)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let q = (p - v2(400.0, 225.0) + s.pan * 0.08) / 225.0 + s.own(1.0);
    let drift = v2(t * 0.0072, t * 0.0019);
    let w = v2(fbm3(q * 0.9 + drift + 3.0), fbm3(q * 0.9 + drift - 5.0));
    let gas = fbm(q * 0.8 + drift + w * 1.9);
    let more = fbm(q * 1.1 - drift * 1.4 + v2(9.0, 2.0) + w * 1.2);
    let dust = fbm3(q * 2.3 + drift * 2.0 + 14.0);
    let mut col = s.c[0];
    col += s.c[1] * (smoothstep(0.46, 0.92, gas) * 0.5);
    col += s.c[2] * (smoothstep(0.52, 0.95, more) * 0.42);
    col *= 0.4 + 0.8 * smoothstep(0.25, 0.75, dust);
    // What plays has a faint light of its own about it.
    col += (s.c[1] + s.c[2]) * (0.2 * s.art[3] * (-s.cover_edge(p, 0.0).max(0.0) / 46.0).exp());
    let lit = 1.0 + 0.6 * s.mv[3];
    let mut spark = stars(s, p + v2(t * 1.4, t * 0.4) + s.pan * 0.15, 9.0, 0.0, t, 0.0) * (0.34 * lit);
    spark += stars(s, p + v2(t * 2.8, t * 0.8) + s.pan * 0.4, 19.0, 40.0, t, 0.0) * (0.6 * lit);
    spark += stars(s, p + v2(t * 5.0, t * 1.5) + s.pan, 43.0, 80.0, t, 1.0) * (0.9 * lit);
    (col, spark)
}
