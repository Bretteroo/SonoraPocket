// SPDX-License-Identifier: AGPL-3.0-only

//! Orrery: rings of brass about the cover, seen aslant and engraved in
//! degrees, each with an arm that carries a planet round.
//!
//! Each ring is cut into pieces, one for each of its marks, and each piece is
//! as good as straight: along a row, how far a pixel is from it goes in even
//! steps. Rings, arms, and planets are painted from the innermost out, each
//! only where it is, since a ring shines over the planets inside it. The
//! light about the middle is soft, and is worked out at places set apart.

use crate::glsl::*;
use crate::paint::{Bands, Edge, Soft, Stretch, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const RINGS: usize = 6;
/// How flat the rings look, as they are seen.
const TILT: f32 = 0.42;
/// The last planet but one has rings of its own, tilted and flatter still.
const RINGED: usize = 5;
const LEAN: f32 = -0.32;
const FLAT: f32 = 0.3;
/// How far inside a ring its marks go.
const MARKS: f32 = 8.6;
/// From one place a star may be in to the next.
const CELL: f32 = 19.0;
const STAR: f32 = 0.07 * CELL;

struct Frame {
    ground: Soft<V3>,
    stars: Vec<(V2, f32)>,
    star_bands: Bands,
    /// Everything else, in the order it is painted.
    things: Vec<Thing>,
    bands: Bands,
}

enum Thing {
    Piece(Piece),
    Arm(Arm),
    Planet(Box<Planet>),
}

/// A piece of a ring, between two lines from the middle.
struct Piece {
    ends: [Edge; 2],
    line: Edge,
    /// How far along it a place is, from a half before the mark to a half
    /// past it.
    mark: Edge,
    wide: f32,
    /// How bright it is at the mark, and how much more at its far end than at
    /// its near one: what all of it throws back, and what its edge does.
    fan: V2,
    more: V2,
}

struct Arm {
    line: Edge,
    /// How far out along it a place is, 1 being at the planet.
    along: Edge,
}

struct Planet {
    k: usize,
    at: V2,
    /// Which way across and down it is, as the rings lie.
    way: V2,
    size: f32,
    toward: V3,
    moons: Vec<Moon>,
}

struct Moon {
    at: V2,
    round: f32,
    /// It is on the far side, where the planet hides it.
    behind: bool,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let mid = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0], s.art[1]), s.art[3]);
    let body = mix(s.ring[2], s.art[2], s.art[3]);
    // The rings lean a little: from their own directions to the screen's.
    let (sin, cos) = (-0.17f32).sin_cos();
    let out = |d: V2| v2(cos * d.x + sin * d.y, cos * d.y - sin * d.x);

    let ground = Soft::new(s, s2(10.0), |p| {
        let far = (p - mid).length();
        let glow = 0.05 * (-max(far - body, 0.0) / (0.55 * body)).exp() * (1.0 + 0.8 * s.mv[3]);
        s.c[0].mix(s.c[1], 0.2 + 0.7 * (-far / (3.4 * body)).exp()) + s.c[3] * glow
    });

    let slid = 0.1 * s.pan;
    let cell = |x: f32, y: f32| ((s.to_sonora(x, y) + slid) / CELL).floor();
    let (low, high) = (cell(0.0, 0.0) - 1.0, cell(s.screen.0 as f32, s.screen.1 as f32) + 1.0);
    let mut stars = Vec::new();
    for y in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell);
            if h.x >= 0.9 {
                stars.push(((cell + 0.2 + 0.6 * hash22(cell + 5.0)) * CELL - slid, 0.3 * h.y));
            }
        }
    }
    let star_bands = Bands::sort(s, 8.0, stars.iter().map(|(at, _)| (at.y - STAR, at.y + STAR)));

    let mut things = Vec::new();
    let mut highs = Vec::new();
    for k in 0..RINGS {
        let f = k as f32;
        let far = body * (1.62 + 0.62 * f + 0.055 * f * f);
        // The ring, bright where the light of the middle catches its edge.
        let many = 72 + 24 * k;
        let wide = 1.15 + 0.12 * f;
        let light = |a: f32| {
            let c = (a - 0.6).fcos().abs();
            let c6 = (c * c) * (c * c) * (c * c);
            v2(0.3 * (0.35 + 0.65 * c6), 0.1 * (c6 * c6) * (c6 * c6))
        };
        let ray = |a: f32| {
            let (sin, cos) = a.fsin_cos();
            // The place on the ring, and what is past the line to it.
            (out(v2(cos, TILT * sin)), out(v2(-TILT * sin, cos)))
        };
        let step = TAU / many as f32;
        let mut before = (ray(0.0), light(0.0));
        for n in 0..many {
            let from = n as f32 * step;
            let next = (ray(from + step), light(from + step));
            let (((one, past), lit), ((other, beyond), more)) = (before, next);
            before = next;
            let (one, other) = (mid + one * far, mid + other * far);
            let (top, foot) = (min(one.y, other.y) - MARKS, max(one.y, other.y) + MARKS);
            let (middle, across) = ray(from + 0.5 * step);
            let on = other - one;
            // Outward, away from the middle.
            let off = v2(on.y, -on.x) / on.length();
            let off = if off.dot(one - mid) < 0.0 { -off } else { off };
            things.push(Thing::Piece(Piece {
                ends: [Edge::new(mid, past), Edge::new(mid, beyond)],
                line: Edge::new(one, off),
                mark: Edge::new(mid, across / across.length() * (middle.length() / (step * far * TILT))),
                wide,
                fan: light(from + 0.5 * step),
                more: more - lit,
            }));
            highs.push((top, foot));
        }
        // The arm, and its planet.
        let turn = -t * 0.34 / (1.0 + 0.62 * f).powf(1.35) + 2.4 * f + TAU * hash1(f + floor(s.seed));
        let (turned, on) = turn.sin_cos();
        let at = far * v2(on, TILT * turned);
        let place = mid + out(at);
        let reach = place - mid;
        things.push(Thing::Arm(Arm { line: Edge::new(mid, v2(-reach.y, reach.x) / reach.length()), along: Edge::new(mid, reach / reach.dot(reach)) }));
        highs.push((min(mid.y, place.y) - 1.4, max(mid.y, place.y) + 1.4));
        let size = [9.0, 13.5, 16.0, 12.0, 29.0, 24.0][k] * (0.72 + 0.0038 * body) * (1.0 + 0.2 * turned);
        let moons: Vec<Moon> = (0..2)
            .filter(|m| k > 2 || (k == 2 && *m == 0))
            .map(|m| {
                let m = m as f32;
                let (sin, cos) = (t * (0.9 - 0.35 * m) + 3.0 * m + f).sin_cos();
                Moon { at: place + out(size * (1.75 + 0.75 * m) * v2(cos, 0.42 * sin)), round: 1.9 + 0.5 * m, behind: sin < 0.0 }
            })
            .collect();
        let around = if k == RINGED { 2.3 * size } else { size + 0.7 };
        highs.push(moons.iter().fold((place.y - around, place.y + around), |(top, foot), moon| (min(top, moon.at.y - 3.0), max(foot, moon.at.y + 3.0))));
        let toward = v3(-at.x, -at.y, 0.32 * far);
        things.push(Thing::Planet(Box::new(Planet { k, at: place, way: v2(cos, sin), size, toward: toward / toward.length(), moons })));
    }
    let bands = Bands::sort(s, 8.0, highs.into_iter());
    prepared(Frame { ground, stars, star_bands, things, bands })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (x, y, step, many) = (strip.x, strip.y, strip.step, strip.col.len());
    frame.ground.along(y, x, step, many, |i, col| strip.col[i] = col);
    for n in frame.star_bands.at(y) {
        let (at, light) = frame.stars[*n as usize];
        for i in strip.within(at.x - STAR, at.x + STAR) {
            let far = v2(strip.at(i), y).distance(at);
            strip.spark[i] += s.c[3] * (light * smoothstep(STAR, 0.0, far));
        }
    }
    for n in frame.bands.at(y) {
        match &frame.things[*n as usize] {
            Thing::Piece(piece) => piece.row(s, &mut strip),
            Thing::Arm(arm) => arm.row(s, &mut strip),
            Thing::Planet(planet) => planet.row(s, &mut strip),
        }
    }
    strip.finish(s, row);
}

