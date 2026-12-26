// SPDX-License-Identifier: AGPL-3.0-only

//! Thin lines, drawn once a frame into the rows they cross.
//!
//! A line a pixel or two wide is quickest gone along from its one end to its
//! other, a column of pixels at a time (a row, where it is steep), as there
//! is little to work out from one to the next. Each pixel it touches is put
//! down in a list for its row: where it is, which line's, and how much of
//! the line is there. A row then has only to go through its list
//! (`Whole::dots`).

use std::sync::{Mutex, PoisonError};

use crate::glsl::*;
use crate::kept::keeping;
use crate::{Row, Stage};

/// The way an angle points, as long as one.
#[inline(always)]
pub fn way(angle: f32) -> V2 {
    let (sin, cos) = angle.fsin_cos();
    v2(cos, sin)
}

/// A place or a way, turned as far as another way is.
#[inline(always)]
pub fn turned(v: V2, by: V2) -> V2 {
    v2(v.x * by.x - v.y * by.y, v.y * by.x + v.x * by.y)
}

/// The pixels of a frame, as places among them: a pixel's middle is at whole
/// numbers, the first one's at nothing.
#[derive(Clone, Copy)]
pub struct Grid {
    from: V2,
    pub over: f32,
    pub wide: usize,
    pub high: usize,
}

impl Grid {
    /// By the first pixel of any row, how far on the next is, and how many
    /// there are.
    pub fn new(stage: &Stage, x: f32, step: f32, wide: usize) -> Grid {
        let (top, end) = (stage.to_sonora(0.0, 0.0).y, stage.to_sonora(0.0, stage.screen.1 as f32).y);
        Grid { from: v2(x, top + 0.5 * step), over: 1.0 / step, wide, high: ((end - top) / step + 0.5) as usize }
    }

    /// For the frame a row is of.
    pub fn of(stage: &Stage, row: &Row) -> Grid {
        Grid::new(stage, row.x, row.step, row.rgba.len() / 4)
    }

    /// Every second pixel of every second row, and one more at the ends.
    pub fn half(&self) -> Grid {
        Grid { from: self.from, over: 0.5 * self.over, wide: self.wide.div_ceil(2) + 1, high: self.high.div_ceil(2) + 1 }
    }

    #[inline(always)]
    pub fn at(&self, p: V2) -> V2 {
        (p - self.from) * self.over
    }

    /// Where a pixel is, and what row.
    #[inline(always)]
    pub fn to_sonora(&self, x: f32, y: f32) -> V2 {
        self.from + v2(x, y) * (1.0 / self.over)
    }

    /// Which row is at a height.
    pub fn row(&self, y: f32) -> usize {
        (((y - self.from.y) * self.over + 0.5) as usize).min(self.high - 1)
    }

    /// Whether nothing within so many pixels of any place between two is on
    /// the screen.
    #[inline(always)]
    pub fn misses(&self, low: V2, high: V2, reach: f32) -> bool {
        high.x < -reach || high.y < -reach || low.x > self.wide as f32 + reach || low.y > self.high as f32 + reach
    }
}

/// How much of a line there is by how far from its middle, for every so many
/// parts of a pixel, as a `Dot` has it.
pub struct Across {
    reach: f32,
    much: Vec<u32>,
}

/// How many of those parts there are to a pixel.
const FINE: f32 = 128.0;

impl Across {
    /// Given how far it is seen, and how much there is so far from it, both
    /// in Sonora's pixels.
    pub fn new(grid: &Grid, reach: f32, of: impl Fn(f32) -> f32) -> Across {
        let reach = reach * grid.over;
        let much = (0..(reach * FINE) as usize + 1).map(|i| ((of((i as f32 + 0.5) / (FINE * grid.over)) * 4095.0 + 0.5) as u32).min(4095) << 20).collect();
        Across { reach, much }
    }
}

/// A pixel a line touches, in a row: which it is in the lowest 11 bits, the
/// line's ink above these, and in the upper 12 how much of the line is there.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Dot(u32);

impl Dot {
    /// Which line's it is, or what it is drawn with: up to 511.
    #[inline(always)]
    pub fn ink(self) -> usize {
        (self.0 >> 11 & 0x1ff) as usize
    }
}

