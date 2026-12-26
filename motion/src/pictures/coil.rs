// SPDX-License-Identifier: AGPL-3.0-only

//! Coil: a toy spring in all the colors there are, stood in an arch before a
//! pale wall, with pushes running through it that crowd its rings and draw
//! them apart.
//!
//! Where its rings are is worked out once a frame. A row is then taken in
//! the arch's own terms, how far along it a place is and how far out from
//! its middle line, and at each place the rings that are there are laid from
//! the front to the back, until nothing behind them shows. The wall never
//! changes, and is kept.

use std::ops::Range;
use std::sync::Arc;

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the arch, below the screen; how far from it the spring's own
/// middle line is; how wide the spring is to each side of that; and how far
/// its rings are apart at rest.
const HUB: V2 = v2(400.0, 566.0);
const ARCH: f32 = 372.0;
const TUBE: f32 = 71.0;
const STEP: f32 = 11.5;
/// How far a ring, seen nearly edge on, bulges to each side.
const LEAN: f32 = 27.0;
/// Half the thickness of a ring, and that with its soft edge.
const WIDE: f32 = 3.7;
const EDGE: f32 = WIDE + 0.7;
/// Where the spring's shadow is on the wall, from the spring.
const CAST: V2 = v2(26.0, 34.0);

static WALL: Keeper<V3> = Keeper::new();

/// How many rings there are to each side of the one at the top of the arch,
/// and how far along the arch the last can be.
const RINGS: usize = 64;
const LONG: f32 = 720.0;
/// How many steps to a unit what goes by the way along the arch is known in,
/// and what goes by the way across the spring.
const FINE: f32 = 2.0;
const ACROSS: f32 = 2.0;
/// And how many steps there are from one side of a ring to the other.
const ROUND: usize = 128;

struct Ring {
    /// Where along the arch it stands.
    at: f32,
    hue: V3,
}

/// What goes by how far out from the middle of the spring a place is.
#[derive(Clone, Copy)]
struct Out {
    /// How far a ring bulges there, and how much narrower it is than it
    /// measures along the arch, as it slopes.
    bulge: f32,
    narrow: f32,
    /// How far along from a ring's middle its near half begins and ends.
    from: f32,
    to: f32,
    /// How much lighter it is there, and how much of a shine it can have.
    light: f32,
    shine: f32,
}

struct Frame {
    wall: Arc<Kept<V3>>,
    rings: Vec<Ring>,
    /// At steps along the arch: the last ring that stands before the next
    /// step, and the one Sonora looks about, four to each side.
    last: Vec<u8>,
    about: Vec<u8>,
    /// How dark the shadow is, ribbed as the spring is.
    ribs: Vec<f32>,
    out: Vec<Out>,
    /// Across a ring: how light it is, how much of a shine it has, and how
    /// much it darkens at its edge.
    round: Vec<V3>,
    veil: Same,
}

/// How far a ring that rests at a place stands from there, for the pushes
/// going by it.
fn pushed(s: f32, t: f32) -> f32 {
    25.0 * (s * 0.0145 - t * 1.5).fsin() + 12.0 * (s * 0.031 - t * 2.3 + 1.0).fsin()
}

