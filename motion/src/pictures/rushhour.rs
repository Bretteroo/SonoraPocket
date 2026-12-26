// SPDX-License-Identifier: AGPL-3.0-only

//! Rush Hour: a city by night from straight above: blocks of roofs, with
//! their tanks, fans, gardens, and pools; the streets between them; and over
//! it all a highway of eight lanes on its way round the controller's wheel,
//! full of cars. A helicopter goes about with a searchlight, and low cloud
//! drifts between.
//!
//! The town and the roads move only with the wheel, so they are kept from one
//! frame to the next. With each row are kept the places where something goes
//! on: the lanes that cross it, lit windows, lamps, fans, and water. The cars
//! of each lane are laid out once a frame, and a pixel of a lane looks at the
//! one it is at and the one ahead.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The controller's wheel, off the screen to the right, how far from its
/// middle that of the highway is, and half how wide that is.
const WHEEL: V2 = v2(988.25, 263.75);
const MID: f32 = 706.0;
const HALF: f32 = 56.0;
/// From where to where its lanes go, each way from its middle, and how wide
/// each is.
const FIRST: f32 = 4.0;
const LANE: f32 = 12.6;
/// The road off it, which goes round this, so far out.
const RAMP: V2 = v2(170.0, 470.0);
const ROUND: f32 = 92.0;
/// The blocks of the town: how large each is, from the middle of one street
/// to the next, where one begins, and how they are turned.
const LOT: V2 = v2(104.0, 78.0);
const CORNER: V2 = v2(40.0, 10.0);
const TURNED: f32 = 0.21;
/// How far the town may move with the wheel before a row of it is worked out
/// again.
const SLACK: f32 = 0.25;

static TOWN: Keeper<Still> = Keeper::new();

struct Frame {
    town: Arc<Kept<Still>>,
    /// How far the wheel has moved it.
    slid: V2,
    blocks: Blocks,
    /// The cars: on the highway, by way and lane; on the streets, by the
    /// numbers `Blocks` has for them; and on the road off.
    highway: [[Lane; 4]; 2],
    streets: Vec<Lane>,
    ramp: Lane,
    /// How bright each red lamp is now; the first is all those that wink.
    lamps: Vec<f32>,
    /// How the light of a window has changed, by a number of its own.
    windows: [f32; 256],
    mist: Vec<OnceLock<Vec<f32>>>,
    copter: Copter,
    /// How much of the picture is left under what may lie at the right of it.
    hush: [Same; 2],
}

pub fn prepare(s: &Stage) -> Prep {
    let t = f64::from(s.time);
    let blocks = Blocks::new(s);
    let mut streets = Vec::with_capacity(blocks.streets());
    for across in [true, false] {
        for k in blocks.lines(across) {
            let id = (if across { k } else { k + 40 }) as f32;
            for side in [1.0, -1.0] {
                let way = if across { -side } else { side };
                let road = Road { way, lane: id * 2.0 + side, pace: 15.0 + 5.0 * hash1(id + 9.0), gap: 38.0, full: 0.46, size: 0.5, red: side < 0.0 };
                streets.push(Lane::new(&road, t, blocks.along(across)));
            }
        }
    }
    let (top, foot) = (s.to_sonora(0.0, 0.0).y, s.to_sonora(0.0, s.screen.1 as f32).y);
    let round = |y: f32| ((y - WHEEL.y) / (MID - HALF)).clamp(-1.0, 1.0).asin() * MID;
    let highway = [1.0, -1.0].map(|way: f32| {
        std::array::from_fn(|n| {
            let n = n as f32;
            let road = Road { way, lane: n + 5.0 * way + 11.0, pace: 56.0 - 7.0 * n, gap: 41.0, full: 0.86 - 0.05 * n, size: 1.0, red: way < 0.0 };
            Lane::new(&road, t, (round(top - 5.0) - 14.0, round(foot + 5.0) + 14.0))
        })
    });
    let off = Road { way: 1.0, lane: 71.0, pace: 31.0, gap: 41.0, full: 0.8, size: 1.0, red: true };
    let t = s.time;
    let winks = [0.8 * step(0.5, fract(t * 0.8))].into_iter();
    prepared(Frame {
        town: TOWN.take(s),
        slid: 0.05 * s.pan,
        highway,
        streets,
        ramp: Lane::new(&off, f64::from(t), (-3.2 * ROUND, 3.2 * ROUND)),
        lamps: winks.chain(blocks.all.iter().flat_map(|lot| lot.roofs.iter().map(|roof| 0.35 + 0.65 * smoothstep(0.3, 0.9, (t * 1.4 + 20.0 * roof.k.y).fsin())))).collect(),
        windows: std::array::from_fn(|n| (t * 0.7 + 40.0 * (n as f32 + 0.5) / 256.0).fsin()),
        blocks,
        mist: (0..s.screen.1 as usize / MIST + 2).map(|_| OnceLock::new()).collect(),
        copter: Copter::new(s),
        hush: Default::default(),
    })
}

