// SPDX-License-Identifier: AGPL-3.0-only

//! A fine day: a little high cloud going over slowly, and under it heaped
//! clouds at three depths, the far ones small, low, and hazed with blue, the
//! near ones large and going over quickest, each with firm edges, white
//! where the sun is on it and gray-blue beneath, in front of the ones behind
//! it and throwing a little shadow on them, with blue sky between.
//!
//! In its own places a depth of cloud stands still: the time, the page, and
//! the wheel only move the screen over it. So each is worked out on a grid as
//! it comes into sight, and kept (../drift.rs): how far up its edge the cloud
//! is, and how far into its shaded side a place is. A point has both from the
//! four places about it, and how much cloud there is from the first of them,
//! so an edge is as firm as it was. Its shadow is the same cloud, read a
//! little higher up and to the right.

use std::sync::{Arc, Mutex, PoisonError};

use crate::drift::{Drift, Lies, Over, Places, ROUND, high_cloud, reach, sixteens};
use crate::eights::cumulus::{self as rows, Above, Depth, EDGE, Heaps};
use crate::eights::{Held, part14};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// A depth of cloud: how large its places are across and down (so many to 225
/// of Sonora's screen), where it goes and from where on, how much of the page's
/// slide it goes with, and how far apart the rows of its grid are at the most.
struct Layer {
    size: [f64; 2],
    drift: [f64; 2],
    slides: f32,
    apart: f32,
}

const fn layer(size: f64, tall: f64, drift: [f64; 2], slides: f32, apart: f32) -> Layer {
    Layer { size: [size, size * tall], drift: [size * drift[0], size * drift[1]], slides, apart }
}

/// The far ones are smaller, and hardly move.
const LAYERS: [Layer; 3] = [
    layer(2.1, 2.1, [0.0055, 0.0004], 0.25, 1.25),
    layer(1.3, 2.0, [0.015, -0.0012], 0.5, 1.25),
    layer(0.5, 1.9, [0.034, 0.0008], 0.75, 2.5),
];
const HIGH: Layer = Layer { size: [1.05, 2.5], drift: [0.011, 0.0], slides: 0.2, apart: 2.5 };
/// How much thinner the far ones are, so the blue shows between them.
const THIN: [f64; 3] = [0.05, 0.025, 0.0];
/// Where a depth's shadow is read, for its size, and how much light it takes;
/// and the most there is of the high cloud.
const SHADOW: [f64; 2] = [0.05 * 225.0, -0.09 * 225.0];
const SHADE: f32 = 0.1;
const MOST: f32 = 0.3;
/// How much of its noise the high cloud begins at, and how much further on it
/// has all there is of it.
const THINS: [f32; 2] = [0.56, 0.3];
/// The sun, and how far its glow reaches.
const SUN: V2 = v2(110.0, 20.0);

struct Frame {
    depths: [Depth; 3],
    above: Above,
    glow: Arc<Vec<[i16; 2]>>,
    held: Arc<Held>,
    top: f32,
}

