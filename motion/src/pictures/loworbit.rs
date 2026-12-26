// SPDX-License-Identifier: AGPL-3.0-only

//! Low Orbit: the earth going by beneath, lit as it is at this moment. Where
//! it is day, its own woods, sands, snows, and seas (from NASA's Blue Marble),
//! under real cloud; where it is night, its own cities, strung along its own
//! coasts (from Black Marble), with storm light in the cloud; and in between,
//! a red sun and long shadows. Round the edge, which is the edge of the lists,
//! the thin blue air, with the sun going down behind it once each time round.
//!
//! The ground turns under us a few points a second, and what light falls on it
//! turns with it. So it is lit once, onto a map of its own, as it is shown
//! there, and a frame only reads that map off, turned a little further: each
//! point is between four of the map's, and only which column it is in ever
//! changes. What goes by where a place is seen from (the air over it, the sun
//! in the sea) changes slowly, so the rows of the map are lit again in turns,
//! a few each frame, as they will be seen halfway to their next turn; and the
//! cloud, which goes over the ground slower still, is taken on with them.
//! Toward the edge the map is kept at smaller sizes, as a graphics card would
//! read it. Only lightning is quicker, and what it lights is lit again in
//! every frame while it does. All that is in C (../../lanes/loworbit.c), and
//! goes by what is worked out for each row at every eighth column.
//!
//! The sky is kept by its rows, which have their turns as well, and the stars
//! are painted over it in every frame. The edge itself, three points of each
//! row, is worked out in full with them.

use std::f64::consts::TAU as TURN;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::eights::loworbit::{self as lit, COLORS, Cells, DUSK, Globe, HIGH, Line, MOON, Places, Run, SHINE, SIDE, Strip, UP};
use crate::eights::{Turns, whole};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::paint::Bands;
use crate::spread::{Looks, adding, held};
use crate::whole::Before;
use crate::{Gray, Prep, PrepareFn, Row, SHOWN_STEPS, Shades, Stage, prepared, shown_table};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The globe's middle, which is the wheel's, and how large it is.
const MIDDLE: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// How far it is tipped toward us (.62), and set aslant (.3): the sines and
/// the cosines of that.
const TILT: (f32, f32) = (0.581_035_16, 0.813_878_46);
const LEAN: (f32, f32) = (0.295_520_2, 0.955_336_5);

/// The map: how many columns go round the world, how many rows each of its
/// first two parts has (the lights and the ground), and its last, the cloud,
/// how far north it begins, and how much of the world it has, in degrees.
const COLUMNS: usize = 2048;
const ROWS: usize = 384;
const CLOUDS: usize = 256;
const NORTH: f32 = 64.0;
const DEGREES: f32 = 68.0;

/// How many sizes the lit ground is kept at. The first has all the map's
/// columns, and twice its rows; each other half as many of both as the last.
const SIZES: usize = 5;
/// How long what is lit lasts, in seconds, and in how many turns its rows are
/// lit again. How many of the map's columns the ground goes on by itself until
/// then, and how many more it may be turned either way, which is what one step
/// of the wheel does.
const LASTS: f32 = 0.75;
const TURNS: usize = 11;
const AHEAD: f64 = 0.022 * LASTS as f64 / TURN * COLUMNS as f64;
const SPARE: f64 = 7.0;
/// How long the light of the air lasts, and the stars' own cloud.
const AIR: f32 = 0.25;
const WAY: f32 = 1.0;
/// In how many parts that is done.
const PARTS: usize = 16;
/// How many shades of gray the north goes through.
const SHADES: usize = 8;

/// How far from the edge, outside it, the sky is worked out at every point,
/// and how many points apart further out.
const NEAR: f32 = 24.0;
const APART: usize = 8;
/// How many places round the edge what goes by that is worked out at.
const ROUND: usize = 256;

