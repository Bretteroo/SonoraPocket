// SPDX-License-Identifier: AGPL-3.0-only

//! What cloudnine has worked out in C (../../lanes/cloudnine.c).

use std::marker::PhantomData;
use std::ops::Range;

use super::*;
use crate::drift::{Drift, Lies, Places, ROUND, Spot, fill, pairs, part15, sides, sixteens};
use crate::glsl::{hash1, hash22, v2};

/// How many banks there are.
pub const BANKS: usize = 7;

/// What a bank has at a place of its grid: how far below its edge that is and
/// how much mist there is, which way it faces, and how much light is left it.
pub type Place = [i16; 4];

/// A bank as it is worked out: which one it is, counted from the farthest, and
/// how far one column of its grid is from the next, and one row, for how large
/// it is.
pub struct Ahead {
    pub number: f32,
    pub across: f64,
    pub down: f64,
}

/// Its own edge, and those of the smaller heads on its face: how many times as
/// large a place is there, how far along and up it is, how ragged the edge is,
/// and what its billows are made from.
const EDGES: [([f64; 3], f32, f32); 3] = [([1.0, 0.0, 0.0], 0.13, 3.0), ([2.3, 5.0, 0.5], 0.3, 23.0), ([1.9, 11.0, 1.15], 0.3, 41.0)];

#[repr(C)]
struct Billow {
    middle: [f32; 2],
    square: f32,
    over: f32,
}

impl Billow {
    /// The one so many on, with its middle counted from another on.
    fn new(k: i64, from: i64, seed: f32) -> Billow {
        let n = k as f32;
        let h = hash22(v2(n, seed));
        let size = 0.52 + 0.62 * h.x;
        let middle = [(k - from) as f32 + 0.2 + 0.6 * h.y, 0.75 * (hash1(n * 1.7 + seed) - 0.5) + 0.25 * size];
        Billow { middle, square: size * size, over: 1.0 / size }
    }
}

#[repr(C)]
struct Edge {
    billows: *const Billow,
    from: f32,
    on: f32,
    times: f32,
    up: f32,
    ragged: f32,
}

#[repr(C)]
struct Heads {
    ragged: [Places; 2],
    edge: [Edge; 3],
    on: f32,
}

/// These columns of so many rows of a bank, from one row on.
pub fn bank(of: &Ahead, columns: Range<i64>, row: i64, out: &mut [Place]) {
    let [wide, high] = sides(&columns, out);
    let place = |column: i64| column as f64 * of.across;
    let waves: Vec<i16> = columns.clone().map(|column| ((place(column) * 0.37 + f64::from(of.number)).sin() * 0.22 * 65536.0) as i16).collect();
    // The first billow of each edge that can matter to any of them, and all
    // from there to the last.
    let first = EDGES.map(|([times, along, _], ..)| (place(columns.start) * times + along - 0.2).floor() as i64 - 3);
    let billows: [Vec<Billow>; 3] = std::array::from_fn(|n| {
        let ([times, along, _], _, seed) = EDGES[n];
        let last = (place(columns.end) * times + along + 0.2).floor() as i64 + 3;
        (first[n]..=last).map(|k| Billow::new(k, first[n], seed + of.number)).collect()
    });
    let edge = std::array::from_fn(|n| {
        let ([times, along, up], ragged, _) = EDGES[n];
        Edge { billows: billows[n].as_ptr(), from: (place(columns.start) * times + along - first[n] as f64) as f32, on: (of.across * times) as f32, times: times as f32, up: up as f32, ragged }
    });
    let ragged = [0.0, 9.0].map(|from| {
        let [places] = Places::sizes([f64::from(of.number) + from; 2], [5.0 * of.across, 0.0], [0.0, -5.0 * of.down]);
        places
    });
    let heads = Heads { ragged, edge, on: -of.down as f32 };
    // SAFETY: it reads a wave for each column, and of each edge no billow
    // further from a place than the third, and writes four numbers for each
    // place.
    unsafe { sonora_cloudnine_bank(pairs().as_ptr().cast(), &heads, columns.start, row, wide, high, waves.as_ptr(), out.as_mut_ptr().cast()) }
}

/// Whether a place that is so far below a bank's edge has any of the bank, and
/// whether it has nothing else: the edge goes over within so much of it.
fn there(below: i16, edge: i16) -> [bool; 2] {
    [below > -edge - 4, below >= edge + 4]
}

/// For these columns of a bank's grid the first row that has any of it, and the
/// first from which on there is nothing else, both counted from the first row
/// there is.
pub fn edges(on: &Drift<Place>, size: f32, columns: Range<i64>, out: &mut [[i16; 2]]) {
    let edge = edge(size);
    out.fill([i16::MAX, 0]);
    let rows = on.rows();
    for (n, row) in (0..).zip(rows.clone()) {
        for (out, place) in out.iter_mut().zip(on.row(columns.start, row, (columns.end - columns.start) as usize)) {
            let [any, all] = there(place[0], edge);
            if any {
                out[0] = out[0].min(n);
            }
            if !all {
                out[1] = n + 1;
            }
        }
    }
    for out in out.iter_mut().filter(|out| i64::from(out[1]) == rows.end - rows.start) {
        out[1] = i16::MAX;
    }
}

