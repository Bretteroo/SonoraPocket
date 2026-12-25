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
        "bauhaus" | "dancefloor" | "earthrise" | "holofoil" | "loworbit" | "blocks" | "coil" | "headsup" | "knotwork" | "loxodrome" | "mainframe" | "moonlight" | "patchwork" | "rosewindow" | "seasparkle" | "seigaiha" | "serpent" => 1.0,
        "azulejos" | "balloons" | "conservatory" | "donuts" | "downtown" | "fiberoptic" | "firstclass" | "galaxy" | "helix" | "impossible" | "laser" | "lateshow" | "maelstrom" | "marbled" | "nightcab" | "nixie" | "orrery" | "parasol" | "peloton" | "pursuit" | "ruledsurface" | "rushhour" | "saturn" | "slipstream" | "swell" | "synthwave" | "terraincognita" | "lanterns" => 1.5,
        "chiffon" | "cloudnine" | "cloudsea" | "dapple" | "inkwater" | "rainrings" | "slotcanyon" => 3.0,
        _ => USUAL,
    }
}
