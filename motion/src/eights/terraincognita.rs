// SPDX-License-Identifier: AGPL-3.0-only

//! What the globe of terraincognita has worked out in C
//! (../../lanes/terraincognita.c, which says what each of these is).

use super::*;

/// How many numbers a row has of each fourth point: so many times as many
/// as there are such points.
const SOFT: usize = 9;
/// How many sizes of the map there are, and how many rows of hills and
/// woods, with how many places in each.
pub const SIZES: usize = 6;
pub const ROWS: usize = 192;
pub const ACROSS: usize = 292;
/// How long the other tables are.
pub const COAST: usize = 2048;
pub const LETTERS: usize = 1024;
pub const TURNS: usize = 1024;
pub const GRAIN: usize = 1024;
pub const TILES: usize = 256 * 256;
pub const DRAWN: usize = 2 * 128 * 128;

/// The map, at one size.
#[derive(Default)]
pub struct Sheet {
    pub px: Vec<u8>,
    pub stride: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Strip {
    pub top: i16,
    pub equator: i16,
    pub whole: i16,
    pub part: i16,
    pub north: i16,
    pub south: i16,
}

/// The map laid out for it, and all there is by place.
#[derive(Default)]
pub struct Map {
    pub strips: [Strip; 4],
    pub sheets: [Sheet; SIZES],
    pub tiles: Vec<u8>,
    pub parts: Vec<u8>,
    pub things: Vec<i16>,
}

pub struct Tables {
    pub coast: Vec<[i16; 4]>,
    pub letters: Vec<[i16; 2]>,
    pub sway: Vec<i16>,
    pub waves: Vec<i16>,
    pub rows: Vec<[i16; 4]>,
    pub drawn: Vec<i16>,
    pub grains: Vec<i16>,
    pub grain: Vec<i16>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Inks {
    pub paper: [i16; 3],
    pub sea: [i16; 3],
    pub ink: [i16; 3],
    pub near: [i16; 3],
    pub river: [i16; 3],
    pub tree: [i16; 3],
    pub tropic: [i16; 3],
    pub letter: [i16; 3],
    pub flag: [i16; 3],
    pub serpent: [i16; 3],
    pub tea: [i16; 3],
    pub washes: [[i16; 3]; 6],
}

#[repr(C)]
struct SheetAt {
    px: *const u8,
    stride: i32,
}

#[repr(C)]
struct Told8 {
    turned: f32,
    tip: [f32; 2],
    strips: [Strip; 4],
    sheets: [SheetAt; SIZES],
    corners: *const u32,
    tiles: *const u8,
    parts: *const u8,
    coast: *const i16,
    letters: *const i16,
    sway: *const i16,
    waves: *const i16,
    rows: *const i16,
    things: *const i16,
    drawn: *const i16,
    grains: *const i16,
    grain: *const i16,
    inks: Inks,
}

/// The globe as it stands: how far it is turned (in rounds), and the
/// cosine and sine of how far it is tipped.
pub struct Globe<'a> {
    pub turned: f32,
    pub tip: [f32; 2],
    pub map: &'a Map,
    pub tables: &'a Tables,
    pub inks: Inks,
}

impl Globe<'_> {
    fn told(&self) -> Told8 {
        let (map, tables) = (self.map, self.tables);
        assert!(tables.coast.len() == COAST && tables.letters.len() == LETTERS && tables.sway.len() == TURNS && tables.waves.len() == TURNS);
        assert!(tables.rows.len() == ROWS && tables.drawn.len() == DRAWN && tables.grains.len() == TILES && tables.grain.len() == GRAIN);
        let there = !map.tiles.is_empty();
        if there {
            assert!(map.tiles.len() == TILES && map.parts.len() == TILES && map.things.len() == ROWS * ACROSS);
            for (n, sheet) in map.sheets.iter().enumerate() {
                assert!(sheet.stride > 2048 >> n && sheet.px.len() >= sheet.stride * ((1024 >> n) + 2));
            }
        }
        Told8 {
            turned: self.turned,
            tip: self.tip,
            strips: map.strips,
            sheets: std::array::from_fn(|n| SheetAt { px: map.sheets[n].px.as_ptr(), stride: map.sheets[n].stride as i32 }),
            corners: corners().as_ptr(),
            tiles: if there { map.tiles.as_ptr() } else { std::ptr::null() },
            parts: map.parts.as_ptr(),
            coast: tables.coast.as_ptr().cast(),
            letters: tables.letters.as_ptr().cast(),
            sway: tables.sway.as_ptr(),
            waves: tables.waves.as_ptr(),
            rows: tables.rows.as_ptr().cast(),
            things: map.things.as_ptr(),
            drawn: tables.drawn.as_ptr(),
            grains: tables.grains.as_ptr(),
            grain: tables.grain.as_ptr(),
            inks: self.inks,
        }
    }
}

