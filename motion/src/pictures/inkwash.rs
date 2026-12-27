// SPDX-License-Identifier: AGPL-3.0-only

//! Ink Wash: hills on a river, painted with a brush in four ranks with mist
//! between them, under a small red sun; a man in a boat, geese now and then,
//! and bamboo close to. Every nine seconds some one thing goes, as if the
//! water found it, and is painted again.
//!
//! Only a little of it is new in a frame. The paper stays as it is, and is
//! kept as it looks with nothing on it. The hills and the mist do nothing
//! but slide, so a stretch of each is laid out ahead: how high the hills
//! stand, and the mist at places a few points apart. A hill hides what is
//! behind it, so the nearest rank is painted first and then only what is
//! still to be seen of the others; that is done in C, eight points at a time
//! (../../lanes/inkwash.c). The river is so smooth along a row that it is
//! worked out at every eighth point. The rest are things, each painted where
//! it is.

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::along::Fields;
use crate::eights::inkwash::*;
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::Strip;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Of ink, and of what part of one there is, as whole numbers.
fn part(v: f32) -> i16 {
    (v * 32767.0) as i16
}
/// The same for more than there is room for so: 8192ths.
fn eighths(v: f32) -> i16 {
    (v * 8192.0) as i16
}
/// A place in noise, in 256ths of the way from one corner of its grid to the
/// next, which come round.
fn place(v: f32) -> i16 {
    floor(v * 256.0) as i32 as i16
}

/// How far the hills slide in a second, the nearest the most.
const SLIDE: f32 = 6.0;

/// How far along a thing is that is begun at `a` and done at `b`.
fn done(now: f32, a: f32, b: f32) -> f32 {
    clamp((now - a) / (b - a), 0.0, 1.0)
}

/// Whose turn it is to be painted again.
#[derive(Clone, Copy, PartialEq)]
enum Whose {
    Nothing,
    /// Which rank of hills, and which hill of it.
    Hill(usize, f32),
    Sun,
    River,
    Boat,
    Cane,
    Seal,
}

struct Turn {
    whose: Whose,
    n: f32,
    /// How far it has gone, while it goes, and how long ago the brush came
    /// back to it: long ago, for everything whose turn it is not.
    going: Option<f32>,
    now: f32,
}

impl Turn {
    fn of(stage: &Stage) -> Turn {
        const TURN: f32 = 9.0;
        let t = stage.time;
        let n = floor((t - 64.0) / TURN);
        let s = t - 64.0 - n * TURN;
        let whose = match if n < 0.0 { 9.0 } else { hash1(n * 1.37 + 5.0) } {
            // One of those standing in view as its turn comes.
            w if w < 0.44 => {
                let rank = floor(hash1(n + 11.3) * 3.999);
                let mut hill = floor((hash1(n + 23.7) * 800.0 + SLIDE * (64.0 + n * TURN) * (0.4 + 0.3 * rank)) / (74.0 + 22.0 * rank));
                for _ in 0..3 {
                    if numbers(stage, rank, hill).x < 0.22 {
                        hill += 1.0;
                    }
                }
                Whose::Hill(rank as usize, hill)
            }
            w if w < 0.53 => Whose::Sun,
            w if w < 0.62 => Whose::River,
            w if w < 0.74 => Whose::Boat,
            w if w < 0.93 => Whose::Cane,
            w if w <= 1.0 => Whose::Seal,
            _ => Whose::Nothing,
        };
        Turn { whose, n, going: (s < 3.2).then(|| min(s / 2.6, 1.0)), now: if s < 3.2 { 99.0 } else { s - 3.2 } }
    }

    /// How long ago this was painted.
    fn since(&self, whose: Whose) -> f32 {
        if self.whose == whose { self.now } else { 99.0 }
    }

    /// How much is left of it at `many` places of a row, if it is going.
    fn left(&self, whose: Whose, fields: &Fields, y: f32, x: f32, step: f32, many: usize) -> Option<Vec<f32>> {
        let going = self.going.filter(|_| self.whose == whose)?;
        let (mut first, mut second) = (vec![0.0; many], vec![0.0; many]);
        fields.noise(v2(x, y) * 0.015 + self.n, v2(step * 0.015, 0.0), &mut first);
        fields.noise(v2(x, y) * 0.05 + 7.0, v2(step * 0.05, 0.0), &mut second);
        first.iter_mut().zip(&second).for_each(|(a, b)| *a = 1.0 - smoothstep(0.0, 0.3, going * 1.4 - 0.7 * *a - 0.3 * b));
        Some(first)
    }
}

/// The numbers a hill has of its own.
fn numbers(stage: &Stage, rank: f32, hill: f32) -> V2 {
    hash22(v2(hill, 3.0 + 7.0 * rank + floor(stage.seed)))
}

/// How high a hill stands at a place across, and how far round it that is,
/// from about -1.7 to 1.7. They are like those on the river there: thumbs,
/// and knuckles, and now and then a tooth.
fn hill(stage: &Stage, rank: f32, c: f32, x: f32) -> (f32, f32) {
    let h = numbers(stage, rank, c);
    if h.x < 0.22 {
        return (0.0, 0.0);
    }
    let w = 74.0 + 22.0 * rank;
    let side = (x - (c + 0.2 + 0.6 * h.y) * w) / (w * (0.26 + 0.34 * h.x));
    ((70.0 + 112.0 * h.y * h.x + 26.0 * rank) * (-side.abs().fpowf(2.6)).fexp(), side)
}

/// How many places a skyline is laid out at to one of Sonora's.
const FINE: f32 = 2.0;

