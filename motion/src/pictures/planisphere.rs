// SPDX-License-Identifier: AGPL-3.0-only

//! A wheel of the night sky, engraved and gilded, its pole at the
//! controller's own wheel: turn that and the heavens go round. The figures
//! drawn on it are of nobody's stars.
//!
//! Its lines are a pixel or two wide, and break up unless it is drawn at
//! every pixel. Sonora works out nine stars at each point, and what each is
//! joined to, which is more than a small processor can do ten times a
//! second. Here the stars that show, and the lines between them, are worked
//! out once a frame, and each row goes along those that cross it and puts
//! down how much gold and how much starlight its pixels have. What is soft
//! (the clouds, the glow about the stars, the gleam on the gold) is worked out
//! at every fourth pixel each way, a third of it at a time while only the sky
//! turns, which it does slowly. What stays where it is on the screen is kept:
//! the circles, the brass ring, and the wood, which moves only with the wheel.
//! The color of a pixel comes last, for eight of them at a time
//! (../../lanes/planisphere.c).

use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::along;
use crate::eights::planisphere::{self as paint, Edge, Inks, KINDS, Marks, Sky, Wood};
use crate::eights::{Even, Rows, Turns, corners, part14, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::paint::{Bands, Strip};
use crate::spread::Looks;
use crate::whole::{self as rows, Before, Light, part};
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The wheel's middle, which the sky turns about, and the chart's edge.
const POLE: V2 = v2(988.25, 263.75);
const DISK: f32 = 652.0 + 56.0;
/// The brass ring round the chart ends here, and the case begins.
const CASE: f32 = DISK + 26.0;
/// How far apart the chart's circles are.
const RING: f32 = 88.0;
/// How far the sun's path is from its own middle, and that from the pole.
const PATH: f32 = 452.0;
const OFF_POLE: V2 = v2(122.620_38, 126.254_67);
/// So far in from its edge, the chart is darker than elsewhere.
const DARKER: f32 = 50.0;
/// How far from the middle of a star it is worked out at every pixel, and how
/// wide one of the small ones is.
const NEAR: f32 = 12.0;
const SPECK: f32 = 1.1;
/// How many days there are.
const DAYS: f32 = 365.0;

/// A star with a name, or that would have one.
struct Star {
    at: V2,
    size: f32,
    /// How wide its disk is, how far its glow is seen, and how much of its
    /// light it has just now.
    wide: f32,
    glow: f32,
    twinkle: f32,
}

/// One of the small stars, without number: how bright it is, and how thick
/// the Milky Way has to be for it to show.
struct Speck {
    at: V2,
    light: f32,
    least: f32,
}

/// A line in gold, from one star to another or out from the pole.
struct Line {
    from: V2,
    to: V2,
    /// Which way it goes, as long as one, and one over both parts of that.
    way: V2,
    over: V2,
    long: f32,
    pole: bool,
}

/// How far on they go from the stars they begin and end at.
const CLEAR: (f32, f32) = (7.0, 11.0);
/// How far from its middle a line is seen, how far it is whole, and how strong
/// it is: one from the pole, and one between stars.
const LINES: [[f32; 3]; 2] = [[1.0, 0.25, 0.34], [1.15, 0.35, 0.72]];

impl Line {
    fn new(from: V2, to: V2, pole: bool) -> Line {
        let long = from.distance(to);
        let way = (to - from) * (1.0 / max(long, 0.01));
        // (One that is as good as level, or upright, is no more so than this.)
        let over = |v: f32| 1.0 / if v.abs() < 1e-5 { 1e-5 } else { v };
        Line { from, to, way, over: v2(over(way.x), over(way.y)), long, pole }
    }

    /// How much gold there is of either kind of line so far from its middle:
    /// for every 64th of a unit, in 32768ths.
    fn across() -> &'static [Vec<i16>; 2] {
        static ACROSS: OnceLock<[Vec<i16>; 2]> = OnceLock::new();
        ACROSS.get_or_init(|| LINES.map(|[wide, whole, strong]| (0..80).map(|n| part(strong * smoothstep(wide, whole, (n as f32 + 0.5) / 64.0))).collect()))
    }

    /// Put down what of it is in a row, from a pixel on.
    fn row(&self, strip: &Strip, from: usize, marks: &mut Marks) {
        let kind = usize::from(!self.pole);
        let wide = LINES[kind][0];
        let down = strip.y - self.from.y;
        // Where the row goes through its middle, and where it is between its
        // two ends.
        let middle = self.from.x + down * self.way.x * self.over.y;
        let half = wide * self.over.y.abs();
        let end = |far: f32| self.from.x + (far - down * self.way.y) * self.over.x;
        let (one, other) = (end(CLEAR.0 - 0.1), end(self.long - CLEAR.0 + 0.1));
        let pixels = strip.within(max(middle - half, min(one, other)), min(middle + half, max(one, other)));
        let pixels = pixels.start.max(from)..pixels.end;
        if pixels.is_empty() {
            return;
        }
        marks.at(pixels.clone());
        let across = &Line::across()[kind];
        let first = strip.at(pixels.start) - self.from.x;
        // How far to the side of it a pixel is, 65536 to a unit.
        let whole = |v: f32| (v * 65536.0) as i32;
        let (mut aside, on) = (whole(first * self.way.y - down * self.way.x), whole(strip.step * self.way.y));
        let far = first * self.way.x + down * self.way.y;
        let (gold, step) = (&mut marks.gold()[pixels.clone()], strip.step * self.way.x);
        let last = far + step * (pixels.len() - 1) as f32;
        let near = |far: f32| min(far, self.long - far);
        if min(near(far), near(last)) >= CLEAR.1 {
            for gold in gold {
                let much = across.get((aside.unsigned_abs() >> 10) as usize).map_or(0, |v| *v);
                *gold = (*gold).max(much);
                aside += on;
            }
        } else {
            for (i, gold) in gold.iter_mut().enumerate() {
                let off = aside as f32 * (1.0 / 65536.0);
                let near = near(far + step * i as f32);
                let clear = smoothstep(CLEAR.0, CLEAR.1, (near * near + off * off).sqrt());
                let much = across.get((aside.unsigned_abs() >> 10) as usize).map_or(0, |v| *v);
                *gold = (*gold).max((f32::from(much) * clear) as i16);
                aside += on;
            }
        }
    }
}

