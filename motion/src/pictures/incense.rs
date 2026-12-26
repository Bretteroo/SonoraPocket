// SPDX-License-Identifier: AGPL-3.0-only

//! Incense: a stick of it in a dark room, the coal at its end breathing, and
//! the smoke going up from it, first as one thread and then as a sheet that
//! folds over itself.
//!
//! The room and the glow about the coal stay as they are, so their rows are
//! kept. The sheet is threads side by side: where a row meets each of them is
//! worked out once a row, and what lies between two neighbors is painted
//! where it is.

use std::sync::Arc;

use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far the glow of the coal goes, and the coal itself.
const GLOW: f32 = 230.0;
const COAL: f32 = 7.0;
/// How the stick leans, and how long it is.
const LEAN: f32 = 0.11;
const STICK: f32 = 60.0;
/// How many threads the sheet of smoke is taken as.
const THREADS: usize = 18;

static ROOM: Keeper<V3> = Keeper::new();
static LIGHT: Keeper<f32> = Keeper::new();

struct Frame {
    room: Arc<Kept<V3>>,
    light: Arc<Kept<f32>>,
    /// Where the stick's end is.
    foot: V2,
    /// How brightly the coal burns, and how thick the smoke is.
    draw: f32,
    thick: f32,
    /// The faint smoke about the sheet, and how much there is of it by how
    /// far aside.
    haze: Soft<f32>,
    aside: Same,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    prepared(Frame {
        room: ROOM.take(s),
        light: LIGHT.take(s),
        foot: v2(618.0, 408.0) + 0.3 * s.pan,
        draw: 0.6 + 0.4 * noise(v2(t * 0.8, 5.0)),
        thick: (0.86 + 0.14 * noise(v2(t * 0.6, 2.0))) * (1.0 + 0.5 * s.mv[3]),
        haze: Soft::new(s, v2(12.0, 12.0), |p| fbm3(p * 0.008 + v2(0.0, t * 0.1))),
        aside: Same::default(),
    })
}

/// Where the threads are, across from the foot, so far up: from 0 there to 1
/// a screen above it. `loose` is how far the sheet has opened.
fn threads(t: f32, up: f32, loose: f32) -> [f32; THREADS] {
    let rise = up * 2.1 - t * 0.17;
    let sway = 5.0 * (up * 9.0 - t * 0.9).fsin() * smoothstep(0.03, 0.2, up) - 34.0 * loose;
    std::array::from_fn(|i| {
        let s = i as f32 / (THREADS - 1) as f32;
        let k = s * 0.95;
        let a = noise(v2(rise * 1.15 + 0.35 * k, 3.0 + 1.3 * k + t * 0.02)) - 0.5;
        let b = noise(v2(rise * 2.7 - 0.6 * k + 9.0, 7.0 + 2.1 * k - t * 0.03)) - 0.5;
        let c = (rise * 14.0 + 3.1 * k + 5.0 * b).fsin();
        460.0 * a * loose * (0.35 + 0.65 * loose) + (210.0 * b + 13.0 * c) * loose * loose + (s - 0.5) * (3.0 + 46.0 * loose) + sway
    })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (y, foot, many) = (strip.y, frame.foot, strip.col.len());
    let room = frame.room.row(&strip, [0.0; 2], 1.0, |all| {
        all.extend((0..many).map(|i| {
            let off = (v2(strip.at(i), y) - v2(560.0, 150.0)) * v2(1.0 / 360.0, 1.0 / 260.0);
            s.c[0].mix(s.c[1], 0.3 + 0.7 * (-off.length()).fexp())
        }));
    });
    strip.col.copy_from_slice(&room);
    drop(room);

    let up = (foot.y - y) / 400.0;
    if up > 0.0 {
        smoke(s, frame, &mut strip, up);
    }

    // The stick, leaning a little, with ash below the coal.
    let down = y - foot.y;
    let (lean, straight) = (LEAN.sin(), LEAN.cos());
    if down > -2.0 && down < STICK + 2.0 {
        let middle = foot.x - lean / straight * down;
        for i in strip.within(middle - 2.0, middle + 2.0) {
            let d = strip.at(i) - foot.x;
            let (across, along) = (straight * d + lean * down, straight * down - lean * d);
            if (0.0..=STICK).contains(&along) {
                let ash = v3(0.05, 0.028, 0.016).mix(s3(0.1), smoothstep(9.0, 4.0, along));
                strip.col[i] = strip.col[i].mix(ash, smoothstep(1.5, 0.6, across.abs()));
            }
        }
    }

    // The coal at its end, and the brass it stands in, in its light.
    let coal = foot + v2(-lean, straight);
    let down = (y - coal.y) * (y - coal.y);
    if down < GLOW * GLOW {
        let light = frame.light.row(&strip, [coal.x, coal.y], 0.01, |all| {
            all.extend((0..many).map(|i| {
                let across = strip.at(i) - coal.x;
                let far = (across * across + down).sqrt();
                if far < GLOW { 0.34 * (-far / 5.0).fexp() + 0.05 * (-far / 34.0).fexp() } else { 0.0 }
            }));
        });
        let hue = s.c[3] * frame.draw;
        let wide = (GLOW * GLOW - down).sqrt();
        let pixels = strip.within(coal.x - wide, coal.x + wide);
        for (col, light) in strip.col[pixels.clone()].iter_mut().zip(&light[pixels]) {
            *col = *col + hue * *light;
        }
    }
    if down < COAL * COAL {
        let hue = s.c[3].mix(v3(1.0, 0.8, 0.5), 0.35) * (frame.draw * 0.9);
        for i in strip.within(coal.x - COAL, coal.x + COAL) {
            let across = strip.at(i) - coal.x;
            strip.spark[i] = strip.spark[i] + hue * (-(across * across + down) / 4.5).fexp();
        }
    }
    strip.finish(s, row);
}

