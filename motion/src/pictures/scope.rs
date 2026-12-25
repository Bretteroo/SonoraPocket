// SPDX-License-Identifier: AGPL-3.0-only

//! The face of an oscilloscope: one beam drawing the figure two notes make
//! together, the figure turning as the notes drift apart, over the lines the
//! tube is ruled with.

use crate::glsl::*;
use super::WY;
use crate::Stage;
use crate::{Prep, PrepareFn};

use std::sync::Arc;

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

const PI: f32 = 3.14159265;

/// A turn's sine and cosine, kept as a pair.
#[derive(Clone, Copy, Default)]
struct Turn {
    s: f32,
    c: f32,
}

impl Turn {
    fn of(x: f32) -> Turn {
        Turn { s: x.fsin(), c: x.fcos() }
    }

    /// This turn and `o` together.
    fn plus(self, o: Turn) -> Turn {
        Turn { s: self.s * o.c + self.c * o.s, c: self.c * o.c - self.s * o.s }
    }

    /// This turn less `o`.
    fn less(self, o: Turn) -> Turn {
        Turn { s: self.s * o.c - self.c * o.s, c: self.c * o.c + self.s * o.s }
    }

    /// A small turn, by its series: shorter for the very small turns most
    /// steps are.
    fn step(x: f32) -> Turn {
        if x.abs() < 0.08 {
            let x2 = x * x;
            Turn { s: x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0))), c: 1.0 + x2 * (-0.5 + x2 * (1.0 / 24.0 - x2 * (1.0 / 720.0))) }
        } else {
            Turn::small(x)
        }
    }

    /// A turn of at most a little over a radian, by its series.
    fn small(x: f32) -> Turn {
        let x2 = x * x;
        let s = x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0 - x2 * (1.0 / 39_916_800.0))))));
        let c = 1.0 + x2 * (-0.5 + x2 * (1.0 / 24.0 + x2 * (-1.0 / 720.0 + x2 * (1.0 / 40320.0 + x2 * (-1.0 / 3_628_800.0 + x2 * (1.0 / 479_001_600.0))))));
        Turn { s, c }
    }
}

/// One figure as it stands this frame: its notes, the turns that are the
/// same for every point, and the places it crosses each row and each column
/// of points. Worked out once a frame, so a point needs no sines to find the
/// crossings nearest it.
struct Figure {
    a: f32,
    b: f32,
    /// Where the beam is across, at the crossings of a point's height, on
    /// the one side and the other (before the point's own part).
    across: [Turn; 2],
    /// Where the beam is up, at the crossings of a point's upright.
    up: [Turn; 2],
    /// A whole turn of the height's note, seen by the other note, k times.
    by_b: [Turn; 5],
    by_a: [Turn; 5],
    rows: Vec<Line>,
    cols: Vec<Line>,
}

/// A place the figure crosses a point's height (or upright): how far
/// across (or up) it is, and the two notes' turns there.
#[derive(Clone, Copy, Default)]
struct Cross {
    at: f32,
    ta: Turn,
    tb: Turn,
}

/// Every place the figure crosses one height (or one upright), with that
/// height in the figure's box.
#[derive(Clone, Copy, Default)]
struct Line {
    key: f32,
    n: f32,
    count: usize,
    cross: [Cross; 10],
}

/// Rows and columns of the points drawn on the player (half the screen's
/// pixels each way), at which the figure's crossings are worked out ahead.
fn rows(s: &Stage) -> usize {
    s.screen.1 as usize / 2
}
fn cols(s: &Stage) -> usize {
    s.screen.0 as usize / 2
}

/// Where a column and a row of those points are.
fn column(s: &Stage, x: usize) -> f32 {
    s.to_sonora((x as f32 + 0.5) / cols(s) as f32 * s.screen.0 as f32, 0.0).x
}

fn row(s: &Stage, y: usize) -> f32 {
    s.to_sonora(0.0, (y as f32 + 0.5) / rows(s) as f32 * s.screen.1 as f32).y
}