/// Which turn a row has: the one before or after the rows' beside it, or the
/// same.
fn turn_of(row: usize) -> usize {
    let n = row % (2 * TURNS);
    n.min(2 * TURNS - 1 - n)
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

fn light(v: f32) -> i16 {
    (v * 16384.0).round().clamp(-32767.0, 32767.0) as i16
}

// --- where things are ---------------------------------------------------------------

/// A place on the globe: which way it is from its middle (across, north, and
/// toward us, as the ground has it), how much it is turned to us, and where on
/// the disk it is seen.
#[derive(Clone, Copy)]
struct Place {
    v: V3,
    z: f32,
    q: V2,
}

/// Turned back from how the globe is set, and turned as it is.
fn upright(v: V2) -> V2 {
    let (s, c) = LEAN;
    v2(c * v.x + s * v.y, c * v.y - s * v.x)
}
fn aslant(v: V2) -> V2 {
    let (s, c) = LEAN;
    v2(c * v.x - s * v.y, c * v.y + s * v.x)
}

impl Place {
    fn at(p: V2) -> Place {
        let q = (p - MIDDLE) / ARC;
        let z = max(1.0 - q.dot(q), 0.0).sqrt();
        let w = upright(v2(q.x, -q.y));
        let (s, c) = TILT;
        Place { v: v3(w.x, w.y * c + z * s, z * c - w.y * s), z, q }
    }

    /// The one so far round from what is in the middle, in turns, and so far
    /// down the map.
    fn on_map(round: f32, down: f32) -> Place {
        let ((north, level), (sin, cos), (s, c)) = ((NORTH - DEGREES * down).to_radians().sin_cos(), (round * TAU).sin_cos(), TILT);
        let v = v3(level * sin, north, level * cos);
        let q = aslant(v2(v.x, v.y * c - v.z * s));
        Place { v, z: v.y * s + v.z * c, q: v2(q.x, -q.y) }
    }

    fn round(self) -> f32 {
        atan2(self.v.x, self.v.z) / TAU
    }

    fn down(self) -> f32 {
        clamp((NORTH - atan2(self.v.y, (self.v.x * self.v.x + self.v.z * self.v.z).sqrt()).to_degrees()) / DEGREES, 0.01, 0.99)
    }

    /// How many of the map's points go to one of the screen's here, the way
    /// there are more of them.
    fn apart(self, step: f32) -> f32 {
        let (z, level) = (max(self.z, 0.02), max(1.0 - self.v.y * self.v.y, 1e-4));
        let ((s, c), (sl, cl)) = (TILT, LEAN);
        let far = |w: V2, dz: f32| {
            let d = v3(w.x, w.y * c + dz * s, dz * c - w.y * s) * (step / ARC);
            let across = (self.v.z * d.x - self.v.x * d.z) / level * (COLUMNS as f32 / TAU);
            v2(across, d.y / level.sqrt() * (ROWS as f32 / DEGREES.to_radians())).length()
        };
        max(far(v2(cl, -sl), -self.q.x / z), far(v2(-sl, -cl), -self.q.y / z))
    }
}

/// How everything lies on a screen of one size.
struct Lie {
    lines: Vec<Lay>,
    runs: Vec<Run>,
    places: Places,
    sizes: [Size; SIZES],
    airs: Vec<Air>,
    /// How far round the edge the first place is that what goes by that is
    /// worked out at, and how far it is from each to the next.
    round: (f32, f32),
}

/// A row of it: the first point that is near the edge, the first with any
/// ground in it, and the first with nothing else; where the points from the
/// second on are on the map, by whole eights; and all that are worked out of
/// the air.
struct Lay {
    close: usize,
    rim: usize,
    edge: usize,
    runs: Range<usize>,
    airs: Range<usize>,
}

/// One of the sizes the lit ground is kept at: how many columns there is room
/// for, and what part of each row is in sight.
struct Size {
    wide: usize,
    rows: Vec<Reach>,
}

/// The first and the last column of a row that is asked for, before the ground
/// has turned; and how soft the map is read there, at every eighth column from
/// one on.
#[derive(Clone)]
struct Reach {
    from: f32,
    to: f32,
    first: f32,
    soft: Vec<u8>,
}

/// A point of the air: how far round it is, among the places round the edge,
/// and how far out from there; and, so far out, how much there is of the air's
/// own light, of the sun's going down, near and far, and of the sun, and of
/// the aurora.
struct Air {
    round: f32,
    over: f32,
    thin: f32,
    late: f32,
    far: f32,
    sun: f32,
    veil: f32,
}

impl Air {
    fn new(d: V2, round: (f32, f32)) -> Air {
        let over = d.length() - ARC;
        let o = max(over, 0.0);
        Air {
            round: clamp((atan2(d.y, -d.x) - round.0) / round.1, 0.0, ROUND as f32 - 1.001),
            over,
            thin: 0.2 * (-o / 3.6).fexp() + 0.075 * (-o / 14.0).fexp(),
            late: 0.42 * (-o / 6.0).fexp(),
            far: 0.05 * (-o / 40.0).fexp(),
            sun: 0.55 * (-o / 2.6).fexp(),
            veil: smoothstep(8.0, 14.0, o) * (-max(o - 14.0, 0.0) / 17.0).fexp(),
        }
    }
}

impl Lie {
    fn new(stage: &Stage) -> Lie {
        let many = stage.screen.0 as usize;
        let (from, step) = (stage.to_sonora(0.5, 0.5), stage.to_sonora(1.0, 0.0).x - stage.to_sonora(0.0, 0.0).x);
        let mut lines = Vec::new();
        let mut runs = Vec::new();
        let mut places = Places::default();
        let mut sizes: [Size; SIZES] = std::array::from_fn(|n| Size { wide: 8, rows: vec![Reach { from: f32::MAX, to: f32::MIN, first: 0.0, soft: Vec::new() }; 2 * ROWS >> n] });
        let mut airs = Vec::new();
        let round = {
            let angle = |y: f32| atan2(y - MIDDLE.y, max(ARC * ARC - (y - MIDDLE.y).powi(2), 1.0).sqrt());
            let (from, to) = (angle(from.y) - 0.01, angle(from.y + stage.screen.1 as f32 * step) + 0.01);
            (from, (to - from) / (ROUND - 1) as f32)
        };
        for n in 0..stage.screen.1 as usize {
            let y = from.y + n as f32 * step;
            // The point from which on it is so far in from the edge.
            let within = |over: f32| (MIDDLE.x - max((ARC + over).powi(2) - (y - MIDDLE.y).powi(2), 0.0).sqrt() - from.x) / step;
            let edge = ((within(-2.0).floor() + 1.0).max(0.0) as usize).min(many);
            let rim = ((within(1.5).floor() + 1.0).max(0.0) as usize).min(edge);
            let close = (within(NEAR).max(0.0) as usize).min(rim) / APART * APART;
            let begins = airs.len();
            airs.extend((0..=close / APART).map(|k| k * APART).chain(close..edge).map(|i| Air::new(v2(from.x + i as f32 * step, y) - MIDDLE, round)));

            let start = runs.len();
            // (What is not of the ground is painted over.)
            let at = |i: usize| Place::at(v2(from.x + i.max(rim) as f32 * step, y));
            let on_map = |place: Place| (place.round(), place.down());
            let mut next = None;
            for eight in rim / 8..whole(many) / 8 {
                let (here, middle) = (8 * eight, at(8 * eight + 4));
                let size = (middle.apart(step).log2().floor().max(0.0) as usize).min(SIZES - 1);
                let (columns, rows) = ((COLUMNS >> size) as f32, (2 * ROWS >> size) as f32);
                // Well in from the edge, three points say where all are.
                let even = here >= edge && middle.z > 0.4;
                let (first, last) = (next.unwrap_or_else(|| on_map(at(here))), on_map(at(here + 8)));
                next = Some(last);
                let middle = on_map(middle);
                let points: [(f32, f32); 8] = std::array::from_fn(|k| {
                    let (across, down) = if even {
                        let on = k as f32 / 4.0;
                        let between = |a: f32, b: f32, c: f32| a + on * (b - a) + 0.5 * on * (on - 1.0) * (c - 2.0 * b + a);
                        (between(first.0, middle.0, last.0), between(first.1, middle.1, last.1))
                    } else {
                        on_map(at(here + k))
                    };
                    (across * columns - 0.5, down * rows - 0.5)
                });
                for (across, down) in points {
                    for reach in &mut sizes[size].rows[down as usize..][..2] {
                        (reach.from, reach.to) = (reach.from.min(across), reach.to.max(across + 1.0));
                    }
                }
                let run = places.add(size, points.into_iter());
                Places::joined(&mut runs, start, run);
            }
            lines.push(Lay { close, rim, edge, runs: start..runs.len(), airs: begins..airs.len() });
        }
        for (n, size) in sizes.iter_mut().enumerate() {
            size.measure(n, step);
        }
        Lie { lines, runs, places, sizes, airs, round }
    }
}

impl Size {
    /// How much room its rows need, and how soft each is where.
    fn measure(&mut self, n: usize, step: f32) {
        let (columns, rows) = ((COLUMNS >> n) as f32, (2 * ROWS >> n) as f32);
        while self.rows.last().is_some_and(|reach| reach.from > reach.to) {
            self.rows.pop();
        }
        let seen = || self.rows.iter().filter(|reach| reach.from <= reach.to);
        let most = seen().map(|reach| reach.to - reach.from).fold(0.0, f32::max);
        self.wide = (most as usize + (2.0 * SPARE + AHEAD) as usize + 24).next_power_of_two().min(COLUMNS >> n);
        // (That changes slowly: every eighth row and column will do.)
        let first = |reach: &Reach| (reach.from / 8.0).floor() - 2.0;
        let many = |reach: &Reach| ((reach.to - 8.0 * first(reach)) / 8.0) as usize + 5;
        let from = seen().map(first).fold(f32::MAX, f32::min);
        let wide = seen().map(|reach| (first(reach) - from) as usize + many(reach)).max().unwrap_or(0);
        let mut kept: Vec<Option<Vec<f32>>> = vec![None; self.rows.len() / 8 + 2];
        for (row, reach) in self.rows.iter_mut().enumerate().filter(|(_, reach)| reach.from <= reach.to) {
            for at in [row / 8, row / 8 + 1] {
                kept[at].get_or_insert_with(|| {
                    (0..wide).map(|k| Place::on_map(8.0 * (from + k as f32) / columns, (8.0 * at as f32 + 0.5) / rows)).map(|place| (place.apart(step).log2() - n as f32) * 256.0).collect()
                });
            }
            let (Some(above), Some(below)) = (&kept[row / 8], &kept[row / 8 + 1]) else { continue };
            reach.first = 8.0 * first(reach);
            let at = (first(reach) - from) as usize;
            let on = (row % 8) as f32 / 8.0;
            reach.soft = above[at..].iter().zip(&below[at..]).take(many(reach)).map(|(&a, &b)| mix(a, b, on).clamp(0.0, 255.0) as u8).collect();
        }
    }
}

/// Where the sun is at a moment, from the ground as far as that has gone round
/// by then, and from here (across, up, and toward us).
#[derive(Clone, Copy)]
struct Now {
    time: f32,
    round: f64,
    sun: V3,
    from: V3,
}

impl Now {
    fn at(stage: &Stage, time: f32) -> Now {
        let round = f64::from(atan2(stage.sun.x, stage.sun.z)) + 0.022 * f64::from(time) + 0.02 * f64::from(stage.mv[1]) + 0.63;
        let (sin, cos) = round.sin_cos();
        let (sin, cos) = (sin as f32, cos as f32);
        let sun = v3(cos * stage.sun.x - sin * stage.sun.z, stage.sun.y, sin * stage.sun.x + cos * stage.sun.z);
        let (s, c) = TILT;
        let level = aslant(v2(sun.x, sun.y * c - sun.z * s));
        Now { time, round, sun, from: v3(level.x, level.y, sun.y * s + sun.z * c) }
    }

    /// How far the ground has turned, in columns of one of its sizes: to where
    /// what is in the middle is.
    fn turned(&self, size: usize) -> f64 {
        (self.round / TURN + 0.5) * (COLUMNS >> size) as f64
    }
}

// --- the map ----------------------------------------------------------------------------

/// The map, if it is there and as it has to be.
fn map<'a>(stage: &Stage<'a>) -> Option<&'a Gray> {
    stage.gray.filter(|gray| stage.photo_on > 0.5 && gray.levels.len() > 7 && gray.levels[0].w == COLUMNS && gray.levels[0].h == 2 * ROWS + CLOUDS)
}

