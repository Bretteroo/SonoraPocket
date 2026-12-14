// SPDX-License-Identifier: AGPL-3.0-only

//! Sheer Curtain: a linen curtain drawn across a sunny window, a breeze
//! coming in puffs to jostle it. Its folds swing more toward the hem than
//! at the rod, the sun comes through it brighter where the cloth faces the
//! light, and the window's frame shows behind it as a soft shadow.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::{Prep, PrepareFn};

use std::sync::Arc;

/// How hard the breeze is blowing: a puff every several seconds, each
/// rising and falling away in its own time, and never quite nothing
/// between them.
fn curtain_breeze(t: f32) -> f32 {
    0.3 + 0.7 * smoothstep(0.36, 0.6, fbm3(v2(t * 0.13, 7.3)))
}

/// What a fold at one height of the cloth needs that does not depend on
/// how far across it is: how far the cloth there has swung aside, the
/// phase the second fold is bent by, and the breeze.
#[derive(Clone, Copy, Default)]
struct Row {
    shift: f32,
    bend: f32,
    b: f32,
}

fn row(y: f32, t: f32) -> Row {
    let swing = 0.25 + 0.75 * y;
    let gust = fbm3(v2(t * 0.045, y * 0.9 + 3.0)) - 0.5;
    // A puff lags a little on its way down the cloth, so the hem answers
    // after the top.
    let b = curtain_breeze(t - 0.6 * y);
    let mut shift = swing * (34.0 * (t * 0.19 + y * 1.4).fsin() + 60.0 * gust);
    // The puff pushes the cloth aside and jostles it while it lasts.
    shift += swing * b * (26.0 * (t * 0.9 + y * 1.8).fsin() + 10.0 * (t * 2.1 + y * 3.1 + 1.3).fsin());
    Row { shift, bend: 1.4 * (t * 0.17 + y * 1.6).fsin(), b }
}

/// Steps of the table of rows down the cloth's height.
const ROWS: usize = 512;

struct Frame {
    rows: Vec<Row>,
    /// For each wave, what its cosine is multiplied by to give its slope.
    tilt: [f32; 5],
}

/// How many times the waves go round per point across the cloth.
const PACE: [f32; 5] = [0.031, 0.067, 0.15, 0.052, 0.11];

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The part of each fold that depends only on the height down the cloth,
/// worked out once a frame at close steps, for the points to read between.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let tilt = PACE.map(|k| (k * 1.5).fsin() / 1.5);
    Arc::new(Frame { rows: (0..=ROWS).map(|i| row(i as f32 / ROWS as f32, t)).collect(), tilt })
}

/// The cloth's folds at a point, and how steeply they slope across it:
/// the five waves are summed with their slopes from the sine and cosine
/// of each, which is the same as differencing the folds 1.5 apart.
fn curtain_fold(x: f32, y: f32, t: f32, r: Row, tilt: &[f32; 5]) -> (f32, f32) {
    let swing = 0.25 + 0.75 * y;
    let x = x + r.shift;
    let b = swing * r.b;
    // The folds, then the ripples the puff sends running across the
    // cloth, quicker and smaller than the folds.
    let waves = [
        (0.9, x * 0.031 - t * 0.09 + y * 0.7),
        (0.6, x * 0.067 + r.bend),
        (0.22 * swing, x * 0.15 + t * 0.31 + y * 2.4),
        (0.4 * b, x * 0.052 - t * 1.5 + y * 2.6),
        (0.16 * b, x * 0.11 + t * 2.4 - y * 3.8),
    ];
    let mut h = 0.0;
    let mut slope = 0.0;
    for ((a, th), k) in waves.into_iter().zip(tilt) {
        let (sn, cs) = th.fsin_cos();
        h += a * sn;
        slope += a * cs * k;
    }
    (h, slope)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let q = p + s.pan * 0.2;
    let y = clamp(q.y / 450.0, 0.0, 1.0);
    let frame = s.prepared::<Frame>();
    let rows = &frame.rows;
    let at = y * ROWS as f32;
    let i = (at as usize).min(ROWS - 1);
    let (a, b, f) = (rows[i], rows[i + 1], at - i as f32);
    let r = Row { shift: mix(a.shift, b.shift, f), bend: mix(a.bend, b.bend, f), b: mix(a.b, b.b, f) };
    let (h, slope) = curtain_fold(q.x, y, t, r, &frame.tilt);
    let lit = clamp(0.5 + 9.0 * slope, 0.0, 1.0);
    // Deep in a fold the cloth lies doubled, and less light comes through.
    let deep_fold = smoothstep(0.4, 1.6, -h);
    let mut col = s.c[1].mix(s.c[0], lit);
    col = col.mix(s.c[2], 0.5 * deep_fold);
    // The window behind: the sun on the right, and the frame's bars as soft
    // shadow.
    let sun = (-((p - v2(640.0, 120.0)) / v2(420.0, 300.0)).length()).fexp();
    col += s.c[4] * 0.22 * sun * (0.5 + 0.5 * lit) * (1.0 - 0.6 * deep_fold);
    let mut bars = smoothstep(14.0, 0.0, (p.x - 300.0 - 4.0 * h).abs()).max(smoothstep(14.0, 0.0, (p.x - 590.0 - 4.0 * h).abs()));
    bars = bars.max(smoothstep(12.0, 0.0, (p.y - 215.0 - 3.0 * h).abs()));
    col = col.mix(s.c[3], 0.16 * bars);
    // The weave, too fine to see but as a grain.
    col *= 0.985 + 0.015 * ((q.x * 2.1 + h).fsin() * (q.y * 2.1).fsin());
    (col, spark)
}
