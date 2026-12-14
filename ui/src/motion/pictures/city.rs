// SPDX-License-Identifier: AGPL-3.0-only

//! A city at night through a lens left out of focus: its lights as discs,
//! drifting the way traffic does, nearer ones larger and passing quicker.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H};

use std::sync::Arc;

/// One light at one moment: where it stands in its layer's field, one over
/// its radius, and its color already scaled by how bright it is now. A
/// light that cannot show (off the street, or not lit) has no color.
#[derive(Clone, Copy)]
struct Light {
    at: V2,
    inv_r: f32,
    r2: f32,
    col: V3,
    on: bool,
}

fn light(s: &Stage, cell: V2, size: f32, seed: f32, t: f32, pan: V2) -> Light {
    let h = hash22(cell + seed + s.seed);
    let k = hash22(cell + seed + 31.0);
    let at = cell + 0.5 + (k - 0.5) * 0.7;
    // The street is where the light stands on the screen, not in the
    // field the wheel has moved: however far that has gone, the
    // lights stay in the band.
    let y = (at.y * size - pan.y) / H;
    let street = smoothstep(0.1, 0.4, y) * smoothstep(1.02, 0.7, y);
    let r = 0.2 + 0.26 * h.y;
    let lit = smoothstep(0.0, 0.05, 0.32 + 0.26 * s.page[3] - h.x);
    let amount = street * lit;
    if amount == 0.0 {
        return Light { at, inv_r: 0.0, r2: 0.0, col: V3::default(), on: false };
    }
    let breath = 0.55 + 0.45 * (t * (0.18 + 0.5 * k.x) + 30.0 * h.x).fsin();
    let hue = if k.y < 0.34 {
        s.c[2]
    } else if k.y < 0.6 {
        s.c[3]
    } else if k.y < 0.84 {
        s.c[4]
    } else {
        s.c[5]
    };
    Light { at, inv_r: 1.0 / r, r2: r * r, col: hue * (breath * amount), on: true }
}

/// One layer of lights, worked out once a frame over the cells the screen
/// can reach.
struct Layer {
    size: f32,
    seed: f32,
    pace: f32,
    pan: V2,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    lights: Vec<Light>,
}

impl Layer {
    fn new(s: &Stage, size: f32, seed: f32, pace: f32) -> Layer {
        let t = s.time;
        let pan = s.pan * (pace.abs() / 14.0).min(1.0);
        let lo = (v2(100.0 + t * pace, 0.0) + pan) / size;
        let hi = (v2(700.0 + t * pace, 450.0) + pan) / size;
        let (x0, y0) = (lo.x.floor() - 2.0, lo.y.floor() - 2.0);
        let (w, h) = ((hi.x.floor() + 3.0 - x0) as usize, (hi.y.floor() + 3.0 - y0) as usize);
        let mut lights = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                lights.push(light(s, v2(x0 + i as f32, y0 + j as f32), size, seed, t, pan));
            }
        }
        Layer { size, seed, pace, pan, x0, y0, w, h, lights }
    }

    fn at(&self, s: &Stage, cell: V2) -> Light {
        let (i, j) = (cell.x - self.x0, cell.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.lights[j as usize * self.w + i as usize]
        } else {
            light(s, cell, self.size, self.seed, s.time, self.pan)
        }
    }

    fn discs(&self, s: &Stage, p: V2) -> V3 {
        let g = (v2(p.x + s.time * self.pace, p.y) + self.pan) / self.size;
        let mut sum = V3::default();
        let base = g.floor();
        for j in -1..=1 {
            for i in -1..=1 {
                let l = self.at(s, base + v2(i as f32, j as f32));
                if !l.on {
                    continue;
                }
                let e = g - l.at;
                let dd = e.dot(e);
                // Past its rim a light adds nothing.
                if dd >= l.r2 {
                    continue;
                }
                let d = dd.sqrt() * l.inv_r;
                // A disc of light with its rim a little the brighter, as a lens
                // draws one.
                let disc = smoothstep(1.0, 0.9, d) * (0.62 + 0.38 * smoothstep(0.45, 0.98, d));
                sum += l.col * disc;
            }
        }
        sum
    }
}

struct Frame {
    layers: [Layer; 3],
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Every light of the three layers the screen can show, with its place,
/// size, color and brightness for this frame, so a point only measures
/// how far it is from each.
pub fn prepare(s: &Stage) -> Prep {
    Arc::new(Frame { layers: [Layer::new(s, 210.0, 3.0, 5.0), Layer::new(s, 130.0, 17.0, -9.0), Layer::new(s, 78.0, 29.0, 14.0)] })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let spark = V3::default();
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.2, 1.0, p.y / H));
    col += frame.layers[0].discs(s, p) * 0.13;
    col += frame.layers[1].discs(s, p) * 0.16;
    col += frame.layers[2].discs(s, p) * 0.2;
    (col, spark)
}