/// Those of a row, all of them within the so many pixels it has.
#[derive(Clone, Copy)]
pub struct Dots<'a> {
    pub all: &'a [Dot],
    pub wide: usize,
}

/// The lines of a frame.
pub struct Lines {
    pub grid: Grid,
    rows: Vec<Vec<Dot>>,
}

/// The lists of frames that are over, to be filled again.
static DONE: Mutex<Vec<Vec<Vec<Dot>>>> = Mutex::new(Vec::new());

/// A piece of a line between two places: how far down it is by how far
/// across (or the other way round, if it is `steep`), and how much nearer a
/// place is to it than it is straight down to it. Both are for its first end,
/// and how much they change from there.
struct Piece {
    steep: bool,
    from: f32,
    to: f32,
    at: [f32; 4],
    lean: f32,
    leaning: f32,
}

impl Piece {
    /// From one place to another, setting out one way and coming in another
    /// (each as long as one).
    #[inline(always)]
    fn new(a: V2, way_a: V2, b: V2, way_b: V2) -> Piece {
        let d = b - a;
        let steep = d.y.abs() > d.x.abs();
        let aside = |v: V2| if steep { v.yx() } else { v };
        let (a, d, way_a, way_b) = (aside(a), aside(d), aside(way_a), aside(way_b));
        // Neither end is taken for steeper than one across to four down.
        let sign = if d.x < 0.0 { -1.0 } else { 1.0 };
        let (out, back) = (max(way_a.x * sign, 0.24), max(way_b.x * sign, 0.24));
        let all = 1.0 / (d.x * out * back);
        let over = all * out * back;
        let (first, last, mean) = (way_a.y * sign * back * d.x * all, way_b.y * sign * out * d.x * all, d.y * over);
        let (lean_a, lean_b) = (way_a.x.abs(), way_b.x.abs());
        // Halfway round a turn it is not as steep as the two ends would say.
        let more = 0.08 * (lean_a + lean_b) * (1.0 - way_a.dot(way_b));
        Piece {
            steep,
            from: a.x,
            to: a.x + d.x,
            at: [a.y, first, (3.0 * mean - 2.0 * first - last) * over, (first + last - 2.0 * mean) * over * over],
            lean: lean_a + more,
            leaning: (lean_b - lean_a) * over,
        }
    }
}

impl Lines {
    pub fn new(grid: Grid) -> Lines {
        assert!(grid.wide <= 0x800);
        let mut rows = DONE.lock().unwrap_or_else(PoisonError::into_inner).pop().unwrap_or_default();
        rows.iter_mut().for_each(Vec::clear);
        rows.resize_with(grid.high, Vec::new);
        Lines { grid, rows }
    }

