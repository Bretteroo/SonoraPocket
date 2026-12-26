// SPDX-License-Identifier: AGPL-3.0-only

//! What murmuration has worked out in C (../../lanes/murmuration.c), and the
//! tables that reads.

use std::ops::Range;

use super::lie::{Lie, pick};
use super::*;
use crate::day::{Day, DayTold};
use crate::glsl::*;
use crate::kept::Once;

/// How many steps there are to one of Sonora's units, for the birds and for
/// how the water stirs what is seen in it.
const STEPS: f32 = 1024.0 / 0.9;

// --- where things are --------------------------------------------------------

/// The places the sky is worked out at: eight pixels apart across, with one
/// before the first of them, and two rows apart down, wherever those are just
/// now.
#[derive(Clone, Copy, PartialEq)]
pub struct Grid {
    pub x: f32,
    pub y: f32,
    pub on: V2,
    pub wide: usize,
    pub high: usize,
}

impl Grid {
    /// From one height down to another, `slid` being how far across the sky
    /// has gone.
    pub fn new(lie: &Lie, slid: f32, from: f32, to: f32) -> Grid {
        let on = v2(8.0, 2.0) * lie.step;
        Grid { x: lie.x + slid - on.x, y: from, on, wide: whole(lie.many / 8 + 3), high: ((to - from) / on.y).ceil() as usize + 2 }
    }

    pub fn columns(self) -> impl Iterator<Item = f32> {
        (0..self.wide).map(move |i| self.x + i as f32 * self.on.x)
    }

    pub fn height(&self, n: usize) -> f32 {
        self.y + n as f32 * self.on.y
    }

    /// The row above a height, and how much of the way it is to the next.
    fn above(&self, y: f32) -> (usize, i32) {
        let at = ((y - self.y) / self.on.y).clamp(0.0, (self.high - 2) as f32 + 0.999);
        (at as usize, ((at - (at as usize) as f32) * 32768.0) as i32)
    }
}

/// Three numbers and one more, which is nothing, as the C reads them.
fn four(c: V3) -> [i16; 4] {
    let [x, y, z] = part14(c);
    [x, y, z, 0]
}

/// A part of one, which may be all of it.
pub fn part15(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

// --- the sky -----------------------------------------------------------------

/// The sky at a height: its color, how far it is from there to the light
/// about the sun, and the colors of the two layers of cloud, of the higher of
/// which there is so much.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Heaven {
    base: [i16; 4],
    warm: [i16; 4],
    low: [i16; 4],
    high: [i16; 4],
    much: i16,
}

impl Heaven {
    pub fn new(base: V3, warm: V3, low: V3, high: V3, much: f32) -> Heaven {
        Heaven { base: four(base), warm: four(warm), low: four(low), high: four(high), much: part15(much) }
    }
}

/// The sky at its places, kept from frame to frame: of each row the time it
/// is from, how much there is of the light about the sun, the light, and how
/// much cloud there is.
pub struct Sky {
    pub grid: Grid,
    times: Vec<Option<f32>>,
    glow: Vec<i16>,
    light: Vec<i16>,
    clouds: Vec<i16>,
}

impl Sky {
    pub fn new(grid: Grid) -> Sky {
        let places = grid.wide * grid.high;
        Sky { grid, times: vec![None; grid.high], glow: vec![0; places], light: vec![0; 3 * places], clouds: vec![0; places] }
    }

    /// Have the rows be as they are at a time, each of them once in so many
    /// seconds: how much of the light about the sun is at a place, where a
    /// row begins in its field of clouds and how far on each place is, and
    /// what the sky is at its height.
    pub fn go(&mut self, time: f32, lasts: f32, glow: impl Fn(V2) -> f32, clouds: impl Fn(V2) -> (V2, f32), heaven: impl Fn(f32) -> Heaven) {
        // (Those beside each other are a quarter of that time apart at the
        // most, as with `Turns`.)
        const ORDER: [f32; 8] = [0.0, 0.25, 0.5, 0.75, 0.75, 0.5, 0.25, 0.0];
        let grid = self.grid;
        for n in 0..grid.high {
            let turn = |time: f32| (time / lasts + ORDER[n % 8]).floor();
            if self.times[n].is_some_and(|was| (time - was).abs() <= lasts && turn(time) == turn(was)) {
                continue;
            }
            let y = grid.height(n);
            let places = n * grid.wide..(n + 1) * grid.wide;
            let (glows, cloud) = (&mut self.glow[places.clone()], &mut self.clouds[places.clone()]);
            if self.times[n].is_none() {
                for (glows, x) in glows.iter_mut().zip(grid.columns()) {
                    *glows = part15(glow(v2(x, y)));
                }
            }
            self.times[n] = Some(time);
            let (from, on) = clouds(v2(grid.x, y));
            super::fbm(from, v2(on, 0.0), 5, cloud);
            let out = &mut self.light[3 * places.start..3 * places.end];
            // SAFETY: there are whole eights of each, and three rows of light.
            unsafe { sonora_murmuration_sky(&heaven(y), glows.as_ptr(), cloud.as_ptr(), grid.wide as i32, out.as_mut_ptr()) }
        }
    }
}

