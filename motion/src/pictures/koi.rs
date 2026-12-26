// SPDX-License-Identifier: AGPL-3.0-only

//! Koi Pond: koi going about a pale jade pool, seen from above, every scale
//! of them laid over the next, their markings red, black, gold, and slate
//! blue: each bends its whole length as it swims and rows with its fins, its
//! shadow on the floor under it, lily pads over them, and now and then a ring
//! spreading on the surface.
//!
//! A row is painted from the floor up, each thing in the eights of it that it
//! comes into (../eights/koi.rs): the rings first, since what is under them is
//! seen a little out of its place, then the water, the fish, and the pads.
//! Once a frame each ring gets a table of how high it stands, and each fish
//! its shadow, at places set apart, and the part of each row it may be in.

use std::sync::{Arc, OnceLock};

use crate::day::Day;
use crate::eights::koi::{Colors, High, Kind, Koi, Lies, Looks, Nets, Own, Pad, SHAPES, Shade, Shown, Stretches, Strip, Water, fin_outline, half_wide, shown};
use crate::glsl::*;
use crate::kept::Once;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where a shadow is from what casts it.
const CAST: V2 = v2(10.0, 17.0);
/// Where the light comes from.
const LIGHT: V2 = v2(-0.6, -0.8);
const WHITE: V3 = v3(1.0, 0.985, 0.95);

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Pond>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

struct Pond {
    day: Arc<Day>,
    nets: Nets,
    deep: Arc<Deep>,
    rings: Vec<Ring>,
    fish: [Fish; FISH],
    /// How far down the middle of each pad is, and the pad.
    pads: [(f32, Pad); 7],
}

const FISH: usize = 7;

