// SPDX-License-Identifier: AGPL-3.0-only

//! Figures that come round the middle of the wheel many times over, as the
//! knots of a border do.
//!
//! One time round is worked out once, and kept as a small picture as long as
//! the style shows: a line for each way out from the middle, and along it
//! what is there from the outside in. A row then only has to know which way
//! from the middle each of its points is, and how far, and reads it there,
//! wherever it has turned to (../lanes/wheel.h).

use std::ops::Range;
use std::sync::Arc;

use crate::eights::Held;
use crate::eights::Even;
use crate::fours::Four;
use crate::glsl::*;
use crate::kept::Once;
use crate::lines::Grid;
use crate::paint::Keeper;
use crate::whole;
use crate::{Row, Stage};

/// Which way a point is from the wheel's middle, once round being all of 32
/// bits, and how far, in 4096ths of a unit; and how much further on than
/// halfway to the next of them the point in the middle is (of the way, in
/// 16ths of that).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Place {
    way: u32,
    far: i32,
    way_bend: i16,
    far_bend: i16,
}

/// Where every eighth pixel of each row is: they stay there.
pub static PLACES: Keeper<Place> = Keeper::new();

/// How many of these a row has: one more than it has eights.
pub fn places_in(many: usize) -> usize {
    many.div_ceil(8) + 1
}

/// Those of a row, whose first point is so far from the middle.
pub fn places(from: V2, step: f32, many: usize, kept: &mut Vec<Place>) {
    let at = |n: f64| {
        let (x, y) = (f64::from(from.x) + 8.0 * f64::from(step) * n, f64::from(from.y));
        (y.atan2(-x), x.hypot(y) * 4096.0)
    };
    kept.extend((0..places_in(many)).map(|n| {
        let n = n as f64;
        let (here, half, next) = (at(n), at(n + 0.5), at(n + 1.0));
        let bend = |a: f64, b: f64, c: f64| (b - 0.5 * (a + c)) as i32;
        let round = 4_294_967_296.0 / std::f64::consts::TAU / 16.0;
        Place {
            way: turn(here.0),
            far: (here.1 + 0.5) as i32,
            way_bend: bend(here.0 * round, half.0 * round, next.0 * round) as i16,
            far_bend: bend(here.1, half.1, next.1) as i16,
        }
    }));
}

/// How far round an angle goes, once round being all of 32 bits.
pub fn turn(angle: f64) -> u32 {
    (angle / std::f64::consts::TAU * 4_294_967_296.0) as i64 as u32
}

/// One time round of a figure, `N` bytes to a place.
pub struct Ring<const N: usize> {
    laid: Laid,
    /// How far out its first places are, and how many there are to a unit
    /// about the middle, at the outside, and from there in.
    first: f32,
    over: V2,
    all: Vec<[u8; N]>,
}

/// How that lies (`struct ring` in the C).
#[derive(Clone, Copy)]
#[repr(C)]
struct Laid {
    across: i32,
    lines: i32,
    many: u32,
    once: i32,
    margin: i32,
    from: i32,
    by: i32,
}

/// How many pixels a block of eight may be apart, at the most, for a row to
/// be read without coming to an end of the picture: those of a frame drawn
/// at half its size are two.
const APART: f32 = 2.0;

/// How many lines there can be, and places to a line.
const MOST: f32 = 511.0;

