// SPDX-License-Identifier: AGPL-3.0-only

//! How a light style shows its light (../lanes/day.h): what the C reads of
//! the style's bound, and of the curve a screen shows light by.

use std::sync::Arc;

use crate::kept::Once;
use crate::spread::{curve, held};
use crate::{Stage, shown_table};

/// How many pieces the curve is cut into.
const PIECES: usize = 32;

pub struct Day {
    taken: Vec<i16>,
    pieces: [[u8; PIECES]; 3],
}

/// Field for field what the C has under the same name.
#[repr(C)]
pub struct DayTold {
    taken: *const i16,
    pieces: [*const u8; 3],
    shown: *const u8,
}

impl Day {
    /// For this style, which has to be a light one.
    pub fn of(stage: &Stage) -> Arc<Day> {
        static KEPT: Once<f32, Day> = Once::new();
        KEPT.get(stage.look[0], || {
            let (_, held) = held([stage.look[0], 0.0, 0.0, 1.0]);
            let taken = (0..=512).map(|n| ((1.0 - held((n as f32 + 0.5) / 512.0)) * 32767.0) as i16).collect();
            let mut pieces = [[0; PIECES]; 3];
            for n in 0..PIECES {
                // (A little above where it begins and ends, as it bends the
                // other way between, and half a byte more, for the nearest.)
                let at = |n: usize, k: f32| 255.0 * curve((n as f32 + k) / PIECES as f32);
                let bend = 0.5 * (at(n, 0.5) - 0.5 * (at(n, 0.0) + at(n, 1.0)));
                let from = ((at(n, 0.0) + bend + 0.5) * 256.0).round().min(65535.0) as u16;
                [pieces[0][n], pieces[1][n]] = from.to_le_bytes();
                pieces[2][n] = ((at(n, 1.0) - at(n, 0.0)) * 16.0).round() as u8;
            }
            Day { taken, pieces }
        })
    }

    /// As the C reads it, for as long as this is there.
    pub fn told(&self) -> DayTold {
        DayTold { taken: self.taken.as_ptr(), pieces: self.pieces.each_ref().map(|piece| piece.as_ptr()), shown: shown_table().as_ptr() }
    }

    /// Light as it is shown, in bytes, its bound and all, and so much more
    /// light after that.
    pub fn shown(&self, light: crate::glsl::V3, spark: f32, least: f32) -> [f32; 3] {
        let (knee, held) = held([least, 0.0, 0.0, 1.0]);
        let dark = 1.0 - crate::glsl::luma(light);
        let k = if dark > knee { held(dark) } else { 1.0 };
        [light.x, light.y, light.z].map(|c| 255.0 * curve(1.0 - (1.0 - c) * k + spark))
    }
}
