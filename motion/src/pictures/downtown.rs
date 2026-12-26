// SPDX-License-Identifier: AGPL-3.0-only

//! Downtown: a city at night from above and to one side, sliding by slowly:
//! towers with their windows lit, neon up some corners and along some roofs,
//! squares with trees, and cars in the streets, all of it in haze.
//!
//! Every building is a box seen from the same side, so what one sees of it is
//! two walls and a roof between straight lines. They are found once a frame,
//! nearest first, and each row paints the parts it crosses, each only where
//! nothing nearer has covered it. A wall is plain but for its windows in the
//! middle of it, and has a good deal more to it along its edges, so the two
//! are painted apart. The street is worked out where one still sees it past
//! all of them.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along;
use crate::glsl::*;
use crate::paint::{Bands, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// From one avenue to the next, and half as wide as an avenue is.
const LOT: f32 = 66.0;
const WAY: f32 = 11.0;
/// How far up the lines of sight begin. A building that would be taller has
/// its roof there; Sonora's own picture shows such a one cut open.
const TOP: f32 = 150.0;
/// How far across the screen something goes for each step along the town.
const LEAN: f32 = 0.866_025_4;
/// The controller's wheel, off the screen to the right, and how far from its
/// middle a list ends.
const WHEEL: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// How many times as bright as the other wall's the windows to the right are.
const EAST: f32 = 0.7;
/// Less than this to be seen of something is nothing.
const NONE: f32 = 0.003;
/// How many there are to a window, in whole numbers.
const ONE: f32 = 65_536.0;

struct Frame {
    buildings: Vec<Building>,
    bands: Bands,
    /// The lot at the corner of the screen, where the ground at that corner
    /// is in it, and the roads from there on, by which way they go.
    lot: [f64; 2],
    from: V2,
    roads: [Vec<[Lane; 2]>; 2],
    first: i32,
    /// The colors of the light in windows, by the numbers they have, on the
    /// one wall and the other.
    hues: [Vec<V3>; 2],
    haze: Vec<OnceLock<Vec<f32>>>,
    /// The glow of the street at the foot of a wall; and the haze, by daylight
    /// and by that of the town.
    foot: V3,
    air: V3,
    glow: V3,
}

/// A building, on the screen: across, its middle; down, the foot of its
/// nearest corner and of its farthest.
struct Building {
    at: f32,
    near: f32,
    far: f32,
    high: f32,
    /// How long its walls are.
    wide: f32,
    /// Its lot, and the two numbers it has of its own.
    lot: V2,
    h: V2,
    /// The stone of its walls, the one to the left and the one to the right.
    skin: [V3; 2],
    /// How many windows there are to a step along a wall, and up; how many in
    /// all; and what light is in each, of one wall and then the other.
    over: V2,
    pitch: V2,
    many: (i32, i32),
    windows: OnceLock<Vec<u8>>,
    tube: Option<V3>,
}

/// The cars in one lane of a road: how far on the first number is, and what
/// it is.
#[derive(Clone, Copy, Default)]
struct Lane {
    from: f32,
    first: f64,
    row: f32,
}

fn neon(s: &Stage, k: f32) -> V3 {
    if k < 0.34 { s.c[3] } else if k < 0.67 { s.c[4] } else { s.c[2] }
}

pub fn prepare(s: &Stage) -> Prep {
    let t = f64::from(s.time);
    // The whole of it slides by, slowly.
    let slid = [0.4 * f64::from(s.pan.x) + 5.0 * t, 0.4 * f64::from(s.pan.y) + 2.2 * t];
    let lot = f64::from(LOT);
    let corner = [slid[1] + 0.5 * slid[0] / f64::from(LEAN), slid[1] - 0.5 * slid[0] / f64::from(LEAN)];
    let base = corner.map(|v| (v / lot).floor());
    let from = v2((corner[0] - base[0] * lot) as f32, (corner[1] - base[1] * lot) as f32);

    // Lots stand in columns, each half a lot from the next.
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let column = |x: f32| (x / LEAN + from.x - from.y) / LOT;
    let line = |y: f32| (2.0 * y + from.x + from.y) / LOT;
    let mut buildings = Vec::with_capacity(256);
    let (own, seed) = (s.own(1.0), floor(s.seed));
    for down in (floor(line(low.y)) as i32 - 2..=floor(line(high.y + 185.0)) as i32).rev() {
        for right in floor(column(low.x)) as i32 - 1..=floor(column(high.x)) as i32 + 2 {
            if (down + right) % 2 != 0 {
                continue;
            }
            let c = v2(((down + right) / 2) as f32, ((down - right) / 2) as f32);
            let lot = v2(base[0] as f32, base[1] as f32) + c;
            let tall = {
                let h = hash22(lot + 5.0 + seed);
                let mid = noise(lot * 0.31 + own);
                if h.y > 0.93 { 3.0 } else { min(16.0 + 92.0 * h.x * h.x * (0.4 + 1.1 * mid) + 26.0 * mid, TOP) }
            };
            let h = hash22(lot + 31.0);
            let inset = WAY + 2.0 * h.y;
            let wide = LOT - 2.0 * inset;
            let pitch = if h.y < 0.5 { v2(5.2, 7.4) } else { v2(wide / floor(wide / 7.6), 6.2) };
            let foot = 0.5 * ((c.x + c.y) * LOT - from.x - from.y);
            let building = Building {
                at: ((c.x - c.y) * LOT - from.x + from.y) * LEAN,
                near: foot + LOT - inset,
                far: foot + inset,
                high: tall,
                wide,
                lot,
                h,
                skin: [0.46, 0.26].map(|light| s.c[1].mix(s.c[0], 0.3 + 0.4 * h.x) * light),
                over: 1.0 / pitch,
                pitch,
                many: ((wide / pitch.x) as i32 + 1, (tall / pitch.y) as i32 + 1),
                windows: OnceLock::new(),
                tube: (h.x > 0.8 || h.y > 0.86).then(|| neon(s, fract(h.x * 7.0 + h.y))),
            };
            if building.far - tall < high.y && building.near > low.y {
                buildings.push(building);
            }
        }
    }
    let bands = Bands::sort(s, 8.0, buildings.iter().map(|b| (b.far - b.high, b.near)));

    // The roads that may be seen, from a few before the corner on.
    let first = -((high.x / LEAN / LOT) as i32) - 2;
    let many = (((high.y - low.y) + high.x / LEAN) / LOT) as i32 + 4 - first;
    let roads = std::array::from_fn(|j| {
        (0..many)
            .map(|n| {
                let road = (base[1 - j] + f64::from(first + n)) as f32;
                [1.0, -1.0].map(|lane: f32| {
                    let pace = lane * (15.0 + 9.0 * hash2(v2(road, 5.0 + j as f32 + 3.0 * lane)));
                    let from = (base[j] * lot - f64::from(pace) * t) / 31.0 + 7.0 * f64::from(hash2(v2(road, lane)));
                    Lane { from: (from - from.floor()) as f32, first: from.floor(), row: road + 11.0 * j as f32 + 5.0 * lane }
                })
            })
            .collect()
    });
    prepared(Frame {
        buildings,
        bands,
        lot: base,
        from,
        roads,
        first,
        hues: [1.0, EAST].map(|k| (0..=201).map(|n| s.c[if n < 125 { 2 } else if n < 181 { 5 } else { 4 }] * k).collect()),
        haze: (0..s.screen.1 as usize / HAZE + 2).map(|_| OnceLock::new()).collect(),
        foot: s.c[2].mix(s.c[3], 0.3) * 0.045,
        air: s.c[1].mix(v3(0.1, 0.12, 0.26), 0.4) * 0.26 + s.c[3] * 0.012 + s.c[2] * 0.006,
        glow: (s.c[2] + s.c[3]) * (0.5 * 0.012),
    })
}

// --- a row -------------------------------------------------------------------

/// The light of a row while it is painted, from the front to the back.
struct Canvas {
    strip: Strip,
    /// How much of what is farther off is still seen at each pixel, past what
    /// has been painted and through the haze; and how many times that is seen
    /// of the points of light.
    left: Vec<f32>,
    more: Vec<f32>,
}

impl Canvas {
    /// Whether anything more is seen at a pixel, and how much of it.
    #[inline(always)]
    fn left(&self, i: usize) -> Option<f32> {
        let left = self.left[i];
        // (Compared as whole numbers, which is quicker.)
        if (left.to_bits() as i32) < const { NONE.to_bits() as i32 } { None } else { Some(left) }
    }

    #[inline(always)]
    fn put(&mut self, i: usize, much: f32, col: V3, spark: V3) {
        self.strip.col[i] += col * much;
        self.strip.spark[i] += spark * (much * self.more[i]);
        self.left[i] -= much;
    }
}

/// What falls off by the distance: `e` to less than nothing, 32 to one, and
/// the light about a neon tube, 16 to one. And how much of a window there is
/// at a place between two walls of its own, or between its sill and its
/// lintel, from its middle out: for windows so far apart, 256 to that.
struct Tables {
    fade: [f32; 256],
    tube: [f32; 256],
    across: [[f32; 129]; 17],
    upward: [[f32; 129]; 2],
}

impl Tables {
    fn get() -> &'static Tables {
        static KEPT: OnceLock<Tables> = OnceLock::new();
        let window = |apart: f32, half: f32| std::array::from_fn(|n| smoothstep(0.6, -0.6, (n as f32 + 0.5) / 256.0 * apart - half));
        KEPT.get_or_init(|| Tables {
            fade: std::array::from_fn(|n| if n < 255 { (-(n as f32 + 0.5) / 32.0).exp() } else { 0.0 }),
            tube: std::array::from_fn(|n| {
                let line = (n as f32 + 0.5) / 16.0;
                0.6 * smoothstep(1.75, 0.1, line) + if n < 255 { 0.09 * (-line / 3.2).exp() } else { 0.0 }
            }),
            across: std::array::from_fn(|n| window(if n == 0 { 5.2 } else { 8.0 + (n as f32 - 0.5) / 40.0 }, 1.55)),
            upward: [window(7.4, 2.1), window(6.2, 2.1)],
        })
    }

    #[inline(always)]
    fn fade(&self, v: f32) -> f32 {
        self.fade[((v * 32.0) as usize).min(255)]
    }

    #[inline(always)]
    fn tube(&self, line: f32) -> f32 {
        self.tube[((line * 16.0) as usize).min(255)]
    }

    /// Those for windows so far apart.
    fn windows(&self, pitch: V2) -> (&[f32; 129], &[f32; 129]) {
        if pitch.x < 6.0 { (&self.across[0], &self.upward[0]) } else { (&self.across[(((pitch.x - 8.0) * 40.0) as usize).min(15) + 1], &self.upward[1]) }
    }
}

