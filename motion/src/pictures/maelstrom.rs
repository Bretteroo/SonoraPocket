// SPDX-License-Identifier: AGPL-3.0-only

//! Maelstrom: a whirlpool seen a little aslant, long folds of green water
//! wound into arms about the hole in its middle, foam on their crests, and
//! spindrift whirled off them.
//!
//! The water turns quicker the nearer in it is, so nothing of it stays as it
//! is; but it only ever turns. So its folds are laid out once as they are in
//! still water, on a sheet by how far round and how far out a place is, and
//! each point reads them from as far round as it has turned. Where a point is
//! about the middle, and how the light falls on it there, is kept from one
//! frame to the next. The foam is noise worked out at every point where there
//! is any. All of that is done in C, eight points at a time
//! (../../lanes/maelstrom.c).

use std::sync::{Arc, Mutex, PoisonError};

use crate::eights::maelstrom::*;
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where the lamp is, of length one.
const LAMP: V3 = v3(0.301_087, -0.722_608, 0.622_246);

struct Frame {
    pool: [f32; 3],
    water: Water,
    still: Arc<Still>,
}

/// The water while it is still, as far out as the corners of the screen are.
fn still(stage: &Stage, pool: [f32; 3]) -> Arc<Still> {
    static STILL: Mutex<Option<(usize, Arc<Still>)>> = Mutex::new(None);
    let (from, to) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    let far = v2((to.x - pool[0]).max(pool[0] - from.x), 1.16 * (to.y - pool[1]).max(pool[1] - from.y)).length() / pool[2];
    let rows = (((far + 0.25).ln() / 0.005) as usize + 80).max(500);
    let mut kept = STILL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, still)) = kept.as_ref().filter(|(had, _)| *had >= rows) {
        return still.clone();
    }
    let new = Arc::new(Still::new(stage, rows));
    if kept.replace((rows, new.clone())).is_none() {
        keeping(&STILL);
    }
    new
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let pool: [f32; 3] = std::array::from_fn(|n| mix(stage.ring[n], stage.art[n], stage.art[3]));
    let part = |v: f32| (v * 32768.0).round().clamp(-32768.0, 32767.0) as i32;
    // How far something has gone on, of which only the last sixteen bits count.
    let round = |v: f64| (v.round() as i64 & 0xffff) as u32;
    let gone = 0.1 * t as f64;
    let mut water = Water {
        gone: round(gone * 65536.0 / std::f64::consts::TAU),
        gone9: round(gone * 2304.0),
        gone23: round(gone * 5888.0),
        up: round(0.25 * t as f64 * 256.0),
        foams: part(0.5 + 0.25 * stage.mv[3]),
        lamp: LAMP.z,
        blown: 0.9 * t,
        ..Water::default()
    };
    for f in 0..2 {
        let s = fract(t / 21.0 + 0.5 * f as f32);
        let wound = (s - 0.5) * 21.0 * 0.85;
        water.back[f] = (wound < 0.0) as i32;
        water.wound[f] = (wound.abs() * 4.0 * 8192.0 / TAU) as u32;
        water.wound9[f] = (wound.abs() * 4.0 * 2304.0 / 2.0) as u32;
        water.wound23[f] = (wound.abs() * 4.0 * 5888.0 / 4.0) as u32;
        water.ahead[f] = part(wound * 4.0 * 2.0 / TAU * 0.039_450_7);
        water.seen[f] = part(1.0 - (2.0 * s - 1.0).abs());
    }
    let color = |c: V3| [part(c.x) as i16, part(c.y) as i16, part(c.z) as i16];
    let c = &stage.c;
    water.colors = [color(c[0]), color(c[1] - c[0]), color(c[2]), color(c[3]), color(c[4])];
    prepared(Frame { pool, water, still: still(stage, pool) })
}

pub fn row(stage: &Stage, row: &mut Row) {
    static PLACES: Rows<[f32; 3], (Vec<i16>, Vec<f32>)> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let kept = PLACES.get(stage, row, frame.pool, || places([row.x, row.y, row.step], frame.pool, [LAMP.x, LAMP.y], whole(row.rgba.len() / 4)));
    crate::eights::maelstrom::row(stage, &frame.water, &frame.still, &kept, row.rgba);
}
