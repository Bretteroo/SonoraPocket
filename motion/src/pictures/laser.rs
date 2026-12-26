// SPDX-License-Identifier: AGPL-3.0-only

//! Laser: four fans of beams in the smoke over a crowd.
//!
//! The smoke only makes what is lit in it brighter or fainter, and has no
//! edges, so it is worked out at every fourth pixel of every fourth row and
//! lies evenly between. All the light of a row is summed first, and then
//! multiplied by the smoke in one go. A beam is a straight line, so how far
//! the pixels of a row are from it goes up in even steps: its glow is at each
//! pixel so many times what it was at the last, the beam itself is looked up,
//! and no pixel has to ask in what direction the lamp lies. The crowd is a
//! line of heads worked out once a frame, with some arms.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along;
use crate::glsl::*;
use crate::paint::Strip;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The beams of a fan.
const BEAMS: i32 = 11;
/// How far from its middle the glow of a beam is still to be seen, how far it
/// is until there is one over e of it left, and how far the beam itself goes.
const GLOW: f32 = 36.0;
const FADES: f32 = 7.0;
const CORE: f32 = 3.3;
/// How many numbers for a unit there are in the table of that.
const CORES: f32 = 256.0;
/// How far a lamp itself is seen.
const LAMP: f32 = 110.0;
/// How many pixels there are from one place where the smoke is worked out to
/// the next, both ways.
const EVERY: usize = 4;

/// A way from a lamp: a direction, how far to the side it goes for each unit
/// it goes down, and how far along a row a unit to the side of it is.
struct Way {
    to: V2,
    slope: f32,
    wide: f32,
}

struct Beam {
    way: Way,
    on: f32,
    /// How many times as bright its glow is from pixel to pixel, toward it.
    each: f32,
}

struct Fan {
    from: V2,
    /// The color of its lamp, that of its beams, and what of them dazzles.
    lamp: V3,
    hue: V3,
    white: V3,
    /// Its beams, and one more at both ends that is never lit: between two of
    /// them, only those two are seen.
    beams: Vec<Beam>,
    /// Where the sheet of light between them ends, and where it begins to.
    ends: [Way; 2],
    fades: [Way; 2],
}

/// Somebody's arm up in the air: where it leaves the shoulder and how far
/// down, how far down the hand is, how far to the side of the shoulder, and
/// how much wider all of it is than that of somebody farther back.
struct Arm {
    x: f32,
    low: f32,
    tip: f32,
    aside: f32,
    wide: f32,
}

struct Frame {
    fans: [Fan; 4],
    /// How thick the smoke is at every fourth pixel of every fourth row.
    smoke: Vec<OnceLock<Vec<f32>>>,
    /// How far down the crowd begins at each pixel, and at the first of any.
    crowd: Vec<f32>,
    arms: Vec<Arm>,
    top: f32,
}

/// How bright a beam is so far from its middle.
fn core() -> &'static [f32; 1024] {
    static TABLE: OnceLock<[f32; 1024]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|n| (-((n as f32 + 0.5) / CORES).powi(2) / 1.5).exp()))
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let beat = 1.0 + 0.8 * s.mv[3];
    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    // Two at the foot of the stage, two up in the rig.
    let lamps = [(v2(-30.0, 420.0), -0.52, s.c[1]), (v2(840.0, 432.0), 3.6, s.c[3]), (v2(255.0, -26.0), 1.25, s.c[2]), (v2(640.0, -26.0), 1.95, s.c[1].mix(s.c[2], 0.35))];
    let fans = std::array::from_fn(|i| {
        let ((from, aim, hue), f) = (lamps[i], i as f32);
        let slow = t * (0.16 + 0.021 * f) + 1.7 * f;
        let aim = aim + 0.34 * slow.fsin() + 0.1 * (2.3 * slow + f).fsin();
        let open = 0.07 + 0.95 * max(0.5 + 0.5 * (t * (0.21 + 0.017 * f) + 2.1 * f).fsin(), 0.0).powf(1.5);
        let way = |a: f32| {
            let to = v2((aim + a).cos(), (aim + a).sin());
            let down = if to.y.abs() < 1e-5 { 1e-5 } else { to.y };
            Way { to, slope: to.x / down, wide: 1.0 / down.abs() }
        };
        let beam = |k: i32| {
            // Every so often a beam is shut for a moment.
            let on = if (0..BEAMS).contains(&k) { smoothstep(0.12, 0.3, noise(v2(t * 0.8 + 7.0 * k as f32, 5.0 + 11.0 * f))) } else { 0.0 };
            let way = way((k as f32 * 0.1 - 0.5) * open);
            Beam { each: (way.to.y.abs() * step / FADES).exp(), way, on }
        };
        Fan {
            from: from - s.pan * 0.25,
            lamp: hue * 0.5,
            hue: hue * beat,
            white: hue.mix(s3(1.0), 0.25) * (0.3 * beat),
            beams: (-1..=BEAMS).map(beam).collect(),
            ends: [way(-0.6 * open - 0.05), way(0.6 * open + 0.05)],
            fades: [way(-0.4 * open), way(0.4 * open)],
        }
    });
    let (crowd, arms) = crowd(s);
    let top = crowd.iter().copied().chain(arms.iter().map(|arm| arm.tip - 4.0)).fold(f32::MAX, min) - 0.8;
    prepared(Frame { fans, smoke: (0..s.screen.1 as usize / EVERY + 2).map(|_| OnceLock::new()).collect(), crowd, arms, top })
}

