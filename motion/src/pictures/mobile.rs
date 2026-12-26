// SPDX-License-Identifier: AGPL-3.0-only

//! A mobile of cut paper turning in what air there is, in the colors of
//! what plays: a disc, a ring, a half-moon, and a long arm with a weight at
//! each end, each on its thread and each slowly turning about it, so that
//! it narrows to an edge and opens again, with its shadow on the wall.
//!
//! All of it is a list of strokes, each over the ones before it: threads,
//! faces, and their shadows. Once a frame it is worked out for each of them
//! where every row comes into it, and between which places there is all of it,
//! so that a row has only their soft edges to reckon (../eights/mobile.rs).
//! The colors of a face go by the column. The grain of the wall never moves:
//! which of its few colors each pixel has is kept, and shown as it is where
//! nothing hangs.

use std::sync::{Arc, OnceLock};

use super::{LX, WY};
use crate::eights::Held;
use crate::eights::mobile::{self, Ink, Middle, Paint, Paper, Shape, Strokes};
use crate::glsl::*;
use crate::kept::Once;
use crate::{H, Prep, PrepareFn, Row, Stage, eights, prepared, shown};

/// How far the shadows fall from what casts them.
const LIFT: V2 = v2(7.0, 10.0);
/// How far from its middle a diamond's corners are, or a little farther.
const DIAMOND: f32 = 36.8;

/// A thread, from its upper end to its lower.
struct Thread {
    a: V2,
    b: V2,
}

#[derive(Clone, Copy)]
enum Cut {
    Disc(f32),
    Ring(f32, f32),
    /// The upper half of a disc.
    Half(f32),
    Diamond,
}

/// A piece as it hangs this frame: where its middle is, and how it is turned
/// about its thread. Seen from in front it is as wide as the cosine of that.
struct Piece {
    cut: Cut,
    at: V2,
    wide: f32,
    sine: f32,
    lit: f32,
    /// How far out it goes, its color, and how much of that there is.
    reach: f32,
    color: V3,
    much: f32,
}

/// Something that hangs, in the order they are painted.
enum Hung {
    Thread(Thread),
    Piece(Piece),
    Arm(V2, V2),
}

struct Frame {
    all: Vec<Hung>,
    held: Arc<Held>,
    /// The paper of the wall, and what hangs before it.
    laid: OnceLock<(Arc<Paper>, Strokes)>,
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The places and turns of all the pieces, on the screen as it is: the page
/// slides each layer its own amount. They rise and fall with the place in the
/// list, the whole of their travel between its first row and its last, however
/// long it is, and so never leave the screen.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let pan = v2(clamp(s.pan.x, -220.0, 220.0), s.pan.y);
    let k1 = TAU * hash22(v2(s.seed, 3.0));
    let k2 = TAU * hash22(v2(s.seed, 8.0));
    // Each piece hangs by a thread from above, tied at its highest point and
    // swinging with it, and turns about the thread at a pace of its own.
    let a = v2(LX + 16.0 * (t * 0.05 + k1.x).fsin(), WY + 12.0 * (t * 0.041 + k1.y).fcos());
    let ta = t * 0.06 + k1.x;
    let b = v2(560.0 + 22.0 * (t * 0.037 + k2.x).fsin(), 128.0 + 14.0 * (t * 0.052 + k2.y).fsin());
    let tb = -t * 0.045 + k2.y;
    let c = v2(648.0 + 14.0 * (t * 0.045 + 2.0).fsin(), 372.0);
    let tc = t * 0.075 + 1.3;
    // The arm, hung by its middle and turning about its thread too, with a
    // weight hung from each end.
    let pivot = v2(352.0, 300.0);
    let tilt = 0.32 * (t * 0.07 + k1.y).fsin() + 0.1 * (t * 0.19 + k2.x).fsin();
    let tm = t * 0.035 + k2.x;
    let along = v2(tilt.fcos() * tm.fcos(), tilt.fsin());
    let left = pivot - 170.0 * along;
    let right = pivot + 170.0 * along;
    let e = right + v2(4.0 * (t * 0.3).fsin(), 24.0 + 44.0);
    let te = t * 0.11 + 0.7;
    // The square hangs by a corner, and so stands as a diamond.
    let g = left + v2(5.0 * (t * 0.26 + 1.0).fsin(), 30.0 + 26.0 * 1.4142);
    let tg = -t * 0.09 + 2.1;

