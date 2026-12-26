// SPDX-License-Identifier: AGPL-3.0-only

//! Rain rings: drops fall on still water, a few at a time, and it shows the
//! sky, with a few petals on it.
//!
//! The sky is soft and goes slowly, so it is a coarse grid of colors, a part
//! of which is worked out anew at each frame. Where no ring is, how the water
//! is shown is worked out at every eighth point of every eighth row. Rings are
//! laid out in a table for each drop, by how far a point is from the front of
//! them, and added to how the water leans only where they are; there the grid
//! is read at every point, as far off as the water bends it. Petals and
//! splashes are put on that light, each where it is.

use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use crate::eights::rainrings::{ACROSS, ALONG, Colors, FINE, LEAN, Line, Petal, Petals, Rings, Sky, Water};
use crate::eights::{BEFORE as EARLY, Even, Left, Shared, Spare, noise as noise_along, part14, rainrings as eights, whole};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const DROPS: usize = 14;
const PETALS: usize = 9;
/// How far the front of a drop's rings goes in a second, and where its waves
/// begin and end, from the front.
const PACE: f32 = 46.0;
const AFTER: f32 = -92.0;
const BEFORE: f32 = 9.0;
/// The least that water may lean for it to be seen.
const LEAST: f32 = 0.003;
/// How far the sky is moved for water that leans by one, how far past the
/// screen the grid of it goes for that, and how far apart its places are.
const BENDS: f32 = 190.0;
const PAST: f32 = 200.0;
const APART: f32 = 8.0;
/// For how many seconds a row of it is good.
const LASTS: f32 = 0.4;
/// About how much green a sky is shown with.
const GREEN: f32 = 0.78;
/// How much of the first color lies over the water where a list is.
const VEIL: f32 = 0.45;
/// How many rows apart still water is worked out.
const STILL: i32 = 8;
/// Where the water leans more than so much every point is worked out; and so
/// it is everywhere if points are further apart than this.
const STRONG: f32 = 0.2;
const FINE_ENOUGH: f32 = 1.5;

/// The waves behind a front at every place of the table, and how high they
/// may be there.
static WAVES: LazyLock<(Vec<i16>, Vec<f32>)> = LazyLock::new(|| {
    let many = whole((BEFORE - AFTER) as usize * FINE) + 8;
    let at = |k: usize| AFTER + k as f32 / FINE as f32;
    let high = |x: f32| (-((x + 21.0) / 25.0).powi(2)).exp() * smoothstep(BEFORE, 0.0, x);
    ((0..many).map(|k| (high(at(k)) * (at(k) * 0.5 + 0.0009 * at(k) * at(k)).cos() * 32767.0) as i16).collect(), (0..many).map(|k| high(at(k))).collect())
});

/// A drop's rings, and where it fell.
struct Drop {
    at: V2,
    rings: Rings,
}

struct Afloat {
    /// Where it lies, and what a point is taken times to be across and along
    /// it, for each of Sonora's across, and down.
    lies: V2,
    across: V2,
    down: V2,
    /// Between which lines it is, and how far across.
    from: V2,
    to: V2,
    reach: f32,
    size: i16,
    shadow: [i16; 2],
    light: [i16; 2],
}

/// The sky, its light and how that is shown, and what it was made for.
struct Kept {
    of: Of,
    /// Which of its times each row was last worked out for.
    turns: Vec<i64>,
    grid: Arc<[Vec<[u8; 4]>; 2]>,
    colors: Colors,
}

#[derive(Clone, Copy, PartialEq)]
struct Of {
    own: V2,
    colors: [V3; 5],
    from: V2,
    apart: f32,
    down: usize,
}

struct Frame {
    grid: Arc<[Vec<[u8; 4]>; 2]>,
    colors: Colors,
    /// Deep water and what lies over all where a list is, as light.
    deep: [i16; 4],
    over: [i16; 4],
    from: V2,
    apart: f32,
    /// Those with rings on the screen; and where they are, and where their
    /// rings begin and end, for all of them together.
    drops: Vec<Drop>,
    places: [[f32; 16]; 4],
    /// Those whose splash may still be seen.
    splashes: Vec<(V2, f32)>,
    afloat: Vec<Afloat>,
    petals: OnceLock<Arc<Petals>>,
    /// Still water at every eighth point of every eighth row, and all of it at
    /// every other one of every other.
    soft: Shared<Vec<i16>>,
    halves: Shared<Vec<i16>>,
    /// How much of what lies over all there is, at every point, every other,
    /// and every eighth, and from which on.
    much: [OnceLock<(Vec<i16>, usize)>; 3],
}

