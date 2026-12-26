// SPDX-License-Identifier: AGPL-3.0-only

//! Moon jellies: six of them rise through dark water in strokes, their bells
//! closing and opening, with threads and frilled arms trailing from them, in
//! shafts of light from the surface and among motes that sink.
//!
//! How deep the water is stays the same, and is kept by the row. The shafts
//! go by one number, across and a little down, and are worked out along it
//! once a frame; so is the light about the jellies, at every fourth point of
//! every fourth row. Where each thread crosses each row is found once a frame
//! too, by following it down in short straight pieces. The rest is worked out
//! in C (../../lanes/jellies.c) where a jelly is, eight points at a time, in
//! how much there is of each of three colors, which the water is then given.

use std::f64::consts::TAU as TURN;
use std::sync::LazyLock;

use crate::along;
use crate::eights::jellies::{ARMS, Arms, BODY, CANALS, DOME, DYING, HEM, Jelly, OVER, OnRow, RIM, RING, RINGS, ROUND, Shapes, THREAD, THREADS, Thread, Water};
use crate::eights::{self, Mote, Rows, whole};
use crate::glsl::*;
use crate::paint::Bands;
use crate::stage::H;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const JELLIES: usize = 6;
/// How large the cells are that may have a mote, and how far a mote reaches.
const CELL: f32 = 34.0;
const MOTE: f32 = 0.05 * CELL;
/// How far above its hem a thread is followed from: it is seen only below, but
/// a row that leans may meet the one before the other.
const ABOVE: f32 = 0.5;

/// A jelly in this frame.
struct Drifting {
    jelly: Jelly,
    arms: Arms,
    /// Where its threads cross each row they come to, from one row on.
    first: usize,
    threads: Vec<[Thread; THREADS]>,
}

struct Frame {
    jellies: Vec<Drifting>,
    /// The shafts, from the first point of a row at no height on.
    shafts: Vec<i16>,
    /// The light about the jellies, at every fourth point of every fourth row,
    /// and how many points that is across.
    glow: Vec<i16>,
    wide: usize,
    motes: Vec<V2>,
    bands: Bands,
    /// How bright each mote is.
    bright: Vec<f32>,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 16384.0).round() as i16)
}

/// How far down a bell's hem hangs, so far across it (when it is open).
fn hem(x: f32) -> f32 {
    0.1 * (1.0 - x * x) + 0.02 * (x * 24.0).cos()
}

static SHAPES: LazyLock<Shapes> = LazyLock::new(|| {
    let table = |many: usize, of: &dyn Fn(f32) -> f32| (0..many).map(|n| part(of(n as f32))).collect::<Vec<i16>>();
    let pairs = |many: usize, of: &dyn Fn(f32) -> [f32; 2]| (0..many).map(|n| of(n as f32).map(part)).collect::<Vec<[i16; 2]>>();
    Shapes {
        dome: pairs(DOME, &|n| {
            let far = ((n + 0.5) / 2048.0).sqrt();
            [min(far, 1.0).powi(5), (far - 1.0) * 0.8]
        }),
        hem: table(HEM, &|n| 0.5 * hem((n + 0.5) / 1024.0)),
        round: table(ROUND, &|n| 0.125 / max(1.0 - ((n + 0.5) / 1024.0).powi(2), 0.02).sqrt()),
        canals: table(CANALS, &|n| 0.5 + 0.5 * (min(n / 1024.0, 1.0).asin() * 13.0).cos()),
        body: pairs(BODY, &|n| {
            let down = (n + 0.5) / 512.0 - 2.0;
            [0.1 + 0.1 * smoothstep(-0.35, 0.05, down), 0.09 * smoothstep(-0.8, 0.0, down)]
        }),
        rim: table(RIM, &|n| 0.35 * (-((n + 0.5) / 4096.0 / 0.02).powi(2)).exp()),
        ring: pairs(RING, &|n| {
            let off = (((n + 0.5) / 4096.0).sqrt() - 0.15).abs();
            if n as usize == RING - 1 { [0.0, 0.0] } else { [0.3 * (-off * off / 0.0026).exp(), 0.13 * (-off / 0.1).exp()] }
        }),
        over: table(OVER, &|n| 512.0 / 32768.0 / ((n + 0.5) / 32768.0).sqrt()),
        thread: pairs(THREAD, &|n| {
            let off = n / 32.0;
            let line = (-off * off / 0.9).exp();
            if n as usize == THREAD - 1 { [0.0, 0.0] } else { [3.0 * (0.27 * line + 0.05 * (-off / 4.0).exp()), line] }
        }),
        dying: table(DYING, &|n| (-((n + 0.5) / 128.0).sqrt()).exp()),
    }
});