/// The smoke the birds are where they are thickest, at the places of the sky.
pub struct Smoke {
    grid: Grid,
    all: Vec<i16>,
}

/// How far from the middle of a company there is any.
const SMOKE: f32 = 58.0;

impl Smoke {
    pub fn new(grid: Grid) -> Smoke {
        Smoke { grid, all: vec![0; grid.wide * grid.high] }
    }

    /// That of a company, so much of it in the middle.
    pub fn add(&mut self, middle: V2, much: f32) {
        let grid = &self.grid;
        let place = |at: f32, from: f32, on: f32, most: usize| (((at - from) / on).ceil().max(0.0) as usize).min(most);
        let (left, right) = (place(middle.x - SMOKE, grid.x, grid.on.x, grid.wide) & !7, whole(place(middle.x + SMOKE, grid.x, grid.on.x, grid.wide)));
        let (top, end) = (place(middle.y - SMOKE, grid.y, grid.on.y, grid.high), place(middle.y + SMOKE, grid.y, grid.on.y, grid.high));
        if left >= right || top >= end {
            return;
        }
        // By how far off it is, for every quarter of a unit.
        static OF: OnceLock<[f32; 1024]> = OnceLock::new();
        let of = OF.get_or_init(|| std::array::from_fn(|n| (-((n as f32 * 0.25).powi(2)) / 620.0).exp() * 32767.0));
        let of = |d: f32| of[((d.abs() * 4.0 + 0.5) as usize).min(1023)];
        let across: Vec<i16> = (left..right).map(|i| (of(grid.x + i as f32 * grid.on.x - middle.x) * much) as i16).collect();
        let down: Vec<i16> = (top..end).map(|n| of(grid.height(n) - middle.y) as i16).collect();
        let to = &mut self.all[top * grid.wide + left..end * grid.wide];
        // SAFETY: it adds as many as there are across to each of these rows.
        unsafe { sonora_murmuration_smoke(across.as_ptr(), across.len() as i32, down.as_ptr(), down.len() as i32, grid.wide as i32, to.as_mut_ptr()) }
    }

    /// How much there is at a place.
    fn at(&self, at: V2) -> i16 {
        let grid = &self.grid;
        let (row, down) = grid.above(at.y);
        let x = ((at.x - grid.x) / grid.on.x).clamp(0.0, (grid.wide - 2) as f32 + 0.999);
        let (i, across) = (x as usize, x - (x as usize) as f32);
        let on = |n: usize| mix(f32::from(self.all[n * grid.wide + i]), f32::from(self.all[n * grid.wide + i + 1]), across);
        mix(on(row), on(row + 1), down as f32 / 32768.0).min(0.3 * 32768.0) as i16
    }
}

/// The sky with the smoke in it: at each place its light, and as it is shown
/// with the haze over it; and what it takes to lay birds over that.
pub struct Places {
    grid: Grid,
    fours: Vec<i16>,
    shown: Vec<i16>,
    laid: Vec<i16>,
}

#[repr(C)]
struct Over {
    smoke: *const i16,
    haze: *const i16,
    row: i16,
    ink: [i16; 4],
    pale: [i16; 4],
}

impl Places {
    /// `haze` is how much of that there is at each place across, and how much
    /// of it at a height.
    pub fn new(day: &Day, sky: &Sky, smoke: &Smoke, flock: &Flock, haze: Option<(&[i16], &dyn Fn(f32) -> f32)>, (ink, pale): (V3, V3)) -> Places {
        let grid = sky.grid;
        let places = grid.wide * grid.high;
        assert!(smoke.grid == grid && haze.is_none_or(|(across, _)| across.len() >= grid.wide));
        let day = day.told();
        // (More is read after the last row than there is.)
        let mut out = Places { grid, fours: vec![0; 4 * places], shown: vec![0; 3 * places + 16], laid: vec![0; 8 * places] };
        let birds = &flock.heights;
        for n in 0..grid.high {
            let (from, wide, y) = (n * grid.wide, grid.wide, grid.height(n));
            let row = haze.map_or(0, |(_, down)| part15(down(y)));
            let over = Over { smoke: smoke.all[from..].as_ptr(), haze: haze.filter(|_| row > 0).map_or(std::ptr::null(), |(across, _)| across.as_ptr()), row, ink: four(ink), pale: four(pale) };
            let laid = if (birds.start - grid.on.y..birds.end + grid.on.y).contains(&y) { out.laid[8 * from..].as_mut_ptr() } else { std::ptr::null_mut() };
            // SAFETY: all have as many places as it is told, whole eights, and
            // as many rows of them.
            unsafe { sonora_murmuration_places(&day, &over, sky.light[3 * from..].as_ptr(), sky.clouds[from..].as_ptr(), wide as i32, out.fours[4 * from..].as_mut_ptr(), out.shown[3 * from..].as_mut_ptr(), laid) }
        }
        out
    }

