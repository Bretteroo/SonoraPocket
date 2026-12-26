// SPDX-License-Identifier: AGPL-3.0-only

//! The draw list as textured quads, for a GPU with one simple shader.
//!
//! Everything is a quad that samples a texture and multiplies it by a
//! color. Glyphs and shape masks live in one atlas of coverage values;
//! pictures have a texture each. The fragment shader does no arithmetic on
//! texture coordinates, which is what a Mali-400, as in the Y2, needs.
//!
//! This module only builds the vertices and says what to upload. The host
//! owns the GL calls.

use std::collections::HashMap;

use crate::color::Color;
use crate::draw::{Cmd, DrawList, Rect};
use crate::image::ImageId;
use crate::shape;
use crate::text::{Fonts, GlyphKey, Quickly};

pub const ATLAS_SIZE: u32 = 1024;
const DISC_SIZE: u32 = 64;
const WHITE_SIZE: u32 = 4;
/// Shapes up to this size are cached by size alone and drawn on whole
/// pixels. Larger ones are rasterized where they stand, clipped to the
/// screen.
const SMALL_SHAPE: f32 = 128.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Texture {
    Atlas,
    Image(ImageId),
}

/// A run of vertices (six per quad) drawn with one texture.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub texture: Texture,
    pub first: u32,
    pub count: u32,
}

/// New coverage data for a region of the atlas, one byte per texel.
pub struct Upload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Slot {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// The place of what was left out.
const NOWHERE: Slot = Slot { x: 0, y: 0, w: 0, h: 0 };

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MaskKey {
    stroke: bool,
    /// Size, radius and stroke width in quarter pixels for small shapes;
    /// the bit patterns of the full geometry for large ones.
    geometry: [u32; 6],
}

/// A shelf packer: slots fill rows left to right, rows stack downward.
struct Shelves {
    x: u32,
    y: u32,
    row_h: u32,
}

impl Shelves {
    fn new() -> Shelves {
        Shelves { x: 0, y: 0, row_h: 0 }
    }

    /// A slot with a one texel margin on every side, so neighbors do not
    /// bleed into each other under linear filtering.
    fn take(&mut self, w: u32, h: u32) -> Option<Slot> {
        let (pw, ph) = (w + 2, h + 2);
        if pw > ATLAS_SIZE || ph > ATLAS_SIZE {
            return None;
        }
        if self.x + pw > ATLAS_SIZE {
            self.y += self.row_h;
            self.x = 0;
            self.row_h = 0;
        }
        if self.y + ph > ATLAS_SIZE {
            return None;
        }
        let slot = Slot { x: self.x + 1, y: self.y + 1, w, h };
        self.x += pw;
        self.row_h = self.row_h.max(ph);
        Some(slot)
    }
}

struct Full;

pub struct Tessellator {
    shelves: Shelves,
    glyphs: Quickly<GlyphKey, Slot>,
    masks: HashMap<MaskKey, Slot>,
    white: Slot,
    disc: Slot,
    pub vertices: Vec<Vertex>,
    pub batches: Vec<Batch>,
    /// Atlas regions to upload before drawing this frame.
    pub uploads: Vec<Upload>,
    /// True when the atlas was started over: clear the texture, then apply
    /// the uploads.
    pub reset: bool,
    /// Where quads may land, as `Cmd::Clip` last set it: left, top, right,
    /// bottom.
    clip: Option<[f32; 4]>,
}

impl Default for Tessellator {
    fn default() -> Self {
        Self::new()
    }
}

impl Tessellator {
    pub fn new() -> Tessellator {
        let mut t = Tessellator {
            shelves: Shelves::new(),
            glyphs: Quickly::default(),
            masks: HashMap::new(),
            white: NOWHERE,
            disc: NOWHERE,
            vertices: Vec::new(),
            batches: Vec::new(),
            uploads: Vec::new(),
            reset: false,
            clip: None,
        };
        t.start_over();
        t
    }

