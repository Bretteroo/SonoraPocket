// SPDX-License-Identifier: AGPL-3.0-only

//! Shore: a beach from above, and one wave after another running up it.
//!
//! The beach lies askew, and everything on it goes by two things: how far
//! down it a point is, and how far along. Where the wave's edge is, the sea's
//! own, and those of the sand they have wet, goes by the second alone, so a
//! table has it, made once a frame. A row is then dry sand up to some point
//! and open sea from another on, with the surf between them, and only there
//! has the foam to be worked out.

use std::sync::LazyLock;

use crate::eights::shore::{BEFORE_SEA, BEFORE_WAVE, Edges, Line, PARTS, PAST, PAST_SEA, PAST_WAVE, PLACES_ALONG, Shore};
use crate::eights::{ALL_NOISE, Even, Rows, fbm as fbm_along, noise as noise_along, part14, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::paint::{Bands, Strip};
use crate::stage::{H, W};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far across the beach falls as it goes down, and where about the sea
/// begins.
const ASKEW: f32 = 0.42;
const SEA: f32 = 1.02;
/// How far apart the sun's glints may be, and how large they are.
const GLINT: f32 = 7.0;
const GLINT_SIZE: f32 = 0.32 * GLINT;

/// What there is of the wave and of the sea by how far past their edges.
static EDGES: LazyLock<Edges> = LazyLock::new(|| {
    let part = |v: f32| (v * 32767.0 + 0.5) as i16;
    let water = |deep: f32| smoothstep(0.0, 0.035, deep) * (0.55 + 0.45 * smoothstep(0.0, 0.12, deep));
    Edges {
        wave: (0..PAST_WAVE).map(|n| {
            let a = (n as f32 + 0.25) / PAST - BEFORE_WAVE;
            // (The foam behind it is gone by where this ends.)
            let trail = max((-14.0 * max(a, 0.0)).exp() - 0.0037, 0.0) * smoothstep(0.0, 0.02, a);
            [smoothstep(0.018, 0.0, (a - 0.006).abs()), trail, water(a), clamp(20.0 * a, 0.0, 1.0)].map(part)
        }).collect(),
        sea: (0..PAST_SEA).map(|n| {
            let deep = (n as f32 + 0.25) / PAST - BEFORE_SEA;
            [smoothstep(0.011, 0.0, (deep - 0.004).abs()), water(deep)].map(part)
        }).collect(),
    }
});

/// How far up the beach a wave reaches.
fn reach(s: &Stage, k: f32) -> f32 {
    0.16 + 0.1 * hash1(k + s.seed)
}

/// How far short of that each part of it stops: some waves are long and
/// even, some broken into tongues, and some run further at one end.
fn bend(s: &Stage, along: f32, k: f32) -> f32 {
    let h = hash22(v2(k, 7.0 + s.seed));
    let tilt = 0.14 * (hash1(k * 3.1 + s.seed) - 0.5) * (along - s.own(1.0).x - 0.45);
    let swell = (0.06 + 0.14 * h.y) * (fbm3(v2(along * (1.8 + 4.5 * h.x) + k * 1.7, 2.0 + k)) - 0.5);
    swell + tilt + (0.006 + 0.012 * h.x) * noise(v2(along * (18.0 + 14.0 * h.y), k))
}

struct Frame {
    told: Shore,
    along: Vec<[i16; 4]>,
    /// From where along the beach the table is, and how many of its places
    /// there are to one.
    from: f32,
    over: f32,
    glints: Vec<(V2, f32)>,
    bands: Bands,
}

/// How far down the beach a place is, past where the sea begins, and how far
/// along.
fn place(s: &Stage, p: V2) -> V2 {
    let q = p + 0.3 * s.pan;
    v2((q.x * ASKEW + q.y) / H - SEA, (q.x - q.y * ASKEW) / W)
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let own = s.own(1.0).x;
    let wave = t / 10.0 + s.own(2.0).x;
    let (k, f) = (wave.floor(), fract(wave));
    // The part of the beach there is to see, with a little to spare, so that
    // it is the same while the wheel turns a little.
    let (w, h) = (s.screen.0 as f32, s.screen.1 as f32);
    let ends = (place(s, s.to_sonora(0.0, h)).y, place(s, s.to_sonora(w, 0.0)).y);
    let from = (ends.0 * 8.0 - 0.01).floor() / 8.0;
    let over = PLACES_ALONG as f32 / ((ends.1 * 8.0 + 0.01).ceil() / 8.0 - from);
    static BENT: Once<[f32; 4], Vec<[f32; 3]>> = Once::new();
    let bent = BENT.get([k, s.seed, from, over], || {
        (0..PLACES_ALONG).map(|n| {
            let along = own + from + (n as f32 + 0.5) / over;
            [0.03 * (fbm3(v2(along * 2.5, 5.0)) - 0.5), bend(s, along, k), bend(s, along, k - 1.0)]
        }).collect()
    });
    // It comes up out of the sea, runs up the sand quickly, draws back
    // slowly, and goes back under; and then the sea is still for a while.
    let far = reach(s, k);
    let wash = far * if f < 0.25 { smoothstep(0.0, 0.25, f) } else { 1.0 - smoothstep(0.25, 0.78, f) } - 0.03 * smoothstep(0.76, 0.86, f);
    let seen = smoothstep(0.0, 0.06, f) * (1.0 - smoothstep(0.78, 0.86, f));
    let most = if f < 0.25 { far * smoothstep(0.0, 0.25, f) } else { far };
    let before = reach(s, k - 1.0);
    let along: Vec<[i16; 4]> = bent.iter().map(|&[still, bend, last]| {
        [still, if seen > 0.0 { still - wash + bend * max(wash, 0.0) / far } else { still }, still - most + bend * most / far, still - before + last].map(|v| (v * PARTS) as i16)
    }).collect();

    // The sun on the water: a glint here and there, coming and going.
    let cell = |p: V2| ((p + 0.3 * s.pan) / GLINT).floor();
    let (low, high) = (cell(s.to_sonora(0.0, 0.0)), cell(s.to_sonora(w, h)));
    let mut glints = Vec::new();
    for y in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let c = v2(x as f32, y as f32);
            if hash2(c + (t * 1.7 + hash2(c) * 9.0).floor()) < 0.993 {
                continue;
            }
            let mid = (c + 0.5) * GLINT - 0.3 * s.pan;
            let at = place(s, mid);
            let edge = along[(((at.y - from) * over) as usize).min(PLACES_ALONG - 1)];
            let light = 0.45 * smoothstep(0.05, 0.2, at.x - f32::from(edge[0].min(edge[1])) / PARTS);
            if light > 0.0 {
                glints.push((mid, light));
            }
        }
    }
    let bands = Bands::sort(s, 8.0, glints.iter().map(|(mid, _)| (mid.y - GLINT_SIZE, mid.y + GLINT_SIZE)));
    let part = |v: f32| (v * 32767.0 + 0.5) as i16;
    let told = Shore {
        sand: part14(s.c[0]),
        to_wet: part14(s.c[1] - s.c[0]),
        shallow: part14(s.c[2]),
        to_deep: part14(s.c[3] - s.c[2]),
        foam: part14(s.c[4]),
        wet: part(0.75 * (1.0 - 0.45 * smoothstep(0.25, 1.0, f)) * smoothstep(0.0, 0.06, f)),
        before: part(0.75 * 0.55 * (1.0 - smoothstep(0.0, 1.0, f))),
        seen: part(seen),
        down: Even::default(),
        along: Even::default(),
    };
    prepared(Frame { told, along, from, over, glints, bands })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    // Where the row is on the beach, and how much further each point is.
    let from = place(s, v2(row.x, row.y));
    let apart = place(s, v2(row.x + row.step, row.y)) - from;
    let at = |i: usize| (((from.y - frame.from + i as f32 * apart.y) * frame.over) as usize).min(PLACES_ALONG - 1);
    let told = Shore {
        down: Even::new(f64::from(from.x * PARTS), f64::from(ASKEW * row.step / H * PARTS)),
        along: Even::new(f64::from((from.y - frame.from) * frame.over * 8.0), f64::from(row.step / W * frame.over * 8.0)),
        ..frame.told
    };

    // How deep the sea is, besides by how far down it is: drifting patches.
    let mut broad = vec![0; whole(many / 8 + 1)];
    let q = v2(row.x, row.y) + 0.3 * s.pan;
    let mapped = |p: V2, by: V2| v2((p.x - p.y * ASKEW) / W * by.x, (p.x * ASKEW + p.y) / H * by.y);
    fbm_along(mapped(q, v2(2.0, 3.0)) + v2(2.0 * s.own(1.0).x, 0.0) + s.time * 0.01, mapped(v2(8.0 * row.step, 0.0), v2(2.0, 3.0)), 3, &mut broad);
    for (n, broad) in broad.iter_mut().enumerate() {
        *broad = ((0.13 + 0.15 / ALL_NOISE * f32::from(*broad)) * PARTS) as i16 - frame.along[at(8 * n)][0];
    }

    // Up to where it is dry sand, and from where on open sea.
    const SLACK: i32 = 40;
    let down = |i: usize| ((from.x + i as f32 * apart.x) * PARTS) as i32;
    let near = |i: usize| (frame.along[at(i)], frame.along[at(i + 8)]);
    let dry = |i: usize| {
        let (one, two) = near(i);
        (0..4).all(|k| down(i + 8) < i32::from(one[k].min(two[k])) - [57, 98, 33, 33][k] - SLACK)
    };
    let open = |i: usize| {
        let (one, two) = near(i);
        (0..2).all(|k| down(i) > i32::from(one[k].max(two[k])) + [983, 3277][k] + SLACK)
    };
    let from_ = (0..many).step_by(8).find(|i| !dry(*i)).unwrap_or(many);
    let to = (from_..many).step_by(8).rev().find(|i| !open(*i)).map_or(from_, |i| i + 8);

    let mut lace = vec![0; many];
    if from_ < to {
        let by = v2(40.0, 34.0);
        let wave = (s.time / 10.0 + s.own(2.0).x).floor();
        fbm_along(mapped(q + v2(from_ as f32 * row.step, 0.0), by) + v2(40.0 * s.own(1.0).x + 13.0 * wave, s.time * 0.04), mapped(v2(row.step, 0.0), by), 3, &mut lace[from_..to]);
        for lace in &mut lace[from_..to] {
            *lace = (smoothstep(0.45, 0.62, f32::from(*lace) / ALL_NOISE) * 32767.0) as i16;
        }
    }

    static GRAIN: Rows<[f32; 2], Vec<i16>> = Rows::new();
    let grain = GRAIN.get(s, row, [s.pan.x, s.pan.y], || {
        let (mut fine, mut coarse) = (vec![0; many], vec![0; many]);
        noise_along(q * 0.9, v2(0.9 * row.step, 0.0), &mut fine);
        noise_along(q * 0.23, v2(0.23 * row.step, 0.0), &mut coarse);
        fine.iter().zip(&coarse).map(|(fine, coarse)| 5898 + ((i32::from(*fine) + i32::from(*coarse)) * 1651 >> 15) as i16).collect()
    });

    let strip = Strip::place(row);
    let mut light: Option<Vec<i16>> = None;
    for n in frame.bands.at(row.y) {
        let (mid, much) = frame.glints[*n as usize];
        let down = row.y - mid.y;
        for i in strip.within(mid.x - GLINT_SIZE, mid.x + GLINT_SIZE) {
            let off = v2(strip.at(i) - mid.x, down).length();
            light.get_or_insert_with(|| vec![0; many])[i] = (much * smoothstep(GLINT_SIZE, 0.0, off) * 16384.0) as i16;
        }
    }
    let line = Line { grain: &grain, broad: &broad, lace: &lace, light: light.as_deref(), from: from_, to };
    crate::eights::shore::row(s, &told, &frame.along, &EDGES, &line, row.rgba);
}
