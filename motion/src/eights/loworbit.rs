// SPDX-License-Identifier: AGPL-3.0-only

//! What loworbit has worked out in C (../../lanes/loworbit.c).

use std::ops::Range;
use std::sync::atomic::AtomicU32;

use super::*;
use crate::Shades;

/// How many numbers each of the tables has (../lanes/loworbit.c says what
/// they go by).
pub const UP: usize = 513;
pub const HIGH: usize = 514;
pub const DUSK: usize = 513;
pub const SIDE: usize = 513;
pub const SHINE: usize = 1025;
pub const MOON: usize = 512;
pub const COLORS: usize = 512;

/// How many columns a kept row has past its last, and the most it can have.
const AGAIN: usize = 8;
const MOST: usize = 2048;
/// A black point that hides what is behind it.
const BLACK: u32 = u32::from_le_bytes([0, 0, 0, 255]);

/// Where points of the screen are in what is kept of the ground, eights of
/// them.
#[derive(Default)]
pub struct Places {
    across: Vec<u16>,
    row: Vec<u16>,
    down: Vec<u8>,
}

/// Some eights of points that are all read at one of its sizes.
pub struct Run {
    pub size: usize,
    pub eights: usize,
    from: usize,
    last: usize,
}

impl Places {
    /// Some more points: how far along a row each is, in columns, before the
    /// ground has turned, and how far down, in rows.
    pub fn add(&mut self, size: usize, points: impl Iterator<Item = (f32, f32)>) -> Run {
        let from = self.across.len();
        for (across, down) in points {
            let row = down.floor();
            self.across.push((across * 32.0).round() as i32 as u16);
            self.row.push(row as u16);
            self.down.push(((down - row) * 32.0).round() as u8);
        }
        let new = &self.row[from..];
        assert!(new.len() % 8 == 0);
        Run { size, eights: new.len() / 8, from, last: new.iter().max().map_or(0, |&row| usize::from(row)) }
    }

    /// Go on with the run before, if it is of the same size and ends where
    /// these begin.
    pub fn joined(runs: &mut Vec<Run>, begins: usize, run: Run) {
        match runs[begins..].last_mut() {
            Some(last) if last.size == run.size && last.from + 8 * last.eights == run.from => {
                last.eights += run.eights;
                last.last = last.last.max(run.last);
            }
            _ => runs.push(run),
        }
    }
}

/// The ground as it is lit, at one of its sizes: rows of so many columns,
/// which come round, as the ground does.
pub struct Cells {
    wide: usize,
    rows: usize,
    all: Vec<AtomicU32>,
}

impl Cells {
    pub fn new(wide: usize, rows: usize) -> Cells {
        assert!(wide.is_power_of_two() && (8..=MOST).contains(&wide));
        Cells { wide, rows, all: (0..(wide + AGAIN) * rows).map(|_| AtomicU32::new(BLACK)).collect() }
    }

    /// Fill some points of the screen from it, once the ground has turned by
    /// so many 32nds of a column. (All that is to be lit has to be by then.)
    pub fn read(&self, places: &Places, run: &Run, turned: i32, rgba: &mut [u8]) {
        assert!(run.last + 1 < self.rows && rgba.len() == 32 * run.eights);
        let of = run.from..run.from + 8 * run.eights;
        let (across, row, down) = (&places.across[of.clone()], &places.row[of.clone()], &places.down[of]);
        // SAFETY: the points are in rows that there are, with one more below
        // each, a column comes round to one there is, with one more after it,
        // and it writes four bytes for each of so many eights of points.
        unsafe { sonora_loworbit_read(self.all.as_ptr().cast(), self.wide as i32, turned, across.as_ptr(), row.as_ptr(), down.as_ptr(), run.eights as i32, rgba.as_mut_ptr()) }
    }
}

/// Two rows of a map that comes round, one above the other, how far on it is
/// from the one to the other, in 128ths, and from which column on.
#[derive(Clone, Copy)]
pub struct Strip<'a> {
    rows: Option<[&'a [u8]; 2]>,
    from: i32,
    down: i32,
}

impl<'a> Strip<'a> {
    pub const NONE: Strip<'static> = Strip { rows: None, from: 0, down: 0 };

