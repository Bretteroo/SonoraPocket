// SPDX-License-Identifier: AGPL-3.0-only

//! Solar Flare: the edge of the sun, its face fire combed by the field in it,
//! a corona of streamers and a grass of small jets along the edge, and four
//! eruptions at a time, each in its own hour, that throw out gobs.
//!
//! How far out and how far round each point is stays the same, and is kept.
//! The face goes by how hot it is alone, which takes six layers of noise at
//! every point, eight points at a time in C (../../lanes/solarflare.c); but it
//! goes slowly, and is worked out a few rows at a time while the rest of it is
//! kept. What stirs it is soft, and is worked out for every fourth point of
//! every fourth row. The corona and the jets go by how far round alone. The
//! eruptions, which are quick, and what they throw are painted where they are.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::eights::solarflare::*;
use crate::eights::{Rows, Turns, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared, shown};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the sun, and how far out its edge is.
const MIDDLE: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// How far apart the places are that what stirs the face is worked out for.
const APART: usize = 4;
/// How long the face is kept, in seconds: no more of it goes by in that than
/// about half a pixel.
const KEPT: f32 = 0.1;

struct Frame {
    flare: Flare,
    /// What stirs the face, and the hazes: each line of it worked out for the
    /// first row that wants it.
    stir: Vec<OnceLock<[Vec<i16>; 3]>>,
    lines: Arc<Lines>,
    from: [[[u16; 2]; 3]; 2],
    hazes: Vec<Haze>,
    hush: Option<Vec<i16>>,
    gobs: Vec<Thrown>,
    bands: Bands,
}

/// Something thrown, with where its head is on the screen, how far along it
/// and to its side one goes there for each step across and down, and how far
/// to its side there is any of it.
struct Thrown {
    gob: Gob,
    head: V2,
    along: V2,
    beside: V2,
    side: f32,
}

/// How far out, in 64ths, and how far round, in 65536ths of a turn, a place is.
fn place(p: V2) -> (u16, i16) {
    let d = p - MIDDLE;
    ((d.length() * 64.0).round().min(65535.0) as u16, (d.y.atan2(-d.x) * (65536.0 / TAU)).round() as i32 as i16)
}

/// The places what stirs the face is worked out for, line by line, which stay
/// the same for a screen.
type Lines = Vec<(Vec<u16>, Vec<i16>)>;