    fn start_over(&mut self) {
        self.shelves = Shelves::new();
        self.glyphs.clear();
        self.masks.clear();
        self.uploads.clear();
        self.reset = true;

        let white = self.shelves.take(WHITE_SIZE, WHITE_SIZE).expect("room in an empty atlas");
        self.uploads.push(Upload { x: white.x, y: white.y, w: WHITE_SIZE, h: WHITE_SIZE, data: vec![255; (WHITE_SIZE * WHITE_SIZE) as usize] });
        self.white = white;

        let disc = self.shelves.take(DISC_SIZE, DISC_SIZE).expect("room in an empty atlas");
        let half = DISC_SIZE as f32 / 2.0;
        let mut data = Vec::with_capacity((DISC_SIZE * DISC_SIZE) as usize);
        for y in 0..DISC_SIZE {
            for x in 0..DISC_SIZE {
                let dx = x as f32 + 0.5 - half;
                let dy = y as f32 + 0.5 - half;
                data.push((shape::disc((dx * dx + dy * dy).sqrt() / half) * 255.0 + 0.5) as u8);
            }
        }
        self.uploads.push(Upload { x: disc.x, y: disc.y, w: DISC_SIZE, h: DISC_SIZE, data });
        self.disc = disc;
    }

    /// Call once the uploads have reached the texture.
    pub fn uploaded(&mut self) {
        self.uploads.clear();
        self.reset = false;
    }

    /// Turn a draw list into vertices and batches, and add what the atlas
    /// still lacks to `uploads`.
    pub fn build(&mut self, list: &DrawList, fonts: &Fonts) {
        // Each time the atlas fills up, start it over and lay this frame out
        // again. One frame's letters and shapes always fit. The shades some
        // letters stand in are large: they get half of it at the most, and
        // none if the rest needs more than the other half.
        let mut shades = [Some(ATLAS_SIZE / 2), Some(0)].into_iter();
        let mut built = self.try_build(list, fonts, None);
        while let (Err(Full), Some(shades)) = (&built, shades.next()) {
            self.start_over();
            built = self.try_build(list, fonts, shades);
        }
    }

    /// `shades` is how far down the atlas shades may go, if not as far as
    /// everything else.
    fn try_build(&mut self, list: &DrawList, fonts: &Fonts, shades: Option<u32>) -> Result<(), Full> {
        self.vertices.clear();
        self.batches.clear();
        self.clip = None;
        for cmd in &list.cmds {
            match *cmd {
                Cmd::Clip { rect } => self.clip = rect.map(crate::draw::clip_pixels),
                Cmd::Gradient { rect, top, bottom } => {
                    let r = snap(rect);
                    self.quad(Texture::Atlas, r, self.white_uv(), [top, top, bottom, bottom]);
                }
                Cmd::Fill { rect, radius, color } if radius < 0.05 => {
                    let r = snap(rect);
                    self.quad(Texture::Atlas, r, self.white_uv(), [color; 4]);
                }
                Cmd::Fill { rect, radius, color } => self.shape(rect, radius, None, color)?,
                Cmd::Stroke { rect, radius, width, color } => self.shape(rect, radius, Some(width), color)?,
                Cmd::Disc { cx, cy, radius, color } => {
                    let r = Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
                    let uv = slot_uv(self.disc);
                    self.quad(Texture::Atlas, r, uv, [color; 4]);
                }
                Cmd::Image { rect, id, alpha } => {
                    let tint = Color::WHITE.alpha(alpha);
                    self.quad(Texture::Image(id), snap(rect), [0.0, 0.0, 1.0, 1.0], [tint; 4]);
                }
                Cmd::Glyph { x, y, key, color } => {
                    let slot = match self.glyphs.get(&key) {
                        Some(Slot { w: 0, .. }) => continue,
                        Some(slot) => *slot,
                        None => {
                            let Some(bitmap) = fonts.bitmap(key) else { continue };
                            if key.shade > 0 && shades.is_some_and(|end| self.shelves.y + bitmap.h > end) {
                                self.glyphs.insert(key, NOWHERE);
                                continue;
                            }
                            let slot = self.shelves.take(bitmap.w, bitmap.h).ok_or(Full)?;
                            self.uploads.push(Upload { x: slot.x, y: slot.y, w: bitmap.w, h: bitmap.h, data: bitmap.data.clone() });
                            self.glyphs.insert(key, slot);
                            slot
                        }
                    };
                    let r = Rect::new(x as f32, y as f32, slot.w as f32, slot.h as f32);
                    self.quad(Texture::Atlas, r, slot_uv(slot), [color; 4]);
                }
            }
        }
        Ok(())
    }

    fn white_uv(&self) -> [f32; 4] {
        // One point in the middle of the white block.
        let u = (self.white.x as f32 + WHITE_SIZE as f32 / 2.0) / ATLAS_SIZE as f32;
        let v = (self.white.y as f32 + WHITE_SIZE as f32 / 2.0) / ATLAS_SIZE as f32;
        [u, v, u, v]
    }

