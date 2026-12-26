// SPDX-License-Identifier: AGPL-3.0-only

//! Holofoil: a sheet of it, crumpled and smoothed out again, tipped one way
//! and the other in the light.
//!
//! The sheet is folded into flat faces, and how each of them leans stays as
//! it is while the wheel does. So rows of that are kept, and only what the
//! light does with it is worked out for each frame: by tables, from how far
//! round the colors have gone at each point.

use std::sync::LazyLock;

use crate::eights::holofoil::{Colors, FINE, LEAN, Light, Sheet};
use crate::eights::{Even, Rows, noise, part14, whole};
use crate::glsl::*;
use crate::{PrepareFn, Row, Stage};

pub const PREPARE: Option<PrepareFn> = None;

/// One crumpling of the sheet: how it is turned, how large its faces are,
/// which of them all it is, how steep, and how wide and bright its creases.
struct Fold {
    way: f32,
    size: f32,
    mark: f32,
    seed: f32,
    steep: f32,
    lip: (f32, f32, f32),
}

/// Three times over, each time another way and finer.
const FOLDS: [Fold; 3] = [
    Fold { way: 0.41, size: 205.0, mark: 1.0, seed: 1.0, steep: 0.62, lip: (0.013, 0.003, 1.0) },
    Fold { way: 1.37, size: 118.0, mark: 2.0, seed: 5.0, steep: 0.42, lip: (0.018, 0.005, 0.75) },
    Fold { way: 2.3, size: 61.0, mark: 3.0, seed: 9.0, steep: 0.17, lip: (0.026, 0.008, 0.4) },
];

static LIGHT: LazyLock<Light> = LazyLock::new(|| {
    let round = |n: usize| (n as f32 + 0.5) / FINE as f32 * TAU;
    let part = |v: f32| (v * 32768.0) as i16;
    Light {
        hues: (0..FINE).map(|n| {
            let hue = |on: f32| part(0.86 * (0.5 + 0.5 * (round(n) + TAU * on).cos()) - 0.58);
            [hue(0.0), hue(0.33), hue(0.67), 0]
        }).collect(),
        vivid: (0..FINE).map(|n| part(0.28 + 0.6 * smoothstep(-0.5, 0.6, round(n).sin()))).collect(),
        glare: (0..FINE).map(|n| {
            let off = ((n as f32 + 0.5) / FINE as f32).sqrt();
            (0.55 * max(1.0 - 1.5 * off, 0.0).powi(2) * 16384.0) as i16
        }).collect(),
    }
});

/// The sheet along a row, its folds one after another. Points beside each
/// other are mostly on one face, and lean alike.
fn sheet(s: &Stage, row: &Row) -> Sheet {
    let many = whole(row.rgba.len() / 4);
    let from = v2(row.x, row.y) + 0.4 * s.pan;
    let (mut lean, mut lip) = (vec![V2::default(); many], vec![0.0f32; many]);
    for fold in &FOLDS {
        // (The faces are triangles, so the grid they are cut from is askew.)
        let askew = |v: V2| v + (v.x + v.y) * 0.366_025_4;
        let place = turn(from, fold.way) / fold.size + s.own(fold.mark);
        let (first, on) = (askew(place), askew(turn(v2(row.step, 0.0), fold.way) / fold.size));
        let mut face = (i32::MIN, 0, false);
        let mut leans = V2::default();
        for (i, (lean, lip)) in lean.iter_mut().zip(&mut lip).enumerate() {
            let at = first + i as f32 * on;
            let (x, y) = (floor(at.x), floor(at.y));
            let (fx, fy) = (at.x - x, at.y - y);
            let low = fx <= fy;
            if face != (x as i32, y as i32, low) {
                face = (x as i32, y as i32, low);
                // The heights at its three corners give the slope along each
                // of the two ways across the sheet.
                let corner = v2(x, y) + fold.seed;
                let (one, two, three) = (hash2(corner), hash2(corner + if low { v2(0.0, 1.0) } else { v2(1.0, 0.0) }), hash2(corner + 1.0));
                let (hx, hy) = if low { (three - two, two - one) } else { (two - one, three - two) };
                leans = turn(v2(hx * 1.366_025_4 + hy * 0.366_025_4, hy * 1.366_025_4 + hx * 0.366_025_4), -fold.way) * fold.steep;
            }
            *lean = *lean + leans;
            let edge = min(if low { min(fx, 1.0 - fy) } else { min(1.0 - fx, fy) }, (fx - fy).abs());
            if edge < fold.lip.0 {
                *lip += fold.lip.2 * smoothstep(fold.lip.0, fold.lip.1, edge);
            }
        }
    }
    let mut brush = vec![0; many];
    noise(turn(from, FOLDS[0].way) * v2(0.03, 0.9), turn(v2(row.step, 0.0), FOLDS[0].way) * v2(0.03, 0.9), &mut brush);
    for brush in &mut brush {
        *brush = ((i32::from(*brush) * 991 >> 15) - 492) as i16;
    }
    let part = |v: f32| (v * LEAN) as i16;
    Sheet { x: lean.iter().map(|v| part(v.x)).collect(), y: lean.iter().map(|v| part(v.y)).collect(), lip: lip.iter().map(|v| (min(*v, 1.0) * 32767.0) as i16).collect(), brush }
}

pub fn row(s: &Stage, row: &mut Row) {
    static KEPT: Rows<[f32; 3], Sheet> = Rows::new();
    let sheet = KEPT.get(s, row, [s.pan.x, s.pan.y, s.seed], || sheet(s, row));
    // The whole of it is tipped one way and the other, and flexed, so that a
    // swell runs through it from side to side.
    let t = s.time;
    let tipped = v2(0.62 * (t * 0.61).sin(), 0.52 * (t * 0.47 + 1.0).sin());
    let tip: Vec<[i16; 2]> = (0..=whole(row.rgba.len() / 4) / 8).map(|n| {
        let bend = 0.0062 * (row.x + 8.0 * n as f32 * row.step) + 0.0041 * row.y - 1.25 * t;
        let tip = tipped + 0.17 * v2(bend.fsin(), (0.8 * bend + 0.006 * row.y).fcos());
        [(tip.x * LEAN) as i16, (tip.y * LEAN) as i16]
    }).collect();
    let place = Even::new(f64::from(row.x * 0.8 + row.y * 1.1) / 900.0 * 65536.0, f64::from(row.step) * 0.8 / 900.0 * 65536.0);
    let colors = Colors { dim: part14(s.c[1]), bright: part14(s.c[0]), lip: part14(s.c[2]), dent: part14(s.c[1] * 0.8) };
    crate::eights::holofoil::row(s, &colors, &sheet, &LIGHT, &tip, place, row.rgba);
}
