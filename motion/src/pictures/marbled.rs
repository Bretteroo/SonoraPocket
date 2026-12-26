// SPDX-License-Identifier: AGPL-3.0-only

//! Marbled: a sheet of marbled paper, whose colors were laid down in bands and
//! then drawn with a rake and two combs, all still being drawn a little.
//!
//! Every point is followed back to the band it came from: through each comb in
//! turn, the last first. How far a comb carried what lies between its teeth is
//! the same for every tooth, so it is looked up. Some bands are finer than the
//! screen's points, so four looks are taken at each; what comes after the
//! combs changes slowly, and is worked out once for the four of them, with how
//! much more it is a little further on. All of it is in whole numbers, eight
//! points at a time (../../lanes/marbled.c).

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::eights::marbled::{At, BAND, BANDS, BANDS_BEFORE, COMBS, Row8, SINES, Swim, Tables, WAVES, row as paper};
use crate::eights::{Even, Rows, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The gaps between the teeth of the three combs, the last of them first.
const GAPS: [f32; 3] = [62.0, 19.0, 128.0];
/// The middle of the paper, that how far down a place is is counted from.
const MIDDLE: f32 = 140.0;

/// How far a comb has carried what lies at `x`: what is near a tooth goes with
/// it, and less and less the farther off it is. If it is a pair of combs, each
/// second tooth went the other way.
fn pulled(x: f32, gap: f32, far: f32, both: bool) -> f32 {
    let g = x / gap + 0.5;
    let d = (fract(g) - 0.5).abs() * gap;
    let (near, next) = ((-d / far).exp(), (-(gap - d) / far).exp());
    if !both { near + next } else if (floor(g) as i32).rem_euclid(2) == 1 { next - near } else { near - next }
}

fn part(v: f32) -> i16 {
    (v * 32767.0).round() as i16
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let comb = |k: usize, round: f32, of: &dyn Fn(f32) -> f32| (0..=COMBS[k]).map(|i| part(of(round * i as f32 / COMBS[k] as f32))).collect();
        Tables {
            // (Between the teeth of the second it comes to a little over one.)
            combs: [comb(0, 2.0 * GAPS[0], &|x| pulled(x, GAPS[0], 13.0, true)), comb(1, GAPS[1], &|x| 0.95 * pulled(x, GAPS[1], 5.2, false)), comb(2, 2.0 * GAPS[2], &|x| pulled(x, GAPS[2], 42.0, true))],
            sines: (0..SINES).flat_map(|i| {
                let (sin, cos) = ((i as f32 + 0.5) / SINES as f32 * TAU).sin_cos();
                [part(sin), part(cos)]
            }).collect(),
        }
    })
}

/// The bands of color as they were first laid, and the least of each color
/// there is in them, and the most.
struct Bands {
    parts: Vec<u32>,
    least: V3,
    most: V3,
}

fn bands(c: &[V3; 6]) -> Arc<Bands> {
    static KEPT: Once<[V3; 6], Bands> = Once::new();
    KEPT.get(*c, || {
        let of = |pick: fn(f32, f32) -> f32| c.iter().fold(c[0], |a, b| v3(pick(a.x, b.x), pick(a.y, b.y), pick(a.z, b.z)));
        let (least, most) = (of(min), of(max));
        let parts = (0..BANDS as i32).flat_map(|k| {
            let k = k - BANDS_BEFORE;
            let color = c[[0, 1, 0, 2, 3, 4][k.rem_euclid(6) as usize]];
            // A thread of dark where two of them meet.
            let line = 0.055 + 0.05 * hash1(k as f32 + 4.0);
            let dark = if hash1(k as f32 * 1.9 + 7.0) < 0.35 { 0.0 } else { 0.85 };
            (0..BAND).map(move |i| {
                let f = (i as f32 + 0.5) / BAND as f32;
                let light = color.mix(c[5], dark * smoothstep(line, line * 0.3, min(f, 1.0 - f)));
                let byte = |v: f32, least: f32, most: f32| (clamp((v - least) / max(most - least, 1e-6), 0.0, 1.0) * 255.0 + 0.5) as u32;
                byte(light.x, least.x, most.x) | byte(light.y, least.y, most.y) << 8 | byte(light.z, least.z, most.z) << 16
            })
        }).collect();
        Bands { parts, least, most }
    })
}

/// How the whole paper swims one way: by a noise so wide that a row of it goes
/// by one smooth step from each corner of its grid to the next.
struct Across {
    eased: Vec<i16>,
    cell: Vec<u8>,
    /// The first of its cells, and how many there are.
    first: f32,
    cells: usize,
}

