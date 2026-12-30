// SPDX-License-Identifier: AGPL-3.0-only

//! How much of the battery a style uses, at the foot of the left column where
//! styles are chosen: a ring in five parts about a bolt, and a word beside it.
//! A style that stands still uses the least there is, and none of the ring is
//! lit. For one that moves, each lit part is a tenth of a charge that it takes
//! from what a still one would have, as measured on the player
//! (`Profile::battery_use`) at the Maximum Frame Rate chosen.

use std::f32::consts::TAU;

use crate::device::Profile;
use crate::draw::DrawList;
use crate::strings::Key;
use crate::style::Style;
use crate::text::{Fonts, GlyphBitmap, TextStyle};
use crate::view::{screen_h, SIDE_TEXT};

const PARTS: usize = 5;
const WORDS: [Key; PARTS + 1] = [Key::BatteryLowest, Key::BatteryVeryLow, Key::LevelLow, Key::LevelMedium, Key::LevelHigh, Key::BatteryVeryHigh];

/// The square the ring is drawn in, in pixels, and the ring's middle there.
const SIDE: u32 = 42;
const MIDDLE: (f32, f32) = (20.8, 21.0);
const RADIUS: f32 = 17.4;
const LINE: f32 = 4.8;
/// How much of a turn the line of each part runs, not counting its round ends.
const RUN: f32 = 0.122;
/// The bolt, about its middle: a height of twelve is this many pixels.
const BOLT: [(f32, f32); 6] = [(1.2, -6.0), (-3.6, 0.9), (-0.5, 0.9), (-1.2, 6.0), (3.6, -1.1), (0.5, -1.1)];
const BOLT_HEIGHT: f32 = 15.0;
/// How far the ring reaches up from the screen's foot, and how much is left
/// clear over it.
const UP: f32 = 70.0;
const CLEAR: f32 = 10.0;
/// Where the words begin, from the column's edge, and how wide they may be.
const WORDS_AT: f32 = 50.0;
const WORDS_WIDE: f32 = 113.0;

/// How many parts of the ring a style lights; None where nobody knows.
pub(crate) fn level(player: &Profile, style: &Style, frame_rate: u8) -> Option<usize> {
    if style.motion.is_none() {
        return (!player.battery_use.is_empty()).then_some(0);
    }
    let rate = [60, 30].iter().position(|rate| frame_rate >= *rate).unwrap_or(2);
    let (_, figures) = player.battery_use.iter().find(|(id, _)| *id == style.id)?;
    Some((usize::from(figures[rate]) / 10 + 1).min(PARTS))
}

/// Draw it in the column that begins at `left`, if what is there ends high
/// enough, at `top`.
pub(crate) fn draw(list: &mut DrawList, fonts: &mut Fonts, style: &Style, say: impl Fn(Key) -> &'static str, level: usize, (left, top): (f32, f32)) {
    let up = screen_h() - UP;
    if top + CLEAR > up {
        return;
    }
    let corner = (left as i32 - 1, up as i32);
    for part in 0..PARTS {
        let color = if part < level { style.accent } else { style.ink.alpha(0.24) };
        fonts.draw_mark(list, part as u16, corner, color, || shape(|x, y| part_covers(part, x, y)));
    }
    fonts.draw_mark(list, PARTS as u16, corner, style.ink, || shape(bolt_covers));
    let mut words = |text: &str, size: f32, alpha: f32, down: f32| {
        let mut words = TextStyle { size, weight: 400, color: style.ink.alpha(alpha) };
        let wide = fonts.width(text, words);
        words.size *= (WORDS_WIDE / wide).min(1.0);
        fonts.draw(list, text, left + WORDS_AT, up + down, words);
    };
    words(say(Key::BatteryUse), 12.5 * SIDE_TEXT, style.dim.max(0.88), 16.0);
    words(say(WORDS[level]), 22.0 * 0.8, 1.0, 38.0);
}

/// A drawing in the square, from how much of each of its pixels is covered.
fn shape(covers: impl Fn(f32, f32) -> f32) -> GlyphBitmap {
    let at = |i: u32| covers((i % SIDE) as f32 + 0.5 - MIDDLE.0, (i / SIDE) as f32 + 0.5 - MIDDLE.1);
    GlyphBitmap { w: SIDE, h: SIDE, data: (0..SIDE * SIDE).map(|i| (at(i) * 255.0).round() as u8).collect() }
}

/// How much of the pixel in this place from the ring's middle is in this part
/// of the ring, of which there are five, clockwise from the top.
fn part_covers(part: usize, x: f32, y: f32) -> f32 {
    let from = (part as f32 + 0.5) / PARTS as f32 - RUN / 2.0;
    let turn = (x.atan2(-y) / TAU).rem_euclid(1.0);
    let off = if (from..=from + RUN).contains(&turn) {
        (x.hypot(y) - RADIUS).abs()
    } else {
        let end = |turn: f32| (x - RADIUS * (turn * TAU).sin()).hypot(y + RADIUS * (turn * TAU).cos());
        end(from).min(end(from + RUN))
    };
    (LINE / 2.0 - off + 0.5).clamp(0.0, 1.0)
}

/// The same of the bolt, counted at some points of the pixel.
fn bolt_covers(x: f32, y: f32) -> f32 {
    const EACH: usize = 6;
    let scale = 12.0 / BOLT_HEIGHT;
    let inside = |x: f32, y: f32| {
        let edges = BOLT.iter().zip(BOLT.iter().cycle().skip(1));
        edges.filter(|((ax, ay), (bx, by))| (*ay > y) != (*by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax)).count() % 2 == 1
    };
    let point = |i: usize| (i as f32 + 0.5) / EACH as f32 - 0.5;
    let points = (0..EACH * EACH).filter(|i| inside((x + point(i % EACH)) * scale, (y + point(i / EACH)) * scale));
    points.count() as f32 / (EACH * EACH) as f32
}