static ROOM: Spare<Room> = Spare::new();

impl Frame {
    /// The water as light.
    fn water(&self) -> Water<'_> {
        Water::new(&self.grid[0], BENDS / self.apart, self.deep, self.over)
    }
}

#[derive(Default)]
struct Room {
    soft: Vec<i16>,
    kind: Vec<u8>,
    between: Vec<i16>,
    col: Vec<i16>,
}

/// A drop: where it fell, how long ago, and how heavy it was.
fn drop(i: usize, t: f32) -> (V2, f32, f32) {
    const LONG: f32 = 5.6;
    let i = i as f32;
    let v = t / LONG + i / 14.0 + 0.021 * (i * 5.0).sin();
    let n = v.floor();
    let h = hash22(v2(i * 3.0 + 1.0, modf(n, 131.0)));
    (v2(-30.0 + 860.0 * h.x, -20.0 + 490.0 * h.y), (v - n) * LONG, 0.55 + 0.45 * hash1(i + 17.0 * modf(n, 41.0)))
}

/// How much water leans for a drop that fell so long ago, but for how far off
/// it is.
fn weak(since: f32, heavy: f32) -> f32 {
    13.0 * heavy * (-since * 0.62).exp() * smoothstep(0.0, 0.16, since)
}

/// How it leans at one place, for all of them.
fn lean_at(p: V2, t: f32) -> V2 {
    let mut lean = v2(0.0, 0.0);
    for i in 0..DROPS {
        let (at, since, heavy) = drop(i, t);
        let e = p - at;
        let r = e.length() + 0.01;
        let x = r - PACE * since;
        if (AFTER..=BEFORE).contains(&x) {
            let train = (-((x + 21.0) / 25.0).powi(2)).exp() * smoothstep(BEFORE, 0.0, x);
            lean += e * (weak(since, heavy) / (r + 26.0).sqrt() / r * train * (x * 0.5 + 0.0009 * x * x).cos());
        }
    }
    lean
}

/// The rings of one, if any are to be seen, and where they begin and end.
fn rings(at: V2, since: f32, heavy: f32, step: f32) -> Option<(Drop, f32, f32)> {
    let (front, much) = (PACE * since, weak(since, heavy));
    let (waves, high) = &*WAVES;
    let after = |k: usize| front + AFTER + k as f32 / FINE as f32;
    let over = |k: &usize| after(*k) > 0.0 && high[*k] * much / (after(*k) + 26.0).sqrt() > LEAST;
    let first = (0..high.len()).find(over)?;
    let last = (0..high.len()).rev().find(over)?;
    // (Whole eighths of the table, and one before the first and after the
    // last that is nothing.)
    let begins = first.saturating_sub(1) / FINE * FINE;
    let n = whole(last + 2 - begins).min(waves.len() - begins);
    let (from, to) = (after(first).max(0.0), after(last));
    // How far off a point may be across, being in an eight that a ring is in.
    let span = to + 20.0 * step;
    let amount = |of: &dyn Fn(f32) -> f32| -> Vec<i16> { (0..=n / 8).map(|k| (of(after(begins) + (8 * k) as f32 / FINE as f32) * LEAN).min(32767.0) as i16).collect() };
    let table = |much: Vec<i16>| {
        let mut out = vec![0; n];
        eights::waves(&waves[begins..begins + n], &much, &mut out);
        (out[0], out[n - 1]) = (0, 0);
        out
    };
    let far = table(amount(&|r| much / (r.max(20.0) + 26.0).sqrt() * span / r.max(20.0)));
    let near = if from < close(2.0 * step) { table(amount(&|r| much / (r.max(0.0) + 26.0).sqrt())) } else { vec![0; n] };
    Some((Drop { at, rings: Rings { front, begins: front - after(begins), span, far, near } }, from, to))
}