    /// The light of a row at every eighth pixel, given how far down it is.
    fn line(&self, level: f32, places: usize) -> Vec<i16> {
        let (above, part) = self.grid.above(level);
        let row = |n: usize| self.fours[4 * (n * self.grid.wide + 1)..4 * (n + 1) * self.grid.wide].as_ptr();
        let mut line = vec![0; 4 * places.next_multiple_of(2)];
        assert!(places < self.grid.wide);
        // SAFETY: both rows have as many places, after the first of all.
        unsafe { sonora_murmuration_between(row(above), row(above + 1), part, places.next_multiple_of(2) as i32, line.as_mut_ptr()) }
        line
    }

    /// The same of a row of the water, of which every eighth pixel shows what
    /// is so many steps higher than the row is.
    fn mirrored(&self, seen: &Seen, stir: &[i16], places: usize) -> Vec<i16> {
        let grid = &self.grid;
        let first = (seen.left - grid.x) / grid.on.x;
        let from = (first.max(0.0) as usize).min(grid.wide - places - 1);
        let told = Mirror {
            places: self.fours.as_ptr(),
            wide: grid.wide as i32,
            high: grid.high as i32,
            first: from as i32,
            part: ((first - from as f32).clamp(0.0, 0.999) * 32768.0) as i32,
            row: ((seen.level - grid.y) / grid.on.y * 65536.0) as i32,
            by: (65536.0 / STEPS / grid.on.y).round() as i32,
        };
        // (With more after it, which the water reads.)
        let mut line = vec![0; 4 * (whole(places) + 8)];
        assert!(stir.len() >= places);
        // SAFETY: it keeps within the rows there are, and there is one place
        // more in each than it is asked for.
        unsafe { sonora_murmuration_mirror(&told, stir.as_ptr(), places as i32, line.as_mut_ptr()) }
        line
    }
}

#[repr(C)]
struct Mirror {
    places: *const i16,
    wide: i32,
    high: i32,
    first: i32,
    part: i32,
    row: i32,
    by: i32,
}

// --- the birds ---------------------------------------------------------------

/// Eight birds of a company, as they always are (`struct eight`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Eight {
    at: [[u32; 8]; 3],
    on: [[u32; 8]; 3],
    x: [i16; 8],
    y: [i16; 8],
    wide: [i16; 8],
    cos: [i16; 8],
    sin: [i16; 8],
}

/// A bird as it always is: where it is in its company, in places of that; how
/// it hangs about there across and down, and how it beats its wings, each an
/// angle and how much more it is every second; how large it is; and how it is
/// turned of itself.
pub struct Bird {
    pub at: V2,
    pub hangs: [V2; 2],
    pub beats: V2,
    pub wide: f32,
    pub way: V2,
}

/// All of them, by their companies.
#[derive(Default)]
pub struct Birds {
    eights: Vec<Eight>,
    /// The first eight of each company, and how many birds it has.
    companies: Vec<(usize, usize)>,
    many: usize,
}

impl Birds {
    pub fn add(&mut self, company: &[Bird]) {
        self.companies.push((self.eights.len(), company.len()));
        self.many += company.len();
        let once_round = |a: f32| (f64::from(a) * (4_294_967_296.0 / std::f64::consts::TAU)) as i64 as u32;
        for birds in company.chunks(8) {
            let mut eight = Eight::default();
            for (i, bird) in birds.iter().enumerate() {
                for (n, turns) in [bird.hangs[0], bird.hangs[1], bird.beats].into_iter().enumerate() {
                    (eight.at[n][i], eight.on[n][i]) = (once_round(turns.x), once_round(0.5 * turns.y));
                }
                (eight.x[i], eight.y[i]) = ((bird.at.x * 4096.0) as i16, (bird.at.y * 4096.0) as i16);
                eight.wide[i] = (bird.wide * STEPS) as i16;
                (eight.cos[i], eight.sin[i]) = (part15(bird.way.x), part15(bird.way.y));
            }
            self.eights.push(eight);
        }
    }
}

#[repr(C)]
struct Company {
    x: i32,
    y: i32,
    cos: i16,
    sin: i16,
    wave: i16,
    none: i16,
    first: i32,
    many: i32,
}

#[repr(C)]
struct Flying {
    time: i32,
    part: i32,
    cos: i16,
    sin: i16,
    across: [i16; 2],
    down: [i16; 2],
}

/// (`struct mask`)
#[repr(C)]
struct Mask {
    much: *mut u8,
    flags: *mut u8,
    wide: i32,
    eights: i32,
    many: i32,
    sky: i32,
    water: i32,
    left: i32,
    step: i32,
    over: i32,
    top: i32,
    down: i32,
    over_down: i32,
    over_water: i32,
    levels: *const i32,
    lefts: *const i32,
    stir: *const i16,
    places: i32,
}

/// How they all fly just now: the time, which way they are going, and the
/// wave of dark that goes through them: how much more its angle is each unit
/// across and down.
pub struct Flight {
    pub time: f32,
    pub way: V2,
    pub wave: V2,
}

