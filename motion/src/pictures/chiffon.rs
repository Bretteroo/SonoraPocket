// SPDX-License-Identifier: AGPL-3.0-only

//! Chiffon: five lengths of it, sheer and dyed, hung one over another and
//! stirred by the air, with the sun behind them.
//!
//! What a veil is like goes by how far along it a point is, so a table has
//! that, made once a frame. Where the veil and its folds are is then worked out
//! at every eighth point of every sixth row, how steep it stands at every
//! fourth point of every other row, and what that does to the light, with its
//! edges and its weave, at every point where the veil is.

use std::sync::{LazyLock, OnceLock};

use crate::eights::chiffon::{Across, Along, Folds, PARTS, ROUND, STEEP, Veil, places};
use crate::eights::{Even, Left, Shared, Spare, part14, whole};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// A veil is measured in hundreds of Sonora's points, and this is how far
/// apart the places along it are that the table has.
const LONG: f32 = 100.0;
const APART: f32 = 0.08;
/// How many rows apart is what is kept of a veil, and how it is folded.
const KEPT: usize = 6;
const FOLDED: usize = 2;
/// How many times the weave goes up and down in that length.
const WEAVE: f32 = 190.0 / TAU;

struct Length {
    along: Vec<Along>,
    /// How far along it the first of those is.
    from: f32,
    /// How far along and across it a point is at nothing, and how much
    /// further for each point across the screen, and down it.
    at: V2,
    across: V2,
    down: V2,
    takes: [i16; 4],
    light: [i16; 4],
}

struct Frame {
    veils: Vec<Length>,
    /// How much of the sun comes to every eighth point across.
    sun: OnceLock<Vec<f32>>,
    /// What the rows make for each other.
    kept: Shared<Vec<i16>>,
    folds: Shared<Folds>,
    /// What is laid over the row where a list is.
    much: OnceLock<Vec<i16>>,
}

/// How much more of what shines goes to white, by how much of the sun there
/// is, in 128ths: with what the shine was made less by taken off again.
static BRIGHT: LazyLock<Vec<i16>> = LazyLock::new(|| {
    (0..=256).map(|n| {
        let sun = n as f32 / 256.0;
        (0.07 * sun / (0.42 * (0.6 + 0.4 * sun)) * 4.0 * 32767.0) as i16
    }).collect()
});

fn length(s: &Stage, k: usize) -> Length {
    let t = s.time;
    let (dye, white) = ([s.c[4], s.c[3], s.c[5], s.c[1], s.c[2]][k], v3(1.0, 1.0, 1.0));
    let k = k as f32;
    let a = -0.3 - 0.16 * k + 0.32 * modf(k, 2.0) + 0.05 * (0.13 * t + 2.0 * k).sin();
    let part = |v: V2| turn(v, -a) / LONG;
    let (at, across, down) = (part((0.35 + 0.08 * k) * s.pan - v2(400.0, 225.0)), part(v2(1.0, 0.0)), part(v2(0.0, 1.0)));
    // All of it that a row may ask for: a few points past the screen's end.
    let (from, to) = (s.to_sonora(0.0, 0.0), s.to_sonora(places(s.screen.0 as usize) as f32 * 8.0, s.screen.1 as f32 + 8.0));
    let corners = [from, v2(to.x, from.y), v2(from.x, to.y), to].map(|p| at.x + across.x * p.x + down.x * p.y);
    let (from, to) = (corners.iter().fold(f32::MAX, |v, c| v.min(*c)) - APART, corners.iter().fold(f32::MIN, |v, c| v.max(*c)) + 2.0 * APART);
    let along = (0..=((to - from) / APART) as usize).map(|n| {
        let x = from + n as f32 * APART;
        let mid = 1.02 * (k - 2.0) + 0.42 * (0.72 * x - 0.46 * t + 1.9 * k).fsin() + 0.2 * (1.43 * x + 0.31 * t + 0.8 * k).fsin();
        let wide = 0.98 + 0.34 * (0.61 * x - 0.35 * t + 2.3 * k).fsin() + 0.14 * (1.9 * x - 0.6 * t + k).fsin();
        let folds = [
            1.1 * (0.83 * x - 0.5 * t + k).fsin() + 2.0 * k,
            1.7 * (1.27 * x - 0.72 * t + 2.0 * k).fsin() + 0.8 * (2.6 * x + 0.4 * t).fsin(),
            2.3 * (1.1 * x - 0.9 * t + 3.0 * k).fsin(),
        ].map(|v| (v / TAU * ROUND) as i32 as i16);
        let half = wide * LONG * PARTS;
        [(mid * LONG * PARTS) as i16, half as i16, (2048.0 * 32768.0 / half) as i16, (0.6 * 2.0 * STEEP * (0.5 + 0.5 * (0.9 * x + k).fsin())) as i16, folds[0], folds[1], folds[2], 0]
    }).collect();
    let four = |[r, g, b]: [i16; 3]| [r, g, b, 0];
    Length { along, from, at, across, down, takes: four(part14((white - dye) * 2.0)), light: four(part14(dye.mix(white, 0.78))) }
}

