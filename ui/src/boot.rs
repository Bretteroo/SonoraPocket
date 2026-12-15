// SPDX-License-Identifier: AGPL-3.0-only

//! The screen coming on, as CR300 shows it (`Boot` in its index.jsx, with
//! its keyframes in cr300.css): over the style's ground, a ring in the
//! highlight draws itself round the middle with a second, fainter one
//! outside it, the name comes up a letter at a time, then the version,
//! and the whole of it fades away to the app beneath, in step with the
//! sound the app makes coming on.
//!
//! Times and sizes are CR300's, in its 800 by 450 points, placed on the
//! screen as the moving pictures are (`motion::to_sonora`).

use crate::draw::{DrawList, Rect};
use crate::image::{Image, ImageId, Images};
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

/// How long it lasts, in seconds.
pub const LENGTH: f32 = 3.4;
/// When the fade to the app begins, as a part of `LENGTH`.
const FADE_FROM: f32 = 0.82;

/// The rings: radius, stroke, start angle in degrees (as rotated in
/// CR300), delay before drawing and how long drawing takes.
const RING: Ring = Ring { radius: 150.0, stroke: 2.5, start: -220.0, delay: 0.15 };
const RING_OUTER: Ring = Ring { radius: 172.0, stroke: 1.0, start: 40.0, delay: 0.4 };
const RING_TIME: f32 = 1.7;
/// The highlight's glow under the first ring: CSS `drop-shadow` with an
/// 8 point blur, which is a Gaussian of half that deviation.
const GLOW_SIGMA: f32 = 4.0;
/// How far the outer ring's ink shows.
const OUTER_INK: f32 = 0.35;

/// Each letter fades in over this long, the first after `LETTER_FIRST` and
/// each next one `LETTER_STEP` after the one before.
const LETTER_TIME: f32 = 0.7;
const LETTER_FIRST: f32 = 0.3;
const LETTER_STEP: f32 = 0.15;
/// The version: where its baseline is, its size and spacing, and when it
/// rises into place and how far.
const VERSION_BASELINE: f32 = 286.0;
const VERSION_SIZE: f32 = 15.0;
const VERSION_SPACING: f32 = 0.08;
const VERSION_FROM: f32 = 1.3;
const VERSION_RISE: f32 = 8.0;

/// The middle of Sonora's screen, which the rings go round.
const MIDDLE: (f32, f32) = (400.0, 225.0);

/// The size the letters were drawn at when the interface was built (see
/// build_styles.rs): the layout's screen.
const LAYOUT: (f32, f32) = (480.0, 360.0);

const RING_ID: ImageId = 0x424f_4f54_0000_0000;
const LETTER_ID: ImageId = 0x424f_4f54_0000_0100;
/// The same, drawn in full and kept while the screen that finds the
/// speakers shows them.
const LOGO_RING_ID: ImageId = 0x424f_4f54_0001_0000;
const LOGO_LETTER_ID: ImageId = 0x424f_4f54_0001_0100;

/// The rings, the name and the version as they are once the screen has
/// come on, for the screen shown until the speakers are found: made in
/// `style`.
pub fn make_logo(images: &mut Images, style: &Style) {
    make_letters(images, style, LOGO_LETTER_ID);
    images.insert(LOGO_RING_ID, Rings::new(style).draw([1.0, 1.0], style));
}

/// Puts the logo's pictures away.
pub fn drop_logo(images: &mut Images) {
    images.remove(LOGO_RING_ID);
    for i in 0..LETTERS.len() {
        images.remove(LOGO_LETTER_ID + i as ImageId);
    }
}

/// The logo, as `make_logo` made it.
pub fn draw_logo(list: &mut DrawList, fonts: &mut Fonts, images: &Images, style: &Style) {
    draw_parts(list, fonts, images, style, (LOGO_RING_ID, LOGO_LETTER_ID), LENGTH * FADE_FROM, 1.0, (1.0, 0.0));
}

/// The logo, as `make_logo` made it, at `zoom` of its size about the
/// screen's middle and moved down by `dy`.
pub fn draw_logo_at(list: &mut DrawList, fonts: &mut Fonts, images: &Images, style: &Style, zoom: f32, dy: f32) {
    draw_parts(list, fonts, images, style, (LOGO_RING_ID, LOGO_LETTER_ID), LENGTH * FADE_FROM, 1.0, (zoom, dy));
}

