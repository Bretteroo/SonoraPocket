// SPDX-License-Identifier: AGPL-3.0-only

//! Rings of Saturn: the list lies in the rings, seen from over the planet's
//! pole, ringlet beside ringlet, each going round at its own pace; a gap in
//! them where a moon goes and draws waves in its shores, ghostly spokes, a
//! glitter in the ice, stars through what is thin, and the planet's long
//! shadow over it all.
//!
//! How far out and how far round each point is stays the same for good, and
//! is kept. What there is of ice, and its color, goes by how far out alone,
//! and is looked up. What moves is worked out in C at every point, eight at a
//! time (../../lanes/saturn.c): the clumps, which are noise that has gone as
//! far round as their ringlet has, the spokes, the waves, and the shadow. The
//! glitter is a list of the cells that have any, kept for each ringlet, of
//! which each frame has the few that are in view.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::eights::saturn::*;
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the rings, and how far out the arc of the list is.
const MIDDLE: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// How wide a ringlet is, and a cell that may glitter.
const RINGLET: f32 = 7.0;
const CELL: f32 = 2.4;
/// How far out there is anything of the rings.
const OUT: f32 = 1024.0;

/// A cell that glitters: which it is round its ringlet, of every 256, how
/// quickly it does, and from when on.
type Glint = (u16, f32, f32);

struct Glitter {
    /// By which cell it is out, of every 256.
    cells: Vec<Vec<Glint>>,
}

/// One that is in view: its middle, and what of a row's points it takes.
struct Lit {
    x: f32,
    y: f32,
    far: [u16; 2],
    about: u16,
    wide: u16,
    much: i16,
}

struct Frame {
    turn: Turn,
    ice: Arc<Ice>,
    lit: Vec<Lit>,
    bands: Bands,
}

/// What stays the same of a row: how far out and how far round each point
/// is, and the stars in it.
struct Places {
    far: Vec<u16>,
    about: Vec<u16>,
    stars: Vec<Speck>,
}

/// So many 65536ths of a turn.
fn turns(a: f64) -> i64 {
    (a * (65536.0 / std::f64::consts::TAU)).round() as i64
}

fn ringlets(r: f32) -> f32 {
    let at = |by: f32, y: f32| noise(v2(r * by, y));
    clamp(0.3 + 0.75 * at(0.011, 3.0) * (0.55 + 0.55 * at(0.052, 7.0)) + 0.34 * (at(0.21, 11.0) - 0.5) + 0.24 * (at(0.72, 15.0) - 0.5), 0.0, 1.0)
}

