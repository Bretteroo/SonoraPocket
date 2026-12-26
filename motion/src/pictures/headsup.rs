// SPDX-License-Identifier: AGPL-3.0-only

//! Heads Up: a pane of glass with rings of marks and figures turning about
//! the wheel, and a sight about the cover.
//!
//! The rings never move but only turn, so where a row crosses each of them,
//! and at what angle, is worked out once and kept: along so short a stretch
//! both go by a curve that is followed by adding. The six-sided cells are
//! painted as the stretches a row has of them, and the rest thing by thing,
//! each only in the rows and at the pixels where it is.

use std::ops::Range;
use std::sync::Arc;

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel, and the arc about it that a list's rows start on.
const WHEEL: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// From one of the six-sided cells to the next beside it, and half as far as
/// to the next right below it.
const CELL: V2 = v2(26.0, 22.516_65);
/// How many pixels there are from one place where what is soft is worked out
/// to the next.
const EVERY: usize = 8;
/// How much of what is lit is in the picture itself; the rest dazzles.
const DIM: f32 = 0.1;

/// What a ring is made of.
#[derive(Clone, Copy)]
enum Kind {
    /// Fine marks all round, every tenth a long one.
    Marks,
    /// Heavy arcs, broken here and there.
    Arcs,
    Dashes,
    /// Words, as they look from too far off to read.
    Words,
    /// A line with a bright bead or two running round it.
    Beads,
    /// Bars, each as long as something is loud.
    Bars,
    Diamonds,
}

struct Ring {
    k: f32,
    kind: Kind,
    /// How far from the wheel it is.
    r: f32,
    hue: V3,
    /// How far it has turned, in whole turns.
    turned: f64,
}

/// What a row has of a ring: some pixels, and how far outside the ring they
/// are, and at what angle about the wheel, in turns.
struct Crossing {
    pixels: Range<usize>,
    out: Curve,
    turns: Curve,
}

/// A number along some pixels: what it is at the first, how much more at the
/// next, and how much more than that each time after.
#[derive(Clone, Copy)]
struct Curve([f32; 3]);

impl Curve {
    /// Through what it is at the first pixel and at two more, so far on.
    fn through(a: f32, b: f32, c: f32, on: f32) -> Curve {
        let bend = (a - 2.0 * b + c) / (on * on);
        Curve([a, (b - a) / on + bend * 0.5 * (1.0 - on), bend])
    }

    /// In whole numbers, so many to one, and so many times as much.
    fn whole(self, times: f32, more: f32) -> Steps {
        let k = times * 65_536.0;
        Steps { now: ((self.0[0] * times + more) * 65_536.0) as i32, on: (self.0[1] * k) as i32, bend: (self.0[2] * k) as i32 }
    }
}

struct Steps {
    now: i32,
    on: i32,
    bend: i32,
}

impl Steps {
    #[inline(always)]
    fn next(&mut self) -> i32 {
        let now = self.now;
        self.now += self.on;
        self.on += self.bend;
        now
    }
}

const PART: f32 = 1.0 / 65_536.0;

/// What of a row is always the same.
struct Still {
    ground: Vec<V3>,
    /// At what angle about the wheel every eighth pixel is, in turns.
    turns: Vec<f32>,
    crossings: Vec<Crossing>,
}

struct Frame {
    still: Arc<Kept<Still>>,
    rings: Vec<Ring>,
    /// The first cell in sight, in halves, and how awake each is, by rows.
    first: (i32, i32),
    wide: usize,
    awake: Vec<f32>,
    /// Where the sweep is, in turns.
    sweep: f32,
    sight: Sight,
    /// How far the trace of the sound is from its middle, from where it begins
    /// on.
    trace: Vec<f32>,
    /// How much is seen at each pixel, from the first on where that is not all.
    hush: Vec<f32>,
}

/// The sight about the cover: where it is, half how large the cover is and
/// half how far apart the corners are, and how far it is turned.
struct Sight {
    at: V2,
    body: f32,
    big: f32,
    turned: f32,
}

