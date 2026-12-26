// SPDX-License-Identifier: AGPL-3.0-only

//! A city at night through a lens left out of focus: its lights as discs,
//! drifting the way traffic does, nearer ones larger and passing quicker.
//!
//! What is behind the lights is the same all along a row, and a light is of
//! one color, more or less of it by how far from its middle a point is. So the
//! lights in sight are found once a frame, each row adds up the few that it
//! crosses, only where it crosses them, and all that is between them is one
//! finished color. The adding is in C (../../lanes/city.c), eight points at a
//! time.

use std::sync::LazyLock;

use crate::eights::city::{Disc, RIM};
use crate::eights::{self, Even, whole};
use crate::glsl::*;
use crate::paint::Bands;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The three layers of lights: how large a cell of each is, where its numbers
/// begin, how quickly it goes by, and how bright it is.
const LAYERS: [(f32, f32, f32, f32); 3] = [(210.0, 3.0, 5.0, 0.13), (130.0, 17.0, -9.0, 0.16), (78.0, 29.0, 14.0, 0.2)];
/// How far past its cell a light can reach, in cells.
const REACH: f64 = 0.31;

/// One light in a frame: where it is on the screen, how large, and its color
/// as bright as it is now.
struct Light {
    at: V2,
    r: f32,
    color: [i16; 3],
}

struct Frame {
    lights: Vec<Light>,
    bands: Bands,
}

/// How much of its color a light has, by how far from its middle a point is,
/// times itself: a disc with its rim a little the brighter, as a lens draws
/// one.
static MUCH: LazyLock<Vec<i16>> = LazyLock::new(|| {
    (0..=RIM).map(|n| {
        let d = (n as f32 / RIM as f32).sqrt();
        (smoothstep(1.0, 0.9, d) * (0.62 + 0.38 * smoothstep(0.45, 0.98, d)) * 32767.0).round() as i16
    }).collect()
});

fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|c| (c * 16384.0).round() as i16)
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let (low, high) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    let mut lights = Vec::new();
    for (size, seed, pace, bright) in LAYERS {
        let pan = stage.pan * min(pace.abs() / 14.0, 1.0);
        let gone = (f64::from(t) * f64::from(pace) + f64::from(pan.x), f64::from(pan.y));
        let cells = |low: f32, high: f32, gone: f64| {
            let cell = |at: f32| (f64::from(at) + gone) / f64::from(size);
            (cell(low) - REACH).floor() as i64..=(cell(high) + REACH).floor() as i64
        };
        for y in cells(low.y, high.y, gone.1) {
            for x in cells(low.x, high.x, gone.0) {
                let cell = v2(x as f32, y as f32);
                let h = hash22(cell + seed + stage.seed);
                let lit = smoothstep(0.0, 0.05, 0.32 + 0.26 * stage.page[3] - h.x);
                if lit <= 0.0 {
                    continue;
                }
                let k = hash22(cell + seed + 31.0);
                let on = |cell: i64, part: f32, gone: f64| ((cell as f64 + 0.5 + 0.7 * (f64::from(part) - 0.5)) * f64::from(size) - gone) as f32;
                let at = v2(on(x, k.x, gone.0), on(y, k.y, gone.1));
                // The street is where a light stands on the screen, not in the
                // field that the wheel has moved: however far that has gone,
                // the lights stay in the band.
                let street = smoothstep(0.1, 0.4, at.y / H) * smoothstep(1.02, 0.7, at.y / H);
                let breath = 0.55 + 0.45 * (t * (0.18 + 0.5 * k.x) + 30.0 * h.x).fsin();
                let hue = stage.c[if k.y < 0.34 { 2 } else if k.y < 0.6 { 3 } else if k.y < 0.84 { 4 } else { 5 }];
                let color = hue * (bright * breath * street * lit);
                if color.x + color.y + color.z > 0.0 {
                    lights.push(Light { at, r: (0.2 + 0.26 * h.y) * size, color: light(color) });
                }
            }
        }
    }
    let bands = Bands::sort(stage, 16.0, lights.iter().map(|light| (light.at.y - light.r, light.at.y + light.r)));
    prepared(Frame { lights, bands })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let blocks = whole(row.rgba.len() / 4) / 8;
    let block = |x: f32| max((x - row.x) / row.step, 0.0) as usize / 8;
    let discs: Vec<Disc> = frame.bands.at(row.y).iter().filter_map(|&n| {
        let light = &frame.lights[n as usize];
        let down = (row.y - light.at.y) / light.r;
        let half = max(1.0 - down * down, 0.0).sqrt() * light.r;
        let (from, to) = (block(light.at.x - half), (block(light.at.x + half) + 1).min(blocks));
        if half <= 0.0 || light.at.x + half < row.x || from >= to {
            return None;
        }
        let first = row.x + 8.0 * from as f32 * row.step - light.at.x;
        Some(Disc::new(Even::new(f64::from(first / light.r) * 8192.0, f64::from(row.step / light.r) * 8192.0), down * down, from..to, light.color))
    }).collect();
    let back = stage.c[0].mix(stage.c[1], smoothstep(0.2, 1.0, row.y / H));
    eights::city::row(stage, &MUCH, light(back), &discs, row);
}
