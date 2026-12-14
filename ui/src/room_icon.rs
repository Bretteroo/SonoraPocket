// SPDX-License-Identifier: AGPL-3.0-only

//! The picture a room carries, as CR300 draws it (its roomicons.jsx). The
//! speakers keep one name per room (`x-rincon-roomicon:<name>`); each name
//! has a picture, and a room with none gets the lamp. The pictures were
//! drawn when the interface was built; here they are made into images in
//! the colors they are shown in.

use crate::color::Color;
use crate::image::{Image, ImageId, Images};

pub struct Picture {
    pub name: &'static str,
    pub size: u32,
    pub coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/room_icons.rs"));

/// The size the status line shows a room's picture at; the rest are for
/// rows.
pub const STATUS: u32 = 18;
/// The size of a row's picture where the wheel is.
pub const ROW: u32 = 36;

const ID: ImageId = 0x524f_4f4d_0000_0000;

/// A pocket player (body, screen and wheel), at row size, for the row that
/// stands for this player rather than a room.
pub const PLAYER: ImageId = ID + 0xffff;

/// How much of each pixel of the player picture is covered, `side` pixels
/// a side, sampled four by four.
fn player_coverage(side: u32) -> Vec<u8> {
    let s = side as f32 / 36.0;
    let rounded = |x: f32, y: f32, (l, t, r, b, rad): (f32, f32, f32, f32, f32)| {
        let dx = (l + rad - x).max(x - (r - rad)).max(0.0);
        let dy = (t + rad - y).max(y - (b - rad)).max(0.0);
        x >= l && x <= r && y >= t && y <= b && dx * dx + dy * dy <= rad * rad
    };
    let inside = |x: f32, y: f32| {
        let (x, y) = (x / s, y / s);
        let body = rounded(x, y, (9.0, 2.0, 27.0, 34.0, 3.5)) && !rounded(x, y, (10.6, 3.6, 25.4, 32.4, 2.0));
        let screen = rounded(x, y, (12.5, 6.0, 23.5, 15.5, 1.0));
        let d = ((x - 18.0).powi(2) + (y - 24.5).powi(2)).sqrt();
        body || screen || (4.4..=5.8).contains(&d) || d <= 1.6
    };
    let mut out = Vec::with_capacity((side * side) as usize);
    for py in 0..side {
        for px in 0..side {
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    hits += inside(px as f32 + (sx as f32 + 0.5) / 4.0, py as f32 + (sy as f32 + 0.5) / 4.0) as u32;
                }
            }
            out.push((hits * 255 / 16) as u8);
        }
    }
    out
}

/// The picture's name for a room's icon.
pub fn picture(uri: &str) -> &'static str {
    let key = uri.strip_prefix("x-rincon-roomicon:").unwrap_or(uri);
    KINDS.iter().find(|(k, _)| *k == key).map_or("lamp", |(_, picture)| picture)
}

fn index(name: &str, size: u32) -> Option<usize> {
    PICTURES.iter().position(|p| p.name == name && p.size == size)
}

/// The image of a room's picture at `size`, once `tint` has made it.
pub fn id(uri: &str, size: u32) -> Option<ImageId> {
    index(picture(uri), size).map(|i| ID + i as ImageId)
}

/// The colors the pictures were last made in: the status line's and the
/// rows'.
#[derive(Default)]
pub struct Tinted {
    status: Option<u64>,
    rows: Option<u64>,
}

fn key(color: Color) -> u64 {
    color.hex() as u64 | ((color.a * 255.0) as u64) << 32
}

impl Tinted {
    /// Make the pictures again where their color has changed: the status
    /// line's in `status`, the rows' in `rows`.
    pub fn tint(&mut self, images: &mut Images, status: Color, rows: Color) {
        for (want, was, small) in [(status, &mut self.status, true), (rows, &mut self.rows, false)] {
            if *was == Some(key(want)) && images.contains(ID + if small { 0 } else { 1 }) {
                continue;
            }
            *was = Some(key(want));
            if !small {
                images.insert(PLAYER, tinted(&player_coverage(ROW), ROW, want));
            }
            for (i, p) in PICTURES.iter().enumerate() {
                if (p.size == STATUS) != small {
                    continue;
                }
                images.insert(ID + i as ImageId, tinted(p.coverage, p.size, want));
            }
        }
    }
}

fn tinted(coverage: &[u8], size: u32, color: Color) -> Image {
    let mut rgba = Vec::with_capacity(coverage.len() * 4);
    for &a in coverage {
        rgba.extend_from_slice(&[byte(color.r), byte(color.g), byte(color.b), byte(a as f32 / 255.0 * color.a)]);
    }
    Image { w: size, h: size, rgba }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_room_name_has_a_picture_and_an_unknown_one_the_lamp() {
        for (key, _) in KINDS {
            assert!(id(&format!("x-rincon-roomicon:{key}"), ROW).is_some(), "{key}");
        }
        assert_eq!(picture("x-rincon-roomicon:kitchen"), "cutlery");
        assert_eq!(picture(""), "lamp");
        assert_eq!(picture("x-rincon-roomicon:nowhere"), "lamp");
    }
}
