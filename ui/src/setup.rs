// SPDX-License-Identifier: AGPL-3.0-only

//! What a new player shows under the wordmark until it is on a network
//! (`Setup`). While its radio has no firmware, which the owner has to copy
//! to it from a computer, there is a bar, nearly full, and what to do. The
//! guide is named but not linked, since an address here could not be
//! changed on a player already installed.
//!
//! Once the firmware is in, the bar fills, comes down, and widens into a
//! horizon, and the sun rises over it: the player is ready, and OK chooses
//! a network. A player that has its firmware and knows no network here has
//! the sunrise alone.
//!
//! On a network with no Sonos devices the sun is down: the stars are out and
//! a light goes back and forth along the horizon, for as long as they are
//! looked for. It comes up again when some are found. The wordmark itself is drawn by whoever draws this,
//! `lift` pixels above where the load screen (`splash`) leaves it.

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::ease::ease_in_out;
use crate::image::{Image, ImageId, Images};
use crate::splash;
use crate::strings::Key;
use crate::text::{Fonts, TextStyle};
use crate::wifi::{Firmware, Step};

/// How long the wordmark takes to move, and the rest to come in with it.
const MOVE: f32 = 0.7;
/// How often the light crosses the bar while a file is on its way.
const SWEEP: f32 = 1.6;

// On the splash's layout.
const LOGO_Y: f32 = 26.0;
const BAR: Rect = Rect { x: 40.0, y: 178.0, w: 400.0, h: 3.0 };
/// How full the bar is until the file is in.
const FULL: f32 = 0.9;
const TITLE_BASELINE: f32 = 219.0;
const WORDS_BASELINE: f32 = 246.0;
const WORDS_WIDTH: f32 = 420.0;
const LINE: f32 = 19.0;
const GAP: f32 = 6.0;

// The sunrise, in seconds from the firmware being in: when each part
// starts, and how long it takes.
const FILL: (f32, f32) = (0.0, 0.35);
const DROP: (f32, f32) = (0.45, 0.8);
const RISE: (f32, f32) = (1.1, 1.7);
const READY_AT: f32 = 1.6;
const OFFER_AT: f32 = 2.2;
const SAY: f32 = 0.5;
const DONE: f32 = RISE.0 + RISE.1;

const HORIZON: f32 = 300.0;
/// A whole number of pixels for each slice of the sky, so none shows.
const SKY_TOP: f32 = 164.0;
const SUN: f32 = 46.0;
/// How far the sun's middle is under the horizon before and after it rises.
const SUN_UNDER: (f32, f32) = (46.0, 4.0);
const GLOW: f32 = 112.0;
const READY_BASELINE: f32 = 204.0;
const OFFER_BASELINE: f32 = 233.0;

// The night: how long the sun takes to set or rise, how much lower the
// horizon is, for the words to have room, and how long the light takes there
// and back.
const SET: f32 = 1.4;
const NIGHT_LOWER: f32 = 22.0;
const SEARCH: f32 = 4.2;
const NONE_BASELINE: f32 = 190.0;
const NONE_WORDS: f32 = 26.0;
const NONE_GAP: f32 = 4.0;
const NONE_OFFER: f32 = 9.0;
/// Where each star is, and how large.
const STARS: [(f32, f32, f32); 15] = [
    (22.0, 58.0, 2.1),
    (58.0, 176.0, 1.8),
    (14.0, 214.0, 1.6),
    (38.0, 262.0, 1.9),
    (30.0, 118.0, 1.6),
    (450.0, 66.0, 1.6),
    (462.0, 142.0, 2.1),
    (436.0, 184.0, 1.6),
    (466.0, 226.0, 1.8),
    (446.0, 268.0, 1.6),
    (74.0, 292.0, 1.5),
    (408.0, 296.0, 1.5),
    (200.0, 164.0, 1.5),
    (330.0, 160.0, 1.6),
    (96.0, 158.0, 1.5),
];

