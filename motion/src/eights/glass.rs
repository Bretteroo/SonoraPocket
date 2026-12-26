// SPDX-License-Identifier: AGPL-3.0-only

//! What glass has worked out in C (../../lanes/glass.c).

use super::*;

/// How many points and rows a tile has, and how many panes it can.
pub const TILE: usize = 8;
/// How many steps there are to a pane's finished colors, and to the other
/// tables.
pub const DONE: usize = 512;
pub const STEPS: usize = 2048;

/// A pane as it is now. Places are in 16384ths of a cell, and come round
/// after four.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pane {
    /// Where its middle is, and where its cell begins.
    pub at: [i16; 2],
    pub cell: [i16; 2],
    /// How bright it is, as the steps of its finished colors go.
    pub bright: i16,
    /// How light, its color, and what of the band of sunlight it lets
    /// through in each color.
    pub light: i16,
    pub color: [i16; 3],
    pub tint: [i16; 3],
    /// How near it is to having no color at all.
    pub dim: i16,
    pub unused: i16,
}

/// The panes that can be the nearest or the second nearest to a point of a
/// tile, those that can be the nearest first: how many of either there
/// are, and (a bit for each) which are left out for some of its points.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Tile {
    pane: [u8; TILE],
    near: u8,
    many: u8,
    part: u8,
    unused: u8,
}

/// The panes, the tiles, so many to a row, and the finished colors.
pub struct Panes {
    panes: Vec<Pane>,
    tiles: Vec<Tile>,
    wide: usize,
    done: Arc<Vec<u32>>,
}

impl Panes {
    /// `within` is how far across and how far down its cell the middle of
    /// each pane is, in 8192ths, `cells` to a row; `places`, how far across
    /// and down those cells every eighth point of every eighth row is, in
    /// 16384ths of one, `nodes` to a row; and `wide` and `high` how many
    /// tiles that makes.
    pub fn new(panes: Vec<Pane>, mut within: [Vec<i16>; 2], cells: usize, places: &[Vec<i32>; 2], nodes: usize, [wide, high]: [usize; 2], done: Arc<Vec<u32>>) -> Panes {
        let rows = panes.len() / cells;
        assert!(done.len() == DONE * panes.len() && panes.iter().all(|pane| pane.bright >= 0));
        assert!(panes.len() == cells * rows && panes.len() <= 256 && within.iter().all(|of| of.len() == panes.len()));
        // Every point has a cell to each side of its own.
        for (places, many) in places.iter().zip([cells, rows]) {
            assert!(nodes > wide && places.len() >= nodes * (high + 1));
            let known = places.chunks_exact(nodes).flat_map(|row| &row[..=wide]);
            let (least, most) = known.fold((i32::MAX, 0), |(least, most), &at| (least.min(at), most.max(at)));
            assert!(least >= 1 << 14 && (most >> 14) as usize + 1 < many);
        }
        // (Four cells are read at a time, and four rows of them.)
        within.iter_mut().for_each(|of| of.resize(cells * (rows + 1) + 4, 0));
        let sites = Sites { across: within[0].as_ptr(), down: within[1].as_ptr(), wide: cells as i32 };
        let mut tiles = vec![Tile::default(); wide * high];
        // SAFETY: the cells about each place are there, as was just seen,
        // and it writes that many tiles, naming only panes of those cells.
        unsafe { sonora_glass_tiles(&sites, places[0].as_ptr(), places[1].as_ptr(), nodes as i32, wide as i32, high as i32, tiles.as_mut_ptr()) }
        Panes { panes, tiles, wide, done }
    }
}

#[repr(C)]
struct Sites {
    across: *const i16,
    down: *const i16,
    wide: i32,
}

/// What every row reads.
pub struct Window<'a> {
    pub panes: &'a Panes,
    /// By two distances times themselves added up, one over the root of
    /// twice that; and by how much farther the second nearest pane is than
    /// the nearest: how much that leaves of its steps, and how much of the
    /// glass there is, with that as bright as its thickness lets it be.
    pub over: &'a [i16],
    pub lead: &'a [i16],
    pub leads: &'a [[i16; 2]],
    /// How much the bound leaves of a color, by how light it is, and how
    /// many times over the colors are halved.
    pub held: &'a [i16],
    pub halved: i32,
    pub behind: [i16; 3],
    pub behind_light: i16,
}

#[repr(C)]
struct WindowAt {
    done: *const u32,
    panes: *const Pane,
    over: *const i16,
    lead: *const i16,
    leads: *const [i16; 2],
    held: *const i16,
    halved: i32,
    behind: [i16; 3],
    behind_light: i16,
}

#[repr(C)]
struct Nodes {
    above: [*const i16; 4],
    below: [*const i16; 4],
    down: i32,
}

/// The row so many down of the screen. `known` is what is known at every
/// eighth point of every eighth row, `wide` of each to a row: how far
/// across the window and how far down it a point is, and the sunlight, as
/// the steps of finished colors go, and as it is; `shaft` is how much of
/// the band of sunlight is on each point of the row.
pub fn row(window: &Window, known: &[Vec<i16>; 4], wide: usize, down: usize, shaft: &[i16], row: &mut Row) {
    let many = whole(row.rgba.len() / 4);
    let of = window.panes;
    let tiles = &of.tiles[down / TILE * of.wide..][..many / 8];
    let line = |n: usize| [0, 1, 2, 3].map(|k| known[k][n * wide..][..whole(many / 8 + 1)].as_ptr());
    let nodes = Nodes { above: line(down / TILE), below: line(down / TILE + 1), down: (down % TILE * (32768 / TILE)) as i32 };
    assert!([window.over.len(), window.lead.len(), window.leads.len()] == [STEPS; 3] && window.held.len() == 2 * STEPS);
    assert!(shaft.len() >= many && (0..=4).contains(&window.halved));
    let window = WindowAt {
        done: of.done.as_ptr(),
        panes: of.panes.as_ptr(),
        over: window.over.as_ptr(),
        lead: window.lead.as_ptr(),
        leads: window.leads.as_ptr(),
        held: window.held.as_ptr(),
        halved: window.halved,
        behind: window.behind,
        behind_light: window.behind_light,
    };
    let mut room = Vec::<i16>::with_capacity(4 * (many / 8 + 8));
    fill(row.rgba, |rgba| {
        // SAFETY: the tiles name only panes that there are, all else is as
        // long as it takes it to be, and it writes four bytes for each
        // point.
        unsafe { sonora_glass(shown_table().as_ptr().cast(), &window, tiles.as_ptr(), &nodes, shaft.as_ptr(), many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_glass_tiles(sites: *const Sites, across: *const i32, down: *const i32, nodes: i32, wide: i32, high: i32, tiles: *mut Tile);
    fn sonora_glass(shown: *const u8, window: *const WindowAt, tiles: *const Tile, nodes: *const Nodes, shaft: *const i16, n: i32, room: *mut i16, rgba: *mut u8);
}
