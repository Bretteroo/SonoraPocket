// SPDX-License-Identifier: AGPL-3.0-only

//! Loxodrome: lines that wind out of one pole and into another, two sets of
//! them, the one over and under the other by turns, and light that runs along
//! them.
//!
//! Where a point is between the two poles (how far out by the logarithm, and
//! how far round) is worked out at every eighth of a row, and evenly bent
//! between those. In that plane the lines are straight, so how far off the
//! nearest of each set a point is follows from the part of a winding it is
//! at, and what is seen of a line follows from that alone, by a table. What is
//! soft (the inks, and the poles' own light) is worked out at every fourth row.

use std::sync::{LazyLock, OnceLock};

use crate::eights::loxodrome::{Few, Lines, Loxodrome, RUNS, SHAPES, Soft, TO_ONE};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How many lines there are in each set.
const M: f64 = 13.0;
const N: f64 = 8.0;
/// How many rows apart what is soft is worked out.
const APART: f32 = 8.0;

static LINES: LazyLock<Lines> = LazyLock::new(|| {
    let whole = |v: f32| (v + 0.5) as i16;
    let off = |n: usize| (n as f32 + 0.5) / TO_ONE;
    // Where along each line the light begins its run.
    let begins = |lines: u16, mark: f32| Few::new((0..lines).map(|n| (hash1(f32::from(n) + mark) * 65536.0) as u32 as u16));
    Lines {
        shape: (0..SHAPES).map(|n| [(-off(n) * off(n) / 1.1).exp(), 0.05 / 0.34 * (-off(n) / 4.5).exp()].map(|v| whole(v * 16384.0))).collect(),
        run: (0..RUNS).map(|n| {
            let on = (n as f32 + 0.5) / RUNS as f32;
            whole((0.09 + 0.34 * ((-(1.0 - on) * 7.0).exp() + (-on * 70.0).exp())) * 65536.0)
        }).collect(),
        begins: [begins(13, 3.0), begins(8, 40.0)],
    }
});

struct Frame {
    a: V2,
    b: V2,
    told: Loxodrome,
    /// What is soft, made by the first row that needs it.
    soft: Vec<OnceLock<Vec<Soft>>>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let a = v2(214.0, 330.0) + 16.0 * v2((0.09 * t).sin(), (0.071 * t).cos()) - 0.3 * s.pan;
    let b = v2(606.0, 128.0) + 16.0 * v2((0.083 * t).cos(), (0.061 * t).sin()) - 0.3 * s.pan;
    let t = f64::from(t);
    // Once round all of its lines a set is as it was, but for which of them
    // are over. (There are 39 more, so that there is none less than nothing.)
    let rounds = (0.1 * t / M).floor();
    let run = |by: f64| ((by * t).fract() * 65536.0) as u32 as u16;
    let part = |c: V3, much: f32| [c.x, c.y, c.z].map(|v| v * much * 16384.0);
    let lit = 1.0 + 0.5 * s.mv[3];
    let told = Loxodrome {
        over: 1.0 / (b - a).length(),
        // (With the half that makes the nearest line the one below.)
        turned: [(39.5 - (0.1 * t - rounds * M)) as f32, (0.5 + (0.13 * t).rem_euclid(N)) as f32],
        run: [run(0.19), run(0.15)],
        odd: (rounds as i32 + 1) & 1,
        ground: part(s.c[0], 1.0),
        poles: [part(s.c[1], 0.3), part(s.c[5], 0.4)],
        ink: std::array::from_fn(|n| part(s.c[1 + n], lit)),
        ..Loxodrome::default()
    };
    let soft = (0..s.screen.1 as usize / APART as usize + 2).map(|_| OnceLock::new()).collect();
    prepared(Frame { a, b, told, soft })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let (a, b) = (frame.a, frame.b);
    let (top, deep) = (s.to_sonora(0.0, 0.0).y, s.to_sonora(0.0, APART).y - s.to_sonora(0.0, 0.0).y);
    let many = row.rgba.len() / 4;
    let at = |y: f32| Loxodrome { a: [row.x - a.x, y - a.y], b: [row.x - b.x, y - b.y], step: row.step, ..frame.told };
    let down = max((row.y - top) / deep, 0.0);
    let n = (down as usize).min(frame.soft.len() - 2);
    let soft = [n, n + 1].map(|n| &frame.soft[n].get_or_init(|| crate::eights::loxodrome::soft(&at(top + n as f32 * deep), many))[..]);
    // Between the poles, the angle comes round where the row crosses from the
    // one side of them to the other.
    let part = (row.y - a.y) / (b.y - a.y);
    let round = if part > 0.0 && part < 1.0 { ((a.x + (b.x - a.x) * part - row.x) / row.step).ceil().max(0.0) as i32 } else { 1 << 14 };
    // (Of a pole's own light there is nothing this far off.)
    let near = [a, b].map(|pole| {
        let half = 160.0 * 160.0 - (row.y - pole.y).powi(2);
        let half = if half > 0.0 { half.sqrt() } else { return [0; 2] };
        [pole.x - half, pole.x + half].map(|x| ((x - row.x) / row.step) as i32)
    });
    crate::eights::loxodrome::row(s, &Loxodrome { round, near, ..at(row.y) }, soft, down - n as f32, &LINES, row.rgba);
}
