// SPDX-License-Identifier: AGPL-3.0-only

//! Dapple: the shadows of leaves on a sunlit wall, moving a little with the
//! wind, and small round suns where the light finds a way between them.
//!
//! Three sprays hang farther from the wall, large and soft, and four near it,
//! sharper. Where each leaf is is worked out once a frame, and a row takes the
//! shade of those that come into it from its light, leaf by leaf, each only
//! where it is. What color the wall is then follows from how clear it is
//! there, by a table.

use crate::eights::dapple::{LEAF, LIGHT, Leaf, PARTS, Spray, shade};
use crate::eights::{Even, Rows, noise as noise_along, part14, whole};
use crate::glsl::*;
use crate::paint::{Bands, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where a spray hangs from, which way, and how long it is.
const HANGS: [(V2, f32, f32); 7] = [
    (v2(-60.0, 330.0), -0.62, 430.0),
    (v2(520.0, -70.0), 1.95, 400.0),
    (v2(880.0, 480.0), 3.75, 420.0),
    (v2(840.0, 40.0), 2.75, 470.0),
    (v2(250.0, -50.0), 1.05, 400.0),
    (v2(-50.0, 90.0), 0.45, 330.0),
    (v2(420.0, 510.0), -1.1, 330.0),
];
/// How many of them are far from the wall.
const FAR: usize = 3;
/// How far apart leaves grow, by how large they are.
const GAP: f32 = 0.46;
/// How much of a leaf's length there may be something of it before its foot
/// and past its tip, and the most half of it is wide.
const PAST: f32 = 0.06;
const WIDE: f32 = 0.211;
/// How far apart the small suns are.
const APART: f32 = 46.0;

struct Hanging {
    /// From where it grows, how it is turned, the cosine and the sine.
    root: V2,
    way: V2,
    /// What it bends by the square of how far along it a place is.
    bend: f32,
    length: f32,
    size: f32,
    soft: f32,
    dark: f32,
    leaves: Vec<(Leaf, [V2; 4])>,
    bands: Bands,
}

struct Sun {
    mid: V2,
    r: f32,
    much: f32,
}

struct Frame {
    sprays: Vec<Hanging>,
    suns: Vec<Sun>,
    bands: Bands,
    light: Vec<[i16; 4]>,
    leaf: Vec<[i16; 2]>,
}

/// Where a row crosses what has these corners, if it does.
fn across(corners: &[V2], y: f32) -> (f32, f32) {
    let (mut from, mut to) = (f32::MAX, f32::MIN);
    for (n, a) in corners.iter().enumerate() {
        let b = corners[(n + 1) % corners.len()];
        if (a.y <= y) != (b.y <= y) {
            let x = a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
            (from, to) = (min(from, x), max(to, x));
        }
    }
    (from, to)
}

impl Hanging {
    fn new(s: &Stage, n: usize) -> Hanging {
        let (root, ang, length) = HANGS[n];
        let far = n < FAR;
        let (size, soft, t) = if far { (120.0, 13.4, s.time * 0.9) } else { (74.5, 3.5, s.time * 1.04) };
        let k = n as f32 + 1.0;
        let wind = 0.5 * (t * 0.5 + 1.7 * k).sin() + 0.32 * (t * 0.83 + 2.9 * k).sin() + 0.9 * (noise(v2(t * 0.24, k)) - 0.5);
        let turned = ang + 0.07 * wind;
        let mut it = Hanging { root: root - 0.35 * s.pan, way: v2(turned.cos(), turned.sin()), bend: (0.16 + 0.07 * wind) / length, length, size, soft, dark: if far { 0.49 } else { 0.62 }, leaves: Vec::new(), bands: Bands::sort(s, 8.0, std::iter::empty()) };
        let gap = size * GAP;
        for id in 0..=(length / gap) as i32 {
            let id = id as f32;
            let (at, slim) = (id * gap, 1.0 - 0.45 * id * gap / length);
            for side in [-1.0, 1.0] {
                let h = hash22(v2(id + 20.0 * k, side));
                let open = 0.45 + 0.6 * h.x + 0.07 * (t * (1.1 + h.y) + 9.0 * h.x).sin();
                let (cos, sin) = (open.cos(), open.sin());
                let at = if side < 0.0 { at } else { at + 0.45 * gap };
                let long = size * (0.55 + 0.7 * h.y) * slim;
                let wide = WIDE * long + 0.4 + soft + 0.8;
                // Its corners, with what there may be past its foot and tip.
                let corner = |on: f32, off: f32| it.on_wall(v2(at + cos * on - sin * off, side * (sin * on + cos * off)));
                let (from, to) = (-PAST * long - 1.0, (1.0 + PAST) * long + 1.0);
                let corners = [corner(from, -wide - 1.0), corner(to, -wide - 1.0), corner(to, wide + 1.0), corner(from, wide + 1.0)];
                let part = |v: f32| (v * 32767.0) as i16;
                let leaf = Leaf { from: 0, to: 0, at: (at * PARTS) as i16, side: side as i16, cos: part(cos), sin: part(sin), wide: (long * PARTS) as i16, over: part(LEAF as f32 / ((1.0 + 2.0 * PAST) * long * PARTS)) };
                it.leaves.push((leaf, corners));
            }
        }
        it.bands = Bands::sort(s, 8.0, it.leaves.iter().map(|(_, corners)| (corners.iter().fold(f32::MAX, |v, c| v.min(c.y)), corners.iter().fold(f32::MIN, |v, c| v.max(c.y)))));
        it
    }

    /// Where a place on the spray is on the wall.
    fn on_wall(&self, q: V2) -> V2 {
        let down = q.y + self.bend * q.x * q.x;
        self.root + v2(self.way.x * q.x - self.way.y * down, self.way.y * q.x + self.way.x * down)
    }

    /// Takes its shade from a row's light.
    fn shade(&self, strip: &Strip, leaf: &[[i16; 2]], clear: &mut [i16]) {
        let aside = self.size * 1.1 + self.soft;
        let sag = |x: f32| self.bend * x * x;
        // Where the row may come near it at all.
        let (from, to, low, high) = (-self.size, self.length + self.size, sag(0.0) - aside, sag(self.length + self.size) + aside);
        let corner = |x: f32, y: f32| self.root + v2(self.way.x * x - self.way.y * y, self.way.y * x + self.way.x * y);
        let (from, to) = across(&[corner(from, low), corner(to, low), corner(to, high), corner(from, high)], strip.y);
        let eights = |from: f32, to: f32| {
            let pixels = strip.within(from - strip.step, to + strip.step);
            (pixels.start / 8 * 8, whole(pixels.end).min(clear.len()))
        };
        let (from, to) = eights(from, to);
        if from >= to {
            return;
        }
        let mut leaves = Vec::new();
        for n in self.bands.at(strip.y) {
            let (leaf, corners) = &self.leaves[*n as usize];
            let (left, right) = across(corners, strip.y);
            let (left, right) = eights(left, right);
            let (left, right) = (left.max(from), right.min(to));
            if left < right {
                leaves.push(Leaf { from: left as i16, to: right as i16, ..*leaf });
            }
        }
        let d = v2(strip.x, strip.y) - self.root;
        let even = |at: f32, on: f32| Even::new(f64::from(at * PARTS), f64::from(on * strip.step * PARTS));
        let part = |v: f32| (v * PARTS) as i16;
        let spray = Spray {
            x: even(self.way.x * d.x + self.way.y * d.y, self.way.x),
            y: even(self.way.x * d.y - self.way.y * d.x, -self.way.y),
            bend: (self.bend * 32.0 * PARTS * 32768.0) as i16,
            length: part(self.length),
            size: part(self.size),
            aside: part(aside),
            soft: part(self.soft + 0.8),
            dark: (self.dark * 32768.0) as i16,
            from: from as i32,
            to: to as i32,
        };
        shade(&spray, &leaves, leaf, clear);
    }
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // Small round suns in the shade, each coming and going as the leaves
    // cross it.
    let drift = 0.35 * s.pan + 14.0 * v2((t * 0.31).sin(), (t * 0.27).cos());
    let cell = |p: V2| ((p + drift) / APART).floor();
    let (low, high) = (cell(s.to_sonora(0.0, 0.0) - APART), cell(s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + APART));
    let mut suns = Vec::new();
    for y in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let c = v2(x as f32, y as f32);
            let h = hash22(c + 5.0);
            let much = smoothstep(0.5, 0.85, noise(v2(t * 0.22 + 9.0 * h.x, 31.0 * h.y)));
            if much > 0.0 {
                suns.push(Sun { mid: (c + 0.2 + 0.6 * h) * APART - drift, r: 8.0 + 9.0 * h.y, much });
            }
        }
    }
    let bands = Bands::sort(s, 8.0, suns.iter().map(|sun| (sun.mid.y - sun.r - 7.0, sun.mid.y + sun.r + 7.0)));
    let light = (0..LIGHT).map(|n| {
        let clear = (n as f32 + 0.5) / LIGHT as f32;
        let col = s.c[3].mix(s.c[1], smoothstep(0.2, 0.6, clear)).mix(s.c[0], smoothstep(0.32, 0.96, clear));
        // At a shadow's edge the light is warm.
        let [r, g, b] = part14(col.mix(s.c[2], 0.3 * (-((clear - 0.8) / 0.12).powi(2)).exp()));
        [r, g, b, 0]
    }).collect();
    let leaf = (0..LEAF).map(|n| {
        let u = (n as f32 + 0.5) / LEAF as f32 * (1.0 + 2.0 * PAST) - PAST;
        let v = clamp(u, 0.0, 1.0);
        [0.62 * v.powf(0.62) * (1.0 - v), smoothstep(-0.06, 0.02, u) * smoothstep(1.06, 0.98, u)].map(|v| (v * 32767.0) as i16)
    }).collect();
    prepared(Frame { sprays: (0..HANGS.len()).map(|n| Hanging::new(s, n)).collect(), suns, bands, light, leaf })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let strip = Strip::place(row);
    let many = whole(row.rgba.len() / 4);
    let mut clear = vec![32767; many];
    for spray in &frame.sprays {
        spray.shade(&strip, &frame.leaf, &mut clear);
    }

    let mut suns: Option<Vec<i16>> = None;
    for n in frame.bands.at(row.y) {
        let sun = &frame.suns[*n as usize];
        let (down, reach) = (row.y - sun.mid.y, sun.r + 7.0);
        let half = reach * reach - down * down;
        if half <= 0.0 {
            continue;
        }
        let half = half.sqrt();
        let pixels = strip.within(sun.mid.x - half, sun.mid.x + half);
        let suns = suns.get_or_insert_with(|| vec![0; many]);
        for i in pixels {
            let across = strip.at(i) - sun.mid.x;
            let far = (across * across + down * down).sqrt();
            suns[i] = suns[i].saturating_add((16383.0 * sun.much * smoothstep(sun.r + 7.0, sun.r - 5.0, far)) as i16).min(16383);
        }
    }

    // The wall itself: its grain, and how the light falls off across it.
    static WALL: Rows<(), Vec<i16>> = Rows::new();
    let wall = WALL.get(s, row, (), || {
        let mut grain = vec![0; many];
        noise_along(0.8 * v2(row.x, row.y), v2(0.8 * row.step, 0.0), &mut grain);
        for (i, wall) in grain.iter_mut().enumerate() {
            let off = (v2(row.x + i as f32 * row.step, row.y) - v2(620.0, 60.0)) * v2(1.0 / 900.0, 1.0 / 620.0);
            let grain = f32::from(*wall) / crate::eights::ALL_NOISE - 0.5;
            *wall = (((1.0 + 0.02 * grain) * (1.03 - 0.12 * off.length()) - 1.0) * 32768.0) as i16;
        }
        grain
    });
    crate::eights::dapple::row(s, &frame.light, &clear, suns.as_deref(), &wall, row.rgba);
}