impl<const N: usize> Ring<N> {
    /// A figure between two distances from the middle that comes `many` times
    /// round, with so many places kept to a pixel about the middle and from
    /// the outside in, or as many as there is room for. `of` gives those of a
    /// line, each number from nothing to one: told how far on in the figure
    /// it is, from nothing to one, and how far out each place is.
    pub fn new(inside: f32, outside: f32, many: u32, fine: V2, pixel: f32, of: impl Fn(f32, &[f32], &mut [[f32; N]])) -> Ring<N> {
        let (round, deep, spare) = (TAU * outside / many as f32, max(outside - inside, pixel), 8.0 * APART * pixel);
        let over = v2(min(fine.x / pixel, (MOST - 5.0) / (round + 2.0 * spare)), min(fine.y / pixel, (MOST - 4.0) / deep));
        // (The C is told how many there are to a unit in whole 512ths.)
        let by = (over.y * 512.0).floor();
        let over = v2(over.x, by / 512.0);
        let (once, margin, across) = ((round * over.x).ceil() as usize, (spare * over.x).ceil() as usize + 1, (deep * over.y).ceil() as usize + 3);
        // (One more place at either end than is kept.)
        let first = outside + 1.0 / over.y;
        let far: Vec<f32> = (0..across + 2).map(|n| first + (1.0 - n as f32) / over.y).collect();
        let line = |n: usize, line: &mut Vec<[f32; N]>| {
            line.clear();
            line.resize(far.len(), [0.0; N]);
            of((n % once) as f32 / once as f32, &far, line);
        };
        let (mut before, mut here, mut after) = (Vec::new(), Vec::new(), Vec::new());
        line(once - 1, &mut before);
        line(0, &mut here);
        let mut figure = Vec::with_capacity(once * across);
        for n in 0..once {
            line(n + 1, &mut after);
            figure.extend((1..=across).map(|k| std::array::from_fn(|c| {
                // What is between two places is taken to be on a straight line
                // from the one to the other. It bends, so it is nearer to what
                // it should be if both are a little beyond.
                let about = before[k][c] + after[k][c] + here[k - 1][c] + here[k + 1][c] - 4.0 * here[k][c];
                ((here[k][c] - about / 12.0) * 256.0 + 0.5) as u8
            })));
            (before, here, after) = (here, after, before);
        }
        let laid = Laid {
            across: across as i32,
            lines: (once + 2 * margin + 1) as i32,
            many,
            once: once as i32,
            margin: margin as i32,
            from: (first * 4096.0) as i32,
            by: by as i32,
        };
        let all = laid.round().flat_map(|n| figure[n * across..(n + 1) * across].iter().copied()).collect();
        Ring { laid, first, over, all }
    }

    /// Something more for each place, or for the middle between four, by the
    /// first of them, if that is half a place on: `of` is told how far on it
    /// is, and how far out.
    pub fn also<T: Copy>(&self, on: f32, of: impl Fn(f32, f32) -> T) -> Vec<T> {
        let across = self.laid.across as usize;
        let figure: Vec<T> = (0..self.laid.once as usize * across).map(|n| {
            of(((n / across) as f32 + on) / self.laid.once as f32, self.first - ((n % across) as f32 + on) / self.over.y)
        }).collect();
        self.laid.round().flat_map(|n| figure[n * across..(n + 1) * across].iter().copied()).collect()
    }
}

impl Laid {
    /// Which of the figure's lines each of the picture's is.
    fn round(self) -> impl Iterator<Item = usize> {
        (0..self.lines).map(move |n| (n - self.margin).rem_euclid(self.once) as usize)
    }
}

/// What a style is told that stays the same while it shows.
type Told = ((u32, u32), f32, [V3; 6]);

/// What is worked out once, and kept as long as the style shows.
pub struct Lasting<T>(Once<Told, T>);

impl<T: Send + Sync> Lasting<T> {
    pub const fn new() -> Lasting<T> {
        Lasting(Once::new())
    }

    /// It, or what `new` makes, if there is nothing yet for this style.
    pub fn take(&'static self, stage: &Stage, new: impl FnOnce() -> T) -> Arc<T> {
        self.0.get((stage.screen, stage.seed, stage.c), new)
    }
}

/// How a row lies about a middle that is right of the screen.
pub struct Rounds {
    from: V2,
    step: f32,
    many: usize,
}

impl Rounds {
    pub fn new(grid: &Grid, row: &Row, middle: V2) -> Rounds {
        Rounds { from: v2(row.x, row.y) - middle, step: row.step, many: grid.wide }
    }

