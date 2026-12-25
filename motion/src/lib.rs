// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures behind the styles, each a program run at every point of the
//! screen.
//!
//! They are Sonora's (its CR300 theme, pictures.js and pictures/), written
//! there for a graphics card. The Mali-400 can't run them as written (its
//! fragment shaders have no high-precision float), so they are run on the
//! processor, whose vector unit draws four points at a time. They are turned
//! into C for it from Sonora's source whenever Sonora is taken
//! (scripts/glsl-to-c.mjs), into `made/`, which is not committed.
//!
//! This is a crate of its own so that a change to the interface does not
//! compile them all again.

pub mod glsl;
mod grids;
pub mod lanes;
pub mod pictures;
mod stage;

pub use stage::*;