/// How the rows lie: where the first pixel is across, how far on the next is,
/// how many there are, and how many rows.
#[derive(Clone, Copy, PartialEq)]
struct Lie {
    x: f32,
    step: f32,
    many: usize,
    rows: usize,
}

/// Where what is soft is worked out: at every so many pixels each way, from
/// the first that is on the chart in any row.
#[derive(Clone, Copy, PartialEq)]
struct Places {
    lie: Lie,
    every: usize,
    from: usize,
    wide: usize,
    high: usize,
}

impl Places {
    fn of(row: &Row) -> Places {
        let lie = Lie { x: row.x, step: row.step, many: row.rgba.len() / 4, rows: (H / row.step).round() as usize };
        // (About 5 of Sonora's units apart.)
        let every = if lie.step > 1.5 { 2 } else if lie.step > 0.75 { 4 } else { 8 };
        let from = (((POLE.x - DISK - lie.x) / lie.step).max(0.0) as usize).min(lie.many) / (8 * every) * (8 * every);
        // (They are read by eights, and the one after each.)
        let wide = (lie.many - from).div_ceil(8 * every) * 8 + 8;
        Places { lie, every, from, wide, high: (lie.rows - 1) / every + 2 }
    }

    fn across(&self, i: usize) -> f32 {
        self.lie.x + (self.from + i * self.every) as f32 * self.lie.step
    }
    fn down(&self, k: usize) -> f32 {
        ((k * self.every) as f32 + 0.5) * self.lie.step
    }
    /// How far on the next is.
    fn on(&self) -> f32 {
        self.every as f32 * self.lie.step
    }
}

/// How the gold gleams: in rays round the pole, some of which go to and fro a
/// little. For one place: which way it is from the pole, as a cosine and a
/// sine of four times the angle, and the rays that stay where they are.
fn ray(d: V2) -> [f32; 3] {
    let a = d.y.atan2(-d.x);
    let (sin, cos) = (4.0 * a).sin_cos();
    [cos, sin, 0.5 * (a * 2.9 + 0.8).cos().abs().powi(20)]
}

/// How much it gleams there, when they have gone so far.
fn gleam([cos, sin, still]: [f32; 3], lean: V2) -> f32 {
    // (That is a cosine to the eighth power.)
    (0.5 + 0.5 * (cos * lean.x - sin * lean.y)).powi(4) + still
}

struct Frame {
    /// How far the sky has turned, and the same as a cosine and a sine.
    turned: f32,
    way: V2,
    /// How far the rays have gone (`gleam`).
    lean: V2,
    /// The middle of the sun's path.
    sun: V2,
    stars: Vec<Star>,
    specks: Vec<Speck>,
    lines: Vec<Line>,
    /// Which of the stars, the specks, and the lines come into which rows.
    bands: [Bands; 3],
    inks: Inks,
    looks: Arc<Looks>,
    /// How much more light a new song brings.
    more: f32,
    /// Whether the wheel is where it was a frame ago.
    still: bool,
    soft: Before<Arc<Soft>, 3>,
}

/// Star `n` of ring `k`, of `many`: its angle on the chart, how far out, and
/// how bright.
fn star_at(day: f32, k: f32, n: f32, many: f32) -> V3 {
    let n1 = modf(n, many);
    let h = hash22(v2(n1, k * 7.0 + 3.0 + day));
    let size = hash2(v2(k + 11.0, n1 + 40.0 + day));
    v3((n + 0.5 + 0.72 * (h.x - 0.5)) / many * TAU, (k + 0.5 + 0.7 * (h.y - 0.5)) * RING, size)
}

