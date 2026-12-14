// SPDX-License-Identifier: AGPL-3.0-only

//! The Sonora interface for the Innioasis Y2: screens, text and a draw list.
//!
//! This crate does no I/O. A host (the desktop simulator, or the runner on
//! the player) feeds it input and time, and draws the list it returns.

pub mod alarm;
pub mod app;
pub mod color;
pub mod draw;
pub mod drum;
pub mod entry;
pub mod gpu;
pub mod image;
pub mod info;
pub mod input;
pub mod list;
pub mod lyrics;
pub mod model;
pub mod motion;
pub mod raster;
pub mod sample;
pub mod slider;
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

/// The Y2 panel, in pixels.
pub const SCREEN_W: u32 = 480;
pub const SCREEN_H: u32 = 360;