/// A stretch of a rank's skyline: how high it is, how far round to the shaded
/// side of a hill, and how rough the brush makes it.
struct Skyline {
    told: (f32, f32),
    from: f32,
    to: f32,
    high: Vec<f32>,
    shade: Vec<f32>,
    rough: Vec<f32>,
}

impl Skyline {
    /// Of a rank without the hill `mine`.
    fn new(stage: &Stage, rank: f32, mine: f32, from: f32, to: f32) -> Skyline {
        let many = ((to - from) * FINE) as usize + 2;
        let fields = Fields::new(stage);
        let (mut rough, mut finer) = (vec![0.0; many], vec![0.0; many]);
        fields.noise(v2(from * 0.06, rank), v2(0.06 / FINE, 0.0), &mut rough);
        fields.noise(v2(from * 0.21, 3.0 + rank), v2(0.21 / FINE, 0.0), &mut finer);
        rough.iter_mut().zip(&finer).for_each(|(a, b)| *a = 5.0 * *a + 2.6 * b - 4.0);
        let (mut high, mut shade) = (Vec::with_capacity(many), Vec::with_capacity(many));
        for (n, rough) in rough.iter().enumerate() {
            let x = from + n as f32 / FINE;
            let c = floor(x / (74.0 + 22.0 * rank));
            let (mut tall, mut side) = (0.0, 0.0);
            for c in [c - 1.0, c, c + 1.0] {
                if (c - mine).abs() > 0.5 {
                    let (h, s) = hill(stage, rank, c, x);
                    if h > tall {
                        (tall, side) = (h, s);
                    }
                }
            }
            high.push(tall + rough);
            shade.push(smoothstep(-0.7, 0.5, side));
        }
        Skyline { told: (floor(stage.seed), mine), from, to, high, shade, rough }
    }

    /// What of a list of its is at a place.
    #[inline(always)]
    fn at(&self, all: &[f32], x: f32) -> f32 {
        let v = (x - self.from) * FINE;
        let n = v as usize;
        mix(all[n], all[n + 1], v - n as f32)
    }
}

/// How far apart the mist is laid out, across and down, in its own terms.
const MIST: V2 = v2(8.0 * 0.0056, 4.0 * 0.015);
const MIST_DOWN: usize = 84;

/// A stretch of a rank's mist: at which of those places it begins, and how
/// many there are across.
struct Mist {
    from: (i32, i32),
    across: usize,
    all: Vec<i16>,
}

impl Mist {
    fn new(stage: &Stage, from: (i32, i32), across: usize) -> Mist {
        let fields = Fields::new(stage);
        let mut row = vec![0.0; across];
        let mut all = Vec::with_capacity(across * MIST_DOWN);
        for n in 0..MIST_DOWN as i32 {
            fields.fbm3(v2(from.0 as f32, (from.1 + n) as f32) * MIST, v2(MIST.x, 0.0), &mut row);
            all.extend(row.iter().map(|v| part(*v)));
        }
        Mist { from, across, all }
    }
}

/// A rank of hills, for a frame.
struct Rank {
    /// How far it has slid.
    slid: V2,
    highest: f32,
    columns: Vec<i16>,
    tops: Vec<i16>,
    own: Option<(Vec<i16>, usize, usize)>,
    mist: Arc<Mist>,
}

/// A leaf of the bamboo: where it begins, which way it lies, how long it is,
/// the rows it is in, and how dark.
struct Leaf {
    from: V2,
    way: V2,
    long: f32,
    rows: (f32, f32),
    dark: f32,
    grain: f32,
}

/// One of its stalks, and whether it is the one that is painted again.
struct Cane {
    k: f32,
    grown: f32,
    its: bool,
    leaves: Vec<Leaf>,
}

struct Frame {
    turn: Turn,
    wind: f32,
    canes: [Cane; 3],
    geese: Vec<(V2, f32)>,
    /// What goes by how far across a pixel is, worked out by the first row.
    across: OnceLock<Across>,
}

/// The hills, and how much of the picture is as pale as the paper where the
/// list is not under a lens.
struct Across {
    ranks: [Rank; 4],
    pale: Option<Vec<i16>>,
}

/// What there is of a wash, of strokes, and of mist so far down a hill of
/// each rank; of a tree and of a line so far off; and how wide a leaf is so
/// far along it.
struct Shapes {
    falls: [Vec<i16>; 4],
    trees: Vec<i16>,
    lines: Vec<i16>,
    leaf: Vec<f32>,
}

