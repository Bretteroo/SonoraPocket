// SPDX-License-Identifier: AGPL-3.0-only

//! Dragon Skin (filed as snake-scales): close up on a pale snake's back,
//! the scales in their diagonal rows, each a little domed and laid over the
//! one behind it toward the tail, with a pearly sheen. A band of rainbow
//! color sweeps across them as the light moves, the way an iridescent skin
//! catches it, and each scale's own curve bends the color a little
//! differently. The snake breathes and creeps along.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{to_sonora, Stage};

use std::sync::Arc;

/// x to the power 1.25, for x not below zero.
fn pow125(x: f32) -> f32 {
    x * x.sqrt().sqrt()
}

/// Every scale's outline: a diamond with its corners rounded, longer along
/// the body than across. This is the sum under the root; the outline's
/// own measure is this to the power 1 / 1.25, which is below 1 exactly
/// where the sum is.
fn scale_sum(l: V2) -> f32 {
    let a = l.abs() * v2(1.0 / 0.7, 1.0 / 0.4);
    pow125(a.x) + pow125(a.y)
}

fn from_sum(sum: f32) -> f32 {
    sum.fpowf(1.0 / 1.25)
}

/// The sum at which the outline's measure reaches 1.28, where a scale's
/// shadow ends: 1.28 to the power 1.25.
const SHADOW_SUM: f32 = 1.361_5;

/// The grid of points the frame is usually drawn at (half the screen's
/// pixels each way), so that what depends on only one of a point's two
/// coordinates is worked out once a column or once a row.
fn cols() -> usize {
    crate::screen().0 as usize / 2
}
fn rows() -> usize {
    crate::screen().1 as usize / 2
}

/// `smoothstep` with fixed edges, multiplying where it would divide (the
/// player's cores divide slowly).
#[inline(always)]
fn ease(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) * (1.0 / (e1 - e0))).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The column or row of the usual grid a coordinate falls on, if it is one.
fn grid_index(v: f32, first: f32, step: f32, per_step: f32, n: usize) -> Option<usize> {
    let i = ((v - first) * per_step + 0.5) as i32;
    if i >= 0 && (i as usize) < n && (v - (first + i as f32 * step)).abs() < 1e-3 {
        Some(i as usize)
    } else {
        None
    }
}

/// One column's share: how far the body bends there, and the sine and
/// cosine of its part of the color band's angle.
#[derive(Clone, Copy)]
struct Col {
    bend: f32,
    sin: f32,
    cos: f32,
}

/// What is the same at every point of a frame, and what is the same down
/// a column or along a row.
struct Skin {
    breathe: f32,
    light: V3,
    hv: V3,
    first: V2,
    step: V2,
    per_step: V2,
    cols: Vec<Col>,
    /// Each row's part of the band's angle, as sine and cosine.
    rows: Vec<(f32, f32)>,
}

impl Skin {
    fn col(&self, s: &Stage, x: f32) -> Col {
        let qx = (x + s.pan.x * 0.2) / 46.0;
        let (sin, cos) = (TAU * 0.7 * (x * 0.85 / 560.0)).fsin_cos();
        Col { bend: 0.55 * (qx * 0.16 + s.time * 0.05).fsin(), sin, cos }
    }

