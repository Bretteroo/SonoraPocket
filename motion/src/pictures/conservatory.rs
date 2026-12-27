// SPDX-License-Identifier: AGPL-3.0-only

//! A conservatory: great leaves reach in from the edges of the screen, each
//! turning a little about its stalk and throwing a shade on those behind it,
//! before white iron, old glass, and the day outside. The sun comes through
//! some of the leaves, and falls in shafts with motes in them.
//!
//! The house itself moves with the wheel alone, and each row of it is kept.
//! Where each leaf lies is worked out once a frame, with the sun on it at
//! every fourth point of every fourth row. A row then has its leaves painted
//! in C, eight points at a time (../../lanes/conservatory.c), from the nearest
//! to the farthest, so that what is hidden is not worked out.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::eights::conservatory::{Air, BEFORE, Leaf, OnRow, PLACES, Shapes, Walls};
use crate::eights::{self, Even, Mote, Rows, whole};
use crate::glsl::*;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const LEAVES: usize = 15;
/// How large the cells are that may have a mote, and how far a mote reaches.
const CELL: f32 = 27.0;
const MOTE: f32 = 0.055 * CELL;
/// Where a leaf is cut into parts along it, to find what of a row it takes.
/// (Its shade is cut off where the leaf is, at 1.1, which is further on in
/// the shade itself.)
const CUTS: [f32; 8] = [-0.38, -0.13, 0.08, 0.3, 0.6, 0.85, 1.03, 1.19];
/// How far beyond its outline a leaf's shade goes, and a little more.
const PAST: f32 = 0.022;

/// A leaf in this frame.
struct Growing {
    leaf: Leaf,
    parts: [Part; 7],
    /// How far from it its shade falls.
    off: V2,
    /// The first and the last height it or its shade comes to.
    rows: (f32, f32),
    sun: Sun,
}

/// What a part of a leaf lies within: from where to where along it, and across
/// it (before it is bent); and the first and the last height it comes to.
#[derive(Clone, Copy)]
struct Part {
    along: [f32; 2],
    across: [f32; 2],
    rows: [f32; 2],
}

/// The sun on a leaf, at every fourth point of every fourth row: from which of
/// those rows on, from which block of eight points on, and how many numbers a
/// row has.
struct Sun {
    first: usize,
    block: usize,
    wide: usize,
    all: Vec<i16>,
}

struct Frame {
    /// From the nearest to the farthest.
    leaves: Vec<Growing>,
    motes: Vec<V2>,
    bands: Bands,
    hush: Option<Vec<i16>>,
}

fn part(v: f32) -> i16 {
    (v * 32768.0 + 0.5).clamp(-32767.0, 32767.0) as i16
}

fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 16384.0).round() as i16)
}

/// Half of how wide a leaf is, so far along it.
fn wide(kind: usize, x: f32) -> f32 {
    let of = |high: f32, from: f32, to: f32, rise: f32, fall: f32| high * clamp(from, 0.0, 1.0).powf(rise) * clamp(to, 0.0, 1.0).powf(fall);
    match kind {
        0 if x < 0.02 => 0.38 * max(1.0 - ((x - 0.02) / 0.15).powi(2), 0.0).sqrt(),
        0 => of(0.52 * 1.32, x + 0.13, 1.03 - x, 0.42, 0.62),
        1 => of(0.3 * 1.45, x, 1.0 - x, 0.4, 0.5),
        _ => of(0.2 * 1.35, x, 1.0 - x, 0.3, 0.42),
    }
}

static SHAPES: LazyLock<Shapes> = LazyLock::new(|| Shapes {
    wide: [0, 1, 2].map(|kind| {
        let at = |n: usize| (n as f32 - BEFORE as f32 + 0.44) / 2048.0;
        let least = if kind == 0 { 0.02 } else { 0.01 };
        (0..PLACES).map(|n| wide(kind, at(n))).map(|w| [part(w), (256.0 / max(w, least)) as i16]).collect()
    }),
    torn: (0..128).map(|n| (n % 64) as f32 - 24.0 + if n < 64 { 0.0 } else { 40.0 }).map(|strip| -i16::from(hash1(strip) >= 0.8)).collect(),
    root: (0..1024).map(|n| part(((n as f32 + 0.5) / 1024.0).sqrt())).collect(),
});

