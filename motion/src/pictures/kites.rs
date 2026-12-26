// SPDX-License-Identifier: AGPL-3.0-only

//! Kites: nine of them over a beach on a breezy day, with their tails running
//! in the wind, each on its string.
//!
//! The clouds go by without changing, a high thin layer and a lower one that
//! is quicker, so rows of both are kept for as long as they reach. Where each
//! kite is, and what its tail does, is worked out once a frame. Each kite is
//! then painted in small parts (its string, short lengths of its tail, its
//! bows, and its sail) by the rows they come into, the far kites first.

use std::array::from_fn;
use std::sync::{Arc, LazyLock, MutexGuard};

use crate::along;
use crate::glsl::*;
use crate::paint::{Bands, Cut, Keeper, Kept, KeptRow, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);
const HIGH: f32 = 450.0;
/// Where the sea begins, below the sky, and where people stand on the sand.
const SEA: f32 = 371.0;
const HANDS: f32 = 425.0;

/// The high clouds along a row, and the lower ones: how much there is of them
/// in the lower half of a number and how bright they are in the upper, both
/// of 255.
static THIN: Keeper<u32> = Keeper::new();
static PUFFS: Keeper<u32> = Keeper::new();

struct Kite {
    k: f32,
    at: V2,
    /// How it leans, the cosine and the sine, and one over how large it is.
    lean: V2,
    over: f32,
    size: f32,
    kind: Kind,
    hue: V3,
    other: V3,
    /// From it to the hand that holds it.
    hand: V2,
    /// Its tails, by how far along them: from its foot, in steps.
    foot: f32,
    tails: [Vec<Tail>; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Diamond,
    Delta,
    Six,
}

/// Where the middle of a tail is so far along it, half of how wide it is
/// there, and how light; and how much more of each at the next step.
#[derive(Clone, Copy)]
struct Tail {
    now: V3,
    more: V3,
}
/// How long a tail is, how many steps it is known in to a unit, and how many
/// of those are painted together.
const LONG: f32 = 6.6;
const FINE: f32 = 20.0;
const LENGTH: usize = 6;
/// Half of the soft edge of a tail.
const SOFT: f32 = 0.035;

/// What is painted at one go.
struct Part {
    kite: u32,
    what: What,
    /// Where a row meets it.
    cuts: [Cut; 2],
}

#[derive(Clone, Copy)]
enum What {
    String,
    /// So much of one of its tails.
    Tail(u32),
    /// A bow: where it is on the kite, and how it is turned.
    Bow(V2, V2, V3),
    Sail,
}

struct Frame {
    thin: Arc<Kept<u32>>,
    puffs: Arc<Kept<u32>>,
    kites: Vec<Kite>,
    parts: Vec<Part>,
    bands: Bands,
    /// How far down the edge of the sea is, and the veil beneath a list.
    beach: Same,
    veil: Same,
    flutter: f32,
}

fn sail(s: &Stage, k: f32) -> V3 {
    match modf(k, 5.0) as i32 {
        0 => s.c[2],
        1 => s.c[3],
        2 => s.c[4],
        3 => s.c[5],
        _ => v3(0.98, 0.52, 0.66),
    }
}

/// Turned as `turn` does, by a cosine and a sine.
#[inline(always)]
fn turned(p: V2, way: V2) -> V2 {
    v2(way.x * p.x - way.y * p.y, way.y * p.x + way.x * p.y)
}

impl Kite {
    fn new(s: &Stage, k: f32) -> Kite {
        let t = s.time;
        let h = hash22(v2(k + 1.0, 5.0 + floor(s.seed)));
        // Where it is, and how it leans.
        let a = t * (0.16 + 0.1 * h.x) + 7.0 * h.y;
        let b = t * (0.23 + 0.12 * h.y) + 5.0 * h.x;
        let at = v2(
            60.0 + 700.0 * fract(0.618 * k + 0.2 * h.x) + 44.0 * a.sin() + 16.0 * (2.3 * b).sin(),
            70.0 + 215.0 * fract(0.38 * k + 0.31 * h.y + 0.1) + 24.0 * (b + 1.0).sin() + 9.0 * (3.1 * a).sin(),
        );
        let lean = -0.42 + 0.3 * a.cos() + 0.13 * (5.0 * b).sin();
        let size = 13.0 + 3.6 * k;
        let kind = [Kind::Diamond, Kind::Delta, Kind::Six][modf(k + floor(3.0 * h.x), 3.0) as usize % 3];
        let mut kite = Kite {
            k,
            at: at - (0.15 + 0.06 * k) * s.pan,
            lean: v2(lean.cos(), lean.sin()),
            over: 1.0 / size,
            size,
            kind,
            hue: sail(s, k + floor(5.0 * h.x)),
            other: sail(s, k + floor(5.0 * h.x) + 1.0 + floor(3.0 * h.y)),
            hand: v2(170.0 - 40.0 * h.x, HANDS - at.y),
            foot: match kind {
                Kind::Diamond => 1.5,
                Kind::Delta => 0.62,
                Kind::Six => 1.05,
            },
            tails: [Vec::new(), Vec::new()],
        };
        // The tails go where the kite has just been, and the wind runs along
        // them.
        for (tail, o) in [-1.0, 1.0].into_iter().enumerate().take(if kind == Kind::Diamond { 1 } else { 2 }) {
            let at = |n: usize| {
                let along = n as f32 / FINE;
                let run = 2.4 * along - 4.0 * t + k;
                if kind == Kind::Diamond {
                    let light = 0.9 + 0.16 * (0.6 + 0.4 * (run + o).fcos());
                    v3(kite.tail(t, o, along), 0.045 * (1.0 - 0.1 * along), light)
                } else {
                    let twist = 0.6 + 0.4 * (run + o).fcos();
                    v3(0.34 * o + kite.tail(t, o, along), 0.15 * (1.0 - 0.1 * along) * twist, 0.9 + 0.16 * twist)
                }
            };
            let all: Vec<V3> = (0..=(LONG * FINE) as usize + 1).map(at).collect();
            kite.tails[tail] = all.windows(2).map(|two| Tail { now: two[0], more: two[1] - two[0] }).collect();
        }
        kite
    }

