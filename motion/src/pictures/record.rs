// SPDX-License-Identifier: AGPL-3.0-only

//! Long Play: a record under the light, bigger than the screen and centered
//! behind where a cover stands. Its grooves throw the light back in two fans,
//! and it turns while the music plays.
//!
//! What a groove gives back goes by how far out it is and stays where it is, so
//! that is kept for every point for as long as the record is where it is; so is
//! how far round and how far out the points of its label are. The light over
//! the grooves is soft: it is worked out at every eighth point, and between
//! those a point's color goes by how much light comes back from it alone, and
//! is looked up.

use std::sync::{Arc, Mutex, PoisonError};

use crate::along::far;
use crate::eights::record::{Eight, Kind, LIT, Line, ROUND, Turn, UNDER, colors};
use crate::eights::{Rows, Spare, part14, whole};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Half of the soft edge of the record.
const SOFT: f32 = 0.8;
/// How far out the label goes, of the record's own size, and the bare part of
/// the rim begins, which has a little light of its own.
const LABEL: f32 = 0.342;
const BARE: f32 = 0.97;
/// How many places from the middle out the grooves are kept for.
const PLACES: usize = 2576;
/// How many dashes of print there are round the label.
const DASHES: f32 = 21.0;

/// Where the record is.
#[derive(Clone, Copy, PartialEq)]
struct Lies {
    mid: V2,
    /// How far out it goes, and that by the size it is made for.
    edge: f32,
    unit: f32,
    seed: f32,
}

struct Frame {
    lies: Lies,
    grooves: Arc<Vec<Groove>>,
    turn: Turn,
    /// The light over the grooves, at every so many points of every so many
    /// rows, from one before the first to two after the last.
    apart: usize,
    across: usize,
    light: Arc<Vec<i16>>,
    /// And what the record lies on, at every eighth of every eighth.
    ground: Arc<Vec<i16>>,
    first: V2,
}

/// How much of the light a place gives back, and what it has without any.
#[derive(Clone, Copy)]
struct Groove {
    back: f32,
    own: f32,
}

/// The bands of music with the gaps between tracks, and no two grooves quite
/// alike: the same all day.
fn grooves(seed: f32) -> Arc<Vec<Groove>> {
    static KEPT: Mutex<Option<(f32, Arc<Vec<Groove>>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, grooves)) = kept.as_ref().filter(|(of, _)| *of == seed) {
        return grooves.clone();
    }
    let groove = |n: usize| {
        let far = (n as f32 + 0.5) / PLACES as f32;
        let gaps: f32 = [0.5, 0.635, 0.79, 0.9].iter().map(|gap| smoothstep(0.004, 0.0015, (far - gap).abs())).sum();
        let groove = 0.62 + 0.38 * noise(v2(far * 135.0, 3.0 + seed)) * (0.8 + 0.2 * noise(v2(far * 354.0, 9.0)));
        let music = smoothstep(0.36, 0.385, far) * smoothstep(0.985, 0.965, far);
        Groove { back: groove * music * (1.0 - 0.7 * gaps), own: 0.05 * smoothstep(BARE, 1.0, far) }
    };
    let new = Arc::new((0..PLACES).map(groove).collect::<Vec<_>>());
    if kept.replace((seed, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

fn lies(s: &Stage) -> Lies {
    // By itself the record is centered behind the cover among the rooms (or
    // where that was last, or would be). Where the cover of what plays stands
    // on its own page, it is the size of the cover, and out of it to the
    // right by `look[2]`, as out of its sleeve. Going to the big player, the
    // cover among the rooms grows into the player's place before that is
    // there, and the record shrinks behind it as it grows. (That place is a
    // little smaller here than on Sonora's screen.)
    let grown = clamp((s.ring[2] - 74.0) / 63.5, 0.0, 1.0);
    let mid = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0] + s.look[2], s.art[1]), s.mv[0]);
    let edge = max(mix(mix(322.0, 0.95 * s.ring[2], grown), 0.95 * s.art[2], s.mv[0]), 1.0);
    Lies { mid, edge, unit: edge / 322.0, seed: s.seed }
}

/// How far round and how far out, of the record's size, places are at every so
/// many points of every so many rows; None where there are no grooves near.
type Rounds = Vec<Option<(V2, f32, f32)>>;