/// The widest a leaf is in each of its parts.
static WIDEST: LazyLock<[[f32; 7]; 3]> = LazyLock::new(|| {
    [0, 1, 2].map(|kind| std::array::from_fn(|n| (0..=32).map(|i| wide(kind, mix(CUTS[n], CUTS[n + 1], i as f32 / 32.0))).fold(0.0, max)))
});

/// From where to where a height is within a leaf's parts, each so much less
/// wide on both sides.
fn reach(leaf: &Leaf, parts: &[Part; 7], y: f32, less: f32) -> Option<(f32, f32)> {
    let over = leaf.across.map(|v| 1.0 / if v.abs() < 1e-7 { 1e-7 } else { v });
    let at = [0, 1].map(|n| leaf.at[n] + leaf.down[n] * y);
    let mut all: Option<(f32, f32)> = None;
    for part in parts {
        if y < part.rows[0] || y > part.rows[1] {
            continue;
        }
        let [a, b] = part.along.map(|v| (v - at[0]) * over[0]);
        let [c, d] = [part.across[0] + less, part.across[1] - less].map(|v| (v - at[1]) * over[1]);
        let (from, to) = (max(min(a, b), min(c, d)), min(max(a, b), max(c, d)));
        if from < to {
            all = Some(all.map_or((from, to), |all| (min(all.0, from), max(all.1, to))));
        }
    }
    all
}

/// Which blocks of eight of a row's points are between two places.
fn blocks(row: &Row, (from, to): (f32, f32)) -> std::ops::Range<usize> {
    let at = |x: f32| max((x - row.x) / row.step, 0.0) as usize;
    let last = (at(to) / 8 + 1).min(whole(row.rgba.len() / 4) / 8);
    let last = if to < row.x { 0 } else { last };
    (at(from) / 8).min(last)..last
}

