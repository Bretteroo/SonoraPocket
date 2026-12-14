// SPDX-License-Identifier: AGPL-3.0-only

//! A beach seen from straight above at the edge of the sea: each wave runs
//! up the sand quickly and draws back slowly, leaving the sand darker where
//! it reached, with a lace of foam along its edge and the sun glinting in
//! the shallows.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

use std::sync::Arc;

use crate::motion::{Prep, PrepareFn};

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

fn shore_reach(s: &Stage, k: f32) -> f32 {
    0.16 + 0.1 * hash1(k + s.seed)
}

/// What sets the shape of one wave's edge.
struct Shape {
    k: f32,
    tilt: f32,
    o1: f32,
    h: V2,
}

impl Shape {
    fn new(s: &Stage, k: f32) -> Shape {
        Shape { k, tilt: 0.14 * (hash1(k * 3.1 + s.seed) - 0.5), o1: s.own(1.0).x, h: hash22(v2(k, 7.0 + s.seed)) }
    }

    // The shape of wave k's edge, how far short of its reach each part of it stops: every wave its own,
    // some long and even, some broken into tongues, some running further at one end than the other.
    fn bend(&self, along: f32) -> f32 {
        let (k, h) = (self.k, self.h);
        let tilt = self.tilt * (along - self.o1 - 0.45);
        let swell = (0.06 + 0.14 * h.y) * (fbm3(v2(along * (1.8 + 4.5 * h.x) + k * 1.7, 2.0 + k)) - 0.5);
        swell + tilt + (0.006 + 0.012 * h.x) * noise(v2(along * (18.0 + 14.0 * h.y), k))
    }
}

/// How many samples a unit of `along` is cut into for the tables below.
const PER: f32 = 1024.0;

struct Frame {
    t: f32,
    k: f32,
    f: f32,
    o1: f32,
    reach: f32,
    /// How far the wave has run at its middle and how much of it shows.
    wash: f32,
    shown: f32,
    most: f32,
    reach_before: f32,
    shape: Shape,
    shape_before: Shape,
    /// The edge's still line, this wave's bend and the last wave's along
    /// the beach, from `from` at `PER` samples a unit.
    from: f32,
    table: Vec<[f32; 3]>,
}

impl Frame {
    fn along_values(&self, along: f32) -> [f32; 3] {
        [1.02 + 0.03 * (fbm3(v2(along * 2.5, 5.0)) - 0.5), self.shape.bend(along), self.shape_before.bend(along)]
    }

    /// The three, between the two nearest samples.
    fn along_at(&self, along: f32) -> [f32; 3] {
        let x = (along - self.from) * PER;
        let i = x.floor();
        if i >= 0.0 && (i as usize) + 1 < self.table.len() {
            let (a, b) = (self.table[i as usize], self.table[i as usize + 1]);
            let u = x - i;
            [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u]
        } else {
            self.along_values(along)
        }
    }
}

