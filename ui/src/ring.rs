// SPDX-License-Identifier: AGPL-3.0-only

//! Home on a ring, as CR300 has it (its Home.jsx and the `.c3-orbit` rules
//! in cr300.css): every room that plays by itself, and every group of
//! rooms that play together, is a mark on a ring round the cover of what
//! the one in view is playing, and the same rooms are the list beside it.
//! The wheel turns both at once: the list brings the next room to the
//! line, and the ring turns so that room's mark stands at its right, level
//! with it. A room that is playing glows; rooms grouped are one long mark,
//! a bead for each. After the rooms come the things of the whole house,
//! each a mark with its picture kept upright.
//!
//! Sizes are CR300's, at four fifths (its 450 points high to this
//! layout's 360).

use std::collections::HashMap;

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::image::{Image, ImageId, Images};
use crate::style::Style;

/// CR300's points to the layout's pixels.
const S: f32 = 0.8;
/// The ring of one ring, and the two of two (S1 inside, S2 outside).
pub const RING: f32 = 128.0 * S;
pub const RING_IN: f32 = 116.0 * S;
pub const RING_OUT: f32 = 141.0 * S;
/// The volume gauge inside the ring, and with two rings.
const GAUGE: f32 = 104.0 * S;
const GAUGE_IN: f32 = 96.0 * S;
const GAUGE_WIDTH: f32 = 3.0 * S;
/// The gauge runs from seven o'clock round to five.
const GAUGE_FROM: f32 = 130.0;
const GAUGE_SWEEP: f32 = 280.0;
/// A room's mark, at rest and with the wheel on it; smaller with two rings.
const MARK: f32 = 13.0 * S;
const MARK_ON: f32 = 19.0 * S;
const MARK_SPLIT: f32 = 11.0 * S;
const MARK_ON_SPLIT: f32 = 16.0 * S;
const BEAD: f32 = 2.2 * S;
/// Grouped rooms: their mark's length, by how many rooms there are.
const BEAD_STEP: f32 = 7.0;
const HALO: f32 = 16.0 * S;
const HALO_TIME: f32 = 2.4;
/// How far it grows from one drawing of it to the next, as a share of all it
/// grows: a third of a pixel, which can't be seen.
const HALO_STEP: f32 = 1.0 / (3.0 * 1.1 * HALO);
/// The cover in the middle, and with two rings.
pub const COVER: f32 = 148.0 * S;
pub const COVER_SPLIT: f32 = 132.0 * S;
/// From the mark at the ring's right, this far out, the lead to the row.
const LEAD_GAP: f32 = 16.0 * S;
/// How long the ring takes to turn to a new mark.
const TURN_TIME: f32 = 0.46;
/// The marks' gray, the cover's empty ground and its picture's color
/// (CR300's `--c3-node`, `--c3-cover`, `--c3-glyph`).
pub(crate) const NODE: Color = Color::rgb(0x6a6b72);

const GAUGE_ID: ImageId = 0x484f_4d45_0000_0000;
const GLYPH_ID: ImageId = 0x484f_4d45_0001_0000;

/// One of CR300's glyphs, drawn when the interface was built.
pub struct Glyph {
    pub name: &'static str,
    pub size: u32,
    pub coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/glyphs.rs"));

/// The glyph of this name drawn nearest `size` pixels.
/// One of the glyphs, at the size built nearest `size`, centered on
/// (`cx`, `cy`).
pub(crate) fn draw_glyph(list: &mut DrawList, name: &str, size: f32, cx: f32, cy: f32) {
    if let Some((index, g)) = glyph(name, size).and_then(|g| GLYPHS.iter().position(|o| std::ptr::eq(o, g)).map(|i| (i, g))) {
        let s = g.size as f32;
        list.image(Rect::new((cx - s / 2.0).round(), (cy - s / 2.0).round(), s, s), GLYPH_ID + index as ImageId, 1.0);
    }
}

fn glyph(name: &str, size: f32) -> Option<&'static Glyph> {
    GLYPHS.iter().filter(|g| g.name == name).min_by(|a, b| (a.size as f32 - size).abs().total_cmp(&(b.size as f32 - size).abs()))
}

