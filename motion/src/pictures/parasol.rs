// SPDX-License-Identifier: AGPL-3.0-only

//! An oiled paper parasol, seen from under it: panels of paper between thin
//! split ribs, painted with rings and a wreath of flowers, turning slowly
//! about the wheel's middle, with the sun and the leaves of a tree behind it.
//!
//! How far out a point is and how far round never change, so each row keeps
//! both for every eighth of its points; between those they are as good as
//! even. The parasol's turn is added to the one, and what is painted on it
//! goes by the two: the rings by a table, the flowers and the ribs worked out
//! where they are. The light through the leaves goes by the screen, and is
//! worked out once a frame at every fourth point of every fourth row. All of
//! it is put together in C (../../lanes/parasol.c), eight points at a time.

use std::f64::consts::TAU as TURN;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::eights::parasol::{BAR, CANE, Colors, Flower, LEAF, Light, PAPER, PETALS, Painted, Panels, Place, Places, ROOT, Turned};
use crate::eights::{self, Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel, which the parasol turns about.
const WHEEL: V2 = v2(988.25, 263.75);
const RIBS: f64 = 104.0;
/// How many panels, and how many flowers, there are to one round of angle.
const PANELS: f64 = RIBS / TURN;
const FLOWERS: f64 = 735.0 / 74.0;

struct Frame {
    turned: Turned,
    /// The light on the paper and through it, at every fourth point of every
    /// fourth row, and how many points that is across.
    bright: Vec<i16>,
    warm: Vec<i16>,
    wide: usize,
    /// How much of each point of a row gives way to the page.
    page: Vec<i16>,
    colors: Colors,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

/// What is painted on the paper, so far out: how much of it is the second
/// color, and the third.
fn paper(r: f32) -> [f32; 2] {
    let ring = |far: f32| smoothstep(1.2, -1.2, far);
    let mut of = [0.0, 0.0];
    let mut paint = |with: [f32; 2], much: f32| of = [mix(of[0], with[0], much), mix(of[1], with[1], much)];
    paint([1.0, 0.0], ring((r - 735.0).abs() - 62.0));
    paint([0.0, 1.0], ring((r - 664.0).abs() - 5.0) + ring((r - 807.0).abs() - 5.0));
    paint([0.0, 1.0], ring((r - 480.0).abs() - 2.6) + ring((r - 470.0).abs() - 1.4));
    paint([0.65, 0.0], ring(r - 296.0));
    paint([0.0, 1.0], ring((r - 300.0).abs() - 3.2));
    paint([0.45, 0.0], ring(896.0 - r));
    of
}

static PAINTED: LazyLock<Painted> = LazyLock::new(|| {
    let paper: Vec<[i16; 2]> = (0..PAPER).map(|n| paper((n as f32 + 0.25) / 16.0).map(part)).collect();
    let same = (0..256).map(|n| {
        let from = 64 * n;
        let on = paper[from..].iter().take_while(|&&of| of == paper[from] && of[1] == 0).count();
        if on == 0 { 0 } else { (2 * (from + on) - 1) as i16 }
    }).collect();
    let pairs = |many: usize, of: &dyn Fn(f32) -> [f32; 2]| (0..many).map(|n| of(n as f32).map(part)).collect::<Vec<[i16; 2]>>();
    Painted {
        same,
        over: (0..256).map(|n| part(2.0 / (1.9 + 0.0016 * (4.0 * n as f32 + 2.0)))).collect(),
        bar: (0..BAR).map(|n| {
            let r = 554.0 + n as f32 / 32.0;
            part(smoothstep(1.2, -1.2, (r - 557.0).abs() - 1.6) * smoothstep(560.0, 556.0, r))
        }).collect(),
        root: pairs(ROOT, &|n| {
            let far = (n / 32768.0).sqrt();
            [far, min(1.0 / max(far, 1e-3), 20.0) / 32.0]
        }),
        petals: pairs(PETALS, &|n| {
            let open = (n + 0.5) / PETALS as f32;
            [0.72 + 0.28 * open.powf(0.3), open.sqrt()]
        }),
        leaf: (0..LEAF).map(|n| part(smoothstep(0.02, -0.02, (n as f32 / 32768.0).sqrt() - 0.15))).collect(),
        paper,
    }
});

/// How near the sun is, at every fourth point of every fourth row.
fn sun(stage: &Stage, wide: usize, high: usize) -> Arc<Vec<i16>> {
    type Kept = Option<((u32, u32), Arc<Vec<i16>>)>;
    static SUN: Mutex<Kept> = Mutex::new(None);
    let mut kept = SUN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, sun)) = kept.as_ref().filter(|(screen, _)| *screen == stage.screen) {
        return sun.clone();
    }
    let all: Vec<i16> = (0..high * wide).map(|n| {
        let p = stage.to_sonora((4 * (n % wide)) as f32 + 0.5, (4 * (n / wide)) as f32 + 0.5);
        part((-((p - v2(430.0, 110.0)) / v2(420.0, 330.0)).length()).exp())
    }).collect();
    let all = Arc::new(all);
    if kept.replace((stage.screen, all.clone())).is_none() {
        keeping(&SUN);
    }
    all
}