impl Pond {
    fn new(s: &Stage, row: &Row) -> Pond {
        static DEEP: Once<Lie, Deep> = Once::new();
        let t = s.time;
        let (day, many) = (Day::of(s), row.rgba.len() / 4);
        let lie = Lie { x: row.x, step: row.step, many, slid: 0.2 * s.pan, own: s.own(1.0), colors: [s.c[0], s.c[1]], least: s.look[0] };
        let pads = std::array::from_fn(|i| {
            let f = i as f32;
            let h = hash22(v2(f, 21.0));
            let odd = (i % 2) as f32;
            let at = if i < 4 { v2(655.0 + 58.0 * f - 40.0 * odd, 40.0 + 47.0 * odd + 16.0 * f) } else { v2(22.0 + 62.0 * (f - 4.0), 424.0 - 34.0 * odd) };
            // (Turning a little where they float.)
            let at = at + 5.0 * v2((t * 0.17 + f).sin(), (t * 0.13 + 2.0 * f).cos()) - 0.12 * s.pan;
            (at.y, Pad::new([row.x - at.x, row.step], 26.0 + 17.0 * h.x, TAU * h.y + 0.12 * (t * 0.11 + f).sin(), s.c[4]))
        });
        let rings: Vec<Ring> = (0..4).filter_map(|i| Ring::new(i as f32, t, row)).collect();
        Pond {
            nets: nets(s, row),
            deep: DEEP.get(lie, || Deep::new(&lie, &day)),
            day,
            fish: std::array::from_fn(|k| Fish::new(s, row, k, &rings)),
            rings,
            pads,
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let pond = s.prepared::<Frame>().0.get_or_init(|| Pond::new(s, row));
    let n = (row.y / row.step) as usize;
    let mut strip = Strip::new(row.rgba.len() / 4);
    // Where each thing is, and then the water, since that is only light where
    // something is painted over it.
    for ring in &pond.rings {
        ring.row(&mut strip, row);
    }
    let fish = pond.fish.each_ref().map(|fish| fish.mark(&mut strip, n));
    let pads = pond.pads.each_ref().map(|(y, pad)| strip.pad_at(pad, row.y - y));
    let water = Water::new(&pond.nets, n, row.step, pond.deep.row(n), s.c[0], s.c[1] - s.c[0]);
    strip.paint(&water, &pond.day, row.rgba, |strip| {
        for (it, stretches) in pond.fish.iter().zip(&fish) {
            strip.shade(&it.shade, n, row.step);
            if let Some(stretches) = stretches {
                strip.fish(&it.lies.row(&it.koi, n), &it.own, stretches);
            }
        }
        for pad in pads.iter().flatten() {
            strip.pad(pad);
        }
    });
}

// --- the water ---------------------------------------------------------------

/// How the pixels lie: the first, how far apart they are, and how many there
/// are across; and what the depth of the water and its color go by.
#[derive(Clone, Copy, PartialEq)]
struct Lie {
    x: f32,
    step: f32,
    many: usize,
    slid: V2,
    own: V2,
    colors: [V3; 2],
    least: f32,
}

/// How the water is shown at every sixteenth pixel across and down.
struct Deep {
    wide: usize,
    all: Vec<Shown>,
}

const DEEP: usize = 16;

impl Deep {
    fn new(lie: &Lie, day: &Day) -> Deep {
        // By how deep it is, which is all its colors go by.
        const STEPS: usize = 64;
        let by: Vec<Shown> = (0..=STEPS).map(|n| {
            let deep = n as f32 / STEPS as f32;
            let light = lie.colors[0].mix(lie.colors[1], deep);
            shown(day.shown(light, 0.0, lie.least), day.shown(light + 0.13, 0.0, lie.least), deep)
        }).collect();
        let (wide, high) = (lie.many.div_ceil(DEEP) + 2, (H / lie.step).round() as usize / DEEP + 2);
        let mut all: Vec<Shown> = (0..wide * high).map(|i| {
            let q = v2(lie.x + (i % wide * DEEP) as f32 * lie.step, ((i / wide * DEEP) as f32 + 0.5) * lie.step) + lie.slid;
            let deep = smoothstep(-0.1, 1.1, (q.x * 0.35 + q.y) / 640.0 + 0.3 * (fbm3(q * 0.004 + lie.own) - 0.5)) * STEPS as f32;
            let n = (deep as usize).min(STEPS - 1);
            // (The bases may come round, so what is between is counted from
            // the one before.)
            std::array::from_fn(|k| by[n][k].wrapping_add((f32::from(by[n + 1][k].wrapping_sub(by[n][k])) * (deep - n as f32)) as i16))
        }).collect();
        // (How much the light adds is as at the place before, so there has to
        // be room for that at the next one too, and for what is rounded.)
        for i in 1..all.len() {
            let next = all[i];
            for (light, dim) in all[i - 1][4..7].iter_mut().zip(next) {
                *light = (*light).min(((u16::MAX - 128).saturating_sub(dim as u16) / 246) as i16);
            }
        }
        Deep { wide, all }
    }

    /// Those above a row and below it, and how much of the way it is from the
    /// one to the other.
    fn row(&self, n: usize) -> ([&[Shown]; 2], i32) {
        ([0, 1].map(|k| &self.all[(n / DEEP + k) * self.wide..][..self.wide]), (n % DEEP * 32768 / DEEP) as i32)
    }
}

/// The light the surface lets down on the floor: two nets, led about by two
/// softer fields.
fn nets(s: &Stage, row: &Row) -> Nets {
    let t = s.time;
    let apart = if row.step <= 1.5 { 4 } else if row.step <= 3.0 { 2 } else { 1 };
    let on = apart as f32 * row.step;
    Nets::new(apart, row.rgba.len() / 4, (H / row.step).round() as usize, |n| {
        let q = v2(row.x, (n + 0.5) * row.step) + 0.2 * s.pan;
        let net = |over: f32, more: f32| [(over * 0.011 * q.x + more, over * 0.011 * on), (over * 0.011 * q.y + more, 0.0)];
        ([q * 0.012 + t * 0.12, q * 0.012 + 9.0 - t * 0.1], 0.012 * on, [net(2.0, t * 0.07), net(2.7, 4.0 - t * 0.09)])
    })
}

// --- the surface -------------------------------------------------------------

struct Ring {
    at: V2,
    /// How far out it begins and ends, where it stands so high that the light
    /// it catches can't be shown but by the point, and what its table is by.
    from: f32,
    to: f32,
    strong: f32,
    bright: Option<(f32, f32)>,
    reach: f32,
    high: High,
}

impl Ring {
    fn new(f: f32, t: f32, row: &Row) -> Option<Ring> {
        let when = t / (9.0 + 1.7 * f) + 0.27 * f;
        let h = hash22(v2(floor(when), f + 12.0));
        let s = fract(when);
        let strong = (1.0 - s) * (1.0 - s) * smoothstep(0.0, 0.06, s);
        if strong < 0.004 {
            return None;
        }
        let (from, to) = (max(190.0 * s - 43.0, 0.0), 190.0 * s + 43.0);
        // (Eight pixels may be more than all of a small one.)
        let reach = max(to, 8.0 * row.step);
        let at = v2(40.0 + 720.0 * h.x, 30.0 + 390.0 * h.y);
        let high = High::new([(row.x - at.x) / reach, row.step / reach], |far| {
            let r = reach * far.sqrt();
            if r <= from || r >= to {
                return 0.0;
            }
            let x = (r - 190.0 * s) / 11.0;
            (3.0 * x).fsin() * (-x * x * 0.35).fexp() * strong * reach / max(r, reach / 32.0) * 1024.0
        });
        let bright = (strong > 0.3).then(|| 11.0 * ((strong / 0.3).ln() / 0.35).sqrt()).map(|wide| (max(190.0 * s - wide, 0.0), 190.0 * s + wide));
        Some(Ring { at, from, to, strong, bright, reach, high })
    }

    fn row(&self, strip: &mut Strip, row: &Row) {
        let down = row.y - self.at.y;
        if down.abs() >= self.to {
            return;
        }
        let x = row.x - self.at.x;
        let sides = |from: f32, to: f32| {
            let half = |r: f32| (r * r - down * down).max(0.0).sqrt();
            let pixel = |across: f32| (across - x) / row.step;
            let (outer, inner) = (half(to), half(from));
            [(pixel(-outer), pixel(-inner) + 1.0), (pixel(inner), pixel(outer) + 1.0)]
        };
        strip.stir(&self.high, down / self.reach, sides(self.from, self.to));
        if let Some((from, to)) = self.bright.filter(|(_, to)| down.abs() < *to) {
            sides(from, to).into_iter().for_each(|pixels| strip.mark(pixels));
        }
    }
}

// --- the fish ----------------------------------------------------------------

struct Fish {
    koi: Koi,
    own: Own,
    lies: Lies,
    shade: Shade,
    /// The first row it may be in, and the pixels of each from there on that
    /// each of its shapes may be in.
    first: usize,
    rows: Vec<[(f32, f32); SHAPES]>,
}

/// A fish goes from its tail to its nose in terms of its own, in lengths of
/// itself: 1 at the nose, less than -0.85 at the tail. How far to either side
/// it goes at places along it, its fins aside: the tail, the body, and its
/// whiskers.
fn sides() -> &'static [V2; 19] {
    static SIDES: OnceLock<[V2; 19]> = OnceLock::new();
    SIDES.get_or_init(|| {
        const TAIL: [V2; 4] = [v2(-1.385, 0.25), v2(-1.345, 0.32), v2(-1.2, 0.232), v2(-1.05, 0.146)];
        const BODY: [f32; 13] = [-0.9, -0.75, -0.6, -0.45, -0.3, -0.15, 0.0, 0.15, 0.3, 0.45, 0.6, 0.75, 0.9];
        std::array::from_fn(|n| match n {
            0..4 => TAIL[n],
            4..17 => v2(BODY[n - 4], half_wide(BODY[n - 4]).max(0.06)),
            _ => v2(if n == 17 { 0.95 } else { 1.045 }, 0.135),
        })
    })
}

fn swims(s: &Stage, k: f32, t: f32) -> V2 {
    let h = hash22(v2(k, 4.0 + floor(s.seed)));
    let a = if h.y > 0.5 { t } else { -t } * (0.05 + 0.025 * h.x) + 2.4 * k;
    v2(400.0 + 330.0 * a.sin() + 90.0 * (2.3 * a + 5.0 * h.x).sin(), 225.0 + 165.0 * (1.31 * a + 6.0 * h.y).cos() + 50.0 * (2.9 * a + k).sin())
}

/// The color a fish is, at a place on it.
fn paint(kind: Kind, k: f32, paint: &[V3; 3], q: V2) -> V3 {
    let patch = || noise(v2(2.1 * q.x + 7.0 * k, 3.0 * q.y + 3.0 * k));
    match kind {
        Kind::Gold => paint[0].mix(paint[1], smoothstep(0.08, 0.2, q.y.abs())),
        Kind::Slate => paint[0].mix(paint[1], smoothstep(0.05, 0.19, q.y.abs() + 0.05 * (patch() - 0.5))),
        Kind::RedAndBlack if q.x <= 0.8 && noise(v2(3.0 * q.x + 11.0 * k + 40.0, 4.2 * q.y)) >= 0.63 => paint[2],
        _ if patch() >= 0.5 => paint[1],
        _ => paint[0],
    }
}

impl Fish {
    fn new(s: &Stage, row: &Row, n: usize, rings: &[Ring]) -> Fish {
        static COLORS: [Once<(Kind, [V3; 3]), Colors>; FISH] = [const { Once::new() }; FISH];
        let (t, k) = (s.time, n as f32);
        let long = 60.0 + 7.5 * k + 12.0 * hash1(k + 6.0);
        let way = swims(s, k, t + 0.4) - swims(s, k, t - 0.4);
        let way = way / max(way.length(), 0.001);
        let side = v2(-way.y, way.x);
        let at = swims(s, k, t) + 0.35 * s.pan;
        let kind = match modf(k * 3.0 + floor(4.0 * hash1(floor(s.seed) + 3.0)), 4.0) as u32 {
            _ if k > 5.5 => Kind::Red,
            0 => Kind::Gold,
            1 => Kind::Slate,
            2 => Kind::Red,
            _ => Kind::RedAndBlack,
        };
        let (paints, web) = match kind {
            Kind::Gold => ([s.c[5] * v3(1.0, 0.94, 0.8), s.c[5].mix(WHITE, 0.5), V3::ZERO], s.c[5].mix(s3(1.0), 0.45)),
            Kind::Slate => ([v3(0.26, 0.42, 0.6), v3(0.86, 0.9, 0.93), V3::ZERO], v3(1.0, 0.8, 0.66)),
            _ => ([WHITE, s.c[2] * v3(1.0, 0.72, 0.8), s.c[3] * 0.55], s3(1.0)),
        };
        let rows = 0.24 * (1.7 * t + k).sin() + 0.1 * (3.1 * t + 2.0 * k).sin();
        let koi = Koi::new(&Looks {
            k, kind, way, long,
            deep: 1.0 - k / 6.0,
            bending: 2.6 * t + 1.9 * k,
            rows,
            ripple: 2.0 * t + k,
            hair: 0.012 * (2.0 * t + k).sin(),
            lamp: LIGHT.dot(side),
            web,
            // (They have the color its back has at one place.)
            whisker: paint(kind, k, &paints, v2(0.1, 0.0)) * 0.8,
            paint: paints,
            water: s.c[1],
        });
        // Its shapes, bent as it is.
        let place = |c: V2| {
            let bent = 0.13 * smoothstep(0.95, -1.1, c.x) * (2.7 * c.x + 2.6 * t + 1.9 * k).fsin();
            at + (way * c.x + side * (c.y + bent)) * long
        };
        let sides = sides();
        let shapes: [Vec<V2>; SHAPES] = std::array::from_fn(|n| match n {
            0 => sides.iter().map(|c| place(*c)).chain(sides.iter().rev().map(|c| place(v2(c.x, -c.y)))).collect(),
            _ => {
                let over = if n % 2 == 0 { -1.0 } else { 1.0 };
                fin_outline((n - 1) / 2, rows).into_iter().map(|c| place(v2(c.x, over * c.y))).collect()
            }
        });
        let own = Own::new(&koi, COLORS[n].get((kind, paints), || Colors::new(|q| paint(kind, k, &paints, q))));
        let inner = |d: V2| v2(d.dot(way), d.dot(side)) * (1.0 / long);
        let lies = Lies::new(inner(v2(row.x, 0.5 * row.step) - at), v2(way.x, side.x) * (row.step / long), v2(way.y, side.y) * (row.step / long));
        let mut fish = Fish { koi, own, lies, shade: Shade::none(), first: 0, rows: Vec::new() };
        // A ring may have it out of its place, if one is near.
        let stirred: f32 = rings.iter().filter(|ring| {
            let far = (ring.at - at).length();
            far < ring.to + 1.5 * long && far > ring.from - 1.5 * long
        }).map(|ring| 3.5 * ring.strong).sum();
        // (And its edge is a little wide, and it is rounder than it is taken.)
        fish.reach(&shapes, stirred + 1.3 + 0.01 * long, row);
        fish.cast(&shapes, long, inner, at, row);
        fish
    }

