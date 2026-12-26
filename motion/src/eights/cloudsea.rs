// SPDX-License-Identifier: AGPL-3.0-only

//! What cloudsea has worked out in C (../../lanes/cloudsea.c).

use std::marker::PhantomData;
use std::ops::Range;

use super::*;
use crate::drift::{Drift, Lies, Places, ROUND, Spot, fill, pairs, part15, sides, sixteens};
use crate::glsl::{Quick, max, smoothstep};

/// How many floors of cloud there are, and how many peaks between them.
pub const FLOORS: usize = 7;
pub const PEAKS: usize = 4;

/// The highest that heaps come.
pub const HIGHEST: f32 = 0.9692;

/// What a floor has at a place of its grid: how high its heaps are there, and how
/// much light that gives it.
pub type Place = [i16; 2];

#[repr(C)]
struct Heaps {
    at: [Places; 6],
    bent: [[i16; 2]; 4],
}

impl Heaps {
    /// For a grid whose first place is there, and whose others are so far apart.
    fn new(from: [f64; 2], [across, down]: [f64; 2]) -> Heaps {
        let one = |from, across, down| -> Places {
            let [places] = Places::sizes(from, across, down);
            places
        };
        let bend = |on: f64| one(from.map(|v| 1.3 * v + on), [1.3 * across, 0.0], [0.0, 1.3 * down]);
        let turned = |[x, y]: [f64; 2]| [1.62 * x - 1.18 * y, 1.18 * x + 1.62 * y];
        let (mut size, mut apart) = (from, [[across, 0.0], [0.0, down]]);
        let mut by = [1.0, 0.0];
        let mut bent = [[0; 2]; 4];
        let sizes: [Places; 4] = std::array::from_fn(|k| {
            let here = one(size, apart[0], apart[1]);
            bent[k] = by.map(|v: f64| (v * 0.22 * 512.0).round() as i16);
            (size, apart, by) = (turned(size).map(|v| v + 7.3), apart.map(turned), turned(by));
            here
        });
        let [a, b, c, d] = sizes;
        Heaps { at: [bend(3.0), bend(9.0), a, b, c, d], bent }
    }
}

/// A floor's heaps at these columns of so many rows of its grid, from one row on.
/// Its first column and its level are `from` there in noise, and its places are so
/// far `apart`.
pub fn heaps(from: [f64; 2], apart: [f64; 2], columns: Range<i64>, row: i64, out: &mut [Place]) {
    let [wide, high] = sides(&columns, out);
    let of = [from, [from[0] - 0.1, from[1] - 0.13]].map(|from| Heaps::new(from, apart));
    // SAFETY: it writes two numbers for each place.
    unsafe { sonora_cloudsea_heaps(pairs().as_ptr().cast(), of.as_ptr(), columns.start, row, wide, high, out.as_mut_ptr().cast()) }
}

/// By how deep in a floor something is, in 128ths of how large its heaps are, what
/// that is lit by, and how much it has of the color deep in it.
const DEPTHS: usize = 320;
fn levels() -> &'static [[i16; 2]] {
    static LEVELS: OnceLock<Vec<[i16; 2]>> = OnceLock::new();
    LEVELS.get_or_init(|| {
        (0..=DEPTHS).map(|n| {
            let deep = (n as f32 + if n > 0 { 0.5 } else { 0.0 }) / 128.0;
            [part15(0.5 * (0.36 + 0.22 * (-2.2 * deep).exp())), part15(0.3 * smoothstep(0.5, 1.7, deep))]
        }).collect()
    })
}

/// A number that goes up and down as a sine does, from one place to the next.
#[derive(Clone, Copy)]
pub struct Wave {
    pub from: f32,
    pub far: f32,
    pub at: f32,
    pub on: f32,
}

impl Wave {
    pub fn new(from: f64, far: f64, at: f64, on: f64) -> Wave {
        Wave { from: from as f32, far: far as f32, at: (at % std::f64::consts::TAU) as f32, on: on as f32 }
    }

    fn of(&self, n: f32) -> f32 {
        self.from + self.far * (self.at + self.on * n).fsin()
    }