fn leaf(stage: &Stage, n: usize) -> Option<Growing> {
    let (k, t, c) = (n as f32, stage.time, &stage.c);
    let h = hash22(v2(k + 1.0, 8.0 + stage.seed.floor()));
    let near = k / 14.0;
    let long = mix(150.0, 330.0, near) * (0.86 + 0.28 * h.x);
    let round = fract(k * 0.618 + 0.13 * h.y);
    // Round the edge of the screen, all pointing in.
    let root = if round < 0.3 {
        v2(-46.0, 470.0 * round / 0.3)
    } else if round < 0.72 {
        v2(-20.0 + 860.0 * (round - 0.3) / 0.42, 478.0)
    } else {
        v2(850.0, 470.0 * (1.0 - (round - 0.72) / 0.28))
    };
    let aim = v2(400.0, 150.0) + v2(330.0, 150.0) * (hash22(v2(k + 9.0, 3.0)) - 0.5) - root;
    let sway = (t * 0.64).sin();
    let a = atan2(aim.y, aim.x) + 0.5 * (h.y - 0.5) + (0.05 + 0.05 * h.x) * (t * (0.56 + 0.4 * h.y) + 6.0 * h.x).sin() + 0.035 * (t * 0.64 - 0.004 * root.x).sin();
    let (s, co) = a.sin_cos();
    let turned = |v: V2| [(co * v.x + s * v.y) / long, (co * v.y - s * v.x) / long];

    let kind = n % 3;
    let bend = 0.32 * (h.x - 0.5) + 0.07 * (t * (0.8 + 0.4 * h.y) + 6.0 * h.x + 1.0).sin();
    let toward = |half: f32| half * (0.5 * s - 0.86 * co);
    let green = c[2].mix(c[3], 0.25 + 0.6 * h.y).mix(c[4], 0.55 * near * h.x).mix(c[1], 0.5 * (1.0 - near));
    let leaf = Leaf {
        at: turned(stage.pan * (0.12 + 0.4 * near) - root),
        across: turned(v2(1.0, 0.0)),
        down: turned(v2(0.0, 1.0)),
        bend,
        off: turned(v2(9.0, 15.0) * (0.4 + near)),
        long,
        kind: kind as i32,
        shade: part(0.1 + 0.12 * near),
        lit: [1.0, -1.0].map(|half| part(0.5 + 0.065 * toward(half) + if kind == 1 { -0.012 } else { 0.018 })),
        shine: [1.0, -1.0].map(|half| part(0.2 * smoothstep(-0.2, 0.9, toward(half)))),
        green: [green.x, green.y, green.z].map(part),
    };

    let mut low = v2(f32::MAX, f32::MAX);
    let mut high = v2(f32::MIN, f32::MIN);
    let parts: [Part; 7] = std::array::from_fn(|n| {
        let (from, to) = (CUTS[n], CUTS[n + 1]);
        let wide = WIDEST[kind][n] + PAST;
        let (a, b) = (bend * from * from, bend * to * to);
        let between = if from < 0.0 && to > 0.0 { 0.0 } else { a };
        let (under, over) = (-wide - max(max(a, b), between), wide - min(min(a, b), between));
        // Where its corners are on the screen: turned back again.
        let corners = [(from, under), (from, over), (to, under), (to, over)].map(|(x, y)| {
            let (x, y) = ((x - leaf.at[0]) * long, (y - leaf.at[1]) * long);
            v2(co * x - s * y, s * x + co * y)
        });
        let rows = corners.iter().fold([f32::MAX, f32::MIN], |rows, corner| [min(rows[0], corner.y), max(rows[1], corner.y)]);
        for corner in corners {
            (low, high) = (low.min(corner), high.max(corner));
        }
        Part { along: [from, to], across: [under, over], rows }
    });
    let off = v2(9.0, 15.0) * (0.4 + near);
    let (first, last) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    if low.x > last.x || low.y > last.y || high.x + off.x < first.x || high.y + off.y < first.y {
        return None;
    }
    Some(Growing { leaf, parts, off, rows: (low.y, high.y + off.y), sun: sun(stage, low.max(first), high.min(last), near, sway) })
}

/// The sun on what lies between two corners.
fn sun(stage: &Stage, low: V2, high: V2, near: f32, sway: f32) -> Sun {
    let (first, apart) = (stage.to_sonora(0.5, 0.0), stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0));
    if low.x >= high.x || low.y >= high.y {
        return Sun { first: 0, block: 0, wide: 0, all: Vec::new() };
    }
    let block = (max(low.x - first.x, 0.0) / apart.x) as usize / 8;
    let blocks = (max(high.x - first.x, 0.0) / apart.x) as usize / 8 + 1 - block;
    let row = (low.y / (4.0 * apart.y)) as usize;
    let rows = (high.y / (4.0 * apart.y)) as usize + 2 - row;
    let wide = whole(2 * blocks + 1);
    let mut all = vec![0; rows * wide];
    for (n, out) in all.chunks_exact_mut(wide).enumerate() {
        let p = v2(first.x + (8 * block) as f32 * apart.x, (row + n) as f32 * 4.0 * apart.y);
        let from = p * 0.0075 + v2(0.12 * sway, 0.04 * stage.time) + 3.0 * near;
        eights::fbm(from, v2(4.0 * apart.x * 0.0075, 0.0), 3, out);
    }
    Sun { first: row, block, wide, all }
}

pub fn prepare(stage: &Stage) -> Prep {
    let leaves = (0..LEAVES).rev().filter_map(|n| leaf(stage, n)).collect();
    // The motes go by slowly, in cells that each have one or none.
    let gone = v2(0.16 * stage.time, -0.104 * stage.time);
    let (first, last) = (stage.to_sonora(0.0, 0.0) / CELL + gone, stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32) / CELL + gone);
    let mut motes = Vec::new();
    for y in first.y.floor() as i32..=last.y.floor() as i32 {
        for x in first.x.floor() as i32..=last.x.floor() as i32 {
            let cell = v2(x as f32, y as f32);
            if hash2(cell + 5.0) >= 0.6 {
                motes.push((cell + 0.2 + 0.6 * hash22(cell) - gone) * CELL);
            }
        }
    }
    let bands = Bands::sort(stage, 8.0, motes.iter().map(|at| (at.y - MOTE, at.y + MOTE)));
    // Beneath a list it is all paler.
    let hush = (stage.page[0] < 1.0).then(|| {
        let of = |i: usize| part(0.52 * smoothstep(340.0, 470.0, stage.to_sonora(i as f32 + 0.5, 0.0).x) * (1.0 - stage.page[0]));
        (0..whole(stage.screen.0 as usize)).map(of).collect()
    });
    prepared(Frame { leaves, motes, bands, hush })
}

