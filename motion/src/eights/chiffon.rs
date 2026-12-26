// SPDX-License-Identifier: AGPL-3.0-only

//! What chiffon has worked out in C (../../lanes/chiffon.c).

use super::*;

/// Angles are told in so many parts of a round, how far a point is from the
/// middle of a veil in so many of one of Sonora's, and how steep a veil stands
/// in so many of one, the folds no steeper than .6 being 4096.
pub const ROUND: f32 = 65536.0;
pub const PARTS: f32 = 64.0;
pub const STEEP: f32 = 4096.0 / 0.6;

/// A veil by how far along it a point is alone: where its middle is and half
/// how wide it is, one over that, how much its finest folds stand out, and
/// where each of its three folds begins.
pub type Along = [i16; 8];

/// What is kept of a veil at every eighth point of a row.
const KEPT: usize = 8;

/// How many places those are for a row of so many points: a few past its end.
pub fn places(many: usize) -> usize {
    whole(whole(many) / 8) + 8
}

/// Where a row of them is along a veil, and how far across it.
#[derive(Clone, Copy)]
pub struct Across {
    pub x: Even,
    pub y: f32,
    pub down: f32,
}

/// What is kept of each veil in a row, `sun` being how much of its light comes
/// to each place, in the room that another such row has had, if there is one.
pub fn nodes(veils: &[(&[Along], Across)], sun: &[i16], room: Option<Vec<i16>>) -> Vec<i16> {
    let many = sun.len();
    let mut out = room.unwrap_or_default();
    out.resize(veils.len() * KEPT * many, 0);
    assert!(many % 8 == 0);
    for ((along, across), out) in veils.iter().zip(out.chunks_exact_mut(KEPT * many)) {
        assert!(along.len() > 1);
        // SAFETY: it keeps to the places there are, and writes eight rows of
        // as many as `sun` has.
        unsafe { sonora_chiffon_nodes(along.as_ptr(), along.len() as i32, across.x, across.y, across.down, sun.as_ptr(), many as i32, many as i32, out.as_mut_ptr()) }
    }
    out
}

/// How the veils are folded in a row: at every fourth point, how steep they
/// stand and how much there is of them to look through.
#[derive(Default)]
pub struct Folds {
    folds: Vec<[i16; 4]>,
    ridged: Vec<u8>,
}

/// From what is kept in the rows above and below of so many veils, `down` of
/// the way from the one to the other.
pub fn folds(kept: [&[i16]; 2], down: f32, veils: usize, room: Option<Folds>) -> Folds {
    let one = kept[0].len() / veils;
    let (n, mut folds) = (one / KEPT, room.unwrap_or_default());
    folds.folds.resize(veils * n, [0; 4]);
    folds.ridged.resize(veils * n, 0);
    assert!(kept[1].len() == kept[0].len() && n % 8 == 0);
    for (k, (folds, ridged)) in folds.folds.chunks_exact_mut(n).zip(folds.ridged.chunks_exact_mut(n)).enumerate() {
        let [upper, lower] = kept.map(|kept| kept[k * one..][..one].as_ptr());
        // SAFETY: of each it reads eight rows of `n` and writes a row.
        unsafe { sonora_chiffon_folds(upper, lower, (down * 32767.0) as i16, n as i32, folds.as_mut_ptr(), ridged.as_mut_ptr()) }
    }
    folds
}

/// One veil: the color it takes away, that of its shine, and where in its
/// weave a row is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Veil {
    pub takes: [i16; 4],
    pub light: [i16; 4],
    pub x: Even,
    pub y: Even,
}

/// What of it there is in the row, with the row's own light, and what shines
/// of all the veils.
#[repr(C)]
struct Cloth {
    folds: [*const [i16; 4]; 2],
    ridged: [*const u8; 2],
    off: *const i16,
    half: *const i16,
    shine: *const i16,
    on: *const u8,
    col: *mut i16,
    all: *mut i16,
    n: i32,
}

