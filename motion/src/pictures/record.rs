// SPDX-License-Identifier: AGPL-3.0-only

//! Long Play: a record under the light, bigger than the screen and centered
//! behind where a cover stands. Its grooves throw the light back in two fans,
//! and it turns while the music plays.
//!
//! What a groove gives back goes by how far out it is, and is looked up. The
//! light over the grooves is soft, and is worked out at places set apart. The
//! label is worked out only where it is.

use std::sync::{Arc, Mutex, PoisonError};

use crate::along::far;
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Half of the soft edge of the record.
const SOFT: f32 = 0.8;
/// How far out the label goes, of the record's own size.
const LABEL: f32 = 0.342;
/// How many places from the middle out the grooves are kept for.
const PLACES: usize = 2576;

struct Frame {
    mid: V2,
    /// How far out the record goes, and that by the size it is made for.
    edge: f32,
    unit: f32,
    /// How far it has turned.
    way: V2,
    grooves: Arc<Vec<Groove>>,
    /// What it lies on, the light over its grooves, and over its label.
    ground: Soft<V3>,
    light: Soft<f32>,
    lamp: Soft<f32>,
}

/// How much of the light a place gives back, and what it has without any.
#[derive(Clone, Copy)]
struct Groove {
    back: f32,
    own: f32,
}

