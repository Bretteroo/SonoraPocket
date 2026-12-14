// SPDX-License-Identifier: AGPL-3.0-only

//! Hills one behind another on a still morning, each paler than the one
//! before it, and mist lying in the valleys between and moving a little;
//! thin cloud going over high up, and now and then a few birds crossing,
//! low over the far hills.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H, W};

use std::sync::Arc;

/// A bird far off, seen from the side: two wings from a point, their tips
/// rising and falling.
fn bird(d: V2, flap: f32, s: f32) -> f32 {
    let x = d.x.abs() / s;
    let wing = d.y + s * (0.55 * flap * x - 0.22 * x * x);
    smoothstep(0.9, 0.2, wing.abs()) * step(x, 1.0)
}

/// One bird this frame: where it is, how its wings are, and its size.
#[derive(Clone, Copy)]
struct Bird {
    at: V2,
    flap: f32,
    size: f32,
}

/// The left edge of the screen the ridges' tables start at, and the step
/// between their entries: a fraction of the points the screen is drawn at,
/// so those points fall on entries.
const X0: f32 = 100.0;
const STEP: f32 = 1.25;
const STEPS: usize = 480;

/// One hill this frame.
struct Hill {
    rock: V3,
    rises: f32,
    /// Its height across the screen, from X0 at every STEP.
    top: Vec<f32>,
}

struct Frame {
    sun: V2,
    birds: [Bird; 5],
    /// The box around the birds, outside which none of them shows.
    flock: (V2, V2),
    hills: [Hill; 5],
}

/// How high a hill's top is at a point across.
fn hill_top(s: &Stage, f: f32, px: f32) -> f32 {
    let t = s.time;
    let near = f / 4.0;
    let x = (px + (0.12 + 0.88 * near) * s.pan.x) / W * (1.5 + 1.1 * near) + t * (0.0016 + 0.005 * near) + 7.0 * f + s.own(f).x;
    0.4 + 0.115 * f + 0.2 * (fbm3(v2(x * 1.4, f * 3.1)) - 0.5) * (1.3 - 0.5 * near) + 0.014 * noise(v2(x * 11.0, f))
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The sun, the birds, and each hill's color, rise, and outline across
/// the screen, the same at every point of a frame.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // It crosses the right half of the sky as the song goes on, and never
    // comes left of the middle.
    let sun = v2(440.0 + 300.0 * s.page[3], 118.0 - 56.0 * (3.141_592_65 * s.page[3]).fsin());
    // A few birds crossing, right to left, once every minute or so.
    let trip = fract(t / 75.0 + s.own(5.0).x);
    let lead = v2(W + 80.0 - trip * (W + 260.0) + 0.2 * s.pan.x, 150.0 + 18.0 * (t * 0.13).fsin());
    let birds = std::array::from_fn(|k| {
        let n = k as f32;
        let at = lead
            + v2(
                (n - 2.0).abs() * 15.0 + 4.0 * (t * 0.4 + n).fsin(),
                ((n - 2.0).abs() * 7.0 + 3.0 * (t * 0.3 + 2.0 * n).fsin()) * (if n < 2.0 { -1.0 } else { 1.0 }) * 0.6,
            );
        Bird { at, flap: (t * 6.5 + n * 1.9).fsin(), size: 5.0 + 0.6 * hash1(n) }
    });
    // A wing reaches no further than its size across, and its tip rises
    // or falls by less than its size.
    let reach = |b: &Bird| v2(b.size + 1.0, b.size + 1.0);
    let lo = birds.iter().fold(s2(f32::MAX), |m, b| m.min(b.at - reach(b)));
    let hi = birds.iter().fold(s2(f32::MIN), |m, b| m.max(b.at + reach(b)));
    let hills = std::array::from_fn(|i| {
        let f = i as f32;
        Hill {
            rock: s.c[2].mix(s.c[3], f / 4.0),
            rises: 0.05 * (t * (0.11 + 0.03 * f) + 2.0 * f).fsin(),
            top: (0..=STEPS).map(|k| hill_top(s, f, X0 + k as f32 * STEP)).collect(),
        }
    });
    Arc::new(Frame { sun, birds, flock: (lo, hi), hills })
}

/// A hill's top at a point across, from its table (exact on the points the
/// screen is drawn at, and between them very nearly so).
fn top_at(s: &Stage, hill: &Hill, f: f32, px: f32) -> f32 {
    let at = (px - X0) / STEP;
    if at >= 0.0 && at < STEPS as f32 {
        let i = at as usize;
        mix(hill.top[i], hill.top[i + 1], at - i as f32)
    } else {
        hill_top(s, f, px)
    }
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let spark = V3::default();
    let t = s.time;
    let y = p.y / H;
    let tops: [f32; 5] = std::array::from_fn(|i| top_at(s, &frame.hills[i], i as f32, p.x));
    let hills = tops.map(|h| smoothstep(h - 0.003, h + 0.003, y));
    // Behind the nearest hill that covers the point wholly, nothing shows:
    // the sky and the hills behind it are not worked out there.
    let front = (0..5).rev().find(|&i| hills[i] >= 1.0);
    let mut col = V3::default();
    if front.is_none() {
        col = s.c[0].mix(s.c[1], smoothstep(0.0, 0.7, y));
        let to_sun = p.distance(frame.sun);
        col += s.c[5] * 0.5 * (-to_sun / 150.0).fexp();
        col = col.mix(s.c[5], smoothstep(34.0, 31.0, to_sun));
        // Thin cloud high up, drawn out by the wind and going over slowly.
        // Below the top of the sky it is not drawn.
        let high = 1.0 - smoothstep(0.12, 0.42, y);
        if high > 0.0 {
            let wisp = smoothstep(0.55, 0.82, fbm(v2((p.x + 0.08 * s.pan.x) / 340.0 - t * 0.006, y * 7.0) + s.own(9.0)));
            col = col.mix(s.c[4], 0.55 * wisp * high);
        }
    }
    for i in front.unwrap_or(0)..5 {
        let f = i as f32;
        let h = tops[i];
        let hill = hills[i];
        let here = &frame.hills[i];
        // Above the hill nothing of it shows, so its mist is not worked out
        // there (mixing by nothing leaves the color as it was).
        if hill > 0.0 {
            // The mist drifts along each valley, curls on itself, and rises
            // and settles a little. Above where it starts there is none.
            let mut mist = smoothstep(h + 0.01, h + 0.17 + here.rises, y);
            if mist > 0.0 {
                let swirl = fbm3(v2(p.x / W * 2.4 + t * (0.026 + 0.012 * f), 5.0 * f + 3.0 * y - t * 0.02))
                    + 0.5 * fbm3(v2(p.x / W * 5.0 - t * (0.03 + 0.01 * f), 9.0 * f + 7.0 * y));
                mist *= clamp(0.2 + 0.62 * swirl, 0.0, 1.0);
            }
            col = col.mix(here.rock.mix(s.c[4], 0.8 * mist), hill);
        }
        // The birds are over the far hills, in front of the farthest two.
        if i == 1 {
            let (lo, hi) = frame.flock;
            if p.x > lo.x && p.x < hi.x && p.y > lo.y && p.y < hi.y {
                let mut birds: f32 = 0.0;
                for b in &frame.birds {
                    birds = birds.max(bird(p - b.at, b.flap, b.size));
                }
                col = col.mix(s.c[3] * 0.75, 0.85 * birds);
            }
        }
    }
    (col, spark)
}


