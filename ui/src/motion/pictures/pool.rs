// SPDX-License-Identifier: AGPL-3.0-only

//! Deep water in the sun: the net of cyan light the ripples throw down on
//! the floor of a deep blue pool, moving and drifting as they do. Each color
//! of the light comes to its focus at a little another depth, so the
//! brightest lines carry a fringe of color.

use crate::motion::glsl::*;
use crate::motion::{to_sonora, Stage};

use std::sync::Arc;

use crate::motion::{Prep, PrepareFn};

/// One cell of the net at one moment: where its middle has wandered to
/// (from its corner) and how much smaller it is drawn.
#[derive(Clone, Copy)]
struct Cell {
    middle: V2,
    less: f32,
}

fn cell(g: V2, t: f32) -> Cell {
    let h = hash22(g);
    Cell { middle: (t * (0.45 + 0.4 * h) + TAU * h).fsin() * 0.4, less: 0.12 * (0.5 + 0.5 * (t * 0.4 + TAU * h.y).fsin()) }
}

/// The cells of a net over the part of it the screen can show this frame.
struct Net {
    t: f32,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    cells: Vec<Cell>,
}

impl Net {
    fn new(t: f32, lo: V2, hi: V2) -> Net {
        let (x0, y0) = (lo.x.floor() - 1.0, lo.y.floor() - 1.0);
        let (w, h) = ((hi.x.floor() + 2.0 - x0) as usize, (hi.y.floor() + 2.0 - y0) as usize);
        let mut cells = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                cells.push(cell(v2(x0 + i as f32, y0 + j as f32), t));
            }
        }
        Net { t, x0, y0, w, h, cells }
    }

    fn at(&self, g: V2) -> Cell {
        let (i, j) = (g.x - self.x0, g.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.cells[j as usize * self.w + i as usize]
        } else {
            cell(g, self.t)
        }
    }
}

/// A train of ripples: its heading, its length, and where it has got to.
struct Wave {
    way: V2,
    len: f32,
    phase: f32,
    /// How far its slope pushes for each unit of its cosine.
    push: V2,
}

/// The grid of points the frame is usually drawn at (half the screen's
/// pixels each way). Each wave's angle is a part that depends on a point's
/// column and a part that depends on its row, so the sine and cosine of
/// each part are worked out once a frame and joined at each point.
fn cols() -> usize {
    crate::screen().0 as usize / 2
}
fn rows() -> usize {
    crate::screen().1 as usize / 2
}
const WAVES: usize = 9;

/// `smoothstep` with fixed edges, multiplying where it would divide (the
/// player's cores divide slowly).
#[inline(always)]
fn ease(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) * (1.0 / (e1 - e0))).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The column or row of the usual grid a coordinate falls on, if it is one.
fn grid_index(v: f32, first: f32, step: f32, per_step: f32, n: usize) -> Option<usize> {
    let i = ((v - first) * per_step + 0.5) as i32;
    if i >= 0 && (i as usize) < n && (v - (first + i as f32 * step)).abs() < 1e-3 {
        Some(i as usize)
    } else {
        None
    }
}