/// How near a drop a point has to be for how far it is to be worked out by
/// itself, and not between every eighth, for points so far apart.
fn close(step: f32) -> f32 {
    if step > 3.0 { f32::MAX / 4096.0 } else { 22.0 * step }
}

/// A row of the sky, as it is at a time: its light, and how that is shown.
fn sky_row(s: &Stage, of: &Of, y: f32, t: f32, light: &mut [[u8; 4]], shown: &mut [[u8; 4]]) {
    let q = v2(of.from.x, y);
    let (g, on) = (q * 0.0043 + v2(0.012 * t, 0.004 * t) + of.own, v2(of.apart * 0.0043, 0.0));
    let sizes = |(mut at, mut on): (V2, V2)| [0, 1, 2].map(|_| {
        let line = Line::new(at, on);
        (at, on) = Line::finer(at, on);
        line
    });
    let other = (q * 0.0031 + v2(-0.01 * t, 5.0) + v2(g.y, g.x) * 0.3, v2(of.apart * 0.0031, 0.3 * on.x));
    let told = Sky {
        bent: [3.0, 8.0].map(|k| Line::new(g * 1.7 + v2(k, k), on * 1.7)),
        cloud: sizes((g, on)),
        other: sizes(other),
        colors: of.colors.map(four),
    };
    let rosy: [i16; ACROSS] = std::array::from_fn(|i| (0.75 * smoothstep(420.0, 60.0, (v2(q.x + i as f32 * of.apart, y) - v2(120.0, 60.0)).length()) * 32767.0) as i16);
    eights::sky(s, &told, &rosy, light, shown);
}