    fn shape(&mut self, rect: Rect, radius: f32, stroke: Option<f32>, color: Color) -> Result<(), Full> {
        let small = rect.w.max(rect.h) <= SMALL_SHAPE;
        // Where the mask sits on screen, and the shape's place inside it.
        let (left, top, w, h, local) = if small {
            let local = Rect::new(0.0, 0.0, rect.w, rect.h);
            (rect.x.round(), rect.y.round(), rect.w.ceil().max(1.0), rect.h.ceil().max(1.0), local)
        } else {
            let left = rect.x.floor().max(0.0);
            let top = rect.y.floor().max(0.0);
            let right = (rect.x + rect.w).ceil().min(crate::screen().0 as f32);
            let bottom = (rect.y + rect.h).ceil().min(crate::screen().1 as f32);
            if right <= left || bottom <= top {
                return Ok(());
            }
            (left, top, right - left, bottom - top, Rect::new(rect.x - left, rect.y - top, rect.w, rect.h))
        };
        let quarter = |v: f32| (v * 4.0).round() as u32;
        let width = stroke.unwrap_or(0.0);
        let key = MaskKey {
            stroke: stroke.is_some(),
            geometry: if small {
                [quarter(rect.w), quarter(rect.h), quarter(radius), quarter(width), 0, 0]
            } else {
                [rect.x.to_bits(), rect.y.to_bits(), rect.w.to_bits(), rect.h.to_bits(), radius.to_bits(), width.to_bits()]
            },
        };
        let slot = match self.masks.get(&key) {
            Some(slot) => *slot,
            None => {
                let slot = self.shelves.take(w as u32, h as u32).ok_or(Full)?;
                let mut data = Vec::with_capacity((slot.w * slot.h) as usize);
                for y in 0..slot.h {
                    for x in 0..slot.w {
                        let c = shape::rounded(x as f32 + 0.5, y as f32 + 0.5, local, radius, stroke);
                        data.push((c * 255.0 + 0.5) as u8);
                    }
                }
                self.uploads.push(Upload { x: slot.x, y: slot.y, w: slot.w, h: slot.h, data });
                self.masks.insert(key, slot);
                slot
            }
        };
        self.quad(Texture::Atlas, Rect::new(left, top, w, h), slot_uv(slot), [color; 4]);
        Ok(())
    }

    /// Two triangles. `uv` is left, top, right, bottom; `colors` are the
    /// corners in the order top left, top right, bottom left, bottom right.
    fn quad(&mut self, texture: Texture, r: Rect, uv: [f32; 4], colors: [Color; 4]) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        // Trimmed to the clip, with its picture and its colors trimmed alike.
        let (r, uv, colors) = match self.clip {
            None => (r, uv, colors),
            Some([left, top, right, bottom]) => {
                let (x0, y0) = (r.x.max(left), r.y.max(top));
                let (x1, y1) = ((r.x + r.w).min(right), (r.y + r.h).min(bottom));
                if x1 <= x0 || y1 <= y0 {
                    return;
                }
                let (fx0, fx1) = ((x0 - r.x) / r.w, (x1 - r.x) / r.w);
                let (fy0, fy1) = ((y0 - r.y) / r.h, (y1 - r.y) / r.h);
                let u = |f: f32| uv[0] + (uv[2] - uv[0]) * f;
                let v = |f: f32| uv[1] + (uv[3] - uv[1]) * f;
                let at = |fx: f32, fy: f32| {
                    let top = colors[0].lerp(colors[1], fx);
                    let bottom = colors[2].lerp(colors[3], fx);
                    top.lerp(bottom, fy)
                };
                (
                    Rect::new(x0, y0, x1 - x0, y1 - y0),
                    [u(fx0), v(fy0), u(fx1), v(fy1)],
                    [at(fx0, fy0), at(fx1, fy0), at(fx0, fy1), at(fx1, fy1)],
                )
            }
        };
        let first = self.vertices.len() as u32;
        let corner = |x: f32, y: f32, u: f32, v: f32, c: Color| Vertex { pos: [x, y], uv: [u, v], color: [c.r, c.g, c.b, c.a] };
        let tl = corner(r.x, r.y, uv[0], uv[1], colors[0]);
        let tr = corner(r.x + r.w, r.y, uv[2], uv[1], colors[1]);
        let bl = corner(r.x, r.y + r.h, uv[0], uv[3], colors[2]);
        let br = corner(r.x + r.w, r.y + r.h, uv[2], uv[3], colors[3]);
        self.vertices.extend_from_slice(&[tl, tr, bl, bl, tr, br]);
        match self.batches.last_mut() {
            Some(batch) if batch.texture == texture => batch.count += 6,
            _ => self.batches.push(Batch { texture, first, count: 6 }),
        }
    }
}

