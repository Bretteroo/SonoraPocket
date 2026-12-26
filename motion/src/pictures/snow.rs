// SPDX-License-Identifier: AGPL-3.0-only

//! The first snow of the year, with no wind to speak of: three depths of it
//! coming down, the nearest flakes large and out of focus, over woods gone
//! pale with it.
//!
//! What is behind the flakes hardly changes: the sky and the woods only when
//! the page moves, and the drifts below go by so slowly that a row of them is
//! good for half a second. So its rows are kept as they look, and over them
//! only the points under a flake, or in the snow that lies on a cover, are
//! painted again.

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::along::{Fields, finish};
use crate::eights::Rows;
use crate::glsl::*;
use crate::kept::Once;
use crate::paint::Bands;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared, shown_table};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The three depths of snow: how large a cell with a flake is, what its random
/// numbers begin at, how fast it falls, how large a flake is, and how much of
/// it is seen.
const DEPTHS: [(f32, f32, f32, f32, f32); 3] = [(24.0, 3.0, 8.0, 1.5, 0.5), (41.0, 17.0, 14.0, 2.3, 0.75), (96.0, 31.0, 23.0, 6.5, 0.5)];
/// How far apart the drifts are looked at, in points, and into how many steps
/// a cell of their noise is cut as they go by.
const APART: usize = 8;
const STEPS: f32 = 256.0;

struct Flake {
    at: V2,
    round: f32,
    much: f32,
}

impl Flake {
    /// The points of a row it is over, and how much of it is at each.
    fn over(&self, row: (f32, f32, f32), many: usize, mut each: impl FnMut(usize, f32)) {
        let (x, y, step) = row;
        let down = (y - self.at.y) * (y - self.at.y);
        let side = self.round * self.round - down;
        if side <= 0.0 {
            return;
        }
        let side = side.sqrt();
        let (from, to) = (max((self.at.x - side - x) / step, 0.0) as usize, (max((self.at.x + side - x) / step, -1.0) + 1.0) as usize);
        let soft = 1.0 / (0.7 * self.round);
        for i in from..to.min(many) {
            let across = x + i as f32 * step - self.at.x;
            let k = ((self.round - (across * across + down).sqrt()) * soft).clamp(0.0, 1.0);
            each(i, self.much * k * k * (3.0 - 2.0 * k));
        }
    }
}

/// How high the edges of the far and the near woods are in each column, and
/// the highest place of either.
struct Woods {
    edges: Vec<(f32, f32)>,
    highest: f32,
}

fn woods(s: &Stage) -> Arc<Woods> {
    static KEPT: Once<(f32, f32, (u32, u32)), Woods> = Once::new();
    KEPT.get((s.pan.x, s.seed, s.screen), || {
        let own = 225.0 * s.own(1.0);
        let edges: Vec<(f32, f32)> = (0..s.screen.0).map(|i| {
            let x = s.to_sonora(i as f32 + 0.5, 0.0).x;
            let (far, near) = (x + 0.2 * s.pan.x + own.x, x + 0.45 * s.pan.x + own.y);
            (
                0.6 + 0.07 * (fbm3(v2(far * 0.006, 2.0)) - 0.5) + 0.016 * noise(v2(far * 0.11, 4.0)),
                0.78 + 0.1 * (fbm3(v2(near * 0.0045, 9.0)) - 0.5) + 0.03 * noise(v2(near * 0.07, 6.0)),
            )
        }).collect();
        let highest = edges.iter().fold(1.0, |least, (far, near)| min(least, min(*far, *near)));
        Woods { edges, highest }
    })
}

