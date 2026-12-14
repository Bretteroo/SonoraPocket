// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora's pictures (pictures.js), one to a file, each its program line
//! for line. A picture takes a point of Sonora's 800 by 450 screen and
//! gives the light there and, apart, its points of light too small to
//! matter to the type over them (`spark`), which the bound leaves alone.

use super::PictureFn;

mod lava;
mod lights;
mod field;
mod warp;
mod silk;
mod city;
mod scope;
mod record;
mod shore;
mod leaves;
mod bubbles;
mod cumulus;
mod pool;
mod ridges;
mod snow;
mod mobile;
mod kaleidoscope;
mod glass;
mod halftone;
mod tiles;
mod pointillist;
mod curtain;
mod scales;
mod rain;

/// Every picture of Sonora's, by its name there.
pub const NAMES: &[&str] = &[
    "lava", "lights", "field", "warp", "silk", "city", "scope", "record", "cumulus", "pool", "ridges", "shore", "bubbles", "leaves", "rain", "snow", "mobile", "kaleidoscope", "glass", "halftone", "tiles", "pointillist", "curtain", "scales",
];

/// A picture by its name, and whether it is fine (drawn at more points).
pub fn get(name: &str) -> Option<(PictureFn, bool)> {
    Some(match name {
        "lava" => (lava::picture as PictureFn, false),
        "lights" => (lights::picture as PictureFn, true),
        "field" => (field::picture as PictureFn, true),
        "warp" => (warp::picture as PictureFn, true),
        "silk" => (silk::picture as PictureFn, false),
        "city" => (city::picture as PictureFn, false),
        "scope" => (scope::picture as PictureFn, true),
        "record" => (record::picture as PictureFn, true),
        "shore" => (shore::picture as PictureFn, true),
        "leaves" => (leaves::picture as PictureFn, true),
        "bubbles" => (bubbles::picture as PictureFn, true),
        "cumulus" => (cumulus::picture as PictureFn, false),
        "pool" => (pool::picture as PictureFn, true),
        "ridges" => (ridges::picture as PictureFn, true),
        "snow" => (snow::picture as PictureFn, true),
        "mobile" => (mobile::picture as PictureFn, true),
        "kaleidoscope" => (kaleidoscope::picture as PictureFn, true),
        "glass" => (glass::picture as PictureFn, true),
        "halftone" => (halftone::picture as PictureFn, true),
        "tiles" => (tiles::picture as PictureFn, true),
        "pointillist" => (pointillist::picture as PictureFn, true),
        "curtain" => (curtain::picture as PictureFn, true),
        "scales" => (scales::picture as PictureFn, true),
        "rain" => (rain::picture as PictureFn, true),
        _ => return None,
    })
}