    /// How a row lies that is so far below it.
    pub fn down(&self, by: f32) -> Rounds {
        Rounds { from: self.from + v2(0.0, by), ..*self }
    }

    /// The first pixel that is no further from the middle than this.
    pub fn first(&self, far: f32) -> usize {
        let x = max(far * far - self.from.y * self.from.y, 0.0).sqrt();
        ((-x - self.from.x) / self.step).ceil().clamp(0.0, self.many as f32) as usize
    }
}

// --- knotwork ---------------------------------------------------------------------

/// How a ring of knots is painted: its ground, and what a dot adds to that
/// (if it is `dotted`), both a 1.03th too light, and as much of the page's
/// color as everything has in it. Then the gold about it, what more there is
/// of that where it catches the light, and its lines. `edges` says how far
/// from the middle the gold is, in 128ths of a unit, as is all that follows:
/// how far from there it reaches, how wide its soft edge is, how far off its
/// lines are, and the same of these. A `gain` is 32767 over how wide.
#[repr(C)]
pub struct Knots {
    pub ground: Four,
    pub dots: Four,
    pub page: Four,
    pub gilt: Four,
    pub glint: Four,
    pub ink: Four,
    pub edges: [i32; 2],
    pub reach: i16,
    pub soft: i16,
    pub gain: i16,
    pub line: i16,
    pub line_reach: i16,
    pub line_soft: i16,
    pub line_gain: i16,
    pub dotted: i16,
}

/// What a ring's knots are: their color wherever a pixel is, and how much is
/// left of what is beneath.
pub enum Figure {
    /// A plait, one time round of it.
    Plait(Ring<4>),
    /// The field: a band of it by how far off its middle, for each of two
    /// colors, the one below and then the one on top.
    Field(Vec<Four>),
    /// The chain: a link of it by how far from its middle, that times itself,
    /// for each of two colors, without a shadow and with one.
    Chain(Vec<Four>),
}

/// How many numbers there are to a band, and to a unit.
pub const FIELD: usize = 385;
pub const FIELD_OVER: f32 = 32.0;
/// And to a link, from which square on, and how far apart.
pub const LINK: usize = 541;
pub const LINK_FROM: f32 = 289.0;
pub const LINK_ON: f32 = 2.0;

/// What a whole row of knots is told: some noise for every second pixel,
/// where every eighth is, where in the dots' grid the pixels are, how far the
/// wheel has turned, the light on its gold, and the page's color.
pub struct Leaf<'a> {
    pub grain: &'a [i16],
    pub places: &'a [Place],
    pub dots: [Even; 2],
    pub turn: u32,
    pub light: u32,
    pub paper: Four,
}

#[repr(C)]
struct RawLeaf {
    shown: *const u8,
    held: *const i16,
    grain: *const i16,
    veil: *const i16,
    at: *const Place,
    dots: [Even; 2],
    knee: i32,
    turn: u32,
    light: u32,
    paper: Four,
}

unsafe extern "C" {
    fn sonora_knots_kept(leaf: *const RawLeaf, knots: *const Knots, ring: *const Laid, all: *const u8, from: i32, to: i32, rgba: *mut u8);
    fn sonora_knots_field(leaf: *const RawLeaf, knots: *const Knots, bands: *const Four, from: i32, to: i32, rgba: *mut u8);
    fn sonora_knots_chain(leaf: *const RawLeaf, knots: *const Knots, links: *const Four, from: i32, to: i32, rgba: *mut u8);
}