// --- cars --------------------------------------------------------------------

/// A lane: which way its cars go, the number it goes by, how fast they are,
/// how far one is behind another, how many of them there are, how large they
/// are, and whether we see them from behind.
struct Road {
    way: f32,
    lane: f32,
    pace: f32,
    gap: f32,
    full: f32,
    size: f32,
    red: bool,
}

/// The cars in it now.
struct Lane {
    way: f32,
    /// Where the first of them has its place, along the lane the way they go,
    /// and one over how long that is.
    from: f32,
    over: f32,
    /// One over their size.
    fine: f32,
    red: bool,
    cars: Vec<Car>,
}

/// Where its middle is, from the first place on, and to the side, that in
/// cars; if there is one.
#[derive(Clone, Copy)]
struct Car {
    at: f32,
    off: f32,
    here: bool,
}

/// The light of the cars at a place, white and red, and how much of one is
/// there.
#[derive(Clone, Copy, Default)]
struct Shine {
    white: f32,
    red: f32,
    body: f32,
}

impl Lane {
    /// For what goes from one place along it to another.
    fn new(road: &Road, t: f64, (low, high): (f32, f32)) -> Lane {
        let gap = f64::from(road.gap);
        let from = 37.0 * f64::from(road.lane) - f64::from(road.pace) * t;
        let first = ((from + f64::from(min(low * road.way, high * road.way))) / gap).floor();
        let cars = (0..((high - low) / road.gap) as usize + 3).map(|n| {
            let h = hash22(v2((first + n as f64).rem_euclid(401.0) as f32, road.lane + 3.0));
            Car { at: (n as f32 + 0.3 + 0.4 * h.y) * road.gap, off: 1.1 * (h.x - 0.4), here: h.x <= road.full }
        });
        Lane { way: road.way, from: (from - first * gap) as f32, over: 1.0 / road.gap, fine: 1.0 / road.size, red: road.red, cars: cars.collect() }
    }

    /// What is at a place so far along, from the first car's on, and so far
    /// to the side, that in cars.
    #[inline(always)]
    fn at(&self, tables: &Tables, at: f32, side: f32) -> Shine {
        let mut shine = Shine::default();
        let n = (at * self.over) as usize;
        let Some([car, next]) = self.cars.get(n..n + 2) else { return shine };
        let mut trail = 0.0;
        // The one ahead has a long tail of light.
        if next.here {
            let much = tables.lamp(side - next.off);
            if much > 0.0 {
                trail = much * tables.fade((next.at - at) * self.fine - 6.0);
            }
        }
        if car.here {
            let (x, y) = ((at - car.at) * self.fine, side - car.off);
            let wide = y.abs();
            if x < -4.0 {
                let much = tables.lamp(y);
                if x < -6.0 && much > 0.0 {
                    trail += much * tables.fade(-x - 6.0);
                }
                let from = v2((x + 6.4) * 0.8, (wide - 2.2).abs());
                if from.x > -1.8 && from.y < 1.8 {
                    shine.red = if self.red { 1.0 } else { 0.3 } * smoothstep(1.8, 0.4, from.length());
                }
            } else if x > 4.0 {
                let from = v2(x - 6.4, (wide - 2.2).abs());
                if from.x < 1.7 && from.y < 1.7 {
                    shine.white = if self.red { 0.5 } else { 1.0 } * smoothstep(1.7, 0.3, from.length());
                }
                let cone = x - 6.6;
                if cone > 0.0 && wide < 3.0 + 0.1 * cone {
                    shine.white += if self.red { 0.17 } else { 0.62 } * tables.fade(cone * (23.0 / 19.0)) * smoothstep(3.0 + 0.1 * cone, 0.6, wide);
                }
            }
            if x.abs() < 7.5 && wide < 3.9 {
                shine.body = smoothstep(0.7, -0.7, boxed(v2(x, y), v2(6.8, 3.2), 2.2));
            }
        }
        if self.red { shine.red += 0.85 * trail } else { shine.white += 0.17 * trail }
        shine
    }
}

/// What all cars have in common: how the light of a pair of lamps falls off
/// to the side, 32 to a car's own measure, and along behind them, 4 to one.
struct Tables {
    lamp: [f32; 128],
    fade: [f32; 768],
}

impl Tables {
    fn get() -> &'static Tables {
        static KEPT: OnceLock<Tables> = OnceLock::new();
        KEPT.get_or_init(|| Tables {
            lamp: std::array::from_fn(|n| smoothstep(1.5, 0.3, ((n as f32 + 0.5) / 32.0 - 2.2).abs())),
            fade: std::array::from_fn(|n| (-(n as f32 + 0.5) / 4.0 / 23.0).exp()),
        })
    }

    #[inline(always)]
    fn lamp(&self, side: f32) -> f32 {
        self.lamp[((side.abs() * 32.0) as usize).min(127)]
    }

    #[inline(always)]
    fn fade(&self, far: f32) -> f32 {
        self.fade[((far * 4.0) as usize).min(767)]
    }
}

