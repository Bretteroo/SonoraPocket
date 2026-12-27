// SPDX-License-Identifier: AGPL-3.0-only

//! Every picture, by the name Sonora has for it.
//!
//! Every one that moves is written by hand: it paints a row at a time, thing
//! by thing, each only where it is (../paint.rs), and hands what is worth doing
//! eight points at a time to C (../../lanes), which reaches the vector unit of a
//! 32-bit ARM as Rust cannot yet. The others are written by a script, as C that
//! works out four points at once. That suits one that stands still, as it is
//! drawn only once, and it is what a new picture has until somebody writes it.

use crate::{Drawn, Picture};

/// The pictures scripts/glsl-to-c.mjs has written, with the same `get`.
mod made {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/made/moving.rs"));
}

/// And of those that stand still.
#[cfg(feature = "still")]
mod still {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/made/still.rs"));
}

/// Where the pictures here that gather about a place do so: the middle of the
/// cover at Home, as on Sonora's own screen.
const LX: f32 = 252.0;
const WY: f32 = 242.5;

macro_rules! by_hand {
    ($($name:ident $(/ $grid:literal)?)+) => {
        $(mod $name;)+

        fn by_hand(name: &str) -> Option<Picture> {
            match name {
                $(stringify!($name) => Some(Picture { drawn: Drawn::ByHand($name::row, $name::PREPARE), grid: 1.0 $(* $grid)? }),)+
                _ => None,
            }
        }

        /// The names of those here, which the script leaves to them.
        pub const BY_HAND: &[&str] = &[$(stringify!($name)),+];
    };
}

// (Each is drawn at every pixel, but for those with nothing in them that is not
// soft: at every second one of every second row.)
by_hand! {
    lights
    field
    warp
    city
    shore
    cumulus
    pool
    ridges
    snow
    mobile
    glass
    pointillist
    curtain
    scales
    rain
    planisphere
    linkedrings
    nightblossoms
    freshtracks
    sundial
    murmuration
    koi
    snowglobe
    kaleidoscope
    blocks
    coil
    gondolas
    peloton
    serpent
    record
    tiles
    halftone
    scope
    orrery
    donuts
    azulejos
    kites
    snapshots
    seigaiha
    patchwork
    dancefloor
    balloons
    bauhaus
    saturn
    solarflare
    nightflight
    rushhour
    downtown
    firstclass
    moonlight
    lateshow
    nightcab
    laser
    nighttrain
    synthwave
    headsup
    incense
    lava
    holofoil
    dapple
    maelstrom
    inkwash
    slipstream
    seasparkle
    plumage
    galaxy
    marbled
    swell
    terraincognita
    plasma
    guilloche
    pursuit
    penrose
    curvestitch
    torsion
    helix
    ruledsurface
    mainframe
    knotwork
    rosewindow
    harmonics
    impossible
    conservatory
    jellies
    parasol
    earthrise
    lanterns
    windowcat
    nixie
    cloudnine
    cloudsea
    loxodrome
    chiffon
    rainrings
    slotcanyon
    inkwater
    fiberoptic
    loworbit
    silk / 2.0
    // Sonora Pocket's own, which Sonora has since taken up.
    trails
}

/// A picture by its name.
pub fn get(name: &str) -> Option<Picture> {
    let picture = by_hand(name).or_else(|| made::get(name));
    #[cfg(feature = "still")]
    let picture = picture.or_else(|| still::get(name));
    picture
}
