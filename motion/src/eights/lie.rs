// SPDX-License-Identifier: AGPL-3.0-only

//! How the pixels of a row lie, for pictures whose lengths have to fit in
//! sixteen bits from one eight of them to the next.

use std::ops::Range;

use super::{fill, whole};
use crate::Row;

/// How the pixels of the rows lie. On a very coarse screen they are worked
/// out several times as close as they are shown.
#[derive(Clone, Copy, PartialEq)]
pub struct Lie {
    pub x: f32,
    pub step: f32,
    pub many: usize,
    times: usize,
}

impl Lie {
    pub fn new(row: &Row) -> Lie {
        let times = (row.step / 2.6).ceil().max(1.0) as usize;
        Lie { x: row.x, step: row.step / times as f32, many: whole(row.rgba.len() / 4 * times), times }
    }

    /// The pixels from one place up to another.
    pub fn within(&self, from: f32, to: f32) -> Range<usize> {
        let at = |x: f32| (((x - self.x) / self.step).ceil().max(0.0) as usize).min(self.many);
        at(from)..at(to).max(at(from))
    }
}

/// Have a row's pixels filled in, as many as are worked out, and show those
/// there are.
pub fn pick(rgba: &mut [u8], lie: &Lie, of: impl FnOnce(&mut [u8])) {
    if lie.times == 1 {
        return fill(rgba, of);
    }
    let mut more = vec![255; 4 * lie.many];
    of(&mut more);
    for (to, from) in rgba.chunks_exact_mut(4).zip(more.chunks_exact(4 * lie.times)) {
        to.copy_from_slice(&from[..4]);
    }
}