/// How far outside of a box with round corners a place is.
#[inline(always)]
fn boxed(p: V2, half: V2, r: f32) -> f32 {
    let d = p.abs() - half + r;
    let far = if d.x > 0.0 && d.y > 0.0 { d.length() } else { max(d.x, d.y) };
    far - r
}

// --- the town, as it stays ---------------------------------------------------

/// A row of the town and its roads without what goes on there, and where
/// something does.
struct Still {
    /// How light it is, in the color of stone, and the lamplight on it.
    stone: Vec<f32>,
    lit: Vec<V3>,
    /// The streets' lanes that cross it, and how much is seen of each pixel
    /// of those that lie under something.
    lanes: Vec<Crossing>,
    seen: Vec<f32>,
    bends: Vec<Bend>,
    windows: Vec<Window>,
    lamps: Vec<Lamp>,
    fans: Vec<Fan>,
    water: Vec<Water>,
}

/// Where a lane of a street crosses the row: how far along the street that
/// begins, and how far to the side of the lane. `seen` is where the numbers
/// for it begin, if it has any.
struct Crossing {
    pixels: Range<u16>,
    lane: u16,
    along: f32,
    side: f32,
    seen: Option<u32>,
}

/// A pixel of the road off the highway: how far along that is, how far to the
/// side, and how much of it is there.
struct Bend {
    pixel: u16,
    along: f32,
    side: f32,
    much: f32,
}

struct Window {
    pixel: u16,
    phase: u8,
    light: V3,
}

struct Lamp {
    pixel: u16,
    which: u16,
    much: f32,
}

struct Fan {
    pixel: u16,
    turn: f32,
    far: f32,
    much: f32,
}

struct Water {
    pixel: u16,
    at: V2,
    much: f32,
    dark: f32,
}

/// The blocks that may come into the picture.
struct Blocks {
    from: (i32, i32),
    many: (usize, usize),
    all: Vec<Lot>,
}

struct Lot {
    cut: V2,
    roofs: [Roof; 4],
}

/// One of the houses of a block.
struct Roof {
    /// Its middle, from that of the block, and half its sides.
    mid: V2,
    half: V2,
    /// Its own two numbers, how far it leans away from under us, and what is
    /// on it.
    k: V2,
    tall: f32,
    top: Top,
}

#[derive(Clone, Copy, PartialEq)]
enum Top {
    Bare,
    Tank,
    Fan,
    Pool,
    Pad,
}

fn grid(q: V2) -> V2 {
    turn(q - CORNER, TURNED)
}

impl Blocks {
    fn new(s: &Stage) -> Blocks {
        let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
        let corners = [low, v2(high.x, low.y), v2(low.x, high.y), high].map(|p| grid(p) / LOT);
        let (from, to) = corners.iter().fold((corners[0], corners[0]), |(a, b), p| (a.min(*p), b.max(*p)));
        // (With one more all round, as the wheel moves it a little.)
        let from = (floor(from.x) as i32 - 1, floor(from.y) as i32 - 1);
        let many = ((floor(to.x) as i32 + 2 - from.0) as usize, (floor(to.y) as i32 + 2 - from.1) as usize);
        let all = (0..many.0 * many.1).map(|n| Lot::new(v2((from.0 + (n % many.0) as i32) as f32, (from.1 + (n / many.0) as i32) as f32)));
        Blocks { from, many, all: all.collect() }
    }

    /// The streets that go across, or down, by number.
    fn lines(&self, across: bool) -> Range<i32> {
        if across { self.from.1..self.from.1 + self.many.1 as i32 + 1 } else { self.from.0..self.from.0 + self.many.0 as i32 + 1 }
    }

    fn streets(&self) -> usize {
        2 * (self.many.0 + self.many.1 + 2)
    }

    /// From where to where such a street goes.
    fn along(&self, across: bool) -> (f32, f32) {
        let lines = self.lines(!across);
        let wide = if across { LOT.x } else { LOT.y };
        (lines.start as f32 * wide, lines.end as f32 * wide)
    }

    /// Which lane it is on such a street, on that side of its middle.
    fn lane(&self, across: bool, k: i32, right: bool) -> usize {
        let n = if across { k - self.from.1 } else { k - self.from.0 + self.many.1 as i32 + 1 };
        2 * n.max(0) as usize + usize::from(!right)
    }

    fn lot(&self, x: i32, y: i32) -> usize {
        let (x, y) = ((x - self.from.0).clamp(0, self.many.0 as i32 - 1), (y - self.from.1).clamp(0, self.many.1 as i32 - 1));
        y as usize * self.many.0 + x as usize
    }
}