/// The clouds worked out so far, on grids whose places are so far apart: a first
/// frame of half the size has the same ones as those after it.
struct Kept {
    apart: [[f64; 2]; 4],
    clouds: [Arc<Drift<[u8; 2]>>; 3],
    high: Arc<Drift<u8>>,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// How much there is of the sun's glow at every eighth point of each row, and
/// how much more at the next.
static GLOW: Once<(u32, u32), Vec<[i16; 2]>> = Once::new();

/// How many points wide a place of a grid is: two, but where the screen's own
/// points are far apart.
fn wide(step: f32) -> usize {
    if step < 1.8 { 2 } else { 1 }
}

/// How far apart the places of a layer's grid are, across and down.
fn apart(layer: &Layer, step: f32) -> [f64; 2] {
    let down = if step < layer.apart { step * (layer.apart / step).round() } else { layer.apart };
    [step * wide(step) as f32, down].map(f64::from)
}

/// What a grid of this layer's places is in noise, so many times as fine and
/// from a place on, at as many sizes as there are.
fn sizes<const N: usize>(layer: &Layer, apart: [f64; 2], times: f64, from: f64) -> [Places; N] {
    let [across, down] = [0, 1].map(|k| apart[k] * layer.size[k] / 225.0 * times);
    Places::sizes([from; 2], [across, 0.0], [0.0, down])
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let from = stage.to_sonora(0.5, 0.5);
    let step = stage.to_sonora(1.0, 0.0).x - stage.to_sonora(0.0, 0.0).x;
    let wide = wide(step);
    let (across, lines) = (sixteens(stage.screen.0 as usize), stage.screen.1 as usize);
    let apart = |layer: &Layer| apart(layer, step);
    // How such a grid lies over the screen, with the page slid so far.
    let over = |layer: &Layer, own: V2, pan: V2, aside: [f64; 2]| {
        let apart = apart(layer);
        let (from, own) = ([from.x + layer.slides * pan.x, from.y + layer.slides * pan.y], [own.x, own.y]);
        [0, 1].map(|k| {
            let on = (225.0 * (t * layer.drift[k] + f64::from(own[k])) + aside[k]) / layer.size[k];
            Over::new((f64::from(from[k]) + on) / apart[k], f64::from(step) / apart[k])
        })
    };

    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let all_apart = [&LAYERS[0], &LAYERS[1], &LAYERS[2], &HIGH].map(apart);
    if kept.as_ref().is_none_or(|kept| kept.apart != all_apart) {
        let columns = reach(across, wide) + 32;
        let rows = |layer: &Layer| ((f64::from(lines as f32 * step + 140.0 * layer.slides + 24.0)) / apart(layer)[1]) as usize + 12;
        let new = Kept {
            apart: all_apart,
            clouds: LAYERS.each_ref().map(|layer| Arc::new(Drift::new(columns, rows(layer), |of: &[u8; 2]| of[0] > EDGE))),
            high: Arc::new(Drift::new(columns, rows(&HIGH), |&of| of > 0)),
        };
        if kept.replace(new).is_none() {
            keeping(&KEPT);
        }
    }
    let kept = kept.as_mut().expect("it was just made");
    // Of each layer there are all the rows that the wheel can bring into sight,
    // so that it finds them there when it turns.
    let sight = |layer: &Layer, own: V2, asides: &[[f64; 2]]| {
        let of = |over: [Over; 2]| {
            let columns = over[0].all(across);
            [columns.start..columns.start + reach(across, wide) as i64, over[1].all(lines)]
        };
        let pans = [stage.pan.y, -70.0, 70.0].map(|y| v2(stage.pan.x, y));
        let all = pans.iter().flat_map(|&pan| asides.iter().map(move |&aside| (pan, aside))).map(|(pan, aside)| of(over(layer, own, pan, aside)));
        all.reduce(|a, b| [0, 1].map(|k| a[k].start.min(b[k].start)..a[k].end.max(b[k].end))).expect("there are some")
    };
    let c = &stage.c;
    let depths = [0, 1, 2].map(|i| {
        let layer = &LAYERS[i];
        let own = stage.own(2.0 + 3.0 * i as f32) + 11.0 * i as f32;
        let asides = [[0.0; 2], SHADOW.map(|aside| aside * layer.size[0])];
        let apart = apart(layer);
        let heaps = Heaps::new([3.0, -2.0].map(|from| sizes(layer, apart, 1.7, from)), sizes(layer, apart, 4.5, 7.0), sizes(layer, apart, 1.0, 0.0), 0.575 + THIN[i]);
        Drift::reach(&mut kept.clouds[i], sight(layer, own, &asides), |columns, row, out| rows::heaps(&heaps, columns, row, out));
        let [here, shadow] = asides.map(|aside| Lies::new(&kept.clouds[i], over(layer, own, stage.pan, aside), wide, across));
        // Haze between the far clouds and the eye: bluer and paler the farther they are.
        let haze = 0.45 * (1.0 - i as f32 / 2.0);
        Depth { here, shadow, lit: part14(s3(1.0).mix(c[1].mix(c[0], 0.3), haze)), less: part14((s3(1.0) - c[3]) * (0.85 * (1.0 - haze) * ROUND)) }
    });
    let own = stage.own(1.0) + 5.0;
    let cloud = sizes(&HIGH, apart(&HIGH), 1.0, 0.0);
    Drift::reach(&mut kept.high, sight(&HIGH, own, &[[0.0; 2]]), |columns, row, out| high_cloud(&cloud, THINS, columns, row, out));
    let high = Lies::new(&kept.high, over(&HIGH, own, stage.pan, [0.0; 2]), wide, across);

    let glow = GLOW.get(stage.screen, || {
        let glow = |n: usize| {
            let p = from + v2((n % (across / 8) * 8) as f32, (n / (across / 8)) as f32) * step;
            let [here, next] = [p, p + v2(8.0 * step, 0.0)].map(|p| ((-p.distance(SUN) / 260.0).fexp() * 16384.0) as i16);
            [here, next - here]
        };
        (0..across / 8 * lines).map(glow).collect()
    });
    prepared(Frame { depths, above: Above { glow: c[5] * 0.35, high, cloud: c[2], most: MOST }, glow, held: Held::of(stage), top: from.y })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let n = max((row.y - frame.top) / row.step + 0.5, 0.0) as usize;
    let across = sixteens(row.rgba.len() / 4) / 8;
    let y = row.y / H;
    let (far, near) = (smoothstep(0.25, 0.75, y), smoothstep(-0.2, 0.5, y) * smoothstep(1.3, 0.7, y));
    let much = [0.0, 0.5, 1.0].map(|nearer| {
        let much = 0.5 + 0.5 * mix(far, near, nearer);
        [much, SHADE * much]
    });
    let plain = stage.c[0].mix(stage.c[1], smoothstep(0.0, 1.0, y));
    rows::row(stage, &frame.above, &frame.depths, n, plain, &frame.glow[n * across..][..across], much, wide(row.step), &frame.held, row);
}