const NIGHT: Color = Color::rgb(0x2c_1c_5a);
const DUSK: Color = Color::rgb(0x5c_1a_3e);
const EMBER: Color = Color::rgb(0xe8_5a_2a);
const MESA_RGB: [u8; 3] = [58, 18, 44];
const BRIGHT: Color = Color::rgb(0xf6_f6_f8);

const SUN_ID: ImageId = 0x5355_4e52_0000_0000;
const GLOW_ID: ImageId = SUN_ID + 1;
const MESAS_ID: ImageId = SUN_ID + 2;
const MESAS_H: u32 = 40;

/// How far a part that starts and lasts so has got at `age`, 0 to 1.
fn part(age: f32, (from, length): (f32, f32)) -> f32 {
    ((age - from) / length).clamp(0.0, 1.0)
}

/// The sunrise's pictures.
pub fn load(images: &mut Images) {
    if images.contains(SUN_ID) {
        return;
    }
    let side = (SUN * 2.0) as u32;
    images.insert(SUN_ID, picture(side, side, |x, y| {
        let d = ((x - SUN).powi(2) + (y - SUN).powi(2)).sqrt();
        let t = (y / (SUN * 1.6)).min(1.0);
        let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
        ([mix(255.0, 232.0), mix(214.0, 90.0), mix(140.0, 42.0)], SUN - d)
    }));
    let side = (GLOW * 2.0) as u32;
    images.insert(GLOW_ID, picture(side, side, |x, y| {
        let d = ((x - GLOW).powi(2) + (y - GLOW).powi(2)).sqrt();
        ([232, 90, 42], 0.8 * ease_in_out((1.0 - d / GLOW).clamp(0.0, 1.0)))
    }));
    images.insert(MESAS_ID, picture(splash::LAYOUT.0 as u32, MESAS_H, |x, y| {
        // Left, right, height, and how far its sides lean.
        let tall = [(30.0, 104.0, 32.0, 9.0), (116.0, 132.0, 18.0, 5.0), (372.0, 448.0, 38.0, 9.0)].iter().map(|(l, r, h, lean): &(f32, f32, f32, f32)| h * ((x - l) / lean).min((r - x) / lean).clamp(0.0, 1.0)).fold(0.0, f32::max);
        (MESA_RGB, y - (MESAS_H as f32 - tall) + 0.5)
    }));
}

pub fn unload(images: &mut Images) {
    for id in [SUN_ID, GLOW_ID, MESAS_ID] {
        images.remove(id);
    }
}

/// A picture from the color and the cover at each pixel's middle.
fn picture(w: u32, h: u32, at: impl Fn(f32, f32) -> ([u8; 3], f32)) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let ([r, g, b], cover) = at(x as f32 + 0.5, y as f32 + 0.5);
            rgba.extend([r, g, b, (cover.clamp(0.0, 1.0) * 255.0).round() as u8]);
        }
    }
    Image { w, h, rgba }
}

/// What the sunrise has to say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// That the player is ready.
    pub ready: bool,
    pub line: String,
    /// What OK does.
    pub offer: String,
    /// There are no Sonos devices on the network.
    pub none: bool,
}

pub struct Setup {
    /// What the radio waits for; none under the sunrise.
    firmware: Option<Firmware>,
    /// How far the wordmark has moved, 0 to 1.
    shown: f32,
    time: f32,
    /// The bar was there to become the horizon.
    had_bar: bool,
    age: f32,
    said: Said,
    /// How long the words have been wanted, and Ready to go! before them.
    words_age: f32,
    ready_age: f32,
    /// How far the sun has set, 0 to 1, and how long the night has gone on.
    dusk: f32,
    night: f32,
}

/// The heading, and what is said under it.
pub fn words(step: Step) -> (Key, &'static [Key]) {
    match step {
        Step::Missing => (Key::SetupTitle, &[Key::SetupWords, Key::SetupCopy, Key::SetupGuide]),
        Step::Arriving => (Key::SetupArriving, &[Key::SetupKeep]),
        Step::Installing => (Key::SetupInstalling, &[Key::SetupKeep]),
        Step::Rejected => (Key::SetupRejected, &[Key::SetupRejectedWords]),
        Step::NoRoom => (Key::SetupNoRoom, &[Key::SetupNoRoomWords]),
    }
}