    /// The least and the most it ever is.
    fn ends(&self) -> [f32; 2] {
        [self.from - self.far.abs(), self.from + self.far.abs()]
    }
}

/// The crest of a floor at a column of its grid: the first row that has any of the
/// floor where the column heaves by so much, for each of so many ways it can, from
/// the least on. (What the sway takes it down by counts against that.)
pub type Crest = [i16; HEAVES];
const HEAVES: usize = 16;
const LEAST: f32 = -0.1;
const HEAVE: f32 = 0.7 / 15.0;

/// The crests of these columns of a grid, in all the rows a floor has of it: the
/// first is so far `below` its level, and every one after that so much further, for
/// how large its heaps are.
pub fn crests(cells: &Drift<Place>, rows: Range<i64>, below: [f64; 2], columns: Range<i64>, out: &mut [Crest]) {
    out.fill([i16::MAX; HEAVES]);
    // How many of them there are still to be found, of those that heave the least.
    let mut left = vec![HEAVES; out.len()];
    let by = (0.95 / 32768.0 / HEAVE, 1.0 / HEAVE);
    for (n, row) in rows.enumerate() {
        // How much a column has to heave there, where there are no heaps.
        let bare = ((0.12 - below[0] - below[1] * n as f64) as f32 - LEAST) * by.1;
        for ((out, left), place) in out.iter_mut().zip(&mut left).zip(cells.row(columns.start, row, (columns.end - columns.start) as usize)) {
            // (Those that heave by more than it takes there.)
            let from = max(bare - by.0 * f32::from(place[0]) + 1.0, 0.0) as usize;
            if from < *left {
                out[from..*left].fill(n as i16);
                *left = from;
            }
        }
        if left.iter().all(|&left| left == 0) {
            break;
        }
    }
}

/// How a floor lies under the screen. All is counted in columns and rows of its
/// grid, from the first of `columns` and `rows` there are of it on: where the
/// screen's first column is, which goes with the screen's rows, how far down
/// each of its columns is swayed, and where its first row is, with how much further
/// on each is after that. Then how much each column heaves, how far below the
/// floor's level that first row is, with how much further each is after that, and
/// how much further each row of the grid is, all for how large its heaps are. It is
/// looked for in the rows of the screen before `until`.
pub struct Over {
    pub columns: Range<i64>,
    pub rows: Range<i64>,
    pub across: Wave,
    pub sway: Wave,
    pub down: [f64; 2],
    pub up: Wave,
    pub below: [f64; 2],
    pub deeper: f32,
    pub until: usize,
}

/// The look of a floor: within how much of how large its heaps are its edge goes
/// over, its color by how light it is, in 256ths, that deep in it, and that of the
/// haze about the sun, with how much there is of it at the most.
#[derive(Clone)]
pub struct Look {
    pub soft: f32,
    pub colors: Vec<[i16; 4]>,
    pub deep: V3,
    pub haze: V3,
    pub glow: f32,
}

/// A floor for a frame.
pub struct Floor {
    cells: Arc<Drift<Place>>,
    looks: Arc<[Look; FLOORS]>,
    ups: Vec<i16>,
    begins: Vec<i16>,
    sways: Vec<i32>,
    across: Vec<i32>,
    numbers: Numbers,
    many: usize,
}

/// What the C is told of it in numbers.
#[repr(C)]
#[derive(Clone, Copy)]
struct Numbers {
    first: i32,
    wide: i32,
    round: i32,
    at: i32,
    on: i32,
    below: i32,
    below_on: i32,
    apart: i32,
    top: i32,
    until: i32,
    soft: i16,
    by: i16,
    part: i16,
    glow: i16,
    deep: [i16; 4],
    haze: [i16; 4],
}

/// A row reads a grid from so many places between one column and the next, near
/// enough, for each of which there is how far down each column is swayed.
const QUARTERS: usize = 4;