pub fn prepare(s: &Stage) -> Prep {
    static ROUNDS: Once<(Lies, V2, (u32, u32)), Rounds> = Once::new();
    static GROUND: Once<(V2, V2, (u32, u32)), Vec<i16>> = Once::new();
    static COLORS: Once<([V3; 2], [f32; 4]), Vec<u32>> = Once::new();
    static UNDERS: Once<([V3; 2], [f32; 4]), Vec<u32>> = Once::new();
    let lies = lies(s);
    let Lies { mid, edge, unit, .. } = lies;
    let first = s.to_sonora(0.5, 0.5);
    let step = s.to_sonora(1.5, 0.5).x - first.x;
    let (wide, high) = (whole(s.screen.0 as usize), s.screen.1 as usize);
    let from = -0.95 + 0.2 * (s.time * 0.07).sin();
    // How much light comes back from a place, in two fans. A warp no pressing
    // is quite without turns with it, and so the light across it rocks.
    let fans = |round: f32, far: f32| {
        let turned = round - s.spin;
        let warp = (turned * 2.0 + far * 5.0).fsin() + 0.5 * (turned + 1.3).fsin();
        let off = round - from - 0.05 * warp;
        off.fcos().abs().powi(20) + 0.45 * (off - 1.85).fcos().abs().powi(44)
    };
    // The pressing's uneven sheen goes round with it. A groove is a circle
    // and looks the same turned, so without it the record would seem to stand
    // still under its turning label.
    let apart = if edge > 200.0 * step { 8 } else { 4 };
    let (across, down) = (wide / apart + 3, high.div_ceil(apart) + 3);
    let rounds = ROUNDS.get((lies, first, s.screen), || {
        (0..across * down).map(|n| {
            let d = first + v2((n % across) as f32 - 1.0, (n / across) as f32 - 1.0) * (apart as f32 * step) - mid;
            let far = d.length() / edge;
            (0.25..1.0 + 24.0 / edge).contains(&far).then(|| (d * (1.0 / unit), atan2(d.y, d.x), far))
        }).collect()
    });
    let (sin, cos) = s.spin.sin_cos();
    let light = rounds.iter().map(|at| at.map_or(0, |(d, round, far)| {
        let q = v2(cos * d.x + sin * d.y, cos * d.y - sin * d.x);
        let light = fans(round, far) * (0.78 + 0.44 * noise(q * 0.011 + 5.0) * (0.7 + 0.3 * noise(q * 0.04 + 11.0)));
        (light * 16384.0).min(32767.0) as i16
    })).collect();
    let lamp = (0..ROUND).map(|n| {
        let round = (n as f32 + 0.5) * (TAU / ROUND as f32);
        [0.0, LABEL].map(|far| ((0.75 + 0.25 * fans(round, far)).min(1.0) * 32767.0) as i16)
    }).collect();
    let ground = GROUND.get((s.pan, first, s.screen), || {
        let across = wide / 8 + 1;
        (0..across * (high.div_ceil(8) + 1)).map(|n| {
            let p = first + v2((n % across) as f32, (n / across) as f32) * (8.0 * step);
            (smoothstep(60.0, 760.0, (p + s.pan * 0.4).distance(v2(90.0, 30.0))) * 32767.0) as i16
        }).collect()
    });
    let turn = Turn {
        lit: COLORS.get(([s.c[2], s.c[3]], s.look), || colors(s, LIT, |n| s.c[2] + s.c[3] * (n * (2.0 / LIT as f32)))),
        under: UNDERS.get(([s.c[0], s.c[1]], s.look), || colors(s, UNDER, |n| s.c[0].mix(s.c[1], n / UNDER as f32))),
        colors: s.c.map(|c| { let [r, g, b] = part14(c); [r, g, b, 0] }),
        lamp,
        gone: rounded(s.spin),
        // Half a point and a little, by how far it is from one dash to the next.
        soft: (65536.0 * clamp(0.65 * DASHES / (TAU * 0.255 * edge), 0.001, 0.24)) as i32,
    };
    prepared(Frame { lies, grooves: grooves(s.seed), turn, apart, across, light: Arc::new(light), ground, first })
}

/// An angle in 65536ths of a round, which come round again.
fn rounded(angle: f32) -> i32 {
    let part = angle * (1.0 / TAU);
    (((part - part.floor()) * 65536.0) as i32) as i16 as i32
}

