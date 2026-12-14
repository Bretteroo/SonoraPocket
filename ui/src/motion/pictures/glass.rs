// SPDX-License-Identifier: AGPL-3.0-only

//! The cover as a window of stained glass: each pane the color of the cover
//! behind it, leaded to its neighbors, the old glass swimming a little as
//! it is looked through, the day's light going across from outside in broad
//! bands, and a pane catching the sun by itself now and then.

use crate::motion::glsl::*;
use crate::motion::Stage;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    // Old glass is uneven: what is seen through it sways a little.
    let sway = v2(noise(p * 0.006 + v2(t * 0.18, 0.0)), noise(p * 0.006 + v2(0.0, t * 0.15) + 7.0)) - 0.5;
    let q = (p + 0.3 * s.pan + 14.0 * sway) / 54.0;
    let g = q.floor();
    let f = q.fract();
    let day = s.own(1.0).floor();
    let mut d1: f32 = 9.0;
    let mut d2: f32 = 9.0;
    let mut site = V2::default();
    let mut pane = 0.0;
    for j in -1..=1 {
        for i in -1..=1 {
            let o = v2(i as f32, j as f32);
            let h = hash22(g + o + day);
            // Each pane's middle wanders a little, so the leading between
            // them bends and settles.
            let walk = v2(noise(v2(t * 0.4 + 23.0 * h.x, 11.0 * h.y)), noise(v2(17.0 * h.x, t * 0.4 + 31.0 * h.y))) - 0.5;
            let at = o + 0.14 + 0.72 * h + 0.3 * walk;
            let d = (at - f).length();
            if d < d1 {
                d2 = d1;
                d1 = d;
                site = g + o + 0.14 + 0.72 * h;
                pane = h.x;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    let mut c = s.sleeve_at((site * 54.0 - v2(400.0, 225.0)) / 800.0 + 0.5);
    c = s3(luma(c)).mix(c, 1.35).maxs(0.0);
    let mut sun = 0.3 + 1.1 * fbm3(p * 0.0042 + v2(t * 0.16, -t * 0.1) + s.own(2.0));
    // A broad band of sunlight goes across the window on a slant, one every
    // few seconds. It is laid on as a glow past the picture's bound of
    // lightness (spark), which would otherwise flatten it wherever the panes
    // are already near that bound; kept faint so the words over it still
    // read.
    let beam = fract((p.x * 0.8 + p.y * 0.6) / 900.0 - t * 0.09);
    let shaft = smoothstep(0.0, 0.16, beam) * smoothstep(0.38, 0.16, beam);
    // A pane catches the light by itself now and then.
    let catch = 0.5 + 0.5 * (t * (0.9 + 1.4 * pane) + TAU * pane).sin();
    let catch2 = catch * catch;
    let catch4 = catch2 * catch2;
    sun *= 1.0 + 0.6 * (catch4 * catch4);
    // Each pane its own thickness, and thicker toward its middle; the lead
    // between them is dark.
    let in1 = d2 - d1;
    c *= (0.8 + 0.4 * pane) * sun * (0.86 + 0.14 * smoothstep(0.0, 0.5, in1)) * (1.0 + 0.5 * s.mv[3]);
    let glass = smoothstep(0.035, 0.1, in1);
    let spark = 0.06 * shaft * glass * (0.35 + 0.65 * c / c.x.max(c.y.max(c.z)).max(0.001));
    (s.c[0] + c * glass, spark)
}