/// How many stars a ring has.
fn many(k: f32) -> f32 {
    floor(5.0 + 3.6 * k)
}

pub fn prepare(s: &Stage) -> Prep {
    static WAS: AtomicU32 = AtomicU32::new(0);
    let t = s.time;
    let day = floor(s.seed);
    let turned = 0.006 * t + 0.048 * s.mv[1];
    let (sin, cos) = turned.sin_cos();
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let corners = [low, high, v2(low.x, high.y), v2(high.x, low.y)].map(|corner| corner - POLE);
    // From the chart, which turns, to the screen: by an angle, and by a place.
    let along = |angle: f32| {
        let (sin, cos) = (angle - turned).sin_cos();
        v2(-cos, sin)
    };
    let onto = |q: V2| POLE + v2(-q.x * cos - q.y * sin, q.y * cos - q.x * sin);

    // How far round the pole the screen reaches, and how near to it.
    let angles = corners.map(|d| d.y.atan2(-d.x) + turned);
    let (first, last) = angles.iter().fold((f32::MAX, f32::MIN), |(first, last), a| (min(first, *a), max(last, *a)));
    let nearest = v2(clamp(POLE.x, low.x, high.x), clamp(POLE.y, low.y, high.y)).distance(POLE);
    let round = |parts: f32| floor(first / TAU * parts) as i32 - 2..=floor(last / TAU * parts) as i32 + 2;

    let (mut stars, mut lines) = (Vec::new(), Vec::new());
    for n in round(24.0) {
        lines.push(Line::new(POLE, POLE + along(n as f32 / 24.0 * TAU) * (DISK + 20.0), true));
    }
    // A line goes no further than the next star along or the next ring.
    for k in (nearest / RING) as i32 - 1..=(DISK / RING) as i32 {
        let k = k as f32;
        if k < 1.0 {
            continue;
        }
        for n in round(many(k)) {
            let n = n as f32;
            let star = star_at(day, k, n, many(k));
            let (at, size) = (POLE + along(star.x) * star.y, star.z);
            // The glow is seen until it is less than a third of the least
            // step a screen makes.
            let glow = max(7.0 * max(375.0 * size, 1.0).ln(), NEAR);
            stars.push(Star { at, size, wide: 1.3 + 3.0 * size * size * size, glow, twinkle: 0.82 + 0.18 * (t * (0.6 + 1.6 * size) + 40.0 * star.x).sin() });
            // On to the next round the ring, and out to the ring beyond.
            let mut join = |other: V3| lines.push(Line::new(at, POLE + along(other.x) * other.y, false));
            let link = hash2(v2(modf(n, many(k)) + 5.0, k + 70.0 + day));
            if link < 0.56 {
                join(star_at(day, k, n + 1.0, many(k)));
            }
            if link > 0.36 {
                join(star_at(day, k + 1.0, floor(star.x / TAU * many(k + 1.0)), many(k + 1.0)));
            }
        }
    }

    let chart = |d: V2| v2(-d.x * cos - d.y * sin, d.y * cos - d.x * sin);
    let mut specks = Vec::new();
    let reach = corners.map(chart);
    let (from, to) = reach.iter().fold((reach[0], reach[0]), |(from, to), q| (from.min(*q), to.max(*q)));
    for y in floor(from.y / 11.0) as i32..=floor(to.y / 11.0) as i32 {
        for x in floor(from.x / 11.0) as i32..=floor(to.x / 11.0) as i32 {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell);
            if h.x < 0.5 {
                continue;
            }
            let at = onto((cell + 0.2 + 0.6 * hash22(cell + 5.0)) * 11.0);
            if at.x > low.x - SPECK && at.x < high.x + SPECK && at.y > low.y - SPECK && at.y < high.y + SPECK {
                specks.push(Speck { at, light: 0.3 + 0.7 * h.y, least: (0.8 - h.x) / 0.3 });
            }
        }
    }

    let bands = [
        Bands::sort(s, 5.0, stars.iter().map(|star| (star.at.y - NEAR, star.at.y + NEAR))),
        Bands::sort(s, 5.0, specks.iter().map(|speck| (speck.at.y - SPECK, speck.at.y + SPECK))),
        Bands::sort(s, 5.0, lines.iter().map(|line| (min(line.from.y, line.to.y) - 1.2, max(line.from.y, line.to.y) + 1.2))),
    ];
    let more = 1.0 + 0.25 * s.mv[3];
    let (gold, white) = (s.c[2], s.c[3]);
    let inks = Inks { gold: part14(gold * (0.24 * 0.62 * more)), gleam: part14(gold * (2.0 * 0.24 * 0.6 * more)), glint: part14(gold * (2.0 * 0.09)), white: part14(white * more), shine: part14(white) };
    let (sin, cos) = (2.0 * (0.1 * (t * 0.07).sin() - 0.45)).sin_cos();
    let moved = s.pan.x + 3.7 * s.pan.y + 1000.0 * more;
    let still = WAS.swap(moved.to_bits(), Relaxed) == moved.to_bits();
    let most = (s.c[0].max(s.c[1]) + s.c[4] * 0.085) * more + white * 0.02;
    let looks = Looks::of(s, max(max(most.x, most.y), most.z));
    prepared(Frame { turned, way: v2(turned.cos(), turned.sin()), lean: v2(cos, sin), sun: onto(OFF_POLE), stars, specks, lines, bands, inks, looks, more, still, soft: Before::new() })
}