/// How much of a window there is at a place, in whole numbers, across it and
/// up. (Compared as whole numbers, which is quicker.)
#[inline(always)]
fn pane(tables: (&[f32; 129], &[f32; 129]), across: i32, up: i32) -> f32 {
    let at = |v: i32| (((v & 0xffff) - 0x8000).unsigned_abs() >> 8) as usize & 0xff;
    let (x, y) = (tables.0[at(across).min(128)].to_bits(), tables.1[at(up).min(128)].to_bits());
    f32::from_bits(x.min(y))
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut canvas = haze(s, frame, Strip::new(row));
    let y = canvas.strip.y;
    let tables = Tables::get();
    for n in frame.bands.at(y) {
        frame.buildings[*n as usize].paint(s, frame, tables, y, &mut canvas);
    }
    street(s, frame, &mut canvas);
    canvas.strip.finish(s, row);
}

/// How many rows there are from one place where the haze is worked out to the
/// next, and how many pixels of a row.
const HAZE: usize = 8;
const ACROSS: usize = 16;

/// The row before anything is on it: haze over it, thicker with the distance,
/// up the screen, and lit from below; thicker again in banks that drift
/// across. The lights are dimmer through it, and dimmer still where there are
/// words.
fn haze(s: &Stage, frame: &Frame, mut strip: Strip) -> Canvas {
    let many = strip.col.len();
    let step = strip.step;
    let t = s.time;
    let top = s.to_sonora(0.0, 0.0).y;
    let row = ((strip.y - top) / step) as usize;
    let line = |n: usize| {
        frame.haze[n].get_or_init(|| {
            let y = top + ((n * HAZE) as f32 + 0.5) * step;
            let mut line = vec![0.0; many.div_ceil(ACROSS) + 1];
            along::soft(3, v2(strip.x * 0.004_6 - 0.018 * t, y * 0.011 + 0.006 * t) + s.own(3.0), v2(ACROSS as f32 * step * 0.004_6, 0.0), &mut line);
            line
        })
    };
    let (upper, lower) = (line(row / HAZE), line(row / HAZE + 1));
    let part = (row % HAZE) as f32 / HAZE as f32;
    let far = 0.22 + 0.66 * smoothstep(440.0, 10.0, strip.y);
    let light = 1.0 + 0.25 * s.mv[3];
    // At each place: how much one sees through it; how many times that is
    // seen of the lights; and how bright it is itself, by daylight and by
    // theirs. What lies at the right, or beside the list, is darker.
    let quiet = 0.5 * (1.0 - s.page[0]);
    let down = strip.y - WHEEL.y;
    let beside = |x: f32| 1.0 - 0.45 * s.page[0] * smoothstep(ARC + 6.0, ARC - 30.0, v2(x - WHEEL.x, down).length());
    let at = |n: usize| {
        let x = strip.x + (n * ACROSS) as f32 * step;
        let bank = mix(upper[n], lower[n], part);
        let mist = clamp(far + 0.42 * (bank - 0.45), 0.0, 0.92);
        let clear = 1.0 - 0.82 * mist;
        let hush = if quiet > 0.0 { 1.0 - quiet * smoothstep(340.0, 470.0, x) } else { 1.0 };
        let more = (1.0 - 0.86 * mist) / (clear * light);
        let beside = beside(x);
        (clear * light * hush, more, beside, frame.air * ((1.0 - clear) * light * hush), frame.glow * (mist * smoothstep(0.35, 0.7, bank) * hush * beside))
    };
    let (mut left, mut more) = (vec![0.0; many], vec![0.0; many]);
    let mut now = at(0);
    let each = 1.0 / ACROSS as f32;
    let pixels = strip.col.chunks_mut(ACROSS).zip(strip.spark.chunks_mut(ACROSS)).zip(left.chunks_mut(ACROSS).zip(more.chunks_mut(ACROSS)));
    for (n, ((col, spark), (left, more))) in pixels.enumerate() {
        let next = at(n + 1);
        let (mut clear, mut times, mut air, mut glow) = (now.0, now.1 * now.2, now.3, now.4);
        let on = ((next.0 - clear) * each, (next.1 * next.2 - times) * each, (next.3 - air) * each, (next.4 - glow) * each);
        for (((col, spark), left), more) in col.iter_mut().zip(spark).zip(left).zip(&mut *more) {
            (*col, *spark, *left, *more) = (air, glow, clear, times);
            (clear, times, air, glow) = (clear + on.0, times + on.1, air + on.2, glow + on.3);
        }
        // (Beside the list that goes quicker than it can be told from so far
        // apart.)
        if now.2 != next.2 {
            for (i, more) in more.iter_mut().enumerate() {
                *more = now.1 * beside(strip.x + (n * ACROSS + i) as f32 * step);
            }
        }
        now = next;
    }
    Canvas { strip, left, more }
}