    /// How far aside a tail is blown, so far along it.
    fn tail(&self, t: f32, o: f32, along: f32) -> f32 {
        along * along * (0.05 * (1.3 * along - 2.6 * t + 4.0 * self.k + 0.6 * o).fsin() - 0.0765) + 0.1 * along * (2.4 * along - 4.0 * t + self.k).fsin()
    }

    /// Part of it, that is between two places in some frame of its own: from
    /// the kite to that is `from`, turned `way` and made larger. Given with
    /// the heights it is between.
    fn part(&self, n: usize, what: What, from: V2, way: V2, low: V2, high: V2) -> (Part, (f32, f32)) {
        // On the screen, across the frame is one way, and down it another.
        let whole = turned(way, v2(self.lean.x, -self.lean.y)) * self.over;
        let (x, y) = (v2(whole.x, -whole.y), v2(whole.y, whole.x));
        let off = turned(from, way);
        let cuts = [Cut::new(x, low.x + off.x, high.x + off.x), Cut::new(y, low.y + off.y, high.y + off.y)];
        let deep = |p: V2| (x.y * p.x + y.y * p.y) * self.size * self.size;
        let corners = [low, high, v2(low.x, high.y), v2(high.x, low.y)].map(|corner| deep(corner + off));
        let (least, most) = corners.iter().fold((f32::MAX, f32::MIN), |(least, most), y| (min(least, *y), max(most, *y)));
        (Part { kite: n as u32, what, cuts }, (self.at.y + least, self.at.y + most))
    }