/// How a color is shown, as a part of one.
fn shown(s: &Stage, c: V3) -> [f32; 3] {
    let c = s.bound(c);
    [c.x, c.y, c.z].map(|v| if v < 0.003_130_8 { v.max(0.0) * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

/// Light is not quite mixed as what is shown for it is. This is how much more
/// or less of a color each part of it has to be given, to come nearest for
/// skies such as there are and for so much of it; and how much more yet for a
/// sky whose green is a part of one more than `GREEN`.
fn as_shown(s: &Stage, to: V3, much: [f32; 2]) -> [i16; 4] {
    let (dim, pale) = (s.c[1], s.c[0]);
    let skies = [dim, dim.mix(pale, 0.5), pale, dim.mix(s.c[2], 0.4), dim.mix(pale, 0.7).mix(s.c[3], 0.3), dim.mix(pale, 0.5).mix(s.c[4], 0.4)];
    let all = shown(s, to);
    let told: Vec<_> = skies.into_iter().flat_map(|sky| {
        let from = shown(s, sky);
        much.map(|much| (from[1] - GREEN, from.map(|v| much * v), shown(s, sky.mix(to, much)), from, much))
    }).collect();
    let (mut parts, mut more) = ([1.0f32; 3], 0.0f32);
    for _ in 0..6 {
        for c in 0..3 {
            let (with, square) = told.iter().fold((0.0, 0.0), |(with, square), (green, less, is, from, much)| {
                let straight = (all[c] * much - less[c]) * (1.0 + more * green);
                (with + straight * (is[c] - from[c]), square + straight * straight)
            });
            parts[c] = with / square;
        }
        let (with, square) = told.iter().flat_map(|of| (0..3).map(move |c| (of, c))).fold((0.0, 0.0), |(with, square), ((green, less, is, from, much), c)| {
            let straight = (all[c] * much - less[c]) * parts[c];
            (with + straight * green * (is[c] - from[c] - straight), square + (straight * green) * (straight * green))
        });
        more = with / square;
    }
    [parts[0], parts[1], parts[2], more * 0.25].map(|v| (v * 32768.0).clamp(-32767.0, 32767.0) as i16)
}

/// What water that leans little is given of deep water, and of white, and the
/// color that lies over all where a list is, as they are shown.
fn colors(s: &Stage) -> Colors {
    let steps = |c: V3| {
        let [r, g, b] = shown(s, c).map(|v| (v * 32640.0) as i16);
        [r, g, b, 0]
    };
    let deep = s.c[2] * 0.94;
    // (So much of it that it goes into sixteen bits: see lanes/rainrings.c.)
    let mut deeper = as_shown(s, deep, [0.01, 0.03]);
    deeper[..3].iter_mut().for_each(|part| *part = (f32::from(*part) * (0.95 / 0.675 / 2.0)) as i16);
    Colors { deep: steps(deep), deeper, lighter: as_shown(s, v3(1.0, 1.0, 1.0), [0.02, 0.05]), over: steps(s.c[0]), covers: [0; 4] }
}

/// The sky for this frame, some of its rows worked out anew: each is what it
/// is halfway through the time that it is good for, whatever came before.
fn sky(s: &Stage) -> (Arc<[Vec<[u8; 4]>; 2]>, Colors, V2, f32) {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let (first, last) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let apart = APART.max((last.x - first.x + 2.0 * PAST) / (ACROSS - 2) as f32);
    let from = first - v2(PAST, PAST);
    let down = (((last.y - first.y + 2.0 * PAST) / apart) as usize + 2).min(ACROSS);
    let of = Of { own: s.own(1.0), colors: [s.c[1], s.c[0], s.c[2], s.c[3], s.c[4]], from, apart, down };
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.is_none() {
        keeping(&KEPT);
    }
    let empty = || vec![[0; 4]; ACROSS * down];
    let mut now = kept.take().filter(|kept| kept.of == of).unwrap_or_else(|| Kept { of, turns: vec![i64::MIN; down], grid: Arc::new([empty(), empty()]), colors: colors(s) });
    let [light, shown] = Arc::make_mut(&mut now.grid);
    for (n, was) in now.turns.iter_mut().enumerate() {
        let ahead = (n % 16) as f32 / 16.0;
        let turn = (s.time / LASTS + ahead).floor();
        if *was != turn as i64 {
            let places = n * ACROSS..(n + 1) * ACROSS;
            sky_row(s, &of, from.y + n as f32 * apart, (turn + 0.5 - ahead) * LASTS, &mut light[places.clone()], &mut shown[places]);
            *was = turn as i64;
        }
    }
    let of = (now.grid.clone(), now.colors, from, apart);
    *kept = Some(now);
    of
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    let (grid, mut colors, from, apart) = sky(s);
    let (first, last) = (s.to_sonora(0.0, 0.0) + 0.15 * s.pan, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + 0.15 * s.pan);
    let (mut drops, mut splashes, mut places) = (Vec::new(), Vec::new(), [[0.0; 16]; 4]);
    for i in 0..DROPS {
        let (at, since, heavy) = drop(i, t);
        // How near the screen comes to it, and how far it goes.
        let near = v2(max(max(first.x - at.x, at.x - last.x), 0.0), max(max(first.y - at.y, at.y - last.y), 0.0)).length();
        if near > PACE * since + BEFORE.max(26.0) {
            continue;
        }
        if let Some((drop, from, to)) = rings(at, since, heavy, step) {
            for (of, is) in places.iter_mut().zip([at.x, at.y, from, to]) {
                of[drops.len()] = is;
            }
            drops.push(drop);
        }
        if since <= 0.7 {
            splashes.push((at, since));
        }
    }
    let afloat = (0..PETALS).map(|i| {
        let f = i as f32;
        let h = hash22(v2(f + 2.0, 9.0 + s.seed.floor()));
        let c = v2(modf(900.0 * h.x + (1.6 + 1.3 * h.y) * t, 900.0) - 50.0, 30.0 + 390.0 * fract(h.y * 3.7 + 0.11 * f) + 6.0 * (0.21 * t + 4.0 * f).sin());
        let push = lean_at(c, t);
        let (turned, size) = (TAU * h.y, 12.0 + 4.0 * h.x);
        let part = |p: V2| turn(p, turned + 0.12 * (0.4 * t + f).sin() + 0.6 * push.x) * (LEAN / size);
        let whole = |p: V2| [p.x, p.y].map(|v| v as i16);
        let light = turn(v2(-0.5, -0.86), turned) * 32767.0;
        let (lies, reach) = (c + push * 9.0, size + 8.0);
        let corner = |by: f32| v2(max(by * lies.x - reach, by * c.x - 30.0), max(by * lies.y - reach, by * c.y - 30.0)) * by;
        Afloat {
            lies,
            across: part(v2(1.0, 0.0)),
            down: part(v2(0.0, 1.0)),
            from: corner(1.0),
            to: corner(-1.0),
            reach,
            size: (size / 16.0 * 32767.0) as i16,
            shadow: whole(turn(v2(2.0, 3.6), turned) * (LEAN / size)),
            light: whole(light),
        }
    }).collect();
    let most = VEIL * (1.0 - s.page[0]);
    if most > 0.0 {
        colors.covers = as_shown(s, s.c[0], [most, most]);
    }
    static LEFT: [Left<Vec<i16>>; 2] = [const { Left::new() }; 2];
    prepared(Frame {
        grid, colors, deep: four(s.c[2] * 0.94), over: four(s.c[0]), from, apart, drops, places, splashes, afloat,
        petals: OnceLock::new(), soft: Shared::new(&LEFT[0]), halves: Shared::new(&LEFT[1]), much: Default::default(),
    })
}

/// What there is along a petal, of which there is one kind for a style: narrow
/// where it was held, broad at the other end.
fn petals(s: &Stage) -> Arc<Petals> {
    static KEPT: Once<V3, Petals> = Once::new();
    KEPT.get(s.c[5], || petal(s.c[5]))
}

fn petal(last: V3) -> Petals {
    let along = |k: usize| (k as f32 + 0.5) / ALONG as f32;
    let wide = |v: f32| (1.02 * v.powf(0.62) * (1.0 - v * v * v).max(0.0).sqrt() * LEAN) as i16;
    let color = |v: f32| v3(1.0, 0.55, 0.67).mix(last, smoothstep(0.0, 0.4, v)).mix(v3(1.0, 0.93, 0.95), 0.8 * smoothstep(0.3, 1.0, v));
    Petals {
        look: (0..ALONG).map(|k| {
            let [r, g, b] = part14(color(along(k)));
            [r, g, b, wide(along(k))]
        }).collect(),
        wide: (0..ALONG).map(|k| wide(along(k))).collect(),
        over: (0..ALONG).map(|k| (32768.0 / 3.0 / (2.0 * along(k) + 0.35)) as i16).collect(),
    }
}

/// Which eights of a row a stretch of it is in, for points so far apart from
/// `x` on.
fn within(from: f32, to: f32, x: f32, step: f32, many: usize) -> Range<usize> {
    let from = (((from - x) / step - 0.5).max(0.0) as usize / 8).min(many);
    let to = (((to - x) / step + 1.5).max(0.0) as usize).div_ceil(8).min(many);
    from..to.max(from)
}

/// How far across from its middle a circle is, so far down.
fn chord(r: f32, y: f32) -> f32 {
    (r * r - y * y).max(0.0).sqrt()
}

/// A line of points: where the first is, how far apart they are, and how many
/// eights of them there are.
#[derive(Clone, Copy)]
struct Points {
    first: V2,
    step: f32,
    eights: usize,
}

impl Points {
    /// Where the first is in the sky.
    fn in_sky(self, frame: &Frame) -> (Even, i16) {
        let at = (self.first - frame.from) * (1.0 / frame.apart);
        (Even::place(f64::from(at.x), f64::from(self.step / frame.apart)), (at.y * 256.0) as i16)
    }

    /// What lies over all of it where a list is, and from which of them on.
    fn veil<'a>(self, s: &Stage, made: &'a OnceLock<(Vec<i16>, usize)>) -> (&'a [i16], usize) {
        let (most, x) = (VEIL * (1.0 - s.page[0]), self.first.x - 0.15 * s.pan.x);
        let made = made.get_or_init(|| {
            let n = 8 * self.eights;
            if most <= 0.0 {
                return (vec![0; n], n);
            }
            ((0..n).map(|i| (32767.0 * most * smoothstep(340.0, 470.0, x + i as f32 * self.step)) as i16).collect(), (((340.0 - x) / self.step).max(0.0) as usize).min(n))
        });
        (&made.0, made.1)
    }
}

/// A color as light, in four numbers.
fn four(c: V3) -> [i16; 4] {
    let [r, g, b] = part14(c);
    [r, g, b, 0]
}

/// Still water in a row: how it leans in the wind and how it is shown, at
/// every eighth point from the one eight before the first on. `n` is which row
/// it is, and `first` where it begins.
fn still(s: &Stage, frame: &Frame, first: V2, step: f32, n: i32, eights: usize, out: &mut Vec<i16>) {
    let places = whole(eights + 3);
    let at = |k: i32| {
        frame.soft.get((k + 1) as usize, |room| {
            let mut soft = room.unwrap_or_default();
            soft.resize(5 * places, 0);
            let along = Points { first: v2(first.x - 8.0 * step, first.y + (k * STILL - n) as f32 * step), step: 8.0 * step, eights: places / 8 };
            let (q, on) = (along.first, along.step);
            let mut calm = vec![0; places];
            noise_along(q * 0.008 + v2(0.05 * s.time, 0.05 * s.time), v2(on * 0.008, 0.0), &mut calm);
            let wave = [(v2(0.062, 0.031), -1.1, 0.0), (v2(-0.038, 0.071), -1.3, 2.0), (v2(0.117, -0.052), -1.9, 4.0)].map(|(k, pace, more)| {
                Even::new(f64::from(k.dot(q) + pace * s.time + more) / f64::from(TAU) * 65536.0, f64::from(k.x * on) / f64::from(TAU) * 65536.0)
            });
            eights::wind(&calm, &wave, &mut soft[..2 * places]);
            eights::still(s, &frame.water(), along.in_sky(frame), along.veil(s, &frame.much[2]).0, &mut soft);
            soft
        })
    };
    let k = n.div_euclid(STILL);
    out.resize(5 * places, 0);
    crate::eights::between([&at(k), &at(k + 1)], n.rem_euclid(STILL) as f32 / STILL as f32, out);
}

/// A row of every other point: how each is shown, and how the water leans.
fn halves(s: &Stage, frame: &Frame, first: V2, step: f32, n: i32, many: usize, made: Option<Vec<i16>>) -> Vec<i16> {
    let mut out = made.unwrap_or_default();
    out.resize(eights::long(many), 0);
    let points = Points { first: v2(first.x - EARLY as f32 * step, first.y), step: 2.0 * step, eights: many / 8 };
    ROOM.with(|Room { soft, kind, .. }| {
        still(s, frame, first, step, n, many / 4, soft);
        kind.clear();
        kind.resize(points.eights, 0);
        let lean = &mut out[3 * many..5 * many];
        eights::lean(soft, lean);
        for (drop, of) in frame.drops.iter().zip(eights::stretches(&frame.places, points.first, points.step, points.eights)) {
            for part in [of[0]..of[1], of[2]..of[3]] {
                let part = usize::from(part.start)..usize::from(part.end);
                if !part.is_empty() {
                    kind[part.clone()].fill(1);
                    eights::ring(&drop.rings, points.first - drop.at, points.step, close(points.step), part, lean);
                }
            }
        }
        eights::halves(&frame.grid[1], BENDS / frame.apart, &frame.colors, kind, soft, points.in_sky(frame), points.veil(s, &frame.much[1]), &mut out);
    });
    out
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let (points, step) = (row.rgba.len() / 4, row.step);
    let n = ((row.y - s.to_sonora(0.0, 0.0).y) / step).max(0.0) as i32;
    let q = v2(row.x, row.y) + 0.15 * s.pan;
    let along = Points { first: q, step, eights: points.div_ceil(8) };

    // Every other point of every other row: this one, or two before and after.
    let many = crate::eights::halves(points);
    let at = |k: i32| frame.halves.get((k + 1) as usize, |made| halves(s, frame, v2(q.x, q.y + (2 * k - n) as f32 * step), step, 2 * k, many, made));
    let rows: [Option<Arc<Vec<i16>>>; 4] = std::array::from_fn(|i| if n % 2 == 1 { Some(at(n / 2 + i as i32 - 1)) } else { (i == 0).then(|| at(n / 2)) });
    let rows: [&[i16]; 4] = std::array::from_fn(|i| rows[i].as_ref().map_or(&[][..], |row| row));
    let rows = if n % 2 == 1 { &rows[..] } else { &rows[..1] };
    ROOM.with(|Room { kind, between, col, .. }| {
        kind.clear();
        kind.resize(whole(along.eights), 0);
        let most = |k: usize| &rows[k][5 * many + EARLY / 8..];
        let strong = eights::strong(if n % 2 == 1 { [most(1), most(2)] } else { [most(0); 2] }, if step > FINE_ENOUGH { 0 } else { (STRONG * LEAN) as i16 }, kind);
        // Petals and splashes.
        let mut over: [Option<(&Afloat, Range<usize>)>; PETALS] = Default::default();
        for (petal, over) in frame.afloat.iter().zip(&mut over) {
            if q.y > petal.from.y && q.y < petal.to.y {
                let wide = chord(petal.reach, q.y - petal.lies.y);
                let eights = within(max(petal.lies.x - wide, petal.from.x), min(petal.lies.x + wide, petal.to.x), q.x, step, along.eights);
                kind[eights.clone()].fill(2);
                *over = Some((petal, eights));
            }
        }
        let splashes = || frame.splashes.iter().filter(|(at, _)| (q.y - at.y).abs() < 14.0).map(|(at, since)| (*at, *since, within(at.x - 14.0, at.x + 14.0, q.x, step, along.eights)));
        splashes().for_each(|(_, _, eights)| kind[eights].fill(2));
        let kind = &kind[..along.eights];
        crate::eights::from_halves(rows, many, kind, between, row.rgba);
        let marked = kind.contains(&2);
        if !strong && !marked {
            return;
        }

        // Where the water leans more, or has something on it, every point is
        // worked out.
        if marked {
            col.resize(4 * 8 * along.eights, 0);
        }
        let (water, veil) = (frame.water(), along.veil(s, &frame.much[0]));
        eights::row(s, &water, kind, rows, many, along.in_sky(frame), veil, col, row.rgba);
        if !marked {
            return;
        }
        for (at, since, eights) in splashes() {
            splash(s, q - at, step, since, eights, col);
        }
        for (petal, eights) in over.into_iter().flatten() {
            let at = petal.across * (q.x - petal.lies.x) + petal.down * (q.y - petal.lies.y);
            let of = |at: f32, on: f32| Even::near(at, on);
            let told = Petal { x: of(at.x, petal.across.x * step), y: of(at.y, petal.across.y * step), size: petal.size, shadow: petal.shadow, light: petal.light, none: 0 };
            eights::petal(&told, frame.petals.get_or_init(|| petals(s)), eights, col);
        }
        eights::last(s, &water, kind, veil, col, row.rgba);
    });
}

/// Where a drop has just gone in: a crown, and the bead that jumps up after
/// it. `e` is where the first point of the row is from it.
fn splash(s: &Stage, e: V2, step: f32, since: f32, eights: Range<usize>, col: &mut [i16]) {
    let n = col.len() / 4;
    let a = since / 0.3;
    let grown = min(a, 1.0);
    for i in 8 * eights.start..8 * eights.end {
        let e = v2(e.x + i as f32 * step, e.y);
        let r = e.length();
        if r > 14.0 {
            continue;
        }
        let crown = (r - 3.0 - 9.0 * grown.sqrt()).abs() - 1.1 * (1.0 - grown);
        let crown = 0.9 * smoothstep(0.8, -0.5, crown) * smoothstep(1.0, 0.7, a);
        let bead = r - 2.6 * (0.5 * TAU * clamp((since - 0.2) / 0.42, 0.0, 1.0)).sin();
        let bead = if since >= 0.2 { smoothstep(0.7, -0.4, bead) } else { 0.0 };
        let shine = s.c[2].mix(v3(1.0, 1.0, 1.0), smoothstep(1.5, -1.5, e.x + e.y));
        for (c, shine) in [shine.x, shine.y, shine.z].into_iter().enumerate() {
            let light = f32::from(col[c * n + i]) / 16384.0;
            let light = light + (1.0 - light) * crown;
            col[c * n + i] = ((light + (shine - light) * bead) * 16384.0) as i16;
        }
    }
}
