// SPDX-License-Identifier: AGPL-3.0-only

//! Blocks: a floor of square blocks seen from a corner, each going up and
//! down by itself as a slow swell passes under them, the tallest taking on
//! color.
//!
//! Every block is worked out once a frame. A row is gone along half a block
//! at a time: within that width the edges of all blocks are straight, so the
//! blocks from the front back leave each other plain stretches to paint.

use crate::glsl::*;
use crate::paint::Strip;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Half a block's width on the screen, and half its depth.
const HALF: f32 = 26.0;
const DEEP: f32 = 13.0;
/// How high one can stand.
const TALL: f32 = 55.0;

struct Block {
    /// The height on the screen of the middle of its top.
    y: f32,
    /// Its top, the near edge of that, and its sides, to the left and right.
    top: V3,
    rim: V3,
    sides: [V3; 2],
    /// How much a taller one beside it, toward the light, takes from its top.
    shade: f32,
}

/// The blocks, in rows from the back to the front. In every other row they
/// stand half a block aside, so a place across is told in half blocks.
struct Frame {
    slid: V2,
    first: (i32, i32),
    across: i32,
    blocks: Vec<Block>,
}

/// How high the block at a place of the floor stands.
fn high(c: V2, t: f32) -> f32 {
    let w = (0.29 * c.x + t * 0.55 + 1.4 * (0.13 * c.y - t * 0.11).fsin()).fsin() + (0.23 * c.y - t * 0.43 + 0.17 * c.x).fsin();
    let w = w + 0.9 * (0.47 * (c - v2(3.0, 9.0)).length() - t * 0.8).fsin();
    40.0 * (0.5 + 0.5 * (1.2 * w / (1.0 + 0.36 * w.abs())).fsin()) + 15.0 * hash2(c)
}

pub fn prepare(s: &Stage) -> Prep {
    let slid = 0.4 * s.pan;
    let (low, high_) = (s.to_sonora(0.0, 0.0) + slid, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + slid);
    // From half a block before the screen to one past it, and from the row
    // whose foot is the last to show at the top to the first below the foot.
    let first = (floor((low.y - TALL - DEEP) / DEEP) as i32, floor(low.x / HALF) as i32 - 1);
    let last = (floor((high_.y + TALL) / DEEP) as i32 + 2, floor(high_.x / HALF) as i32 + 2);
    let across = (last.1 - first.1) / 2 + 1;
    let place = |row: i32, n: i32| {
        // The one of two half blocks that is this row's.
        let d = first.1 + 2 * n + ((first.1 + row) & 1);
        v2(0.5 * (row + d) as f32, 0.5 * (row - d) as f32)
    };
    let mut blocks = Vec::with_capacity(((last.0 - first.0 + 1) * across) as usize);
    for row in first.0..=last.0 {
        for n in 0..across {
            let c = place(row, n);
            let h = high(c, s.time);
            let tall = h * (1.0 / TALL);
            let strong = if hash2(c + 3.0) >= 0.45 { 0.9 * smoothstep(0.45, 0.95, tall) } else { 0.0 };
            let paint = s.c[0].mix(s.c[2].mix(s.c[3], hash2(c + 7.0)), strong);
            let over = max(high(c - v2(1.0, 0.0), s.time) - h, 0.0);
            blocks.push(Block {
                y: row as f32 * DEEP - h - slid.y,
                top: paint * (0.93 + 0.07 * tall),
                rim: paint * 0.9,
                sides: [paint * s.c[1] * 0.92, paint * s.c[4] * 1.05],
                shade: 0.32 * min(over * (1.0 / 16.0), 1.0),
            });
        }
    }
    prepared(Frame { slid, first, across, blocks })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let y = strip.y;
    let front = floor((y + frame.slid.y + TALL + 1.0) * (1.0 / DEEP)) as i32 + 1;
    let half = |x: f32| floor((x + frame.slid.x) * (1.0 / HALF)) as i32;
    for half in half(strip.x)..=half(strip.at(strip.col.len() - 1)) {
        let start = half as f32 * HALF - frame.slid.x;
        // What is not painted yet, from 0 to 1 across this half block.
        let (mut from, mut to) = (0.0, 1.0);
        for row in (frame.first.0..=front).rev() {
            // Its middle is at the start of this half, or at the end.
            let starts = (half + row) & 1 == 0;
            let across = if starts { half } else { half + 1 };
            let block = &frame.blocks[((row - frame.first.0) * frame.across + ((across - frame.first.1) >> 1)) as usize];
            let down = (y - block.y) * (1.0 / DEEP);
            if down <= -1.0 {
                continue;
            }
            let reach = 1.0 + min(down, 0.0);
            if starts {
                block.row(&mut strip, start, true, (from, min(to, reach)), down);
                from = max(from, reach);
            } else {
                block.row(&mut strip, start, false, (max(from, 1.0 - reach), to), down);
                to = min(to, 1.0 - reach);
            }
            if from >= to {
                break;
            }
        }
    }
    strip.finish(s, row);
}