/// What is left of an angle that has gone round many times, `by` a second.
fn gone(stage: &Stage, by: f64) -> f32 {
    ((f64::from(stage.time) * by) % TURN) as f32
}

fn jelly(stage: &Stage, n: usize, glow: &mut [i16], wide: usize) -> Option<Drifting> {
    let (k, t) = (n as f32, stage.time);
    let h = hash22(v2(k, 7.0 + stage.seed.floor()));
    let near = k / 5.0;
    let size = 21.0 + 60.0 * near * near + 10.0 * h.x;
    let beat = t * (1.35 - 0.6 * near) + 9.0 * h.y;
    let span = H + 6.0 * size;
    // It rises in strokes: quicker as the bell closes, then gliding.
    let rise = t * (5.0 + 8.0 * near) + 0.13 * size * (beat - 1.2).sin() + h.x * span;
    let at = v2(modf(0.618 * k + 0.33, 1.0) * 720.0 + 40.0 + 26.0 * (t * 0.09 + 5.0 * h.y).sin(), H + 1.3 * size - modf(rise, span)) + (0.1 + 0.55 * near) * stage.pan;
    let (s, c) = (0.24 * (t * 0.11 + 6.0 * h.x).sin() + 0.1).sin_cos();
    let bright = (0.35 + 0.65 * near) * (1.0 + 0.5 * stage.mv[3]);
    let (from, one) = (stage.to_sonora(0.5, 0.5), stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0));

    // The light about it, as far as there is any.
    let dies = 1.3 * size;
    let (much, far) = (0.05 * bright, 7.9 * dies);
    for (row, out) in glow.chunks_exact_mut(wide).enumerate() {
        let down = from.y + (4 * row) as f32 * one.y - 0.5 * one.y - at.y;
        if down.abs() >= far {
            continue;
        }
        let across = |x: f32| ((x - from.x) / (4.0 * one.x)).clamp(0.0, wide as f32) as usize;
        let (first, last) = (across(at.x - far) / 8 * 8, whole(across(at.x + far)).min(wide));
        if first < last {
            let aside = from.x + (4 * first) as f32 * one.x - at.x;
            eights::jellies::glow(&SHAPES, (aside / dies, 4.0 * one.x / dies), down / dies, much, &mut out[first..last]);
        }
    }

    // Where a place in it is on the screen; and whether any of it is there.
    let to = |x: f32, y: f32| at + size * v2(c * x - s * y, s * x + c * y);
    let corners = [to(-1.7, -1.25), to(1.7, -1.25), to(-1.7, 4.2), to(1.7, 4.2)];
    let (low, high) = corners.iter().fold((corners[0], corners[0]), |(low, high), &corner| (low.min(corner), high.max(corner)));
    let last = stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32);
    if high.x < from.x - one.x || high.y < 0.0 || low.x > last.x || low.y > last.y {
        return None;
    }

    let shut = 0.5 + 0.5 * beat.sin();
    let shut = shut * shut;
    let (wide, tall) = (1.04 - 0.24 * shut, 0.72 + 0.24 * shut);
    let jelly = Jelly {
        at: [(-c * at.x - s * at.y) / size, (s * at.x - c * at.y) / size],
        across: [c / size, -s / size],
        down: [s / size, c / size],
        size,
        wide,
        tall,
        shut: (0.05 * shut * 16384.0) as i16,
        light: (bright * 8192.0) as i16,
        spark: (bright * 0.2 * 16384.0) as i16,
        ring: std::array::from_fn::<_, RINGS, _>(|i| {
            let (s, c) = (0.785 + 1.5708 * i as f32 + 0.4 * (t * 0.05 + k).sin()).sin_cos();
            [(0.3 * c * wide * 16384.0) as i16, ((-0.33 * tall + 0.1 * s) * 16384.0) as i16, part(c), part(-s)]
        }),
    };

    // The threads from its hem, each its own length, and the waves that run
    // down them.
    let len = 2.3 + 1.2 * hash1(k + 2.0);
    let rows = |y: f32| (y - from.y) / one.y;
    let first = max(rows(min(to(-1.7, -ABOVE - 0.2).y, to(1.7, -ABOVE - 0.2).y)), 0.0) as usize;
    let end = (max(rows(max(to(-1.7, len + 0.2).y, to(1.7, len + 0.2).y)) + 1.0, 0.0) as usize).min(stage.screen.1 as usize);
    let mut threads = vec![[Thread::default(); THREADS]; end.saturating_sub(first)];
    let apart = 0.4 / size.sqrt();
    let turning = gone(stage, 1.5) + 0.5 * beat;
    let swing = 0.05 * (0.31 * t + k).sin();
    for i in 0..THREADS {
        let f = i as f32 / 8.0 * 2.0 - 1.0;
        let mine = len * (0.6 + 0.4 * hash1(i as f32 + 9.0 * k));
        let steps = ((min(mine, len) + ABOVE) / apart) as usize + 2;
        // (The sine of an angle that goes on evenly is had by turning it.)
        let (mut sine, mut cosine) = (-3.0 * ABOVE - turning + 2.4 * i as f32 + k).sin_cos();
        let (on_sine, on_cosine) = (3.0 * apart).sin_cos();
        let mut was: Option<(f32, [f32; 5])> = None;
        for step in 0..steps {
            let y = step as f32 * apart - ABOVE;
            let waves = 0.02 + 0.075 * y;
            let x = 0.93 * wide * f * (1.0 - 0.1 * y) + waves * sine + swing * y * y;
            let slope = -0.093 * wide * f + 0.075 * sine + 3.0 * waves * cosine + 2.0 * swing * y;
            (sine, cosine) = (sine * on_cosine + cosine * on_sine, cosine * on_cosine - sine * on_sine);
            let much = bright * smoothstep(len, 0.2, y) * smoothstep(1.0, 0.55, y / mine);
            let red = clamp(0.35 * y, 0.0, 1.0);
            let row = rows(to(x, y + 0.5 * (hem(x / wide) + 0.05 * shut)).y);
            let here = [x, y, slope, much, red];
            if let Some((above, there)) = was {
                let over = 1.0 / max(row - above, 1e-3);
                // (The rows after the one before, as far as this one.)
                for n in max(above.floor() + 1.0, first as f32) as usize..max(row.floor() + 1.0, 0.0) as usize {
                    let Some(at) = threads.get_mut(n - first) else { break };
                    let on = (n as f32 - above) * over;
                    let [x, y, slope, much, red]: [f32; 5] = std::array::from_fn(|i| mix(there[i], here[i], on));
                    at[i] = Thread {
                        x: (x * 16384.0) as i16,
                        y: (y * 4096.0) as i16,
                        slope: (slope * 16384.0) as i16,
                        blue: (much * (1.0 - red) * (8192.0 / 3.0)) as i16,
                        red: (much * red * (8192.0 / 3.0)) as i16,
                        spark: (much * (0.05 * 0.2 * 16384.0)) as i16,
                    };
                }
            }
            was = Some((row, here));
        }
    }

    // The frilled arms under its middle.
    let apart = 4.0 * size;
    let steps = (1.78 * apart) as usize + 2;
    let mut all = Vec::with_capacity(ARMS * steps);
    for i in 0..ARMS {
        let f = i as f32 - 1.0;
        let down = |n: usize| n as f32 / apart - 0.02;
        let mut bow: Vec<f32> = (0..steps).map(|n| 2.1 * down(n) - gone(stage, 1.1) + 1.9 * f + k).collect();
        let mut frill: Vec<f32> = (0..steps).map(|n| 19.0 * down(n) - gone(stage, 2.0) + 3.0 * f).collect();
        along::sin(&mut bow);
        along::sin(&mut frill);
        all.extend((0..steps).map(|n| {
            let y = down(n);
            let middle = 0.15 * f + 0.1 * (0.3 + y) * bow[n];
            let wide = 0.1 * smoothstep(1.75, 0.0, y) * (1.0 + 0.45 * frill[n]);
            [(middle * 16384.0) as i16, (wide * 16384.0) as i16, part(smoothstep(1.75, 0.7, y)), 0]
        }));
    }
    Some(Drifting { jelly, arms: Arms { all, apart }, first, threads })
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let (from, one) = (stage.to_sonora(0.5, 0.0), stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0));
    let (across, down) = (whole(stage.screen.0 as usize), stage.screen.1 as usize);
    let wide = whole(across / 4 + 1);
    let mut glow = vec![0; (down / 4 + 2) * wide];
    let jellies = (0..JELLIES).filter_map(|n| jelly(stage, n, &mut glow, wide)).collect();

    // Light comes down from the surface in shafts that waver.
    let many = whole(across + (0.55 * H / one.x) as usize + 3);
    let (mut one_, mut other) = (vec![0; many], vec![0; many]);
    let (slant, on) = (from.x / 140.0, one.x / 140.0);
    eights::noise(v2(slant + t * 0.05, t * 0.09), v2(on, 0.0), &mut one_);
    eights::noise(v2(slant * 2.7 - t * 0.07, 3.0 + t * 0.05), v2(on * 2.7, 0.0), &mut other);
    let over = 1.0 / (eights::ALL_NOISE * eights::ALL_NOISE);
    let shafts = one_.iter().zip(&other).map(|(&a, &b)| part(smoothstep(0.2, 0.7, f32::from(a) * f32::from(b) * over))).collect();

    // Motes in the water, sinking.
    let moved = v2(8.0 * (t * 0.13).sin(), -4.0 * t) + 0.3 * stage.pan;
    let (low, high) = ((stage.to_sonora(0.0, 0.0) + moved) / CELL, (stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32) + moved) / CELL);
    let (mut motes, mut bright) = (Vec::new(), Vec::new());
    for y in low.y.floor() as i32..=high.y.floor() as i32 {
        for x in low.x.floor() as i32..=high.x.floor() as i32 {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell + 3.0);
            if h.x >= 0.6 {
                motes.push((cell + 0.2 + 0.6 * hash22(cell + 11.0)) * CELL - moved);
                bright.push(0.13 * h.y);
            }
        }
    }
    let bands = Bands::sort(stage, 8.0, motes.iter().map(|at| (at.y - MOTE, at.y + MOTE)));
    prepared(Frame { jellies, shafts, glow, wide, motes, bands, bright })
}