impl Frame {
    /// A place on the chart, from where it is from the pole.
    #[inline(always)]
    fn chart(&self, d: V2) -> V2 {
        v2(-d.x * self.way.x - d.y * self.way.y, d.y * self.way.x - d.x * self.way.y)
    }
}

/// A third of what is soft: so many rows of places from one on, in each of
/// which there are `KINDS` things one after the other; and how thick the Milky
/// Way is.
struct Soft {
    from: usize,
    all: Vec<i16>,
    milk: Vec<f32>,
}

/// How long it lasts while the wheel is still, in seconds. (By then the rim
/// of the chart has gone one pixel further round.)
const LASTS: f32 = 0.3;

/// The glow about a star falls off so slowly that it can be given at places
/// apart, but for the middle of it: this is all of it further out than `NEAR`,
/// and goes on evenly to the middle.
fn glow(far_squared: f32) -> f32 {
    if far_squared >= NEAR * NEAR { (far_squared.sqrt() * (-1.0 / 7.0)).fexp() } else { 0.180_092_3 * (1.0 + (NEAR * NEAR - far_squared) * (1.0 / (2.0 * NEAR * 7.0))) }
}

/// And this is what more there is there, for every 16th of a unit.
fn middle() -> &'static [f32] {
    static MIDDLE: OnceLock<Vec<f32>> = OnceLock::new();
    MIDDLE.get_or_init(|| (0..=16 * NEAR as usize).map(|n| (n as f32 + 0.5) / 16.0).map(|far| if far < NEAR { (far / -7.0).exp() - glow(far * far) } else { 0.0 }).collect())
}

impl Soft {
    /// How many rows of places there are in a third, and one more is in both.
    fn high(places: &Places) -> usize {
        (places.high - 1).div_ceil(3)
    }

    /// The two rows of places a row of pixels is between: whose they are, and
    /// which of them.
    fn two<'a>(all: &[&'a Arc<Soft>; 3], places: &Places, n: usize) -> (&'a Soft, usize) {
        let row = n / places.every;
        let soft = all[row / Soft::high(places)];
        (soft, row - soft.from)
    }

    /// One of them as it was not long ago: each has its turn.
    fn of(s: &Stage, frame: &Frame, places: &Places, third: usize) -> Arc<Soft> {
        type Key = (Places, i32, [f32; 3], [f32; 4], [V3; 4]);
        static KEPT: [Once<Key, Soft>; 3] = [const { Once::new() }; 3];
        let turn = (s.time / LASTS + third as f32 / 3.0) as i32;
        KEPT[third].get((*places, turn, [s.mv[1], s.seed, frame.more], s.look, [s.c[0], s.c[1], s.c[3], s.c[4]]), || Soft::new(s, frame, places, third))
    }

    fn new(s: &Stage, frame: &Frame, places: &Places, third: usize) -> Soft {
        static RAYS: Once<Places, Vec<f32>> = Once::new();
        let wide = places.wide;
        let at = |i: usize, k: usize| v2(places.across(i), places.down(k)) - POLE;
        let rays = RAYS.get(*places, || {
            let row = |k: usize| (0..wide).map(move |i| ray(at(i, k))).collect::<Vec<_>>();
            (0..places.high).map(row).flat_map(|row| (0..3).flat_map(move |n| row.clone().into_iter().map(move |ray| ray[n]))).collect()
        });

        let from = third * Soft::high(places);
        let high = (Soft::high(places) + 1).min(places.high.saturating_sub(from));
        let (mut all, mut milk) = (vec![0; KINDS * wide * high], vec![0.0; wide * high]);
        let (mut cloud, mut glows, mut way) = (vec![0.0; wide], vec![0.0; wide], vec![0.0; wide]);
        let on = v2(-frame.way.x, -frame.way.y) * places.on();
        let (cloud_at, milk_at) = (s.own(1.0), s.own(2.0));
        let sky = Sky::new(&frame.looks, [s.c[0].mix(s.c[1], 0.32) * frame.more, (s.c[1] - s.c[0]) * (0.4 * frame.more), s.c[4] * (0.085 * frame.more), s.c[3]], frame.lean);
        for (n, (all, milk)) in all.chunks_mut(KINDS * wide).zip(milk.chunks_mut(wide)).enumerate() {
            let k = from + n;
            let q = frame.chart(at(0, k));
            along::soft(5, q * 0.006_2 + cloud_at, on * 0.006_2, &mut cloud);
            // Away from the Milky Way there is nothing of it to work out.
            along::steps(q.x * 0.002_4, on.x * 0.002_4, &mut way);
            along::sin(&mut way);
            let (first, each) = ((q.x * 0.56 + q.y * 0.83) * (1.0 / 105.0), (on.x * 0.56 + on.y * 0.83) * (1.0 / 105.0));
            way.iter_mut().enumerate().for_each(|(i, way)| *way = first + each * i as f32 + 2.0 * *way);
            let there = |way: &f32| way.abs() < 3.0;
            if let Some(first) = way.iter().position(there) {
                let last = way.iter().rposition(there).unwrap_or(first);
                let (milk, way) = (&mut milk[first..=last], &mut way[first..=last]);
                along::soft(5, (q + on * first as f32) * 0.013 + milk_at, on * 0.013, milk);
                along::smooth(0.34, 0.72, milk);
                way.iter_mut().for_each(|way| *way *= -*way);
                along::exp(way);
                along::by(milk, way);
            }
            glows.fill(0.0);
            let y = places.down(k);
            for star in &frame.stars {
                let down = y - star.at.y;
                let half = star.glow * star.glow - down * down;
                if half <= 0.0 {
                    continue;
                }
                let place = |x: f32| (((x - places.across(0)) / places.on()).max(0.0) as usize).min(wide);
                let half = half.sqrt();
                let light = 0.75 * 0.05 * star.size * star.twinkle;
                let within = place(star.at.x - half + places.on())..place(star.at.x + half + places.on());
                for (i, glows) in within.clone().zip(&mut glows[within]) {
                    let across = places.across(i) - star.at.x;
                    *glows += light * glow(across * across + down * down);
                }
            }
            sky.places(&cloud, milk, &glows, &rays[3 * wide * k..][..3 * wide], all);
        }
        Soft { from, all, milk }
    }
}

