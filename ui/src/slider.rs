// SPDX-License-Identifier: AGPL-3.0-only

//! A number set with the wheel: the setting's name over its value, large,
//! and a bar along which a knob shows where the value stands between its
//! least and its most. The wheel moves it a step a detent; OK keeps it,
//! Back leaves the setting as it was.

use crate::draw::{DrawList, Rect};
use crate::list::Slide;
use crate::style::Style;
use crate::drum::BASELINE_SHIFT;
use crate::text::{Fonts, TextStyle};

/// How a value reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// As it is: "7".
    Plain,
    /// With its sign: "+3", "0", "-2".
    Signed,
}

pub struct SliderScreen {
    pub title: String,
    pub value: i64,
    /// The value it had when opened, put back by Back where it was tried.
    pub kept: i64,
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub shown: Shown,
    /// Where the value goes once kept.
    pub slide: Slide,
    /// Words for the two ends of the bar, where they say more than numbers
    /// (a balance's left and right).
    pub ends: (String, String),
    /// The value as text, where it reads as more than a number.
    pub label: Option<String>,
    /// Turned since the value was last sent: it goes once the wheel rests.
    pub unsent: bool,
}

impl SliderScreen {
    pub fn new(title: String, slide: Slide, value: i64, min: i64, max: i64, step: i64, shown: Shown) -> SliderScreen {
        let value = value.clamp(min, max);
        SliderScreen { title, value, kept: value, min, max, step: step.max(1), shown, slide, ends: (String::new(), String::new()), label: None, unsent: false }
    }

    /// Move a step one way or the other. True if the value changed.
    pub fn turn(&mut self, by: i64) -> bool {
        let next = (self.value + by * self.step).clamp(self.min, self.max);
        let moved = next != self.value;
        self.value = next;
        moved
    }

    pub fn text(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        match self.shown {
            Shown::Signed if self.value > 0 => format!("+{}", self.value),
            _ => self.value.to_string(),
        }
    }

    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, top: f32, heading_h: f32, w: f32, h: f32) {
        let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
        let title = fonts.fit(&self.title, heading, w - 30.0);
        fonts.draw(list, &title, 14.0, top + heading_h / 2.0 + 19.0 * BASELINE_SHIFT, heading);

        let middle = top + heading_h + (h - top - heading_h) / 2.0;
        let big = TextStyle { size: 64.0, weight: 200, color: style.ink };
        fonts.draw_centered(list, &self.text(), w / 2.0, middle - 6.0, big);

        // The bar, filled from its least to the knob; a value that can go
        // either side of nothing fills from the middle.
        let bar = Rect::new(48.0, middle + 34.0, w - 96.0, 4.0);
        list.fill(bar, 2.0, style.ink.alpha(0.16));
        let span = (self.max - self.min).max(1) as f32;
        let at = bar.x + bar.w * (self.value - self.min) as f32 / span;
        let from = if self.min < 0 && self.max > 0 { bar.x + bar.w * (-self.min) as f32 / span } else { bar.x };
        let (a, b) = if at < from { (at, from) } else { (from, at) };
        if b - a >= 1.0 {
            list.fill(Rect::new(a, bar.y, b - a, bar.h), 2.0, style.accent);
        }
        if self.min < 0 && self.max > 0 {
            list.fill(Rect::new(from - 0.5, bar.y - 4.0, 1.0, bar.h + 8.0), 0.0, style.ink.alpha(0.4));
        }
        list.disc(at, bar.y + bar.h / 2.0, 9.0, style.accent.alpha(0.25));
        list.disc(at, bar.y + bar.h / 2.0, 6.0, style.accent);

        let small = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
        let end = |v: i64| match self.shown {
            Shown::Signed if v > 0 => format!("+{v}"),
            _ => v.to_string(),
        };
        let (lo, hi) = if self.ends.0.is_empty() { (end(self.min), end(self.max)) } else { self.ends.clone() };
        let base = bar.y + 24.0;
        fonts.draw(list, &lo, bar.x, base, small);
        fonts.draw_right(list, &hi, bar.x + bar.w, base, small);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_moves_a_step_and_stops_at_the_ends() {
        let mut s = SliderScreen::new("Volume".into(), Slide::SoundVolume, 9, 1, 10, 1, Shown::Plain);
        assert!(s.turn(1));
        assert_eq!(s.value, 10);
        assert!(!s.turn(1), "nothing past the most");
        let mut b = SliderScreen::new("Balance".into(), Slide::SoundVolume, 0, -100, 100, 10, Shown::Signed);
        b.turn(-1);
        assert_eq!((b.value, b.text().as_str()), (-10, "-10"));
        b.turn(2);
        assert_eq!(b.text(), "+10");
    }
}
