// SPDX-License-Identifier: AGPL-3.0-only

//! Stars at speed, seen through a ship's side window: a few still ones far
//! off, and near ones going by from right to left, each drawn into a line
//! and spread a little into its colors as a prism would spread it, white at
//! its head.

use crate::motion::glsl::*;
use crate::motion::Stage;

fn passing(s: &Stage, p: V2, lane: f32, seed: f32, t: f32, speed: f32) -> V3 {
    let row = p.y / lane;
    let k = row.floor();
    let h = hash22(v2(k, seed + s.seed));
    let across = (fract(row) - (0.2 + 0.6 * h.x)) * lane;
    // The nearer a star, the faster it goes by, the longer its line, and the
    // wider.
    let near = 0.35 + 0.65 * h.x;
    let tail = 46.0 + 150.0 * near * near;
    let span = 800.0 + tail + 240.0 * h.y;
    let head = span * (1.0 - fract(h.y * 7.0 + t * speed * near)) - tail;
    let back = (p.x - head) / tail;
    let body = step(0.0, back) * smoothstep(1.0, 0.0, back);
    // Each line has a height of its own, from thin up to the tallest a star
    // at its distance has.
    let wide = (0.4 + 0.5 * near) * (0.4 + 0.6 * hash2(v2(k, seed + 23.0 + s.seed)));
    let line = (-across * across / (wide * wide)).exp();
    let hue = 0.5 + 0.5 * (TAU * (0.85 * back + h.x + v3(0.0, 0.33, 0.67))).cos();
    let lit = s3(1.0).mix(s3(1.0).mix(hue, 0.7), smoothstep(0.0, 0.22, back));
    lit * (step(0.4, hash2(v2(k, seed + 9.0))) * (0.35 + 0.65 * near) * body * line)
}

fn far(s: &Stage, p: V2, size: f32, seed: f32) -> f32 {
    let g = p / size;
    let cell = g.floor();
    let h = hash22(cell + seed + s.seed);
    let d = g.fract().distance(0.25 + 0.5 * hash22(cell + seed + 19.0)) * size;
    // About one star in three twinkles, each at a pace and a moment of its
    // own.
    let pick = hash2(cell + seed + 31.0 + s.seed);
    let twinkle = mix(1.0, 0.35 + 0.65 * (0.5 + 0.5 * (s.time * (1.6 + 3.4 * h.y) + TAU * pick * 9.0).sin()), step(0.66, pick));
    step(0.955, h.x) * (0.25 + 0.75 * h.y * h.y) * twinkle * smoothstep(1.0, 0.2, d)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let c = p - v2(400.0, 225.0) + s.pan * 0.3;
    let mut col = s.c[0] + s.c[1] * (0.35 * smoothstep(0.3, 1.0, fbm3(c * 0.003 + s.own(1.0))));
    col += (s.c[1] + s.c[2]) * (0.2 * s.art[3] * (-s.cover_edge(p, 0.0).max(0.0) / 46.0).exp());
    let lit = 1.0 + 0.6 * s.mv[3];
    // The far stars drift left, slowly, the nearer of the two depths a
    // little the faster.
    let mut spark = s3(0.3 * far(s, p + s.pan * 0.1 + v2(7.0 * t, 0.0), 11.0, 0.0) + 0.5 * far(s, p + s.pan * 0.2 + v2(12.0 * t, 0.0), 23.0, 40.0));
    let q = p + s.pan * 0.3;
    spark += passing(s, q, 13.0, 0.0, t, 0.9) * (0.48 * lit);
    spark += passing(s, q, 29.0, 50.0, t, 1.4) * (0.62 * lit);
    (col, spark)
}
