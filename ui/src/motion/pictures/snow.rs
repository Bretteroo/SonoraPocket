// SPDX-License-Identifier: AGPL-3.0-only

//! The first snow of the year, with no wind to speak of: three depths of it
//! coming down, the nearest flakes large and out of focus, over woods gone
//! pale with it.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H};

use std::sync::Arc;

/// One cell of a depth of snow at one moment: the flake's hash, where in
/// the cell it is, and how large it is drawn (none if it has no flake).
#[derive(Clone, Copy)]
struct Cell {
    at: V2,
    rr: f32,
}

fn cell(c: V2, seed: f32, t: f32, r: f32) -> Cell {
    let h = hash22(c + seed);
    let mut at = 0.3 + 0.4 * h;
    at.x += 0.16 * (t * (0.35 + 0.5 * h.y) + TAU * h.x).fsin();
    let rr = if h.x < 0.3 { 0.0 } else { r * (0.65 + 0.6 * h.y) };
    Cell { at, rr }
}

/// One depth of snow this frame: how its grid is moved, and its cells over
/// the part of it the screen can show.
struct Flakes {
    size: f32,
    seed: f32,
    t: f32,
    r: f32,
    shift: V2,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    cells: Vec<Cell>,
}

impl Flakes {
    fn new(s: &Stage, size: f32, seed: f32, t: f32, fall: f32, r: f32) -> Flakes {
        let shift = v2(10.0 * (t * 0.21 + seed).fsin(), -t * fall) + s.pan * fall / 23.0;
        let lo = ((v2(100.0, 0.0) + shift) / size).floor() - 1.0;
        let hi = ((v2(700.0, H) + shift) / size).floor() + 1.0;
        let (w, h) = ((hi.x - lo.x + 1.0) as usize, (hi.y - lo.y + 1.0) as usize);
        let mut cells = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                cells.push(cell(v2(lo.x + i as f32, lo.y + j as f32), seed, t, r));
            }
        }
        Flakes { size, seed, t, r, shift, x0: lo.x, y0: lo.y, w, h, cells }
    }

    fn at(&self, p: V2) -> f32 {
        let g = (p + self.shift) / self.size;
        let c = v2(floor(g.x), floor(g.y));
        let (i, j) = (c.x - self.x0, c.y - self.y0);
        let k = if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.cells[j as usize * self.w + i as usize]
        } else {
            cell(c, self.seed, self.t, self.r)
        };
        if k.rr <= 0.0 {
            return 0.0;
        }
        // Most points are outside any flake: tell that before the square root.
        let o = (g - c - k.at) * self.size;
        let d2 = o.dot(o);
        if d2 >= k.rr * k.rr {
            return 0.0;
        }
        let d = d2.sqrt();
        smoothstep(k.rr, k.rr * 0.3, d)
    }
}

