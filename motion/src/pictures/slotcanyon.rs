// SPDX-License-Identifier: AGPL-3.0-only

//! The walls of a canyon that water has worn, lit from a crack of sky far
//! above, with light coming down in shafts and sand running off the rim.
//!
//! A wall is made of a few soft fields and two sines, folded where they are
//! nothing: that is where its fins are. The fields are worked out at every
//! eighth point of every eighth row (`soft`). How far a wall stands out and
//! how it is lit is worked out at every fourth point of every fourth row
//! (`nodes`), with the beds of its stone and what they show at every other
//! point of all four rows, and is gone evenly between there: first for the four
//! rows from one of nodes on (`Slab`), then along each. The few points near a
//! fin (`cut`) are each worked out by themselves, and those with sand before
//! them are told as light again to be hidden by it. The grain, which stands
//! still, is kept for as long as the rows do. Of the two walls only what is
//! seen is worked out.

use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::along::noise_whole;
use crate::eights::slotcanyon::{self as eights, Above, BANDS, BEDS, Counts, Edge, FALLS, Fall, GONE, Laid, Lamps, Leans, Line, Nodes, Room, SPREAD, Shaft, Slab, Soft, WARM, part};
use crate::eights::{self as every, Left, Shared, Spare, part14, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, SHOWN_STEPS, Stage, prepared, shown_table};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How much of a unit of its shape a wall's leaning is told by, and how much
/// of it counts.
const ACROSS: f32 = 0.014;
const LEAN: f32 = 0.62;
/// The grain makes the stone this much lighter at the most, so that much is
/// in all colors already; and the beds this much more.
const GRAIN: f32 = 1.025;
const BED: f32 = 1.25;
/// What the beds and the grain do is told in parts of this, and all that the
/// grain does either way is so much in whole numbers.
const MOST: f32 = 0.6;
const GRAINS: f32 = 248.0;
/// How large the cells are that have a mote each, or none, and how far one's
/// light goes in it.
const CELL: f32 = 17.0;
const MOTE: f32 = 0.1;

/// A wall: where its shape is at the first point, and how much of that there
/// is between two points.
#[derive(Clone, Copy)]
struct Wall {
    from: V2,
    step: f32,
    /// The middle of the beds that can be seen of it.
    middle: f32,
}

/// Sand that runs down off the rim.
struct Sand {
    at: f32,
    sway: f32,
    seed: f32,
}

/// Light that comes down in a shaft: how far its middle is from the side at
/// the top, how it leans, how wide it is, and how strong.
struct Light {
    at: f32,
    lean: f32,
    wide: f32,
    much: f32,
}

/// Those motes in a row of cells that shine: where each is, across in cells
/// and down in its own, and how bright.
type Motes = Vec<(f32, f32, f32)>;

struct Frame {
    first: V2,
    step: f32,
    counts: Counts,
    walls: [Wall; 2],
    /// Where the edge of the near walls is at the first point.
    near: V2,
    lamps: Lamps,
    freed: Arc<Vec<i16>>,
    /// What is pale over the walls, what is dark, and the veil of a list.
    over: [[i16; 4]; 3],
    /// How much warmer the sky makes a place, by how far across it is.
    sky: Vec<i16>,
    lights: [Light; 3],
    sand: [Sand; 2],
    /// The color of a list's veil at each point of a row, from one on, and
    /// what it leaves of the rest at every fourth.
    veil: (Vec<i16>, usize, Vec<i16>),
    motes: Vec<Motes>,
    /// (These go first, as they hold on to the others.)
    slabs: Shared<Slab>,
    soft: Shared<Vec<i16>>,
    nodes: Shared<Nodes>,
    cuts: Shared<Vec<i16>>,
}

/// A color as light, in four numbers.
fn four(c: V3) -> [i16; 4] {
    let [r, g, b] = part14(c);
    [r, g, b, 0]
}