    /// What some of a map's rows have so far down them (a place halfway down
    /// the first is at nothing), from a column on.
    pub fn of(map: &'a Shades, rows: Range<usize>, down: f32, from: i64) -> Strip<'a> {
        assert!(map.w.is_power_of_two() && rows.len() > 1);
        let down = down.clamp(0.0, (rows.len() - 1) as f32 - 0.001);
        let n = rows.start + down as usize;
        let row = |n: usize| &map.px[n * map.w..][..map.w];
        Strip { rows: Some([row(n), row(n + 1)]), from: from.rem_euclid(map.w as i64) as i32, down: ((down - down.floor()) * 128.0).round() as i32 }
    }

    fn at(&self) -> StripAt {
        match self.rows {
            Some([above, below]) => StripAt { above: above.as_ptr(), below: below.as_ptr(), wide: above.len() as i32, from: self.from, down: self.down },
            None => StripAt { above: std::ptr::null(), below: std::ptr::null(), wide: 8, from: 0, down: 0 },
        }
    }
}

/// What a map has at each of its columns, `past` 256ths of one on, so far (0 to
/// 1) on to the next smaller size of it: 128 for each step of a byte.
pub fn soft(two: [Strip; 2], past: i32, soft: f32, out: &mut [i16]) {
    assert!(out.len() % 8 == 0 && out.len() <= MOST);
    let soft = vec![(soft * 256.0) as u8; out.len() / 8 + 1];
    let two = two.map(|strip| strip.at());
    // SAFETY: a strip's columns come round, there is as much of `soft` as
    // there are eights and one more, and it fills so many eights.
    unsafe { sonora_loworbit_soft(&two, past, soft.as_ptr(), (out.len() / 8) as i32, out.as_mut_ptr()) }
}

/// How the ground is lit, wherever it is.
pub struct Globe {
    pub up: Vec<[i16; 16]>,
    pub high: Vec<[i16; 8]>,
    pub dusk: Vec<i16>,
    pub side: Vec<[i16; 2]>,
    pub shine: Vec<i16>,
    pub moon: Vec<i16>,
    /// Its colors by day and by night, for each shade the north may have.
    pub colors: Vec<Vec<[i16; 4]>>,
    pub air: [i16; 8],
    pub late: [i16; 8],
    pub twilight: [i16; 8],
    pub lamp: [i16; 4],
    pub whiter: [i16; 4],
    pub plain: bool,
}

/// What is there, along one row of what is kept, from a column on that is a
/// whole number of eights.
pub struct Line<'a> {
    pub ground: [Strip<'a>; 2],
    pub lights: [Strip<'a>; 2],
    pub cloud: [Strip<'a>; 2],
    pub glow: [Strip<'a>; 2],
    /// The part of the map that has the cloud, how far down it the row is, and
    /// how far on from the ground the cloud has gone, in 256ths of a column.
    pub clouds: Option<(&'a Shades, Range<usize>)>,
    pub clouds_down: f32,
    pub past: i32,
    /// How far round each eighth column is: its cosine and its sine.
    pub cosines: &'a [i16],
    pub sines: &'a [i16],
    pub soft: &'a [u8],
    pub shade: usize,
    pub storm: Option<&'a [i16]>,
    pub up: [i16; 2],
    pub high: [i16; 3],
    pub side: [i16; 3],
    pub shine: [i16; 3],
    pub moon: [i16; 3],
    pub across: [i16; 2],
    pub down: [i16; 2],
    pub from: i64,
    pub eights: usize,
}

/// Light a stretch of a row of what is kept: `more` is by how much more all
/// that is bounded is there, and `setting` how near the sun is to going down
/// behind the edge somewhere.
pub fn light(stage: &Stage, globe: &Globe, [more, setting]: [f32; 2], line: &Line, cells: &Cells, row: usize) {
    let held = Held::of(stage);
    assert!([globe.up.len(), globe.high.len(), globe.dusk.len(), globe.side.len(), globe.shine.len(), globe.moon.len()] == [UP, HIGH, DUSK, SIDE, SHINE, MOON]);
    let colors = &globe.colors[line.shade];
    let (n, steps) = (8 * line.eights, whole(line.eights + 1));
    assert!(colors.len() == 2 * COLORS && line.from % 8 == 0 && n <= cells.wide && row < cells.rows);
    assert!(line.cosines.len() >= steps && line.sines.len() >= steps && line.soft.len() > line.eights && line.storm.is_none_or(|storm| storm.len() >= n));
    let frame = OrbitAt {
        shown: shown_table().as_ptr().cast(),
        bound: bound(stage, &held),
        up: globe.up.as_ptr(),
        high: globe.high.as_ptr(),
        dusk: globe.dusk.as_ptr(),
        side: globe.side.as_ptr(),
        shine: globe.shine.as_ptr(),
        moon: globe.moon.as_ptr(),
        air: globe.air,
        late: globe.late.map(|v| (f32::from(v) * setting) as i16),
        twilight: globe.twilight,
        lamp: globe.lamp,
        whiter: globe.whiter,
        more: (more * 32768.0) as i16,
        plain: globe.plain as i16,
    };
    let (clouds, wide, high) = line.clouds.as_ref().map_or((std::ptr::null(), 8, 2), |(map, rows)| {
        assert!(map.w.is_power_of_two() && rows.len() > 1);
        (map.px[rows.start * map.w..rows.end * map.w].as_ptr(), map.w, rows.len())
    });
    let line = LineAt {
        ground: line.ground.map(|strip| strip.at()),
        lights: line.lights.map(|strip| strip.at()),
        cloud: line.cloud.map(|strip| strip.at()),
        glow: line.glow.map(|strip| strip.at()),
        clouds,
        clouds_wide: wide as i32,
        clouds_high: high as i32,
        clouds_down: (line.clouds_down * 256.0).round() as i32,
        clouds_from: line.from.rem_euclid(wide as i64) as i32 * 256 + line.past,
        past: line.past,
        cosines: line.cosines.as_ptr(),
        sines: line.sines.as_ptr(),
        soft: line.soft.as_ptr(),
        colors: colors.as_ptr(),
        storm: line.storm.map_or(std::ptr::null(), <[i16]>::as_ptr),
        up: line.up,
        high: line.high,
        side: line.side,
        shine: line.shine,
        moon: line.moon,
        across: line.across,
        down: line.down,
        eights: line.eights as i32,
        first: line.from.div_euclid(8).rem_euclid(cells.wide as i64) as i32,
        wide: cells.wide as i32,
    };
    let row = &cells.all[row * (cells.wide + AGAIN)..][..cells.wide + AGAIN];
    // SAFETY: all of what it reads is as long as it takes it to be, and it
    // writes no more than the row has room for, which is for writing to while
    // others have it as well. Two never have the same row to light at once.
    unsafe { sonora_loworbit_lit(&frame, &line, row.as_ptr().cast_mut().cast()) }
}

#[repr(C)]
struct StripAt {
    above: *const u8,
    below: *const u8,
    wide: i32,
    from: i32,
    down: i32,
}

#[repr(C)]
struct OrbitAt {
    shown: *const u8,
    bound: Bound,
    up: *const [i16; 16],
    high: *const [i16; 8],
    dusk: *const i16,
    side: *const [i16; 2],
    shine: *const i16,
    moon: *const i16,
    air: [i16; 8],
    late: [i16; 8],
    twilight: [i16; 8],
    lamp: [i16; 4],
    whiter: [i16; 4],
    more: i16,
    plain: i16,
}

#[repr(C)]
struct LineAt {
    ground: [StripAt; 2],
    lights: [StripAt; 2],
    cloud: [StripAt; 2],
    glow: [StripAt; 2],
    clouds: *const u8,
    clouds_wide: i32,
    clouds_high: i32,
    clouds_down: i32,
    clouds_from: i32,
    past: i32,
    cosines: *const i16,
    sines: *const i16,
    soft: *const u8,
    colors: *const [i16; 4],
    storm: *const i16,
    up: [i16; 2],
    high: [i16; 3],
    side: [i16; 3],
    shine: [i16; 3],
    moon: [i16; 3],
    across: [i16; 2],
    down: [i16; 2],
    eights: i32,
    first: i32,
    wide: i32,
}

unsafe extern "C" {
    fn sonora_loworbit_read(cells: *const u32, wide: i32, turned: i32, across: *const u16, row: *const u16, down: *const u8, eights: i32, rgba: *mut u8);
    fn sonora_loworbit_soft(two: *const [StripAt; 2], past: i32, soft: *const u8, eights: i32, out: *mut i16);
    fn sonora_loworbit_lit(frame: *const OrbitAt, line: *const LineAt, cells: *mut u32);
}
