// SPDX-License-Identifier: AGPL-3.0-only

//! Pool: sunlight on the tiled floor of a pool, in a net of bright lines that
//! join and part as the water moves, with a second, fainter net a little apart
//! from the first.
//!
//! The lines are the edges between cells whose middles wander: where the two
//! nearest are equally far off. All but the lines themselves is smooth, so
//! the water, the floor, and how far off each cell is are worked out once a
//! frame for the corners of blocks of eight points and four rows, and with
//! each block goes which cells are among the two nearest anywhere in it,
//! mostly two or three. A row then has only to find, eight points at a time,
//! by how much one is nearer than the other (../../lanes/pool.c). The red and
//! the blue of the light land a hair apart from the green, which moves how far
//! off a cell is by as much as it lies that way.

use std::sync::OnceLock;

use crate::eights::pool::*;
use crate::eights::{rings::Rings, whole};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

struct Frame {
    lines: Vec<Line>,
    nets: [Cells; 2],
    look: Look,
    rings: Rings,
}

/// What an edge gives, by how far off it is.
fn near() -> &'static (Vec<[i16; 2]>, Vec<i16>) {
    static KEPT: OnceLock<(Vec<[i16; 2]>, Vec<i16>)> = OnceLock::new();
    KEPT.get_or_init(|| {
        let far = |n: usize| n as f32 / 2048.0;
        let part = |v: f32| (v * 16384.0 + 0.5) as i16;
        let one = |n: usize| {
            let soft = (-far(n) / 0.06).exp();
            [part(0.4 * (-far(n) * far(n) / 0.0011).exp() + 0.06 * soft), part(0.1 * soft)]
        };
        let two = |n: usize| part(0.24 * (-far(n) * far(n) / 0.0008).exp());
        ((0..NEAR).map(one).collect(), (0..NEAR).map(two).collect())
    })
}

/// A net as it is at a time, as far as `within` goes, moved `aside`.
fn net(t: f32, within: [[f32; 2]; 2], aside: [f32; 2]) -> Net {
    let first = [0, 1].map(|n| (within[n][0] + aside[n]).floor() as i32 - 1);
    let many = [0, 1].map(|n| ((within[n][1] + aside[n]).floor() as i32 + 2 - first[n]) as usize);
    let wide = many[0].max(3);
    let mut cells: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::with_capacity(wide * many[1]));
    for y in 0..many[1].max(3) {
        for x in 0..wide {
            let g = v2((first[0] + x as i32) as f32, (first[1] + y as i32) as f32);
            let h = hash22(g);
            let at = |g: f32, h: f32| g + 0.5 + 0.4 * (t * (0.45 + 0.4 * h) + TAU * h).sin();
            cells[0].push(at(g.x, h.x));
            cells[1].push(at(g.y, h.y));
            cells[2].push(0.12 * (0.5 + 0.5 * (t * 0.4 + TAU * h.y).sin()));
        }
    }
    Net { first, wide, cells, aside }
}

pub fn prepare(stage: &Stage) -> Prep {
    // Water this deep moves slowly.
    let t = stage.time * 0.5;
    let ripple = |i: usize| {
        let f = i as f32;
        let (y, x) = (2.4 * f + 0.5 * (f * 3.7).sin()).sin_cos();
        let len = 0.036 + 0.042 * hash1(f + 3.0);
        Ripple { across: len * x, down: len * y, at: t * (0.17 + 0.15 * hash1(f + 8.0)) + 1.7 * f, tilt: [0.4 * x / len, 0.4 * y / len] }
    };
    let ripples: [Ripple; 9] = std::array::from_fn(ripple);
    let (upper, lower) = (stage.c[0], stage.c[2]);
    let water = Water { pan: [0.5 * stage.pan.x, 0.5 * stage.pan.y], t, upper: [upper.x, upper.y, upper.z], lower: [lower.x, lower.y, lower.z] };
    let (from, next) = (stage.to_sonora(0.5, 0.5), stage.to_sonora(1.5, 1.5));
    let step = next.x - from.x;
    let blocks = whole(stage.screen.0 as usize) / 8;
    let lines: Vec<Line> = (0..=(stage.screen.1 as usize).div_ceil(BLOCK.1)).map(|n| {
        Line::new(&ripples, &water, v2(from.x, from.y + (n * BLOCK.1) as f32 * step), step * BLOCK.0 as f32, whole(blocks + 1))
    }).collect();
    let within = lines.iter().map(Line::within).reduce(|a, b| [0, 1].map(|n| [a[n][0].min(b[n][0]), a[n][1].max(b[n][1])])).unwrap();
    let nets = [net(t, within, [0.0, 0.0]), net(t * 1.1 + 4.0, within, [0.11, 0.07])];
    let nets = [Cells::new(&nets[0], &lines, blocks, true), Cells::new(&nets[1], &lines, blocks, false)];
    let (near, near_too) = near().clone();
    let look = Look { near, near_too, ink: part(stage.c[1]), deep: part(stage.c[3]), rim: part(v3(stage.rim[0], stage.rim[1], stage.rim[2])) };
    prepared(Frame { lines, nets, look, rings: Rings::new(stage) })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let down = (row.y - stage.to_sonora(0.5, 0.5).y) / row.step;
    let n = ((down / BLOCK.1 as f32) as usize).min(frame.lines.len() - 2);
    let part = clamp(down / BLOCK.1 as f32 - n as f32, 0.0, 0.999);
    let rings = frame.rings.row(stage, row);
    crate::eights::pool::row(stage, &frame.look, [&frame.lines[n], &frame.lines[n + 1]], part, [&frame.nets[0], &frame.nets[1]], n, rings.as_deref(), row.rgba);
}
