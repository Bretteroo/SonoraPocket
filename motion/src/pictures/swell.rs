// SPDX-License-Identifier: AGPL-3.0-only

//! Swell: a sheet of paper drawn over with lines, one behind another, that two
//! waves going out from their middles lift and let down.
//!
//! How high each line stands in every column, how steep it is, and what color
//! that makes it are worked out once a frame. A point is then painted from the
//! nearest line that could be over it, going back until nothing behind is left
//! to see, which is one or two lines for most. All of it is in whole numbers,
//! eight points at a time (../../lanes/swell.c).

use std::sync::{Arc, OnceLock};

use crate::eights::swell::{Along, FAR, INKS, LAID, LINES, Row8, SLOPES, Waves, line, row as lines};
use crate::eights::whole;
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The nearest line there is, how far apart they are at their feet, and where
/// the foot of the first is.
const NEAREST: i32 = -7;
const APART: f32 = 10.5;
const FOOT: f32 = 478.0;

fn part(v: f32) -> i16 {
    (v * 32767.0).round() as i16
}

/// How a point is painted by how far down from a line it is: in 64ths of a
/// unit from 1.8 above it to five below, and in fourths from there on.
fn laid() -> &'static [[i16; 4]] {
    static PAINTED: OnceLock<Vec<[i16; 4]>> = OnceLock::new();
    PAINTED.get_or_init(|| (0..LAID).map(|i| {
        let i = i as f32;
        let off = if i < 436.0 { (i - 115.5) / 64.0 } else { (i - 415.5) / 4.0 };
        if off < -1.8 {
            return [0; 4];
        }
        let line = (-off * off / 0.8).exp();
        let over = max(line, smoothstep(-0.4, 0.4, off));
        let body = over * (1.0 - line);
        [over * line, over * line + 0.1 * body, 0.2 * body * (-max(off, 0.0) / 9.0).exp(), over].map(part)
    }).collect())
}

/// The colors of the lines, from the deepest to the highest, each less the
/// paper's, with how much of that is let through below them.
fn inks(c: &[V3; 6]) -> Arc<Vec<[i16; 4]>> {
    static KEPT: Once<[V3; 6], Vec<[i16; 4]>> = Once::new();
    KEPT.get(*c, || {
        (0..INKS).map(|i| {
            let at = (i as f32 + 0.5) / INKS as f32;
            let steps = [c[5], c[4], c[3], c[1], c[2]];
            let k = ((at * 4.0) as usize).min(3);
            let color = steps[k].mix(steps[k + 1], at * 4.0 - k as f32) - c[0];
            let high = clamp(0.5 + 0.5 * (at - 0.5) / 0.42, 0.0, 1.0);
            [(color.x * 16384.0) as i16, (color.y * 16384.0) as i16, (color.z * 16384.0) as i16, part(high)]
        }).collect()
    })
}

struct Frame {
    waves: Waves,
    /// Where each of the two waves begins, and the first line there is.
    begins: [V2; 2],
    first: i32,
    lines: Vec<OnceLock<Vec<i16>>>,
    inks: Arc<Vec<[i16; 4]>>,
    /// How pale it is across, behind the words.
    words: OnceLock<Vec<i16>>,
}

/// The nearest line that a point so far down could be behind.
fn first(y: f32) -> i32 {
    (floor((FOOT - 74.0 - y) / APART) as i32).max(NEAREST)
}

pub fn prepare(stage: &Stage) -> Prep {
    // The rings of a wave as they are at the beginning, and what goes with
    // them: as they go out, they are so much of the one and so much of the
    // other.
    static STILL: OnceLock<Vec<[f32; 2]>> = OnceLock::new();
    let still = STILL.get_or_init(|| (0..FAR).map(|i| {
        let r = (i as f32 + 0.5) / 256.0;
        let (sin, cos) = (6.0 * r).sin_cos();
        let less = (-0.55 * r).exp();
        [sin * less, cos * less]
    }).collect());
    let t = stage.time;
    let (gone, gone_by) = (0.8 * t).sin_cos();
    let waves = still.iter().map(|[sin, cos]| {
        let (high, on) = (sin * gone_by - cos * gone, cos * gone_by + sin * gone);
        [(high * 15000.0) as i16, ((6.0 * on - 0.55 * high) * 234.375) as i16]
    }).collect();
    let slopes = (0..SLOPES).map(|i| {
        let steep = 36.0 / 250.0 / 234.375 * (i as f32 + 0.5) * 8.0;
        let long = (1.0 + steep * steep).sqrt();
        [part(1.0 / long), (1.8 * 256.0 * long) as i16 + 4]
    }).collect();
    let y = 0.3 * stage.pan.y;
    let (nearest, farthest) = (first(y + 450.0), first(y) + LINES as i32);
    let begins = [v2(-0.75 + 0.2 * (0.1 * t).sin(), 0.1), v2(1.15 + 0.2 * (0.083 * t).cos(), -0.35 + 0.2 * (0.07 * t).sin())];
    prepared(Frame { waves: Waves { waves, slopes }, begins, first: nearest, lines: (nearest..farthest).map(|_| OnceLock::new()).collect(), inks: inks(&stage.c), words: OnceLock::new() })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let f = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let q = v2(row.x, row.y) + 0.3 * stage.pan;
    let nearest = first(q.y);
    let lines_ = std::array::from_fn(|n| {
        let k = nearest + n as i32;
        f.lines[(k - f.first) as usize].get_or_init(|| {
            let deep = 1.0 / (1.0 + 0.012 * k as f32);
            let across = 1.0 / (250.0 * deep);
            let at = Along { x: (q.x - 400.0) * across, step: row.step * across, begins: f.begins.map(|c| [c.x, (k as f32 - 21.0) * 0.105 - c.y]), lift: (36.0 * 256.0 / 15000.0 * deep * 32768.0) as i32 };
            line(&f.waves, &at, many)
        }).as_slice()
    });
    let words = f.words.get_or_init(|| (0..many).map(|i| part(0.34 * (1.0 - stage.page[0]) * smoothstep(345.0, 440.0, row.x + i as f32 * row.step))).collect());
    let pale = if stage.page[0] < 1.0 { smoothstep(62.0, 112.0, row.y) * smoothstep(384.0, 344.0, row.y) } else { 0.0 };
    let paper = stage.c[0];
    let told = Row8 {
        lines: lines_,
        down: std::array::from_fn(|n| ((q.y - FOOT + APART * (nearest + n as i32) as f32) * 256.0).round() as i32),
        laid: laid(),
        inks: &f.inks,
        words,
        pale: part(pale).into(),
        paper: [paper.x, paper.y, paper.z].map(|v| ((1.0 - v) * 16384.0).round() as i16),
    };
    lines(stage, &told, row.rgba);
}