fn shapes() -> &'static Shapes {
    static SHAPES: OnceLock<Shapes> = OnceLock::new();
    SHAPES.get_or_init(|| Shapes {
        falls: [0.0, 1.0, 2.0, 3.0].map(|f| {
            (0..1026).map(|n| n as f32 * 0.5).flat_map(|down| [eighths((-down / (34.0 + 12.0 * f)).exp() * (0.5 + 0.16 * f)), eighths((-down / (62.0 + 12.0 * f)).exp() * (0.3 + 0.17 * f)), part(0.75 * smoothstep(0.0, 70.0, down)), 0]).collect()
        }),
        trees: (0..434).map(|n| part(smoothstep(2.6, 1.0, ((n * 4 + 2) as f32 / 256.0).sqrt()))).collect(),
        lines: (0..128).map(|n| part((-(n as f32 + 0.5) / 12.0).exp())).collect(),
        leaf: (0..=257).map(|n| (PI * (n as f32 / 256.0).min(1.0).powf(0.62)).sin()).collect(),
    })
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let turn = Turn::of(stage);
    let wind = 0.85 * (t * 0.8).fsin() + 0.5 * (t * 1.7 + 1.0).fsin() + 0.8 * stage.mv[2];
    let its = floor(hash1(turn.n + 31.0) * 2.999);
    // (Where the paper begins: a leaf that ends before that is not seen.)
    let from = stage.to_sonora(0.0, 0.0) + 0.5 * stage.pan;
    let to = stage.to_sonora(0.0, stage.screen.1 as f32).y + 0.5 * stage.pan.y;
    let canes = [0.0, 1.0, 2.0].map(|k| {
        let its = turn.whose == Whose::Cane && its == k;
        let since = if its { turn.now } else { 99.0 };
        let len = 84.0 - 13.0 * k;
        let mut leaves = Vec::new();
        // At every other joint a spray of them, hanging the way the wind lets
        // them.
        for n in floor((from.y + 31.0 * k) / len) as i32..=floor((to + 31.0 * k) / len) as i32 + 1 {
            if (n + k as i32).rem_euclid(2) == 1 {
                continue;
            }
            let n = n as f32;
            let jy = n * len - 31.0 * k;
            let h = clamp((460.0 - jy) / 460.0, 0.0, 1.2);
            let joint = v2(stalk(k, h, wind), jy);
            for f in [0.0, 1.0, 2.0, 3.0, 4.0] {
                let a = 0.5 + 0.5 * f + 0.4 * (n * 3.0 + f * 1.7).sin() + 0.17 * wind * (1.0 + 0.2 * f) + if f > 2.5 { 2.1 } else { 0.0 };
                let pull = done(since, 2.0 + 1.9 * h + 0.18 * f, 2.35 + 1.9 * h + 0.18 * f);
                // Those that hang are shorter.
                let long = (50.0 + 12.0 * (f * 2.3 + n).sin()) * (1.0 - 0.42 * a.sin().abs()) * pull.sqrt();
                let leaf = Leaf {
                    from: joint + v2(6.0 * a.cos(), 3.0),
                    way: v2((1.5708 - a).sin(), (1.5708 - a).cos()),
                    long,
                    rows: (jy - 0.5 * len, jy + 0.5 * len),
                    dark: 0.92 - 0.2 * k,
                    grain: f,
                };
                if pull > 0.0 && leaf.from.x + max(leaf.way.x * long, 0.0) + 9.0 > from.x {
                    leaves.push(leaf);
                }
            }
        }
        Cane { k, grown: 1.3 * done(since, 0.0, 2.7), its, leaves }
    });
    // Geese, in a line, not a straight one, about once a minute.
    let geese = (0..7).map(|k| k as f32).map(|k| (v2(850.0 - 54.0 * modf(t + 14.0, 37.0) + 21.0 * (k - 2.0).abs() + 3.0 * (k * 3.0).sin(), 66.0 + 10.0 * k + 4.0 * (t * 0.5 + 0.6 * k).sin()), (t * 4.0 - 0.8 * k).sin())).collect();
    prepared(Frame { turn, wind, canes, geese, across: OnceLock::new() })
}

/// How far across a stalk of the bamboo is, so far up.
fn stalk(k: f32, h: f32, wind: f32) -> f32 {
    22.0 + 47.0 * k + (34.0 * (0.2 + 0.4 * k) + 13.0 * wind) * h * h
}