pub fn prepare(s: &Stage) -> Prep {
    static KEPT: Keeper<Still> = Keeper::new();
    let t = s.time;
    let rings = (0..13)
        .map(|i| {
            let k = i as f32;
            let h = hash22(v2(k + 3.0, 8.0));
            let kind = [Kind::Marks, Kind::Arcs, Kind::Dashes, Kind::Words, Kind::Beads, Kind::Bars, Kind::Diamonds][(i * 3 + 1) % 7];
            let way = if i % 2 == 0 { 1.0 } else { -1.0 };
            let turned = way * (f64::from(0.012 + 0.03 * h.y) * f64::from(t) + f64::from(0.05 * s.mv[1] * (0.6 + 0.8 * h.x)));
            let hue = if matches!(kind, Kind::Diamonds) || i == 3 { s.c[3] } else { s.c[2] };
            let pulse = 0.72 + 0.28 * (t * (0.5 + h.x) + 5.0 * h.y).fsin();
            Ring {
                k,
                kind,
                r: if i < 6 { ARC + 134.0 - 23.0 * k - 7.0 * h.x } else { ARC - 8.0 - 52.0 * (k - 6.0) - 18.0 * h.x },
                hue: hue * (pulse * if i == 3 { 0.37 } else { 0.17 }),
                turned: turned / f64::from(TAU),
            }
        })
        .collect();

    let aside = s.pan * 0.2;
    let (low, high) = (s.to_sonora(0.0, 0.0) + aside, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + aside);
    let first = (floor(low.x / CELL.x * 2.0) as i32 - 1, floor(low.y / CELL.y) as i32);
    let wide = floor(high.x / CELL.x * 2.0) as i32 + 3 - first.0;
    let drift = v2(0.09 * t, -0.05 * t);
    let awake = (first.1..=floor(high.y / CELL.y) as i32 + 1).flat_map(|y| (first.0..first.0 + wide).map(move |x| (x, y)));
    // (There are cells only where both are even, or both odd.)
    let awake = awake.map(|(x, y)| if (x + y) % 2 == 0 { smoothstep(0.62, 0.95, noise(v2(x as f32, y as f32) * 0.13 + drift)) } else { 0.0 }).collect();

    let mix_of = |n: usize| mix(s.ring[n], s.art[n], s.art[3]);
    let body = mix_of(2);
    let loose = 1.0 - smoothstep(0.0, 1.0, 1.0 - s.mv[3]);
    let loose = loose * loose;

    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    let trace = (0..s.screen.0)
        .map(|i| {
            let x = low.x + (i as f32 + 0.5) * step - 40.0;
            if x <= 0.0 || x >= 250.0 {
                return 0.0;
            }
            let env = (3.14159 * x / 250.0).fsin() * (0.25 + 0.75 * s.page[2]);
            env * (13.0 * (x * 0.07 - 3.0 * t).fsin() * noise(v2(x * 0.02 - t, 3.0)) + 9.0 * (noise(v2(x * 0.2 - 9.0 * t, 5.0)) - 0.5))
        })
        .collect();
    let hush = (0..s.screen.0).map(|i| 1.0 - 0.52 * smoothstep(340.0, 470.0, s.to_sonora(i as f32 + 0.5, 0.0).x) * (1.0 - s.page[0]));
    prepared(Frame {
        still: KEPT.take(s),
        rings,
        first,
        wide: wide as usize,
        awake,
        sweep: fract(0.055 * t + 0.5),
        sight: Sight { at: v2(mix_of(0), mix_of(1)), body, big: body * (1.2 + 0.9 * loose) + 1.2 * (t * 2.0).fsin(), turned: 1.6 * loose },
        trace,
        hush: hush.skip_while(|hush| *hush >= 1.0).collect(),
    })
}

// --- a row -------------------------------------------------------------------

/// A row being painted. What is lit is seen dimly, and dazzles.
struct Pane {
    strip: Strip,
    dazzles: f32,
}

/// A color as it is seen, and as it dazzles.
#[derive(Clone, Copy)]
struct Hue(V3, V3);

impl Pane {
    fn hue(&self, color: V3) -> Hue {
        Hue(color * DIM, color * self.dazzles)
    }

    #[inline(always)]
    fn light(&mut self, i: usize, hue: Hue, much: f32) {
        self.strip.col[i] += hue.0 * much;
        self.strip.spark[i] += hue.1 * much;
    }
}