/// What stays where it is in a row.
struct Still {
    /// The first pixel of the brass ring, and the first of the chart; and that
    /// from which on the chart is painted, which is a place where what is soft
    /// is given. All that follows is by how far on from there a pixel is.
    ring: usize,
    chart: usize,
    from: usize,
    edge: Edge,
    /// The circles: which pixel, and how much gold there is.
    circles: Vec<(u16, i16)>,
    /// Where the edge of the chart may have a mark for a day on it: which
    /// pixel, how far in that is, which day it is before the sky turns, and
    /// how far one is from the next there.
    days: Vec<(u16, [f32; 3])>,
    /// Near the ring, from a pixel on, how much of its light the wood has, and
    /// what of a line of brass let into it.
    near: usize,
    wood: Vec<i16>,
}

impl Still {
    fn new(strip: &Strip, places: &Places) -> Still {
        let at = |i: usize| v2(strip.at(i), strip.y) - POLE;
        // The first pixel within so far of the pole. (All of the screen is to
        // the left of that.)
        let first = |r: f32| {
            let half = r * r - (strip.y - POLE.y) * (strip.y - POLE.y);
            let from = strip.from(POLE.x - half.max(0.0).sqrt()).saturating_sub(1);
            (from..strip.many).find(|i| at(*i).length() <= r).unwrap_or(strip.many)
        };
        let (ring, chart) = (first(CASE), first(DISK));
        let run = 8 * places.every;
        let from = chart / run * run;

        let (mut circles, mut days) = (Vec::new(), Vec::new());
        let mut edge = Edge { dark: vec![32767; chart - from], fade: vec![32767; chart - from] };
        for i in chart..strip.many {
            let (d, on) = (at(i), (i - from) as u16);
            let r = d.length();
            let rim = DISK - r;
            let circle = (fract(r * (1.0 / RING) + 0.5) - 0.5).abs() * RING;
            let mut gold = 0.42 * smoothstep(1.0, 0.25, circle);
            if rim < 44.0 {
                gold = max(gold, 0.8 * smoothstep(1.1, 0.3, min((rim - 34.0).abs(), (rim - 3.0).abs())));
            }
            if gold > 0.0 {
                circles.push((on, part(gold)));
            }
            if (4.0..=28.0).contains(&rim) {
                days.push((on, [rim, d.y.atan2(-d.x) * (DAYS / TAU), TAU / DAYS * r]));
            }
            if rim < DARKER {
                edge.dark.push(part(1.0 - 0.35 * (rim * -0.2).exp()));
                edge.fade.push(part(smoothstep(38.0, 44.0, rim)));
            }
        }
        let eights = whole(edge.dark.len());
        for all in [&mut edge.dark, &mut edge.fade] {
            all.resize(eights, 32767);
        }

        let near = first(CASE + 70.0).min(ring) / 8 * 8;
        let r = |i: usize| at(near + i).length();
        let wide = whole(ring) - near;
        let light = (0..wide).map(|i| part(if r(i) > CASE + 70.0 { 1.0 } else { 1.0 - 0.55 * min((r(i) - CASE) * (-1.0 / 9.0), 0.0).exp() }));
        let wood = light.chain((0..wide).map(|i| part(0.05 * smoothstep(1.4, 0.4, (r(i) - DISK - 58.0).abs())))).collect();
        Still { ring, chart, from, edge, circles, days, near, wood }
    }