impl Lot {
    /// Four houses to a block, or two, or one.
    fn new(c: V2) -> Lot {
        let h = hash22(c + 7.0);
        let cut = v2(if h.x < 0.62 { (h.y - 0.5) * 26.0 } else { 99.0 }, if h.y < 0.6 { (h.x - 0.5) * 20.0 } else { 99.0 });
        let roofs = std::array::from_fn(|n| {
            let id = v2((n % 2) as f32, (n / 2) as f32);
            let edge = LOT * 0.5 - 9.0;
            let low = v2(if id.x > 0.0 { cut.x } else { -edge.x }, if id.y > 0.0 { cut.y } else { -edge.y });
            let high = v2(if id.x > 0.0 { edge.x } else { min(cut.x, edge.x) }, if id.y > 0.0 { edge.y } else { min(cut.y, edge.y) });
            let half = 0.5 * (high - low) - 1.6;
            let k = hash22(c * 3.0 + id + 19.0);
            let kind = fract(k.x * 7.0 + k.y * 3.0);
            let least = min(half.x, half.y);
            let top = match kind {
                k if k < 0.24 => Top::Tank,
                k if k < 0.5 => Top::Fan,
                k if k < 0.68 && least > 11.0 => Top::Pool,
                k if k > 0.95 && least > 12.0 => Top::Pad,
                _ => Top::Bare,
            };
            Roof { mid: 0.5 * (low + high), half, k, tall: 0.012 + 0.07 * k.x * k.x, top }
        });
        Lot { cut, roofs }
    }
}

/// Work out a row of it.
fn still(s: &Stage, frame: &Frame, strip: &Strip) -> Still {
    let many = strip.col.len();
    let step = strip.step;
    let place = v2(strip.x, strip.y) + frame.slid;
    let (mut wet, mut far) = (vec![0.0; many], vec![0.0; many]);
    along::soft(3, place * 0.03, v2(step * 0.03, 0.0), &mut wet);
    along::far(place - WHEEL, v2(step, 0.0), &mut far);
    let mut row = Still {
        stone: Vec::with_capacity(many),
        lit: Vec::with_capacity(many),
        lanes: Vec::new(),
        seen: Vec::new(),
        bends: Vec::new(),
        windows: Vec::new(),
        lamps: Vec::new(),
        fans: Vec::new(),
        water: Vec::new(),
    };
    let (from, on) = (grid(place), turn(v2(step, 0.0), TURNED));
    for i in 0..many {
        let q = v2(place.x + i as f32 * step, place.y);
        let wet = wet[i];
        let v = far[i] - MID;
        let over = v.abs() - HALF;
        let high = smoothstep(0.8, -0.8, over);
        let (mut stone, mut lit) = (0.0, V3::ZERO);
        let tar = 0.05 + 0.05 * wet;
        if high < 1.0 {
            // How much of the town is seen: the highway lies over it, and its
            // shade; and so does the road off.
            let shade = (v - 5.0).abs() - HALF;
            let mut open = 1.0 - 0.7 * smoothstep(20.0, -2.0, shade);
            let mut ramp = 0.0;
            let mut bend = V2::ZERO;
            if over > 0.0 && v > 0.0 {
                let f = q - RAMP;
                let side = f.length() - ROUND;
                if side.abs() < 12.0 {
                    ramp = smoothstep(0.8, -0.8, side.abs() - 11.0);
                    bend = v2((-f.x).fatan2(-f.y) * ROUND, side);
                }
            }
            let dark = 1.0 - 0.75 * smoothstep(22.0, -2.0, shade);
            if ramp < 1.0 {
                (stone, lit) = town(s, frame, &mut row, i, q, from + on * i as f32, tar, open * (1.0 - ramp) * (1.0 - high));
            }
            stone *= dark;
            lit *= open;
            if ramp > 0.0 {
                open = ramp * (1.0 - high);
                stone = mix(stone, tar * 1.5, ramp);
                lit = lit.mix(s.c[3] * 0.02 + s.c[1] * (0.12 * smoothstep(2.0, 0.6, (bend.y.abs() - 9.0).abs())), ramp);
                if bend.y.abs() < 6.5 && open > 0.0 {
                    row.bends.push(Bend { pixel: i as u16, along: bend.x, side: bend.y, much: open });
                }
            }
        }
        if over < 1.0 {
            let light = highway(s, (q.y - WHEEL.y).fatan2(WHEEL.x - q.x) * MID, v);
            stone = mix(stone, 0.06 + 0.06 * wet, high);
            lit = lit.mix(light, high) + s.c[1] * (0.1 * smoothstep(1.6, 0.4, (over + 0.8).abs()));
        }
        row.stone.push(stone);
        row.lit.push(lit);
    }
    row
}

