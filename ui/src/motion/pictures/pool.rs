// SPDX-License-Identifier: AGPL-3.0-only

//! Deep water in the sun: the net of cyan light the ripples throw down on
//! the floor of a deep blue pool, moving and drifting as they do. Each color
//! of the light comes to its focus at a little another depth, so the
//! brightest lines carry a fringe of color.

use crate::motion::glsl::*;
use crate::motion::Stage;

// The net of light on the floor: the edges between rounded cells whose middles wander, as the bright
// lines where the ripples bring the sun to a focus join and part. How far a point is from the
// nearest such edge.
fn pool_net(q: V2, t: f32) -> f32 {
    let g = q.floor();
    let f = q.fract();
    let mut d1 = 9.0;
    let mut d2 = 9.0;
    for j in -1..=1 {
        for i in -1..=1 {
            let o = v2(i as f32, j as f32);
            let h = hash22(g + o);
            let c = o + 0.5 + (t * (0.45 + 0.4 * h) + TAU * h).sin() * 0.4;
            // Each cell a size of its own, which bends the edges between cells into curves.
            let d = (c - f).length() - 0.12 * (0.5 + 0.5 * (t * 0.4 + TAU * h.y).sin());
            if d < d1 {
                d2 = d1;
                d1 = d;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    d2 - d1
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    // The whole of it at half the clock's pace: water this deep moves slowly.
    let t = s.time * 0.5;
    let mut slope = V2::default();
    let mut xx = 0.0;
    let mut yy = 0.0;
    let mut xy = 0.0;
    // Nine trains of ripples, each a wave of its own length and heading. Where the water's
    // surface curves, it gathers the light under it or spreads it, as a lens would.
    let at = p + s.pan * 0.5;
    for i in 0..9 {
        let f = i as f32;
        let ang = 2.4 * f + 0.5 * (f * 3.7).sin();
        let way = v2(ang.cos(), ang.sin());
        let len = 0.036 + 0.042 * hash1(f + 3.0);
        let th = len * way.dot(at) + t * (0.17 + 0.15 * hash1(f + 8.0)) + 1.7 * f;
        let bend = 0.4 * th.sin();
        slope += way * (0.4 * th.cos()) / len;
        xx -= bend * way.x * way.x;
        yy -= bend * way.y * way.y;
        xy -= bend * way.x * way.y;
    }
    // The program sums these curvatures and never reads them.
    let _ = (xx, yy, xy);
    let bent = at + slope * 0.6;
    let tile = ((bent + 28.0).modf(56.0) - 28.0).abs();
    let grout = smoothstep(2.2, 0.6, tile.x.min(tile.y));
    // The net: cells wider than they are tall (the waves come mostly one way), drifting with
    // them and bent by the ripples, with a fainter second net a little apart from the first, so
    // that lines run double here and there. Each color of the light lands a hair apart from the
    // others where the water slopes (the fringe); the lines are thin and crisp, with a little glow,
    // and fade away along some of their length.
    let mut q = (at + slope * 0.5) / v2(96.0, 62.0) + v2(t * 0.05, t * 0.012);
    q += (v2(noise(q * 0.8 + v2(t * 0.1, 3.1)), noise(q * 0.8 + v2(7.7, t * 0.09))) - 0.5) * 0.22;
    let split = slope * 0.0006;
    let edge = v3(pool_net(q - split, t), pool_net(q, t), pool_net(q + split, t));
    let e2 = pool_net(q + v2(0.11, 0.07), t * 1.1 + 4.0);
    let lit = 0.3 + 0.7 * smoothstep(0.15, 0.7, noise(at * 0.006 + v2(-t * 0.12, t * 0.1)));
    let lit2 = smoothstep(0.45, 0.85, noise(at * 0.007 + v2(t * 0.1, 9.0)));
    let sharp = (-(edge * edge) / 0.0011).exp() * lit + 0.6 * lit2 * (-e2 * e2 / 0.0008).exp();
    let soft = (-edge / 0.06).exp() * lit;
    // The floor: deeper toward the far side, the tiles faint under so much water.
    let mut col = s.c[0].mix(s.c[2], smoothstep(-0.2, 1.1, (p.x * 0.6 + p.y) / 720.0));
    col = col.mix(s.c[3], 0.1 * grout);
    // Each cell a little darker toward its middle.
    col *= 0.8 + 0.3 * (-edge.y / 0.2).exp();
    col += s.c[1] * soft * 0.1;
    // The bright lines go past the picture's bound (spark), as sunlight would.
    let spark = s.c[1] * (sharp * 0.4 + soft * 0.06);
    (col, spark)
}
