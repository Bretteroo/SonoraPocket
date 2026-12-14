// SPDX-License-Identifier: AGPL-3.0-only

//! Stars at speed, seen through a ship's side window: a few still ones far
//! off, and near ones going by from right to left, each drawn into a line
//! and spread a little into its colors as a prism would spread it, white at
//! its head.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::{Prep, PrepareFn};

use std::sync::Arc;

// The background's noise, read from the same table deep-field uses.
use super::field::{fbm_within, lattice};

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// One row of near stars at one moment: whether it holds a star and how
/// bright, where across the row it runs, its head, its tail, its height,
/// and its place among the colors.
#[derive(Clone, Copy, Default)]
struct Lane {
    amp: f32,
    mid: f32,
    head: f32,
    tail: f32,
    wide: f32,
    hx: f32,
}

fn lane(s: &Stage, k: f32, seed: f32, t: f32, speed: f32) -> Lane {
    let h = hash22(v2(k, seed + s.seed));
    // The nearer a star, the faster it goes by, the longer its line, and the
    // wider.
    let near = 0.35 + 0.65 * h.x;
    let tail = 46.0 + 150.0 * near * near;
    let span = 800.0 + tail + 240.0 * h.y;
    let head = span * (1.0 - fract(h.y * 7.0 + t * speed * near)) - tail;
    // Each line has a height of its own, from thin up to the tallest a star
    // at its distance has.
    let wide = (0.4 + 0.5 * near) * (0.4 + 0.6 * hash2(v2(k, seed + 23.0 + s.seed)));
    Lane { amp: step(0.4, hash2(v2(k, seed + 9.0))) * (0.35 + 0.65 * near), mid: 0.2 + 0.6 * h.x, head, tail, wide, hx: h.x }
}

/// The rows of one depth of near stars over all the screen can reach,
/// worked out once a frame.
struct Lanes {
    lane: f32,
    seed: f32,
    speed: f32,
    k0: f32,
    rows: Vec<Lane>,
}

impl Lanes {
    fn new(s: &Stage, lane_h: f32, seed: f32, t: f32, speed: f32) -> Lanes {
        let off = s.pan.y * 0.3;
        let k0 = ((off - 2.0) / lane_h).floor();
        let k1 = ((450.0 + off + 2.0) / lane_h).floor();
        let rows = (0..=((k1 - k0) as usize)).map(|i| lane(s, k0 + i as f32, seed, t, speed)).collect();
        Lanes { lane: lane_h, seed, speed, k0, rows }
    }

    fn at(&self, s: &Stage, k: f32) -> Lane {
        let i = k - self.k0;
        if i >= 0.0 && (i as usize) < self.rows.len() {
            self.rows[i as usize]
        } else {
            lane(s, k, self.seed, s.time, self.speed)
        }
    }
}

fn passing(s: &Stage, p: V2, lanes: &Lanes) -> V3 {
    let row = p.y / lanes.lane;
    let k = row.floor();
    let l = lanes.at(s, k);
    if l.amp == 0.0 {
        return V3::default();
    }
    let back = (p.x - l.head) / l.tail;
    // Only the length of the line gives light.
    if !(0.0..1.0).contains(&back) {
        return V3::default();
    }
    let body = step(0.0, back) * smoothstep(1.0, 0.0, back);
    let across = (fract(row) - l.mid) * lanes.lane;
    let spread = across * across / (l.wide * l.wide);
    // Past this the line's light is less than a hundred thousandth.
    if spread > 12.0 {
        return V3::default();
    }
    let line = (-spread).fexp();
    let hue = 0.5 + 0.5 * (TAU * (0.85 * back + l.hx + v3(0.0, 0.33, 0.67))).fcos();
    let lit = s3(1.0).mix(s3(1.0).mix(hue, 0.7), smoothstep(0.0, 0.22, back));
    lit * (l.amp * body * line)
}

/// One cell of far stars: where its star is and how bright it is now, or
/// nothing where the cell has none.
#[derive(Clone, Copy, Default)]
struct Far {
    lit: f32,
    at: V2,
}

