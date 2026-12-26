// SPDX-License-Identifier: AGPL-3.0-only

//! Above the clouds toward evening: seven banks of heaped cloud, one behind the
//! other down to the horizon, going by the quicker the nearer they are, rose and
//! lilac with pale heads toward a low sun, and a little thin cloud high up.
//!
//! In its own places a bank stands still, but for a slow sway that takes each
//! column of it up and down a little. So each is worked out on a grid as it comes
//! into sight, and kept (../drift.rs): how far below its edge a place is, which way
//! the billow there faces, and how much of the light is left it so deep in.
//!
//! A row goes along the grid, column by column at the height that the sway has it
//! at, and works out the light of each there, which depends on where the sun is. A
//! column is two points wide, and the point between two of them has the mean of
//! both. The edge alone is taken at every point, so that it is as firm as it was.
//!
//! For every sixteen points it is known from which row on a bank is there, and from
//! which on it covers them. So of what nearer banks hide nothing is worked out, and
//! most points have only one to do.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use crate::drift::{self, Drift, Lies, Places, high_cloud, part15, reach, sixteens};
use crate::eights::Held;
use crate::eights::cloudnine::{self as rows, Ahead, BANKS, Banks, Place, Sky};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far apart the columns of a bank's grid are at the most, and its rows, from
/// the farthest bank on: what is far away is small.
const ACROSS: f32 = 2.5;
const DOWN: [f32; BANKS] = [1.25, 1.25, 1.25, 2.5, 2.5, 2.5, 2.5];
/// The highest that a billow comes above its bank's level, for its size, and how far
/// the sway takes it.
const HIGHEST: f32 = 2.1;
const SWAY: f32 = 0.1;

/// The high cloud: how large its places are in noise, how quickly it goes, how much
/// noise it begins at and how much further on it has all there is of it, and down to
/// where there is any.
const HIGH: [f64; 2] = [0.0032, 0.02];
const HIGH_GOES: f64 = 0.005;
const THINS: [f32; 2] = [0.52, 0.33];
const LOWEST: f32 = 0.34 * H;

/// Where the sun is, and how much of the page's slide and of the wheel's turning it
/// goes with; and how far the pages can take it.
const SUN: V2 = v2(596.0, 122.0);
const SUN_SLIDES: f32 = 0.05;
const SUN_GOES: f32 = 40.0;

/// A bank, from the farthest on: how large its billows are, how far down it lies, how
/// quickly it goes, and how much of the page's slide and the wheel's turning it goes
/// with.
struct Bank {
    near: f32,
    size: f32,
    level: f32,
    pace: f32,
    slides: [f32; 2],
}

impl Bank {
    fn new(b: usize) -> Bank {
        let near = b as f32 / 6.0;
        Bank { near, size: 25.0 + 92.0 * near * near, level: 150.0 + 262.0 * near.powf(1.35), pace: 1.6 + 17.0 * near * near, slides: [0.08 + 0.9 * near, 0.3 * near] }
    }
}

/// What is worked out of a bank so far, and where its columns begin, which goes for
/// so many rows.
struct Kept {
    cells: Arc<Drift<Place>>,
    edges: Arc<Drift<[i16; 2]>>,
    of: Range<i64>,
}

/// All that is kept, on grids whose places are so far apart: a first frame of half
/// the size has the same ones as those after it.
struct Grids {
    apart: [f32; 1 + BANKS],
    banks: [Kept; BANKS],
    high: Arc<Drift<u8>>,
}
static KEPT: Mutex<Option<Grids>> = Mutex::new(None);

/// What there is of the sun at every eighth point about the screen, as far as the
/// pages and the wheel can take it: its glow, the light it throws over everything,
/// and which way it lies. `aside` and `above` are how many of them there are before
/// the screen's first point and row.
struct Sunlight {
    aside: usize,
    above: usize,
    wide: usize,
    all: Vec<[i16; 4]>,
}
static SUNLIGHT: Once<(u32, u32), Sunlight> = Once::new();

