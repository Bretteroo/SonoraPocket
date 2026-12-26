// SPDX-License-Identifier: AGPL-3.0-only

//! Slipstream: a triangle drawn eighty-four times over in lines of light,
//! each a little further on and a little further turned, so that together
//! they twist like a ribbon; and a brighter stretch that runs along it.
//!
//! Along a row a triangle is as far off as the furthest past of its three
//! sides, and each of those changes evenly. So a row meets each of its lines
//! in one short stretch or two, and is painted there and nowhere else; what
//! fills it is begun at one line and ended at the other. The glow about the
//! lines is soft, and is worked out for places a few points apart.

use std::sync::OnceLock;

use crate::along::finish;
use crate::glsl::*;
use crate::paint::{Bands, Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far from a line there is any of it to be seen, and any of its glow.
const LINE: f32 = 2.8;
const GLOW: f32 = 40.0;
/// How far apart the places are at which the glow is worked out.
const APART: f32 = 5.0;

/// One of the triangles.
struct Blade {
    at: V2,
    /// How much further past each side a step across is, and a step down;
    /// and how far the sides are from the middle.
    sides: [V2; 3],
    size: f32,
    line: V3,
    hot: V3,
    ink: V3,
}

impl Blade {
    /// The stretch of a row, `down` from the middle, that is less than
    /// `past` outside the triangle.
    #[inline(always)]
    fn within(&self, down: f32, past: f32) -> Option<(f32, f32)> {
        let (mut from, mut to) = (f32::MIN, f32::MAX);
        for side in &self.sides {
            let left = past + self.size - side.y * down;
            if side.x > 1e-5 {
                to = min(to, left / side.x);
            } else if side.x < -1e-5 {
                from = max(from, left / side.x);
            } else if left < 0.0 {
                return None;
            }
        }
        (from < to).then_some((from, to))
    }

    /// How far up and down it goes, and so far outside it.
    fn high(&self, past: f32) -> (f32, f32) {
        let ends = self.sides.map(|side| self.at.y - 2.0 * (self.size + past) * side.y);
        (min(min(ends[0], ends[1]), ends[2]), max(max(ends[0], ends[1]), ends[2]))
    }
}

struct Frame {
    blades: Vec<Blade>,
    lines: Bands,
    glows: Bands,
    glow: Soft<V3>,
}

/// The light of a line so many 128ths from the middle of it, and of the glow
/// so many eighths from there.
fn lights() -> &'static (Vec<f32>, Vec<f32>) {
    static LIGHTS: OnceLock<(Vec<f32>, Vec<f32>)> = OnceLock::new();
    LIGHTS.get_or_init(|| ((0..=(LINE * 128.0) as i32 + 2).map(|n| (-(n * n) as f32 / 16384.0).exp()).collect(), (0..=(GLOW * 8.0) as i32 + 2).map(|n| 0.0018 * (-n as f32 / 56.0).exp()).collect()))
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let c = &stage.c;
    let head = fract(0.055 * t) * 1.5 - 0.25;
    let (from, to) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    let blades: Vec<Blade> = (0..84).map(|i| i as f32 / 83.0).filter_map(|f| {
        let at = v2(-70.0 + 960.0 * f, 330.0 - 190.0 * f * f + 52.0 * (3.4 * f + 0.21 * t).sin()) - 0.3 * stage.pan;
        if at.x < from.x - 130.0 || at.x > to.x + 130.0 {
            return None;
        }
        let (sin, cos) = (4.4 * f + 1.2 * (2.6 * f - 0.31 * t).sin() + 0.21 * t).sin_cos();
        // Three-sided, and narrower than it is tall.
        let sides = [v2(0.866_025_4, 0.5), v2(-0.866_025_4, 0.5), v2(0.0, -1.0)].map(|n| v2(1.6 * (n.x * cos - n.y * sin), n.x * sin + n.y * cos));
        let k = f * 4.0;
        let ink = if k < 1.0 { c[1].mix(c[2], k) } else if k < 2.0 { c[2].mix(c[3], k - 1.0) } else if k < 3.0 { c[3].mix(c[4], k - 2.0) } else { c[4].mix(c[5], k - 3.0) };
        let run = (-max(head - f, 0.0) * 9.0).exp() * smoothstep(0.02, -0.01, f - head);
        let hot = ink * ((0.035 + 0.22 * run) * (1.0 + 0.5 * stage.mv[3]));
        Some(Blade { at, sides, size: 0.62 * (50.0 + 16.0 * (5.0 * f - 0.4 * t).sin() + 34.0 * f), line: ink * (0.095 + 0.28 * run), hot, ink })
    }).collect();
    let mut glow = Soft::new(stage, s2(APART), |_| V3::ZERO);
    let light = &lights().1;
    for blade in &blades {
        let (low, high) = blade.high(GLOW);
        for n in glow.rows_within(low, high) {
            let y = glow.row_mut(n).0.y;
            let Some((from, to)) = blade.within(y - blade.at.y, GLOW) else { continue };
            let places = glow.places_within(blade.at.x + from, blade.at.x + to);
            let (first, all) = glow.row_mut(n);
            let (down, x) = (y - blade.at.y, first.x + places.start as f32 * APART - blade.at.x);
            let mut past = blade.sides.map(|side| (side.x * x + side.y * down - blade.size) * 8.0);
            let on = blade.sides.map(|side| side.x * APART * 8.0);
            for v in &mut all[places] {
                let off = max(max(past[0], past[1]), past[2]).abs();
                *v = *v + blade.ink * light[((off + 0.5) as usize).min(light.len() - 1)];
                past = [past[0] + on[0], past[1] + on[1], past[2] + on[2]];
            }
        }
    }
    let lines = Bands::sort(stage, 10.0, blades.iter().map(|blade| blade.high(LINE)));
    let glows = Bands::sort(stage, 10.0, blades.iter().map(|blade| blade.high(GLOW)));
    prepared(Frame { blades, lines, glows, glow })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let mut strip = Strip::new(row);
    // What of the row there is any light in.
    let (mut from, mut to) = (f32::MAX, f32::MIN);
    for n in frame.glows.at(strip.y) {
        let blade = &frame.blades[*n as usize];
        if let Some((low, high)) = blade.within(strip.y - blade.at.y, GLOW) {
            (from, to) = (min(from, blade.at.x + low), max(to, blade.at.x + high));
        }
    }
    let lit = if from < to { strip.within(from, to) } else { 0..0 };
    let many = lit.len();
    // What is begun and ended at each pixel, of what fills the triangles.
    let mut fills = vec![V3::ZERO; strip.col.len() + 1];
    let core = &lights().0;
    for n in frame.lines.at(strip.y) {
        let blade = &frame.blades[*n as usize];
        let down = strip.y - blade.at.y;
        let Some((low, high)) = blade.within(down, LINE) else { continue };
        let pixels = strip.within(blade.at.x + low, blade.at.x + high);
        if let Some((low, high)) = blade.within(down, 0.0) {
            let filled = strip.within(blade.at.x + low, blade.at.x + high);
            fills[filled.start] = fills[filled.start] + blade.ink * 0.004;
            fills[filled.end] = fills[filled.end] - blade.ink * 0.004;
        }
        // The line itself: both ends of the stretch, or all of it where the
        // row only grazes one.
        let inner = blade.within(down, -LINE).map_or(pixels.end..pixels.end, |(low, high)| strip.within(blade.at.x + low, blade.at.x + high));
        for pixels in [pixels.start..inner.start, inner.end..pixels.end] {
            let x = strip.at(pixels.start) - blade.at.x;
            let mut past = blade.sides.map(|side| (side.x * x + side.y * down - blade.size) * 128.0);
            let on = blade.sides.map(|side| side.x * strip.step * 128.0);
            for (col, hot) in strip.col[pixels.clone()].iter_mut().zip(&mut strip.spark[pixels]) {
                let off = max(max(past[0], past[1]), past[2]).abs();
                let much = core[((off + 0.5) as usize).min(core.len() - 1)];
                *col = *col + blade.line * much;
                *hot = *hot + blade.hot * much;
                past = [past[0] + on[0], past[1] + on[1], past[2] + on[2]];
            }
        }
    }
    let ground = stage.c[0];
    let mut fill = ground + fills[..=lit.start].iter().fold(V3::ZERO, |all, v| all + *v);
    let col = &mut strip.col[lit.clone()];
    frame.glow.along(strip.y, strip.x + lit.start as f32 * strip.step, strip.step, many, |i, glow| {
        col[i] = col[i] + fill + glow;
        fill = fill + fills[lit.start + i + 1];
    });
    // The rest is all alike.
    let mut dark = [255; 4];
    finish(stage, &[ground], &[V3::ZERO], &mut dark);
    row.rgba.chunks_exact_mut(4).for_each(|pixel| pixel.copy_from_slice(&dark));
    finish(stage, &strip.col[lit.clone()], &strip.spark[lit.clone()], &mut row.rgba[4 * lit.start..4 * lit.end]);
}
