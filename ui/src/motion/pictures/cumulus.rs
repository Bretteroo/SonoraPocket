// SPDX-License-Identifier: AGPL-3.0-only

//! A fine day: a little high cloud going over slowly, and under it heaped
//! clouds at three depths, the far ones small, low, and hazed with blue, the
//! near ones large and going over quickest, each with firm edges, white
//! where the sun is on it and gray-blue beneath, in front of the ones behind
//! it and throwing a little shadow on them, with blue sky between.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H};

use std::sync::Arc;

/// Whole part toward minus infinity, for the small numbers noise is read at.
#[inline(always)]
fn floor_i(x: f32) -> i32 {
    let t = x as i32;
    if t as f32 > x {
        t - 1
    } else {
        t
    }
}

/// `noise(p)` to the bit, with its whole parts taken without a call to the
/// library's floor, which this picture's many calls make costly.
#[inline(always)]
fn nz(lat: &Lattice, p: V2) -> f32 {
    let (x, y) = (floor_i(p.x), floor_i(p.y));
    let f = p - v2(x as f32, y as f32);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    // The grid repeats every LATTICE corners each way; masking the index
    // keeps it in the table.
    const M: usize = LATTICE * LATTICE - 1;
    let at = |i: i32, j: i32| lat[(((j & 255) as usize) << 8 | (i & 255) as usize) & M];
    let (a, b, c, d) = (at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1));
    mix(mix(a, b, u.x), mix(c, d, u.x), u.y)
}

/// `fbm3` at several points, with `nz`, worked out side by side.
fn fbm3_many<const N: usize>(lat: &Lattice, mut p: [V2; N]) -> [f32; N] {
    let mut v = [0.0; N];
    let mut a = 0.5;
    for _ in 0..3 {
        for k in 0..N {
            v[k] += a * nz(lat, p[k]);
            p[k] = mat2(1.6, 1.2, -1.2, 1.6, p[k]) + 11.3;
        }
        a *= 0.5;
    }
    v.map(|v| v / 0.875)
}

