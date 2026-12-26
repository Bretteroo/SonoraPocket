// SPDX-License-Identifier: AGPL-3.0-only

//! The threads of plasma (../../lanes/plasma.c, which says what each of these
//! is).

use super::*;

/// How far out the farthest corner of the screen is, in the steps
/// distances are told in; and at how many of them what goes by distance
/// is known: at every 32nd, and the colors at every 64th.
pub const FARTHEST: f32 = 30000.0;
pub const STEP: usize = 32;
pub const STEPS: usize = 944;
pub const COLORS: usize = 472;
/// How long the tables are of how light it is about a thread by how far
/// off that is, of its core, and of the glow about the ball by which way
/// it is.
pub const ABOUT: usize = 1024;
pub const CORE: usize = 256;
pub const ROUND: usize = 2048;

/// How a thread wanders: noise in four sizes, and which place the first
/// number of each is at.
pub struct Walk {
    pub lines: [Vec<f32>; 4],
    pub from: [f32; 4],
}

#[repr(C)]
struct WalkAt {
    lines: [*const f32; 4],
    from: [f32; 4],
}

/// Which way a thread and its two forks have gone, at each step out; and
/// how far to either side any of the three goes in a block of points whose
/// nearest is in each stretch of so many steps.
pub struct Ways {
    stem: Vec<i16>,
    forks: Vec<i16>,
    over: Vec<i16>,
    under: Vec<i16>,
    pub sides: Vec<[i16; 2]>,
}
pub const STRETCH: usize = 512;

/// Where what goes by distance is known: how far out, the logarithm of
/// it, and how much a thread wanders there.
pub struct Outward {
    pub out: Vec<f32>,
    pub u: Vec<f32>,
    pub begun: Vec<f32>,
}

/// The ways of a thread and its forks, from the first step where it
/// wanders at all to the last that is asked for. What there is about it
/// fades by `fades` for each part of how far out it is, and a block of
/// points is no more than `block` steps from its nearest to its farthest.
pub fn ways(outward: &Outward, steps: std::ops::Range<usize>, block: usize, fork: f32, fades: f32, walks: &[Walk; 3]) -> Ways {
    let none = || vec![0; STEPS + 8];
    let mut ways = Ways { stem: none(), forks: vec![0; 2 * (STEPS + 8)], over: none(), under: none(), sides: Vec::new() };
    let (from, end) = (steps.start / 4 * 4, steps.end.div_ceil(4) * 4);
    assert!([&outward.out, &outward.u, &outward.begun].iter().all(|v| v.len() == STEPS) && from < end && end <= STEPS);
    for walk in walks {
        for (k, often) in [1.7, 5.2, 15.0, 11.0].into_iter().enumerate() {
            let at = |i: usize| if k < 3 { outward.u[i] } else { outward.out[i] } * often - walk.from[k];
            assert!(at(from) >= 0.0 && walk.lines[k].len() > at(end - 1) as usize + 1);
        }
    }
    let walks = [0, 1, 2].map(|n| WalkAt { lines: [0, 1, 2, 3].map(|k| walks[n].lines[k].as_ptr()), from: walks[n].from });
    // SAFETY: it reads so many numbers of each and of the lines no more
    // than they have, as they go up with the distance, and writes as many
    // of the one and twice as many of the other.
    unsafe { sonora_plasma_ways(outward.u[from..].as_ptr(), outward.out[from..].as_ptr(), outward.begun[from..].as_ptr(), (end - from) as i32, fork, fades, walks.as_ptr(), ways.stem[from..].as_mut_ptr(), ways.forks[2 * from..].as_mut_ptr(), ways.over[from..].as_mut_ptr(), ways.under[from..].as_mut_ptr()) }
    ways.sides = (0..STEPS).step_by(STRETCH / STEP).map(|at| {
        let to = (at + (STRETCH + block) / STEP + 2).min(STEPS);
        ways.stem[at..to].iter().chain(&ways.forks[2 * at..2 * to]).fold([i16::MAX, i16::MIN], |[low, high], way| [low.min(*way), high.max(*way)])
    }).collect();
    ways
}

#[repr(C)]
struct ThreadAt {
    to: i32,
    fork: i32,
    core: i32,
    fork_core: i32,
    bright: i32,
    fork_bright: i32,
    all_bright: i32,
    stem: *const i16,
    forks: *const i16,
    over: *const i16,
    under: *const i16,
}

/// Which way a thread leaves, from how far out on it is forked, and how
/// bright it is.
pub struct Thread {
    pub to: i16,
    pub fork: i16,
    pub bright: f32,
}

/// Where some points of a row are from a thread and its forks: well over
/// all three, well under them, or so near that each has to be looked at.
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    Over,
    Under,
    Near,
}

