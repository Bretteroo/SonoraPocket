// SPDX-License-Identifier: AGPL-3.0-only

//! What pool has worked out in C (../../lanes/pool.c).

use super::*;
use crate::glsl::V3;

/// How many numbers there are of a corner of a block.
pub const CORNER: usize = 8;
/// How large a block is, in points across and rows down.
pub const BLOCK: (usize, usize) = (8, 4);
/// How many places there are of what an edge gives.
pub const NEAR: usize = 1024;

/// A train of ripples: how quickly it goes by across and down, where it
/// is, and how much it tilts the water, across and down.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ripple {
    pub across: f32,
    pub down: f32,
    pub at: f32,
    pub tilt: [f32; 2],
}

#[repr(C)]
pub struct Water {
    pub pan: [f32; 2],
    pub t: f32,
    pub upper: [f32; 3],
    pub lower: [f32; 3],
}

/// A line of corners: what there is at each, and where each is in the
/// nets, across and down, and how far off the red and the blue are.
pub struct Line {
    pub all: Vec<i16>,
    net: [Vec<f32>; 4],
}

impl Line {
    /// So many of them (whole eights) from one on, `on` apart.
    pub fn new(ripples: &[Ripple], water: &Water, from: V2, on: f32, many: usize) -> Line {
        assert!(many % 8 == 0);
        let mut line = Line { all: vec![0; many * CORNER], net: std::array::from_fn(|_| vec![0.0; many]) };
        let [qx, qy, sx, sy] = &mut line.net;
        // SAFETY: it writes so many numbers to each, and eight times that
        // to the first.
        unsafe { sonora_pool_corners(corners().as_ptr(), ripples.as_ptr(), ripples.len() as i32, water, from.x, from.y, on, many as i32, line.all.as_mut_ptr(), qx.as_mut_ptr(), qy.as_mut_ptr(), sx.as_mut_ptr(), sy.as_mut_ptr()) }
        line
    }

    /// How far across and down the nets it goes: the least and the most.
    pub fn within(&self) -> [[f32; 2]; 2] {
        [0, 1].map(|n| self.net[n].iter().fold([f32::MAX, f32::MIN], |[a, b], &v| [a.min(v), b.max(v)]))
    }
}

/// The cells of a net: their middles and how large each is, row by row,
/// from the one at `first` on.
pub struct Net {
    pub first: [i32; 2],
    pub wide: usize,
    pub cells: [Vec<f32>; 3],
    pub aside: [f32; 2],
}

#[repr(C)]
struct Told9 {
    x: *const f32,
    y: *const f32,
    round: *const f32,
    left: i32,
    top: i32,
    wide: i32,
    high: i32,
    aside: [f32; 2],
}

/// Where a line of corners is in the nets.
#[repr(C)]
struct Place {
    x: *const f32,
    y: *const f32,
    sx: *const f32,
    sy: *const f32,
}

/// The cells of a net that matter in each block of each band of them.
pub struct Cells {
    blocks: usize,
    many: Vec<u8>,
    cells: Vec<[i16; 8]>,
    begin: Vec<i32>,
}

impl Cells {
    /// Those of a net between lines of corners, with where the red and the
    /// blue lie if `fringe` asks for it.
    pub fn new(net: &Net, lines: &[Line], blocks: usize, fringe: bool) -> Cells {
        let high = net.cells[0].len() / net.wide;
        let bands = lines.len() - 1;
        assert!(net.wide >= 3 && high >= 3 && net.wide <= 40 && blocks < 248 && net.cells.iter().all(|c| c.len() == net.wide * high));
        assert!(lines.len() > 1 && lines.iter().all(|line| line.net.iter().all(|v| v.len() >= whole(blocks + 1))));
        let told = Told9 { x: net.cells[0].as_ptr(), y: net.cells[1].as_ptr(), round: net.cells[2].as_ptr(), left: net.first[0], top: net.first[1], wide: net.wide as i32, high: high as i32, aside: net.aside };
        let places: Vec<Place> = lines.iter().map(|line| {
            let [x, y, sx, sy] = [0, 1, 2, 3].map(|n| line.net[n].as_ptr());
            Place { x, y, sx, sy }
        }).collect();
        let (mut many, mut begin) = (vec![0; bands * blocks], vec![0; bands]);
        let mut cells = Vec::with_capacity(bands * blocks * 16);
        let wide = whole(blocks + 1) + 8;
        let mut room = vec![0; 4 * net.wide * high * wide];
        // SAFETY: it reads one more corner of each line than there are
        // blocks, keeps to the cells there are, and writes no more than
        // sixteen to a block: four rows of four.
        unsafe {
            let all = sonora_pool_cells(&told, places.as_ptr(), lines.len() as i32, blocks as i32, fringe as i32, room.as_mut_ptr(), wide as i32, many.as_mut_ptr(), cells.as_mut_ptr(), begin.as_mut_ptr());
            cells.set_len(all as usize);
        }
        Cells { blocks, many, cells, begin }
    }
}

/// What an edge gives by how far off it is, and the colors.
#[derive(Clone)]
pub struct Look {
    pub near: Vec<[i16; 2]>,
    pub near_too: Vec<i16>,
    pub ink: [i16; 3],
    pub deep: [i16; 3],
    pub rim: [i16; 3],
}

#[repr(C)]
struct Pool {
    near: *const [i16; 2],
    near_too: *const i16,
    ink: [i16; 3],
    deep: [i16; 3],
    rim: [i16; 3],
}

pub fn part(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 32768.0).clamp(0.0, 32767.0) as i16)
}

/// A row between two lines of corners, so much of the way from one to the
/// other.
pub fn row(stage: &Stage, look: &Look, lines: [&Line; 2], part: f32, nets: [&Cells; 2], band: usize, rings: Option<&[i16]>, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let blocks = rgba.len() / 32;
        assert!(lines.iter().all(|line| line.all.len() >= (blocks + 1) * CORNER) && nets.iter().all(|net| net.blocks == blocks && band < net.begin.len()));
        assert!(look.near.len() == NEAR && look.near_too.len() == NEAR && rings.is_none_or(|rings| rings.len() == blocks * 8));
        let told = Pool { near: look.near.as_ptr(), near_too: look.near_too.as_ptr(), ink: look.ink, deep: look.deep, rim: look.rim };
        let [(many, cells), (many_too, cells_too)] = nets.map(|net| (net.many[band * blocks..].as_ptr(), net.cells[net.begin[band] as usize..].as_ptr()));
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_pool(shown_table().as_ptr(), &bound(stage, &held), &told, lines[0].all.as_ptr(), lines[1].all.as_ptr(), (part * 32768.0) as i32, many, cells, many_too, cells_too, rings.map_or(std::ptr::null(), |rings| rings.as_ptr()), blocks as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_pool_corners(corners: *const u32, ripples: *const Ripple, many: i32, water: *const Water, x: f32, y: f32, on: f32, n: i32, out: *mut i16, qx: *mut f32, qy: *mut f32, sx: *mut f32, sy: *mut f32);
    fn sonora_pool_cells(net: *const Told9, places: *const Place, lines: i32, blocks: i32, fringe: i32, room: *mut i16, wide: i32, many: *mut u8, cells: *mut [i16; 8], begin: *mut i32) -> i32;
    fn sonora_pool(shown: *const u8, bound: *const Bound, pool: *const Pool, above: *const i16, below: *const i16, part: i32, many: *const u8, cells: *const [i16; 8], many_too: *const u8, cells_too: *const [i16; 8], rings: *const i16, blocks: i32, rgba: *mut u8);
}
