// SPDX-License-Identifier: AGPL-3.0-only

//! Stars at speed, seen through a ship's side window: a few still ones far
//! off, and near ones going by from right to left, each drawn into a line
//! and spread a little into its colors as a prism would spread it, white at
//! its head.
//!
//! What is behind them stays as it is until the page moves, so its rows are
//! kept as they look. Over that only the points under a star are painted. A
//! near star is a line a few points high in a lane of its own, and there is
//! no more than one to a lane; its colors go by the column alone, and are
//! worked out once a frame by the first row that has it.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use crate::along::{Fields, exp, finish};
use crate::eights::Rows;
use crate::glsl::*;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared, shown_table};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Full light, as whole numbers have it.
const FULL: f32 = 16384.0;
/// At how many points of what is behind them its light is known.
const APART: usize = 8;
/// The two depths of near stars: how high a lane is, what its random numbers
/// begin at, how fast they go by, and how bright they are.
const DEPTHS: [(f32, f32, f32, f32); 2] = [(13.0, 0.0, 0.9, 0.48), (29.0, 50.0, 1.4, 0.62)];

/// A near star: how high it is in its lane, how thick its line, how bright,
/// where its head is and how long a tail it draws, and where it begins among
/// the colors.
struct Near {
    mid: f32,
    wide: f32,
    bright: f32,
    head: f32,
    tail: f32,
    hue: f32,
    /// From which column on it is there, and its color in each.
    colors: OnceLock<(usize, Vec<[i32; 3]>)>,
}

/// The lanes of one depth, from the first one on the screen.
struct Lanes {
    first: f32,
    stars: Vec<Option<Near>>,
}

fn lanes(s: &Stage, (lane, seed, speed, bright): (f32, f32, f32, f32)) -> Lanes {
    let down = 0.3 * s.pan.y;
    let first = floor((s.to_sonora(0.0, 0.0).y + down) / lane);
    let last = floor((s.to_sonora(0.0, s.screen.1 as f32).y + down) / lane);
    let star = |i: usize| {
        let k = first + i as f32;
        if hash2(v2(k, seed + 9.0)) < 0.4 {
            return None;
        }
        let h = hash22(v2(k, seed + s.seed));
        // The nearer a star, the faster it goes by, the longer its line, and
        // the wider.
        let near = 0.35 + 0.65 * h.x;
        let tail = 46.0 + 150.0 * near * near;
        let span = 800.0 + tail + 240.0 * h.y;
        Some(Near {
            mid: 0.2 + 0.6 * h.x,
            // Each line has a height of its own, from thin up to the tallest a
            // star at its distance has.
            wide: (0.4 + 0.5 * near) * (0.4 + 0.6 * hash2(v2(k, seed + 23.0 + s.seed))),
            bright: bright * (1.0 + 0.6 * s.mv[3]) * (0.35 + 0.65 * near),
            head: span * (1.0 - fract(h.y * 7.0 + s.time * speed * near)) - tail,
            tail,
            hue: h.x,
            colors: OnceLock::new(),
        })
    };
    Lanes { first, stars: (0..=(last - first) as usize).map(star).collect() }
}

impl Near {
    /// Its colors at the columns of a row that begins at `x`.
    fn colors(&self, x: f32, step: f32, many: usize) -> (usize, Vec<[i32; 3]>) {
        let first = (max(((self.head - x) / step).ceil(), 0.0) as usize).min(many);
        let color = |i: usize| {
            let back = (x + i as f32 * step - self.head) / self.tail;
            let hue = 0.5 + 0.5 * (TAU * (0.85 * back + self.hue + v3(0.0, 0.33, 0.67))).fcos();
            let lit = s3(1.0).mix(s3(1.0).mix(hue, 0.7), smoothstep(0.0, 0.22, back)) * smoothstep(1.0, 0.0, back);
            [lit.x, lit.y, lit.z].map(|v| (v * FULL) as i32)
        };
        let last = (max((self.head + self.tail - x) / step, 0.0) as usize + 1).min(many);
        (first, (first..last).map(color).collect())
    }
}

/// A star far off: how bright it is now, and where: its cell, and where in
/// that.
struct Far {
    lit: f32,
    cell: V2,
    at: V2,
    depth: usize,
}

/// How large a cell is at each depth of those, and how far their sky has gone
/// to the left: slowly, the nearer of the two a little the faster.
fn skies(s: &Stage) -> [(f32, V2); 2] {
    [(11.0, 0.1 * s.pan + v2(7.0 * s.time, 0.0)), (23.0, 0.2 * s.pan + v2(12.0 * s.time, 0.0))]
}

struct Frame {
    near: [Lanes; 2],
    far: Vec<Far>,
    bands: Bands,
}