impl Setup {
    /// With the firmware it waits for, or none to start at the sunrise.
    pub fn new(firmware: Option<Firmware>) -> Setup {
        let had_bar = firmware.is_some();
        // With no bar to fill, the horizon opens at once.
        Setup { firmware, shown: 0.0, time: 0.0, had_bar, age: if had_bar { 0.0 } else { DROP.0 }, said: Said::default(), words_age: 0.0, ready_age: 0.0, dusk: 0.0, night: 0.0 }
    }

    /// With the sun down from the start.
    pub fn night() -> Setup {
        Setup { dusk: 1.0, said: Said { none: true, ..Said::default() }, ..Setup::new(None) }
    }

    /// Whether any of the night is left.
    pub fn dark(&self) -> bool {
        self.dusk > 0.0
    }

    /// What there is to show now. True if that changes the screen.
    pub fn set(&mut self, firmware: Option<&Firmware>, said: Said) -> bool {
        let mut changed = false;
        if self.firmware.as_ref() != firmware {
            // Taken away again, it starts over.
            if firmware.is_some() {
                (self.had_bar, self.age) = (true, 0.0);
            }
            self.firmware = firmware.cloned();
            changed = true;
        }
        if self.said != said {
            if self.said.line != said.line || self.said.offer != said.offer || self.said.none != said.none {
                self.words_age = 0.0;
            }
            if self.said.ready != said.ready {
                self.ready_age = 0.0;
            }
            self.said = said;
            changed = true;
        }
        changed
    }

    fn working(&self) -> bool {
        self.firmware.as_ref().is_some_and(|f| matches!(f.step, Step::Arriving | Step::Installing))
    }

    pub fn moving(&self) -> bool {
        self.shown < 1.0 || if self.firmware.is_some() { self.working() } else { self.dusk > 0.0 || self.said.none || self.age < DONE || self.words_age < SAY || self.ready_age < SAY }
    }

    /// Move on by `dt` seconds.
    pub fn tick(&mut self, dt: f32) {
        let dt = dt.min(0.1);
        self.time = (self.time + dt) % SWEEP;
        self.shown = (self.shown + dt / MOVE).min(1.0);
        self.night += dt;
        if self.firmware.is_none() {
            self.age = (self.age + dt).min(DONE);
            let step = dt / SET;
            self.dusk = if self.said.none { (self.dusk + step).min(1.0) } else { (self.dusk - step).max(0.0) };
            if self.age >= READY_AT {
                self.ready_age = (self.ready_age + dt).min(SAY);
            }
            // Alone, the words have nothing to wait for but the sun, which
            // would be behind them.
            let clear = !self.said.none || self.dusk > 0.7;
            if clear && self.age >= if self.had_bar { OFFER_AT } else { DROP.0 + 0.4 } {
                self.words_age = (self.words_age + dt).min(SAY);
            }
        }
    }

    pub fn had_bar(&self) -> bool {
        self.had_bar
    }

    /// How far above the load screen's the wordmark is, in pixels.
    pub fn lift(&self) -> f32 {
        ((splash::WORDMARK_Y - LOGO_Y) * ease_in_out(self.shown)).round()
    }