/// The colors of the stone by how warm the light on it is, from none to all.
fn colors(c: &[V3; 6]) -> Vec<[i16; 4]> {
    (0..WARM).map(|i| {
        let warm = (i as f32 + 0.5) / WARM as f32;
        let col = c[3].mix(c[2], smoothstep(0.02, 0.34, warm)).mix(c[1], smoothstep(0.3, 0.6, warm));
        four(col.mix(c[4], smoothstep(0.56, 0.82, warm)).mix(c[0], smoothstep(0.78, 1.0, warm)) * (BED * GRAIN))
    }).collect()
}

/// By where a place is in the beds, told from the middle of those that are
/// seen: how much lighter than usual it is, and how much there is of the dark
/// line between two.
fn bands(middle: f32) -> Vec<[i16; 2]> {
    let on = 65536.0 / BANDS as f32 / BEDS;
    let first = middle + (0.5 - BANDS as f32 / 2.0) * on;
    let noise = |size: f32, down: f32| {
        let mut out = vec![0; BANDS];
        noise_whole(v2(first * size, down), v2(on * size, 0.0), &mut out);
        out
    };
    let [wide, less, least, line] = [(0.42, 3.0), (1.3, 9.0), (4.4, 15.0), (0.3, 21.0)].map(|(size, down)| noise(size, down));
    let of = |v: i16| f32::from(v) / every::ALL_NOISE;
    (0..BANDS).map(|i| {
        let half = 0.5 * (first + i as f32 * on);
        let band = 0.5 * of(wide[i]) + 0.32 * of(less[i]) + 0.18 * of(least[i]);
        let thin = smoothstep(0.12, 0.0, (fract(half + 0.7 * of(line[i])) - 0.5).abs()) * step(0.4, hash1(floor(half) + 3.0));
        let dark = 0.42 * thin * (0.5 + 0.5 * band);
        [part(((0.78 + 0.44 * band) * (1.0 - dark) - 1.0) / MOST), part(dark / MOST)]
    }).collect()
}

pub fn prepare(s: &Stage) -> Prep {
    static COLORS: Once<[V3; 6], Vec<[i16; 4]>> = Once::new();
    static STRATA: [Once<f32, Vec<[i16; 2]>>; 2] = [Once::new(), Once::new()];
    static FREED: Once<f32, Vec<i16>> = Once::new();
    static LEFT: [Left<Vec<i16>>; 2] = [const { Left::new() }; 2];
    static NODES: Left<Nodes> = Left::new();
    let t = s.time;
    let corner = s.to_sonora(0.0, 0.0);
    let step = s.to_sonora(1.0, 0.0).x - corner.x;
    let first = corner + v2(0.5, 0.5) * step;
    let counts = Counts::of(s.screen.0.div_ceil(8) as usize);
    let far = (first + 0.45 * s.pan) * (1.0 / 178.0) + s.own(1.0) + v2(0.06 * t, 0.03 * (0.16 * t).sin());
    let near = (first + s.pan) * (1.0 / 330.0) + s.own(2.0) + v2(0.108 * t, 0.02 * (0.2 * t).sin());
    // The beds that a wall can show are about these, for all it moves.
    let middle = |down: f32| 8.5 * (1.25 * down + 0.18);
    let wall = |from: V2, on: f32, middle: f32| Wall { from, step: on * step, middle };
    let walls = [wall(far, 1.0 / 178.0, middle(s.own(1.0).y + 225.0 / 178.0)), wall(near * 1.25 + 5.0, 1.25 / 330.0, middle(1.25 * (s.own(2.0).y + 225.0 / 330.0) + 5.0))];
    let across = |j: usize| first.x + (4.0 * j as f32 - 8.0) * step;
    let sky = (0..counts.fours).map(|j| part(0.15 * (0.21 * t + 0.004 * across(j)).sin())).collect();
    let lights = [0.0, 1.0, 2.0].map(|k| Light {
        at: 430.0 + 270.0 * ((0.075 + 0.025 * k) * t + 2.1 * k).sin() + 0.2 * s.pan.x,
        lean: 0.28 + 0.12 * (0.1 * t + 2.1 * k).sin(),
        wide: 26.0 + 12.0 * k,
        much: (0.75 - 0.15 * k) * (0.6 + 0.4 * (0.33 * t + 2.4 * k).sin()),
    });
    let sand = [0.0, 1.0].map(|k| Sand { at: modf(620.0 * k + 190.0 - 10.7 * t, 1240.0) - 220.0, sway: 0.3 * t + 3.0 * k, seed: 9.0 * k });
    let much = |x: f32| 0.42 * smoothstep(340.0, 470.0, x) * (1.0 - s.page[0]);
    let n = whole(s.screen.0 as usize);
    let from = if s.page[0] < 1.0 { ((340.0 - first.x) / step).max(0.0) as usize } else { n };
    let mut veil = Vec::new();
    if from < n {
        let col = s.c[0].mix(s.c[4], 0.3) * 16384.0;
        veil.reserve(3 * n);
        for part in [col.x, col.y, col.z] {
            veil.extend((0..n).map(|i| (part * much(first.x + i as f32 * step)) as i16));
        }
    }
    let left = (0..counts.fours).map(|j| part(1.0 - much(across(j)))).collect();
    prepared(Frame {
        first, step, counts, walls, near, sky, lights, sand,
        lamps: Lamps {
            colors: COLORS.get(s.c, || colors(&s.c)),
            bands: [0, 1].map(|k| STRATA[k].get(walls[k].middle, || bands(walls[k].middle))),
            leans: walls.map(|wall| Leans::new(ACROSS / wall.step, LEAN / ACROSS)),
        },
        freed: FREED.get(s.look[0], || eights::freed(s)),
        over: [four(s.c[0]), four(s.c[5]), four(s.c[0].mix(s.c[4], 0.3))],
        veil: (veil, from, left),
        motes: motes(s, first, step),
        slabs: Shared::brief(),
        soft: Shared::new(&LEFT[0]),
        nodes: Shared::new(&NODES),
        cuts: Shared::new(&LEFT[1]),
    })
}

