// SPDX-License-Identifier: AGPL-3.0-only

//! How many pixels of the screen each way one point of a picture is spread
//! over, for the pictures the script makes.
//!
//! Each has the coarsest grid at which little of it is lost against the
//! same picture at every pixel, or, where that is too slow, the finest a
//! slow player's cores can draw some ten times a second.

// (Nobody asks while every picture that moves is written by hand.)
#![allow(dead_code)]

/// Those not here are drawn at half the screen's pixels.
const USUAL: f32 = 2.0;
const OTHERS: &[(&str, f32)] = &[];

pub fn of(name: &str) -> f32 {
    OTHERS.iter().find(|other| other.0 == name).map_or(USUAL, |other| other.1)
}
