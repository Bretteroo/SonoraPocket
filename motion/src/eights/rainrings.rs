// SPDX-License-Identifier: AGPL-3.0-only

//! What rainrings has worked out in C (../../lanes/rainrings.c).

use super::*;

/// How the water leans is told in so many parts of one, and how far from a
/// ring's front a point is in so many of one of Sonora's.
pub const LEAN: f32 = 8192.0;
pub const PARTS: f32 = 32.0;
/// A ring's table has so many places for each of Sonora's.
pub const FINE: usize = 8;
/// How many places the sky has in a row.
pub const ACROSS: usize = 128;

/// Places along a line in noise.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Line {
    x: Even,
    y: Even,
}

impl Line {
    pub fn new(at: V2, on: V2) -> Line {
        let of = |at: f32, on: f32| Even::place(f64::from(at), f64::from(on));
        Line { x: of(at.x, on.x), y: of(at.y, on.y) }
    }

    /// The same at the next size of `fbm`: twice as fine, and turned.
    pub fn finer(at: V2, on: V2) -> (V2, V2) {
        let turned = |p: V2| V2 { x: 1.6 * p.x - 1.2 * p.y, y: 1.2 * p.x + 1.6 * p.y };
        let at = turned(at);
        (V2 { x: at.x + 11.3, y: at.y + 11.3 }, turned(on))
    }
}

/// Where a row of the sky is in the noises its clouds are made of, and its
/// colors: what is behind them, the clouds, the deep, and the two others.
#[repr(C)]
pub struct Sky {
    pub bent: [Line; 2],
    pub cloud: [Line; 3],
    pub other: [Line; 3],
    pub colors: [[i16; 4]; 5],
}

/// A row of it, as light and as that is shown: `rosy` is how much of the
/// fourth color there may be.
pub fn sky(stage: &Stage, told: &Sky, rosy: &[i16; ACROSS], light: &mut [[u8; 4]], shown: &mut [[u8; 4]]) {
    assert!(light.len() == ACROSS && shown.len() == ACROSS);
    let held = Held::of(stage);
    // SAFETY: all have as many places as it is told.
    unsafe { sonora_rainrings_sky(corners().as_ptr(), shown_table().as_ptr(), &bound(stage, &held), told, rosy.as_ptr(), ACROSS as i32, light.as_mut_ptr().cast(), shown.as_mut_ptr().cast()) }
}

/// How the water leans in the wind at a row of places: `calm` is noise, and
/// `wave` where the three waves are.
pub fn wind(calm: &[i16], wave: &[Even; 3], out: &mut [i16]) {
    let n = calm.len();
    let (x, y) = out.split_at_mut(n);
    assert!(n % 8 == 0 && y.len() == n);
    // SAFETY: all three have as many places as it is told.
    unsafe { sonora_rainrings_wind(calm.as_ptr(), wave.as_ptr(), n as i32, x.as_mut_ptr(), y.as_mut_ptr()) }
}

/// The sky as the water has it: how far apart its places are, the last of them
/// each way, and two colors, that of deep water and what lies over all where a
/// list is.
#[repr(C)]
pub struct Water<'a> {
    sky: *const u8,
    apart: i16,
    last: [i16; 2],
    none: i16,
    pub deep: [i16; 4],
    pub over: [i16; 4],
    held: std::marker::PhantomData<&'a [u8]>,
}

/// How far apart a sky's places are, as what a lean is taken times (`times` is
/// how many of them a lean of one goes), and the last of them each way.
fn reach(sky: &[[u8; 4]], times: f32) -> (i16, [i16; 2]) {
    let down = sky.len() / ACROSS;
    assert!(sky.len() % ACROSS == 0 && (2..=128).contains(&down));
    // (One place before the last of them, which is the furthest that is read.)
    let last = |places: usize| ((places - 1) * 256 - 1).min(32767) as i16;
    ((times * 256.0 / LEAN * 32768.0) as i16, [last(ACROSS), last(down)])
}

impl Water<'_> {
    pub fn new(sky: &[[u8; 4]], times: f32, deep: [i16; 4], over: [i16; 4]) -> Water<'_> {
        let (apart, last) = reach(sky, times);
        Water { sky: sky.as_ptr().cast(), apart, last, none: 0, deep, over, held: std::marker::PhantomData }
    }
}