/// A mark on a ring.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The room's coordinator, or the name of a thing of the whole house.
    pub key: String,
    /// How many rooms play together here; 0 for a thing of the house.
    pub rooms: usize,
    pub playing: bool,
    /// A thing of the house: the glyph drawn on it.
    pub glyph: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RingOf {
    pub id: &'static str,
    pub radius: f32,
    pub marks: Vec<Mark>,
}

/// What is in the middle of the ring.
pub enum Middle {
    /// The cover, here.
    Cover(ImageId),
    /// The cover, not here yet, or none: a note.
    Note,
    Tv,
    /// A thing of the house: its glyph.
    Glyph(&'static str),
}

/// What the ring shows, as the app knows it.
pub struct View {
    pub rings: Vec<RingOf>,
    /// The mark in view: the wheel's row.
    pub shown: String,
    pub middle: Middle,
    /// The volume of the room in view, 0 to 100, and whether it is muted.
    pub level: Option<(i32, bool)>,
}

impl View {
    pub fn split(&self) -> bool {
        self.rings.len() > 1
    }
}

fn step(n: usize) -> f32 {
    360.0 / n.max(3) as f32
}

/// CSS's `cubic-bezier(0.25, 0.9, 0.3, 1)`, the ring's turn.
fn turn_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if at(0.25, 0.3, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(0.9, 1.0, (lo + hi) / 2.0)
}

#[derive(Clone, Copy, Debug)]
struct Turn {
    n: usize,
    /// Where it is going, and where it set out from and how long ago.
    to: f32,
    from: f32,
    age: f32,
}

impl Turn {
    fn now(&self) -> f32 {
        self.from + (self.to - self.from) * turn_ease(self.age / TURN_TIME)
    }
}

/// The ring's state between frames: how far each ring is turned, the
/// halo's clock, and what the gauge's picture was drawn for.
#[derive(Default)]
pub struct Home {
    turns: HashMap<&'static str, Turn>,
    halo: f32,
    halo_drawn: f32,
    gauge_for: Option<(i32, bool, u32, u32, u32)>,
    glyphs_for: HashMap<(&'static str, u32), u32>,
}

impl Home {
    /// Turn the rings to the mark in view (CR300's ringAngles): the ring
    /// holding it turns so it stands at its right, a step for each mark,
    /// the short way round; with two rings the other turns as many of its
    /// own steps the other way. True while anything moves.
    pub fn follow(&mut self, view: &View, dt: f32) -> bool {
        self.halo = (self.halo + dt) % HALO_TIME;
        let mut moving = false;
        for turn in self.turns.values_mut() {
            turn.age += dt;
            moving |= turn.age < TURN_TIME;
        }
        let mut steps = 0.0;
        let mut moved = "";
        for ring in &view.rings {
            let n = ring.marks.len().max(1);
            let found = ring.marks.iter().position(|m| m.key == view.shown);
            let Some(was) = self.turns.get(ring.id).copied().filter(|t| t.n == n) else {
                let angle = -(found.unwrap_or(0) as f32) * step(n);
                self.turns.insert(ring.id, Turn { n, to: angle, from: angle, age: TURN_TIME });
                continue;
            };
            let Some(found) = found else { continue };
            let mut by = (-(found as f32) * step(n) - was.to) % 360.0;
            if by > 180.0 {
                by -= 360.0;
            }
            if by <= -180.0 {
                by += 360.0;
            }
            if by.abs() < 0.01 {
                continue;
            }
            self.turns.insert(ring.id, Turn { n, to: was.to + by, from: was.now(), age: 0.0 });
            steps = (by / step(n)).round();
            if steps == 0.0 {
                steps = by.signum();
            }
            moved = ring.id;
            moving = true;
        }
        if !moved.is_empty() && view.rings.len() > 1 {
            for ring in &view.rings {
                if ring.id == moved {
                    continue;
                }
                if let Some(was) = self.turns.get(ring.id).copied() {
                    self.turns.insert(ring.id, Turn { n: was.n, to: was.to - steps * step(was.n), from: was.now(), age: 0.0 });
                }
            }
        }
        moving
    }