    /// Which pixels of which rows it may be in, or so much outside it.
    fn reach(&mut self, shapes: &[Vec<V2>; SHAPES], more: f32, row: &Row) {
        let (top, foot) = shapes.iter().flatten().fold((f32::MAX, f32::MIN), |(top, foot), c| (top.min(c.y), foot.max(c.y)));
        let all = (H / row.step).round();
        let line = |y: f32| y / row.step - 0.5;
        let (first, last) = (line(top - more).ceil().clamp(0.0, all), (line(foot + more).floor() + 1.0).clamp(0.0, all));
        if last <= first {
            return;
        }
        self.first = first as usize;
        self.rows = vec![[(f32::MAX, f32::MIN); SHAPES]; (last - first) as usize];
        let wide = more / row.step;
        for (k, shape) in shapes.iter().enumerate() {
            // Each of its sides, from where that begins to where it ends.
            for (n, a) in shape.iter().enumerate() {
                let b = shape[(n + 1) % shape.len()];
                let (a, b) = if a.y <= b.y { (*a, b) } else { (b, *a) };
                let [from, to] = [a, b].map(|c| v2((c.x - row.x) / row.step, line(c.y) - first));
                let (high, begin) = (to.y - from.y, (from.y - wide).ceil().max(0.0));
                let lean = (to.x - from.x) / max(high, 1e-3);
                let (mut y, end) = (begin - from.y, to.y + wide);
                for row in self.rows.iter_mut().skip(begin as usize) {
                    if y + from.y > end {
                        break;
                    }
                    let [one, two] = [y - wide, y + wide].map(|y| from.x + lean * y.clamp(0.0, high));
                    row[k] = (row[k].0.min(one.min(two) - wide), row[k].1.max(one.max(two) + wide));
                    y += 1.0;
                }
            }
        }
    }

