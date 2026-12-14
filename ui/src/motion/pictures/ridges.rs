// SPDX-License-Identifier: AGPL-3.0-only

//! Hills one behind another on a still morning, each paler than the one
//! before it, and mist lying in the valleys between and moving a little;
//! thin cloud going over high up, and now and then a few birds crossing,
//! low over the far hills.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

/// A bird far off, seen from the side: two wings from a point, their tips
/// rising and falling.
fn bird(d: V2, flap: f32, s: f32) -> f32 {
    let x = d.x.abs() / s;
    let wing = d.y + s * (0.55 * flap * x - 0.22 * x * x);
    smoothstep(0.9, 0.2, wing.abs()) * step(x, 1.0)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let y = p.y / H;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 0.7, y));
    // It crosses the right half of the sky as the song goes on, and never
    // comes left of the middle.
    let sun = v2(440.0 + 300.0 * s.page[3], 118.0 - 56.0 * (3.141_592_65 * s.page[3]).sin());
    let to_sun = p.distance(sun);
    col += s.c[5] * 0.5 * (-to_sun / 150.0).exp();
    col = col.mix(s.c[5], smoothstep(34.0, 31.0, to_sun));
    // Thin cloud high up, drawn out by the wind and going over slowly.
    let wisp = smoothstep(0.55, 0.82, fbm(v2((p.x + 0.08 * s.pan.x) / 340.0 - t * 0.006, y * 7.0) + s.own(9.0)));
    col = col.mix(s.c[4], 0.55 * wisp * (1.0 - smoothstep(0.12, 0.42, y)));
    // A few birds crossing, right to left, once every minute or so.
    let trip = fract(t / 75.0 + s.own(5.0).x);
    let lead = v2(W + 80.0 - trip * (W + 260.0) + 0.2 * s.pan.x, 150.0 + 18.0 * (t * 0.13).sin());
    let mut birds: f32 = 0.0;
    for k in 0..5 {
        let n = k as f32;
        let at = lead
            + v2(
                (n - 2.0).abs() * 15.0 + 4.0 * (t * 0.4 + n).sin(),
                ((n - 2.0).abs() * 7.0 + 3.0 * (t * 0.3 + 2.0 * n).sin()) * (if n < 2.0 { -1.0 } else { 1.0 }) * 0.6,
            );
        birds = birds.max(bird(p - at, (t * 6.5 + n * 1.9).sin(), 5.0 + 0.6 * hash1(n)));
    }
    for i in 0..5 {
        let f = i as f32;
        let near = f / 4.0;
        let x = (p.x + (0.12 + 0.88 * near) * s.pan.x) / W * (1.5 + 1.1 * near) + t * (0.0016 + 0.005 * near) + 7.0 * f + s.own(f).x;
        let h = 0.4 + 0.115 * f + 0.2 * (fbm3(v2(x * 1.4, f * 3.1)) - 0.5) * (1.3 - 0.5 * near) + 0.014 * noise(v2(x * 11.0, f));
        let hill = smoothstep(h - 0.003, h + 0.003, y);
        // Above the hill nothing of it shows, so its mist is not worked out
        // there (mixing by nothing leaves the color as it was).
        if hill > 0.0 {
            let rock = s.c[2].mix(s.c[3], near);
            // The mist drifts along each valley, curls on itself, and rises
            // and settles a little.
            let swirl = fbm3(v2(p.x / W * 2.4 + t * (0.026 + 0.012 * f), 5.0 * f + 3.0 * y - t * 0.02))
                + 0.5 * fbm3(v2(p.x / W * 5.0 - t * (0.03 + 0.01 * f), 9.0 * f + 7.0 * y));
            let rises = 0.05 * (t * (0.11 + 0.03 * f) + 2.0 * f).sin();
            let mist = smoothstep(h + 0.01, h + 0.17 + rises, y) * clamp(0.2 + 0.62 * swirl, 0.0, 1.0);
            col = col.mix(rock.mix(s.c[4], 0.8 * mist), hill);
        }
        // The birds are over the far hills, in front of the farthest two.
        if i == 1 {
            col = col.mix(s.c[3] * 0.75, 0.85 * birds);
        }
    }
    (col, spark)
}
