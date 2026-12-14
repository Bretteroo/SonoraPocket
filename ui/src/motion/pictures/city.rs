// SPDX-License-Identifier: AGPL-3.0-only

//! A city at night through a lens left out of focus: its lights as discs,
//! drifting the way traffic does, nearer ones larger and passing quicker.

use crate::motion::glsl::*;
use crate::motion::{Stage, H};

fn discs(s: &Stage, p: V2, size: f32, seed: f32, t: f32, pace: f32) -> V3 {
    let pan = s.pan * (pace.abs() / 14.0).min(1.0);
    let g = (v2(p.x + t * pace, p.y) + pan) / size;
    let mut sum = V3::default();
    let base = g.floor();
    for j in -1..=1 {
        for i in -1..=1 {
            let cell = base + v2(i as f32, j as f32);
            let h = hash22(cell + seed + s.seed);
            let k = hash22(cell + seed + 31.0);
            let at = cell + 0.5 + (k - 0.5) * 0.7;
            // The street is where the light stands on the screen, not in the
            // field the wheel has moved: however far that has gone, the
            // lights stay in the band.
            let y = (at.y * size - pan.y) / H;
            let street = smoothstep(0.1, 0.4, y) * smoothstep(1.02, 0.7, y);
            let r = 0.2 + 0.26 * h.y;
            let d = g.distance(at) / r;
            // A disc of light with its rim a little the brighter, as a lens
            // draws one.
            let disc = smoothstep(1.0, 0.9, d) * (0.62 + 0.38 * smoothstep(0.45, 0.98, d));
            let breath = 0.55 + 0.45 * (t * (0.18 + 0.5 * k.x) + 30.0 * h.x).sin();
            let hue = if k.y < 0.34 {
                s.c[2]
            } else if k.y < 0.6 {
                s.c[3]
            } else if k.y < 0.84 {
                s.c[4]
            } else {
                s.c[5]
            };
            sum += hue * (disc * breath * street * smoothstep(0.0, 0.05, 0.32 + 0.26 * s.page[3] - h.x));
        }
    }
    sum
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let spark = V3::default();
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.2, 1.0, p.y / H));
    col += discs(s, p, 210.0, 3.0, t, 5.0) * 0.13;
    col += discs(s, p, 130.0, 17.0, t, -9.0) * 0.16;
    col += discs(s, p, 78.0, 29.0, t, 14.0) * 0.2;
    (col, spark)
}