    /// Everything but the wordmark and the black behind it, `k` of it.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, say: &dyn Fn(Key) -> &'static str, k: f32) {
        let start = list.cmds.len();
        let (ox, oy) = splash::origin();
        let center = ox + splash::LAYOUT.0 / 2.0;
        let mut k = k;
        if let Some(firmware) = &self.firmware {
            // It comes in over the second half of the wordmark's move.
            k *= ease_in_out(((self.shown - 0.5) * 2.0).clamp(0.0, 1.0));
            self.draw_bar(list, Rect::new(ox + BAR.x, oy + BAR.y, BAR.w, BAR.h), FULL);
            self.write(list, fonts, firmware, say, center, oy);
        } else {
            self.draw_sunrise(list, ox, oy);
            let said = list.cmds.len();
            if self.said.none {
                self.write_none(list, fonts, say, center, oy);
            } else {
                self.draw_said(list, fonts, say, center, oy);
            }
            // On the way out the words go first, clear of the app's own.
            if k < 1.0 {
                list.shift_fade(said, list.cmds.len(), 0.0, k.powi(4));
            }
        }
        if k < 1.0 {
            list.shift_fade(start, list.cmds.len(), 0.0, k);
        }
    }

    fn draw_sunrise(&self, list: &mut DrawList, ox: f32, oy: f32) {
        let (sw, sh) = (crate::screen().0 as f32, crate::screen().1 as f32);
        let drop = ease_in_out(part(self.age, DROP));
        let dusk = ease_in_out(self.dusk);
        let rise = (1.0 - (1.0 - part(self.age, RISE)).powi(3)) * (1.0 - dusk);
        let ground = oy + HORIZON + (NIGHT_LOWER * dusk).round();
        let down = ground - oy - HORIZON;
        if drop > 0.0 {
            // The sky's light gathers toward the horizon.
            const SLICES: usize = 8;
            let tall = (HORIZON - SKY_TOP) / SLICES as f32;
            let light = |n: usize| {
                let low = n as f32 / SLICES as f32;
                let day = DUSK.alpha((0.25 * drop + 0.75 * rise) * 0.62 * low.powf(1.5));
                day.lerp(NIGHT.lerp(DUSK, low).alpha(0.85 * drop * low.powf(1.6)), dusk)
            };
            for n in 0..SLICES {
                list.gradient(Rect::new(0.0, oy + SKY_TOP + down + tall * n as f32, sw, tall), light(n), light(n + 1));
            }
            if dusk > 0.0 {
                for (n, (x, y, r)) in STARS.into_iter().enumerate() {
                    // Each in its own time.
                    let twinkle = 0.45 + 0.35 * (self.night * (0.7 + 0.13 * n as f32) + n as f32 * 1.7).sin();
                    list.disc(ox + x, oy + y, r, Color::rgb(0xff_e9_d2).alpha(twinkle * dusk * drop));
                }
                // What the sun leaves behind it.
                list.clip(Some(Rect::new(0.0, 0.0, sw, ground)));
                list.image(Rect::new(ox + splash::LAYOUT.0 / 2.0 - GLOW * 1.6, ground - 30.0, GLOW * 3.2, GLOW * 1.6), GLOW_ID, 0.55 * dusk * drop);
                list.clip(None);
            }
            let middle = (ox + splash::LAYOUT.0 / 2.0, ground + SUN_UNDER.0 + (SUN_UNDER.1 - SUN_UNDER.0) * rise);
            if rise > 0.0 {
                list.clip(Some(Rect::new(0.0, 0.0, sw, ground)));
                list.image(Rect::new(middle.0 - GLOW, middle.1 - GLOW, GLOW * 2.0, GLOW * 2.0), GLOW_ID, rise);
                list.image(Rect::new(middle.0 - SUN, middle.1 - SUN, SUN * 2.0, SUN * 2.0), SUN_ID, 1.0);
                list.clip(None);
            }
            list.image(Rect::new(ox, ground - MESAS_H as f32, splash::LAYOUT.0, MESAS_H as f32), MESAS_ID, ((drop - 0.3) / 0.7).max(0.0));
            list.gradient(Rect::new(0.0, ground, sw, sh - ground), Color::rgb(0x2e_0d_24).alpha(drop), Color::rgb(0x08_02_0a).alpha(drop));
            // The sun's light on the ground, nearest the horizon first.
            for (n, (y, half)) in [(309.0, 74.0), (317.0, 56.0), (326.0, 40.0), (336.0, 26.0), (347.0, 14.0)].into_iter().enumerate() {
                let half = half * (rise * 1.6 - n as f32 * 0.12).clamp(0.0, 1.0);
                if half > 1.0 {
                    list.fill(Rect::new(middle.0 - half, oy + y + down, half * 2.0, 2.0), 1.0, EMBER.alpha(0.85 - n as f32 * 0.14));
                }
            }
        }

        // The bar, on its way down to being the horizon; or that alone,
        // opening from its middle.
        let to = Rect::new(0.0, ground, sw, BAR.h);
        let (from, filled) = if self.had_bar { (Rect::new(ox + BAR.x, oy + BAR.y, BAR.w, BAR.h), part(self.age, FILL)) } else { (Rect::new(sw / 2.0, ground, 0.0, BAR.h), 1.0) };
        let between = |a: f32, b: f32| a + (b - a) * drop;
        // On whole pixels, or its steps would show as dots.
        let (left, right) = (between(from.x, to.x).round(), between(from.x + from.w, to.x + to.w).round());
        let bar = Rect::new(left, between(from.y, to.y).round(), right - left, BAR.h);
        let flash = (1.0 - (self.age - 0.4).abs() / 0.3).max(0.0);
        let glow = EMBER.alpha((0.34 * filled + 0.36 * flash).min(1.0));
        // Softer at its ends, where it has any.
        for inset in [-4.0, 0.0, 4.0] {
            let (x, w, part) = (bar.x + inset, (bar.w - inset * 2.0).max(0.0), glow.fade(0.38));
            list.gradient(Rect::new(x, bar.y - 10.0, w, 10.0), part.fade(0.0), part);
            list.gradient(Rect::new(x, bar.y + bar.h, w, 10.0), part, part.fade(0.0));
        }
        self.draw_bar(list, bar, FULL + (1.0 - FULL) * ease_in_out(filled));
        if dusk > 0.0 && drop >= 1.0 {
            self.draw_search(list, bar, dusk);
        }
    }

    /// The light that goes along the horizon and back while the Sonos
    /// devices are looked for.
    fn draw_search(&self, list: &mut DrawList, bar: Rect, k: f32) {
        let at = 0.5 - 0.62 * (self.night / SEARCH * std::f32::consts::TAU).cos();
        let warm = Color::rgb(0xff_b0_70);
        for n in 0..(bar.w / 2.0) as usize {
            let x = bar.x + n as f32 * 2.0;
            let light = (1.0 - (n as f32 * 2.0 / bar.w - at).abs() / 0.11).max(0.0).powi(2) * k;
            if light > 0.01 {
                list.fill(Rect::new(x, bar.y, 2.0, bar.h), 0.0, Color::WHITE.alpha(0.9 * light));
                list.gradient(Rect::new(x, bar.y - 16.0, 2.0, 16.0), warm.alpha(0.0), warm.alpha(0.4 * light));
                list.gradient(Rect::new(x, bar.y + bar.h, 2.0, 22.0), warm.alpha(0.32 * light), warm.alpha(0.0));
            }
        }
    }

    /// That there are no Sonos devices here, and what to do; how far down
    /// the words go.
    fn write_none(&self, list: &mut DrawList, fonts: &mut Fonts, say: &dyn Fn(Key) -> &'static str, center: f32, oy: f32) -> f32 {
        let k = ease_in_out(self.words_age / SAY);
        let from = list.cmds.len();
        let title = say(Key::SetupNone);
        let head = fitted(fonts, title, TextStyle { size: 23.0, weight: 560, color: BRIGHT });
        let mut y = oy + NONE_BASELINE + (6.0 * (1.0 - k)).round();
        fonts.draw_centered(list, title, center, y, head);
        y += NONE_WORDS;
        let text = TextStyle { size: 15.0, ..splash::label_style() };
        for (key, ink) in [(Key::SetupNoneWords, TextStyle { color: Color::rgb(0xe4_e5_ea), ..text }), (Key::SetupNoneLooking, text)] {
            for line in even(fonts, say(key), ink) {
                fonts.draw_centered(list, &line, center, y, ink);
                y += LINE;
            }
            y += NONE_GAP;
        }
        y += NONE_OFFER;
        let offer = say(Key::OtherNetworkWords);
        let ask = fitted(fonts, offer, TextStyle { weight: 500, color: splash::bar_color(0.0), ..text });
        fonts.draw_centered(list, offer, center, y, ask);
        list.shift_fade(from, list.cmds.len(), 0.0, k);
        y
    }

    fn draw_said(&self, list: &mut DrawList, fonts: &mut Fonts, say: &dyn Fn(Key) -> &'static str, center: f32, oy: f32) {
        let mut put = |words: &str, baseline: f32, style: TextStyle, k: f32| {
            let k = ease_in_out(k);
            if k > 0.0 && !words.is_empty() {
                let style = fitted(fonts, words, TextStyle { color: style.color.alpha(k), ..style });
                splash::draw_going(list, fonts, words, center, oy + baseline + (6.0 * (1.0 - k)).round(), style, self.night);
            }
        };
        let text = splash::label_style();
        let ask = TextStyle { weight: 500, color: splash::bar_color(0.0), ..text };
        let k = self.words_age / SAY;
        if self.said.ready {
            put(say(Key::SetupReady), READY_BASELINE, TextStyle { size: 25.0, weight: 560, color: BRIGHT }, self.ready_age / SAY);
        }
        // With an offer under it, the line has the heading's place.
        put(&self.said.line, if self.said.offer.is_empty() { OFFER_BASELINE } else { READY_BASELINE + 3.0 }, text, k);
        put(&self.said.offer, OFFER_BASELINE, ask, k);
    }

    /// The heading and the words; how far down they go.
    fn write(&self, list: &mut DrawList, fonts: &mut Fonts, firmware: &Firmware, say: &dyn Fn(Key) -> &'static str, center: f32, oy: f32) -> f32 {
        let (title, body) = words(firmware.step);
        let head = fitted(fonts, say(title), TextStyle { size: 23.0, weight: 560, color: BRIGHT });
        fonts.draw_centered(list, say(title), center, oy + TITLE_BASELINE, head);
        let text = TextStyle { size: 15.0, ..splash::label_style() };
        let mut y = oy + WORDS_BASELINE;
        let mut last = y;
        for key in body {
            let words = crate::strings::fill(say(*key), &[("file", &firmware.file), ("folder", &firmware.folder)]);
            // What to do stands out from the rest.
            let ink = if matches!(key, Key::SetupWords | Key::SetupGuide) { text } else { TextStyle { color: Color::rgb(0xe4_e5_ea), ..text } };
            for line in even(fonts, &words, ink) {
                fonts.draw_centered(list, &line, center, y, ink);
                last = y;
                y += LINE;
            }
            y += GAP;
        }
        last
    }

    /// The bar in the splash's colors, `full` of it.
    fn draw_bar(&self, list: &mut DrawList, bar: Rect, full: f32) {
        if full < 1.0 {
            list.fill(bar, 0.0, Color::rgb(splash::TRACK_RGB));
        }
        // Two pixels a step is as smooth as the eye tells.
        let steps = (bar.w / 2.0).ceil() as usize;
        for n in 0..(steps as f32 * full) as usize {
            let t = n as f32 / (steps - 1).max(1) as f32;
            let x = n as f32 * 2.0;
            let step = Rect::new(bar.x + x, bar.y, (bar.w - x).min(2.0), bar.h);
            list.fill(step, 0.0, splash::bar_color(t));
            if self.working() {
                let at = (self.time / SWEEP) * 1.4 - 0.2;
                let light = (1.0 - (t - at).abs() / 0.12).max(0.0);
                if light > 0.0 {
                    list.fill(step, 0.0, Color::WHITE.alpha(light * 0.75));
                }
            }
        }
    }
}

