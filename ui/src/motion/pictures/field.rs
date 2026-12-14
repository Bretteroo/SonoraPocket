// SPDX-License-Identifier: AGPL-3.0-only

//! The sky a long way out: three depths of stars drifting past at three
//! paces, the brightest with the glint a lens gives them, and gas and dust
//! behind.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::{Prep, PrepareFn};

use std::sync::Arc;

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The whole part of a number toward minus infinity, for numbers well
/// inside an i32, without a call to the library's floor.
#[inline(always)]
fn whole(x: f32) -> f32 {
    let t = x as i32 as f32;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

/// The side of noise's grid of corner values.
const LATTICE: usize = 256;

/// The four corner values of each cell of noise's grid, the same values
/// `noise` reads, kept together so a cell is one read.
pub(super) fn lattice() -> &'static [[f32; 4]] {
    static TABLE: std::sync::OnceLock<Vec<[f32; 4]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let at = |x: usize, y: usize| hash2(v2((x % LATTICE) as f32, (y % LATTICE) as f32));
        let mut t = Vec::with_capacity(LATTICE * LATTICE);
        for y in 0..LATTICE {
            for x in 0..LATTICE {
                t.push([at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)]);
            }
        }
        t
    })
}

/// `noise`, step for step, with the quicker whole part.
#[inline(always)]
fn noise_q(t: &[[f32; 4]], p: V2) -> f32 {
    let (mut x, mut y) = (p.x as i32, p.y as i32);
    if x as f32 > p.x {
        x -= 1;
    }
    if y as f32 > p.y {
        y -= 1;
    }
    let f = v2(p.x - x as f32, p.y - y as f32);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let m = LATTICE as i32 - 1;
    let [a, b, c, d] = t[((y & m) as usize) * LATTICE + (x & m) as usize];
    mix(mix(a, b, u.x), mix(c, d, u.x), u.y)
}

/// `fbm` (five sizes) and `fbm3` (three), step for step.
#[inline(always)]
pub(super) fn fbm_q(t: &[[f32; 4]], mut p: V2, sizes: usize) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..sizes {
        v += a * noise_q(t, p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / if sizes == 5 { 0.96875 } else { 0.875 }
}

/// `fbm_q` for a value that only matters between `lo` and `hi`: the sizes
/// still to come can add at most their own weights, so once the sum is sure
/// to stay under `lo` or has passed `hi`, the rest are skipped and that end
/// returned.
#[inline(always)]
pub(super) fn fbm_within(t: &[[f32; 4]], mut p: V2, sizes: usize, lo: f32, hi: f32) -> f32 {
    let norm = if sizes == 5 { 0.96875 } else { 0.875 };
    let mut v = 0.0;
    let mut a = 0.5;
    let last = if sizes == 5 { 0.03125 } else { 0.125 };
    for i in 0..sizes {
        v += a * noise_q(t, p);
        if i + 1 < sizes {
            // What the remaining sizes could add: their weights, a halved
            // each time down to the last.
            let rest = a - last;
            if (v + rest) / norm < lo - 1e-5 {
                return lo;
            }
            if v / norm >= hi {
                return hi;
            }
        }
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / norm
}

/// One cell of a depth of stars at one moment: where its star is, its
/// size, its color and twinkle together, the share of its core and of its
/// glint; nothing where the cell has none.
#[derive(Clone, Copy, Default)]
struct Star {
    on: bool,
    at: V2,
    r: f32,
    core: f32,
    rays: f32,
    hue: V3,
}

fn star(s: &Stage, cell: V2, seed: f32, t: f32, glint: f32) -> Star {
    // One cell in five holds a star, so the sky keeps its dark and the
    // stars fall unevenly.
    let there = step(0.8, hash2(cell + seed + 57.0 + s.seed));
    if there == 0.0 {
        return Star::default();
    }
    let h = hash22(cell + seed + s.seed);
    let at = 0.22 + 0.56 * hash22(cell + seed + 19.0);
    let h2 = h.x * h.x;
    let h4 = h2 * h2;
    let mag = h4 * h4;
    let twinkle = 0.72 + 0.28 * (t * (0.35 + 1.3 * h.y) + 50.0 * h.y).fsin();
    let hue = v3(0.72, 0.82, 1.0).mix(v3(1.0, 0.84, 0.66), step(0.72, h.y));
    Star { on: true, at, r: 1.15 + 1.5 * mag, core: 0.07 + 0.93 * mag, rays: glint * mag * mag, hue: hue * twinkle }
}

/// The cells of one depth of stars over all the screen can reach, worked
/// out once a frame.
struct Sky {
    size: f32,
    seed: f32,
    glint: f32,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    cells: Vec<Star>,
}

impl Sky {
    fn new(s: &Stage, size: f32, seed: f32, glint: f32, shift: V2) -> Sky {
        let lo = (v2(100.0, 0.0) + shift - 2.0) / size;
        let hi = (v2(700.0, 450.0) + shift + 2.0) / size;
        let (x0, y0) = (lo.x.floor(), lo.y.floor());
        let (w, h) = ((hi.x.floor() - x0) as usize + 1, (hi.y.floor() - y0) as usize + 1);
        let mut cells = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                cells.push(star(s, v2(x0 + i as f32, y0 + j as f32), seed, s.time, glint));
            }
        }
        Sky { size, seed, glint, x0, y0, w, h, cells }
    }

    fn at(&self, s: &Stage, cell: V2) -> Star {
        let (i, j) = (cell.x - self.x0, cell.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.cells[j as usize * self.w + i as usize]
        } else {
            star(s, cell, self.seed, s.time, self.glint)
        }
    }
}

