// SPDX-License-Identifier: AGPL-3.0-only

//! Late Show: the cover on an old television set, with its bulging glass, its
//! lines that wander, colors that come in late, a ghost, and a little snow.
//!
//! What the set makes of the cover, smear and ghost and all, goes by the cover
//! alone, so it is worked out once for each, row by row as rows are asked for,
//! at four places to each of the cover's points. How the glass bends the
//! picture never changes, and is kept for each row of the screen. What is left
//! for each pixel is to read the cover once, a little to the side by how far
//! its line has wandered, and to light one of three stripes with it.

use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::along;
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Keeper, Kept, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the glass, which is also half its size.
const MIDDLE: V2 = v2(400.0, 225.0);
/// The points of the cover each way, how many places there are to one, and so
/// how many from one place on it to the same again, as past its edge it is met
/// by its own mirror image.
const SIDE: usize = 128;
const FINE: usize = 4;
const ROUND: usize = 2 * SIDE * FINE;
/// How many such places there are to a unit of the screen.
const PLACES: f32 = (SIDE * FINE) as f32 / 800.0;
/// How far behind the light its colors come in, and the ghost, in such places.
const LATE: [usize; 3] = [3, 7, 12];
const GHOST: usize = 23;
/// How high a line of the set is, and how wide a flake of snow.
const LINE: f32 = 3.0;
const FLAKE: f32 = 2.0;
/// How many pixels there are from one place where the bend of the glass is
/// kept to the next.
const EVERY: usize = 4;
/// And how many there are from one place where the cover is found through it
/// to the next.
const RUN: usize = 32;
/// Added to a flake's light when it is one that shines.
const SHINES: f32 = 4.0;

static GLASS: Keeper<Glass> = Keeper::new();
static SHOWN: Mutex<Option<Arc<Shown>>> = Mutex::new(None);

struct Frame {
    glass: Arc<Kept<Glass>>,
    shown: Arc<Shown>,
    /// How far the cover is moved, in places on it.
    slid: V2,
    /// How far each line has wandered, and how far more it would where the set
    /// loses its hold; and the first of them.
    lines: Vec<V2>,
    first: i32,
    /// The snow in each line, from one flake on.
    snow: Vec<OnceLock<Vec<f32>>>,
    flake: i32,
    /// How much it has lost its hold, and where.
    slip: f32,
    tear: f32,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let change = s.mv[3] * s.mv[3];
    let slip = smoothstep(0.72, 0.8, noise(v2(t * 0.31, 4.0)));
    let roll = change * 70.0 * (t * 9.0).fsin();
    let slid = (s.pan * 0.25 + v2(0.0, roll)) * PLACES + 0.012 * (SIDE * FINE) as f32 * v2((t * 0.09).fsin(), (t * 0.07).fcos()) + 0.5 * ((SIDE - 1) * FINE) as f32;
    // (The glass is drawn in by no more than this.)
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let (from, to) = (MIDDLE + (low - MIDDLE) * 1.1, MIDDLE + (high - MIDDLE) * 1.1);
    let (first, last) = (floor(from.y / LINE) as i32 - 1, floor(to.y / LINE) as i32 + 1);
    let lines: Vec<V2> = (first..=last)
        .map(|n| {
            let line = n as f32;
            let jog = 1.3 * (noise(v2(line * 0.31, t * 9.0)) - 0.5) + if change > 0.0 { change * 60.0 * (noise(v2(line * 0.05, floor(t * 24.0))) - 0.5) } else { 0.0 };
            let more = if slip > 0.0 { 34.0 * (noise(v2(line * 0.17, floor(t * 15.0))) - 0.35) } else { 0.0 };
            v2(jog, more) * PLACES
        })
        .collect();
    prepared(Frame {
        glass: GLASS.take(s),
        shown: Shown::take(s, from.x, to.x),
        slid,
        snow: lines.iter().map(|_| OnceLock::new()).collect(),
        lines,
        first,
        flake: floor(from.x / FLAKE) as i32,
        slip,
        tear: modf(t * 71.0, 900.0) - 200.0,
    })
}

// --- the cover ---------------------------------------------------------------

/// The cover as the set shows it.
struct Shown {
    /// What it was made from: the cover and the one before it, how far the one
    /// has taken the place of the other, and how much they are lit.
    of: [Arc<[V3]>; 2],
    taken: f32,
    lit: f32,
    /// Its points, and what such a value is as light.
    points: Vec<V3>,
    light: Vec<f32>,
    /// The places across that may come to be seen.
    from: i32,
    many: usize,
    /// Each row of places: the light of the cover, and that with all the set
    /// does to it.
    clean: Vec<OnceLock<Vec<V3>>>,
    rows: Vec<OnceLock<Vec<V3>>>,
}

