// SPDX-License-Identifier: AGPL-3.0-only

//! Terra Incognita: an old globe in its ring of brass, turning, with a chart on
//! the desk behind it.
//!
//! The chart and the ring stand still, so their part of each row is kept as it
//! looks. Everything on the globe goes by how far east and north a place is.
//! That changes so evenly over the screen that it is worked out at every fourth
//! point of every fourth row and gone between, but for the globe's edge; and so
//! are the washes of color and the varnish. The map is laid out once, with what
//! there may be about each place, so that names, coasts, hills, woods, rivers,
//! and sands are only looked for where there are some. The rest is worked out
//! at every point, in whole numbers, eight points at a time
//! (../../lanes/terraincognita.c).

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, OnceLock};

use crate::along::{Fields, far, finish, round};
use crate::eights::terraincognita::{ACROSS, Beast, COAST, DRAWN, GRAIN, Globe, Inks, LETTERS, Map, ROWS, Row8, SIZES, Sheet, Strip, TILES, TURNS, Tables, lies, part_of, row as globe_row};
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Gray, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the globe, off the screen to the right, and how large it is.
const MIDDLE: V2 = v2(988.25, 263.75);
const R: f32 = 652.0 + 74.0;
/// How many rows apart those are that are worked out ahead.
const APART: usize = 4;

fn part(v: f32) -> i16 {
    (v * 32767.0).round() as i16
}
fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 16384.0).round() as i16)
}

// --- the desk ---------------------------------------------------------------------

/// Where the middle of the rose of the winds is on the chart.
const ROSE: V2 = v2(96.0, 356.0);

/// The study at a point: a chart on the desk behind the globe, much folded,
/// with lines of bearing all over it and a rose of the winds, and the ring of
/// brass, marked off in degrees. `q` is the place on the chart, `paper` and
/// `grain` how its paper is there, and `el` and `an` how far from the middle of
/// the rose it is, and which way.
fn study(stage: &Stage, p: V2, q: V2, [paper, grain, el, an]: [f32; 4]) -> V3 {
    let c = &stage.c;
    let d = p - MIDDLE;
    let r = d.length();
    let o = r - R;
    let mut col = c[0].mix(c[1], 0.16 + 0.6 * paper) * (0.98 + 0.03 * grain);
    let fold = min((fract(q.x / 131.0) - 0.5).abs() * 131.0, (fract(q.y / 149.0 + 0.3) - 0.5).abs() * 149.0);
    if fold < 30.0 {
        col = col * (1.0 - 0.07 * (-fold / 3.0).exp());
    }
    let ray = (fract(an / TAU * 32.0 + 0.5) - 0.5).abs() / 32.0 * TAU * el;
    if ray < 0.9 && el >= 54.0 {
        col = col.mix(c[4], 0.2 * smoothstep(0.9, 0.2, ray));
    }
    if el < 53.0 {
        for (points, turned, size) in [(8.0, 0.5, 33.0), (4.0, 0.5, 52.0)] {
            let at = (fract(an / TAU * points + turned) - 0.5) / points * TAU;
            let (across, along) = (el * at.sin(), el * at.cos());
            let point = max(across.abs() - 0.17 * size * (1.0 - along / size), along - size);
            let ink = if across > 0.0 { c[4] } else { c[3].mix(c[0], 0.4) };
            col = col.mix(ink, 0.85 * smoothstep(0.7, -0.7, point) * step(0.0, along));
        }
        col = col.mix(c[4], 0.7 * smoothstep(1.0, 0.3, min((el - 41.0).abs(), (el - 45.0).abs())) * step(5.0, el));
    }
    if (30.0..300.0).contains(&o) {
        col = col * (1.0 - 0.26 * ((30.0 - o) / 20.0).exp());
    }
    if o < 30.8 {
        let a = atan2(d.y, -d.x);
        let ring = smoothstep(30.8, 29.2, o) * smoothstep(3.2, 4.8, o);
        col = col.mix(v3(0.42, 0.32, 0.22), smoothstep(4.8, 3.4, o));
        let lamp = (a * 2.4 - 0.5).cos().abs().powi(10) + 0.6 * (a * 2.4 + 0.8).cos().abs().powi(26);
        let mut brass = c[5].mix(v3(1.0, 0.96, 0.82), 0.25 + 0.7 * lamp) * (0.95 + 0.07 * ((o - 4.0) * 0.12).sin());
        let g = a / TAU * 720.0;
        let n = floor(g + 0.5);
        let x = (g - n).abs() / 720.0 * TAU * r;
        let long = if modf(n, 20.0) < 0.5 { 14.0 } else if modf(n, 10.0) < 0.5 { 10.0 } else { 6.0 };
        brass = brass.mix(c[4], 0.85 * smoothstep(1.1, 0.4, x) * step(o, 6.0 + long) * step(6.0, o));
        brass = brass.mix(c[4], 0.7 * smoothstep(1.1, 0.4, (o - 6.0).abs()));
        brass = brass * (1.0 - 0.22 * smoothstep(3.0, 0.0, min(o - 4.0, 30.0 - o)));
        col = col.mix(brass, ring);
    }
    if p.x > 340.0 {
        col = col.mix(c[0], 0.46 * smoothstep(340.0, 470.0, p.x) * (1.0 - stage.page[0]));
    }
    col
}