/// The crowd: heads, and arms here and there in the air.
fn crowd(s: &Stage) -> (Vec<f32>, Vec<Arm>) {
    let t = s.time;
    let aside = 0.45 * s.pan.x;
    let (first, last) = (s.to_sonora(0.5, 0.0).x + aside, s.to_sonora(s.screen.0 as f32 - 0.5, 0.0).x + aside);
    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    let mut line = vec![460.0; s.screen.0 as usize];
    let mut arms = Vec::new();
    for f in [0.0, 1.0] {
        let size = 21.0 + 10.0 * f;
        let half = size * 0.36;
        for c in floor(first / size) as i32 - 1..=floor(last / size) as i32 + 1 {
            let h = hash22(v2(c as f32, 5.0 + 3.0 * f));
            let x = (c as f32 + 0.25 + 0.5 * h.x) * size;
            let sway = (t * 2.1 + 6.0 * h.x).fsin();
            let top = 423.0 + 13.0 * f - 13.0 * h.y - 2.2 * sway.abs();
            // (Its own place and the two beside it are all that it reaches.)
            let pixel = |c: i32| ((c as f32 * size - first) / step).ceil().max(0.0) as usize;
            for i in pixel(c - 1)..pixel(c + 2).min(line.len()) {
                let dx = (first + i as f32 * step - x) / half;
                let head = if dx.abs() < 1.0 { half * (1.0 - (1.0 - dx * dx).sqrt()) } else { f32::MAX };
                line[i] = min(line[i], top + min(head, (1.9 + 0.35 * dx * dx) * half));
            }
            if h.y > 0.8 {
                // An arm up, thinner toward the wrist, and the hand at its end.
                arms.push(Arm { x: x + half * 1.25 - aside, low: top + 14.0, tip: top - 17.0 - 9.0 * h.x, aside: 5.0 * (h.x - 0.5) + 2.6 * sway, wide: f });
            }
        }
    }
    (line, arms)
}

// --- a row -------------------------------------------------------------------

impl Frame {
    /// The smoke along one of the rows it is worked out in: slow sheets of it,
    /// and finer wisps in them.
    fn smoke(&self, s: &Stage, strip: &Strip, row: usize) -> &[f32] {
        self.smoke[row].get_or_init(|| {
            let t = s.time;
            let (every, many) = (EVERY as f32 * strip.step, strip.col.len() / EVERY + 3);
            let q = v2(strip.x, s.to_sonora(0.0, 0.5).y + row as f32 * every) + s.pan * 0.25;
            let (mut sheets, mut wisps) = (vec![0.0; many], vec![0.0; many]);
            along::soft(5, q * 0.0055 + v2(-t * 0.045, t * 0.012) + s.own(1.0), v2(every * 0.0055, 0.0), &mut sheets);
            along::soft(3, q * 0.021 + v2(-t * 0.11, t * 0.03), v2(every * 0.021, 0.0), &mut wisps);
            sheets.iter().zip(&wisps).map(|(sheet, wisp)| 0.22 + 1.25 * smoothstep(0.28, 0.75, *sheet) * (0.55 + 0.75 * wisp)).collect()
        })
    }

