// SPDX-License-Identifier: AGPL-3.0-only

//! Halftone: the cover in dots of light, larger where it is lighter, the
//! whole swelling and sinking a little.
//!
//! The dots stand in rows that lean, and each fills no more than its own
//! square. Every dot is worked out once a frame; a row goes from square to
//! square, and fills in what it crosses of the dot in each.

use crate::glsl::*;
use crate::paint::Strip;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// From one dot to the next, and how much the rows lean.
const CELL: f32 = 13.0;
const LEAN: f32 = 0.26;
/// Half of the soft edge of a dot, for one a square wide.
const SOFT: f32 = 0.07;

struct Dot {
    color: V3,
    /// How large it is: less than nothing if there is none.
    round: f32,
}

struct Frame {
    /// Where a place is among the dots: so far on for each unit across and
    /// down, from here.
    from: V2,
    across: V2,
    down: V2,
    first: (i32, i32),
    wide: usize,
    dots: Vec<Dot>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let q = |p: V2| turn(p - v2(400.0, 225.0) + 0.3 * s.pan, LEAN) / CELL;
    let from = q(V2::ZERO);
    let (across, down) = (q(v2(1.0, 0.0)) - from, q(v2(0.0, 1.0)) - from);
    let (w, h) = (s.screen.0 as f32, s.screen.1 as f32);
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(x, y)| q(s.to_sonora(x, y)));
    let (low, high) = corners.iter().fold((corners[0], corners[0]), |(low, high), c| (low.min(*c), high.max(*c)));
    let first = (floor(low.x) as i32, floor(low.y) as i32);
    let last = (floor(high.x) as i32, floor(high.y) as i32);
    let slid = 0.5 + 0.07 * v2((t * 0.09 + s.own(1.0).x).sin(), (t * 0.075).cos());
    let light = 1.2 * s.look[0] * (1.0 + 0.5 * s.mv[3]);
    // Only the dots that can be seen: the rows lean, and the corners between
    // them and the screen are empty.
    let near = s2(CELL);
    let (one, other) = (s.to_sonora(0.0, 0.0) - near, s.to_sonora(w, h) + near);
    let dot = |x: i32, y: i32| {
        let g = v2(x as f32, y as f32);
        let at = turn((g + 0.5) * CELL, -LEAN);
        let p = at + v2(400.0, 225.0) - 0.3 * s.pan;
        if p.x < one.x || p.y < one.y || p.x > other.x || p.y > other.y {
            return Dot { color: V3::ZERO, round: -1.0 };
        }
        let c = s.sleeve_ink(at / 760.0 + slid);
        let swell = 1.0 + 0.24 * (t * 0.9 + 0.4 * (g.x + g.y)).fsin();
        Dot { color: c * (light / max(max(max(c.x, c.y), c.z), 0.05)), round: 0.62 * clamp(luma(c), 0.0, 1.0).sqrt() * swell }
    };
    let dots = (first.1..=last.1).flat_map(|y| (first.0..=last.0).map(move |x| (x, y))).map(|(x, y)| dot(x, y)).collect();
    prepared(Frame { from, across, down, first, wide: (last.0 - first.0 + 1) as usize, dots })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    strip.col.fill(s.c[0]);
    let many = strip.col.len();
    let start = frame.from + frame.across * strip.x + frame.down * strip.y;
    let on = frame.across * strip.step;
    let over = v2(1.0 / on.x, 1.0 / on.y);
    // (A row goes across the squares a little up or down: `on.x` is more than
    // nothing, and `on.y` one way or the other.)
    let rises = if on.y > 0.0 { 1.0 } else { 0.0 };
    let mut i = 0;
    while i < many {
        let q = start + on * (i as f32 + 0.001);
        let g = q.floor();
        // The first pixel that is in another square.
        let to = min((g.x + 1.0 - start.x) * over.x, (g.y + rises - start.y) * over.y);
        let to = ((to as usize) + 1).clamp(i + 1, many);
        let (x, y) = (g.x as i32 - frame.first.0, g.y as i32 - frame.first.1);
        let pixels = i..to;
        i = to;
        if x < 0 || y < 0 || x as usize >= frame.wide {
            continue;
        }
        let Some(dot) = frame.dots.get(y as usize * frame.wide + x as usize).filter(|dot| dot.round > -SOFT) else { continue };
        // Where along the row it comes nearest the dot's middle, and how
        // near: what is within so much of the middle is so much either side.
        let middle = start - g - 0.5;
        let nearest = -middle.dot(on) / on.dot(on);
        let far = (middle + on * nearest).dot(middle + on * nearest);
        let half = |r: f32| if r > 0.0 && r * r > far { ((r * r - far) / on.dot(on)).sqrt() } else { -1.0 };
        let (edge, firm) = (half(dot.round + SOFT), half(dot.round - SOFT));
        if edge < 0.0 {
            continue;
        }
        let within = |half: f32| {
            let from = ((nearest - half).max(0.0).ceil() as usize).clamp(pixels.start, pixels.end);
            from..(((nearest + half).max(0.0) as usize) + 1).clamp(from, pixels.end)
        };
        let all = within(edge);
        let full = if firm < 0.0 { all.end..all.end } else { within(firm) };
        let color = s.c[0] + dot.color;
        strip.col[full.clone()].fill(color);
        for i in (all.start..full.start).chain(full.end..all.end) {
            let f = middle + on * i as f32;
            strip.col[i] = s.c[0] + dot.color * smoothstep(dot.round + SOFT, dot.round - SOFT, f.length());
        }
    }
    strip.finish(s, row);
}