/// The hills as they stand in this frame, at so many pixels across from `x`
/// on.
fn ranks(stage: &Stage, turn: &Turn, x: f32, step: f32, many: usize) -> [Rank; 4] {
    static SKYLINES: [Mutex<Option<Arc<Skyline>>>; 4] = [const { Mutex::new(None) }; 4];
    static MISTS: [Mutex<Option<Arc<Mist>>>; 4] = [const { Mutex::new(None) }; 4];
    let t = stage.time;
    let fields = Fields::new(stage);
    std::array::from_fn(|n| {
        let f = n as f32;
        let slid = stage.pan * (0.05 + 0.06 * f) + v2(SLIDE * t * (0.4 + 0.3 * f), 0.0);
        let first = x + slid.x;
        let last = first + many as f32 * step;
        let mine = match turn.whose {
            Whose::Hill(rank, hill) if rank == n => hill,
            _ => -999.0,
        };
        let skyline = {
            let mut kept = SKYLINES[n].lock().unwrap_or_else(PoisonError::into_inner);
            match kept.as_ref() {
                Some(kept) if kept.told == (floor(stage.seed), mine) && kept.from <= first - 1.0 && kept.to >= last + 3.0 => kept.clone(),
                _ => {
                    // (It slides one way, and a little to either side as pages
                    // are gone into.)
                    let new = Arc::new(Skyline::new(stage, f, mine, floor(first) - 24.0, last + 144.0));
                    if kept.replace(new.clone()).is_none() {
                        keeping(&SKYLINES[n]);
                    }
                    new
                }
            }
        };
        // The mist, which slides the other way over the hills, and up.
        let seen = v2(first * 0.0056 - 0.11 * t + 3.0 * f, (236.0 + 37.0 * f - 290.0) * 0.015 + 0.03 * t + 3.0 * f) / MIST;
        let across = whole((many as f32 * step * 0.0056 / MIST.x) as usize + 26);
        let mist = {
            let mut kept = MISTS[n].lock().unwrap_or_else(PoisonError::into_inner);
            let has = |m: &Mist| m.across == across && (1..24).contains(&(floor(seen.x) as i32 - m.from.0)) && (0..8).contains(&(floor(seen.y) as i32 - m.from.1));
            match kept.as_ref() {
                Some(kept) if has(kept) => kept.clone(),
                _ => {
                    let new = Arc::new(Mist::new(stage, (floor(seen.x) as i32 - 20, floor(seen.y) as i32 - 1), across));
                    if kept.replace(new.clone()).is_none() {
                        keeping(&MISTS[n]);
                    }
                    new
                }
            }
        };
        let mut columns = vec![0; COLUMNS * many];
        let mut tops = vec![i16::MIN; many / 8];
        let mut highest = -9.0;
        let line = |scale: f32, y: f32| {
            let mut v = vec![0.0; many];
            fields.noise(v2(first * scale, y), v2(step * scale, 0.0), &mut v);
            v
        };
        let (ran, edge, trees) = (line(0.16, f + 3.0), line(0.07, f + 5.0), line(0.04, 9.0 + f));
        let mut tree = (f32::MIN, 0);
        // The paper's grain pushes the brush aside by up to 1.6: this is how
        // high it is half that far on, and what more or less it can be.
        let bent = |low: f32, middle: f32, high: f32| [middle, (high - low) * 0.5, (high + low) * 0.5 - middle].map(|v| (v * 64.0) as i16);
        for i in 0..many {
            let x = first + i as f32 * step;
            let [low, middle, high] = [0.0, 0.8, 1.6].map(|on| skyline.at(&skyline.high, x + on));
            let cell = floor(x / 6.4);
            if cell != tree.0 {
                tree = (cell, ((1.0 + 3.0 * hash1(cell + 9.0 * f)) * 64.0) as i16);
            }
            let off = x - (cell + 0.5) * 6.4;
            let high_ = bent(low, middle, high);
            let of = [high_[0], high_[1], high_[2], part(skyline.at(&skyline.shade, x + 0.8)), ((150.0 + 7.0 * ran[i]) * 64.0) as i16, eighths((0.16 + 0.1 * f) * (0.4 + 0.9 * edge[i])), if trees[i] >= 0.45 { (off * off * 256.0) as i16 } else { 20_000 }, tree.1, place(x * 0.13), place(x * 0.24), place(x * 0.62)];
            of.iter().enumerate().for_each(|(k, v)| columns[k * many + i] = *v);
            let top = max(max(low, middle), high);
            highest = max(highest, top);
            tops[i / 8] = tops[i / 8].max(((top + 1.7) * 64.0) as i16);
        }
        let own = (mine > -900.0).then(|| {
            let mut own = vec![0; OWN * many];
            let (mut from, mut to) = (many, 0);
            for i in 0..many {
                let x = first + i as f32 * step;
                let at = [0.0, 0.8, 1.6].map(|on| (x + on, hill(stage, f, mine, x + on)));
                let side = at[1].1.1;
                if at[1].1.0 <= 0.0 || side.abs() > 2.3 {
                    continue;
                }
                let [low, middle, high] = at.map(|(x, (h, _))| h + skyline.at(&skyline.rough, x));
                let since = turn.now - 1.3 * (side + 1.7) / 3.4;
                let age = max(since, 0.0);
                // Ink comes down off the stroke, quick and then slow; it is
                // dark while it is wet, and dries paler.
                let fresh = (-age * 0.7).fexp() * smoothstep(5.0, 3.0, age);
                let high_ = bent(low, middle, high);
                let px = x - slid.x;
                let of = [high_[0], high_[1], high_[2], part(smoothstep(-0.7, 0.5, side)), ((150.0 * (1.0 - (-age * 0.85).fexp()) + 7.0 * ran[i]) * 64.0) as i16, eighths((0.16 + 0.1 * f) * (0.4 + 0.9 * edge[i]) * (1.0 + 1.6 * fresh)), part(smoothstep(0.0, 0.08, since)), part(0.8 * fresh), part(done(age, 0.8, 2.2)), part(done(age, 1.4, 2.4)), eighths(0.3 * fresh), place(px * 0.015 + turn.n), place(px * 0.05 + 7.0)];
                of.iter().enumerate().for_each(|(k, v)| own[k * many + i] = *v);
                highest = max(highest, max(max(low, middle), high));
                tops[i / 8] = tops[i / 8].max(((max(max(low, middle), high) + 1.7) * 64.0) as i16);
                (from, to) = (from.min(i), to.max(i + 1));
            }
            (own, from / 8 * 8, whole(to))
        });
        Rank { slid, highest, columns, tops, own, mist }
    })
}

/// What stays as it is at each point of the paper: how much there is of its
/// other shade and how much fiber, one after the other, and how wet it takes
/// the ink.
struct Paper {
    fibers: Vec<u8>,
    wet: Vec<u8>,
}

fn paper(stage: &Stage, row: &Row, many: usize) -> Paper {
    let fields = Fields::new(stage);
    let p = v2(row.x, row.y);
    let line = |of: &dyn Fn(&Fields, &mut [f32])| {
        let mut v = vec![0.0; many];
        of(&fields, &mut v);
        v
    };
    // Long fibers in it, and a tide-mark or two.
    let fiber = |a: f32, scale: V2| {
        let (from, apart) = (turn(p, a) * scale, turn(v2(row.step, 0.0), a) * scale);
        line(&|fields, v| fields.noise(from, apart, v))
    };
    let (one, other) = (fiber(0.4, v2(0.03, 0.9)), fiber(-0.9, v2(0.04, 1.1)));
    let marks = line(&|fields, v| fields.fbm3(p * 0.006 + 2.0, v2(row.step * 0.006, 0.0), v));
    let (damp, damper) = (line(&|fields, v| fields.noise(p * 0.05, v2(row.step * 0.05, 0.0), v)), line(&|fields, v| fields.noise(p * 0.21 + 3.0, v2(row.step * 0.21, 0.0), v)));
    let byte = |v: f32| (v * 255.0 + 0.5) as u8;
    let mut fibers = vec![0; 2 * many];
    for i in 0..many {
        let fiber = 0.5 * (one[i] + other[i]);
        fibers[i] = byte(0.16 + 0.42 * fiber * fiber + 0.2 * smoothstep(0.45, 0.7, marks[i]));
        fibers[many + i] = byte(fiber);
    }
    Paper { fibers, wet: (0..many).map(|i| byte(damp[i] * damper[i])).collect() }
}

