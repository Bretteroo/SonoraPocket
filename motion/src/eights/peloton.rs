// SPDX-License-Identifier: AGPL-3.0-only

//! What peloton has worked out in C (../../lanes/peloton.c): lengths are in 128ths
//! of a unit there.

use super::*;
use crate::glsl::V3;

/// A kind of noise along rows whose points are all alike in where they
/// are across: which corner of its grid each is past, from the first of
/// them on, and how far it has gone over to the next.
pub struct Grain {
    times: f32,
    first: i32,
    corners: usize,
    past: Vec<i16>,
    over: Vec<i16>,
}

impl Grain {
    /// For `many` points from one on, so far apart.
    pub fn new(times: f32, many: usize, from: f32, apart: f32) -> Grain {
        let first = (from * times).floor();
        let (past, over): (Vec<i16>, Vec<i16>) = (0..whole(many)).map(|i| {
            let at = (from + i as f32 * apart) * times - first;
            let on = at.max(0.0) as i32;
            let f = at - on as f32;
            (on as i16, (f * f * f * (f * (f * 6.0 - 15.0) + 10.0) * 32767.0) as i16)
        }).unzip();
        let corners = past.iter().fold(0, |most, &at| most.max(at)) as usize + 2;
        assert!(past.iter().all(|&at| at >= 0));
        Grain { times, first: first as i32, corners, past, over }
    }

    /// How much room a row of three of them takes.
    fn room(grains: &[Grain; 3]) -> Vec<i16> {
        vec![0; grains.iter().map(|grain| grain.corners).sum()]
    }

    /// Three of them in a row at some height, with what there is at each
    /// corner laid out in the room for it.
    fn row(grains: &[Grain; 3], y: f32, mut room: &mut [i16]) -> [GrainAt; 3] {
        grains.each_ref().map(|grain| {
            let line;
            (line, room) = std::mem::take(&mut room).split_at_mut(grain.corners);
            let at = y * grain.times;
            let f = at - at.floor();
            let down = (f * f * f * (f * (f * 6.0 - 15.0) + 10.0) * 255.0 + 0.5) as i32;
            // SAFETY: it reads one row of the table, 256 wide, going round
            // in it, and writes as many numbers as there is room for.
            unsafe { sonora_peloton_line(corners().as_ptr(), grain.first, at.floor() as i32, down, grain.corners as i32, line.as_mut_ptr()) }
            // (Every corner that `past` names, and the next, is in it.)
            GrainAt { past: grain.past.as_ptr(), over: grain.over.as_ptr(), line: line.as_ptr() }
        })
    }
}

#[repr(C)]
struct GrainAt {
    past: *const i16,
    over: *const i16,
    line: *const i16,
}

/// A field as far as a row is in it: its points; where its corner is; how
/// far the furrows are at that, and how much further with each length
/// across and down, in parts of a turn that come round at 32 bits; its
/// crop, what shows of the ground beneath, and its trees, if there are
/// any.
#[repr(C)]
pub struct Field {
    pub from: i32,
    pub to: i32,
    pub x: i32,
    pub y: i32,
    pub furrow: u32,
    pub on: i32,
    pub down: i32,
    pub crop: [i16; 3],
    pub ground: [i16; 3],
    pub tree: [i16; 3],
    pub trees: i16,
}

/// The road in a row: the blocks of eight points it and its verge are in,
/// how far from its middle each point is, where the wear of its asphalt
/// is in noise, whether the line down it is there, and its colors.
#[repr(C)]
pub struct Road {
    pub from: i32,
    pub to: i32,
    pub off: Even,
    pub wear: Even,
    pub along: i32,
    pub broken: i32,
    pub tar: [i16; 3],
    pub verge: [i16; 3],
}

/// The fields of a row, so far along the road: `at` has where among them
/// every eighth point is, across and down, and `clouds` how much more or
/// less light the crop has there. The three colors come one after another.
pub fn fields(y: f32, fields: &[Field], at: [&[i32]; 2], clouds: &[i16], grains: &[Grain; 3], out: &mut [i16]) {
    let many = out.len() / 3;
    assert!(many % 8 == 0 && grains.iter().all(|grain| grain.past.len() == many));
    assert!(at[0].len() > many / 8 && at[1].len() > many / 8 && clouds.len() > many / 8);
    assert!(fields.iter().all(|field| 0 <= field.from && field.from < field.to && field.to as usize <= many));
    let mut room = Grain::room(grains);
    let grains = Grain::row(grains, y, &mut room);
    // SAFETY: it reads and writes the blocks of eight points the fields
    // are in, which all that it is given has.
    unsafe { sonora_peloton_fields(fields.as_ptr(), fields.len() as i32, at[0].as_ptr(), at[1].as_ptr(), clouds.as_ptr(), grains.as_ptr(), many as i32, out.as_mut_ptr()) }
}

/// The road and its verge, over what is there.
pub fn road(y: f32, road: &Road, grains: &[Grain; 3], out: &mut [i16]) {
    let many = out.len() / 3;
    assert!(many % 8 == 0 && grains.iter().all(|grain| grain.past.len() == many) && road.from >= 0 && 8 * road.to <= many as i32);
    if road.from >= road.to {
        return;
    }
    let mut room = Grain::room(grains);
    let grains = Grain::row(grains, y, &mut room);
    // SAFETY: it reads and writes the blocks it is told, which are within
    // the row.
    unsafe { sonora_peloton_road(corners().as_ptr(), road, grains.as_ptr(), many as i32, out.as_mut_ptr()) }
}

/// The three colors of `col` put side by side, as many as `out` has room
/// for.
pub fn beside(col: &[i16], many: usize, out: &mut Vec<[i16; 3]>) {
    assert!(col.len() % 24 == 0 && many <= col.len() / 3);
    out.resize(col.len() / 3, [0; 3]);
    // SAFETY: it writes as many as it reads, whole eights of points.
    unsafe { sonora_peloton_beside(col.as_ptr(), (col.len() / 3) as i32, out.as_mut_ptr().cast()) }
    out.truncate(many);
}

/// `part` of the way from one row of colors to another.
pub fn between(one: &[[i16; 3]], other: &[[i16; 3]], part: f32, out: &mut [V3]) {
    assert!(one.len() == out.len() && other.len() == out.len());
    // SAFETY: all three are as long as it is told.
    unsafe { sonora_peloton_between(one.as_ptr().cast(), other.as_ptr().cast(), (part * 32767.0) as i32, 3 * out.len() as i32, out.as_mut_ptr().cast()) }
}

unsafe extern "C" {
    fn sonora_peloton_line(corners: *const u32, x: i32, y: i32, down: i32, n: i32, out: *mut i16);
    fn sonora_peloton_fields(fields: *const Field, many: i32, x: *const i32, y: *const i32, clouds: *const i16, grains: *const GrainAt, n: i32, out: *mut i16);
    fn sonora_peloton_road(corners: *const u32, road: *const Road, grains: *const GrainAt, n: i32, out: *mut i16);
    fn sonora_peloton_beside(col: *const i16, n: i32, out: *mut i16);
    fn sonora_peloton_between(one: *const i16, other: *const i16, part: i32, many: i32, out: *mut f32);
}
