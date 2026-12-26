// SPDX-License-Identifier: AGPL-3.0-only

//! What galaxy has worked out in C (../../lanes/galaxy.c).

use super::*;

/// How a point's place in a row's own plane is kept (field for field, and
/// said there).
#[repr(C)]
struct Places {
    x: *const i16,
    y: *const i16,
    far: *const i16,
    round: *const i16,
    much: *const u8,
    sky: *const i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CloudSize {
    pub by: [i16; 4],
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FineSize {
    pub x: Even,
    pub y: Even,
    pub by: [i16; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Galaxy {
    pub cloud: [CloudSize; 5],
    pub fine: [FineSize; 4],
    pub turned: i32,
    pub more: i32,
    pub inks: [[i16; 4]; 3],
    pub sky: [[i16; 2]; 3],
}

/// A sun, or a knot.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Sun {
    pub x: f32,
    pub y: f32,
    pub least: i16,
    pub much: i16,
    pub at: [i16; 2],
}

#[repr(C)]
struct SunsNear {
    of: *const Sun,
    many: i32,
    half: f32,
    along: [f32; 2],
    down: [f32; 2],
}

/// Suns of one size that are near a row, or knots.
pub struct Suns<'a> {
    pub of: &'a [Sun],
    pub half: f32,
    pub along: [f32; 2],
    pub down: [f32; 2],
}

/// A star far behind.
pub struct Star<'a> {
    pub from: usize,
    pub light: &'a [i16],
    pub blue: i32,
    pub yellow: i32,
}

#[repr(C)]
struct StarOn {
    from: i32,
    many: i32,
    light: *const i16,
    blue: i32,
    yellow: i32,
}

#[repr(C)]
struct Told8 {
    x: f32,
    y: f32,
    step: f32,
    n: i32,
    suns: [SunsNear; 2],
    knots: SunsNear,
    stars: *const StarOn,
    stars_many: i32,
    hush: *const i16,
}

/// Tables, as many numbers long as is said there.
pub struct Tables {
    pub arms: Vec<i16>,
    pub out: Vec<i16>,
    pub heart: Vec<i16>,
    pub sun: Vec<i16>,
    pub knot: Vec<i16>,
}

#[repr(C)]
struct TablesAt {
    arms: *const i16,
    out: *const i16,
    heart: *const i16,
    sun: *const i16,
    knot: *const i16,
    corners: *const u32,
}

/// How far out a place is by the number that is kept of it: 1024 of them.
pub fn far(i: usize) -> f32 {
    let i = i as f32 + 0.5;
    if i < 19.2 { i / 4.8 } else { 40.0 * ((i / 512.0 - 1.0) * 2.6 + 0.2).exp() }
}

/// Where the points of a row are, before the galaxy turns.
pub struct Lie {
    many: usize,
    places: Vec<i16>,
    much: Vec<u8>,
}

impl Lie {
    /// Given where the first point is from the middle of the galaxy in its
    /// own plane, and how far on the next one is there.
    pub fn new(at: V2, on: V2, many: usize, tables: &Tables) -> Lie {
        assert!(many % 8 == 0 && tables.out.len() == 4096);
        let mut lie = Lie { many, places: vec![0; 4 * many], much: vec![0; many / 8] };
        // SAFETY: it writes four numbers for each point, and one for each
        // eight of them.
        unsafe { sonora_galaxy_places([at.x, at.y].as_ptr(), [on.x, on.y].as_ptr(), tables.out.as_ptr(), many as i32, lie.places.as_mut_ptr(), lie.much.as_mut_ptr()) }
        lie
    }
}

/// What there is on a row, and before it.
pub struct On<'a> {
    pub suns: [Suns<'a>; 2],
    pub knots: Suns<'a>,
    pub stars: Vec<Star<'a>>,
    pub sky: &'a [i16],
    pub hush: Option<&'a [i16]>,
}

pub fn row(stage: &Stage, galaxy: &Galaxy, tables: &Tables, lie: &Lie, on: &On, at: &Row, rgba: &mut [u8]) {
    let held = Held::of(stage);
    let near = |suns: &Suns| SunsNear { of: suns.of.as_ptr(), many: suns.of.len() as i32, half: suns.half, along: suns.along, down: suns.down };
    let stars: Vec<StarOn> = on.stars.iter().map(|star| {
        assert!(star.from + star.light.len() <= lie.many);
        StarOn { from: star.from as i32, many: star.light.len() as i32, light: star.light.as_ptr(), blue: star.blue, yellow: star.yellow }
    }).collect();
    fill(rgba, |rgba| {
        let many = lie.many;
        assert!(rgba.len() == 4 * many && on.sky.len() == many && on.hush.is_none_or(|hush| hush.len() == many));
        assert!(tables.arms.len() == 4096 && tables.out.len() == 4096 && tables.heart.len() == 2048 && tables.sun.len() == 368 && tables.knot.len() == 2 * 3009);
        assert!(on.knots.of.iter().all(|knot| knot.least == 0 || knot.least == 1));
        let [x, y, far, round] = [0, 1, 2, 3].map(|k| lie.places[k * many..].as_ptr());
        let places = Places { x, y, far, round, much: lie.much.as_ptr(), sky: on.sky.as_ptr() };
        let told = Told8 { x: at.x, y: at.y, step: at.step, n: many as i32, suns: [near(&on.suns[0]), near(&on.suns[1])], knots: near(&on.knots), stars: stars.as_ptr(), stars_many: stars.len() as i32, hush: on.hush.map_or(std::ptr::null(), |hush| hush.as_ptr()) };
        let tables = TablesAt { arms: tables.arms.as_ptr(), out: tables.out.as_ptr(), heart: tables.heart.as_ptr(), sun: tables.sun.as_ptr(), knot: tables.knot.as_ptr(), corners: corners().as_ptr() };
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_galaxy(shown_table().as_ptr(), &bound(stage, &held), galaxy, &tables, &places, &told, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_galaxy_places(at: *const f32, on: *const f32, out: *const i16, n: i32, to: *mut i16, much: *mut u8);
    fn sonora_galaxy(shown: *const u8, bound: *const Bound, galaxy: *const Galaxy, tables: *const TablesAt, lie: *const Places, row: *const Told8, rgba: *mut u8);
}
