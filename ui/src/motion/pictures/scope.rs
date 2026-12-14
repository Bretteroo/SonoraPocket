// SPDX-License-Identifier: AGPL-3.0-only

//! The face of an oscilloscope: one beam drawing the figure two notes make
//! together, the figure turning as the notes drift apart, over the lines the
//! tube is ruled with.

use crate::motion::glsl::*;
use crate::motion::{Stage, WY};

// How far a point is from the figure x = 1.22 sin(a s + ph), y = 0.92 sin(b s),
// and how fast the beam is going where it passes nearest. Every place the
// figure crosses the point's own height or its upright is tried, the nearest
// of them kept, and that one then walked along the figure to the point of it
// that is nearest in truth.
fn figure(s: f32, a: f32, b: f32, ph: f32) -> V2 {
    v2(1.22 * (a * s + ph).sin(), 0.92 * (b * s).sin())
}

fn going(s: f32, a: f32, b: f32, ph: f32) -> V2 {
    v2(1.22 * a * (a * s + ph).cos(), 0.92 * b * (b * s).cos())
}

fn trace(q: V2, a: f32, b: f32, ph: f32) -> V2 {
    let mut near = 99.0;
    let mut at = 0.0;
    // A point outside the figure's own box looks from the nearest point of
    // the box.
    let in_box = v2(q.x.clamp(-1.22, 1.22), q.y.clamp(-0.92, 0.92));
    let sy = (in_box.y / 0.92).asin();
    let sx = (in_box.x / 1.22).asin();
    for i in 0..5 {
        let k = i as f32;
        for j in 0..2 {
            let side = j as f32;
            if k < b {
                let s = (mix(sy, 3.14159265 - sy, side) + TAU * k) / b;
                let d = figure(s, a, b, ph).distance(q);
                if d < near {
                    near = d;
                    at = s;
                }
            }
            if k < a {
                let s = (mix(sx, 3.14159265 - sx, side) - ph + TAU * k) / a;
                let d = figure(s, a, b, ph).distance(q);
                if d < near {
                    near = d;
                    at = s;
                }
            }
        }
    }
    for _ in 0..3 {
        let vel = going(at, a, b, ph);
        at -= clamp((figure(at, a, b, ph) - q).dot(vel) / vel.dot(vel).max(0.0001), -0.25, 0.25);
    }
    v2(near.min(figure(at, a, b, ph).distance(q)), going(at, a, b, ph).length())
}

// The two notes of a figure: a fifth apart, a fourth, a sixth, a tenth, or a
// twelfth.
fn notes(which: f32) -> V2 {
    if which < 0.5 {
        v2(3.0, 2.0)
    } else if which < 1.5 {
        v2(4.0, 3.0)
    } else if which < 2.5 {
        v2(5.0, 3.0)
    } else if which < 3.5 {
        v2(5.0, 2.0)
    } else {
        v2(3.0, 1.0)
    }
}

// The beam's light at a point for one figure, and the fine bright line down
// its middle. The beam is brightest where it moves slowest, at the turns of
// the figure.
fn beam_of(q: V2, which: f32, ph: f32, size: f32) -> V2 {
    let n = notes(which);
    let found = trace(q, n.x, n.y, ph);
    let bright = 0.55 + 0.45 * smoothstep(0.75 * n.x, 0.2 * n.x, found.y);
    let px = found.x * size;
    v2(0.34 * (-px * px / 46.0).exp() + 0.12 * (-px / 16.0).exp(), 0.2 * smoothstep(1.8, 0.3, px)) * bright
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let mid = v2(384.0, 243.0);
    let size = 186.0;
    let q = (p - mid) / size;
    let mut col = s.c[0].mix(s.c[1], (-q.dot(q) * 0.7).exp());
    // The tube's ruling: a line on every row of the list, the same across,
    // heavier through the middle.
    let lined = p + s.pan * 0.5;
    let cell = ((lined - v2(mid.x, WY) + 28.0).modf(56.0) - 28.0).abs();
    let rule = smoothstep(1.1, 0.0, cell.x.min(cell.y));
    let axis = smoothstep(1.3, 0.0, (lined.x - mid.x).abs().min((p.y - WY).abs()));
    let tick = ((lined - v2(mid.x, WY) + 5.6).modf(11.2) - 5.6).abs();
    let ticks = smoothstep(1.0, 0.0, tick.x) * smoothstep(5.0, 3.0, (p.y - WY).abs()) + smoothstep(1.0, 0.0, tick.y) * smoothstep(5.0, 3.0, (lined.x - mid.x).abs());
    col += s.c[3] * (0.035 * rule + 0.07 * axis + 0.07 * ticks);
    // The figure goes on turning whatever comes into view. A new song has
    // other notes: the beam leaves the one figure for the next, brighter for
    // a moment as it does.
    let ph = t * 0.085 + TAU * hash1(s.seed + 2.0);
    let over = smoothstep(0.0, 1.0, s.tune[2]);
    let mut lit = beam_of(q, s.tune[0], ph, size) * over;
    if over < 0.999 {
        lit += beam_of(q, s.tune[1], ph, size) * (1.0 - over);
    }
    lit *= 1.0 + 0.6 * s.mv[3];
    col += s.c[2] * lit.x;
    let spark = s.c[2] * lit.y;
    (col, spark)
}
