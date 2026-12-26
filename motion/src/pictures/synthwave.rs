// SPDX-License-Identifier: AGPL-3.0-only

//! Synthwave: a low sun with bars across it, over a grid that comes on
//! forever, flat along the road and heaped up into hills beside it.
//!
//! Each line of the grid that runs across is a chain of straight pieces, and
//! how far down it is at each pixel is worked out once a frame. A row then
//! goes through them from the nearest back, each pixel only until a line lies
//! above it, since what a near row of hills hides, a far one does not show.
//! What the lines give is summed as two numbers for each pixel, how much light
//! there is and how much of it is of the far color, and becomes a color at the
//! end. The sky and the shine on the road are soft, and lie evenly between
//! every eighth pixel.

use crate::along;
use crate::glsl::*;
use crate::paint::{Bands, Strip, fade};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the ground begins.
const EDGE: f32 = 250.0;
/// How large the sun is.
const SUN: f32 = 108.0;
/// How far apart the stars may be, and how large one is.
const STAR: f32 = 13.0;
/// How large a place of the grid is, one unit away: from there to the eye,
/// and across.
const DEEP: f32 = 330.0;
const WIDE: f32 = 0.36 * DEEP;
/// How many lines across there are.
const LINES: usize = 15;
/// How much of a line's light is the glow about it.
const GLOW: f32 = 0.17;

struct Star {
    at: V2,
    much: f32,
}

/// A line of the grid at a pixel.
#[derive(Clone, Copy, Default)]
struct Bit {
    /// How far down it is there.
    top: f32,
    /// How far off it is for each unit above it or below.
    flat: f32,
    /// How much of its color is that of the hills.
    hill: f32,
}

struct Line {
    bits: Vec<Bit>,
    light: Light,
    /// How far off it is still seen, and how far down it begins to be.
    reach: f32,
    from: f32,
}

/// How a line shines: how bright it is, and how much of that dazzles, and one
/// over how wide it is, squared, and over how far its glow goes.
#[derive(Clone, Copy)]
struct Light {
    seen: f32,
    dazzles: f32,
    thin: f32,
    near: f32,
}

impl Light {
    fn new(z: f32, least: f32, wide: f32, dim: f32, beat: f32) -> Light {
        let wide = max(least, wide / max(z, 0.6).sqrt());
        Light { seen: dim * 0.36 * beat, dazzles: dim * 0.26 * beat, thin: 1.0 / (wide * wide), near: 1.0 / (4.0 + 7.0 / z) }
    }

    /// How much there is of it so far off.
    #[inline(always)]
    fn at(&self, off: f32) -> f32 {
        let near = off * off * self.thin;
        GLOW * fade(off * self.near) + if near < 8.0 { fade(near) } else { 0.0 }
    }
}

struct Frame {
    /// Where the sun is, and the middle of the road.
    sun: V2,
    road: f32,
    beat: f32,
    stars: Vec<Star>,
    stars_by: Bands,
    /// From the nearest back.
    lines: Vec<Line>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let aside = s.pan * 0.05;
    let mut stars = Vec::new();
    for row in floor((low.y + aside.y) / STAR) as i32..=floor((0.75 * EDGE + aside.y) / STAR) as i32 {
        for x in floor((low.x + aside.x) / STAR) as i32..=floor((high.x + aside.x) / STAR) as i32 {
            let cell = v2(x as f32, row as f32);
            let h = hash22(cell);
            if h.x >= 0.93 {
                let at = (cell + 0.2 + hash22(cell + 5.0) * 0.6) * STAR - aside;
                let seen = smoothstep(0.75, 0.3, (at.y + 0.1 * s.pan.y) / EDGE) * (0.7 + 0.3 * (t * (1.0 + 2.0 * h.y) + 40.0 * h.x).fsin());
                stars.push(Star { at, much: 0.55 * h.y * seen });
            }
        }
    }
    // The ground: each row of the grid coming on, and past it the hills, row
    // before row.
    let beat = 1.0 + 0.5 * s.mv[3];
    let go = t * 1.7;
    let road = 400.0 - 0.35 * s.pan.x;
    let step = s.to_sonora(1.0, 0.0).x - low.x;
    let first = low.x + 0.5 * step - road;
    let many = s.screen.0 as usize;
    let own = s.own(1.0);
    let line = |i: usize| {
        let z = 1.05 + i as f32 + 1.0 - fract(go);
        let id = i as f32 + floor(go) + 1.0;
        let scale = DEEP / z;
        // Flat along the road, and heaped up to either side of it.
        let hill = |c: i32| {
            let g = v2(c as f32, id);
            smoothstep(2.6, 8.5, g.x.abs()) * (0.35 + 1.5 * noise(g * 0.42 + own) + 0.5 * hash2(g + 5.0))
        };
        let place = |i: usize| (first + i as f32 * step) * z * (1.0 / WIDE);
        let mut bits = Vec::with_capacity(many);
        let mut c = floor(place(0)) as i32;
        let mut a = hill(c);
        while bits.len() < many {
            let b = hill(c + 1);
            let slope = (b - a) * (0.2 / 0.36);
            let flat = 1.0 / (1.0 + slope * slope).sqrt();
            while bits.len() < many {
                let x = place(bits.len()) - c as f32;
                if x >= 1.0 {
                    break;
                }
                let h = mix(a, b, x);
                bits.push(Bit { top: EDGE + 0.62 * scale - h * 0.2 * scale, flat, hill: smoothstep(0.5, 2.6, h) });
            }
            (a, c) = (b, c + 1);
        }
        let light = Light::new(z, 1.1, 2.1, (-z * 0.12).fexp() * smoothstep(16.0, 10.0, z), beat);
        let left = |much: f32| max((much / 0.0008).ln(), 0.0);
        let reach = max(left(GLOW * light.seen) / light.near, (left(light.seen) / light.thin).sqrt());
        let least = |of: fn(&Bit) -> f32| bits.iter().map(of).fold(f32::MAX, min);
        Line { from: least(|bit| bit.top) - reach / least(|bit| bit.flat), bits, light, reach }
    };
    prepared(Frame {
        sun: v2(556.0 + 0.1 * s.pan.x, 178.0),
        road,
        beat,
        stars_by: Bands::sort(s, 8.0, stars.iter().map(|star| (star.at.y - 0.1 * STAR, star.at.y + 0.1 * STAR))),
        stars,
        lines: (0..LINES).map(line).filter(|line| line.reach > 0.0).collect(),
    })
}