impl Building {
    /// What of it is in a row.
    fn paint(&self, s: &Stage, frame: &Frame, tables: &Tables, y: f32, canvas: &mut Canvas) {
        // How high up its nearest corner the row is, how far below the
        // farthest corner of the roof, and how far to each side of its middle
        // that leaves something of it to be seen, along its walls.
        let (up, below) = (self.near - y, y + self.high - self.far);
        let reach = self.wide.min(2.0 * below).min(2.0 * up);
        if reach <= 0.0 {
            return;
        }
        let (strip, middle) = (&canvas.strip, self.at);
        let right = |along: f32| strip.from(middle + along * LEAN);
        let left = |along: f32| strip.from(middle - along * LEAN);
        let roof = clamp(2.0 * (up - self.high), 0.0, reach);
        // (An edge covers only part of a pixel, so that none is there in one
        // frame and gone in the next.)
        let firm = max((self.wide - 0.9 / LEAN).min(2.0 * (below - 0.9)).min(2.0 * (up - 0.9)), 0.0);
        let firm = left(firm)..right(firm);
        let walls = [left(reach)..left(roof), right(roof)..right(reach)];
        // Where a wall is plain, but for its windows.
        let (from, to) = (max(1.2, 2.0 * (up - self.high + 4.4)), (self.wide - 1.2).min(2.0 * (up - 5.6)));
        let plain = [left(to)..left(from), right(from)..right(to)];
        for (east, (wall, plain)) in walls.iter().zip(plain).enumerate() {
            let wall = Wall { building: self, east: east == 1, up, pixels: wall.clone(), firm: firm.clone() };
            if wall.pixels.is_empty() {
                continue;
            }
            let start = plain.start.max(firm.start).clamp(wall.pixels.start, wall.pixels.end);
            let end = plain.end.min(firm.end).clamp(start, wall.pixels.end);
            wall.edges(s, frame, tables, wall.pixels.start..start, canvas);
            wall.plain(s, frame, tables, start..end, canvas);
            wall.edges(s, frame, tables, end..wall.pixels.end, canvas);
        }
        if roof > 0.0 {
            let pixels = walls[0].end..walls[1].start;
            if self.high < 5.0 { self.square(s, y, pixels, firm, canvas) } else { self.top(s, tables, y, pixels, firm, canvas) }
        }
    }