/// Lay the light of a thread on some points of a row, which are so far out
/// and that way: what there is about it, and its core.
pub fn thread(thread: &Thread, ways: &Ways, seen: From, falls: &[Vec<i16>; 2], [far, way]: [&[i16]; 2], glow: &mut [i16], heart: &mut [i16]) {
    let many = far.len();
    assert!(many % 8 == 0 && way.len() == many && glow.len() == many && heart.len() == many);
    assert!(falls[0].len() == ABOUT && falls[1].len() == CORE);
    let part = |v: f32| (thread.bright * v * 32767.0) as i32;
    let at = ThreadAt { to: thread.to.into(), fork: thread.fork.into(), core: part(1.0), fork_core: part(0.6), bright: part(0.25), fork_bright: part(0.15), all_bright: part(0.55), stem: ways.stem.as_ptr(), forks: ways.forks.as_ptr(), over: ways.over.as_ptr(), under: ways.under.as_ptr() };
    // SAFETY: all have so many numbers, the tables are as long as it takes
    // them to be, and no step out is past `FARTHEST` (see `Place`).
    unsafe {
        if seen == From::Near {
            sonora_plasma_thread(&at, falls[0].as_ptr(), falls[1].as_ptr(), far.as_ptr(), way.as_ptr(), many as i32, glow.as_mut_ptr(), heart.as_mut_ptr());
        } else {
            sonora_plasma_beside(&at, (seen == From::Over) as i32, falls[0].as_ptr(), far.as_ptr(), way.as_ptr(), many as i32, glow.as_mut_ptr());
        }
    }
}

#[repr(C)]
struct GasAt {
    colors: *const i16,
    round: *const i16,
    clouds: [i16; 3],
    ball: [i16; 3],
}

pub struct Gas<'a> {
    pub colors: &'a [[i16; 12]],
    pub round: &'a [i16],
    pub clouds: [i16; 3],
    pub ball: [i16; 3],
}

#[repr(C)]
struct RowAt {
    far: *const i16,
    way: *const i16,
    near: *const i16,
    near_from: i32,
    near_to: i32,
    above: *const i16,
    below: *const i16,
    between: i32,
    glow: *const i16,
    heart: *const i16,
    many: i32,
}

/// Where the points of a row are: how far out, which way, and how near the
/// ball, which there is something of from one point to another. (There
/// are eight more than are shown.)
pub struct Place {
    pub far: Vec<i16>,
    pub way: Vec<i16>,
    pub near: Vec<i16>,
    pub near_in: std::ops::Range<usize>,
}

/// A row, from the light laid on it, and the clouds at every eighth point
/// of the rows above and below, between which it is so far on.
pub fn row(stage: &Stage, gas: &Gas, place: &Place, clouds: [&[i16]; 2], between: f32, light: [&[i16]; 2], rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!([&place.far, &place.way, &place.near].iter().all(|v| v.len() == many + 8) && light.iter().all(|v| v.len() == many));
        assert!(gas.colors.len() == COLORS && gas.round.len() == ROUND && clouds.iter().all(|v| v.len() > many / 8));
        let at = RowAt {
            far: place.far.as_ptr(),
            way: place.way.as_ptr(),
            near: place.near.as_ptr(),
            near_from: place.near_in.start as i32,
            near_to: place.near_in.end as i32,
            above: clouds[0].as_ptr(),
            below: clouds[1].as_ptr(),
            between: (between * 32768.0) as i32,
            glow: light[0].as_ptr(),
            heart: light[1].as_ptr(),
            many: many as i32,
        };
        let gas = GasAt { colors: gas.colors.as_ptr().cast(), round: gas.round.as_ptr(), clouds: gas.clouds, ball: gas.ball };
        // SAFETY: as above, and it writes four bytes for each point.
        unsafe { sonora_plasma_row(shown_table().as_ptr(), &bound(stage, &held), &gas, &at, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_plasma_ways(u: *const f32, out: *const f32, begun: *const f32, n: i32, fork: f32, fades: f32, walks: *const WalkAt, stem: *mut i16, forks: *mut i16, over: *mut i16, under: *mut i16);
    fn sonora_plasma_beside(thread: *const ThreadAt, over: i32, about: *const i16, far: *const i16, way: *const i16, n: i32, glow: *mut i16);
    fn sonora_plasma_thread(thread: *const ThreadAt, about: *const i16, core: *const i16, far: *const i16, way: *const i16, n: i32, glow: *mut i16, heart: *mut i16);
    fn sonora_plasma_row(shown: *const u8, bound: *const Bound, gas: *const GasAt, row: *const RowAt, rgba: *mut u8);
}