// --- a row -------------------------------------------------------------------

/// How much light the lines give each pixel of a row, how much of that is of
/// the color of the hills, and the same of what of it dazzles.
struct Lights {
    seen: Vec<f32>,
    hills: Vec<f32>,
    dazzles: Vec<f32>,
    far: Vec<f32>,
}

impl Frame {
    /// The sky, and the sun in it, cut across by bars that are wider the
    /// lower they are, and go down it slowly; and over both of them, the light
    /// along the horizon.
    fn sky(&self, s: &Stage, strip: &mut Strip, y: f32, sky: V3, horizon: V3) {
        let d = y - self.sun.y;
        let sky = sky + horizon;
        const EVERY: usize = 8;
        let glow = |i: usize| {
            let far = v2(strip.at(i * EVERY) - self.sun.x, d).length();
            sky + s.c[2] * (0.1 * fade(max(far - SUN, 0.0) * (1.0 / 42.0)))
        };
        let few: Vec<V3> = (0..=strip.col.len().div_ceil(EVERY)).map(glow).collect();
        along::shade(&mut strip.col, &few, EVERY);
        for star in self.stars_by.at(strip.y).iter().map(|n| &self.stars[*n as usize]) {
            for i in strip.within(star.at.x - 0.1 * STAR, star.at.x + 0.1 * STAR) {
                let far = (v2(strip.at(i), strip.y) - star.at).length() * (1.0 / STAR);
                strip.spark[i] += v3(0.8, 0.85, 1.0) * (star.much * smoothstep(0.1, 0.0, far));
            }
        }
        if d.abs() >= SUN + 0.8 {
            return;
        }
        let low = (d + 14.0) * (1.0 / SUN);
        let bar = fract(low * 5.2 - s.time * 0.05);
        let cut = if low <= 0.0 { 1.0 } else { smoothstep(0.0, 0.06, bar - 0.08 - 0.62 * clamp(low, 0.0, 1.0)) };
        if cut <= 0.0 {
            return;
        }
        // (Yellow held down to the bound goes to olive: what is under it is
        // orange, and the yellow goes past.)
        let hot = s.c[5].mix(s.c[3], 0.22).mix(s.c[2], smoothstep(-0.6, 0.7, d / SUN));
        let color = hot * mix(0.2, 0.26, smoothstep(-0.5, 0.8, d / SUN)) + horizon;
        let shines = hot.mix(s.c[3], smoothstep(0.2, -0.9, d / SUN)) * 0.15;
        let half = |r: f32| max(r * r - d * d, 0.0).sqrt();
        let (all, whole) = (half(SUN + 0.8), half(SUN - 0.8));
        let (all, whole) = (strip.within(self.sun.x - all, self.sun.x + all), strip.within(self.sun.x - whole, self.sun.x + whole));
        let behind = sky + s.c[2] * 0.1;
        for i in all {
            let disc = if whole.contains(&i) { cut } else { cut * smoothstep(SUN + 0.8, SUN - 0.8, v2(strip.at(i) - self.sun.x, d).length()) };
            strip.col[i] = behind.mix(color, disc);
            strip.spark[i] += shines * disc;
        }
    }

