// SPDX-License-Identifier: AGPL-3.0-only

//! How far a picture's clock can go from one frame to the next, in seconds,
//! before the fade from the one to the other can be told from the picture
//! itself moving: for a slow one long enough that a player's cores have
//! little to do. As measured (`paces` in ui/src/motion/mod.rs, which says
//! what counts as telling them apart); measure a new picture before adding
//! it here.

/// For those not here, which want as many frames as there can be.
pub const USUAL: f32 = 0.0;

pub fn of(name: &str) -> f32 {
    match name {
        "impossible" | "maelstrom" | "marbled" | "record" | "seigaiha" | "swell" | "tiles" => 0.0167,
        "kaleidoscope" | "plumage" | "rainrings" | "ruledsurface" | "scales" | "seasparkle" | "slipstream" | "snapshots" => 0.025,
        "curvestitch" | "downtown" | "firstclass" | "gondolas" | "harmonics" | "helix" | "linkedrings" | "nightblossoms" | "slotcanyon" | "snowglobe" | "solarflare" | "terraincognita" => 0.0333,
        "chiffon" | "dancefloor" | "freshtracks" | "guilloche" | "incense" | "pursuit" | "saturn" => 0.05,
        "inkwash" | "inkwater" | "jellies" | "loworbit" | "orrery" | "snow" => 0.0667,
        "dapple" | "pool" => 0.0833,
        "city" | "galaxy" | "glass" | "knotwork" | "loxodrome" | "parasol" | "planisphere" => 0.1,
        "cloudnine" | "conservatory" | "earthrise" | "fiberoptic" | "lanterns" | "lava" | "penrose" | "pointillist" | "rain" | "scope" | "shore" => 0.125,
        "halftone" | "holofoil" | "mobile" | "moonlight" => 0.167,
        "cloudsea" => 0.25,
        "curtain" | "field" | "trails" | "windowcat" => 0.333,
        "lights" | "sundial" => 0.5,
        "cumulus" | "nixie" | "ridges" | "silk" => 1.0,
        _ => USUAL,
    }
}

/// How far a picture goes, in Sonora's units, for each row the wheel is turned,
/// for the whole of the stir that gives it, for the whole of a song, and to be
/// about the cover where one is shown, besides where the wheel and the page
/// move all of them (`pan`).
pub fn moved(name: &str) -> [f32; 4] {
    let rows = matches!(name, "earthrise" | "galaxy" | "headsup" | "helix" | "knotwork" | "loworbit" | "parasol" | "planisphere" | "rosewindow" | "saturn" | "solarflare" | "terraincognita");
    let stir = matches!(name, "inkwash" | "serpent" | "snowglobe");
    let song = match name {
        "ridges" => 340.0,
        "city" => 40.0,
        "snow" => 10.0,
        _ => 0.0,
    };
    let cover = matches!(name, "fiberoptic" | "guilloche" | "headsup" | "kaleidoscope" | "maelstrom" | "nixie" | "orrery" | "plasma" | "record");
    [if rows { 20.0 } else { 0.0 }, if stir { 40.0 } else { 0.0 }, song, if cover { 250.0 } else { 0.0 }]
}

/// Whether a picture has figures, and goes from one to another with a new song.
pub fn has_figures(name: &str) -> bool {
    matches!(name, "dancefloor" | "harmonics" | "scope")
}