struct Frame {
    woods: Arc<Woods>,
    /// The flakes that are only light, by the rows they come into, and the
    /// large ones.
    small: Vec<Flake>,
    bands: Bands,
    large: Vec<Flake>,
    /// How deep the snow on a cover is in each column, from none to 1.
    deep: OnceLock<Vec<f32>>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let (mut small, mut large) = (Vec::new(), Vec::new());
    for (depth, (size, seed, fall, round, much)) in DEPTHS.into_iter().enumerate() {
        let on = v2(10.0 * (t * 0.21 + seed).sin(), -t * fall) + s.pan * fall / 23.0;
        let (first, last) = (((low + on) / size).floor(), ((high + on) / size).floor());
        for j in 0..=(last.y - first.y) as i32 {
            for i in 0..=(last.x - first.x) as i32 {
                let cell = first + v2(i as f32, j as f32);
                let h = hash22(cell + seed);
                if h.x < 0.3 {
                    continue;
                }
                // (A flake never comes to the edge of its cell.)
                let at = v2(0.3 + 0.4 * h.x + 0.16 * (t * (0.35 + 0.5 * h.y) + TAU * h.x).fsin(), 0.3 + 0.4 * h.y);
                let place = |cell: f32, at: f32, on: f32| (f64::from(cell) * f64::from(size) - f64::from(on)) as f32 + at * size;
                let flake = Flake { at: v2(place(cell.x, at.x, on.x), place(cell.y, at.y, on.y)), round: round * (0.65 + 0.6 * h.y), much };
                if depth == 2 { large.push(flake) } else { small.push(flake) }
            }
        }
    }
    let bands = Bands::sort(s, 5.0, small.iter().map(|flake| (flake.at.y - flake.round, flake.at.y + flake.round)));
    prepared(Frame { woods: woods(s), small, bands, large, deep: OnceLock::new() })
}

/// What is behind the flakes in a row: as it looks, and how much of the drifts
/// there is at every eighth point.
struct Behind {
    rgba: Vec<u8>,
    drifts: Vec<f32>,
}

impl Behind {
    /// The color of one point, given that of the sky in its row.
    fn color(s: &Stage, y: f32, sky: V3, edges: (f32, f32), drifts: &[f32], i: usize) -> V3 {
        let edge = |at: f32| smoothstep(at - 0.006, at + 0.006, y);
        let col = sky.mix(s.c[2], 0.75 * edge(edges.0)).mix(s.c[3], 0.8 * edge(edges.1));
        if drifts.is_empty() {
            return col;
        }
        col.mix(s.c[1], mix(drifts[i / APART], drifts[i / APART + 1], (i % APART) as f32 / APART as f32))
    }

    fn new(s: &Stage, row: &Row, sky: V3, woods: &Woods, low: f32, gone: f32) -> Behind {
        let (many, y) = (row.rgba.len() / 4, row.y / H);
        let mut drifts = Vec::new();
        if low > 0.0 {
            drifts.resize(many / APART + 2, 0.0);
            Fields::new(s).fbm3(v2(row.x * 0.004 + gone, y * 4.0), v2(APART as f32 * row.step * 0.004, 0.0), &mut drifts);
            drifts.iter_mut().for_each(|v| *v *= 0.5 * low);
        }
        let col: Vec<V3> = if y < woods.highest - 0.006 { vec![sky; many] } else { (0..many).map(|i| Behind::color(s, y, sky, woods.edges[i], &drifts, i)).collect() };
        let mut rgba = vec![255; 4 * many];
        finish(s, &col, &vec![V3::ZERO; many], &mut rgba);
        Behind { rgba, drifts }
    }
}

/// Snow lying along the top of a cover, deeper as its song goes on: the cover
/// of what plays on its own page, and the cover among the rooms at Home. At
/// the cover's corners it goes round with them and thins out a little way down
/// the sides, as snow lies on a sill: none of it stands out past the cover
/// with nothing under it.
fn lies(s: &Stage, f: &Frame, row: (f32, f32, f32), many: usize, art: [f32; 4], corner: f32, mut each: impl FnMut(usize, f32)) {
    let ((x, y, step), [middle, down, half, amount], long) = (row, art, s.page[3]);
    let below = y - (down - half);
    let most = 1.2 * (2.5 + 7.0 * long);
    // Where the row is above all of it, or below.
    if amount <= 0.0 || below <= -most - 0.9 || below >= corner + 5.0 + 9.0 * long || y > down {
        return;
    }
    let deep = f.deep.get_or_init(|| (0..s.screen.0).map(|i| 0.5 + 0.5 * noise(v2(s.to_sonora(i as f32 + 0.5, 0.0).x * 0.05, s.seed))).collect());
    let hang = 0.38 * (1.0 - smoothstep(0.6 * corner, corner + 5.0 + 9.0 * long, below));
    // It is as wide as the cover and what may lie beside it, and none of it is
    // well inside.
    let (wide, inside) = (half + most + 0.9, if below < 3.5 { 0.0 } else { half - corner });
    let place = |x_: f32| (max((x_ - x) / step, 0.0) as usize).min(many);
    let (from, to) = (place(middle - wide), place(middle + wide + step));
    let (left, right) = (place(middle - inside + step).min(to), place(middle + inside).max(from));
    for i in (from..left).chain(right.max(left)..to) {
        let q = v2((x + i as f32 * step - middle).abs(), down - y) - (half - corner);
        let away = q.maxs(0.0);
        let reach = away.length();
        let off = reach + min(max(q.x, q.y), 0.0) - corner;
        if off <= -3.5 || off >= most + 0.9 {
            continue;
        }
        let up = if reach > 0.001 { away.y / reach } else { 1.0 };
        let deep = most * deep[i] * mix(hang, 1.0, up.fpowf(1.2));
        each(i, amount * smoothstep(0.9, -0.9, off - deep) * smoothstep(-3.5, -2.0, off) * smoothstep(0.0, 0.6, deep));
    }
}

