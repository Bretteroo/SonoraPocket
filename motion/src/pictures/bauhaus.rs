// SPDX-License-Identifier: AGPL-3.0-only

//! Bauhaus: a wall of printed squares, each with a plain shape on it, which
//! turn a quarter round now and then, one at a time.
//!
//! A square is at rest for all but a second or so in ten or more, and looks
//! then as it did in the last frame. So each row is kept as it was painted,
//! with how many turns each of its squares had made, and only those in their
//! turn, or that have ended one since, are painted again. The look of a shape
//! goes by how far a place is from the middle of a circle, or from a line:
//! that is looked up, and gives a step on the way from one ink to another.
//! For a circle it is looked up by the square of the distance, which goes on
//! along a row by adding alone.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const TILE: f32 = 90.0;
/// How soft an edge is, to each side of it, a square being 1 across.
const SOFT: f32 = 0.9 / TILE;

/// How much there is of what has an edge, so far outside it.
#[inline(always)]
fn soft(out: f32) -> f32 {
    let v = clamp(0.5 - out * (0.5 / SOFT), 0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// What is printed on a square.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// A quarter of a circle, and one inside it.
    Quarter,
    /// Two halves of one, back to back.
    Halves,
    /// A circle of two halves.
    Disk,
    /// Four bars.
    Bars,
    /// The square itself in two, from corner to corner.
    Corners,
    /// A leaf: where two quarters cross.
    Leaf,
    Ring,
}

/// How many steps there are from one ink to another, and how many inks that
/// makes: a first way, and a second.
const STEPS: usize = 32;
const WAY: usize = STEPS + 1;
/// How many places a shape is looked up by.
const FINE: usize = 4096;
/// The square of the farthest there is from a corner, and from the middle of a
/// circle that is not in one.
const FROM_CORNER: f32 = 2.1;
const FROM_MIDDLE: f32 = 0.54;

/// Which ink there is, for each shape.
static LOOKS: LazyLock<[[u8; FINE]; 7]> = LazyLock::new(|| {
    let step = |much: f32| (much * STEPS as f32 + 0.5) as u8;
    let second = |much: f32| WAY as u8 + step(much);
    [Shape::Quarter, Shape::Halves, Shape::Disk, Shape::Bars, Shape::Corners, Shape::Leaf, Shape::Ring].map(|shape| {
        from_fn(|n| {
            let at = (n as f32 + 0.5) / FINE as f32;
            let r = (at * shape.reach()).sqrt();
            match shape {
                Shape::Quarter if r < 0.75 => second(soft(r - 0.5)),
                Shape::Quarter | Shape::Leaf => step(soft(r - 1.0)),
                Shape::Halves => step(soft(r - 0.5)),
                Shape::Disk => step(soft(r - 0.42)),
                Shape::Bars => step(soft(((at - 0.5).abs() - 0.25) / 4.0)),
                Shape::Corners => step(soft((at - 0.5) * shape.reach() * 0.7071)),
                Shape::Ring if r < 0.155 => second(soft(r - 0.1)),
                Shape::Ring => step(soft((r - 0.31).abs() - 0.1)),
            }
        })
    })
});

impl Shape {
    /// What it is looked up by, at the most.
    const fn reach(self) -> f32 {
        match self {
            Shape::Quarter | Shape::Leaf => FROM_CORNER,
            Shape::Halves | Shape::Disk | Shape::Ring => FROM_MIDDLE,
            Shape::Bars => 0.25,
            Shape::Corners => 2.1,
        }
    }

    /// The middle of the circle that counts at a place.
    #[inline(always)]
    fn middle(self, u: V2) -> V2 {
        match self {
            Shape::Quarter => v2(-0.5, 0.5),
            Shape::Halves => v2(0.0, if u.y > 0.0 { 0.5 } else { -0.5 }),
            Shape::Leaf => if u.x > u.y { v2(-0.5, 0.5) } else { v2(0.5, -0.5) },
            _ => V2::ZERO,
        }
    }

    /// A number that goes evenly along a row, and is nothing where the one
    /// half of the shape goes over into the other.
    #[inline(always)]
    fn halves(self, u: V2) -> f32 {
        match self {
            Shape::Halves => u.y,
            Shape::Leaf => u.x - u.y,
            Shape::Disk => u.x,
            _ => 1.0,
        }
    }
}

struct Square {
    left: f32,
    top: f32,
    shape: Shape,
    /// How many turns it has made, and whether it is still in the last.
    turns: i32,
    turning: bool,
    /// How it stands: the cosine and the sine, larger for being smaller as it
    /// turns.
    way: V2,
    inks: [V3; 2 * WAY],
    /// Its paper and its two inks.
    plain: [V3; 3],
    board: V3,
    /// How much paler it is as it turns.
    pale: f32,
}

struct Frame {
    kept: Arc<Kept<V3>>,
    /// For each square in a row, the turns it was painted at.
    turns: Arc<Kept<i32>>,
    /// The tooth of the paper, which lies still.
    paper: Arc<Kept<f32>>,
    slid: V2,
    squares: Vec<Square>,
    /// The first row of them there is, and how many there are in each.
    first: i32,
    across: usize,
    veil: Same,
}

static KEPT: Keeper<V3> = Keeper::new();
static TURNS: Keeper<i32> = Keeper::new();
static PAPER: Keeper<f32> = Keeper::new();
/// Not painted at all, or while it was turning.
const NONE: i32 = i32::MIN;

pub fn prepare(s: &Stage) -> Prep {
    let slid = 0.35 * s.pan + v2(40.0, 0.0);
    let cell = |p: V2| ((p + slid) * (1.0 / TILE)).floor();
    let (low, high) = (cell(s.to_sonora(0.0, 0.0)), cell(s.to_sonora(s.screen.0 as f32, s.screen.1 as f32)));
    let across = (high.x - low.x) as usize + 1;
    let squares = (0..across * ((high.y - low.y) as usize + 1))
        .map(|n| Square::new(s, low + v2((n % across) as f32, (n / across) as f32), slid))
        .collect();
    prepared(Frame {
        kept: KEPT.take(s),
        turns: TURNS.take(s),
        paper: PAPER.take(s),
        slid,
        squares,
        first: low.y as i32,
        across,
        veil: Same::default(),
    })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let many = strip.col.len();
    let at = [s.pan.x, s.pan.y];
    let mut kept = frame.kept.row(&strip, at, 1e-3, |all| all.resize(many, V3::ZERO));
    let mut turns = frame.turns.list(&strip, at, frame.across, NONE);
    // Printed on a paper with some tooth, the ink a little uneven.
    let paper = frame.paper.row(&strip, [0.0; 2], 1.0, |all| {
        all.resize(many, 0.0);
        along::Fields::new(s).noise(v2(strip.x, strip.y) * 0.7, v2(strip.step * 0.7, 0.0), all);
        all.iter_mut().for_each(|tooth| *tooth = 0.985 + 0.03 * *tooth);
    });
    let down = floor((strip.y + frame.slid.y) * (1.0 / TILE)) as i32 - frame.first;
    for (square, turns) in frame.squares.iter().skip(down.max(0) as usize * frame.across).zip(turns.iter_mut()) {
        if !square.turning && *turns == square.turns {
            continue;
        }
        *turns = if square.turning { NONE } else { square.turns };
        let pixels = strip.within(square.left, square.left + TILE);
        if pixels.is_empty() {
            continue;
        }
        square.paint(&strip, &mut kept[pixels.clone()], &paper[pixels.clone()], pixels.start);
    }
    strip.col.copy_from_slice(&kept);
    // It fades toward the song's words, where there is no list.
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.62 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

/// The part of some pixels where a number that goes evenly along them, from
/// what it is at the first of all, is more than nothing, and the part where it
/// is not.
fn sides(pixels: &Range<usize>, v: f32, on: f32) -> [Range<usize>; 2] {
    let (from, to) = (pixels.start, pixels.end);
    let turn = if on == 0.0 { if v > 0.0 { from } else { to } } else { (ceil(-v / on).max(0.0) as usize).clamp(from, to) };
    if on < 0.0 { [from..turn, turn..to] } else { [turn..to, from..turn] }
}

fn ceil(v: f32) -> f32 {
    -floor(-v)
}

impl Square {
    fn new(s: &Stage, g: V2, slid: V2) -> Square {
        let (h, k) = (hash22(g + floor(s.seed)), hash22(g + 31.0));
        // Its turns: one every dozen seconds or so, taken quickly, with a
        // little overshoot, and at rest between.
        let apart = 9.0 + 9.0 * h.y;
        let when = s.time / apart + 7.0 * h.x;
        let turns = floor(when);
        let part = min(fract(when) * apart / 1.1, 1.0);
        let turning = part < 1.0;
        // (At rest it stands just so, whichever way it is.)
        let way = if turning {
            let ease = (1.0 - part).powi(3) * (part * 5.5).cos();
            let (sin, cos) = (-1.570_796_3 * (modf(turns, 4.0) - ease)).sin_cos();
            v2(cos, sin)
        } else {
            [v2(1.0, 0.0), v2(0.0, -1.0), v2(-1.0, 0.0), v2(0.0, 1.0)][turns as i32 as usize & 3]
        };
        // A square in its turn is a little smaller, or its corners would run
        // into the next.
        let lift = if part <= 0.999 { (3.141_592_7 * part).sin() } else { 0.0 };
        let ink = |k: f32| s.c[if k < 0.24 { 1 } else if k < 0.48 { 2 } else if k < 0.72 { 3 } else if k < 0.86 { 5 } else { 0 }];
        let paper = if k.x >= 0.62 { s.c[0].mix(s.c[4], 0.9) } else { s.c[0] };
        let (one, mut two) = (ink(hash2(g + 5.0)), ink(hash2(g + 9.0)));
        if (one - two).length() < 0.05 {
            two = s.c[0];
        }
        let shape = match h.x * 8.0 {
            kind if kind < 1.6 => Shape::Quarter,
            kind if kind < 2.8 => Shape::Halves,
            kind if kind < 3.9 => Shape::Disk,
            kind if kind < 5.0 => Shape::Bars,
            kind if kind < 6.1 => Shape::Corners,
            kind if kind < 7.1 => Shape::Leaf,
            _ => Shape::Ring,
        };
        let inks = from_fn(|n| {
            let much = (n % WAY) as f32 * (1.0 / STEPS as f32);
            match shape {
                Shape::Corners | Shape::Leaf => one.mix(two, much),
                _ if n < WAY => paper.mix(one, much),
                Shape::Quarter => one.mix(two, much),
                Shape::Disk => paper.mix(one, much).mix(two, much),
                _ => paper.mix(two, much),
            }
        });
        Square {
            left: g.x * TILE - slid.x,
            top: g.y * TILE - slid.y,
            shape,
            turns: turns as i32,
            turning,
            way: way * (1.0 / (1.0 - 0.16 * lift)),
            inks,
            plain: [paper, one, two],
            board: s.c[4] * (0.9 - 0.14 * lift),
            pale: 0.05 * lift,
        }
    }

    /// Paint what a row has of it, `first` being the number of the first pixel.
    fn paint(&self, strip: &Strip, all: &mut [V3], paper: &[f32], first: usize) {
        let f = v2(strip.at(first) - self.left, strip.y - self.top) * (1.0 / TILE) - 0.5;
        let u = v2(self.way.x * f.x - self.way.y * f.y, self.way.y * f.x + self.way.x * f.y);
        let on = self.way * (strip.step / TILE);
        // The pixels that are so far in from its edges.
        let many = all.len();
        let inside = |half: f32| {
            let [left, _] = sides(&(0..many), u.x + half, on.x);
            let [_, right] = sides(&left, u.x - half, on.x);
            let [top, _] = sides(&right, u.y + half, on.y);
            sides(&top, u.y - half, on.y)[1].clone()
        };
        let (all_of_it, flat) = (inside(0.5 + SOFT), inside(0.5 - SOFT));
        let (all_of_it, flat) = if flat.is_empty() { (all_of_it.clone(), all_of_it.end..all_of_it.end) } else { (all_of_it, flat) };
        // The edge of the square, seen only as it turns: the board under it,
        // in its shade.
        for i in (0..all_of_it.start).chain(all_of_it.end..many) {
            all[i] = self.board * paper[i];
        }
        for i in (all_of_it.start..flat.start).chain(flat.end..all_of_it.end) {
            let u = u + on * i as f32;
            let there = soft(max(u.x.abs(), u.y.abs()) - 0.5);
            all[i] = (self.board.mix(self.look(u), there) * paper[i]).mix(s3(1.0), self.pale * there);
        }
        // From where the one half of a shape goes over into the other, all is
        // looked up another way.
        let [one, two] = sides(&flat, self.shape.halves(u), self.shape.halves(on));
        for pixels in [one, two] {
            if !pixels.is_empty() {
                self.fill(u, on, pixels, all, paper);
            }
        }
        if self.shape == Shape::Disk {
            let [near, _] = sides(&flat, u.x + SOFT, on.x);
            for i in sides(&near, u.x - SOFT, on.x)[1].clone() {
                all[i] = self.look(u + on * i as f32) * paper[i];
            }
        }
        if self.pale > 0.0 {
            all[flat].iter_mut().for_each(|col| *col = *col * (1.0 - self.pale) + self.pale);
        }
    }

    /// Some pixels all in one half of the shape, by where the first of all is.
    fn fill(&self, u: V2, on: V2, pixels: Range<usize>, all: &mut [V3], paper: &[f32]) {
        let shape = self.shape;
        let (start, last) = (u + on * pixels.start as f32, u + on * (pixels.end - 1) as f32);
        let whole = |v: f32| ((v * 2_147_483_648.0) as i32 as u32) << 1;
        // What it is looked up by, how much that goes on, and how much more
        // each time.
        let (mut at, mut more, much_more) = match shape {
            Shape::Bars => (whole(fract(4.0 * start.x)), whole(4.0 * on.x), 0),
            Shape::Corners => (whole((start.x + start.y) / shape.reach() + 0.5), whole((on.x + on.y) / shape.reach()), 0),
            _ => {
                let from = start - shape.middle(0.5 * (start + last));
                let over = 1.0 / shape.reach();
                (whole(from.dot(from) * over), whole((2.0 * from.dot(on) + on.dot(on)) * over), whole(2.0 * on.dot(on) * over))
            }
        };
        let (looks, inks) = (&LOOKS[shape as usize], &self.inks[self.second(0.5 * (start + last))..]);
        for (col, paper) in all[pixels.clone()].iter_mut().zip(&paper[pixels]) {
            *col = inks[usize::from(looks[(at >> 20) as usize])] * *paper;
            (at, more) = (at.wrapping_add(more), more.wrapping_add(much_more));
        }
    }

    /// Where its inks begin: these have another in their other half.
    #[inline(always)]
    fn second(&self, u: V2) -> usize {
        if matches!(self.shape, Shape::Halves | Shape::Disk) && self.shape.halves(u) <= 0.0 { WAY } else { 0 }
    }

    /// What there is at one place.
    fn look(&self, u: V2) -> V3 {
        let shape = self.shape;
        let at = match shape {
            Shape::Bars => fract(4.0 * u.x),
            Shape::Corners => (u.x + u.y) / shape.reach() + 0.5,
            _ => {
                let from = u - shape.middle(u);
                from.dot(from) / shape.reach()
            }
        };
        let look = usize::from(LOOKS[shape as usize][((at * FINE as f32) as usize).min(FINE - 1)]);
        if shape == Shape::Disk {
            let [paper, one, two] = self.plain;
            let much = look as f32 * (1.0 / STEPS as f32);
            return paper.mix(one, much).mix(two, min(much, soft(u.x)));
        }
        self.inks[self.second(u) + look]
    }
}