// --- the map ----------------------------------------------------------------------

/// The map is four strips, one under another, each once round the world, from
/// 64 degrees north to 36 south: the names on it, how far inside the coast a
/// place is or outside it, hills and sands, and rivers and woods. Which of
/// 2048 rows each begins at, and how many it has.
const STRIPS: [(f32, f32); 4] = [(0.0, 704.0), (704.0, 704.0), (1408.0, 192.0), (1600.0, 448.0)];
const NAMES: usize = 0;
const COASTS: usize = 1;
const HILLS: usize = 2;
const WOODS: usize = 3;
/// How large the largest sheet is.
const WIDE: usize = 2048;
const HIGH: usize = 1024;
/// What there may be about a place, a bit for each.
const NAMED: u8 = 1;
const COASTAL: u8 = 2;
const SEA: u8 = 4;
const LAND: u8 = 8;
const SANDS: u8 = 16;
const RIVERS: u8 = 32;
const THINGS: u8 = 64;

/// What a strip has at a place, by rounds east and degrees north.
fn read(sheet: &Sheet, strip: usize, east: f32, north: f32) -> f32 {
    let (top, many) = STRIPS[strip];
    let x = fract(east + 0.5) * WIDE as f32 - 0.5;
    let y = (top + clamp((64.0 - north) / 100.0 * many, 1.0, many - 1.0)) / 2048.0 * HIGH as f32 - 0.5;
    let (i, j) = (floor(x), floor(y));
    let (fx, fy) = (x - i, y - j);
    let at = |down: usize| {
        let from = ((j + 1.0) as usize + down) * sheet.stride + if i < 0.0 { WIDE - 1 } else { i as usize };
        mix(f32::from(sheet.px[from]), f32::from(sheet.px[from + 1]), fx)
    };
    mix(at(0), at(1), fy) / 255.0
}

/// The rows of hills and woods: how far apart those in one are, of a radian.
fn beside(row: i32) -> f32 {
    46.0 * max(((row as f32 + 0.5) / 60.0).cos(), 0.3)
}

