// SPDX-License-Identifier: AGPL-3.0-only

//! Rain on Glass: a window on a wet morning, the garden beyond it out of
//! focus. Drops sit on the glass, swell and are gone; now and then one
//! grows too heavy and runs down, leaving a wet line of beads behind it.
//! Each drop is a lens, so it shows the garden small and upside down.
//!
//! The garden stays where it is behind the pane, so its rows are kept. What
//! is on the glass is painted over them: first the lines the runners leave,
//! and then the drops, each pixel by the one that covers it most.

use std::sync::{Arc, Mutex, PoisonError};

use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Bands, Keeper, Kept, Strip};
use crate::{H, Prep, PrepareFn, Row, Stage, W, prepared};

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);
/// A drop to a cell so wide and high, and the most one reaches out of it.
const CELL: f32 = 30.0;
const OUT: f32 = 5.0;
/// Half as wide as the wet line behind a runner is, how long that is, and how
/// far apart the beads in it are.
const LINE: f32 = 2.6;
const LONG: f32 = 260.0;
const APART: f32 = 14.0;
/// How much smaller than it is a drop shows the garden.
const SMALL: f32 = 5.0;

static GARDEN: Keeper<V3> = Keeper::new();

/// The photograph of the garden, as soft as it is seen past the drops, along
/// a wet line, and in a drop.
struct Views {
    /// Which photograph it was, and how much of Sonora's screen there is to a
    /// pixel.
    of: (usize, f32),
    past: Tex,
    line: Tex,
    drop: Tex,
}

