// SPDX-License-Identifier: AGPL-3.0-only

//! A mobile of cut paper turning in what air there is, in the colors of
//! what plays: a disc, a ring, a half-moon, and a long arm with a weight at
//! each end, each on its thread and each slowly turning about it, so that
//! it narrows to an edge and opens again, with its shadow on the wall.

use crate::motion::glsl::*;
use crate::motion::{Stage, LX, WY};

fn disc(p: V2, r: f32) -> f32 {
    p.length() - r
}

fn slab(p: V2, ext: V2) -> f32 {
    let d = p.abs() - ext;
    d.maxs(0.0).length() + d.x.max(d.y).min(0.0)
}

/// A thread from a to b, fine and dark, with the faintest shadow of it on
/// the wall.
fn seg(p: V2, a: V2, b: V2) -> f32 {
    let pa = p - a;
    let ba = b - a;
    (pa - ba * clamp(pa.dot(ba) / ba.dot(ba), 0.0, 1.0)).length()
}

fn thread(s: &Stage, col: &mut V3, p: V2, a: V2, b: V2) {
    *col = col.mix(s.c[5], 0.07 * smoothstep(1.6, 0.0, seg(p - v2(7.0, 10.0), a, b)));
    *col = col.mix(s.c[5], 0.6 * smoothstep(0.85, 0.15, seg(p, a, b)));
}

/// A piece turned about its thread by an angle: seen from in front it is
/// as wide as its cosine.
fn wide(turned: f32) -> f32 {
    turned.cos().abs().max(0.04)
}

fn seen(d: V2, turned: f32) -> V2 {
    v2(d.x / wide(turned), d.y)
}

/// GLSL's `sign`: nothing for nothing.
fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// A piece and its shadow on the wall: a thin sheet of painted metal. Lit
/// from the front and a little to the left, its face darkens as it turns
/// away from the light, and more toward the side that swings away from the
/// viewer, so it reads as a flat sheet turning and not as one growing
/// narrow; turned toward the light it catches a sheen.
#[allow(clippy::too_many_arguments)]
fn hang(s: &Stage, col: &mut V3, d: f32, shade: f32, mut paint: V3, much: f32, turned: f32, u: f32) {
    let w = wide(turned);
    let sn = turned.sin();
    *col = col.mix(s.c[5], 0.16 * smoothstep(7.0, -5.0, shade * w));
    let lit = (0.86 * turned.cos() - 0.5 * sn).abs();
    let away = clamp(0.5 + 0.5 * u * sign(sn), 0.0, 1.0) * sn.abs();
    paint = paint.mix(s.c[5], 0.5 * (1.0 - lit) + 0.45 * away * away);
    paint = paint.mix(s3(1.0), 0.25 * lit * lit * (1.0 - away));
    paint = paint.mix(s3(1.0), 0.3 * lit * smoothstep(0.3, 0.0, (u + 1.4 * sn).abs()));
    *col = col.mix(paint, (much + 0.15 + 0.25 * sn.abs()).min(1.0) * smoothstep(0.7, -0.7, d * w));
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let mut col = s.c[0] * (0.985 + 0.03 * noise(p * 0.7));
    let lift = v2(7.0, 10.0);
    let was = p;
    // The pieces rise and fall with the place in the list, the whole of
    // their travel between its first row and its last, however long it is,
    // and so never leave the screen.
    let pan = v2(clamp(s.pan.x, -220.0, 220.0), s.pan.y);
    let k1 = TAU * hash22(v2(s.seed, 3.0));
    let k2 = TAU * hash22(v2(s.seed, 8.0));
    // Each piece hangs by a thread from above, tied at its highest point
    // and swinging with it, and turns about the thread at a pace of its own.
    let mut p = was + 0.35 * pan;
    let a = v2(LX + 16.0 * (t * 0.05 + k1.x).sin(), WY + 12.0 * (t * 0.041 + k1.y).cos());
    let ta = t * 0.06 + k1.x;
    thread(s, &mut col, p, v2(a.x - 0.4 * (a.x - LX), -3000.0), a - v2(0.0, 122.0));
    hang(s, &mut col, disc(seen(p - a, ta), 122.0), disc(seen(p - a - lift, ta), 122.0), s.c[1], 0.5, ta, seen(p - a, ta).x / 122.0);
    p = was + 0.65 * pan;
    let b = v2(560.0 + 22.0 * (t * 0.037 + k2.x).sin(), 128.0 + 14.0 * (t * 0.052 + k2.y).sin());
    let tb = -t * 0.045 + k2.y;
    thread(s, &mut col, p, v2(b.x - 0.4 * (b.x - 560.0), -3000.0), b - v2(0.0, 161.0));
    hang(s, &mut col, disc(seen(p - b, tb), 150.0).abs() - 11.0, disc(seen(p - b - lift, tb), 150.0).abs() - 11.0, s.c[2], 0.55, tb, seen(p - b, tb).x / 161.0);
    let c = v2(648.0 + 14.0 * (t * 0.045 + 2.0).sin(), 372.0);
    let tc = t * 0.075 + 1.3;
    thread(s, &mut col, p, v2(c.x - 0.4 * (c.x - 648.0), -3000.0), c - v2(0.0, 88.0));
    let cm = seen(p - c, tc);
    let cs = seen(p - c - lift, tc);
    hang(s, &mut col, disc(cm, 88.0).max(cm.y), disc(cs, 88.0).max(cs.y), s.c[3], 0.5, tc, cm.x / 88.0);
    // The arm, hung by its middle and turning about its thread too, with a
    // weight hung from each end.
    p = was + pan;
    let pivot = v2(352.0, 300.0);
    let tilt = 0.32 * (t * 0.07 + k1.y).sin() + 0.1 * (t * 0.19 + k2.x).sin();
    let tm = t * 0.035 + k2.x;
    let along = v2(tilt.cos() * tm.cos(), tilt.sin());
    let left = pivot - 170.0 * along;
    let right = pivot + 170.0 * along;
    thread(s, &mut col, p, v2(pivot.x, -3000.0), pivot - v2(0.0, 2.2));
    col = col.mix(s.c[5], 0.16 * smoothstep(7.0, -5.0, seg(p - lift, left, right) - 2.2));
    col = col.mix(s.c[5], 0.5 * smoothstep(0.7, -0.7, seg(p, left, right) - 2.2));
    let e = right + v2(4.0 * (t * 0.3).sin(), 24.0 + 44.0);
    let te = t * 0.11 + 0.7;
    thread(s, &mut col, p, right, e - v2(0.0, 24.0));
    hang(s, &mut col, disc(seen(p - e, te), 24.0), disc(seen(p - e - lift, te), 24.0), s.c[4], 0.7, te, seen(p - e, te).x / 24.0);
    // The square hangs by a corner, and so stands as a diamond.
    let g = left + v2(5.0 * (t * 0.26 + 1.0).sin(), 30.0 + 26.0 * 1.4142);
    let tg = -t * 0.09 + 2.1;
    thread(s, &mut col, p, left, g - v2(0.0, 26.0 * 1.4142));
    hang(
        s,
        &mut col,
        slab(turn(seen(p - g, tg), 0.785398), s2(26.0)),
        slab(turn(seen(p - g - lift, tg), 0.785398), s2(26.0)),
        s.c[2],
        0.55,
        tg,
        seen(p - g, tg).x / 36.8,
    );
    (col, spark)
}