/// What is the same at every point of a frame: the wave's place in its
/// time, and the shapes of this wave's edge and the last, sampled along the
/// part of the beach the screen can show.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let wave = t / 10.0 + s.own(2.0).x;
    let k = wave.floor();
    let f = fract(wave);
    let reach = shore_reach(s, k);
    // How far up the beach the wave has run through its time (0 to 1), and how much of it there
    // is to see then: it comes up out of the sea, runs up the sand quickly, draws back slowly, and
    // goes back under; and then for a while the sea is still before the next.
    let wash = reach * (if f < 0.25 { smoothstep(0.0, 0.25, f) } else { 1.0 - smoothstep(0.25, 0.78, f) }) - 0.03 * smoothstep(0.76, 0.86, f);
    let shown = smoothstep(0.0, 0.06, f) * (1.0 - smoothstep(0.78, 0.86, f));
    let most = if f < 0.25 { reach * smoothstep(0.0, 0.25, f) } else { reach };
    let o1 = s.own(1.0).x;
    let q0 = v2(100.0, 0.0) + s.pan * 0.3;
    let q1 = v2(700.0, 450.0) + s.pan * 0.3;
    let lo = (q0.x - q1.y * 0.42) / W + o1 - 0.01;
    let hi = (q1.x - q0.y * 0.42) / W + o1 + 0.01;
    let mut frame = Frame {
        t,
        k,
        f,
        o1,
        reach,
        wash,
        shown,
        most,
        reach_before: shore_reach(s, k - 1.0),
        shape: Shape::new(s, k),
        shape_before: Shape::new(s, k - 1.0),
        from: lo,
        table: Vec::new(),
    };
    let n = ((hi - lo) * PER).ceil() as usize + 2;
    frame.table = (0..n).map(|i| frame.along_values(lo + i as f32 / PER)).collect();
    Arc::new(frame)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let fr = s.prepared::<Frame>();
    let (t, k, f) = (fr.t, fr.k, fr.f);
    let q = p + s.pan * 0.3;
    // How far down the beach: the sea lies to the lower right.
    let down = (q.x * 0.42 + q.y) / H;
    let along = (q.x - q.y * 0.42) / W + fr.o1;
    let [still, bend, bend_before] = fr.along_at(along);
    let now = v2(fr.wash - bend * fr.wash.max(0.0) / fr.reach, fr.shown);
    // The sand it has wet so far, and the last wave's, drying.
    let mark = still - fr.most + bend * fr.most / fr.reach;
    let before = still - fr.reach_before + bend_before;
    // The sand: dry and pale up the beach, darker where the wave has been and not yet dried.
    let grain = noise(q * 0.9) * 0.5 + noise(q * 0.23) * 0.5;
    let mut col = s.c[0].mix(s.c[1], 0.18 + 0.1 * grain);
    let wet = (smoothstep(mark - 0.004, mark + 0.01, down) * (1.0 - 0.45 * smoothstep(0.25, 1.0, f)) * smoothstep(0.0, 0.06, f))
        .max(smoothstep(before - 0.004, before + 0.01, down) * 0.55 * (1.0 - smoothstep(0.0, 1.0, f)));
    col = col.mix(s.c[1], 0.75 * wet);
    // The water: the sea itself, and the sheet a wave runs up the sand, so thin at its edge the sand
    // shows through. Bluer as it deepens.
    let deep = down - still;
    let a = deep + now.x;
    let mut water = smoothstep(0.0, 0.035, deep) * (0.55 + 0.45 * smoothstep(0.0, 0.12, deep));
    water = water.max(smoothstep(0.0, 0.035, a) * (0.55 + 0.45 * smoothstep(0.0, 0.12, a)) * now.y);
    // Dry sand has no water over it to color.
    if water > 0.0 {
        // The noise adds between 0 and 0.15, so deep enough water is the deep color without it.
        let blue = if deep + 0.15 >= 0.45 { 1.0 } else { smoothstep(0.02, 0.45, deep + 0.15 + 0.15 * fbm3(v2(along * 2.0, down * 3.0) + t * 0.01)) };
        let sea = s.c[2].mix(s.c[3], blue);
        col = col.mix(sea, water);
    }
    // Foam along the wave's edge, broken into lace, and patches of it drifting behind. The lace is
    // only worked out where some foam can show: near either edge, or behind the wave where the
    // patches have not yet faded below a thousandth.
    let wave_ = clamp(a * 20.0, 0.0, 1.0) * now.y;
    let near_wave = now.y > 0.0 && (a - 0.006).abs() < 0.018;
    let near_sea = (deep - 0.004).abs() < 0.011 && wave_ < 1.0;
    let behind = now.y > 0.0 && a > 0.0 && a < 0.5;
    if near_wave || near_sea || behind {
        let lace = fbm3_step(v2(along * 40.0, down * 34.0) + v2(13.0 * k, t * 0.04), 0.45, 0.62);
        let mut rim = smoothstep(0.018, 0.0, (a - 0.006).abs()) * now.y * (0.55 + 0.45 * lace);
        // Where the sea itself meets the sand there is always a faint line of it, under a wave when one
        // runs over it.
        rim += 0.32 * smoothstep(0.011, 0.0, (deep - 0.004).abs()) * (0.6 + 0.4 * lace) * (1.0 - wave_);
        let trail = if behind { lace * (-a.max(0.0) * 14.0).fexp() * smoothstep(0.0, 0.02, a) * now.y } else { 0.0 };
        col = col.mix(s.c[4], clamp(0.9 * rim + 0.55 * trail, 0.0, 1.0));
    }
    let in_ = a.max(deep);
    // The sun on the water: a glint here and there, coming and going.
    let mut glint = 0.0;
    if in_ > 0.05 {
        let shine = smoothstep(0.32, 0.0, (q / 7.0).fract().distance(v2(0.5, 0.5)));
        if shine > 0.0 {
            let cell = (q / 7.0).floor();
            glint = step(0.993, hash2(cell + (t * 1.7 + hash2(cell) * 9.0).floor())) * smoothstep(0.05, 0.2, in_) * shine;
        }
    }
    let spark = s3(0.45 * glint);
    (col, spark)
}

/// `smoothstep(e0, e1, fbm3(p))`, stopping early once the sizes still to
/// come cannot carry the sum into the band between the edges: there the
/// answer is 0 or 1 whatever they add.
fn fbm3_step(mut p: V2, e0: f32, e1: f32) -> f32 {
    // What the sizes still to come add at most, after the division fbm3
    // ends with, and a little more for rounding.
    const LEFT: [f32; 3] = [1.0 + 1e-4, 0.375 / 0.875 + 1e-4, 0.125 / 0.875 + 1e-4];
    let mut v = 0.0;
    let mut a = 0.5;
    for left in LEFT {
        let low = v / 0.875;
        if low + left <= e0 {
            return 0.0;
        }
        if low - 1e-4 >= e1 {
            return 1.0;
        }
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    smoothstep(e0, e1, v / 0.875)
}
