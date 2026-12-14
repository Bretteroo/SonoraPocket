// SPDX-License-Identifier: AGPL-3.0-only

//! The cover as a window of stained glass: each pane the color of the cover
//! behind it, leaded to its neighbors, the old glass swimming a little as
//! it is looked through, the day's light going across from outside in broad
//! bands, and a pane catching the sun by itself now and then.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::{Prep, PrepareFn};

use std::sync::Arc;

/// One pane at one moment: its place in the grid, where its middle has
/// wandered, and what it shows (the cover behind it, already richer, and
/// its thickness and the sun it catches, as one factor).
#[derive(Clone, Copy)]
struct Pane {
    h: V2,
    walk: V2,
    col: V3,
    pane: f32,
    catch: f32,
}

fn pane(s: &Stage, cell: V2, day: V2, t: f32) -> Pane {
    let h = hash22(cell + day);
    // Each pane's middle wanders a little, so the leading between
    // them bends and settles.
    let walk = v2(noise(v2(t * 0.4 + 23.0 * h.x, 11.0 * h.y)), noise(v2(17.0 * h.x, t * 0.4 + 31.0 * h.y))) - 0.5;
    let site = cell + 0.14 + 0.72 * h;
    let mut c = s.sleeve_at((site * 54.0 - v2(400.0, 225.0)) / 800.0 + 0.5);
    c = s3(luma(c)).mix(c, 1.35).maxs(0.0);
    let pane = h.x;
    // A pane catches the light by itself now and then.
    let catch = 0.5 + 0.5 * (t * (0.9 + 1.4 * pane) + TAU * pane).fsin();
    let catch2 = catch * catch;
    let catch4 = catch2 * catch2;
    Pane { h, walk, col: c, pane, catch: 1.0 + 0.6 * (catch4 * catch4) }
}

/// The panes over all the screen can reach this frame, worked out once:
/// their hashes, wandering, colors from the cover and catching of the sun.
struct Frame {
    day: V2,
    own2: V2,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    panes: Vec<Pane>,
}

impl Frame {
    fn at(&self, s: &Stage, cell: V2) -> Pane {
        let (i, j) = (cell.x - self.x0, cell.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.panes[j as usize * self.w + i as usize]
        } else {
            pane(s, cell, self.day, s.time)
        }
    }
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let day = s.own(1.0).floor();
    // The sway moves a point at most 7 across, the page slides it by its
    // pan, and each point looks one pane further on every side.
    let lo = (v2(100.0, 0.0) + 0.3 * s.pan - 8.0) / 54.0;
    let hi = (v2(700.0, 450.0) + 0.3 * s.pan + 8.0) / 54.0;
    let (x0, y0) = (lo.x.floor() - 1.0, lo.y.floor() - 1.0);
    let (w, h) = ((hi.x.floor() + 2.0 - x0) as usize, (hi.y.floor() + 2.0 - y0) as usize);
    let mut panes = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            panes.push(pane(s, v2(x0 + i as f32, y0 + j as f32), day, t));
        }
    }
    Arc::new(Frame { day, own2: s.own(2.0), x0, y0, w, h, panes })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    // Old glass is uneven: what is seen through it sways a little.
    let sway = v2(noise(p * 0.006 + v2(t * 0.18, 0.0)), noise(p * 0.006 + v2(0.0, t * 0.15) + 7.0)) - 0.5;
    let q = (p + 0.3 * s.pan + 14.0 * sway) / 54.0;
    let g = q.floor();
    let f = q.fract();
    let frame = s.prepared::<Frame>();
    let mut d1: f32 = 9.0;
    let mut d2: f32 = 9.0;
    let mut best = Pane { h: V2::default(), walk: V2::default(), col: V3::default(), pane: 0.0, catch: 1.0 };
    for j in -1..=1 {
        for i in -1..=1 {
            let o = v2(i as f32, j as f32);
            let cell = frame.at(s, g + o);
            let at = o + 0.14 + 0.72 * cell.h + 0.3 * cell.walk;
            let d = (at - f).length();
            if d < d1 {
                d2 = d1;
                d1 = d;
                best = cell;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    let pane = best.pane;
    let mut c = best.col;
    let mut sun = 0.3 + 1.1 * fbm3(p * 0.0042 + v2(t * 0.16, -t * 0.1) + frame.own2);
    // A broad band of sunlight goes across the window on a slant, one every
    // few seconds. It is laid on as a glow past the picture's bound of
    // lightness (spark), which would otherwise flatten it wherever the panes
    // are already near that bound; kept faint so the words over it still
    // read.
    let beam = fract((p.x * 0.8 + p.y * 0.6) / 900.0 - t * 0.09);
    let shaft = smoothstep(0.0, 0.16, beam) * smoothstep(0.38, 0.16, beam);
    // A pane catches the light by itself now and then (worked out in prepare).
    sun *= best.catch;
    // Each pane its own thickness, and thicker toward its middle; the lead
    // between them is dark.
    let in1 = d2 - d1;
    c *= (0.8 + 0.4 * pane) * sun * (0.86 + 0.14 * smoothstep(0.0, 0.5, in1)) * (1.0 + 0.5 * s.mv[3]);
    let glass = smoothstep(0.035, 0.1, in1);
    let spark = 0.06 * shaft * glass * (0.35 + 0.65 * c / c.x.max(c.y.max(c.z)).max(0.001));
    (s.c[0] + c * glass, spark)
}