fn laid_out(gray: &Gray) -> Map {
    // (A map of another size is made this one first.)
    let made;
    let gray = if gray.levels[0].w == WIDE && gray.levels[0].h == HIGH { gray } else {
        let from = &gray.levels[0];
        made = Gray::new(WIDE, HIGH, (0..WIDE * HIGH).map(|i| from.px[i / WIDE * from.h / HIGH * from.w + i % WIDE * from.w / WIDE]).collect());
        &made
    };
    let sheets: [Sheet; SIZES] = std::array::from_fn(|n| {
        let from = &gray.levels[n];
        let row = |j: usize| &from.px[j * from.w..][..from.w];
        let px = (0..from.h + 2).flat_map(|j| { let row = row(j.saturating_sub(1).min(from.h - 1)); row.iter().chain(&row[..1]).copied() }).collect();
        Sheet { px, stride: from.w + 1 }
    });
    let of_round = 32768.0 / 90.0;
    let strips = STRIPS.map(|(top, many)| {
        let by = many * 0.9 / 32768.0 * 64.0;
        let whole = (by > 1.0) as i16;
        Strip { top: (top / 2.0) as i16, equator: (many * 40.96).round() as i16, whole, part: ((by - f32::from(whole)) * 32768.0) as i16, north: ((64.0 - 100.0 / many) * of_round) as i16, south: ((64.0 - 100.0 * (many - 1.0) / many) * of_round) as i16 }
    });

    // What is in each place of the rows of hills and woods: how large a hill is
    // (one over that), or how far a tree is from the middle of its place.
    let sheet = &sheets[0];
    let things: Vec<i16> = (0..ROWS * ACROSS).map(|i| {
        let (row, n) = ((i / ACROSS) as i32 - 96, (i % ACROSS) as i32 - 146);
        let (k, hc) = (beside(row), v2(n as f32, row as f32));
        let east = (n as f32 + 0.5 - 0.5 * row.rem_euclid(2) as f32) / k;
        if east.abs() > PI + 1.0 / k {
            return 0;
        }
        let at = |strip: usize| read(sheet, strip, east / TAU, ((row as f32 + 0.5) / 60.0).to_degrees());
        if at(COASTS) <= 0.56 {
            0
        } else if at(HILLS) > 0.72 {
            (4096.0 / (0.74 + 0.4 * hash2(hc + 3.0))).round() as i16
        } else if at(WOODS) < 0.24 && hash2(hc + 9.0) > 0.22 {
            let off = (hash22(hc + 5.0) - 0.5) * 0.16 * 512.0;
            i16::MIN | ((off.x + 41.5) as i16) << 7 | (off.y + 41.5) as i16
        } else {
            0
        }
    }).collect();

    // What there is in each of 256 by 256 places, and then about it.
    let mut there = vec![0u8; TILES];
    for down in 0..256 {
        let (south, north) = (down as f32 * 180.0 / 256.0 - 90.0, (down + 1) as f32 * 180.0 / 256.0 - 90.0);
        let rows = STRIPS.map(|(top, many)| {
            let at = |north: f32| (top + clamp((64.0 - north) / 100.0 * many, 1.0, many - 1.0)) / 2.0;
            (at(north) - 0.5) as usize..=((at(south) + 0.5) as usize).min(HIGH - 1)
        });
        for over in 0..256 {
            let [names, coast, hills, woods] = rows.clone().map(|rows| {
                let (mut least, mut most) = (255, 0);
                for j in rows {
                    for v in &sheet.px[(j + 1) * sheet.stride + 8 * over..][..8] {
                        least = least.min(*v);
                        most = most.max(*v);
                    }
                }
                (least, most)
            });
            let mut what = 0;
            for (is, bit) in [(names.1 > 5, NAMED), (coast.0 < 252 && coast.1 > 3, COASTAL), (coast.0 <= 135, SEA), (coast.1 >= 120, LAND), (hills.0 <= 67, SANDS), (woods.1 >= 228, RIVERS)] {
                what |= if is { bit } else { 0 };
            }
            there[down * 256 + over] = what;
        }
    }
    let tile = |east: f32, north: f32| ((north / FRAC_PI_2 * 128.0 + 128.0) as usize).min(255) * 256 + (floor(east / TAU * 256.0) as i32 + 128).rem_euclid(256) as usize;
    for (i, _) in things.iter().enumerate().filter(|(_, thing)| **thing != 0) {
        let (row, n) = ((i / ACROSS) as i32 - 96, (i % ACROSS) as i32 - 146);
        let k = beside(row);
        for (x, y) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.0, 0.5), (0.5, 0.5), (1.0, 0.5), (0.0, 1.0), (0.5, 1.0), (1.0, 1.0)] {
            there[tile((n as f32 + x - 0.5 * row.rem_euclid(2) as f32) / k, (row as f32 + y) / 60.0)] |= THINGS;
        }
    }
    let about = |down: i32, over: i32| there[down.clamp(0, 255) as usize * 256 + over.rem_euclid(256) as usize];
    let tiles: Vec<u8> = (0..TILES as i32).map(|i| (-1..2).flat_map(|y| (-1..2).map(move |x| (y, x))).fold(0, |what, (y, x)| what | about(i / 256 + y, i % 256 + x))).collect();
    // Which part of the world each is in, if it is in one alone.
    let parts_ = |i: usize| {
        if tiles[i] & LAND == 0 {
            return 255;
        }
        let of = |n: usize| part_of(((i % 256) as f32 - 1.0 + (n % 7) as f32 * 0.5) * 360.0 / 256.0 - 180.0, ((i / 256) as f32 - 1.0 + (n / 7) as f32 * 0.5) * 180.0 / 256.0 - 90.0);
        let first = of(0);
        if (1..49).all(|n| of(n) == first) { first as u8 } else { 255 }
    };
    let parts = (0..TILES).map(parts_).collect();
    Map { strips, sheets, tiles, parts, things }
}