impl Still {
    fn new(s: &Stage, strip: &Strip, rings: &[Ring]) -> Still {
        let y = strip.y;
        let every = |of: &dyn Fn(V2) -> V3| (0..=strip.col.len().div_ceil(EVERY)).map(|i| of(v2(strip.at(i * EVERY), y))).collect::<Vec<V3>>();
        let ground = every(&|p| s.c[0] + s.c[1] * (0.05 * smoothstep(700.0, 100.0, (p - v2(420.0, 225.0)).length())));
        let turns = |x: f32| (y - WHEEL.y).atan2(WHEEL.x - x) / TAU;
        let dy = y - WHEEL.y;
        let crossings = rings.iter().map(|ring| {
            let (from, to) = match ring.kind {
                Kind::Marks => (-1.0, 11.0),
                Kind::Arcs => (-9.0, 9.0),
                Kind::Dashes => (-2.6, 2.6),
                Kind::Words => (-5.0, 5.0),
                Kind::Beads => (-4.4, 8.0),
                Kind::Bars => (-11.0, 11.0),
                Kind::Diamonds => (-10.0, 5.8),
            };
            let across = |r: f32| WHEEL.x - max(r * r - dy * dy, 0.0).sqrt();
            let pixels = strip.within(across(ring.r + to), across(ring.r + from));
            let on = pixels.len().div_ceil(2).max(1);
            let at = |n: usize| strip.at(pixels.start + n * on);
            let out = |n: usize| v2(at(n) - WHEEL.x, dy).length() - ring.r;
            let angle = |n: usize| turns(at(n));
            let on = on as f32;
            Crossing { out: Curve::through(out(0), out(1), out(2), on), turns: Curve::through(angle(0), angle(1), angle(2), on), pixels }
        });
        Still { crossings: crossings.collect(), ground, turns: (0..=strip.col.len().div_ceil(EVERY)).map(|i| turns(strip.at(i * EVERY))).collect() }
    }
}

impl Frame {
    /// The cells: the stretches a row has of them, whose sides go straight
    /// down in the middle and lean toward each other above and below.
    fn cells(&self, s: &Stage, strip: &mut Strip) {
        let (x, y) = (strip.x + 0.2 * s.pan.x, strip.y + 0.2 * s.pan.y);
        let down = floor(y / CELL.y);
        for (row, off) in [(down as i32, y - down * CELL.y), (down as i32 + 1, (down + 1.0) * CELL.y - y)] {
            let half = 2.0 * (13.0 - 0.866_025_4 * off);
            if half <= 0.0 {
                continue;
            }
            let cells = &self.awake[(row - self.first.1) as usize * self.wide..][..self.wide];
            for (n, awake) in cells.iter().enumerate().skip(((self.first.0 + row) & 1) as usize).step_by(2) {
                let middle = (self.first.0 + n as i32) as f32 * 0.5 * CELL.x - (x - strip.x);
                let all = strip.within(middle - min(half, 13.0), middle + min(half, 13.0));
                if *awake > 0.0 {
                    let wash = s.c[2] * (0.012 * awake);
                    for col in &mut strip.col[all.clone()] {
                        *col += wash;
                    }
                }
                let line = s.c[2] * (0.012 + 0.03 * awake);
                let plain = max(min(11.8, half - 2.4), 0.0);
                let plain = strip.within(middle - plain, middle + plain);
                for i in (all.start..plain.start.min(all.end)).chain(plain.end.max(all.start)..all.end) {
                    let far = (strip.at(i) - middle).abs();
                    strip.col[i] += line * smoothstep(1.2, 0.3, min(13.0 - far, 0.5 * (half - far)));
                }
            }
        }
    }