/// The colors of water that leans little, as they are shown: deep water and
/// what lies over all where a list is, in 128ths of a step; and what a lean is
/// taken times to be how much deep water there is, or white, and how much of
/// what lies over all is taken times.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Colors {
    pub deep: [i16; 4],
    pub deeper: [i16; 4],
    pub lighter: [i16; 4],
    pub over: [i16; 4],
    pub covers: [i16; 4],
}

#[repr(C)]
struct Seen {
    sky: *const u8,
    apart: i16,
    last: [i16; 2],
    none: i16,
    colors: Colors,
}

/// How still water is shown at a row of places, from how it leans there (the
/// first two rows of `soft`) and how much of what lies over it there is: put
/// in the next three.
pub fn still(stage: &Stage, water: &Water, (x, y): (Even, i16), much: &[i16], soft: &mut [i16]) {
    let (held, n) = (Held::of(stage), much.len());
    let (lean, out) = soft.split_at_mut(2 * n);
    assert!(n % 8 == 0 && out.len() == 3 * n && y >= 0);
    // SAFETY: each row has as many places as it is told, and the sky is asked
    // for no place that it hasn't got.
    unsafe { sonora_rainrings_still(shown_table().as_ptr(), &bound(stage, &held), water, x, y, lean.as_ptr(), lean[n..].as_ptr(), much.as_ptr(), n as i32, out.as_mut_ptr()) }
}

/// A drop's rings by how far a point is from their front: `wave` at every
/// place times what is in `much` at every eighth.
pub fn waves(wave: &[i16], much: &[i16], out: &mut [i16]) {
    let n = out.len();
    assert!(n % 8 == 0 && wave.len() == n && much.len() > n / 8);
    // SAFETY: all are as long as it takes them to be.
    unsafe { sonora_rainrings_waves(wave.as_ptr(), much.as_ptr(), n as i32, out.as_mut_ptr()) }
}

/// A drop's rings in a row.
#[repr(C)]
struct Ring {
    far: *const i16,
    near: *const i16,
    front: f32,
    close: i32,
    begins: i32,
    last: i16,
    down: i16,
    across: Even,
}

/// Those of one drop: how far its front is from it, and how far before that
/// the tables begin (`far` is for what is as far as `span` or nearer).
pub struct Rings {
    pub front: f32,
    pub begins: f32,
    pub span: f32,
    pub far: Vec<i16>,
    pub near: Vec<i16>,
}

/// Which eights of a row the rings of up to sixteen drops are in: two
/// stretches for each. `drops` are how far across and down each is, and where
/// its rings begin and end; `at` is the first of the points, `step` how far
/// apart they are.
pub fn stretches(drops: &[[f32; 16]; 4], at: V2, step: f32, eights: usize) -> [[u8; 4]; 16] {
    let mut out = [[0; 4]; 16];
    assert!(eights < 256);
    // SAFETY: both have sixteen places.
    unsafe { sonora_rainrings_stretches(drops.as_ptr(), at.x, at.y, step, eights as i32, out.as_mut_ptr()) };
    out
}

/// Adds what they do to so many eights of a row, `at` being where its first
/// point is from the drop, and `step` how far apart they are. How far a point
/// is from the drop is worked out by itself if it is as near as `close`.
/// `lean` is a row for how it leans across, and one for how it does down.
pub fn ring(rings: &Rings, at: V2, step: f32, close: f32, eights: std::ops::Range<usize>, lean: &mut [i16]) {
    let parts = 32767.0 / rings.span;
    let told = Ring {
        far: rings.far.as_ptr(),
        near: rings.near.as_ptr(),
        front: rings.front,
        close: ((close - rings.front) * PARTS) as i32,
        begins: (rings.begins * PARTS) as i32 + 2,
        last: rings.far.len() as i16 - 1,
        down: (at.y * parts) as i16,
        across: Even::near(at.x * parts, step * parts),
    };
    let (x, y) = lean.split_at_mut(lean.len() / 2);
    assert!(rings.near.len() == rings.far.len() && !rings.far.is_empty() && 8 * eights.end <= x.len().min(y.len()));
    // SAFETY: it reads the tables no further than the last of them, and adds
    // to those eights alone.
    unsafe { sonora_rainrings_ring(&told, at.x, at.y, step, eights.start as i32, eights.end as i32, x.as_mut_ptr(), y.as_mut_ptr()) }
}