fn lines(stage: &Stage) -> Arc<Lines> {
    static KEPT: Mutex<Option<((u32, u32), Arc<Lines>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, lines)) = kept.as_ref().filter(|(screen, _)| *screen == stage.screen) {
        return lines.clone();
    }
    let across = whole(whole(stage.screen.0 as usize) / APART + 8);
    let line = |n: usize| (0..across).map(|i| place(stage.to_sonora((i * APART) as f32 + 0.5, (n * APART) as f32 + 0.5))).unzip();
    let new = Arc::new((0..=(stage.screen.1 as usize).div_ceil(APART)).map(line).collect::<Lines>());
    if kept.replace((stage.screen, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

/// What dies away, 256 places to a third.
fn fades() -> &'static [i16] {
    static KEPT: OnceLock<Vec<i16>> = OnceLock::new();
    KEPT.get_or_init(|| (0..FADES).map(|n| ((-(n as f32) / 256.0).exp() * 32767.0) as i16).collect())
}

fn part(v: f32, one: f32) -> i16 {
    (v * one).round().clamp(-32768.0, 32767.0) as i16
}

fn of(c: V3, one: f32) -> [i16; 4] {
    [part(c.x, one), part(c.y, one), part(c.z, one), 0]
}

fn three(c: V3, one: f32) -> [i16; 3] {
    [part(c.x, one), part(c.y, one), part(c.z, one)]
}

/// Where noise begins: 256ths of the way between its corners, of which there
/// are 256.
fn begins(at: [f64; 2]) -> [u16; 2] {
    at.map(|v| (v * 256.0).rem_euclid(65536.0) as u32 as u16)
}

/// The same for so many sizes of it laid over each other.
fn sizes<const N: usize>(mut at: [f64; 2]) -> [[u16; 2]; N] {
    std::array::from_fn(|_| {
        let here = begins(at);
        at = [1.6 * at[0] - 1.2 * at[1] + 11.3, 1.2 * at[0] + 1.6 * at[1] + 11.3];
        here
    })
}

/// What fire this hot looks like.
fn fire(stage: &Stage, h: f32) -> V3 {
    let h = max(h, 0.0);
    let c = stage.c[1] * smoothstep(0.0, 0.3, h) * 0.8;
    let c = c.mix(stage.c[2], smoothstep(0.18, 0.55, h));
    let c = c.mix(stage.c[3], smoothstep(0.5, 0.85, h));
    c.mix(stage.c[4], smoothstep(0.85, 1.25, h))
}

/// What fire looks like by how hot it is, kept until something it goes by is
/// different: the colors, a new song's moment, and how much of it lies bare.
fn looks(stage: &Stage) -> Arc<Looks> {
    static KEPT: Mutex<Option<(Vec<f32>, Arc<Looks>)>> = Mutex::new(None);
    let mut goes_by: Vec<f32> = stage.c.iter().flat_map(|c| [c.x, c.y, c.z]).collect();
    goes_by.extend(stage.look);
    goes_by.extend([stage.page[0], stage.mv[3]]);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, looks)) = kept.as_ref().filter(|(was, _)| *was == goes_by) {
        return looks.clone();
    }
    let bright = 1.0 + 0.9 * stage.mv[3];
    let look = |h: f32| (fire(stage, min(h, 0.46)) * (0.2 + 0.32 * h), fire(stage, min(h, 0.92)) * ((0.07 + 0.42 * smoothstep(0.3, 0.95, h)) * bright));
    let hot = |n: usize| (n as f32 + 0.5) / 1024.0;
    let face = |hush: f32| {
        let shown = |n: usize| {
            let (col, hot) = look(hot(n));
            let c = stage.bound(col * (0.55 + 0.45 * hush)) + hot * hush;
            u32::from_le_bytes([shown(c.x), shown(c.y), shown(c.z), 255])
        };
        (0..FACE).map(shown).collect::<Vec<u32>>()
    };
    let new = Arc::new(Looks {
        face: face(1.0),
        hushed: face(low(stage)),
        parts: (0..FACE).map(|n| {
            let (col, hot) = look(hot(n));
            [of(col, 16384.0), of(hot, 16384.0)]
        }).collect(),
        heat: (0..HEAT).map(|n| {
            let h = (n as f32 + 0.5) / 512.0;
            [of(fire(stage, min(h, 0.5)) * (0.5 * smoothstep(0.0, 0.35, h)), 16384.0), of(fire(stage, h * 1.12) * (0.62 * smoothstep(0.08, 0.7, h) * bright), 16384.0)]
        }).collect(),
    });
    if kept.replace((goes_by, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

/// How low it burns where words lie on it with no glass between.
fn low(stage: &Stage) -> f32 {
    1.0 - 0.8 * (1.0 - stage.page[0])
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let turned = 0.0045 * t + 0.02 * f64::from(stage.mv[1]);
    let lines = lines(stage);
    let along = |size: f64| turned * f64::from(ARC) / 58.0 * size;

    // The corona and the grass, by how far round.
    let edge = ((ARC - 20.0) * 64.0) as u16;
    let past = lines.iter().flat_map(|(far, about)| far.iter().zip(about).filter(|(far, _)| **far > edge));
    let (least, most) = past.fold((0, 0), |(a, b): (i16, i16), (_, &v)| (a.min(v), b.max(v)));
    let rays_from = i32::from(least >> 2) - 1;
    let many = whole((i32::from(most >> 2) + 2 - rays_from) as usize);
    let noise = |by: f64, down: f64| {
        let mut out = vec![0; many];
        let each = 4.0 * std::f64::consts::TAU / 65536.0;
        let at = by * (f64::from(rays_from) * each + turned);
        crate::eights::noise(v2(at.rem_euclid(256.0) as f32, down.rem_euclid(256.0) as f32), v2((by * each) as f32, 0.0), &mut out);
        out
    };
    let (broad, fine, grass) = (noise(21.0, 3.0 + t * 0.03), noise(63.0, 8.0 - t * 0.05), noise(170.0, t * 0.9));
    let all = 1.0 / crate::eights::ALL_NOISE;
    let rays = (0..many).map(|n| {
        let ray = (f32::from(broad[n]) * 0.6 + f32::from(fine[n]) * 0.4) * all;
        let jet = (6.0 + 17.0 * all * f32::from(grass[n])) * 16.0;
        [part(0.07 + 0.13 * ray * ray, 32768.0), part(16.0 / (90.0 + 190.0 * ray * ray), 32768.0), jet as i16, part(64.0 / (0.8 * jet), 32768.0)]
    }).collect();

    // The eruptions, and what they throw.
    let (mut eruptions, mut hazes, mut gobs) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..4 {
        erupt(stage, i, &mut eruptions, &mut hazes, &mut gobs);
    }
    let bands = Bands::sort(stage, 8.0, gobs.iter().map(|g: &Thrown| {
        let over = g.side * 1.1 / (g.along.x * g.beside.y - g.along.y * g.beside.x);
        let high = v2(g.beside.x / g.gob.back, g.along.x).length() * over.abs();
        (g.head.y - high, g.head.y + high)
    }));

    // Where words lie on it with no glass between, it burns lower.
    let hush = (stage.page[0] < 1.0).then(|| {
        (0..whole(stage.screen.0 as usize)).map(|i| part(1.0 - (1.0 - low(stage)) * smoothstep(330.0, 440.0, stage.to_sonora(i as f32 + 0.5, 0.0).x), 32767.0)).collect()
    });
    let flare = Flare {
        plume: sizes([along(0.6) + t * 0.03, t * 0.03]),
        one: begins([along(2.2) + t * 0.13, -t * 0.09]),
        two: begins([along(5.1) - t * 0.17, -t * 0.11]),
        three: begins([along(11.0) + t * 0.24, t * 0.24]),
        lick: begins([turned * 230.0, t * 1.1]),
        looks: looks(stage),
        rays,
        rays_from,
        ground: three(stage.c[0], 16384.0),
        near: three(stage.c[2], 16384.0),
        far: three(stage.c[1] * 0.3, 16384.0),
        jet: three(fire(stage, 0.62) * 0.36, 16384.0),
        low: i32::from(part(low(stage), 32767.0)),
        eruptions,
    };
    let from = [sizes([along(0.7), t * 0.1]), sizes([along(0.7) + 5.0, -t * 0.085])];
    let stir = lines.iter().map(|_| OnceLock::new()).collect();
    prepared(Frame { flare, stir, lines, from, hazes, hush, gobs, bands })
}

/// One of the eruptions as it is now.
fn erupt(stage: &Stage, i: usize, eruptions: &mut Vec<Eruption>, hazes: &mut Vec<Haze>, gobs: &mut Vec<Thrown>) {
    let (f, t) = (i as f32, f64::from(stage.time));
    let life = t / (13.0 + 2.6 * f64::from(f)) + 0.31 * f64::from(f);
    let (n, s) = (life.floor() as f32, life.fract() as f32);
    let h = hash22(v2(f + 1.0, n + 3.0));
    let m = hash22(v2(n + 9.0, f + 40.0));
    let at = -0.29 + 0.185 * f + 0.1 * (h.x - 0.5);
    let way = if m.x < 0.5 { -1.0 } else { 1.0 };
    let tall = 90.0 + 130.0 * h.y;
    let up = 1.0 - (1.0 - min(s / 0.42, 1.0)).powf(2.4);
    let top = tall * up;
    let force = smoothstep(0.0, 0.05, s) * (1.0 - smoothstep(0.46, 0.92, s));
    let blast = 1.1 * smoothstep(0.0, 0.03, s) * smoothstep(0.7, 0.1, s);
    if force > 0.001 || blast > 0.001 {
        // Its middle at each height, and how wide it is there.
        let middle = |k: f32| way * tall * (0.16 * k + 0.62 * k * k);
        let wide = |k: f32| (13.0 + 9.0 * m.y) * (0.75 + 1.5 * k) * (0.6 + 0.6 * up);
        let column = |n: usize| {
            let k = (n as f32 + 0.5) / 4.0 / tall;
            [part(middle(k), 16.0), part(4.0 / wide(k), 32768.0), part(0.4 + k, 16384.0), part(512.0 / (544.0 + 480.0 * k), 32768.0)]
        };
        // There is nothing of it above its top, or further to a side than half
        // its width again and what it is pushed by; and of the light at its
        // foot nothing further than this many of its own sizes.
        let sizes_off = max((blast / 0.02).ln(), 0.0);
        let foot = (24.0 + 9.0 * m.y, 15.0 * sizes_off);
        let sides = |y: f32| {
            let k = max(y, 0.0) / tall;
            let (mid, side) = (middle(k), 18.0 + 1.42 * wide(k));
            let light = foot.0 * (sizes_off * sizes_off - (y / 15.0) * (y / 15.0)).max(0.0).sqrt();
            if y > top + 16.0 { (-light, light) } else { (min(mid - side, -light), max(mid + side, light)) }
        };
        let rows = rows(stage, at, max(top + 16.0, foot.1), sides);
        hazes.push(Haze { at, up: 0.4 * top, lean: 0.4 * way, over: 1.0 / min(1.05 * tall, 190.0), much: 0.1 * force * 32768.0 });
        let (f, n) = (f64::from(f), f64::from(n));
        let flow = [3.0 * f, -t * 1.25];
        eruptions.push(Eruption {
            column: {
                // (Only as much of it as is looked at.)
                let mut all: Vec<[i16; 4]> = (0..(((top + 20.0) * 4.0) as usize).min(COLUMN)).map(column).collect();
                all.resize(COLUMN, column(COLUMN));
                all
            },
            at: (at * (65536.0 / TAU)).round() as i32,
            top: (top * 16.0) as i32,
            tall: (tall * 16.0) as i32,
            force: i32::from(part(force, 32767.0)),
            blast: (blast * 8192.0) as i32,
            wide: 1.0 / (16.0 * (24.0 + 9.0 * m.y)),
            curl: [begins([flow[0] * 1.3 + 5.0, flow[1] * 1.3 + 5.0]), begins([flow[0] * 1.3 + 31.0, flow[1] * 1.3 + 31.0])],
            tear: begins([3.0 * n, 3.0 * n - t * 1.7]),
            boil: sizes([flow[0] * 1.6 + 7.0 * n, flow[1] * 1.1 + 7.0 * n]),
            rows,
        });
    }
    for j in 0..9 {
        let g = j as f32;
        let b = hash22(v2(g + 11.0 * f, n + 17.0));
        let age = (s - 0.05 - 0.3 * b.x) / 0.56;
        if !(0.0..=1.0).contains(&age) {
            continue;
        }
        let far = way * tall * (0.25 + 0.95 * b.y) * if g > 6.5 { -0.5 } else { 1.0 };
        let peak = tall * (0.55 + 0.75 * hash1(g * 3.0 + n + f));
        let v = v2(far, 4.0 * peak * (1.0 - 2.0 * age));
        let len = v.length();
        let v = v * (1.0 / len);
        let glow = (1.0 - 0.55 * age) * smoothstep(0.0, 0.06, age);
        let round = (1.5 + 2.6 * b.x) * (1.0 + 0.25 * (stage.time * 6.0 + g).sin());
        // Where it is on the screen: out from the middle, and round from there.
        let r = ARC + 4.0 * peak * age * (1.0 - age);
        let a = at + far * age / r;
        let (sin, cos) = a.sin_cos();
        let (hot, red) = (fire(stage, 0.95 - 0.5 * age) * (0.6 * glow), stage.c[2] * (0.13 * glow));
        // (Out from the middle is a little to one side as well, that far round.)
        let (outward, aside) = (v2(-cos, sin), v2(sin, cos) + v2(-cos, sin) * (a - at));
        gobs.push(Thrown {
            gob: Gob { at, aside: far * age, up: r, way: [v.x, v.y], round, back: 9.0 / (9.0 + 0.055 * len), hot: three(hot, 16384.0), glow: three(red, 16384.0), from: 0, to: 0 },
            head: MIDDLE + v2(-cos, sin) * r,
            along: aside * v.x + outward * v.y,
            beside: outward * v.x - aside * v.y,
            side: round + 19.0,
        });
    }
}

/// From which point to which of each of the screen's rows something is at
/// that stands on the edge this far round and so high, with its two sides
/// this far to one side of it at each height.
fn rows(stage: &Stage, at: f32, high: f32, sides: impl Fn(f32) -> (f32, f32)) -> Vec<(i32, i32)> {
    const STEP: f32 = 6.0;
    let first = stage.to_sonora(0.5, 0.5);
    let step = stage.to_sonora(1.5, 0.5).x - first.x;
    let mut rows = vec![(i32::MAX, 0); stage.screen.1 as usize];
    // Its two sides on the screen, counted in points and rows.
    let ends = |y: f32| {
        let r = ARC + y;
        let place = |off: f32| {
            let (sin, cos) = (at + off / r).sin_cos();
            (MIDDLE + v2(-cos, sin) * r - first) * (1.0 / step)
        };
        let (left, right) = sides(y);
        [place(left), place(right)]
    };
    let mut was = ends(-14.0);
    for n in 1..=((high + 14.0) / STEP).ceil() as usize {
        let is = ends(n as f32 * STEP - 14.0);
        let four = [was[0], was[1], is[0], is[1]];
        let (left, right) = four.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (min(a, p.x), max(b, p.x)));
        let (above, below) = four.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (min(a, p.y), max(b, p.y)));
        let from = (above.max(0.0) as usize).min(rows.len());
        let to = ((below + 2.0).max(0.0) as usize).clamp(from, rows.len());
        for row in &mut rows[from..to] {
            *row = (row.0.min(max(left, 0.0) as i32), row.1.max(right as i32 + 2));
        }
        was = is;
    }
    rows
}