impl Leaf<'_> {
    /// Finish the pixels of a row that lie in one ring. Where there is a
    /// `veil`, that much of the page lies over each.
    pub fn show(&self, stage: &Stage, held: &Held, knots: &Knots, figure: &Figure, veil: Option<&[i16]>, pixels: Range<usize>, rgba: &mut [u8]) {
        let end = pixels.end.next_multiple_of(8);
        assert!(4 * pixels.end <= rgba.len() && end / 8 < self.places.len() && end / 2 + 4 <= self.grain.len() && veil.is_none_or(|veil| end <= veil.len()));
        let leaf = RawLeaf {
            shown: whole::shown(stage),
            held: held.table().as_ptr(),
            grain: self.grain.as_ptr(),
            veil: veil.map_or(std::ptr::null(), <[i16]>::as_ptr),
            at: self.places.as_ptr(),
            dots: self.dots,
            knee: held.knee(),
            turn: self.turn,
            light: self.light,
            paper: self.paper,
        };
        let (from, to, rgba) = (pixels.start as i32, pixels.end as i32, rgba.as_mut_ptr());
        // SAFETY: it goes over the pixels of the row, eight at a time, for
        // which there are places, noise, and parts of the veil, and writes
        // only those asked for. A figure is read only where it is, whatever a
        // place says, and the tables are as long as the C has them.
        unsafe {
            match figure {
                Figure::Plait(ring) => sonora_knots_kept(&leaf, knots, &ring.laid, ring.all.as_ptr().cast(), from, to, rgba),
                Figure::Field(bands) => {
                    assert!(bands.len() == 4 * FIELD);
                    sonora_knots_field(&leaf, knots, bands.as_ptr(), from, to, rgba);
                }
                Figure::Chain(links) => {
                    assert!(links.len() == 4 * LINK);
                    sonora_knots_chain(&leaf, knots, links.as_ptr(), from, to, rgba);
                }
            }
        }
    }
}

// --- rosewindow -------------------------------------------------------------------

/// How many numbers there are to a rib of stone, and to a unit.
pub const RIB: usize = 113;
pub const RIB_OVER: f32 = 16.0;

/// What a whole row of the window is told (`struct rose` in the C): for
/// every pixel how light its stone is by itself, and how much is left of
/// everything where there is a list, and for every eighth where it is, and
/// the day behind it, in `DAY`ths.
pub struct Rose<'a> {
    pub still: &'a [i16],
    pub hush: Option<&'a [i16]>,
    pub day: &'a [i16],
    pub places: &'a [Place],
    /// How much of a pixel is a rib, and how round that looks, by how far it
    /// is from the middle of it.
    pub rib: &'a [[i16; 2]; RIB],
    pub stone: Four,
    pub ribs: Four,
    pub wall: Four,
}
pub const DAY: f32 = 9642.3;

/// What hangs before the wall: shafts of light by the way from the middle, a
/// number for each `SHAFT` of once round, from one on (once round is right of
/// the middle, and nothing is left of it); how much of them is seen at every
/// eighth pixel; and what the bound leaves alone, if there is any.
pub struct Wall<'a> {
    pub shafts: &'a [Four],
    pub from: i32,
    pub dust: &'a [i16],
    pub motes: Option<&'a [Four]>,
}
pub const SHAFT: i32 = 1 << (32 - SHAFT_BITS);
const SHAFT_BITS: i32 = 19;

/// A round of openings, and how its glass is kept (`struct round` in the C).
pub struct Round {
    pub ring: Ring<2>,
    /// How far out each place is from where the border of its opening begins.
    pub outs: Vec<i16>,
    pub kinds: Vec<u8>,
    /// Where the ribs about it are, in 128ths of a unit.
    pub edges: [i32; 2],
    /// The glasses' colors: of each part the lower bytes, and the upper ones.
    pub hues: [[[u8; 8]; 2]; 3],
}
/// What there is of the tone of a glass in the first of its two numbers, and
/// of how far from the lead a place is in the second; and of how far it is
/// from where the border begins.
pub const TONE: f32 = 174.0 / 256.0;
pub const LEAD: f32 = 128.0 / 256.0;
pub const OUT: f32 = 3276.8;
/// A cell whose border is of the other of two glasses, one that has some of a
/// border, or what is beyond, and one with nothing but stone.
pub const OTHER: u8 = 8;
pub const BORDER: u8 = 0x80;
pub const STONE: u8 = 0x40;

