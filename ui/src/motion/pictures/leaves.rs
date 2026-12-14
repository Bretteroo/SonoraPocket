// SPDX-License-Identifier: AGPL-3.0-only

//! Leaves coming down on a still autumn day past a pale wall: each turning
//! as it falls, now flat to us, now edge-on, rocking from side to side the
//! way a leaf does, with its shadow on the wall.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

// A leaf: two arcs meeting in a point at each end, l long, centered at the origin.
fn leaf(p: V2, l: f32) -> f32 {
    let p = p.abs() / l;
    let b: f32 = 0.48;
    let r: f32 = 0.55;
    let d = (r * r - b * b).sqrt();
    (if (p.y - b) * d > p.x * b { (p - v2(0.0, b)).length() } else { (p + v2(d, 0.0)).length() - r }) * l
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let spark = V3::default();
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 1.0, (p.y + 0.3 * p.x) / 600.0)) * (0.985 + 0.03 * noise(p * 0.6));
    for i in 0..16 {
        let f = i as f32;
        let h = hash22(v2(f, 5.0 + s.seed));
        let near = h.x;
        let l = 24.0 + 30.0 * near;
        let fall = 10.0 + 16.0 * near;
        let span = H + 2.0 * l + 120.0;
        let y = modf(t * fall + h.y * span, span) - l - 60.0;
        // It rocks from side to side as it comes down, and drifts a little with what air there is.
        let rock = (t * (0.5 + 0.4 * h.y) + TAU * h.x).sin();
        let x = modf(h.y * 811.0 + f * 157.0, W + 80.0) - 40.0 + 34.0 * rock + 12.0 * (t * 0.07 + f).sin() + (0.2 + 0.5 * near) * s.pan.x;
        let spin = 0.9 * rock + t * (h.x - 0.5) * 0.5 + TAU * h.y;
        // Turning over as it falls: seen edge-on it is thin, then flat to us again.
        let flat_ = 0.25 + 0.75 * (t * (0.3 + 0.5 * h.x) + f).cos().abs();
        let at = v2(x, y);
        let mut q = turn(p - at, -spin);
        q.x /= flat_;
        let mut qs = turn(p - at - v2(6.0, 10.0) * (0.6 + near), -spin);
        qs.x /= flat_;
        // The leaf, and its stalk from the end it grew by.
        let lq = leaf(q, l);
        let d = lq.min((q.x.abs() - 1.1 / flat_).max((q.y - 0.62 * l).abs() - 0.16 * l)) * flat_;
        col = col.mix(s.c[5], 0.12 * smoothstep(5.0, -4.0, leaf(qs, l) * flat_));
        let mut paint = s.pal(2.0 + (3.0 * hash1(f * 7.3 + s.seed)).floor());
        // Paler toward its edge and its tip, darker along the vein, and darker turned away.
        paint = paint.mix(s.c[5], 0.18 * smoothstep(1.0, 0.0, q.x.abs()) * step(q.y.abs(), 0.9 * l) + 0.12 * (1.0 - flat_));
        paint = paint.mix(s.c[1], 0.1 * smoothstep(-5.0, 0.0, lq));
        col = col.mix(paint, smoothstep(0.7, -0.7, d));
    }
    (col, spark)
}