    /// Seconds until the halo has grown enough to be drawn again, if one
    /// pulses.
    pub fn halo_due(&self, view: &View) -> Option<f32> {
        if !view.rings.iter().any(|r| r.marks.iter().any(|m| m.playing && m.glyph.is_none())) {
            return None;
        }
        let (now, was) = (self.halo / HALO_TIME, self.halo_drawn / HALO_TIME);
        // Begun again since.
        if now < was {
            return Some(0.0);
        }
        let left = (1.0 - was) * (1.0 - was) - HALO_STEP;
        Some((1.0 - left.max(0.0).sqrt() - now).max(0.0) * HALO_TIME)
    }

    /// The screen is drawn with the halo as it is.
    pub fn drawn(&mut self) {
        self.halo_drawn = self.halo;
    }

    /// Whether a ring is still turning.
    pub fn turning(&self) -> bool {
        self.turns.values().any(|t| t.age < TURN_TIME)
    }

    fn angle(&self, id: &str) -> f32 {
        self.turns.get(id).map_or(0.0, Turn::now)
    }

    /// Ready the pictures the ring draws with: the gauge for this level
    /// and style, and the glyphs in their colors.
    pub fn prepare(&mut self, view: &View, style: &Style, images: &mut Images) {
        let radius = if view.split() { GAUGE_IN } else { GAUGE };
        let (level, muted) = view.level.unwrap_or((0, false));
        let key = (level, muted, style.ink.hex(), style.accent.hex(), radius.to_bits());
        if self.gauge_for != Some(key) || !images.contains(GAUGE_ID) {
            images.insert(GAUGE_ID, gauge(radius, view.level.map(|(l, m)| (l, m)), style));
            self.gauge_for = Some(key);
        }
        for (i, g) in GLYPHS.iter().enumerate() {
            // A glyph on a mark is cut out of it in the ground; in the
            // middle it is drawn faint in the ink.
            let color = if g.size <= 12 { style.ground_top } else { style.ink.alpha(0.22) };
            let id = GLYPH_ID + i as ImageId;
            let key = (g.name, g.size);
            let want = color.hex() ^ ((color.a * 255.0) as u32) << 24;
            if self.glyphs_for.get(&key) != Some(&want) || !images.contains(id) {
                let mut rgba = Vec::with_capacity(g.coverage.len() * 4);
                for &a in g.coverage {
                    rgba.extend_from_slice(&[byte(color.r), byte(color.g), byte(color.b), byte(a as f32 / 255.0 * color.a)]);
                }
                images.insert(id, Image { w: g.size, h: g.size, rgba });
                self.glyphs_for.insert(key, want);
            }
        }
    }

