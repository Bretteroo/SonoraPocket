// SPDX-License-Identifier: AGPL-3.0-only

//! The load screen: the Sonora Pocket wordmark over black, a bar under it
//! that fills as the player starts, a line that says what it is doing,
//! the app's version, and the address of Sonora's site at the foot.
//!
//! A player that has a boot splash of its own shows this screen while its
//! system starts (pictures of it are made from this code), and the app
//! starts from the same frame, so the two read as one: everything but the
//! wordmark fades, then the wordmark rises off the top of the screen as the
//! black fades to the app beneath.
//!
//! Its words are English only: a splash draws them before any setting can
//! be read.

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::image::{Image, ImageId, Images};
use crate::text::{Fonts, TextStyle};

mod mark {
    include!(concat!(env!("OUT_DIR"), "/wordmark.rs"));
}

pub const WORDMARK_ID: ImageId = 0x5350_4c41_5348_0000;
/// The wordmark's size in pixels.
pub const WORDMARK: (u32, u32) = (mark::W, mark::H);

/// The ground everything is drawn on.
pub const GROUND: Color = Color::BLACK;
pub const GROUND_RGB: u32 = 0x00_00_00;
/// The bar's track, and the status line's ink.
pub const TRACK_RGB: u32 = 0x2d_2e_30;
pub const LABEL_RGB: u32 = 0xa0_a4_ae;
/// The version and the address, quieter.
pub const SMALL_RGB: u32 = 0x6c_70_7a;

/// The bar fills in the wordmark's colors: the desert's amber, its
/// orange, then the neon pink of "Pocket".
const BAR_STOPS: [(f32, u32); 3] = [(0.0, 0xf7_a5_4a), (0.55, 0xe8_5a_2a), (1.0, 0xf0_3c_d8)];

pub const ADDRESS: &str = "www.sonoracontroller.com";

/// What the player is doing, as its system reports each step, in the order
/// they come. The last is the app's own.
pub const LABELS: [&str; 14] = [
    "Starting system",
    "Preparing storage",
    "Setting up storage",
    "Keeping your old files",
    "Preparing Internal Storage",
    "Moving your old files",
    "Internal Storage ready",
    "Setting the clock",
    "Starting power",
    "Starting Bluetooth",
    "Starting connectivity",
    "Starting Wi-Fi",
    "Installing Sonora Pocket",
    "Starting Sonora Pocket",
];
/// The line on the screen when the app takes it.
pub const LAST_LABEL: usize = LABELS.len() - 1;
/// Said when the system could not start: a heading and how to get out.
pub const FAILURE: [&str; 3] = ["Couldn't Start", "Hold Power for 10 seconds,", "then turn it on again."];

/// Where everything goes on a 480 by 360 screen; a larger one has it in its
/// middle.
pub const LAYOUT: (f32, f32) = (480.0, 360.0);
pub const WORDMARK_Y: f32 = 72.0;
pub const BAR: (f32, f32, f32, f32) = (160.0, 236.0, 160.0, 3.0);
pub const LABEL_BASELINE: f32 = 266.0;
pub const VERSION_BASELINE: f32 = 318.0;
pub const ADDRESS_BASELINE: f32 = 344.0;
pub const FAILURE_BASELINES: [f32; 3] = [242.0, 268.0, 288.0];
/// Why it could not, where the system says: one small line under those.
pub const REASON_BASELINE: f32 = 316.0;

/// A line in the middle that ends in dots, for something that is going on:
/// the dots light up one after another, a round a second.
pub fn draw_going(list: &mut crate::draw::DrawList, fonts: &mut Fonts, line: &str, center: f32, baseline: f32, style: TextStyle, time: f32) {
    let Some(words) = line.strip_suffix("...").or_else(|| line.strip_suffix('\u{2026}')) else {
        fonts.draw_centered(list, line, center, baseline, style);
        return;
    };
    let dot = fonts.width(".", style);
    let wide = fonts.width(words, style);
    let left = center - (wide + dot * 3.0) / 2.0;
    fonts.draw(list, words, left, baseline, style);
    for n in 0..3 {
        let phase = (time - n as f32 / 4.0).rem_euclid(1.0);
        // Quick to light, slow to go.
        let lit = if phase < 0.12 { phase / 0.12 } else { (1.0 - (phase - 0.12) / 0.7).max(0.0) };
        fonts.draw(list, ".", left + wide + dot * n as f32, baseline, TextStyle { color: style.color.alpha(style.color.a * (0.2 + 0.8 * lit)), ..style });
    }
}

pub fn label_style() -> TextStyle {
    TextStyle { size: 16.0, weight: 400, color: Color::rgb(LABEL_RGB) }
}

pub fn small_style() -> TextStyle {
    TextStyle { size: 12.5, weight: 400, color: Color::rgb(SMALL_RGB) }
}

pub fn failure_styles() -> [TextStyle; 3] {
    let head = TextStyle { size: 17.0, weight: 560, color: Color::rgb(0xf6_f6_f8) };
    [head, label_style(), label_style()]
}

/// Small like the address below it, in the ink of the lines above: someone
/// may have to read a code from it.
pub fn reason_style() -> TextStyle {
    TextStyle { color: Color::rgb(LABEL_RGB), ..small_style() }
}

/// The line that gives the version.
pub fn version_line(version: &str) -> String {
    format!("Version {version}")
}

