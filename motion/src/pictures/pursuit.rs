// SPDX-License-Identifier: AGPL-3.0-only

//! Pursuit: a plane of triangles, in each of them another a little smaller
//! and turned a little, and another in that, down to its middle, as the paths
//! of three who each run after the next would have it. All of it is drawn in
//! lines of light, along which brighter ones run inward.
//!
//! Once a frame, every triangle's three sides are worked out as lines. What a
//! row crosses of one triangle holds what it crosses of the next, so a row
//! goes inward from triangle to triangle, and lists which stretch of it is
//! lit by which side: from inside, up to where another side is nearer, and
//! from outside, up to the triangle around it. Then it is lit by all of them
//! at once (../beams.rs).

use crate::beams::{Beam, Glow, Side, Stretch};
use crate::glsl::*;
use crate::lines::{Grid, turned, way};
use crate::whole::Before;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The side of the largest triangles, how high one is as a part of that, and
/// how far all of them are turned.
const SIDE: f32 = 236.0;
const HIGH: f32 = 0.866_025_4;
const TURNED: f32 = 0.1;
/// How far from its middle a line is seen as one.
const NEAR: f32 = 2.9;
/// The least light that is seen, of all there is.
const LEAST: f32 = 3.5e-5;

/// A place across, in 4096ths of a pixel: where it is on the row through the
/// middle of the triangle, and how much further on each row after that.
#[derive(Clone, Copy)]
struct Slant {
    at: i32,
    on: i32,
}

impl Slant {
    /// Given how far down that row is from the very middle.
    fn new(at: f32, on: f32, down: f32) -> Slant {
        let on = on.clamp(-800.0, 800.0);
        Slant { at: ((at + on * down) * 4096.0) as i32, on: (on * 4096.0) as i32 }
    }

    #[inline(always)]
    fn at(self, down: i32) -> i32 {
        self.at + down * self.on
    }
}

/// One triangle: where a row crosses its sides, from the one that is the most
/// to the left to the one that is the most to the right.
struct Triangle {
    sides: [Slant; 3],
    /// Where the first and the second side are as near as each other, and the
    /// second and the third, and the first and the third.
    even: [Slant; 3],
    /// How far from each side its glow is seen, along a row.
    reach: [i32; 3],
    /// Whether the second is one to come in by, too, or to go out by.
    enters: bool,
}

/// A triangle of the plane: the row through its middle, and which of the
/// triangles are in it, itself the first of them.
struct Cell {
    row: i32,
    first: usize,
    end: usize,
}

struct Drawn {
    cells: Vec<Cell>,
    triangles: Vec<Triangle>,
    /// How each side of each of them lights a row.
    sides: Vec<Side>,
    beam: Beam,
    glow: Glow,
    wide: usize,
}

struct Frame(Before<Drawn, 1>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(Before::new()))
}

fn draw(s: &Stage, grid: &Grid) -> Drawn {
    let step = 1.0 / grid.over;
    // (A stretch can begin as far as two points past where its glow is seen.)
    let beam = Beam::new(|far| (-far * step / 5.0).exp(), 48.0 / step + 4.0, |far| (-(far * step) * (far * step)).exp(), NEAR / step);
    let mut drawn = Drawn { cells: Vec::new(), triangles: Vec::new(), sides: Vec::new(), beam, glow: Glow::new(grid.wide, grid.high), wide: grid.wide };
    // Where a place of the plane of triangles is on the screen: `on` counts
    // from the middle one, in lengths of a side.
    let plane = |on: V2| grid.at(turn(on * SIDE, -TURNED) + v2(400.0, 225.0) - s.pan * 0.4);
    let far = SIDE * 0.6 * grid.over;
    for (v, u) in (-3..=3).flat_map(|v| (-5..=5).map(move |u| (v as f32, u as f32))) {
        for up in [true, false] {
            let third = if up { 1.0 / 3.0 } else { 2.0 / 3.0 };
            // (Sonora counts from twenty rows further on.)
            let (across, down) = (u + 10.0 + third, v + 20.0 + third);
            let at = v2(across + 0.5 * down, down * HIGH);
            let middle = plane(at - v2(1.0, HIGH) * 20.0);
            if !grid.misses(middle, middle, far) {
                cell(s, grid, at, middle, up, &mut drawn);
            }
        }
    }
    drawn
}