/// The light of the highway: a wall to each side, four lanes, a rail, and
/// four lanes.
fn highway(s: &Stage, along: f32, v: f32) -> V3 {
    let c = &s.c;
    let w = v.abs();
    let mut lit = c[3] * (0.01 * (0.5 + 0.8 * noise(v2(along * 0.02, v * 0.6))));
    let mark = (modf(w - 4.0 + 6.3, LANE) - 6.3).abs();
    if w > 10.0 && w < 50.0 && fract(along * (1.0 / 21.0)) >= 0.5 {
        lit += c[1] * (0.07 * smoothstep(0.9, 0.2, mark));
    }
    lit += c[1] * (0.14 * smoothstep(0.9, 0.2, (w - 54.4).abs())) + c[3] * (0.2 * smoothstep(1.0, 0.2, (w - 4.0).abs()));
    // Lamps down the middle, two heads to a post.
    let post = (fract(along * (1.0 / 92.0)) - 0.5) * 92.0;
    lit + c[3] * (0.11 * (-v2(post, w - 15.0).length() / 21.0).fexp() + 0.9 * smoothstep(2.1, 0.7, v2(post, w - 6.0).length()))
}

/// What of the town is at a pixel: how light it is and the lamplight there.
/// What goes on there is put down in the row.
#[allow(clippy::too_many_arguments)]
fn town(s: &Stage, frame: &Frame, row: &mut Still, i: usize, q: V2, g: V2, tar: f32, open: f32) -> (f32, V3) {
    let c = &s.c;
    let u = g / LOT;
    let block = u.floor();
    let e = (u - block - 0.5) * LOT;
    let edge = LOT * 0.5 - e.abs();
    let road = 9.0 - min(edge.x, edge.y);
    let pixel = i as u16;

    if road > -3.0 && open > 0.0 {
        // Who may be on it.
        let across = edge.y < edge.x;
        let k = if across { floor(u.y + 0.5) } else { floor(u.x + 0.5) };
        let off = if across { g.y - k * LOT.y } else { g.x - k * LOT.x };
        if off.abs() < 8.6 {
            let lane = frame.blocks.lane(across, k as i32, off > 0.0) as u16;
            let goes_on = row.lanes.last().is_some_and(|last| last.lane == lane && last.pixels.end == pixel);
            if !goes_on {
                row.lanes.push(Crossing { pixels: pixel..pixel, lane, along: if across { g.x } else { g.y }, side: if off > 0.0 { off - 4.0 } else { off + 4.0 }, seen: None });
            }
            let last = row.lanes.last_mut().unwrap();
            last.pixels.end = pixel + 1;
            let seen = open * smoothstep(9.0, 7.0, off.abs());
            if seen < 1.0 || last.seen.is_some() {
                // (Up to here all of it was seen.)
                let from = *last.seen.get_or_insert(row.seen.len() as u32) as usize;
                row.seen.resize(from + last.pixels.len() - 1, 1.0);
                row.seen.push(seen);
            }
        }
    }

    // The roofs.
    let (mut stone, mut lit) = (tar, V3::ZERO);
    let mut cover = 0.0;
    let mut inside = false;
    let (mut top, mut light, mut lamp) = (0.0, V3::ZERO, V3::ZERO);
    if road < 0.0 {
        let n = frame.blocks.lot(block.x as i32, block.y as i32);
        let lot = &frame.blocks.all[n];
        let which = usize::from(e.x >= lot.cut.x) + 2 * usize::from(e.y >= lot.cut.y);
        let roof = &lot.roofs[which];
        let k = roof.k;
        let b = e - roof.mid;
        // Taller ones lean away from under us, a little, and you see a side,
        // all windows.
        let bt = b - turn(((q - v2(400.0, 225.0)) * roof.tall).clamp(-19.0, 19.0), TURNED);
        let rim = boxed(bt, roof.half - 0.6 - 1.5 * k.x, 1.0);
        let foot = boxed(b, roof.half, 1.0);
        cover = smoothstep(0.7, -0.7, rim);
        inside = foot < 0.0;
        if inside {
            stone = 0.09;
            lit = c[3] * 0.03;
            if cover < 1.0 {
                let w = v2(b.x + b.y, foot) / v2(4.2, 3.4);
                let at = w.floor();
                let wh = hash22(at + 40.0 * k);
                if wh.x >= 0.44 {
                    let pane = 0.36 * smoothstep(0.42, 0.26, (w.x - at.x - 0.5).abs()) * smoothstep(0.46, 0.3, (w.y - at.y - 0.5).abs());
                    if pane > 0.0 {
                        let light = c[3].mix(c[1], wh.y) * pane;
                        lit += light * 0.8;
                        if open > 0.0 {
                            row.windows.push(Window { pixel, phase: (wh.x * 256.0) as u8, light: light * (0.2 * (1.0 - cover) * open) });
                        }
                    }
                }
            }
        }
        if cover > 0.0 {
            top = (0.12 + 0.12 * k.y + 0.8 * (tar - 0.05)) * (0.86 + 0.24 * smoothstep(-2.6, -1.0, rim));
            light = c[4] * (0.05 + 0.06 * k.y) + c[3] * (0.03 * smoothstep(-2.4, 0.0, rim));
            let open = open * cover;
            match roof.top {
                Top::Bare => {}
                Top::Tank => {
                    let at = bt - 0.3 * roof.half;
                    let tank = smoothstep(0.7, -0.7, at.length() - 5.4);
                    if tank > 0.0 {
                        top = mix(top, 0.3, tank);
                        light = light.mix(c[4] * if at.x >= 0.0 { 0.22 } else { 0.12 }, tank);
                    }
                }
                Top::Fan => {
                    let f = bt + 0.25 * roof.half;
                    top = mix(top, 0.24, smoothstep(0.7, -0.7, boxed(f, s2(6.4), 1.0)));
                    let far = f.length();
                    if far < 5.3 && open > 0.0 {
                        row.fans.push(Fan { pixel, turn: f.y.fatan2(f.x) * 1.5, far, much: (0.37 - 0.06 * k.y) * open });
                    }
                }
                Top::Pool => {
                    let edge = boxed(bt, (roof.half * 0.5).min(v2(17.0, 8.0)), 2.0);
                    let pool = smoothstep(0.7, -0.7, edge);
                    light = (light + c[5] * (0.14 * (-max(edge, 0.0) / 5.0).fexp())).mix(c[5] * 0.42, pool);
                    if pool > 0.0 {
                        top *= 1.0 - pool;
                        let shade = open / max(cover, 1e-3);
                        row.water.push(Water { pixel, at: bt * 0.42, much: 0.34 * pool * open, dark: 0.06 * pool * cover * shade });
                    }
                }
                Top::Pad => {
                    let o = bt.length();
                    let ab = bt.abs();
                    let sign = min((o - 9.4).abs() - 0.8, max(min((ab.x - 3.0).abs() - 0.9, max(ab.y - 0.9, ab.x - 3.0)), ab.y - 4.6));
                    light = light.mix(c[1] * 0.42, smoothstep(0.6, -0.6, sign));
                    let a = (floor(bt.y.fatan2(bt.x) / TAU * 8.0) + 0.5) / 8.0 * TAU;
                    let much = smoothstep(1.5, 0.4, bt.distance(11.6 * v2(a.fcos(), a.fsin())));
                    if much > 0.0 && open > 0.0 {
                        row.lamps.push(Lamp { pixel, which: 0, much: much * open });
                    }
                }
            }
        }
        // Something red on the tallest, for airplanes.
        if k.x > 0.72 && open > 0.0 {
            let far = bt.length();
            let much = open * (0.7 * smoothstep(1.9, 0.5, far) + 0.1 * (-far / 6.0).fexp());
            if much > 0.000_3 {
                row.lamps.push(Lamp { pixel, which: (4 * n + which + 1) as u16, much });
            }
        }
    }
    if cover < 1.0 && !inside && road > -14.0 {
        // Lamps at the corners and halfway; each has its own piece of the
        // street.
        let pool = min(v2(((e.x.abs() - 26.0).abs() - 26.0).abs(), edge.y - 11.0).length(), v2(edge.x - 11.0, e.y).length());
        lamp = c[3] * ((0.15 * (-pool / 8.0).fexp() + 0.5 * smoothstep(1.4, 0.4, pool)) * smoothstep(-14.0, 2.0, road) + 0.02 * smoothstep(-4.0, 3.0, road));
    }
    if !inside {
        lit = lamp;
    }
    (mix(stone, top, cover), lit.mix(light, cover))
}