/// The bar's color `t` of the way along it.
pub fn bar_color(t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let at = BAR_STOPS.windows(2).position(|w| t <= w[1].0).unwrap_or(BAR_STOPS.len() - 2);
    let ((a, ca), (b, cb)) = (BAR_STOPS[at], BAR_STOPS[at + 1]);
    let f = (t - a) / (b - a);
    let (ca, cb) = (Color::rgb(ca), Color::rgb(cb));
    // Whole bytes, as a splash that keeps one color a pixel would have.
    let byte = |x: f32, y: f32| ((x + (y - x) * f) * 255.0).round() / 255.0;
    Color { r: byte(ca.r, cb.r), g: byte(ca.g, cb.g), b: byte(ca.b, cb.b), a: 1.0 }
}

/// The top left of the layout on this screen.
pub fn origin() -> (f32, f32) {
    let (w, h) = crate::screen();
    (((w as f32 - LAYOUT.0) / 2.0).floor(), ((h as f32 - LAYOUT.1) / 2.0).floor())
}

/// Where the wordmark goes, before it rises.
pub fn wordmark_rect() -> Rect {
    let (ox, oy) = origin();
    let (w, h) = (WORDMARK.0 as f32, WORDMARK.1 as f32);
    Rect::new(ox + ((LAYOUT.0 - w) / 2.0).floor(), oy + WORDMARK_Y, w, h)
}

/// Put the wordmark's picture where a draw list can name it.
pub fn load(images: &mut Images) {
    if !images.contains(WORDMARK_ID) {
        images.insert(WORDMARK_ID, Image { w: mark::W, h: mark::H, rgba: mark::RGBA.to_vec() });
    }
}

/// One frame of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// How far the bar has filled, 0 to 1.
    pub fill: f32,
    pub label: Option<&'a str>,
    pub version: Option<&'a str>,
    pub address: bool,
    /// How much of the bar and the lines shows, 0 to 1.
    pub extras: f32,
    /// How much of the black shows, 0 to 1.
    pub ground: f32,
    /// How far up the wordmark has gone, in pixels.
    pub rise: f32,
}

impl Frame<'_> {
    /// The screen as the app takes it from a splash.
    pub fn handed_over(version: &str) -> Frame<'_> {
        Frame { fill: 1.0, label: Some(LABELS[LAST_LABEL]), version: Some(version), address: true, extras: 1.0, ground: 1.0, rise: 0.0 }
    }
}

/// Draw `frame` over the whole screen.
pub fn draw(list: &mut DrawList, fonts: &mut Fonts, frame: &Frame) {
    let (sw, sh) = crate::screen();
    let (ox, oy) = origin();
    if frame.ground > 0.0 {
        list.fill(Rect::new(0.0, 0.0, sw as f32, sh as f32), 0.0, GROUND.alpha(frame.ground));
    }
    let mark = wordmark_rect();
    list.image(Rect::new(mark.x, (mark.y - frame.rise).round(), mark.w, mark.h), WORDMARK_ID, 1.0);
    let k = frame.extras;
    if k <= 0.0 {
        return;
    }
    let from = list.cmds.len();
    let (bx, by, bw, bh) = BAR;
    let (bx, by) = (ox + bx, oy + by);
    list.fill(Rect::new(bx, by, bw, bh), 0.0, Color::rgb(TRACK_RGB));
    // A column a pixel, and the leading one part filled.
    let shown = frame.fill.clamp(0.0, 1.0) * bw;
    let whole = shown.floor() as usize;
    for x in 0..=whole.min(bw as usize - 1) {
        let part = (shown - x as f32).clamp(0.0, 1.0);
        if part <= 0.0 {
            break;
        }
        let color = bar_color(x as f32 / (bw - 1.0));
        list.fill(Rect::new(bx + x as f32, by, 1.0, bh), 0.0, color.alpha(part));
    }
    let center = ox + LAYOUT.0 / 2.0;
    if let Some(label) = frame.label {
        fonts.draw_centered(list, label, center, oy + LABEL_BASELINE, label_style());
    }
    if let Some(version) = frame.version {
        fonts.draw_centered(list, &version_line(version), center, oy + VERSION_BASELINE, small_style());
    }
    if frame.address {
        fonts.draw_centered(list, ADDRESS, center, oy + ADDRESS_BASELINE, small_style());
    }
    if k < 1.0 {
        list.shift_fade(from, list.cmds.len(), 0.0, k);
    }
}

/// The screen a splash shows when the system could not start, with the
/// reason if there is one.
pub fn draw_failure(list: &mut DrawList, fonts: &mut Fonts, reason: Option<&str>) {
    let (sw, sh) = crate::screen();
    let (ox, oy) = origin();
    list.fill(Rect::new(0.0, 0.0, sw as f32, sh as f32), 0.0, GROUND);
    list.image(wordmark_rect(), WORDMARK_ID, 1.0);
    for ((line, style), baseline) in FAILURE.iter().zip(failure_styles()).zip(FAILURE_BASELINES) {
        fonts.draw_centered(list, line, ox + LAYOUT.0 / 2.0, oy + baseline, style);
    }
    if let Some(reason) = reason {
        fonts.draw_centered(list, reason, ox + LAYOUT.0 / 2.0, oy + REASON_BASELINE, reason_style());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_runs_from_amber_to_pink() {
        assert_eq!(bar_color(0.0).hex(), 0xf7_a5_4a);
        assert_eq!(bar_color(1.0).hex(), 0xf0_3c_d8);
        assert_eq!(bar_color(0.55).hex(), 0xe8_5a_2a);
    }

    #[test]
    fn the_wordmark_fits_above_the_bar() {
        let mark = wordmark_rect();
        assert!(mark.y + mark.h < BAR.1 - 10.0, "{mark:?}");
        assert!(mark.w <= LAYOUT.0);
    }
}
