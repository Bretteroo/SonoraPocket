// SPDX-License-Identifier: AGPL-3.0-only

//! Sheer Curtain: a linen curtain drawn across a sunny window, a breeze
//! coming in puffs to jostle it. Its folds swing more toward the hem than
//! at the rod, the sun comes through it brighter where the cloth faces the
//! light, and the window's frame shows behind it as a soft shadow.

use crate::motion::glsl::*;
use crate::motion::Stage;

/// How hard the breeze is blowing: a puff every several seconds, each
/// rising and falling away in its own time, and never quite nothing
/// between them.
fn curtain_breeze(t: f32) -> f32 {
    0.3 + 0.7 * smoothstep(0.36, 0.6, fbm3(v2(t * 0.13, 7.3)))
}

fn curtain_fold(mut x: f32, y: f32, t: f32) -> f32 {
    let swing = 0.25 + 0.75 * y;
    let gust = fbm3(v2(t * 0.045, y * 0.9 + 3.0)) - 0.5;
    // A puff lags a little on its way down the cloth, so the hem answers
    // after the top.
    let b = curtain_breeze(t - 0.6 * y);
    x += swing * (34.0 * (t * 0.19 + y * 1.4).sin() + 60.0 * gust);
    // The puff pushes the cloth aside and jostles it while it lasts.
    x += swing * b * (26.0 * (t * 0.9 + y * 1.8).sin() + 10.0 * (t * 2.1 + y * 3.1 + 1.3).sin());
    0.9 * (x * 0.031 - t * 0.09 + y * 0.7).sin()
        + 0.6 * (x * 0.067 + 1.4 * (t * 0.17 + y * 1.6).sin()).sin()
        + 0.22 * swing * (x * 0.15 + t * 0.31 + y * 2.4).sin()
        // and sends ripples running across it, quicker and smaller than
        // the folds.
        + 0.4 * swing * b * (x * 0.052 - t * 1.5 + y * 2.6).sin()
        + 0.16 * swing * b * (x * 0.11 + t * 2.4 - y * 3.8).sin()
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let q = p + s.pan * 0.2;
    let y = clamp(q.y / 450.0, 0.0, 1.0);
    let h = curtain_fold(q.x, y, t);
    let slope = (curtain_fold(q.x + 1.5, y, t) - curtain_fold(q.x - 1.5, y, t)) / 3.0;
    let lit = clamp(0.5 + 9.0 * slope, 0.0, 1.0);
    // Deep in a fold the cloth lies doubled, and less light comes through.
    let deep_fold = smoothstep(0.4, 1.6, -h);
    let mut col = s.c[1].mix(s.c[0], lit);
    col = col.mix(s.c[2], 0.5 * deep_fold);
    // The window behind: the sun on the right, and the frame's bars as soft
    // shadow.
    let sun = (-((p - v2(640.0, 120.0)) / v2(420.0, 300.0)).length()).exp();
    col += s.c[4] * 0.22 * sun * (0.5 + 0.5 * lit) * (1.0 - 0.6 * deep_fold);
    let mut bars = smoothstep(14.0, 0.0, (p.x - 300.0 - 4.0 * h).abs()).max(smoothstep(14.0, 0.0, (p.x - 590.0 - 4.0 * h).abs()));
    bars = bars.max(smoothstep(12.0, 0.0, (p.y - 215.0 - 3.0 * h).abs()));
    col = col.mix(s.c[3], 0.16 * bars);
    // The weave, too fine to see but as a grain.
    col *= 0.985 + 0.015 * ((q.x * 2.1 + h).sin() * (q.y * 2.1).sin());
    (col, spark)
}