fn views(s: &Stage) -> Option<Arc<Views>> {
    static KEPT: Mutex<Option<Arc<Views>>> = Mutex::new(None);
    if s.photo_on < 0.5 {
        return None;
    }
    let of = (s.photo.px.as_ptr() as usize, s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.as_ref().is_none_or(|views| views.of != of) {
        // Softer the more of it there is to a pixel, as a graphics card does it.
        let much = of.1 * s.photo.w as f32 / (W + 80.0);
        let soft = |more: f32, times: f32| s.photo.softened(more + (much * times).log2());
        if kept.is_none() {
            keeping(&KEPT);
        }
        *kept = Some(Arc::new(Views { of, past: soft(3.0, 1.0), line: soft(1.5, 1.0), drop: soft(0.0, SMALL) }));
    }
    kept.clone()
}

/// The garden, out of focus: the photograph, or until it has come, one made
/// of the style's colors.
fn garden(s: &Stage, view: Option<&Tex>, p: V2) -> V3 {
    if let Some(view) = view {
        let uv = ((p + v2(40.0, 24.0)) * v2(1.0 / (W + 80.0), 1.0 / (H + 48.0))).clamp(0.002, 0.998);
        return view.within(uv).mix(WHITE, 0.12);
    }
    let q = p / 450.0;
    let mut col = s.c[0].mix(s.c[1], smoothstep(0.25, 0.95, q.y + 0.2 * (fbm3(q * 1.6 + 2.0) - 0.5)));
    col = col.mix(s.c[2], 0.85 * smoothstep(0.36, 0.62, fbm3(q * 2.6 + v2(0.0, 1.7))) * smoothstep(0.1, 0.6, q.y));
    col = col.mix(s.c[2] * 0.8, 0.5 * smoothstep(0.55, 0.75, fbm3(q * 6.0 + 9.0)) * smoothstep(0.3, 0.8, q.y));
    col.mix(s.c[3], 0.8 * smoothstep(0.58, 0.74, fbm3(q * 4.5 + 4.1)) * smoothstep(0.25, 0.7, q.y))
}

/// A drop on the glass.
struct Drop {
    mid: V2,
    r: f32,
}

/// One that runs down: which it is, its way across, where it is, and how
/// large.
struct Runner {
    mark: f32,
    x: f32,
    head: V2,
    r: f32,
}

/// What a row meets of a drop: where that is, its radius, how far the row is
/// from its middle, and the square of that, taller ones being less far.
struct Bead {
    mid: V2,
    r: f32,
    down: f32,
    far: f32,
}

struct Frame {
    garden: Arc<Kept<V3>>,
    views: Option<Arc<Views>>,
    drops: Vec<Drop>,
    bands: Bands,
    runners: [Runner; 6],
}

/// How far out of its lane a runner is at a height.
fn sway(mark: f32, y: f32) -> f32 {
    5.0 * (noise(v2(y * 0.03, mark)) - 0.5)
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let cell = |p: V2| (p / CELL).floor();
    let (low, high) = (cell(s.to_sonora(0.0, 0.0) - OUT), cell(s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + OUT));
    let mut drops = Vec::new();
    for y in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let c = v2(x as f32, y as f32);
            let h = hash22(c + s.seed);
            if h.x < 0.25 {
                continue;
            }
            let life = fract(t / (26.0 + 30.0 * h.y) + h.x * 7.0);
            let r = (2.0 + 9.0 * h.y * h.y) * smoothstep(0.0, 0.5, life) * (1.0 - smoothstep(0.93, 1.0, life));
            if r > 0.0 {
                drops.push(Drop { mid: (c + 0.2 + hash22(c * 1.7 + s.seed) * 0.6) * CELL, r });
            }
        }
    }
    let bands = Bands::sort(s, 8.0, drops.iter().map(|drop| (drop.mid.y - drop.r, drop.mid.y + drop.r)));
    // The runners: heavy drops sliding down in fits and starts.
    let runners = std::array::from_fn(|k| {
        let k = k as f32;
        let h = hash22(v2(20.0 + k, s.seed));
        let go = t / (9.0 + 8.0 * h.y) + h.y * 3.0;
        let (lap, f) = (floor(go), fract(go));
        let y = -40.0 + 560.0 * (0.55 * f + 0.45 * smoothstep(0.0, 1.0, fract(f * 3.0)) / 3.0 + 0.45 * floor(f * 3.0) / 3.0);
        let x = 40.0 + 720.0 * h.x + 60.0 * (hash1(lap + k * 13.0) - 0.5);
        Runner { mark: k * 9.0 + lap, x, head: v2(x + sway(k * 9.0 + lap, y), y), r: 6.0 + 3.0 * h.y }
    });
    prepared(Frame { garden: GARDEN.take(s), views: views(s), drops, bands, runners })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let views = frame.views.as_deref();
    let mut strip = Strip::new(row);
    let (y, many) = (strip.y, strip.col.len());
    let back = 0.3 * s.pan;
    // The pane is misted a little, more toward its foot.
    let mist = 0.04 + 0.06 * y / 450.0;
    let view = views.map(|v| &v.past);
    let past = frame.garden.row(&strip, [s.pan.x, s.pan.y], 0.2, |all| {
        all.extend((0..many).map(|i| garden(s, view, v2(strip.at(i), y) + back).mix(WHITE, mist)));
    });
    strip.col.copy_from_slice(&past);
    drop(past);

    let mut beads = Vec::new();
    let mut meet = |mid: V2, r: f32, tall: f32| {
        let down = y - mid.y;
        let far = (tall * down) * (tall * down);
        if far < r * r {
            beads.push(Bead { mid, r, down, far });
        }
    };
    for n in frame.bands.at(y) {
        let drop = &frame.drops[*n as usize];
        meet(drop.mid, drop.r, 1.0);
    }
    for (k, runner) in frame.runners.iter().enumerate() {
        meet(runner.head, runner.r, 0.85);
        // The trail: a faint clear line above it, cut into beads that dry
        // away as it gets older.
        let above = runner.head.y - y;
        if above <= 0.0 || above >= LONG {
            continue;
        }
        let (x, dry) = (runner.x + sway(runner.mark, y), 1.0 - above / LONG);
        let view = views.map(|v| &v.line);
        strip.lay(strip.within(x - LINE, x + LINE), |at| {
            (garden(s, view, v2(at, y - 3.0) + back) * 1.04, 0.5 * dry * smoothstep(LINE, 0.8, (at - x).abs()))
        });
        let n = floor(above / APART);
        let (k, lap) = (k as f32, runner.mark - 9.0 * k as f32);
        if hash1(n * 3.3 + k + lap) >= 0.35 {
            meet(v2(x, runner.head.y - (n + 0.5) * APART), (1.2 + 2.0 * hash1(n + k * 31.0 + lap)) * dry, 1.0);
        }
    }

    // Which of them covers each pixel most, and how far. (A bead of a trail
    // has a softer edge for its size.)
    let mut cover = vec![(0.0, 0u32); if beads.is_empty() { 0 } else { many }];
    let within = |strip: &Strip, bead: &Bead| {
        let half = (bead.r * bead.r - bead.far).sqrt();
        strip.within(bead.mid.x - half, bead.mid.x + half)
    };
    for (n, bead) in beads.iter().enumerate() {
        let whole = max(bead.r - 1.2, 0.0);
        for i in within(&strip, bead) {
            let x = strip.at(i) - bead.mid.x;
            let far = x * x + bead.far;
            let much = if far < whole * whole { 1.0 } else { smoothstep(bead.r, bead.r - 1.2, far.sqrt()) };
            if much > cover[i].0 {
                cover[i] = (much, n as u32);
            }
        }
    }
    let view = views.map(|v| &v.drop);
    for (n, bead) in beads.iter().enumerate() {
        let over = 1.0 / max(bead.r, 0.5);
        let down = bead.down * over;
        let (under, light) = (0.3 * smoothstep(-0.6, 0.4, -down), 0.35 * smoothstep(0.2, 0.9, down));
        let glint = 0.55 * smoothstep(1.5, 4.0, bead.r);
        for i in within(&strip, bead) {
            let (much, whose) = cover[i];
            if whose != n as u32 || much == 0.0 {
                continue;
            }
            // A lens: the garden behind, seen small and turned over.
            let x = (strip.at(i) - bead.mid.x) * over;
            let mut seen = garden(s, view, bead.mid + back - v2(x, down) * (bead.r * SMALL)).mix(WHITE, 0.12);
            let far = x * x + down * down;
            if far > 0.55 * 0.55 {
                let far = far.sqrt();
                seen = seen.mix(s.c[5], under * smoothstep(0.55, 1.0, far)).mix(WHITE, light * smoothstep(0.6, 1.0, far));
            }
            strip.col[i] = strip.col[i].mix(seen, much);
            let off = v2(x + 0.34, down + 0.42);
            let off = off.dot(off);
            if off < 0.32 * 0.32 {
                strip.spark[i] = s3(glint * much * smoothstep(0.32, 0.05, off.sqrt()));
            }
        }
    }
    strip.finish(s, row);
}