/// The column a point at `x` in Sonora's space falls in, counted from the
/// first, in steps of one column.
fn column_at(s: &Stage, x: f32) -> f32 {
    let (left, right) = (s.to_sonora(0.0, 0.0).x, s.to_sonora(s.screen.0 as f32, 0.0).x);
    (x - left) * (cols(s) as f32 / (right - left)) - 0.5
}

/// The same for a row.
fn row_at(s: &Stage, y: f32) -> f32 {
    let bottom = s.to_sonora(0.0, s.screen.1 as f32).y;
    y * (rows(s) as f32 / bottom) - 0.5
}

impl Figure {
    /// The figure, with its crossings of the rows and columns of a stage's
    /// frames, if it is given one.
    fn new(which: f32, ph: f32, lines: Option<&Stage>) -> Figure {
        let n = notes(which);
        let (a, b) = (n.x, n.y);
        let mut by_b = [Turn::default(); 5];
        let mut by_a = [Turn::default(); 5];
        for k in 0..5 {
            by_b[k] = Turn::of(TAU * k as f32 * a / b);
            by_a[k] = Turn::of(TAU * k as f32 * b / a);
        }
        let mut f = Figure {
            a,
            b,
            across: [Turn::of(ph), Turn::of(ph + a * PI / b)],
            up: [Turn::of(-b * ph / a), Turn::of(b * (PI - ph) / a)],
            by_b,
            by_a,
            rows: Vec::new(),
            cols: Vec::new(),
        };
        if let Some(s) = lines {
            f.rows = (0..rows(s)).map(|y| f.row((row(s, y) - MID.y) / SIZE)).collect();
            f.cols = (0..cols(s)).map(|x| f.col((column(s, x) - MID.x) / SIZE)).collect();
        }
        f
    }

    /// Where the figure crosses the height y. A point outside the figure's
    /// own box looks from the nearest point of the box.
    fn row(&self, y: f32) -> Line {
        let yn = y.clamp(-0.92, 0.92) / 0.92;
        let ycos = (1.0 - yn * yn).max(0.0).sqrt();
        let r = Turn::of(self.a / self.b * yn.asin());
        let side = [(self.across[0].plus(r), Turn { s: yn, c: ycos }), (self.across[1].less(r), Turn { s: yn, c: -ycos })];
        let mut line = Line { key: y, n: yn, ..Line::default() };
        for k in 0..self.b as usize {
            for (ta, tb) in side {
                let ta = ta.plus(self.by_b[k]);
                line.cross[line.count] = Cross { at: 1.22 * ta.s, ta, tb };
                line.count += 1;
            }
        }
        line
    }

    /// Where the figure crosses the upright x.
    fn col(&self, x: f32) -> Line {
        let xn = x.clamp(-1.22, 1.22) / 1.22;
        let xcos = (1.0 - xn * xn).max(0.0).sqrt();
        let u = Turn::of(self.b / self.a * xn.asin());
        let side = [(Turn { s: xn, c: xcos }, self.up[0].plus(u)), (Turn { s: xn, c: -xcos }, self.up[1].less(u))];
        let mut line = Line { key: x, n: xn, ..Line::default() };
        for k in 0..self.a as usize {
            for (ta, tb) in side {
                let tb = tb.plus(self.by_a[k]);
                line.cross[line.count] = Cross { at: 0.92 * tb.s, ta, tb };
                line.count += 1;
            }
        }
        line
    }
}

/// The line worked out ahead for this row or column, if it is the one; a
/// new one otherwise.
fn line_for<'a>(lines: &'a [Line], i: f32, key: f32, spare: &'a mut Option<Line>, make: impl Fn(f32) -> Line) -> &'a Line {
    let i = i.round();
    if i >= 0.0 && (i as usize) < lines.len() {
        let line = &lines[i as usize];
        // The same row as near as a point's place can be told.
        if (line.key - key).abs() < 1e-5 {
            return line;
        }
    }
    spare.insert(make(key))
}

struct Frame {
    now: Figure,
    was: Figure,
    cols: Vec<Ruling>,
    rows: Vec<Ruling>,
}

