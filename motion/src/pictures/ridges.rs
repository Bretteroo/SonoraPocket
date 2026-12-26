// SPDX-License-Identifier: AGPL-3.0-only

//! Hills one behind another on a still morning, each paler than the one
//! before it, and mist lying in the valleys between and moving a little;
//! thin cloud going over high up, and now and then a few birds crossing,
//! low over the far hills.
//!
//! Only the outlines of the hills, the edge of the sun, and the birds are
//! not soft. So the sky, and each hill with the mist on it, is worked out
//! once a frame at every fourth pixel each way, as it is shown, and a pixel
//! is what is between (../spread.rs). A row goes by eight columns at a time:
//! they are of the nearest hill that covers them all, or of the sky, and
//! where an outline goes through them that is laid over it.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along::{self, Fields};
use crate::glsl::*;
use crate::spread::{Grid, Looks, adding};
use crate::{H, Prep, PrepareFn, Row, SHOWN_STEPS, Stage, W, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Morning>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How many hills there are, and how many of them the birds are in front of.
const HILLS: usize = 5;
const FAR: usize = 2;
/// How far to either side of a hill's outline it is soft, as a part of the
/// screen, and how far below that its mist begins.
const SOFT: f32 = 0.003;
const MIST: f32 = 0.01;
/// How far from its middle the sun ends, and from where on it is less.
const SUN: (f32, f32) = (34.0, 31.0);
/// How many columns a row is gone along by.
const COLUMNS: usize = 8;

/// A bird far off, seen from the side: two wings from a point, their tips
/// rising and falling.
struct Bird {
    at: V2,
    flap: f32,
    size: f32,
}

impl Bird {
    fn covers(&self, p: V2) -> f32 {
        let d = p - self.at;
        let x = d.x.abs() / self.size;
        let wing = d.y + self.size * (0.55 * self.flap * x - 0.22 * x * x);
        smoothstep(0.9, 0.2, wing.abs()) * step(x, 1.0)
    }
}

/// What is soft as it is shown at the places of a grid, whose first row of
/// pixels is so far down the screen.
struct Layer {
    grid: Grid,
    from: usize,
    all: Vec<i16>,
}

impl Layer {
    /// For the rows of pixels it is seen in. `of` lays the light at a row of
    /// places, which is so far down.
    fn new(grid: Grid, looks: &Looks, rows: Range<usize>, mut of: impl FnMut(f32, &mut [V3])) -> Layer {
        let first = rows.start / grid.down;
        let high = rows.end.max(rows.start + 1).div_ceil(grid.down) - first + 2;
        let grid = Grid { y: grid.y + first as f32 * grid.on.y, high, ..grid };
        let (mut light, mut all) = (vec![V3::ZERO; grid.wide], vec![0; 3 * grid.wide * high]);
        for (y, row) in grid.rows().zip(all.chunks_mut(3 * grid.wide)) {
            of(y, &mut light);
            looks.row(&light, row);
        }
        Layer { grid, from: first * grid.down, all }
    }

    /// Fill a stretch of a row of pixels, from a column on.
    fn stretch(&self, n: usize, from: usize, rgba: &mut [u8]) {
        self.grid.stretch(&self.all, n - self.from, from / self.grid.across, rgba);
    }
}

struct Hill {
    /// How far down its top is in each column, as a part of the screen.
    top: Vec<f32>,
    /// Where any of it begins and where all of it does, in each eight of them
    /// and in all.
    ends: Vec<(f32, f32)>,
    end: (f32, f32),
    /// The light of its rock, and how that is shown.
    rock: [i32; 3],
    shown: [u8; 4],
    layer: Layer,
}

/// One frame of it.
struct Morning {
    sky: Layer,
    /// Where the middle of the sun is, and its light under the cloud that goes
    /// over it, as if it were everywhere.
    sun: V2,
    disk: Layer,
    hills: Vec<Hill>,
    birds: [Bird; 5],
    /// The box around the birds, outside which none of them shows.
    flock: (V2, V2),
    feathers: [i32; 3],
}

/// As much of a light as the bound leaves, by 16384ths.
fn parts(s: &Stage, c: V3) -> [i32; 3] {
    let c = s.bound(c) * SHOWN_STEPS as f32;
    [c.x, c.y, c.z].map(|v| (v as i32).clamp(0, SHOWN_STEPS as i32))
}

/// The columns of a row from one place across to another.
fn columns(row: &Row, from: f32, to: f32) -> Range<usize> {
    let many = row.rgba.len() / 4;
    let at = |x: f32| ((x - row.x) / row.step).ceil().clamp(0.0, many as f32) as usize;
    at(from)..at(to).max(at(from))
}

impl Morning {
    fn new(s: &Stage, row: &Row) -> Morning {
        let (t, fields, looks) = (s.time, Fields::new(s), Looks::of(s, 2.0));
        let (many, rows) = (row.rgba.len() / 4, (H / row.step).round() as usize);
        // (About 5 of Sonora's units apart. A stretch of a row can begin at
        // any eight columns, and takes more places for that.)
        let apart = if row.step > 1.5 { [2, 2] } else if row.step > 0.75 { [4, 4] } else { [8, 8] };
        let grid = Grid::new(row, rows, apart, 8);
        let grid = Grid { wide: grid.wide + 8, ..grid };
        // The rows of pixels between two places down the screen.
        let within = |from: f32, to: f32| {
            let at = |y: f32| (y * H / row.step).clamp(0.0, rows as f32);
            (at(from) - 0.5).max(0.0) as usize..(at(to) + 0.5).ceil() as usize
        };
        let ends = |tops: &[f32]| {
            let (low, high) = tops.iter().fold((f32::MAX, f32::MIN), |(low, high), top| (min(low, *top), max(high, *top)));
            (low - SOFT, high + SOFT)
        };

        // How far down each hill's top is at the places across the grid.
        let tops: [_; HILLS] = std::array::from_fn(|i| {
            let f = i as f32;
            let near = f / 4.0;
            let size = (1.5 + 1.1 * near) / W;
            let from = (grid.x + (0.12 + 0.88 * near) * s.pan.x) * size + t * (0.0016 + 0.005 * near) + 7.0 * f + s.own(f).x;
            let (mut top, mut fine) = (vec![0.0; grid.wide], vec![0.0; grid.wide]);
            fields.fbm3(v2(from * 1.4, f * 3.1), v2(grid.on.x * size * 1.4, 0.0), &mut top);
            fields.noise(v2(from * 11.0, f), v2(grid.on.x * size * 11.0, 0.0), &mut fine);
            let deep = 0.2 * (1.3 - 0.5 * near);
            top.iter_mut().zip(fine).for_each(|(top, fine)| *top = 0.4 + 0.115 * f + deep * (*top - 0.5) + 0.014 * fine);
            top
        });
        let all = tops.each_ref().map(|top| ends(top));

        // The sun crosses the right half of the sky as the song goes on, and
        // never comes left of the middle. Thin cloud high up goes over slowly,
        // drawn out by the wind.
        let sun = v2(440.0 + 300.0 * s.page[3], 118.0 - 56.0 * (std::f32::consts::PI * s.page[3]).fsin());
        let empty = || vec![0.0; grid.wide];
        let (mut much, mut other) = (empty(), empty());
        let cloud = |y: f32, out: &mut [f32]| {
            let y = y / H;
            let high = 0.55 * (1.0 - smoothstep(0.12, 0.42, y));
            if high <= 0.0 {
                return out.fill(0.0);
            }
            along::soft(5, v2((grid.x + 0.08 * s.pan.x) / 340.0 - t * 0.006, y * 7.0) + s.own(9.0), v2(grid.on.x / 340.0, 0.0), out);
            along::smooth(0.55, 0.82, out);
            out.iter_mut().for_each(|cloud| *cloud *= high);
        };
        let sky = Layer::new(grid, &looks, within(0.0, all[0].1), |y, light| {
            light.fill(s.c[0].mix(s.c[1], smoothstep(0.0, 0.7, y / H)));
            along::far(v2(grid.x, y) - sun, v2(grid.on.x, 0.0), &mut much);
            much.iter_mut().for_each(|far| *far *= -1.0 / 150.0);
            along::exp(&mut much);
            along::add(light, s.c[5] * 0.5, &much);
            cloud(y, &mut much);
            along::lay(light, s.c[4], &much);
        });
        let disk = Layer::new(grid, &looks, within((sun.y - SUN.0) / H, (sun.y + SUN.0) / H), |y, light| {
            light.fill(s.c[5]);
            cloud(y, &mut much);
            along::lay(light, s.c[4], &much);
        });

        let mut mist = empty();
        let hills = tops.iter().enumerate().map(|(i, tops)| {
            let f = i as f32;
            let rock = s.c[2].mix(s.c[3], f / 4.0);
            // The mist drifts along each valley, curls on itself, and rises
            // and settles a little.
            let deep = 0.17 + 0.05 * (t * (0.11 + 0.03 * f) + 2.0 * f).fsin();
            let layer = Layer::new(grid, &looks, within(all[i].0, all.get(i + 1).map_or(1.0, |next| next.1)), |y, light| {
                let (x, y, on) = (grid.x / W, y / H, grid.on.x / W);
                light.fill(rock);
                if y <= all[i].0 + MIST {
                    return;
                }
                along::soft(3, v2(x * 2.4 + t * (0.026 + 0.012 * f), 5.0 * f + 3.0 * y - t * 0.02), v2(2.4 * on, 0.0), &mut much);
                along::soft(3, v2(x * 5.0 - t * (0.03 + 0.01 * f), 9.0 * f + 7.0 * y), v2(5.0 * on, 0.0), &mut other);
                mist.iter_mut().zip(tops).for_each(|(mist, top)| *mist = y - top);
                along::smooth(MIST, deep, &mut mist);
                much.iter_mut().zip(&other).for_each(|(much, other)| *much = clamp(0.16 + 0.496 * *much + 0.248 * other, 0.0, 0.8));
                along::by(&mut mist, &much);
                along::lay(light, s.c[4], &mist);
            });
            let mut top = vec![0.0; many];
            along::between(&tops[1..], grid.across, &mut top);
            let shown = adding().pixel(s.bound(rock));
            Hill { ends: top.chunks(COLUMNS).map(ends).collect(), top, end: all[i], rock: parts(s, rock), shown, layer }
        }).collect();

        // A few birds crossing, right to left, once every minute or so.
        let trip = fract(t / 75.0 + s.own(5.0).x);
        let lead = v2(W + 80.0 - trip * (W + 260.0) + 0.2 * s.pan.x, 150.0 + 18.0 * (t * 0.13).fsin());
        let birds = std::array::from_fn(|k| {
            let n = k as f32;
            let aside = (n - 2.0).abs();
            let down = (aside * 7.0 + 3.0 * (t * 0.3 + 2.0 * n).fsin()) * if n < 2.0 { -0.6 } else { 0.6 };
            Bird { at: lead + v2(aside * 15.0 + 4.0 * (t * 0.4 + n).fsin(), down), flap: (t * 6.5 + n * 1.9).fsin(), size: 5.0 + 0.6 * hash1(n) }
        });
        // A wing reaches no further than its size across, and its tip rises or
        // falls by less than its size.
        let reach = |b: &Bird| s2(b.size + 1.0);
        let flock = birds.iter().fold((s2(f32::MAX), s2(f32::MIN)), |(low, high), b| (low.min(b.at - reach(b)), high.max(b.at + reach(b))));
        Morning { sky, sun, disk, hills, birds, flock, feathers: parts(s, s.c[3] * 0.75) }
    }

    /// The disk of the sun in a row, only where there is `sky`.
    fn sun(&self, n: usize, row: &mut Row, sky: impl Fn(usize) -> bool) {
        let down = row.y - self.sun.y;
        let half = SUN.0 * SUN.0 - down * down;
        if half <= 0.0 {
            return;
        }
        let half = half.sqrt();
        let columns = columns(row, self.sun.x - half, self.sun.x + half);
        let first = columns.start / COLUMNS * COLUMNS;
        let mut light = vec![0; 4 * (columns.end.max(first) - first)];
        self.disk.stretch(n, first, &mut light);
        for i in columns.filter(|i| sky(*i)) {
            let (light, pixel) = (&light[4 * (i - first)..][..4], &mut row.rgba[4 * i..][..4]);
            let far = v2(row.x + i as f32 * row.step - self.sun.x, down).length();
            if far <= SUN.1 {
                pixel.copy_from_slice(light);
            } else {
                pixel.copy_from_slice(&adding().pixel(adding().light(pixel).mix(adding().light(light), smoothstep(SUN.0, SUN.1, far))));
            }
        }
    }

    fn birds(&self, row: &mut Row, seen: impl Fn(usize) -> bool) {
        let (low, high) = self.flock;
        if row.y > low.y && row.y < high.y {
            for i in columns(row, low.x, high.x).filter(|i| seen(*i)) {
                let p = v2(row.x + i as f32 * row.step, row.y);
                let much = self.birds.iter().fold(0.0, |most: f32, bird| most.max(bird.covers(p)));
                adding().mix(&mut row.rgba[4 * i..][..3], &self.feathers, (0.85 * 32768.0 * much) as i32);
            }
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let morning = s.prepared::<Frame>().0.get_or_init(|| Morning::new(s, row));
    let (n, y, many) = ((row.y / row.step) as usize, row.y / H, row.rgba.len() / 4);
    // The nearest hill that covers the whole row, counted from one, or
    // nothing if there is sky in it; and then that behind each eight columns.
    // Only a hill that begins or ends in the row has to be looked at closely.
    let hills = &morning.hills;
    let whole = hills.iter().rposition(|hill| y >= hill.end.1).map_or(0, |i| i + 1);
    let mut behind = vec![whole; many.div_ceil(COLUMNS)];
    let part = |i: usize| i >= whole && y > hills[i].end.0;
    for i in (0..HILLS).filter(|i| part(*i)) {
        behind.iter_mut().zip(&hills[i].ends).filter(|(_, ends)| y >= ends.1).for_each(|(behind, _)| *behind = i + 1);
    }
    let mut from = 0;
    for run in behind.chunk_by(|a, b| a == b) {
        let to = (from + run.len() * COLUMNS).min(many);
        let layer = if run[0] == 0 { &morning.sky } else { &hills[run[0] - 1].layer };
        layer.stretch(n, from, &mut row.rgba[4 * from..4 * to]);
        from = to;
    }
    if whole == 0 {
        morning.sun(n, row, |i| behind[i / COLUMNS] == 0);
    }
    for i in 0..HILLS {
        if i == FAR && whole <= FAR {
            morning.birds(row, |i| behind[i / COLUMNS] <= FAR);
        }
        if !part(i) {
            continue;
        }
        let hill = &hills[i];
        for (eight, _) in hill.ends.iter().enumerate().filter(|(eight, ends)| y > ends.0 && behind[*eight] <= i) {
            // (So near its outline there is no mist to speak of.)
            let columns = eight * COLUMNS..((eight + 1) * COLUMNS).min(many);
            for (pixel, top) in row.rgba[4 * columns.start..4 * columns.end].chunks_mut(4).zip(&hill.top[columns]) {
                let v = (y - top) * (0.5 / SOFT) + 0.5;
                if v >= 1.0 {
                    pixel.copy_from_slice(&hill.shown);
                } else if v > 0.0 {
                    adding().mix(&mut pixel[..3], &hill.rock, (v * v * (3.0 - 2.0 * v) * 32768.0) as i32);
                }
            }
        }
    }
}
