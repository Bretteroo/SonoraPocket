// SPDX-License-Identifier: AGPL-3.0-only

//! Rain on Glass: a window on a wet morning, the garden beyond it out of
//! focus. Drops sit on the glass, swell and are gone; now and then one
//! grows too heavy and runs down, leaving a wet line of beads behind it.
//! Each drop is a lens, so it shows the garden small and upside down.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

/// The garden: the photograph out of focus, held still while the pane moves
/// over it, or until it has come, one made of the style's colors.
fn rain_garden(s: &Stage, p: V2, soft: f32) -> V3 {
    let q = p / 450.0;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.25, 0.95, q.y + 0.2 * (fbm3(q * 1.6 + 2.0) - 0.5)));
    let leafy = fbm3(q * 2.6 + v2(0.0, 1.7));
    col = col.mix(s.c[2], 0.85 * smoothstep(0.36, 0.62, leafy) * smoothstep(0.1, 0.6, q.y));
    col = col.mix(s.c[2] * 0.8, 0.5 * smoothstep(0.55, 0.75, fbm3(q * 6.0 + 9.0)) * smoothstep(0.3, 0.8, q.y));
    let bloom = fbm3(q * 4.5 + 4.1);
    col = col.mix(s.c[3], 0.8 * smoothstep(0.58, 0.74, bloom) * smoothstep(0.25, 0.7, q.y));
    if s.photo_on > 0.5 {
        let uv = ((p + v2(40.0, 24.0)) / v2(W + 80.0, H + 48.0)).clamp(0.002, 0.998);
        let seen = s.photo_at(uv, soft);
        col = seen.mix(s3(1.0), 0.12);
    }
    col
}

/// The drop over this point, if any: its middle, its radius, and how far it
/// covers the point.
fn rain_bead(s: &Stage, p: V2, t: f32) -> (V2, f32, f32) {
    let mut best = (V2::default(), 0.0, 0.0);
    let cell = (p / 30.0).floor();
    for j in -1..=1 {
        for i in -1..=1 {
            let c = cell + v2(i as f32, j as f32);
            let h = hash22(c + s.seed);
            if h.x < 0.25 {
                continue;
            }
            let life = fract(t / (26.0 + 30.0 * h.y) + h.x * 7.0);
            let r = (2.0 + 9.0 * h.y * h.y) * smoothstep(0.0, 0.5, life) * (1.0 - smoothstep(0.93, 1.0, life));
            let mid = (c + 0.2 + hash22(c * 1.7 + s.seed) * 0.6) * 30.0;
            let d = (p - mid).length();
            let cover = smoothstep(r, r - 1.2, d);
            if cover > best.2 {
                best = (mid, r, cover);
            }
        }
    }
    best
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let mut spark = V3::default();
    let t = s.time;
    let back = p + s.pan * 0.3;
    let mut col = rain_garden(s, back, 3.0);
    // The pane misted a little, more toward its foot.
    col = col.mix(s3(1.0), 0.04 + 0.06 * p.y / 450.0);
    let mut bead = rain_bead(s, p, t);
    // The runners: heavy drops sliding down in fits and starts, a wet trail
    // and beads behind them.
    for k in 0..6 {
        let fk = k as f32;
        let h = hash22(v2(20.0 + fk, s.seed));
        let x0 = 40.0 + 720.0 * h.x;
        let go = t / (9.0 + 8.0 * h.y) + h.y * 3.0;
        let lap = go.floor();
        let f = fract(go);
        let y = -40.0 + 560.0 * (0.55 * f + 0.45 * smoothstep(0.0, 1.0, fract(f * 3.0)) / 3.0 + 0.45 * (f * 3.0).floor() / 3.0);
        let x = x0 + 60.0 * (hash1(lap + fk * 13.0) - 0.5);
        let wob = 5.0 * (noise(v2(p.y * 0.03, fk * 9.0 + lap)) - 0.5);
        let px = x + wob;
        let r = 6.0 + 3.0 * h.y;
        let dm = p - v2(x + 5.0 * (noise(v2(y * 0.03, fk * 9.0 + lap)) - 0.5), y);
        let cover = smoothstep(r, r - 1.2, (dm * v2(1.0, 0.85)).length());
        if cover > bead.2 {
            bead = (p - dm, r, cover);
        }
        // The trail: a faint clear line above it, cut into beads that dry
        // away as it gets older.
        let above = y - p.y;
        if above > 0.0 && above < 260.0 {
            let dry = 1.0 - above / 260.0;
            col = col.mix(rain_garden(s, back + v2(0.0, -3.0), 1.5) * 1.04, 0.5 * dry * smoothstep(2.6, 0.8, (p.x - px).abs()));
            let seg = above / 14.0;
            let bm = v2(px, y - (seg.floor() + 0.5) * 14.0);
            let br = (1.2 + 2.0 * hash1(seg.floor() + fk * 31.0 + lap)) * dry;
            let bc = smoothstep(br, br - 1.0, (p - bm).length()) * step(0.35, hash1(seg.floor() * 3.3 + fk + lap));
            if bc > bead.2 {
                bead = (bm, br, bc);
            }
        }
    }
    let (mid, br, bw) = bead;
    if bw > 0.0 {
        let n = (p - mid) / br.max(0.5);
        let l = n.length();
        // A lens: the garden behind, seen small and turned over.
        let mut seen = rain_garden(s, mid + s.pan * 0.3 - n * br * 5.0, 0.0);
        seen = seen.mix(s3(1.0), 0.12);
        seen = seen.mix(s.c[5], 0.3 * smoothstep(0.55, 1.0, l) * smoothstep(-0.6, 0.4, -n.y));
        seen = seen.mix(s3(1.0), 0.35 * smoothstep(0.6, 1.0, l) * smoothstep(0.2, 0.9, n.y));
        let hi = smoothstep(0.32, 0.05, (n - v2(-0.34, -0.42)).length());
        col = col.mix(seen, bw);
        spark = s3(0.55) * hi * bw * smoothstep(1.5, 4.0, br);
    }
    (col, spark)
}