/// What is the same at every point of a frame.
pub fn prepare(s: &Stage) -> Prep {
    let ph = s.time * 0.085 + TAU * hash1(s.seed + 2.0);
    let cols = (0..cols(s)).map(|x| ruling_col(s, column(s, x))).collect();
    let rows = (0..rows(s)).map(|y| ruling_row(s, row(s, y))).collect();
    // The figure before is drawn only while the beam leaves it.
    let leaving = smoothstep(0.0, 1.0, s.tune[2]) < 0.999;
    Arc::new(Frame { now: Figure::new(s.tune[0], ph, Some(s)), was: Figure::new(s.tune[1], ph, leaving.then_some(s)), cols, rows })
}

// How far a point is from the figure x = 1.22 sin(a s + ph), y = 0.92 sin(b s),
// and how fast the beam is going where it passes nearest. Every place the
// figure crosses the point's own height or its upright is tried, the nearest
// of them kept, and that one then walked along the figure to the point of it
// that is nearest in truth. The beam's place is carried as the sines and
// cosines of its two notes' turns, so the walk turns them by small steps
// rather than working out new sines.
fn trace(s: &Stage, p: V2, q: V2, f: &Figure) -> V2 {
    let (a, b) = (f.a, f.b);
    let (mut spare_row, mut spare_col) = (None, None);
    let row = line_for(&f.rows, row_at(s, p.y), q.y, &mut spare_row, |y| f.row(y));
    let col = line_for(&f.cols, column_at(s, p.x), q.x, &mut spare_col, |x| f.col(x));
    let (dy, dx) = (0.92 * row.n - q.y, 1.22 * col.n - q.x);
    let (dy2, dx2) = (dy * dy, dx * dx);
    let mut near = 1e9;
    let mut best = &row.cross[0];
    for c in &row.cross[..row.count] {
        let d = (c.at - q.x) * (c.at - q.x) + dy2;
        if d < near {
            near = d;
            best = c;
        }
    }
    for c in &col.cross[..col.count] {
        let d = dx2 + (c.at - q.y) * (c.at - q.y);
        if d < near {
            near = d;
            best = c;
        }
    }
    let (mut ta, mut tb) = (best.ta, best.tb);
    for _ in 0..3 {
        let vel = v2(1.22 * a * ta.c, 0.92 * b * tb.c);
        let step = clamp((v2(1.22 * ta.s, 0.92 * tb.s) - q).dot(vel) / vel.dot(vel).max(0.0001), -0.25, 0.25);
        ta = ta.plus(Turn::step(-a * step));
        tb = tb.plus(Turn::step(-b * step));
    }
    let d = v2(1.22 * ta.s, 0.92 * tb.s) - q;
    v2(near.min(d.dot(d)).sqrt(), v2(1.22 * a * ta.c, 0.92 * b * tb.c).length())
}

/// GLSL's `mod`, as `modf` works it out, with the whole part taken without
/// a call to the library's floor.
fn wrap(v: V2, m: f32) -> V2 {
    let whole = |x: f32| {
        let t = x as i32 as f32;
        if t > x {
            t - 1.0
        } else {
            t
        }
    };
    v2(v.x - m * whole(v.x / m), v.y - m * whole(v.y / m))
}

// The two notes of a figure: a fifth apart, a fourth, a sixth, a tenth, or a
// twelfth.
fn notes(which: f32) -> V2 {
    if which < 0.5 {
        v2(3.0, 2.0)
    } else if which < 1.5 {
        v2(4.0, 3.0)
    } else if which < 2.5 {
        v2(5.0, 3.0)
    } else if which < 3.5 {
        v2(5.0, 2.0)
    } else {
        v2(3.0, 1.0)
    }
}

