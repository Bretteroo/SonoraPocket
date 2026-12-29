// SPDX-License-Identifier: AGPL-3.0-only

//! What is shown where a row has no picture, or one that would not come:
//! CR300's tiles (`defaultArtOf` and `DefaultArt` in its Library.jsx) and
//! Sonora's own pictures for what is missing (Icons.jsx). Drawn when the
//! interface was built; here tinted for the style that is on.

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::drum::BASELINE_SHIFT;
use crate::image::{Image, ImageId, Images};
use crate::model::Item;
use crate::style::{surface, Style};
use crate::text::{Fonts, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandIn {
    /// The tile with nothing on it, while a picture is on its way.
    Plain,
    /// A category, an album, a folder of files.
    Folder,
    Station,
    /// Two notes: a playlist, or another list of songs.
    Notes,
    /// A song.
    Track,
    /// A song on its album's page, by its number there.
    Number(usize),
    /// A playlist, at the head of its own page.
    Playlist,
    /// A service's playlist to add a song to.
    Container,
    /// A record: a picture that was named and would not load, an album at
    /// the head of its own page, and anything else that has none.
    Disc,
    /// A row that can't be played, by its glyph's index in `row_glyph`.
    Barred(usize),
}

/// How one of the drawings gets its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    /// The style's own for the marks on these tiles.
    Mark,
    /// The dim ink of a row at rest.
    Dim,
    /// It has colors of its own.
    Own,
}

struct Drawn {
    name: &'static str,
    side: u32,
    ink: Ink,
    pixels: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/stand_ins.rs"));

const ID: ImageId = 0x5354_414e_4400_0000;

/// How large CR300 draws a song's number, at this screen's size.
const NUMBER: f32 = 15.0 * 0.8;

/// How much of the dim ink some of them have over their tile.
const TINT: f32 = 0.06;

impl StandIn {
    /// What an item has that names no picture. CR300 leaves the tile of one
    /// that is neither a list nor a station bare; here it has the picture
    /// that Sonora's other themes give it, so that no row is empty.
    pub fn of(item: &Item) -> StandIn {
        // The library's own categories and a share's folders are folders.
        let category = item.id.strip_prefix("A:").is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase()));
        if category || item.id.starts_with("S:") {
            return StandIn::Folder;
        }
        let kind = item.item_type.as_str();
        let radio = item.uri.strip_prefix("x-sonosapi-").and_then(|rest| rest.split_once(':')).is_some_and(|(what, _)| matches!(what, "radio" | "stream" | "hls"));
        let playlist = kind == "playlist" || item.kind == "playlist";
        if !playlist && (matches!(kind, "stream" | "program") || matches!(item.kind.as_str(), "station" | "stream") || radio) {
            return StandIn::Station;
        }
        if item.is_container {
            // An album, a bare container, a shelf, and a list of albums are
            // folders; any other list is one of songs.
            let folder = !playlist && matches!(kind, "" | "album" | "container" | "collection" | "albumList");
            return if folder { StandIn::Folder } else { StandIn::Notes };
        }
        let song = matches!(if kind.is_empty() { item.kind.as_str() } else { kind }, "track" | "episode");
        if song { StandIn::Track } else { StandIn::Disc }
    }

    /// What a row has while the picture it names is on its way: the tile of
    /// its kind, or a bare one where that is a drawing of what is missing.
    pub fn meanwhile(self) -> StandIn {
        match self {
            tile @ (StandIn::Folder | StandIn::Station | StandIn::Notes) => tile,
            _ => StandIn::Plain,
        }
    }

    /// Whether the left of a list has it as large as a picture. The others
    /// are the size of a row's mark there.
    pub fn full(self) -> bool {
        matches!(self, StandIn::Track | StandIn::Playlist | StandIn::Disc)
    }

    fn name(self) -> &'static str {
        match self {
            StandIn::Plain | StandIn::Number(_) | StandIn::Barred(_) => "",
            StandIn::Folder => "Folder",
            StandIn::Station => "Station",
            StandIn::Notes => "Notes",
            StandIn::Track => "Track",
            StandIn::Playlist => "Playlist",
            StandIn::Container => "Container",
            StandIn::Disc => "Disc",
        }
    }

    /// The drawing on it, at the size nearest to `side`.
    pub(crate) fn picture(self, side: f32) -> Option<ImageId> {
        if let StandIn::Barred(index) = self {
            return Some(crate::row_glyph::id(index, false));
        }
        let away = |drawn: &Drawn| (drawn.side as f32 - side).abs();
        let of_name = DRAWN.iter().enumerate().filter(|(_, drawn)| drawn.name == self.name());
        of_name.min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b))).map(|(index, _)| ID + index as ImageId)
    }

    /// Draw it in `rect`, `scale` for the size of its words and `alpha` for
    /// how much of it there is.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, rect: Rect, radius: f32, scale: f32, alpha: f32) {
        let tile = style.surface(surface::TILE);
        let ground = match self {
            StandIn::Plain | StandIn::Folder | StandIn::Station | StandIn::Notes => Some(style.surface(surface::DEFART)),
            StandIn::Number(_) | StandIn::Playlist | StandIn::Barred(_) => Some(tile),
            StandIn::Track | StandIn::Disc => Some(tile.lerp(style.ink, style.dim * TINT)),
            StandIn::Container => None,
        };
        if let Some(ground) = ground {
            list.fill(rect, radius, ground.fade(alpha));
        }
        if let StandIn::Number(n) = self {
            let text = TextStyle { size: NUMBER * scale, weight: 400, color: style.ink.alpha(style.faint * alpha) };
            fonts.draw_centered(list, &format!("{n:02}"), rect.x + rect.w / 2.0, rect.y + rect.h / 2.0 + text.size * BASELINE_SHIFT, text);
        }
        if let Some(id) = self.picture(rect.w) {
            list.image(rect, id, alpha);
        }
    }
}