/// Lay so much ink at a pixel, if there is less.
#[inline(always)]
fn ink_at(ink: &mut i16, v: f32) {
    *ink = part(v).max(*ink);
}

/// How far a place is from a line that is `ra` thick at one end and `rb` at
/// the other.
#[inline(always)]
fn line_from(p: V2, a: V2, b: V2, ra: f32, rb: f32) -> f32 {
    let (q, d) = (p - a, b - a);
    let h = clamp(q.dot(d) / d.dot(d), 0.0, 1.0);
    (q - d * h).length() - mix(ra, rb, h)
}

/// The river: three or four strokes, that you may take for it.
fn river(stage: &Stage, turn: &Turn, fields: &Fields, strip: &Strip, ink: &mut [i16]) {
    let t = stage.time;
    let slid = 0.3 * stage.pan;
    let o = strip.y + slid.y - 352.0;
    if o <= -8.0 {
        return;
    }
    let many = ink.len() / 8 + 1;
    let step = 8.0 * strip.step;
    let x = strip.x + slid.x;
    let band = floor(o / 17.0);
    let (mut banks, mut mist) = (vec![0.0; many], vec![0.0; many]);
    fields.noise(v2(x * 0.0072 + 0.06 * t + 3.0 * band, band * 5.0), v2(step * 0.0072, 0.0), &mut banks);
    fields.noise(v2(x * 0.01 - 0.08 * t, o * 0.06), v2(step * 0.01, 0.0), &mut mist);
    let mine = turn.whose == Whose::River;
    let (drawn, washed) = if mine { (done(turn.now, 0.45 * band, 1.8 + 0.45 * band), done(turn.now, 0.5, 3.0)) } else { (1.0, 1.0) };
    let left = turn.left(Whose::River, fields, strip.y, strip.x, step, many);
    let (strokes, wash): (Vec<i16>, Vec<i16>) = (0..many).map(|n| {
        let x = x + n as f32 * step;
        let left = left.as_ref().map_or(1.0, |left| left[n]);
        // How far the nearest stroke is.
        let v = fract(o / 17.0 + 0.12 * (x * 0.012 + band * 2.0 + 0.9 * t).fsin());
        let off = 17.0 * min(v, 1.0 - v);
        let stroke = if off < 1.5 { 0.24 * left * smoothstep(0.0, 70.0, 900.0 * drawn - x) * smoothstep(0.52, 0.72, banks[n]) * smoothstep(1.5, 0.2, off) * smoothstep(-8.0, 6.0, o) } else { 0.0 };
        (part(stroke), part(max(0.09 * smoothstep(0.5, 0.8, mist[n]) * (1.0 - o / 98.0) * left * washed, 0.0)))
    }).unzip();
    even(&strokes, ink);
    even(&wash, ink);
}

/// The man in the boat. He has not caught anything, and there is a bird
/// watching to see that he doesn't.
fn boat(stage: &Stage, turn: &Turn, fields: &Fields, strip: &Strip, wet: &[u8], ink: &mut [i16]) {
    let t = stage.time;
    let at = v2(190.0 + 80.0 * (t * 0.08).fsin(), 386.0 + 1.9 * (t * 1.3).fsin()) - 0.3 * stage.pan;
    let down = strip.y - at.y;
    if !(-41.0..25.0).contains(&down) {
        return;
    }
    let (sin, cos) = (0.035 * (t * 1.1).fsin()).sin_cos();
    let pixels = strip.within(at.x - 80.0, at.x + 52.0);
    let left = turn.left(Whose::Boat, fields, strip.y, strip.at(pixels.start), strip.step, pixels.len());
    let reach = (turn.whose == Whose::Boat).then(|| 178.0 * done(turn.now, 0.0, 2.6) - 78.0);
    // The rings where the line goes in.
    let ring = fract(t * 0.4);
    for i in pixels.clone() {
        let x = strip.at(i) - at.x;
        let e = v2(cos * x - sin * down, sin * x + cos * down);
        let mut drawn = reach.map_or(1.0, |reach| smoothstep(0.0, 9.0, reach - e.x));
        if let Some(left) = &left {
            drawn *= left[i - pixels.start];
        }
        if drawn <= 0.0 {
            continue;
        }
        let ink = &mut ink[i];
        if e.y < 7.5 {
            let wire = max((e.x + 62.0).abs() - 0.35, max(-e.y - 36.0, e.y - 7.0));
            let fine = if e.y < -9.0 && e.x < -18.0 { min(wire, line_from(e, v2(-20.0, -11.0), v2(-62.0, -36.0), 0.8, 0.4)) } else { wire };
            if fine < 0.7 {
                ink_at(ink, 0.62 * drawn * smoothstep(0.7, -0.3, fine));
            }
            let hull = max(-e.y - 1.0 - 0.0035 * e.x * e.x, max(e.y - 6.0, e.x.abs() - 47.0 + 1.1 * max(e.y, 0.0)));
            let mut d = hull;
            if e.x > 30.0 {
                d = min(d, min((v2(e.x - 41.0, e.y + 9.0) / v2(1.4, 1.0)).length() - 2.9, line_from(e, v2(37.4, -11.0), v2(34.0, -15.0), 1.3, 0.9)));
            }
            if e.x > -7.0 {
                d = min(d, max((v2(e.x - 17.0, e.y - 9.0).length() - 21.0).abs() - 1.2, e.y + 1.0));
            } else if e.x > -29.0 {
                let man = min(max((e.x + 17.0).abs() - 5.4 + 0.24 * (-e.y - 14.0) * step(e.y, -4.0), max(e.y + 1.0, -e.y - 17.0)), v2(e.x + 17.0, e.y + 20.0).length() - 3.0);
                let hat = max((e.x + 17.0).abs() - 9.0 + 1.5 * (-e.y - 20.0), max(e.y + 20.0, -e.y - 27.0));
                d = min(d, min(man, hat));
            }
            if d < 0.9 {
                ink_at(ink, 0.86 * (0.75 + 0.5 / 255.0 * f32::from(wet[i])) * drawn * smoothstep(0.9, -0.7, d));
            }
        }
        if e.y > 3.0 {
            let mirrored = max((e.x + 1.4 * (e.y * 0.9 + 2.0 * t).fsin()).abs() - 40.0 + 1.6 * (e.y - 6.0), max(6.0 - e.y, e.y - 20.0));
            if mirrored < 1.4 && noise(v2(e.x * 0.1, e.y * 0.6)) >= 0.35 {
                ink_at(ink, 0.24 * drawn * smoothstep(1.4, -1.0, mirrored));
            }
            if e.x < -46.0 {
                let off = ((v2(e.x + 62.0, e.y - 8.0) / v2(1.0, 0.3)).length() - 3.0 - 12.0 * ring).abs();
                ink_at(ink, 0.3 * drawn * smoothstep(1.0, 0.2, off) * (1.0 - ring));
            }
        }
    }
}