    /// Its windows, some lit, going on and off as people come and go: of each
    /// the number it has of its own, by which it is of some color and more or
    /// less bright, from one up, or nothing if it is dark.
    fn windows(&self, t: f32) -> &[u8] {
        self.windows.get_or_init(|| {
            let mut all = Vec::with_capacity((2 * self.many.0 * self.many.1) as usize);
            for own in [47.0, 3.0] {
                for up in 0..self.many.1 {
                    for across in 0..self.many.0 {
                        let h = hash22(v2(across as f32, up as f32) + self.lot * 7.0 + own);
                        let lit = fract(h.x + 0.35 * floor(t / 23.0 + h.y * 9.0) * 0.618) >= 0.52 + 0.24 * self.h.x;
                        all.push(if lit { (h.y * 200.0) as u8 + 1 } else { 0 });
                    }
                }
            }
            all
        })
    }

    /// How much of it there is at a pixel, by how far to the side that is and
    /// how high up.
    #[inline(always)]
    fn cover(&self, y: f32, aside: f32, high: f32) -> f32 {
        let shown = ((self.wide - aside) * LEAN).min(y + self.high - self.far - 0.5 * aside).min(high);
        clamp(shown * (1.0 / 0.9), 0.0, 1.0)
    }

    /// A roof: a parapet, a tank or a box or two, a red lamp on the tall ones.
    fn top(&self, s: &Stage, tables: &Tables, y: f32, pixels: Range<usize>, firm: Range<usize>, canvas: &mut Canvas) {
        if !pixels.clone().any(|i| canvas.left(i).is_some()) {
            return;
        }
        let h = self.h;
        let on = canvas.strip.step * (0.5 / LEAN);
        // From the middle of the roof, along both walls.
        let down = y + self.high - 0.5 * (self.near + self.far);
        let across = (canvas.strip.at(pixels.start) - self.at) * (0.5 / LEAN);
        let mut grain = vec![0.0; pixels.len()];
        along::soft(1, (v2(down + across, down - across) + 0.5 * LOT) * 0.6, v2(on, -on) * 0.6, &mut grain);
        let plain = 0.1 + 0.07 * h.x;
        let stone = (s.c[1] * (plain * 0.8), s.c[1] * (plain * 0.3));
        // How far from the parapet the middle of the roof is in this row, and
        // where the hut is.
        let edge = 0.5 * self.wide - down.abs();
        let (middle, size) = (v2(6.0, -5.0) * (h.y - 0.3), v2(5.0 + 4.0 * h.x, 4.0 + 3.0 * h.y));
        let (from, to) = (max(middle.x - down - size.x, down - middle.y - size.y) - 0.7, min(middle.x - down + size.x, down - middle.y + size.y) + 0.7);
        let hut = if from < to { canvas.strip.within(self.at + from * 2.0 * LEAN, self.at + to * 2.0 * LEAN) } else { 0..0 };
        let lamp = (self.high > 74.0).then(|| v3(1.0, 0.12, 0.08) * (0.35 + 0.65 * smoothstep(-0.4, 0.6, (TAU * fract(s.time * 0.4 + h.x * 5.0)).fsin())));
        let lit = lamp.is_some() || self.tube.is_some();
        let mut aside = across;
        for (i, grain) in pixels.zip(grain) {
            let across = aside;
            aside += on;
            let Some(left) = canvas.left(i) else { continue };
            let edge = edge - across.abs();
            let mut much = left;
            if !firm.contains(&i) {
                much *= self.cover(y, 2.0 * across.abs(), self.high);
            }
            let mut col = stone.0 + stone.1 * grain;
            if edge < 2.2 {
                col += s.c[1] * (0.2 * smoothstep(2.2, 1.2, edge));
            }
            if hut.contains(&i) {
                let e = (v2(down + across, down - across) - middle).abs() - size;
                col = col.mix(s.c[1] * 0.34, smoothstep(0.7, -0.7, max(e.x, e.y)));
            }
            canvas.strip.col[i] += col * much;
            canvas.left[i] = left - much;
            if lit {
                let mut spark = V3::ZERO;
                if let Some(lamp) = lamp {
                    let r = v2(down + across + 5.0, down - across + 5.0).length();
                    spark = lamp * (0.8 * smoothstep(1.9, 0.7, r) + 0.13 * tables.fade(r * (1.0 / 5.0)));
                }
                if let Some(tube) = self.tube {
                    spark += tube * (0.1 * tables.fade(max(edge, 0.0) * (1.0 / 3.5)));
                }
                canvas.strip.spark[i] += spark * (much * canvas.more[i]);
            }
        }
    }

