// SPDX-License-Identifier: AGPL-3.0-only

//! Text: one bundled variable font, plus fallback fonts the host supplies
//! for scripts it lacks, rasterized on demand into a glyph cache.
//!
//! Layout is left to right with kerning only. Scripts that need shaping are
//! not handled.

use std::borrow::Cow;
use std::collections::HashMap;

use ab_glyph::{point, Font, FontRef, FontVec, GlyphId, VariableFont};

use crate::color::Color;
use crate::draw::{Cmd, DrawList};

static FONT_DATA: &[u8] = include_bytes!("../assets/fonts/RobotoFlex-Variable.ttf");

/// Sizes are kept in half pixels, so a row that grows while the list turns
/// does not fill the cache with one bitmap per frame.
const SIZE_STEPS_PER_PX: f32 = 2.0;
const CACHE_LIMIT: usize = 4096;
const ELLIPSIS: char = '\u{2026}';

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    /// 0 is the bundled font; fallbacks follow in the order they were added.
    pub font: u8,
    pub glyph: u16,
    pub size_steps: u16,
    pub weight: u16,
}

/// A glyph's coverage, one byte per pixel.
pub struct GlyphBitmap {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

struct Cached {
    /// Offset from the pen position on the baseline to the bitmap's corner.
    left: i32,
    top: i32,
    bitmap: Option<GlyphBitmap>,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    /// The em size in pixels, as in CSS.
    pub size: f32,
    /// The font's weight axis, 100 to 1000.
    pub weight: u16,
    pub color: Color,
}

pub struct Fonts {
    faces: HashMap<u16, FontRef<'static>>,
    fallbacks: Vec<FontVec>,
    cache: HashMap<GlyphKey, Cached>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

/// Advance and kerning for one glyph, in pixels at `size`.
fn metrics<F: Font>(face: &F, id: GlyphId, prev: Option<GlyphId>, size: f32) -> (f32, f32) {
    let scale = size / face.units_per_em().unwrap_or(1000.0);
    let kern = prev.map_or(0.0, |p| face.kern_unscaled(p, id) * scale);
    (face.h_advance_unscaled(id) * scale, kern)
}

fn rasterize<F: Font>(face: &F, id: GlyphId, size: f32) -> Cached {
    // ab_glyph scales by ascent minus descent; convert from the em size.
    let px_scale = size * face.height_unscaled() / face.units_per_em().unwrap_or(1000.0);
    let glyph = id.with_scale_and_position(px_scale, point(0.0, 0.0));
    let Some(outline) = face.outline_glyph(glyph) else {
        return Cached { left: 0, top: 0, bitmap: None };
    };
    let bounds = outline.px_bounds();
    let w = bounds.width().ceil().max(1.0) as u32;
    let h = bounds.height().ceil().max(1.0) as u32;
    let mut data = vec![0u8; (w * h) as usize];
    outline.draw(|gx, gy, coverage| {
        if gx < w && gy < h {
            data[(gy * w + gx) as usize] = (coverage.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    Cached { left: bounds.min.x.floor() as i32, top: bounds.min.y.floor() as i32, bitmap: Some(GlyphBitmap { w, h, data }) }
}

impl Fonts {
    pub fn new() -> Fonts {
        Fonts { faces: HashMap::new(), fallbacks: Vec::new(), cache: HashMap::new() }
    }

    /// Add a font to try for characters the bundled one lacks. Returns
    /// false if the data is not a font.
    pub fn add_fallback(&mut self, data: Vec<u8>, index: u32) -> bool {
        if self.fallbacks.len() >= 250 {
            return false;
        }
        match FontVec::try_from_vec_and_index(data, index) {
            Ok(font) => {
                self.fallbacks.push(font);
                true
            }
            Err(_) => false,
        }
    }

    /// A glyph of the bundled font at `weight`. At a few weights the
    /// font's variations come out turned inside out (the letter clear, the
    /// box round it filled: "Y" at 540, "V" at 410). Such a glyph has far
    /// more or less ink than the same glyph both a step lighter and a step
    /// heavier, and the lighter is drawn in its place. One that differs
    /// from only one of them is right: the neighbor is the broken one.
    fn primary_glyph(&mut self, weight: u16, id: GlyphId, size: f32) -> Cached {
        let ink = |c: &Cached| c.bitmap.as_ref().map_or(0.0, |b| b.data.iter().map(|v| *v as f32).sum::<f32>());
        let here = rasterize(self.primary(weight), id, size);
        if weight <= 110 || weight >= 990 {
            return here;
        }
        let lighter = rasterize(self.primary(weight - 10), id, size);
        let heavier = ink(&rasterize(self.primary(weight + 10), id, size));
        let own = ink(&here);
        let apart = |other: f32| (own - other).abs() > 0.25 * own.max(other);
        if own > 0.0 && apart(ink(&lighter)) && apart(heavier) {
            lighter
        } else {
            here
        }
    }

    fn primary(&mut self, weight: u16) -> &FontRef<'static> {
        self.faces.entry(weight).or_insert_with(|| {
            let mut font = FontRef::try_from_slice(FONT_DATA).expect("the bundled font parses");
            font.set_variation(b"wght", weight as f32);
            font
        })
    }

    /// Which font draws `ch`, and its glyph there.
    fn resolve(&mut self, ch: char, weight: u16) -> (u8, GlyphId) {
        let id = self.primary(weight).glyph_id(ch);
        if id.0 != 0 {
            return (0, id);
        }
        for (i, font) in self.fallbacks.iter().enumerate() {
            let id = font.glyph_id(ch);
            if id.0 != 0 {
                return (i as u8 + 1, id);
            }
        }
        (0, id)
    }

    /// Advance and kerning of a glyph. Kerning only applies within a font.
    fn measure(&mut self, font: u8, id: GlyphId, prev: Option<(u8, GlyphId)>, size: f32, weight: u16) -> (f32, f32) {
        let prev = prev.filter(|p| p.0 == font).map(|p| p.1);
        match font {
            0 => metrics(self.primary(weight), id, prev, size),
            n => metrics(&self.fallbacks[n as usize - 1], id, prev, size),
        }
    }

    /// The glyph's bitmap, if it has ink and is in the cache.
    pub fn bitmap(&self, key: GlyphKey) -> Option<&GlyphBitmap> {
        self.cache.get(&key).and_then(|c| c.bitmap.as_ref())
    }

    /// Drop every cached bitmap if there are too many. Call between
    /// frames, never while a draw list that names cached glyphs is still
    /// to be drawn.
    pub fn trim(&mut self) {
        if self.cache.len() > CACHE_LIMIT {
            self.cache.clear();
        }
    }

    pub fn width(&mut self, text: &str, style: TextStyle) -> f32 {
        let (size, _) = snap(style.size);
        let mut x = 0.0;
        let mut prev = None;
        for ch in text.chars() {
            let (font, id) = self.resolve(ch, style.weight);
            let (advance, kern) = self.measure(font, id, prev, size, style.weight);
            x += kern + advance;
            prev = Some((font, id));
        }
        x
    }

    /// The text, cut short with an ellipsis if it is wider than `max`.
    pub fn fit<'a>(&mut self, text: &'a str, style: TextStyle, max: f32) -> Cow<'a, str> {
        let (size, _) = snap(style.size);
        // The width up to and including each character.
        let mut ends: Vec<(usize, f32)> = Vec::new();
        let mut x = 0.0;
        let mut prev = None;
        for (at, ch) in text.char_indices() {
            let (font, id) = self.resolve(ch, style.weight);
            let (advance, kern) = self.measure(font, id, prev, size, style.weight);
            x += kern + advance;
            prev = Some((font, id));
            ends.push((at + ch.len_utf8(), x));
        }
        if x <= max {
            return text.into();
        }
        let ellipsis = self.width("\u{2026}", style);
        let keep = ends.iter().rev().find(|(_, w)| w + ellipsis <= max).map_or(0, |(end, _)| *end);
        let kept = text[..keep].trim_end();
        if kept.is_empty() && ellipsis > max {
            return "".into();
        }
        format!("{kept}{ELLIPSIS}").into()
    }

    /// The words of `text` that fit on a line `max` wide, and the rest.
    /// A first word wider than the line is kept whole.
    pub fn first_line(&mut self, text: &str, style: TextStyle, max: f32) -> (String, String) {
        let mut line = String::new();
        let mut words = text.split_whitespace();
        for word in words.by_ref() {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if !line.is_empty() && self.width(&candidate, style) > max {
                let rest: Vec<&str> = std::iter::once(word).chain(words).collect();
                return (line, rest.join(" "));
            }
            line = candidate;
        }
        (line, String::new())
    }

    /// Break text into at most `lines` lines no wider than `max`, at
    /// spaces. The last line is cut short if the text does not fit.
    pub fn wrap(&mut self, text: &str, style: TextStyle, max: f32, lines: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut line = String::new();
        let mut words = text.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if line.is_empty() || self.width(&candidate, style) <= max {
                line = candidate;
            } else if out.len() + 1 < lines {
                out.push(std::mem::take(&mut line));
                line = word.to_owned();
            } else {
                // No room for another line: the rest goes here and is cut.
                line = candidate;
                for rest in words.by_ref() {
                    line.push(' ');
                    line.push_str(rest);
                }
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
        out.into_iter().map(|l| self.fit(&l, style, max).into_owned()).collect()
    }

    /// Draw one line with its left edge at `x` and its baseline at
    /// `baseline`. Returns the width drawn.
    pub fn draw(&mut self, list: &mut DrawList, text: &str, x: f32, baseline: f32, style: TextStyle) -> f32 {
        let (size, size_steps) = snap(style.size);
        let weight = style.weight;
        let mut pen = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let (font, id) = self.resolve(ch, weight);
            let (advance, kern) = self.measure(font, id, prev, size, weight);
            pen += kern;
            let key = GlyphKey { font, glyph: id.0, size_steps, weight };
            if !self.cache.contains_key(&key) {
                let cached = match font {
                    0 => self.primary_glyph(weight, id, size),
                    n => rasterize(&self.fallbacks[n as usize - 1], id, size),
                };
                self.cache.insert(key, cached);
            }
            let cached = &self.cache[&key];
            if cached.bitmap.is_some() {
                list.cmds.push(Cmd::Glyph {
                    x: (x + pen).round() as i32 + cached.left,
                    y: baseline.round() as i32 + cached.top,
                    key,
                    color: style.color,
                });
            }
            pen += advance;
            prev = Some((font, id));
        }
        pen
    }

    /// Draw one line with its left edge at `x`, showing only what falls
    /// between `left` and `right`: a glyph across an edge is drawn as faint
    /// as it is hidden, which reads as the line being cut there.
    pub fn draw_clipped(&mut self, list: &mut DrawList, text: &str, x: f32, baseline: f32, style: TextStyle, left: f32, right: f32) {
        let from = list.cmds.len();
        self.draw(list, text, x, baseline, style);
        let mut kept = from;
        for i in from..list.cmds.len() {
            let Cmd::Glyph { x: gx, y, key, color } = list.cmds[i].clone() else { continue };
            let w = self.bitmap(key).map_or(1.0, |b| b.w as f32).max(1.0);
            let (g0, g1) = (gx as f32, gx as f32 + w);
            // A pixel of slack for ink that starts a little before its pen.
            let inside = ((g1.min(right + 1.0) - g0.max(left - 1.0)) / w).clamp(0.0, 1.0);
            if inside <= 0.0 {
                continue;
            }
            let k = if inside >= 1.0 { 1.0 } else { inside * inside };
            list.cmds[kept] = Cmd::Glyph { x: gx, y, key, color: color.fade(k) };
            kept += 1;
        }
        list.cmds.truncate(kept);
    }

    /// One character as `draw` places it: where its coverage goes from the
    /// pen on the baseline, its coverage, and how far the pen then moves.
    /// For a program that lays out text itself (a boot splash).
    pub fn glyph_of(&mut self, ch: char, style: TextStyle) -> (i32, i32, Option<&GlyphBitmap>, f32) {
        let (size, size_steps) = snap(style.size);
        let (font, id) = self.resolve(ch, style.weight);
        let (advance, _) = self.measure(font, id, None, size, style.weight);
        let key = GlyphKey { font, glyph: id.0, size_steps, weight: style.weight };
        if !self.cache.contains_key(&key) {
            let cached = match font {
                0 => self.primary_glyph(style.weight, id, size),
                n => rasterize(&self.fallbacks[n as usize - 1], id, size),
            };
            self.cache.insert(key, cached);
        }
        let cached = &self.cache[&key];
        (cached.left, cached.top, cached.bitmap.as_ref(), advance)
    }

    /// The kerning `draw` puts between `a` and `b`.
    pub fn kern(&mut self, a: char, b: char, style: TextStyle) -> f32 {
        let (size, _) = snap(style.size);
        let first = self.resolve(a, style.weight);
        let (font, id) = self.resolve(b, style.weight);
        self.measure(font, id, Some(first), size, style.weight).1
    }

    /// Draw one line so that its right edge is at `right`.
    pub fn draw_right(&mut self, list: &mut DrawList, text: &str, right: f32, baseline: f32, style: TextStyle) -> f32 {
        let w = self.width(text, style);
        self.draw(list, text, right - w, baseline, style);
        w
    }

    /// Draw one line centered on `center`.
    pub fn draw_centered(&mut self, list: &mut DrawList, text: &str, center: f32, baseline: f32, style: TextStyle) -> f32 {
        let w = self.width(text, style);
        self.draw(list, text, center - w / 2.0, baseline, style);
        w
    }
}

fn snap(size: f32) -> (f32, u16) {
    let steps = (size * SIZE_STEPS_PER_PX).round().clamp(1.0, u16::MAX as f32);
    (steps / SIZE_STEPS_PER_PX, steps as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(size: f32) -> TextStyle {
        TextStyle { size, weight: 400, color: Color::WHITE }
    }

    #[test]
    fn wider_text_measures_wider() {
        let mut fonts = Fonts::new();
        let short = fonts.width("Den", style(20.0));
        let long = fonts.width("Den and Loft", style(20.0));
        assert!(short > 10.0 && long > short * 2.0);
    }

    #[test]
    fn heavier_weight_is_wider() {
        let mut fonts = Fonts::new();
        let regular = fonts.width("Studio", style(22.0));
        let bold = fonts.width("Studio", TextStyle { weight: 700, ..style(22.0) });
        assert!(bold > regular);
    }

    #[test]
    fn fit_ends_with_an_ellipsis_and_fits() {
        let mut fonts = Fonts::new();
        let text = "Last Light (Reprise) by Mira Vale on Neon Orchard";
        let cut = fonts.fit(text, style(12.0), 120.0);
        assert!(cut.ends_with(ELLIPSIS));
        assert!(cut.chars().count() > 10);
        assert!(fonts.width(&cut, style(12.0)) <= 120.0);
        assert_eq!(fonts.fit("Den", style(12.0), 120.0), "Den");
        assert_eq!(fonts.fit("Den", style(12.0), 1.0), "");
    }

    #[test]
    fn wrap_breaks_at_spaces_and_cuts_the_last_line() {
        let mut fonts = Fonts::new();
        let text = "A Very Long Song Title That Goes On And On (Extended Live Version)";
        let lines = fonts.wrap(text, style(20.0), 200.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("A Very Long"));
        assert!(lines[1].ends_with(ELLIPSIS));
        for line in &lines {
            assert!(fonts.width(line, style(20.0)) <= 200.0);
        }
        assert_eq!(fonts.wrap("Short", style(20.0), 200.0, 2), vec!["Short"]);
    }

    #[test]
    fn drawing_emits_one_glyph_per_inked_character() {
        let mut fonts = Fonts::new();
        let mut list = DrawList::default();
        fonts.draw(&mut list, "A b", 10.0, 30.0, style(20.0));
        assert_eq!(list.cmds.len(), 2);
    }
}
