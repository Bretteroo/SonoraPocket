// SPDX-License-Identifier: AGPL-3.0-only

//! How far a picture's clock can go from one frame to the next, in seconds,
//! before the fade from the one to the other can be told from the picture
//! itself moving: for a slow one long enough that a player's cores have
//! little to do. As measured (`paces` in ui/src/motion/mod.rs, which says
//! what counts as telling them apart); measure a new picture before adding
//! it here. The slower one is to draw, the more it may be off by: 3 steps of 255
//! for one that takes a core of an Innioasis Y2 up to 8 ms, 4 up to 20, and 5
//! beyond.

/// For those not here, which want as many frames as there can be.
pub const USUAL: f32 = 0.0;

pub fn of(name: &str) -> f32 {
    match name {
        "azulejos" | "balloons" | "bauhaus" | "coil" | "downtown" | "firstclass" | "freshtracks" | "headsup" | "helix" | "kites" | "koi" | "laser" | "maelstrom" | "mainframe" | "murmuration" | "nightcab" | "nightflight" | "nighttrain" | "patchwork" | "peloton" | "plasma" | "rainrings" | "rosewindow" | "rushhour" | "serpent" | "swell" | "synthwave" | "tiles" | "warp" => 0.0167,
        "donuts" | "gondolas" | "linkedrings" | "nightblossoms" | "seasparkle" | "solarflare" => 0.025,
        "curvestitch" | "fiberoptic" | "field" | "harmonics" | "incense" | "kaleidoscope" | "lateshow" | "orrery" | "plumage" | "rain" | "ruledsurface" | "saturn" | "seigaiha" | "slipstream" | "slotcanyon" | "snowglobe" | "terraincognita" | "torsion" => 0.0333,
        "blocks" | "chiffon" | "guilloche" | "impossible" | "lanterns" | "loxodrome" | "scales" | "snapshots" | "snow" => 0.05,
        "city" | "cloudnine" | "conservatory" | "inkwash" | "inkwater" | "jellies" | "pool" | "ridges" | "shore" => 0.0667,
        // (Its lights are smaller still than what is looked for, and quick.)
        "trails" => 0.0667,
        "loworbit" | "marbled" | "nixie" | "planisphere" | "pursuit" => 0.0833,
        "glass" | "lava" | "parasol" | "windowcat" => 0.1,
        "dancefloor" | "dapple" | "earthrise" | "galaxy" | "knotwork" | "mobile" | "moonlight" | "penrose" | "pointillist" => 0.125,
        "cloudsea" | "halftone" | "holofoil" => 0.167,
        "scope" | "silk" => 0.25,
        "lights" | "sundial" => 0.333,
        "curtain" => 0.5,
        "cumulus" | "record" => 1.0,
        _ => USUAL,
    }
}

/// The least time from one frame to the next, in seconds, however quickly a
/// picture moves: what a slow player's cores can draw, and its battery bear.
/// On a screen that refreshes 60 times a second or a little more, these are each
/// refresh, for a picture that takes one core of an Innioasis Y2 no more than
/// 8 ms, each second one, up to 36 ms, and each third one.
pub fn least(name: &str) -> f32 {
    match name {
        "city" | "curtain" | "field" | "lights" | "mobile" | "nixie" | "record" | "ridges" | "silk" | "snow" | "trails" | "warp" => 0.0,
        "coil" | "donuts" | "downtown" | "galaxy" | "laser" | "lateshow" | "maelstrom" | "marbled" | "nightcab" | "nightflight" | "plumage" | "rushhour" | "scope" | "serpent" | "solarflare" | "sundial" | "synthwave" | "terraincognita" => 0.046,
        _ => 0.03,
    }
}

/// How far a picture goes, in Sonora's units, for each row the wheel is turned,
/// for the whole of the stir that gives it, for the whole of a song, and for
/// each the cover goes that it is set about, if it is about one, besides where
/// the rows that go by move all of them (`pan`).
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
    [if rows { 20.0 } else { 0.0 }, if stir { 40.0 } else { 0.0 }, song, if cover { 1.0 } else { 0.0 }]
}

/// Whether a picture has something at the cover among the rooms at Home,
/// besides the rings that go out from it in some styles.
pub fn at_home(name: &str) -> bool {
    matches!(name, "nixie" | "plasma" | "snow")
}

/// Whether a picture is set about a cover: Now Playing's, or the one at Home.
pub fn about_a_cover(name: &str) -> bool {
    matches!(name, "azulejos" | "fiberoptic" | "guilloche" | "headsup" | "kaleidoscope" | "maelstrom" | "orrery" | "plasma" | "record")
}

/// Whether a picture has something in it that turns by the music alone, at the
/// speed of a record.
pub fn turns(name: &str) -> bool {
    name == "record"
}

/// Whether a picture has figures, and goes from one to another with a new song.
pub fn has_figures(name: &str) -> bool {
    matches!(name, "dancefloor" | "harmonics" | "scope")
}
