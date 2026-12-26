// SPDX-License-Identifier: AGPL-3.0-only

//! What jellies has worked out in C (../../lanes/jellies.c).

use std::ops::Range;

use super::*;

pub const THREADS: usize = 9;
pub const ARMS: usize = 3;
pub const RINGS: usize = 4;
/// How many numbers each of the tables has (../lanes/jellies.c says what
/// they go by).
pub const DOME: usize = 2561;
pub const HEM: usize = 2800;
pub const ROUND: usize = 1400;
pub const CANALS: usize = 1025;
pub const BODY: usize = 2048;
pub const RIM: usize = 288;
pub const RING: usize = 2305;
pub const OVER: usize = 2401;
pub const THREAD: usize = 769;
pub const DYING: usize = 8192;

/// What is the same for every jelly.
pub struct Shapes {
    pub dome: Vec<[i16; 2]>,
    pub hem: Vec<i16>,
    pub round: Vec<i16>,
    pub canals: Vec<i16>,
    pub body: Vec<[i16; 2]>,
    pub rim: Vec<i16>,
    pub ring: Vec<[i16; 2]>,
    pub over: Vec<i16>,
    pub thread: Vec<[i16; 2]>,
    /// How light dies away from a jelly's middle: by how far off it is,
    /// times itself, in 128ths of how far it takes to.
    pub dying: Vec<i16>,
}

/// A jelly in this frame: where a point of the screen is in it, how large
/// it is, how far shut, how bright, where its rings are, and its arms.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Jelly {
    pub at: [f32; 2],
    pub across: [f32; 2],
    pub down: [f32; 2],
    pub size: f32,
    pub wide: f32,
    pub tall: f32,
    pub shut: i16,
    pub light: i16,
    pub spark: i16,
    pub ring: [[i16; 4]; RINGS],
}

/// Its arms: where the middle of each is, half of how wide it is, and how
/// much there is of it, by so many steps to a bell's size.
pub struct Arms {
    pub all: Vec<[i16; 4]>,
    pub apart: f32,
}

/// Where a thread crosses a row.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Thread {
    pub x: i16,
    pub y: i16,
    pub slope: i16,
    pub blue: i16,
    pub red: i16,
    pub spark: i16,
}

/// A jelly in a row: the blocks of eight points its bell comes into, and
/// its threads, if it has any there.
pub struct OnRow<'a> {
    pub jelly: &'a Jelly,
    pub arms: &'a Arms,
    pub bell: Range<usize>,
    pub threads: Option<&'a [Thread; THREADS]>,
}

/// What a row is told of the water.
pub struct Water<'a> {
    /// How much of the light from above is left, at every eighth point.
    pub day: &'a [i16],
    /// How much light its shafts have at every point, how far on to the
    /// next one that is, and how much of them there is so far down.
    pub shafts: &'a [i16],
    pub on: f32,
    pub much: f32,
    /// How much the jellies light up of it, at every fourth point, above
    /// the row and below it, and how far down between them it is.
    pub glow: [&'a [i16]; 2],
    pub between: f32,
    pub deep: [i16; 3],
    pub more: [i16; 3],
    pub first: [i16; 3],
    pub color: [[i16; 3]; 3],
}

#[repr(C)]
struct ShapesAt {
    dome: *const [i16; 2],
    hem: *const i16,
    round: *const i16,
    canals: *const i16,
    body: *const [i16; 2],
    rim: *const i16,
    ring: *const [i16; 2],
    over: *const i16,
    thread: *const [i16; 2],
}

#[repr(C)]
struct JellyAt {
    jelly: Jelly,
    arms: *const [i16; 4],
    steps: i32,
    apart: f32,
}

#[repr(C)]
struct RowAt {
    jelly: *const JellyAt,
    from: i32,
    to: i32,
    threads: *const Thread,
}

#[repr(C)]
struct WaterAt {
    day: *const i16,
    shafts: *const i16,
    glow: [*const i16; 2],
    on: i32,
    much: i32,
    between: i32,
    deep: [i16; 3],
    more: [i16; 3],
    first: [i16; 3],
    color: [[i16; 3]; 3],
}