/// Lays the veils over a row's light, and adds to `all` what shines. `down` is
/// how far from the one kept row to the other it is, and `folds` are those
/// above and below.
pub fn lay(veils: &[Veil], kept: [&[i16]; 2], down: f32, folds: [&Folds; 2], col: &mut [i16], all: &mut [i16]) {
    let (one, n) = (kept[0].len() / veils.len(), all.len());
    let apart = one / KEPT;
    let (mut edge, mut on) = (vec![0; 3 * apart], vec![0u8; apart]);
    assert!(kept[1].len() == kept[0].len() && apart == places(n) && col.len() == 3 * n && n % 8 == 0);
    assert!(folds.iter().all(|folds| folds.folds.len() == veils.len() * apart && folds.ridged.len() == folds.folds.len()));
    for (k, told) in veils.iter().enumerate() {
        let kept = kept.map(|kept| kept[k * one..][..one].as_ptr());
        let cloth = Cloth {
            folds: folds.map(|f| f.folds[k * apart..].as_ptr()),
            ridged: folds.map(|f| f.ridged[k * apart..].as_ptr()),
            off: edge.as_ptr(),
            half: edge[apart..].as_ptr(),
            shine: edge[2 * apart..].as_ptr(),
            on: on.as_ptr(),
            col: col.as_mut_ptr(),
            all: all.as_mut_ptr(),
            n: n as i32,
        };
        // SAFETY: all of what they read and write is as long as they take it
        // to be, and there is room past the last of `on` for the end of it.
        unsafe {
            sonora_chiffon_edges(kept[0], kept[1], apart as i32, (down * 32767.0) as i16, edge.as_mut_ptr(), on.as_mut_ptr());
            on[n / 8] = 0;
            sonora_chiffon_veil(told, &cloth);
        }
    }
}

/// The light behind them, between two colors by how much of the sun's there
/// is.
pub fn ground(cold: [i16; 3], warm: [i16; 3], sun: &[i16], col: &mut [i16]) {
    let n = col.len() / 3;
    assert!(col.len() % 24 == 0 && sun.len() > n / 8);
    // SAFETY: as above.
    unsafe { sonora_chiffon_ground(cold.as_ptr(), warm.as_ptr(), sun.as_ptr(), n as i32, col.as_mut_ptr()) }
}

/// Finish a row: `all` of what shines, as much as is `bright`, goes to white,
/// and there is `much` of a color over it from one point on.
pub fn row(stage: &Stage, col: &[i16], all: &[i16], bright: &[i16], over: [i16; 3], much: &[i16], from: usize, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(col.len() == 3 * many && all.len() == many && bright.len() > many / 8 && (from >= many || much.len() == many));
        // SAFETY: as above.
        unsafe { sonora_chiffon(shown_table().as_ptr(), &bound(stage, &held), col.as_ptr(), all.as_ptr(), bright.as_ptr(), over.as_ptr(), much.as_ptr(), from as i32, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_chiffon_nodes(along: *const Along, places: i32, x: Even, y: f32, down: f32, sun: *const i16, n: i32, apart: i32, out: *mut i16);
    fn sonora_chiffon_folds(upper: *const i16, lower: *const i16, down: i16, n: i32, folds: *mut [i16; 4], ridged: *mut u8);
    fn sonora_chiffon_edges(upper: *const i16, lower: *const i16, n: i32, down: i16, out: *mut i16, on: *mut u8);
    fn sonora_chiffon_veil(told: *const Veil, cloth: *const Cloth);
    fn sonora_chiffon_ground(cold: *const i16, warm: *const i16, sun: *const i16, n: i32, col: *mut i16);
    fn sonora_chiffon(shown: *const u8, bound: *const Bound, light: *const i16, all: *const i16, bright: *const i16, over: *const i16, much: *const i16, from: i32, n: i32, rgba: *mut u8);
}
