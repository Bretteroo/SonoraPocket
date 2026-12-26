// SPDX-License-Identifier: AGPL-3.0-only

//! Sheer Curtain: a linen curtain drawn across a sunny window, a breeze
//! coming in puffs to jostle it. Its folds swing more toward the hem than
//! at the rod, the sun comes through it brighter where the cloth faces the
//! light, and the window's frame shows behind it as a soft shadow.
//!
//! The cloth is soft, so it is worked out once a frame at every other pixel
//! across and every fourth down, as it is shown, and a pixel is what is
//! between (../eights/curtain.rs). Each of the five waves its folds are made
//! of is a sine that stands still and a cosine, more or less of either by the
//! height. The weave is nearly as fine as the pixels are, and laid over each.

use std::sync::OnceLock;

use crate::eights::curtain::{Cloth, Folds, Looks, Still, WAVES};
use crate::glsl::*;
use crate::kept::Once;
use crate::spread::Grid;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The cloth, once it is known how the rows lie.
struct Frame(OnceLock<Cloth>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How far round each of the waves goes in one unit across the cloth, and
/// its threads, both ways.
const PACES: [f32; WAVES] = [0.031, 0.067, 0.15, 0.052, 0.11];
const THREADS: f32 = 2.1;

/// How much light there is in the middle of the weave, and how much more or
/// less there is over and between its threads.
const WEAVE: (f32, f32) = (0.985, 0.015);

/// The uprights of the window, its crossbar, and how far the shadow of
/// either goes.
const UPRIGHTS: [f32; 2] = [300.0, 590.0];
const CROSSBAR: f32 = 215.0;
const SHADOW: (f32, f32) = (14.0, 12.0);

/// How hard the breeze is blowing: a puff every several seconds, each
/// rising and falling away in its own time, and never quite nothing
/// between them.
fn breeze(t: f32) -> f32 {
    0.3 + 0.7 * smoothstep(0.36, 0.6, fbm3(v2(t * 0.13, 7.3)))
}

/// The cloth at one height: the folds, and then the ripples the puff sends
/// running across it, quicker and smaller than those.
fn folds(s: &Stage, py: f32) -> Folds {
    let t = s.time;
    let y = clamp((py + s.pan.y * 0.2) / H, 0.0, 1.0);
    let swing = 0.25 + 0.75 * y;
    let gust = fbm3(v2(t * 0.045, y * 0.9 + 3.0)) - 0.5;
    // A puff lags a little on its way down the cloth, so the hem answers
    // after the top.
    let b = swing * breeze(t - 0.6 * y);
    // The puff pushes the cloth aside and jostles it while it lasts.
    let shift = swing * (34.0 * (t * 0.19 + y * 1.4).fsin() + 60.0 * gust) + b * (26.0 * (t * 0.9 + y * 1.8).fsin() + 10.0 * (t * 2.1 + y * 3.1 + 1.3).fsin());
    let waves = [
        (0.9, y * 0.7 - t * 0.09),
        (0.6, 1.4 * (t * 0.17 + y * 1.6).fsin()),
        (0.22 * swing, t * 0.31 + y * 2.4),
        (0.4 * b, y * 2.6 - t * 1.5),
        (0.16 * b, t * 2.4 - y * 3.8),
    ];
    // How steeply a wave slopes is seen between places 1.5 apart, and nine
    // times that is how much more or less light it catches.
    let all = std::array::from_fn(|n| (waves[n].0, waves[n].0 * 9.0 * (PACES[n] * 1.5).sin() / 1.5, waves[n].1 + PACES[n] * (shift + s.pan.x * 0.2)));
    Folds::new(all, (py - CROSSBAR) / SHADOW.1)
}

fn cloth(s: &Stage, row: &Row) -> Cloth {
    static STILL: Once<Grid, Still> = Once::new();
    static LOOKS: Once<[f32; 4], Looks> = Once::new();
    // (About 2.5 of Sonora's units apart across, and 5 down.)
    let apart = if row.step > 1.5 { [2, 2] } else if row.step > 0.75 { [2, 4] } else { [4, 8] };
    let grid = Grid::new(row, (H / row.step).round() as usize, apart, 16);
    let still = STILL.get(grid, || {
        let nearer = |x: f32| UPRIGHTS.map(|at| (x - at) / SHADOW.0).into_iter().min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or_default();
        // The sun is on the right.
        Still::new(&grid, PACES, THREADS, nearer, |p| (-((p - v2(640.0, 120.0)) / v2(420.0, 300.0)).length()).exp())
    });
    let looks = LOOKS.get(s.look, || Looks::new(s.look, WEAVE.1 / WEAVE.0));
    let rows: Vec<_> = grid.rows().map(|y| folds(s, y)).collect();
    let colors = [s.c[1], s.c[0] - s.c[1], s.c[2], s.c[4] * 0.22, s.c[3]].map(|c| c * WEAVE.0);
    Cloth::new(grid, still, &rows, colors, s.pan.x * (0.2 * THREADS), &looks)
}

pub fn row(s: &Stage, row: &mut Row) {
    let cloth = s.prepared::<Frame>().0.get_or_init(|| cloth(s, row));
    cloth.row((row.y / row.step) as usize, ((row.y + s.pan.y * 0.2) * THREADS).sin(), row.rgba);
}
