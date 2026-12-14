// SPDX-License-Identifier: AGPL-3.0-only

//! Dragon Skin (filed as snake-scales): close up on a pale snake's back,
//! the scales in their diagonal rows, each a little domed and laid over the
//! one behind it toward the tail, with a pearly sheen. A band of rainbow
//! color sweeps across them as the light moves, the way an iridescent skin
//! catches it, and each scale's own curve bends the color a little
//! differently. The snake breathes and creeps along.

use crate::motion::glsl::*;
use crate::motion::Stage;

/// x to the power 1.25, for x not below zero.
fn pow125(x: f32) -> f32 {
    x * x.sqrt().sqrt()
}

/// Every scale's outline: a diamond with its corners rounded, longer along
/// the body than across.
fn scale_shape(l: V2) -> f32 {
    let a = l.abs() / v2(0.7, 0.4);
    (pow125(a.x) + pow125(a.y)).powf(1.0 / 1.25)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let spark = V3::default();
    let t = s.time;
    // In scales: the body runs left to right, slowly sliding toward the
    // right and rising and falling as the snake breathes; across it, a slow
    // bend.
    let mut q = (p + s.pan * 0.2) / 46.0;
    q.y += 0.55 * (q.x * 0.16 + t * 0.05).sin() + 0.06 * (t * 0.4).sin();
    q.x -= t * 0.035;
    const SY: f32 = 0.5;
    let row = (q.y / SY + 0.5).floor();
    // The scale on top here: of the nine nearest, the one farthest toward
    // the head (left) that the point is within. How near the point is to
    // the edge of any scale lying over that one gives the shadow its free
    // edge casts.
    let mut at = V2::default();
    let mut l = V2::default();
    let mut shape = 9.0;
    let mut best = 1e5;
    for j in 0..3 {
        let r = row + j as f32 - 1.0;
        let shift = 0.5 * modf(r, 2.0);
        let col0 = (q.x - shift + 0.5).floor();
        for i in 0..3 {
            let c = v2(col0 + i as f32 - 1.0 + shift, r * SY);
            let d = q - c;
            let v = scale_shape(d);
            if v < 1.0 && c.x < best {
                best = c.x;
                at = c;
                l = d;
                shape = v;
            }
        }
    }
    let mut shade: f32 = 0.0;
    for j in 0..3 {
        let r = row + j as f32 - 1.0;
        let shift = 0.5 * modf(r, 2.0);
        let col0 = (q.x - shift + 0.5).floor();
        for i in 0..3 {
            let c = v2(col0 + i as f32 - 1.0 + shift, r * SY);
            if c.x < best - 0.01 {
                shade = shade.max(smoothstep(1.28, 1.0, scale_shape(q - c)));
            }
        }
    }
    let own1 = hash2(at + 3.7);
    // The scale's dome, and the snake's round body under it: lit from
    // above, falling away at the top and bottom of the screen.
    let dome = 1.0 - shape * shape;
    let n = v3(-l.x * 0.6, -l.y * 0.9 + (p.y - 225.0) / 300.0, 0.9 + 0.6 * dome).normalize();
    let light = v3(0.55 * (t * 0.07).sin(), -0.45 + 0.15 * (t * 0.05).cos(), 1.0).normalize();
    let hv = (light + v3(0.0, 0.0, 1.0)).normalize();
    let lit = n.dot(light).max(0.0);
    let face = n.dot(hv).max(0.0);
    // The color sweeping across: bands that travel the length of the body,
    // each scale bending them by the way it faces, so neighbors are never
    // quite the same.
    let sweep = (p.x * 0.85 + p.y * 0.5) / 560.0 - t * 0.085;
    let film = sweep + 1.3 * (1.0 - face) + 0.08 * own1;
    let k = fract(film) * 3.0;
    let iri = if k < 1.0 {
        s.c[3].mix(s.c[4], smoothstep(0.0, 1.0, k))
    } else if k < 2.0 {
        s.c[4].mix(s.c[5], smoothstep(1.0, 2.0, k))
    } else {
        s.c[5].mix(s.c[3], smoothstep(2.0, 3.0, k))
    };
    let b = 0.5 + 0.5 * (TAU * sweep * 0.7 + 1.3).sin();
    let band = b * b * b;
    let sheen = (0.18 + 0.82 * band) * (0.45 + 0.55 * smoothstep(0.4, 0.98, face));
    let mut col = s.c[0].mix(s.c[2], 0.35 * smoothstep(0.35, 1.0, l.x / 0.64 + 0.3) + 0.12 * own1);
    col *= 0.86 + 0.14 * lit;
    col = col.mix(col * iri * 1.3, 0.75 * sheen);
    // A fine grain running along each scale, and the gloss where the light
    // stands on it.
    col *= 0.985 + 0.015 * (l.y * 70.0 + 4.0 * own1).sin();
    let f2 = face * face;
    let f4 = f2 * f2;
    let f8 = f4 * f4;
    let f24 = f8 * f8 * f8;
    col += s3(0.28) * f24 * (0.4 + 0.6 * band);
    // The free edge of the scale lying over this one, and the seam all
    // round.
    col = col.mix(s.c[1], 0.55 * shade * (1.0 - smoothstep(0.0, 0.5, dome)) + 0.45 * smoothstep(0.92, 1.0, shape));
    (col, spark)
}