    /// All its parts, in the order they are painted.
    fn parts(&self, t: f32, n: usize, all: &mut Vec<Part>, tall: &mut Vec<(f32, f32)>) {
        let mut add = |(part, high): (Part, (f32, f32))| {
            all.push(part);
            tall.push(high);
        };
        let straight = v2(1.0, 0.0);
        let anywhere = Cut::new(v2(1.0, 0.0), -1e4, 1e4);
        add((Part { kite: n as u32, what: What::String, cuts: [anywhere; 2] }, (self.at.y, self.at.y + self.hand.y)));
        for (which, tail) in self.tails.iter().enumerate() {
            for (length, steps) in tail.chunks(LENGTH).enumerate() {
                let (least, most) = steps.iter().fold((f32::MAX, f32::MIN), |(least, most), step| {
                    let (now, next) = (step.now, step.now + step.more);
                    (min(least, min(now.x - now.y, next.x - next.y)), max(most, max(now.x + now.y, next.x + next.y)))
                });
                let from = (length * LENGTH) as f32 / FINE;
                let to = min(from + LENGTH as f32 / FINE, LONG);
                if to > from {
                    add(self.part(n, What::Tail(which as u32), V2::ZERO, straight, v2(least - SOFT, self.foot + from), v2(most + SOFT, self.foot + to)));
                }
            }
        }
        if self.kind == Kind::Diamond {
            // A diamond has bows tied along it.
            for bow in 1..=6 {
                let along = 0.95 * bow as f32;
                let round = 0.5 * (3.0 * t + 2.0 * bow as f32 + self.k).sin();
                let at = v2(self.tail(t, -1.0, along), self.foot + along);
                let hue = if bow % 2 == 0 { self.other } else { self.hue };
                let way = v2(round.cos(), round.sin());
                add(self.part(n, What::Bow(at, way, hue), at, way, v2(-0.31, -0.253), v2(0.31, 0.253)));
            }
        }
        let edge = 0.9 * self.over;
        let (low, high) = match self.kind {
            Kind::Diamond => (v2(-0.84, -0.95), v2(0.84, 1.5)),
            Kind::Delta => (v2(-1.5, -0.72), v2(1.5, 0.78)),
            Kind::Six => (v2(-0.84, -1.28), v2(0.84, 1.28)),
        };
        let edge = if self.kind == Kind::Diamond { v2(1.4, 2.7) * edge } else { s2(1.6 * edge) };
        add(self.part(n, What::Sail, V2::ZERO, straight, low - edge, high + edge));
    }
}

pub fn prepare(s: &Stage) -> Prep {
    let kites: Vec<Kite> = (0..9).map(|k| Kite::new(s, k as f32)).collect();
    let (mut parts, mut tall) = (Vec::with_capacity(512), Vec::with_capacity(512));
    for (n, kite) in kites.iter().enumerate() {
        kite.parts(s.time, n, &mut parts, &mut tall);
    }
    prepared(Frame {
        thin: THIN.take(s),
        puffs: PUFFS.take(s),
        kites,
        parts,
        bands: Bands::sort(s, 4.0, tall.into_iter()),
        beach: Same::default(),
        veil: Same::default(),
        flutter: modf(7.0 * s.time, TAU),
    })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let down = strip.y + 0.15 * s.pan.y;
    if down > SEA {
        shore(s, frame, down, &mut strip);
    } else {
        sky(s, frame, down, &mut strip);
    }
    for n in frame.bands.at(strip.y) {
        let part = &frame.parts[*n as usize];
        frame.kites[part.kite as usize].paint(s, frame, part, &mut strip);
    }
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.48 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

/// How the noise in the clouds becomes how much there is of the high ones, of
/// the lower ones, and how bright those are, of 255: by every sixteenth of
/// what the noise is given in, nothing in the middle.
static EASED: LazyLock<[[u8; EASES]; 3]> = LazyLock::new(|| {
    [(0.46, 0.8), (0.55, 0.64), (-0.1, 0.04)].map(|(low, high)| from_fn(|n| (smoothstep(low, high, (n as f32 + 0.5 - EASES as f32 / 2.0) * 16.0 / along::NOISE) * 255.0 + 0.5) as u8))
});
const EASES: usize = 4096;

/// How far apart the clouds are worked out along a row, in pixels.
const APART: f32 = 2.0;

/// A row of clouds that go across the screen: kept for further than the
/// screen reaches, and worked out again when that has gone by, each row at a
/// time of its own. `of` works them out, from a place on; what is given back
/// is them, and where in them the screen begins, in 65536ths of a step.
fn clouds<'a>(kept: &'a Kept<u32>, strip: &Strip, down: f32, gone: f32, of: impl FnOnce(f32, &mut Vec<u32>)) -> (MutexGuard<'a, KeptRow<u32>>, u32) {
    let apart = strip.step * APART;
    let more = (strip.col.len() as f32 - 2.0) * apart - strip.col.len() as f32 * strip.step;
    let own = fract(strip.y * 0.618);
    let turn = floor(gone / more + own);
    let first = (turn - own) * more;
    let row = kept.row(strip, [10.0 * down, turn], 0.5, |all| of(strip.x + first, all));
    (row, ((gone - first) / apart * 65536.0) as u32)
}

/// The sky, high thin cloud, and lower ones going over.
fn sky(s: &Stage, frame: &Frame, down: f32, strip: &mut Strip) {
    let (many, y) = (strip.col.len(), down / HIGH);
    let apart = strip.step * APART;
    let [high_eased, puff_eased, bright_eased] = &*EASED;
    let eased = |table: &[u8; EASES], v: i32| u32::from(table[((v >> 4) + EASES as i32 / 2).clamp(0, EASES as i32 - 1) as usize]);
    let gone = 0.15 * s.pan.x - s.time * (0.012 / 0.0042);
    let (thin, mut thin_at) = clouds(&frame.thin, strip, down, gone, |from, all| {
        let mut high = vec![0; many];
        along::fbm_whole::<5>(v2(from * 0.0042, down * 0.013) + s.own(1.0), v2(apart * 0.0042, 0.0), None, &mut high);
        all.extend(high.iter().map(|high| eased(high_eased, i32::from(*high))));
    });
    let gone = 0.15 * s.pan.x - s.time * (0.03 / 0.0065);
    let (puffs, mut puffs_at) = clouds(&frame.puffs, strip, down, gone, |from, all| {
        let c = v2(from * 0.0065, down * 0.0125) + s.own(2.0);
        let on = v2(apart * 0.0065, 0.0);
        let (mut aside, mut puff, mut under) = (vec![0; many], vec![0; many], vec![0; many]);
        along::fbm_whole::<3>(c * 1.9 + 3.0, on * 1.9, None, &mut aside);
        along::fbm_whole::<5>(c, on, Some((&aside, 0.35)), &mut puff);
        along::fbm_whole::<5>(c + v2(0.05, -0.09), on, None, &mut under);
        let less = (0.42 * (y - 0.42).abs() * along::NOISE) as i32;
        all.extend(puff.iter().zip(&under).map(|(puff, under)| {
            let (puff, under) = (i32::from(*puff), i32::from(*under));
            eased(puff_eased, puff - less) | eased(bright_eased, under - puff) << 16
        }));
    });
    // Both are read between two of their places.
    let on = (65536.0 / APART) as u32;
    let between = |all: &[u32], at: u32| {
        let (n, part) = ((at >> 16) as usize, at >> 8 & 255);
        all.get(n..n + 2).map_or(0, |two| two[0] * (256 - part) + two[1] * part)
    };
    const PART: f32 = 1.0 / (255.0 * 256.0);
    let much = 0.5 * smoothstep(0.9, 0.2, y) * PART;
    let bright = WHITE - s.c[0];
    // The sky itself goes evenly along a few pixels.
    const RUN: usize = 16;
    let clear = |i: usize| s.c[1].mix(s.c[0], smoothstep(-0.05, 0.82, y + 0.06 * ((strip.at(i) + 0.15 * s.pan.x) * 0.004).fsin()));
    let colors: Vec<V3> = (0..=many.div_ceil(RUN)).map(|n| clear(n * RUN)).collect();
    for (two, col) in colors.windows(2).zip(strip.col.chunks_mut(RUN)) {
        let (mut clear, on_clear) = (two[0], (two[1] - two[0]) * (1.0 / RUN as f32));
        for col in col {
            let (high, puff) = (between(&thin, thin_at), between(&puffs, puffs_at));
            thin_at += on;
            puffs_at += on;
            let mut now = clear;
            clear += on_clear;
            if high > 0 {
                now += (WHITE - now) * (high as f32 * much);
            }
            let there = puff & 0xffff;
            if there > 0 {
                let light = s.c[0] + bright * ((puff >> 16) as f32 * PART);
                now += (light - now) * (there as f32 * (0.86 * PART));
            }
            *col = now;
        }
    }
}

/// The sea, and the sand with the wind on it.
fn shore(s: &Stage, frame: &Frame, down: f32, strip: &mut Strip) {
    let many = strip.col.len();
    let from = strip.x + 0.15 * s.pan.x;
    let beach = frame.beach.along(strip, |x| {
        let x = x + 0.15 * s.pan.x;
        407.0 + 6.0 * (x * 0.011).sin() + 2.5 * (s.time * 0.7 + x * 0.02).sin()
    });
    let (mut swell, mut foam, mut wind) = (vec![0; many], vec![0; many], vec![0; many]);
    let (deep, t) = (down - SEA, s.time);
    if deep < 407.0 + 8.5 + 1.0 - SEA {
        along::noise_whole(v2(from * 0.03, deep * 0.5 + 0.3 * t), v2(strip.step * 0.03, 0.0), &mut swell);
        along::noise_whole(v2(from * 0.02 + 3.0, deep * 0.34 + 0.35 * t), v2(strip.step * 0.02, 0.0), &mut foam);
    }
    if down > 407.0 - 8.5 - 1.0 {
        along::noise_whole(v2(from * 0.03, down * 0.4), v2(strip.step * 0.03, 0.0), &mut wind);
    }
    const ONE: f32 = 1.0 / along::NOISE;
    let (blue, dry) = (s.c[1].mix(s.c[4], 0.32), s.c[3].mix(WHITE, 0.72));
    for (i, col) in strip.col.iter_mut().enumerate() {
        let past = down - beach[i];
        if past < 1.0 {
            let mut water = blue.mix(s.c[0], 0.3 + (0.35 * ONE) * f32::from(swell[i]));
            if foam[i] > (0.7 * along::NOISE) as i16 {
                water = water.mix(WHITE, 0.6 * smoothstep(0.7, 0.86, f32::from(foam[i]) * ONE));
            }
            *col = water;
        }
        if past > -1.0 {
            let sand = dry * (0.965 + (0.05 * ONE) * f32::from(wind[i]));
            *col = if past < 1.0 { col.mix(sand, smoothstep(-1.0, 1.0, past)) } else { sand };
        }
        if (past + 1.0).abs() < 3.0 {
            *col = col.mix(WHITE, 0.85 * smoothstep(3.0, 0.5, (past + 1.0).abs()));
        }
    }
}

impl Kite {
    fn paint(&self, s: &Stage, frame: &Frame, part: &Part, strip: &mut Strip) {
        let down = strip.y - self.at.y;
        if let What::String = part.what {
            return self.string(s, down, strip);
        }
        let (from, to) = Cut::within(&part.cuts, down);
        if from >= to {
            return;
        }
        let pixels = strip.within(self.at.x + from, self.at.x + to);
        // Where that is on the kite, and the step from pixel to pixel.
        let way = v2(self.lean.x, -self.lean.y) * self.over;
        let (from, on) = (turned(v2(strip.at(pixels.start) - self.at.x, down), way), way * strip.step);
        let col = &mut strip.col[pixels];
        match part.what {
            What::String => {}
            What::Tail(which) => self.length(&self.tails[which as usize], from, on, col),
            What::Bow(at, way, hue) => {
                let (mut b, on) = (turned(from - at, way), turned(on, way));
                for col in col {
                    let (x, y) = (b.x.abs(), b.y.abs());
                    let off = max(y - 0.62 * x - 0.02, x - 0.27);
                    if off < 0.04 {
                        *col = col.mix(hue, smoothstep(0.04, -0.04, off));
                    }
                    b += on;
                }
            }
            What::Sail => self.sail(s, frame, from, on, col),
        }
    }