fn make_letters(images: &mut Images, style: &Style, first: ImageId) {
    let ink = style.ink;
    for (i, letter) in LETTERS.iter().enumerate() {
        let mut rgba = Vec::with_capacity(letter.coverage.len() * 4);
        for &a in letter.coverage {
            rgba.extend_from_slice(&[byte(ink.r), byte(ink.g), byte(ink.b), a]);
        }
        images.insert(first + i as ImageId, Image { w: letter.w, h: letter.h, rgba });
    }
}

/// The rings, the name and the version, as far as they have come at
/// `age`, at `shown` of their full strength.
fn draw_parts(list: &mut DrawList, fonts: &mut Fonts, images: &Images, style: &Style, (ring_id, letter_id): (ImageId, ImageId), age: f32, shown: f32, (zoom, dy): (f32, f32)) {
    let (scale, left) = placing();
    let mid = crate::screen().0 as f32 / 2.0;
    let place = |x: f32, y: f32| (mid + ((x - left) * scale - mid) * zoom, y * scale * zoom + dy);
    let scale = scale * zoom;
    if let Some(rings) = images.get(ring_id) {
        let (cx, cy) = place(MIDDLE.0, MIDDLE.1);
        let side = rings.w as f32 * zoom;
        list.image(Rect::new(cx - side / 2.0, cy - side / 2.0, side, side), ring_id, shown);
    }
    // The letters were drawn for the layout's screen; from there to
    // Sonora's points, and on to this screen.
    let (layout_scale, layout_left) = (LAYOUT.1 / 450.0, (800.0 - LAYOUT.0 / (LAYOUT.1 / 450.0)) / 2.0);
    let size = scale / layout_scale;
    for (i, letter) in LETTERS.iter().enumerate() {
        let id = letter_id + i as ImageId;
        let fade = ease(part(age, LETTER_FIRST + i as f32 * LETTER_STEP, LETTER_TIME));
        if fade <= 0.0 || !images.contains(id) {
            continue;
        }
        let (x, y) = place(letter.x as f32 / layout_scale + layout_left, letter.y as f32 / layout_scale);
        list.image(Rect::new(x, y, letter.w as f32 * size, letter.h as f32 * size), id, shown * fade);
    }
    // The version rises into place as it comes up.
    let rise = ease(part(age, VERSION_FROM, LETTER_TIME));
    if rise > 0.0 {
        let text = TextStyle { size: VERSION_SIZE * scale, weight: 400, color: style.ink.alpha(style.dim * rise * shown) };
        let version = env!("CARGO_PKG_VERSION");
        let spacing = VERSION_SPACING * text.size;
        let widths: Vec<f32> = version.chars().map(|c| fonts.width(&c.to_string(), text)).collect();
        let total = widths.iter().sum::<f32>() + spacing * (widths.len().saturating_sub(1)) as f32;
        let (cx, baseline) = place(MIDDLE.0, VERSION_BASELINE + VERSION_RISE * (1.0 - rise));
        let mut x = cx - total / 2.0;
        for (c, width) in version.chars().zip(widths) {
            fonts.draw(list, &c.to_string(), x, baseline, text);
            x += width + spacing;
        }
    }
}

struct Ring {
    radius: f32,
    stroke: f32,
    start: f32,
    delay: f32,
}