/// The point of the cover that is so many from its first, there or in one of
/// its mirror images.
fn mirrored(n: i32) -> usize {
    let n = n.rem_euclid(2 * SIDE as i32) as usize;
    if n < SIDE { n } else { 2 * SIDE - 1 - n }
}

impl Shown {
    fn take(s: &Stage, from: f32, to: f32) -> Arc<Shown> {
        // (A line wanders no farther than this; and pages deeper in lie to the
        // side.)
        let aside = floor(0.25 * s.pan.x / 40.0) * 40.0;
        let place = |x: f32| floor((x + aside - MIDDLE.x) * PLACES + 0.5 * ((SIDE - 1) * FINE) as f32) as i32;
        let (from, to) = (place(from - 80.0), place(to + 120.0));
        let (taken, lit) = (if s.cover_look[1] < 0.999 { s.cover_look[1] } else { 1.0 }, s.cover_look[0]);
        let mut last = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
        let same = |shown: &&Arc<Shown>| Arc::ptr_eq(&shown.of[0], &s.sleeve.px) && Arc::ptr_eq(&shown.of[1], &s.sleeve_was.px) && shown.taken == taken && shown.lit == lit && shown.from == from;
        if let Some(shown) = last.as_ref().filter(same) {
            return shown.clone();
        }
        let point = |n: usize| {
            let uv = (v2((n % SIDE) as f32, (n / SIDE) as f32) + 0.5) / SIDE as f32;
            let now = s.sleeve.sample(uv);
            if taken < 1.0 { s.sleeve_was.sample(uv).mix(now, taken) } else { now }
        };
        let new = Arc::new(Shown {
            of: [s.sleeve.px.clone(), s.sleeve_was.px.clone()],
            taken,
            lit,
            points: (0..SIDE * SIDE).map(point).collect(),
            light: (0..=2048).map(|n| (n as f32 / 2048.0).powf(2.2) * lit).collect(),
            from,
            many: (to - from) as usize,
            clean: (0..ROUND).map(|_| OnceLock::new()).collect(),
            rows: (0..ROUND).map(|_| OnceLock::new()).collect(),
        });
        if last.replace(new.clone()).is_none() {
            keeping(&SHOWN);
        }
        new
    }

    /// Its light at the places in a row, from the ghost's reach before the
    /// first of them on.
    fn clean(&self, row: i32) -> &[V3] {
        let row = row.rem_euclid(ROUND as i32);
        self.clean[row as usize].get_or_init(|| {
            // (With its mirror images side by side, a row of points is read
            // like any other.)
            let first = self.from - GHOST as i32;
            let point = first.div_euclid(FINE as i32);
            let unfolded = |row: i32| -> Vec<V3> { (0..((self.many + GHOST) / FINE + 5) as i32).map(|n| self.points[mirrored(row) * SIDE + mirrored(point + n)]).collect() };
            let (upper, down) = (row.div_euclid(FINE as i32), row.rem_euclid(FINE as i32) as f32 / FINE as f32);
            let mut clean = vec![V3::ZERO; self.many + GHOST];
            along::read(&unfolded(upper), &unfolded(upper + 1), v2(down, 0.0), v2(first.rem_euclid(FINE as i32) as f32, 1.0) * (1.0 / FINE as f32), &mut clean);
            for c in &mut clean {
                *c = (*c * 2048.0 + 0.5).map(|v| self.light[(v as usize).min(2048)]);
            }
            clean
        })
    }

    /// A row of it.
    #[inline(always)]
    fn row(&self, row: i32) -> &[V3] {
        self.rows[row as usize & (ROUND - 1)].get_or_init(|| {
            // Color comes in late and smeared; the light of the picture is on
            // time. And a ghost, off to the right of everything.
            let (above, clean) = (self.clean(row - 1), self.clean(row));
            (GHOST..self.many + GHOST)
                .map(|n| {
                    let smear = clean[n - LATE[0]] * 0.4 + clean[n - LATE[1]] * 0.35 + (clean[n - LATE[2]] + above[n - LATE[2]]) * 0.125;
                    smear * ((luma(clean[n]) + 0.002) / (luma(smear) + 0.002)) + clean[n - GHOST] * 0.13
                })
                .collect()
        })
    }
}

// --- a row -------------------------------------------------------------------