impl Thrown {
    /// It, with which of a row's points it may be at, if any.
    fn across(&self, row: &Row) -> Option<Gob> {
        // An oval about its head as long both ways as it is behind, of which
        // what is well ahead of it is left out.
        let (y, back, side) = (row.y - self.head.y, self.gob.back / 1.1, self.side * 1.1);
        let (along, beside) = (self.along, self.beside);
        let a = (back * along.x).powi(2) + beside.x * beside.x;
        let b = (back * back * along.x * along.y + beside.x * beside.y) * y;
        let c = (back * along.y * y).powi(2) + (beside.y * y).powi(2) - side * side;
        let under = b * b - a * c;
        if under <= 0.0 {
            return None;
        }
        let (mut from, mut to) = ((-b - under.sqrt()) / a, (-b + under.sqrt()) / a);
        if along.x.abs() > 1e-3 {
            let ahead = (side - along.y * y) / along.x;
            if along.x > 0.0 { to = min(to, ahead) } else { from = max(from, ahead) }
        }
        let point = |x: f32| (x + self.head.x - row.x) / row.step;
        let (from, to) = (max(point(from), 0.0) as i32, (point(to) + 1.0) as i32);
        (from < to).then_some(Gob { from, to, ..self.gob })
    }
}

fn places(row: &Row) -> Places {
    let many = whole(row.rgba.len() / 4);
    let at = |i: usize| v2(row.x + i as f32 * row.step, row.y);
    let over = |i: usize| (at(i) - MIDDLE).length() - ARC;
    let (far, about) = (0..many).map(|i| place(at(i))).unzip();
    let edge = (0..many).map(|i| part(0.3 * (min(over(i), 0.0) / 9.0).exp() + 0.12 * (min(over(i), 0.0) / 55.0).exp(), 16384.0)).collect();
    let fall = (0..many).map(|i| part((-max(over(i), 0.0) / 40.0).exp(), 32767.0)).collect();
    let mut stars = Vec::new();
    for i in 0..row.rgba.len() / 4 {
        let there = smoothstep(120.0, 300.0, over(i));
        let g = at(i) * (1.0 / 11.0);
        let cell = g.floor();
        let h = hash22(cell);
        if there > 0.0 && h.x >= 0.93 {
            let much = part(0.3 * h.y * smoothstep(0.1, 0.0, (g - cell - (hash22(cell + 5.0) * 0.6 + 0.2)).length()) * there, 16384.0);
            if much > 0 {
                stars.push(Speck { at: i as u16, much });
            }
        }
    }
    Places { far, about, edge, fall, stars }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PLACES: Rows<(), Places> = Rows::new();
    static HEAT: Turns<Vec<i16>> = Turns::new();
    let frame = stage.prepared::<Frame>();
    let places = PLACES.get(stage, row, (), || places(row));
    let n = ((row.y - stage.to_sonora(0.5, 0.5).y) / row.step).round() as usize;
    let down = n as f32 / APART as f32;
    let line = (down as usize).min(frame.stir.len() - 2);
    let part = clamp(down - line as f32, 0.0, 0.999);
    let stir = |n: usize| frame.stir[n].get_or_init(|| stir(&frame.lines[n].0, &frame.lines[n].1, &frame.from, &frame.hazes));
    let stir = [stir(line), stir(line + 1)];
    let turned = 0.02 * stage.mv[1] * ARC;
    let heat = HEAT.get(stage, row, KEPT, (turned, 0.4), || face(&frame.flare, &places, stir, part));
    let gobs: Vec<Gob> = frame.bands.at(row.y).iter().filter_map(|&n| frame.gobs[n as usize].across(row)).collect();
    crate::eights::solarflare::row(stage, &frame.flare, fades(), &places, &heat, stir, part, frame.hush.as_deref(), &gobs, n, row.rgba);
}
