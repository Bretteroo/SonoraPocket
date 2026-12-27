// SPDX-License-Identifier: AGPL-3.0-only

//! What silk has worked out in C (../../lanes/silk.c).

use super::*;

/// How many more places along the folds there have to be than a row goes on
/// to.
pub const SPARE: usize = 3;

/// Along the folds, place after place: how far each of the three waves is
/// pushed aside, in 65536ths of a round, and how steeply it runs, as a part of
/// one.
#[derive(Default)]
pub struct Along {
    pub turned: [Vec<i16>; 3],
    pub steep: [Vec<i16>; 3],
}

/// Across them: how far round each wave is at every eighth point of a row,
/// and how steep it is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Across {
    pub turned: Even,
    pub steep: i16,
}

/// The cloth's colors: in the dark; how much more there is where it is lit;
/// where it is turned away; that of the sheen; and that of the rings.
pub struct Colors {
    pub dark: [i16; 3],
    pub lit: [i16; 3],
    pub edge: [i16; 3],
    pub sheen: [i16; 3],
    pub rings: [i16; 3],
}

/// A row: what there is along the folds from the place before its first point
/// on, and how far past that it is; the weave, across and along, above the row
/// and below it, and how far down between them that is; how much of its light
/// each point keeps, if some don't keep all; and how much there is there of
/// the rings that go out from a cover, if any is.
pub struct Silk<'a> {
    pub along: (&'a Along, usize),
    pub on: i16,
    pub weave: [[&'a [i16]; 2]; 2],
    pub down: i16,
    pub across: [Across; 3],
    pub shade: Option<&'a [i16]>,
    pub rings: Option<&'a [i16]>,
    pub colors: &'a Colors,
}

#[repr(C)]
struct SilkAt {
    turned: [*const i16; 3],
    steep: [*const i16; 3],
    weave: [[*const i16; 2]; 2],
    shade: *const i16,
    rings: *const i16,
    across: [Across; 3],
    colors: [[i16; 3]; 5],
    on: i16,
    down: i16,
}

pub fn row(stage: &Stage, silk: &Silk, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    let nodes = whole(many / 8 + 1);
    let (along, from) = silk.along;
    let [turned, steep] = [&along.turned, &along.steep].map(|all| all.each_ref().map(|all| &all[from..]));
    assert!(turned.iter().chain(&steep).all(|all| all.len() > nodes) && silk.weave.iter().flatten().all(|weave| weave.len() >= nodes));
    assert!([silk.shade, silk.rings].iter().flatten().all(|much| much.len() >= many));
    let Colors { dark, lit, edge, sheen, rings } = *silk.colors;
    let told = SilkAt {
        turned: turned.map(|all| all.as_ptr()),
        steep: steep.map(|all| all.as_ptr()),
        weave: silk.weave.map(|weave| weave.map(|weave| weave.as_ptr())),
        shade: silk.shade.map_or(std::ptr::null(), |shade| shade.as_ptr()),
        rings: silk.rings.map_or(std::ptr::null(), |rings| rings.as_ptr()),
        across: silk.across,
        colors: [dark, lit, edge, sheen, rings],
        on: silk.on,
        down: silk.down,
    };
    let mut room = Vec::<i16>::with_capacity(8 * nodes);
    fill(row.rgba, |rgba| {
        // SAFETY: there are as many places along the folds and in the weave as
        // a row goes on to, room for eight numbers at each, and it writes four
        // bytes for each point.
        unsafe { sonora_silk(shown_table().as_ptr(), &bound(stage, &held), &told, nodes as i32, room.as_mut_ptr(), many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_silk(shown: *const u8, bound: *const Bound, silk: *const SilkAt, nodes: i32, room: *mut i16, n: i32, rgba: *mut u8);
}