#[repr(C)]
struct RawRose {
    shown: *const u8,
    held: *const i16,
    still: *const i16,
    hush: *const i16,
    day: *const i16,
    rib: *const [i16; 2],
    at: *const Place,
    knee: i32,
    stone: Four,
    ribs: Four,
    wall: Four,
}

#[repr(C)]
struct RawWall {
    shafts: *const Four,
    dust: *const i16,
    motes: *const Four,
    from: u32,
    last: u32,
}

#[repr(C)]
struct RawRound {
    ring: Laid,
    all: *const u8,
    kinds: *const u8,
    outs: *const i16,
    turn: u32,
    edges: [i32; 2],
    hues: [[[u8; 8]; 2]; 3],
}

unsafe extern "C" {
    fn sonora_rose_round(rose: *const RawRose, round: *const RawRound, from: i32, to: i32, rgba: *mut u8);
    fn sonora_rose_wall(rose: *const RawRose, wall: *const RawWall, to: i32, rgba: *mut u8);
}

impl Rose<'_> {
    fn raw(&self, stage: &Stage, held: &Held) -> RawRose {
        RawRose {
            shown: whole::shown(stage),
            held: held.table().as_ptr(),
            still: self.still.as_ptr(),
            hush: self.hush.map_or(std::ptr::null(), <[i16]>::as_ptr),
            day: self.day.as_ptr(),
            rib: self.rib.as_ptr(),
            at: self.places.as_ptr(),
            knee: held.knee(),
            stone: self.stone,
            ribs: self.ribs,
            wall: self.wall,
        }
    }

    /// Finish the pixels of a row that lie in one round, which has turned so
    /// far.
    pub fn round(&self, stage: &Stage, held: &Held, round: &Round, turn: u32, pixels: Range<usize>, rgba: &mut [u8]) {
        let end = pixels.end.next_multiple_of(8);
        assert!(4 * pixels.end <= rgba.len() && end <= self.still.len() && self.hush.is_none_or(|hush| end <= hush.len()));
        assert!(end / 8 < self.places.len() && end / 8 < self.day.len() && round.outs.len() == round.ring.all.len() && round.kinds.len() == round.ring.all.len());
        let raw = RawRound { ring: round.ring.laid, all: round.ring.all.as_ptr().cast(), kinds: round.kinds.as_ptr(), outs: round.outs.as_ptr(), turn, edges: round.edges, hues: round.hues };
        // SAFETY: it goes over the pixels of the row, eight at a time, for
        // which there is one of each, and writes only those asked for. The
        // pictures are read only where they are, whatever a place says.
        unsafe { sonora_rose_round(&self.raw(stage, held), &raw, pixels.start as i32, pixels.end as i32, rgba.as_mut_ptr()) }
    }

    /// Finish the pixels before those, where there is a wall.
    pub fn wall(&self, stage: &Stage, held: &Held, wall: &Wall, many: usize, rgba: &mut [u8]) {
        let end = many.next_multiple_of(8);
        assert!(4 * many <= rgba.len() && end <= self.still.len() && end / 8 < self.places.len() && end / 8 < wall.dust.len());
        assert!(!wall.shafts.is_empty() && wall.motes.is_none_or(|motes| end <= motes.len()));
        let raw = RawWall {
            shafts: wall.shafts.as_ptr(),
            dust: wall.dust.as_ptr(),
            motes: wall.motes.map_or(std::ptr::null(), <[Four]>::as_ptr),
            // (From half a step before it, for the nearest one.)
            from: ((wall.from << SHAFT_BITS) as u32).wrapping_sub(1 << (SHAFT_BITS - 1)),
            last: wall.shafts.len() as u32 - 1,
        };
        // SAFETY: as above, and no shaft is read but those there are.
        unsafe { sonora_rose_wall(&self.raw(stage, held), &raw, many as i32, rgba.as_mut_ptr()) }
    }
}
