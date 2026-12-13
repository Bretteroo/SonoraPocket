// SPDX-License-Identifier: AGPL-3.0-only

//! The draw list: what a frame is made of, back to front.
//!
//! Every command is something a small GPU can draw as one quad, so the
//! software rasterizer and a GLES renderer can share the list.

use crate::color::Color;
use crate::image::ImageId;
use crate::text::GlyphKey;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
}

#[derive(Clone, Debug)]
pub enum Cmd {
    /// A filled rectangle with rounded corners. A radius of half the short
    /// side gives a pill or a circle.
    Fill { rect: Rect, radius: f32, color: Color },
    /// The outline of a rounded rectangle, drawn inside its edge.
    Stroke { rect: Rect, radius: f32, width: f32, color: Color },
    /// A top-to-bottom gradient.
    Gradient { rect: Rect, top: Color, bottom: Color },
    /// A disc that is flat in the middle and soft at the rim.
    Disc { cx: f32, cy: f32, radius: f32, color: Color },
    /// A picture scaled to fill the rectangle.
    Image { rect: Rect, id: ImageId, alpha: f32 },
    /// One glyph from the text cache, placed by its top left corner.
    Glyph { x: i32, y: i32, key: GlyphKey, color: Color },
}

#[derive(Default)]
pub struct DrawList {
    pub cmds: Vec<Cmd>,
}

impl DrawList {
    pub fn clear(&mut self) {
        self.cmds.clear();
    }

    pub fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.cmds.push(Cmd::Fill { rect, radius, color });
    }

    pub fn stroke(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.cmds.push(Cmd::Stroke { rect, radius, width, color });
    }

    pub fn gradient(&mut self, rect: Rect, top: Color, bottom: Color) {
        self.cmds.push(Cmd::Gradient { rect, top, bottom });
    }

    pub fn image(&mut self, rect: Rect, id: ImageId, alpha: f32) {
        self.cmds.push(Cmd::Image { rect, id, alpha });
    }

    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        self.cmds.push(Cmd::Disc { cx, cy, radius, color });
    }
}
