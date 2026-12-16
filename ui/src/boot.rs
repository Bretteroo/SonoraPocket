// SPDX-License-Identifier: AGPL-3.0-only

//! The screen coming on (`Boot`): the load screen (`splash`) as a boot
//! splash leaves it, its wordmark rising away to the app.
//!
//! And CR300's logo, as its own screen coming on ends (`Boot` in its
//! index.jsx, with its keyframes in cr300.css), for About Sonora: a ring in
//! the highlight round the middle with a second, fainter one outside it,
//! the name, and the version. Sizes are CR300's, in its 800 by 450 points,
//! placed on the screen as the moving pictures are (`motion::to_sonora`).

use crate::draw::{DrawList, Rect};
use crate::image::{Image, ImageId, Images};
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

/// How long CR300's lasts, in seconds, and when its fade to the app
/// begins, as a part of that: the logo is drawn as it is then.
const LENGTH: f32 = 3.4;
const FADE_FROM: f32 = 0.82;

/// The rings: radius, stroke, start angle in degrees (as rotated in
/// CR300).
const RING: Ring = Ring { radius: 150.0, stroke: 2.5, start: -220.0 };
const RING_OUTER: Ring = Ring { radius: 172.0, stroke: 1.0, start: 40.0 };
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

/// The screen coming on. A player with a boot splash leaves the load
/// screen (`splash`) up when the app takes over, and the app starts from
/// that very frame: the bar and the lines under it fade, and then the
/// wordmark rises off the top of the screen while the black under it fades
/// to the app. Until speakers are found, the wordmark waits where it is,
/// with what is happening said under it.
pub struct Boot {
    age: f32,
    /// How long the wordmark has been rising.
    rise: Option<f32>,
}

/// The frame the splash left is held this long, then the bar and the
/// lines fade over `FADE`.
const HOLD: f32 = 0.3;
const FADE: f32 = 0.5;
/// How long the wordmark takes to rise off the screen.
const RISE: f32 = 0.9;

impl Boot {
    pub fn start(images: &mut Images) -> Boot {
        crate::splash::load(images);
        Boot { age: 0.0, rise: None }
    }

    /// Move on by `dt` seconds; `waiting` while the speakers are still
    /// being looked for, when the wordmark stays. False once it is over.
    pub fn tick(&mut self, dt: f32, waiting: bool) -> bool {
        // A slow first frame does not skip the start.
        let dt = dt.min(0.1);
        self.age += dt;
        match &mut self.rise {
            None if self.age >= HOLD + FADE && !waiting => self.rise = Some(0.0),
            None => {}
            Some(rise) => {
                *rise += dt;
                if *rise >= RISE {
                    return false;
                }
            }
        }
        true
    }

    /// Only the wordmark is left, and it has not begun to rise: the
    /// screen that looks for the speakers says what is happening under it.
    pub fn settled(&self) -> bool {
        self.age >= HOLD + FADE && self.rise.is_none()
    }

    /// True while something on it is moving.
    pub fn moving(&self) -> bool {
        !self.settled()
    }

    /// Over everything else.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts) {
        let extras = 1.0 - crate::ease::ease_in_out(part(self.age, HOLD, FADE));
        let rise = self.rise.map_or(0.0, |r| crate::ease::ease_in_out((r / RISE).clamp(0.0, 1.0)));
        let mark = crate::splash::wordmark_rect();
        let frame = crate::splash::Frame {
            extras,
            ground: 1.0 - rise,
            rise: rise * (mark.y + mark.h + 4.0),
            ..crate::splash::Frame::handed_over(env!("CARGO_PKG_VERSION"))
        };
        crate::splash::draw(list, fonts, &frame);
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

    #[test]
    fn the_wordmark_waits_for_the_speakers_then_rises_and_ends() {
        let mut images = Images::default();
        let mut boot = Boot::start(&mut images);
        assert!(images.contains(crate::splash::WORDMARK_ID));
        for _ in 0..40 {
            assert!(boot.tick(0.1, true), "held while waiting");
        }
        assert!(boot.settled());
        assert!(boot.tick(0.1, false));
        assert!(!boot.settled(), "rising");
        let mut ticks = 0;
        while boot.tick(0.1, false) {
            ticks += 1;
        }
        assert!(ticks <= 10);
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