impl Floor {
    /// `many` is how many of its columns a row has, whole eights, and `which` floor
    /// it is, counted from the farthest.
    pub fn new(cells: &Arc<Drift<Place>>, crests: &Drift<Crest>, over: &Over, looks: &Arc<[Look; FLOORS]>, which: usize, many: usize) -> Floor {
        let fixed = |v: f64, one: f64| (v * one + 0.5) as i32;
        let apart = many + 8;
        let mut sways = Vec::with_capacity(QUARTERS * apart);
        for quarter in 0..QUARTERS {
            let before = (quarter as f32 + 0.5) / QUARTERS as f32;
            sways.extend((0..apart).map(|n| (over.sway.of(n as f32 - before) * 65536.0) as i32));
        }
        let ups: Vec<i16> = (0..apart).map(|n| (over.up.of(n as f32) * 8192.0) as i16).collect();
        let ([left, right], [least, most]) = (over.across.ends(), over.sway.ends());
        let (columns, rows) = ((over.columns.end - over.columns.start) as f32, (over.rows.end - over.rows.start) as f32);
        assert!(left > 0.0 && right + many as f32 + 5.0 < columns, "columns that were asked for");
        let across: Vec<i32> = (0..over.until).map(|n| (over.across.of(n as f32).clamp(left, right) * 65536.0) as i32).collect();

        // From which row on there can be any of it at so many columns: not before
        // it reaches down to the crest of one of those it can lie over there. How
        // far to one side it does goes with the rows, so it is asked for a few of
        // these at a time. (Nor before all columns are in the grid, above whose
        // first row there is nothing.)
        const FEW: usize = 16;
        let crests = crests.row(over.columns.start, 0, (over.columns.end - over.columns.start) as usize);
        let [at, on] = over.down.map(|v| v as f32);
        let aside = over.across.far.abs() * over.across.on.abs() * FEW as f32;
        let above = 0.01 - (at + least) / on;
        let first = if above > 0.0 { above as usize + 1 } else { 0 };
        let begins: Vec<i16> = (0..many / 8).map(|g| {
            // (With one more to either side, since a row reads between two.)
            let of = (8 * g).max(1) - 1..8 * g + 10;
            let (mut heaves, mut lowest) = (LEAST, least);
            for (up, sway) in ups[of.clone()].iter().zip(&sways[of]) {
                let (up, sway) = (f32::from(*up) / 8192.0, *sway as f32 / 65536.0);
                (heaves, lowest) = (max(heaves, up - sway * over.deeper), max(lowest, sway));
            }
            let heaves = (((heaves - LEAST) / HEAVE) as usize + 1).min(HEAVES - 1);
            let mut n = first;
            while n < over.until {
                let from = across[n] as f32 / 65536.0;
                let [from, to] = [from - aside, from + aside].map(|v| v.clamp(left, right) as usize);
                let crest = crests[from + 8 * g..to + 8 * g + 11].iter().map(|crest| crest[heaves]).min().unwrap_or(i16::MAX);
                let row = (f32::from(crest) - 1.3 - lowest - at) / on;
                if row < (n + FEW) as f32 {
                    return max(row, n as f32) as i16;
                }
                n += FEW;
            }
            i16::MAX
        }).collect();
        let top = begins.iter().copied().min().unwrap_or(i16::MAX);
        let last = over.until as f32 - 1.0;
        assert!(f32::from(top) > last || (at + on * f32::from(top) + least >= 0.0 && at + on * last + most + 3.0 < rows), "rows that were asked for");

        let look = &looks[which];
        let [first, wide, round] = cells.ring(&over.columns, &over.rows).map(|n| n as i32);
        let soft = (look.soft * 8192.0) as i16;
        let by = 32767.0 / f32::from(soft);
        let part = by - f32::from(by as i16);
        assert!(look.colors.len() == 257 && many % 8 == 0 && over.down[1] > 0.0);
        let numbers = Numbers {
            first,
            wide,
            round,
            at: fixed(over.down[0], 65536.0),
            on: fixed(over.down[1], 65536.0),
            below: fixed(over.below[0] - 0.12, 16_777_216.0),
            below_on: fixed(over.below[1], 16_777_216.0),
            apart: apart as i32,
            top: top.into(),
            until: over.until as i32,
            soft,
            by: by as i16,
            part: (part * 32767.0) as i16,
            glow: part15(look.glow),
            deep: four(look.deep),
            haze: four(look.haze),
        };
        Floor { cells: cells.clone(), looks: looks.clone(), ups, begins, sways, across, numbers, many }
    }