/// How many fourth points are worked out for a row of so many: some more
/// than it has, since they are done eight at a time.
fn every(many: usize) -> usize {
    whole(many / 4 + 9)
}

/// How the globe lies along a row, from one place on and so far apart, in
/// parts of its size.
pub fn lies(globe: &Globe, from: V2, step: f32, many: usize) -> Vec<i16> {
    let every = every(many);
    let mut lies = vec![0; SOFT * every];
    // SAFETY: it writes `SOFT` numbers for each fourth point, and the
    // tables are as long as it takes them to be.
    unsafe { sonora_globe_lies(&globe.told(), from.x, from.y, step, every as i32, lies.as_mut_ptr()) }
    lies
}

/// Which part of the world a place is in, by degrees east and north.
pub fn part_of(east: f32, north: f32) -> usize {
    // SAFETY: it does nothing but tell numbers apart.
    unsafe { sonora_globe_part(east, north) as usize }
}

#[repr(C)]
struct RowAt {
    above: *const i16,
    below: *const i16,
    every: i32,
    between: i32,
    from: i32,
    edge: i32,
    to: i32,
    at: [f32; 3],
    words: *const i16,
    beasts: *const Beast,
    beasts_many: i32,
}

/// A ship or a serpent, out at sea.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Beast {
    pub at: [f32; 2],
    pub by: [f32; 2],
    pub to: [f32; 4],
    pub down: f32,
    pub lean: [f32; 2],
    pub blown: [f32; 3],
    pub serpent: i32,
    /// Which points of the row it may be in.
    pub from: i32,
    pub until: i32,
}

pub struct Row8<'a> {
    /// How the globe lies in the rows above and below, and how far this
    /// one is between them.
    pub between: [&'a [i16]; 2],
    pub part: f32,
    pub from: V2,
    pub step: f32,
    /// Which eight points are the first it is in, and which the first
    /// that are not near its edge.
    pub first: usize,
    pub edge: usize,
    pub words: Option<&'a [i16]>,
    pub beasts: &'a [Beast],
}

/// The part of a row that the globe is in, from the first eight on.
pub fn row(stage: &Stage, globe: &Globe, row: &Row8, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!(many % 8 == 0 && row.first <= row.edge && row.edge <= many / 8);
        assert!(row.between.iter().all(|lies| lies.len() == SOFT * every(many)) && row.words.is_none_or(|words| words.len() == many));
        let told = RowAt {
            above: row.between[0].as_ptr(),
            below: row.between[1].as_ptr(),
            every: every(many) as i32,
            between: (row.part * 32768.0) as i32,
            from: row.first as i32,
            edge: row.edge as i32,
            to: many as i32 / 8,
            at: [row.from.x, row.from.y, row.step],
            words: row.words.map_or(std::ptr::null(), |words| words.as_ptr()),
            beasts: row.beasts.as_ptr(),
            beasts_many: row.beasts.len() as i32,
        };
        // SAFETY: all of what it reads is as long as it takes it to be, and
        // it writes from the first eight points to the last.
        unsafe { sonora_globe(shown_table().as_ptr(), &bound(stage, &held), &globe.told(), &told, rgba[32 * row.first..].as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_globe_lies(globe: *const Told8, x: f32, y: f32, step: f32, n: i32, lies: *mut i16);
    fn sonora_globe_part(east: f32, north: f32) -> i32;
    fn sonora_globe(shown: *const u8, bound: *const Bound, globe: *const Told8, row: *const RowAt, rgba: *mut u8);
}