/// Whole part toward minus infinity, without a library call, for numbers
/// well inside an i32.
fn floor(x: f32) -> f32 {
    let t = x as i32 as f32;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

/// The woods' two edges along each column of the usual grid.
struct Frame {
    xs: Vec<f32>,
    far: Vec<f32>,
    near: Vec<f32>,
    fx: f32,
    nx: f32,
    small: Flakes,
    middle: Flakes,
    large: Flakes,
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

fn far_at(fx: f32) -> f32 {
    0.6 + 0.07 * (fbm3(v2(fx * 0.006, 2.0)) - 0.5) + 0.016 * noise(v2(fx * 0.11, 4.0))
}

fn near_at(nx: f32) -> f32 {
    0.78 + 0.1 * (fbm3(v2(nx * 0.0045, 9.0)) - 0.5) + 0.03 * noise(v2(nx * 0.07, 6.0))
}

/// The woods' edges, which change only across, worked out once for each
/// column of the grid a frame is usually drawn on, and the flakes' cells.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let fx = 0.2 * s.pan.x + 225.0 * s.own(1.0).x;
    let nx = 0.45 * s.pan.x + 225.0 * s.own(1.0).y;
    // The columns of the grid a fine picture is drawn on: half the screen's.
    let width = crate::screen().0;
    let n = width / 2;
    let xs: Vec<f32> = (0..n).map(|x| crate::motion::to_sonora((x as f32 + 0.5) / n as f32 * width as f32, 0.0).x).collect();
    let far = xs.iter().map(|&x| far_at(x + fx)).collect();
    let near = xs.iter().map(|&x| near_at(x + nx)).collect();
    Arc::new(Frame {
        xs,
        far,
        near,
        fx,
        nx,
        small: Flakes::new(s, 24.0, 3.0, t, 8.0, 1.5),
        middle: Flakes::new(s, 41.0, 17.0, t, 14.0, 2.3),
        large: Flakes::new(s, 96.0, 31.0, t, 23.0, 6.5),
    })
}

/// Snow lying along the top of a cover, deeper as its song goes on: the
/// cover of what plays on its own page, and the cover among the rooms at
/// Home. At the cover's corners it goes round with them and thins out a
/// little way down the sides, as snow lies on a sill: none of it stands out
/// past the cover with nothing under it.
fn lies(s: &Stage, p: V2, art: [f32; 4], corner: f32) -> f32 {
    // None where there is no cover, or below its top.
    if art[3] <= 0.0 || p.y > art[1] {
        return 0.0;
    }
    let q = (p - v2(art[0], art[1])).abs() - (art[2] - corner);
    let away = q.maxs(0.0);
    let reach = away.length();
    let off = reach + q.x.max(q.y).min(0.0) - corner;
    // None well inside the cover, nor further out than the deepest snow can reach.
    let most = (2.5 + 7.0 * s.page[3]) * 1.2;
    if off <= -3.5 || off - most >= 0.9 {
        return 0.0;
    }
    let up = if reach > 0.001 { away.y / reach } else { 1.0 };
    let below = p.y - (art[1] - art[2]);
    let hang = 1.0 - smoothstep(0.6 * corner, corner + 5.0 + 9.0 * s.page[3], below);
    let deep = (2.5 + 7.0 * s.page[3]) * (0.6 + 0.6 * noise(v2(p.x * 0.05, s.seed))) * mix(0.38 * hang, 1.0, up.fpowf(1.2));
    art[3] * smoothstep(0.9, -0.9, off - deep) * smoothstep(-3.5, -2.0, off) * smoothstep(0.0, 0.6, deep) * step(p.y, art[1])
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let t = s.time;
    let y = p.y / H;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 0.9, y));
    // The woods' edges from the table when the point is on one of its columns.
    let i = floor((p.x - 100.0) * 0.4);
    let row = (i >= 0.0 && (i as usize) < frame.xs.len() && (frame.xs[i as usize] - p.x).abs() < 1e-3).then_some(i as usize);
    let far = row.map_or_else(|| far_at(p.x + frame.fx), |i| frame.far[i]);
    col = col.mix(s.c[2], 0.75 * smoothstep(far - 0.006, far + 0.006, y));
    let near = row.map_or_else(|| near_at(p.x + frame.nx), |i| frame.near[i]);
    col = col.mix(s.c[3], 0.8 * smoothstep(near - 0.006, near + 0.006, y));
    // Drifts low down; above them it is mixed by nothing, so not worked out.
    let low = smoothstep(0.72, 1.0, y);
    if low > 0.0 {
        col = col.mix(s.c[1], 0.5 * low * fbm3(v2(p.x * 0.004 + t * 0.006, y * 4.0)));
    }
    let fell = 0.5 * frame.small.at(p) + 0.75 * frame.middle.at(p);
    let spark = s3(0.92 * fell);
    col = col.mix(s3(1.0), 0.5 * frame.large.at(p));
    let lying = lies(s, p, s.art, mix(10.0, 14.0, smoothstep(84.0, 150.0, s.art[2]))).max(lies(s, p, s.ring, 10.0));
    if lying > 0.0 {
        col = col.mix(s3(1.0), 0.96 * lying);
    }
    (col, spark)
}