fn slot_uv(slot: Slot) -> [f32; 4] {
    let s = ATLAS_SIZE as f32;
    [slot.x as f32 / s, slot.y as f32 / s, (slot.x + slot.w) as f32 / s, (slot.y + slot.h) as f32 / s]
}

/// Move a rectangle's edges to whole pixels, keeping thin ones visible.
fn snap(rect: Rect) -> Rect {
    let x = rect.x.round();
    let y = rect.y.round();
    let w = ((rect.x + rect.w).round() - x).max(if rect.w >= 0.5 { 1.0 } else { 0.0 });
    let h = ((rect.y + rect.h).round() - y).max(if rect.h >= 0.5 { 1.0 } else { 0.0 });
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::image::Images;
    use crate::model::Event;
    use crate::sample;
    use crate::raster::Canvas;

    fn sample_app(style: usize) -> App {
        let mut app = App::new(crate::app::Settings { style, room_name: "Study".into(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.set_time(21, 41);
        app.set_battery(Some(0.8));
        app
    }

    /// Draw the tessellated frame the way the GPU would: nearest texel,
    /// straight alpha. Only the atlas is sampled; pictures are skipped.
    fn render(t: &Tessellator, atlas: &[u8]) -> Vec<[f32; 3]> {
        let (w, h) = (crate::screen().0 as usize, crate::screen().1 as usize);
        let mut out = vec![[0.0f32; 3]; w * h];
        // Pictures are left out here as the software side leaves them out.
        let atlas_quads = t.batches.iter().filter(|b| matches!(b.texture, Texture::Atlas)).flat_map(|b| (b.first as usize..(b.first + b.count) as usize).step_by(6));
        for quad in atlas_quads.map(|first| &t.vertices[first..first + 6]) {
            let (tl, tr, bl) = (quad[0], quad[1], quad[2]);
            let (x0, y0, x1, y1) = (tl.pos[0], tl.pos[1], tr.pos[0], bl.pos[1]);
            for y in (y0.floor().max(0.0) as usize)..(y1.ceil().min(h as f32) as usize) {
                for x in (x0.floor().max(0.0) as usize)..(x1.ceil().min(w as f32) as usize) {
                    let fx = (x as f32 + 0.5 - x0) / (x1 - x0);
                    let fy = (y as f32 + 0.5 - y0) / (y1 - y0);
                    if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
                        continue;
                    }
                    let u = tl.uv[0] + (tr.uv[0] - tl.uv[0]) * fx;
                    let v = tl.uv[1] + (bl.uv[1] - tl.uv[1]) * fy;
                    let tx = ((u * ATLAS_SIZE as f32) as usize).min(ATLAS_SIZE as usize - 1);
                    let ty = ((v * ATLAS_SIZE as f32) as usize).min(ATLAS_SIZE as usize - 1);
                    let coverage = atlas[ty * ATLAS_SIZE as usize + tx] as f32 / 255.0;
                    let mut c = [0.0f32; 4];
                    for i in 0..4 {
                        c[i] = tl.color[i] + (bl.color[i] - tl.color[i]) * fy;
                    }
                    let a = c[3] * coverage;
                    let p = &mut out[y * w + x];
                    for i in 0..3 {
                        p[i] += (c[i] - p[i]) * a;
                    }
                }
            }
        }
        out
    }

    fn apply(t: &Tessellator, atlas: &mut Vec<u8>) {
        if t.reset {
            atlas.iter_mut().for_each(|b| *b = 0);
        }
        for up in &t.uploads {
            for row in 0..up.h {
                let at = ((up.y + row) * ATLAS_SIZE + up.x) as usize;
                atlas[at..at + up.w as usize].copy_from_slice(&up.data[(row * up.w) as usize..((row + 1) * up.w) as usize]);
            }
        }
    }

    #[test]
    fn quads_match_the_software_picture() {
        // A dark ground and a light one; a picture in motion is an image, which this skips.
        let light = crate::style::ALL.iter().position(|s| s.light && s.motion.is_none()).unwrap();
        for style in [crate::style::BASIC_BLACK, light] {
            let mut app = sample_app(style);
            app.tick(4.0);
            let mut fonts = Fonts::new();
            let mut list = DrawList::default();
            app.draw(&mut list, &mut fonts);

            let mut canvas = Canvas::new(crate::screen().0, crate::screen().1);
            canvas.draw(&list, &fonts, &Images::default());

            let mut t = Tessellator::new();
            let mut atlas = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
            t.build(&list, &fonts);
            assert!(t.reset, "the first frame starts the atlas");
            apply(&t, &mut atlas);
            let quads = render(&t, &atlas);

            let mut total = 0.0f64;
            let mut worst = 0.0f32;
            let (sw, sh) = crate::screen();
            for y in 0..sh {
                for x in 0..sw {
                    let rgb = canvas.rgb(x, y);
                    let p = quads[(y * sw + x) as usize];
                    for (i, shift) in [16, 8, 0].iter().enumerate() {
                        let want = ((rgb >> shift) & 0xff) as f32 / 255.0;
                        let diff = (want - p[i]).abs();
                        total += diff as f64;
                        worst = worst.max(diff);
                    }
                }
            }
            let mean = total / (sw * sh * 3) as f64;
            assert!(mean < 0.004, "style {style}: mean difference {mean}");
            assert!(worst < 0.6, "style {style}: worst difference {worst}");
        }
    }

    #[test]
    fn a_second_frame_uploads_nothing_new() {
        let app = sample_app(crate::style::BASIC_BLACK);
        let mut fonts = Fonts::new();
        let mut list = DrawList::default();
        app.draw(&mut list, &mut fonts);
        let mut t = Tessellator::new();
        t.build(&list, &fonts);
        assert!(!t.uploads.is_empty());
        t.uploaded();
        t.build(&list, &fonts);
        assert!(t.uploads.is_empty() && !t.reset);
        // Home's ring draws its pictures between the text: a few batches.
        assert!(t.batches.len() <= 8, "{}", t.batches.len());
    }

    #[test]
    fn a_full_atlas_starts_over_and_still_draws_the_frame() {
        let mut shelves = Shelves::new();
        while shelves.take(100, 100).is_some() {}
        let app = sample_app(crate::style::BASIC_BLACK);
        let mut fonts = Fonts::new();
        let mut list = DrawList::default();
        app.draw(&mut list, &mut fonts);
        let mut t = Tessellator::new();
        t.shelves = shelves;
        t.uploaded();
        t.build(&list, &fonts);
        assert!(t.reset);
        assert!(t.vertices.len() > 600);
    }

    #[test]
    fn a_page_with_too_many_shades_still_has_all_its_letters() {
        for (sizes, some) in [(12..28, true), (12..42, false)] {
            let mut fonts = Fonts::new();
            let mut list = DrawList::default();
            for size in sizes {
                fonts.draw(&mut list, "The quick brown fox jumps over 1234567890 lazy dogs", 0.0, 40.0, crate::text::TextStyle { size: size as f32, weight: 400, color: Color::WHITE });
            }
            let letters: Vec<(GlyphKey, Cmd)> = list.cmds.iter().filter_map(|cmd| if let Cmd::Glyph { key, .. } = *cmd { Some((key, cmd.clone())) } else { None }).collect();
            list.cmds.clear();
            fonts.make_shades(letters.iter().map(|(key, _)| *key), true);
            list.cmds.extend(letters.iter().map(|(key, _)| Cmd::Glyph { x: 0, y: 0, key: key.shade(true), color: Color::BLACK }));
            list.cmds.extend(letters.iter().map(|(_, cmd)| cmd.clone()));
            let mut t = Tessellator::new();
            t.build(&list, &fonts);
            assert!(letters.iter().all(|(key, _)| t.glyphs[key].w > 0));
            let shades = t.vertices.len() / 6 - letters.len();
            assert!(shades < letters.len() && some == (shades > 0), "{shades} shades for {} letters", letters.len());
            // And the next frame has nothing to do over.
            t.uploaded();
            t.build(&list, &fonts);
            assert!(t.uploads.is_empty() && !t.reset && t.vertices.len() / 6 == letters.len() + shades);
        }
    }
}
