// SPDX-License-Identifier: AGPL-3.0-only

//! Sea Sparkle: a beach at night, where waves come in one after another, lit
//! from within wherever they break, and what lives in the water goes on
//! glowing in the foam and on the wet sand.
//!
//! The sky and the headland stay as they are but for the twinkling of the
//! stars, so their rows are kept finished, each with a list of what stars are
//! in it. The sea is new at every point of every frame, and is worked out in
//! whole numbers, eight points at a time (../../lanes/seasparkle.c). Every
//! place it looks up in noise goes by how far along the row a point is, how
//! far the waves bend there, and which wave it is in. The first of these goes
//! evenly, so a row needs only to be told where each begins and how far on
//! the next is.

use std::sync::OnceLock;

use crate::along::{Fields, finish};
use crate::eights::seasparkle::{Place, Sea, Tables, row as sea};
use crate::eights::{ALL_NOISE, Even, Rows, fbm, whole};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the sky ends.
const SKY: f32 = 136.0;
/// How far one wave is from the next.
const APART: f64 = 3.3;
/// How far to either side the waves can bend.
const BEND: f64 = 1.1;

/// Of what part of one there is, as a whole number.
fn part(v: f32) -> i16 {
    (v * 32767.0) as i16
}

struct Frame {
    /// The noise the waves bend by, wide and narrow, at each corner of its
    /// grid and the next.
    bends: [Vec<i16>; 2],
    /// The beach, worked out by the first row that needs it.
    beach: OnceLock<Beach>,
}

/// How far up the beach the last wave has run at each pixel across, in 64ths,
/// how light its edge is there, and the least and the most of the first.
struct Beach {
    run: Vec<i16>,
    froth: Vec<i16>,
    low: f32,
    high: f32,
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let bends = [3.0 + t * 0.02, t * 0.06].map(|y| {
        let (n, f) = (floor(y), fract(y));
        let eased = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        let corners: Vec<i16> = (0..257).map(|x| (mix(hash2(v2(x as f32, n)), hash2(v2(x as f32, n + 1.0)), eased) * ALL_NOISE) as i16).collect();
        corners.windows(2).flatten().copied().collect()
    });
    prepared(Frame { bends, beach: OnceLock::new() })
}

fn beach(stage: &Stage, x: f32, step: f32, many: usize) -> Beach {
    let t = stage.time;
    let fields = Fields::new(stage);
    let line = |scale: f32, x: f32, y: f32| {
        let mut v = vec![0.0; many];
        fields.noise(v2(x * scale, y), v2(step * scale, 0.0), &mut v);
        v
    };
    let (wide, narrow, froth) = (line(0.007, x + 0.4 * stage.pan.x, t * 0.12), line(0.031, x, t * 0.2), line(0.09, x, t * 0.7));
    let middle = 401.0 + 17.0 * (t * 0.66).sin() + 10.0 * (t * 0.41 + 1.0).sin();
    let run: Vec<f32> = wide.iter().zip(&narrow).map(|(wide, narrow)| middle + 20.0 * (wide - 0.5) + 8.0 * narrow).collect();
    Beach {
        low: run.iter().copied().fold(f32::MAX, min),
        high: run.iter().copied().fold(f32::MIN, max),
        run: run.iter().map(|v| (v * 64.0) as i16).collect(),
        froth: froth.iter().map(|v| (0.85 * (0.45 + 0.75 * v) * 16384.0) as i16).collect(),
    }
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let wave = |i: usize| (i as f32 + 0.5) / 1024.0;
        let crest = |f: f32| (-(f / 0.035) * (f / 0.035)).exp() + (-((1.0 - f) / 0.012) * ((1.0 - f) / 0.012)).exp();
        Tables {
            waves: (0..1024).map(wave).flat_map(|f| [(0.8 * (-f * 5.5).exp() * 8192.0) as i16, (0.4 * (-f * 3.0).exp() * 8192.0) as i16, (0.11 * ((-f * 3.2).exp() + smoothstep(0.7, 1.0, f)) * 16384.0) as i16, part(0.45 * smoothstep(0.82, 0.97, f))]).collect(),
            fades: (0..1024).map(|i| part((-2.0 * wave(i)).exp())).collect(),
            crests: (0..1024).map(|i| part(crest((if i < 512 { i } else { i + 3072 } as f32 + 0.5) / 4096.0))).collect(),
            shore: (0..208 * 16).flat_map(|i| {
                let down = (i as f32 + 0.5) / 16.0 - 112.0;
                let edge = (-down.abs() / 2.6).exp() + 0.35 * (-max(-down, 0.0) / 16.0).exp();
                [if i == 0 { 0 } else { (edge * 16384.0) as i16 }, part((-max(down, 0.0) / 24.0).exp())]
            }).collect(),
            sparks: (0..65536).map(|i| {
                let cell = v2((i & 255) as f32, (i >> 8) as f32);
                let at = (hash22(cell + 7.0) * 0.4 + 0.3) * 256.0;
                if hash22(cell).x < 0.8 { 0 } else { at.x as u16 | (at.y as u16) << 8 }
            }).collect(),
            spots: (0..=6711 / 8).map(|i| part(smoothstep(0.32, 0.0, (i as f32 * 8.0 + 4.0).sqrt() / 256.0))).collect(),
        }
    })
}