// The beam's light at a point for one figure, and the fine bright line down
// its middle. The beam is brightest where it moves slowest, at the turns of
// the figure. The beam's core is left out where it is less than a ten
// thousandth.
fn beam_of(s: &Stage, p: V2, q: V2, f: &Figure, size: f32) -> V2 {
    let found = trace(s, p, q, f);
    let bright = 0.55 + 0.45 * smoothstep(0.75 * f.a, 0.2 * f.a, found.y);
    let px = found.x * size;
    let core = if px < 21.0 { 0.34 * (-px * px / 46.0).fexp() } else { 0.0 };
    v2(core + 0.12 * (-px / 16.0).fexp(), 0.2 * smoothstep(1.8, 0.3, px)) * bright
}

/// What one column (or one row) of points gives the tube's face: its share
/// of the glow in the middle and of each kind of ruling.
#[derive(Clone, Copy, Default)]
struct Ruling {
    key: f32,
    glow: f32,
    rule: f32,
    axis: f32,
    tick: f32,
    near: f32,
}

const MID: V2 = v2(384.0, 243.0);
const SIZE: f32 = 186.0;

// The tube's ruling: a line on every row of the list, the same across,
// heavier through the middle. Each part of it is the larger of what the
// point's column and its row give, or their product, so it is worked out
// once a frame for each column and each row.
fn ruling_col(s: &Stage, x: f32) -> Ruling {
    let qx = (x - MID.x) / SIZE;
    let lined = x + s.pan.x * 0.5;
    let cell = (wrap(v2(lined - MID.x + 28.0, 0.0), 56.0).x - 28.0).abs();
    let tick = (wrap(v2(lined - MID.x + 5.6, 0.0), 11.2).x - 5.6).abs();
    let off = (lined - MID.x).abs();
    Ruling { key: x, glow: (-qx * qx * 0.7).fexp(), rule: smoothstep(1.1, 0.0, cell), axis: smoothstep(1.3, 0.0, off), tick: smoothstep(1.0, 0.0, tick), near: smoothstep(5.0, 3.0, off) }
}

fn ruling_row(s: &Stage, y: f32) -> Ruling {
    let qy = (y - MID.y) / SIZE;
    let lined = y + s.pan.y * 0.5;
    let cell = (wrap(v2(0.0, lined - WY + 28.0), 56.0).y - 28.0).abs();
    let tick = (wrap(v2(0.0, lined - WY + 5.6), 11.2).y - 5.6).abs();
    let off = (y - WY).abs();
    Ruling { key: y, glow: (-qy * qy * 0.7).fexp(), rule: smoothstep(1.1, 0.0, cell), axis: smoothstep(1.3, 0.0, off), tick: smoothstep(1.0, 0.0, tick), near: smoothstep(5.0, 3.0, off) }
}

/// The ruling worked out ahead for this column or row, if it is the one; a
/// new one otherwise.
fn ruling_for(table: &[Ruling], i: f32, key: f32, make: impl Fn(f32) -> Ruling) -> Ruling {
    let i = i.round();
    if i >= 0.0 && (i as usize) < table.len() && (table[i as usize].key - key).abs() < 1e-3 {
        table[i as usize]
    } else {
        make(key)
    }
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let q = (p - MID) / SIZE;
    let c = ruling_for(&frame.cols, column_at(s, p.x), p.x, |x| ruling_col(s, x));
    let r = ruling_for(&frame.rows, row_at(s, p.y), p.y, |y| ruling_row(s, y));
    let mut col = s.c[0].mix(s.c[1], c.glow * r.glow);
    let ticks = c.tick * r.near + r.tick * c.near;
    col += s.c[3] * (0.035 * c.rule.max(r.rule) + 0.07 * c.axis.max(r.axis) + 0.07 * ticks);
    // The figure goes on turning whatever comes into view. A new song has
    // other notes: the beam leaves the one figure for the next, brighter for
    // a moment as it does.
    let over = smoothstep(0.0, 1.0, s.tune[2]);
    let mut lit = beam_of(s, p, q, &frame.now, SIZE) * over;
    if over < 0.999 {
        lit += beam_of(s, p, q, &frame.was, SIZE) * (1.0 - over);
    }
    lit *= 1.0 + 0.6 * s.mv[3];
    col += s.c[2] * lit.x;
    let spark = s.c[2] * lit.y;
    (col, spark)
}