/// How the water leans in the wind at every other point: a row for how it
/// leans across, and one for how it does down. `soft` has it at every fourth
/// of them, and at one past the last.
pub fn lean(soft: &[i16], lean: &mut [i16]) {
    let (n, places) = (lean.len() / 2, soft.len() / 5);
    let (x, y) = lean.split_at_mut(n);
    assert!(n % 8 == 0 && y.len() == n && places > n / 4);
    // SAFETY: both rows have as many as are asked for, and `soft` one more
    // than a quarter of that.
    unsafe { sonora_rainrings_lean(soft.as_ptr(), places as i32, n as i32, x.as_mut_ptr(), y.as_mut_ptr()) }
}

/// How long a row of so many of every other point is, with its six parts: how
/// each of the three colors is shown, in 128ths of a step, how the water leans
/// across and down, and the most that it leans in each four, with a few more.
pub fn long(many: usize) -> usize {
    5 * many + whole(many / 4) + 16
}

/// The rest of such a row, once it is known how the water leans. In the eights
/// that `kind` doesn't mark it is still. `sky` is the one that is as it is
/// shown.
pub fn halves(sky: &[[u8; 4]], times: f32, colors: &Colors, kind: &[u8], soft: &[i16], (x, y): (Even, i16), (much, from): (&[i16], usize), out: &mut [i16]) {
    let (apart, last) = reach(sky, times);
    let seen = Seen { sky: sky.as_ptr().cast(), apart, last, none: 0, colors: *colors };
    let (n, places) = (8 * kind.len(), soft.len() / 5);
    assert!(places > 2 * kind.len() && y >= 0 && (from >= n || much.len() == n) && out.len() == long(n));
    // SAFETY: all are as long as it takes them to be, and the sky is asked for
    // no place that it hasn't got.
    unsafe { sonora_rainrings_halves(&seen, kind.as_ptr(), soft.as_ptr(), places as i32, x, y, much.as_ptr(), from as i32, n as i32, out.as_mut_ptr()) }
}

/// Marks the eights of a row where the water leans more than so much in either
/// of two rows that say how much. Whether there are any.
pub fn strong(rows: [&[i16]; 2], strong: i16, kind: &mut [u8]) -> bool {
    assert!(kind.len() % 8 == 0 && rows.iter().all(|row| row.len() >= kind.len()));
    // SAFETY: all three are as long as it is told.
    unsafe { sonora_rainrings_strong(rows[0].as_ptr(), rows[1].as_ptr(), strong, kind.len() as i32, kind.as_mut_ptr()) != 0 }
}

/// Shows the eights of a row that `kind` marks, from the rows of so many of
/// every other point that `from_halves` is given. If it marks one with a 2,
/// that has something on it: its light goes to `col`, with how dark it is
/// after it. From `from` on there is `much` of what lies over all.
#[allow(clippy::too_many_arguments)]
pub fn row(stage: &Stage, water: &Water, kind: &[u8], rows: &[&[i16]], many: usize, (x, y): (Even, i16), (much, from): (&[i16], usize), col: &mut [i16], rgba: &mut [u8]) {
    let held = Held::of(stage);
    assert!(matches!(rows.len(), 1 | 4) && many >= super::halves(rgba.len() / 4) && rows.iter().all(|row| row.len() == long(many)));
    let of: [_; 4] = std::array::from_fn(|k| rows.get(k).map_or(std::ptr::null(), |row| row.as_ptr()));
    fill_over(rgba, |rgba| {
        let n = rgba.len() / 4;
        assert!(kind.len() >= n / 8 && y >= 0 && (from >= n || much.len() == n) && (col.len() == 4 * n || !kind.contains(&2)));
        // SAFETY: all are as long as it takes them to be, and the sky is asked
        // for no place that it hasn't got.
        unsafe {
            sonora_rainrings_row(
                shown_table().as_ptr(), &bound(stage, &held), water, kind.as_ptr(), of.as_ptr(), many as i32, x, y, much.as_ptr(), from as i32, n as i32, col.as_mut_ptr(), rgba.as_mut_ptr(),
            )
        }
    });
}