/// The glow of the towns, which is their lights read soft, at every fourth
/// column's left edge and every eighth row's upper one, for a size: as soft as
/// it is at the least there, and at the most.
fn glow(map: &Gray, size: usize) -> [Shades; 2] {
    let (wide, high) = (COLUMNS / 4 >> size, (2 * ROWS / 8 >> size) + 2);
    [size + 2, size + 3].map(|level| {
        // (There is nothing smaller than the seventh to go on to. A softer
        // one's own columns are twice as wide: two of these to one.)
        let level = level.min(6);
        let each = 1 << (level - size - 2);
        let mut px = vec![0; wide * high];
        let mut row = vec![0; wide / each];
        for (n, px) in px.chunks_exact_mut(wide).enumerate() {
            let down = clamp((8 * n) as f32 / (2 * ROWS >> size) as f32, 0.01, 0.99);
            let two = [0, 1].map(|k| {
                let rows = ROWS >> (level + k);
                Strip::of(&map.levels[level + k], 0..rows, down * rows as f32 - 0.5, 0)
            });
            for (n, past) in [-128, 0].into_iter().enumerate().take(each) {
                lit::soft(two, past, 0.6, &mut row);
                for (px, &v) in px.iter_mut().skip(n).step_by(each).zip(&row) {
                    *px = ((v + 64) >> 7) as u8;
                }
            }
        }
        Shades { w: wide, h: high, px }
    })
}

// --- light ------------------------------------------------------------------------------

/// How high the sun stands over a place, which light it has by that.
fn day(high: f32) -> f32 {
    smoothstep(-0.05, 0.17, high) * (0.66 + 0.34 * high)
}
fn beam(high: f32) -> V3 {
    v3(1.0, 0.38, 0.12).mix(v3(1.0, 0.97, 0.93), smoothstep(-0.02, 0.2, high))
}
fn dark(high: f32) -> f32 {
    smoothstep(0.03, -0.12, high)
}
fn dusk(high: f32) -> f32 {
    let far = (high + 0.02) / 0.09;
    (-far * far).exp()
}
/// How blue the air makes a place that is turned to us so much.
fn blue(z: f32) -> f32 {
    0.05 + 0.5 * (1.0 - z).powf(2.4)
}
const BLUE: V3 = v3(0.13, 0.3, 0.62);
const TWILIGHT: V3 = v3(0.0035, 0.004, 0.009);
/// How far the air at a place along the edge is lit, by how far that is toward
/// the sun, and how near it is to where the sun goes down.
fn wide(side: f32) -> f32 {
    smoothstep(-0.16, 0.24, side)
}
fn near(side: f32) -> f32 {
    let low = (side - 0.02) / 0.13;
    (-low * low).exp()
}
fn setting(now: &Now) -> f32 {
    smoothstep(0.5, -0.4, now.from.z)
}