/// The ice in this style's colors, made once.
fn ice(stage: &Stage) -> Arc<Ice> {
    static KEPT: Mutex<Option<([V3; 6], Arc<Ice>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, ice)) = kept.as_ref().filter(|(c, _)| *c == stage.c) {
        return ice.clone();
    }
    let part = |v: f32| (v * 32768.0 + 0.5) as i16;
    let (mut all, mut much) = (Vec::new(), Vec::new());
    for n in 0..=8192 {
        let r = n as f32 / 8.0;
        let mut there = smoothstep(262.0, 300.0, r);
        there *= 1.0 - 0.85 * smoothstep(2.2, 1.2, (r - 806.0).abs()) - 0.5 * smoothstep(1.3, 0.6, (r - 446.0).abs());
        there *= smoothstep(1012.0, 1000.0, r) * mix(1.0, 0.35, smoothstep(520.0, 300.0, r));
        let ice = ringlets(r);
        // The light comes low over them, so half of every ringlet's edge is
        // bright.
        let edge = clamp((ringlets(r + 0.9) - ice) * 5.0, -0.5, 1.0);
        let hue = stage.c[2].mix(stage.c[1], smoothstep(0.25, 0.75, ice));
        let hue = hue.mix(stage.c[4], 0.35 * smoothstep(720.0, 960.0, r) * (1.0 - ice));
        let color = hue * (0.2 * there * ice * (1.0 + 0.8 * edge));
        all.push([part(color.x), part(color.y), part(color.z), part(0.12 * there * ice * max(edge, 0.0) * smoothstep(0.5, 0.9, ice))]);
        much.push(part(there * ice).max(0));
    }
    let new = Arc::new(Ice { ice: all, much });
    if kept.replace((stage.c, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

/// The waves the moon draws in the shores of the gap.
fn waves() -> &'static Waves {
    static KEPT: OnceLock<Waves> = OnceLock::new();
    KEPT.get_or_init(|| {
        let wave = |inner: bool, n: usize| {
            let past = (n as f32 - BEFORE as f32) * 4.0 * TAU / 65536.0;
            if n == 0 || n == WAVES - 1 {
                return 0;
            }
            let high = if inner {
                (past * 92.0).sin() * (-max(past, 0.0) * 6.5).exp() * smoothstep(-0.004, 0.02, past)
            } else {
                (past * 74.0).sin() * (min(past, 0.0) * 5.5).exp() * smoothstep(0.004, -0.02, past)
            };
            (4.6 * 4096.0 * high) as i16
        };
        let dying = |n: usize| {
            let r = n as f32 / 4.0;
            let from = if r < 655.0 { r - 638.0 } else { 672.0 - r };
            ((from / 20.0).exp() * 8192.0) as i16
        };
        Waves {
            waves: (0..WAVES).map(|n| wave(true, n)).chain((0..WAVES).map(|n| wave(false, n))).collect(),
            dying: (WAVED.start..=WAVED.end).map(dying).collect(),
        }
    })
}

/// Which cells of the ice glitter.
fn glitter() -> &'static Glitter {
    static KEPT: OnceLock<Glitter> = OnceLock::new();
    KEPT.get_or_init(|| {
        let cell = |y: usize| {
            let all = (0..256).filter(move |&x| hash2(v2(x as f32, y as f32)) >= 0.988);
            all.map(|x| (x as u16, 1.0 + 2.0 * hash2(v2(x as f32 + 3.0, y as f32 + 3.0)), 40.0 * hash2(v2(x as f32 + 7.0, y as f32 + 7.0)))).collect()
        };
        Glitter { cells: (0..256).map(cell).collect() }
    })
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let turned = 0.03 * f64::from(stage.mv[1]);
    let gone = |n: usize| {
        let mine = (n as f64 + 0.5) * f64::from(RINGLET);
        turns(0.012 * t * (f64::from(ARC) / mine.max(60.0)).powf(1.5) + turned) as u16
    };
    let gone: Vec<u16> = (0..(OUT / RINGLET) as usize + 1).map(gone).collect();
    let moon = (0.02 * t + turned + 3.0).rem_euclid(1.5) as f32 - 0.75;
    let sun = 0.42 + 0.16 * (stage.time * 0.017).sin();
    let part = |v: f32, one: f32| (v * one).round().clamp(-32768.0, 32767.0) as i16;
    let of = |c: V3, one: f32| [part(c.x, one), part(c.y, one), part(c.z, one)];
    let turn = Turn {
        spokes: [((0.012 * t + turned) * 17.0 * 256.0).round() as i64 as i16 as i32, ((2.0 + t * 0.03) * 256.0).round() as i64 as i16 as i32],
        moon: turns(f64::from(moon)) as i32,
        stir: part(1.0 + 0.4 * stage.mv[3], 16384.0) as i32,
        ground: of(stage.c[0], 16384.0),
        glint: of(stage.c[3], 32768.0),
        way: [-sun.cos(), sun.sin()],
        middle: [MIDDLE.x, MIDDLE.y],
        moon_at: [MIDDLE.x - 655.0 * moon.cos(), MIDDLE.y - 655.0 * moon.sin()],
        gone,
    };
    let lit = lit(stage, &turn.gone);
    let bands = Bands::sort(stage, 4.0, lit.iter().map(|l| (l.y - 2.0, l.y + 2.0)));
    prepared(Frame { ice: ice(stage), turn, lit, bands })
}