// --- a row -------------------------------------------------------------------

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let kept = frame.town.row_at([strip.y, strip.x, strip.step], 1, [frame.slid.x, frame.slid.y], SLACK, |all| all.push(still(s, frame, &strip)));
    let still = &kept[0];
    let c = &s.c;
    for ((col, spark), (stone, lit)) in strip.col.iter_mut().zip(&mut strip.spark).zip(still.stone.iter().zip(&still.lit)) {
        *col = c[4] * *stone;
        *spark = *lit;
    }
    goes_on(s, frame, still, &mut strip);
    traffic(s, frame, &mut strip);
    frame.copter.paint(s, &mut strip);
    mist(s, frame, &mut strip);
    let more = 1.0 + 0.25 * s.mv[3];
    if more != 1.0 {
        for spark in &mut strip.spark {
            *spark *= more;
        }
    }
    let hush = 0.66 * (1.0 - s.page[0]);
    if hush > 0.0 {
        let quiet = |much: f32| move |x: f32| 1.0 - much * smoothstep(340.0, 470.0, x);
        let (col, spark) = (frame.hush[0].along(&strip, quiet(0.8 * hush)), frame.hush[1].along(&strip, quiet(hush)));
        let right = strip.from(340.0)..;
        along::times(&mut strip.col[right.clone()], &col[right.clone()]);
        along::times(&mut strip.spark[right.clone()], &spark[right]);
    }
    strip.finish(s, row);
}

