// SPDX-License-Identifier: AGPL-3.0-only

//! Styles: ways of lighting the same screen. Each is a ground, an ink, a
//! highlight, and a backdrop: a picture that stands still, or one that
//! moves.
//!
//! They are Sonora's, read out of its sources when this is built
//! (scripts/make-styles.mjs, build_styles.rs), and drawn again for this
//! screen; and two that began here (pocket-styles/), in the colors of
//! Sonora Pocket's wordmark: Afterglow, which stands still, and Running
//! Neon, which moves and is what a new player starts in.

use crate::color::{lerp, Color};
use crate::image::{Image, ImageId};
use crate::motion::{CoverUse, Motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    None,
    /// A picture that moves (crate::motion).
    Moving,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Sonora's name for it in settings files.
    pub id: &'static str,
    pub name: &'static str,
    /// Dark ink on a light ground.
    pub light: bool,
    /// What the screen's surfaces are mixed from, with the ink (`surface`).
    pub ground: Color,
    /// The ground where no backdrop is drawn, from head to foot.
    pub ground_top: Color,
    pub ground_bottom: Color,
    pub ink: Color,
    /// The highlight, as it is with nothing playing.
    pub accent: Color,
    /// While something plays, the highlight is taken from its cover.
    pub accent_from_cover: bool,
    /// How much of the ink the lesser text gets, so it still reads.
    pub dim: f32,
    pub faint: f32,
    /// The row the wheel is on, picked out: a fill, and hairlines.
    pub band_fill: Option<Color>,
    pub band_line: Option<Color>,
    /// Whether the backdrop moves.
    pub picture: Picture,
    /// How it moves: Sonora's picture, and what it is drawn with.
    pub motion: Option<&'static Motion>,
    /// How much of the ground lies over the picture under a list, whose
    /// arc is the edge of a pane of glass; and the line that edge is, over a
    /// picture that stands still. (One that moves lights it instead.)
    pub glass: f32,
    pub rim: Option<Color>,
    /// And over one that stands still: on a page of words, beside the cover
    /// on Now Playing, and along the foot of that.
    pub quiet: f32,
    pub hush: f32,
    pub foot: f32,
    /// How strong a shade of the ground the type stands in, over a picture
    /// that is lighter than others are.
    pub shade: f32,
    /// The backdrop, as a JPEG the size of the screen; and in a style that has
    /// something drawn about a list's arc, the one behind a list, if that is
    /// another, and the one behind Home's, whose arc is somewhere else.
    pub calm: Option<&'static [u8]>,
    pub wall: Option<&'static [u8]>,
    pub home: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/styles.rs"));

impl Style {
    /// What a page says went wrong is in this (CR300's c3-error).
    pub fn error(&self) -> Color {
        Color::rgb(if self.light { 0xb3261e } else { 0xff9a9a })
    }

    /// The color of something that lies on the ground, with `share` of the ink
    /// in it (one of `surface`'s, which are CR300's own).
    pub fn surface(&self, share: f32) -> Color {
        self.ground.lerp(self.ink, share)
    }

    /// These colors with `there` of another style's in them, for what is
    /// drawn while the one fades into the other.
    pub(crate) fn toward(&self, other: &Style, there: f32) -> Style {
        let mix = |a: f32, b: f32| lerp(a, b, there);
        // A band that only one of them has comes or goes.
        let band = |a: Option<Color>, b: Option<Color>| match (a, b) {
            (Some(a), Some(b)) => Some(a.lerp(b, there)),
            (a, b) => a.map(|a| a.fade(1.0 - there)).or(b.map(|b| b.fade(there))),
        };
        Style {
            ground: self.ground.lerp(other.ground, there),
            ground_top: self.ground_top.lerp(other.ground_top, there),
            ground_bottom: self.ground_bottom.lerp(other.ground_bottom, there),
            ink: self.ink.lerp(other.ink, there),
            accent: self.accent.lerp(other.accent, there),
            dim: mix(self.dim, other.dim),
            faint: mix(self.faint, other.faint),
            band_fill: band(self.band_fill, other.band_fill),
            band_line: band(self.band_line, other.band_line),
            quiet: mix(self.quiet, other.quiet),
            hush: mix(self.hush, other.hush),
            foot: mix(self.foot, other.foot),
            shade: mix(self.shade, other.shade),
            ..*self
        }
    }
}

/// The place in `ALL` of the style with this id, or with this number in a
/// settings file from before styles had ids.
pub fn index_of(name: &str) -> Option<usize> {
    match name {
        "0" => Some(BASIC_BLACK),
        "1" => Some(CITY_LIGHTS),
        _ => ALL.iter().position(|s| s.id == name),
    }
}

/// The ids a style's backdrops go by among the app's pictures: the ground
/// alone, the one behind a list, and the one behind Home.
pub fn calm_id(index: usize) -> ImageId {
    0x5354_594c_0000_0000 | (index as u64) << 3
}

pub fn wall_id(index: usize) -> ImageId {
    calm_id(index) | 1
}

pub fn home_id(index: usize) -> ImageId {
    calm_id(index) | 2
}

/// And those of what is drawn about the arc, of what else Home has otherwise
/// than the lists, and of the ground with nothing about the arc, where that is
/// not the first of those above (`seam.rs`).
pub fn seam_ids(index: usize) -> [ImageId; 3] {
    [3, 4, 5].map(|n| calm_id(index) | n)
}

pub(crate) fn luminance(c: Color) -> f32 {
    let part = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// How far apart two colors are, as WCAG reckons it: 1 for the same, 21
/// for black on white.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Color { r: f(0.0), g: f(8.0), b: f(4.0), a: 1.0 }
}

/// A hue made to read on every one of `grounds`: lighter on a dark screen
/// until it does, deeper on a light one. Sonora's rule (styles.js).
fn reads(h: f32, s: f32, l: f32, light: bool, grounds: &[Color]) -> Color {
    let ok = |c: Color| grounds.iter().all(|ground| contrast(c, *ground) >= 4.5);
    if light {
        let s = s.min(0.85);
        let mut at = l.min(0.5);
        while at >= 0.08 {
            if ok(from_hsl(h, s, at)) {
                return from_hsl(h, s, at);
            }
            at -= 0.02;
        }
        return from_hsl(h, s, 0.08);
    }
    let mut at = l;
    while at <= 0.9 {
        if ok(from_hsl(h, s, at)) {
            return from_hsl(h, s, at);
        }
        at += 0.02;
    }
    from_hsl(h, s, 0.9)
}

/// The highlight a cover gives a style: the cover's most vivid hue, lit so
/// that it reads on the style's ground. None for a cover with no color to
/// speak of. The same reckoning as Sonora's (Home.jsx): twelve bins round
/// the color wheel, each pixel weighing in by how vivid and light it is.
pub fn cover_accent(cover: &Image, style: &Style) -> Option<Color> {
    const SIDE: u32 = 24;
    if cover.w == 0 || cover.h == 0 {
        return None;
    }
    // weight, x, y, saturation
    let mut bins = [(0f32, 0f32, 0f32, 0f32); 12];
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (x, y) = ((i * cover.w + cover.w / 2) / SIDE, (j * cover.h + cover.h / 2) / SIDE);
            let at = ((y.min(cover.h - 1) * cover.w + x.min(cover.w - 1)) * 4) as usize;
            // (What is clear of it counts as black.)
            let there = cover.rgba[at + 3] as f32 / 255.0;
            let [r, g, b] = [0, 1, 2].map(|c| cover.rgba[at + c] as f32 / 255.0 * there);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            if d < 0.12 || max < 0.2 {
                continue;
            }
            let h = if max == r { ((g - b) / d) % 6.0 } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
            let h = (h * 60.0 + 360.0) % 360.0;
            let w = (d / max) * d * (0.4 + max);
            let bin = &mut bins[(h / 30.0) as usize % 12];
            bin.0 += w;
            bin.1 += h.to_radians().cos() * w;
            bin.2 += h.to_radians().sin() * w;
            bin.3 += (d / max) * w;
        }
    }
    let top = bins.iter().copied().fold(bins[0], |a, b| if b.0 > a.0 { b } else { a });
    if top.0 <= 1.2 {
        return None;
    }
    let hue = (top.2.atan2(top.1).to_degrees() + 360.0) % 360.0;
    let sat = (top.3 / top.0).clamp(0.5, 0.95);
    Some(reads(hue, sat, 0.68, style.light, &[style.ground_top, style.ground_bottom]))
}