/// The ground's own color by its byte, by day and by night, and how much of it
/// is water: `north` is how gray the ground is so far north.
fn ground(c1: V3, ground: f32, north: f32) -> (V3, V3, f32) {
    let land = smoothstep(0.18, 0.25, ground);
    let pale = clamp((ground - 0.22) / 0.56, 0.0, 0.8);
    let snow = smoothstep(0.69, 0.78, ground);
    let night = (c1 * 0.16).mix(c1 * 0.26 + v3(0.012, 0.015, 0.022) * (0.1 + 0.6 * pale + 0.3 * snow), land);
    let soil = (v3(1.16, 1.0, 0.72) * pale + v3(-0.01, 0.03, -0.01)).maxs(0.0).map(|v| v.powf(1.9)) * 0.62 + v3(0.012, 0.022, 0.008);
    let soil = soil.mix(v3(1.05, 1.0, 0.94) * soil.dot(v3(0.3, 0.6, 0.1)), north * smoothstep(0.35, 0.5, pale));
    let soil = soil.mix(v3(0.62, 0.66, 0.72) * clamp((ground - 0.55) / 0.4, 0.0, 1.0), snow);
    let sea = v3(0.006, 0.05, 0.15).mix(v3(0.02, 0.13, 0.23), clamp(ground / 0.17, 0.0, 1.0));
    (sea.mix(soil, land), night, 1.0 - land)
}

/// The tables all that is lit goes by.
fn globe(c: &[V3; 6], plain: bool) -> Globe {
    let four = |v: V3, w: f32| [light(v.x), light(v.y), light(v.z), part(w)];
    let color = |v: V3| [part(v.x), part(v.y), part(v.z), 0, 0, 0, 0, 0];
    let up = (0..UP).map(|n| {
        let z = n as f32 / 512.0;
        let (far, blue, air) = (max(1.0 - z * z, 0.0).sqrt(), if plain { 1.0 } else { blue(z) }, 0.09 * (1.0 - z).powi(3));
        let over = (far - 1.0) * ARC;
        let (keep, all) = (part(1.0 - blue), 32767);
        [keep, keep, keep, part(smoothstep(0.02, 0.3, z)), part(blue), part(blue), part(blue), all, light(0.35 * air), light(1.4 * air + 0.3 * (over / 7.0).exp()), light(0.14 * (over / 26.0).exp()), (4096.0 / max(far, 0.13)) as i16, 0, 0, 0, 0]
    }).collect();
    let high = |n: usize| n as f32 / 256.0 - 1.0;
    Globe {
        up,
        high: (0..HIGH).map(high).map(|high| {
            // (Where there is no map yet, there is only the sea.)
            let sun = if plain { v3(0.0, 0.0, 0.0) } else { beam(high) * day(high) };
            let air = if plain { v3(0.008, 0.05, 0.13) * day(high) } else { sun * BLUE };
            let (dark, night) = if plain { (0.0, 1.0) } else { (dark(high), 1.0 - smoothstep(-0.03, 0.2, high)) };
            [part(sun.x), part(sun.y), part(sun.z), part(dark), light(air.x), light(air.y), light(air.z), part(night)]
        }).collect(),
        dusk: (0..DUSK).map(high).map(|high| if plain { 0 } else { part(dusk(high)) }).collect(),
        side: (0..SIDE).map(high).map(|side| [part(wide(side)), part(near(side))]).collect(),
        shine: (0..SHINE).map(|n| 0.75 + n as f32 / 4096.0).map(|shine| light(0.7 * shine.powi(260) + 0.16 * shine.powi(30))).collect(),
        moon: (0..MOON).map(|n| light((-(n as f32 + 0.5) / 512.0 / (0.24 * 0.24)).exp())).collect(),
        colors: (0..=SHADES).map(|shade| {
            (0..COLORS).flat_map(|n| {
                if plain {
                    return [[0; 4], four(c[1] * 0.4, 0.0)];
                }
                let (day, night, water) = ground(c[1], min((n as f32 + 0.5) / 510.0, 1.0), shade as f32 / SHADES as f32);
                [four(day, water), four(night, water)]
            }).collect()
        }).collect(),
        air: color(c[3]),
        late: color(c[2].mix(c[5], 0.4)),
        twilight: [light(TWILIGHT.x), light(TWILIGHT.y), light(TWILIGHT.z), 0, 0, 0, 0, 0],
        lamp: [part(c[2].x), part(c[2].y), part(c[2].z), 0],
        whiter: [part(0.75 * (c[5].x - c[2].x)), part(0.75 * (c[5].y - c[2].y)), part(0.75 * (c[5].z - c[2].z)), 0],
        plain,
    }
}

// --- what is kept -----------------------------------------------------------------------

/// What the ground is lit for: which map there is, the colors, and the bound.
type For = (usize, [V3; 6], [f32; 4]);

/// The ground as it is lit, when each turn of it last was, and what lightning
/// there is in it.
struct Kept {
    of: For,
    lie: Arc<Lie>,
    cells: Vec<Cells>,
    turns: [Option<(Now, f32)>; TURNS],
    storms: Vec<Storm>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// A cell of cloud with lightning in it, and how much.
#[derive(Clone, Copy, PartialEq)]
struct Storm {
    x: i64,
    y: i64,
    much: f32,
}

/// How many of those cells go round the world, and how many down the map; the
/// least lightning there is any use in; and up to how much it is faint, which
/// need not be followed as closely.
const STORMS: V2 = v2(34.0, 6.8);
const LEAST: f32 = 0.0012;
const FAINT: f32 = 0.05;

impl Storm {
    /// How far from the middle of its cell so much of it is seen.
    fn reach(much: f32) -> f32 {
        (max(much / LEAST, 1.0).ln() / 14.0).sqrt().min(0.5)
    }