    /// What touches the row at a height, in the order it was drawn.
    pub fn row(&self, y: f32) -> Dots<'_> {
        Dots { all: &self.rows[self.grid.row(y)], wide: self.grid.wide }
    }

    /// A line that goes on from place to place.
    pub fn pen<'a>(&'a mut self, across: &'a Across, ink: usize) -> Pen<'a> {
        Pen { lines: self, across, ink: (ink as u32) << 11, was: None, piece: None }
    }

    /// The columns (or rows) of a piece from one up to another.
    #[inline(always)]
    fn draw(&mut self, across: &Across, ink: u32, piece: &Piece, from: f32, to: f32) {
        let (from, to) = if from < to { (from, to) } else { (to, from) };
        let whole = |v: f32| { let i = v as i32; if (i as f32) < v { i + 1 } else { i } };
        let (wide, high) = (self.grid.wide, self.grid.high);
        let (from, to) = (whole(max(from, 0.0)), whole(min(to, if piece.steep { high } else { wide } as f32)));
        if from >= to {
            return;
        }
        // From here on in whole numbers, of which a pixel is 65536 (and what
        // it goes on by 256 times finer), and all of a line's lean 32768.
        let u = from as f32 - piece.from;
        let [at, first, second, third] = piece.at;
        let whole = |v: f32| (v * 16777216.0) as i32;
        let mut step = whole(first + second * (2.0 * u + 1.0) + third * (3.0 * u * (u + 1.0) + 1.0));
        let (mut more, still_more) = (whole(2.0 * second + 6.0 * third * (u + 1.0)), whole(6.0 * third));
        let mut at = ((at + u * (first + u * (second + u * third))) * 65536.0) as i32;
        let lean = piece.lean + u * piece.leaning;
        let (mut half, less) = ((across.reach * (3.0 - 2.0 * lean) * 65536.0) as i32, (across.reach * 2.0 * piece.leaning * 65536.0) as i32);
        let (mut lean, leaning) = ((lean * 32768.0) as i32, (piece.leaning * 32768.0) as i32);
        let much = &across.much[..];
        for n in from as usize..to as usize {
            let (first, last) = ((at - half + 0xffff) >> 16, (at + half) >> 16);
            let mut off = (first << 16) - at;
            if piece.steep {
                let row = &mut self.rows[n];
                for x in first..=last {
                    let much = much.get((((off.abs() >> 8) * lean) >> 16) as usize).map_or(0, |v| *v);
                    if much != 0 && (x as usize) < wide {
                        row.push(Dot(much | ink | x as u32));
                    }
                    off += 65536;
                }
            } else {
                for y in first..=last {
                    let much = much.get((((off.abs() >> 8) * lean) >> 16) as usize).map_or(0, |v| *v);
                    if much != 0 && (y as usize) < high {
                        self.rows[y as usize].push(Dot(much | ink | n as u32));
                    }
                    off += 65536;
                }
            }
            at += step >> 8;
            // (Past the last point these can be more than there is room for.)
            step = step.wrapping_add(more);
            more = more.wrapping_add(still_more);
            lean += leaning;
            half -= less;
        }
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        let mut done = DONE.lock().unwrap_or_else(PoisonError::into_inner);
        if done.len() < 8 {
            // (It has no room before the first, or after all was let go of.)
            if done.capacity() == 0 {
                keeping(&DONE);
            }
            done.push(std::mem::take(&mut self.rows));
        }
    }
}

/// A line being drawn.
pub struct Pen<'a> {
    lines: &'a mut Lines,
    across: &'a Across,
    ink: u32,
    was: Option<(V2, V2)>,
    piece: Option<Piece>,
}

impl Pen<'_> {
    /// On to a place, among the grid's, where the line goes this way (as
    /// long as one).
    #[inline(always)]
    pub fn go(&mut self, at: V2, way: V2) {
        let Some((from, from_way)) = self.was else {
            self.was = Some((at, way));
            return;
        };
        // (A step too short to have a direction is none.)
        if (at - from).dot(at - from) < 1e-4 {
            return;
        }
        self.was = Some((at, way));
        // Nothing of it is seen if both ends are past the same edge.
        if self.lines.grid.misses(from.min(at), from.max(at), 2.0 * self.across.reach + 2.0) {
            self.piece = None;
            return;
        }
        let piece = Piece::new(from, from_way, at, way);
        // Where it goes over from columns to rows, both run on a little, as
        // there would be a gap on the outer side.
        let on = 0.9 * self.across.reach;
        let ahead = |piece: &Piece| if piece.to > piece.from { on } else { -on };
        let mut start = piece.from - ahead(&piece);
        if let Some(before) = &self.piece {
            if before.steep == piece.steep && (before.to > before.from) == (piece.to > piece.from) {
                start = piece.from;
            } else {
                self.lines.draw(self.across, self.ink, before, before.to, before.to + ahead(before));
            }
        }
        self.lines.draw(self.across, self.ink, &piece, start, piece.to);
        self.piece = Some(piece);
    }

    /// Take it off the paper: the next place is where it is put down again.
    pub fn lift(&mut self) {
        self.was = None;
        self.piece = None;
    }
}

impl Drop for Pen<'_> {
    /// The end of it, a little further on than the last place.
    fn drop(&mut self) {
        if let Some(piece) = self.piece.take() {
            let on = 0.9 * self.across.reach;
            self.lines.draw(self.across, self.ink, &piece, piece.to, piece.to + if piece.to > piece.from { on } else { -on });
        }
    }
}