/// The colors the drawings were last made in.
#[derive(Default)]
pub struct Tinted {
    made: Option<(u32, u32, u32)>,
}

impl Tinted {
    /// Make the drawings again where the style's colors have changed.
    pub fn tint(&mut self, images: &mut Images, mark: Color, dim: Color) {
        let want = (mark.hex(), dim.hex(), (dim.a * 255.0) as u32);
        let there = images.contains(ID);
        if self.made == Some(want) && there {
            return;
        }
        self.made = Some(want);
        for (id, drawn) in (ID..).zip(DRAWN) {
            let color = match drawn.ink {
                Ink::Own if there => continue,
                Ink::Own => {
                    images.insert(id, Image { w: drawn.side, h: drawn.side, rgba: drawn.pixels.to_vec() });
                    continue;
                }
                Ink::Mark => mark,
                Ink::Dim => dim,
            };
            images.insert(id, Image::of_shape(drawn.side, drawn.pixels, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style;

    fn item(json: &str) -> Item {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn what_has_no_picture_gets_the_tile_of_its_kind() {
        let of = |json: &str| StandIn::of(&item(json));
        // The library: its categories, a share, and what is in them.
        assert_eq!(of(r#"{"id":"A:TRACKS","is_container":true}"#), StandIn::Folder);
        assert_eq!(of(r#"{"id":"A:PLAYLISTS","kind":"playlist","is_container":true}"#), StandIn::Folder, "a category, though it is of playlists");
        assert_eq!(of(r#"{"id":"S://SHELF/Music","is_container":true}"#), StandIn::Folder);
        assert_eq!(of(r#"{"id":"A:GENRE/Folk","kind":"genre","is_container":true}"#), StandIn::Folder);
        assert_eq!(of(r#"{"id":"A:PLAYLISTS/One.m3u","kind":"playlist","is_container":true}"#), StandIn::Notes);
        // A service's, by the type it gives.
        for kind in ["", "container", "collection", "albumList", "album"] {
            assert_eq!(of(&format!(r#"{{"id":"x","item_type":"{kind}","is_container":true}}"#)), StandIn::Folder, "{kind}");
        }
        for kind in ["playlist", "trackList", "artist", "artistTrackList", "genre", "show"] {
            assert_eq!(of(&format!(r#"{{"id":"x","item_type":"{kind}","is_container":true}}"#)), StandIn::Notes, "{kind}");
        }
        for (kind, tile) in [("track", StandIn::Track), ("episode", StandIn::Track), ("audiobook", StandIn::Disc), ("playlist", StandIn::Disc), ("", StandIn::Disc)] {
            assert_eq!(of(&format!(r#"{{"id":"x","item_type":"{kind}"}}"#)), tile, "{kind}");
        }
        assert_eq!(of(r#"{"id":"A:TRACKS/One.mp3","kind":"track"}"#), StandIn::Track, "a song of the library");
        // Stations, by their type, their kind, or their address.
        for json in [r#"{"item_type":"program"}"#, r#"{"item_type":"stream"}"#, r#"{"kind":"station"}"#, r#"{"kind":"favorite","uri":"x-sonosapi-stream:s1?sid=254"}"#, r#"{"uri":"x-sonosapi-hls:a"}"#, r#"{"uri":"x-sonosapi-radio:a"}"#] {
            assert_eq!(of(json), StandIn::Station, "{json}");
        }
        assert_eq!(of(r#"{"kind":"favorite","uri":"x-rincon-cpcontainer:1006206cx"}"#), StandIn::Disc);
        assert_eq!(of(r#"{"id":"SQ:4","kind":"playlist","is_container":true,"uri":"file:///jffs/settings/savedqueues.rsq#4"}"#), StandIn::Notes);
    }

    #[test]
    fn each_is_drawn_and_can_be_told_from_the_rest() {
        let (mut images, mut tinted) = (Images::default(), Tinted::default());
        let black = &style::ALL[style::BASIC_BLACK];
        tinted.tint(&mut images, black.surface(surface::DEFART_MARK), black.ink.alpha(black.dim));
        let marks = [StandIn::Folder, StandIn::Station, StandIn::Notes, StandIn::Track, StandIn::Playlist, StandIn::Container, StandIn::Disc];
        for side in [32.0, 61.0, 99.0] {
            let drawn: Vec<ImageId> = marks.iter().map(|m| m.picture(side).unwrap()).collect();
            for (i, id) in drawn.iter().enumerate() {
                let image = images.get(*id).unwrap();
                let covered = image.rgba.chunks_exact(4).filter(|p| p[3] > 128).count();
                assert!(covered * 50 > (image.w * image.h) as usize, "{:?} at {side}", marks[i]);
                assert!(drawn[..i].iter().all(|other| images.get(*other).unwrap().rgba != image.rgba), "{:?} at {side}", marks[i]);
            }
        }
        // The size it is drawn at in a row, at the left, and in a picture's
        // place there.
        for (what, sides) in [(StandIn::Folder, &[32u32, 61, 99][..]), (StandIn::Disc, &[32, 99]), (StandIn::Track, &[32, 99]), (StandIn::Container, &[32, 61])] {
            for side in sides {
                assert_eq!(images.get(what.picture(*side as f32).unwrap()).unwrap().w, *side, "{what:?}");
            }
        }
        assert_eq!((StandIn::Plain.picture(32.0), StandIn::Number(3).picture(32.0)), (None, None));
        // While a picture is on its way nothing says that it is missing.
        for (what, meanwhile) in [(StandIn::Folder, StandIn::Folder), (StandIn::Station, StandIn::Station), (StandIn::Notes, StandIn::Notes), (StandIn::Track, StandIn::Plain), (StandIn::Disc, StandIn::Plain), (StandIn::Playlist, StandIn::Plain), (StandIn::Container, StandIn::Plain)] {
            assert_eq!(what.meanwhile(), meanwhile);
        }
    }

    #[test]
    fn the_marks_follow_the_style_and_the_record_does_not() {
        let (mut images, mut tinted) = (Images::default(), Tinted::default());
        let made = |images: &Images, what: StandIn| images.generation(what.picture(32.0).unwrap()).unwrap();
        tinted.tint(&mut images, Color::WHITE, Color::WHITE);
        let (folder, disc) = (made(&images, StandIn::Folder), made(&images, StandIn::Disc));
        tinted.tint(&mut images, Color::WHITE, Color::WHITE);
        assert_eq!((made(&images, StandIn::Folder), made(&images, StandIn::Disc)), (folder, disc));
        tinted.tint(&mut images, Color::BLACK, Color::WHITE);
        assert_ne!(made(&images, StandIn::Folder), folder);
        assert_eq!(made(&images, StandIn::Disc), disc);
    }

    /// CR300 has these for Basic Black as colors, and for every other style as
    /// shares of the ink. Its blacks have a trace of blue that the shares do
    /// not.
    #[test]
    fn basic_blacks_tiles_are_cr300s() {
        let black = &style::ALL[style::BASIC_BLACK];
        for (share, color) in [(surface::PLATE, 0x111113), (surface::TILE, 0x151517), (surface::DEFART, 0x17171a), (surface::DEFART_MARK, 0x5d5e66), (surface::INITIALS, 0x1b1b1e)] {
            let (ours, theirs) = (black.surface(share).hex(), color);
            let apart = [16, 8, 0].map(|at| ((ours >> at) & 0xff) as i32 - ((theirs >> at) & 0xff) as i32);
            assert!(apart.iter().all(|d| d.abs() <= 8), "{ours:06x} for {theirs:06x}");
        }
    }

    #[test]
    fn a_mark_can_be_seen_on_its_tile_in_every_style() {
        for style in &style::ALL {
            let (tile, mark) = (style.surface(surface::DEFART), style.surface(surface::DEFART_MARK));
            assert!(style::contrast(tile, mark) > 1.6, "{}: {:.2}", style.id, style::contrast(tile, mark));
        }
    }
}
