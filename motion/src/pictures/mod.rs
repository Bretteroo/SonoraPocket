// SPDX-License-Identifier: AGPL-3.0-only

//! Every picture, by the name Sonora has for it.
//!
//! Those here were carried over by hand, each a file and its program line
//! for line, before there were enough of them to have it done by a script.
//! A picture takes a point of Sonora's 800 by 450 screen and gives the light
//! there and, apart, its points of light too small to matter to the type
//! over them (`spark`), which the bound leaves alone.

use crate::{Drawn, Picture, PrepareFn, Row, Stage};

/// The pictures scripts/glsl-to-c.mjs has written, with the same `get`.
mod made {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/made/moving.rs"));
}

/// And of those that stand still.
#[cfg(feature = "still")]
mod still {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/made/still.rs"));
}

/// Where the pictures here that gather about a place do so: the middle of a
/// list on a player's screen.
const LX: f32 = 475.0;
const WY: f32 = 242.5;

macro_rules! by_hand {
    ($($name:ident $grid:literal;)+) => {
        $(mod $name;)+

        fn by_hand(name: &str) -> Option<Picture> {
            match name {
                $(stringify!($name) => {
                    const PREPARE: Option<PrepareFn> = $name::PREPARE;
                    fn row(stage: &Stage, row: &mut Row) {
                        row.draw(stage, |p| $name::picture(stage, p));
                    }
                    Some(Picture { drawn: Drawn::ByHand(row, PREPARE), grid: $grid })
                })+
                _ => None,
            }
        }

        /// The names of those here, which the script leaves to them.
        pub const BY_HAND: &[&str] = &[$(stringify!($name)),+];
    };
}

// How many pixels each way a point of each is spread over.
by_hand! {
    lava 3.0;
    lights 2.0;
    field 2.0;
    warp 2.0;
    silk 3.0;
    city 3.0;
    scope 2.0;
    record 2.0;
    shore 2.0;
    cumulus 3.0;
    pool 2.0;
    ridges 2.0;
    snow 2.0;
    mobile 2.0;
    kaleidoscope 2.0;
    glass 2.0;
    halftone 2.0;
    tiles 2.0;
    pointillist 2.0;
    curtain 2.0;
    scales 2.0;
    rain 2.0;
    // Sonora Pocket's own, which Sonora has since taken up.
    trails 2.0;
}

/// A picture by its name.
pub fn get(name: &str) -> Option<Picture> {
    let picture = by_hand(name).or_else(|| made::get(name));
    #[cfg(feature = "still")]
    let picture = picture.or_else(|| still::get(name));
    picture
}