/// Bamboo, wet ink and dry: stalks in one push each, joint to joint; leaves
/// in one pull.
fn bamboo(stage: &Stage, f: &Frame, fields: &Fields, strip: &Strip, ink: &mut [i16]) {
    let slid = 0.5 * stage.pan;
    let y = strip.y + slid.y;
    let end = strip.from(210.0 - slid.x);
    if end == 0 {
        return;
    }
    let mut laid = vec![0.0f32; end];
    let shape = &shapes().leaf;
    for cane in &f.canes {
        let k = cane.k;
        let left = if cane.its { f.turn.left(Whose::Cane, fields, strip.y, strip.x, strip.step, end) } else { None };
        let h = clamp((460.0 - y) / 460.0, 0.0, 1.2);
        let w = 6.4 - 1.7 * k;
        let len = 84.0 - 13.0 * k;
        let gap = 0.5 * len - (fract((y + 31.0 * k) / len) - 0.5).abs() * len;
        // Up from the foot of the paper, joint by joint.
        let grown = cane.grown * 6.0;
        let on = smoothstep(0.0, 0.7, fract(grown)) / 6.0;
        let push = smoothstep(1.0, 2.6, gap) * smoothstep(0.0, 0.03, floor(grown + 6.0 * on) / 6.0 + on - h);
        let x = stalk(k, h, f.wind) - slid.x;
        let wide = w + 1.3 * (-gap / 3.0).fexp();
        let pixels = strip.within(x - wide - 1.0, x + wide + 1.0);
        let pixels = pixels.start.min(end)..pixels.end.min(end);
        if push > 0.0 && !pixels.is_empty() {
            let mut grain = vec![0.0; pixels.len()];
            fields.noise(v2((strip.at(pixels.start) - x) * 0.7 + 9.0 * k, y * 0.02), v2(strip.step * 0.7, 0.0), &mut grain);
            for (i, grain) in pixels.zip(&grain) {
                let x = strip.at(i) - x;
                let dry = 0.5 + 0.55 * grain + 0.2 * smoothstep(-w, w, x);
                let v = push * smoothstep(1.0, -1.0, x.abs() - wide) * dry * (0.8 - 0.21 * k) * left.as_ref().map_or(1.0, |left| left[i]);
                laid[i] = max(laid[i], v);
            }
        }
        for leaf in cane.leaves.iter().filter(|leaf| (leaf.rows.0..leaf.rows.1).contains(&y)) {
            // Along it, and across: the part of the row that is neither past
            // its ends nor too far to its side.
            let d = y - leaf.from.y;
            let (along, across) = (v2(leaf.way.x, leaf.way.y), v2(leaf.way.y, -leaf.way.x));
            let (mut low, mut high) = (f32::MIN, f32::MAX);
            for (way, from, to) in [(along, -0.9, leaf.long + 0.9), (across, -7.5, 7.5 + 0.0016 * leaf.long * leaf.long)] {
                if way.x.abs() > 1e-4 {
                    let (a, b) = ((from - way.y * d) / way.x, (to - way.y * d) / way.x);
                    (low, high) = (max(low, min(a, b)), min(high, max(a, b)));
                } else if !(from..to).contains(&(way.y * d)) {
                    high = f32::MIN;
                }
            }
            if low >= high {
                continue;
            }
            let x = leaf.from.x - slid.x;
            for i in strip.from(x + low)..strip.from(x + high).min(end) {
                let q = strip.at(i) - x;
                let v = v2(across.x * q + across.y * d, along.x * q + along.y * d);
                let u = v.y / leaf.long;
                let n = clamp(u, 0.0, 1.0) * 256.0;
                let at = n as usize;
                let wide = 6.6 * mix(shape[at], shape[at + 1], n - at as f32) * (1.0 - 0.3 * u);
                let off = max((v.x - 0.0016 * v.y * v.y).abs() - wide, max(-v.y, v.y - leaf.long));
                if off < 0.9 {
                    let v = smoothstep(0.9, -0.7, off) * leaf.dark * (0.7 + 0.4 * noise(v2(v.x * 0.9, v.y * 0.05 + leaf.grain))) * left.as_ref().map_or(1.0, |left| left[i]);
                    laid[i] = max(laid[i], v);
                }
            }
        }
    }
    for (i, laid) in laid.iter().enumerate().filter(|(_, laid)| **laid > 0.0) {
        ink_at(&mut ink[i], laid * (0.86 + 0.24 * noise(v2(strip.at(i) + slid.x, y) * 0.11)));
    }
}