/// What a row shows: how far down it is, where its first pixel is, and, in
/// the water, how many steps higher every eighth pixel is.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub level: f32,
    pub left: f32,
    pub stir: Option<&'a [i16]>,
}

/// What each row shows: first those of the sky, evenly one below the other,
/// and then those of the water.
pub struct Rows {
    sky: usize,
    seen: Vec<V2>,
    places: usize,
    stir: Vec<i16>,
}

impl Rows {
    /// `sky` is what the first of the sky's rows shows and how far on each
    /// next one is, and `water` what one of the water's does, and where the
    /// angle by which it is stirred is at the left of the screen, and how much
    /// more it is each unit: `by` so much.
    pub fn new(lie: &Lie, (sky, first, on): (usize, V2, V2), water: impl Iterator<Item = (V2, (f32, f32))>, by: f32) -> Rows {
        let places = whole(lie.many / 8 + 1);
        let mut rows = Rows { sky, seen: (0..sky).map(|n| first + on * n as f32).collect(), places, stir: Vec::new() };
        for (seen, (from, on)) in water {
            let turns = |a: f32| f64::from(a) * (65536.0 / std::f64::consts::TAU);
            let at = Even::new(turns(from + on * lie.x), turns(on * 8.0 * lie.step));
            rows.seen.push(seen);
            rows.stir.resize(rows.stir.len() + places, 0);
            let to = rows.stir.len() - places;
            // SAFETY: there are whole eights of them.
            unsafe { sonora_murmuration_stir(&at, (by * STEPS) as i16, places as i32, rows.stir[to..].as_mut_ptr()) }
        }
        rows
    }

    pub fn row(&self, n: usize) -> Seen<'_> {
        Seen { level: self.seen[n].y, left: self.seen[n].x, stir: n.checked_sub(self.sky).map(|n| &self.stir[n * self.places..][..self.places]) }
    }
}

/// All the birds where they are now: how much of one there is at each pixel of
/// each row, in those eights of them that are marked.
pub struct Flock {
    long: usize,
    eights: usize,
    // (The C fills it in where it marks it, so it never says what is there.)
    much: Vec<u8>,
    flags: Vec<u8>,
    /// Between how far down there are any.
    heights: Range<f32>,
}

fn angle(a: f32) -> i16 {
    (f64::from(a) * (65536.0 / std::f64::consts::TAU)).round() as i64 as i16
}

/// So many to one of something.
fn over(one: i32) -> i32 {
    (4_294_967_296.0 / f64::from(one)) as i32
}

impl Flock {
    /// `companies` has where the middle of each is, how its places are turned
    /// and how far apart they are, and where in the wave it is.
    pub fn new(birds: &Birds, flight: &Flight, companies: &[(V2, V2, f32)], lie: &Lie, rows: &Rows) -> Flock {
        let place = |v: f32| (v * STEPS * 256.0) as i32;
        let quarter = |v: f32| (v * STEPS / 16384.0 * 32768.0) as i16;
        let told: Vec<Company> = companies.iter().zip(&birds.companies).map(|((at, turned, wave), (first, many))| Company {
            x: place(at.x), y: place(at.y),
            cos: quarter(turned.x), sin: quarter(turned.y),
            wave: angle(*wave), none: 0,
            first: *first as i32, many: *many as i32,
        }).collect();
        let time = f64::from(flight.time) * 2.0;
        // (Whole ones, and what there is over.)
        let turning = |a: f32| {
            let on = a * (4.0 / STEPS * 65536.0) / TAU;
            [on.floor() as i16, ((on - on.floor()) * 32767.0) as i16]
        };
        let flying = Flying {
            time: time.floor() as i64 as i32, part: ((time - time.floor()) * 65536.0) as i32,
            cos: part15(flight.way.x), sin: part15(flight.way.y),
            across: turning(flight.wave.x), down: turning(flight.wave.y),
        };
        // (With eight more on both sides of each row.)
        let (long, eights) = (lie.many + 16, lie.many / 8);
        let high = rows.seen.len();
        let mut out = Flock { long, eights, much: Vec::with_capacity(high * long), flags: vec![0; high * eights], heights: 0.0..0.0 };
        let apart = |a: usize, b: usize| if b < high { place((rows.seen[b].y - rows.seen[a].y).abs()) } else { i32::MAX };
        let (levels, lefts): (Vec<i32>, Vec<i32>) = rows.seen[rows.sky..].iter().map(|seen| (place(seen.y), place(seen.x))).unzip();
        let down = if rows.sky > 1 { apart(0, 1) } else { i32::MAX };
        let mask = Mask {
            // SAFETY: there is room for the rows, and for the eight before.
            much: unsafe { out.much.as_mut_ptr().add(8) },
            flags: out.flags.as_mut_ptr(),
            wide: long as i32, eights: eights as i32, many: lie.many as i32, sky: rows.sky as i32, water: levels.len() as i32,
            left: place(rows.seen[0].x), step: place(lie.step), over: over(place(lie.step)),
            top: place(rows.seen[0].y), down, over_down: over(down), over_water: over(apart(rows.sky, rows.sky + 1)),
            levels: levels.as_ptr(), lefts: lefts.as_ptr(), stir: rows.stir.as_ptr(), places: rows.places as i32,
        };
        let mut heights = [0; 2];
        // SAFETY: it paints within the rows and eight pixels to each side of
        // them, and there is a level and a row of stir for each of the water's.
        unsafe { sonora_murmuration_fly(&flying, told.as_ptr(), told.len() as i32, birds.eights.as_ptr(), &mask, heights.as_mut_ptr()) }
        let [first, last] = heights.map(|y| y as f32 / (STEPS * 256.0));
        out.heights = first - REACH..last + REACH;
        out
    }
}