    let thread = |slides: f32, a: V2, b: V2| {
        Hung::Thread(Thread { a: a - slides * pan, b: b - slides * pan })
    };
    let piece = |slides: f32, cut, at: V2, turned: f32, reach, color, much: f32| {
        let (sine, cosine) = (turned.fsin(), turned.fcos());
        let lit = (0.86 * cosine - 0.5 * sine).abs();
        Hung::Piece(Piece { cut, at: at - slides * pan, wide: cosine.abs().max(0.04), sine, lit, reach, color, much: (much + 0.15 + 0.25 * sine.abs()).min(1.0) })
    };
    let from_above = |at: V2, middle: f32, high: f32| (v2(at.x - 0.4 * (at.x - middle), -3000.0), at - v2(0.0, high));
    let (over_a, over_b, over_c) = (from_above(a, LX, 122.0), from_above(b, 560.0, 161.0), from_above(c, 648.0, 88.0));
    let all = vec![
        thread(0.35, over_a.0, over_a.1),
        piece(0.35, Cut::Disc(122.0), a, ta, 122.0, s.c[1], 0.5),
        thread(0.65, over_b.0, over_b.1),
        piece(0.65, Cut::Ring(139.0, 161.0), b, tb, 161.0, s.c[2], 0.55),
        thread(0.65, over_c.0, over_c.1),
        piece(0.65, Cut::Half(88.0), c, tc, 88.0, s.c[3], 0.5),
        thread(1.0, v2(pivot.x, -3000.0), pivot - v2(0.0, 2.2)),
        Hung::Arm(left - pan, right - pan),
        thread(1.0, right, e - v2(0.0, 24.0)),
        piece(1.0, Cut::Disc(24.0), e, te, 24.0, s.c[4], 0.7),
        thread(1.0, left, g - v2(0.0, 26.0 * 1.4142)),
        piece(1.0, Cut::Diamond, g, tg, DIAMOND, s.c[2], 0.55),
    ];
    prepared(Frame { all, held: Held::of(s), laid: OnceLock::new() })
}

impl Thread {
    /// Fine and dark, with the faintest shadow of it on the wall.
    fn lay(&self, strokes: &mut Strokes, dark: V3) {
        let way = self.b - self.a;
        let shape = Shape::Round { out: 0.0, within: None, half: false };
        for (lift, reach, soft, much) in [(LIFT, 1.6, 1.6, 0.07), (V2::default(), 0.85, 0.7, 0.6)] {
            strokes.lay(shape, &Middle { at: self.b + lift, tall: way.y, lean: way.x / way.y, near: v2(way.y / way.length(), 1.0) }, &Ink { reach, soft, much, color: dark, paint: None });
        }
    }
}

impl Piece {
    /// A thin sheet of painted metal, and its shadow on the wall.
    fn lay(&self, strokes: &mut Strokes, dark: V3, across: impl Fn(i32) -> f32) {
        // (Its edges are as sharp to look at however narrow it is, and so are
        // told across it.)
        let w = self.wide;
        let (shape, near) = match self.cut {
            Cut::Disc(r) => (Shape::Round { out: r * w, within: None, half: false }, v2(1.0, w)),
            Cut::Ring(within, out) => (Shape::Round { out: out * w, within: Some(within * w), half: false }, v2(1.0, w)),
            Cut::Half(r) => (Shape::Round { out: r * w, within: None, half: true }, v2(1.0, w)),
            Cut::Diamond => (Shape::Diamond(w), v2(1.0 / w, 1.0)),
        };
        let paint = Some(strokes.paint(self.paint(dark, across)));
        let middle = |at| Middle { at, tall: 0.0, lean: 0.0, near };
        strokes.lay(shape, &middle(self.at + LIFT), &Ink { reach: 7.0, soft: 12.0, much: 0.16, color: dark, paint: None });
        strokes.lay(shape, &middle(self.at), &Ink { reach: 0.7, soft: 1.4, much: self.much, color: dark, paint });
    }