/// A red sun, small, not round: how much of it is on each pixel, given what
/// the hills leave of it.
fn sun(stage: &Stage, turn: &Turn, fields: &Fields, strip: &Strip, clear: &[i16], red: &mut [i16]) {
    let at = v2(604.0, 84.0) - 0.04 * stage.pan;
    let down = strip.y - at.y;
    let pixels = strip.within(at.x - 23.5, at.x + 23.5);
    let many = pixels.len();
    let x = strip.at(pixels.start);
    let (mut edge, mut grain, mut mist) = (vec![0.0; many], vec![0.0; many], vec![0.0; many]);
    fields.noise(v2(x - at.x, down) * 0.2, v2(strip.step * 0.2, 0.0), &mut edge);
    fields.noise(v2(x - at.x, down) * 0.13 + 4.0, v2(strip.step * 0.13, 0.0), &mut grain);
    fields.fbm3(v2(x * 0.004 - 0.08 * stage.time, strip.y * 0.012), v2(strip.step * 0.004, 0.0), &mut mist);
    let mine = turn.whose == Whose::Sun;
    let left = turn.left(Whose::Sun, fields, strip.y, x, strip.step, many);
    for (n, i) in pixels.enumerate() {
        let s = v2(strip.at(i) - at.x, down);
        let mut much = 0.72 * smoothstep(23.0, 20.0, s.length() + 1.6 * edge[n]) * (0.72 + 0.4 * grain[n]) * (1.0 - 0.6 * smoothstep(0.45, 0.7, mist[n]));
        if mine {
            much *= smoothstep(0.0, 0.12, 1.12 * done(turn.now, 0.2, 1.9) - fract(s.x.fatan2(-s.y) / TAU)) * left.as_ref().map_or(1.0, |left| left[n]);
        }
        red[i] = (much * f32::from(clear[i])) as i16;
    }
}