    /// How much of the light of stars there is at a pixel, by how near it is
    /// to the edge of the chart.
    #[inline(always)]
    fn fade(&self, i: usize) -> f32 {
        self.edge.fade.get(i).map_or(1.0, |fade| f32::from(*fade) * (1.0 / 32767.0))
    }
}

/// The brass ring round the chart, with the hours cut in it, as it is shown.
fn brass(s: &Stage, frame: &Frame, still: &Still, strip: &Strip) -> Vec<u8> {
    let (mut light, mut spark) = (Vec::with_capacity(64), Vec::with_capacity(64));
    for i in still.ring..still.chart {
        let d = v2(strip.at(i), strip.y) - POLE;
        let r = d.length();
        let brush = 0.8 + 0.2 * noise(v2(r * 1.5, 3.0));
        let within = r - DISK;
        let gleam = gleam(ray(d), frame.lean);
        let col = s.c[2] * ((0.055 + 0.17 * gleam) * brush * (1.0 - 0.6 * smoothstep(2.0, 0.5, min(within, CASE - r))));
        let hour = d.y.atan2(-d.x) * (288.0 / TAU);
        let near = (fract(hour + 0.5) - 0.5).abs() * (TAU / 288.0) * r;
        let nth = floor(hour + 0.5);
        let big = step(modf(nth, 12.0).abs(), 0.5);
        let long = 8.0 + 9.0 * big + 4.0 * step(modf(nth, 6.0).abs(), 0.5);
        let tick = smoothstep(1.3 + 0.6 * big, 0.5, near) * step(within, long) * step(3.0, within);
        light.push(Light::of(col.mix(s.c[0], 0.85 * tick) * frame.more));
        spark.push(Light::of(s.c[3] * (0.08 * gleam * gleam * brush * (1.0 - tick))));
    }
    let mut rgba = vec![255; 4 * light.len()];
    rows::show(s, &light, Some(&spark), None, &mut Row { y: strip.y, x: strip.at(still.ring), step: strip.step, rgba: &mut rgba });
    rgba
}

/// The case it turns in: walnut, waxed.
fn wood(s: &Stage, frame: &Frame, still: &Still, strip: &Strip, rgba: &mut [u8]) {
    let w = v2(strip.x, strip.y) + 0.2 * s.pan;
    let on = 8.0 * strip.step;
    let eighths = whole(still.ring / 8 + 2);
    let (mut bend, mut shade) = (vec![0; eighths], vec![0; eighths]);
    along::noise_whole(v2(w.x * 0.016, w.y * 0.006), v2(on * 0.016, 0.0), &mut bend);
    along::fbm_whole::<3>(w * 0.006, v2(on * 0.006, 0.0), None, &mut shade);
    // Its grain is noise drawn out so far down the screen that all of a row
    // lies between the same two rows of numbers.
    let at = v2(w.x * 0.32, w.y * 0.011);
    let (from, y) = (floor(at.x), floor(at.y));
    let down = at.y - y;
    let down = (256.0 * down * down * down * (down * (down * 6.0 - 15.0) + 10.0)) as u32;
    let numbers = &corners()[(y as i32 & 255) as usize * 256..][..256];
    let grain = std::array::from_fn(|k| {
        let [here, across, below, both] = numbers[(from as i32 + k as i32) as usize & 255].to_le_bytes().map(u32::from);
        [(here, below), (across, both)].map(|(a, b)| ((a * (256 - down) + b * down) * 257 >> 9) as i16)
    });
    let wide = still.wood.len() / 2;
    let of = |c: V3, times: f32| part14(c * (times * frame.more));
    Wood { at: Even::place(f64::from(at.x - from), f64::from(strip.step * 0.32)), from: still.near as i32, wide: wide as i32, light: of(s.c[5], 2.0), brass: of(s.c[2], 1.0) }.row(s, &grain, &bend, &shade, &still.wood, rgba);
}

