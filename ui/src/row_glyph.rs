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

/// The image of a glyph in the color that stands on the accent: made only
/// for the check of a tick.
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
        if self.made == Some(want) && images.contains(id(0, true)) {
            return;
        }
        self.made = Some(want);
        for (i, g) in ROW_GLYPHS.iter().enumerate() {
            // Each in the colors it is shown in, and no other: a preview is
            // never at rest, and it is most of the pixels.
            let check = g.drawn == LIST && g.name == "Check";
            let reaction = g.drawn == LIST && REACTIONS.iter().any(|(_, name)| *name == g.name);
            for (image, color, shown) in [(id(i, false), rest, g.drawn != PREVIEW), (id(i, true), near, true), (on_accent(i), over, check), (in_ink(i), ink, reaction)] {
                if shown {
                    images.insert(image, Image::of_shape(g.side, g.coverage, color));
                }
            }
        }
    }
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

    #[test]
    fn a_glyph_is_there_in_every_color_it_is_shown_in() {
        let (mut images, mut tinted) = (Images::default(), Tinted::default());
        let mut tint = |images: &mut Images, near| tinted.tint(images, Color::WHITE, near, Color::BLACK, Color::WHITE);
        tint(&mut images, Color::WHITE);
        for (i, g) in ROW_GLYPHS.iter().enumerate() {
            assert!(images.contains(id(i, true)) && images.contains(id(i, false)) == (g.drawn != PREVIEW), "{} at {}", g.name, g.drawn);
        }
        assert!(images.contains(on_accent(find("Check", LIST).unwrap())));
        assert!(REACTIONS.iter().all(|(_, name)| images.contains(in_ink(find(name, LIST).unwrap()))));
        // They are made again for another color, and only then.
        let made = |images: &Images| images.generation(id(0, true));
        let first = made(&images);
        tint(&mut images, Color::WHITE);
        assert_eq!(made(&images), first);
        tint(&mut images, Color::BLACK);
        assert_ne!(made(&images), first);
    }
}