impl Piece {
    #[inline(always)]
    fn row(&self, s: &Stage, strip: &mut Strip) {
        let y = strip.y;
        let mut all = Stretch { from: -1.0e4, to: 1.0e4 };
        all.past(&self.ends[0], self.ends[0].on(y));
        all.before(&self.ends[1], self.ends[1].on(y));
        let line = self.line.on(y);
        all.past(&self.line, line + MARKS);
        all.before(&self.line, line - self.wide - 0.8);
        if all.to <= all.from {
            return;
        }
        let mark = self.mark.on(y);
        for i in strip.within(all.from, all.to) {
            let x = strip.at(i);
            let (off, along) = (line + self.line.x * x, mark + self.mark.x * x);
            if off.abs() < self.wide + 0.8 {
                let within = smoothstep(self.wide + 0.8, self.wide - 0.4, off.abs());
                let light = (self.fan + self.more * along) * within;
                strip.col[i] += s.c[2] * light.x;
                strip.spark[i] += s.c[3] * light.y;
            }
            if off <= 0.0 && along.abs() < 0.1 {
                strip.col[i] += s.c[2] * (0.05 * smoothstep(0.1, 0.05, along.abs()) * smoothstep(4.0, 3.0, (off + 4.5).abs()));
            }
        }
    }
}

impl Arm {
    fn row(&self, s: &Stage, strip: &mut Strip) {
        let y = strip.y;
        let (line, along) = (self.line.on(y), self.along.on(y));
        let mut all = Stretch { from: -1.0e4, to: 1.0e4 };
        all.past(&self.line, line + 1.4);
        all.before(&self.line, line - 1.4);
        all.past(&self.along, along - 0.2);
        all.before(&self.along, along - 1.0);
        if all.to <= all.from {
            return;
        }
        for i in strip.within(all.from, all.to) {
            let x = strip.at(i);
            let light = 0.12 * smoothstep(1.4, 0.4, (line + self.line.x * x).abs()) * smoothstep(0.2, 0.5, along + self.along.x * x);
            strip.col[i] += s.c[2] * light;
        }
    }
}

