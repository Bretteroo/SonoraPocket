// SPDX-License-Identifier: AGPL-3.0-only

//! Lissajous: two notes against each other on a tube, a beam going round the
//! figure they make, brightest where it is slowest. A new song has other
//! notes, and the beam leaves the one figure for the next.
//!
//! The figure is cut into short pieces, each as good as straight. A row paints
//! the beam from the pieces that come near it: along a row, how far a pixel is
//! from a straight line goes in even steps. The glow further out is soft, and
//! is painted the same way at places set apart.

use std::ops::Range;

use super::WY;
use crate::glsl::*;
use crate::paint::{Bands, Edge, Soft, Stretch, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the figure, and how large it is.
const MIDDLE: V2 = v2(400.0, 243.0);
const SIZE: f32 = 186.0;
const WIDE: V2 = v2(1.22 * SIZE, 0.92 * SIZE);
const PIECES: usize = 480;
/// How far from its middle the beam is worked out at every pixel, and how far
/// its glow is seen.
const NEAR: f32 = 17.0;
const GLOW: f32 = 88.0;
/// How many places to a unit the beam's light is kept for.
const FINE: f32 = 16.0;

struct Frame {
    ground: Soft<V3>,
    /// The light of the beam, and the fine bright line down its middle, by how
    /// far they are from it.
    beam: Vec<V2>,
    /// The figure, how strong it is, and the one before it while that goes.
    figures: Vec<(Figure, f32)>,
}

pub fn prepare(s: &Stage) -> Prep {
    let ground = Soft::new(s, s2(16.0), |p| {
        let q = (p - MIDDLE) / SIZE;
        s.c[0].mix(s.c[1], (-0.7 * q.dot(q)).exp())
    });
    let beam = (0..=(NEAR * FINE) as usize + 1)
        .map(|n| {
            let far = (n as f32 + 0.5) / FINE;
            v2(0.34 * (-far * far / 46.0).exp() + glow(far), 0.2 * smoothstep(1.8, 0.3, far))
        })
        .collect();
    let turn = s.time * 0.085 + TAU * hash1(s.seed + 2.0);
    let over = smoothstep(0.0, 1.0, s.tune[2]);
    let lit = 1.0 + 0.6 * s.mv[3];
    let mut figures = vec![(Figure::new(s, s.tune[0], turn), over * lit)];
    if over < 0.999 {
        figures.push((Figure::new(s, s.tune[1], turn), (1.0 - over) * lit));
    }
    prepared(Frame { ground, beam, figures })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (x, y, step, many) = (strip.x, strip.y, strip.step, strip.col.len());
    frame.ground.along(y, x, step, many, |i, col| strip.col[i] = col);
    ruling(s, &mut strip);

    // How far each pixel is from the beam, where that is near, and how bright
    // the beam is there.
    let mut near = vec![V2::ZERO; many];
    for (figure, strong) in &frame.figures {
        if *strong <= 0.0 {
            continue;
        }
        near.fill(v2(NEAR, 0.0));
        for n in figure.bands.at(y) {
            figure.pieces[*n as usize].paint(y, NEAR, |from, to| strip.within(from, to), |i| strip.at(i), &mut near);
        }
        figure.glow.along(y, x, step, many, |i, glow| {
            let V2 { x: far, y: bright } = near[i];
            let light = if far < NEAR { frame.beam[(far * FINE) as usize] * bright } else { v2(glow, 0.0) } * *strong;
            strip.col[i] += s.c[2] * light.x;
            if light.y > 0.0 {
                strip.spark[i] += s.c[2] * light.y;
            }
        });
    }
    strip.finish(s, row);
}

/// The tube's ruling: a line on every row of the list, the same across,
/// heavier through the middle, and finer marks along those two.
fn ruling(s: &Stage, strip: &mut Strip) {
    let slid = 0.5 * s.pan;
    // Down the height of a song's words, which begin about where the upright
    // stands, it is one line of the ruling like the others.
    let upright = 1.0 - (1.0 - s.page[0]) * smoothstep(82.0, 102.0, strip.y) * smoothstep(390.0, 370.0, strip.y);
    let down = strip.y + slid.y - WY;
    let every = |v: f32, apart: f32| (modf(v + 0.5 * apart, apart) - 0.5 * apart).abs();
    let (level, middle) = (every(down, 56.0), (strip.y - WY).abs());
    let tick = smoothstep(1.0, 0.0, every(down, 11.2));
    let at = |x: f32| {
        let across = x + slid.x - MIDDLE.x;
        let rule = smoothstep(1.1, 0.0, min(every(across, 56.0), level));
        let axis = max(upright * smoothstep(1.3, 0.0, across.abs()), smoothstep(1.3, 0.0, middle));
        let ticks = smoothstep(1.0, 0.0, every(across, 11.2)) * smoothstep(5.0, 3.0, middle) + upright * tick * smoothstep(5.0, 3.0, across.abs());
        s.c[3] * (0.035 * rule + 0.07 * axis + 0.07 * ticks)
    };
    if middle < 5.0 {
        for i in 0..strip.col.len() {
            let light = at(strip.at(i));
            strip.col[i] += light;
        }
        return;
    }
    // Most of a row has nothing, or is all one line; the rest is where it
    // crosses the lines that go up.
    let all = s.c[3] * (0.035 * smoothstep(1.1, 0.0, level));
    if level < 1.1 {
        strip.col.iter_mut().for_each(|col| *col += all);
    }
    let start = MIDDLE.x - slid.x;
    let first = ((strip.x - start) / 56.0).floor() as i32;
    let last = ((strip.at(strip.col.len()) - start) / 56.0).ceil() as i32;
    for n in first..=last {
        let half = if n == 0 { 5.0 } else { 1.1 };
        for i in strip.within(start + n as f32 * 56.0 - half, start + n as f32 * 56.0 + half) {
            let light = at(strip.at(i));
            strip.col[i] += light - all;
        }
    }
}

/// The glow of the beam, by how far off it is.
fn glow(far: f32) -> f32 {
    0.12 * (-far / 16.0).exp()
}

/// One figure as it stands this frame.
struct Figure {
    pieces: Vec<Piece>,
    bands: Bands,
    glow: Soft<f32>,
}

/// A piece of a figure, or where it turns so sharply that there is more round
/// the end of a piece than there is beside it.
struct Piece {
    /// What is nearest it lies between a line across each of its ends.
    ends: [Edge; 2],
    line: Edge,
    /// How bright the beam is, as a line across it too: so much at the start,
    /// and so much more for each unit on.
    bright: Edge,
    /// Its own height, from the top of it to the foot.
    high: (f32, f32),
    /// Where it turns, if it is that.
    turn: Option<V2>,
}

/// The two notes of a figure: a fifth apart, a fourth, a sixth, a tenth, or a
/// twelfth.
fn notes(which: f32) -> V2 {
    match which {
        n if n < 0.5 => v2(3.0, 2.0),
        n if n < 1.5 => v2(4.0, 3.0),
        n if n < 2.5 => v2(5.0, 3.0),
        n if n < 3.5 => v2(5.0, 2.0),
        _ => v2(3.0, 1.0),
    }
}

impl Figure {
    fn new(s: &Stage, which: f32, turn: f32) -> Figure {
        let n = notes(which);
        // Where the beam is, which way it goes there, and how bright it is.
        let places: Vec<(V2, V2, f32)> = (0..PIECES)
            .map(|i| {
                let t = i as f32 * (TAU / PIECES as f32);
                let (sin, cos) = (v2(n.x * t + turn, n.y * t).fsin(), v2(n.x * t + turn, n.y * t).fcos());
                let going = v2(1.22, 0.92) * n * cos;
                (MIDDLE + WIDE * sin, going, 0.55 + 0.45 * smoothstep(0.75 * n.x, 0.2 * n.x, going.length()))
            })
            .collect();
        let ways: Vec<(V2, f32)> = (0..PIECES)
            .map(|i| {
                let on = places[(i + 1) % PIECES].0 - places[i].0;
                let long = on.length();
                if long > 0.01 { (on / long, long) } else { (V2::ZERO, 0.0) }
            })
            .collect();
        let sharp = |i: usize| ways[(i + PIECES - 1) % PIECES].0.dot(ways[i % PIECES].0) < 0.97;
        let mut pieces = Vec::with_capacity(PIECES + 16);
        for i in 0..PIECES {
            let ((from, set, one), (to, off, other), (on, long)) = (places[i], places[(i + 1) % PIECES], ways[i]);
            if sharp(i) {
                let mut bright = Edge::default();
                bright.c = one;
                pieces.push(Piece { ends: [Edge::default(); 2], line: Edge::default(), bright, high: (from.y, from.y), turn: Some(from) });
            }
            if long == 0.0 {
                continue;
            }
            // Its ends are cut as the figure itself goes there, so that one
            // piece begins where the last leaves off.
            let cut = |sharp: bool, way: V2| if sharp { on } else { way / way.length() };
            let mut bright = Edge::new(from, on * ((other - one) / long));
            bright.c += one;
            pieces.push(Piece {
                ends: [Edge::new(from, cut(sharp(i), set)), Edge::new(to, cut(sharp(i + 1), off))],
                line: Edge::new(from, v2(-on.y, on.x)),
                bright,
                high: (min(from.y, to.y), max(from.y, to.y)),
                turn: None,
            });
        }
        // The glow, where the beam itself is not worked out.
        const APART: f32 = 5.0;
        let mut far = Soft::new(s, s2(APART), |_| v2(GLOW, 0.0));
        let left = far.row_mut(0).0.x;
        for piece in &pieces {
            for n in far.rows_within(piece.high.0 - GLOW, piece.high.1 + GLOW) {
                let y = far.row_mut(n).0.y;
                let many = far.row_mut(n).1.len();
                let within = |from: f32, to: f32| {
                    let at = |x: f32| (((x - left) / APART).max(-0.999) + 0.999_99) as usize;
                    at(from).min(many)..at(to).min(many)
                };
                piece.paint(y, GLOW, within, |i| left + i as f32 * APART, far.row_mut(n).1);
            }
        }
        let glow = far.with_next(|at, _, _| if at.x < GLOW { at.y * glow(at.x) } else { 0.0 });
        let bands = Bands::sort(s, 8.0, pieces.iter().map(|piece| (piece.high.0 - NEAR, piece.high.1 + NEAR)));
        Figure { pieces, bands, glow }
    }
}

impl Piece {
    /// Each place on a row that it is nearer than what was found before, no
    /// further than `reach`: how far it is from there, and how bright the
    /// beam is beside it.
    #[inline(always)]
    fn paint(&self, y: f32, reach: f32, within: impl Fn(f32, f32) -> Range<usize>, at: impl Fn(usize) -> f32, best: &mut [V2]) {
        if let Some(turn) = self.turn {
            let down = y - turn.y;
            let half = (reach * reach - down * down).max(0.0).sqrt();
            for i in within(turn.x - half, turn.x + half) {
                let far = v2(at(i) - turn.x, down).length();
                if far < best[i].x {
                    best[i] = v2(far, self.bright.c);
                }
            }
            return;
        }
        let mut all = Stretch { from: -1.0e4, to: 1.0e4 };
        all.past(&self.ends[0], self.ends[0].on(y) + 0.01);
        all.before(&self.ends[1], self.ends[1].on(y) - 0.01);
        let (line, bright) = (self.line.on(y), self.bright.on(y));
        all.past(&self.line, line + reach);
        all.before(&self.line, line - reach);
        if all.to <= all.from {
            return;
        }
        for i in within(all.from, all.to) {
            let x = at(i);
            let far = (line + self.line.x * x).abs();
            if far < best[i].x {
                best[i] = v2(far, bright + self.bright.x * x);
            }
        }
    }
}