    fn ring(&self, s: &Stage, pane: &mut Pane, ring: &Ring, crossing: &Crossing) {
        let pixels = crossing.pixels.clone();
        if pixels.is_empty() {
            return;
        }
        let hue = pane.hue(ring.hue);
        let mut out = crossing.out.whole(1.0, 0.0);
        // So many marks go round it. Which one a pixel is at, counted from
        // where the ring began, and how far into it.
        let many = match ring.kind {
            Kind::Marks => 360.0,
            Kind::Arcs => 9.0,
            Kind::Dashes => 150.0,
            Kind::Beads => 9.0,
            Kind::Bars => 220.0,
            Kind::Diamonds => 60.0,
            Kind::Words => 0.0,
        };
        let turned = ring.turned * f64::from(many);
        let whole = turned.floor();
        let mut marks = crossing.turns.whole(many, (turned - whole) as f32);
        // How far it is round the ring from one mark to the next.
        let apart = if many > 0.0 { TAU * ring.r / many } else { 0.0 };
        let number = |at: i32| (at >> 16) as f32 + whole as f32;
        let part = |at: i32| (at & 0xffff) as f32 * PART;
        match ring.kind {
            Kind::Marks => {
                for i in pixels {
                    let (w, at) = (out.next() as f32 * PART, marks.next() + 0x8000);
                    let mut on = smoothstep(1.0, 0.3, w.abs());
                    let x = (part(at) - 0.5).abs() * apart;
                    if x < 1.1 && w >= 0.0 {
                        let n = (at >> 16) + (whole as i64).rem_euclid(360) as i32;
                        if w <= if n % 10 == 0 { 11.0 } else if n % 5 == 0 { 7.0 } else { 4.0 } {
                            on = max(on, smoothstep(1.1, 0.4, x));
                        }
                    }
                    if on > 0.0 {
                        pane.light(i, hue, on);
                    }
                }
            }
            Kind::Arcs => {
                for i in pixels {
                    let (w, at) = ((out.next() as f32 * PART).abs(), marks.next());
                    let on = if w > 7.0 {
                        0.6 * smoothstep(1.0, 0.3, (w - 8.0).abs())
                    } else if w < 5.0 && part(at) <= 0.35 + 0.5 * hash1(number(at) + 5.0 * ring.k) {
                        0.62 * smoothstep(5.0, 4.0, w)
                    } else {
                        continue;
                    };
                    pane.light(i, hue, on);
                }
            }
            Kind::Dashes => {
                for i in pixels {
                    let (w, at) = (out.next() as f32 * PART, marks.next());
                    if part(at) >= 0.36 {
                        pane.light(i, hue, smoothstep(2.6, 1.6, w.abs()));
                    }
                }
            }
            Kind::Words => {
                let y = pane.strip.y - WHEEL.y;
                let mut turns = crossing.turns.0;
                for i in pixels {
                    let r = v2(pane.strip.at(i) - WHEEL.x, y).length();
                    let b = (f64::from(turns[0]) + ring.turned) * f64::from(TAU);
                    turns = [turns[0] + turns[1], turns[1] + turns[2], turns[2]];
                    let at = (b * f64::from(r)) as f32 * (1.0 / 4.3);
                    let n = floor(at);
                    let u = v2(at - n, (r - ring.r + 5.0) * 0.1);
                    if u.x > 0.8 || u.y < 0.0 || u.y > 1.0 {
                        continue;
                    }
                    let c = (u * v2(3.0, 5.0)).floor();
                    if hash2(c + (n * 3.7 + ring.k)) >= 0.46 && hash1(n + 31.0 * ring.k) >= 0.2 && noise(v2(n * 0.09, ring.k)) >= 0.25 {
                        pane.light(i, hue, 1.0);
                    }
                }
            }
            Kind::Beads => {
                for i in pixels {
                    let (w, at) = (out.next() as f32 * PART, marks.next());
                    let mut on = smoothstep(1.2, 0.4, w.abs());
                    // (There are three beads, one in the middle of every three
                    // of these.)
                    let from = ((at >> 16) + (whole as i64).rem_euclid(3) as i32).rem_euclid(3) as f32 + part(at) - 1.5;
                    let far = v2(from * apart, w).length();
                    if far < 4.4 {
                        on += 1.4 * smoothstep(4.4, 3.2, far);
                    }
                    if part(at) >= 0.5 {
                        on = max(on, 0.7 * smoothstep(1.0, 0.3, (w - 7.0).abs()));
                    }
                    if on > 0.0 {
                        pane.light(i, hue, on);
                    }
                }
            }
            Kind::Bars => {
                let loud = 0.35 + 0.65 * s.page[2];
                for i in pixels {
                    let (w, at) = (out.next() as f32 * PART, marks.next());
                    if part(at) >= 0.3 && w.abs() <= 11.0 * (0.2 + 0.8 * noise(v2(number(at) * 0.37, s.time * 2.6)) * loud) {
                        pane.light(i, hue, 1.0);
                    }
                }
            }
            Kind::Diamonds => {
                for i in pixels {
                    let (w, at) = (out.next() as f32 * PART, marks.next());
                    let x = (part(at) - 0.5).abs() * apart;
                    let edge = x * 0.8 + w.abs() - 5.0;
                    let mut on = smoothstep(1.0, 0.3, (w + 9.0).abs());
                    if edge < 0.8 && hash1(number(at) + ring.k) >= 0.4 {
                        on = max(on, smoothstep(0.8, -0.4, edge));
                    }
                    if on > 0.0 {
                        pane.light(i, hue, on);
                    }
                }
            }
        }
    }