/// How far either side of nothing the edge of a bank of such a size goes over.
fn edge(size: f32) -> i16 {
    (1.2 / size * 32768.0 + 0.5) as i16
}

/// How the points of the screen lie over a bank's grid: the column before the
/// first one, and how far past it that is; at which of its rows the first row of
/// the screen is, where a column is swayed the least, and how much further on
/// each is after that; and how much further down than that each column is swayed
/// (in 65536ths of a row).
pub struct Over {
    pub column: i64,
    pub past: f32,
    pub at: f64,
    pub on: f64,
    pub sways: Vec<i32>,
}

/// A bank for a frame. For every sixteen points it has the first row of the
/// screen that has any of it, and the first from which on it covers them.
struct Bank {
    cells: Arc<Drift<Place>>,
    ring: [i32; 3],
    sways: Vec<i32>,
    begins: Vec<i16>,
    covers: Vec<i16>,
    at: i32,
    on: i32,
    top: i32,
    past: i16,
    edge: [i16; 3],
    mist: i16,
    colors: [[i16; 4]; 4],
}

/// The banks of a frame, from the nearest on. A column of their grids is so many
/// points `wide`, and the screen has so many `lines`.
pub struct Banks {
    all: Vec<Bank>,
    until: Vec<i16>,
    lines: usize,
    wide: usize,
}

impl Banks {
    /// None yet, for rows of so many points.
    pub fn new(many: usize, lines: usize, wide: usize) -> Banks {
        Banks { all: Vec::with_capacity(BANKS), until: vec![lines as i16; many / 16], lines, wide }
    }

    /// How many columns of a bank's grid the rows read.
    pub fn columns(&self) -> usize {
        self.until.len() * 16 / self.wide + 2
    }

    /// From which row of the screen on there is nothing to be seen behind those
    /// there are so far.
    pub fn until(&self) -> usize {
        self.until.iter().copied().max().unwrap_or(0) as usize
    }

    /// The next one behind them. `edges` has where its columns begin; its colors
    /// are those of a head where it is dark, where it is rose, and where it is
    /// pale, and that of the mist at its foot, of which there is so much
    /// everywhere.
    pub fn put(&mut self, cells: &Arc<Drift<Place>>, edges: &Drift<[i16; 2]>, over: Over, size: f32, (colors, mist): ([V3; 4], f32)) {
        let many = 16 / self.wide;
        let columns = over.column..over.column + self.columns() as i64;
        let rows = cells.rows();
        let fixed = |v: f64| (v * 65536.0).round() as i32;
        let (at, on) = (fixed(over.at - rows.start as f64), fixed(over.on));
        let edges = edges.row(over.column, 0, self.columns());
        assert!(over.sways.len() == edges.len() && on > 0);
        let up = |v: i32| -(-v).div_euclid(on);
        let (mut begins, mut covers) = [(); 2].map(|()| Vec::with_capacity(whole(self.until.len()))).into();
        for (i, until) in self.until.iter_mut().enumerate() {
            // (Of all the columns that these points are between.)
            let of = i * many..(i + 1) * many + 2;
            let (edges, sways) = (&edges[of.clone()], &over.sways[of]);
            let least = sways.iter().fold(i32::MAX, |a, &b| a.min(b));
            let most = sways.iter().fold(0, |a, &b| a.max(b));
            let first = edges.iter().zip(sways).filter(|(of, _)| of[0] < i16::MAX).map(|(of, sway)| (i32::from(of[0]) - 1) * 65536 - sway).min();
            let last = edges.iter().zip(sways).map(|(of, sway)| if of[1] < i16::MAX { i32::from(of[1]) * 65536 - sway } else { i32::MAX }).fold(i32::MIN, i32::max);
            // (Above the grid there is nothing.)
            let begin = first.map_or(i32::from(i16::MAX), |first| (first - at).div_euclid(on).max(up(-at - least)).clamp(0, 32767));
            let cover = if last < i32::MAX { up(last - at).clamp(begin, 32767) } else { i32::from(i16::MAX) };
            let end = i32::from(*until) - 1;
            assert!(end < begin || i64::from((at + on * end + most) >> 16) + 1 < rows.end - rows.start, "rows that were asked for");
            begins.push(begin as i16);
            covers.push(cover as i16);
            *until = (*until).min(cover as i16);
        }
        let top = begins.iter().copied().min().unwrap_or(0);
        for of in [&mut begins, &mut covers] {
            of.resize(whole(of.len()), i16::MAX);
        }
        // (What mist there is everywhere is in the colors already.)
        let [dark, rose, pale, foot] = colors;
        let [dark, rose, pale] = [dark, rose, pale].map(|c| c.mix(foot, mist));
        let colors = [dark, rose - dark, pale, foot].map(four);
        // (Of the edge, what makes a part of one of it, and of the mist, twice
        // what there is of it at a place, which is 0.4 at the most.)
        let edge = edge(size);
        let by = 32767.0 / f32::from(2 * edge);
        let edge = [edge, by as i16, part15(by - by.floor())];
        let ring = cells.ring(&columns, &rows).map(|n| n as i32);
        self.all.push(Bank { cells: cells.clone(), ring, sways: over.sways, begins, covers, at, on, top: top.into(), past: part15(over.past), edge, mist: part15(0.45 / (1.0 - mist) / 0.8), colors });
    }
}