/// A row of the sky, finished but for its stars.
struct Sky {
    rgba: Vec<u8>,
    stars: Vec<Star>,
}

/// A star's light on one pixel: how much of it, how quickly it twinkles and
/// from where on, and what is behind it.
struct Star {
    at: usize,
    much: f32,
    pace: f32,
    from: f32,
    behind: V3,
}

fn sky(stage: &Stage, row: &Row) -> Sky {
    let many = row.rgba.len() / 4;
    let c = &stage.c;
    let q = v2(row.x, row.y) + 0.07 * stage.pan;
    let mut cloud = vec![0; whole(many)];
    fbm(q * 0.016 + stage.own(1.0), v2(row.step * 0.016, 0.0), 5, &mut cloud);
    let dark = c[0].mix(c[1], 0.15 + 0.6 * smoothstep(-SKY, 0.0, row.y - SKY));
    let mut col: Vec<V3> = (0..many).map(|i| {
        let way = (q.x + i as f32 * row.step - 300.0 - 1.3 * q.y) / 105.0;
        dark + c[5] * (0.04 * (-way * way).fexp() * smoothstep(0.3, 0.75, f32::from(cloud[i]) / ALL_NOISE))
    }).collect();
    // A headland, with nothing behind it to be seen.
    let mut clear = vec![1.0; many];
    if row.y > SKY - 72.0 {
        for i in 0..many {
            let x = row.x + i as f32 * row.step;
            if x <= 520.0 {
                continue;
            }
            let land = SKY - 5.0 - 58.0 * smoothstep(560.0, 860.0, x + 0.12 * stage.pan.x) - 8.0 * noise(v2(x * 0.03, 2.0));
            let much = smoothstep(land - 0.7, land + 0.7, row.y) * smoothstep(520.0, 580.0, x);
            (col[i], clear[i]) = (col[i].mix(c[0] * 0.7, much), 1.0 - much);
        }
    }
    let mut stars = Vec::new();
    for f in [0.0, 1.0] {
        let size = 8.0 + 11.0 * f;
        let down = q.y / size;
        for n in (q.x / size) as i32 - 1..=((q.x + many as f32 * row.step) / size) as i32 {
            let cell = v2(n as f32, floor(down));
            let h = hash22(cell + 9.0 * f);
            let at = cell + hash22(cell + 5.0 + 9.0 * f) * 0.6 + 0.2;
            let off = down - at.y;
            if h.x < 0.86 || off.abs() >= 0.12 {
                continue;
            }
            let half = (0.0144 - off * off).sqrt();
            // The first pixel past a place.
            let pixel = |x: f32| {
                let v = (x * size - q.x) / row.step;
                if v < 0.0 { 0 } else { v as usize + 1 }
            };
            for i in pixel(at.x - half)..pixel(at.x + half).min(many) {
                let x = (q.x + i as f32 * row.step) / size - at.x;
                let much = smoothstep(0.12, 0.0, v2(x, off).length()) * (0.12 + 0.5 * f * h.y) * clear[i];
                stars.push(Star { at: i, much, pace: 0.6 + 2.0 * h.y, from: 40.0 * h.x, behind: col[i] });
            }
        }
    }
    let mut rgba = vec![255; 4 * many];
    finish(stage, &col, &vec![V3::ZERO; many], &mut rgba);
    Sky { rgba, stars }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static ROWS: Rows<(V2, f32, [V3; 3], [f32; 4]), Sky> = Rows::new();
    let c = &stage.c;
    let y = row.y;
    let down = y - SKY;
    if down < 0.0 {
        let sky = ROWS.get(stage, row, (stage.pan, stage.seed, [c[0], c[1], c[5]], stage.look), || sky(stage, row));
        row.rgba.copy_from_slice(&sky.rgba);
        let light: Vec<V3> = sky.stars.iter().map(|star| c[5] * (star.much * (0.7 + 0.3 * (stage.time * star.pace + star.from).fsin()))).collect();
        let behind: Vec<V3> = sky.stars.iter().map(|star| star.behind).collect();
        let mut shown = vec![255; 4 * light.len()];
        finish(stage, &behind, &light, &mut shown);
        for (star, shown) in sky.stars.iter().zip(shown.chunks_exact(4)) {
            // (Where two are on one pixel, the lighter one is what shows.)
            row.rgba[4 * star.at..][..4].iter_mut().zip(shown).for_each(|(to, shown)| *to = (*to).max(*shown));
        }
        return;
    }

    // The sea, laid back to its edge: v is how far out, and u along the beach.
    let f = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let beach = f.beach.get_or_init(|| beach(stage, row.x, row.step, many));
    let (pan, t) = (stage.pan, f64::from(stage.time));
    let v = 980.0 / (down + 9.0);
    let (u, on) = (f64::from((row.x + 0.4 * pan.x - 400.0) * v * 0.0052), f64::from(row.step * v * 0.0052));
    let v = v + 0.006 * pan.y;
    // How far out a point is, but for the bend of the waves, and the nearest
    // that any comes with it.
    let out = f64::from(v) + 0.12 * u;
    let near = out.min(out + 0.12 * on * many as f64) - BEND;
    let first = (near / APART + t * 0.105).floor();
    let place = |of_u: f64, of_out: f64, of_wave: f64, from: f64| Place { along: Even::place(of_u * u + of_out * out + of_wave * first + from, (of_u + 0.12 * of_out) * on), bend: (of_out * 512.0) as i32, wave: (of_wave * 256.0) as i32 };
    // (Each size of `fbm3` is turned from the last, and so comes of both.)
    let mut size = [[3.4, 0.0, 2.0, 0.0], [0.0, 5.0, 0.0, t * 0.5]];
    let lace = [0, 1, 2].map(|_| {
        let here = size.map(|[u, out, wave, from]| place(u, out, wave, from));
        let turned = |a: f64, b: f64, from: f64| std::array::from_fn(|k| a * size[0][k] + b * size[1][k] + if k == 3 { from } else { 0.0 });
        size = [turned(1.6, -1.2, 11.3), turned(1.2, 1.6, 11.3)];
        here
    });
    let still = |at: f32, on: f32| Place { along: Even::place(f64::from(at), f64::from(on)), ..Place::default() };
    let light = |c: V3, all: f32| [c.x, c.y, c.z].map(|v| (v * all + 0.5) as i16);
    let far = smoothstep(20.0, 60.0, v);
    let water_here = y <= beach.high + 3.0;
    let told = Sea {
        wide: Even::new(u * 0.35, on * 0.35),
        narrow: Even::new(u * 1.4, on * 1.4),
        wave: Place { along: Even::new((out / APART + t * 0.105 - first) * 16384.0, 0.12 * on / APART * 16384.0), bend: (32768.0 / APART) as i32, wave: 0 },
        out: Place { along: Even::new(out * 512.0, 0.12 * on * 512.0), bend: 1024, wave: 0 },
        breaks: place(0.5, 0.0, 3.0, 0.0),
        water: [place(2.0, 0.0, 0.0, 0.0), place(0.0, 6.0, 0.0, -t * 0.4)],
        lace,
        fine: [place(9.0, 0.0, 0.0, 0.0), place(0.0, 13.0, 0.0, t * 0.9)],
        sparks: if down < 250.0 { [place(11.0, 0.0, 0.0, 0.0), place(0.0, 15.0, 0.0, 0.0)] } else { [still(row.x / 5.5, row.step / 5.5), still(y / 5.5, 0.0)] },
        grain: Even::place(f64::from(row.x * 0.45), f64::from(row.step * 0.45)),
        grain_down: (y * 0.45 * 256.0) as i32,
        first: first as i64 as i32 & 255,
        down: (y * 64.0) as i32,
        more: i32::from(part(0.5 * stage.mv[3])),
        time: stage.time,
        water_here: water_here.into(),
        breaks_here: (water_here && near < 17.0).into(),
        far: (water_here && far > 0.0).into(),
        beach_here: (y > beach.low - 112.0).into(),
        base: light((c[1] * 0.75).mix(c[0], smoothstep(0.0, 60.0, down)), 16384.0),
        other: light(c[1], 0.3 * far * 16384.0 * 32768.0 / ALL_NOISE),
        blue: light(c[2], 32767.0),
        light: light(c[3], 32767.0),
        sand: light(c[4], 32767.0),
    };
    sea(stage, &told, tables(), &f.bends, &beach.run, &beach.froth, row.rgba);
}