/// All triangles in one of the plane's.
fn cell(s: &Stage, grid: &Grid, at: V2, middle: V2, up: bool, drawn: &mut Drawn) {
    let t = s.time;
    let wave = (0.42 * t - 1.6 * (at - v2(1.0, HIGH) * 20.0).length()).sin();
    let turning = 0.062 + 0.15 * (0.5 + 0.5 * wave);
    let less = 0.5 / (1.047_197_6 - turning).cos();
    let on = way(if up { turning } else { -turning });
    let lit = 1.0 + 0.5 * s.mv[3];
    let begun = 0.2 * t + 0.31 * hash2(at);
    let fade = (-1.0 / (5.0 * grid.over)).exp();
    let row = floor(middle.y);
    let down = row - middle.y;
    let mut facing = turned(v2(if up { 1.0 } else { -1.0 }, 0.0), way(-TURNED));
    let mut size = 1.0;
    let first = drawn.triangles.len();
    for i in 0..32 {
        let thick = smoothstep(0.8, 5.0, SIDE * size * (1.0 - less) * HIGH / 3.0);
        let go = fract(begun - 0.045 * i as f32);
        let run = (-6.0 * go).exp() + (-24.0 * (1.0 - go)).exp();
        let k = 1.0 - size;
        let ink = if k < 0.33 { s.c[4].mix(s.c[3], k * 3.0) } else if k < 0.7 { s.c[3].mix(s.c[2], (k - 0.33) * 2.7) } else { s.c[2].mix(s.c[1], (k - 0.7) * 3.3) } * (lit * thick);
        let brightest = max(ink.x, max(ink.y, ink.z));
        if brightest * 0.43 < LEAST {
            break;
        }
        // Straight out from each side.
        let mut out = [v2(0.0, -1.0), v2(HIGH, 0.5), v2(-HIGH, 0.5)].map(|out| turned(out, facing));
        out.sort_by(|a, b| a.x.total_cmp(&b.x));
        let from = SIDE * size * HIGH / 3.0 * grid.over;
        let over = out.map(|out| 1.0 / if out.x.abs() > 1.25e-3 { out.x } else { 1.25e-3f32.copysign(out.x) });
        let even = |a: usize, b: usize| Slant::new(middle.x, (out[a].y - out[b].y) / max(out[b].x - out[a].x, 1e-5), down);
        let glow = 0.008 + 0.02 * run;
        let reach = 5.0 * max((brightest * glow / LEAST).ln(), 0.0) * grid.over;
        drawn.triangles.push(Triangle {
            sides: std::array::from_fn(|n| Slant::new(middle.x + from * over[n], -out[n].y * over[n], down)),
            even: [even(0, 1), even(1, 2), even(0, 2)],
            reach: over.map(|over| (min(reach * over.abs(), 2000.0) * 4096.0) as i32),
            enters: out[1].x < 0.0,
        });
        drawn.sides.extend(over.map(|over| Side::new(1.0 / over, fade, ink * glow, ink * (0.13 + 0.3 * run), ink * (0.045 + 0.2 * run))));
        if size < 0.02 {
            break;
        }
        facing = turned(facing, on);
        size *= less;
    }
    // (In black there is nothing to see of any.)
    if drawn.triangles.len() > first {
        drawn.cells.push(Cell { row: row as i32, first, end: drawn.triangles.len() });
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let [drawn] = frame.0.all(|_| draw(s, &grid));
    let y = grid.row(row.y);
    let mut lit = drawn.glow.light(y, s.c[0], &drawn.beam, &drawn.sides, |y, stretches| drawn.crossed::<1>(y, stretches));
    let mut stretches = Vec::with_capacity(256);
    drawn.crossed::<0>(y, &mut stretches);
    lit.lines(&drawn.beam, &drawn.sides, &stretches);
    lit.show(s, row);
}

/// The first of a row's points, of which one is so many pixels wide (as a
/// power of two), at a place or past it.
#[inline(always)]
fn past<const TWOS: i32>(x: i32) -> i32 {
    (x + (4096 << TWOS) - 1) >> (12 + TWOS)
}

impl Drawn {
    /// List what lights a row: at every pixel, only the lines themselves, and
    /// by twos their glow.
    fn crossed<const TWOS: i32>(&self, y: usize, stretches: &mut Vec<Stretch>) {
        let wide = if TWOS > 0 { self.glow.wide() } else { self.wide } as i32;
        // Which triangles of the plane it goes through, and from where on.
        let mut through = [(0, 0); 32];
        let (mut many, mut last) = (0, 0);
        for (n, cell) in self.cells.iter().enumerate() {
            let (from, to) = self.triangles[cell.first].between(y as i32 - cell.row);
            if from < to && past::<TWOS>(to) > 0 && past::<TWOS>(from) < wide && many < through.len() {
                through[many] = (from, n);
                (many, last) = (many + 1, last.max(to));
            }
        }
        let through = &mut through[..many];
        through.sort_unstable();
        for n in 0..many {
            let to = through.get(n + 1).map_or(last, |next| next.0);
            let cell = &self.cells[through[n].1];
            let (mut from, mut to) = (past::<TWOS>(through[n].0).max(0), past::<TWOS>(to).min(wide));
            for (n, triangle) in self.triangles[cell.first..cell.end].iter().enumerate() {
                if from >= to {
                    break;
                }
                (from, to) = triangle.light::<TWOS>(y as i32 - cell.row, 3 * (cell.first + n), from, to, &self.sides, stretches);
            }
        }
    }
}

impl Triangle {
    /// Where a row comes in and goes out.
    #[inline(always)]
    fn between(&self, down: i32) -> (i32, i32) {
        let [a, b, c] = self.sides.map(|side| side.at(down));
        if self.enters { (a.max(b), c) } else { (a, b.min(c)) }
    }

    /// List what its sides light of the points from one up to another, those
    /// of the row that are within the triangle around it. Gives those that
    /// are within this one.
    #[inline(always)]
    fn light<const TWOS: i32>(&self, down: i32, side: usize, from: i32, to: i32, sides: &[Side], stretches: &mut Vec<Stretch>) -> (i32, i32) {
        let [a, b, c] = self.sides.map(|side| side.at(down));
        let mut list = |n: usize, cross: i32, from: i32, to: i32| {
            let (from, to) = if TWOS > 0 { (from.max(past::<TWOS>(cross - self.reach[n])), to.min(past::<TWOS>(cross + self.reach[n]))) } else { (from, to) };
            if from < to {
                let point = past::<TWOS>(cross).clamp(from, to);
                let off = (i64::from((point << (12 + TWOS)) - cross) * i64::from(sides[side + n].slope()) >> 12) as i32;
                stretches.push(Stretch { from: from as u16, cross: point as u16, to: to as u16, side: (side + n) as u16, off });
            }
        };
        let (one, two) = (self.even[0].at(down), self.even[1].at(down));
        if one < two {
            let (one, two) = (past::<TWOS>(one).max(from), past::<TWOS>(two).max(from));
            list(0, a, from, one.min(to));
            list(1, b, one, two.min(to));
            list(2, c, two, to);
        } else {
            let one = past::<TWOS>(self.even[2].at(down)).max(from);
            list(0, a, from, one.min(to));
            list(2, c, one, to);
        }
        let (enters, leaves) = if self.enters { (a.max(b), c) } else { (a, b.min(c)) };
        (from.max(past::<TWOS>(enters)), to.min(past::<TWOS>(leaves)))
    }
}