    /// Whether there is any cloud in its cell that it would be seen in.
    fn cloudy(&self, map: &Gray, time: f32) -> bool {
        let of = &map.levels[3];
        let (wide, high) = (of.w as f32 / STORMS.x, (CLOUDS / 8) as f32 / STORMS.y);
        let (left, top) = ((self.x as f32 * wide - 0.00035 * time * of.w as f32).floor() as i32, (2 * ROWS / 8) as f32 + self.y as f32 * high);
        (top as usize..=((top + high) as usize).min(of.h - 1)).any(|j| {
            let row = &of.px[j * of.w..][..of.w];
            (left..=left + wide as i32 + 1).any(|i| row[i as usize & (of.w - 1)] > 30)
        })
    }
}

/// What there is of a row to be lit: from which column on, and how many eights
/// of them.
struct Job {
    size: usize,
    row: usize,
    from: i64,
    eights: usize,
}

struct Frame {
    now: Now,
    /// The moment the ground is lit for.
    then: Now,
    globe: Arc<Globe>,
    glows: Arc<Vec<[Shades; 2]>>,
    /// How far round every eighth column is by then, from which one on.
    round: [(i64, Vec<i16>, Vec<i16>); SIZES],
    kept: Option<Kept>,
    jobs: Vec<Job>,
    parts: Before<(), PARTS>,
    done: AtomicUsize,
    sky: Sky,
    stars: Vec<(V2, f32, f32)>,
    bands: Bands,
}

impl Drop for Frame {
    /// The next frame goes on from it, if all that was to be lit is.
    fn drop(&mut self) {
        let Some(kept) = self.kept.take().filter(|_| self.jobs.is_empty() || *self.done.get_mut() == PARTS) else { return };
        let mut all = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        if all.replace(kept).is_none() {
            keeping(&KEPT);
        }
    }
}

/// How bright the lightning in a cell of cloud is, if there ever is any.
fn storm(t: f32, x: i64, y: i64) -> f32 {
    let cell = v2(x as f32, y as f32);
    if hash2(cell + 9.0) < 0.72 {
        return 0.0;
    }
    let when = fract(t * (0.11 + 0.1 * hash2(cell)) + hash2(cell + 5.0));
    smoothstep(0.0, 0.004, when) * (-when * 26.0).fexp() + 0.7 * smoothstep(0.05, 0.054, when) * (-max(when - 0.054, 0.0) * 34.0).fexp()
}

pub fn prepare(stage: &Stage) -> Prep {
    static LIE: Once<(u32, u32), Lie> = Once::new();
    static GLOBE: Once<([V3; 6], bool), Globe> = Once::new();
    static GLOWS: Once<usize, Vec<[Shades; 2]>> = Once::new();
    let (now, then) = (Now::at(stage, stage.time), Now::at(stage, stage.time + 0.5 * LASTS));
    let lie = LIE.get(stage.screen, || Lie::new(stage));
    let map = map(stage);
    // (There is one map, and it stays where it is for as long as it is shown.)
    let which = map.map_or(0, |map| map.levels[0].px.as_ptr() as usize);
    let of = (which, stage.c, stage.look);
    let globe = GLOBE.get((stage.c, map.is_none()), || globe(&stage.c, map.is_none()));
    let glows = GLOWS.get(which, || map.map_or(Vec::new(), |map| (0..SIZES).map(|n| glow(map, n)).collect()));

    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner).take().filter(|kept| Arc::ptr_eq(&kept.lie, &lie)).unwrap_or_else(|| Kept {
        of,
        cells: lie.sizes.iter().map(|size| Cells::new(size.wide, size.rows.len() + 1)).collect(),
        lie: lie.clone(),
        turns: [None; TURNS],
        storms: Vec::new(),
    });
    if kept.of != of {
        (kept.of, kept.turns) = (of, [None; TURNS]);
    }

    // Whose turn it is.
    let moment = stage.mv[3];
    let due: [bool; TURNS] = std::array::from_fn(|n| {
        let turn = |time: f32| (time / LASTS + n as f32 / TURNS as f32).floor();
        let stays = kept.turns[n].is_some_and(|(was, had)| {
            let soon = (now.time - was.time).abs() <= LASTS && turn(now.time) == turn(was.time);
            soon && (-SPARE..=SPARE + AHEAD).contains(&(now.turned(0) - was.turned(0))) && (moment - had).abs() <= 0.1 && (now.sun.y - was.sun.y).abs() <= 0.002
        });
        if !stays {
            kept.turns[n] = Some((now, moment));
        }
        !stays
    });
    let reach = |size: usize, reach: &Reach| {
        let (turned, one) = (now.turned(size), 1.0 / f64::from(1 << size as u32));
        let from = (f64::from(reach.from) + turned - SPARE * one).floor() as i64;
        let to = (f64::from(reach.to) + turned + (SPARE + AHEAD) * one).floor() as i64 + 1;
        (from.div_euclid(8) * 8, -(-to).div_euclid(8) * 8)
    };
    let mut jobs = Vec::new();
    for (n, size) in lie.sizes.iter().enumerate() {
        for (row, one) in size.rows.iter().enumerate().filter(|(row, one)| due[turn_of(*row)] && one.from <= one.to) {
            let (from, to) = reach(n, one);
            jobs.push(Job { size: n, row, from, eights: (to - from) as usize / 8 });
        }
    }

