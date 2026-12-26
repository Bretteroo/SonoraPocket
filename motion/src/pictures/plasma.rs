// SPDX-License-Identifier: AGPL-3.0-only

//! Plasma: a ball of gas with the cover in its middle, and nine threads of
//! light that leave it, wander, and fork.
//!
//! How far round from where it leaves a thread has gone depends only on how
//! far out it is, and so do its colors. So each thread and its forks are three
//! curves, worked out once a frame, the first time that a row comes to them.
//! Where a point lies, how far out and which way, is kept for as long as the
//! middle stays where it is. The light a thread gives a point then comes from
//! a table, by how far off it goes by at the same distance out, and each is
//! laid on only so far to either side as it can be seen
//! (../../lanes/plasma.c).

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

use crate::along::{far, round};
use crate::eights::plasma::*;
use crate::eights::{ALL_NOISE, Rows, fbm, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const THREADS: usize = 9;
/// How far to either side of where it leaves a thread can be, and how far off
/// one is no longer seen.
const ASIDE: f32 = 0.95;
const REACH: f32 = 230.0;
/// How far off its halo is no longer seen, and only its glow is.
const CLEAR: f32 = 40.0;
/// How many points of a row are looked at together for the threads near them.
const BLOCK: usize = 32;
/// How many rows apart those are where the clouds in the gas are worked out.
const APART: usize = 8;
/// So much of a round is one step of which way a place is.
const TURN: f32 = 32768.0 / PI;

fn part(v: f32) -> i16 {
    (v * 32767.0).round() as i16
}

/// What stays as it is while the middle is as large as it is and the colors
/// are the same.
struct Still {
    /// How far off the end of the screen is, in each 64th of a round and the
    /// next.
    ends: Vec<f32>,
    outward: Outward,
    colors: Vec<[i16; 12]>,
    falls: [Vec<i16>; 2],
}

/// `size` is how large the middle is, and `per` how many steps out make a unit.
fn still(stage: &Stage, middle: V2, size: f32, per: f32) -> Arc<Still> {
    static KEPT: Once<(V2, f32, f32, [V3; 6]), Still> = Once::new();
    KEPT.get((middle, size, per, stage.c), || {
        let c = &stage.c;
        let out: Vec<f32> = (0..STEPS).map(|i| max((i * STEP) as f32 / per, 1.0) / (0.8 * size)).collect();
        let u: Vec<f32> = out.iter().map(|out| out.ln()).collect();
        let begun = u.iter().map(|u| smoothstep(-0.2, 0.7, *u)).collect();
        let colors = (0..COLORS).map(|i| {
            let r = max((i as f32 * 64.0 + 32.0) / per, 1.0);
            let u = (r / (0.8 * size)).ln();
            let thick = 0.1 + 0.9 * (-0.8 * max(u, 0.0)).exp();
            let hue = c[2].mix(c[3], smoothstep(0.5, 1.7, u));
            let gas = c[0] + c[1] * (0.7 * (-r / (2.4 * size)).exp());
            let core = c[4].mix(hue, smoothstep(0.2, 1.9, u)) * thick * 0.3;
            let hue = hue * thick;
            let gas = [gas.x, gas.y, gas.z].map(|v| (v * 16384.0).round() as i16);
            let [a, b, c, d, e, f] = [hue.x, hue.y, hue.z, core.x, core.y, core.z].map(part);
            [gas[0], gas[1], gas[2], a, b, c, d, e, f, 0, 0, 0]
        }).collect();
        // (What is about a thread is told four times over, for its brightness is
        // told by quarters; and it ends where it is no longer looked for.) How far
        // off a point is comes in units of twice a step round times a
        // step out.
        let off = |i: f32| i * 32768.0 / (2.0 * TURN * per);
        let about = (0..ABOUT).map(|i| {
            let far = off(i as f32 * 8.0 + 3.5);
            let about = |far: f32| 0.085 / (1.0 + far * far / 90.0).powi(2) + 0.03 * (-far / 40.0).exp();
            if far > REACH { 0 } else { part(4.0 * (about(far) - about(REACH) * smoothstep(CLEAR, REACH, far))) }
        }).collect();
        let core = (0..CORE).map(|i| ((-off(i as f32) * off(i as f32) / 2.6).exp() * 4096.0).round() as i16).collect();
        // (The farthest there is within a 64th of a round is at one end of it, or
        // in a corner between.)
        let (first, last) = (stage.to_sonora(0.0, 0.0) - middle, stage.to_sonora(stage.screen.0 as f32 + 9.0, stage.screen.1 as f32) - middle);
        let corners = [v2(first.x, first.y), v2(last.x, first.y), v2(first.x, last.y), v2(last.x, last.y)];
        let ends = (0..64).map(|i| {
            let way = |i: i32| ((i * 1024) as i16 as f32 / TURN).sin_cos();
            let end = |(y, x): (f32, f32)| min(if x > 0.0 { last.x / x } else { first.x / min(x, -1e-6) }, if y > 0.0 { last.y / y } else { first.y / min(y, -1e-6) });
            let in_corner = corners.iter().filter(|corner| ((corner.y.atan2(corner.x) * TURN) as i32 as i16).wrapping_sub((i * 1024) as i16) as u16 <= 1024).fold(0.0, |far, corner| max(far, corner.length()));
            max(max(end(way(i)), end(way(i + 1))), in_corner)
        }).collect();
        Still { ends, outward: Outward { out, u, begun }, colors, falls: [about, core] }
    })
}

struct Frame {
    still: Arc<Still>,
    middle: V2,
    size: f32,
    per: f32,
    /// How many steps out a block of points can be across.
    block: usize,
    /// Each thread, with how far out it is forked and the ways it has gone.
    threads: [(Thread, f32, OnceLock<Ways>); THREADS],
    /// Of the clouds in the gas, one row for every eight.
    clouds: Vec<Vec<i16>>,
    /// The glow about the ball, by which way it is.
    round: Vec<i16>,
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let on = stage.art[3];
    let middle = v2(mix(stage.ring[0], stage.art[0], on), mix(stage.ring[1], stage.art[1], on));
    let size = mix(stage.ring[2], stage.art[2], on);
    let (first, last) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    // (Eight more points of a row are looked at than there are.)
    let pixel = stage.to_sonora(1.0, 0.0).x - first.x;
    let more = 9.0 * pixel;
    let far = v2(max((first.x - middle.x).abs(), (last.x + more - middle.x).abs()), max((first.y - middle.y).abs(), (last.y - middle.y).abs())).length();
    let per = FARTHEST / far;
    let threads = std::array::from_fn(|i| {
        let k = i as f32;
        let to = TAU * (k + 0.75 * noise(v2(t * 0.07 + 5.0 * k, 2.0 + k))) / THREADS as f32 + 0.05 * t;
        let fork = 0.35 + 0.5 * hash1(k + 3.0);
        let thread = Thread { to: (to * TURN).round() as i64 as i16, fork: min(0.8 * size * fork.exp() * per, 32767.0).round() as i16, bright: 0.45 + 0.55 * noise(v2(t * 1.6, 9.0 * k)) };
        (thread, fork, OnceLock::new())
    });
    let down = stage.to_sonora(0.0, APART as f32).y;
    let across = whole((stage.screen.0 as usize).div_ceil(8) + 2);
    let clouds = (0..stage.screen.1 as usize / APART + 2).map(|n| {
        let mut row = vec![0; across];
        fbm(v2(first.x, first.y + n as f32 * down) * 0.006 + v2(t * 0.05, -t * 0.03), v2(8.0 * pixel * 0.006, 0.0), 3, &mut row);
        row
    }).collect();
    let round = (0..ROUND).map(|i| part(0.11 * (1.0 + stage.mv[3]) * (0.8 + 0.2 * noise(v2(((i as f32 + 0.5) / ROUND as f32 * TAU - PI) * 6.0, t * 2.0))))).collect();
    prepared(Frame { still: still(stage, middle, size, per), middle, size, per, block: (BLOCK as f32 * pixel * per) as usize + 1, threads, clouds, round })
}

/// How a thread wanders, from one place in noise on to another: `u` and `out`
/// are the least and the most of what those go by.
fn walk(k: f32, t: f32, u: [f32; 2], out: [f32; 2]) -> Walk {
    let sizes = [(1.7, t * 0.35, k * 7.3), (5.2, t * 0.8, k * 3.1 + t * 0.21), (15.0, t * 1.7, k * 5.7 - t * 0.5), (11.0, t * 2.1, k * 2.3 + t * 0.7)];
    let at = |n: usize| {
        let (often, on, y) = sizes[n];
        let [low, high] = if n < 3 { u } else { out };
        // (One before the first that is asked for, since after some hours these
        // are rounded to a few thousandths.)
        let first = floor(low * often - on) - 1.0;
        ((0..(high * often - on - first) as usize + 3).map(|i| noise(v2(first + i as f32, y))).collect(), on + first)
    };
    let all: [(Vec<f32>, f32); 4] = std::array::from_fn(at);
    Walk { from: [0, 1, 2, 3].map(|n| all[n].1), lines: all.map(|(line, _)| line) }
}

fn gone(stage: &Stage, f: &Frame, k: f32, thread: &Thread, fork: f32) -> Ways {
    let outward = &f.still.outward;
    let from = outward.begun.iter().position(|begun| *begun > 0.0).unwrap_or(STEPS - 4) / 4 * 4;
    // No farther than there is any of the screen that way.
    let farthest = f.still.ends.iter().enumerate().filter(|(i, _)| i32::from(((i * 1024) as i32 as i16).wrapping_sub(thread.to)).abs() <= (ASIDE * TURN) as i32 + 1024).fold(0.0, |far, (_, end)| max(far, *end));
    let to = ((farthest * f.per) as usize / STEP + 2).clamp(from + 4, STEPS);
    let ends = |v: &[f32]| [v[from], v[to.div_ceil(4) * 4 - 1]];
    let (u, out) = (ends(&outward.u), ends(&outward.out));
    let t = stage.time;
    ways(outward, from..to, f.block, fork, 0.8 * f.size / 40.0, &[walk(k, t, u, out), walk(k + 11.0, t * 1.15, u, out), walk(k + 29.0, t * 1.15, u, out)])
}

/// Where a row's points are, and its blocks.
struct Lies {
    place: Place,
    blocks: Vec<Block>,
}

/// Some points of a row: which way the middle of them is and how far to either
/// side of that they go, how far a thread is to be seen there, and how far its
/// halo, all in steps round; and how far out the nearest is.
struct Block {
    way: i16,
    half: i32,
    reach: i32,
    clear: i32,
    nearest: usize,
}

impl Block {
    /// Whether this thread may be there at all.
    fn beside(&self, thread: &Thread) -> bool {
        i32::from(self.way.wrapping_sub(thread.to)).abs() <= self.half + (ASIDE * TURN) as i32
    }

    /// How it is seen from there, by the way it has gone.
    fn sees(&self, thread: &Thread, ways: &Ways) -> Option<From> {
        if !self.beside(thread) {
            return None;
        }
        let off = i32::from(self.way.wrapping_sub(thread.to));
        let [low, high] = ways.sides[self.nearest / STRETCH].map(i32::from);
        let (over, under) = (off - self.half - high, low - off - self.half);
        if over > self.reach || under > self.reach {
            None
        } else if over.max(under) < self.clear || self.nearest < thread.fork as usize {
            Some(From::Near)
        } else {
            Some(if over > under { From::Over } else { From::Under })
        }
    }
}

fn lies(stage: &Stage, f: &Frame, row: &Row) -> Lies {
    let many = whole(row.rgba.len() / 4) + 8;
    let (from, apart) = (v2(row.x, row.y) - f.middle, v2(row.step, 0.0));
    let (mut r, mut a) = (vec![0.0; many], vec![0.0; many]);
    far(from, apart, &mut r);
    round(from, apart, &mut a);
    // (On a page with no cover it is a small bright ball.)
    let on = stage.art[3];
    let ball = mix(9.0, 1.15 * f.size, max(stage.ring[3], on));
    let near: Vec<i16> = (0..many).map(|i| {
        let edge = max(mix(r[i] - ball, stage.edge_of(v2(row.x + i as f32 * row.step, row.y), stage.art, 0.0), on), 0.0);
        if edge > 140.0 { 0 } else { part((-edge / 16.0).exp()) }
    }).collect();
    let first = near.iter().position(|near| *near > 0).unwrap_or(0);
    let last = near.iter().rposition(|near| *near > 0).map_or(0, |last| last + 1);
    let blocks = (0..many - 8).step_by(BLOCK).map(|i| {
        let last = (i + BLOCK).min(many - 1);
        let nearest = max(if from.x + i as f32 * row.step < 0.0 && from.x + last as f32 * row.step > 0.0 { from.y.abs() } else { min(r[i], r[last]) }, 1.0);
        Block { way: ((a[i] + a[last]) / 2.0 * TURN) as i32 as i16, half: ((a[i] - a[last]).abs() / 2.0 * TURN) as i32 + 2, reach: (min(REACH / nearest, PI) * TURN) as i32, clear: (min(CLEAR / nearest, PI) * TURN) as i32, nearest: min(nearest * f.per, FARTHEST) as usize }
    }).collect();
    Lies {
        place: Place { far: r.iter().map(|r| min(max(*r, 1.0) * f.per, FARTHEST).round() as i16).collect(), way: a.iter().map(|a| (a * TURN).round() as i32 as i16).collect(), near, near_in: first / 8 * 8..last },
        blocks,
    }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static LIES: Rows<(V2, f32, f32, [f32; 4], f32), Lies> = Rows::new();
    let f = stage.prepared::<Frame>();
    let lies = LIES.get(stage, row, (f.middle, f.size, f.per, stage.art, stage.ring[3]), || lies(stage, f, row));
    let place = &lies.place;
    let many = whole(row.rgba.len() / 4);
    let (mut glow, mut heart) = (vec![0; many], vec![0; many]);
    for (k, (one, fork, gone_)) in f.threads.iter().enumerate() {
        if !lies.blocks.iter().any(|block| block.beside(one)) {
            continue;
        }
        let ways = gone_.get_or_init(|| gone(stage, f, k as f32, one, *fork));
        let seen: Vec<Option<From>> = lies.blocks.iter().map(|block| block.sees(one, ways)).collect();
        let mut at = 0;
        for run in seen.chunk_by(|a, b| a == b) {
            let of = BLOCK * at..(BLOCK * (at + run.len())).min(many);
            at += run.len();
            if let Some(seen) = run[0] {
                thread(one, ways, seen, &f.still.falls, [&place.far[of.clone()], &place.way[of.clone()]], &mut glow[of.clone()], &mut heart[of]);
            }
        }
    }
    let c = &stage.c;
    let light = |c: V3, much: f32| [c.x, c.y, c.z].map(|v| (v * much * 16384.0).round() as i16);
    let gas = Gas { colors: &f.still.colors, round: &f.round, clouds: light(c[1], 0.1 * 32768.0 / ALL_NOISE), ball: light(c[2].mix(c[4], 0.25), 1.0) };
    let n = (row.y / stage.to_sonora(0.0, 1.0).y) as usize;
    crate::eights::plasma::row(stage, &gas, place, [&f.clouds[n / APART], &f.clouds[n / APART + 1]], (n % APART) as f32 / APART as f32, [&glow, &heart], row.rgba);
}