impl Bank {
    fn laid(&self) -> Laid<'_> {
        let ([first, wide, round], [edge, by, part]) = (self.ring, self.edge);
        Laid {
            cells: self.cells.all().as_ptr().cast(),
            sways: self.sways.as_ptr(),
            begins: self.begins.as_ptr(),
            covers: self.covers.as_ptr(),
            first,
            wide,
            round,
            at: self.at,
            on: self.on,
            top: self.top,
            past: self.past,
            edge,
            by,
            part,
            mist: self.mist,
            colors: self.colors,
            unused: 0,
            of: PhantomData,
        }
    }
}

/// A color in 16384ths, and a fourth number for company.
fn four(c: V3) -> [i16; 4] {
    [c.x, c.y, c.z, 0.0].map(|v| (v * 16384.0) as i16)
}

#[repr(C)]
struct Laid<'a> {
    cells: *const i16,
    sways: *const i32,
    begins: *const i16,
    covers: *const i16,
    first: i32,
    wide: i32,
    round: i32,
    at: i32,
    on: i32,
    top: i32,
    past: i16,
    edge: i16,
    by: i16,
    part: i16,
    mist: i16,
    colors: [[i16; 4]; 4],
    unused: i16,
    of: PhantomData<&'a Bank>,
}

/// The sky in a row: its color, and that of its warmest by the sun; the high cloud
/// and the most there is of it; the sun, the light it throws, how far the first
/// point is from it, and what there is of its light at every eighth point, from
/// some way before the first on.
pub struct Sky<'a> {
    pub plain: V3,
    pub warm: V3,
    pub cloud: V3,
    pub most: f32,
    pub disc: V3,
    pub spark: V3,
    pub from: V2,
    pub sun: &'a [[i16; 4]],
    pub past: f32,
}

#[repr(C)]
struct Above<'a> {
    high: Spot<'a>,
    sun: *const [i16; 4],
    from: [f32; 2],
    step: f32,
    past: i16,
    most: i16,
    plain: [i16; 4],
    warmer: [i16; 4],
    cloud: [i16; 4],
    disc: [i16; 4],
    spark: [i16; 4],
}

/// The row so many down of the screen; `high` is the high cloud there, or any row
/// of it where there is none.
pub fn row(stage: &Stage, banks: &Banks, sky: &Sky, (high, line): (&Lies<u8>, usize), n: usize, held: &Held, row: &mut Row) {
    let many = sixteens(row.rgba.len() / 4);
    assert!(sky.sun.len() >= many / 8 + 2 && high.reaches(many, banks.wide) && banks.until.len() == many / 16 && banks.all.len() == BANKS && n < banks.lines);
    // (In C the farthest is the first.)
    let laid: [Laid; BANKS] = std::array::from_fn(|n| banks.all[BANKS - 1 - n].laid());
    let above = Above {
        high: high.row(line),
        sun: sky.sun.as_ptr(),
        from: [sky.from.x, sky.from.y],
        step: row.step,
        past: part15(sky.past),
        most: part15(sky.most * ROUND),
        plain: four(sky.plain),
        warmer: four(sky.warm - sky.plain),
        cloud: four(sky.cloud),
        disc: four(sky.disc),
        spark: four(sky.spark),
    };
    let bound = bound(stage, held);
    let mut room = Vec::<i16>::with_capacity(11 * many + 80 + 4 * (many / 8 + 1) + 2 * whole(many / 16));
    // SAFETY: each bank has all the columns and rows it is asked for at any
    // sixteen points and row of the screen (Banks::put sees to it), the sky as
    // many as it takes for so many points, there is room for what it works
    // out, and it writes four bytes for each point.
    fill(row.rgba, |rgba| unsafe { sonora_cloudnine(shown_table().as_ptr(), &bound, laid.as_ptr(), &above, n as i32, (banks.wide == 2) as i32, many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) });
}

unsafe extern "C" {
    fn sonora_cloudnine_bank(pairs: *const i16, of: *const Heads, column: i64, row: i64, wide: i32, high: i32, waves: *const i16, out: *mut i16);
    fn sonora_cloudnine(shown: *const u8, bound: *const Bound, banks: *const Laid, sky: *const Above, row: i32, twice: i32, n: i32, room: *mut i16, rgba: *mut u8);
}