/// The light about a jelly along a row, added to what is there: how much
/// of it there is at the jelly's middle, how far off that is at the first
/// point and how much nearer at each after it, and how far down the
/// screen, all by how far the light takes to die away.
pub fn glow(shapes: &Shapes, (aside, on): (f32, f32), down: f32, much: f32, out: &mut [i16]) {
    assert!(out.len() % 8 == 0 && shapes.dying.len() == DYING);
    let far = (down * down * 512.0).min(32767.0) as i32;
    let aside = Even::new(f64::from(aside) * 4096.0, f64::from(on) * 4096.0);
    // SAFETY: it reads no more of the table than there is, and writes
    // whole eights of numbers.
    unsafe { sonora_jellies_glow(shapes.dying.as_ptr(), aside, far, (much * 16384.0) as i32, out.len() as i32, out.as_mut_ptr()) }
}

pub fn row(stage: &Stage, shapes: &Shapes, water: &Water, jellies: &[OnRow], motes: &[Mote], row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!(water.day.len() > many / 8 && water.shafts.len() > many && water.glow.iter().all(|glow| glow.len() > many / 4) && motes.iter().all(|mote| usize::from(mote.at) < many));
    assert!([shapes.dome.len(), shapes.hem.len(), shapes.round.len(), shapes.canals.len(), shapes.body.len()] == [DOME, HEM, ROUND, CANALS, BODY]);
    assert!([shapes.rim.len(), shapes.ring.len(), shapes.over.len(), shapes.thread.len()] == [RIM, RING, OVER, THREAD]);
    let at: Vec<JellyAt> = jellies.iter().map(|on| {
        assert!(!on.arms.all.is_empty() && on.arms.all.len() % ARMS == 0);
        JellyAt { jelly: *on.jelly, arms: on.arms.all.as_ptr(), steps: (on.arms.all.len() / ARMS) as i32, apart: on.arms.apart }
    }).collect();
    let rows: Vec<RowAt> = jellies.iter().zip(&at).map(|(on, jelly)| {
        assert!(on.bell.end <= many / 8);
        RowAt { jelly, from: on.bell.start as i32, to: on.bell.end as i32, threads: on.threads.map_or(std::ptr::null(), |threads| threads.as_ptr()) }
    }).collect();
    let shapes = ShapesAt {
        dome: shapes.dome.as_ptr(),
        hem: shapes.hem.as_ptr(),
        round: shapes.round.as_ptr(),
        canals: shapes.canals.as_ptr(),
        body: shapes.body.as_ptr(),
        rim: shapes.rim.as_ptr(),
        ring: shapes.ring.as_ptr(),
        over: shapes.over.as_ptr(),
        thread: shapes.thread.as_ptr(),
    };
    let parts = |v: f32| (v * 32767.0) as i32;
    let water = WaterAt {
        day: water.day.as_ptr(),
        shafts: water.shafts.as_ptr(),
        glow: water.glow.map(<[i16]>::as_ptr),
        on: parts(water.on),
        much: parts(water.much),
        between: parts(water.between),
        deep: water.deep,
        more: water.more,
        first: water.first,
        color: water.color,
    };
    // (It fills in what it reads of it.)
    let mut room = Vec::<i16>::with_capacity(6 * many);
    let (x, y, step) = (row.x, row.y, row.step);
    fill(row.rgba, |rgba| {
        // SAFETY: all of what it reads is as long as it takes it to be,
        // there is room for six numbers of each point, and it writes four
        // bytes for each.
        unsafe { sonora_jellies(shown_table().as_ptr().cast(), &bound(stage, &held), &shapes, &water, rows.as_ptr(), rows.len() as i32, motes.as_ptr(), motes.len() as i32, x, y, step, many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_jellies_glow(dying: *const i16, aside: Even, down: i32, much: i32, n: i32, out: *mut i16);
    fn sonora_jellies(shown: *const u8, bound: *const Bound, shapes: *const ShapesAt, water: *const WaterAt, jellies: *const RowAt, many: i32, motes: *const Mote, many_motes: i32, x: f32, y: f32, step: f32, n: i32, room: *mut i16, rgba: *mut u8);
}