/// `fbm3(p)`, with `nz`.
fn fbm3q(lat: &Lattice, mut p: V2) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..3 {
        v += a * nz(lat, p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / 0.875
}

/// `fbm(p)`, or when it is sure to be below `lo` or above `hi`, a number
/// that is too: the octaves left can add no more than their weights, and
/// take nothing away, so once the sum is past either bound the rest is
/// not worked out.
fn fbm_within(lat: &Lattice, mut p: V2, lo: f32, hi: f32) -> f32 {
    const NORM: f32 = 0.96875;
    let mut v = 0.0;
    let mut a = 0.5;
    let mut left = 0.96875;
    let (below, above) = ((lo - 1e-4) * NORM, (hi + 1e-4) * NORM);
    for _ in 0..5 {
        v += a * nz(lat, p);
        left -= a;
        if v + left < below {
            return lo - 1.0;
        }
        if v > above {
            return hi + 1.0;
        }
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / NORM
}

/// Where heaped cloud is read at several points: each point bent about.
fn bent<const N: usize, const M: usize>(lat: &Lattice, b: [V2; N]) -> [V2; N] {
    let mut at = [V2::default(); M];
    for k in 0..N {
        at[2 * k] = b[k] * 1.7 + 3.0;
        at[2 * k + 1] = b[k] * 1.7 - 2.0;
    }
    let w = fbm3_many(lat, at);
    std::array::from_fn(|k| b[k] + v2(w[2 * k], w[2 * k + 1]) * 0.34)
}

/// A firm edge, heaped in small round billows along it.
fn heap_of(lat: &Lattice, b: V2) -> f32 {
    0.07 * (fbm3q(lat, b * 4.5 + 7.0) - 0.5)
}

/// The most the billows move an edge either way.
const HEAPS: f32 = 0.035;

// One depth of heaped cloud: how much of it there is at a point (0 to 1),
// and how its edge is heaped there, if that had to be worked out: where
// the cloud is plainly there or plainly not, whatever the billows do, it
// is not.
fn body_of(lat: &Lattice, b: V2, bw: V2, thin: f32) -> (f32, Option<f32>) {
    let (e0, e1) = (0.575 + thin, 0.625 + thin);
    let v = fbm_within(lat, bw, e0 - HEAPS, e1 + HEAPS);
    if v < e0 - HEAPS {
        return (0.0, None);
    }
    if v > e1 + HEAPS {
        return (1.0, None);
    }
    let heap = heap_of(lat, b);
    (smoothstep(e0, e1, v + heap), Some(heap))
}

// How far into its shaded side a point of cloud is.
fn shaded(lat: &Lattice, bw: V2, heap: f32, thin: f32, body: f32) -> f32 {
    // Toward the sun the cloud thins: where it does, this side of it is lit.
    let (e0, e1) = (0.575 + thin, 0.7 + thin);
    // Less than 0.24 of the way up its edge it is under 0.15, which the
    // smoothstep after takes to nothing, so its noise is not finished there.
    let low = e0 + 0.24 * (e1 - e0);
    let sunward = smoothstep(e0, e1, fbm_within(lat, bw + v2(-0.1, -0.14), low - heap, e1 - heap) + heap);
    smoothstep(0.15, 1.0, sunward) * smoothstep(0.0, 0.5, body)
}

/// One depth of cloud at one point.
#[derive(Clone, Copy, Default)]
struct Depth {
    b: V2,
    bw: V2,
    /// Where its shadow is read from, bent about.
    sb: V2,
    sbw: V2,
    heap: Option<f32>,
    thin: f32,
    cloud: f32,
    band: f32,
    body: f32,
}

/// What one depth of cloud is the same at every point of a frame.
#[derive(Clone, Copy)]
struct Layer {
    /// How far the page has slid it, in the picture's units.
    slid: V2,
    /// Its scale across and down, and where it has drifted to.
    scale: V2,
    off: V2,
    size: f32,
}

struct Frame {
    layers: [Layer; 3],
    /// Where the high cloud has got to, and how far it has slid.
    high: V2,
    high_slid: V2,
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Each depth's drift and the day's own offsets, the same at every point,
/// worked out once a frame.
pub fn prepare(s: &Stage) -> Prep {
    // The noise table is made before the first frame's points need it.
    lattice();
    let t = s.time;
    let layers = std::array::from_fn(|i| {
        let f = i as f32;
        let near = f / 2.0;
        // Far clouds are smaller and lie lower in the sky, toward where it pales.
        let size = mix(2.1, 0.5, near);
        // Each depth goes at a pace of its own, and on a slightly different heading: the far ones
        // hardly moving, the near ones going over several times as quickly.
        let drift = if i == 0 { v2(0.0055, 0.0004) } else if i == 1 { v2(0.015, -0.0012) } else { v2(0.034, 0.0008) };
        Layer {
            slid: s.pan * mix(0.25, 0.75, near) / 225.0,
            scale: v2(1.0, 2.1 - 0.2 * near) * size,
            off: drift * (t * size) + s.own(2.0 + 3.0 * f) + 11.0 * f,
            size,
        }
    });
    Arc::new(Frame { layers, high: v2(t * 0.011, 0.0) + 5.0 + s.own(1.0), high_slid: s.pan * 0.2 / 225.0 })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let spark = V3::default();
    let q = p / 225.0;
    let y = p.y / H;
    let lat = lattice();
    // Each depth where the point is in it, and where the shadow it throws
    // on the point is read from, all bent about together.
    let b: [V2; 3] = std::array::from_fn(|i| {
        let l = &frame.layers[i];
        (q + l.slid) * l.scale + l.off
    });
    let sb: [V2; 3] = std::array::from_fn(|i| b[i] + v2(0.05, -0.09) * frame.layers[i].size);
    let bw = bent::<6, 12>(lat, [b[0], sb[0], b[1], sb[1], b[2], sb[2]]);
    // The depths from the nearest back, until one covers the point wholly:
    // what is behind that one does not show, and is not worked out.
    let mut depths = [Depth::default(); 3];
    let mut front = None;
    for i in (0..3).rev() {
        let near = i as f32 / 2.0;
        let band = mix(smoothstep(0.25, 0.75, y), smoothstep(-0.2, 0.5, y) * smoothstep(1.3, 0.7, y), near);
        // The far ones fewer, so the blue shows between them.
        let thin = 0.05 * (1.0 - near);
        let (cloud, heap) = body_of(lat, b[i], bw[2 * i], thin);
        let body = cloud * mix(0.5, 1.0, band);
        depths[i] = Depth { b: b[i], bw: bw[2 * i], sb: sb[i], sbw: bw[2 * i + 1], heap, thin, cloud, band, body };
        if body >= 1.0 {
            front = Some(i);
            break;
        }
    }
    let mut col = V3::default();
    if front.is_none() {
        col = s.c[0].mix(s.c[1], smoothstep(0.0, 1.0, y));
        col += s.c[5] * (0.35 * (-p.distance(v2(110.0, 20.0)) / 260.0).fexp());
        let a = (q + frame.high_slid) * v2(1.05, 2.5) + frame.high;
        col = col.mix(s.c[2], 0.3 * smoothstep(0.56, 0.86, fbm_within(lat, a, 0.56, 0.86)));
    }
    for i in front.unwrap_or(0)..3 {
        let d = depths[i];
        let near = i as f32 / 2.0;
        // The shadow this depth throws on what is behind it, where it does
        // not hide what is behind it wholly.
        if d.body < 1.0 {
            let shade = body_of(lat, d.sb, d.sbw, d.thin).0 * mix(0.5, 1.0, d.band);
            col *= 1.0 - 0.1 * shade * (1.0 - d.body);
        }
        // Where there is none of it, it changes nothing.
        if d.body > 0.0 {
            let heap = d.heap.unwrap_or_else(|| heap_of(lat, d.b));
            let mut lit = s3(1.0).mix(s.c[3], 0.85 * shaded(lat, d.bw, heap, d.thin, d.cloud));
            // Haze between the far clouds and the eye: bluer and paler the farther they are.
            lit = lit.mix(s.c[1].mix(s.c[0], 0.3), 0.45 * (1.0 - near));
            col = col.mix(lit, d.body);
        }
    }
    (col, spark)
}