struct Frame {
    t: f32,
    waves: Vec<Wave>,
    net: Net,
    second: Net,
    first: V2,
    step: V2,
    per_step: V2,
    /// For each column, each wave's cosine and less its sine of the
    /// column's part of the angle, times how far the wave pushes across
    /// (`x`) and down (`y`).
    cols_x: Vec<[f32; 2 * WAVES]>,
    cols_y: Vec<[f32; 2 * WAVES]>,
    /// For each row, each wave's cosine and sine of the row's part, with
    /// the wave's phase in it. A wave's push is then the column's numbers
    /// times the row's, summed.
    rows: Vec<[f32; 2 * WAVES]>,
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// What is the same at every point of a frame.
pub fn prepare(s: &Stage) -> Prep {
    // The whole of it at half the clock's pace: water this deep moves slowly.
    let t = s.time * 0.5;
    let waves = (0..WAVES)
        .map(|i| {
            let f = i as f32;
            let ang = 2.4 * f + 0.5 * (f * 3.7).fsin();
            let way = v2(ang.fcos(), ang.fsin());
            let len = 0.036 + 0.042 * hash1(f + 3.0);
            Wave { way, len, phase: t * (0.17 + 0.15 * hash1(f + 8.0)) + 1.7 * f, push: way * 0.4 / len }
        })
        .collect::<Vec<_>>();
    // The nets' cells over all the screen can reach: its points, slid as far
    // as the page goes, moved as far as the ripples' slope can take them.
    let most_slope: f32 = waves.iter().map(|w| 0.4 / w.len).sum::<f32>();
    let reach = s2(most_slope * 0.5 + 40.0) + s.pan.abs() * 0.5;
    let drift = v2(t * 0.05, t * 0.012);
    let lo = (v2(100.0, 0.0) - reach) / v2(96.0, 62.0) + drift - 0.2;
    let hi = (v2(700.0, 450.0) + reach) / v2(96.0, 62.0) + drift + 0.3;
    // The waves' angles down each column and along each row of the usual grid.
    let first = to_sonora(0.5 * crate::screen().0 as f32 / cols() as f32, 0.5 * crate::screen().1 as f32 / rows() as f32);
    let step = to_sonora(1.5 * crate::screen().0 as f32 / cols() as f32, 1.5 * crate::screen().1 as f32 / rows() as f32) - first;
    let half = s.pan * 0.5;
    let col_parts = |i: usize| -> [(f32, f32); WAVES] {
        let x = first.x + i as f32 * step.x + half.x;
        std::array::from_fn(|w| (waves[w].len * waves[w].way.x * x).fsin_cos())
    };
    let push = |i: usize, by: fn(V2) -> f32| -> [f32; 2 * WAVES] {
        let parts = col_parts(i);
        std::array::from_fn(|k| if k < WAVES { by(waves[k].push) * parts[k].1 } else { -by(waves[k - WAVES].push) * parts[k - WAVES].0 })
    };
    let cols_x = (0..cols()).map(|i| push(i, |v| v.x)).collect();
    let cols_y = (0..cols()).map(|i| push(i, |v| v.y)).collect();
    let rows = (0..rows())
        .map(|j| {
            let y = first.y + j as f32 * step.y + half.y;
            let parts: [(f32, f32); WAVES] = std::array::from_fn(|w| (waves[w].len * waves[w].way.y * y + waves[w].phase).fsin_cos());
            std::array::from_fn(|k| if k < WAVES { parts[k].1 } else { parts[k - WAVES].0 })
        })
        .collect();
    Arc::new(Frame { t, waves, net: Net::new(t, lo, hi), second: Net::new(t * 1.1 + 4.0, lo, hi), first, step, per_step: 1.0 / step, cols_x, cols_y, rows })
}

/// The 3 by 3 cells about the cell at g: each one's middle, from g's
/// corner, and how much smaller it is drawn.
fn gather(g: V2, net: &Net) -> [(V2, f32); 9] {
    let mut out = [(V2::default(), 0.0); 9];
    let (i, j) = (g.x - net.x0, g.y - net.y0);
    if i >= 1.0 && j >= 1.0 && (i as usize) + 1 < net.w && (j as usize) + 1 < net.h {
        let base = (j as usize - 1) * net.w + i as usize - 1;
        for b in 0..3 {
            for a in 0..3 {
                let cell = net.cells[base + b * net.w + a];
                out[b * 3 + a] = (v2(a as f32 - 0.5, b as f32 - 0.5) + cell.middle, cell.less);
            }
        }
    } else {
        for b in 0..3 {
            for a in 0..3 {
                let o = v2(a as f32 - 1.0, b as f32 - 1.0);
                let cell = net.at(g + o);
                out[b * 3 + a] = (o + 0.5 + cell.middle, cell.less);
            }
        }
    }
    out
}

/// The nearest distance and the next, updated with one more, without a
/// branch to guess.
#[inline(always)]
fn nearer(d: f32, d1: &mut f32, d2: &mut f32) {
    *d2 = d2.min(d1.max(d));
    *d1 = d1.min(d);
}

/// How far f (within its cell) is from the nearest edge among the cells
/// gathered about it.
fn edge_of(cells: &[(V2, f32); 9], f: V2) -> f32 {
    let mut d1 = 9.0;
    let mut d2 = 9.0;
    for &(c, less) in cells {
        // Each cell a size of its own, which bends the edges between cells into curves.
        nearer((c - f).length() - less, &mut d1, &mut d2);
    }
    d2 - d1
}

/// The same for three points at once, a, b and c, over the same cells.
fn edges_of(cells: &[(V2, f32); 9], a: V2, b: V2, c: V2) -> V3 {
    let (mut a1, mut a2, mut b1, mut b2, mut c1, mut c2) = (9.0, 9.0, 9.0, 9.0, 9.0, 9.0);
    for &(m, less) in cells {
        nearer((m - a).length() - less, &mut a1, &mut a2);
        nearer((m - b).length() - less, &mut b1, &mut b2);
        nearer((m - c).length() - less, &mut c1, &mut c2);
    }
    v3(a2 - a1, b2 - b1, c2 - c1)
}

// The net of light on the floor: the edges between rounded cells whose middles wander, as the bright
// lines where the ripples bring the sun to a focus join and part. How far a point is from the
// nearest such edge.
fn pool_net(q: V2, net: &Net) -> f32 {
    let g = q.floor();
    edge_of(&gather(g, net), q - g)
}

/// e^x for x not above 0, or nothing where it is below a ten thousandth:
/// as `fexp` there, without its checks for arguments these never are.
#[inline(always)]
fn faint_exp(x: f32) -> f32 {
    if x < -9.2 {
        return 0.0;
    }
    let y = x * std::f32::consts::LOG2_E;
    let n = y as i32 - (y < (y as i32) as f32) as i32;
    let f = y - n as f32;
    let p = 1.0 + f * (0.693_147_03 + f * (0.240_229_4 + f * (0.055_485_32 + f * (0.009_674_55 + f * (0.001_248_284 + f * 0.000_215_406_7)))));
    p * f32::from_bits(((n + 127) as u32) << 23)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let t = frame.t;
    let mut slope = V2::default();
    // Nine trains of ripples, each a wave of its own length and heading. Where the water's
    // surface curves, it gathers the light under it or spreads it, as a lens would. (The
    // program also sums the surface's curvatures, and never reads them.)
    let at = p + s.pan * 0.5;
    match (grid_index(p.x, frame.first.x, frame.step.x, frame.per_step.x, cols()), grid_index(p.y, frame.first.y, frame.step.y, frame.per_step.y, rows())) {
        (Some(i), Some(j)) => {
            // The cosine of the column's part of the angle plus the row's.
            let (cx, cy, r) = (&frame.cols_x[i], &frame.cols_y[i], &frame.rows[j]);
            let (mut sx, mut sy) = (0.0, 0.0);
            for k in 0..2 * WAVES {
                sx += cx[k] * r[k];
                sy += cy[k] * r[k];
            }
            slope = v2(sx, sy);
        }
        _ => {
            for wave in &frame.waves {
                let th = wave.len * wave.way.dot(at) + wave.phase;
                slope += wave.way * (0.4 * th.fcos()) / wave.len;
            }
        }
    }
    let bent = at + slope * 0.6;
    let tile = (bent + 28.0).map(|v| v - 56.0 * (v * (1.0 / 56.0)).floor() - 28.0).abs();
    let grout = ease(2.2, 0.6, tile.x.min(tile.y));
    // The net: cells wider than they are tall (the waves come mostly one way), drifting with
    // them and bent by the ripples, with a fainter second net a little apart from the first, so
    // that lines run double here and there. Each color of the light lands a hair apart from the
    // others where the water slopes (the fringe); the lines are thin and crisp, with a little glow,
    // and fade away along some of their length.
    let mut q = (at + slope * 0.5) * v2(1.0 / 96.0, 1.0 / 62.0) + v2(t * 0.05, t * 0.012);
    q += (v2(noise(q * 0.8 + v2(t * 0.1, 3.1)), noise(q * 0.8 + v2(7.7, t * 0.09))) - 0.5) * 0.22;
    let split = slope * 0.0006;
    // The three colors' points mostly fall in the same cell, and then share its neighbors.
    let g = q.floor();
    let edge = if (q - split).floor() == g && (q + split).floor() == g {
        let cells = gather(g, &frame.net);
        let f = q - g;
        edges_of(&cells, f - split, f, f + split)
    } else {
        v3(pool_net(q - split, &frame.net), pool_net(q, &frame.net), pool_net(q + split, &frame.net))
    };
    let e2 = pool_net(q + v2(0.11, 0.07), &frame.second);
    let lit = 0.3 + 0.7 * ease(0.15, 0.7, noise(at * 0.006 + v2(-t * 0.12, t * 0.1)));
    // The thin lines and the glow fade to nothing a little way off them; past a ten thousandth
    // they are left out, and the second net's patches of light read only where its line shows.
    let line2 = faint_exp(e2 * e2 * (-1.0 / 0.0008));
    let lit2 = if line2 > 0.0 { ease(0.45, 0.85, noise(at * 0.007 + v2(t * 0.1, 9.0))) } else { 0.0 };
    let sharp = (edge * edge * (-1.0 / 0.0011)).map(faint_exp) * lit + 0.6 * lit2 * line2;
    let soft = (edge * (-1.0 / 0.06)).map(faint_exp) * lit;
    // The floor: deeper toward the far side, the tiles faint under so much water.
    let mut col = s.c[0].mix(s.c[2], ease(-0.2, 1.1, (p.x * 0.6 + p.y) * (1.0 / 720.0)));
    col = col.mix(s.c[3], 0.1 * grout);
    // Each cell a little darker toward its middle.
    col *= 0.8 + 0.3 * faint_exp(edge.y * (-1.0 / 0.2));
    col += s.c[1] * soft * 0.1;
    // The bright lines go past the picture's bound (spark), as sunlight would.
    let spark = s.c[1] * (sharp * 0.4 + soft * 0.06);
    (col, spark)
}