    fn laid(&self, which: usize) -> Laid<'_> {
        Laid {
            cells: self.cells.all().as_ptr().cast(),
            ups: self.ups.as_ptr(),
            begins: self.begins.as_ptr(),
            colors: self.looks[which].colors.as_ptr().cast(),
            sways: self.sways.as_ptr(),
            across: self.across.as_ptr(),
            numbers: self.numbers,
            of: PhantomData,
        }
    }
}

/// A color in 16384ths, with a fourth number that is not used.
pub fn four(c: V3) -> [i16; 4] {
    [c.x, c.y, c.z, 0.0].map(|v| (v * 16384.0) as i16)
}

#[repr(C)]
struct Laid<'a> {
    cells: *const i16,
    ups: *const i16,
    begins: *const i16,
    colors: *const i16,
    sways: *const i32,
    across: *const i32,
    numbers: Numbers,
    of: PhantomData<&'a Floor>,
}

/// How much bare rock there is on one face of a peak: at the points of the screen
/// from one to another, whole eights, and at as many rows as there are of it, from
/// some way above the top on.
pub struct Face {
    pub points: Range<usize>,
    pub above: usize,
    pub all: Vec<u8>,
}

impl Face {
    /// The two rows about one that is so many points below the top.
    fn rows(&self, below: f32) -> [*const u8; 2] {
        let wide = self.points.len();
        let last = self.all.len().checked_div(wide).map_or(0, |lines| lines - 2);
        let row = (max(below + self.above as f32, 0.0) as usize).min(last);
        let rows = &self.all[row * wide..(row + 2) * wide];
        [rows.as_ptr(), rows[wide..].as_ptr()]
    }
}

/// The skyline of a peak: how far below its top that is at each point, the least of
/// these at every eight points or sixteen, from which of those to which there are
/// any that come down as far as the peak is ever seen, and, for each row, how far
/// the first point is from the line between its two faces.
pub struct Skyline {
    rises: Vec<i16>,
    tops: Vec<i16>,
    runs: Range<usize>,
    top: i16,
    from: Vec<f32>,
}

impl Skyline {
    /// Of how far below the top it is at each point, in Sonora's units.
    pub fn new(rises: impl Iterator<Item = f32>, from: impl Iterator<Item = f32>, run: usize, seen: f32) -> Skyline {
        let rises: Vec<i16> = rises.map(|v| (v.clamp(-20.0, 255.0) * 128.0) as i16).collect();
        assert!(rises.len() % run == 0);
        let tops: Vec<i16> = rises.chunks_exact(run).map(|run| run.iter().copied().min().unwrap_or(0)).collect();
        let there = |top: &i16| f32::from(*top) < 128.0 * (seen + 1.0);
        let runs = tops.iter().position(there).map_or(0..0, |first| first..tops.len() - tops.iter().rev().position(there).unwrap_or(0));
        Skyline { top: tops.iter().copied().min().unwrap_or(i16::MAX), runs, rises, tops, from: from.collect() }
    }
}

/// A peak in a row, so far `below` its top, with the colors of its snow away from
/// the light, of what it has more toward it, and of what either has more on rock.
/// It is seen no further down than `seen`.
pub struct Peak<'a> {
    pub line: &'a Skyline,
    pub faces: &'a [Face; 2],
    pub below: f32,
    pub seen: f32,
    pub colors: &'a [[i16; 4]; 4],
}

#[repr(C)]
struct Stands {
    rises: *const i16,
    tops: *const i16,
    rock: [[*const u8; 2]; 2],
    from_rock: [i32; 2],
    to_rock: [i32; 2],
    from_run: i32,
    to_run: i32,
    from: f32,
    at: i16,
    lower: i16,
    colors: [[i16; 4]; 4],
}

/// The sky in a row: its color, and that by the sun; the color of the high cloud and
/// of the sun's middle, and the most there is of the cloud; the sun's numbers at
/// every eighth point, from some way before the first on; and what everything goes
/// over to at the right, so much of it at each column.
pub struct Sky<'a> {
    pub plain: V3,
    pub warm: V3,
    pub white: V3,
    pub most: f32,
    pub sun: &'a [[i16; 4]],
    pub past: f32,
    pub right: &'a [i16],
    pub from_right: usize,
    pub aside: V3,
}