    // What lightning there is now, and the rows it was in or is in now that are
    // not lit again as it is.
    let mut storms = Vec::new();
    if let Some(map) = map {
        let around = lie.sizes.iter().enumerate().flat_map(|(n, size)| size.rows.iter().filter(|one| one.from <= one.to).map(move |one| (one.from / (COLUMNS >> n) as f32, one.to / (COLUMNS >> n) as f32))).fold((f32::MAX, f32::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let turned = now.turned(0) / COLUMNS as f64;
        let column = |v: f32| ((f64::from(v) + turned) * f64::from(STORMS.x)).floor() as i64;
        for x in column(around.0)..=column(around.1) {
            for y in 0..STORMS.y.ceil() as i64 {
                let much = storm(stage.time, x, y);
                if much < LEAST {
                    continue;
                }
                let night = [(0.0, 0.0), (1.0, 0.0), (0.5, 0.5), (0.0, 1.0), (1.0, 1.0)].iter().any(|&(a, b)| {
                    let round = ((x as f64 + a) / f64::from(STORMS.x) - turned) as f32;
                    Place::on_map(round, clamp((y as f32 + b) / STORMS.y, 0.01, 0.99)).v.dot(now.sun) < 0.03
                });
                let storm = Storm { x, y, much };
                if night && storm.cloudy(map, stage.time) {
                    storms.push(storm);
                }
            }
        }
    }
    // (Each of those that changed, with the most there was of it before and is
    // now. The others stay as they were.)
    let mut changed = Vec::new();
    for storm in &mut storms {
        let had = kept.storms.iter().find(|was| (was.x, was.y) == (storm.x, storm.y)).map_or(0.0, |was| was.much);
        let most = had.max(storm.much);
        if (had - storm.much).abs() >= if most > FAINT { LEAST } else { max(0.3 * most, LEAST) } {
            changed.push(Storm { much: most, ..*storm });
        } else {
            storm.much = had;
        }
    }
    changed.extend(kept.storms.iter().filter(|was| !storms.iter().any(|storm| (was.x, was.y) == (storm.x, storm.y))));
    if !changed.is_empty() {
        for (n, size) in lie.sizes.iter().enumerate() {
            let (columns, rows) = ((COLUMNS >> n) as f64, (2 * ROWS >> n) as f32);
            for (row, one) in size.rows.iter().enumerate().filter(|(row, one)| !due[turn_of(*row)] && one.from <= one.to) {
                let down = (row as f32 + 0.5) / rows * STORMS.y;
                let (first, last) = reach(n, one);
                let (mut from, mut to) = (last, first);
                for storm in &changed {
                    let (middle, reach) = (storm.x as f64 + 0.5, Storm::reach(storm.much));
                    if (down - storm.y as f32 - 0.5).abs() > reach {
                        continue;
                    }
                    let at = |x: f64| x / f64::from(STORMS.x) * columns;
                    let (a, b) = (at(middle - f64::from(reach)).floor() as i64, at(middle + f64::from(reach)).ceil() as i64);
                    let (a, b) = (a.div_euclid(8) * 8, -(-b).div_euclid(8) * 8);
                    if a < last && b > first {
                        (from, to) = (from.min(a.max(first)), to.max(b.min(last)));
                    }
                }
                if from < to {
                    jobs.push(Job { size: n, row, from, eights: (to - from) as usize / 8 });
                }
            }
        }
    }
    kept.storms = storms;

    let round = std::array::from_fn(|n| {
        let of = jobs.iter().filter(|job| job.size == n);
        let (first, last) = of.fold((i64::MAX, i64::MIN), |a, job| (a.0.min(job.from / 8), a.1.max(job.from.div_euclid(8) + job.eights as i64)));
        if first > last {
            return (0, Vec::new(), Vec::new());
        }
        let first = first.min(last);
        let (columns, turned) = ((COLUMNS >> n) as f64, then.turned(n));
        // (Eights of them are read, up to the one after the last.)
        let (sines, cosines) = (first..last + 9).map(|eight| ((8 * eight) as f64 + 0.5 - turned) / columns * TURN).map(|round| {
            let (sin, cos) = round.sin_cos();
            (part(sin as f32), part(cos as f32))
        }).unzip();
        (first, cosines, sines)
    });

    let sky = Sky::new(stage, &now, lie.round);
    let stars = stars(stage, &sky);
    let bands = Bands::sort(stage, 8.0, stars.iter().map(|&(at, size, _)| (at.y - size, at.y + size)));
    prepared(Frame { now, then, globe, glows, round, kept: Some(kept), jobs, parts: Before::new(), done: AtomicUsize::new(0), sky, stars, bands })
}

impl Frame {
    fn light(&self, stage: &Stage, kept: &Kept, job: &Job) {
        let (n, map, now) = (job.size, map(stage), &self.then);
        let (columns, rows) = (COLUMNS >> n, 2 * ROWS >> n);
        let middle = job.row as f32 + 0.5;
        let down = middle / rows as f32;
        let ((north, level), (s, c)) = ((NORTH - DEGREES * down).to_radians().sin_cos(), TILT);

        // Everything that goes by where a place is, is so much, and so much of
        // the cosine of how far round it is, and of the sine.
        let up = [north * s, level * c];
        let high = [north * now.sun.y, level * now.sun.z, level * now.sun.x];
        let on_disk = |to: V2| [north * c * to.y, -level * s * to.y, level * to.x];
        let side = on_disk(v2(now.sun.x, now.sun.y * c - now.sun.z * s));
        let near = now.from.z + 1.0;
        let long = max((2.0 * near).sqrt(), 1e-3);
        let shine = [(side[0] + up[0] * near) / long, (side[1] + up[1] * near) / long, side[2] / long];
        let to = upright(v2(-0.6, -0.12));
        let moon = on_disk(to * -2.0);
        let shift = 0.009 * 256.0 / level;
        let across = shift * columns as f32 / TAU;
        let below = shift * 0.25 / DEGREES.to_radians() * (4 * CLOUDS >> n) as f32;

        let turned = now.turned(n);
        let reach = &kept.lie.sizes[n].rows[job.row];
        let first = (((job.from as f64 + 0.5 - turned - f64::from(reach.first)) / 8.0).round().max(0.0) as usize).min(reach.soft.len() - 1);
        let soft: Vec<u8> = (0..=job.eights).map(|k| reach.soft[(first + k).min(reach.soft.len() - 1)]).collect();

        let storm = self.storm(kept, job, columns, down);
        let past = -0.00035 * f64::from(now.time) * columns as f64 * 256.0;
        let two = |rows: Range<usize>, finer: f32| match map {
            Some(map) => [0, 1].map(|k| {
                let size = 1 << (n + k);
                Strip::of(&map.levels[n + k], rows.start / size..rows.end / size, middle / (finer * (1 << k) as f32) - 0.5, job.from >> k)
            }),
            None => [Strip::NONE; 2],
        };
        let (began, cosines, sines) = &self.round[n];
        let eighth = (job.from.div_euclid(8) - began) as usize;
        let line = Line {
            lights: two(0..ROWS, 2.0),
            ground: two(ROWS..2 * ROWS, 2.0),
            cloud: two(2 * ROWS..2 * ROWS + CLOUDS, 2.0 * ROWS as f32 / CLOUDS as f32),
            glow: self.glows.get(n).map_or([Strip::NONE; 2], |both| [0, 1].map(|k| Strip::of(&both[k], 0..both[k].h, middle / 8.0, job.from >> 2))),
            clouds: map.map(|map| (&map.levels[n], 2 * ROWS >> n..(2 * ROWS + CLOUDS) >> n)),
            clouds_down: middle * CLOUDS as f32 / (2 * ROWS) as f32 - 0.5,
            past: past.floor() as i32,
            cosines: &cosines[eighth..],
            sines: &sines[eighth..],
            soft: &soft,
            shade: (smoothstep(0.32, 0.24, down) * SHADES as f32).round() as usize,
            storm: storm.as_deref(),
            up: up.map(part),
            high: high.map(light),
            side: side.map(light),
            shine: shine.map(light),
            moon: [moon[0] + 1.3744, moon[1], moon[2]].map(|v| light(0.5 * v)),
            across: [across * now.sun.x, -across * now.sun.z].map(|v| v as i16),
            down: [-below * now.sun.y, 2.0 * below * north].map(|v| v as i16),
            from: job.from,
            eights: job.eights,
        };
        lit::light(stage, &self.globe, [0.2 * stage.mv[3], setting(now)], &line, &kept.cells[n], job.row);
    }

    /// The lightning in a row, at each of its columns, if there is any.
    fn storm(&self, kept: &Kept, job: &Job, columns: usize, down: f32) -> Option<Vec<i16>> {
        let y = down * STORMS.y;
        let mut all = None;
        for storm in kept.storms.iter().filter(|storm| storm.y == y.floor() as i64) {
            let much = 0.6 * storm.much * (-14.0 * (fract(y) - 0.5) * (fract(y) - 0.5)).exp();
            let at = |x: i64| ((x as f64 / f64::from(STORMS.x) * columns as f64 - 0.5).ceil() as i64 - job.from).clamp(0, 8 * job.eights as i64) as usize;
            let of = at(storm.x)..at(storm.x + 1);
            if of.is_empty() {
                continue;
            }
            let all = all.get_or_insert_with(|| vec![0; 8 * job.eights]);
            for (i, v) in all[of.clone()].iter_mut().enumerate() {
                let x = (((job.from + (of.start + i) as i64) as f64 + 0.5) / columns as f64 * f64::from(STORMS.x) - storm.x as f64 - 0.5) as f32;
                *v = light(much * (-14.0 * x * x).fexp());
            }
        }
        all
    }
}

// --- the sky, and the edge ----------------------------------------------------------------

/// What goes by how far round the edge a place is: how far the air is lit
/// there, how near the sun is to going down, how much of the night there is,
/// and of the airglow's thread, how far that is lifted, and the aurora.
#[derive(Clone, Copy, Default)]
struct Around {
    wide: f32,
    near: f32,
    lift: f32,
    thread: f32,
    veil: f32,
}

struct Sky {
    c: [V3; 6],
    more: f32,
    round: (f32, f32),
    around: Vec<Around>,
    /// How bright stars are beside so much daylight, and how far they have
    /// turned.
    faint: f32,
    turned: f32,
}

impl Sky {
    fn new(stage: &Stage, now: &Now, round: (f32, f32)) -> Sky {
        let t = stage.time;
        let setting = setting(now);
        let around = (0..ROUND).map(|n| {
            let a = round.0 + n as f32 * round.1;
            let (sin, cos) = a.fsin_cos();
            let side = -cos * now.from.x - sin * now.from.y;
            let night = smoothstep(-0.03, -0.24, side);
            let (mut lift, mut thread, mut veil) = (0.0, 0.0, 0.0);
            if night > 0.0 {
                lift = 15.0 + 1.5 * noise(v2(a * 40.0, t * 0.1));
                thread = 0.075 * (0.6 + 0.4 * noise(v2(a * 26.0 + 0.05 * t, 3.0))) * night;
                let there = smoothstep(0.1, 0.32, -a);
                if there > 0.0 {
                    veil = 0.2 * there * noise(v2(a * 70.0 + 0.1 * t, t * 0.16)) * (0.5 + 0.5 * noise(v2(a * 9.0 - 0.05 * t, 5.0))) * night;
                }
            }
            Around { wide: wide(side), near: near(side) * setting, lift, thread, veil }
        }).collect();
        Sky {
            c: stage.c,
            more: 1.0 + 0.2 * stage.mv[3],
            round,
            around,
            faint: 1.0 - 0.55 * smoothstep(-0.3, 0.6, v3(-0.7, 0.05, 0.71).dot(now.from)),
            turned: 0.0085 * t + 0.02 * stage.mv[1],
        }
    }

    fn around(&self, at: f32) -> Around {
        let n = at as usize;
        let on = at - n as f32;
        let (a, b) = (&self.around[n], &self.around[n + 1]);
        let mix = |a: f32, b: f32| a + on * (b - a);
        Around { wide: mix(a.wide, b.wide), near: mix(a.near, b.near), lift: mix(a.lift, b.lift), thread: mix(a.thread, b.thread), veil: mix(a.veil, b.veil) }
    }

    /// The light of the air at a point: what is bounded, and what isn't.
    fn air(&self, air: &Air, at: &Around) -> (V3, V3) {
        let c = &self.c;
        let mut col = c[3] * (air.thin * (0.3 + 1.7 * at.wide));
        let mut spark = s3(0.0);
        if at.near > 1e-4 {
            col += c[2].mix(c[5], 0.45) * (air.late * at.near) + c[2] * (air.far * at.near);
            spark = c[5] * (air.sun * at.near * at.near);
        }
        if at.thread > 0.0 {
            let far = (max(air.over, 0.0) - at.lift) / 1.7;
            let veil = at.veil * air.veil;
            col += c[4] * (if far.abs() < 3.0 { at.thread * (-far * far).fexp() + veil } else { veil });
        }
        (col, spark)
    }

    /// The light of the air over the ground, so far in from the edge.
    fn above(&self, over: f32, at: &Around) -> V3 {
        let out = 1.0 + over / ARC;
        let air = 0.09 * (1.0 - max(1.0 - out * out, 0.0).sqrt()).powi(3);
        self.c[3] * (air * (0.35 + 1.4 * at.wide) + 0.3 * at.wide * (over / 7.0).fexp()) + self.c[2].mix(self.c[5], 0.4) * (0.14 * at.near * (over / 26.0).fexp())
    }

    /// How much there is of the cloud of stars, so far from the middle.
    fn way(&self, d: V2) -> f32 {
        let s = turn(d, self.turned);
        let way = (s.x * 0.5 + s.y * 0.86 + 390.0) / 85.0;
        if way.abs() >= 2.6 {
            return 0.0;
        }
        0.02 * (-way * way).fexp() * smoothstep(0.35, 0.7, fbm3(s * 0.017)) * smoothstep(20.0, 80.0, d.length() - ARC)
    }

    /// A row of it, up to where there is nothing but ground, as it is shown.
    fn row(&self, stage: &Stage, row: &Row, lay: &Lay, airs: &[Air]) -> Vec<u8> {
        // (What is slower is kept for longer.)
        static WAYS: Turns<Vec<f32>> = Turns::new();
        let from = v2(row.x, row.y) - MIDDLE;
        let d = |i: usize| v2(from.x + i as f32 * row.step, from.y);
        let (far, near) = airs.split_at(lay.close / APART + 1);
        let mut out = vec![255; 4 * lay.edge];

        if lay.close > 0 {
            let ways = WAYS.get(stage, row, WAY, (0.02 * stage.mv[1], 0.004), || (0..far.len()).map(|n| self.way(d(n * APART))).collect());
            let looks = Looks::of(stage, 0.24);
            let places = whole(far.len());
            let light: Vec<V3> = (0..places).map(|n| {
                let n = n.min(far.len() - 1);
                let (col, spark) = self.air(&far[n], &self.around(far[n].round));
                (self.c[0] + col + v3(0.7, 0.75, 0.95) * (ways[n] * self.faint)) * self.more + spark
            }).collect();
            let mut shown = vec![0; 3 * places];
            looks.row(&light, &mut shown);
            for (n, eight) in out[..4 * lay.close].chunks_exact_mut(4 * APART).enumerate() {
                for k in 0..3 {
                    let (here, next) = (i32::from(shown[k * places + n]), i32::from(shown[k * places + n + 1]));
                    let mut v = here * APART as i32 + 64 * APART as i32;
                    for out in eight.iter_mut().skip(k).step_by(4) {
                        *out = (v / (128 * APART as i32)) as u8;
                        v += next - here;
                    }
                }
            }
        }

        let (knee, held) = held(stage.look);
        let bounded = |col: V3| {
            let (col, l) = (col * self.more, luma(col) * self.more);
            if l > knee { col * held(l) } else { col }
        };
        for ((i, air), out) in (lay.close..).zip(near).zip(out[4 * lay.close..].chunks_exact_mut(4)) {
            let at = self.around(air.round);
            let (light, mut spark) = self.air(air, &at);
            let mut col = self.c[0] + light;
            if i >= lay.rim {
                // The ground is lit already, with the light of its own air. But
                // that is bounded together with what there is of it here.
                let within = smoothstep(0.8, -0.8, air.over);
                let own = self.above(min(air.over, 0.0), &at);
                let lit = (adding().light(&row.rgba[4 * i..4 * i + 3]) - bounded(own)).maxs(0.0);
                col += (own - self.c[0]) * within;
                spark += lit * within;
            }
            let col = bounded(col);
            let c = col + spark;
            let byte = |v: f32| shown_table()[(max(v, 0.0) * SHOWN_STEPS as f32 + 0.5).min(SHOWN_STEPS as f32) as usize];
            out[..3].copy_from_slice(&[byte(c.x), byte(c.y), byte(c.z)]);
        }
        out
    }
}

/// The stars that are in sight: where each is, how large, and how bright.
fn stars(stage: &Stage, sky: &Sky) -> Vec<(V2, f32, f32)> {
    /// All those in the ring that is ever in sight, by how far round they are.
    struct Star {
        round: f32,
        at: V2,
        size: f32,
        bright: f32,
    }
    static ALL: Once<(), Vec<Star>> = Once::new();
    let far = 1024.0;
    let all = ALL.get((), || {
        let mut all = Vec::new();
        for f in [0.0, 1.0] {
            let size = 8.0 + 13.0 * f;
            let most = (far / size) as i32 + 1;
            for (y, x) in (-most..most).flat_map(|y| (-most..most).map(move |x| (y as f32, x as f32))) {
                let near = (v2(x, y) + 0.5).length() * size;
                if !(ARC..far).contains(&near) {
                    continue;
                }
                let h = hash22(v2(x, y) + 7.0 * f);
                if h.x >= 0.9 {
                    let at = (v2(x, y) + 0.2 + 0.6 * hash22(v2(x, y) + 5.0)) * size;
                    all.push(Star { round: at.y.atan2(at.x), at, size: 0.13 * size, bright: h.y * (0.35 + 0.45 * f) });
                }
            }
        }
        all.sort_unstable_by(|a, b| a.round.total_cmp(&b.round));
        all
    });
    let (low, high) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    // From which one on they may be in sight, and how far round.
    let half = std::f32::consts::PI;
    let (from, wide) = (half + sky.turned - 0.5, 1.0);
    let from = (from + half).rem_euclid(TAU) - half;
    let first = all.partition_point(|star| star.round < from);
    let (sin, cos) = (-sky.turned).sin_cos();
    all[first..].iter().chain(&all[..first]).take_while(|star| (star.round - from).rem_euclid(TAU) < wide).filter_map(|star| {
        let d = v2(cos * star.at.x - sin * star.at.y, sin * star.at.x + cos * star.at.y);
        let (p, o) = (MIDDLE + d, d.length() - ARC);
        if o <= 16.0 || p.x < low.x - star.size || p.y < low.y - star.size || p.y > high.y + star.size {
            return None;
        }
        Some((p, star.size, star.bright * smoothstep(16.0, 60.0, o) * (1.0 - 0.6 * sky.around(clamp((atan2(d.y, -d.x) - sky.round.0) / sky.round.1, 0.0, ROUND as f32 - 1.001)).wide * (-o / 90.0).fexp()) * sky.faint))
    }).collect()
}

pub fn row(stage: &Stage, row: &mut Row) {
    static SKY: Turns<Vec<u8>> = Turns::new();
    let frame = stage.prepared::<Frame>();
    let kept = frame.kept.as_ref().expect("it is there until the frame is done");
    frame.parts.all(|part| {
        for job in frame.jobs.iter().skip(part).step_by(PARTS) {
            frame.light(stage, kept, job);
        }
        frame.done.fetch_add(1, Ordering::Release);
    });

    let (lie, many) = (&kept.lie, row.rgba.len() / 4);
    let lay = &lie.lines[(row.y / stage.to_sonora(0.0, 1.0).y) as usize];
    let ground = |rgba: &mut [u8]| {
        let mut rest = &mut rgba[lay.rim / 8 * 32..];
        for run in &lie.runs[lay.runs.clone()] {
            let (here, after) = rest.split_at_mut(32 * run.eights);
            kept.cells[run.size].read(&lie.places, run, (frame.now.turned(run.size) * 32.0).round() as i64 as i32, here);
            rest = after;
        }
    };
    if many % 8 == 0 {
        ground(row.rgba);
    } else {
        let mut more = vec![255; 4 * whole(many)];
        ground(&mut more);
        row.rgba.copy_from_slice(&more[..4 * many]);
    }

    // (What of it goes by the wheel, the sun, and a new song.)
    let moved = 0.02 * (stage.mv[1] + stage.mv[3]) + stage.sun.y;
    let sky = SKY.get(stage, row, AIR, (moved, 0.002), || frame.sky.row(stage, row, lay, &lie.airs[lay.airs.clone()]));
    row.rgba[..sky.len()].copy_from_slice(&sky);

    let (adding, white) = (adding(), [frame.sky.c[5].x, frame.sky.c[5].y, frame.sky.c[5].z].map(|v| (v * 32768.0) as i32));
    for &n in frame.bands.at(row.y) {
        let (at, size, bright) = frame.stars[n as usize];
        let down = row.y - at.y;
        if down.abs() >= size {
            continue;
        }
        let half = (size * size - down * down).sqrt();
        let from = max((at.x - half - row.x) / row.step, 0.0).ceil() as usize;
        let to = (max((at.x + half - row.x) / row.step + 1.0, 0.0) as usize).min(many);
        for i in from..to {
            let far = (row.x + i as f32 * row.step - at.x).hypot(down) / size;
            let much = bright * smoothstep(1.0, 0.0, far);
            if much > 0.0 {
                adding.put(&mut row.rgba[4 * i..4 * i + 3], (much * 16384.0) as i32, &white);
            }
        }
    }
}