    /// Its shadow, on the floor below and to one side.
    fn cast(&mut self, shapes: &[Vec<V2>; SHAPES], long: f32, inner: impl Fn(V2) -> V2, at: V2, row: &Row) {
        let apart = if row.step <= 1.5 { 4 } else if row.step <= 3.0 { 2 } else { 1 };
        let (low, high) = shapes.iter().flatten().fold((s2(f32::MAX), s2(f32::MIN)), |(low, high), c| (low.min(*c), high.max(*c)));
        // By pixels, and those within the screen by the grid's own places.
        let more = s2(0.11 * long);
        let [low, high] = [low - more, high + more].map(|c| (c + CAST - v2(row.x, 0.5 * row.step)) / row.step);
        let (many, all) = ((row.rgba.len() / 4) as f32, (H / row.step).round());
        if high.x < 0.0 || low.x >= many || high.y < 0.0 || low.y >= all {
            return;
        }
        let from = (low.x.max(0.0) as usize) & !7;
        let places = ((high.x.min(many) as usize - from) / apart + 1).next_multiple_of(8);
        let first = low.y.max(0.0) as usize / apart;
        let rows = high.y.min(all) as usize / apart + 2 - first;
        let on = apart as f32 * row.step;
        let lies = Lies::new(inner(v2(row.x + from as f32 * row.step, 0.5 * row.step) - CAST - at), inner(v2(on, 0.0)), inner(v2(0.0, on)));
        self.shade = Shade::new(apart, first, rows, from, places, &self.own, |n| lies.row(&self.koi, n));
    }

    /// Say where in a row it and its shadow are, and hear where it is itself.
    fn mark(&self, strip: &mut Strip, n: usize) -> Option<Stretches> {
        if let Some(pixels) = self.shade.pixels(n) {
            strip.mark(pixels);
        }
        let stretches = strip.joined(*self.rows.get(n.checked_sub(self.first)?)?);
        strip.mark_all(&stretches);
        Some(stretches)
    }
}