/// A row of the house, of glass and white iron, with leaves far behind it.
fn house(stage: &Stage, row: &Row) -> House {
    let many = whole(row.rgba.len() / 4);
    let c = &stage.c;
    let q = v2(row.x, row.y) + 0.08 * stage.pan;
    // The day is brightest high up on the left.
    let day: Vec<i16> = (0..=many / 8).map(|n| part(0.35 + 0.65 * smoothstep(420.0, 0.0, (q + v2(8.0 * row.step * n as f32, 0.0) - v2(250.0, 10.0)).length()))).collect();
    let much = 0.5 * smoothstep(120.0, 420.0, q.y);
    let mut far = vec![0; whole(many / 4 + 1)];
    if much > 0.0 {
        eights::fbm(q * 0.009 + stage.own(1.0), v2(4.0 * row.step * 0.009, 0.0), 3, &mut far);
    }

    // Every pane is as clear as it is, from one bar or arch to the next.
    let (wide, high) = (66.0 / (1.0 + 0.0011 * q.y), 104.0);
    let pane = |x: f32| v2((x + 0.0011 * (x - 400.0) * q.y) / 66.0, (q.y + 0.00055 * (x - 400.0) * (x - 400.0)) / high);
    let last = q.x + many as f32 * row.step;
    let mut ends: Vec<usize> = Vec::new();
    let mut end = |x: f32| ends.push((max((x - q.x) / row.step, 0.0).ceil() as usize).min(many));
    let first = pane(q.x).x.floor();
    (1..).map(|n| q.x + (first + n as f32 - pane(q.x).x) * wide).take_while(|&x| x < last).for_each(&mut end);
    let most = max((q.x - 400.0).abs(), (last - 400.0).abs());
    let arches = (1..).map(|n| (((q.y / high).floor() + n as f32) * high - q.y) / 0.00055).take_while(|&far| far < most * most);
    arches.map(f32::sqrt).for_each(|far| [400.0 - far, 400.0 + far].into_iter().for_each(&mut end));
    ends.push(many);
    ends.sort_unstable();
    let mut glass = vec![0; many];
    let mut from = 0;
    for end in ends {
        if end > from {
            let middle = q.x + 0.5 * (from + end - 1) as f32 * row.step;
            glass[from..end].fill(part(0.5 * hash2(pane(middle).floor() + 3.0)));
            from = end;
        }
    }

    let (dim, more) = (light(c[1]), c[0] - c[1]);
    let walls = Walls {
        bar: Even::new(f64::from(pane(q.x).x) * 65536.0, f64::from(row.step / wide) * 65536.0),
        aside: Even::new(f64::from((q.x - 400.0) / 400.0) * 32768.0, f64::from(row.step / 400.0) * 32768.0),
        arch: (f64::from(fract(q.y / high)) * 65536.0) as i32,
        much: i32::from(part(much)),
        dim,
        more: light(more),
        iron: light(c[1].mix(c[3], 0.26)),
        green: light(c[2].mix(c[1], 0.5)),
    };
    House { light: eights::conservatory::house(&walls, &day, &glass, &far), page: AtomicU32::new(f32::NAN.to_bits()) }
}

/// A row of the house, for as long as the wheel is still.
struct House {
    light: Vec<i16>,
    /// The page it was drawn for last: a quiet one, or how nearly one.
    page: AtomicU32,
}

