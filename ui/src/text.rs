// SPDX-License-Identifier: AGPL-3.0-only

//! Text: one bundled variable font, bundled fonts for the scripts that
//! need shaping (Arabic, Hebrew and the Indic scripts), plus fallback fonts
//! the host supplies for other scripts it lacks, rasterized on demand into
//! a glyph cache.
//!
//! Most text is laid out left to right with kerning only. A line with a
//! character of a shaped script takes the longer way: the Unicode
//! bidirectional algorithm puts its runs in the order they are read on the
//! screen, and each run in a shaped script's font is shaped (letters
//! joined, marks placed, syllables reordered).

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::rc::Rc;

use ab_glyph::{point, Font, FontArc, FontRef, GlyphId, Outline, OutlineCurve, OutlinedGlyph, Point, ScaleFont, VariableFont};
use unicode_bidi::BidiInfo;
use unicode_general_category::{get_general_category, GeneralCategory};

use crate::color::Color;
use crate::draw::{Cmd, DrawList};

static FONT_DATA: &[u8] = include_bytes!("../assets/fonts/RobotoFlex-Variable.ttf");

/// The fonts for the scripts that are shaped, tried in this order after the
/// bundled font and before the host's.
static SHAPED_FONTS: [&[u8]; 12] = [
    include_bytes!("../assets/fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansBengali-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansGurmukhi-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansGujarati-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansOriya-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansTamil-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansTelugu-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansKannada-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansMalayalam-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansSinhala-Regular.ttf"),
];

/// Lines laid out the longer way are kept, up to this many.
const LAYOUT_LIMIT: usize = 512;

/// Sizes are kept in half pixels, so a row that grows while the list turns
/// does not fill the cache with one bitmap per frame.
const SIZE_STEPS_PER_PX: f32 = 2.0;
/// How many bitmaps are kept, and the measures of how many letters.
const CACHE_LIMIT: usize = 4096;
const STEP_LIMIT: usize = 8192;
const ELLIPSIS: char = '\u{2026}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphKey {
    /// 0 is the bundled font; fallbacks follow in the order they were added.
    pub font: u8,
    pub glyph: u16,
    pub size_steps: u16,
    pub weight: u16,
    /// Which of its shades it is, by its place in `SHADES` and one more; the
    /// letter itself is 0.
    pub shade: u8,
}

impl Hash for GlyphKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let GlyphKey { font, glyph, size_steps, weight, shade } = *self;
        state.write_u64(u64::from(font) << 56 | u64::from(shade) << 48 | u64::from(glyph) << 32 | u64::from(size_steps) << 16 | u64::from(weight));
    }
}

