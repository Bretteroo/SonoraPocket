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

    /// The same with its edges on whole pixels, where they are sharp.
    pub fn whole(self) -> Rect {
        let (x, y) = (self.x.round(), self.y.round());
        Rect::new(x, y, (self.x + self.w).round() - x, (self.y + self.h).round() - y)
    }

    /// The same with every edge so much further out, or in, if that is less
    /// than nothing.
    pub fn grown(self, by: f32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
}

#[derive(Clone, Debug, PartialEq)]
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
    /// A picture scaled to fill the rectangle, its corners cut round.
    Image { rect: Rect, id: ImageId, alpha: f32, radius: f32 },
    /// What a rounded rectangle casts on the ground about it, `drop` further
    /// down (CSS's box-shadow): soft over `blur` to either side of its edge.
    /// Nothing is drawn where the rectangle itself is.
    Shadow { rect: Rect, radius: f32, drop: f32, blur: f32, color: Color },
    /// One glyph from the text cache, placed by its top left corner.
    Glyph { x: i32, y: i32, key: GlyphKey, color: Color },
    /// What follows is drawn only inside this rectangle, in whole pixels,
    /// until the next one; None draws on the whole screen again.
    Clip { rect: Option<Rect> },
}

/// A clip's edges as whole pixels: left, top, right, bottom.
pub fn clip_pixels(r: Rect) -> [f32; 4] {
    [r.x.round(), r.y.round(), (r.x + r.w).round(), (r.y + r.h).round()]
}

#[derive(Default)]
pub struct DrawList {
    pub cmds: Vec<Cmd>,
}

impl DrawList {
    /// Move the commands from `from` to `to` across by `dx`, and fade
    /// them by `k`.
    pub fn shift_fade(&mut self, from: usize, to: usize, dx: f32, k: f32) {
        let to = to.min(self.cmds.len());
        for cmd in &mut self.cmds[from.min(to)..to] {
            match cmd {
                Cmd::Fill { rect, color, .. } | Cmd::Stroke { rect, color, .. } | Cmd::Shadow { rect, color, .. } => {
                    rect.x += dx;
                    *color = color.fade(k);
                }
                Cmd::Gradient { rect, top, bottom } => {
                    rect.x += dx;
                    *top = top.fade(k);
                    *bottom = bottom.fade(k);
                }
                Cmd::Disc { cx, color, .. } => {
                    *cx += dx;
                    *color = color.fade(k);
                }
                Cmd::Image { rect, alpha, .. } => {
                    rect.x += dx;
                    *alpha *= k;
                }
                Cmd::Glyph { x, color, .. } => {
                    *x += dx.round() as i32;
                    *color = color.fade(k);
                }
                Cmd::Clip { rect } => {
                    if let Some(rect) = rect {
                        rect.x += dx;
                    }
                }
            }
        }
    }

    /// Moves the commands from `from` to `to` down by `dy` (up when it is
    /// less than nothing).
    pub fn shift_y(&mut self, from: usize, to: usize, dy: f32) {
        let to = to.min(self.cmds.len());
        for cmd in &mut self.cmds[from.min(to)..to] {
            match cmd {
                Cmd::Fill { rect, .. } | Cmd::Stroke { rect, .. } | Cmd::Gradient { rect, .. } | Cmd::Image { rect, .. } | Cmd::Shadow { rect, .. } => rect.y += dy,
                Cmd::Disc { cy, .. } => *cy += dy,
                Cmd::Glyph { y, .. } => *y += dy.round() as i32,
                Cmd::Clip { rect } => {
                    if let Some(rect) = rect {
                        rect.y += dy;
                    }
                }
            }
        }
    }

    /// Draw only inside `rect` (whole pixels) from here, or everywhere
    /// again with None.
    pub fn clip(&mut self, rect: Option<Rect>) {
        self.cmds.push(Cmd::Clip { rect });
    }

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
        self.cut_image(rect, 0.0, id, alpha);
    }

    /// A picture with its corners cut round.
    pub fn cut_image(&mut self, rect: Rect, radius: f32, id: ImageId, alpha: f32) {
        self.cmds.push(Cmd::Image { rect, id, alpha, radius });
    }

    pub fn shadow(&mut self, rect: Rect, radius: f32, drop: f32, blur: f32, color: Color) {
        self.cmds.push(Cmd::Shadow { rect, radius, drop, blur, color });
    }

    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        self.cmds.push(Cmd::Disc { cx, cy, radius, color });
    }
}