fn hue(h: f32) -> V3 {
    let c = (((h + v3(0.0, 0.6667, 0.3333)).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
    s3(0.5).mix(c * c * (3.0 - 2.0 * c), 0.86)
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let rings: Vec<Ring> = (0..=2 * RINGS)
        .map(|n| {
            let k = n as f32 - RINGS as f32;
            Ring { at: k * STEP + pushed(k * STEP, t), hue: hue(k * (1.0 / 74.0) + 0.012 * t) }
        })
        .collect();
    let steps = (2.0 * LONG * FINE) as usize + 2;
    let along = |n: usize| n as f32 * (1.0 / FINE) - LONG;
    let mut next = 0;
    let last = (0..steps)
        .map(|n| {
            while next < 2 * RINGS && rings[next + 1].at <= along(n + 1) {
                next += 1;
            }
            next as u8
        })
        .collect();
    let about = (0..steps)
        .map(|n| {
            let s = along(n) + 0.5 / FINE;
            let rest = s - pushed(s - pushed(s, t), t);
            clamp(floor(rest / STEP + 0.5) + RINGS as f32, 0.0, 2.0 * RINGS as f32) as u8
        })
        .collect();
    let ribs = (0..steps).map(along).map(|s| 0.15 * (0.72 + 0.28 * ((s - pushed(s, t)) * (TAU / STEP)).fsin())).collect();
    let out = (0..=(2.0 * (TUBE + EDGE) * ACROSS) as usize + 2)
        .map(|n| {
            let out = n as f32 / ACROSS - TUBE - EDGE;
            let y = out / TUBE;
            let z = (1.0 - y * y).max(0.0).sqrt();
            let steep = LEAN * y / (max(z, 0.06) * TUBE);
            let over = (1.0 + steep * steep).sqrt();
            let bulge = LEAN * z;
            // At its top and bottom a ring turns over, and is round there.
            let end = if out.abs() > TUBE { 5.0 + EDGE } else if out.abs() > TUBE - EDGE - 1.0 { EDGE } else { -bulge };
            Out { bulge, narrow: 1.0 / over, from: min(bulge - EDGE * over, -end), to: max(bulge + EDGE * over, end), light: 0.1 * y, shine: smoothstep(-0.95, 0.1, y) * (0.5 + 0.5 * z) }
        })
        .collect();
    let round = (0..=ROUND)
        .map(|n| {
            let v = 2.0 * n as f32 / ROUND as f32 - 1.0;
            let far = (v + 0.3) / 0.28;
            v3(0.95 - 0.16 * v, (-far * far).exp(), 0.5 * smoothstep(0.55, 1.0, v.abs()))
        })
        .collect();
    prepared(Frame { wall: WALL.take(s), rings, last, about, ribs, out, round, veil: Same::default() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let wall = frame.wall.row(&strip, [0.0; 2], 1.0, |all| wall(s, &strip, all));
    strip.col.copy_from_slice(&wall);
    drop(wall);

    let hub = HUB - 0.25 * s.pan;
    let mut places = Places { far: vec![0.0; strip.col.len()], along: vec![0.0; strip.col.len()] };
    for pixels in between(&strip, hub + CAST, ARCH - TUBE - 14.0, ARCH + TUBE + 14.0) {
        shadow(frame, hub + CAST, pixels, &mut places, &mut strip);
    }
    for pixels in between(&strip, hub, ARCH - TUBE - EDGE, ARCH + TUBE + EDGE) {
        spring(frame, hub, pixels, &mut places, &mut strip);
    }

    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.5 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

fn wall(s: &Stage, strip: &Strip, all: &mut Vec<V3>) {
    all.extend((0..strip.col.len()).map(|i| {
        let p = v2(strip.at(i), strip.y);
        let deep = 0.12 + 0.7 * smoothstep(0.0, 900.0, (p - v2(220.0, -40.0)).length());
        s.c[0].mix(s.c[1], deep) * (0.99 + 0.02 * noise(p * 0.6))
    }));
}

/// The parts of a row that are between two distances from a place.
fn between(strip: &Strip, hub: V2, inner: f32, outer: f32) -> [Range<usize>; 2] {
    let down = strip.y - hub.y;
    let half = |far: f32| (far * far - down * down).max(0.0).sqrt();
    let (inner, outer) = (half(inner), half(outer));
    [strip.within(hub.x - outer, hub.x - inner), strip.within(hub.x + inner, hub.x + outer)]
}

/// Places on a row in the arch's terms: how far from its middle, and how far
/// round it from its top.
struct Places {
    far: Vec<f32>,
    along: Vec<f32>,
}

impl Places {
    /// So many of them, from a pixel on, `apart` pixels from one to the next.
    fn work_out(&mut self, strip: &Strip, hub: V2, from: usize, apart: usize, many: usize) -> (&[f32], &[f32]) {
        self.far.resize(self.far.len().max(many), 0.0);
        self.along.resize(self.along.len().max(many), 0.0);
        let (far, along) = (&mut self.far[..many], &mut self.along[..many]);
        let d = v2(strip.at(from), strip.y) - hub;
        let on = strip.step * apart as f32;
        along::far(d, v2(on, 0.0), far);
        along::round(v2(-d.y, d.x), v2(0.0, on), along);
        (far, along)
    }
}

/// The spring's shadow on the wall behind it.
fn shadow(frame: &Frame, hub: V2, pixels: Range<usize>, places: &mut Places, strip: &mut Strip) {
    const RUN: usize = 4;
    let (far, along) = places.work_out(strip, hub, pixels.start, RUN, pixels.len().div_ceil(RUN) + 1);
    for (n, cols) in strip.col[pixels].chunks_mut(RUN).enumerate() {
        // Straight, from one of the places to the next.
        let mut off = far[n] - ARCH;
        let mut at = (along[n] * ARCH + LONG) * FINE;
        let off_on = (far[n + 1] - far[n]) * (1.0 / RUN as f32);
        let on = (along[n + 1] - along[n]) * (ARCH * FINE / RUN as f32);
        for col in cols {
            let step = at as usize;
            if let Some(two) = frame.ribs.get(step..step + 2) {
                let ribs = two[0] + (two[1] - two[0]) * (at - step as f32);
                *col *= 1.0 - ribs * smoothstep(TUBE + 14.0, TUBE - 26.0, off.abs());
            }
            off += off_on;
            at += on;
        }
    }
}

/// How light the near half of a ring is, and how strong its shine; and the
/// far half, seen through it.
const NEAR: V2 = v2(0.94, 0.62);
const BACK: V2 = v2(0.7, 0.16);

/// The spring itself.
fn spring(frame: &Frame, hub: V2, pixels: Range<usize>, places: &mut Places, strip: &mut Strip) {
    let (far, along) = places.work_out(strip, hub, pixels.start, 1, pixels.len());
    let step_of = |s: f32| (((s + LONG) * FINE).max(0.0) as usize).min(frame.last.len() - 1);
    for ((col, far), along) in strip.col[pixels].iter_mut().zip(far).zip(along) {
        let (out, s) = (far - ARCH, along * ARCH);
        let at = max((out + TUBE + EDGE) * ACROSS, 0.0);
        let step = (at as usize).min(frame.out.len() - 2);
        let (here, next) = (&frame.out[step], &frame.out[step + 1]);
        let part = at - step as f32;
        let (bulge, narrow) = (mix(here.bulge, next.bulge, part), mix(here.narrow, next.narrow, part));
        let (from, to) = (min(here.from, next.from), max(here.to, next.to));
        let end = out.abs() - TUBE;

        // What is left to be seen of what is behind, and the light before it.
        let (mut left, mut light) = (1.0, V3::ZERO);
        let mut lay = |ring: &Ring, d: f32, x: f32, half: V2| {
            let off = if end > 0.0 {
                v2(max(d.abs() - 5.0, 0.0), end).length()
            } else if end > -EDGE {
                min(x.abs() * narrow, v2(d, end).length())
            } else {
                x.abs() * narrow
            };
            if off < EDGE {
                let cover = left * smoothstep(EDGE, WIDE - 0.7, off);
                let across = clamp(x * (1.0 / WIDE), -1.0, 1.0);
                let round = frame.round[((across + 1.0) * (0.5 * ROUND as f32) + 0.5) as usize];
                let shine = half.y * round.y * here.shine;
                let own = half.x * (round.x + here.light) * (1.0 - shine);
                let within = 1.0 - round.z;
                light += (ring.hue * (own * within + 0.72 * round.z) + shine * within) * cover;
                left -= cover;
            }
            left > 0.004
        };
        let about = frame.about[step_of(s)] as usize;
        let (least, most) = (about.saturating_sub(4), (about + 4).min(2 * RINGS));
        // The near halves, each over the one before it along the arch.
        let mut more = true;
        let mut k = (frame.last[step_of(s - from)] as usize).min(most);
        while more && k >= least {
            let ring = &frame.rings[k];
            let d = s - ring.at;
            if d >= to {
                break;
            }
            if d > from {
                more = lay(ring, d, d - bulge, NEAR);
            }
            if k == 0 {
                break;
            }
            k -= 1;
        }
        // The far halves, each over the one after it.
        let mut k = (frame.last[step_of(s + from)] as usize).max(least);
        while more && k <= most {
            let ring = &frame.rings[k];
            let d = s - ring.at;
            if d <= -to {
                break;
            }
            if d < -from {
                more = lay(ring, d, d + bulge, BACK);
            }
            k += 1;
        }
        *col = if more { *col * left + light } else { light };
    }
}