fn far_cell(s: &Stage, cell: V2, seed: f32) -> Far {
    let h = hash22(cell + seed + s.seed);
    if step(0.955, h.x) == 0.0 {
        return Far::default();
    }
    // About one star in three twinkles, each at a pace and a moment of its
    // own.
    let pick = hash2(cell + seed + 31.0 + s.seed);
    let twinkle = mix(1.0, 0.35 + 0.65 * (0.5 + 0.5 * (s.time * (1.6 + 3.4 * h.y) + TAU * pick * 9.0).fsin()), step(0.66, pick));
    Far { lit: (0.25 + 0.75 * h.y * h.y) * twinkle, at: 0.25 + 0.5 * hash22(cell + seed + 19.0) }
}

/// The cells of one depth of far stars over all the screen can reach, worked
/// out once a frame.
struct Field {
    size: f32,
    seed: f32,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    cells: Vec<Far>,
}

impl Field {
    fn new(s: &Stage, size: f32, seed: f32, shift: V2) -> Field {
        let lo = (v2(100.0, 0.0) + shift - 2.0) / size;
        let hi = (v2(700.0, 450.0) + shift + 2.0) / size;
        let (x0, y0) = (lo.x.floor(), lo.y.floor());
        let (w, h) = ((hi.x.floor() - x0) as usize + 1, (hi.y.floor() - y0) as usize + 1);
        let mut cells = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                cells.push(far_cell(s, v2(x0 + i as f32, y0 + j as f32), seed));
            }
        }
        Field { size, seed, x0, y0, w, h, cells }
    }

    fn at(&self, s: &Stage, cell: V2) -> Far {
        let (i, j) = (cell.x - self.x0, cell.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.cells[j as usize * self.w + i as usize]
        } else {
            far_cell(s, cell, self.seed)
        }
    }
}

fn far(s: &Stage, p: V2, field: &Field) -> f32 {
    let g = p / field.size;
    let cell = g.floor();
    let star = field.at(s, cell);
    if star.lit == 0.0 {
        return 0.0;
    }
    let d = g.fract().distance(star.at) * field.size;
    star.lit * smoothstep(1.0, 0.2, d)
}

struct Frame {
    own: V2,
    far: [Field; 2],
    near: [Lanes; 2],
}

/// The stars' rows and cells, with their hashes, motion and twinkle,
/// worked out once a frame for every point to read.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let _ = lattice();
    Arc::new(Frame {
        own: s.own(1.0),
        far: [Field::new(s, 11.0, 0.0, s.pan * 0.1 + v2(7.0 * t, 0.0)), Field::new(s, 23.0, 40.0, s.pan * 0.2 + v2(12.0 * t, 0.0))],
        near: [Lanes::new(s, 13.0, 0.0, t, 0.9), Lanes::new(s, 29.0, 50.0, t, 1.4)],
    })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let frame = s.prepared::<Frame>();
    let c = p - v2(400.0, 225.0) + s.pan * 0.3;
    let mut col = s.c[0] + s.c[1] * (0.35 * smoothstep(0.3, 1.0, fbm_within(lattice(), c * 0.003 + frame.own, 3, 0.3, 1.0)));
    if s.art[3] != 0.0 {
        col += (s.c[1] + s.c[2]) * (0.2 * s.art[3] * (-s.cover_edge(p, 0.0).max(0.0) / 46.0).fexp());
    }
    let lit = 1.0 + 0.6 * s.mv[3];
    // The far stars drift left, slowly, the nearer of the two depths a
    // little the faster.
    let mut spark = s3(0.3 * far(s, p + s.pan * 0.1 + v2(7.0 * t, 0.0), &frame.far[0]) + 0.5 * far(s, p + s.pan * 0.2 + v2(12.0 * t, 0.0), &frame.far[1]));
    let q = p + s.pan * 0.3;
    spark += passing(s, q, &frame.near[0]) * (0.48 * lit);
    spark += passing(s, q, &frame.near[1]) * (0.62 * lit);
    (col, spark)
}