    /// A sweep goes round, and leaves a glow behind it.
    fn sweep(&self, s: &Stage, pane: &mut Pane, turns: &[f32]) {
        const BEHIND: f32 = 0.14;
        let dy = pane.strip.y - WHEEL.y;
        let across = |r: f32| WHEEL.x - max(r * r - dy * dy, 0.0).sqrt();
        let all = pane.strip.within(across(ARC + 6.0), across(200.0));
        let hue = pane.hue(s.c[2] * 0.05);
        // How far behind it a place is, in turns.
        let behind = |turns: f32| fract(self.sweep - turns);
        for (n, ends) in turns.windows(2).enumerate() {
            let pixels = (n * EVERY).max(all.start)..((n + 1) * EVERY).min(all.end);
            if pixels.is_empty() || behind(ends[0]) >= BEHIND && behind(ends[1]) >= BEHIND {
                continue;
            }
            let on = (ends[1] - ends[0]) * (1.0 / EVERY as f32);
            for i in pixels {
                let behind = behind(ends[0] + (i - n * EVERY) as f32 * on);
                if behind < BEHIND {
                    pane.light(i, hue, smoothstep(BEHIND, 0.0, behind));
                }
            }
        }
    }

    /// The sight about the cover: four corners, a broken ring, and what it has
    /// to say about it.
    fn sight(&self, s: &Stage, pane: &mut Pane) {
        let Sight { at, body, big, turned } = self.sight;
        let y = pane.strip.y - at.y;
        let hue = pane.hue(s.c[3] * 0.62);
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            const REACH: f32 = 14.2;
            let middle = turn(v2(sx, sy) * (big - 7.5), -turned);
            let dy = y - middle.y;
            if dy.abs() >= REACH {
                continue;
            }
            let half = (REACH * REACH - dy * dy).sqrt();
            for i in pane.strip.within(at.x + middle.x - half, at.x + middle.x + half) {
                let c = turn(v2(pane.strip.at(i) - at.x, y), turned) * v2(sx, sy);
                if c.x < 0.0 || c.y < 0.0 {
                    continue;
                }
                let side = |x: f32, y: f32| max((x - big).abs() - 1.3, max(y - big - 1.3, big - 17.0 - y));
                let corner = min(side(c.x, c.y), side(c.y, c.x));
                if corner < 0.8 {
                    pane.light(i, hue, smoothstep(0.8, -0.8, corner));
                }
            }
        }
        let hue = pane.hue(s.c[2] * 0.3);
        let (inner, outer) = (1.62 * body - 1.3, max(1.7 * body + 3.6, 1.62 * body + 1.3));
        if y.abs() < outer {
            let (far, near) = ((outer * outer - y * y).sqrt(), max(inner * inner - y * y, 0.0).sqrt());
            for pixels in [pane.strip.within(at.x - far, at.x - near), pane.strip.within(at.x + near, at.x + far)] {
                for i in pixels {
                    let c = v2(pane.strip.at(i) - at.x, y);
                    let (r, turns) = (c.length(), c.y.fatan2(c.x) * (1.0 / TAU));
                    let mut halo = 0.0;
                    let line = (r - 1.62 * body).abs();
                    if line < 1.3 && fract(turns * 4.0 + 0.03 * s.time) >= 0.3 {
                        halo = smoothstep(1.3, 0.5, line);
                    }
                    if (r - 1.7 * body).abs() <= 3.6 {
                        let mark = (fract(turns * 72.0 - 0.04 * s.time) - 0.5).abs() * (TAU / 72.0) * r;
                        halo = max(halo, 0.7 * smoothstep(1.1, 0.4, mark));
                    }
                    if halo > 0.0 {
                        pane.light(i, hue, halo);
                    }
                }
            }
        }
        // Two lines through the middle of it, that begin some way out.
        let hue = pane.hue(s.c[2] * 0.1);
        let end = pane.strip.from(420.0 + 1e-3);
        if y.abs() >= 1.8 * body {
            for i in pane.strip.within(at.x - 1.0, at.x + 1.0) {
                if i < end {
                    pane.light(i, hue, smoothstep(1.0, 0.3, (pane.strip.at(i) - at.x).abs()));
                }
            }
        }
        if y.abs() < 1.0 {
            let much = smoothstep(1.0, 0.3, y.abs());
            let (left, right) = (pane.strip.from(at.x - 1.8 * body), pane.strip.from(at.x + 1.8 * body));
            for i in (0..left.min(end)).chain(right..end.max(right)) {
                pane.light(i, hue, much);
            }
        }
    }

    /// At the foot, a trace of the sound; and a column of figures that never
    /// stops, and an alarm, low down, for no very good reason.
    fn rest(&self, s: &Stage, pane: &mut Pane) {
        let aside = s.pan * 0.2;
        let y = pane.strip.y + aside.y;
        let foot = y - 404.0;
        if foot.abs() < 26.0 {
            let hue = pane.hue(s.c[2]);
            let from = 40.0 - aside.x;
            let middle = 0.13 * smoothstep(0.9, 0.2, foot.abs());
            for i in pane.strip.within(from, from + 250.0) {
                let trace = self.trace[i];
                let mut on = 0.4 * smoothstep(1.7, 0.4, (foot - trace).abs());
                if foot * trace >= 0.0 && foot.abs() <= trace.abs() {
                    on += 0.07;
                }
                if middle > 0.0 && fract((pane.strip.at(i) - from) * (1.0 / 8.0)) >= 0.5 {
                    on += middle;
                }
                if on > 0.0 {
                    pane.light(i, hue, on);
                }
            }
        }
        let down = y - 60.0;
        if down > 0.0 && down < 310.0 {
            let row = floor(down / 8.0 + floor(s.time * 3.0));
            let part = fract(down / 8.0);
            if part <= 0.72 {
                let (hue, from) = (pane.hue(s.c[2] * 0.24), 14.0 - aside.x);
                for i in pane.strip.within(from, from + 15.0) {
                    let x = max(pane.strip.at(i) - from, 0.0) / 5.0;
                    let k = v2(floor(fract(x) * 3.0) + row * 3.1, floor(part * 5.0) + floor(x) * 7.0);
                    if fract(x) <= 0.8 && hash2(k) >= 0.5 {
                        pane.light(i, hue, 1.0);
                    }
                }
            }
        }
        let high = (y - 36.0).abs() - 7.0;
        if high < 1.6 {
            let hue = pane.hue(s.c[4]);
            let blinks = fract(s.time * 0.45) >= 0.5;
            let middle = 303.0 - aside.x;
            for i in pane.strip.within(middle - 27.6, middle + 27.6) {
                let edge = max((pane.strip.at(i) - middle).abs() - 26.0, high);
                let on = 0.42 * smoothstep(0.8, -0.8, edge.abs() - 0.8) + if blinks { 0.3 * smoothstep(0.8, -0.8, edge + 3.0) } else { 0.0 };
                if on > 0.0 {
                    pane.light(i, hue, on);
                }
            }
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let still = frame.still.row_at([strip.y, strip.x, strip.step], 1, [0.0; 2], 1.0, |all| all.push(Still::new(s, &strip, &frame.rings)));
    let still = &still[0];
    along::shade(&mut strip.col, &still.ground, EVERY);
    frame.cells(s, &mut strip);
    // The lines of the glass, and the least waver in it.
    let line = 0.9 + 0.1 * (strip.y * TAU / 3.0).fsin();
    let mut pane = Pane { strip, dazzles: 0.95 * line * (1.0 + 0.5 * s.mv[3]) };
    for (ring, crossing) in frame.rings.iter().zip(&still.crossings) {
        frame.ring(s, &mut pane, ring, crossing);
    }
    frame.sweep(s, &mut pane, &still.turns);
    frame.sight(s, &mut pane);
    frame.rest(s, &mut pane);
    let mut strip = pane.strip;
    let first = strip.col.len() - frame.hush.len();
    along::times(&mut strip.col[first..], &frame.hush);
    along::times(&mut strip.spark[first..], &frame.hush);
    strip.finish(s, row);
}