impl Block {
    /// A stretch of a row across half of it, from `start` on: the half to the
    /// right of its middle if that is where it `starts`. `down` is how far
    /// below the middle of its top the row is, in half its depth.
    #[inline(always)]
    fn row(&self, strip: &mut Strip, start: f32, starts: bool, (from, to): (f32, f32), down: f32) {
        if from >= to {
            return;
        }
        // How far from its middle a place is, which goes one way along here.
        let aside = |x: f32| { let part = (x - start) * (1.0 / HALF); if starts { part } else { 1.0 - part } };
        let on = strip.step * if starts { 1.0 / HALF } else { -1.0 / HALF };
        let place = |part: f32| start + part * HALF;
        // Its top ends this far from the middle, and has a bevel before that.
        let end = 1.0 - down.abs();
        let bevel = max(end - 0.1, 0.0);
        let cut = |aside: f32| clamp(if starts { aside } else { 1.0 - aside }, from, to);
        let stretch = |a: f32, b: f32| if starts { (cut(a), cut(b)) } else { (cut(b), cut(a)) };

        // The part of its top that is plain, but for a neighbor's shade.
        let shade = |aside: f32| {
            let along = 1.0 + 0.5 * down + if starts { 0.5 * aside } else { -0.5 * aside };
            1.0 - self.shade * smoothstep(1.2, -0.4, along)
        };
        let (a, b) = stretch(0.0, bevel);
        let plain = strip.within(place(a), place(b));
        if self.shade > 0.0 {
            let mut at = aside(strip.at(plain.start));
            for col in &mut strip.col[plain] {
                *col = self.top * shade(at);
                at += on;
            }
        } else {
            strip.col[plain].fill(self.top);
        }
        // The bevel, which catches the light on the two far sides.
        let (a, b) = stretch(bevel, end);
        let pixels = strip.within(place(a), place(b));
        let rim = if down < 0.0 { s3(1.0) } else { self.rim };
        let mut at = aside(strip.at(pixels.start));
        for col in &mut strip.col[pixels] {
            *col = self.top.mix(rim, 0.55 * smoothstep(0.9, 0.97, at + down.abs())) * shade(at);
            at += on;
        }
        if down <= 0.0 {
            return;
        }
        // Its side, darker toward its foot, where less light comes down
        // between the blocks.
        let (a, b) = stretch(end, 1.0);
        let pixels = strip.within(place(a), place(b));
        let side = self.sides[usize::from(starts)];
        let mut below = DEEP * (down - 1.0 + aside(strip.at(pixels.start)));
        for col in &mut strip.col[pixels] {
            let dark = side * (1.0 - 0.42 * clamp(below * (1.0 / 40.0), 0.0, 1.0));
            *col = if below < 1.5 { dark.mix(s3(1.0), 0.28 * smoothstep(1.5, 0.0, below)) } else { dark };
            below += DEEP * on;
        }
    }
}
