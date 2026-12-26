// SPDX-License-Identifier: AGPL-3.0-only

//! Dance Floor: glass squares lit from beneath, going off into the dark and
//! changing with the beat, with smoke over the far edge.
//!
//! A row of the picture has one depth all along it, and goes over one row of
//! squares. Which of those are lit, and in what color, is worked out once a
//! frame. How bright a square is goes by how far across it a place is and how
//! far down it, each by itself, so that along a square only a table by the
//! place across is needed, and its edges are painted apart from its middle.
//! The haze and the lamps go by the place across the screen alone, and the
//! smoke is soft.

use std::array::from_fn;
use std::ops::Range;
use std::sync::LazyLock;

use crate::along;
use crate::glsl::*;
use crate::paint::{Same, Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the screen the floor begins.
const FAR: f32 = 148.0;
/// From this depth on, the squares are lost in the haze.
const LOST: f32 = 26.0;
/// And up to this one, there is nothing of the haze.
const CLEAR: f32 = 9.0;
/// Where the metal between two squares begins, the middle of a square being 0
/// and its edge 0.5.
const PANE: f32 = 0.47;

/// How bright the bulb under a square is, by the place across it.
static BULB: LazyLock<[f32; 512]> = LazyLock::new(|| from_fn(|n| (-5.0 * ((n as f32 + 0.5) / 512.0 - 0.5).powi(2)).exp()));

/// How brightly a square is lit in one of the figures, so many beats in, and
/// which color it takes (0 to 2).
fn figure(c: V2, k: f32, which: f32) -> (f32, f32) {
    let ring = |v: f32, of: f32| (modf(v, of), modf(floor(v / of), 3.0));
    let (at, few, color) = match modf(which, 5.0) {
        m if m < 0.5 => {
            let (at, color) = ring(floor((c - v2(0.5, 9.0)).length() * 0.9) - k, 4.0);
            (at, 1.5, color)
        }
        m if m < 1.5 => {
            let (at, color) = ring(c.x + c.y + 2.0 * k, 6.0);
            (at, 2.5, color)
        }
        m if m < 2.5 => (modf(c.x + c.y + k, 2.0), 0.5, modf(floor(hash22(c + 3.0).x * 3.0) + k, 3.0)),
        m if m < 3.5 => {
            let r = hash22(c + 17.0 * modf(k, 31.0));
            (1.0 - r.x, 0.45, floor(r.y * 3.0))
        }
        _ => {
            let (at, color) = ring(c.x.abs() + (c.y - 9.0).abs() - k, 5.0);
            (at, 1.5, color)
        }
    };
    (if at <= few { 1.0 } else { 0.0 }, color)
}

/// A square: the light that comes through it, and what the dark glass has.
#[derive(Clone, Copy)]
struct Square {
    lit: V3,
    dark: V3,
}

struct Frame {
    /// The squares there are to be seen, from the first across and down on, and
    /// so many in a row.
    first: (i32, i32),
    across: i32,
    squares: Vec<Square>,
    smoke: Soft<f32>,
    haze: Same<V3>,
    /// What throws the haze up: where across the screen, and in what color.
    throws: [(f32, V3); 9],
    lamp: Same,
    /// Where the lamps are over the floor, and how wide.
    lamps: [(f32, f32); 2],
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let beat = t * 1.9;
    let (k, f) = (floor(beat), fract(beat));
    // Eight beats of a figure, and on to the next; the song says which is
    // first.
    let which = floor(k / 16.0) + s.tune[0];
    let hue = |n: f32| if n < 0.5 { s.c[1] } else if n < 1.5 { s.c[2] } else { s.c[3] };
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let aside = |x: f32| (x + 0.35 * s.pan.x - 400.0).abs();
    let far = (max(aside(low.x), aside(high.x)) * LOST / 560.0) as i32 + 2;
    let row = |depth: f32| floor(depth * 0.62 + 0.006 * s.pan.y) as i32;
    let (first, last) = ((-far, row(depth(high.y))), row(LOST));
    let squares = (first.1..=last).flat_map(|y| (-far..=far).map(move |x| v2(x as f32, y as f32))).map(|c| {
        let ((now, color), (was, before)) = (figure(c, k, which), figure(c, k - 1.0, which));
        // A square comes on at once and goes off by degrees.
        let on = max(now * (0.8 + 0.2 * (-f * 5.0).exp()), was * (-f * 4.5).exp());
        Square { lit: hue(if now > 0.5 { color } else { before }) * on, dark: s.c[4] * (0.12 * (1.0 - on)) }
    }).collect();
    let throws = from_fn(|i| {
        let x = (i as f32 - 4.0) * 3.0;
        let ((now, color), (was, _)) = (figure(v2(x, 22.0), k, which), figure(v2(x, 22.0), k - 1.0, which));
        (400.0 + x * 34.0 - 0.2 * s.pan.x, hue(color) * max(was * (1.0 - f), now))
    });
    prepared(Frame {
        first,
        across: 2 * far + 1,
        squares,
        // (It is seen as far down as where nothing is left of the haze.)
        smoke: Soft::over(v2(low.x, low.y), v2(high.x, min(high.y, FAR + 1500.0 / CLEAR)), v2(16.0, 8.0), |p| 0.55 + 0.9 * fbm3(v2(p.x * 0.006 - t * 0.03, p.y * 0.012 + t * 0.02))),
        haze: Same::default(),
        throws,
        lamp: Same::default(),
        lamps: [(400.0 + 210.0 * (t * 0.23).sin(), 34.0), (400.0 - 260.0 * (t * 0.17 + 1.0).sin(), 26.0)],
    })
}

/// How far off the floor is, at some height of the screen.
fn depth(y: f32) -> f32 {
    1500.0 / (y - FAR + 4.0)
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let down = strip.y - FAR;
    let floor = (down > 0.0).then(|| Floor::new(s, &strip, down));
    let fade = floor.as_ref().map_or(0.0, |floor| floor.fade);
    if fade < 1.0 {
        // What the floor throws up into the smoke over its far edge.
        let haze = frame.haze.along(&strip, |x| frame.throws.iter().fold(V3::ZERO, |sum, (at, color)| sum + *color * (-((x - at) / 58.0).powi(2)).exp()));
        let dark = (s.c[0] + s.c[4] * (0.3 * smoothstep(-150.0, 0.0, down))) * (1.0 - fade);
        let much = 0.05 * (-down.abs() / 62.0).exp() * (1.0 - fade);
        let col = &mut strip.col[..haze.len()];
        frame.smoke.along(strip.y, strip.x, strip.step, haze.len(), |i, smoke| col[i] = dark + haze[i] * (smoke * much));
    }
    if fade > 0.0 {
        floor.iter().for_each(|floor| floor.squares(frame, &mut strip));
    }
    floor.iter().for_each(|floor| floor.lamps(s, frame, &mut strip));
    strip.finish(s, row);
}

/// The floor along a row.
struct Floor {
    /// How much of it there is in the haze, and how much light with that.
    fade: f32,
    light: f32,
    /// How much of the light glints.
    glint: f32,
    /// How far down its squares it is, from their middle, and the bulb there.
    aside: f32,
    bulb: f32,
    /// Where the first pixel is, in squares, and how far on the next, in parts
    /// of 1 << 32.
    at: i64,
    step: i64,
    /// Which row of squares it is.
    down: i32,
    /// How far from the middle of a square its edge begins to soften, and one
    /// over how wide that is.
    soft: f32,
    over: f32,
    lamp: f32,
}

impl Floor {
    fn new(s: &Stage, strip: &Strip, down: f32) -> Floor {
        let z = depth(strip.y);
        let across = z / 560.0;
        let y = z * 0.62 + 0.006 * s.pan.y;
        let (aside, fade, wide) = ((fract(y) - 0.5).abs(), smoothstep(LOST, CLEAR, z), max(0.035, 1.6 * across));
        let whole = |v: f64| (v * 4_294_967_296.0) as i64;
        Floor {
            fade,
            light: (0.55 + 0.6 * smoothstep(0.0, 190.0, down)) * fade,
            glint: 0.1 * fade * (1.0 + s.mv[3]),
            aside,
            bulb: (-5.0 * aside * aside).exp(),
            at: whole(f64::from(strip.x + 0.35 * s.pan.x - 400.0) * f64::from(across) + 0.5),
            step: whole(f64::from(strip.step) * f64::from(across)),
            down: floor(y) as i32,
            soft: PANE - wide,
            over: 1.0 / wide,
            lamp: 0.022 * (-down / 150.0).exp(),
        }
    }

    /// How much of the glass there is, so far from the middle of a square.
    #[inline(always)]
    fn pane(&self, aside: f32) -> f32 {
        let v = clamp((PANE - aside) * self.over, 0.0, 1.0);
        v * v * (3.0 - 2.0 * v)
    }

    /// Where across its square a pixel is, of 1 << 32.
    #[inline(always)]
    fn place(&self, i: usize) -> u32 {
        (self.at as u32).wrapping_add((self.step as u32).wrapping_mul(i as u32))
    }

    /// How far from the middle of a square a place across it is.
    #[inline(always)]
    fn from_middle(at: u32) -> f32 {
        (at.wrapping_sub(1 << 31) as i32).unsigned_abs() as f32 * (1.0 / 4_294_967_296.0)
    }

    /// The first pixel from a place on, in parts of a square.
    #[inline(always)]
    fn pixel(&self, at: i64, many: usize) -> usize {
        let pixels = ((at - self.at) as f32 / self.step as f32).max(0.0);
        (pixels as usize + usize::from(fract(pixels) > 0.0)).min(many)
    }

    /// The squares that some pixels go over: the number of each, and its
    /// pixels, those before its middle, those in it, and those after it. The
    /// middle is as far as to where its sides soften, or further: there is as
    /// much of the glass there as so far down the square.
    fn across(&self, pixels: Range<usize>) -> impl Iterator<Item = (i32, [Range<usize>; 3])> {
        let inner = max(self.soft, self.aside);
        let (mut to, mut n) = (pixels.start, self.at + pixels.start as i64 * self.step >> 32);
        std::iter::from_fn(move || {
            let from = to;
            let place = |part: f32| self.pixel((n << 32) + (part * 4_294_967_296.0) as i64, pixels.end).max(from);
            let (first, last) = (place(0.5 - inner), place(0.5 + inner));
            to = place(1.0);
            n += 1;
            (from < pixels.end).then(|| (n as i32 - 1, [from..first, first..last, last..to]))
        })
    }

    fn squares(&self, frame: &Frame, strip: &mut Strip) {
        let bulbs = &*BULB;
        let squares = &frame.squares[((self.down - frame.first.1) * frame.across) as usize..][..frame.across as usize];
        let middle = self.pane(self.aside);
        for (n, [before, inside, after]) in self.across(0..strip.col.len()) {
            let square = squares[(n - frame.first.0) as usize];
            // The metal between them gives back a little of what is beside it.
            let (lit, dark) = (square.lit * self.light, square.dark * self.light);
            for i in before.chain(after) {
                let at = self.place(i);
                let (pane, bulb) = (self.pane(max(Floor::from_middle(at), self.aside)), bulbs[(at >> 23) as usize] * self.bulb);
                strip.col[i] += lit * (0.05 + pane * (0.07 + 0.26 * bulb)) + dark * pane;
                strip.spark[i] = square.lit * (pane * bulb * bulb * self.glint);
            }
            // Lit from bulbs under frosted glass: brightest at the middle.
            let flat = lit * (0.05 + middle * 0.07) + dark * middle;
            let mut at = self.place(inside.start);
            let (cols, sparks) = (&mut strip.col[inside.clone()], &mut strip.spark[inside]);
            if middle * luma(square.lit) <= 0.0 {
                cols.iter_mut().for_each(|col| *col += flat);
                continue;
            }
            let (glow, glint) = (lit * (middle * 0.26 * self.bulb), square.lit * (middle * self.bulb * self.bulb * self.glint));
            for (col, spark) in cols.iter_mut().zip(sparks) {
                let bulb = bulbs[(at >> 23) as usize];
                *col += flat + glow * bulb;
                *spark = glint * (bulb * bulb);
                at = at.wrapping_add(self.step as u32);
            }
        }
    }

    /// The polish on the glass: long pale reflections of lamps over the floor,
    /// sliding.
    fn lamps(&self, s: &Stage, frame: &Frame, strip: &mut Strip) {
        let [first, second] = frame.lamps;
        let shine = |x: f32, (at, wide): (f32, f32)| (-((x - at) / wide).powi(2)).exp();
        let lamp = frame.lamp.along(strip, |x| shine(x, first) + 0.7 * shine(x, second));
        // (Further from them than this there is nothing to see of it.)
        let [first, second] = frame.lamps.map(|(at, wide)| strip.within(at - 2.8 * wide, at + 2.8 * wide));
        let second = if second.start >= first.start { second.start.max(first.end)..second.end } else { second.start..second.end.min(first.start) };
        let color = s.c[5] * self.lamp;
        let middle = self.pane(self.aside);
        for (_, [before, inside, after]) in self.across(first).chain(self.across(second)) {
            for i in before.chain(after) {
                let pane = self.pane(max(Floor::from_middle(self.place(i)), self.aside));
                strip.col[i] += color * (lamp[i] * (0.4 + 0.6 * pane));
            }
            along::add(&mut strip.col[inside.clone()], color * (0.4 + 0.6 * middle), &lamp[inside]);
        }
    }
}