/// The cells in view that glitter now.
fn lit(stage: &Stage, gone: &[u16]) -> Vec<Lit> {
    let (from, to) = (stage.to_sonora(0.0, 0.0) - MIDDLE, stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32) - MIDDLE);
    let glitter = glitter();
    let mut all = Vec::with_capacity(600);
    let first = max(262.0, if to.x < 0.0 { -to.x } else { 0.0 });
    let far = min(1012.0, v2(max(-from.x, to.x), max(-from.y, to.y)).length());
    for n in (first / CELL) as usize..(far / CELL) as usize + 1 {
        let (low, high) = (n as f32 * CELL, (n + 1) as f32 * CELL);
        // Which part of the way round is in view, this far out.
        let up = |y: f32| clamp(y / low, -1.0, 1.0).asin();
        let (above, below) = (up(from.y), up(to.y));
        for ringlet in (low / RINGLET) as usize..=((high - 0.001) / RINGLET) as usize {
            let mine = (ringlet as f32 + 0.5) * RINGLET;
            let gone = f32::from(gone[ringlet]) * (TAU / 65536.0);
            let (low, high) = (max(low, ringlet as f32 * RINGLET), min(high, (ringlet + 1) as f32 * RINGLET));
            let each = CELL / mine;
            // Once round, and what is left of the first round.
            for round in [0.0, TAU] {
                let begin = max(gone + above - round, 0.0);
                let end = min(gone + below - round, TAU);
                if begin >= end {
                    continue;
                }
                let (begin, end) = ((begin / each) as i32, (end / each) as i32);
                for &(x, quick, when) in &glitter.cells[n & 255] {
                    let mut at = begin + ((x as i32 - begin) & 255);
                    while at <= end {
                        let glow = 0.5 + 0.5 * (stage.time * quick + when).sin();
                        let much = 0.4 * glow * glow * glow;
                        let a = (at as f32 + 0.5) * each - gone + round;
                        let r = 0.5 * (low + high);
                        let (x, y) = (-r * a.cos(), r * a.sin());
                        if much > 0.004 && x > from.x - 2.0 && x < to.x + 2.0 {
                            let begins = (at as f32 * each * (65536.0 / TAU)) as u16;
                            all.push(Lit {
                                x: x + MIDDLE.x,
                                y: y + MIDDLE.y,
                                far: [(low * 64.0).ceil() as u16, (high * 64.0).ceil().min(65535.0) as u16],
                                about: begins.wrapping_sub((gone * (65536.0 / TAU)) as u16),
                                wide: (each * (65536.0 / TAU)) as u16,
                                much: (much * 16384.0) as i16,
                            });
                        }
                        at += 256;
                    }
                }
            }
        }
    }
    all
}

/// Where a row's points are in the rings, and the stars in it.
fn places(row: &Row) -> Places {
    let many = whole(row.rgba.len() / 4);
    let d = |i: usize| v2(row.x + i as f32 * row.step, row.y) - MIDDLE;
    let far = (0..many).map(|i| (d(i).length() * 64.0).round().min(65535.0) as u16).collect();
    let about = (0..many).map(|i| turns(f64::from(d(i).y.atan2(-d(i).x))) as u16).collect();
    let mut stars = Vec::new();
    for i in 0..row.rgba.len() / 4 {
        let g = v2(row.x + i as f32 * row.step, row.y) * (1.0 / 9.0);
        let cell = g.floor();
        let h = hash22(cell);
        if h.x >= 0.9 {
            let near = smoothstep(0.14, 0.0, (g - cell - (hash22(cell + 5.0) * 0.6 + 0.2)).length());
            let much = (0.5 * h.y * near * 16384.0) as i16;
            if much > 0 {
                stars.push(Speck { at: i as u16, much });
            }
        }
    }
    Places { far, about, stars }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PLACES: Rows<(), Places> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let places = PLACES.get(stage, row, (), || places(row));
    let mut glitter = Vec::new();
    for lit in frame.bands.at(row.y).iter().map(|&n| &frame.lit[n as usize]) {
        let from = max((lit.x - 2.0 - row.x) / row.step, 0.0) as usize;
        let to = (max((lit.x + 2.0 - row.x) / row.step + 1.0, 0.0) as usize).min(row.rgba.len() / 4);
        for i in from..to {
            if (lit.far[0]..lit.far[1]).contains(&places.far[i]) && places.about[i].wrapping_sub(lit.about) < lit.wide {
                glitter.push(Speck { at: i as u16, much: lit.much });
            }
        }
    }
    crate::eights::saturn::row(stage, &frame.turn, &frame.ice, waves(), (&places.far, &places.about), [&places.stars, &glitter], row);
}
