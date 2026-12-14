// SPDX-License-Identifier: AGPL-3.0-only

//! Soap bubbles going up through still air in a bright room: each a thin
//! skin, clear across its middle and colored at its edge where the light
//! goes through more of it, the colors moving as the skin thins, and a
//! window shining small on its upper side.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, H, W};

use std::sync::Arc;

/// One bubble as it is this frame.
struct Bubble {
    f: f32,
    at: V2,
    r: f32,
    // How far from its middle it reaches.
    reach: f32,
}

struct Frame {
    t: f32,
    bubbles: Vec<Bubble>,
    // The cosine and sine of the turn between one color of the sheen and the next.
    green: (f32, f32),
    blue: (f32, f32),
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where each bubble is and how large: the same at every point of a frame.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let bubbles = (0..12)
        .map(|i| {
            let f = i as f32;
            let h = hash22(v2(f, 3.0 + s.seed));
            let r = 16.0 + 44.0 * h.x * h.x;
            // Small ones rise quicker, and none comes up twice where it came up before.
            let rise = 8.0 + 14.0 * (1.0 - h.x);
            let span = H + 2.0 * r + 80.0;
            let y = H + r + 40.0 - modf(t * rise + h.y * span, span);
            let x = modf(h.y * 937.0 + f * 131.0, W - 60.0) + 30.0 + 26.0 * (t * (0.15 + 0.25 * h.x) + f * 2.3).fsin() + (0.2 + 0.4 * h.x) * s.pan.x;
            Bubble { f, at: v2(x, y), r, reach: 1.05 * r }
        })
        .collect();
    let turn = |k: f32| ((TAU * k).fcos(), (TAU * k).fsin());
    Arc::new(Frame { t, bubbles, green: turn(0.33), blue: turn(0.67) })
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let t = frame.t;
    let mut spark = V3::default();
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.0, 1.0, (p.x * 0.3 + p.y) / 560.0));
    for b in &frame.bubbles {
        let o = p - b.at;
        if o.x.abs() > b.reach || o.y.abs() > b.reach {
            continue;
        }
        let d = o / b.r;
        let l = d.length();
        if l > 1.04 {
            continue;
        }
        // The skin shows only past the middle, where its colors are worked out.
        if l > 0.45 {
            let skin = smoothstep(0.45, 1.0, l) * smoothstep(1.02, 0.985, l);
            let thick = 0.7 * l + 0.45 * noise(d * 2.2 + v2(t * 0.12, b.f)) - 0.25 * d.y;
            // The three colors' cosines from one angle's sine and cosine.
            let (sa, ca) = (TAU * 1.2 * thick).fsin_cos();
            let sheen = 0.5 + 0.5 * v3(ca, ca * frame.green.0 - sa * frame.green.1, ca * frame.blue.0 - sa * frame.blue.1);
            // pow(skin, 1.5)
            col = col.mix(sheen, 0.5 * skin * skin.sqrt());
            if l > 0.93 {
                col *= 1.0 - 0.07 * smoothstep(0.93, 1.0, l) * smoothstep(1.03, 1.0, l);
            }
        }
        spark += s3(0.7) * smoothstep(0.17, 0.1, (d - v2(-0.38, -0.44)).length()) + s3(0.25) * smoothstep(0.1, 0.05, (d - v2(0.42, 0.5)).length());
    }
    (col, spark)
}
