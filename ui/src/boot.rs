// SPDX-License-Identifier: AGPL-3.0-only

//! The screen coming on (`Boot`): the load screen (`splash`) as a boot
//! splash leaves it, its wordmark rising away to the app.

use crate::draw::DrawList;
use crate::image::Images;
use crate::text::Fonts;

/// The part of the way from 0 to 1, `length` long, that has passed `delay`
/// into it.
fn part(age: f32, delay: f32, length: f32) -> f32 {
    ((age - delay) / length).clamp(0.0, 1.0)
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

    /// The wordmark on its way off the screen, for speakers found once the
    /// screen has long been on.
    pub fn leaving(images: &mut Images) -> Boot {
        crate::splash::load(images);
        Boot { age: HOLD + FADE, rise: Some(0.0) }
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

    /// The wordmark has begun to rise off the screen.
    pub fn rising(&self) -> bool {
        self.rise.is_some()
    }

    /// True while something on it is moving.
    pub fn moving(&self) -> bool {
        !self.settled()
    }

    /// How far the wordmark has gone, 0 to 1.
    pub fn gone(&self) -> f32 {
        self.rise.map_or(0.0, |r| crate::ease::ease_in_out((r / RISE).clamp(0.0, 1.0)))
    }

    /// Over everything else, the wordmark starting `lift` pixels up.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, lift: f32) {
        let extras = 1.0 - crate::ease::ease_in_out(part(self.age, HOLD, FADE));
        let rise = self.gone();
        let mark = crate::splash::wordmark_rect();
        let frame = crate::splash::Frame {
            extras,
            ground: 1.0 - rise,
            rise: lift + rise * (mark.y + mark.h + 4.0 - lift),
            ..crate::splash::Frame::handed_over(env!("CARGO_PKG_VERSION"))
        };
        crate::splash::draw(list, fonts, &frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

}