    /// The square: grass and trees, and a lamp in the middle.
    fn square(&self, s: &Stage, y: f32, pixels: Range<usize>, firm: Range<usize>, canvas: &mut Canvas) {
        let on = canvas.strip.step * (0.5 / LEAN);
        let down = y + self.high - 0.5 * (self.near + self.far);
        let across = (canvas.strip.at(pixels.start) - self.at) * (0.5 / LEAN);
        let mut e = v2(down + across, down - across);
        let mut trees = vec![0.0; pixels.len()];
        along::soft(1, (e + 0.5 * LOT) * 0.22 + self.lot * 5.0, v2(on, -on) * 0.22, &mut trees);
        for (i, tree) in pixels.zip(trees) {
            let at = e;
            e += v2(on, -on);
            let Some(left) = canvas.left(i) else { continue };
            let r = at.length();
            let col = v3(0.006, 0.02, 0.014).mix(v3(0.016, 0.055, 0.03), smoothstep(0.42, 0.62, tree)) + s.c[2] * (0.05 * (-r / 9.0).fexp());
            let spark = s.c[5] * (0.6 * smoothstep(1.8, 0.6, r)) + s.c[2] * (0.06 * (-r / 6.0).fexp());
            let much = if firm.contains(&i) { left } else { left * self.cover(y, (at.x - at.y).abs(), self.high) };
            canvas.put(i, much, col, spark);
        }
    }
}