#[repr(C)]
struct Above<'a> {
    high: Spot<'a>,
    sun: *const [i16; 4],
    right: *const i16,
    step: f32,
    from_right: i32,
    past: i16,
    most: i16,
    plain: [i16; 4],
    warmer: [i16; 4],
    white: [i16; 4],
    aside: [i16; 4],
}

/// The row so many down of the screen, of floors and peaks from the nearest on.
/// `high` is the high cloud there, or any row of it where there is none. A column is
/// so many points `wide`.
pub fn row(stage: &Stage, floors: &[Floor; FLOORS], peaks: &[Peak; PEAKS], sky: &Sky, (high, line): (&Lies<u8>, usize), n: usize, wide: usize, held: &Held, row: &mut Row) {
    let many = sixteens(row.rgba.len() / 4);
    let runs = many / (8 * wide);
    assert!(sky.sun.len() >= many / 8 + 7 && sky.right.len() > 8 * runs && high.reaches(many, wide));
    // (All but the two farthest have columns twice as wide.)
    assert!(floors.iter().enumerate().all(|(f, floor)| floor.many == if f < FLOORS - 2 { runs.div_ceil(2) * 8 } else { runs * 8 }));
    assert!(peaks.iter().all(|peak| peak.line.rises.len() == many && peak.line.tops.len() == runs));
    let laid: [Laid; FLOORS] = std::array::from_fn(|f| floors[f].laid(FLOORS - 1 - f));
    let stands: [Stands; PEAKS] = std::array::from_fn(|k| {
        let Peak { line, faces, below, seen, colors } = &peaks[k];
        let rows = max(below / row.step, -8.0) + 8.0;
        let at = (below.clamp(-100.0, 250.0) * 128.0) as i16;
        let there = below < seen && at > line.top - 128;
        Stands {
            rises: line.rises.as_ptr(),
            tops: line.tops.as_ptr(),
            rock: [faces[0].rows(rows - 8.0), faces[1].rows(rows - 8.0)],
            from_rock: [0, 1].map(|n| faces[n].points.start as i32),
            to_rock: [0, 1].map(|n| faces[n].points.end as i32),
            from_run: line.runs.start as i32,
            to_run: if there { line.runs.end as i32 } else { 0 },
            from: line.from[n],
            at,
            lower: ((rows - rows as i32 as f32) * 128.0) as i16,
            colors: **colors,
        }
    });
    let above = Above {
        high: high.row(line),
        sun: sky.sun.as_ptr(),
        right: sky.right.as_ptr(),
        step: row.step,
        from_right: sky.from_right as i32,
        past: (sky.past * 32767.0) as i16,
        most: (sky.most * ROUND * 32767.0) as i16,
        plain: four(sky.plain),
        warmer: four(sky.warm - sky.plain),
        white: four(sky.white),
        aside: four(sky.aside),
    };
    let bound = bound(stage, held);
    let mut room = Vec::<i16>::with_capacity(13 * many + 300);
    // SAFETY: a floor has all the columns and rows it is asked for in this row
    // (Floor::new sees to it), a peak and the sky as many numbers as there are
    // points, of a peak's faces only those points are read that there are, there
    // is room for what it works out, and it writes four bytes for each point.
    fill(row.rgba, |rgba| unsafe { sonora_cloudsea(shown_table().as_ptr(), &bound, laid.as_ptr(), stands.as_ptr(), &above, levels().as_ptr().cast(), n as i32, (wide == 2) as i32, many as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) });
}

unsafe extern "C" {
    fn sonora_cloudsea_heaps(pairs: *const i16, of: *const Heaps, column: i64, row: i64, wide: i32, high: i32, out: *mut i16);
    fn sonora_cloudsea(shown: *const u8, bound: *const Bound, floors: *const Laid, peaks: *const Stands, sky: *const Above, levels: *const i16, row: i32, twice: i32, n: i32, room: *mut i16, rgba: *mut u8);
}