pub fn prepare(s: &Stage) -> Prep {
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let mut far = Vec::new();
    for (depth, (size, on)) in skies(s).into_iter().enumerate() {
        let (seed, bright) = [(0.0, 0.3), (40.0, 0.5)][depth];
        let (first, last) = (((low + on - 1.0) / size).floor(), ((high + on + 1.0) / size).floor());
        for j in 0..=(last.y - first.y) as i32 {
            for i in 0..=(last.x - first.x) as i32 {
                let cell = first + v2(i as f32, j as f32);
                let h = hash22(cell + seed + s.seed);
                if h.x < 0.955 {
                    continue;
                }
                // About one star in three twinkles, each at a pace and a moment
                // of its own.
                let pick = hash2(cell + seed + 31.0 + s.seed);
                let twinkle = if pick < 0.66 { 1.0 } else { 0.35 + 0.65 * (0.5 + 0.5 * (s.time * (1.6 + 3.4 * h.y) + TAU * pick * 9.0).fsin()) };
                far.push(Far { lit: bright * (0.25 + 0.75 * h.y * h.y) * twinkle, cell, at: 0.25 + 0.5 * hash22(cell + seed + 19.0), depth });
            }
        }
    }
    let skies = skies(s);
    let bands = Bands::sort(s, 5.0, far.iter().map(|star| {
        let (size, on) = skies[star.depth];
        let y = (star.cell.y + star.at.y) * size - on.y;
        (y - 1.0, y + 1.0)
    }));
    prepared(Frame { near: DEPTHS.map(|depth| lanes(s, depth)), far, bands })
}

/// What is behind the stars in a row: as it looks, and its light at every
/// eighth point.
struct Behind {
    rgba: Vec<u8>,
    light: Vec<[i32; 3]>,
}

fn behind(s: &Stage, row: &Row) -> Behind {
    let many = row.rgba.len() / 4;
    let mut clouds = vec![0.0; many / APART + 2];
    let from = v2(row.x, row.y) - v2(400.0, 225.0) + 0.3 * s.pan;
    Fields::new(s).fbm3(from * 0.003 + s.own(1.0), v2(APART as f32 * row.step * 0.003, 0.0), &mut clouds);
    clouds.iter_mut().for_each(|v| *v = 0.35 * smoothstep(0.3, 1.0, *v));
    let mut col: Vec<V3> = (0..many + APART).map(|i| s.c[0] + s.c[1] * mix(clouds[i / APART], clouds[(i / APART + 1).min(clouds.len() - 1)], (i % APART) as f32 / APART as f32)).collect();
    if s.art[3] > 0.0 {
        // (The glow about the cover stays when the rest moves.)
        static GLOW: Rows<[f32; 4], Vec<f32>> = Rows::new();
        let near = GLOW.get(s, row, s.art, || {
            let mut near: Vec<f32> = (0..many + APART).map(|i| -max(s.cover_edge(v2(row.x + i as f32 * row.step, row.y), 0.0), 0.0) / 46.0).collect();
            exp(&mut near);
            near
        });
        let glow = (s.c[1] + s.c[2]) * (0.2 * s.art[3]);
        col.iter_mut().zip(near.iter()).for_each(|(col, near)| *col += glow * *near);
    }
    let mut rgba = vec![255; 4 * many];
    finish(s, &col, &vec![V3::ZERO; many], &mut rgba);
    let light = col.iter().step_by(APART).map(|col| { let col = s.bound(*col); [col.x, col.y, col.z].map(|v| (v * FULL + 0.5) as i32) }).collect();
    Behind { rgba, light }
}

pub fn row(s: &Stage, row: &mut Row) {
    static ROWS: Rows<(V2, f32, [V3; 3], [f32; 4], [f32; 4]), Behind> = Rows::new();
    let f = s.prepared::<Frame>();
    let behind = ROWS.get(s, row, (s.pan, s.seed, [s.c[0], s.c[1], s.c[2]], s.look, s.art), || behind(s, row));
    row.rgba.copy_from_slice(&behind.rgba);

    // The stars' light, and from where to where there is any.
    let many = row.rgba.len() / 4;
    let mut light = vec![[0i32; 3]; many];
    let mut lit = Vec::new();
    let (x, y) = (row.x + 0.3 * s.pan.x, row.y + 0.3 * s.pan.y);
    for ((lane, ..), lanes) in DEPTHS.iter().zip(&f.near) {
        let k = floor(y / lane);
        let Some(Some(star)) = lanes.stars.get((k - lanes.first) as usize) else { continue };
        let across = (fract(y / lane) - star.mid) * lane / star.wide;
        // (Past this it is less than a hundred thousandth.)
        if across * across > 12.0 {
            continue;
        }
        let much = (star.bright * (-across * across).exp() * 32768.0) as i32;
        let (first, colors) = star.colors.get_or_init(|| star.colors(x, row.step, many));
        light[*first..].iter_mut().zip(colors).for_each(|(light, color)| for c in 0..3 { light[c] += color[c] * much >> 15; });
        lit.push(*first..first + colors.len());
    }
    let skies = skies(s);
    for star in f.bands.at(row.y).iter().map(|n| &f.far[*n as usize]) {
        let (size, on) = skies[star.depth];
        let middle = ((star.cell.x + star.at.x) * size - on.x - row.x) / row.step;
        let (first, last) = (max(floor(middle - 1.0 / row.step), 0.0) as usize, (max(middle + 1.0 / row.step, -1.0) + 1.0) as usize);
        for i in first..last.min(many) {
            let at = (v2(row.x + i as f32 * row.step, row.y) + on) / size - star.cell;
            let much = (star.lit * smoothstep(1.0, 0.2, at.distance(star.at) * size) * FULL) as i32;
            light[i].iter_mut().for_each(|light| *light += much);
        }
        lit.push(first..last.min(many));
    }
    for i in lit.into_iter().flatten() {
        let (a, b, on) = (&behind.light[i / APART], &behind.light[i / APART + 1], (i % APART) as i32);
        for c in 0..3 {
            let v = a[c] + (b[c] - a[c]) * on / APART as i32 + light[i][c];
            row.rgba[4 * i + c] = shown_table()[v.min(FULL as i32) as usize];
        }
    }
}