pub fn prepare(s: &Stage) -> Prep {
    static LEFT: (Left<Vec<i16>>, Left<Folds>) = (Left::new(), Left::new());
    prepared(Frame { veils: (0..5).map(|k| length(s, k)).collect(), sun: OnceLock::new(), kept: Shared::new(&LEFT.0), folds: Shared::new(&LEFT.1), much: OnceLock::new() })
}

impl Length {
    fn place(&self, p: V2) -> V2 {
        self.at + self.across * p.x + self.down * p.y
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    // How much of the sun comes to every eighth point of a row at some height.
    let sun = |y: f32| -> Vec<i16> {
        let across = frame.sun.get_or_init(|| (0..places(many)).map(|n| (-((row.x + 8.0 * n as f32 * row.step + 0.25 * s.pan.x - 170.0) / 420.0).powi(2)).exp()).collect());
        let down = 32767.0 * (-((y + 0.25 * s.pan.y - 120.0) / 330.0).powi(2)).exp();
        across.iter().map(|v| (v * down) as i16).collect()
    };
    let n = ((row.y - s.to_sonora(0.0, 0.0).y) / row.step).max(0.0) as usize;
    let height = |k: usize| row.y + (k as f32 - n as f32) * row.step;
    let kept = |k: usize| {
        frame.kept.get(k, |room| {
            let y = height(k * KEPT);
            let veils: Vec<_> = frame.veils.iter().map(|veil| {
                let (at, on) = (veil.place(v2(row.x, y)), veil.across * (8.0 * row.step));
                (&veil.along[..], Across { x: Even::new(f64::from((at.x - veil.from) / APART), f64::from(on.x / APART)), y: at.y * LONG, down: on.y * LONG })
            }).collect();
            crate::eights::chiffon::nodes(&veils, &sun(y), room)
        })
    };
    let folds = |k: usize| {
        frame.folds.get(k, |room| {
            let (upper, lower) = (kept(k * FOLDED / KEPT), kept(k * FOLDED / KEPT + 1));
            crate::eights::chiffon::folds([&upper, &lower], (k * FOLDED % KEPT) as f32 / KEPT as f32, frame.veils.len(), room)
        })
    };

    let sun = sun(row.y);
    static ROOM: Spare<[Vec<i16>; 2]> = Spare::new();
    ROOM.with(|[col, all]| {
        col.resize(3 * many, 0);
        all.clear();
        all.resize(many, 0);
        crate::eights::chiffon::ground(part14(v3(0.965, 0.95, 0.955)), part14(s.c[0]), &sun, col);
        let veils: Vec<_> = frame.veils.iter().map(|veil| {
            let (at, on) = (veil.place(v2(row.x, row.y)), veil.across * row.step);
            let weave = |at: f32, on: f32| Even::new(f64::from(at) * f64::from(WEAVE * ROUND), f64::from(on) * f64::from(WEAVE * ROUND));
            Veil { takes: veil.takes, light: veil.light, x: weave(at.x, on.x), y: weave(at.y, on.y) }
        }).collect();
        let (nodes, down) = ([kept(n / KEPT), kept(n / KEPT + 1)], (n % KEPT) as f32 / KEPT as f32);
        let folded = [folds(n / FOLDED), folds(n.div_ceil(FOLDED))];
        crate::eights::chiffon::lay(&veils, [&nodes[0], &nodes[1]], down, [&folded[0], &folded[1]], col, all);

        let bright: Vec<i16> = sun.iter().map(|sun| BRIGHT[(*sun as usize + 64) >> 7]).collect();
        let most = 0.5 * (1.0 - s.page[0]);
        let from = if most > 0.0 { ((340.0 - row.x) / row.step).max(0.0) as usize / 8 * 8 } else { many };
        let much = frame.much.get_or_init(|| if from < many { (0..many).map(|i| (32767.0 * most * smoothstep(340.0, 470.0, row.x + i as f32 * row.step)) as i16).collect() } else { Vec::new() });
        crate::eights::chiffon::row(s, col, all, &bright, part14(s.c[0]), much, from, row.rgba);
    });
}