/// Hashes the keys letters are kept by, which are one number each. A page is
/// some hundreds of letters, and each of them is looked up every time it is
/// drawn: the usual hasher would be most of the work.
#[derive(Clone, Copy, Default)]
pub struct Quick(u64);

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&byte| self.write_u64(byte.into()));
    }

    fn write_u64(&mut self, key: u64) {
        let mixed = (self.0 ^ key).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ (mixed >> 32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map whose keys it hashes.
pub type Quickly<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;

impl GlyphKey {
    /// What this letter's shade is kept under, over a pane of glass or on a
    /// `bare` picture.
    pub fn shade(self, bare: bool) -> GlyphKey {
        GlyphKey { shade: u8::from(bare) + 1, ..self }
    }
}

/// The shades a letter may stand in, as CSS has the blurs they are laid over
/// each other with, on CR300's screen: over a pane of glass, and where there
/// is none. And how far each reaches past its letter here, in pixels.
const SHADES: [(&[f32], u32); 2] = [(&[2.0, 3.0, 6.0], 7), (&[2.0, 3.0, 6.0, 10.0, 18.0], 20)];
/// How large things are here against CR300's.
const AGAINST: f32 = 0.8;
/// The font that marks are kept under, which are drawn as letters are but are
/// none (`Fonts::draw_mark`).
pub(crate) const MARKS: u8 = u8::MAX;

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

/// A font after the bundled one: its outlines, and its shaper if it is
/// one of the shaped scripts' fonts.
struct Fallback {
    font: FontArc,
    shaper: Option<rustybuzz::Face<'static>>,
}

/// One glyph of a line that was laid out: where its pen is from the
/// line's left edge, and how far above the baseline.
struct Placed {
    font: u8,
    id: GlyphId,
    x: f32,
    up: f32,
}

struct Layout {
    glyphs: Vec<Placed>,
    width: f32,
}

/// The pen along a line being measured: how far it has come, and the letter
/// it last stood on, whose kerning the next one takes.
#[derive(Clone, Copy, Default)]
struct Pen {
    x: f32,
    last: Option<char>,
}

/// A letter as it stands after another one, or first on a line, at one
/// weight: which font has it, its glyph there, and in that font's units how
/// far the pen goes on from it and how much further from the other it stands.
#[derive(Clone, Copy)]
struct Step {
    font: u8,
    id: GlyphId,
    advance: f32,
    kern: f32,
    em: f32,
}

impl Step {
    /// How far the pen goes on, and how much further off the letter is, in
    /// pixels at a size.
    fn at(&self, size: f32) -> (f32, f32) {
        let scale = size / self.em;
        (self.advance * scale, self.kern * scale)
    }
}

pub struct Fonts {
    faces: HashMap<u16, FontRef<'static>>,
    fallbacks: Vec<Fallback>,
    cache: Quickly<GlyphKey, Cached>,
    /// The letters measured so far, each by itself, the one before it, and
    /// the weight, in one number.
    steps: Quickly<u64, Step>,
    layouts: HashMap<(String, u16, u16), Rc<Layout>>,
    /// The last text shared out among lines (`wrap_evenly`), which its page
    /// asks for at every frame: the text, what else was asked, and the lines.
    even: Option<(String, [f32; 4], Vec<String>)>,
}

/// True for text that cannot be laid out one character after another,
/// left to right: it has a character of a right-to-left or an Indic
/// script, or one that directs the order of the text.
pub fn needs_shaping(text: &str) -> bool {
    text.chars().any(|c| {
        let c = c as u32;
        c >= 0x590 && matches!(c, 0x590..=0x8ff | 0x900..=0xdff | 0x200e..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069 | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
    })
}

/// A character that belongs with the one before it: a mark, or a joiner.
fn continues(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}') || matches!(get_general_category(c), GeneralCategory::NonspacingMark | GeneralCategory::SpacingMark | GeneralCategory::EnclosingMark)
}

/// A bracket as it is drawn in right-to-left text.
fn mirrored(c: char) -> char {
    const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('\u{ab}', '\u{bb}')];
    PAIRS.iter().find_map(|&(a, b)| if c == a { Some(b) } else if c == b { Some(a) } else { None }).unwrap_or(c)
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

/// The bundled font at a weight.
fn face_at<'a>(faces: &'a mut HashMap<u16, FontRef<'static>>, weight: u16) -> &'a FontRef<'static> {
    faces.entry(weight).or_insert_with(|| {
        let mut font = FontRef::try_from_slice(FONT_DATA).expect("the bundled font parses");
        font.set_variation(b"wght", weight as f32);
        font
    })
}

/// A glyph after another one of the same font, or after none.
fn step<F: Font>(face: &F, font: u8, id: GlyphId, before: Option<GlyphId>) -> Step {
    Step { font, id, advance: face.h_advance_unscaled(id), kern: before.map_or(0.0, |before| face.kern_unscaled(before, id)), em: face.units_per_em().unwrap_or(1000.0) }
}

/// Widen an outline's bounds until they hold all of it. ab_glyph cuts them
/// to whole font units, toward zero, and most weights of a variable font
/// have edges between two units. A letter that starts left of its picture
/// loses the part outside, and the rest of the picture fills with gray.
/// The tenth of a unit is for a letter that starts right at a pixel's
/// edge, which rounding can put just outside.
fn hold_all(outline: &mut Outline) {
    let Outline { bounds, curves } = outline;
    let mut hold = |p: &Point| {
        // y goes up in an outline and down in a picture: `min.y` is the top.
        bounds.min = point(bounds.min.x.min(p.x - 0.1), bounds.min.y.max(p.y));
        bounds.max = point(bounds.max.x.max(p.x), bounds.max.y.min(p.y));
    };
    for curve in curves.iter() {
        match curve {
            OutlineCurve::Line(a, b) => [a, b].into_iter().for_each(&mut hold),
            OutlineCurve::Quad(a, b, c) => [a, b, c].into_iter().for_each(&mut hold),
            OutlineCurve::Cubic(a, b, c, d) => [a, b, c, d].into_iter().for_each(&mut hold),
        }
    }
}

fn rasterize<F: Font>(face: &F, id: GlyphId, size: f32) -> Cached {
    let Some(mut outline) = face.outline(id) else {
        return Cached { left: 0, top: 0, bitmap: None };
    };
    hold_all(&mut outline);
    fill(face, id, outline, size)
}

/// Draw an outline into a picture as large as its bounds.
fn fill<F: Font>(face: &F, id: GlyphId, outline: Outline, size: f32) -> Cached {
    // ab_glyph scales by ascent minus descent; convert from the em size.
    let px_scale = size * face.height_unscaled() / face.units_per_em().unwrap_or(1000.0);
    let glyph = id.with_scale_and_position(px_scale, point(0.0, 0.0));
    let outline = OutlinedGlyph::new(glyph, outline, face.as_scaled(px_scale).scale_factor());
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

/// A letter blurred, once for each of `blurs`, and all of that laid over each
/// other, on a picture that goes `reach` past the letter on every side. (In
/// whole numbers, which a small processor adds up four at a time.)
fn shaded(letter: &GlyphBitmap, blurs: &[f32], reach: u32) -> GlyphBitmap {
    let (wide, high, reach) = (letter.w as usize, letter.h as usize, reach as usize);
    let (w, h) = (wide + 2 * reach, high + 2 * reach);
    // How much is still seen through it, out of 65,535.
    let mut clear = vec![65_535u32; w * h];
    for blur in blurs {
        // (A blur in CSS spreads by half of what it is given.)
        let spread = 0.5 * blur * AGAINST;
        let far = ((3.0 * spread).ceil() as usize).min(reach);
        let part = |i: usize| (-0.5 * (i as f32 / spread).powi(2)).exp();
        let all: f32 = (1..=far).map(part).sum::<f32>() * 2.0 + 1.0;
        // How much of a point goes to each of those around it, in 65,536ths.
        let parts: Vec<u16> = (0..=2 * far).map(|i| (part(i.abs_diff(far)) / all * 65_536.0) as u16).collect();
        // Across, and then down.
        let span = wide + 2 * far;
        let mut across = vec![0u32; span * high];
        for (ink, row) in letter.data.chunks_exact(wide).zip(across.chunks_exact_mut(span)) {
            for (x, &ink) in ink.iter().enumerate().filter(|(_, ink)| **ink > 0) {
                for (to, &part) in row[x..].iter_mut().zip(&parts) {
                    *to += u32::from(ink) * u32::from(part);
                }
            }
        }
        let across: Vec<u16> = across.iter().map(|v| (v >> 8) as u16).collect();
        let mut sum = vec![0u32; span];
        for y in 0..high + 2 * far {
            sum.fill(0);
            for from in (y.saturating_sub(2 * far)..high).take_while(|from| *from <= y) {
                let part = parts[y - from];
                for (sum, &ink) in sum.iter_mut().zip(&across[from * span..]) {
                    *sum += u32::from(part) * u32::from(ink);
                }
            }
            for (clear, sum) in clear[(y + reach - far) * w + reach - far..].iter_mut().zip(&sum) {
                *clear = (*clear * (65_536 - (sum >> 16))) >> 16;
            }
        }
    }
    GlyphBitmap { w: w as u32, h: h as u32, data: clear.iter().map(|clear| ((65_535 - clear + 128) / 257) as u8).collect() }
}

/// A character of writing that runs on without spaces, where a line may
/// break before any character.
fn unspaced(ch: char) -> bool {
    matches!(ch as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0xff66..=0xff9d)
}

/// A mark that closes what came before it and never starts a line.
fn closes(ch: char) -> bool {
    matches!(ch, '\u{3001}' | '\u{3002}' | '\u{ff0c}' | '\u{ff0e}' | '\u{ff01}' | '\u{ff1f}' | '\u{ff1a}' | '\u{ff1b}' | '\u{ff09}' | '\u{300d}' | '\u{300f}' | '\u{30fc}' | '\u{3041}'..='\u{3049}' | '\u{3063}' | '\u{3083}'..='\u{3087}' | '\u{30a1}'..='\u{30a9}' | '\u{30c3}' | '\u{30e3}'..='\u{30e7}') || ch.is_ascii_punctuation()
}

/// The pieces a line may break between, each with whether a space
/// stands before it: words, and within a word each character of writing
/// that has no spaces, with the marks that close it.
fn pieces(text: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for word in text.split_whitespace() {
        let mut first = true;
        let mut before: Option<char> = None;
        for ch in word.chars() {
            let breaks = before.is_some_and(|b| (unspaced(b) || (closes(b) && !b.is_ascii()) || unspaced(ch)) && !closes(ch) && !matches!(b, '\u{ff08}' | '\u{300c}' | '\u{300e}' | '(' | '{'));
            match out.last_mut() {
                Some((_, piece)) if !first && !breaks => piece.push(ch),
                _ => out.push((first, ch.to_string())),
            }
            first = false;
            before = Some(ch);
        }
    }
    out
}

impl Fonts {
    pub fn new() -> Fonts {
        let fallbacks = SHAPED_FONTS
            .iter()
            .map(|data| Fallback { font: FontArc::try_from_slice(data).expect("a bundled font parses"), shaper: rustybuzz::Face::from_slice(data, 0) })
            .collect();
        Fonts { faces: HashMap::new(), fallbacks, cache: HashMap::default(), steps: HashMap::default(), layouts: HashMap::new(), even: None }
    }

    /// Add a font to try for characters the bundled one lacks. Returns
    /// false if the data is not a font.
    pub fn add_fallback(&mut self, data: Vec<u8>, index: u32) -> bool {
        if self.fallbacks.len() >= 250 {
            return false;
        }
        match ab_glyph::FontVec::try_from_vec_and_index(data, index) {
            Ok(font) => {
                self.fallbacks.push(Fallback { font: FontArc::new(font), shaper: None });
                self.layouts.clear();
                self.steps.clear();
                true
            }
            Err(_) => false,
        }
    }

    fn primary(&mut self, weight: u16) -> &FontRef<'static> {
        face_at(&mut self.faces, weight)
    }

    /// Which font draws `ch`, and its glyph there.
    fn resolve(&mut self, ch: char, weight: u16) -> (u8, GlyphId) {
        let id = self.primary(weight).glyph_id(ch);
        if id.0 != 0 {
            return (0, id);
        }
        for (i, fallback) in self.fallbacks.iter().enumerate() {
            let id = fallback.font.glyph_id(ch);
            if id.0 != 0 {
                return (i as u8 + 1, id);
            }
        }
        (0, id)
    }

    /// A letter after the one before it on a line. Kerning only applies
    /// within a font.
    fn step(&mut self, before: Option<char>, ch: char, weight: u16) -> Step {
        let key = u64::from(weight) << 42 | u64::from(before.map_or(0, u32::from)) << 21 | u64::from(u32::from(ch));
        if let Some(step) = self.steps.get(&key) {
            return *step;
        }
        let (font, id) = self.resolve(ch, weight);
        let before = before.map(|before| self.resolve(before, weight)).filter(|before| before.0 == font).map(|before| before.1);
        let step = match font {
            0 => step(self.primary(weight), font, id, before),
            n => step(&self.fallbacks[n as usize - 1].font, font, id, before),
        };
        self.steps.insert(key, step);
        step
    }

    /// The glyph's bitmap, if it has ink and is in the cache.
    pub fn bitmap(&self, key: GlyphKey) -> Option<&GlyphBitmap> {
        self.cache.get(&key).and_then(|c| c.bitmap.as_ref())
    }

    /// Have the soft shades ready that these drawn letters stand in, over a
    /// pane of glass or on a `bare` picture, and say how far the picture of
    /// one goes past its letter's on every side. The first frame of a page
    /// may want a hundred, so the processor's cores share them.
    pub fn make_shades(&mut self, of: impl Iterator<Item = GlyphKey>, bare: bool) -> i32 {
        let (blurs, reach) = SHADES[usize::from(bare)];
        let cache = &self.cache;
        let mut new: HashMap<GlyphKey, Option<GlyphBitmap>> = of.map(|key| key.shade(bare)).filter(|key| !cache.contains_key(key)).map(|key| (key, None)).collect();
        if !new.is_empty() {
            sonora_motion::shared(new.iter_mut(), |(key, bitmap)| {
                let letter = cache.get(&GlyphKey { shade: 0, ..*key }).and_then(|kept| kept.bitmap.as_ref());
                *bitmap = letter.map(|letter| shaded(letter, blurs, reach));
            });
            self.cache.extend(new.into_iter().map(|(key, bitmap)| (key, Cached { left: 0, top: 0, bitmap })));
        }
        reach as i32
    }

    /// Drop every cached bitmap if there are too many. Call between
    /// frames, never while a draw list that names cached glyphs is still
    /// to be drawn.
    pub fn trim(&mut self) {
        if self.cache.len() > CACHE_LIMIT {
            self.cache.clear();
        }
        if self.steps.len() > STEP_LIMIT {
            self.steps.clear();
        }
        if self.layouts.len() > LAYOUT_LIMIT {
            self.layouts.clear();
        }
    }

    /// The glyph's bitmap, which is in the cache from here on.
    fn cached(&mut self, key: GlyphKey, id: GlyphId, size: f32) -> &Cached {
        let Fonts { faces, fallbacks, cache, .. } = self;
        cache.entry(key).or_insert_with(|| match key.font {
            0 => rasterize(face_at(faces, key.weight), id, size),
            n => rasterize(&fallbacks[n as usize - 1].font, id, size),
        })
    }

    /// A line with shaped or right-to-left text, laid out: kept, since the
    /// same line is measured and drawn many times.
    fn layout(&mut self, text: &str, style: TextStyle) -> Rc<Layout> {
        let (size, size_steps) = snap(style.size);
        let key = (text.to_owned(), size_steps, style.weight);
        if let Some(layout) = self.layouts.get(&key) {
            return layout.clone();
        }
        let mut glyphs = Vec::new();
        let mut pen = 0.0f32;
        let bidi = BidiInfo::new(text, None);
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                // The run again by font, a mark staying with its letter.
                let mut parts: Vec<(u8, std::ops::Range<usize>)> = Vec::new();
                for (at, ch) in text[run.clone()].char_indices() {
                    let at = run.start + at;
                    let font = match parts.last() {
                        Some((font, _)) if continues(ch) => *font,
                        _ => self.resolve(ch, style.weight).0,
                    };
                    match parts.last_mut() {
                        Some((last, range)) if *last == font => range.end = at + ch.len_utf8(),
                        _ => parts.push((font, at..at + ch.len_utf8())),
                    }
                }
                if rtl {
                    parts.reverse();
                }
                for (font, range) in parts {
                    let part = &text[range];
                    let shaper = font.checked_sub(1).and_then(|n| self.fallbacks[n as usize].shaper.as_ref());
                    if let Some(face) = shaper {
                        let mut buffer = rustybuzz::UnicodeBuffer::new();
                        buffer.push_str(part);
                        buffer.set_direction(if rtl { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
                        buffer.guess_segment_properties();
                        let scale = size / face.units_per_em() as f32;
                        let shaped = rustybuzz::shape(face, &[], buffer);
                        for (info, at) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                            glyphs.push(Placed { font, id: GlyphId(info.glyph_id as u16), x: pen + at.x_offset as f32 * scale, up: at.y_offset as f32 * scale });
                            pen += at.x_advance as f32 * scale;
                        }
                        continue;
                    }
                    // One character after another; from the right, each is
                    // taken last first, and a bracket faces the other way.
                    let chars: Vec<char> = if rtl { part.chars().rev().map(mirrored).collect() } else { part.chars().collect() };
                    let mut prev = None;
                    for ch in chars {
                        let step = self.step(prev, ch, style.weight);
                        let (advance, kern) = step.at(size);
                        pen += kern;
                        glyphs.push(Placed { font: step.font, id: step.id, x: pen, up: 0.0 });
                        pen += advance;
                        prev = Some(ch);
                    }
                }
            }
        }
        let layout = Rc::new(Layout { glyphs, width: pen });
        self.layouts.insert(key, layout.clone());
        layout
    }

    pub fn width(&mut self, text: &str, style: TextStyle) -> f32 {
        if needs_shaping(text) {
            return self.layout(text, style).width;
        }
        self.width_on(Pen::default(), text, style).x
    }

    /// Where the pen is after `text`, from where it was after what stands
    /// before it on the line. For text that needs no shaping.
    fn width_on(&mut self, mut pen: Pen, text: &str, style: TextStyle) -> Pen {
        let (size, _) = snap(style.size);
        for ch in text.chars() {
            let (advance, kern) = self.step(pen.last, ch, style.weight).at(size);
            pen.x += kern + advance;
            pen.last = Some(ch);
        }
        pen
    }

    /// The text, cut short with an ellipsis if it is wider than `max`.
    pub fn fit<'a>(&mut self, text: &'a str, style: TextStyle, max: f32) -> Cow<'a, str> {
        if needs_shaping(text) {
            return self.fit_shaped(text, style, max);
        }
        let (size, _) = snap(style.size);
        // The width up to and including each character.
        let mut ends: Vec<(usize, f32)> = Vec::new();
        let mut x = 0.0;
        let mut prev = None;
        for (at, ch) in text.char_indices() {
            let (advance, kern) = self.step(prev, ch, style.weight).at(size);
            x += kern + advance;
            prev = Some(ch);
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

    /// `fit` for a line that is shaped: cut where a letter ends, never
    /// between a letter and its marks or inside a conjunct, to the longest
    /// beginning that fits with the ellipsis.
    fn fit_shaped<'a>(&mut self, text: &'a str, style: TextStyle, max: f32) -> Cow<'a, str> {
        if self.width(text, style) <= max {
            return text.into();
        }
        // A sign that joins two consonants (a virama) keeps them together.
        let joins = |c: char| unicode_general_category::get_general_category(c) == GeneralCategory::NonspacingMark && matches!(c as u32 & 0x7f, 0x4d) && (0x900..=0xdff).contains(&(c as u32));
        let mut cuts: Vec<usize> = Vec::new();
        let mut before: Option<char> = None;
        for (at, ch) in text.char_indices() {
            if at > 0 && !continues(ch) && !before.is_some_and(joins) {
                cuts.push(at);
            }
            before = Some(ch);
        }
        let cut = |end: usize| format!("{}{ELLIPSIS}", text[..end].trim_end());
        // The widths grow with the length nearly always: halve the search.
        let (mut low, mut high) = (0usize, cuts.len());
        while low < high {
            let mid = (low + high).div_ceil(2);
            if self.width(&cut(cuts[mid - 1]), style) <= max {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        if low == 0 {
            return if self.width("\u{2026}", style) > max { "".into() } else { ELLIPSIS.to_string().into() };
        }
        cut(cuts[low - 1]).into()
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

    /// A word too wide for a line in parts that fit, each ending after the
    /// last slash, question mark, ampersand, equals sign, dot, dash or
    /// underscore that fits, or where the line runs out.
    fn break_word(&mut self, word: &str, style: TextStyle, max: f32) -> Vec<String> {
        let mut parts = Vec::new();
        let mut rest: &str = word;
        while !rest.is_empty() && self.width(rest, style) > max {
            let mut fits = 0;
            let mut good = 0;
            for (at, ch) in rest.char_indices() {
                let end = at + ch.len_utf8();
                if self.width(&rest[..end], style) > max {
                    break;
                }
                fits = end;
                if "/?&=.-_".contains(ch) {
                    good = end;
                }
            }
            let cut = if good > fits / 2 { good } else { fits.max(rest.chars().next().map_or(1, char::len_utf8)) };
            parts.push(rest[..cut].to_owned());
            rest = &rest[cut..];
        }
        if !rest.is_empty() {
            parts.push(rest.to_owned());
        }
        parts
    }

    /// Break text into at most `lines` lines no wider than `max`, at
    /// spaces, and between the characters of writing that has none
    /// (Chinese, Japanese). The last line is cut short if the text does
    /// not fit.
    pub fn wrap(&mut self, text: &str, style: TextStyle, max: f32, lines: usize) -> Vec<String> {
        // Each letter is measured once, from where the one before it left the
        // pen: over a page as long as the licenses, measuring the whole line
        // again for every word takes a slow player more than a second.
        let plain = !needs_shaping(text);
        let mut out: Vec<String> = Vec::new();
        let mut line = String::new();
        let mut pen = Pen::default();
        let mut words: std::collections::VecDeque<(bool, String)> = pieces(text).into();
        while let Some((space, word)) = words.pop_front() {
            let mut candidate = std::mem::take(&mut line);
            let had = candidate.len();
            if had > 0 && space {
                candidate.push(' ');
            }
            candidate.push_str(&word);
            let mut measure = |from: Pen, line: &str, had: usize| if plain { self.width_on(from, &line[had..], style) } else { Pen { x: self.width(line, style), last: None } };
            let after = measure(pen, &candidate, had);
            if after.x <= max {
                (line, pen) = (candidate, after);
                continue;
            }
            // In a paragraph, a word wider than a line (an address) is broken
            // into parts that fit, after a slash or the like where it can be,
            // so all of it is read; it would otherwise be cut short. A name of
            // a line or two keeps its ellipsis.
            let alone = if had == 0 { after } else { measure(Pen::default(), &word, 0) };
            if lines > 2 && alone.x > max {
                let parts = self.break_word(&word, style, max);
                if parts.len() > 1 {
                    candidate.truncate(had);
                    line = candidate;
                    for (n, part) in parts.into_iter().enumerate().rev() {
                        words.push_front((space && n == 0, part));
                    }
                    continue;
                }
            }
            if had == 0 {
                (line, pen) = (candidate, after);
            } else if out.len() + 1 < lines {
                candidate.truncate(had);
                out.push(self.whole(candidate, pen, style, max));
                (line, pen) = (word, alone);
            } else {
                // No room for another line: the rest goes here and is cut.
                (line, pen) = (candidate, after);
                for (space, rest) in words.drain(..) {
                    if space {
                        line.push(' ');
                    }
                    line.push_str(&rest);
                }
            }
        }
        if !line.is_empty() {
            out.push(self.whole(line, pen, style, max));
        }
        out
    }

    /// A line of `wrap`'s that ends at `pen`, cut short if that is too far.
    fn whole(&mut self, line: String, pen: Pen, style: TextStyle, max: f32) -> String {
        if pen.x <= max { line } else { self.fit(&line, style, max).into_owned() }
    }

    /// The same, but with the words shared out as evenly as they can be among
    /// the lines it takes (CSS's `text-wrap: balance`).
    pub fn wrap_evenly(&mut self, text: &str, style: TextStyle, max: f32, lines: usize) -> Vec<String> {
        let asked = [style.size, f32::from(style.weight), max, lines as f32];
        if let Some((_, _, even)) = self.even.as_ref().filter(|(was, with, _)| was == text && *with == asked) {
            return even.clone();
        }
        let mut even = self.wrap(text, style, max, lines);
        let count = even.len();
        // The narrowest column that takes no more lines, to a pixel, and has
        // room for every word.
        let mut narrow = pieces(text).iter().map(|(_, word)| self.width(word, style)).fold(0.0, f32::max);
        let mut wide = max;
        while count > 1 && wide - narrow > 1.0 {
            let width = (narrow + wide) / 2.0;
            let tried = self.wrap(text, style, width, count + 1);
            if tried.len() > count {
                narrow = width;
            } else {
                (even, wide) = (tried, width);
            }
        }
        self.even = Some((text.to_owned(), asked, even.clone()));
        even
    }

    /// Draw a mark of the interface's own, which takes any color, and the
    /// shade that letters stand in, as a letter does: the one numbered `mark`,
    /// with the corner of its picture at a place in whole pixels. `made` makes
    /// the picture when there is none yet.
    pub(crate) fn draw_mark(&mut self, list: &mut DrawList, mark: u16, (x, y): (i32, i32), color: Color, made: impl FnOnce() -> GlyphBitmap) {
        let key = GlyphKey { font: MARKS, glyph: mark, size_steps: 0, weight: 0, shade: 0 };
        self.cache.entry(key).or_insert_with(|| Cached { left: 0, top: 0, bitmap: Some(made()) });
        list.cmds.push(Cmd::Glyph { x, y, key, color });
    }

    /// Draw one line with its left edge at `x` and its baseline at
    /// `baseline`. Returns the width drawn.
    pub fn draw(&mut self, list: &mut DrawList, text: &str, x: f32, baseline: f32, style: TextStyle) -> f32 {
        let (size, size_steps) = snap(style.size);
        let weight = style.weight;
        if needs_shaping(text) {
            let layout = self.layout(text, style);
            for glyph in &layout.glyphs {
                let key = GlyphKey { font: glyph.font, glyph: glyph.id.0, size_steps, weight, shade: 0 };
                let cached = self.cached(key, glyph.id, size);
                if cached.bitmap.is_some() {
                    list.cmds.push(Cmd::Glyph { x: (x + glyph.x).round() as i32 + cached.left, y: (baseline - glyph.up).round() as i32 + cached.top, key, color: style.color });
                }
            }
            return layout.width;
        }
        let mut pen = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let step = self.step(prev, ch, weight);
            let (advance, kern) = step.at(size);
            pen += kern;
            let key = GlyphKey { font: step.font, glyph: step.id.0, size_steps, weight, shade: 0 };
            let cached = self.cached(key, step.id, size);
            if cached.bitmap.is_some() {
                list.cmds.push(Cmd::Glyph {
                    x: (x + pen).round() as i32 + cached.left,
                    y: baseline.round() as i32 + cached.top,
                    key,
                    color: style.color,
                });
            }
            pen += advance;
            prev = Some(ch);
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
        let step = self.step(None, ch, style.weight);
        let (advance, _) = step.at(size);
        let key = GlyphKey { font: step.font, glyph: step.id.0, size_steps, weight: style.weight, shade: 0 };
        let cached = self.cached(key, step.id, size);
        (cached.left, cached.top, cached.bitmap.as_ref(), advance)
    }

    /// The kerning `draw` puts between `a` and `b`.
    pub fn kern(&mut self, a: char, b: char, style: TextStyle) -> f32 {
        let (size, _) = snap(style.size);
        self.step(Some(a), b, style.weight).at(size).1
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
    fn a_shade_is_soft_and_ends_before_its_picture_does() {
        // Blurred once, a dot keeps all of its ink.
        let dot = GlyphBitmap { w: 1, h: 1, data: vec![255] };
        let one = shaded(&dot, &[6.0], 7);
        assert_eq!((one.w, one.h), (15, 15));
        let ink: u32 = one.data.iter().map(|&v| u32::from(v)).sum();
        assert!((230..280).contains(&ink), "{ink}");
        // The middle of something large is as dark as can be, and the shade is
        // the same on every side and gone at its edges.
        let block = GlyphBitmap { w: 30, h: 30, data: vec![255; 900] };
        for (blurs, reach) in SHADES {
            let all = shaded(&block, blurs, reach);
            let (w, at) = (all.w, |x: u32, y: u32| all.data[(y * all.w + x) as usize]);
            assert!(at(w / 2, w / 2) == 255 && at(reach, w / 2) > 200, "{} {}", at(w / 2, w / 2), at(reach, w / 2));
            for i in 0..w {
                assert!(at(0, i) < 4, "{} at its edge", at(0, i));
                assert!([at(i, 0), at(w - 1, i), at(i, w - 1)].iter().all(|&v| v.abs_diff(at(0, i)) <= 1));
            }
        }
    }

    #[test]
    fn letters_stand_where_the_font_has_them() {
        let mut fonts = Fonts::new();
        for weight in [400, 550, 700] {
            let mut face = FontRef::try_from_slice(FONT_DATA).unwrap();
            face.set_variation(b"wght", f32::from(weight));
            for (size, text) in [(12.0, "Window Seat, 1:50"), (13.5, "AVATAR To. We're \"LT\" Yes"), (34.0, "Ty fi Wa"), (13.5, "")] {
                let style = TextStyle { size, weight, color: Color::WHITE };
                let (mut pen, mut before, mut places) = (0.0f32, None, Vec::new());
                for ch in text.chars() {
                    let id = face.glyph_id(ch);
                    let scale = size / face.units_per_em().unwrap();
                    pen += before.map_or(0.0, |before| face.kern_unscaled(before, id) * scale);
                    if ch != ' ' {
                        places.push((id.0, pen));
                    }
                    pen += face.h_advance_unscaled(id) * scale;
                    before = Some(id);
                }
                // The second time, all of it is kept.
                for _ in 0..2 {
                    assert_eq!(fonts.width(text, style), pen, "{text} at {weight}");
                    let mut list = DrawList::default();
                    assert_eq!(fonts.draw(&mut list, text, 7.3, 40.0, style), pen);
                    assert_eq!(list.cmds.len(), places.len());
                    for (cmd, (id, at)) in list.cmds.iter().zip(&places) {
                        let Cmd::Glyph { x, key, .. } = *cmd else { panic!() };
                        assert_eq!((key.glyph, key.weight), (*id, weight));
                        assert_eq!(x, (7.3 + at).round() as i32 + fonts.cache[&key].left);
                    }
                }
            }
        }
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
    fn each_line_holds_every_word_that_fits_on_it() {
        let mut fonts = Fonts::new();
        for (text, wide) in [(include_str!("../../LICENSE"), 446.0), ("\u{653e}\u{9001}\u{5c40}\u{304c}\u{898b}\u{3064}\u{304b}\u{308a}\u{307e}\u{305b}\u{3093}\u{3067}\u{3057}\u{305f}\u{3002}FM\u{30e9}\u{30b8}\u{30aa}", 120.0), ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e9}\u{5dc}\u{5d5}\u{5dd}", 90.0)] {
            for size in [13.0, 17.0] {
                let lines = fonts.wrap(text, style(size), wide, usize::MAX);
                assert!(lines.len() > 1);
                for pair in lines.windows(2) {
                    assert!(fonts.width(&pair[0], style(size)) <= wide, "{}", pair[0]);
                    // The next line's first word would not have fitted.
                    let (space, next) = pieces(&pair[1]).swap_remove(0);
                    let more = format!("{}{}{next}", pair[0], if space { " " } else { "" });
                    assert!(fonts.width(&more, style(size)) > wide, "{more}");
                }
            }
        }
    }

    #[test]
    fn writing_without_spaces_breaks_between_its_characters_and_never_before_a_closing_mark() {
        let text = "\u{653e}\u{9001}\u{5c40}\u{304c}\u{898b}\u{3064}\u{304b}\u{308a}\u{307e}\u{305b}\u{3093}\u{3067}\u{3057}\u{305f}\u{3002}FM\u{30e9}\u{30b8}\u{30aa}";
        let got = pieces(text);
        assert!(got.iter().all(|(space, _)| !*space || got[0].1 == "\u{653e}"), "one word, no spaces: {got:?}");
        assert!(got.iter().any(|(_, piece)| piece == "\u{305f}\u{3002}"), "the full stop stays with what it closes: {got:?}");
        assert!(got.iter().any(|(_, piece)| piece == "FM"), "Latin letters stay together: {got:?}");
        assert_eq!(got.iter().map(|(_, piece)| piece.as_str()).collect::<String>(), text);
        // Words with spaces are as they were.
        assert_eq!(pieces("Scan for Stations"), vec![(true, "Scan".to_owned()), (true, "for".to_owned()), (true, "Stations".to_owned())]);
        let mut fonts = Fonts::new();
        let lines = fonts.wrap(text, style(20.0), 120.0, 6);
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.concat(), text, "nothing is cut or added");
    }

    /// Where each glyph of a drawn line starts, and which glyph it is.
    fn drawn(fonts: &mut Fonts, text: &str) -> Vec<(i32, u8, u16)> {
        let mut list = DrawList::default();
        fonts.draw(&mut list, text, 0.0, 30.0, style(20.0));
        list.cmds.iter().filter_map(|c| if let Cmd::Glyph { x, key, .. } = c { Some((*x, key.font, key.glyph)) } else { None }).collect()
    }

    #[test]
    fn plain_text_takes_the_short_way() {
        assert!(!needs_shaping("Caf\u{e9} \u{65e5}\u{672c}\u{8a9e} \u{2014} 12"));
        for text in ["\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "\u{633}\u{644}\u{627}\u{645}", "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947}", "\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}", "a\u{200f}b"] {
            assert!(needs_shaping(text), "{text}");
        }
    }

    #[test]
    fn hebrew_is_drawn_from_the_right() {
        let mut fonts = Fonts::new();
        // Shin, lamed, vav, final mem: the first letter is the rightmost.
        let glyphs = drawn(&mut fonts, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
        assert_eq!(glyphs.len(), 4);
        assert!(glyphs.windows(2).all(|w| w[0].0 < w[1].0), "in the order they stand on the screen");
        let alone = |fonts: &mut Fonts, c: &str| drawn(fonts, c)[0].2;
        assert_eq!(glyphs[3].2, alone(&mut fonts, "\u{5e9}"));
        assert_eq!(glyphs[0].2, alone(&mut fonts, "\u{5dd}"));
        assert!(glyphs.iter().all(|g| g.1 == glyphs[0].1 && g.1 != 0), "all from the Hebrew font");
    }

    #[test]
    fn arabic_letters_join() {
        let mut fonts = Fonts::new();
        // Seen, lam, alef, meem: seen and lam take the forms that join.
        let word = drawn(&mut fonts, "\u{633}\u{644}\u{627}\u{645}");
        let seen_alone = drawn(&mut fonts, "\u{633}")[0].2;
        let lam_alone = drawn(&mut fonts, "\u{644}")[0].2;
        assert_eq!(word.len(), 4);
        assert!(word.iter().all(|g| g.2 != seen_alone && g.2 != lam_alone), "seen and lam are in the forms that join");
        let (word_w, letters_w) = (fonts.width("\u{633}\u{644}\u{627}\u{645}", style(20.0)), ["\u{633}", "\u{644}", "\u{627}", "\u{645}"].iter().map(|c| fonts.width(c, style(20.0))).sum::<f32>());
        assert!(word_w < letters_w * 0.9, "{word_w} against {letters_w}");
    }

    #[test]
    fn devanagari_syllables_are_formed() {
        let mut fonts = Fonts::new();
        let ka = drawn(&mut fonts, "\u{915}")[0].2;
        // Ka with the vowel sign i: the sign is drawn before the letter.
        let ki = drawn(&mut fonts, "\u{915}\u{93f}");
        assert_eq!(ki.len(), 2);
        assert_eq!(ki[1].2, ka);
        assert!(ki[0].0 < ki[1].0);
        // Ka, virama, ssa: one conjunct.
        assert_eq!(drawn(&mut fonts, "\u{915}\u{94d}\u{937}").len(), 1);
    }

    #[test]
    fn a_line_in_two_directions_keeps_each_in_its_own() {
        let mut fonts = Fonts::new();
        // "Den" then a Hebrew word: the Latin letters stay left, in order,
        // and the Hebrew word reads from the right after them.
        let glyphs = drawn(&mut fonts, "Den \u{5e9}\u{5dc}\u{5d5}\u{5dd}");
        let latin = drawn(&mut fonts, "Den");
        assert_eq!(&glyphs[..3], &latin[..]);
        assert_eq!(glyphs.len(), 7);
        assert_eq!(glyphs[6].2, drawn(&mut fonts, "\u{5e9}")[0].2);
        // A bracket in right-to-left text faces the other way.
        let open = drawn(&mut fonts, "(")[0].2;
        let line = drawn(&mut fonts, "\u{5e9}\u{5dc} (\u{5d5}\u{5dd})");
        let brackets: Vec<_> = line.iter().filter(|g| g.1 == 0).collect();
        assert_eq!(brackets.len(), 2);
        assert_eq!(brackets[0].2, open, "the bracket at the left opens to the right, as it is drawn");
    }

    #[test]
    fn shaped_text_is_cut_between_letters_and_fits() {
        let mut fonts = Fonts::new();
        let arabic = "\u{645}\u{648}\u{633}\u{64a}\u{642}\u{649} \u{627}\u{644}\u{644}\u{64a}\u{644} \u{627}\u{644}\u{637}\u{648}\u{64a}\u{644} \u{641}\u{64a} \u{627}\u{644}\u{645}\u{62f}\u{64a}\u{646}\u{629}";
        let cut = fonts.fit(arabic, style(14.0), 90.0);
        assert!(cut.ends_with(ELLIPSIS) && cut.chars().count() > 4);
        assert!(fonts.width(&cut, style(14.0)) <= 90.0);
        assert_eq!(fonts.fit(arabic, style(14.0), 900.0), arabic);
        // Hindi: never between a consonant and its vowel sign or virama.
        let hindi = "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947} \u{926}\u{941}\u{928}\u{93f}\u{92f}\u{93e} \u{915}\u{940} \u{930}\u{93e}\u{924}";
        for max in [20.0, 35.0, 50.0, 70.0, 95.0] {
            let cut = fonts.fit(hindi, style(14.0), max);
            assert!(fonts.width(&cut, style(14.0)) <= max);
            let kept: Vec<char> = cut.trim_end_matches(ELLIPSIS).chars().collect();
            if let Some(last) = kept.last() {
                assert_ne!(*last, '\u{94d}', "cut inside a conjunct at {max}");
                let next = hindi.chars().nth(kept.len());
                assert!(!next.is_some_and(continues) || hindi.chars().nth(kept.len() - 1) != Some(*last) || kept.len() == hindi.chars().count(), "cut before a mark at {max}");
            }
        }
        let lines = fonts.wrap(hindi, style(14.0), 70.0, 2);
        assert_eq!(lines.len(), 2);
    }

    /// Drawn with pixels to spare on every side, a letter can't lose any
    /// part of itself. True if it looks the same without them.
    fn is_whole<F: Font>(face: &F, id: GlyphId, size: f32) -> bool {
        let at = |c: &Cached, x: i32, y: i32| {
            let b = c.bitmap.as_ref().expect("the letter has ink");
            let (x, y) = (x - c.left, y - c.top);
            if x < 0 || y < 0 || x >= b.w as i32 || y >= b.h as i32 { 0 } else { b.data[(y as u32 * b.w + x as u32) as usize] }
        };
        let mut outline = face.outline(id).expect("the letter has an outline");
        let room = 2.0 * face.units_per_em().expect("the font has a scale") / size;
        outline.bounds.min = point(outline.bounds.min.x - room, outline.bounds.min.y + room);
        outline.bounds.max = point(outline.bounds.max.x + room, outline.bounds.max.y - room);
        let (roomy, drawn) = (fill(face, id, outline, size), rasterize(face, id, size));
        let b = roomy.bitmap.as_ref().expect("the letter has ink");
        let (w, h) = (b.w as i32, b.h as i32);
        (roomy.top..roomy.top + h).all(|y| (roomy.left..roomy.left + w).all(|x| at(&drawn, x, y).abs_diff(at(&roomy, x, y)) <= 2))
    }

    #[test]
    fn letters_are_drawn_whole_at_every_weight() {
        let mut fonts = Fonts::new();
        for weight in [140, 200, 300, 350, 400, 500, 520, 540, 560, 600, 700] {
            let face = fonts.primary(weight);
            for ch in '!'..='~' {
                for size in (24..=80).step_by(3).map(|half| half as f32 / 2.0) {
                    assert!(is_whole(face, face.glyph_id(ch), size), "{ch} at weight {weight}, size {size}");
                }
            }
        }
    }

    #[test]
    fn letters_of_the_shaped_scripts_are_drawn_whole() {
        // At these sizes a few of them start right at a pixel's edge.
        for (n, face) in Fonts::new().fallbacks.iter().map(|f| &f.font).enumerate() {
            for id in (0..face.glyph_count() as u16).map(GlyphId) {
                for size in [16.0, 32.0] {
                    assert!(face.outline(id).is_none() || is_whole(face, id, size), "glyph {} of font {n}, size {size}", id.0);
                }
            }
        }
    }

    #[test]
    fn drawing_emits_one_glyph_per_inked_character() {
        let mut fonts = Fonts::new();
        let mut list = DrawList::default();
        fonts.draw(&mut list, "A b", 10.0, 30.0, style(20.0));
        assert_eq!(list.cmds.len(), 2);
    }
}