impl Sunlight {
    fn new(from: V2, step: f32, across: usize, lines: usize) -> Sunlight {
        let eight = 8.0 * step;
        let (aside, above) = ((SUN_GOES / eight) as usize + 2, (70.0 * SUN_SLIDES / step) as usize + 2);
        let wide = aside + across / 8 + 4;
        let of = |n: usize| {
            let to = SUN - from - v2(((n % wide) as f32 - aside as f32) * eight, ((n / wide) as f32 - above as f32) * step);
            let far = to.length();
            let toward = (to.x + 0.001) / (to + v2(0.001, -0.001)).length();
            let over = 0.62 / (toward * toward + 1.0).sqrt();
            [0.75 * (-far / 120.0).exp(), (-far / 190.0).exp(), toward * over, over].map(part15)
        };
        Sunlight { aside, above, wide, all: (0..wide * (lines + 2 * above)).map(of).collect() }
    }

    /// What there is of it in a row, for a sun that has gone so far, and how far the
    /// first point is past the first of these.
    fn row(&self, n: usize, gone: V2, step: f32) -> (&[[i16; 4]], f32) {
        let rows = self.all.len() / self.wide;
        let row = (n as f32 + self.above as f32 - gone.y / step + 0.5).clamp(0.0, rows as f32 - 1.0) as usize;
        let from = (self.aside as f32 - gone.x / (8.0 * step)).clamp(0.0, self.aside as f32 + 1.0);
        (&self.all[row * self.wide + from as usize..][..self.wide - self.aside - 2], from.fract())
    }
}

struct Frame {
    banks: Banks,
    high: Lies<u8>,
    /// How many rows of the screen the high cloud has.
    lines: usize,
    sunlight: Arc<Sunlight>,
    held: Arc<Held>,
    top: f32,
}

/// How many points wide a column of the grids is: two, but where the screen's own
/// points are far apart.
fn wide(step: f32) -> usize {
    if step < 1.8 { 2 } else { 1 }
}