fn stars(s: &Stage, p: V2, sky: &Sky) -> V3 {
    let size = sky.size;
    let g = p / size;
    let cell = v2(whole(g.x), whole(g.y));
    let st = sky.at(s, cell);
    if !st.on {
        return V3::default();
    }
    let f = g - cell;
    let d = (f - st.at) * size;
    let core = smoothstep(st.r, 0.0, d.length());
    // The glint only where it can reach a ten thousandth.
    let rays = if st.rays > 1e-5 { st.rays * ((-d.x.abs() * 2.2 - d.y.abs() * 0.16).fexp() + (-d.y.abs() * 2.2 - d.x.abs() * 0.16).fexp()) } else { 0.0 };
    st.hue * (core * st.core + 0.5 * rays)
}

struct Frame {
    skies: [Sky; 3],
    own: V2,
}

/// The stars' cells, with their hashes and twinkle, worked out once a frame
/// for every point to read.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let _ = lattice();
    Arc::new(Frame {
        skies: [
            Sky::new(s, 9.0, 0.0, 0.0, v2(t * 1.4, t * 0.4) + s.pan * 0.15),
            Sky::new(s, 19.0, 40.0, 0.0, v2(t * 2.8, t * 0.8) + s.pan * 0.4),
            Sky::new(s, 43.0, 80.0, 1.0, v2(t * 5.0, t * 1.5) + s.pan),
        ],
        own: s.own(1.0),
    })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let frame = s.prepared::<Frame>();
    let lt = lattice();
    let q = (p - v2(400.0, 225.0) + s.pan * 0.08) / 225.0 + frame.own;
    let drift = v2(t * 0.0072, t * 0.0019);
    let w = v2(fbm_q(lt, q * 0.9 + drift + 3.0, 3), fbm_q(lt, q * 0.9 + drift - 5.0, 3));
    // The gas, the second gas and the dust each show only between two
    // values, so their sums stop once they are sure to be outside them.
    let gas = fbm_within(lt, q * 0.8 + drift + w * 1.9, 5, 0.46, 0.92);
    let more = fbm_within(lt, q * 1.1 - drift * 1.4 + v2(9.0, 2.0) + w * 1.2, 5, 0.52, 0.95);
    let dust = fbm_within(lt, q * 2.3 + drift * 2.0 + 14.0, 3, 0.25, 0.75);
    let mut col = s.c[0];
    col += s.c[1] * (smoothstep(0.46, 0.92, gas) * 0.5);
    col += s.c[2] * (smoothstep(0.52, 0.95, more) * 0.42);
    col *= 0.4 + 0.8 * smoothstep(0.25, 0.75, dust);
    // What plays has a faint light of its own about it.
    if s.art[3] != 0.0 {
        col += (s.c[1] + s.c[2]) * (0.2 * s.art[3] * (-s.cover_edge(p, 0.0).max(0.0) / 46.0).fexp());
    }
    let lit = 1.0 + 0.6 * s.mv[3];
    let mut spark = stars(s, p + v2(t * 1.4, t * 0.4) + s.pan * 0.15, &frame.skies[0]) * (0.34 * lit);
    spark += stars(s, p + v2(t * 2.8, t * 0.8) + s.pan * 0.4, &frame.skies[1]) * (0.6 * lit);
    spark += stars(s, p + v2(t * 5.0, t * 1.5) + s.pan, &frame.skies[2]) * (0.9 * lit);
    (col, spark)
}