/// One letter of the name: where it goes on the layout's screen, and its
/// coverage, one byte a pixel.
pub struct Letter {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub coverage: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/boot_letters.rs"));

/// CSS's `cubic-bezier(x1, y1, x2, y2)` at `t`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    // Find the curve's parameter whose x is `t`, then read its y.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// CSS's `ease`.
fn ease(t: f32) -> f32 {
    bezier(0.25, 0.1, 0.25, 1.0, t)
}

/// The part of the way from 0 to 1, `length` long, that has passed `delay`
/// into it.
fn part(age: f32, delay: f32, length: f32) -> f32 {
    ((age - delay) / length).clamp(0.0, 1.0)
}

/// The error function, near enough for a glow (Abramowitz and Stegun
/// 7.1.26).
fn erf(x: f32) -> f32 {
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
    s * y
}

/// Where Sonora's screen goes on this one: its scale, and the Sonora x at
/// this screen's left edge.
fn placing() -> (f32, f32) {
    let (w, h) = crate::screen();
    let scale = h as f32 / 450.0;
    (scale, (800.0 - w as f32 / scale) / 2.0)
}

/// A pixel near one of the rings, worked out once: where it is in the
/// picture, how far along the ring it lies from where the ring starts
/// (degrees, clockwise on the screen, as SVG draws a circle), where it is
/// from the middle, and how opaque it is once the ring has reached it.
struct Near {
    at: usize,
    along: f32,
    dx: f32,
    dy: f32,
    full: f32,
}

/// The rings' picture and what it takes to draw it partway.
struct Rings {
    side: u32,
    rgba: Vec<u8>,
    /// For each ring, the pixels near it.
    near: [Vec<Near>; 2],
}

/// The rings: what each is, its color and how much of that shows, and
/// whether it glows.
fn rings(style: &Style) -> [(&'static Ring, crate::color::Color, f32, bool); 2] {
    [(&RING, style.accent, 1.0, true), (&RING_OUTER, style.ink, OUTER_INK, false)]
}

/// How opaque a ring is at `distance` from its middle line.
fn coverage(distance: f32, half: f32, sigma: f32, glows: bool, ink_part: f32) -> f32 {
    let stroke = (half + 0.5 - distance).clamp(0.0, 1.0);
    let glow = if glows {
        let k = std::f32::consts::SQRT_2 * sigma;
        0.5 * (erf((distance + half) / k) - erf((distance - half) / k))
    } else {
        0.0
    };
    (stroke + glow * (1.0 - stroke)) * ink_part
}

impl Rings {
    fn new(style: &Style) -> Rings {
        let (scale, _) = placing();
        let reach = (RING_OUTER.radius + RING_OUTER.stroke) * scale + 2.0;
        let side = (2.0 * reach).ceil() as u32;
        let middle = side as f32 / 2.0;
        let sigma = GLOW_SIGMA * scale;
        let mut rgba = vec![0u8; (side * side * 4) as usize];
        let mut near: [Vec<Near>; 2] = Default::default();
        for y in 0..side {
            for x in 0..side {
                let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
                let r = (dx * dx + dy * dy).sqrt();
                let at = ((y * side + x) * 4) as usize;
                // Inside the gap between the two, the inner ring's color,
                // so the edges ease toward it when the picture is scaled.
                let inside = r < (RING.radius + RING_OUTER.radius) * scale / 2.0;
                let color = if inside { style.accent } else { style.ink };
                rgba[at..at + 3].copy_from_slice(&[byte(color.r), byte(color.g), byte(color.b)]);
                for (i, (ring, _, ink_part, glows)) in rings(style).into_iter().enumerate() {
                    let radius = ring.radius * scale;
                    let half = ring.stroke * scale / 2.0;
                    let margin = if glows { 4.0 * sigma } else { 0.0 } + half + 1.0;
                    if (r - radius).abs() > margin {
                        continue;
                    }
                    let along = (dy.atan2(dx).to_degrees() - ring.start).rem_euclid(360.0);
                    let full = coverage((r - radius).abs(), half, sigma, glows, ink_part);
                    near[i].push(Near { at: at + 3, along, dx, dy, full });
                }
            }
        }
        Rings { side, rgba, near }
    }

    /// The picture with each ring drawn `sweep` of the way round.
    fn draw(&mut self, sweeps: [f32; 2], style: &Style) -> Image {
        let (scale, _) = placing();
        let sigma = GLOW_SIGMA * scale;
        for near in &self.near {
            for pixel in near {
                self.rgba[pixel.at] = 0;
            }
        }
        for ((near, (ring, _, ink_part, glows)), sweep) in self.near.iter().zip(rings(style)).zip(sweeps) {
            if sweep <= 0.0 {
                continue;
            }
            let radius = ring.radius * scale;
            let half = ring.stroke * scale / 2.0;
            let margin = if glows { 4.0 * sigma } else { 0.0 } + half + 1.0;
            // How far round from either end a cap or its glow reaches.
            let window = (margin / (radius - margin).max(1.0)).to_degrees() * 1.5;
            let reached = sweep * 360.0;
            let end = |degrees: f32, pixel: &Near| {
                let a = (degrees + ring.start).to_radians();
                let (ex, ey) = (radius * a.cos(), radius * a.sin());
                ((pixel.dx - ex) * (pixel.dx - ex) + (pixel.dy - ey) * (pixel.dy - ey)).sqrt()
            };
            for pixel in near {
                let alpha = if pixel.along <= reached {
                    pixel.full
                } else if pixel.along - reached < window || 360.0 - pixel.along < window {
                    // Past either end: the rounded cap.
                    coverage(end(0.0, pixel).min(end(reached, pixel)), half, sigma, glows, ink_part)
                } else {
                    0.0
                };
                let a = &mut self.rgba[pixel.at];
                *a = (*a).max(byte(alpha));
            }
        }
        Image { w: self.side, h: self.side, rgba: self.rgba.clone() }
    }
}

pub struct Boot {
    age: f32,
    /// While they are still being drawn, the rings.
    rings: Option<Rings>,
}

impl Boot {
    /// Coming on, in `style`: the letters are made in its ink.
    pub fn start(images: &mut Images, style: &Style) -> Boot {
        make_letters(images, style, LETTER_ID);
        let mut boot = Boot { age: 0.0, rings: Some(Rings::new(style)) };
        boot.draw_rings(images, style);
        boot
    }

    /// Move on by `dt` seconds. False once it is over, when its pictures
    /// have been put away.
    pub fn tick(&mut self, dt: f32, images: &mut Images, style: &Style) -> bool {
        // A slow first frame does not skip the start.
        self.age += dt.min(0.1);
        if self.age >= LENGTH {
            images.remove(RING_ID);
            for i in 0..LETTERS.len() {
                images.remove(LETTER_ID + i as ImageId);
            }
            return false;
        }
        self.draw_rings(images, style);
        true
    }

    /// The rings as far as they have come, as a picture of the square
    /// about the middle that holds them; once drawn in full they are left.
    fn draw_rings(&mut self, images: &mut Images, style: &Style) {
        let Some(rings) = &mut self.rings else { return };
        let sweep = |ring: &Ring| bezier(0.3, 0.1, 0.2, 1.0, part(self.age, ring.delay, RING_TIME));
        let sweeps = [sweep(&RING), sweep(&RING_OUTER)];
        images.insert(RING_ID, rings.draw(sweeps, style));
        if sweeps.iter().all(|&s| s >= 1.0) {
            self.rings = None;
        }
    }

    /// Over everything else: the ground, the rings, the name and the
    /// version, as far as they have come.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, images: &Images, style: &Style) {
        let (w, h) = crate::screen();
        let (w, h) = (w as f32, h as f32);
        let shown = 1.0 - ease(part(self.age, LENGTH * FADE_FROM, LENGTH * (1.0 - FADE_FROM)));
        list.gradient(Rect::new(0.0, 0.0, w, h), style.ground_top.alpha(shown), style.ground_bottom.alpha(shown));
        draw_parts(list, fonts, images, style, (RING_ID, LETTER_ID), self.age, shown, (1.0, 0.0));
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_easings_run_from_nought_to_one() {
        for f in [ease as fn(f32) -> f32, |t| bezier(0.3, 0.1, 0.2, 1.0, t)] {
            assert!(f(0.0).abs() < 1e-3 && (f(1.0) - 1.0).abs() < 1e-3);
            assert!(f(0.25) < f(0.5) && f(0.5) < f(0.75));
        }
        assert!((erf(0.0)).abs() < 1e-6 && (erf(3.0) - 1.0).abs() < 1e-4 && (erf(-1.0) + erf(1.0)).abs() < 1e-6);
    }

    /// How long the rings take to draw, as they are while they move.
    /// `cargo test --release -p sonora-ui ring_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ring_time() {
        let mut images = Images::default();
        let style = crate::style::ALL[0];
        let mut boot = Boot::start(&mut images, &style);
        let started = std::time::Instant::now();
        let mut frames = 0;
        while boot.rings.is_some() {
            boot.tick(1.0 / 30.0, &mut images, &style);
            frames += 1;
        }
        println!("{:.2} ms a frame over {frames} frames", started.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    }

    #[test]
    fn the_name_has_six_letters_inside_the_layout() {
        assert_eq!(LETTERS.len(), 6);
        for letter in LETTERS {
            assert_eq!(letter.coverage.len(), (letter.w * letter.h) as usize);
            assert!(letter.x + letter.w <= LAYOUT.0 as u32 && letter.y + letter.h <= LAYOUT.1 as u32);
            assert!(letter.coverage.iter().any(|&a| a == 255));
        }
    }
}