/// His seal, in the corner, cut by himself, not very well. (Painted again, it
/// comes down on the paper large, and then the size it is.)
fn seal(turn: &Turn, fields: &Fields, strip: &Strip, red: &mut [i16]) {
    let now = turn.since(Whose::Seal);
    let size = 1.0 + 0.5 * smoothstep(0.9, 0.6, now);
    let pixels = strip.within(752.0 - 17.0 * size, 752.0 + 17.0 * size);
    let left = turn.left(Whose::Seal, fields, strip.y, strip.at(pixels.start), strip.step, pixels.len());
    for (n, i) in pixels.enumerate() {
        let p = v2(strip.at(i), strip.y);
        let g = (p - v2(752.0, 398.0)) / size;
        let (x, y) = (g.x.abs(), g.y.abs());
        let seal = max(x, y) - 15.0 - 0.9 * noise(p * 0.4);
        let mut cut = (max(x, y) - 11.6).abs() - 0.8;
        cut = min(cut, min(max((g.x + 4.4).abs() - 1.0, y - 7.0), ((g - v2(3.6, -3.0)).length() - 3.6).abs() - 0.9));
        cut = min(cut, min(max((g.y - 5.6).abs() - 0.9, (g.x - 3.4).abs() - 4.4), max(y - 0.8, (g.x + 4.4).abs() - 3.4)));
        let much = 0.9 * smoothstep(0.6, 0.8, now) * smoothstep(0.7, -0.7, seal) * smoothstep(-0.5, 0.6, cut) * (0.8 + 0.3 * noise(p * 0.7));
        red[i] = part(much * left.as_ref().map_or(1.0, |left| left[n])).max(red[i]);
    }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PAPER: Rows<(), Paper> = Rows::new();
    static DRY: Rows<(f32, [V3; 5], [f32; 4]), Vec<u8>> = Rows::new();
    let f = stage.prepared::<Frame>();
    let (y, many) = (row.y, whole(row.rgba.len() / 4));
    let light = |c: V3| [c.x, c.y, c.z].map(|v| (v * 16384.0) as i16);
    let c = &stage.c;
    let inks = Inks { paper: light(c[0]), other: light(c[1] - c[0]), thin: light(c[3]), thick: light(c[2] - c[3]), red: light(c[4]) };
    let kept = PAPER.get(stage, row, (), || paper(stage, row, many));
    let across = f.across.get_or_init(|| Across {
        ranks: ranks(stage, &f.turn, row.x, row.step, many),
        pale: (stage.page[0] < 1.0).then(|| (0..many).map(|i| part(0.5 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - stage.page[0]))).collect()),
    });
    let pale = across.pale.as_deref();
    let mut laid = Laid { left: vec![i16::MAX; many], clear: None, ink: vec![0; many] };
    let dry = DRY.get(stage, row, (stage.page[0], [c[0], c[1], c[2], c[3], c[4]], stage.look), || {
        let mut rgba = vec![255; 4 * many];
        lay(stage, &inks, &kept.fibers, None, &laid.ink, None, pale, &mut rgba);
        rgba
    });
    let strip = Strip { y, x: row.x, step: row.step, over: 1.0 / row.step, many, col: vec![V3::ZERO; many], spark: Vec::new() };
    let fields = Fields::new(stage);
    let sunny = (y + 0.04 * stage.pan.y - 84.0).abs() < 23.5;
    laid.clear = sunny.then(|| vec![i16::MAX; many]);

    // The hills, the nearest first.
    for (n, rank) in across.ranks.iter().enumerate().rev() {
        let k = n as f32;
        let q = y + rank.slid.y;
        let up = 236.0 + 37.0 * k - q;
        // (Below the foot of a rank there is nothing of those behind it.)
        if up < -6.0 {
            break;
        }
        if rank.highest + 1.4 < up {
            continue;
        }
        let v = (q * 0.015 + 0.03 * stage.time + 3.0 * k) / MIST.y - rank.mist.from.1 as f32;
        let down = (v as usize).min(MIST_DOWN - 2);
        let at = (((row.x + rank.slid.x) * 0.0056 - 0.11 * stage.time + 3.0 * k) / MIST.x - rank.mist.from.0 as f32) * 256.0;
        let mut mist = vec![0; many];
        let line = |n: usize| &rank.mist.all[n * rank.mist.across..][..rank.mist.across];
        between(line(down), line(down + 1), i32::from(part(v - down as f32)), at as usize, (row.step / 8.0 * 256.0 + 0.5) as usize, &mut mist);
        let told = HillsRow {
            up: (up * 64.0) as i32,
            low: i32::from(part(smoothstep(-6.0, 34.0, up))),
            // Paper-white lies in front of what is behind; that is how one
            // knows there is mist.
            white: i32::from(part(0.86 - 0.5 * (-max(up, 0.0) / 30.0).fexp())),
            grain: i32::from(place(q * 0.13)),
            strokes: 768 * n as i32,
            tree: i32::from(eighths(0.2 + 0.14 * k)),
        };
        let own = rank.own.as_ref().map(|(columns, from, to)| Own { columns, from: *from, to: *to, going: f.turn.going.map_or(0, |going| (going * 0.7 * 32768.0) as i32), gone: [y * 0.015 + f.turn.n, y * 0.05 + 7.0].map(|v| i32::from(place(v))) });
        let shapes = shapes();
        hills(told, &rank.columns, &rank.tops, &Tables { falls: &shapes.falls[n], trees: &shapes.trees, lines: &shapes.lines }, own.as_ref(), &kept.wet, &mist, &mut laid);
    }
    let ink = &mut laid.ink;
    river(stage, &f.turn, &fields, &strip, ink);
    boat(stage, &f.turn, &fields, &strip, &kept.wet, ink);
    for (at, flap) in f.geese.iter().filter(|(at, _)| (y - at.y).abs() <= 11.0) {
        for i in strip.within(at.x - 14.0, at.x + 14.0) {
            let x = (strip.at(i) - at.x).abs();
            ink_at(&mut ink[i], 0.7 * smoothstep(0.9, -0.5, max((y - at.y + 0.62 * flap * x - 0.03 * x * x).abs() - 1.5 + 0.1 * x, x - 10.0)));
        }
    }
    bamboo(stage, f, &fields, &strip, ink);
    drop(stage, &fields, &strip, ink);

    let mut red = None;
    if let Some(clear) = &laid.clear {
        sun(stage, &f.turn, &fields, &strip, clear, red.get_or_insert_with(|| vec![0; many]));
    }
    if (y - 398.0).abs() < 26.0 && strip.at(many) > 726.0 {
        seal(&f.turn, &fields, &strip, red.get_or_insert_with(|| vec![0; many]));
    }
    lay(stage, &inks, &kept.fibers, Some(&dry), &laid.ink, red.as_deref(), pale, row.rgba);
}

/// When a song begins, a drop falls on it from the brush, and spreads.
fn drop(stage: &Stage, fields: &Fields, strip: &Strip, ink: &mut [i16]) {
    let moment = stage.mv[3];
    if moment <= 0.01 {
        return;
    }
    let a = 1.0 - moment;
    let c = v2(430.0 + 250.0 * (hash1(floor(stage.time / 3.0)) - 0.5), 210.0);
    let reach = 96.0 * a.sqrt();
    // (It is ragged by as much as half of 26, and its edge is 6 thick.)
    let out = reach + 6.0 + 13.0 * (0.4 + a);
    let down = strip.y - c.y;
    if down.abs() >= out {
        return;
    }
    let half = (out * out - down * down).sqrt();
    let pixels = strip.within(c.x - half, c.x + half);
    let mut ragged = vec![0.0; pixels.len()];
    fields.fbm3(v2(strip.at(pixels.start) - c.x, down) * 0.03 + 4.0, v2(strip.step * 0.03, 0.0), &mut ragged);
    for (i, ragged) in pixels.zip(&ragged) {
        let r = v2(strip.at(i) - c.x, down).length() + 26.0 * (ragged - 0.5) * (0.4 + a);
        ink_at(&mut ink[i], moment * (0.5 * smoothstep(reach, reach - 26.0, r) + 0.4 * smoothstep(6.0, 0.0, (r - reach).abs())));
    }
}
