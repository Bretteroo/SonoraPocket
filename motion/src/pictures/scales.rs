// SPDX-License-Identifier: AGPL-3.0-only

//! Dragon Skin (filed as snake-scales): close up on a pale snake's back,
//! the scales in their diagonal rows, each a little domed and laid over the
//! one behind it toward the tail, with a pearly sheen. A band of rainbow
//! color sweeps across them as the light moves, the way an iridescent skin
//! catches it, and each scale's own curve bends the color a little
//! differently. The snake breathes and creeps along.
//!
//! All scales are alike but for one random number. So nearly everything goes
//! by where in its scale a point is, and comes from tables: a scale's outline
//! is the sum of one part for how far across it a point is and one for how
//! far down. Which scale is on top follows from how far the scales of a row
//! reach there, with no need to look at each of those about a point. It is
//! worked out in whole numbers, eight points at a time
//! (../../lanes/scales.c).

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::eights::scales::*;
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far one scale of a row is from the next.
const SIZE: f32 = 46.0;
/// How far to either side the body bends, in scales.
const BEND: f32 = 0.7;

fn part(v: f32) -> i16 {
    (v * 32767.0).round() as i16
}
fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 16384.0).round() as i16)
}

/// How much of the way to a scale's edge a point is by how far across it is
/// alone, and by how far down. Its outline is a diamond with rounded corners,
/// where the two come to one; the way there is their sum to the power .8.
fn side(x: f32) -> f32 {
    (x.abs() / 0.7).powf(1.25)
}
fn up(y: f32) -> f32 {
    (y.abs() / 0.4).powf(1.25)
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let eighths = |v: f32| (min(v, 3.0) * 8192.0).round() as i16;
        let round = |i: usize| (i as f32 + 0.5) / ROUND as f32 * TAU;
        Tables {
            down: (0..DOWN).map(|i| {
                let (even, odd) = (i as f32 / CELL, 0.5 - i as f32 / CELL);
                let reach = |y: f32| (0.7 * (1.0 - min(up(y), 1.0)).powf(0.8) * CELL).round() as i16;
                [reach(even), reach(odd), eighths(up(even)), eighths(up(odd))]
            }).collect(),
            across: (0..ACROSS).map(|i| {
                let x = (i as f32 * 2.0 + 0.5 - 1440.0) / CELL;
                [eighths(side(x)), eighths(side(x + 0.5)), eighths(side(x + 1.0)), part(0.35 * smoothstep(0.35, 1.0, x / 0.64 + 0.3))]
            }).collect(),
            inside: (0..INSIDE).map(|i| {
                let shape = min((i as f32 * 8.0 + 3.5) / 8192.0, 1.0).powf(0.8);
                let dome = 1.0 - shape * shape;
                [(dome * 16384.0) as i16, part(0.55 * (1.0 - smoothstep(0.0, 0.5, dome))), part(0.45 * smoothstep(0.92, 1.0, shape)), 0]
            }).collect(),
            shadow: (0..SHADOW).map(|i| part(smoothstep(1.28, 1.0, (1.0 + (i as f32 * 4.0 + 1.5) / 8192.0).powf(0.8)))).collect(),
            facing: (0..FACING).map(|i| {
                let face = (i as f32 * 2.0 + 0.5) / 4096.0;
                [part(0.45 + 0.55 * smoothstep(0.4, 0.98, face)), (0.28 * face.powi(24) * 16384.0).round() as i16]
            }).collect(),
            grain: (0..ROUND).map(|i| part(0.985 + 0.015 * round(i).sin())).collect(),
            band: (0..ROUND).map(|i| part((0.5 + 0.5 * round(i).sin()).powi(3))).collect(),
        }
    })
}