/// How far from its middle a bird goes at the most.
const REACH: f32 = 6.2;

// --- the land ----------------------------------------------------------------

/// How high the land stands at each pixel, wherever the row begins: to an
/// eighth of a pixel.
pub struct Skyline {
    from: f32,
    step: f32,
    wide: usize,
    many: usize,
    all: Vec<i16>,
    /// How high it is at the most in the eight pixels from each one on.
    tops: Vec<i16>,
}

const EIGHTH: usize = 8;

impl Skyline {
    /// For rows that begin no more than four units before the first pixel,
    /// and not much further after it.
    pub fn new(lie: &Lie, high: impl Fn(f32) -> f32) -> Skyline {
        let from = lie.x - 4.0;
        let wide = whole(lie.many + (40.0 / lie.step) as usize);
        let all: Vec<i16> = (0..EIGHTH * wide).map(|n| (high(from + ((n % wide) as f32 + (n / wide) as f32 / EIGHTH as f32) * lie.step) * 256.0) as i16).collect();
        let top = |i: usize| all.chunks(wide).flat_map(|row| &row[i..(i + 8).min(wide)]).max().copied().unwrap_or(0);
        let tops = (0..wide).map(top).collect();
        Skyline { from, step: lie.step, wide, many: lie.many, all, tops }
    }

    /// How high it stands at each pixel of a row, and at the most in the eight
    /// from each on.
    fn row(&self, left: f32) -> (&[i16], &[i16]) {
        let at = ((left - self.from) / self.step * EIGHTH as f32 + 0.5).max(0.0) as usize;
        let on = (at / EIGHTH).min(self.wide - self.many);
        (&self.all[at % EIGHTH * self.wide + on..][..self.many], &self.tops[on..][..self.many])
    }
}

// --- the reeds ---------------------------------------------------------------

/// A reed as the C reads it (`struct reed`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Reed {
    at: i32,
    over: i32,
    more: i32,
    lean: i16,
    leans: i16,
    tall: i16,
    head: i16,
    left: i16,
    right: i16,
}

impl Reed {
    /// Where it stands from the first pixel; where it is with the wind having
    /// it halfway over and all the way, from there; how much more the wind has
    /// it over for each unit across, at both; how tall it is; whether it has
    /// a head; and how far its own place goes to either side.
    pub fn new(at: f32, sways: [V2; 2], tall: f32, head: bool, (left, right): (f32, f32)) -> Reed {
        let [half, all] = sways;
        let place = |v: f32| (v * 4096.0) as i32;
        Reed {
            at: place(at),
            over: place(4.0 * half.x - all.x),
            more: place(2.0 * all.x - 4.0 * half.x),
            lean: part15(2.0 * half.y - all.y),
            leans: part15(2.0 * (all.y - half.y)),
            tall: (tall * 128.0) as i16,
            head: head as i16,
            left: (left * 1024.0) as i16,
            right: (right * 1024.0) as i16,
        }
    }
}

#[repr(C)]
struct ReedsTold {
    all: *const Reed,
    many: i32,
    step: i32,
    over: i32,
    heads: *const i16,
    stems: *const u8,
    up: i32,
    bent: i16,
    wide: i16,
    mark: i16,
}

/// A row of reeds: how wide they are to each side, all of them, and how a stem
/// lies in eight pixels, if those are enough for one.
pub struct Reeds {
    wide: f32,
    all: Vec<Reed>,
    stems: Option<Arc<Vec<u8>>>,
}

/// How far apart pixels are, and how many of them there are to so much, for
/// the C.
fn steps(step: f32) -> (i32, i32) {
    let step = (step * 4096.0).round() as i32;
    (step, (4_294_967_296.0 / f64::from(step)) as i32)
}

impl Reeds {
    pub fn new(lie: &Lie, wide: f32, all: Vec<Reed>) -> Reeds {
        static STEMS: [Once<(f32, f32), Vec<u8>>; 2] = [const { Once::new() }; 2];
        // (Leaning, one takes no more than this.)
        let stems = (2.0 * 1.32 * (wide + 0.7) < 7.0 * lie.step).then(|| {
            STEMS[usize::from(wide > 0.9)].get((lie.step, wide), || {
                let mut stems = vec![0; 16 * 64 * 8];
                // SAFETY: it writes as many.
                unsafe { sonora_murmuration_stems(steps(lie.step).0, (wide * 1024.0) as i32, stems.as_mut_ptr()) }
                stems
            })
        });
        Reeds { wide, all, stems }
    }
}