// --- what is drawn on it --------------------------------------------------------------

/// How far a place is from a line from a to b.
fn from_line(p: V2, a: V2, b: V2) -> f32 {
    let (q, d) = (p - a, b - a);
    (q - d * clamp(q.dot(d) / d.dot(d), 0.0, 1.0)).length()
}

/// A hill, by how much paper is laid on and how much ink: `q` is where in it a
/// place is.
fn hill(q: V2) -> (f32, f32) {
    let up = v2(-0.03, -0.36);
    let line = min(from_line(q, v2(-0.4, 0.3), up), from_line(q, up, v2(0.37, 0.3)));
    let bright = if (q.x + 0.02).abs() * 1.72 - 0.36 <= q.y && q.y <= 0.3 && q.x <= 0.0 { 0.5 } else { 0.0 };
    let dark = if q.x + 0.1 * q.y >= 0.0 && q.x.abs() * 1.72 - 0.36 <= q.y && q.y <= 0.28 && fract((q.x * 1.6 + q.y) * 4.4) >= 0.45 { 0.5 } else { 0.0 };
    (bright, 1.0 - (1.0 - dark) * (1.0 - 0.86 * smoothstep(0.09, 0.03, line)))
}

/// A tree, by how much green is laid on and how much ink.
fn tree(q: V2) -> (f32, f32) {
    let off = (q * v2(1.0, 0.9) - v2(0.0, -0.08)).length() - 0.2;
    let trunk = if (0.1..=0.32).contains(&q.y) { smoothstep(0.045, 0.015, q.x.abs()) } else { 0.0 };
    (0.75 * smoothstep(0.05, -0.05, off), 0.72 * max(smoothstep(0.05, 0.015, off.abs()), trunk))
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        coast: (0..COAST).map(|i| {
            let off = (0.5 - (i as f32 + 0.5) * 16.0 / 32512.5) * 60.8;
            let shore = min(min((off - 3.6).abs(), (off - 7.4).abs()), (off - 11.6).abs());
            [if off > 0.0 { (-off / 9.0).exp() } else { (off / 8.0).exp() }, 0.4 * smoothstep(0.85, 0.25, shore), smoothstep(0.5, -0.5, off), 0.9 * smoothstep(1.15, 0.5, off.abs())].map(part)
        }).collect(),
        letters: (0..LETTERS).map(|i| {
            let name = (i as f32 + 0.5) * 32.0 / 32512.5;
            [1.0 - 0.94 * smoothstep(0.02, 0.24, name), 0.94 * smoothstep(0.445, 0.515, name)].map(part)
        }).collect(),
        sway: (0..TURNS).map(|i| (3.0 / TAU * 65536.0 * ((i as f32 + 0.5) / TURNS as f32 * TAU).sin()) as i16).collect(),
        waves: (0..TURNS).map(|i| part(0.1 * smoothstep(0.86, 1.0, ((i as f32 + 0.5) / TURNS as f32 * TAU).sin()))).collect(),
        rows: (0..ROWS as i32).map(|i| {
            let (k, odd) = (beside(i - 96), (i - 96).rem_euclid(2) as f32);
            [(k * TAU * 128.0).round() as i32 as i16, ((146.0 + 0.5 * odd - PI * k) * 128.0).round() as i16, ((k * 3.4 * TAU / 256.0 / 2.0 - 1.0) * 32768.0) as i16, 0]
        }).collect(),
        drawn: (0..DRAWN).map(|i| {
            let (x, y) = ((i % 128) as f32 - 64.0, (i / 128 % 128) as f32 - 64.0);
            let (first, ink) = if i < DRAWN / 2 { hill(v2(x, y) / 128.0) } else { tree(v2(x + 0.375, y + 0.375) / 128.0) };
            ((first * 255.0).round() as i32 | ((ink * 255.0).round() as i32) << 8) as i16
        }).collect(),
        // (The places come round every 256.)
        grains: (0..TILES as i32).map(|i| {
            let of = |n: i32| { let n = n & 255; (if n < 192 { n } else { n - 256 }) as f32 };
            if hash2(v2(of(i % 256), of(i / 256))) < 0.45 {
                return 0;
            }
            let at = (0.3 + 0.4 * hash22(v2(of(i % 256 + 7), of(i / 256 + 7)))) * 256.0 - 0.5;
            (at.x.round() as i32 | (at.y.round() as i32) << 8) as i16
        }).collect(),
        grain: (0..GRAIN).map(|i| part(0.55 * smoothstep(0.17, 0.08, (2.0 * i as f32).sqrt() / 256.0))).collect(),
    })
}

