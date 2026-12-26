// SPDX-License-Identifier: AGPL-3.0-only

//! Lava: a lamp of it, lumps of wax that rise, sink, and run together.
//!
//! How much wax there is at a point is what all the lumps come to there, each
//! by how far off it is. That is worked out along the row in the vector unit,
//! and what color a point is follows from that number alone, so a table has
//! it, made once a frame.

use crate::eights::lava::{LUMPS, Lava, Lump, MOST, PARTS};
use crate::eights::{Rows, part14, whole};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Half as high as the screen is, which is what the lamp is measured by.
const HALF: f32 = 225.0;

/// One lump: its middle, how much of it there is, and how much it is
/// stretched, squared.
struct Wax {
    mid: V2,
    much: f32,
    tall: f32,
}

struct Frame {
    wax: [Wax; LUMPS],
    look: Vec<[i16; 4]>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time * 0.12;
    let wax = std::array::from_fn(|k| {
        let k = k as f32;
        let h = hash22(v2(k, 4.0 + s.seed));
        let (from, pace) = (TAU * h.x, 0.55 + 0.9 * h.y);
        let r = (0.115 + 0.1 * h.y) * (1.0 + 0.1 * (t * 2.1 + k).sin());
        let tall = 1.0 - 0.14 * (t * pace + from).cos();
        Wax { mid: v2(-1.75 + 3.5 * fract(0.618 * k + 0.21) + 0.22 * (t * 0.6 * pace + 2.0 * from).sin(), 1.05 * (t * pace + from).sin()), much: r * r, tall: tall * tall }
    });
    let look = (0..=MOST).map(|n| {
        let f = n as f32 / PARTS;
        let wax = smoothstep(0.97, 1.06, f);
        let heat = 0.42 * smoothstep(0.35, 1.0, f).powi(3) * (1.0 - wax);
        let core = wax * smoothstep(1.1, 2.6 - 1.2 * s.mv[3], f);
        let light = (s.c[2] * (heat * (1.0 - wax)) + s.c[3] * wax) * (1.0 - core) + s.c[4] * core;
        let [r, g, b] = part14(light);
        [((1.0 - heat) * (1.0 - wax) * (1.0 - core) * 32767.0) as i16, r, g, b]
    }).collect();
    prepared(Frame { wax, look })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let at = |x: f32, y: f32| (v2(x, y) - v2(400.0, 225.0) + 0.3 * s.pan) / HALF;
    let q = at(row.x, row.y);
    // What has pooled at the foot of the lamp, and what has gathered at its
    // head.
    let pooled = 0.95 * smoothstep(0.74, 1.2, q.y) + 0.55 * smoothstep(-0.8, -1.25, q.y);
    let lumps = std::array::from_fn(|k| {
        let wax = &frame.wax[k];
        let down = q.y - wax.mid.y;
        Lump { x: wax.mid.x, much: wax.much, off: down * down * wax.tall + 0.001 }
    });
    // The lamp's own light, behind the cover of what plays.
    static LIT: Rows<[f32; 4], Vec<i16>> = Rows::new();
    let lit = (s.art[3] > 0.0).then(|| {
        let art = [s.art[0], s.art[1], s.art[2], 1.0];
        LIT.get(s, row, art, || {
            (0..whole(row.rgba.len() / 4)).map(|i| {
                let off = s.edge_of(v2(row.x + i as f32 * row.step, row.y), art, 0.0);
                ((-max(off, 0.0) / 70.0).fexp() * 32767.0) as i16
            }).collect()
        })
    });
    let told = Lava { lumps, pooled, liquid: part14(s.c[0].mix(s.c[1], 0.5 + 0.5 * q.y)), lamp: part14(s.c[2] * (0.55 * s.art[3])) };
    crate::eights::lava::row(s, &told, &frame.look, lit.as_deref().map(|lit| &lit[..]), q.x, row.step / HALF, row.rgba);
}