/// What of a row is no further than this from a place.
#[inline(always)]
fn near(strip: &Strip, at: V2, reach: f32) -> std::ops::Range<usize> {
    let down = strip.y - at.y;
    let half = reach * reach - down * down;
    if half > 0.0 { strip.within(at.x - half.sqrt(), at.x + half.sqrt()) } else { 0..0 }
}

impl Planet {
    fn row(&self, s: &Stage, strip: &mut Strip) {
        let size = self.size;
        let place = |strip: &Strip, i: usize| {
            let d = v2(strip.at(i), strip.y) - self.at;
            v2(self.way.x * d.x - self.way.y * d.y, self.way.y * d.x + self.way.x * d.y)
        };
        // How far out in its own rings a place is, and whether before it.
        let ringed = |v: V2| {
            let w = turn(v, LEAN);
            (v2(w.x, w.y / FLAT).length() / size, w.y >= 0.0)
        };
        let band = |far: f32| smoothstep(1.32, 1.4, far) * smoothstep(2.3, 2.2, far);
        if self.k == RINGED {
            for i in near(strip, self.at, 2.3 * size) {
                let v = place(strip, i);
                let (far, before) = ringed(v);
                if far > 1.32 && far < 2.3 && (before || v.dot(v) >= size * size) {
                    let ice = band(far) * if (far - 1.88).abs() >= 0.09 { 1.0 } else { 0.5 } * (0.7 + 0.3 * (far * 40.0).fsin());
                    strip.col[i] = strip.col[i].mix(s.c[3] * 0.22, 0.85 * ice);
                }
            }
        }
        let over = 1.0 / size;
        for i in near(strip, self.at, size + 0.7) {
            let v = place(strip, i);
            let far = v.dot(v);
            let mut ball = if far > (size - 0.7) * (size - 0.7) { smoothstep(size + 0.7, size - 0.7, far.sqrt()) } else { 1.0 };
            if self.k == RINGED {
                let (far, before) = ringed(v);
                if before && far > 1.32 {
                    ball *= 1.0 - band(far);
                }
            }
            let n = v3(v.x * over, v.y * over, (1.0 - far * over * over).max(0.0).sqrt());
            let faces = n.dot(self.toward);
            let lit = max(faces, 0.0);
            let skin = self.skin(s, n, lit);
            let gleam = max(2.0 * faces * n.z - self.toward.z, 0.0).powi(18);
            strip.col[i] = strip.col[i].mix(skin * (0.012 + 0.34 * lit), ball);
            strip.spark[i] = strip.spark[i] * (1.0 - ball) + (skin * (0.16 * lit * lit) + s.c[3] * (0.3 * gleam)) * ball;
        }
        for moon in &self.moons {
            for i in near(strip, moon.at, moon.round + 0.6) {
                let p = v2(strip.at(i), strip.y);
                if moon.behind && (p - self.at).dot(p - self.at) < size * size {
                    continue;
                }
                let within = smoothstep(moon.round + 0.6, moon.round - 0.6, p.distance(moon.at));
                strip.col[i] = strip.col[i].mix(s.c[3] * 0.3, within);
                strip.spark[i] += s.c[3] * (0.22 * within);
            }
        }
    }

    /// What it looks like in full light, at a place on it. (On the side away
    /// from the light there is next to nothing to see of it.)
    #[inline(always)]
    fn skin(&self, s: &Stage, v: V3, lit: f32) -> V3 {
        let (t, k, high) = (s.time, self.k as f32, v.y);
        let swirl = if lit > 0.0 { fbm3(v2(atan2(v.x, v.z) * 1.6 + 0.12 * t + 3.0 * k, high * 4.0 + k)) } else { 0.45 };
        match self.k {
            0 => v3(0.42, 0.34, 0.28).mix(v3(0.75, 0.62, 0.5), swirl),
            1 => v3(0.95, 0.75, 0.42).mix(v3(1.0, 0.92, 0.72), swirl),
            2 => {
                let land = (s.c[4] * 0.8).mix(v3(0.32, 0.62, 0.34), smoothstep(0.5, 0.56, swirl));
                let cloud = if lit > 0.0 { fbm3(v2(atan2(v.x, v.z) * 2.4 + 0.2 * t, high * 6.0 + 9.0)) } else { 0.45 };
                land.mix(s3(1.0), 0.8 * smoothstep(0.62, 0.8, cloud))
            }
            3 => s.c[5].mix(v3(0.85, 0.52, 0.32), swirl),
            4 => v3(0.82, 0.58, 0.38).mix(v3(0.98, 0.9, 0.76), 0.5 + 0.5 * (high * 15.0 + 3.0 * swirl).fsin()),
            _ => v3(0.86, 0.72, 0.46).mix(v3(0.98, 0.88, 0.66), 0.5 + 0.5 * (high * 11.0 + swirl).fsin()),
        }
    }
}