/// One of the two walls of a building, in a row.
struct Wall<'a> {
    building: &'a Building,
    /// Whether it is the one to the right.
    east: bool,
    /// How high up its nearest corner the row is.
    up: f32,
    pixels: Range<usize>,
    /// Where a pixel shows nothing but the building.
    firm: Range<usize>,
}

impl Wall<'_> {
    /// The light in one of its windows, and by that its number: nothing if
    /// there is none.
    #[inline(always)]
    fn window(&self, windows: &[u8], across: i32, up: i32) -> usize {
        let many = self.building.many;
        let n = (if self.east { up + many.1 } else { up }) * many.0 + across;
        if across < many.0 && up < many.1 { windows.get(n as usize).map_or(0, |n| *n as usize) } else { 0 }
    }

    /// How far along the wall a pixel is, from its far end, and how high up;
    /// and how much farther and higher the next one is.
    #[inline(always)]
    fn place(&self, strip: &Strip, i: usize) -> (V2, V2) {
        let on = strip.step * (1.0 / LEAN);
        let aside = (strip.at(i) - self.building.at) * (1.0 / LEAN);
        let (aside, on) = if self.east { (aside, -on) } else { (-aside, on) };
        (v2(self.building.wide - aside, self.up - 0.5 * aside), v2(on, 0.5 * on))
    }

    /// Where there is nothing but stone and windows, and the light of neon
    /// farther off.
    fn plain(&self, s: &Stage, frame: &Frame, tables: &Tables, pixels: Range<usize>, canvas: &mut Canvas) {
        if pixels.is_empty() {
            return;
        }
        let building = self.building;
        let Building { wide, high, pitch, over, tube, .. } = *building;
        let windows = building.windows(s.time);
        let shapes = tables.windows(pitch);
        let (hues, dim) = (&frame.hues[usize::from(self.east)][..], if self.east { 0.05 / EAST } else { 0.05 });
        let (at, on) = self.place(&canvas.strip, pixels.start);
        let (mut across, mut up) = (whole(at.x * over.x), whole(at.y * over.y));
        let (step_across, step_up) = (whole(on.x * over.x), whole(on.y * over.y));
        // Its stone goes over into the glow of the street in steps that are
        // even for so many pixels.
        const EVEN: usize = 8;
        let (skin, foot) = (building.skin[usize::from(self.east)], frame.foot);
        let glow = |i: usize| skin + foot * tables.fade((at.y + on.y * (i - pixels.start) as f32) * (1.0 / 15.0));
        let mut stone = glow(pixels.start);
        let mut from = pixels.start;
        while from < pixels.end {
            let to = (from + EVEN).min(pixels.end);
            let next = glow(from + EVEN);
            let on_stone = (next - stone) * (1.0 / EVEN as f32);
            let mut here = stone;
            for i in from..to {
                let (color, x, y) = (here, across, up);
                (here, across, up) = (here + on_stone, across + step_across, up + step_up);
                let Some(left) = canvas.left(i) else { continue };
                canvas.left[i] = 0.0;
                let pane = pane(shapes, x, y);
                if pane > 0.0 {
                    let pane = pane * left;
                    let window = self.window(windows, x >> 16, y >> 16);
                    canvas.strip.col[i] += color * (left - 0.35 * pane);
                    if window > 0 {
                        let hue = hues[window] * pane;
                        canvas.strip.col[i] += hue * dim;
                        canvas.strip.spark[i] += hue * ((0.34 + 0.002 * window as f32) * canvas.more[i]);
                    }
                } else {
                    canvas.strip.col[i] += color * left;
                }
                if let Some(tube) = tube {
                    let here = at + on * (i - pixels.start) as f32;
                    let mut line = (high - here.y - 2.6).abs();
                    if high > 60.0 {
                        line = min(line, min(here.x, wide - here.x) + 0.3);
                    }
                    canvas.strip.spark[i] += tube * (tables.tube(line) * left * canvas.more[i]);
                }
            }
            (from, stone) = (to, next);
        }
    }

    /// The rest of it: also its shops, its corners, its cornice, and what
    /// neon it has.
    fn edges(&self, s: &Stage, frame: &Frame, tables: &Tables, pixels: Range<usize>, canvas: &mut Canvas) {
        if pixels.is_empty() {
            return;
        }
        let building = self.building;
        let Building { wide, high, pitch, over, h, lot, .. } = *building;
        let windows = building.windows(s.time);
        let shapes = tables.windows(pitch);
        let (hues, dim) = (&frame.hues[usize::from(self.east)][..], if self.east { 0.05 / EAST } else { 0.05 });
        let (skin, foot) = (building.skin[usize::from(self.east)], frame.foot);
        let (mut at, on) = self.place(&canvas.strip, pixels.start);
        for i in pixels {
            let here = at;
            at += on;
            let Some(left) = canvas.left(i) else { continue };
            let (u, z) = (here.x, here.y);
            let (below, corner) = (high - z, min(u, wide - u));
            let mut col = skin + foot * tables.fade(z * (1.0 / 15.0));
            let mut spark = V3::ZERO;
            if z > 4.6 && below > 3.6 && corner > 0.4 {
                let mut much = 1.0;
                for (far, from, to) in [(z, 4.6, 5.4), (below, 3.6, 4.4), (corner, 0.4, 1.2)] {
                    if far < to {
                        much *= smoothstep(from, to, far);
                    }
                }
                let (x, y) = (whole(u * over.x), whole(z * over.y));
                let pane = much * pane(shapes, x, y);
                if pane > 0.0 {
                    let window = self.window(windows, x >> 16, y >> 16);
                    col *= 1.0 - 0.35 * pane;
                    if window > 0 {
                        let hue = hues[window] * pane;
                        col += hue * dim;
                        spark = hue * (0.34 + 0.002 * window as f32);
                    }
                }
            }
            // Shops along the street.
            if z < 5.5 {
                let n = floor(u * (1.0 / 11.0));
                if hash2(v2(n, 7.0) + lot) >= 0.35 {
                    let gap = (u - (n + 0.5) * 11.0).abs();
                    spark += neon(s, hash2(v2(n, 3.0) + lot)) * (0.42 * smoothstep(0.6, -0.6, (z - 3.2).abs() - 1.7) * smoothstep(5.4, 4.4, gap));
                }
            }
            // Neon, up a corner and along the top, on one in five.
            if let Some(tube) = building.tube {
                let up = if high > 60.0 { corner + 0.3 + 2.0 * smoothstep(3.4, 1.4, below) } else { 9.0 };
                // (At the very top it goes over into the light on the roof, by
                // degrees.)
                spark += tube * (tables.tube(max(min((below - 2.6).abs(), up), 0.0)) + 0.075 * smoothstep(1.5, 0.0, below));
            }
            // Its near corner and its cornice are drawn in, a little lighter.
            let drawn = min(corner, below);
            if drawn < 1.3 {
                col += s.c[1] * (0.1 * smoothstep(1.0, 0.2, drawn));
                if below < 1.3 {
                    col = col.mix(s.c[1] * (0.3 + 0.07 * h.x), 0.8 * smoothstep(1.3, 0.0, below));
                }
            }
            let much = if self.firm.contains(&i) { left } else { left * building.cover(building.near - self.up, wide - here.x, here.y) };
            canvas.put(i, much, col, spark);
        }
    }
}

