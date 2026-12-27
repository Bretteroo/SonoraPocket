// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures behind the styles.
//!
//! They are Sonora's (its CR300 theme, pictures.js and pictures/), written
//! there for a graphics card, as programs run at every point of the screen.
//! The Mali-400 can't run them as written (its fragment shaders have no
//! high-precision float), so they are drawn on the processor.
//!
//! Those that move are written for it by hand (`pictures/`): they draw a
//! whole row at a time, and work out only once what its points, or one frame
//! and the next, have in common. The still ones, and a new one that moves
//! until it is written, are turned into C from Sonora's source whenever Sonora
//! is taken (scripts/glsl-to-c.mjs), into `made/`, which is not committed, and
//! the processor's vector unit draws four points of them at a time.
//!
//! This is a crate of its own so that a change to the interface does not
//! compile them all again.

mod along;
mod beams;
mod cut;
mod day;
mod drift;
mod eights;
mod fours;
pub mod glsl;
mod grids;
mod kept;
mod ladder;
pub mod lanes;
mod lattice;
mod lines;
pub mod paces;
mod paint;
pub mod pictures;
mod spread;
mod stage;
mod sun;
mod threads;
mod waves;
mod wheel;
mod whole;

pub use kept::{let_go, shared};
pub use stage::*;
pub use sun::sunlight;
