// SPDX-License-Identifier: AGPL-3.0-only

//! How many pixels of the screen each way one point of a picture is spread
//! over, for the pictures the script makes.
//!
//! Each has the coarsest grid at which little of it is lost against the
//! same picture at every pixel, or, where that is too slow, the finest a
//! slow player's cores can draw some ten times a second.

/// Those not here are drawn at half the screen's pixels.
pub const USUAL: f32 = 2.0;

pub fn of(name: &str) -> f32 {
    match name {
        "loworbit" => 1.0,
        "silk" => 3.0,
        _ => USUAL,
    }
}
