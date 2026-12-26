// SPDX-License-Identifier: AGPL-3.0-only

//! The northern lights over a line of hills: three curtains, green at the
//! hem and violet above, each a fold of light with rays in it, and stars
//! behind.
//!
//! A curtain is the same all along but for how high its hem is and how strong
//! its rays are, so what one is from there up is kept, and the sky is worked
//! out from it once a frame at every other pixel across and every fourth
//! down, as it is shown (../eights/lights.rs). A pixel is what is between.
//! The hills and where the stars are stand still until the wheel turns, and
//! are kept: for each row, which of its pixels have what of either.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::eights::lights::{CURTAINS, Column, Hung, Sky};
use crate::glsl::*;
use crate::kept::Once;
use crate::spread::{Grid, Looks, adding};
use crate::{H, Prep, PrepareFn, Row, SHOWN_STEPS, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Night>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How large one of the picture's own measures is on Sonora's screen, whose
/// middle they are counted from.
const UNIT: f32 = 225.0;

/// A curtain: how the sky is stretched for it, where it is moved to, its own
/// time and seed, and how bright it is.
struct Curtain {
    stretch: f32,
    shift: V2,
    pace: f32,
    seed: f32,
    bright: f32,
}

const HANGING: [Curtain; CURTAINS] = [
    Curtain { stretch: 1.0, shift: v2(0.0, 0.0), pace: 1.0, seed: 0.0, bright: 0.9 },
    Curtain { stretch: 0.8, shift: v2(0.4, -0.14), pace: 1.2, seed: 1.7, bright: 0.6 },
    Curtain { stretch: 1.3, shift: v2(-0.2, 0.22), pace: 0.8, seed: 3.3, bright: 0.5 },
];

impl Curtain {
    /// Where its hem is at a place across the sky, and the strength of its
    /// rays there.
    fn fold(&self, across: f32, time: f32, own: f32) -> (f32, f32) {
        let (t, seed) = (time * self.pace, self.seed);
        let x = across * self.stretch + self.shift.x + seed * 3.1 + own;
        let hem = -0.3 + 0.22 * (x * 1.1 + t * 0.21 + seed * 5.0).fsin() + 0.14 * (x * 2.7 - t * 0.16 + seed).fsin() + 0.3 * (noise(v2(x * 0.7 + seed * 9.0, t * 0.08)) - 0.5);
        let rays = (0.4 + 0.6 * noise(v2(x * 9.0 + 2.5 * hem, t * 0.22 + seed * 7.0))) * (0.72 + 0.28 * noise(v2(x * 31.0 + seed, t * 0.45)));
        (hem, rays)
    }
}

/// The green and the violet light of a curtain so far above its hem.
fn hung(y: f32) -> [f32; 2] {
    let light = smoothstep(-0.03, 0.07, y) * (-2.4 * y.max(0.0)).exp();
    let violet = smoothstep(0.08, 0.8, y);
    [light * (1.0 - violet), light * violet]
}

/// How far to either side of the line of the hills it is soft, how large a
/// star's square is, and how far a star goes out in it.
const SOFT: f32 = 0.006;
const SQUARE: f32 = 6.0;
const STAR: f32 = 0.3;

/// How the pixels lie: the first, how far apart they are, how many there are
/// across and down, and how far what is nearest has slid.
#[derive(Clone, Copy, PartialEq)]
struct Lie {
    x: f32,
    step: f32,
    many: usize,
    rows: usize,
    pan: V2,
    seed: f32,
}

/// A pixel of a star: which one, and how much of its light, by 16384ths.
struct Dot {
    x: u16,
    star: u16,
    much: i16,
}

/// A star: where it is from the first square of the sky on, how quickly it
/// twinkles, and where in that it begins.
struct Star {
    at: V2,
    pace: f32,
    turn: f32,
}

/// The stars of so many squares, row after row, and which each row has.
struct Stars {
    all: Vec<Star>,
    rows: Vec<Range<usize>>,
}

/// What stands still: the pixels of each row that are all hill, those on the
/// edge of one with how much of it there is, and those of stars.
struct Still {
    stars: Arc<Stars>,
    hills: Vec<Range<usize>>,
    edges: Vec<(usize, f32)>,
    dots: Vec<Dot>,
    /// Which of each a row has.
    rows: Vec<[Range<usize>; 3]>,
    /// How many rows have any sky.
    sky: usize,
}

impl Still {
    fn new(s: &Stage, lie: Lie) -> Still {
        type Key = ([i32; 2], [i32; 2], f32);
        static STARS: Once<Key, Stars> = Once::new();
        let Lie { x, step, many, rows, pan, seed } = lie;
        let slid = pan * 0.12;
        // The first square there is, and how many.
        let square = |v: f32| (v / SQUARE).floor() as i32;
        let first = [square(x + slid.x), square(slid.y)];
        let count = [square(x + many as f32 * step + slid.x) - first[0] + 1, square(H + slid.y) - first[1] + 1];
        let stars = STARS.get((first, count, seed), || Stars::new(first, count, seed));
        let far = s.own(2.0).x;
        let ridge: Vec<f32> = (0..many).map(|i| {
            let far = (x + i as f32 * step - 400.0) / UNIT + 0.5 * pan.x / UNIT + far;
            -0.74 + 0.16 * (fbm3(v2(far * 1.3, 3.0)) - 0.5) + 0.018 * noise(v2(far * 26.0, 1.0))
        }).collect();
        let highest = ridge.iter().fold(f32::MIN, |a, b| a.max(*b));
        let mut still = Still { stars, hills: Vec::new(), edges: Vec::new(), dots: Vec::with_capacity(4096), rows: Vec::with_capacity(rows), sky: rows };
        for n in 0..rows {
            let y = (n as f32 + 0.5) * step;
            let high = (UNIT - y) / UNIT;
            let before = [still.hills.len(), still.edges.len(), still.dots.len()];
            // How much of a pixel is hill.
            let land = |i: usize| (ridge[i] + SOFT - high) / (2.0 * SOFT);
            let any = high < highest + SOFT;
            if any {
                let mut from = None;
                for i in 0..=many {
                    let much = if i < many { land(i) } else { 0.0 };
                    if much >= 1.0 {
                        from.get_or_insert(i);
                        continue;
                    }
                    if let Some(from) = from.take() {
                        still.hills.push(from..i);
                    }
                    if much > 0.0 {
                        still.edges.push((i, smoothstep(0.0, 1.0, much)));
                    }
                }
                if still.hills.last().is_some_and(|run| *run == (0..many)) {
                    still.sky = still.sky.min(n);
                }
            }
            // A star never leaves its square, and goes out toward the hills.
            let (row, bright) = ((y + slid.y) / SQUARE - first[1] as f32, 0.22 * smoothstep(-0.7, 0.3, high) * SHOWN_STEPS as f32);
            for star in still.stars.rows.get(row as usize).cloned().unwrap_or_default() {
                let at = still.stars.all[star].at;
                let down = row - at.y;
                let wide = STAR * STAR - down * down;
                if wide <= 0.0 {
                    continue;
                }
                // Where its middle is, and how far it goes to either side, in pixels.
                let (middle, wide) = (((first[0] as f32 + at.x) * SQUARE - slid.x - x) / step, wide.sqrt() * SQUARE / step);
                for i in (middle - wide).ceil().max(0.0) as usize..((middle + wide).floor() + 1.0).clamp(0.0, many as f32) as usize {
                    let off = (i as f32 - middle) * step / SQUARE;
                    let much = smoothstep(STAR, 0.0, v2(off, down).length()) * bright * if any { 1.0 - smoothstep(0.0, 1.0, land(i)) } else { 1.0 };
                    if much >= 1.0 {
                        still.dots.push(Dot { x: i as u16, star: star as u16, much: much as i16 });
                    }
                }
            }
            still.rows.push([before[0]..still.hills.len(), before[1]..still.edges.len(), before[2]..still.dots.len()]);
        }
        still
    }
}

impl Stars {
    fn new(first: [i32; 2], count: [i32; 2], seed: f32) -> Stars {
        let mut all = Vec::with_capacity((count[0] * count[1] / 10) as usize);
        let rows = (0..count[1]).map(|j| {
            let before = all.len();
            all.extend((0..count[0]).filter_map(|i| {
                let square = v2((first[0] + i) as f32, (first[1] + j) as f32);
                let h = hash22(square + seed);
                (h.x >= 0.93).then(|| Star { at: v2(i as f32, j as f32) + (0.3 + 0.4 * hash22(square + 7.0)), pace: 0.5 + 1.4 * h.y, turn: 40.0 * h.x })
            }));
            before..all.len()
        }).collect();
        Stars { all, rows }
    }
}

/// One frame of it.
struct Night {
    sky: Sky,
    still: Arc<Still>,
    /// The light of the hills across the screen, and how it is shown.
    snow: Vec<V3>,
    shown: Vec<u8>,
    /// How bright each star is, of 32768.
    twinkle: Vec<i32>,
}

/// The color of the stars, in 32768ths.
const HUE: [i32; 3] = [19_661, 22_282, 26_214];

impl Night {
    fn new(s: &Stage, row: &Row) -> Night {
        static STILL: Once<Lie, Still> = Once::new();
        static HUNG: Once<(f32, usize), Hung> = Once::new();
        let (t, rows, many) = (s.time, (H / row.step).round() as usize, row.rgba.len() / 4);
        let lie = Lie { x: row.x, step: row.step, many, rows, pan: s.pan, seed: s.seed };
        let still = STILL.get(lie, || Still::new(s, lie));
        // (About 2.5 of Sonora's units apart across, and 5 down.)
        let apart = if row.step > 1.5 { [2, 2] } else if row.step > 0.75 { [2, 4] } else { [4, 8] };
        let grid = Grid::new(row, still.sky.max(1), apart, 8);
        // (A curtain is never seen from higher above its hem than this.)
        let hung = HUNG.get((grid.on.y, rows), || Hung::new(grid.on.y / UNIT, Grid::new(row, rows, apart, 8).high, 2.4, hung));
        // A new song, and the lights flare before they settle to it.
        let flare = 1.0 + 0.7 * s.mv[3];
        let all: f32 = HANGING.iter().map(|curtain| curtain.bright).sum();
        let (across, top, own) = (0.25 * s.pan.x / UNIT, (UNIT - grid.y - 0.12 * s.pan.y) / UNIT, s.own(1.0).x);
        let columns: Vec<_> = grid.columns().map(|x| {
            let folds = HANGING.each_ref().map(|curtain| {
                let (hem, rays) = curtain.fold((x - 400.0) / UNIT + across, t, own);
                (top + curtain.shift.y - hem, rays * curtain.bright / all)
            });
            Column::new(&hung, folds)
        }).collect();
        let colors = [s.c[2], s.c[3]].map(|c| c * (all * flare));
        let most = s.c[0].max(s.c[1]) + colors[0].max(colors[1]);
        let looks = Looks::of(s, most.x.max(most.y).max(most.z));
        let sky = Sky::new(grid, &looks, &hung, &columns, |y| s.c[1].mix(s.c[0], smoothstep(-0.95, 0.7, (UNIT - y) / UNIT)), colors);
        // The lights on the snow of the hills, faintly.
        let snow: Vec<_> = (0..many).map(|i| {
            let x = (row.x + i as f32 * row.step - 400.0) / UNIT;
            s.c[4] + (s.c[2] + s.c[3]) * (0.06 * (0.5 + 0.5 * noise(v2(x * 3.0, t * 0.1))))
        }).collect();
        let shown = snow.iter().flat_map(|light| adding().pixel(s.bound(*light))).collect();
        let twinkle = still.stars.all.iter().map(|star| ((0.6 + 0.4 * (t * star.pace + star.turn).fsin()) * 32767.0) as i32).collect();
        Night { sky, still, snow, shown, twinkle }
    }
}

/// A light as it was before the bound (`Stage::bound`).
fn unbound(s: &Stage, c: V3) -> V3 {
    let day = s.look[3] >= 0.5;
    let (c, most) = if day { (s3(1.0) - c, 1.0 - s.look[0]) } else { (c, s.look[0]) };
    let (l, knee) = (luma(c), 0.55 * most);
    // (Where next to nothing is left of it, it can't be told how much it was.)
    let c = if l > knee { c * ((knee - (most - knee) * (1.0 - (l - knee) / (most - knee)).max(0.02).ln()) / l) } else { c };
    if day { s3(1.0) - c } else { c }
}

pub fn row(s: &Stage, row: &mut Row) {
    let night = s.prepared::<Frame>().0.get_or_init(|| Night::new(s, row));
    let (n, still, adding) = ((row.y / row.step) as usize, &*night.still, adding());
    let [hills, edges, dots] = still.rows[n].clone();
    if n < still.sky {
        night.sky.row(n, row.rgba);
        for (i, much) in &still.edges[edges] {
            let pixel = &mut row.rgba[4 * i..][..4];
            pixel.copy_from_slice(&adding.pixel(s.bound(unbound(s, adding.light(pixel)).mix(night.snow[*i], *much))));
        }
        for dot in &still.dots[dots] {
            adding.put(&mut row.rgba[4 * usize::from(dot.x)..][..3], i32::from(dot.much) * night.twinkle[usize::from(dot.star)] >> 15, &HUE);
        }
    }
    for run in &still.hills[hills] {
        let run = 4 * run.start..4 * run.end;
        row.rgba[run.clone()].copy_from_slice(&night.shown[run]);
    }
}
