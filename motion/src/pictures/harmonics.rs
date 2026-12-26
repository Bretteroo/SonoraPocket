// SPDX-License-Identifier: AGPL-3.0-only

//! A song as the waves it is made of, each a ribbon of light from the line
//! they swing about, with two echoes going after it, and over them the wave
//! they make together.
//!
//! Everything but the ground goes by the column, and is worked out once a
//! frame. A row then takes eight pixels at a time and adds the light of the
//! waves that are near them (../waves.rs); where none is, they all have the
//! one color of the ground there.

use std::sync::OnceLock;

use crate::eights::Held;
use crate::fours::{Four, four};
use crate::glsl::*;
use crate::waves::{Colors, Columns, WAVES, Wave};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the line is that the waves swing about.
const MIDDLE: f32 = 232.0;

struct Frame {
    waves: [Wave; WAVES],
    colors: Colors,
    columns: OnceLock<Columns>,
}

/// How much of an overtone a song has in it.
fn part_of(s: &Stage, n: f32, which: f32) -> f32 {
    (0.32 + 0.95 * hash2(v2(n + 3.0, which * 7.0 + 2.0 + floor(s.seed)))) / n.powf(0.62)
}

pub fn prepare(s: &Stage) -> Prep {
    let over = smoothstep(0.0, 1.0, s.tune[2]);
    let swell = (1.0 + 0.45 * s.mv[3]) * (0.45 + 0.55 * s.page[2]);
    let waves = std::array::from_fn(|i| {
        let n = i as f32 + 1.0;
        // Each breathes by itself, and leans in from the two ends of the
        // screen.
        let breath = 0.62 + 0.38 * (s.time * (0.19 + 0.043 * n) + 1.7 * n).sin();
        let gone = f64::from(s.time) * (0.34 + 0.055 * f64::from(n));
        let echo = |k: f32| {
            let behind = 0.11 * k * n;
            [behind.sin(), behind.cos(), 1.0 - 0.13 * k]
        };
        Wave {
            high: 172.0 * mix(part_of(s, n, s.tune[1]), part_of(s, n, s.tune[0]), over) * breath * swell,
            turns: 4.1 * n,
            at: (2.1 * f64::from(n) - gone).rem_euclid(std::f64::consts::TAU) as f32,
            echoes: [echo(1.0), echo(2.0)],
        }
    });
    // The light of each, the further up the less. (What is faint is kept four
    // times as light, and the lines half as light: ../waves.rs.)
    let hue = |i: usize| s.c[[1, 2, 3, 4, 5, 2, 3][i]] / (0.75 + 0.25 * (i as f32 + 1.0));
    let colors = Colors {
        halo: std::array::from_fn(|i| four(if i < WAVES { hue(i) * 0.05 } else { v3(0.75, 0.86, 1.0) * 0.028 } * 4.0)),
        ribbon: std::array::from_fn(|i| four(hue(i) * 0.1 * 4.0)),
        line: std::array::from_fn(|i| four(hue(i) * 0.5)),
        echo: [1.0, 2.0].map(|k| std::array::from_fn(|i| four(hue(i) * 0.085 * (1.0 - 0.27 * k) * 4.0))),
        all: four(v3(0.75, 0.86, 1.0) * 0.2 * 4.0),
        spark: four(v3(0.85, 0.92, 1.0) * 0.4),
    };
    prepared(Frame { waves, colors, columns: OnceLock::new() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let many = row.rgba.len() / 4;
    let columns = frame.columns.get_or_init(|| Columns::new(&frame.waves, (row.x + 0.3 * s.pan.x) / 800.0, row.step / 800.0, many));
    let d = row.y + 0.3 * s.pan.y - MIDDLE;
    let base: Four = four((s.c[0] + s.c[1] * (0.05 * (-d.abs() / 120.0).exp())) * 4.0);
    columns.show(s, &Held::of(s), &frame.colors, base, d, row);
}
