// SPDX-License-Identifier: AGPL-3.0-only

//! The player the interface is drawn for: what it is called and how large
//! its screen is. Each player Sonora Pocket runs on has a folder under
//! `devices/`; the profiles here are read from each one's `device.env` and
//! `battery-use.txt` when this crate is built, and everything that is not
//! drawing is in the player's own crate there.
//!
//! The layout is worked out from the screen's width and height, and was
//! made for 480 by 360. A screen much smaller or of another shape may
//! need its own spacing; see docs/DEVELOPING.md.

use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Short and lowercase, used in file names: `y2`.
    pub id: &'static str,
    /// As the maker names it, shown under About.
    pub name: &'static str,
    /// The screen, in pixels, as the interface sees it (landscape or not).
    pub width: u32,
    pub height: u32,
    /// How much sooner its battery is empty with each style that moves than
    /// with one that stands still, in percent, at a Maximum Frame Rate of 60,
    /// 30, and 15. Nothing for a player it has not been measured on.
    pub battery_use: &'static [(&'static str, [u8; 3])],
}

// Every player this build knows: `pub const ALL: &[Profile]`.
include!(concat!(env!("OUT_DIR"), "/profiles.rs"));

/// A made-up player for the tests, with the screen the layout was made
/// for.
#[cfg(test)]
pub(crate) const TEST: Profile = Profile { id: "test", name: "Test player", width: 480, height: 360, battery_use: &[] };

/// A player by its id.
pub fn by_id(id: &str) -> Option<Profile> {
    ALL.iter().copied().find(|p| p.id == id)
}

// Until a profile is chosen, the size the layout was made for.
static WIDTH: AtomicU32 = AtomicU32::new(480);
static HEIGHT: AtomicU32 = AtomicU32::new(360);

/// The screen being drawn for, in pixels.
pub fn screen() -> (u32, u32) {
    (WIDTH.load(Ordering::Relaxed), HEIGHT.load(Ordering::Relaxed))
}

/// Draw for this player's screen from now on. One process draws for one
/// player, so this is set once, when the app is made.
pub(crate) fn use_profile(profile: &Profile) {
    WIDTH.store(profile.width, Ordering::Relaxed);
    HEIGHT.store(profile.height, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_has_its_own_plain_id() {
        for (i, p) in ALL.iter().enumerate() {
            assert!(!p.id.is_empty() && p.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()), "{}", p.id);
            assert!(ALL[..i].iter().all(|q| q.id != p.id), "{} twice", p.id);
            assert!(p.width >= 240 && p.height >= 160, "{} is too small to lay out", p.id);
        }
        assert!(!ALL.is_empty(), "no player under devices/");
        for p in ALL {
            assert_eq!(by_id(p.id), Some(*p));
        }
    }
}