pub fn row(s: &Stage, row: &mut Row) {
    static STILL: Rows<(), Still> = Rows::new();
    static BRASS: Turns<Vec<u8>> = Turns::new();
    static WOOD: Rows<(V2, f32, [V3; 2], [f32; 4]), Vec<u8>> = Rows::new();
    let frame = s.prepared::<Frame>();
    let (strip, places) = (Strip::place(row), Places::of(row));
    let still = STILL.get(s, row, (), || Still::new(&strip, &places));
    chart(s, frame, &still, &strip, &places, &mut row.rgba[4 * still.from..]);
    // (The rays go so slowly that the ring need not have them in every frame.)
    let ring = BRASS.get(s, row, 0.5, (100.0 * frame.more, 1e-3), || brass(s, frame, &still, &strip));
    row.rgba[4 * still.ring..4 * still.chart].copy_from_slice(&ring);
    if frame.still {
        // (Kept rows are written all over the memory, which takes longer than
        // painting them: so only once they last.)
        let kept = WOOD.get(s, row, (s.pan, frame.more, [s.c[2], s.c[5]], s.look), || {
            let mut rgba = vec![255; 4 * still.ring];
            wood(s, frame, &still, &strip, &mut rgba);
            rgba
        });
        row.rgba[..4 * still.ring].copy_from_slice(&kept);
    } else {
        wood(s, frame, &still, &strip, &mut row.rgba[..4 * still.ring]);
    }
}

/// The sky: deep blue, a cloud of the Milky Way across it, ruled in gold.
fn chart(s: &Stage, frame: &Frame, still: &Still, strip: &Strip, places: &Places, rgba: &mut [u8]) {
    let soft = frame.soft.all(|third| Soft::of(s, frame, places, third));
    let n = (strip.y / strip.step) as usize;
    let (soft, above) = Soft::two(&soft, places, n);

    // From here on a pixel is by how far on from the first of these it is, and
    // the first of them that is on the chart.
    let strip = &Strip { x: strip.at(still.from), many: strip.many - still.from, col: Vec::new(), spark: Vec::new(), ..*strip };
    let first = still.chart - still.from;
    let mut marks = Marks::new(strip.many, still.edge.dark.len());
    for (i, gold) in &still.circles {
        let i = usize::from(*i);
        marks.gold()[i] = *gold;
        marks.at(i..i + 1);
    }
    // The days of the year, round the rim, all of which is marked.
    let turned = frame.turned * (DAYS / TAU);
    for (i, [rim, day, apart]) in &still.days {
        let day = day + turned;
        let nth = floor(day + 0.5);
        let near = (day - nth).abs() * apart;
        if near < 1.1 {
            let every = |n: f32| if modf(nth, n).abs() <= 0.5 { 1.0 } else { 0.0 };
            if *rim <= 10.0 + 6.0 * every(5.0) + 12.0 * every(30.0) {
                let gold = &mut marks.gold()[usize::from(*i)];
                *gold = (*gold).max(part(0.8 * smoothstep(1.1, 0.4, near)));
            }
        }
    }
    // The path of the sun, a circle set off from the pole, dashed.
    let down = strip.y - frame.sun.y;
    let half = |r: f32| (r * r - down * down).max(0.0).sqrt();
    let (outer, inner) = (half(PATH + 1.2), half(PATH - 1.2));
    if outer > 0.0 {
        for pixels in [strip.within(frame.sun.x - outer, frame.sun.x - inner), strip.within(frame.sun.x + inner, frame.sun.x + outer)] {
            let pixels = pixels.start.max(first)..pixels.end;
            for i in pixels.clone() {
                let far = (v2(strip.at(i) - frame.sun.x, down).length() - PATH).abs();
                let q = frame.chart(v2(strip.at(i), strip.y) - POLE);
                if fract(atan2(q.y - 126.0, q.x - 122.0) * 26.0) >= 0.38 {
                    let gold = &mut marks.gold()[i];
                    *gold = (*gold).max(part(0.6 * smoothstep(1.2, 0.35, far)));
                }
            }
            marks.at(pixels);
        }
    }

    let [stars, specks, lines] = frame.bands.each_ref().map(|bands| bands.at(strip.y));
    for n in lines {
        frame.lines[*n as usize].row(strip, first, &mut marks);
    }
    for n in stars {
        frame.stars[*n as usize].row(frame, still, strip, first, &mut marks);
    }
    for n in specks {
        let speck = &frame.specks[*n as usize];
        let down = strip.y - speck.at.y;
        let half = SPECK * SPECK - down * down;
        if half <= 0.0 {
            continue;
        }
        let half = half.sqrt();
        let pixels = strip.within(speck.at.x - half, speck.at.x + half);
        let pixels = pixels.start.max(first)..pixels.end;
        if pixels.is_empty() || soft.milk_at(places, speck.at) < speck.least {
            continue;
        }
        let (white, shine) = marks.stars();
        for i in pixels.clone() {
            let small = smoothstep(SPECK, 0.22, v2(strip.at(i) - speck.at.x, down).length()) * speck.light * still.fade(i);
            white[i] = white[i].saturating_add(part(0.09 * small));
            shine[i] = shine[i].saturating_add(part(0.22 * small));
        }
        marks.at(pixels);
    }

    let wide = KINDS * places.wide;
    let two = [above, above + 1].map(|k| &soft.all[k * wide..][..wide]);
    paint::chart(s, &frame.looks, &frame.inks, two, (still.from - places.from) / places.every, n % places.every * 32768 / places.every, places.every, &marks, &still.edge, rgba);
}

