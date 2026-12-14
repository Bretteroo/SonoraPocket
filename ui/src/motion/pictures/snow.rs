// SPDX-License-Identifier: AGPL-3.0-only

//! The first snow of the year, with no wind to speak of: three depths of it
//! coming down, the nearest flakes large and out of focus, over woods gone
//! pale with it.

use crate::motion::glsl::*;
use crate::motion::{Stage, H};

fn flakes(s: &Stage, p: V2, size: f32, seed: f32, t: f32, fall: f32, r: f32) -> f32 {
    let g = (v2(p.x + 10.0 * (t * 0.21 + seed).sin(), p.y - t * fall) + s.pan * fall / 23.0) / size;
    let cell = g.floor();
    let h = hash22(cell + seed);
    let mut at = 0.3 + 0.4 * h;
    at.x += 0.16 * (t * (0.35 + 0.5 * h.y) + TAU * h.x).sin();
    let d = g.fract().distance(at) * size;
    let rr = r * (0.65 + 0.6 * h.y);
    smoothstep(rr, rr * 0.3, d) * step(0.3, h.x)
}

/// Snow lying along the top of a cover, deeper as its song goes on: the
/// cover of what plays on its own page, and the cover among the rooms at
/// Home. At the cover's corners it goes round with them and thins out a
/// little way down the sides, as snow lies on a sill: none of it stands out
/// past the cover with nothing under it.
fn lies(s: &Stage, p: V2, art: [f32; 4], corner: f32) -> f32 {
    let q = (p - v2(art[0], art[1])).abs() - (art[2] - corner);
    let away = q.maxs(0.0);
    let reach = away.length();
    let off = reach + q.x.max(q.y).min(0.0) - corner;
    let up = if reach > 0.001 { away.y / reach } else { 1.0 };
    let below = p.y - (art[1] - art[2]);
    let hang = 1.0 - smoothstep(0.6 * corner, corner + 5.0 + 9.0 * s.page[3], below);
    let deep = (2.5 + 7.0 * s.page[3]) * (0.6 + 0.6 * noise(v2(p.x * 0.05, s.seed))) * mix(0.38 * hang, 1.0, up.powf(1.2));
    art[3] * smoothstep(0.9, -0.9, off - deep) * smoothstep(-3.5, -2.0, off) * smoothstep(0.0, 0.6, deep) * step(p.y, art[1])
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let y = p.y / H;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 0.9, y));
    let fx = p.x + 0.2 * s.pan.x + 225.0 * s.own(1.0).x;
    let far = 0.6 + 0.07 * (fbm3(v2(fx * 0.006, 2.0)) - 0.5) + 0.016 * noise(v2(fx * 0.11, 4.0));
    col = col.mix(s.c[2], 0.75 * smoothstep(far - 0.006, far + 0.006, y));
    let nx = p.x + 0.45 * s.pan.x + 225.0 * s.own(1.0).y;
    let near = 0.78 + 0.1 * (fbm3(v2(nx * 0.0045, 9.0)) - 0.5) + 0.03 * noise(v2(nx * 0.07, 6.0));
    col = col.mix(s.c[3], 0.8 * smoothstep(near - 0.006, near + 0.006, y));
    // Drifts low down; above them it is mixed by nothing, so not worked out.
    let low = smoothstep(0.72, 1.0, y);
    if low > 0.0 {
        col = col.mix(s.c[1], 0.5 * low * fbm3(v2(p.x * 0.004 + t * 0.006, y * 4.0)));
    }
    let fell = 0.5 * flakes(s, p, 24.0, 3.0, t, 8.0, 1.5) + 0.75 * flakes(s, p, 41.0, 17.0, t, 14.0, 2.3);
    let spark = s3(0.92 * fell);
    col = col.mix(s3(1.0), 0.5 * flakes(s, p, 96.0, 31.0, t, 23.0, 6.5));
    col = col.mix(s3(1.0), 0.96 * lies(s, p, s.art, mix(10.0, 14.0, smoothstep(84.0, 150.0, s.art[2]))).max(lies(s, p, s.ring, 10.0)));
    (col, spark)
}
