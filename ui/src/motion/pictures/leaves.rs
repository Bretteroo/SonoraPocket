// SPDX-License-Identifier: AGPL-3.0-only

//! Leaves coming down on a still autumn day past a pale wall: each turning
//! as it falls, now flat to us, now edge-on, rocking from side to side the
//! way a leaf does, with its shadow on the wall.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H, W};

use std::sync::Arc;

/// One leaf as it is this frame.
struct Leaf {
    l: f32,
    at: V2,
    // Where its shadow is.
    shade: V2,
    // The sine and cosine of the turn that takes a point into the leaf's own frame.
    sin: f32,
    cos: f32,
    flat_: f32,
    paint: V3,
    // A box around the leaf, and one around its shadow, outside which neither changes the point.
    lo: V2,
    hi: V2,
    shade_lo: V2,
    shade_hi: V2,
}

/// The leaves, in the order they are drawn.
struct Frame {
    leaves: Vec<Leaf>,
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where each leaf is, how it is turned and colored, and how far it reaches:
/// the same at every point of a frame.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // The leaf's half width and the reach of its stalk, as parts of its length.
    let b: f32 = 0.48;
    let r: f32 = 0.55;
    let half = r - (r * r - b * b).sqrt();
    let leaves = (0..16)
        .map(|i| {
            let f = i as f32;
            let h = hash22(v2(f, 5.0 + s.seed));
            let near = h.x;
            let l = 24.0 + 30.0 * near;
            let fall = 10.0 + 16.0 * near;
            let span = H + 2.0 * l + 120.0;
            let y = modf(t * fall + h.y * span, span) - l - 60.0;
            // It rocks from side to side as it comes down, and drifts a little with what air there is.
            let rock = (t * (0.5 + 0.4 * h.y) + TAU * h.x).fsin();
            let x = modf(h.y * 811.0 + f * 157.0, W + 80.0) - 40.0 + 34.0 * rock + 12.0 * (t * 0.07 + f).fsin() + (0.2 + 0.5 * near) * s.pan.x;
            let spin = 0.9 * rock + t * (h.x - 0.5) * 0.5 + TAU * h.y;
            // Turning over as it falls: seen edge-on it is thin, then flat to us again.
            let flat_ = 0.25 + 0.75 * (t * (0.3 + 0.5 * h.x) + f).fcos().abs();
            let at = v2(x, y);
            let shade = at + v2(6.0, 10.0) * (0.6 + near);
            let (sin, cos) = (-spin).fsin_cos();
            let paint = s.pal(2.0 + (3.0 * hash1(f * 7.3 + s.seed)).floor());
            // The leaf is drawn where its distance is under 0.7 / flat in its own frame, and
            // shades where the leaf alone is under 5 / flat; a box round each, a little wide.
            let reach = v2(half * l * flat_ + 0.7, 0.78 * l + 0.7 / flat_).length() + 2.0;
            let shade_reach = v2(half * l * flat_ + 5.0, b * l + 5.0 / flat_).length() + 2.0;
            Leaf { l, at, shade, sin, cos, flat_, paint, lo: at - reach, hi: at + reach, shade_lo: shade - shade_reach, shade_hi: shade + shade_reach }
        })
        .collect();
    Arc::new(Frame { leaves })
}

// A leaf: two arcs meeting in a point at each end, l long, centered at the origin.
fn leaf(p: V2, l: f32) -> f32 {
    let p = p.abs() / l;
    let b: f32 = 0.48;
    let r: f32 = 0.55;
    let d = (r * r - b * b).sqrt();
    (if (p.y - b) * d > p.x * b { (p - v2(0.0, b)).length() } else { (p + v2(d, 0.0)).length() - r }) * l
}

fn inside(p: V2, lo: V2, hi: V2) -> bool {
    p.x > lo.x && p.y > lo.y && p.x < hi.x && p.y < hi.y
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let spark = V3::default();
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 1.0, (p.y + 0.3 * p.x) / 600.0)) * (0.985 + 0.03 * noise(p * 0.6));
    for lf in &frame.leaves {
        let near_leaf = inside(p, lf.lo, lf.hi);
        if !near_leaf && !inside(p, lf.shade_lo, lf.shade_hi) {
            continue;
        }
        let (l, flat_) = (lf.l, lf.flat_);
        let rot = |v: V2| v2(lf.cos * v.x - lf.sin * v.y, lf.sin * v.x + lf.cos * v.y);
        let mut qs = rot(p - lf.shade);
        qs.x /= flat_;
        col = col.mix(s.c[5], 0.12 * smoothstep(5.0, -4.0, leaf(qs, l) * flat_));
        if !near_leaf {
            continue;
        }
        let mut q = rot(p - lf.at);
        q.x /= flat_;
        // The leaf, and its stalk from the end it grew by.
        let lq = leaf(q, l);
        let d = lq.min((q.x.abs() - 1.1 / flat_).max((q.y - 0.62 * l).abs() - 0.16 * l)) * flat_;
        let cover = smoothstep(0.7, -0.7, d);
        if cover <= 0.0 {
            continue;
        }
        // Paler toward its edge and its tip, darker along the vein, and darker turned away.
        let mut paint = lf.paint.mix(s.c[5], 0.18 * smoothstep(1.0, 0.0, q.x.abs()) * step(q.y.abs(), 0.9 * l) + 0.12 * (1.0 - flat_));
        paint = paint.mix(s.c[1], 0.1 * smoothstep(-5.0, 0.0, lq));
        col = col.mix(paint, cover);
    }
    (col, spark)
}