/// What goes on in the town.
fn goes_on(s: &Stage, frame: &Frame, still: &Still, strip: &mut Strip) {
    let c = &s.c;
    let t = s.time;
    let tables = Tables::get();
    for window in &still.windows {
        strip.spark[window.pixel as usize] += window.light * frame.windows[window.phase as usize];
    }
    for lamp in &still.lamps {
        strip.spark[lamp.pixel as usize] += c[2] * (lamp.much * frame.lamps[lamp.which as usize]);
    }
    for fan in &still.fans {
        let blade = max(fan.far - 4.6, (fan.turn + t * 9.0).fsin().abs() * fan.far - 1.2);
        strip.spark[fan.pixel as usize] += c[4] * (fan.much * smoothstep(0.7, -0.7, blade));
    }
    for water in &still.water {
        let i = water.pixel as usize;
        strip.spark[i] += c[5] * (water.much * smoothstep(0.5, 0.75, noise(water.at + v2(0.6 * t, 0.2 * t))));
        strip.col[i] += c[5] * water.dark;
    }
    let on = turn(v2(strip.step, 0.0), TURNED);
    let across = 2 * (frame.blocks.many.1 + 1);
    for crossing in &still.lanes {
        let lane = &frame.streets[crossing.lane as usize];
        let (along, aside) = if (crossing.lane as usize) < across { (on.x, on.y) } else { (on.y, on.x) };
        let mut at = crossing.along * lane.way + lane.from;
        let mut side = crossing.side * lane.fine;
        let (along, aside) = (along * lane.way, aside * lane.fine);
        for (n, i) in (crossing.pixels.start as usize..crossing.pixels.end as usize).enumerate() {
            if side.abs() < 7.7 {
                let shine = lane.at(tables, at, side);
                let seen = crossing.seen.map_or(1.0, |from| still.seen[from as usize + n]);
                let light = c[1] * (0.62 * seen * shine.white) + c[2] * (0.62 * seen * shine.red);
                strip.spark[i] = strip.spark[i] * (1.0 - 0.6 * shine.body) + light;
            }
            at += along;
            side += aside;
        }
    }
    for bend in &still.bends {
        let lane = &frame.ramp;
        let shine = lane.at(tables, bend.along + lane.from, bend.side);
        let spark = &mut strip.spark[bend.pixel as usize];
        *spark = *spark * (1.0 - 0.7 * shine.body * bend.much) + (c[1] * shine.white + c[2] * shine.red) * bend.much;
    }
}

/// The cars on the highway. A lane is as good as straight where a row crosses
/// it.
fn traffic(s: &Stage, frame: &Frame, strip: &mut Strip) {
    let c = &s.c;
    let tables = Tables::get();
    let down = strip.y + frame.slid.y - WHEEL.y;
    // Where the edge of a lane is across, and how far along the highway.
    let edge = |far: f32| {
        let across = (far * far - down * down).sqrt();
        (WHEEL.x - across - frame.slid.x, down.fatan2(across) * MID)
    };
    for (way, lanes) in [1.0, -1.0].into_iter().zip(&frame.highway) {
        let mut near = edge(MID + way * FIRST);
        let wet = if way > 0.0 { c[1] * 0.05 } else { c[2] * 0.16 };
        for (n, lane) in lanes.iter().enumerate() {
            let next = edge(MID + way * (FIRST + (n + 1) as f32 * LANE));
            // From left to right.
            let (from, to) = if way > 0.0 { (next, near) } else { (near, next) };
            near = next;
            let pixels = strip.within(from.0, to.0);
            if pixels.is_empty() {
                continue;
            }
            // It moves in lumps: quick, and then for no reason not.
            let at = |along: f32| along * way + 13.0 * (along * 0.012 * way - 0.5 * s.time + n as f32).fsin() + lane.from;
            let over = 1.0 / (to.0 - from.0);
            let on = strip.step * over;
            let part = (strip.at(pixels.start) - from.0) * over;
            let (first, last) = (at(from.1), at(to.1));
            let mut place = first + (last - first) * part;
            let mut side = (0.5 - part) * LANE * way;
            let (along, aside) = ((last - first) * on, -LANE * way * on);
            // And, long, on the wet: where they have all just been.
            let wet = wet * noise(v2(0.5 * (from.1 + to.1) * 0.03 - way * 1.7 * s.time, n as f32 * 7.0 + 3.0 * way));
            for i in pixels {
                let shine = lane.at(tables, place, side);
                let light = c[1] * shine.white + c[2] * shine.red + wet * tables.lamp(side);
                if shine.body > 0.0 {
                    strip.col[i] = strip.col[i].mix(c[4] * 0.05, shine.body);
                    strip.spark[i] = strip.spark[i].mix(c[4] * 0.02, shine.body);
                }
                strip.spark[i] += light;
                place += along;
                side += aside;
            }
        }
    }
}

/// The traffic, from the air: there it is, and there is its light, looking.
struct Copter {
    at: V2,
    way: V2,
    look: V2,
    lit: V3,
    wink: f32,
}