    /// The crowd, dark, with a little of the light on its shoulders.
    fn crowd(&self, s: &Stage, strip: &mut Strip) {
        let y = strip.y;
        let mut line = self.crowd.clone();
        for arm in &self.arms {
            if y < arm.tip - 4.0 {
                continue;
            }
            let up = clamp((arm.low - y) / (arm.low - arm.tip), 0.0, 1.0);
            let x = arm.x + arm.aside * up;
            let half = mix(2.5, 1.1, up) + 0.3 * arm.wide;
            for i in strip.within(x - half, x + half) {
                line[i] = min(line[i], arm.tip);
            }
            let (dy, hand) = ((y - arm.tip) * 0.8, 2.1 + 0.4 * arm.wide);
            if dy.abs() < hand {
                let half = (hand * hand - dy * dy).sqrt();
                for i in strip.within(x - half, x + half) {
                    line[i] = min(line[i], y - 1.0);
                }
            }
        }
        for (i, &line) in line.iter().enumerate() {
            let below = y - line;
            if below > -0.8 {
                let dark = smoothstep(-0.8, 0.8, below);
                let col = strip.col[i];
                strip.col[i] = col.mix(s.c[0] * 0.5 + col * (0.12 * smoothstep(5.0, 0.0, below)), dark);
                strip.spark[i] *= 1.0 - dark;
            }
        }
    }
}

fn both(a: Range<usize>, b: Range<usize>) -> Range<usize> {
    let start = a.start.max(b.start);
    start..a.end.min(b.end).max(start)
}

impl Fan {
    /// Where in a row the pixels begin that are on the other side of a way.
    fn split(&self, strip: &Strip, way: &Way) -> usize {
        strip.from(self.from.x + (strip.y - self.from.y) * way.slope)
    }

    /// Which pixels lie at a greater angle than a way from the lamp, or at a
    /// lesser one, with where it splits the row.
    fn side(way: &Way, split: usize, many: usize, greater: bool) -> Range<usize> {
        if (way.to.y > 0.0) == greater { 0..split } else { split..many }
    }

    /// The pixels so near to a way.
    fn near(&self, strip: &Strip, way: &Way, far: f32) -> Range<usize> {
        let (x, half) = (self.from.x + (strip.y - self.from.y) * way.slope, far * way.wide);
        strip.within(x - half, x + half)
    }

    /// How far to the side of a way a pixel is, and how much farther the next.
    fn off(&self, strip: &Strip, way: &Way, i: usize) -> (f32, f32) {
        (way.to.x * (strip.y - self.from.y) - way.to.y * (strip.at(i) - self.from.x), -way.to.y * strip.step)
    }