impl Soft {
    /// How thick the Milky Way is at a place in one of its rows.
    fn milk_at(&self, places: &Places, p: V2) -> f32 {
        let at = (p - v2(places.across(0), places.down(self.from))) * (1.0 / places.on());
        let at = at.max(V2::ZERO);
        let high = self.milk.len() / places.wide;
        let (i, k) = ((at.x as usize).min(places.wide - 2), (at.y as usize).min(high - 2));
        let (x, y) = (at.x - i as f32, min(at.y - k as f32, 1.0));
        let four = |k: usize| mix(self.milk[k * places.wide + i], self.milk[k * places.wide + i + 1], x);
        mix(four(k), four(k + 1), y)
    }
}

impl Star {
    /// Put down what of it is in a row, from a pixel on.
    fn row(&self, frame: &Frame, still: &Still, strip: &Strip, first: usize, marks: &mut Marks) {
        let down = strip.y - self.at.y;
        let half = NEAR * NEAR - down * down;
        if half <= 0.0 {
            return;
        }
        let half = half.sqrt();
        let pixels = strip.within(self.at.x - half, self.at.x + half);
        let pixels = pixels.start.max(first)..pixels.end;
        if pixels.is_empty() {
            return;
        }
        marks.at(pixels.clone());
        let more = middle();
        let about = 0.75 * 0.05 * self.size * self.twinkle;
        for i in pixels {
            let across = strip.at(i) - self.at.x;
            let far = (across * across + down * down).sqrt();
            let fade = still.fade(i);
            let mut body = smoothstep(0.6, -0.6, far - self.wide);
            if self.size >= 0.8 {
                // One of the first size has points to it, as they are drawn on
                // charts.
                let g = frame.chart(v2(across, down)).abs();
                body = max(body, 0.8 * max(smoothstep(1.0, 0.0, g.x * 0.9 + g.y * 0.085), smoothstep(1.0, 0.0, g.y * 0.9 + g.x * 0.085)));
            }
            let (white, shine) = marks.stars();
            shine[i] = shine[i].saturating_add(part((about * more[((far * 16.0) as usize).min(more.len() - 1)] + 0.75 * 0.5 * body * self.twinkle) * fade));
            if body > 0.0 {
                white[i] = white[i].saturating_add(part(0.3 * body * self.twinkle * fade));
            }
            if self.size >= 0.62 {
                let gold = &mut marks.gold()[i];
                *gold = (*gold).max(part(0.75 * smoothstep(1.0, 0.2, (far - self.wide - 4.2).abs()) * fade));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(none: &Tex, time: f32, rows: f32, seed: f32) -> Stage<'_> {
        Stage {
            screen: (480, 360),
            time,
            hours: v2(0.0, 1.0),
            sun: V3::ZERO,
            page: [0.0; 4],
            mv: [1.0, rows, 0.0, 0.0],
            place: 0.0,
            art: [0.0; 4],
            ring: [0.0; 4],
            spin: 0.0,
            seed,
            tune: [0.0; 4],
            look: [1.0, 0.0, 0.0, 0.0],
            rim: [0.0; 4],
            ground: V3::ZERO,
            // Gold on a dark sky, and no light from the stars.
            c: [0.001, 0.005, 0.7, 0.0, 0.0, 0.1].map(s3),
            cover: none,
            cover_look: [0.0; 4],
            sleeve: none,
            sleeve_was: none,
            photo: none,
            gray: None,
            photo_lod: 0.0,
            photo_on: 0.0,
            prep: None,
            pan: V2::ZERO,
            wheel: crate::WHEEL,
        }
    }

    #[test]
    fn a_circle_of_the_chart_has_no_gaps() {
        let none = Tex::default();
        let mut stage = stage(&none, 75.0, 3.0, 431.7);
        stage.prep = Some(prepare(&stage));
        // Down the screen, each row has a point of the circle on it that is
        // clearly lighter than the sky a little way off to one side.
        for y in 40..320 {
            let mut rgba = vec![255; 480 * 4];
            let at = |x: f32| stage.to_sonora(x + 0.5, y as f32 + 0.5);
            row(&stage, &mut Row { y: at(0.0).y, x: at(0.0).x, step: at(1.0).x - at(0.0).x, rgba: &mut rgba });
            let d = at(0.0).y - POLE.y;
            let circle = ((POLE.x - (5.0 * RING * 5.0 * RING - d * d).sqrt() - at(0.0).x) / 1.25).round() as usize;
            let light = |x: usize| rgba[x * 4..x * 4 + 3].iter().map(|v| i32::from(*v)).max().expect("a color");
            let on = (circle - 1..=circle + 1).map(light).max().expect("a point");
            let off = light(circle - 5).min(light(circle + 5));
            assert!(on > off + 25, "row {y}: {on} on the line and {off} off it");
        }
    }
}