impl Copter {
    fn new(s: &Stage) -> Copter {
        let t = s.time;
        let a = t * 0.071;
        let at = v2(420.0 + 330.0 * a.fsin(), 220.0 + 150.0 * (1.7 * a + 1.0).fsin());
        let way = v2(330.0 * a.fcos(), 255.0 * (1.7 * a + 1.0).fcos()).normalize();
        let look = at + 74.0 * way + v2(30.0 * (t * 0.7).fsin(), 24.0 * (t * 0.93).fsin());
        Copter { at: at - 0.16 * s.pan, way, look: look - 0.05 * s.pan, lit: s.c[1] * 0.05, wink: step(0.62, fract(t * 1.1)) }
    }

    fn paint(&self, s: &Stage, strip: &mut Strip) {
        let c = &s.c;
        let y = strip.y - self.look.y;
        if y.abs() < 32.0 {
            let half = (32.0 * 32.0 - y * y).sqrt();
            for i in strip.within(self.look.x - half, self.look.x + half) {
                let beam = smoothstep(32.0, 19.0, v2(strip.at(i) - self.look.x, y).length());
                strip.spark[i] += (self.lit + strip.col[i] * 1.5) * beam;
            }
        }
        let y = strip.y - self.at.y;
        let half = 1800.0 - y * y;
        if half <= 0.0 {
            return;
        }
        let half = half.sqrt();
        for i in strip.within(self.at.x - half, self.at.x + half) {
            let m = v2(strip.at(i) - self.at.x, y);
            let m = v2(m.dot(self.way), m.dot(v2(-self.way.y, self.way.x)));
            let hub = m - v2(1.0, 0.0);
            let far = hub.length();
            let body = min(v2(m.x / 1.7, m.y).length() - 6.4, max(m.y.abs() - 1.5 - 0.05 * (m.x + 28.0), (m.x + 16.0).abs() - 13.0));
            let body = smoothstep(0.7, -0.7, min(body, max((m.x + 28.0).abs() - 1.4, m.y.abs() - 5.0)));
            let (col, spark) = (&mut strip.col[i], &mut strip.spark[i]);
            if body > 0.0 {
                *col = col.mix(c[4] * 0.14, body);
                *spark = spark.mix(c[4] * (0.14 + 0.2 * smoothstep(0.0, 6.0, m.x)), body);
            }
            let disc = smoothstep(0.7, -0.7, far - 24.0);
            if disc > 0.0 {
                let blade = (hub.y.fatan2(hub.x) + 25.0 * s.time).fsin().abs() * far;
                *spark += c[4] * (0.24 * disc * (0.35 + 0.8 * smoothstep(3.0, 0.0, blade)));
            }
            let tail = (m + v2(29.0, 0.0)).length();
            *spark += c[2] * ((smoothstep(1.9, 0.6, tail) + 0.2 * (-tail / 6.0).fexp()) * self.wink);
            *spark += v3(0.4, 1.0, 0.5) * smoothstep(1.6, 0.5, (m - v2(2.0, 6.6)).length()) + c[2] * smoothstep(1.6, 0.5, (m - v2(2.0, -6.6)).length());
        }
    }
}

/// How many rows, and pixels of a row, there are from one place where the
/// cloud is worked out to the next.
const MIST: usize = 4;

/// Cloud, low, between us and all of it.
fn mist(s: &Stage, frame: &Frame, strip: &mut Strip) {
    let many = strip.col.len();
    let step = strip.step;
    let top = s.to_sonora(0.0, 0.0).y;
    let row = ((strip.y - top) / step) as usize;
    let line = |n: usize| {
        frame.mist[n].get_or_init(|| {
            let place = v2(strip.x, top + ((n * MIST) as f32 + 0.5) * step) * 0.004_6 + v2(0.017 * s.time, 0.006 * s.time) + s.own(4.0);
            let mut line = vec![0.0; many.div_ceil(MIST) + 1];
            along::soft(5, place, v2(MIST as f32 * step * 0.004_6, 0.0), &mut line);
            line
        })
    };
    let (upper, lower) = (line(row / MIST), line(row / MIST + 1));
    let part = (row % MIST) as f32 / MIST as f32;
    let at = |n: usize| smoothstep(0.5, 0.86, mix(upper[n], lower[n], part));
    let (color, light) = (s.c[4] * (0.13 * 0.5), s.c[3].mix(s.c[4], 0.55) * 0.055);
    let mut now = at(0);
    for (n, (col, spark)) in strip.col.chunks_mut(MIST).zip(strip.spark.chunks_mut(MIST)).enumerate() {
        let next = at(n + 1);
        if now > 0.0 || next > 0.0 {
            let on = (next - now) * (1.0 / MIST as f32);
            let mut veil = now;
            for (col, spark) in col.iter_mut().zip(spark) {
                *col = *col * (1.0 - 0.5 * veil) + color * veil;
                *spark = *spark * (1.0 - 0.55 * veil) + light * veil;
                veil += on;
            }
        }
        now = next;
    }
}
