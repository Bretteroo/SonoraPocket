// SPDX-License-Identifier: AGPL-3.0-only

//! What parasol has worked out in C (../../lanes/parasol.c).

use super::*;

/// How many numbers each of the tables has (../lanes/parasol.c says what
/// they go by).
pub const PAPER: usize = 16384;
pub const BAR: usize = 192;
pub const ROOT: usize = 4608;
pub const PETALS: usize = 4096;
pub const LEAF: usize = 1024;
pub const CANE: usize = 512;

/// What is painted on it, and its ribs: none of this changes.
pub struct Painted {
    pub paper: Vec<[i16; 2]>,
    pub same: Vec<i16>,
    pub over: Vec<i16>,
    pub bar: Vec<i16>,
    pub root: Vec<[i16; 2]>,
    pub petals: Vec<[i16; 2]>,
    pub leaf: Vec<i16>,
}

/// Where the parasol is at a point: how far round, in 65536ths of two
/// panels, and how far out, in 256ths of one of Sonora's points.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Place {
    pub round: i32,
    pub out: i32,
}

/// The places at every eighth point of a row, and at the one after them.
pub struct Places {
    all: Vec<Place>,
    /// The least and the most of how far round they are.
    round: (i32, i32),
}

impl Places {
    pub fn new(all: Vec<Place>) -> Places {
        assert!(all.iter().all(|at| (0..262_144).contains(&at.out)));
        let round = all.iter().fold((i32::MAX, i32::MIN), |(least, most), at| (least.min(at.round), most.max(at.round)));
        Places { all, round }
    }
}

/// The panels in sight: how each takes the light, where its ribs have
/// their knots, and how light its cane is.
pub struct Panels {
    pub own: Vec<i16>,
    pub knots: Vec<i16>,
    pub cane: Vec<i16>,
}

/// A flower: where in its part of the wreath, which way it is turned (the
/// cosine and the sine), how large it is, and on which side its leaf is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Flower {
    pub x: i16,
    pub y: i16,
    pub cos: i16,
    pub sin: i16,
    pub size: i16,
    pub side: i16,
}

/// How far it has turned: that of its panels, of its fibers, and of its
/// flowers; and the panels and the flowers in sight.
pub struct Turned {
    pub turn: i32,
    pub fibers: [i32; 2],
    pub bloom: i32,
    pub panels: Arc<Panels>,
    pub flowers: Vec<Flower>,
}

/// The light on the paper and through it at every fourth point, above a
/// row and below it, how far down between them it is, and how much of
/// each point gives way to the page (none of any, if there are none).
pub struct Light<'a> {
    pub bright: [&'a [i16]; 2],
    pub warm: [&'a [i16]; 2],
    pub between: f32,
    pub page: &'a [i16],
}

/// The first color, how far from it the second, the third, and the last
/// are, the fourth, and how far from that the fifth is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Colors {
    pub first: [i16; 3],
    pub second: [i16; 3],
    pub third: [i16; 3],
    pub last: [i16; 3],
    pub dark: [i16; 3],
    pub pale: [i16; 3],
}

#[repr(C)]
struct PaintedAt {
    paper: *const [i16; 2],
    same: *const i16,
    over: *const i16,
    bar: *const i16,
    root: *const [i16; 2],
    petals: *const [i16; 2],
    leaf: *const i16,
}

#[repr(C)]
struct FrameAt {
    turn: i32,
    fibers: [i32; 2],
    flowers: i32,
    own: *const i16,
    knots: *const i16,
    cane: *const i16,
    all: *const Flower,
    bright: [*const i16; 2],
    warm: [*const i16; 2],
    between: i32,
    page: *const i16,
    colors: Colors,
}

/// The light in a row of the grid it is worked out on: that on the paper,
/// and that through it.
pub fn light(near: &[i16], far: &[i16], sun: &[i16], bright: &mut [i16], warm: &mut [i16]) {
    let n = bright.len();
    assert!(n % 8 == 0 && [near.len(), far.len(), sun.len(), warm.len()] == [n; 4]);
    // SAFETY: it reads and writes as many numbers of each as there are.
    unsafe { sonora_parasol_light(near.as_ptr(), far.as_ptr(), sun.as_ptr(), n as i32, bright.as_mut_ptr(), warm.as_mut_ptr()) }
}

pub fn row(stage: &Stage, painted: &Painted, turned: &Turned, colors: &Colors, light: &Light, places: &Places, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    let grid = whole(many / 4 + 1);
    assert!([painted.paper.len(), painted.same.len(), painted.over.len()] == [PAPER, 256, 256]);
    assert!([painted.bar.len(), painted.root.len(), painted.petals.len(), painted.leaf.len()] == [BAR, ROOT, PETALS, LEAF]);
    assert!(places.all.len() > many / 8 && light.bright.iter().chain(&light.warm).all(|of| of.len() >= grid));
    assert!(light.page.is_empty() || light.page.len() >= many);
    // Every panel and every flower that a point of the row is in.
    let panels = &*turned.panels;
    let sight = 0..panels.own.len() as i32;
    assert!(panels.knots.len() == panels.own.len() && panels.cane.len() == panels.own.len() * CANE && sight.end < 64);
    let blooms = 0..turned.flowers.len() as i32;
    let bloom = |round: i32| (turned.bloom + (round as f32 * 1.200_140_4) as i32) >> 16;
    assert!([places.round.0, places.round.1].iter().all(|&round| sight.contains(&((round + turned.turn) >> 15)) && blooms.contains(&bloom(round))));
    let painted = PaintedAt {
        paper: painted.paper.as_ptr(),
        same: painted.same.as_ptr(),
        over: painted.over.as_ptr(),
        bar: painted.bar.as_ptr(),
        root: painted.root.as_ptr(),
        petals: painted.petals.as_ptr(),
        leaf: painted.leaf.as_ptr(),
    };
    let frame = FrameAt {
        turn: turned.turn,
        fibers: turned.fibers,
        flowers: turned.bloom,
        own: panels.own.as_ptr(),
        knots: panels.knots.as_ptr(),
        cane: panels.cane.as_ptr(),
        all: turned.flowers.as_ptr(),
        bright: light.bright.map(<[i16]>::as_ptr),
        warm: light.warm.map(<[i16]>::as_ptr),
        between: (light.between * 32767.0) as i32,
        page: if light.page.is_empty() { std::ptr::null() } else { light.page.as_ptr() },
        colors: *colors,
    };
    // (It fills in what it reads of it.)
    let mut room = Vec::<i16>::with_capacity(3 * many + 96);
    fill(row.rgba, |rgba| {
        // SAFETY: all of what it reads is as long as it takes it to be,
        // there is room for three times as many numbers and 96, and it
        // writes four bytes for each point.
        unsafe { sonora_parasol(shown_table().as_ptr().cast(), &bound(stage, &held), corners().as_ptr(), &painted, &frame, places.all.as_ptr(), many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_parasol_light(near: *const i16, far: *const i16, sun: *const i16, n: i32, bright: *mut i16, warm: *mut i16);
    fn sonora_parasol(shown: *const u8, bound: *const Bound, corners: *const u32, painted: *const PaintedAt, frame: *const FrameAt, places: *const Place, n: i32, room: *mut i16, rgba: *mut u8);
}