pub fn prepare(stage: &Stage) -> Prep {
    let (t, pan) = (f64::from(stage.time), stage.pan);
    let from = stage.to_sonora(0.5, 0.5);
    let step = stage.to_sonora(1.0, 0.0).x - stage.to_sonora(0.0, 0.0).x;
    let wide = wide(step);
    let (across, lines) = (sixteens(stage.screen.0 as usize), stage.screen.1 as usize);
    // (Rows are whole points apart, or as far as they are at the most.)
    let apart = |most: f32| if step < most { step * (most / step).round() } else { most };
    let column = step * wide as f32;
    let bottom = from.y + lines as f32 * step;

    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = [column; 1 + BANKS];
    for (all, down) in all[1..].iter_mut().zip(DOWN) {
        *all = apart(down);
    }
    let columns = reach(across, wide) + 32;
    if kept.as_ref().is_none_or(|kept| kept.apart != all) {
        let banks = std::array::from_fn(|b| {
            let Bank { near, size, level, slides, .. } = Bank::new(b);
            // From the highest billow to the bottom of the screen, wherever the wheel is.
            let rows = ((bottom - level + 70.0 * slides[1] + (HIGHEST + SWAY) * size + 7.0 * (1.0 - near)) / all[1 + b]) as usize + 24;
            Kept { cells: Arc::new(Drift::new(columns, rows, |_| true)), edges: Arc::new(Drift::new(columns, 1, |_| true)), of: 0..0 }
        });
        let high = Arc::new(Drift::new(columns, (LOWEST / apart(ACROSS)) as usize + 8, |&of| of > 0));
        if kept.replace(Grids { apart: all, banks, high }).is_none() {
            keeping(&KEPT);
        }
    }
    let kept = kept.as_mut().expect("it was just made");

    let c = &stage.c;
    let foot = c[1].mix(c[3], 0.4);
    let mut banks = Banks::new(across, lines, wide);
    for b in (0..BANKS).rev() {
        let Bank { near, size, level, pace, slides } = Bank::new(b);
        let (kept, down) = (&mut kept.banks[b], all[1 + b]);
        // How far along the bank the first point is, for its size, and which of its
        // columns that is.
        let along = (f64::from(from.x + slides[0] * pan.x) + t * f64::from(pace)) / f64::from(size) + 13.0 * b as f64 + f64::from(stage.own(b as f32).x);
        let on = f64::from(column) / f64::from(size);
        let first = (along / on).floor();
        // The row that the screen's first one is at, where a column is swayed as far
        // up as it goes.
        let at = f64::from((from.y - level - slides[1] * pan.y - SWAY * size) / down);
        let on_down = f64::from(step / down);
        let columns = first as i64..first as i64 + banks.columns() as i64;
        // All its rows down to where nearer banks hide it, there and wherever else the
        // wheel can bring it.
        let more = slides[1] * (70.0 + pan.y) + SUN_SLIDES * (70.0 - pan.y);
        let last = at + on_down * banks.until() as f64 + f64::from((2.0 * SWAY * size + more) / down);
        let rows = -(HIGHEST * size / down) as i64 - 4..((last as i64 + 3) / 8 + 1) * 8;
        let ahead = Ahead { number: b as f32, across: on, down: f64::from(down / size) };
        Drift::reach(&mut kept.cells, [columns.clone(), rows], |columns, row, out| rows::bank(&ahead, columns, row, out));
        if kept.of != kept.cells.rows() {
            kept.of = kept.cells.rows();
            kept.edges = Arc::new(Drift::new(reach(across, wide) + 32, 1, |_| true));
        }
        let cells = kept.cells.clone();
        Drift::reach(&mut kept.edges, [columns.clone(), 0..1], |columns, _, out| rows::edges(&cells, size, columns, out));
        let (turn, most) = (((t * 0.09 + first * on * 0.8 + 2.0 * b as f64) % f64::from(TAU)) as f32, SWAY * size / down * 65536.0);
        let sways = (0..banks.columns()).map(|n| (most * (1.0 - (turn + n as f32 * (on * 0.8) as f32).fsin())).max(0.0) as i32);
        let over = rows::Over { column: first as i64, past: (along / on - first) as f32, at, on: on_down, sways: sways.collect() };
        banks.put(&cells, &kept.edges, over, size, ([c[4], c[3], c[2], foot], 0.4 * (1.0 - near) * (1.0 - near)));
    }

    // The high cloud, as far down as there is any.
    let high = [column, apart(ACROSS)].map(f64::from);
    let own = stage.own(4.0);
    let begins = [(f64::from(own.x) - t * HIGH_GOES) / HIGH[0], f64::from(own.y) / HIGH[1]];
    let over = [0, 1].map(|k| drift::Over::new((f64::from([from.x, from.y][k]) + begins[k]) / high[k], f64::from(step) / high[k]));
    let few = (((LOWEST - from.y) / step) as usize + 1).clamp(1, lines);
    let columns = over[0].all(across).start;
    let places = Places::sizes([0.0; 2], [HIGH[0] * high[0], 0.0], [0.0, HIGH[1] * high[1]]);
    Drift::reach(&mut kept.high, [columns..columns + reach(across, wide) as i64, over[1].all(few)], |columns, row, out| high_cloud(&places, THINS, columns, row, out));
    let high = Lies::new(&kept.high, over, wide, across);

    let sunlight = SUNLIGHT.get(stage.screen, || Sunlight::new(from, step, across, lines));
    prepared(Frame { banks, high, lines: few, sunlight, held: Held::of(stage), top: from.y })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let n = max((row.y - frame.top) / row.step + 0.5, 0.0) as usize;
    let (y, c) = (row.y / H, &stage.c);
    let gone = stage.pan * SUN_SLIDES;
    let (sun, past) = frame.sunlight.row(n, gone, row.step);
    let sky = Sky {
        plain: c[0].mix(c[1], smoothstep(-0.05, 0.42, y)),
        warm: c[5],
        cloud: c[2],
        most: if n < frame.lines { 0.55 * smoothstep(0.34, 0.05, y) } else { 0.0 },
        disc: v3(1.0, 0.99, 0.94),
        spark: v3(0.12, 0.1, 0.06),
        from: v2(row.x, row.y) - SUN - gone,
        sun,
        past,
    };
    rows::row(stage, &frame.banks, &sky, (&frame.high, n.min(frame.lines - 1)), n, &frame.held, row);
}