/// What of a row stays as it is while the record is where it is.
fn line(frame: &Frame, row: &Row) -> Line {
    let Lies { mid, edge, unit, .. } = frame.lies;
    let many = whole(row.rgba.len() / 4);
    let (mut out, mut cast) = (vec![0.0; many], vec![0.0; many]);
    let start = v2(row.x, row.y);
    far(start - mid, v2(row.step, 0.0), &mut out);
    far(start - (mid + v2(9.0, 12.0) * unit), v2(row.step, 0.0), &mut cast);
    let part = |v: f32| (v.clamp(0.0, 1.0) * 32767.0 + 0.5) as i16;
    let mut line = Line { back: vec![0; many], ..Line::default() };
    for (e, (out, cast)) in out.chunks_exact(8).zip(cast.chunks_exact(8)).enumerate() {
        let (near, far) = out.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        let kind = if near >= edge + SOFT && cast.iter().all(|v| *v >= edge + 30.0 * unit) {
            Kind::Ground
        } else if near < LABEL * edge {
            Kind::Label
        } else if far <= (edge - SOFT).min(BARE * edge) {
            Kind::Vinyl
        } else {
            Kind::Rim
        };
        match line.parts.last_mut() {
            Some(last) if last.0 == kind => last.2 = e + 1,
            _ => line.parts.push((kind, e, e + 1)),
        }
        if kind == Kind::Ground {
            continue;
        }
        let disc = |i: usize| smoothstep(edge + SOFT, edge - SOFT, out[i]);
        let groove = |i: usize| frame.grooves[((out[i] * (PLACES as f32 / edge)) as usize).min(PLACES - 1)];
        for i in 0..8 {
            line.back[8 * e + i] = part(groove(i).back * disc(i));
        }
        match kind {
            Kind::Rim => line.rim.push([
                Eight(std::array::from_fn(|i| part(disc(i)))),
                Eight(std::array::from_fn(|i| part((1.0 - disc(i)) * (1.0 - 0.5 * smoothstep(edge + 30.0 * unit, edge - 4.0, cast[i]))))),
                Eight(std::array::from_fn(|i| (groove(i).own * disc(i) * 16384.0) as i16)),
            ]),
            Kind::Label => line.label.push([
                Eight(std::array::from_fn(|i| rounded(atan2(row.y - mid.y, row.x + (8 * e + i) as f32 * row.step - mid.x)) as i16)),
                Eight(std::array::from_fn(|i| (out[i] / edge * 65536.0).min(32767.0) as i16)),
            ]),
            _ => {}
        }
    }
    line
}

pub fn row(s: &Stage, row: &mut Row) {
    static LINES: Rows<Lies, Line> = Rows::new();
    static ROOM: Spare<[Vec<i16>; 2]> = Spare::new();
    let frame = s.prepared::<Frame>();
    let kept = LINES.get(s, row, frame.lies, || line(frame, row));
    let y = ((row.y - frame.first.y) / row.step + 0.5).max(0.0) as usize;
    ROOM.with(|[light, ground]| {
        // The light in this row, on a curve through two of its rows above this
        // one and two below.
        let (n, part) = (y / frame.apart, (y % frame.apart) as f32 / frame.apart as f32);
        let from = |k: usize| &frame.light[(n + k) * frame.across..][..frame.across];
        let (square, cube) = (part * part, part * part * part);
        let much = [-0.5 * part + square - 0.5 * cube, 1.0 - 2.5 * square + 1.5 * cube, 0.5 * part + 2.0 * square - 1.5 * cube, 0.5 * cube - 0.5 * square];
        light.clear();
        light.extend(from(0).iter().zip(from(1)).zip(from(2)).zip(from(3)).map(|(((a, b), c), d)| (*a as f32 * much[0] + *b as f32 * much[1] + *c as f32 * much[2] + *d as f32 * much[3]).clamp(0.0, 32767.0) as i16));
        let across = whole(s.screen.0 as usize) / 8 + 1;
        let (upper, down) = (&frame.ground[y / 8 * across..], (y % 8) as f32 / 8.0);
        ground.clear();
        ground.extend(upper[..across].iter().zip(&upper[across..2 * across]).map(|(a, b)| (*a as f32 + (*b - *a) as f32 * down) as i16));
        crate::eights::record::row(s, &frame.turn, &kept, light, frame.apart == 4, ground, row.rgba);
    });
}