    /// Its string, sagging away down to whoever has hold of it.
    fn string(&self, s: &Stage, down: f32, strip: &mut Strip) {
        if down < 0.0 || down > self.hand.y {
            return;
        }
        let u = down / self.hand.y;
        let line = self.at.x + self.hand.x * (0.55 * u + 0.45 * u * u);
        let slope = self.hand.x * (0.55 + 0.9 * u) / self.hand.y;
        let wide = (1.0 + slope * slope).sqrt();
        for i in strip.within(line - wide, line + wide) {
            let off = (strip.at(i) - line).abs() / wide;
            strip.col[i] = strip.col[i].mix(s.c[5] * 0.5, 0.34 * smoothstep(1.0, 0.2, off));
        }
    }

    /// A length of a tail.
    fn length(&self, tail: &[Tail], from: V2, on: V2, col: &mut [V3]) {
        let mut e = from;
        for col in col {
            let along = e.y - self.foot;
            let x = e.x;
            e += on;
            let step = along * FINE;
            let n = step as usize;
            if along <= 0.0 || along >= LONG {
                continue;
            }
            let Some(tail) = tail.get(n) else { continue };
            let here = tail.now + tail.more * (step - n as f32);
            let off = (x - here.x).abs() - here.y;
            if off < SOFT {
                let band = if (along * 1.2) as i32 & 1 == 0 { self.hue } else { self.other };
                *col = col.mix(band * here.z, smoothstep(SOFT, -SOFT, off));
            }
        }
    }