/// A backdrop's pixels: red, green, blue and an opaque alpha.
pub fn decode(jpeg: &[u8]) -> Option<Image> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgba = decoder.decode().ok()?;
    let (w, h) = decoder.dimensions()?;
    Some(Image { w: w as u32, h: h as u32, rgba })
}

/// A map's pixels, a byte of gray each, and how many across and down.
pub fn decode_gray(jpeg: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let px = decoder.decode().ok()?;
    let (w, h) = decoder.dimensions()?;
    Some((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_is_whole() {
        assert_eq!(ALL.len(), 200);
        assert_eq!(ALL[BASIC_BLACK].id, "basic-black");
        assert_eq!(ALL[CITY_LIGHTS].picture, Picture::Moving);
        for style in &ALL {
            assert_eq!(index_of(style.id).map(|i| ALL[i].name), Some(style.name));
            assert!((0.5..=1.0).contains(&style.dim), "{}", style.id);
            // A style in motion has no still backdrop; it has a ground.
            assert!(style.motion.is_none() || style.calm.is_none(), "{}", style.id);
            // One with a list's lines of its own has Home's, too.
            assert!(style.wall.is_none() || style.home.is_some() && style.rim.is_none(), "{}", style.id);
            assert!(style.home.is_none() || style.calm.is_some(), "{}", style.id);
            for picture in [style.calm, style.wall, style.home].into_iter().flatten() {
                let image = decode(picture).expect(style.id);
                assert_eq!((image.w, image.h), (480, 360), "{}", style.id);
            }
        }
        assert_eq!(ALL.iter().filter(|s| s.calm.is_some()).count(), 99);
        assert_eq!(ALL.iter().filter(|s| s.rim.is_some()).count(), 75);
        assert_eq!(ALL.iter().filter(|s| s.wall.is_some()).count(), 21);
        assert_eq!(ALL.iter().filter(|s| s.home.is_some()).count(), 31);
    }

    #[test]
    fn the_problem_form_offers_every_style() {
        let form = include_str!("../../.github/ISSUE_TEMPLATE/bug_report.yml");
        let field = form.split("    id: style\n").nth(1).unwrap().split("    validations:").next().unwrap();
        let mut offered: Vec<&str> = field.lines().filter_map(|l| l.strip_prefix("        - ")).filter(|l| *l != "More than one").collect();
        let mut names: Vec<&str> = ALL.iter().map(|s| s.name).collect();
        offered.sort_unstable();
        names.sort_unstable();
        assert_eq!(offered, names);
    }

    #[test]
    fn a_cover_lends_its_most_vivid_hue_made_to_read() {
        let cover = |r: u8, g: u8, b: u8| Image { w: 8, h: 8, rgba: [r, g, b, 255].repeat(64) };
        let dark = &ALL[BASIC_BLACK];
        let paper = ALL.iter().find(|s| s.id == "paper-white").unwrap();
        // A deep blue is lifted on black and deepened on paper.
        let on_dark = cover_accent(&cover(20, 40, 160), dark).unwrap();
        let on_paper = cover_accent(&cover(20, 40, 160), paper).unwrap();
        assert!(on_dark.b > on_dark.r && contrast(on_dark, dark.ground_top) >= 4.5);
        assert!(on_paper.b > on_paper.r && contrast(on_paper, paper.ground_top) >= 4.5);
        assert!(luminance(on_dark) > luminance(on_paper));
        // A gray cover has no hue to lend.
        assert_eq!(cover_accent(&cover(128, 128, 128), dark), None);
        assert_eq!(ALL.iter().filter(|s| s.light).count(), 100);
    }
}