pub fn row(stage: &Stage, row: &mut Row) {
    static HOUSE: Rows<([f32; 3], [V3; 4]), House> = Rows::new();
    static PLAIN: Rows<([f32; 4], [V3; 4]), Vec<u8>> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let c = &stage.c;
    let many = whole(row.rgba.len() / 4);
    let (at, colors) = ([stage.pan.x, stage.pan.y, stage.seed], [c[0], c[1], c[2], c[3]]);
    let house = HOUSE.get(stage, row, (at, colors), || house(stage, row));

    let fourth = row.y / (4.0 * (stage.to_sonora(0.0, 1.0).y - stage.to_sonora(0.0, 0.0).y));
    let mut leaves = Vec::with_capacity(LEAVES);
    for Growing { leaf, parts, off, rows, sun } in &frame.leaves {
        if row.y < rows.0 || row.y > rows.1 {
            continue;
        }
        let mut here = reach(leaf, parts, row.y, PAST - 1.0 / leaf.long).map_or(0..0, |at| blocks(row, at));
        let shade = reach(leaf, parts, row.y - off.y, 0.0).map_or(0..0, |(from, to)| blocks(row, (from + off.x, to + off.x)));
        // (The sun is worked out for all of it that is on the screen.)
        let first = (fourth as usize).wrapping_sub(sun.first).wrapping_mul(sun.wide).saturating_add(2 * here.start.saturating_sub(sun.block));
        let last = first.saturating_add(2 * here.len());
        if here.start < sun.block || last + sun.wide >= sun.all.len() {
            here = 0..0;
        }
        if here.is_empty() && shade.is_empty() {
            continue;
        }
        let suns = if here.is_empty() { [&[0][..]; 2] } else { [0, sun.wide].map(|on| &sun.all[first + on..=last + on]) };
        leaves.push(OnRow { leaf, blocks: here, shade, sun: suns, between: fract(fourth) });
    }

    let mut motes = Vec::new();
    for &n in frame.bands.at(row.y) {
        let at = frame.motes[n as usize];
        let down = row.y - at.y;
        if down.abs() >= MOTE {
            continue;
        }
        let half = (MOTE * MOTE - down * down).sqrt();
        let first = max((at.x - half - row.x) / row.step, 0.0) as usize;
        for i in first..many.min(first + 8) {
            let across = row.x + i as f32 * row.step - at.x;
            let much = 0.35 * smoothstep(MOTE, 0.02 * CELL, (across * across + down * down).sqrt());
            if much > 0.0 {
                motes.push(Mote { at: i as u16, much: (much * 16384.0) as i16 });
            }
        }
    }

    // The shafts, at every eighth point.
    let mut shafts = vec![0; whole(many / 8 + 1)];
    let ray = row.x * 0.8 + row.y * 0.6;
    eights::noise(v2(ray * 0.012 + 0.056 * stage.time, 2.0), v2(8.0 * row.step * 0.8 * 0.012, 0.0), &mut shafts);
    let air = Air {
        through: light(c[2].mix(c[5], 0.45)),
        pale: light(c[2].mix(c[0], 0.55)),
        sun: light(c[5]),
        ground: light(c[0]),
        shafts: &shafts,
        down: smoothstep(460.0, 60.0, row.y),
        hush: frame.hush.as_deref().filter(|hush| hush.len() == many),
    };
    // Where there is nothing but the house, what was shown there last is right,
    // unless the wheel turns or the page does.
    let page = stage.page[0];
    let still = house.page.swap(page.to_bits(), Ordering::Relaxed) == page.to_bits();
    let plain = still.then(|| {
        PLAIN.get(stage, row, ([at[0], at[1], at[2], page], colors), || {
            let mut rgba = vec![255; 4 * many];
            let air = Air { shafts: &vec![0; many / 8 + 1], ..air };
            eights::conservatory::row(stage, &SHAPES, &air, &[], &[], &house.light, None, &mut Row { rgba: &mut rgba, ..*row });
            rgba
        })
    });
    eights::conservatory::row(stage, &SHAPES, &air, &leaves, &motes, &house.light, plain.as_ref().map(|plain| &plain[..]), row);
}