/// So many panels from one on: the same for as long as those are in sight.
fn panels(first: i64, many: i64) -> Arc<Panels> {
    type Kept = Option<((i64, i64), Arc<Panels>)>;
    static PANELS: Mutex<Kept> = Mutex::new(None);
    let mut kept = PANELS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, panels)) = kept.as_ref().filter(|(of, _)| *of == (first, many)) {
        return panels.clone();
    }
    let own: Vec<f32> = (first..first + many).map(|k| hash1(k.rem_euclid(RIBS as i64) as f32 + 3.0)).collect();
    let mut cane = vec![0; many as usize * CANE];
    for (k, cane) in (first..).zip(cane.chunks_exact_mut(CANE)) {
        eights::noise(v2(0.05, k.rem_euclid(256) as f32), v2(0.1, 0.0), cane);
        for of in cane {
            *of = part((0.97 + 0.06 * (f32::from(*of) / eights::ALL_NOISE)) / 1.03);
        }
    }
    let panels = Arc::new(Panels {
        own: own.iter().map(|own| part((0.96 + 0.05 * own) / 1.01)).collect(),
        knots: own.iter().map(|own| ((60.0 * own - 75.0) * 32.0).round() as i16).collect(),
        cane,
    });
    if kept.replace(((first, many), panels.clone())).is_none() {
        keeping(&PANELS);
    }
    panels
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let turn = 0.0075 * f64::from(t) + 0.045 * f64::from(stage.mv[1]);
    let (corner, last) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    // The angles there are on the screen: most of them at its right edge.
    let aside = f64::from(max(WHEEL.x - last.x, 1.0));
    let (low, high) = (f64::from(corner.y - WHEEL.y).atan2(aside), f64::from(last.y - WHEEL.y).atan2(aside));

    // Its panels in sight, from an even one on.
    let first = (((low + turn) * PANELS).floor() as i64 - 2).div_euclid(2) * 2;
    let panels = panels(first, ((high - low) * PANELS) as i64 + 6);

    // Its flowers in sight, each with a leaf.
    let bloom = ((low + turn) * FLOWERS).floor() as i64 - 1;
    let flowers = (bloom..bloom + ((high - low) * FLOWERS) as i64 + 4).map(|n| {
        let h = hash22(v2(n.rem_euclid(62) as f32, 9.0));
        let (sin, cos) = (6.0 * h.x).sin_cos();
        Flower { x: part(0.2 * (h.x - 0.5)), y: part(0.36 * (h.y - 0.5)), cos: part(cos), sin: part(sin), size: part(0.25 + 0.07 * h.y), side: part(if h.y > 0.5 { 0.24 } else { -0.24 }) }
    }).collect();

    // (Each comes round after so many, and only where in that it is counts.)
    let whole_ = |at: f64| (at * 65536.0).round() as i64 as i32;
    let fiber = |by: f64| (((turn * by).rem_euclid(256.0)) * 256.0).round() as i32;
    let turned = Turned {
        turn: whole_((turn * PANELS - first as f64) / 2.0),
        fibers: [fiber(210.0), fiber(90.0)],
        bloom: whole_(turn * FLOWERS - bloom as f64),
        panels,
        flowers,
    };

    // The sun on the far side, and between it and the paper the leaves of a
    // tree, in and out of focus.
    let (across, down) = (whole(stage.screen.0 as usize), stage.screen.1 as usize);
    let (wide, high) = (whole(across / 4 + 1), down.div_ceil(4) + 1);
    let sun = sun(stage, wide, high);
    let (mut bright, mut warm) = (vec![0; wide * high], vec![0; wide * high]);
    let (mut near, mut far) = (vec![0; wide], vec![0; wide]);
    let moved = 0.3 * stage.pan + 26.0 * v2((t * 0.31).sin(), 0.6 * (t * 0.23 + 1.0).sin());
    let on = stage.to_sonora(4.0, 0.0).x - corner.x;
    for n in 0..high {
        let q = stage.to_sonora(0.5, (4 * n) as f32 + 0.5) + moved;
        eights::fbm(q * 0.012 + 0.35 * v2((t * 0.5 + q.y * 0.01).sin(), 0.0), v2(on * 0.012, 0.0), 3, &mut near);
        eights::fbm(q * 0.0072 + 7.0 + 0.3 * v2((t * 0.37).sin(), 0.0), v2(on * 0.0072, 0.0), 3, &mut far);
        let here = n * wide..(n + 1) * wide;
        eights::parasol::light(&near, &far, &sun[here.clone()], &mut bright[here.clone()], &mut warm[here]);
    }

    let gives = 0.4 * (1.0 - stage.page[0]);
    let page = if gives <= 0.0 {
        Vec::new()
    } else {
        (0..across).map(|n| part(gives * smoothstep(340.0, 470.0, stage.to_sonora(n as f32 + 0.5, 0.0).x))).collect()
    };
    let parts = |c: V3| [c.x, c.y, c.z].map(part);
    let c = &stage.c;
    let colors = Colors {
        first: parts(c[0]),
        second: parts(c[1] - c[0]),
        third: parts(c[2] - c[0]),
        last: parts(c[5] - c[0]),
        dark: parts(c[3]),
        pale: parts(c[4] - c[3]),
    };
    prepared(Frame { turned, bright, warm, wide, page, colors })
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PLACES: Rows<(), Places> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let places = PLACES.get(stage, row, (), || {
        Places::new((0..=many / 8).map(|n| {
            let (across, down) = (WHEEL.x - (row.x + (8 * n) as f32 * row.step), row.y - WHEEL.y);
            let round = f64::from(down).atan2(f64::from(across)) * PANELS / 2.0;
            Place { round: (round * 65536.0).round() as i32, out: (min(across.hypot(down), 1019.0) * 256.0).round() as i32 }
        }).collect())
    });
    let fourth = (row.y / (stage.to_sonora(0.0, 1.0).y - stage.to_sonora(0.0, 0.0).y) - 0.5) / 4.0;
    let above = max(fourth, 0.0) as usize;
    let upper = above * frame.wide..(above + 1) * frame.wide;
    let lower = (above + 1) * frame.wide..(above + 2) * frame.wide;
    let light = Light {
        bright: [&frame.bright[upper.clone()], &frame.bright[lower.clone()]],
        warm: [&frame.warm[upper], &frame.warm[lower]],
        between: max(fourth, 0.0) - above as f32,
        page: &frame.page,
    };
    eights::parasol::row(stage, &PAINTED, &frame.turned, &frame.colors, &light, &places, row);
}