/// The sheet of smoke in a row, so far up. Where the sheet turns edge-on the
/// threads crowd together and it is bright, and where it is spread they part
/// and it is only a veil.
fn smoke(s: &Stage, frame: &Frame, strip: &mut Strip, up: f32) {
    let reach = 30.0 + 330.0 * smoothstep(0.1, 0.7, up);
    let loose = smoothstep(0.16, 1.0, up);
    let foot = frame.foot.x;
    let bounds = strip.within(foot - reach, foot + reach);

    let threads = threads(s.time, up, loose).map(|x| x + foot);
    let thin = mix(1.0, 0.8, loose) * smoothstep(1.08, 0.7, up) * frame.thick;
    let (low, high) = threads.iter().fold((f32::MAX, f32::MIN), |(low, high), x| (low.min(*x), high.max(*x)));
    let sheet = strip.within(low - 1.6, high + 1.6);
    let sheet = sheet.start.max(bounds.start)..sheet.end.min(bounds.end);
    if thin > 0.0 && !sheet.is_empty() {
        let mut smoke = vec![V3::ZERO; sheet.len()];
        for (n, pair) in threads.windows(2).enumerate() {
            // Between two, it is as thick as they are near.
            let (low, high) = (min(pair[0], pair[1]), max(pair[0], pair[1]));
            let part = (n + 1) as f32 / (THREADS - 1) as f32;
            let hue = s.c[2].mix(s.c[4], 0.7 * part * loose) * (1.35 * thin / (high - low + 1.1));
            let pixels = strip.within(low - 1.6, high + 1.6);
            for i in pixels.start.max(sheet.start)..pixels.end.min(sheet.end) {
                let x = strip.at(i);
                let much = clamp(0.5 * (x - low) + 0.8, 0.0, 1.0);
                let too = clamp(0.5 * (high - x) + 0.8, 0.0, 1.0);
                smoke[i - sheet.start] += hue * (much * much * (3.0 - 2.0 * much) * too * too * (3.0 - 2.0 * too));
            }
        }
        let much = 0.4 * mix(0.3, 1.0, smoothstep(0.0, 0.25, up));
        for ((col, spark), smoke) in strip.col[sheet.clone()].iter_mut().zip(&mut strip.spark[sheet]).zip(smoke) {
            *col = *col + smoke * much;
            *spark = smoke * smoke * 0.14;
        }
    }

    let aside = frame.aside.along(strip, |x| (-((x - foot) / 170.0) * ((x - foot) / 170.0)).fexp());
    let hue = s.c[2] * (0.02 * loose);
    if loose > 0.0 {
        let (from, step, y) = (strip.at(bounds.start), strip.step, strip.y);
        let (col, aside) = (&mut strip.col[bounds.clone()], &aside[bounds]);
        frame.haze.along(y, from, step, col.len(), |i, haze| col[i] = col[i] + hue * (aside[i] * haze));
    }
}