// --- a frame ------------------------------------------------------------------------

/// A ship or a serpent, out where there is nothing else: where it is, and the
/// two numbers it goes by.
struct Home {
    at: V2,
    cell: V2,
    by: V2,
}

/// The map as it is laid out, and what lives in its seas.
struct World {
    map: Map,
    homes: Vec<Home>,
}

fn world(gray: Option<&Gray>) -> Arc<World> {
    static KEPT: Once<(usize, usize, usize), World> = Once::new();
    let of = gray.map_or((0, 0, 0), |gray| (gray.levels[0].px.as_ptr() as usize, gray.levels[0].w, gray.levels[0].h));
    KEPT.get(of, || {
        let map = gray.map_or_else(Map::default, laid_out);
        let homes = (-14..15).flat_map(|x| (-4..5).map(move |y| v2(x as f32, y as f32))).filter_map(|cell| {
            let by = hash22(cell + 23.0);
            let at = (cell + 0.3 + 0.4 * by - 0.5) / 4.6;
            let read = |strip: usize, x: f32, y: f32| if gray.is_none() { 0.0 } else { read(&map.sheets[0], strip, (at.x + x) / TAU, (at.y + y).to_degrees()) };
            let alone = read(COASTS, 0.0, 0.0) < 0.03 && read(NAMES, 0.0, 0.0) + read(NAMES, 0.036, 0.018) + read(NAMES, -0.036, 0.018) < 0.03;
            (by.x > 0.2 && alone).then_some(Home { at, cell, by })
        }).collect();
        World { map, homes }
    })
}