    fn sail(&self, s: &Stage, frame: &Frame, from: V2, on: V2, all: &mut [V3]) {
        let seam = s.c[5] * 0.6;
        let mut e = from;
        for col in all {
            let (x, y) = (e.x.abs(), e.y);
            let right = e.x > 0.0;
            e += on;
            // How far outside it a place is.
            let off = match self.kind {
                Kind::Diamond => (x * (1.0 / 0.84) + if y < -0.12 { (-y - 0.12) * (1.0 / 0.83) } else { (y + 0.12) * (1.0 / 1.62) } - 1.0) * 0.62,
                Kind::Delta => max(max(x * 0.55 - (y + 0.72) * 0.84, y - 0.62 + 0.2 * x - 0.16 * (x * 5.0).fcos()), x - 1.5) * 0.8,
                Kind::Six => max(max(x - 0.84, x * 0.42 + y.abs() - 1.28), y.abs() - 1.28) * 0.92,
            };
            if off * self.size >= 0.9 {
                continue;
            }
            let look = match self.kind {
                Kind::Diamond => {
                    let hue = if right == (y > -0.12) { self.hue } else { self.other };
                    let near = min(x, (y + 0.12).abs());
                    if near < 0.045 { hue.mix(seam, 0.5 * smoothstep(0.045, 0.015, near)) } else { hue }
                }
                Kind::Delta => {
                    // Wide wings, swept back.
                    let hue = if (x * 2.6 + 0.2) as i32 & 1 == 0 { self.hue } else { self.other };
                    if x < 0.04 { hue.mix(seam, 0.5 * smoothstep(0.04, 0.01, x)) } else { hue }
                }
                Kind::Six => {
                    // Six sides, tall, with a disk painted on it.
                    let tall = y.abs();
                    let disk = (x * x + y * y).sqrt() - 0.5;
                    let hue = if tall + 0.12 * x >= 0.86 { self.other } else { v3(0.99, 0.97, 0.93).mix(self.hue, smoothstep(0.03, -0.03, disk)) };
                    let near = min(x, (tall - 0.72).abs());
                    if near < 0.035 && disk.abs() >= 0.03 { hue.mix(seam, 0.4 * smoothstep(0.035, 0.01, near)) } else { hue }
                }
            };
            // It bellies in the wind, and the light comes through it.
            let across = if right { x } else { -x };
            let mut belly = 0.94 + 0.13 * smoothstep(-1.0, 0.6, -across * 0.8 - y * 0.5);
            if x > 0.2 {
                belly += 0.04 * (9.0 * y + frame.flutter + self.k).fsin() * smoothstep(0.2, 0.9, x);
            }
            let mut look = (look * belly).clamp(0.0, 1.0);
            if off > -0.07 {
                look *= 1.0 - 0.18 * smoothstep(-0.07, 0.0, off);
            }
            let off = off * self.size;
            *col = if off > -0.9 { col.mix(look, smoothstep(0.9, -0.9, off)) } else { look };
        }
    }
}
