// SPDX-License-Identifier: AGPL-3.0-only

//! The Sonora Pocket interface: screens, text and a draw list, for any
//! player with a small screen and a few keys (see `device`).
//!
//! This crate does no I/O. A host (the desktop simulator, or the runner on
//! the player) feeds it input and time, and draws the list it returns.

pub mod alarm;
pub mod audio_format;
pub mod app;
mod battery_use;
pub mod bluetooth;
pub mod boot;
pub mod color;
pub mod device;
pub mod doom;
pub mod draw;
pub mod drum;
pub mod ease;
pub mod entry;
pub mod gpu;
pub mod image;
pub mod info;
pub mod letters;
pub mod picker;
pub mod input;
pub mod list;
pub mod lyrics;
pub mod model;
pub mod motion;
pub mod notices;
pub mod now_lines;
pub mod raster;
pub mod ring;
mod seam;
pub mod room_icon;
pub mod row_glyph;
pub mod flag;
pub mod fm;
pub mod sample;
pub mod slider;
pub mod setup;
pub mod splash;
pub mod stand_in;
pub mod shape;
pub mod strings;
pub mod sound;
pub mod style;
#[cfg(test)]
mod tests;
pub mod text;
pub mod view;
pub mod wifi;
pub mod zones;

/// The screen being drawn for, in pixels (`device::screen`).
pub fn screen() -> (u32, u32) {
    device::screen()
}