fn across(x: f32, step: f32, from: f32, many: usize) -> Across {
    let at = |i: usize| (x + i as f32 * step) * 0.005 + from;
    let first = floor(at(0));
    Across {
        eased: (0..many).map(|i| {
            let f = fract(at(i));
            part(f * f * f * (f * (f * 6.0 - 15.0) + 10.0))
        }).collect(),
        cell: (0..many).map(|i| ((floor(at(i)) - first) as u8).min(7)).collect(),
        first,
        cells: (floor(at(many - 1)) - first) as usize + 1,
    }
}

impl Across {
    fn on(&self, y: f32) -> Swim<'_> {
        // (In 1800ths, 36 units at most either way.)
        let corners: [f32; 9] = std::array::from_fn(|i| if i > self.cells { 0.0 } else { (noise(v2(self.first + i as f32, y)) - 0.5) * 36.0 * 1800.0 });
        Swim { eased: &self.eased, cell: &self.cell, from: std::array::from_fn(|i| corners[i] as i16), more: std::array::from_fn(|i| (0.5 * (corners[i + 1] - corners[i])) as i16) }
    }
}

struct Frame {
    waves: Vec<i16>,
    bands: Arc<Bands>,
    /// How each point across swims, and how pale the paper is there, if that
    /// is not the same.
    across: OnceLock<([Across; 2], Option<Vec<i16>>)>,
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    // How far to one side the wave has what lies so far down, and that and
    // how the first comb was led by the waves of its own; and how much more
    // of each a unit further down.
    let waves = (0..WAVES).flat_map(|i| {
        let y = (i as f32 + 0.5) * 0.5 - 256.0 + MIDDLE;
        let ((sway, sway_on), (lead, lead_on)) = ((y * 0.021 + t * 0.045).sin_cos(), (y * 0.03 - t * 0.04).sin_cos());
        let teeth = 65536.0 / (2.0 * GAPS[0]);
        [-24.0 * 256.0 * sway, -24.0 * 0.021 * 256.0 * sway_on, (11.0 * lead - 24.0 * sway) * teeth, (0.33 * lead_on - 24.0 * 0.021 * sway_on) * teeth].map(|v| v.round() as i16)
    }).collect();
    prepared(Frame { waves, bands: bands(&stage.c), across: OnceLock::new() })
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PAPER: Rows<(), Vec<i16>> = Rows::new();
    let f = stage.prepared::<Frame>();
    let (t, many) = (stage.time, whole(row.rgba.len() / 4));
    let tooth = PAPER.get(stage, row, (), || (0..many).map(|i| ((1.0 + 0.045 * (noise(v2(row.x + i as f32 * row.step, row.y) * 0.9) - 0.5)) * 16384.0) as i16).collect());
    let from = [0.02 * t, 5.0 - 0.017 * t];
    // The paper took less color toward its fore edge, where the words are when
    // there is no list.
    let lens = stage.page[0];
    let (swim, pale) = f.across.get_or_init(|| (from.map(|from| across(row.x, row.step, from, many)), (lens < 1.0).then(|| (0..many).map(|i| part(0.5 * smoothstep(300.0, 470.0, row.x + i as f32 * row.step) * (1.0 - lens))).collect())));
    let q = (v2(row.x, row.y) + 0.4 * stage.pan) * 0.62;
    let along = |by: f32| Even::new(f64::from(q.x * by), f64::from(row.step * 0.62 * by));
    // (Of a number that comes round.)
    let round = |v: f32| v.round() as i64 as i32;
    let light = |c: V3, all: f32| [c.x, c.y, c.z].map(|v| (v * all + 0.5) as i16);
    let at = At {
        teeth: along(65536.0 / (2.0 * GAPS[0])),
        place: along(256.0),
        cells: along(7.68),
        line: round((q.y - MIDDLE) * 128.0),
        between: round(q.y * 65536.0 / GAPS[1]),
        down: round((q.y - MIDDLE) * 100.0),
        drawn: [round(-17.0 * (t * 0.03).sin() * 1900.0), round((46.0 + 14.0 * (t * 0.037).sin()) * 256.0 / 0.95), round((92.0 + 26.0 * (t * 0.029 + 1.0).sin()) * 256.0)],
        gone: round(0.35 * t * 256.0),
        laid: round((0.043 * MIDDLE + stage.own(1.0).x) * 65536.0 / TAU),
        paler: part(0.12 + 0.3 * smoothstep(62.0, 24.0, row.y)).into(),
        light: light(stage.c[0], 16384.0),
        least: light(f.bands.least, 16384.0),
        more: light(f.bands.most - f.bands.least, 16384.0 * 32768.0 / 32640.0),
    };
    let told = Row8 { waves: &f.waves, bands: &f.bands.parts, paper: &tooth, pale: pale.as_deref(), swim: [swim[0].on(row.y * 0.005 + from[0]), swim[1].on(row.y * 0.005 + from[1])], at };
    paper(stage, tables(), &told, row.rgba);
}
