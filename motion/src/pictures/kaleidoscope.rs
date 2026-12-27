// SPDX-License-Identifier: AGPL-3.0-only

//! The cover in a kaleidoscope: a wedge of it between two mirrors, twelve
//! times round, the tube turning slowly one way and the glass at its end the
//! other.
//!
//! Between two mirrors the cover is only turned, moved, and perhaps the other
//! way round, so a row goes straight across it there. Each row is cut where
//! it meets the mirrors, and each piece walks over the cover in even steps.

use super::{LX, WY};
use crate::glsl::*;
use crate::paint::{Edge, Soft, Stretch, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const MIRRORS: usize = 12;
/// How near a mirror, as an angle, the glass is darker.
const SEAM: f32 = 0.014;
/// Points of the cover across, and with one more at each end, so that a place
/// between two never lacks one of them.
const SIDE: usize = 128;
const WIDE: usize = SIDE + 2;
/// Steps of a color, as the cover is kept here.
const DEEP: usize = 1024;

struct Frame {
    /// Where the mirrors meet.
    middle: V2,
    mirrors: [Mirror; MIRRORS],
    /// What is between each mirror and the next.
    wedges: [Wedge; MIRRORS],
    cover: Vec<[u16; 4]>,
    /// Each step of a color as light, as strong as the cover is shown.
    light: Vec<f32>,
    /// How much of the light comes through, which is less further out.
    glass: Soft<f32>,
}

struct Mirror {
    /// Which way it goes from the middle.
    way: V2,
    /// How far along a row it is from under the middle, for each unit down.
    along: f32,
    /// Either side of the seam.
    seam: [Edge; 2],
}

/// How far across the cover, and how far down it, one goes for each unit of
/// the screen across and down.
#[derive(Clone, Copy)]
struct Wedge {
    across: V2,
    down: V2,
    from: V2,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // About the middle of the left half, and nearer the cover where one
    // stands on the page.
    let middle = v2(LX + 40.0, WY).mix(v2(s.art[0], s.art[1]), 0.6 * s.mv[0]) - 0.3 * s.pan;
    let ways: [V2; MIRRORS] = std::array::from_fn(|n| {
        let a = n as f32 * (TAU / MIRRORS as f32) - t * 0.085;
        v2(a.cos(), a.sin())
    });
    let mirrors = ways.map(|way| {
        let side = v2(-way.y, way.x);
        Mirror { way, along: way.x / way.y, seam: [Edge::new(middle, way * SEAM + side), Edge::new(middle, way * SEAM - side)] }
    });
    let (sin, cos) = (s.own(2.0).x - t * 0.06).sin_cos();
    let from = 0.5 + 0.22 * v2((t * 0.083 + s.own(3.0).x).sin(), (t * 0.101).cos());
    let wedges = std::array::from_fn(|n| {
        // Every other one is the other way round: both begin at the same
        // mirror and go away from it.
        let (way, side) = if n % 2 == 0 { (ways[(n + 1) % MIRRORS], 1.0) } else { (ways[n], -1.0) };
        let side = side * v2(way.y, -way.x);
        Wedge { across: (cos * way - sin * side) / 400.0, down: (sin * way + cos * side) / 400.0, from }
    });
    let (now, was, k) = (s.sleeve, s.sleeve_was, s.cover_look[1]);
    let point = |at: usize| {
        let c = now.px.get(at).copied().unwrap_or_default();
        let c = if k < 0.999 { was.px.get(at).copied().unwrap_or_default().mix(c, k) } else { c };
        let step = |v: f32| (clamp(v, 0.0, 1.0) * (DEEP - 1) as f32 + 0.5) as u16;
        [step(c.x), step(c.y), step(c.z), 0]
    };
    let inside = |v: usize| v.clamp(1, SIDE) - 1;
    let cover = (0..WIDE * WIDE).map(|n| point(inside(n / WIDE) * SIDE + inside(n % WIDE))).collect();
    let strong = s.cover_look[0] * (1.0 + 0.5 * s.mv[3]);
    let light = (0..DEEP).map(|n| (n as f32 / (DEEP - 1) as f32).powf(2.2) * strong).collect();
    let glass = Soft::new(s, s2(12.0), |p| 0.5 + 0.5 * (-(p - middle).length() / 560.0).exp());
    prepared(Frame { middle, mirrors, wedges, cover, light, glass })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let many = strip.col.len();
    let mut glass = vec![0.0f32; many];
    frame.glass.along(strip.y, strip.x, strip.step, many, |i, v| glass[i] = v);
    // (Never quite level with the middle, where every mirror is.)
    let down = strip.y - frame.middle.y;
    let down = if down.abs() < 0.001 { 0.001 } else { down };

    // Where two mirrors meet, a seam a little darker than the glass.
    for mirror in &frame.mirrors {
        let mut seam = Stretch { from: -1.0e4, to: 1.0e4 };
        for edge in &mirror.seam {
            seam.past(edge, edge.on(strip.y));
        }
        for i in strip.within(seam.from, seam.to) {
            let d = v2(strip.at(i) - frame.middle.x, down);
            let off = (d.x * mirror.way.y - d.y * mirror.way.x).abs() / max(d.dot(mirror.way), 0.001);
            glass[i] *= 0.84 + 0.16 * smoothstep(0.0, SEAM, off);
        }
    }

    // The mirrors it meets, from left to right.
    let mut met = [(0.0f32, 0usize); MIRRORS];
    let mut many_met = 0;
    for (n, mirror) in frame.mirrors.iter().enumerate() {
        if mirror.way.y * down > 0.0 {
            let x = frame.middle.x + down * mirror.along;
            let at = met[..many_met].partition_point(|(other, _)| *other < x);
            met.copy_within(at..many_met, at + 1);
            met[at] = (x, n);
            many_met += 1;
        }
    }
    // Under the middle, going right is going back round, from what is after a
    // mirror to what is before it; over it, on.
    let (left, right) = if down > 0.0 { (0, MIRRORS - 1) } else { (MIRRORS - 1, 0) };
    let mut from = 0;
    let mut wedge = (met[0].1 + left) % MIRRORS;
    for n in 0..=many_met {
        let to = if n < many_met { strip.from(met[n].0) } else { many };
        if to > from {
            let start = v2(strip.at(from) - frame.middle.x, down);
            frame.walk(&frame.wedges[wedge], start, strip.step, s.c[0], &mut strip.col[from..to], &glass[from..to]);
            from = to;
        }
        wedge = (met[n.min(MIRRORS - 1)].1 + right) % MIRRORS;
    }
    strip.finish(s, row);
}

impl Frame {
    /// A piece of a row over the cover, which is mirrored past its edges.
    #[inline(always)]
    fn walk(&self, wedge: &Wedge, start: V2, step: f32, ground: V3, cols: &mut [V3], glass: &[f32]) {
        // Places on the cover in whole numbers, 65536 to a point of it. There
        // and back is twice its width, and so is what is kept of them.
        const ONE: f32 = 65536.0;
        const BACK: u32 = (2 * SIDE as u32) << 16;
        let whole = |v: f32| (v * (SIDE as f32 * ONE)) as i32 as u32;
        let (mut u, mut v) = (whole(start.dot(wedge.across) + wedge.from.x), whole(start.dot(wedge.down) + wedge.from.y));
        let (on_u, on_v) = (whole(step * wedge.across.x), whole(step * wedge.down.x));
        let light: &[f32; DEEP] = self.light[..].try_into().unwrap_or(&[0.0; DEEP]);
        for (col, glass) in cols.iter_mut().zip(glass) {
            // (From the middle of its first point, and one is there before it.)
            let there = |at: u32| {
                let at = at & (BACK - 1);
                (if at >= BACK / 2 { BACK - 1 - at } else { at }) + (1 << 15)
            };
            let (x, y) = (there(u), there(v));
            let (part_x, part_y) = ((x >> 8) & 255, (y >> 8) & 255);
            let at = (y >> 16) as usize * WIDE + (x >> 16) as usize;
            let four = &self.cover[at..at + WIDE + 2];
            let both = part_x * part_y;
            let shares = [65536 + both - (part_x << 8) - (part_y << 8), (part_x << 8) - both, (part_y << 8) - both, both];
            let of = |n: usize| {
                let sum = four[0][n] as u32 * shares[0] + four[1][n] as u32 * shares[1] + four[WIDE][n] as u32 * shares[2] + four[WIDE + 1][n] as u32 * shares[3];
                light[(sum >> 16) as usize & (DEEP - 1)]
            };
            *col = ground + v3(of(0), of(1), of(2)) * *glass;
            (u, v) = (u.wrapping_add(on_u), v.wrapping_add(on_v));
        }
    }
}
