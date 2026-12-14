// SPDX-License-Identifier: AGPL-3.0-only

//! A beach seen from straight above at the edge of the sea: each wave runs
//! up the sand quickly and draws back slowly, leaving the sand darker where
//! it reached, with a lace of foam along its edge and the sun glinting in
//! the shallows.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

fn shore_reach(s: &Stage, k: f32) -> f32 {
    0.16 + 0.1 * hash1(k + s.seed)
}

// The shape of wave k's edge, how far short of its reach each part of it stops: every wave its own,
// some long and even, some broken into tongues, some running further at one end than the other.
fn shore_bend(s: &Stage, along: f32, k: f32) -> f32 {
    let h = hash22(v2(k, 7.0 + s.seed));
    let tilt = 0.14 * (hash1(k * 3.1 + s.seed) - 0.5) * (along - s.own(1.0).x - 0.45);
    let swell = (0.06 + 0.14 * h.y) * (fbm3(v2(along * (1.8 + 4.5 * h.x) + k * 1.7, 2.0 + k)) - 0.5);
    swell + tilt + (0.006 + 0.012 * h.x) * noise(v2(along * (18.0 + 14.0 * h.y), k))
}

// How far up the beach wave k has run at g through its time (0 to 1), and how much of it there
// is to see then: it comes up out of the sea, runs up the sand quickly, draws back slowly, and
// goes back under; and then for a while the sea is still before the next.
fn shore_wave(s: &Stage, along: f32, k: f32, g: f32) -> V2 {
    let reach = shore_reach(s, k);
    let wash = reach * (if g < 0.25 { smoothstep(0.0, 0.25, g) } else { 1.0 - smoothstep(0.25, 0.78, g) }) - 0.03 * smoothstep(0.76, 0.86, g);
    let shown = smoothstep(0.0, 0.06, g) * (1.0 - smoothstep(0.78, 0.86, g));
    v2(wash - shore_bend(s, along, k) * wash.max(0.0) / reach, shown)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let q = p + s.pan * 0.3;
    // How far down the beach: the sea lies to the lower right.
    let down = (q.x * 0.42 + q.y) / H;
    let along = (q.x - q.y * 0.42) / W + s.own(1.0).x;
    let wave = t / 10.0 + s.own(2.0).x;
    let k = wave.floor();
    let f = fract(wave);
    let still = 1.02 + 0.03 * (fbm3(v2(along * 2.5, 5.0)) - 0.5);
    let now = shore_wave(s, along, k, f);
    // The sand it has wet so far, and the last wave's, drying.
    let reach = shore_reach(s, k);
    let most = if f < 0.25 { reach * smoothstep(0.0, 0.25, f) } else { reach };
    let mark = still - most + shore_bend(s, along, k) * most / reach;
    let before = still - shore_reach(s, k - 1.0) + shore_bend(s, along, k - 1.0);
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
    let sea = s.c[2].mix(s.c[3], smoothstep(0.02, 0.45, deep + 0.15 + 0.15 * fbm3(v2(along * 2.0, down * 3.0) + t * 0.01)));
    col = col.mix(sea, water);
    // Foam along the wave's edge, broken into lace, and patches of it drifting behind.
    let lace = smoothstep(0.45, 0.62, fbm3(v2(along * 40.0, down * 34.0) + v2(13.0 * k, t * 0.04)));
    let mut rim = smoothstep(0.018, 0.0, (a - 0.006).abs()) * now.y * (0.55 + 0.45 * lace);
    // Where the sea itself meets the sand there is always a faint line of it, under a wave when one
    // runs over it.
    let wave_ = clamp(a * 20.0, 0.0, 1.0) * now.y;
    rim += 0.32 * smoothstep(0.011, 0.0, (deep - 0.004).abs()) * (0.6 + 0.4 * lace) * (1.0 - wave_);
    let trail = lace * (-a.max(0.0) * 14.0).exp() * smoothstep(0.0, 0.02, a) * now.y;
    col = col.mix(s.c[4], clamp(0.9 * rim + 0.55 * trail, 0.0, 1.0));
    let in_ = a.max(deep);
    // The sun on the water: a glint here and there, coming and going.
    let cell = (q / 7.0).floor();
    let glint = step(0.993, hash2(cell + (t * 1.7 + hash2(cell) * 9.0).floor()))
        * smoothstep(0.05, 0.2, in_)
        * smoothstep(0.32, 0.0, (q / 7.0).fract().distance(v2(0.5, 0.5)));
    let spark = s3(0.45 * glint);
    (col, spark)
}
