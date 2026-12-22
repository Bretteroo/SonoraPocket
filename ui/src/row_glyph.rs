// SPDX-License-Identifier: AGPL-3.0-only

//! CR300's glyphs at the head of a row: what a row of Now Playing's list,
//! the Music menu and the other pages of actions shows at its left (its
//! `c3-row-lead` and `c3-mm-icon`). Drawn when the interface was built;
//! here made into images twice, in the dim ink of a row at rest and in the
//! accent of the row on the line.

use crate::color::Color;
use crate::image::{Image, ImageId, Images};

pub struct RowGlyph {
    pub name: &'static str,
    /// How large CR300 draws it in its lead: 22 in lists, 24 in the Music
    /// menu.
    pub drawn: u32,
    pub side: u32,
    pub coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/row_glyphs.rs"));

/// The size CR300 draws a list's glyph at.
pub const LIST: u32 = 22;
/// The size of the Music menu's.
pub const MENU: u32 = 24;
/// The glyph filling the preview at the left of a list.
pub const PREVIEW: u32 = 40;

/// The same glyph as the preview at the left draws it.
pub fn preview(index: usize) -> Option<usize> {
    find(ROW_GLYPHS.get(index)?.name, PREVIEW)
}

const ID: ImageId = 0x524c_4541_0000_0000;

/// The glyph of this name at this size, as a row carries it.
pub fn find(name: &str, drawn: u32) -> Option<usize> {
    ROW_GLYPHS.iter().position(|g| g.name == name && g.drawn == drawn)
}

/// The image of a row's glyph: on the line, or at rest.
pub fn id(index: usize, near: bool) -> ImageId {
    ID + index as ImageId * 4 + near as ImageId
}

/// The image of a glyph in the color that stands on the accent (a tick's
/// check).
pub fn on_accent(index: usize) -> ImageId {
    ID + index as ImageId * 4 + 2
}

/// The glyph in the screen's ink, for a reaction on the song's own page.
/// Made only for those (`REACTIONS`).
pub fn in_ink(index: usize) -> ImageId {
    ID + index as ImageId * 4 + 3
}

/// The families of rating icon CR300 draws itself, by how the file of the
/// service's picture is named, and each one's glyph.
const REACTIONS: [(&str, &str); 5] = [("STAR", "Star"), ("PROHIBITED", "Prohibit"), ("THUMBSUP", "ThumbUp"), ("THUMBSDOWN", "ThumbDown"), ("HEART", "Heart")];

/// CR300's own drawing for a service's rating icon and whether the rating is
/// given (Sonora's ratingGlyph.js): hollow, or filled once it is. None for a
/// picture of no family it knows.
pub fn reaction(icon: &str) -> Option<(usize, bool)> {
    let file = icon.rsplit('/').next().unwrap_or("").to_uppercase();
    let (_, name) = REACTIONS.iter().find(|(family, _)| file.strip_prefix(family).is_some_and(|rest| rest.starts_with('_')))?;
    let given = !file.contains("UNSELECTED") && file.contains("_SELECTED");
    let filled = format!("{name}Given");
    let index = given.then(|| find(&filled, LIST)).flatten().or_else(|| find(name, LIST))?;
    Some((index, given))
}

/// The colors the glyphs were last made in.
#[derive(Default)]
pub struct Tinted {
    made: Option<(u64, u64, u64, u64)>,
}

fn key(color: Color) -> u64 {
    color.hex() as u64 | ((color.a * 255.0) as u64) << 32
}

impl Tinted {
    /// Make the glyphs again where their colors have changed: `rest` for a
    /// row at rest, `near` for the row on the line.
    pub fn tint(&mut self, images: &mut Images, rest: Color, near: Color, over: Color, ink: Color) {
        let want = (key(rest), key(near), key(over), key(ink));
        if self.made == Some(want) && images.contains(id(0, false)) {
            return;
        }
        self.made = Some(want);
        for (i, g) in ROW_GLYPHS.iter().enumerate() {
            let reaction = g.drawn == LIST && REACTIONS.iter().any(|(_, name)| *name == g.name);
            for (image, color) in [(id(i, false), rest), (id(i, true), near), (on_accent(i), over)].into_iter().chain(reaction.then_some((in_ink(i), ink))) {
                let mut rgba = Vec::with_capacity(g.coverage.len() * 4);
                for &a in g.coverage {
                    rgba.extend_from_slice(&[byte(color.r), byte(color.g), byte(color.b), byte(a as f32 / 255.0 * color.a)]);
                }
                images.insert(image, Image { w: g.side, h: g.side, rgba });
            }
        }
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_made_at_both_sizes_and_draws_something() {
        for g in ROW_GLYPHS {
            assert!(find(g.name, LIST).is_some() && find(g.name, MENU).is_some() && find(g.name, PREVIEW).is_some(), "{}", g.name);
            assert!(g.coverage.iter().filter(|&&a| a > 128).count() > 10, "{} at {}", g.name, g.drawn);
        }
    }
}
