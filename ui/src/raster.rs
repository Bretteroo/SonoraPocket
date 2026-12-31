// SPDX-License-Identifier: AGPL-3.0-only

//! A software rasterizer for the draw list. The simulator and the snapshot
//! tests use it; the player draws the same list on its GPU.

use crate::color::Color;
use crate::draw::{Cmd, DrawList, Rect};
use crate::shape;
use crate::image::{Image, Images};
use crate::text::Fonts;

/// An opaque picture, three floats per pixel in display (gamma) space.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    px: Vec<[f32; 3]>,
    /// Where drawing may land: left, top, right, bottom, in pixels.
    clip: (u32, u32, u32, u32),
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Canvas {
        Canvas { w, h, px: vec![[0.0; 3]; (w * h) as usize], clip: (0, 0, w, h) }
    }

    pub fn draw(&mut self, list: &DrawList, fonts: &Fonts, images: &Images) {
        self.clip = (0, 0, self.w, self.h);
        for cmd in &list.cmds {
            match *cmd {
                Cmd::Clip { rect } => {
                    self.clip = match rect {
                        Some(r) => {
                            let [left, top, right, bottom] = crate::draw::clip_pixels(r);
                            let (w, h) = (self.w as f32, self.h as f32);
                            (left.clamp(0.0, w) as u32, top.clamp(0.0, h) as u32, right.clamp(0.0, w) as u32, bottom.clamp(0.0, h) as u32)
                        }
                        None => (0, 0, self.w, self.h),
                    }
                }
                Cmd::Fill { rect, radius, color } => self.rounded(rect, radius, None, color),
                Cmd::Stroke { rect, radius, width, color } => self.rounded(rect, radius, Some(width), color),
                Cmd::Gradient { rect, top, bottom } => self.gradient(rect, top, bottom),
                Cmd::Disc { cx, cy, radius, color } => self.disc(cx, cy, radius, color),
                Cmd::Image { rect, id, alpha, radius } => {
                    if let Some(image) = images.get(id) {
                        self.image(rect, image, alpha, radius);
                    }
                }
                Cmd::Shadow { rect, radius, drop, blur, color } => self.shadow(rect, radius, drop, blur, color),
                Cmd::Glyph { x, y, key, color } => {
                    if let Some(bitmap) = fonts.bitmap(key) {
                        self.glyph(x, y, bitmap.w, bitmap.h, &bitmap.data, color);
                    }
                }
            }
        }
    }

    /// The pixel at (x, y) as 0x00RRGGBB.
    pub fn rgb(&self, x: u32, y: u32) -> u32 {
        let p = self.px[(y * self.w + x) as usize];
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        (c(p[0]) << 16) | (c(p[1]) << 8) | c(p[2])
    }

    fn blend(&mut self, x: u32, y: u32, color: Color, coverage: f32) {
        let a = color.a * coverage;
        if a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        p[0] += (color.r - p[0]) * a;
        p[1] += (color.g - p[1]) * a;
        p[2] += (color.b - p[2]) * a;
    }

    /// The pixel range a box touches, clipped to the canvas.
    fn span(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<(u32, u32, u32, u32)> {
        let (cl, ct, cr, cb) = self.clip;
        let left = x0.floor().max(cl as f32);
        let top = y0.floor().max(ct as f32);
        let right = x1.ceil().min(cr as f32);
        let bottom = y1.ceil().min(cb as f32);
        if left >= right || top >= bottom {
            return None;
        }
        Some((left as u32, top as u32, right as u32, bottom as u32))
    }

    fn rounded(&mut self, rect: Rect, radius: f32, stroke: Option<f32>, color: Color) {
        let Some((left, top, right, bottom)) = self.span(rect.x, rect.y, rect.x + rect.w, rect.y + rect.h) else {
            return;
        };
        for y in top..bottom {
            for x in left..right {
                let coverage = shape::rounded(x as f32 + 0.5, y as f32 + 0.5, rect, radius, stroke);
                if coverage > 0.0 {
                    self.blend(x, y, color, coverage);
                }
            }
        }
    }

    fn gradient(&mut self, rect: Rect, top_color: Color, bottom_color: Color) {
        let Some((left, top, right, bottom)) = self.span(rect.x, rect.y, rect.x + rect.w, rect.y + rect.h) else {
            return;
        };
        for y in top..bottom {
            let t = ((y as f32 + 0.5 - rect.y) / rect.h).clamp(0.0, 1.0);
            let color = top_color.lerp(bottom_color, t);
            for x in left..right {
                self.blend(x, y, color, 1.0);
            }
        }
    }

    fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        let Some((left, top, right, bottom)) = self.span(cx - radius, cy - radius, cx + radius, cy + radius) else {
            return;
        };
        for y in top..bottom {
            for x in left..right {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let coverage = shape::disc((dx * dx + dy * dy).sqrt() / radius);
                if coverage > 0.0 {
                    self.blend(x, y, color, coverage);
                }
            }
        }
    }

    fn shadow(&mut self, rect: Rect, radius: f32, drop: f32, blur: f32, color: Color) {
        let cast = Rect { y: rect.y + drop, ..rect };
        let all = cast.grown(shape::shadow_reach(blur));
        let Some((left, top, right, bottom)) = self.span(all.x, all.y, all.x + all.w, all.y + all.h) else {
            return;
        };
        let hidden = shape::hides(rect, radius);
        let columns: Vec<f32> = (left..right).map(|x| x as f32 + 0.5).collect();
        let rows: Vec<f32> = (top..bottom).map(|y| y as f32 + 0.5).collect();
        let there = shape::shadow(&columns, &rows, cast, radius, blur);
        for (y, there) in (top..bottom).zip(there.chunks_exact(columns.len())) {
            for (x, there) in (left..right).zip(there) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                if px > hidden.x && px < hidden.x + hidden.w && py > hidden.y && py < hidden.y + hidden.h {
                    continue;
                }
                self.blend(x, y, color, *there);
            }
        }
    }

    fn image(&mut self, rect: Rect, image: &Image, alpha: f32, radius: f32) {
        let Some((left, top, right, bottom)) = self.span(rect.x, rect.y, rect.x + rect.w, rect.y + rect.h) else {
            return;
        };
        // Read between the picture's points, as the graphics card does.
        let at = |x: i64, y: i64, c: usize| image.rgba[((y.clamp(0, image.h as i64 - 1) as u32 * image.w + x.clamp(0, image.w as i64 - 1) as u32) * 4) as usize + c] as f32 / 255.0;
        for y in top..bottom {
            let v = (y as f32 + 0.5 - rect.y) / rect.h * image.h as f32 - 0.5;
            let (v0, fv) = (v.floor() as i64, v - v.floor());
            for x in left..right {
                let u = (x as f32 + 0.5 - rect.x) / rect.w * image.w as f32 - 0.5;
                let (u0, fu) = (u.floor() as i64, u - u.floor());
                let c = |c: usize| {
                    let top = at(u0, v0, c) + (at(u0 + 1, v0, c) - at(u0, v0, c)) * fu;
                    let bottom = at(u0, v0 + 1, c) + (at(u0 + 1, v0 + 1, c) - at(u0, v0 + 1, c)) * fu;
                    top + (bottom - top) * fv
                };
                let color = Color { r: c(0), g: c(1), b: c(2), a: alpha * c(3) };
                let inside = if radius > 0.0 { shape::rounded(x as f32 + 0.5, y as f32 + 0.5, rect, radius, None) } else { 1.0 };
                self.blend(x, y, color, inside);
            }
        }
    }

    fn glyph(&mut self, x: i32, y: i32, w: u32, h: u32, data: &[u8], color: Color) {
        for gy in 0..h {
            let (cl, ct, cr, cb) = self.clip;
            let py = y + gy as i32;
            if py < ct as i32 || py >= cb as i32 {
                continue;
            }
            for gx in 0..w {
                let px = x + gx as i32;
                if px < cl as i32 || px >= cr as i32 {
                    continue;
                }
                let coverage = data[(gy * w + gx) as usize];
                if coverage != 0 {
                    self.blend(px as u32, py as u32, color, coverage as f32 / 255.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_covers_its_inside_and_nothing_else() {
        let mut canvas = Canvas::new(20, 20);
        let mut list = DrawList::default();
        list.fill(Rect::new(4.0, 4.0, 10.0, 10.0), 0.0, Color::WHITE);
        canvas.draw(&list, &Fonts::new(), &Images::default());
        assert_eq!(canvas.rgb(8, 8), 0xffffff);
        assert_eq!(canvas.rgb(4, 4), 0xffffff);
        assert_eq!(canvas.rgb(3, 8), 0x000000);
        assert_eq!(canvas.rgb(14, 8), 0x000000);
    }

    #[test]
    fn rounded_corner_is_cut() {
        let mut canvas = Canvas::new(20, 20);
        let mut list = DrawList::default();
        list.fill(Rect::new(0.0, 0.0, 20.0, 20.0), 10.0, Color::WHITE);
        canvas.draw(&list, &Fonts::new(), &Images::default());
        assert_eq!(canvas.rgb(0, 0), 0x000000);
        assert_eq!(canvas.rgb(10, 10), 0xffffff);
    }

    #[test]
    fn stroke_leaves_the_middle_empty() {
        let mut canvas = Canvas::new(20, 20);
        let mut list = DrawList::default();
        list.stroke(Rect::new(2.0, 2.0, 16.0, 16.0), 0.0, 2.0, Color::WHITE);
        canvas.draw(&list, &Fonts::new(), &Images::default());
        assert_eq!(canvas.rgb(2, 10), 0xffffff);
        assert_eq!(canvas.rgb(10, 10), 0x000000);
    }

    #[test]
    fn shapes_off_the_canvas_are_ignored() {
        let mut canvas = Canvas::new(8, 8);
        let mut list = DrawList::default();
        list.fill(Rect::new(-50.0, -50.0, 10.0, 10.0), 2.0, Color::WHITE);
        list.disc(100.0, 100.0, 10.0, Color::WHITE);
        canvas.draw(&list, &Fonts::new(), &Images::default());
        assert_eq!(canvas.rgb(0, 0), 0x000000);
    }
}