struct Frame {
    world: Arc<World>,
    inks: Inks,
    turned: f32,
    tip: [f32; 2],
    /// How the globe lies in every fourth row.
    lies: Vec<OnceLock<Vec<i16>>>,
    /// The ships and serpents on the screen, each with where its corners are,
    /// in parts of the globe's size.
    beasts: Vec<(Beast, [V2; 2])>,
    /// How much paper is laid over it toward the words.
    words: OnceLock<Option<Vec<i16>>>,
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    // It stands aslant, and turns; and three times in a round it tips toward us
    // and back. Every other round it looks farther south. It is quicker about
    // it where there is nothing but sea.
    let mut go = 0.0105 * t + 0.034 * stage.mv[1] + 0.12;
    go += 0.4 * (go - 4.1).sin();
    let tip = (9.0 + 19.0 * (3.0 * (go - 0.94)).cos() + 11.0 * (0.5 * go).cos()).to_radians();
    let (ts, tc) = tip.sin_cos();
    let world = world(stage.gray);
    let beasts = world.homes.iter().filter_map(|home| {
        let Home { at, cell, by } = *home;
        let serpent = by.y <= 0.42;
        let size = v2(62.0 * at.y.cos(), -62.0);
        let down = 0.12 * (t * 1.3 + 9.0 * by.y).sin();
        // Where on the screen what is around it comes: of what is behind the
        // globe's edge, the place on that.
        let (low, high) = if serpent { (v2(-3.8, -1.75), v2(1.85, 0.5)) } else { (v2(-1.85, -3.0), v2(1.85, 1.0)) };
        let (mut least, mut most, mut seen) = (s2(9.0), s2(-9.0), false);
        for n in 0..25 {
            let e = v2(mix(low.x, high.x, (n % 5) as f32 / 4.0), mix(low.y, high.y, (n / 5) as f32 / 4.0));
            let place = at + v2(e.x / size.x, e.y / size.y);
            let (x, north, z) = (place.y.cos() * (place.x - go).sin(), place.y.sin(), place.y.cos() * (place.x - go).cos());
            let (wx, wy, near) = (x, north * tc - z * ts, north * ts + z * tc);
            let mut u = v2(0.98 * wx - 0.199 * wy, -0.199 * wx - 0.98 * wy);
            seen |= near > 0.0;
            if near < 0.0 {
                u = u.normalize();
            }
            (least, most) = (least.min(u), most.max(u));
        }
        let (n, half) = (32768.0 / PI, 32768.0 / FRAC_PI_2);
        let lean = 0.05 * (t * 1.1 + 5.0 * by.x).sin();
        let edge = |v: f32| (v - 0.5) / 4.6;
        let beast = Beast {
            at: [((at.x * n).round() as i32 as i16).into(), (at.y * half).round()],
            by: [size.x / n, size.y / half],
            to: [(max(edge(cell.x), -PI) - at.x) * n, (min(edge(cell.x + 1.0), PI) - at.x) * n, (max(edge(cell.y), -0.95) - at.y) * half, (min(edge(cell.y + 1.0), 0.95) - at.y) * half],
            down,
            lean: [lean.cos(), lean.sin()],
            blown: if serpent { [0.0, 1.0, 2.0].map(|n| 0.1 * (t * 1.5 + n).sin()) } else { [modf(4.0 * t, TAU), 0.0, 0.0] },
            serpent: serpent.into(),
            from: 0,
            until: 0,
        };
        seen.then_some((beast, [least - 0.003, most + 0.003]))
    }).collect();
    let c = &stage.c;
    let less = |c: V3| [c.x, c.y, c.z].map(|v| ((1.0 - v) * 32768.0).round() as i16);
    let inks = Inks {
        paper: light(c[0]),
        sea: light(c[2]),
        ink: light(c[4]),
        near: light(c[2] * 0.9),
        river: light(c[2].mix(c[4], 0.46)),
        tree: light(v3(0.5, 0.62, 0.38)),
        tropic: light(v3(0.7, 0.28, 0.16)),
        letter: light(c[4] * 0.72),
        flag: light(v3(0.8, 0.25, 0.15)),
        serpent: light(v3(0.55, 0.66, 0.42)),
        tea: less(v3(0.97, 0.9, 0.74)),
        // Each part of the world is washed in its own color.
        washes: [v3(0.95, 0.74, 0.5), v3(0.93, 0.68, 0.62), v3(0.77, 0.84, 0.57), v3(0.9, 0.66, 0.66), v3(0.84, 0.72, 0.8), v3(0.97, 0.85, 0.5)].map(light),
    };
    let rows = (450.0 / stage.to_sonora(0.0, 1.0).y) as usize;
    prepared(Frame { world, inks, turned: fract(go / TAU), tip: [tc, ts], lies: (0..rows / APART + 3).map(|_| OnceLock::new()).collect(), beasts, words: OnceLock::new() })
}