/// The style, smaller if the words would not fit on a line.
fn fitted(fonts: &mut Fonts, words: &str, mut style: TextStyle) -> TextStyle {
    while fonts.width(words, style) > WORDS_WIDTH && style.size > 11.0 {
        style.size -= 1.0;
    }
    style
}

/// The words on as few lines as they need, the lines as even as they go,
/// so that no word is left alone on the last.
fn even(fonts: &mut Fonts, words: &str, style: TextStyle) -> Vec<String> {
    let mut lines = fonts.wrap(words, style, WORDS_WIDTH, 8);
    let mut width = WORDS_WIDTH;
    while lines.len() > 1 && width > WORDS_WIDTH / 2.0 {
        width -= 10.0;
        let closer = fonts.wrap(words, style, width, 8);
        if closer.len() > lines.len() {
            break;
        }
        lines = closer;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firmware(step: Step) -> Firmware {
        Firmware { step, file: "system.img".into(), folder: "Firmware".into() }
    }

    fn offer() -> Said {
        Said { ready: true, line: String::new(), offer: "Press OK".into(), none: false }
    }

    /// Seconds until it rests.
    fn settle(setup: &mut Setup) -> f32 {
        let mut time = 0.0;
        while setup.moving() {
            setup.tick(0.05);
            time += 0.05;
            assert!(time < 10.0, "never rests");
        }
        time
    }

    #[test]
    fn it_rests_while_it_waits_and_the_sun_rises_once_when_the_firmware_is_in() {
        let mut setup = Setup::new(Some(firmware(Step::Missing)));
        settle(&mut setup);
        assert_eq!(setup.lift(), splash::WORDMARK_Y - LOGO_Y);
        assert!(!setup.set(Some(&firmware(Step::Missing)), Said::default()));
        assert!(setup.set(Some(&firmware(Step::Installing)), Said::default()) && setup.moving(), "the light runs along the bar");
        assert!(setup.set(None, offer()));
        let time = settle(&mut setup);
        assert!((2.5..3.5).contains(&time), "{time}");
        assert!(setup.set(None, Said { line: "Connecting".into(), ..Said::default() }));
        assert!(settle(&mut setup) < 0.7, "only the words change");
    }

    #[test]
    fn with_no_bar_before_it_the_offer_comes_early() {
        let mut setup = Setup::new(None);
        setup.set(None, offer());
        for _ in 0..20 {
            setup.tick(0.05);
        }
        assert_eq!(setup.words_age, SAY);
        let mut images = Images::default();
        load(&mut images);
        let mut list = DrawList::default();
        setup.draw(&mut list, &mut Fonts::new(), &|key| crate::strings::text(0, key), 1.0);
        for cmd in &list.cmds {
            if let crate::draw::Cmd::Image { id, .. } = cmd {
                assert!(images.contains(*id));
            }
        }
        unload(&mut images);
        assert_eq!(images.ids().count(), 0);
    }

    #[test]
    fn the_sun_sets_while_there_are_no_sonos_devices_and_rises_when_there_are() {
        let mut setup = Setup::new(None);
        setup.set(None, offer());
        settle(&mut setup);
        assert!(!setup.dark());
        setup.set(None, Said { none: true, ..Said::default() });
        for _ in 0..40 {
            setup.tick(0.05);
        }
        assert!(setup.dusk == 1.0 && setup.moving(), "it goes on looking");
        setup.set(None, Said::default());
        assert!(settle(&mut setup) < 1.6);
        assert!(!setup.dark());
        assert!(Setup::night().dark(), "or night from the start");
    }

    #[test]
    fn every_language_fits_on_the_screen() {
        let mut fonts = Fonts::new();
        for locale in 0..crate::strings::LOCALES.len() {
            let last = Setup::night().write_none(&mut DrawList::default(), &mut fonts, &|key| crate::strings::text(locale, key), 240.0, 0.0);
            assert!(last <= HORIZON + NIGHT_LOWER - 8.0, "{} ends at {last}", crate::strings::LOCALES[locale]);
            for step in [Step::Missing, Step::Arriving, Step::Installing, Step::Rejected, Step::NoRoom] {
                let mut list = DrawList::default();
                let last = Setup::new(None).write(&mut list, &mut fonts, &firmware(step), &|key| crate::strings::text(locale, key), 240.0, 0.0);
                assert!(last <= 350.0, "{} {step:?} ends at {last}", crate::strings::LOCALES[locale]);
            }
        }
    }
}
