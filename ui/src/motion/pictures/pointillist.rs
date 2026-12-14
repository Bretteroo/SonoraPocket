// SPDX-License-Identifier: AGPL-3.0-only

//! The cover in dabs of paint, as the pointillists laid it: each dab one
//! color, purer than what it stands for, with the paper showing between;
//! each jitters about its own place, as a mote does in water.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::{Prep, PrepareFn};

use std::sync::Arc;

/// One dab at one moment: its place in the grid, where it has wandered,
/// its color and its size.
#[derive(Clone, Copy)]
struct Dab {
    h: V2,
    walk: V2,
    col: V3,
    r: f32,
}

fn dab(s: &Stage, cell: V2, t: f32, drift: V2) -> Dab {
    let h = hash22(cell + 3.0);
    // Each dab wanders about its own place, never far and never the
    // same way twice running.
    let walk = v2(noise(v2(t * 0.85 + 31.0 * h.x, 17.0 * h.y)), noise(v2(13.0 * h.x, t * 0.85 + 29.0 * h.y))) - 0.5;
    let site = cell + 0.2 + h * 0.6;
    let own1 = h;
    let mut c = s.sleeve_ink((site * 11.0 - v2(400.0, 225.0)) / 800.0 + 0.5 + drift);
    c = c.mix(c / c.x.max(c.y).max(c.z).max(0.05), 0.35);
    c = s3(luma(c)).mix(c, 1.4 + 0.6 * (own1.y - 0.5)).maxs(0.0);
    // Each swells and shrinks a little in its own time as well.
    let r = 0.33 + 0.08 * own1.x + 0.04 * (t * (0.9 + 1.2 * own1.y) + TAU * own1.x).fsin();
    Dab { h, walk, col: s3(1.0).mix(c, 0.8), r }
}

/// The dabs over all the screen can reach this frame, worked out once:
/// their hashes, wandering, colors from the cover and sizes.
struct Frame {
    drift: V2,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    dabs: Vec<Dab>,
}

impl Frame {
    fn at(&self, s: &Stage, cell: V2) -> Dab {
        let (i, j) = (cell.x - self.x0, cell.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.dabs[j as usize * self.w + i as usize]
        } else {
            dab(s, cell, s.time, self.drift)
        }
    }
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let drift = v2((t * 0.07).fsin(), (t * 0.06).fcos()) * 0.03;
    let lo = (v2(100.0, 0.0) + s.pan * 0.3) / 11.0;
    let hi = (v2(700.0, 450.0) + s.pan * 0.3) / 11.0;
    let (x0, y0) = (lo.x.floor() - 1.0, lo.y.floor() - 1.0);
    let (w, h) = ((hi.x.floor() + 2.0 - x0) as usize, (hi.y.floor() + 2.0 - y0) as usize);
    let mut dabs = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            dabs.push(dab(s, v2(x0 + i as f32, y0 + j as f32), t, drift));
        }
    }
    Arc::new(Frame { drift, x0, y0, w, h, dabs })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let frame = s.prepared::<Frame>();
    let q = (p + s.pan * 0.3) / 11.0;
    let g = q.floor();
    let f = q.fract();
    let mut d1 = 9.0;
    let mut best = Dab { h: V2::default(), walk: V2::default(), col: s3(1.0), r: 0.0 };
    for j in -1..=1 {
        for i in -1..=1 {
            let o = v2(i as f32, j as f32);
            let cell = frame.at(s, g + o);
            let d = (o + 0.2 + cell.h * 0.6 + cell.walk * 0.36 - f).length();
            if d < d1 {
                d1 = d;
                best = cell;
            }
        }
    }
    // The dab's color and size come from prepare.
    let r = best.r;
    let dab = smoothstep(r + 0.07, r - 0.07, d1);
    (s.c[0] * (0.98 + 0.03 * noise(p * 0.8)) * s3(1.0).mix(best.col, dab), spark)
}