/// How wide their heads are, by how far down from above their tips.
fn heads() -> &'static [i16; 180] {
    static HEADS: OnceLock<[i16; 180]> = OnceLock::new();
    HEADS.get_or_init(|| std::array::from_fn(|n| {
        let down = (n as f32 * 16.0 + 8.0 - 600.0) / 128.0;
        (2.3 * (std::f32::consts::PI * clamp((4.0 + down) / 21.0, 0.0, 1.0)).sin() * 1024.0) as i16
    }))
}

// --- the rows ----------------------------------------------------------------

/// A row while it is being painted: what is in each eight of its pixels, and
/// how much of each there is at each of them.
pub struct Strip<'a> {
    lie: &'a Lie,
    seen: Seen<'a>,
    flags: [u8; EIGHTS],
    birds: *const u8,
    much: Vec<u8>,
}

/// How many eights of points a row may have.
const EIGHTS: usize = 256;

/// What is painted for a row, and which bit says that it is there; and that of
/// the birds, and of the sun.
const LAND: usize = 0;
const JETTY: usize = 1;
const REEDS: usize = 2;
const PAINTED: usize = 4;
const MARKS: [u8; PAINTED] = [2, 8, 16, 32];
const BIRDS: u8 = 1;
const SUN: u8 = 4;

/// The sun, in a row that comes into it.
#[repr(C)]
struct SunTold {
    x: i32,
    on: i32,
    y: i32,
    disk: [i16; 4],
    low: [i16; 4],
    high: [i16; 4],
    much: i16,
    smoke: *const i16,
}

/// Standing water, in a row of it.
pub struct Water {
    /// Where the row begins in the noise the wind goes by, and how far on
    /// each pixel is.
    pub wind: (V2, f32),
    /// How much there is of the color it has near the land, and how wide the
    /// sun's path is.
    pub near: f32,
    pub path: f32,
}

#[repr(C)]
struct WaterTold {
    field: *const i16,
    at: Even,
    pale: [i16; 4],
    deep: [i16; 4],
    bright: [i16; 4],
    kept: i16,
    path: *const i16,
    x: Even,
    from: i32,
    to: i32,
}

/// How much there is of the sun's path, by how far out, squared.
fn path() -> &'static [i16; 512] {
    static PATH: OnceLock<[i16; 512]> = OnceLock::new();
    PATH.get_or_init(|| std::array::from_fn(|n| if n < 511 { part15(0.6 * (-(n as f32 + 0.5) / 64.0).exp()) } else { 0 }))
}

/// The colors of what is painted over the sky and the water.
#[repr(C)]
struct ColorsTold {
    over: [[i16; 4]; 5],
}

/// All colors but the sky's: birds, land, jetty, and both rows of reeds; the
/// haze; the sun; and the water's: one it takes on where the wind is, and one
/// it has near the land.
pub struct Colors {
    over: ColorsTold,
    haze: [i16; 4],
    sun: [i16; 4],
    pale: [i16; 4],
    deep: V3,
}

impl Colors {
    pub fn new(over: [V3; 5], haze: V3, sun: V3, [pale, deep]: [V3; 2]) -> Colors {
        Colors { over: ColorsTold { over: over.map(four) }, haze: four(haze), sun: four(sun), pale: four(pale), deep }
    }
}

#[repr(C)]
struct HazeTold {
    across: *const i16,
    row: i16,
    pale: [i16; 4],
}

#[repr(C)]
struct Soft {
    shown: [*const i16; 2],
    laid: *const i16,
    part: i32,
    wide: i32,
    birds: *const u8,
}

#[repr(C)]
struct Painted {
    line: *const i16,
    stir: *const i16,
    water: *const i16,
    wide: i32,
    birds: *const u8,
    much: [*const u8; PAINTED],
    sun: *const SunTold,
    colors: *const ColorsTold,
}