/// The chart and the ring as they look, up to where the globe begins, and which
/// eight points are the first that are well inside its edge.
struct Desk {
    rgba: Vec<u8>,
    edge: usize,
}

fn desk(stage: &Stage, row: &Row) -> Desk {
    let many = row.rgba.len() / 4;
    let at = |i: usize| v2(row.x + i as f32 * row.step, row.y);
    let first = (0..many).find(|i| (at(*i) - MIDDLE).length() <= R).unwrap_or(many);
    // (Where it is .34 of its size toward us.)
    let down = (row.y - MIDDLE.y) / R;
    let inside = MIDDLE.x - R * (1.0 - 0.34 * 0.34 - down * down).sqrt();
    let fields = Fields::new(stage);
    let (chart, apart) = (v2(row.x, row.y) + 0.15 * stage.pan, v2(row.step, 0.0));
    let along = |of: &dyn Fn(&mut [f32])| {
        let mut v = vec![0.0; first];
        of(&mut v);
        v
    };
    let paper = along(&|v| fields.fbm(chart * 0.0066 + 3.0, apart * 0.0066, v));
    let grain = along(&|v| fields.noise(chart * 0.8, apart * 0.8, v));
    let (el, an) = (along(&|v| far(chart - ROSE, apart, v)), along(&|v| round(chart - ROSE, apart, v)));
    let col: Vec<V3> = (0..first).map(|i| study(stage, at(i), chart + apart * i as f32, [paper[i], grain[i], el[i], an[i]])).collect();
    let mut rgba = vec![255; 4 * first];
    finish(stage, &col, &vec![V3::ZERO; first], &mut rgba);
    Desk { rgba, edge: (((inside - row.x) / row.step).max(0.0) as usize).div_ceil(8) }
}

pub fn row(stage: &Stage, row: &mut Row) {
    type Hangs = (V2, [V3; 6], [f32; 4], f32);
    static DESK: Rows<Hangs, Desk> = Rows::new();
    let f = stage.prepared::<Frame>();
    let desk = DESK.get(stage, row, (stage.pan, stage.c, stage.look, stage.page[0]), || desk(stage, row));
    let many = whole(row.rgba.len() / 4);
    let globe = Globe { turned: f.turned, tip: f.tip, map: &f.world.map, tables: tables(), inks: f.inks };
    let from = (v2(row.x, row.y) - MIDDLE) / R;
    let step = row.step / R;

    // How it lies in the rows above and below.
    let high = stage.to_sonora(0.0, 1.0).y;
    let n = (row.y / high) as usize;
    let lies = [0, 1].map(|k| {
        let of = n / APART + k;
        f.lies[of].get_or_init(|| lies(&globe, v2(from.x, from.y + (of * APART) as f32 * high / R - n as f32 * high / R), step, many)).as_slice()
    });
    let words = f.words.get_or_init(|| (stage.page[0] < 1.0).then(|| (0..many).map(|i| part(0.46 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - stage.page[0]))).collect()));
    let beasts: Vec<Beast> = f.beasts.iter().filter(|(_, [least, most])| least.y <= from.y && from.y <= most.y).map(|(beast, [least, most])| {
        let at = |x: f32| (x - from.x) / step;
        Beast { from: at(least.x).max(0.0) as i32 / 8 * 8, until: at(most.x).max(-1.0) as i32 + 1, ..*beast }
    }).collect();
    let first = desk.rgba.len() / 4;
    let told = Row8 { between: lies, part: (n % APART) as f32 / APART as f32, from, step, first: first / 8, edge: desk.edge.clamp(first / 8, many / 8), words: words.as_deref(), beasts: &beasts };
    globe_row(stage, &globe, &told, row.rgba);
    row.rgba[..desk.rgba.len()].copy_from_slice(&desk.rgba);
}