/// The colors of the sheen, one after another and back to the first: by how
/// much each makes a scale lighter or darker.
fn film(stage: &Stage) -> Arc<Vec<[i16; 4]>> {
    static KEPT: Once<[V3; 3], Vec<[i16; 4]>> = Once::new();
    let [_, _, _, a, b, c] = stage.c;
    KEPT.get([a, b, c], || {
        (0..ROUND).map(|i| {
            let k = (i as f32 + 0.5) / ROUND as f32 * 3.0;
            let color = if k < 1.0 { a.mix(b, smoothstep(0.0, 1.0, k)) } else if k < 2.0 { b.mix(c, smoothstep(1.0, 2.0, k)) } else { c.mix(a, smoothstep(2.0, 3.0, k)) };
            let color = color * 1.3 - 1.0;
            [part(color.x), part(color.y), part(color.z), 0]
        }).collect()
    })
}

struct Frame {
    film: Arc<Vec<[i16; 4]>>,
    /// The first scale and the first row of them that there is a random number
    /// for, and those numbers.
    first: V2,
    own: Vec<i16>,
    /// How far the body bends at every eighth column.
    bend: Vec<f32>,
    light: V3,
    halfway: V3,
}

/// How far along the body a place is, and how far across it but for its bend.
fn place(stage: &Stage, p: V2) -> V2 {
    (p + 0.2 * stage.pan) / SIZE + v2(-stage.time * 0.22, 0.1 * (stage.time * 0.7).sin())
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let (low, high) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32 + 8.0, stage.screen.1 as f32));
    // The body runs left to right, slowly sliding toward the right and rising
    // and falling as the snake breathes; across it, a slow bend.
    let (from, to) = (place(stage, low), place(stage, high));
    let first = v2(floor(from.x) - 2.0, floor(from.y - BEND) - 2.0);
    let rows = ((to.y + BEND - first.y) * 2.0) as usize + 6;
    let columns = (((to.x - first.x) * 2.0) as usize + 4).min(OWN);
    let mut own = vec![0; rows * OWN];
    for (r, own) in own.chunks_exact_mut(OWN).enumerate() {
        for x in (r % 2..columns).step_by(2) {
            own[x] = part(hash2(first + v2(x as f32, r as f32) * 0.5 + 3.7));
        }
    }
    let pixel = stage.to_sonora(1.0, 0.0).x - low.x;
    let bend = (0..(stage.screen.0 as usize).div_ceil(8) + 2).map(|i| {
        let x = low.x + (0.5 + 8.0 * i as f32) * pixel;
        BEND * ((x + 0.2 * stage.pan.x) / SIZE * 0.16 + t * 0.22).sin()
    }).collect();
    let light = v3(0.55 * (t * 0.21).sin(), -0.45 + 0.15 * (t * 0.15).cos(), 1.0).normalize();
    prepared(Frame { film: film(stage), first, own, bend, light, halfway: (light + v3(0.0, 0.0, 1.0)).normalize() })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let f = stage.prepared::<Frame>();
    let at = place(stage, v2(row.x, row.y)) - f.first;
    // The color sweeping across: bands that travel the length of the body.
    let sweep = [(f64::from(row.x) * 0.85 + f64::from(row.y) * 0.5) / 560.0 - f64::from(stage.time) * 0.14, f64::from(row.step) * 0.85 / 560.0];
    let to = |v: V3| [part(v.x), part(v.y), part(v.z)];
    let skin = Skin { tables: tables(), film: &f.film, own: &f.own, light: to(f.light), halfway: to(f.halfway), colors: [light(stage.c[0]), light(stage.c[2]), light(stage.c[1])] };
    let told = Row8 {
        along: [f64::from(at.x), f64::from(row.step / SIZE)],
        bend: &f.bend,
        across: at.y,
        slope: (row.y - 225.0) / 300.0,
        sweep,
        band: [sweep[0] * 0.7 + 1.3 / f64::from(TAU), sweep[1] * 0.7],
    };
    crate::eights::scales::row(stage, &skin, &told, row.rgba);
}
