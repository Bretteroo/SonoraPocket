// SPDX-License-Identifier: AGPL-3.0-only

//! What marbled has worked out in C (../../lanes/marbled.c).

use super::*;

/// How many lines there are of the waves, and how many numbers there are
/// from one tooth of each comb to where it all comes round.
pub const WAVES: usize = 1024;
pub const COMBS: [usize; 3] = [1024, 512, 512];
pub const SINES: usize = 2048;
/// How many bands of color there are, and how many of them are before the
/// first that is counted; and how many parts each has.
pub const BANDS: usize = 32;
pub const BANDS_BEFORE: i32 = 10;
pub const BAND: usize = 128;

#[repr(C)]
struct SwimAt {
    eased: *const i16,
    cell: *const u8,
    from: [i16; 8],
    more: [i16; 8],
}

/// How a row swims one way (field for field, and said there).
pub struct Swim<'a> {
    pub eased: &'a [i16],
    pub cell: &'a [u8],
    pub from: [i16; 8],
    pub more: [i16; 8],
}

/// Where a row is, and what hangs on that.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct At {
    pub teeth: Even,
    pub place: Even,
    pub cells: Even,
    pub line: i32,
    pub between: i32,
    pub down: i32,
    pub drawn: [i32; 3],
    pub gone: i32,
    pub laid: i32,
    pub paler: i32,
    pub light: [i16; 3],
    pub least: [i16; 3],
    pub more: [i16; 3],
}

#[repr(C)]
struct Told8 {
    waves: *const i16,
    across: *const i16,
    along: *const i16,
    rake: *const i16,
    sines: *const i16,
    bands: *const u32,
    corners: *const u32,
    paper: *const i16,
    pale: *const i16,
    swim: [SwimAt; 2],
    at: At,
}

/// Tables, as many numbers long as is said above.
pub struct Tables {
    pub combs: [Vec<i16>; 3],
    pub sines: Vec<i16>,
}

pub struct Row8<'a> {
    pub waves: &'a [i16],
    pub bands: &'a [u32],
    pub paper: &'a [i16],
    pub pale: Option<&'a [i16]>,
    pub swim: [Swim<'a>; 2],
    pub at: At,
}

pub fn row(stage: &Stage, tables: &Tables, row: &Row8, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(row.waves.len() == 4 * WAVES && row.bands.len() == BANDS * BAND && tables.sines.len() == 2 * SINES);
        assert!(tables.combs.iter().zip(COMBS).all(|(comb, many)| comb.len() == many + 1));
        assert!(row.paper.len() == many && row.pale.is_none_or(|pale| pale.len() == many));
        assert!(row.swim.iter().all(|swim| swim.eased.len() == many && swim.cell.len() == many));
        let swim = |k: usize| SwimAt { eased: row.swim[k].eased.as_ptr(), cell: row.swim[k].cell.as_ptr(), from: row.swim[k].from, more: row.swim[k].more };
        let told = Told8 {
            waves: row.waves.as_ptr(),
            across: tables.combs[0].as_ptr(),
            along: tables.combs[1].as_ptr(),
            rake: tables.combs[2].as_ptr(),
            sines: tables.sines.as_ptr(),
            bands: row.bands.as_ptr(),
            corners: corners().as_ptr(),
            paper: row.paper.as_ptr(),
            pale: row.pale.map_or(std::ptr::null(), |pale| pale.as_ptr()),
            swim: [swim(0), swim(1)],
            at: row.at,
        };
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_marbled(shown_table().as_ptr(), &bound(stage, &held), &told, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_marbled(shown: *const u8, bound: *const Bound, told: *const Told8, n: i32, rgba: *mut u8);
}