    fn row(&self, s: &Stage, y: f32) -> (f32, f32) {
        (TAU * 0.7 * (y * 0.5 / 560.0 - s.time * 0.085) + 1.3).fsin_cos()
    }
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The light, the snake's breath, and the parts of the bend and the color
/// band that depend on only a column or only a row of the usual grid.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let first = to_sonora(0.5 * crate::screen().0 as f32 / cols() as f32, 0.5 * crate::screen().1 as f32 / rows() as f32);
    let step = to_sonora(1.5 * crate::screen().0 as f32 / cols() as f32, 1.5 * crate::screen().1 as f32 / rows() as f32) - first;
    let light = v3(0.55 * (t * 0.07).fsin(), -0.45 + 0.15 * (t * 0.05).fcos(), 1.0).normalize();
    let mut skin = Skin { breathe: 0.06 * (t * 0.4).fsin(), light, hv: (light + v3(0.0, 0.0, 1.0)).normalize(), first, step, per_step: 1.0 / step, cols: Vec::new(), rows: Vec::new() };
    skin.cols = (0..cols()).map(|i| skin.col(s, first.x + i as f32 * step.x)).collect();
    skin.rows = (0..rows()).map(|j| skin.row(s, first.y + j as f32 * step.y)).collect();
    Arc::new(skin)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let skin = s.prepared::<Skin>();
    let spark = V3::default();
    let t = s.time;
    // Taken from the tables where the point is on the usual grid.
    let col_at = grid_index(p.x, skin.first.x, skin.step.x, skin.per_step.x, cols()).map_or_else(|| skin.col(s, p.x), |i| skin.cols[i]);
    let row_at = grid_index(p.y, skin.first.y, skin.step.y, skin.per_step.y, rows()).map_or_else(|| skin.row(s, p.y), |j| skin.rows[j]);
    // In scales: the body runs left to right, slowly sliding toward the
    // right and rising and falling as the snake breathes; across it, a slow
    // bend.
    let mut q = (p + s.pan * 0.2) * (1.0 / 46.0);
    q.y += col_at.bend + skin.breathe;
    q.x -= t * 0.035;
    const SY: f32 = 0.5;
    let row = (q.y / SY + 0.5).floor();
    // The scale on top here: of the nine nearest, the one farthest toward
    // the head (left) that the point is within. How near the point is to
    // the edge of any scale lying over that one gives the shadow its free
    // edge casts. A scale is within reach only where the point is inside
    // its box (0.7 by 0.4 from its middle for the scale, 1.28 times that
    // for its shadow), so the measure is worked out only there.
    let mut near = [(V2::default(), V2::default()); 9];
    let mut at = V2::default();
    let mut l = V2::default();
    let mut sum = f32::INFINITY;
    let mut best = 1e5;
    for j in 0..3 {
        let r = row + j as f32 - 1.0;
        let shift = 0.5 * modf(r, 2.0);
        let col0 = (q.x - shift + 0.5).floor();
        for i in 0..3 {
            let c = v2(col0 + i as f32 - 1.0 + shift, r * SY);
            let d = q - c;
            near[j * 3 + i] = (c, d);
            if d.x.abs() < 0.7 && d.y.abs() < 0.4 && c.x < best {
                let v = scale_sum(d);
                if v < 1.0 {
                    best = c.x;
                    at = c;
                    l = d;
                    sum = v;
                }
            }
        }
    }
    let shape = if sum.is_finite() { from_sum(sum) } else { 9.0 };
    let mut shade: f32 = 0.0;
    for &(c, d) in &near {
        if c.x < best - 0.01 && d.x.abs() < 0.7 * 1.28 && d.y.abs() < 0.4 * 1.28 {
            let v = scale_sum(d);
            if v <= 1.0 {
                shade = 1.0;
                break;
            }
            if v < SHADOW_SUM {
                shade = shade.max(ease(1.28, 1.0, from_sum(v)));
            }
        }
    }
    let own1 = hash2(at + 3.7);
    // The scale's dome, and the snake's round body under it: lit from
    // above, falling away at the top and bottom of the screen.
    let dome = 1.0 - shape * shape;
    let n = v3(-l.x * 0.6, -l.y * 0.9 + (p.y - 225.0) * (1.0 / 300.0), 0.9 + 0.6 * dome);
    let n = n * (1.0 / n.length());
    let lit = n.dot(skin.light).max(0.0);
    let face = n.dot(skin.hv).max(0.0);
    // The color sweeping across: bands that travel the length of the body,
    // each scale bending them by the way it faces, so neighbors are never
    // quite the same.
    let sweep = (p.x * 0.85 + p.y * 0.5) * (1.0 / 560.0) - t * 0.085;
    let film = sweep + 1.3 * (1.0 - face) + 0.08 * own1;
    let k = fract(film) * 3.0;
    let iri = if k < 1.0 {
        s.c[3].mix(s.c[4], smoothstep(0.0, 1.0, k))
    } else if k < 2.0 {
        s.c[4].mix(s.c[5], smoothstep(1.0, 2.0, k))
    } else {
        s.c[5].mix(s.c[3], smoothstep(2.0, 3.0, k))
    };
    // The band's sine, from the column's part of its angle and the row's.
    let b = 0.5 + 0.5 * (col_at.sin * row_at.1 + col_at.cos * row_at.0);
    let band = b * b * b;
    let sheen = (0.18 + 0.82 * band) * (0.45 + 0.55 * ease(0.4, 0.98, face));
    let mut col = s.c[0].mix(s.c[2], 0.35 * ease(0.35, 1.0, l.x * (1.0 / 0.64) + 0.3) + 0.12 * own1);
    col *= 0.86 + 0.14 * lit;
    col = col.mix(col * iri * 1.3, 0.75 * sheen);
    // A fine grain running along each scale, and the gloss where the light
    // stands on it.
    col *= 0.985 + 0.015 * (l.y * 70.0 + 4.0 * own1).fsin();
    let f2 = face * face;
    let f4 = f2 * f2;
    let f8 = f4 * f4;
    let f24 = f8 * f8 * f8;
    col += s3(0.28) * f24 * (0.4 + 0.6 * band);
    // The free edge of the scale lying over this one, and the seam all
    // round.
    col = col.mix(s.c[1], 0.55 * shade * (1.0 - ease(0.0, 0.5, dome)) + 0.45 * ease(0.92, 1.0, shape));
    (col, spark)
}