/// A row of the screen, as the glass bends it.
struct Glass {
    /// For each pixel, which flake of snow it is in, from the first on, and
    /// which of the three stripes it is.
    pixels: Vec<u16>,
    /// What is at every fourth, and how much of what is brightest is seen.
    bends: Vec<Bend>,
    sparks: Vec<f32>,
    /// The lines of the set it goes through.
    lines: Vec<(Range<usize>, i32)>,
}

#[derive(Clone, Copy)]
struct Bend {
    /// Where on the set it is, in places on the cover from its middle.
    at: V2,
    /// How much light there is of its line, how much of what is there is
    /// seen, and how much of what is not under the glass.
    beam: f32,
    all: f32,
    edge: f32,
    /// How much of a lamp somewhere behind us is seen in the glass.
    lamp: f32,
}

/// Where a place on the screen is on the set, from its middle in halves of
/// that, and then in units.
fn bent(p: V2) -> (V2, V2) {
    let c = (p - MIDDLE) / MIDDLE;
    let c = c * (1.0 + 0.045 * c.dot(c));
    (c, c * MIDDLE + MIDDLE)
}

fn glass(strip: &Strip, flake: i32) -> Glass {
    let many = strip.col.len();
    let at = |i: usize| bent(v2(strip.at(i), strip.y));
    let mut lines: Vec<(Range<usize>, i32)> = Vec::new();
    let mut pixels = Vec::with_capacity(many);
    for i in 0..many {
        let q = at(i).1;
        pixels.push(((floor(q.x / FLAKE) as i32 - flake) as u16) << 2 | modf(floor(q.x), 3.0) as u16);
        let line = floor(q.y / LINE) as i32;
        match lines.last_mut() {
            Some((pixels, last)) if *last == line => pixels.end = i + 1,
            _ => lines.push((i..i + 1, line)),
        }
    }
    let bends: Vec<Bend> = (0..=many.div_ceil(RUN) * (RUN / EVERY))
        .map(|n| {
            // The tube goes dark at its corners.
            let (c, q) = at(n * EVERY);
            let edge = smoothstep(1.02, 0.8, max(c.x.abs(), c.y.abs()));
            let all = (0.35 + 0.65 * edge) * (1.0 - 0.16 * c.dot(c));
            let beam = 0.55 + 0.75 * (0.5 + 0.5 * (TAU * (q.y / LINE)).cos()).max(0.0).powf(1.5);
            let lamp = (v2(strip.at(n * EVERY), strip.y) - v2(640.0, 78.0)) / v2(120.0, 60.0);
            Bend { at: (q - MIDDLE) * PLACES, beam, all, edge, lamp: 0.012 * (-lamp.dot(lamp)).exp() * all }
        })
        .collect();
    Glass { pixels, sparks: bends.iter().map(|b| 0.3 * b.beam * b.edge).collect(), bends, lines }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let kept = frame.glass.row_at([strip.y, strip.x, strip.step], 1, [0.0; 2], 1.0, |all| all.push(glass(&strip, frame.flake)));
    let glass = &kept[0];
    // The cover first, and what of it shines, before anything of the tube.
    for (pixels, line) in &glass.lines {
        frame.behind(glass, pixels.clone(), *line, &mut strip.col);
    }
    along::bright(&strip.col, 0.65 * s.look[0], &glass.sparks, &mut strip.spark);
    for (pixels, line) in &glass.lines {
        frame.line(s, glass, pixels.clone(), *line, &mut strip);
    }
    strip.finish(s, row);
}

impl Frame {
    /// The snow in a line: how light each flake is.
    fn snow(&self, s: &Stage, line: i32) -> &[f32] {
        self.snow[(line - self.first) as usize].get_or_init(|| {
            let change = s.mv[3] * s.mv[3];
            let gone = floor(s.time * 24.0) * v2(0.37, 0.73);
            let shines = 0.985 - 0.05 * change;
            let many = (s.to_sonora(s.screen.0 as f32, 0.0).x - s.to_sonora(0.0, 0.0).x) * (1.1 / FLAKE);
            let mut flakes = vec![0.0; many as usize + 2];
            along::hash2_along(v2(self.flake as f32, line as f32) + gone, &mut flakes);
            for flake in &mut flakes {
                *flake = *flake * *flake + if *flake >= shines { SHINES } else { 0.0 };
            }
            flakes
        })
    }

    /// How much of its hold the set has lost, so far down.
    fn torn(&self, down: f32) -> f32 {
        self.slip * smoothstep(0.0, 26.0, 40.0 - (down / PLACES + MIDDLE.y - self.tear).abs())
    }

