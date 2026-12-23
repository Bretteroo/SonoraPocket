// SPDX-License-Identifier: AGPL-3.0-only

//! Neon trails: thin lines of amber and magenta sweeping across the dark,
//! as a long exposure draws them, with light running along each.

use std::sync::Arc;

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn, Stage};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const TRAILS: usize = 9;
const COLUMNS: usize = 402;

/// A trail at a column: its height, how a distance up and down is across
/// it, and its light.
type Column = [f32; 3];

struct Frame {
    trails: Vec<Vec<Column>>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let trails = (0..TRAILS)
        .map(|n| {
            let o = n as f32 / (TRAILS - 1) as f32;
            let sway = 0.05 * (t * 0.11 + o * 1.1).sin();
            let line = |x: f32| 0.95 - 0.62 * x.max(0.0).powf(1.5 + 0.25 * o) + (0.12 + sway) * (x * 3.1 + o * 1.5 + t * 0.05).sin() * (1.0 - x * 0.3) - o * 0.17;
            // One light to a trail, each at its own pace, off the screen
            // for a while between runs.
            let runner = fract(t * (0.045 + 0.012 * hash1(n as f32 + 3.0)) + hash1(n as f32 * 5.1)) * 1.9 - 0.4;
            let strength = 0.3 + 0.5 * (1.0 - (o - 0.45).abs());
            (0..COLUMNS)
                .map(|i| {
                    let x = (i as f32 * 2.0 - 100.0) / 600.0;
                    let slope = (line(x + 0.004) - line(x - 0.004)) / 0.008 * 0.75;
                    // Bright at its head, and a tail behind it.
                    let behind = runner - x;
                    let run = if behind < 0.0 { (-(behind / 0.018).powi(2)).exp() } else { (-behind / 0.22).exp() };
                    [line(x), 1.0 / (1.0 + slope * slope).sqrt(), strength * smoothstep(-0.12, 0.3, x) * (0.42 + 1.5 * run)]
                })
                .collect()
        })
        .collect();
    Arc::new(Frame { trails })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let f = s.prepared::<Frame>();
    let (x, y) = ((p.x - 100.0) / 600.0, p.y / 450.0);
    let i = clamp(p.x / 2.0, 0.0, COLUMNS as f32 - 2.0);
    let (i, part) = (i as usize, fract(i));
    let mut col = s.pal(3.0) * (0.02 + 0.2 * smoothstep(1.1, 0.1, v2(x - 0.1, y - 1.05).length()));
    let mut spark = s3(0.0);
    let quiet = 1.0 - 0.5 * smoothstep(0.42, 0.72, x);
    for (n, trail) in f.trails.iter().enumerate() {
        let (a, b) = (trail[i], trail[i + 1]);
        let at = |k: usize| a[k] + (b[k] - a[k]) * part;
        let d = (y - at(0)).abs() * at(1);
        if d > 0.07 {
            continue;
        }
        let o = n as f32 / (TRAILS - 1) as f32;
        let ink = if n % 3 == 0 { s.pal(1.0).mix(s.pal(0.0), clamp(x, 0.0, 1.0)) } else { s.pal(4.0).mix(s.pal(2.0), clamp(x * 1.2 - 0.1 + 0.2 * o, 0.0, 1.0)) };
        let light = at(2) * quiet;
        let core = (-(d / 0.0034) * (d / 0.0034)).fexp();
        col += ink * (light * (0.20 * core + 0.05 * (-d / 0.016).fexp()));
        spark = spark + ink * (light * 0.10 * core);
    }
    (col, spark)
}
