// SPDX-License-Identifier: AGPL-3.0-only

//! Midnight Silk: dark cloth in long folds that run from the top left to the
//! bottom right, no two of the same width, with a sheen on them that goes as
//! the cloth does.
//!
//! The folds are three waves across the cloth. Where along the folds a place
//! is says how far each wave has been pushed aside there, and how steeply it
//! runs that way, and nothing else about them does. So that is worked out once
//! a frame, at places along the folds that are as far apart as every eighth
//! point of a row is; and so is the weave, which is soft, at every eighth point
//! of every eighth row. A point has the turns of its three waves from those,
//! how steep the cloth is, and what light that gives. That is in whole numbers,
//! eight points at a time (../../lanes/silk.c).

use std::f64::consts::TAU;

use crate::eights::rings::Rings;
use crate::eights::silk::{Across, Along, Colors, SPARE, Silk};
use crate::eights::{Rows, part14, whole};
use crate::glsl::*;
use crate::paint::noise_grid;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Which way it is across the folds, and along them; and how long either is.
const ACROSS: V2 = v2(0.83, -0.56);
const ALONG: V2 = v2(0.56, 0.83);
const LONG: f32 = 1.001_249_2;
/// The three waves: how close together their folds are, and how high.
const WAVES: [(f32, f32); 3] = [(3.1, 0.5), (6.7, 0.26), (13.0, 0.12)];
/// How much of the way up is away from the cloth.
const STEEP: f32 = 5.5;
/// The weave: how fine it is, and how high.
const WEAVE: (f32, f32) = (1.3, 0.16);