    /// The part of a row that is in one line of the set.
    fn line(&self, s: &Stage, glass: &Glass, pixels: Range<usize>, line: i32, strip: &mut Strip) {
        let snow = self.snow(s, line);
        // The bar that rolls up it, where the camera and the set do not agree.
        let bar = |down: f32| {
            let bar = fract((down / PLACES + MIDDLE.y) / 620.0 + s.time * 0.055);
            0.82 + 0.4 * smoothstep(0.0, 0.3, bar) * smoothstep(0.62, 0.3, bar)
        };
        let change = s.mv[3] * s.mv[3];
        let bends = &glass.bends[pixels.start / EVERY..=pixels.end.div_ceil(EVERY)];
        let ends = [bends[0].at.y, bends[bends.len() - 1].at.y];
        let (bar, bars) = (bar(ends[0]), bar(ends[1]) - bar(ends[0]));
        let bars = bars / bends.len() as f32;

        // Phosphor: three stripes to a point.
        let stripes = |k: f32| {
            let (dark, lit) = (1.0 - 0.58 * k, 1.0 + 0.9 * k);
            [v3(lit, dark, dark), v3(dark, lit, dark), v3(dark, dark, lit)]
        };
        let (mask, faint) = (stripes(0.62), stripes(0.4));
        for (n, two) in bends.windows(2).enumerate() {
            let at = pixels.start / EVERY * EVERY + n * EVERY;
            let own = at.max(pixels.start)..(at + EVERY).min(pixels.end);
            let on = |a: f32, b: f32| {
                let on = (b - a) * (1.0 / EVERY as f32);
                (a + on * (own.start - at) as f32, on)
            };
            // Snow: a little always, a good deal when it slips, and nothing
            // but when the song changes.
            let much = 0.045 + 0.9 * change + if self.slip > 0.0 { 0.35 * self.torn(two[0].at.y) } else { 0.0 };
            let covers = clamp(much, 0.0, 0.92);
            let bar = (bar + bars * n as f32) * (1.0 - covers);
            let (mut beam, on_beam) = on(two[0].beam * two[0].all * bar, two[1].beam * two[1].all * bar);
            let ground = s.c[0] * two[0].all + s.c[1] * two[0].lamp;
            let flakes = s.look[0] * 1.6 * covers * two[0].all;
            for ((col, light), pixel) in strip.col[own.clone()].iter_mut().zip(&mut strip.spark[own.clone()]).zip(&glass.pixels[own]) {
                let stripe = (*pixel & 3) as usize;
                let mut flake = snow[(*pixel >> 2) as usize];
                if flake >= SHINES {
                    flake -= SHINES;
                    *light += s.c[1] * (0.24 * clamp(much * 1.6, 0.0, 1.0) * two[0].edge);
                }
                *col = *col * mask[stripe] * beam + faint[stripe] * (flakes * flake) + ground;
                beam += on_beam;
            }
        }
    }

    /// What of the cover is behind each of some pixels of a row that are in
    /// one line of the set.
    fn behind(&self, glass: &Glass, pixels: Range<usize>, line: i32, col: &mut [V3]) {
        let jog = self.lines[(line - self.first) as usize];
        let place = |n: usize| {
            let at = glass.bends[n * RUN / EVERY].at;
            v2(at.x + self.slid.x + jog.x + if self.slip > 0.0 { jog.y * self.torn(at.y) } else { 0.0 } - self.shown.from as f32, at.y + self.slid.y)
        };
        let (mut row, mut rows) = (f32::MAX, [&[][..]; 2]);
        let mut from = place(pixels.start / RUN);
        for n in pixels.start / RUN..pixels.end.div_ceil(RUN) {
            let to = place(n + 1);
            let on = (to - from) * (1.0 / RUN as f32);
            let (mut i, end) = (pixels.start.max(n * RUN), pixels.end.min((n + 1) * RUN));
            while i < end {
                let at = from + on * (i - n * RUN) as f32;
                if floor(at.y) != row {
                    row = floor(at.y);
                    rows = [0, 1].map(|more| self.shown.row(row as i32 + more));
                }
                // As many as lie between the same two rows of places.
                let (down, last) = (at.y - row, to.y - row);
                let many = if (0.0..=1.0).contains(&last) { end - i } else { ((if on.y > 0.0 { 1.0 - down } else { down } / on.y.abs()) as usize).min(end - i - 1) + 1 };
                along::read(rows[0], rows[1], v2(down, on.y), v2(at.x, on.x), &mut col[i..i + many]);
                i += many;
            }
            from = to;
        }
    }
}