/// How far down the cells of the motes a place is, and how far across.
fn cells(p: V2, t: f32) -> V2 {
    (p + v2(9.0 * (t * 0.21 + p.y * 0.02).sin(), -t * 8.0)) * (1.0 / CELL)
}

/// The motes there may be in each row of cells, from the first on the screen
/// on.
fn motes(s: &Stage, first: V2, step: f32) -> Vec<Motes> {
    let t = s.time;
    let last = first + v2(s.screen.0 as f32, s.screen.1 as f32) * step;
    let (top, bottom) = (floor(cells(first, t).y), floor(cells(last, t).y));
    let (left, right) = (floor((first.x - 9.0) / CELL), floor((last.x + 9.0) / CELL));
    (0..=(bottom - top) as usize).map(|row| {
        (0..=(right - left) as usize).filter_map(|n| {
            let cell = v2(left + n as f32, top + row as f32);
            let k = hash22(cell);
            (k.x >= 0.55).then(|| {
                let at = hash22(cell + 5.0) * 0.6 + 0.2;
                (cell.x + at.x, at.y, 0.5 + 0.5 * (t * (0.6 + k.y) + 20.0 * k.y).sin())
            })
        }).collect()
    }).collect()
}

/// What is soft at a row: the walls at every eighth point, and at every fourth
/// the dust that the light is seen by.
fn soft(s: &Stage, frame: &Frame, n: usize, made: Option<Vec<i16>>) -> Vec<i16> {
    let Counts { fours, eighths } = frame.counts;
    let mut out = made.unwrap_or_default();
    out.resize(eights::SOFT * eighths + fours, 0);
    let off = v2(-16.0, 8.0 * n as f32 - 16.0);
    let t = s.time;
    let near = frame.near + off * (frame.step / 330.0);
    let walls = frame.walls.each_ref().map(|wall| Soft::new(wall.from + off * wall.step, 8.0 * wall.step, t, wall.middle));
    let (shapes, dust) = out.split_at_mut(eights::SOFT * eighths);
    eights::soft(&Edge::new(near, 8.0 * frame.step / 330.0), &walls, shapes);
    let p = frame.first + v2(-8.0, off.y) * frame.step;
    every::fbm(v2(p.x * 0.012 - t * 0.04, p.y * 0.009 + t * 0.06), v2(4.0 * frame.step * 0.012, 0.0), 3, dust);
    out
}