/// Shows those that had something on them.
pub fn last(stage: &Stage, water: &Water, kind: &[u8], (much, from): (&[i16], usize), col: &[i16], rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill_over(rgba, |rgba| {
        let n = rgba.len() / 4;
        assert!(kind.len() >= n / 8 && col.len() == 4 * n && (from >= n || much.len() == n));
        // SAFETY: as above.
        unsafe { sonora_rainrings_last(shown_table().as_ptr(), &bound(stage, &held), water, kind.as_ptr(), much.as_ptr(), from as i32, n as i32, col.as_ptr(), rgba.as_mut_ptr()) }
    });
}

/// A petal as a row has it: where the first point is on it, across and along,
/// and how much more each after that, in 8192ths of its size; that size, in
/// 16ths of Sonora's; how far off its shadow is, and which way the light
/// comes.
#[repr(C)]
pub struct Petal {
    pub x: Even,
    pub y: Even,
    pub size: i16,
    pub shadow: [i16; 2],
    pub light: [i16; 2],
    pub none: i16,
}

#[repr(C)]
struct Shape {
    look: *const i16,
    wide: *const i16,
    over: *const i16,
}

/// What there is at 512 places along a petal: its color and how wide it is
/// there, that alone, and a third of one over how far it is from where the
/// veins begin.
pub struct Petals {
    pub look: Vec<[i16; 4]>,
    pub wide: Vec<i16>,
    pub over: Vec<i16>,
}

/// How many places along a petal those tables have.
pub const ALONG: usize = 512;

/// Lays one over so many eights of a row's light.
pub fn petal(told: &Petal, petals: &Petals, eights: std::ops::Range<usize>, col: &mut [i16]) {
    let n = col.len() / 4;
    assert!(petals.look.len() == ALONG && petals.wide.len() == ALONG && petals.over.len() == ALONG && 8 * eights.end <= n);
    let shape = Shape { look: petals.look.as_ptr().cast(), wide: petals.wide.as_ptr(), over: petals.over.as_ptr() };
    // SAFETY: it reads those tables no further than their 512 places.
    unsafe { sonora_rainrings_petal(told, &shape, eights.start as i32, eights.end as i32, n as i32, col.as_mut_ptr()) }
}

unsafe extern "C" {
    fn sonora_rainrings_sky(corners: *const u32, table: *const u8, bound: *const Bound, told: *const Sky, rosy: *const i16, n: i32, light: *mut u8, shown: *mut u8);
    fn sonora_rainrings_wind(calm: *const i16, wave: *const Even, n: i32, x: *mut i16, y: *mut i16);
    fn sonora_rainrings_still(shown: *const u8, bound: *const Bound, water: *const Water, x: Even, y: i16, lean_x: *const i16, lean_y: *const i16, much: *const i16, n: i32, out: *mut i16);
    fn sonora_rainrings_waves(wave: *const i16, much: *const i16, n: i32, out: *mut i16);
    fn sonora_rainrings_ring(ring: *const Ring, x: f32, y: f32, step: f32, from: i32, to: i32, lean_x: *mut i16, lean_y: *mut i16);
    fn sonora_rainrings_lean(soft: *const i16, places: i32, n: i32, lean_x: *mut i16, lean_y: *mut i16);
    fn sonora_rainrings_halves(seen: *const Seen, kind: *const u8, soft: *const i16, places: i32, x: Even, y: i16, much: *const i16, from: i32, n: i32, out: *mut i16);
    fn sonora_rainrings_strong(a: *const i16, b: *const i16, strong: i16, n: i32, kind: *mut u8) -> i32;
    fn sonora_rainrings_stretches(drops: *const [f32; 16], x: f32, y: f32, step: f32, eights: i32, out: *mut [u8; 4]);
    fn sonora_rainrings_row(
        shown: *const u8, bound: *const Bound, water: *const Water, kind: *const u8, of: *const *const i16, many: i32, x: Even, y: i16, much: *const i16, from: i32, n: i32, col: *mut i16,
        rgba: *mut u8,
    );
    fn sonora_rainrings_last(shown: *const u8, bound: *const Bound, water: *const Water, kind: *const u8, much: *const i16, from: i32, n: i32, col: *const i16, rgba: *mut u8);
    fn sonora_rainrings_petal(told: *const Petal, shape: *const Shape, from: i32, to: i32, n: i32, col: *mut i16);
}
