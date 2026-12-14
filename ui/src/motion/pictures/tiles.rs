// SPDX-License-Identifier: AGPL-3.0-only

//! The cover laid in glazed tiles, sixteen across: each the one color of
//! the cover behind it. A sheen goes over them now and then, and for
//! another cover each tile is turned over in its own time to the color it
//! has there.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    let cell = 50.0;
    let q = (p + s.pan * 0.3) / cell;
    let g = q.floor();
    let f = q.fract();
    let h = hash2(g + 7.0);
    let k = smoothstep(0.55 * h, 0.55 * h + 0.45, s.cover_look[1]);
    let uv = ((g + 0.5) * cell - v2(400.0, 225.0)) / 800.0 + 0.5;
    let c = (s.sleeve_mix(uv, step(0.5, k)) * s.cover_look[2]).clamp(0.0, 1.0);
    // Turning over, a tile narrows to its edge and widens again. One is
    // turned over by itself now and then, too, and comes up as it was.
    let idle = fract(t * 0.1 + hash2(g + 19.0));
    let flip = (3.14159 * k).fcos().abs() * (3.14159 * (idle / 0.08).min(1.0)).fcos().abs();
    let mut e = (f - 0.5).abs();
    e.x /= flip.max(0.03);
    let tile = smoothstep(0.47, 0.44, e.x.max(e.y));
    let mut paint = s3(1.0).mix(c, 0.62) * (0.95 + 0.07 * h);
    // Lit from the top left: each tile a little lighter on that side.
    paint *= 1.0 + 0.06 * ((0.5 - f.x) + (0.5 - f.y));
    let mut sheen = 0.5 + 0.5 * ((p.x + p.y) * 0.006 - t * 0.8).fsin();
    sheen *= sheen;
    sheen *= sheen;
    sheen *= sheen;
    paint += 0.16 * sheen;
    (s.c[1].mix(s.c[0] * paint, tile), spark)
}