    /// Draw the ring about (cx, cy); `lead_to` is where the list's line
    /// begins, which the lead runs to.
    pub fn draw(&self, list: &mut DrawList, view: &View, style: &Style, images: &Images, cx: f32, cy: f32, lead_to: f32) {
        let split = view.split();
        let polar = |r: f32, deg: f32| {
            let a = deg.to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        };
        // The gauge, with the level of the room in view.
        if let Some(gauge) = images.get(GAUGE_ID) {
            let side = gauge.w as f32;
            list.image(Rect::new(cx - side / 2.0, cy - side / 2.0, side, side), GAUGE_ID, 1.0);
        }
        // From the mark at the ring's right to the row on the line.
        let reach = view.rings.iter().find(|r| r.marks.iter().any(|m| m.key == view.shown)).map_or(view.rings.first().map_or(RING, |r| r.radius), |r| r.radius);
        if !view.shown.is_empty() {
            let mut x = cx + reach + LEAD_GAP;
            let dash = Color { a: 0.3, ..style.ink };
            while x + 1.6 * S <= lead_to {
                list.fill(Rect::new(x, cy - 0.6, 1.6 * S + 1.2, 1.2), 0.6, dash);
                x += 7.0 * S;
            }
        }
        let (mark, mark_on) = if split { (MARK_SPLIT, MARK_ON_SPLIT) } else { (MARK, MARK_ON) };
        for ring in &view.rings {
            let r = ring.radius;
            list.stroke(Rect::new(cx - r - 0.75, cy - r - 0.75, 2.0 * r + 1.5, 2.0 * r + 1.5), r + 0.75, 1.5 * S, style.ink.alpha(0.13));
            let n = ring.marks.len().max(1);
            let found = ring.marks.iter().position(|m| m.key == view.shown);
            // Of two rings, the one whose marks are not in view rests half
            // a step round, so none of its own stands beside the one in view.
            let turned = self.angle(ring.id) + if found.is_none() && split { step(n) / 2.0 } else { 0.0 };
            for (i, m) in ring.marks.iter().enumerate() {
                let on = Some(i) == found;
                let mid = i as f32 * step(n) + turned;
                let (x, y) = polar(r, mid);
                if let Some(name) = m.glyph {
                    let size = if on { mark_on } else { mark };
                    let plate = if on { style.ink } else { NODE };
                    list.fill(Rect::new(x - size / 2.0, y - size / 2.0, size, size), size / 2.0, plate);
                    if let Some((index, g)) = glyph(name, size * 0.74).and_then(|g| GLYPHS.iter().position(|o| std::ptr::eq(o, g)).map(|i| (i, g))) {
                        let side = g.size as f32;
                        list.image(Rect::new((x - side / 2.0).round(), (y - side / 2.0).round(), side, side), GLYPH_ID + index as ImageId, 1.0);
                    }
                    continue;
                }
                if m.playing {
                    // The halo: a ring of light that grows and fades.
                    let t = self.halo / HALO_TIME;
                    let k = 1.0 - (1.0 - t) * (1.0 - t);
                    let size = HALO * (0.5 + 1.1 * k);
                    list.fill(Rect::new(x - size, y - size, 2.0 * size, 2.0 * size), size, style.accent.alpha(0.45 * (1.0 - k)));
                }
                let width = if on { mark_on } else { mark };
                let color = match (on, m.playing) {
                    (_, true) => style.accent,
                    (true, false) => style.ink,
                    _ => NODE,
                };
                if on && m.playing {
                    list.disc(x, y, width * 1.3, style.accent.alpha(0.45));
                }
                let count = m.rooms.max(1);
                // Rooms grouped: one mark as long as its beads, a bead to a
                // room, laid along the ring.
                let span = (step(n) * 0.7).min((count - 1) as f32 * BEAD_STEP * (RING / r));
                let dots = ((span.to_radians() * r) as usize).max(0) + 1;
                for k in 0..dots {
                    let deg = mid - span / 2.0 + if dots > 1 { span * k as f32 / (dots - 1) as f32 } else { span / 2.0 };
                    let (px, py) = polar(r, deg);
                    list.fill(Rect::new(px - width / 2.0, py - width / 2.0, width, width), width / 2.0, color);
                }
                if count > 1 {
                    let beads = count.min(8);
                    let ground = style.ground_top.alpha(0.75);
                    for k in 0..beads {
                        let deg = mid - span / 2.0 + span * k as f32 / (beads - 1) as f32;
                        let (bx, by) = polar(r, deg);
                        list.fill(Rect::new(bx - BEAD, by - BEAD, 2.0 * BEAD, 2.0 * BEAD), BEAD, ground);
                    }
                }
            }
        }
        // What the room in view is playing, in the middle.
        let side = if split { COVER_SPLIT } else { COVER };
        let cover = Rect::new((cx - side / 2.0).round(), (cy - side / 2.0).round(), side.round(), side.round());
        let glyph_middle = |list: &mut DrawList, name: &str, size: f32| {
            if let Some((index, g)) = glyph(name, size).and_then(|g| GLYPHS.iter().position(|o| std::ptr::eq(o, g)).map(|i| (i, g))) {
                let s = g.size as f32;
                list.image(Rect::new((cx - s / 2.0).round(), (cy - s / 2.0).round(), s, s), GLYPH_ID + index as ImageId, 1.0);
            }
        };
        match view.middle {
            Middle::Cover(id) => {
                let (iw, ih) = images.get(id).map_or((1.0, 1.0), |i| (i.w as f32, i.h as f32));
                let scale = (cover.w / iw).min(cover.h / ih);
                let (w, h) = ((iw * scale).round(), (ih * scale).round());
                list.image(Rect::new(cover.x + ((cover.w - w) / 2.0).round(), cover.y + ((cover.h - h) / 2.0).round(), w, h), id, 1.0);
            }
            Middle::Note => {
                list.fill(cover, 8.0, style.ink.alpha(0.07));
                glyph_middle(list, "Note", 56.0 * S);
            }
            Middle::Tv => {
                list.fill(cover, 8.0, style.ink.alpha(0.07));
                glyph_middle(list, "Tv", 64.0 * S);
            }
            Middle::Glyph(name) => {
                list.fill(cover, 8.0, style.ink.alpha(0.07));
                glyph_middle(list, name, 56.0 * S);
            }
        }
    }
}

/// The gauge and, over it, the level as far as it goes, as a picture of
/// the square about the middle.
fn gauge(radius: f32, level: Option<(i32, bool)>, style: &Style) -> Image {
    let half = GAUGE_WIDTH / 2.0;
    let reach = radius + half + 2.0;
    let side = (2.0 * reach).ceil() as u32;
    let middle = side as f32 / 2.0;
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    let track = style.ink.alpha(0.09);
    let (shown, muted) = level.map_or((0.0, false), |(l, m)| ((l.clamp(0, 100) as f32) / 100.0, m));
    let lit = style.accent.alpha(if muted { 0.3 } else { 1.0 });
    // Coverage of a round-ended arc from GAUGE_FROM round `sweep` degrees.
    let arc = |dx: f32, dy: f32, r: f32, sweep: f32| -> f32 {
        if sweep <= 0.0 {
            return 0.0;
        }
        let along = (dy.atan2(dx).to_degrees() - GAUGE_FROM).rem_euclid(360.0);
        let d = if along <= sweep {
            (r - radius).abs()
        } else {
            let end = |deg: f32| {
                let a = (GAUGE_FROM + deg).to_radians();
                let (ex, ey) = (radius * a.cos(), radius * a.sin());
                ((dx - ex).powi(2) + (dy - ey).powi(2)).sqrt()
            };
            end(0.0).min(end(sweep))
        };
        (half + 0.5 - d).clamp(0.0, 1.0)
    };
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
            let r = (dx * dx + dy * dy).sqrt();
            if (r - radius).abs() > half + 1.5 {
                continue;
            }
            let under = arc(dx, dy, r, GAUGE_SWEEP) * track.a;
            let over = arc(dx, dy, r, GAUGE_SWEEP * shown) * lit.a;
            // The level over the track, straight alpha.
            let a = over + under * (1.0 - over);
            if a <= 0.0 {
                continue;
            }
            let mix = |o: f32, u: f32| (o * over + u * under * (1.0 - over)) / a;
            let at = ((y * side + x) * 4) as usize;
            rgba[at..at + 4].copy_from_slice(&[byte(mix(lit.r, track.r)), byte(mix(lit.g, track.g)), byte(mix(lit.b, track.b)), byte(a)]);
        }
    }
    Image { w: side, h: side, rgba }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize, shown: usize) -> View {
        let marks = (0..n).map(|i| Mark { key: format!("r{i}"), rooms: 1, playing: false, glyph: None }).collect();
        View { rings: vec![RingOf { id: "all", radius: RING, marks }], shown: format!("r{shown}"), middle: Middle::Note, level: None }
    }

    #[test]
    fn the_ring_turns_the_short_way_to_the_mark_in_view() {
        let mut home = Home::default();
        home.follow(&view(6, 0), 0.0);
        assert_eq!(home.angle("all"), 0.0);
        // Five steps on is one step back.
        assert!(home.follow(&view(6, 5), 0.0));
        home.follow(&view(6, 5), 1.0);
        assert!((home.angle("all") - 60.0).abs() < 0.01);
        home.follow(&view(6, 1), 1.0);
        home.follow(&view(6, 1), 1.0);
        assert!((home.angle("all") + 60.0).abs() < 0.01);
    }

    #[test]
    fn the_glyphs_were_drawn() {
        for name in ["Gear", "Note", "Tv"] {
            assert!(glyph(name, 10.0).is_some());
        }
    }
}