    /// The lines across, from the nearest back.
    fn across(&self, y: f32, lights: &mut Lights) {
        // The pixels that nothing hides yet are between these two.
        let mut open = 0..lights.seen.len();
        let mut hidden = vec![false; open.end];
        for line in &self.lines {
            if y < line.from {
                continue;
            }
            let light = line.light;
            for i in open.clone() {
                if hidden[i] {
                    continue;
                }
                let bit = line.bits[i];
                let off = y - bit.top;
                hidden[i] = off >= 0.0;
                let off = off.abs() * bit.flat;
                if off < line.reach {
                    let line = light.at(off);
                    let seen = line * light.seen;
                    lights.seen[i] += seen;
                    lights.hills[i] += seen * bit.hill;
                    let dazzles = line * line * light.dazzles;
                    lights.dazzles[i] += dazzles;
                    lights.far[i] += dazzles * bit.hill;
                }
            }
            while open.start < open.end && hidden[open.start] {
                open.start += 1;
            }
            while open.end > open.start && hidden[open.end - 1] {
                open.end -= 1;
            }
            if open.is_empty() {
                break;
            }
        }
    }

    /// The lines along the road, a row that is so far below the horizon.
    fn road(&self, strip: &Strip, down: f32, lights: &mut Lights) {
        let z = DEEP * 0.62 / max(down, 0.5);
        let apart = WIDE / z;
        let light = Light::new(z, 1.0, 2.0, (-z * 0.12).fexp(), self.beat);
        for n in -5..=5 {
            let x = self.road + n as f32 * apart;
            for i in strip.within(max(x - 0.5 * apart, self.road - 5.0 * apart), min(x + 0.5 * apart, self.road + 5.0 * apart)) {
                let at = strip.at(i);
                let line = light.at((at - x).abs()) * smoothstep(5.0, 2.6, (at - self.road).abs() / apart);
                lights.seen[i] += line * light.seen;
                lights.dazzles[i] += line * line * light.dazzles;
            }
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let y = strip.y + 0.1 * s.pan.y;
    let down = y - EDGE;
    let many = strip.col.len();
    let sky = s.c[0].mix(s.c[1], smoothstep(0.15, 1.0, y / EDGE) * 0.85) + if down <= 0.0 { s.c[2] * (0.09 * smoothstep(0.55, 1.0, y / EDGE)) } else { V3::ZERO };
    let horizon = s.c[2] * (0.16 * fade(down.abs() / 4.5)) + s.c[4] * (0.05 * fade(down.abs() / 1.6));
    if down <= 0.0 {
        frame.sky(s, &mut strip, y, sky, horizon);
    }
    if frame.lines.iter().any(|line| y >= line.from) {
        let mut lights = Lights { seen: vec![0.0; many], hills: vec![0.0; many], dazzles: vec![0.0; many], far: vec![0.0; many] };
        frame.across(y, &mut lights);
        let mut dim = 1.0;
        if down > 0.0 {
            frame.road(&strip, down, &mut lights);
            dim = 0.9;
            // The sun in the polish of it.
            const EVERY: usize = 8;
            let few = many.div_ceil(EVERY) + 1;
            let mut waves = vec![0.0; few];
            along::soft(1, v2(strip.x * 0.02, modf(down * 0.45 - s.time * 2.0, 256.0)), v2(EVERY as f32 * strip.step * 0.02, 0.0), &mut waves);
            let (ground, shine) = (sky * 0.9 + s.c[2] * 0.006 + horizon, s.c[2].mix(s.c[5], 0.5) * (0.085 * fade(down * (1.0 / 90.0))));
            let over = 1.0 / (60.0 + 0.5 * down);
            let few: Vec<V3> = waves
                .iter()
                .enumerate()
                .map(|(i, wave)| {
                    let far = (strip.at(i * EVERY) - frame.sun.x) * over;
                    ground + shine * (fade(far * far) * (0.55 + 0.45 * wave))
                })
                .collect();
            along::shade(&mut strip.col, &few, EVERY);
        }
        let colors = [s.c[2], s.c[4] - s.c[2]];
        along::add_two(&mut strip.col, colors.map(|color| color * dim), [&lights.seen, &lights.hills]);
        along::add_two(&mut strip.spark, colors, [&lights.dazzles, &lights.far]);
    }
    strip.finish(s, row);
}