/// How much sand there is by how far from a fall's middle a place is, and how
/// much the light catches the edge of a near wall by how far past it one is.
static GONE_BY: LazyLock<Vec<i16>> = LazyLock::new(|| (0..GONE).map(|i| {
    let off = SPREAD * i as f32 / (GONE - 1) as f32;
    part(0.85 * (-2.0 * off * off).exp())
}).collect());
/// How much light a step of 255 is, in as many parts as `shown_table` has.
static LIGHT: LazyLock<Vec<f32>> = LazyLock::new(|| (0..256).map(|v| {
    let v = v as f32 / 255.0;
    SHOWN_STEPS as f32 * if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}).collect());
static GLOW: LazyLock<Vec<i16>> = LazyLock::new(|| (0..1024).map(|i| (8192.0 * (-((8 * i + 4 - 512) as f32) / (5.0 * eights::PAST)).exp()) as i16).collect());

/// The light that comes down in shafts at a row: how far the first point is
/// from the middle of each, how wide it is there, and how strong.
fn shafts(frame: &Frame, down: f32) -> [(f32, f32, f32); 3] {
    frame.lights.each_ref().map(|light| (frame.first.x + light.lean * down - light.at, light.wide + 0.08 * down, light.much * smoothstep(590.0, 150.0, down)))
}

/// What lies over the walls at a row so far down.
fn above(s: &Stage, frame: &Frame, down: f32) -> Above {
    let near = frame.near.y + (down - frame.first.y) / 330.0;
    let glows = 0.75 * (0.55 + 0.45 * (near * 3.0 + 0.27 * s.time).sin());
    Above::new(&frame.sky, &frame.veil.2, &GLOW, (part(0.06 * (0.47 * s.time - 0.007 * down).sin()), part(glows)), frame.over)
}

/// The nth row of nodes, which are four rows apart, the first of them four
/// before the screen's.
fn nodes(s: &Stage, frame: &Frame, n: usize, made: Option<Nodes>) -> Nodes {
    static WAY: Spare<Vec<i16>> = Spare::new();
    let Counts { fours, eighths } = frame.counts;
    // (The first soft row is sixteen before the screen's.)
    let on = frame.lamps.leans.map(|leans| leans.on());
    let rows = [0, on[0], on[1]].map(|on| 4 * n + 4 + on);
    let kept = rows.map(|y| [0, 1, 2, 3].map(|k| soft_row(s, frame, y / 8 + k)));
    let softs = [0, 1, 2].map(|i| (kept[i].each_ref().map(|row| &row[..]), (rows[i] % 8) as f32 / 8.0));
    let down = frame.first.y + (4.0 * n as f32 - 4.0) * frame.step;
    let mut nodes = Nodes::new(frame.counts, made);
    let dust = kept[0].each_ref().map(|row| &row[eights::SOFT * eighths..]);
    let of = shafts(frame, down).map(|(off, wide, much)| Shaft::new(off - 8.0 * frame.step, 4.0 * frame.step, wide, much, fours));
    eights::shafts(&of, &dust, softs[0].1, nodes.open());
    // How far past its edge a wall can still be seen from: the edge moves by
    // little more than one of Sonora's units for each.
    let room = 2.0 + 1.2 * (12.0 + on[1] as f32) * frame.step;
    WAY.with(|way| nodes.fill(s, &softs[0], [&softs[1], &softs[2]], &frame.lamps, &above(s, frame, down), room, way));
    nodes
}