impl<'a> Strip<'a> {
    /// A row with the birds in it, by which one it is.
    pub fn new(lie: &'a Lie, seen: Seen<'a>, flock: &'a Flock, n: usize) -> Strip<'a> {
        assert!(lie.many <= 8 * EIGHTS && seen.stir.is_none_or(|stir| stir.len() > lie.many / 8) && flock.eights == lie.many / 8);
        let mut flags = [0; EIGHTS];
        flags[..flock.eights].copy_from_slice(&flock.flags[n * flock.eights..][..flock.eights]);
        // SAFETY: there is room for as many rows as there are flags for.
        let birds = unsafe { flock.much.as_ptr().add(n * flock.long + 8) };
        Strip { lie, seen, flags, birds, much: Vec::new() }
    }

    /// The row of something painted, with eight pixels more on both sides.
    fn row(&mut self, of: usize) -> &mut [u8] {
        let long = self.lie.many + 16;
        if self.much.is_empty() {
            self.much = vec![0; PAINTED * long];
        }
        &mut self.much[of * long + 8..(of + 1) * long]
    }

    fn stir(&self) -> *const i16 {
        self.seen.stir.map_or(std::ptr::null(), |stir| stir.as_ptr())
    }

    /// The land, given how far up from where it ends the row is.
    pub fn land(&mut self, line: &Skyline, up: f32) {
        let ((high, tops), stir, flags) = (line.row(self.seen.left), self.stir(), self.flags.as_mut_ptr());
        let many = self.lie.many as i32;
        // SAFETY: there is as much of the line as there are pixels.
        unsafe { sonora_murmuration_land(high.as_ptr(), tops.as_ptr(), (up * 256.0).floor() as i32, stir, many, self.row(LAND).as_mut_ptr(), flags) }
    }

    /// More of it at some pixels: how much, by where those are across.
    pub fn more_land(&mut self, pixels: Range<usize>, of: impl Fn(f32) -> f32) {
        for i in pixels {
            let much = (of(self.lie.x + i as f32 * self.lie.step) * 0.92 * 256.0) as u8;
            if much > self.row(LAND)[i] {
                self.row(LAND)[i] = much;
                self.flags[i / 8] |= MARKS[LAND];
            }
        }
    }

    /// The jetty: how much of it there is from the first pixel on.
    pub fn jetty(&mut self, much: &[u8]) {
        self.row(JETTY)[..much.len()].copy_from_slice(much);
        for (flag, much) in self.flags.iter_mut().zip(much.chunks(8)) {
            if much.iter().any(|much| *much > 0) {
                *flag |= MARKS[JETTY];
            }
        }
    }

    /// One of the two rows of reeds, given how far up from its foot this is,
    /// and how much of the way over they are there.
    pub fn reeds(&mut self, n: usize, reeds: &Reeds, up: f32, bent: f32) {
        let (step, over) = steps(self.lie.step);
        let told = ReedsTold {
            all: reeds.all.as_ptr(), many: reeds.all.len() as i32, step, over,
            heads: heads().as_ptr(), stems: reeds.stems.as_ref().map_or(std::ptr::null(), |stems| stems.as_ptr()),
            up: (up * 128.0) as i32, bent: part15(bent), wide: (reeds.wide * 1024.0) as i16, mark: MARKS[REEDS + n].into(),
        };
        let (many, flags) = (self.lie.many as i32, self.flags.as_mut_ptr());
        // SAFETY: there is room for eight more on both sides of the row, and
        // it marks only what is within it.
        unsafe { sonora_murmuration_reeds(&told, many, self.row(REEDS + n).as_mut_ptr(), flags) }
    }

    /// The row's pixels: the sky, or the water, with all that is painted over
    /// it, and the sun if it is given, by where that is and what the sky is
    /// about it. `haze` is how much there is of that at every eighth pixel,
    /// and how much of it in this row.
    pub fn paint(mut self, day: &Day, places: &Places, smoke: &Smoke, colors: &Colors, haze: Option<(&[i16], f32)>, sun: Option<(V2, Heaven)>, water: Option<Water>, rgba: &mut [u8]) {
        let (lie, seen, day) = (*self.lie, self.seen, day.told());
        let (many, count) = (lie.many as i32, lie.many / 8 + 1);
        // The sun, and how much smoke is before it.
        let mut before = Vec::new();
        let sun = sun.and_then(|(at, heaven)| {
            let slid = seen.left - lie.x;
            let pixels = lie.within(at.x - slid - 22.5, at.x - slid + 22.5);
            if pixels.is_empty() {
                return None;
            }
            let eights = pixels.start / 8..pixels.end.div_ceil(8);
            before = vec![0; count];
            for k in eights.start..=eights.end {
                before[k] = smoke.at(v2(seen.left + (8 * k) as f32 * lie.step, seen.level));
            }
            self.flags[eights].iter_mut().for_each(|flag| *flag |= SUN);
            let place = |v: f32| (v * (512.0 * 256.0)) as i32;
            Some(SunTold { x: place(seen.left - at.x), on: place(lie.step), y: ((seen.level - at.y) * 512.0) as i32, disk: colors.sun, low: heaven.low, high: heaven.high, much: heaven.much, smoke: before.as_ptr() })
        });
        let hazy = HazeTold { across: haze.map_or(std::ptr::null(), |(across, _)| across.as_ptr()), row: haze.map_or(0, |(_, row)| part15(row)), pale: colors.haze };
        let some = self.flags[..lie.many / 8].iter().fold(0, |some, flag| some | flag);
        let mut line = Vec::new();
        // The water, at every fourth pixel.
        let wide = whole(lie.many / 4 + 1).next_multiple_of(16);
        let water = water.zip(seen.stir).map(|(water, stir)| {
            line = places.mirrored(&seen, stir, count);
            assert!(line.len() >= 2 * wide + 4 && haze.is_none_or(|(across, _)| across.len() > wide / 2 + 8));
            let (from, on) = water.wind;
            let mut field = [0; 128];
            corners_across(from, &mut field[..2 * ((wide as f32 * 4.0 * on) as usize + 3)]);
            let (from_middle, on) = ((lie.x - SUN_AT) / water.path, on * 4.0);
            let pixels = lie.within(SUN_AT - 2.8 * water.path, SUN_AT + 2.8 * water.path);
            let told = WaterTold {
                field: field.as_ptr(),
                at: Even::new(f64::from(fract(from.x)), f64::from(on)),
                pale: colors.pale, deep: four(colors.deep * water.near), bright: colors.sun,
                kept: part15(1.0 - water.near),
                path: path().as_ptr(),
                x: Even::new(f64::from(from_middle) * 4096.0, f64::from(4.0 * lie.step / water.path) * 4096.0),
                from: (pixels.start / 4 & !7) as i32, to: whole(pixels.end.div_ceil(4)) as i32,
            };
            // (With some after the last, which are read and not used.)
            let mut out = vec![0; 7 * wide + 8];
            // SAFETY: the line and the haze have a place more than half as
            // many, and there is room for seven rows.
            unsafe { sonora_murmuration_water(&day, &told, &hazy, line.as_ptr(), wide as i32, out.as_mut_ptr()) }
            out
        });
        // (Birds before the sky and nothing else are laid with it.)
        let which = if water.is_some() { 255 } else { !BIRDS };
        if water.is_none() && some & which != 0 {
            line = places.line(seen.level, count);
        }
        let long = lie.many + 16;
        let much = std::array::from_fn(|n| self.much.get(n * long + 8..).map_or(std::ptr::null(), |much| much.as_ptr()));
        let painted = Painted {
            line: line.as_ptr(), stir: self.stir(),
            water: water.as_ref().map_or(std::ptr::null(), |water| water.as_ptr()), wide: wide as i32,
            birds: self.birds, much, sun: sun.as_ref().map_or(std::ptr::null(), |sun| sun), colors: &colors.over,
        };
        pick(rgba, &lie, |rgba| {
            assert!(rgba.len() >= 4 * lie.many);
            if let Some(water) = &water {
                // SAFETY: there are a few places more in each row than the
                // pixels take.
                unsafe { sonora_murmuration_still(water.as_ptr(), wide as i32, self.flags.as_ptr(), many, rgba.as_mut_ptr()) }
            } else {
                let grid = &places.grid;
                let (above, part) = grid.above(seen.level);
                let shown = [above, above + 1].map(|n| places.shown[3 * n * grid.wide + 1..].as_ptr());
                let nearer = above + usize::from(part > 16384);
                let soft = Soft { shown, laid: places.laid[8 * nearer * grid.wide + 4..].as_ptr(), part, wide: grid.wide as i32, birds: self.birds };
                // SAFETY: there are as many places as the pixels take, and
                // more than it reads.
                unsafe { sonora_murmuration_soft(&soft, self.flags.as_ptr(), many, rgba.as_mut_ptr()) }
            }
            if some & which != 0 {
                // SAFETY: all it is given is as long as the row takes.
                unsafe { sonora_murmuration_paint(&day, &painted, &hazy, self.flags.as_ptr(), which.into(), many, rgba.as_mut_ptr()) }
            }
        });
    }
}

/// How far across the sun is.
pub const SUN_AT: f32 = 250.0;

unsafe extern "C" {
    fn sonora_murmuration_sky(sky: *const Heaven, glow: *const i16, clouds: *const i16, wide: i32, out: *mut i16);
    fn sonora_murmuration_smoke(across: *const i16, many: i32, down: *const i16, rows: i32, wide: i32, smoke: *mut i16);
    fn sonora_murmuration_places(day: *const DayTold, over: *const Over, light: *const i16, clouds: *const i16, wide: i32, fours: *mut i16, shown: *mut i16, laid: *mut i16);
    fn sonora_murmuration_soft(soft: *const Soft, flags: *const u8, many: i32, rgba: *mut u8);
    fn sonora_murmuration_between(above: *const i16, below: *const i16, part: i32, many: i32, line: *mut i16);
    fn sonora_murmuration_stir(at: *const Even, by: i16, many: i32, stir: *mut i16);
    fn sonora_murmuration_mirror(mirror: *const Mirror, stir: *const i16, many: i32, line: *mut i16);
    fn sonora_murmuration_fly(flying: *const Flying, all: *const Company, companies: i32, eights: *const Eight, mask: *const Mask, heights: *mut i32);
    fn sonora_murmuration_land(high: *const i16, tops: *const i16, up: i32, stir: *const i16, many: i32, row: *mut u8, flags: *mut u8);
    fn sonora_murmuration_stems(step: i32, wide: i32, out: *mut u8);
    fn sonora_murmuration_reeds(reeds: *const ReedsTold, many: i32, row: *mut u8, flags: *mut u8);
    fn sonora_murmuration_water(day: *const DayTold, water: *const WaterTold, haze: *const HazeTold, line: *const i16, wide: i32, out: *mut i16);
    fn sonora_murmuration_still(water: *const i16, wide: i32, flags: *const u8, many: i32, rgba: *mut u8);
    fn sonora_murmuration_paint(day: *const DayTold, painted: *const Painted, haze: *const HazeTold, flags: *const u8, which: i32, many: i32, rgba: *mut u8);
}
