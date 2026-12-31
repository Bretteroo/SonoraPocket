// SPDX-License-Identifier: AGPL-3.0-only

//! The draw list as textured quads, for a GPU with one simple shader.
//!
//! Everything samples a texture and multiplies it by a color. Glyphs and
//! shape masks live in one atlas of coverage values; pictures have a texture
//! each. Most of it is quads. A picture whose corners are cut round, a large
//! shape with small corners, and a list's arc are triangles that fade out over
//! the last pixel of their edge. The fragment shader does no arithmetic on texture
//! coordinates, which is what a Mali-400, as in the Y2, needs.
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
/// screen, if their corners are large as well, as those of Home's ring are.
/// All others are triangles, and so are smaller ones that are broad both ways:
/// the mask of a cover's ground would take much of the atlas, and as it goes
/// from one page to another it would take one for each frame. So is a very
/// large arc, for the same reason: a list's goes along with the pages, and the
/// mask of all that it spans is not sent before the screen's next refresh.
const SMALL_SHAPE: f32 = 128.0;
const SMALL_CORNER: f32 = 32.0;
const BROAD_SHAPE: f32 = 48.0;
const GREAT_ARC: f32 = 256.0;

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

/// A run of vertices (three to a triangle) drawn with one texture.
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
enum MaskOf {
    Fill,
    Stroke,
    Shadow,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MaskKey {
    of: MaskOf,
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
                Cmd::Image { rect, id, alpha, radius } => {
                    let tint = Color::WHITE.alpha(alpha);
                    if radius < 0.05 {
                        self.quad(Texture::Image(id), snap(rect), [0.0, 0.0, 1.0, 1.0], [tint; 4]);
                    } else {
                        self.rounded(Texture::Image(id), rect, radius, None, tint);
                    }
                }
                Cmd::Shadow { rect, radius, drop, blur, color } => self.shadow(rect, radius, drop, blur, color)?,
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
        let broad = radius <= SMALL_CORNER && (!small || rect.w.min(rect.h) > BROAD_SHAPE);
        if broad || (stroke.is_some() && radius >= GREAT_ARC) {
            self.rounded(Texture::Atlas, rect, radius, stroke, color);
            return Ok(());
        }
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
            of: if stroke.is_some() { MaskOf::Stroke } else { MaskOf::Fill },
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

    /// A rounded rectangle, or the outline just inside its edge, as triangles:
    /// `shape::rounded` with no mask. Lines run around it, each so far inside
    /// its edge as to have so much of the color, and from one to the next the
    /// color comes or goes evenly, as that has it.
    fn rounded(&mut self, texture: Texture, rect: Rect, radius: f32, stroke: Option<f32>, color: Color) {
        let half = rect.w.min(rect.h) / 2.0;
        if half <= 0.0 {
            return;
        }
        // (What is thinner than a pixel has less than all of its color.)
        let lines = match stroke {
            None => vec![(-0.5, 0.0), (half.min(0.5), half.min(0.5) + 0.5)],
            Some(width) if width <= 1.0 => vec![(-0.5, 0.0), (width / 2.0, width / 2.0 + 0.5), (width + 0.5, 0.0)],
            Some(width) => vec![(-0.5, 0.0), (0.5, 1.0), (width - 0.5, 1.0), (width + 0.5, 0.0)],
        };
        let r = radius.min(half);
        // So many to a corner that no line is off its arc by a tenth of a
        // pixel.
        let steps = (2.0 * r.sqrt()).ceil().max(1.0) as usize;
        let turns: Vec<(f32, f32)> = (0..=steps).map(|step| (step as f32 / steps as f32 * std::f32::consts::FRAC_PI_2).sin_cos()).collect();
        let white = self.white_uv();
        let vertex = |x: f32, y: f32, share: f32| Vertex {
            pos: [x, y],
            uv: if texture == Texture::Atlas { [white[0], white[1]] } else { [(x - rect.x) / rect.w, (y - rect.y) / rect.h] },
            color: [color.r, color.g, color.b, color.a * share],
        };
        let around = |&(inside, share): &(f32, f32)| -> Vec<Vertex> {
            let (middle, round) = (r.max(inside).min(half), (r - inside).max(0.0));
            let (left, top, right, bottom) = (rect.x + middle, rect.y + middle, rect.x + rect.w - middle, rect.y + rect.h - middle);
            let corners = [(right, bottom), (left, bottom), (left, top), (right, top)];
            let places = corners.iter().enumerate().flat_map(|(corner, middle)| turns.iter().map(move |turn| (corner, middle, turn)));
            places
                .map(|(corner, &(x, y), &(sin, cos))| {
                    let (a, b) = (cos * round, sin * round);
                    let (dx, dy) = [(a, b), (-b, a), (-a, -b), (b, -a)][corner];
                    vertex(x + dx, y + dy, share)
                })
                .collect()
        };
        let lines: Vec<(f32, Vec<Vertex>)> = lines.iter().map(|line| (line.1, around(line))).collect();
        let next = |n: usize| (n + 1) % (4 * (steps + 1));
        // (Most of a list's arc is beyond the screen.)
        let (w, h) = (crate::screen().0 as f32, crate::screen().1 as f32);
        let beyond = |a: &Vertex, b: &Vertex, by: f32| a.pos[0].max(b.pos[0]) < -by || a.pos[1].max(b.pos[1]) < -by || a.pos[0].min(b.pos[0]) > w + by || a.pos[1].min(b.pos[1]) > h + by;
        for pair in lines.windows(2) {
            let (out, inside) = (&pair[0].1, &pair[1].1);
            for n in 0..out.len() {
                if stroke.is_some_and(|width| beyond(&out[n], &out[next(n)], width + 1.0)) {
                    continue;
                }
                self.triangle(texture, [out[n], out[next(n)], inside[n]]);
                self.triangle(texture, [inside[n], out[next(n)], inside[next(n)]]);
            }
        }
        if let (None, Some((share, edge))) = (stroke, lines.last()) {
            let middle = vertex(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, *share);
            for n in 0..edge.len() {
                self.triangle(texture, [middle, edge[n], edge[next(n)]]);
            }
        }
    }

    /// What a rounded rectangle casts on the ground about it. All corners of
    /// a shadow are alike, and its sides are the same all along, so its mask
    /// is that of one corner.
    fn shadow(&mut self, rect: Rect, radius: f32, drop: f32, blur: f32, color: Color) -> Result<(), Full> {
        // A corner takes this much of its shape, from where there is nothing
        // of the shadow to where there is all of it; a small shape has its
        // middle before that. In a soft one the points of the mask may be
        // further apart, and its corners as round as another cover's nearly
        // are: a cover on its way then needs few masks.
        let reach = shape::shadow_reach(blur);
        let (apart, steps) = if blur < 8.0 { (0.5, 4.0) } else { ((blur / 8.0).floor(), 1.0) };
        let (radius, side) = ((radius * steps).round() / steps, rect.w.min(rect.h));
        let corner = reach + (reach + radius).min(side / 2.0);
        let points = (corner / apart).ceil() as u32 + 1;
        let quarter = |v: f32| (v * 4.0).round() as u32;
        let key = MaskKey { of: MaskOf::Shadow, geometry: [quarter(corner), quarter(radius), quarter(blur), 0, 0, 0] };
        let slot = match self.masks.get(&key) {
            Some(slot) => *slot,
            None => {
                let slot = self.shelves.take(points, points).ok_or(Full)?;
                let square = Rect::new(reach, reach, 2.0 * (corner - reach), 2.0 * (corner - reach));
                let along: Vec<f32> = (0..points).map(|n| n as f32 * apart).collect();
                let data = shape::shadow(&along, &along, square, radius, blur).into_iter().map(|there| (there * 255.0 + 0.5) as u8).collect();
                self.uploads.push(Upload { x: slot.x, y: slot.y, w: points, h: points, data });
                self.masks.insert(key, slot);
                slot
            }
        };
        // Its columns and rows: a corner, what is between two of them, and a
        // corner the other way around; and where they are in the mask, whose
        // points are in the middle of its texels.
        let all = Rect { y: rect.y + drop, ..rect }.grown(reach);
        let texel = |start: u32, away: f32| (start as f32 + 0.5 + away / apart) / ATLAS_SIZE as f32;
        let cuts = |from: f32, long: f32, start: u32| {
            let (none, whole) = (texel(start, 0.0), texel(start, corner));
            [(from, from + corner, none, whole), (from + corner, from + long - corner, whole, whole), (from + long - corner, from + long, whole, none)]
        };
        let (columns, rows) = (cuts(all.x, all.w, slot.x), cuts(all.y, all.h, slot.y));
        // Only about the shape that casts it, on its four sides: under it no
        // shadow is seen, and as a page fades none may show through.
        let hidden = shape::hides(rect, radius);
        let (left, top, right, bottom) = (all.x, all.y, all.x + all.w, all.y + all.h);
        let (inner_right, inner_bottom) = (hidden.x + hidden.w, hidden.y + hidden.h);
        let clip = self.clip;
        for side in [[left, top, right, hidden.y], [left, inner_bottom, right, bottom], [left, hidden.y, hidden.x, inner_bottom], [inner_right, hidden.y, right, inner_bottom]] {
            self.clip = Some(clip.map_or(side, |clip| [side[0].max(clip[0]), side[1].max(clip[1]), side[2].min(clip[2]), side[3].min(clip[3])]));
            for (y0, y1, v0, v1) in rows {
                for (x0, x1, u0, u1) in columns {
                    self.quad(Texture::Atlas, Rect::new(x0, y0, x1 - x0, y1 - y0), [u0, v0, u1, v1], [color; 4]);
                }
            }
        }
        self.clip = clip;
        Ok(())
    }

    /// One triangle, or what is left of it inside the clip.
    fn triangle(&mut self, texture: Texture, corners: [Vertex; 3]) {
        let Some([left, top, right, bottom]) = self.clip else { return self.push(texture, &corners) };
        let sides = [(0, left, 1.0), (1, top, 1.0), (0, right, -1.0), (1, bottom, -1.0)];
        let inside = |v: &Vertex, (axis, edge, way): (usize, f32, f32)| (v.pos[axis] - edge) * way;
        if sides.iter().all(|side| corners.iter().all(|v| inside(v, *side) >= 0.0)) {
            return self.push(texture, &corners);
        }
        let mut shape = corners.to_vec();
        for side in sides {
            let whole = std::mem::take(&mut shape);
            for (n, a) in whole.iter().enumerate() {
                let b = &whole[(n + 1) % whole.len()];
                let (from, to) = (inside(a, side), inside(b, side));
                if from >= 0.0 {
                    shape.push(*a);
                }
                if (from >= 0.0) != (to >= 0.0) {
                    let t = from / (from - to);
                    let mix = |a: f32, b: f32| a + (b - a) * t;
                    shape.push(Vertex {
                        pos: std::array::from_fn(|i| mix(a.pos[i], b.pos[i])),
                        uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
                        color: std::array::from_fn(|i| mix(a.color[i], b.color[i])),
                    });
                }
            }
        }
        for n in 2..shape.len() {
            self.push(texture, &[shape[0], shape[n - 1], shape[n]]);
        }
    }

    fn push(&mut self, texture: Texture, vertices: &[Vertex]) {
        let (first, count) = (self.vertices.len() as u32, vertices.len() as u32);
        self.vertices.extend_from_slice(vertices);
        match self.batches.last_mut() {
            Some(batch) if batch.texture == texture => batch.count += count,
            _ => self.batches.push(Batch { texture, first, count }),
        }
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
        let corner = |x: f32, y: f32, u: f32, v: f32, c: Color| Vertex { pos: [x, y], uv: [u, v], color: [c.r, c.g, c.b, c.a] };
        let tl = corner(r.x, r.y, uv[0], uv[1], colors[0]);
        let tr = corner(r.x + r.w, r.y, uv[2], uv[1], colors[1]);
        let bl = corner(r.x, r.y + r.h, uv[0], uv[3], colors[2]);
        let br = corner(r.x + r.w, r.y + r.h, uv[2], uv[3], colors[3]);
        self.push(texture, &[tl, tr, bl, bl, tr, br]);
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

    /// Draw the tessellated frame the way the GPU would: each pixel whose
    /// middle is in a triangle, once where two of them meet, with textures
    /// read between their points.
    fn render(t: &Tessellator, atlas: &[u8], images: &Images) -> Vec<[f32; 3]> {
        let (w, h) = (crate::screen().0 as usize, crate::screen().1 as usize);
        let mut out = vec![[0.0f32; 3]; w * h];
        for batch in &t.batches {
            let image = match batch.texture {
                Texture::Atlas => None,
                Texture::Image(id) => match images.get(id) {
                    Some(image) => Some(image),
                    None => continue,
                },
            };
            let (tw, th) = image.map_or((ATLAS_SIZE, ATLAS_SIZE), |i| (i.w, i.h));
            let texel = |x: i64, y: i64| -> [f32; 4] {
                let at = y.clamp(0, th as i64 - 1) as usize * tw as usize + x.clamp(0, tw as i64 - 1) as usize;
                image.map_or_else(|| [1.0, 1.0, 1.0, atlas[at] as f32 / 255.0], |i| std::array::from_fn(|c| i.rgba[at * 4 + c] as f32 / 255.0))
            };
            for triangle in t.vertices[batch.first as usize..(batch.first + batch.count) as usize].chunks_exact(3) {
                let (a, mut b, mut c) = (triangle[0], triangle[1], triangle[2]);
                // In whole parts of a pixel, as a GPU has them: where two
                // triangles meet, each point is then in one of them.
                const PARTS: i64 = 256;
                let place = |v: &Vertex| v.pos.map(|p| (p * PARTS as f32).round() as i64);
                // How far a point is to one side of the line between two.
                let side = |from: [i64; 2], to: [i64; 2], x: i64, y: i64| (to[0] - from[0]) * (y - from[1]) - (to[1] - from[1]) * (x - from[0]);
                let mut area = side(place(&a), place(&b), place(&c)[0], place(&c)[1]);
                if area < 0 {
                    std::mem::swap(&mut b, &mut c);
                    area = -area;
                }
                if area == 0 {
                    continue;
                }
                let at = [place(&a), place(&b), place(&c)];
                // Of a pixel's middle that is right on an edge: the one triangle
                // has it whose left or upper edge that is.
                let has = |from: [i64; 2], to: [i64; 2], d: i64| d > 0 || (d == 0 && (to[1] < from[1] || (to[1] == from[1] && to[0] > from[0])));
                let reach = |i: usize, end: usize| {
                    let (first, last) = (at.iter().map(|p| p[i]).min().unwrap(), at.iter().map(|p| p[i]).max().unwrap());
                    (first.div_euclid(PARTS).max(0) as usize)..((last.div_euclid(PARTS) + 1).clamp(0, end as i64) as usize)
                };
                for y in reach(1, h) {
                    for x in reach(0, w) {
                        let (px, py) = (x as i64 * PARTS + PARTS / 2, y as i64 * PARTS + PARTS / 2);
                        let (of_a, of_b, of_c) = (side(at[1], at[2], px, py), side(at[2], at[0], px, py), side(at[0], at[1], px, py));
                        if !(has(at[1], at[2], of_a) && has(at[2], at[0], of_b) && has(at[0], at[1], of_c)) {
                            continue;
                        }
                        let share = [of_a, of_b, of_c].map(|of| of as f32 / area as f32);
                        let mix = |of: fn(&Vertex, usize) -> f32, i: usize| of(&a, i) * share[0] + of(&b, i) * share[1] + of(&c, i) * share[2];
                        let (u, v) = (mix(|v, i| v.uv[i], 0) * tw as f32 - 0.5, mix(|v, i| v.uv[i], 1) * th as f32 - 0.5);
                        let (u0, v0) = (u.floor(), v.floor());
                        let [near, right, under, across] = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| texel(u0 as i64 + i, v0 as i64 + j));
                        let read = |i: usize| {
                            let (top, bottom) = (near[i] + (right[i] - near[i]) * (u - u0), under[i] + (across[i] - under[i]) * (u - u0));
                            top + (bottom - top) * (v - v0)
                        };
                        let of = |i: usize| mix(|v, i| v.color[i], i) * read(i);
                        let there = of(3);
                        let p = &mut out[y * w + x];
                        for (i, p) in p.iter_mut().enumerate() {
                            *p += (of(i) - *p) * there;
                        }
                    }
                }
            }
        }
        out
    }

    /// How far the two ways of drawing a list are apart: over the whole
    /// screen, and where they are furthest.
    fn apart(list: &DrawList, fonts: &Fonts, images: &Images) -> (f64, f32) {
        let (w, h) = crate::screen();
        let mut canvas = Canvas::new(w, h);
        canvas.draw(list, fonts, images);
        let mut t = Tessellator::new();
        let mut atlas = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
        t.build(list, fonts);
        assert!(t.reset, "the first frame starts the atlas");
        apply(&t, &mut atlas);
        let drawn = render(&t, &atlas, images);
        let (mut total, mut worst) = (0.0f64, 0.0f32);
        for y in 0..h {
            for x in 0..w {
                let rgb = canvas.rgb(x, y);
                for (i, shift) in [16, 8, 0].iter().enumerate() {
                    let diff = (((rgb >> shift) & 0xff) as f32 / 255.0 - drawn[(y * w + x) as usize][i]).abs();
                    total += diff as f64;
                    worst = worst.max(diff);
                }
            }
        }
        (total / (w * h * 3) as f64, worst)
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
    fn the_players_picture_is_the_software_one() {
        // On a dark ground and on a light one.
        let light = crate::style::ALL.iter().position(|s| s.light && s.motion.is_none()).unwrap();
        for style in [crate::style::BASIC_BLACK, light] {
            let mut app = sample_app(style);
            app.tick(4.0);
            let mut fonts = Fonts::new();
            let mut list = DrawList::default();
            app.draw(&mut list, &mut fonts);
            let (mean, worst) = apart(&list, &fonts, &app.images);
            assert!(mean < 0.004, "style {style}: mean difference {mean}");
            assert!(worst < 0.6, "style {style}: worst difference {worst}");
        }
    }

    /// A picture whose colors go from one side to the other.
    fn colors(images: &mut Images) -> ImageId {
        let side = 64;
        let rgba = (0..side * side).flat_map(|i| [(i % side * 4) as u8, (i / side * 4) as u8, 90, 255]).collect();
        images.insert(7, crate::image::Image { w: side, h: side, rgba });
        7
    }

    #[test]
    fn what_is_cut_round_is_the_same_on_the_player() {
        let mut images = Images::default();
        let id = colors(&mut images);
        // On whole pixels, and on its way between two pages.
        for at in [Rect::new(20.0, 48.0, 220.0, 220.0), Rect::new(30.3, 51.7, 171.4, 171.4), Rect::new(21.0, 102.0, 99.0, 99.0), Rect::new(24.0, 90.0, 32.0, 32.0)] {
            for radius in [4.0, 10.3, at.w / 2.0] {
                let mut list = DrawList::default();
                list.gradient(Rect::new(0.0, 0.0, 480.0, 360.0), Color::rgb(0x204060), Color::rgb(0xe0d8c8));
                list.cut_image(at, radius, id, 0.9);
                let (mean, worst) = apart(&list, &Fonts::new(), &images);
                assert!(mean < 0.0015 && worst < 0.08, "{at:?} by {radius}: {mean} and {worst}");
            }
        }
        // The large shapes that are drawn without a mask, thin and wide ones
        // among them, a pane that is broad but small, and a list's arc.
        for (at, radius, width) in [
            (Rect::new(19.0, 47.0, 222.0, 222.0), 11.3, Some(1.0)),
            (Rect::new(40.2, 60.6, 210.5, 40.0), 6.0, Some(1.0)),
            (Rect::new(40.0, 60.0, 210.0, 40.0), 6.0, Some(2.5)),
            (Rect::new(20.0, 300.4, 301.7, 4.0), 2.0, None),
            (Rect::new(20.0, 300.0, 300.0, 0.6), 0.3, None),
            (Rect::new(12.0, 60.0, 240.0, 180.0), 8.0, None),
            (Rect::new(12.0, 60.0, 61.0, 61.0), 7.2, None),
            (Rect::new(183.7, 210.6 - 521.6, 1043.2, 1043.2), 521.6, Some(1.0)),
        ] {
            let mut list = DrawList::default();
            match width {
                Some(width) => list.stroke(at, radius, width, Color::WHITE),
                None => list.fill(at, radius, Color::WHITE),
            }
            let (mean, worst) = apart(&list, &Fonts::new(), &images);
            assert!(mean < 0.0015 && worst < 0.1, "{at:?} by {radius}, {width:?}: {mean} and {worst}");
        }
    }

    #[test]
    fn what_is_cut_round_stays_inside_the_clip() {
        let mut images = Images::default();
        let id = colors(&mut images);
        let mut list = DrawList::default();
        list.clip(Some(Rect::new(40.0, 60.0, 120.0, 90.0)));
        list.shadow(Rect::new(30.0, 80.0, 100.0, 100.0), 8.0, 6.4, 17.6, Color::WHITE.alpha(0.5));
        list.cut_image(Rect::new(30.0, 80.0, 100.0, 100.0), 30.0, id, 1.0);
        list.clip(None);
        list.cut_image(Rect::new(200.0, 80.0, 100.0, 100.0), 30.0, id, 1.0);
        let (mean, worst) = apart(&list, &Fonts::new(), &images);
        assert!(mean < 0.0015 && worst < 0.08, "{mean} and {worst}");
    }

    #[test]
    fn a_shadow_is_the_same_on_the_player() {
        // A large cover's, dark and light, a small one's, and one of a shape
        // that is smaller than its shadow is soft.
        for (at, radius, drop, blur) in [
            (Rect::new(60.0, 48.0, 220.0, 220.0), 10.3, 6.4, 17.6),
            (Rect::new(60.0, 48.0, 220.0, 220.0), 10.3, 0.8, 1.6),
            (Rect::new(60.4, 70.2, 90.0, 90.0), 6.4, 6.4, 16.0),
            (Rect::new(60.0, 70.0, 40.0, 40.0), 4.0, 6.4, 17.6),
        ] {
            let mut list = DrawList::default();
            list.shadow(at, radius, drop, blur, Color::WHITE);
            let (mean, worst) = apart(&list, &Fonts::new(), &Images::default());
            assert!(mean < 0.0015 && worst < 0.03, "{at:?}, {blur}: {mean} and {worst}");
        }
    }

    #[test]
    fn a_cover_on_its_way_takes_no_room_in_the_atlas() {
        let mut images = Images::default();
        let id = colors(&mut images);
        let mut t = Tessellator::new();
        t.uploaded();
        let mut texels = 0;
        for step in 0..30 {
            let side = 120.0 + 100.0 * step as f32 / 29.0;
            let at = Rect::new(20.5, 48.2, side, side);
            let mut list = DrawList::default();
            let radius = 7.1 + 3.2 * step as f32 / 29.0;
            crate::view::stand_off(&mut list, &crate::style::ALL[crate::style::RUNNING_NEON], at, radius);
            list.fill(at, radius, Color::WHITE);
            list.cut_image(at, radius, id, 1.0);
            t.build(&list, &Fonts::new());
            assert!(!t.reset);
            texels += t.uploads.iter().map(|up| up.data.len()).sum::<usize>();
            t.uploaded();
        }
        assert!(texels > 0 && texels < 10_000, "{texels}");
    }

    #[test]
    fn pages_on_their_way_send_the_player_little() {
        // From Now Playing to its menu and back, with the arc of the list and
        // the cover going along: what has to be sent for a frame is ready
        // long before the screen shows the next one.
        let mut app = sample_app(crate::style::BASIC_BLACK);
        let mut fonts = Fonts::new();
        let mut t = Tessellator::new();
        let mut frame = |app: &mut App, dt: f32| {
            app.tick(dt);
            let mut list = DrawList::default();
            app.draw(&mut list, &mut fonts);
            t.build(&list, &fonts);
            assert!(!t.reset || dt > 0.1);
            let texels = t.uploads.iter().map(|up| up.data.len()).sum::<usize>();
            t.uploaded();
            texels
        };
        frame(&mut app, 4.0);
        app.input(crate::input::Input::Select);
        frame(&mut app, 1.0);
        for key in [crate::input::Input::Select, crate::input::Input::Back] {
            app.input(key);
            let sent: Vec<usize> = (0..24).map(|_| frame(&mut app, 1.0 / 64.0)).collect();
            // (The first has the letters of the page that comes.)
            assert!(sent[1..].iter().all(|texels| *texels < 8_000), "{sent:?}");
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