struct Frame {
    /// Where the first point is, on the cloth, and how far on the next ones are.
    first: V2,
    on: V2,
    /// How far each wave is pushed aside, in 65536ths of a round, and how
    /// steeply it runs along the folds, one after the other.
    along: Along,
    /// How steep the weave is across the folds and along them, at so many
    /// points to a row.
    weave: [Vec<i16>; 2],
    wide: usize,
    rings: Rings,
    colors: Colors,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

/// Where a place of the screen is on the cloth.
fn on_cloth(stage: &Stage, p: V2) -> V2 {
    // (Sonora takes how steep it is from two places, of which the other is so
    // much further on.)
    (p - v2(400.0, 225.0) + 0.4 * stage.pan) / 225.0 + v2(0.004, 0.001)
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let first = on_cloth(stage, stage.to_sonora(0.5, 0.5));
    let on = on_cloth(stage, stage.to_sonora(1.5, 1.5)) - first;
    let (wide, high) = (stage.screen.0 as usize, stage.screen.1 as usize);

    // Sines, from angles that are the same after a round however late it is.
    let gone = |speed: f64| (t * speed).rem_euclid(TAU) as f32;
    let (pushed, bent) = (gone(0.62), [gone(-0.42), gone(0.35), 0.0]);
    let turned = [0.0, 0.5, -0.6].map(|speed| (t * speed / TAU).fract());
    let own = stage.own(1.0) + v2(0.0, (t * 0.2).rem_euclid(256.0) as f32);
    let apart = ALONG.x * 8.0 * on.x;
    let from = first.dot(ALONG);
    let many = (ALONG.y * on.y * high as f32 / apart) as usize + whole(wide / 8 + 1) + SPARE;
    let mut along = Along::default();
    for n in 0..many {
        let v = from + n as f32 * apart;
        let aside = |v: f32| noise(own + v2(0.9 * v, 0.0));
        let (sin, cos) = (1.3 * v + pushed).sin_cos();
        let (a, steep) = (0.2 * sin + 0.12 * (aside(v) - 0.5), 0.26 * cos + 0.12 * (aside(v + 0.02) - aside(v - 0.02)) / 0.04);
        let bends = [(0.8, 0.7), (1.6, 1.1), (2.0, 1.9)];
        for i in 0..3 {
            let ((close, tall), (much, fine)) = (WAVES[i], bends[i]);
            let (sin, cos) = (fine * v + bent[i]).sin_cos();
            let round = f64::from(close * a + much * sin) / TAU + turned[i];
            along.turned[i].push(((round - round.floor()) * 65536.0) as i32 as i16);
            along.steep[i].push(part(tall * (close * steep + much * fine * cos) / STEEP * LONG));
        }
    }

    let (fine, tall) = WEAVE;
    let still = v2((t * 0.15).rem_euclid(256.0) as f32, (-t * 0.11).rem_euclid(256.0) as f32);
    let across = whole(wide / 8 + 1);
    let grid = |aside: V2| noise_grid((first + aside) * fine + still, on * (8.0 * fine), across, high / 8 + 2);
    let grids = [v2(-0.01, 0.0), v2(0.01, 0.0), v2(0.0, -0.01), v2(0.0, 0.01)].map(grid);
    let weave = [ACROSS, ALONG].map(|way| {
        let steep = |n: usize| v2(grids[1][n] - grids[0][n], grids[3][n] - grids[2][n]) * (tall / (0.02 * STEEP));
        (0..grids[0].len()).map(|n| (steep(n).dot(way) / LONG * 16384.0) as i16).collect()
    });
    let c = &stage.c;
    let colors = Colors { dark: part14(c[0]), lit: part14(c[1] - c[0]), edge: part14(c[3]), sheen: part14(c[2] * 0.8), rings: [0, 1, 2].map(|c| part(stage.rim[c])) };
    prepared(Frame { first, on, along, weave, wide: across, rings: Rings::new(stage), colors })
}

/// How much of its light the cloth keeps at each point of a row, if the cover
/// that lies on it takes any.
fn shade(stage: &Stage, row: &Row) -> Option<Vec<i16>> {
    let [_, y, half, much] = stage.art;
    if much <= 0.0 || (row.y - 12.0 - y).abs() > half + 24.0 {
        return None;
    }
    let of = |i: usize| part(1.0 - 0.6 * much * smoothstep(24.0, -6.0, stage.cover_edge(v2(row.x + i as f32 * row.step - 8.0, row.y - 12.0), 0.0)));
    Some((0..whole(row.rgba.len() / 4)).map(of).collect())
}

pub fn row(stage: &Stage, row: &mut Row) {
    static SHADE: Rows<[f32; 4], Option<Vec<i16>>> = Rows::new();
    let f = stage.prepared::<Frame>();
    let down = (on_cloth(stage, v2(row.x, row.y)).y - f.first.y) / f.on.y;
    let down = max(down, 0.0);
    // How far along the folds the row begins, in the places it is known at.
    let along = down * f.on.y * ALONG.y / (8.0 * f.on.x * ALONG.x);
    let p = f.first + v2(0.0, down * f.on.y);
    let across: [Across; 3] = std::array::from_fn(|i| {
        let round = |v: f32| f64::from(WAVES[i].0 * v) / TAU * 65536.0;
        Across { turned: crate::eights::Even::new(round(p.dot(ACROSS)), round(8.0 * f.on.x * ACROSS.x)), steep: part(WAVES[i].0 * WAVES[i].1 / STEEP * LONG) }
    });
    let line = ((down / 8.0) as usize).min(f.weave[0].len() / f.wide - 2);
    let shade = SHADE.get(stage, row, stage.art, || shade(stage, row));
    let rings = f.rings.row(stage, row);
    let told = Silk {
        along: (&f.along, along as usize),
        on: part(along.fract()),
        weave: f.weave.each_ref().map(|weave| [&weave[line * f.wide..][..f.wide], &weave[(line + 1) * f.wide..][..f.wide]]),
        down: part(down / 8.0 - line as f32),
        across,
        shade: shade.as_deref(),
        rings: rings.as_deref(),
        colors: &f.colors,
    };
    crate::eights::silk::row(stage, &told, row);
}