fn whole(v: f32) -> i32 {
    (v * ONE) as i32
}

/// The street, wherever it is still seen: a dark road between lit pavements,
/// a dashed line down it, and the cars.
fn street(s: &Stage, frame: &Frame, canvas: &mut Canvas) {
    let c = &s.c;
    let (y, half) = (canvas.strip.y, 0.5 / LEAN);
    let pale = c[2].mix(c[3], 0.2) * 0.02;
    for i in 0..canvas.left.len() {
        let Some(left) = canvas.left(i) else { continue };
        let x = canvas.strip.at(i) * half;
        let g = frame.from + v2(y + x, y - x);
        let block = (g * (1.0 / LOT)).floor();
        let m = g - block * LOT;
        let e = m.min(LOT - m);
        let side = min(e.x, e.y);
        let mut col = c[1] * (0.09 + 0.11 * smoothstep(0.7, -0.7, (side - WAY + 1.2).abs() - 0.7)) + pale * smoothstep(3.0, 9.0, side);
        let mut spark = V3::ZERO;
        // Those that go one way, and those that go the other.
        for j in 0..2 {
            let (mut off, run, mut road) = if j == 0 { (m.y, g.x, block.y) } else { (m.x, g.y, block.x) };
            if off > 0.5 * LOT {
                off -= LOT;
                road += 1.0;
            }
            let far = off.abs();
            if far > WAY {
                continue;
            }
            if far < 0.7 {
                let from = (frame.lot[j] * f64::from(LOT) / 9.0).fract() as f32;
                col += c[5] * (0.035 * smoothstep(0.7, 0.2, far) * step(0.5, fract(run / 9.0 + from)));
            }
            let Some(lanes) = frame.roads[j].get((road as i32 - frame.first) as usize) else { continue };
            let lane = &lanes[usize::from(off <= 0.0)];
            let along = run * (1.0 / 31.0) + lane.from;
            let n = floor(along);
            let o = hash2(v2((lane.first + f64::from(n)) as f32, lane.row));
            if o < 0.42 {
                continue;
            }
            let x = (along - n - 0.3 - 0.4 * o) * if off > 0.0 { 31.0 } else { -31.0 };
            let y = (far - 5.0).abs();
            let car = max(x.abs() - 3.6, y - 1.7);
            if car < 0.6 {
                col = col.mix(c[0].mix(neon(s, o), 0.05), smoothstep(0.6, -0.6, car));
            }
            if x > 1.6 {
                let ahead = x - 3.0;
                let beam = 0.13 * smoothstep(0.0, 2.0, ahead) * (-ahead / 5.0).fexp() * smoothstep(3.4, 1.0, y);
                spark += c[5] * (0.5 * smoothstep(1.7, 0.2, v2(x - 3.4, y - 1.2).length()) + beam);
            }
            spark += v3(1.0, 0.1, 0.06) * (0.46 * smoothstep(1.7, 0.2, v2(x + 3.6, y - 1.2).length()) + 0.05 * (-v2(x + 3.6, y).length() / 2.4).fexp());
        }
        canvas.put(i, left, col, spark);
    }
}