/// The light that each byte of a pixel stands for.
fn light(byte: u8) -> i32 {
    static LIGHT: OnceLock<Vec<i32>> = OnceLock::new();
    LIGHT.get_or_init(|| {
        let shown = shown_table();
        (0..256).map(|byte| {
            let first = shown.partition_point(|v| i32::from(*v) < byte) as i32;
            let last = shown.partition_point(|v| i32::from(*v) <= byte) as i32;
            (first + last) / 2
        }).collect()
    })[byte as usize]
}

pub fn row(s: &Stage, row: &mut Row) {
    static ROWS: Rows<(f32, f32, [V3; 4], [f32; 4], i32), Behind> = Rows::new();
    let f = s.prepared::<Frame>();
    let y = row.y / H;
    let sky = s.c[0].mix(s.c[1], smoothstep(0.0, 0.9, y));
    let low = smoothstep(0.72, 1.0, y);
    // Each row of the drifts goes on at a moment of its own, so that no frame
    // has all of them to do.
    let turn = fract(row.y * 0.618);
    let gone = if low > 0.0 { floor(s.time * 0.006 * STEPS + turn) } else { 0.0 };
    let behind = ROWS.get(s, row, (s.pan.x, s.seed, [s.c[0], s.c[1], s.c[2], s.c[3]], s.look, gone as i32), || Behind::new(s, row, sky, &f.woods, low, (gone + 0.5 - turn) / STEPS));
    row.rgba.copy_from_slice(&behind.rgba);

    let (at, many) = ((row.x, row.y, row.step), row.rgba.len() / 4);
    // The large flakes, and what lies on a cover, are white laid over the rest:
    // how much is still to be seen under them.
    let mut under = vec![1.0f32; many];
    let mut some = Vec::new();
    for flake in &f.large {
        flake.over(at, many, |i, much| {
            under[i] *= 1.0 - much;
            some.push(i as u32);
        });
    }
    let (art, ring) = (s.art, s.ring);
    if art[3] > 0.0 || ring[3] > 0.0 {
        let mut lying = vec![0.0f32; many];
        let from = some.len();
        for (art, corner) in [(art, mix(10.0, 14.0, smoothstep(84.0, 150.0, art[2]))), (ring, 10.0)] {
            lies(s, f, at, many, art, corner, |i, much| {
                lying[i] = max(lying[i], much);
                some.push(i as u32);
            });
        }
        for i in &some[from..] {
            under[*i as usize] *= 1.0 - 0.96 * std::mem::take(&mut lying[*i as usize]);
        }
    }
    if !some.is_empty() {
        some.retain(|i| under[*i as usize] < 1.0);
        let col: Vec<V3> = some.iter().map(|i| {
            let i = *i as usize;
            1.0 - (1.0 - Behind::color(s, y, sky, f.woods.edges[i], &behind.drifts, i)) * under[i]
        }).collect();
        let mut rgba = vec![255; 4 * col.len()];
        finish(s, &col, &vec![V3::ZERO; col.len()], &mut rgba);
        for (i, new) in some.iter().zip(rgba.chunks_exact(4)) {
            row.rgba[4 * *i as usize..][..4].copy_from_slice(new);
        }
    }
    // The small ones are light over all that. (No two of a depth meet, and
    // where one of each does, its light is added to what is there.)
    for flake in f.bands.at(row.y) {
        f.small[*flake as usize].over(at, many, |i, much| {
            for v in &mut row.rgba[4 * i..4 * i + 3] {
                *v = shown_table()[(light(*v) + (0.92 * 16384.0 * much) as i32).min(16384) as usize];
            }
        });
    }
}