/// The nth row of what is soft, which are eight rows apart, the first of them
/// sixteen before the screen's.
fn soft_row(s: &Stage, frame: &Frame, n: usize) -> Arc<Vec<i16>> {
    frame.soft.get(n, |made| soft(s, frame, n, made))
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let (y, n) = ((((row.y - frame.first.y) / row.step + 0.5).max(0.0)) as usize, row.rgba.len() / 4);
    let (t, down) = (s.time, row.y);
    let slab = frame.slabs.get(y / 4, |made| {
        let made = made.map(Slab::room).unwrap_or_default();
        let nodes = [0, 1, 2, 3].map(|k| frame.nodes.get(y / 4 + k, |made| nodes(s, frame, y / 4 + k, made)));
        let cut = [0, 1, 2].map(|k| frame.cuts.get(y / 4 + k, |made| eights::cut(&nodes[k], &nodes[k + 1], made)));
        Slab::new(nodes, cut, [0, 1, 2, 3, 4].map(|k| soft_row(s, frame, y / 8 + 1 + k)), n.div_ceil(8), made)
    });
    let above = above(s, frame, down);
    let within = |y: usize| (y % 8) as f32 / 8.0;
    let below = |wall: usize| {
        let under = y + frame.lamps.leans[wall].on();
        (under / 8 - y / 8, within(under))
    };
    let line = Line { slab: &slab, lamps: &frame.lamps, above: &above, down: y % 4, soft: within(y), below: [below(0), below(1)] };
    let grain = {
        static KEPT: every::Rows<(), Vec<i8>> = every::Rows::new();
        KEPT.get(s, row, (), || {
            let mut out = vec![0; whole(n)];
            noise_whole(v2(row.x, down) * 0.42, v2(row.step * 0.42, 0.0), &mut out);
            out.into_iter().map(|v| (GRAINS * (f32::from(v) / every::ALL_NOISE - 0.5)).round() as i8).collect()
        })
    };
    static ROOM: Spare<(Room, Vec<i16>)> = Spare::new();
    ROOM.with(|(room, fall)| {
        let eights_ = n.div_ceil(8);
        line.kinds(room);
        for sand in &frame.sand {
            let (at, wide) = (sand.at + 5.0 * (down * 0.013 + sand.sway).sin(), 7.0 + 0.022 * down);
            let part = eights_of(at - 1.7 * wide - row.x, at + 1.7 * wide - row.x, row.step, eights_);
            if part.is_empty() {
                continue;
            }
            fall.resize(4 * whole(n), 0);
            let off = row.x + (8 * part.start) as f32 * row.step - at;
            let noise = (v2(sand.seed, down * 0.022 - 3.0 * t), down * 0.07 - 7.0 * t);
            Fall::new(off, row.step, wide, noise, four(s.c[0] * GRAIN), four(s.c[4] * GRAIN)).draw(&GONE_BY, part.clone(), fall);
            room.kinds[part].iter_mut().for_each(|kind| *kind |= FALLS);
        }
        if fall.len() != 4 * whole(n) {
            fall.resize(4 * whole(n), 0);
        }
        line.draw(s, &Laid { grain: &grain, veil: (&frame.veil.0, frame.veil.1), fall, freed: &frame.freed }, room, row.rgba);
    });

    // The motes, each of which is a few points.
    let cell = cells(v2(0.0, down), t);
    let Some(motes) = frame.motes.get((floor(cell.y) - floor(cells(frame.first, t).y)) as usize) else { return };
    for &(x, v, much) in motes.iter().filter(|(_, v, _)| (fract(cell.y) - v).abs() < MOTE) {
        let at = (x - cell.x) * CELL - row.x;
        let light: f32 = shafts(frame, down).iter().map(|(off, wide, much)| much * smoothstep(*wide, 0.3 * wide, (at + off).abs())).sum();
        let (from, to) = ((at - MOTE * CELL) / row.step, (at + MOTE * CELL) / row.step);
        if light <= 0.0 || to < 0.0 {
            continue;
        }
        for i in from.max(0.0) as usize..(to as usize + 1).min(n) {
            let off = v2((i as f32 * row.step - at) / CELL, fract(cell.y) - v).length();
            let light = SHOWN_STEPS as f32 * light.min(1.0) * much * smoothstep(MOTE, 0.0, off);
            for (c, of) in [0.5, 0.45, 0.35].into_iter().enumerate() {
                let point = &mut row.rgba[4 * i + c];
                *point = shown_table()[((LIGHT[*point as usize] + of * light + 0.5) as usize).min(SHOWN_STEPS)];
            }
        }
    }
}

/// Those eights of a row's points that lie between two places.
fn eights_of(from: f32, to: f32, step: f32, eights: usize) -> Range<usize> {
    let eight = |at: f32| (at / (8.0 * step)).clamp(0.0, eights as f32);
    eight(from) as usize..eight(to).ceil() as usize
}