/// Which blocks of eight of a row's points a bell comes into.
fn blocks(jelly: &Jelly, row: &Row, many: usize) -> std::ops::Range<usize> {
    let past = 1.4 / jelly.size;
    let sides = [(jelly.wide * (1.0 + past), -jelly.wide * (1.0 + past)), (0.17 + past, -jelly.tall * (1.0 + past))];
    let (mut from, mut to) = (row.x, row.x + many as f32 * row.step);
    for (n, (most, least)) in sides.into_iter().enumerate() {
        let at = jelly.at[n] + jelly.down[n] * row.y;
        let on = jelly.across[n];
        if on.abs() < 1e-7 {
            if at > most || at < least {
                return 0..0;
            }
            continue;
        }
        let (a, b) = ((most - at) / on, (least - at) / on);
        (from, to) = (max(from, min(a, b)), min(to, max(a, b)));
    }
    if from >= to {
        return 0..0;
    }
    let block = |x: f32| ((x - row.x) / row.step) as usize / 8;
    block(from)..(block(to) + 1).min(many / 8)
}

pub fn row(stage: &Stage, row: &mut Row) {
    static DAY: Rows<(), Vec<i16>> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let c = &stage.c;
    let many = whole(row.rgba.len() / 4);
    // How much of the light from above there is left: it never changes.
    let day = DAY.get(stage, row, (), || {
        let of = |n: usize| 1.0 - smoothstep(-0.25, 0.85, row.y / H + 0.12 * ((row.x + (8 * n) as f32 * row.step) * 0.004 + 1.0).sin());
        (0..=many / 8).map(|n| part(of(n))).collect()
    });

    let n = (row.y / (stage.to_sonora(0.0, 1.0).y - stage.to_sonora(0.0, 0.0).y)) as usize;
    let jellies: Vec<OnRow> = frame.jellies.iter().filter_map(|Drifting { jelly, arms, first, threads }| {
        let bell = blocks(jelly, row, many);
        let threads = n.checked_sub(*first).and_then(|n| threads.get(n));
        (!bell.is_empty() || threads.is_some()).then_some(OnRow { jelly, arms, bell, threads })
    }).collect();

    let mut motes = Vec::new();
    for &n in frame.bands.at(row.y) {
        let at = frame.motes[n as usize];
        let down = row.y - at.y;
        if down.abs() >= MOTE {
            continue;
        }
        let first = max((at.x - MOTE - row.x) / row.step, 0.0) as usize;
        for i in first..many.min(first + 6) {
            let across = row.x + i as f32 * row.step - at.x;
            let much = frame.bright[n as usize] * smoothstep(MOTE, 0.0, (across * across + down * down).sqrt());
            if much > 0.0 {
                motes.push(Mote { at: i as u16, much: (much * 16384.0) as i16 });
            }
        }
    }

    let past = 0.55 * row.y / row.step;
    let fourth = (n as f32 + 0.5) / 4.0;
    let above = fourth as usize * frame.wide;
    let water = Water {
        day: &day,
        shafts: &frame.shafts[(past as usize).min(frame.shafts.len() - many - 1)..],
        on: fract(past),
        much: 0.75 * smoothstep(0.95, 0.0, row.y / H),
        glow: [&frame.glow[above..above + frame.wide], &frame.glow[above + frame.wide..above + 2 * frame.wide]],
        between: fract(fourth),
        deep: light(c[0]),
        more: light(c[1] - c[0]),
        first: light(c[1]),
        color: [c[2], c[3], c[4]].map(|c| [c.x, c.y, c.z].map(part)),
    };
    eights::jellies::row(stage, &SHAPES, &water, &jellies, &motes, row);
}