    /// Its color in each column. Lit from the front and a little to the left,
    /// its face darkens as it turns away from the light, and more toward the
    /// side that swings away from the viewer, so it reads as a flat sheet
    /// turning and not as one growing narrow; turned toward the light it
    /// catches a sheen.
    fn paint(&self, dark: V3, across: impl Fn(i32) -> f32) -> Paint {
        let half = self.reach * self.wide + 0.7;
        let (x, step) = (across(0), across(1) - across(0));
        let eight = |at: f32| ((at - x) / step / 8.0).floor() as i32;
        let (from, to) = (eight(self.at.x - half), eight(self.at.x + half) + 1);
        let toward = if self.sine > 0.0 { 1.0 } else if self.sine < 0.0 { -1.0 } else { 0.0 };
        let color = |i: i32| {
            let u = (across(i) - self.at.x) / (self.wide * self.reach);
            let away = clamp(0.5 + 0.5 * u * toward, 0.0, 1.0) * self.sine.abs();
            let paint = self.color.mix(dark, 0.5 * (1.0 - self.lit) + 0.45 * away * away);
            let paint = paint.mix(s3(1.0), 0.25 * self.lit * self.lit * (1.0 - away));
            paint.mix(s3(1.0), 0.3 * self.lit * smoothstep(0.3, 0.0, (u + 1.4 * self.sine).abs()))
        };
        let all = (from..to).map(|n| {
            let mut eight = [[0; 8]; 3];
            for i in 0..8 {
                let [x, y, z] = eights::part14(color(n * 8 + i as i32));
                (eight[0][i], eight[1][i], eight[2][i]) = (x, y, z);
            }
            eight
        }).collect();
        Paint { from, all }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    /// The screen, and what the wall looks like.
    type Key = ([f32; 2], [usize; 2], V3, [f32; 4]);
    static PAPER: Once<Key, Paper> = Once::new();
    let frame = s.prepared::<Frame>();
    let (paper, strokes) = frame.laid.get_or_init(|| {
        let (x, step, dark) = (row.x, row.step, s.c[5]);
        let (eights, rows) = ((row.rgba.len() / 4).div_ceil(8), (H / step).round() as usize);
        let paper = PAPER.get(([x, step], [eights, rows], s.c[0], s.look), || {
            let shown = |k: f32| { let c = s.bound(s.c[0] * k); [shown(c.x), shown(c.y), shown(c.z)] };
            Paper::new(eights, s.c[0], 0.985, 0.03, shown, rows, |y, out| eights::noise(v2(x, (y as f32 + 0.5) * step) * 0.7, v2(step * 0.7, 0.0), out))
        });
        let mut strokes = Strokes::new(v2(x, 0.5 * step), step, rows, eights);
        for hung in &frame.all {
            match hung {
                Hung::Thread(thread) => thread.lay(&mut strokes, dark),
                Hung::Piece(piece) => piece.lay(&mut strokes, dark, |i| x + i as f32 * step),
                Hung::Arm(a, b) => {
                    for (lift, reach, soft, much) in [(LIFT, 9.2, 12.0, 0.16), (V2::default(), 2.9, 1.4, 0.5)] {
                        strokes.lay(Shape::Arm(*b - *a), &Middle { at: *a + lift, tall: 0.0, lean: 0.0, near: v2(1.0, 1.0) }, &Ink { reach, soft, much, color: dark, paint: None });
                    }
                }
            }
        }
        (paper, strokes.done())
    });
    mobile::row(s, &frame.held, paper, strokes, (row.y / row.step) as usize, row.rgba);
}
