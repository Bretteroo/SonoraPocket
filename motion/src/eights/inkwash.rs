// SPDX-License-Identifier: AGPL-3.0-only

//! What inkwash has worked out in C (../../lanes/inkwash.c).

use super::*;

/// How many numbers there are of each column of a rank of hills, and of
/// the one that is painted again (which each is is said there).
pub const COLUMNS: usize = 11;
pub const OWN: usize = 13;

/// A row of a rank of hills.
#[repr(C)]
struct Told8 {
    columns: *const i16,
    own: *const i16,
    tops: *const i16,
    falls: *const i16,
    trees: *const i16,
    lines: *const i16,
    many: i32,
    row: HillsRow,
    own_from: i32,
    own_to: i32,
    going: i32,
    gone: i32,
    gone_too: i32,
}

/// What of them goes by how far down the screen the row is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HillsRow {
    pub up: i32,
    pub low: i32,
    pub white: i32,
    pub grain: i32,
    pub strokes: i32,
    pub tree: i32,
}

/// The hill of a rank that is painted again: its columns, which eights of
/// them it is in, how far the last of it has gone (nothing, if it is
/// there), and where a row is in the noise by which it goes.
pub struct Own<'a> {
    pub columns: &'a [i16],
    pub from: usize,
    pub to: usize,
    pub going: i32,
    pub gone: [i32; 2],
}

/// What there is of a wash, of strokes, and of mist so far down a hill;
/// and what there is of a tree and of a line so far off.
pub struct Tables<'a> {
    pub falls: &'a [i16],
    pub trees: &'a [i16],
    pub lines: &'a [i16],
}

/// A row's ink while it is laid on: how much of what is behind is still
/// to be seen, how much is clear of any hill, if that is asked for, and
/// the ink itself.
pub struct Laid {
    pub left: Vec<i16>,
    pub clear: Option<Vec<i16>>,
    pub ink: Vec<i16>,
}

pub fn hills(row: HillsRow, columns: &[i16], tops: &[i16], tables: &Tables, own: Option<&Own>, wet: &[u8], mist: &[i16], laid: &mut Laid) {
    let n = laid.ink.len();
    assert!(n % 8 == 0 && columns.len() == COLUMNS * n && tops.len() * 8 >= n && wet.len() >= n && mist.len() >= n && laid.left.len() == n);
    assert!(tables.falls.len() >= 4 * 1026 && tables.trees.len() >= 434 && tables.lines.len() >= 128);
    assert!(own.is_none_or(|own| own.columns.len() == OWN * n) && laid.clear.as_ref().is_none_or(|clear| clear.len() == n));
    let told = Told8 {
        columns: columns.as_ptr(),
        own: own.map_or(std::ptr::null(), |own| own.columns.as_ptr()),
        tops: tops.as_ptr(),
        falls: tables.falls.as_ptr(),
        trees: tables.trees.as_ptr(),
        lines: tables.lines.as_ptr(),
        many: n as i32,
        row,
        own_from: own.map_or(0, |own| own.from as i32),
        own_to: own.map_or(0, |own| own.to as i32),
        going: own.map_or(0, |own| own.going),
        gone: own.map_or(0, |own| own.gone[0]),
        gone_too: own.map_or(0, |own| own.gone[1]),
    };
    let clear = laid.clear.as_mut().map_or(std::ptr::null_mut(), |clear| clear.as_mut_ptr());
    // SAFETY: all of what it reads and writes is as long as it takes it to
    // be, and it asks for nothing past the ends of the tables: 32768 64ths
    // are 1024 half units.
    unsafe { sonora_inkwash_hills(&told, corners().as_ptr(), wet.as_ptr(), mist.as_ptr(), n as i32, laid.left.as_mut_ptr(), clear, laid.ink.as_mut_ptr()) }
}

/// What is laid out at places `step` of a 256th apart, along a row that
/// is `part` of the way from one row of it to another, from `at` on.
pub fn between(above: &[i16], below: &[i16], part: i32, at: usize, step: usize, out: &mut [i16]) {
    let n = out.len();
    assert!(n % 8 == 0 && above.len() == below.len() && above.len() % 8 == 0 && (at + step * n) / 256 + 1 < above.len());
    // SAFETY: it reads no further than the last place a point is at, and
    // the next.
    unsafe { sonora_inkwash_fog(above.as_ptr(), below.as_ptr(), part, above.len() as i32, at as i32, step as i32, n as i32, out.as_mut_ptr()) }
}

/// Ink that changes evenly from one eighth point to the next, laid
/// wherever there is less.
pub fn even(each: &[i16], ink: &mut [i16]) {
    assert!(ink.len() % 8 == 0 && each.len() > ink.len() / 8);
    // SAFETY: it reads one more than there are eights of ink.
    unsafe { sonora_inkwash_even(each.as_ptr(), ink.len() as i32, ink.as_mut_ptr()) }
}

/// The paper, how much more of the other paper there can be, the ink
/// where there is little, how much more of it where there is much, and
/// the red.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Inks {
    pub paper: [i16; 3],
    pub other: [i16; 3],
    pub thin: [i16; 3],
    pub thick: [i16; 3],
    pub red: [i16; 3],
}

/// The ink on the paper: `fibers` has how much of the other paper there
/// is at each point and then how much fiber, `dry` how the paper looks
/// with nothing on it, `red` how much red is over it, and `pale` how much
/// it fades.
pub fn lay(stage: &Stage, inks: &Inks, fibers: &[u8], dry: Option<&[u8]>, ink: &[i16], red: Option<&[i16]>, pale: Option<&[i16]>, rgba: &mut [u8]) {
    let held = Held::of(stage);
    let n = ink.len();
    fill(rgba, |rgba| {
        assert!(n % 8 == 0 && rgba.len() == 4 * n && fibers.len() == 2 * n && dry.is_none_or(|dry| dry.len() == 4 * n));
        assert!(red.is_none_or(|red| red.len() == n) && pale.is_none_or(|pale| pale.len() == n));
        let of = |v: Option<&[i16]>| v.map_or(std::ptr::null(), |v| v.as_ptr());
        // SAFETY: all of it is as long as it takes it to be.
        unsafe { sonora_inkwash_lay(shown_table().as_ptr(), &bound(stage, &held), inks, fibers.as_ptr(), dry.map_or(std::ptr::null(), |dry| dry.as_ptr()), ink.as_ptr(), of(red), of(pale), n as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_inkwash_hills(told: *const Told8, corners: *const u32, wet: *const u8, mist: *const i16, n: i32, left: *mut i16, clear: *mut i16, ink: *mut i16);
    fn sonora_inkwash_fog(above: *const i16, below: *const i16, part: i32, across: i32, at: i32, step: i32, n: i32, out: *mut i16);
    fn sonora_inkwash_even(each: *const i16, n: i32, ink: *mut i16);
    fn sonora_inkwash_lay(shown: *const u8, bound: *const Bound, inks: *const Inks, fibers: *const u8, dry: *const u8, ink: *const i16, red: *const i16, pale: *const i16, n: i32, rgba: *mut u8);
}