/// The bands of music with the gaps between tracks, and no two grooves quite
/// alike: the same all day.
fn grooves(seed: f32) -> Arc<Vec<Groove>> {
    static KEPT: Mutex<Option<(f32, Arc<Vec<Groove>>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, grooves)) = kept.as_ref().filter(|(of, _)| *of == seed) {
        return grooves.clone();
    }
    let groove = |n: usize| {
        let far = (n as f32 + 0.5) / PLACES as f32;
        let gaps: f32 = [0.5, 0.635, 0.79, 0.9].iter().map(|gap| smoothstep(0.004, 0.0015, (far - gap).abs())).sum();
        let groove = 0.62 + 0.38 * noise(v2(far * 135.0, 3.0 + seed)) * (0.8 + 0.2 * noise(v2(far * 354.0, 9.0)));
        let music = smoothstep(0.36, 0.385, far) * smoothstep(0.985, 0.965, far);
        Groove { back: groove * music * (1.0 - 0.7 * gaps), own: 0.05 * smoothstep(0.97, 1.0, far) }
    };
    let new = Arc::new((0..PLACES).map(groove).collect::<Vec<_>>());
    if kept.replace((seed, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

pub fn prepare(s: &Stage) -> Prep {
    // By itself the record is centered behind the cover among the rooms (or
    // where that was last, or would be). Where the cover of what plays stands
    // on its own page, it is the size of the cover, and out of it to the
    // right by `look[2]`, as out of its sleeve. Going to the big player, the
    // cover among the rooms grows into the player's place before that is
    // there, and the record shrinks behind it as it grows.
    let grown = clamp((s.ring[2] - 74.0) / 76.0, 0.0, 1.0);
    let mid = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0] + s.look[2], s.art[1]), s.art[3]);
    let edge = max(mix(mix(322.0, 0.95 * s.ring[2], grown), 0.95 * s.art[2], s.art[3]), 1.0);
    let unit = edge / 322.0;
    let (sin, cos) = s.spin.sin_cos();
    let from = -0.95 + 0.2 * (s.time * 0.07).sin();
    // How much light comes back from a place, in two fans. A warp no pressing
    // is quite without turns with it, and so the light across it rocks.
    let fans = |d: V2, far: f32| {
        let round = atan2(d.y, d.x);
        let turned = round - s.spin;
        let warp = (turned * 2.0 + far * 5.0).fsin() + 0.5 * (turned + 1.3).fsin();
        let off = round - from - 0.05 * warp;
        off.fcos().abs().powi(20) + 0.45 * (off - 1.85).fcos().abs().powi(44)
    };
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let within = |reach: f32| ((mid - reach).max(low), (mid + reach).min(high));
    // The pressing's uneven sheen goes round with it. A groove is a circle
    // and looks the same turned, so without it the record would seem to stand
    // still under its turning label.
    let (one, other) = within(edge);
    let light = Soft::over(one, other, s2(max(8.0 * unit, 2.0)), |p| {
        let d = p - mid;
        let far = d.length() / edge;
        if !(0.32..1.03).contains(&far) {
            return 0.0;
        }
        let q = v2(cos * d.x + sin * d.y, cos * d.y - sin * d.x) / unit;
        fans(d, far) * (0.78 + 0.44 * noise(q * 0.011 + 5.0) * (0.7 + 0.3 * noise(q * 0.04 + 11.0)))
    });
    let (one, other) = within(LABEL * edge);
    let lamp = Soft::over(one, other, s2(max(3.0 * unit, 2.0)), |p| 0.75 + 0.25 * fans(p - mid, (p - mid).length() / edge));
    let ground = Soft::new(s, s2(24.0), |p| s.c[0].mix(s.c[1], smoothstep(60.0, 760.0, (p + s.pan * 0.4).distance(v2(90.0, 30.0)))));
    prepared(Frame { mid, edge, unit, way: v2(cos, sin), grooves: grooves(s.seed), ground, light, lamp })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (x, y, step, many) = (strip.x, strip.y, strip.step, strip.col.len());
    let Frame { mid, edge, unit, .. } = *frame;
    // The pixels of a row no further than this from a place.
    let near = |strip: &Strip, of: V2, reach: f32| {
        let half = reach * reach - (y - of.y) * (y - of.y);
        if half > 0.0 { strip.within(of.x - half.sqrt(), of.x + half.sqrt()) } else { 0..0 }
    };
    let (disc, whole) = (near(&strip, mid, edge + SOFT), near(&strip, mid, edge - SOFT));
    let mut fars = vec![0.0f32; many];

    // What it lies on, where that is seen, and its shadow there.
    let cast = mid + v2(9.0, 12.0) * unit;
    let shade = near(&strip, cast, edge + 30.0 * unit);
    let sides = if whole.is_empty() { [0..many, 0..0] } else { [0..whole.start, whole.end..many] };
    for side in sides {
        let to = &mut strip.col[side.clone()];
        frame.ground.along(y, x + side.start as f32 * step, step, to.len(), |i, col| to[i] = col);
        let shade = shade.start.max(side.start)..shade.end.min(side.end);
        if !shade.is_empty() {
            let fars = &mut fars[..shade.len()];
            far(v2(x + shade.start as f32 * step, y) - cast, v2(step, 0.0), fars);
            for (col, far) in strip.col[shade].iter_mut().zip(fars) {
                *col *= 1.0 - 0.5 * smoothstep(edge + 30.0 * unit, edge - 4.0, *far);
            }
        }
    }

    if !disc.is_empty() {
        let fars = &mut fars[..disc.len()];
        far(v2(x + disc.start as f32 * step, y) - mid, v2(step, 0.0), fars);
        let over = PLACES as f32 / edge;
        let mut lit = vec![0.0f32; disc.len()];
        frame.light.along(y, x + disc.start as f32 * step, step, disc.len(), |i, light| lit[i] = light);
        for ((col, far), light) in strip.col[disc.clone()].iter_mut().zip(&*fars).zip(&lit) {
            let groove = frame.grooves[((far * over) as usize).min(PLACES - 1)];
            let vinyl = s.c[2] + s.c[3] * (light * groove.back + groove.own);
            *col = if *far > edge - SOFT { col.mix(vinyl, smoothstep(edge + SOFT, edge - SOFT, *far)) } else { vinyl };
        }

        // The label: two colors of the cover, a ring, and print that goes
        // round with it.
        let label = near(&strip, mid, LABEL * edge);
        let start = label.start;
        frame.lamp.along(y, x + start as f32 * step, step, label.len(), |i, lamp| {
            let d = v2(x + (start + i) as f32 * step, y) - mid;
            let d = v2(frame.way.x * d.x + frame.way.y * d.y, frame.way.x * d.y - frame.way.y * d.x);
            let out = fars[start + i - disc.start];
            let far = out / edge;
            let half = if far > 0.2 { smoothstep(0.02, -0.02, d.y / out) * smoothstep(0.2, 0.21, far) } else { 0.0 };
            let ring = 0.8 * smoothstep(0.006, 0.002, (far - 0.3).abs());
            let mut color = s.c[4].mix(s.c[5], half + ring - half * ring);
            let print = (far - 0.255).abs();
            color *= if print < 0.012 && fract(atan2(d.y, d.x) * (21.0 / TAU)) >= 0.5 { 0.82 + 0.18 * smoothstep(0.012, 0.006, print) } else { 0.82 };
            if far < 0.03 {
                color = color.mix(s.c[2], smoothstep(0.03, 0.024, far));
            }
            let col = &mut strip.col[start + i];
            *col = col.mix(color * lamp, smoothstep(LABEL, 0.336, far));
        });
    }
    strip.finish(s, row);
}