    /// How much of its color there is in a row, but for the smoke it takes to
    /// see it.
    fn paint(&self, strip: &mut Strip, core: &[f32; 1024], smoke: &[f32], much: &mut [f32]) {
        let many = much.len();
        let side = |way: &Way, greater: bool| Fan::side(way, self.split(strip, way), many, greater);
        let all = both(side(&self.ends[0], true), side(&self.ends[1], false));
        if all.is_empty() {
            return;
        }
        let edges = [side(&self.fades[0], false), side(&self.fades[1], true)].map(|edge| both(edge, all.clone()));
        // How much fainter all of it is with how far the lamp is, which goes
        // slowly.
        const RUN: usize = 32;
        let dy = strip.y - self.from.y;
        let light = |i: usize| {
            let far = v2(strip.at(i) - self.from.x, dy).length();
            (1.0 / (1.0 + far * (1.0 / 620.0)), 0.05 / (1.0 + far * (1.0 / 400.0)))
        };
        let lights: Vec<(f32, f32)> = (0..=all.len().div_ceil(RUN)).map(|n| light(all.start + n * RUN)).collect();
        let mut fades = vec![0.0; all.len()];
        for (fades, ends) in fades.chunks_mut(RUN).zip(lights.windows(2)) {
            along::steps(ends[0].0, (ends[1].0 - ends[0].0) * (1.0 / RUN as f32), fades);
        }
        let splits: [usize; BEAMS as usize + 2] = std::array::from_fn(|k| self.split(strip, &self.beams[k].way));
        for (beams, splits) in self.beams.windows(3).zip(splits.windows(3)) {
            let Beam { way, on, each } = &beams[1];
            if *on <= 0.0 {
                continue;
            }
            // From the beam before it to the one after, and no farther than
            // its glow goes.
            let own = both(Fan::side(&beams[0].way, splits[0], many, true), Fan::side(&beams[2].way, splits[2], many, false));
            let glow = both(self.near(strip, way, GLOW), both(own, all.clone()));
            if glow.is_empty() {
                continue;
            }
            let middle = splits[1].clamp(glow.start, glow.end);
            for (part, each) in [(glow.start..middle, *each), (middle..glow.end, 1.0 / each)] {
                if !part.is_empty() {
                    let (off, _) = self.off(strip, way, part.start);
                    along::fall(0.055 * on * (-off.abs() * (1.0 / FADES)).fexp(), each, &mut much[part]);
                }
            }
            let near = both(self.near(strip, way, CORE), glow);
            let (off, next) = self.off(strip, way, near.start);
            let (mut off, next) = ((off * (CORES * 65_536.0)) as i32, (next * (CORES * 65_536.0)) as i32);
            let (white, seen) = (self.white * *on, 0.36 * on);
            let shine = |i: usize| fades[i - all.start] * (0.12 + 0.88 * smoothstep(0.3, 1.1, smoke[i]));
            const SHORT: usize = 8;
            let mut here = if near.is_empty() { 0.0 } else { shine(near.start) };
            for start in near.clone().step_by(SHORT) {
                let next_one = shine((start + SHORT).min(all.end - 1));
                let further = (next_one - here) * (1.0 / SHORT as f32);
                for i in start..near.end.min(start + SHORT) {
                    let core = core[(off.unsigned_abs() >> 16) as usize & 1023];
                    much[i] += seen * core;
                    strip.spark[i] += white * (core * here);
                    here += further;
                    off += next;
                }
                here = next_one;
            }
        }
        along::by(&mut much[all.clone()], &fades);
        // Between the beams, the sheet of light they sweep, faint; at both
        // sides it ends by degrees.
        let sheet = &mut fades;
        for (sheet, ends) in sheet.chunks_mut(RUN).zip(lights.windows(2)) {
            along::steps(ends[0].1, (ends[1].1 - ends[0].1) * (1.0 / RUN as f32), sheet);
        }
        for (part, (end, fade)) in edges.into_iter().zip(self.ends.iter().zip(&self.fades)) {
            if part.is_empty() {
                continue;
            }
            let ((a, on_a), (b, on_b)) = (self.off(strip, end, part.start), self.off(strip, fade, part.start));
            let edge = |n: usize| {
                let (a, b) = (a + n as f32 * on_a, b + n as f32 * on_b);
                let k = clamp(a / (a - b), 0.0, 1.0);
                k * k * (3.0 - 2.0 * k)
            };
            let run = part.len().div_ceil(16);
            let mut here = edge(0);
            for (n, sheet) in sheet[part.start - all.start..part.end - all.start].chunks_mut(run).enumerate() {
                let next = edge((n + 1) * run);
                let on = (next - here) / run as f32;
                for sheet in sheet {
                    *sheet *= here;
                    here += on;
                }
                here = next;
            }
        }
        for (much, sheet) in much[all].iter_mut().zip(sheet) {
            *much += *sheet;
        }
    }

    /// The lamp itself.
    fn lamp(&self, strip: &mut Strip) {
        let dy = strip.y - self.from.y;
        if dy.abs() < LAMP {
            let half = (LAMP * LAMP - dy * dy).sqrt();
            for i in strip.within(self.from.x - half, self.from.x + half) {
                let far = v2(strip.at(i) - self.from.x, dy).length();
                strip.spark[i] += self.lamp * (-far / 16.0).fexp();
            }
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let at = (strip.y - s.to_sonora(0.0, 0.5).y) / (EVERY as f32 * strip.step);
    let (n, part) = (at as usize, fract(at));
    let few: Vec<f32> = frame.smoke(s, &strip, n).iter().zip(frame.smoke(s, &strip, n + 1)).map(|(a, b)| mix(*a, *b, part)).collect();
    let mut smoke = vec![0.0; strip.col.len()];
    along::between(&few, EVERY, &mut smoke);
    // All that is lit is lit in the smoke.
    let core = core();
    let mut much = vec![0.0; 4 * smoke.len()];
    let mut each = much.chunks_mut(smoke.len());
    let much: [(V3, &[f32]); 4] = std::array::from_fn(|n| {
        let (fan, much) = (&frame.fans[n], each.next().unwrap());
        fan.paint(&mut strip, core, &smoke, much);
        (fan.hue, &*much)
    });
    along::sum(&mut strip.col, s.c[0], &smoke, s.c[4] * (0.35 * smoothstep(460.0, 120.0, strip.y)), much);
    for fan in &frame.fans {
        fan.lamp(&mut strip);
    }
    if strip.y > frame.top {
        frame.crowd(s, &mut strip);
    }
    strip.finish(s, row);
}
