// SPDX-License-Identifier: AGPL-3.0-only

//! A record under the light, bigger than the screen and centered behind
//! where a cover stands: its grooves throw the light back in two fans, and
//! it turns while the music plays.

use crate::motion::glsl::*;
use crate::motion::Stage;
use crate::motion::PrepareFn;

/// What the picture works out once a frame: nothing yet.
pub const PREPARE: Option<PrepareFn> = None;

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let t = s.time;
    let spark = V3::default();
    // By itself the record is bigger than the screen, centered behind the cover among the rooms
    // (or where that cover was last, or would be, when it is not on the page).
    // Where the cover of what plays stands on its own page, it is the size of the cover and out of
    // it to the right by look[2], as out of its sleeve (motion.js, SLEEVE): it shrinks behind the
    // cover as quickly as the page changes, and comes out and goes back in at its own slower pace.
    // Going to the big player, the cover among the rooms grows into the player's place before the
    // player is there, and the record shrinks behind it as it grows.
    let grown = clamp((s.ring[2] - 74.0) / 76.0, 0.0, 1.0);
    let mid = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0], s.art[1]) + v2(s.look[2], 0.0), s.art[3]);
    let edge = mix(mix(322.0, 0.95 * s.ring[2], grown), 0.95 * s.art[2], s.art[3]);
    let unit = edge / 322.0;
    let d = p - mid;
    let r = d.length();
    let th = atan2(d.y, d.x);
    let rr = r / edge;
    let mut col = s.c[0].mix(s.c[1], smoothstep(60.0, 760.0, (p + s.pan * 0.4).distance(v2(90.0, 30.0))));
    // The record's shadow on what it lies on.
    col *= 1.0 - 0.5 * smoothstep(edge + 30.0 * unit, edge - 4.0, p.distance(mid + v2(9.0, 12.0) * unit));
    let disc = smoothstep(edge + 0.8, edge - 0.8, r);
    // What turns with it: a warp no pressing is quite without, and so the light across it rocks.
    let turned = th - s.spin;
    let warp = (turned * 2.0 + rr * 5.0).fsin() + 0.5 * (turned + 1.3).fsin();
    let from = -0.95 + 0.2 * (t * 0.07).fsin() + 0.05 * warp;
    let fan = (th - from).fcos().abs().powi(20) + 0.45 * (th - from - 1.85).fcos().abs().powi(44);
    // The bands of music with the gaps between tracks, and no two grooves quite alike.
    let gaps = smoothstep(0.004, 0.0015, (rr - 0.5).abs())
        + smoothstep(0.004, 0.0015, (rr - 0.635).abs())
        + smoothstep(0.004, 0.0015, (rr - 0.79).abs())
        + smoothstep(0.004, 0.0015, (rr - 0.9).abs());
    let groove = 0.62 + 0.38 * noise(v2(rr * 135.0, 3.0 + s.seed)) * (0.8 + 0.2 * noise(v2(rr * 354.0, 9.0)));
    let music = smoothstep(0.36, 0.385, rr) * smoothstep(0.985, 0.965, rr);
    // The pressing's uneven sheen, which goes round with it. A groove is a circle and looks the
    // same turned, so without it the record seems to stand still under its turning label.
    let (sn, cs) = s.spin.fsin_cos();
    let q = mat2(cs, -sn, sn, cs, d) / unit;
    let sheen = 0.78 + 0.44 * noise(q * 0.011 + 5.0) * (0.7 + 0.3 * noise(q * 0.04 + 11.0));
    let mut vinyl = s.c[2] + s.c[3] * (fan * groove * sheen * music * (1.0 - 0.7 * gaps));
    vinyl += s.c[3] * (0.05 * smoothstep(0.97, 1.0, rr));
    // The label: two colors of the cover, a ring, and print that goes round with it.
    let label = smoothstep(0.342, 0.336, rr);
    let mut lab = s.c[4].mix(s.c[5], smoothstep(0.02, -0.02, turned.fsin()) * smoothstep(0.2, 0.21, rr));
    lab = lab.mix(s.c[5], 0.8 * smoothstep(0.006, 0.002, (rr - 0.3).abs()));
    lab *= 0.82 + 0.18 * step(0.5, fract(turned * 3.5 / TAU * 6.0)) * smoothstep(0.012, 0.006, (rr - 0.255).abs());
    lab = lab.mix(s.c[2], smoothstep(0.03, 0.024, rr));
    col = col.mix(vinyl, disc);
    col = col.mix(lab * (0.75 + 0.25 * fan), disc * label);
    (col, spark)
}
