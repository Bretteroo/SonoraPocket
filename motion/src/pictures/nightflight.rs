// SPDX-License-Identifier: AGPL-3.0-only

//! Night Flight: a great city from the window of an airplane coming in over
//! it: streets and avenues with their lamps and cars, a motorway, a river,
//! parks, and towers with their windows lit, as far as the haze lets one see;
//! cloud between, and the wing with its light.
//!
//! Sonora follows a line of sight from every point down through the town,
//! block by block. Here the towers in sight are found once a frame, nearest
//! first, with the straight lines that bound them on the screen, and each row
//! paints the walls and roofs it crosses, each only where it is. The ground is
//! worked out where one still sees past them, a run of pixels at a time: along
//! one, a row goes straight over the town in even steps, and how far off it is
//! hardly changes. Where something is goes in whole numbers, 65536 to a block,
//! and so does how much there is of each color, 16384 to one: this kind of
//! processor is quicker with those than with fractions. What is soft (haze,
//! the glow of the far streets, cloud) is worked out at a few places and lies
//! evenly between.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along::{self, Inks};
use crate::glsl::*;
use crate::paint::{Bands, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// All of the town is measured in blocks: a street runs along every whole
/// number, either way. How high up we are, how far off the last towers are
/// and the last that are seen as high as they are, and the lens.
const UP: f32 = 8.6;
const LAST: f32 = 58.0;
const WHOLE: f32 = 34.0;
const LENS: f32 = 560.0;
/// The tallest that is looked for.
const TALL: f32 = 3.1;
/// The way we fly.
const WAY: V2 = v2(0.407_696_46, 0.913_122_1);
/// From how far off there is nothing more to see but haze.
const HAZE: f32 = 480.0;
/// The green of a park (so many times as light as it is to be, as there is
/// little of it).
const PARK: V3 = v3(0.004, 0.012, 0.009);
const GREEN: f32 = 32.0;
/// How many pixels there are in a run.
const RUN: usize = 16;
/// Less than this to be seen of something is nothing.
const NONE: f32 = 0.006;
/// How many there are to a block, in whole numbers.
const ONE: f32 = 65_536.0;

const fn whole(v: f32) -> i32 {
    (v * ONE) as i32
}

/// Of what is a part of one, and of how much there is of a color, there are
/// so many to one.
const ALL: i32 = 16_384;

const fn part(v: f32) -> i32 {
    (v * ALL as f32) as i32
}

/// So much of something.
#[inline(always)]
fn of(all: i32, much: i32) -> i32 {
    (all * much) >> 14
}

/// The same for what is kept in sixteen bits.
#[inline(always)]
fn less(all: i16, much: i16) -> i16 {
    ((i32::from(all) * i32::from(much)) >> 14) as i16
}

/// `smoothstep`, given how far between its two ends something is.
#[inline(always)]
fn eased(v: i32) -> i32 {
    let v = v.clamp(0, ALL);
    of(of(v, v), 3 * ALL - 2 * v)
}

// --- what is worked out once a frame -----------------------------------------

struct Frame {
    /// How the wings lean, as a cosine and a sine; what is in the middle of
    /// the lens; and how far across the screen what is upright goes for each
    /// step down.
    lean: V2,
    slid: V2,
    upright: f32,
    /// Which way we look.
    look: V2,
    yaw: f32,
    /// The block we are over, and where over it.
    block: [f64; 2],
    here: V2,
    streets: [Vec<Street>; 2],
    /// The winding of the river and the motorway, from `-WINDS` up; and where
    /// their straight lines begin.
    winds: Vec<V2>,
    straight: V2,
    /// The cars on the motorway, by side and lane: how far on they have come,
    /// in whole cars and the rest.
    lanes: [[(f32, f32); 5]; 2],
    parks: Parks,
    /// The soft patterns on the ground: how many of each there are to a block,
    /// both ways, and where in it our block begins; and that one all by itself
    /// that the parks go by, as `along::noise_each` wants it.
    fields: [(V2, V2); 6],
    greens: [u32; 2],
    /// The colors of the ground, of what shines on it, and of the water and
    /// the red side of the motorway.
    inks: [Inks; 3],
    towers: Vec<Tower>,
    bands: Bands,
    /// The light in some of the windows, and what all those of a wall come to
    /// from where they can't be told apart, dim and lit: walls that run up the
    /// town, and the others.
    warm: V3,
    windows: [(V3, V3); 2],
    sky: Vec<V3>,
    clouds: [Vec<OnceLock<Vec<f32>>>; 2],
    blink: f32,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // It flies straight for a while, and then turns a little, one way or the
    // other, and leans as it does.
    const LEG: f32 = 17.0;
    let leg = floor(t / LEG);
    let k = clamp((t / LEG - leg - 0.3) / 0.6, 0.0, 1.0);
    let odd = 0.2 * (modf(leg, 2.0) * 2.0 - 1.0);
    let was = 0.62 * (hash1(leg + 3.0) - 0.5) + odd;
    let will = 0.62 * (hash1(leg + 4.0) - 0.5) - odd;
    let yaw = mix(was, will, k * k * k * (k * (k * 6.0 - 15.0) + 10.0));
    let bank = (will - was) * k * k * (1.0 - k) * (1.0 - k) * 16.0 * 0.17 + 0.008 * (0.5 * t).fsin();
    let (lean, look) = (bank.fsin_cos(), (yaw - 0.42).fsin_cos());

    let gone = 1.15 * f64::from(t);
    let from = 60.0 * f64::from(hash1(floor(s.seed)));
    let at = [f64::from(WAY.x) * gone + from, f64::from(WAY.y) * gone + from];
    let block = at.map(f64::floor);
    let warm = s.c[2] * v3(1.0, 1.1, 1.5);
    let windows = warm.mix(s.c[3], 0.42);

    let mut frame = Frame {
        lean: v2(lean.1, lean.0),
        slid: v2(0.4 * s.pan.x, 62.0 + 0.12 * s.pan.y),
        upright: lean.0 / lean.1,
        look: v2(look.1, look.0),
        yaw,
        block,
        here: v2((at[0] - block[0]) as f32, (at[1] - block[1]) as f32),
        streets: std::array::from_fn(|n| streets(block, n, f64::from(t))),
        winds: (-WINDS..=WINDS + 1).map(|y| winds(block[1] + f64::from(y))).collect(),
        straight: v2((block[0] - 0.32 * block[1]).rem_euclid(38.0) as f32, (block[0] + 0.42 * block[1]).rem_euclid(31.0) as f32),
        lanes: std::array::from_fn(|n| {
            let side = if n == 0 { 1.0 } else { -1.0 };
            std::array::from_fn(|lane| {
                let lane = lane as f64;
                let k = (block[1] * 1.08 - side * (1.6 + 0.35 * lane) * f64::from(t)) / 0.52 + 5.0 * lane + 11.0 * side;
                (k.floor() as f32, (k - k.floor()) as f32)
            })
        }),
        parks: Parks::default(),
        fields: [(s2(0.5), [0.0; 2]), (s2(0.7), [0.0; 2]), (v2(1.7, 1.1), [0.0; 2]), (s2(6.0), [0.0; 2]), (v2(9.0, 2.2), [0.6 * t, 0.0]), (v2(3.1, 6.0), [0.0, -t])].map(|(size, on)| {
            let from = |n: usize, size: f32| (block[n] * f64::from(size) + f64::from(on[n])).rem_euclid(256.0) as f32;
            (size, v2(from(0, size.x), from(1, size.y)))
        }),
        greens: block.map(|block| ((block * 0.21 + 40.0).rem_euclid(256.0) * 16_777_216.0) as u32),
        inks: [
            Inks::new([s.c[1], s.c[2], s.c[3], PARK * GREEN]),
            Inks::new([s.c[2] * 0.95, s.c[3] * 0.95, s.c[4] * 0.95, V3::ZERO]),
            Inks::new([s.c[0], s.c[4], V3::ZERO, V3::ZERO]),
        ],
        towers: Vec::new(),
        bands: Bands::sort(s, 5.0, std::iter::empty()),
        warm,
        windows: [0.72, 1.0].map(|turned| (windows * (0.06 * 0.17), windows * (0.7 * 0.17 * 0.4 * turned))),
        sky: (0..SKY + 2)
            .map(|n| {
                let up = n as f32 / SKY_OVER - 0.01;
                s.c[0].mix(s.c[1] * 0.8, smoothstep(0.2, 0.0, up)) + s.c[2] * (0.06 * (-up.abs() / 0.03).exp())
            })
            .collect(),
        clouds: std::array::from_fn(|_| (0..=s.screen.1 as usize + CLOUD_ROWS).map(|_| OnceLock::new()).collect()),
        blink: smoothstep(0.0, 0.02, fract(t * 0.62)) * smoothstep(0.13, 0.04, fract(t * 0.62)),
    };
    let rows = frame.build(s);
    frame.bands = Bands::sort(s, 5.0, rows.into_iter());
    prepared(frame)
}

impl Frame {
    /// Where a place on the screen is in the lens: across, and down from the
    /// horizon.
    #[inline(always)]
    fn lens(&self, p: V2) -> V2 {
        let d = p - MIDDLE;
        v2(self.lean.x * d.x - self.lean.y * d.y, self.lean.y * d.x + self.lean.x * d.y) + self.slid
    }
}
/// What the lens turns about on the screen.
const MIDDLE: V2 = v2(400.0, 190.0);

/// The river, and the motorway, by how far to one side of a straight line
/// each has wound, this far up the town.
fn winds(y: f64) -> V2 {
    v2((7.0 * (y * 0.037).sin() + 3.0 * (y * 0.101 + 1.0).sin()) as f32, (5.0 * (y * 0.052 + 2.0).sin()) as f32)
}
const WINDS: i32 = HAZE as i32 + 10;

/// How far the streets are laid out to either side, and from how far off
/// their lights are seen only all together.
const STREETS: i32 = 140;
const MANY: f32 = 130.0;

/// What is the same all along a street, all in whole numbers.
#[derive(Clone, Copy)]
struct Street {
    /// Half its width, how far out its cars go, and how light it is.
    wide: i32,
    lane: i32,
    stone: i32,
    /// Of the two colors there may be in the light of its lamps, how much
    /// there is where it lies on the ground, and in the lamps themselves.
    glow: [i32; 2],
    lamps: [i32; 2],
    /// One over how far one car is behind another, and how far that is, a car
    /// being as long as it is wide.
    over: i32,
    long: i32,
    big: bool,
    sides: [Side; 2],
}

/// The cars along one side of it: how far on they have come, in whole cars
/// and the rest, and which of them there are (`cars`).
#[derive(Clone, Copy)]
struct Side {
    count: i32,
    part: i32,
    cars: usize,
}

/// The streets that run one way, by how far to the side of us each is.
fn streets(block: [f64; 2], n: usize, t: f64) -> Vec<Street> {
    let every = if n == 0 { 5.0 } else { 4.0 };
    (-STREETS..=STREETS)
        .map(|k| {
            let line = (block[n] + f64::from(k)) as f32;
            let id = if n == 0 { line } else { line + 61.0 };
            let big = modf(line, every) < 0.5;
            let more = f32::from(u8::from(big));
            let hues = if hash1(id * 1.7 + 3.0) >= 0.74 { [0.25, 0.75] } else { [1.0, 0.0] };
            let long = 1.5 - 0.7 * more;
            let wide = 0.055 + 0.055 * more;
            Street {
                wide: whole(wide),
                lane: whole(0.4 * wide),
                stone: part(0.03 * (0.5 + more)),
                glow: hues.map(|hue| part(hue * (0.06 + 0.08 * more))),
                lamps: hues.map(|hue| part(hue * (0.7 + 0.6 * more))),
                over: whole(1.0 / long),
                long: whole(long / 1.6),
                big,
                sides: [1.0, -1.0].map(|side| {
                    let pace = f64::from(side) * (0.55 + 0.5 * f64::from(more));
                    let k = (block[1 - n] - pace * t) / f64::from(long) + 9.0 * f64::from(hash1(id + 7.0 * side));
                    Side { count: k.floor() as i32, part: whole((k - k.floor()) as f32), cars: ((id + 3.0 * side) as i32 & 255) as usize + if big { 256 } else { 0 } }
                }),
            }
        })
        .collect()
}

/// Which cars there are, by the number of the side of a street they are on and
/// by their own, a bit for each: on a street, and on an avenue.
type Cars = [[u32; 8]; 512];
fn cars() -> &'static Cars {
    static KEPT: OnceLock<Box<Cars>> = OnceLock::new();
    KEPT.get_or_init(|| {
        let there = |n: usize, car: usize| hash2(v2(car as f32, (n & 255) as f32)) >= if n < 256 { 0.45 } else { 0.2 };
        Box::new(std::array::from_fn(|n| std::array::from_fn(|k| (0..32).fold(0, |all, bit| all | u32::from(there(n, 32 * k + bit)) << bit))))
    })
}

/// Which blocks near us are parks, and which are built on enough to glow from
/// afar: a table of them, from one corner on.
#[derive(Default)]
struct Parks {
    from: (i32, i32),
    wide: usize,
    high: usize,
    all: Vec<[i16; 2]>,
}

impl Parks {
    /// Where in the table a block is, if it is there.
    #[inline(always)]
    fn place(&self, x: i32, y: i32) -> Option<usize> {
        let (across, down) = (x.wrapping_sub(self.from.0) as usize, y.wrapping_sub(self.from.1) as usize);
        (across < self.wide && down < self.high).then(|| down * self.wide + across)
    }
}

/// A tower, or a house, and what one sees of it from where we are.
struct Tower {
    /// Its block, and the two numbers it has of its own.
    block: [i32; 2],
    h: V2,
    /// How high it is, and whether it is seen lower: the farthest rise out of
    /// the ground as we come nearer.
    high: f32,
    rising: bool,
    /// From us to its middle, the way the lines of sight go, half its sides,
    /// and which way along the town that is.
    mid: V2,
    half: V2,
    way: V2,
    /// Where across the screen its left edge, its nearest corner, and its
    /// right edge are, at the height of the middle, and which wall is the one
    /// to the left of the corner: one of those that run up the town (0), or
    /// the other (1).
    from: f32,
    near: f32,
    to: f32,
    first: usize,
    /// What it is within: where its block begins on the ground, and where its
    /// roof ends; and where its walls do.
    street: [Cut; 2],
    roof: [Cut; 2],
    wall: [Cut; 2],
    /// How quickly it comes to be all there is to see, inside of its left and
    /// right edges; and, where one looks nearly straight along a street,
    /// from the line where one would.
    firm: f32,
    through: Option<(f32, f32)>,
    /// The stone of its walls.
    stone: [V3; 2],
}

/// A straight line across the picture: where it is across, at the height of
/// the middle, and how much farther across for each step down; whether what it
/// bounds is to the right of it; and how quickly that comes to be all there is
/// to see, going across.
#[derive(Clone, Copy)]
struct Cut {
    at: f32,
    slope: f32,
    right: bool,
    firm: f32,
}

impl Frame {
    /// Find everything that is built where it can be seen, nearest first, and
    /// say which rows each comes into.
    fn build(&mut self, s: &Stage) -> Vec<(f32, f32)> {
        let (cos, sin) = (self.look.x, self.look.y);
        // Across the lens, and away from us.
        let (across, away) = (v2(cos, sin), v2(-sin, cos));
        let (low, high_) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
        let corners = [low, v2(high_.x, low.y), v2(low.x, high_.y), high_].map(|p| self.lens(p));
        let (left, right) = corners.iter().fold((f32::MAX, f32::MIN), |(a, b), e| (min(a, e.x), max(b, e.x)));
        let most = corners.iter().fold(1.0, |m, e| max(m, e.y));

        // The blocks between the edges of the lens, by how many lie between
        // us and each: a line of sight comes to them in that order.
        let first = (UP - 3.45) * LENS / most - 1.0;
        let ends = [(left, first), (right, first), (left, LAST), (right, LAST)].map(|(x, y)| self.here + across * (x / LENS * y) + away * y);
        let (from, to) = ends.iter().fold((ends[0], ends[0]), |(a, b), p| (a.min(*p), b.max(*p)));
        let (from, to) = ((from.x as i32 - 2, from.y as i32 - 2), (to.x as i32 + 1, to.y as i32 + 1));
        let own = s.own(1.0);
        let base = v2(self.block[0] as f32, self.block[1] as f32);
        let mut built = Vec::with_capacity(2000);
        self.parks = Parks { from, wide: (to.0 - from.0 + 1) as usize, high: (to.1 - from.1 + 1) as usize, all: Vec::with_capacity(4000) };
        for y in from.1..=to.1 {
            for x in from.0..=to.0 {
                let c = v2(x as f32, y as f32);
                let block = base + c;
                let green = noise(block * 0.21 + 40.0);
                self.parks.all.push([smoothstep(0.29, 0.25, green), smoothstep(0.24, 0.34, green)].map(|v| part(v) as i16));
                let d = c + 0.5 - self.here;
                let (side, off) = (d.dot(across) * LENS, d.dot(away));
                if green < 0.27 || off < first || side < left * off - LENS || side > right * off + LENS || d.dot(d) > (LAST + 0.8) * (LAST + 0.8) {
                    continue;
                }
                // Towers where the middle of things is, roofs elsewhere,
                // nothing on the river or along the motorway.
                let wound = self.beside(c + 0.5);
                if apart(wound.0, 38.0, 19.0).abs() < 1.9 + 0.75 || apart(wound.1, 31.0, 15.5).abs() < 1.25 {
                    continue;
                }
                let h = hash22(block + 5.0);
                let mid = smoothstep(0.5, 0.74, noise(block * 0.083 + own));
                built.push((x.abs() + y.abs(), c, 0.16 + 0.34 * h.x + mid * (0.35 + 2.6 * h.y * h.y)));
            }
        }
        built.sort_unstable_by_key(|(order, _, _)| *order);

        // Where the lines of sight turn from going one way along the town to
        // going the other, in the lens.
        let turns = [if cos != 0.0 { sin * LENS / cos } else { f32::MAX }, if sin != 0.0 { -cos * LENS / sin } else { f32::MAX }];
        let mut parts = vec![left - 2.0, right + 2.0];
        parts.extend(turns.into_iter().filter(|turn| *turn > left && *turn < right));
        parts.sort_unstable_by(f32::total_cmp);

        let mut rows = Vec::with_capacity(built.len());
        self.towers = Vec::with_capacity(built.len());
        for (_, c, high) in built {
            let block = base + c;
            let h = hash22(block + 17.0);
            let d = c + 0.5 - self.here;
            let far = d.length();
            // How high its front and its back are seen to be: the farther
            // off, the lower, and the lower, the nearer the ground behind.
            let seen = |off: f32| {
                let mut v = high;
                for n in 0..5 {
                    let over = 1.0 / (UP - v);
                    let long = off * UP * over;
                    let reach = (long * long + UP * UP).sqrt();
                    let k = clamp((LAST - reach) * (1.0 / (LAST - WHOLE)), 0.0, 1.0);
                    if n == 0 && k >= 1.0 {
                        break;
                    }
                    let much = high * k * k * (3.0 - 2.0 * k) - v;
                    let steep = 1.0 + high * 6.0 * k * (1.0 - k) * (1.0 / (LAST - WHOLE)) * long * long * over / reach;
                    v = max(v + if n == 0 && k <= 0.0 { 0.9 * much } else { much / steep }, 0.0);
                }
                v
            };
            let (front, back) = (seen(far - 0.3), seen(far + 0.3));
            if front * TALL <= 0.05 * high {
                continue;
            }
            let half = s2(0.36) - if front >= 0.7 { 0.1 * h } else { v2(0.0, 0.0) };
            // The rows it comes into: from its roof to where its block
            // begins.
            const CORNERS: [V2; 4] = [v2(-1.0, -1.0), v2(1.0, -1.0), v2(-1.0, 1.0), v2(1.0, 1.0)];
            let place = |d: V2, z: f32| {
                let k = LENS / max(d.dot(away), 1.0);
                let e = v2(d.dot(across), UP - z) * k - self.slid;
                MIDDLE.y + self.lean.x * e.y - self.lean.y * e.x
            };
            let top = CORNERS.iter().fold(f32::MAX, |m, k| min(m, place(d + *k * half, max(front, back))));
            let foot = CORNERS.iter().fold(f32::MIN, |m, k| max(m, place(d + *k * 0.5, 0.0)));
            for part in parts.windows(2) {
                let middle = 0.5 * (part[0] + part[1]);
                let way = v2(if cos * middle > sin * LENS { 1.0 } else { -1.0 }, if sin * middle > -cos * LENS { 1.0 } else { -1.0 });
                let mid = d * way;
                let (a, b) = (mid - half, mid + half);
                if b.x <= 0.0 || b.y <= 0.0 {
                    continue;
                }
                // How fast a line of sight goes each way along the town, by
                // where in the lens it is.
                let speed = [v2(cos, -sin * LENS) * way.x, v2(sin, cos * LENS) * way.y];
                let (mut from, mut to) = (part[0], part[1]);
                let mut within = |line: V2| {
                    let at = -line.y / line.x;
                    if line.x > 0.0 { from = max(from, at) } else { to = min(to, at) }
                };
                within(b.y * speed[0] - a.x * speed[1]);
                within(b.x * speed[1] - a.y * speed[0]);
                if to <= from {
                    continue;
                }
                let corner = a.x * speed[1] - a.y * speed[0];
                let near = clamp(-corner.y / corner.x, from, to);

                // Where a line of sight goes so far along the town, one way,
                // for each step down.
                let cut = |n: usize, far: f32, beyond: bool, firm: f32| {
                    let across = speed[n].x * self.lean.x - far * self.lean.y;
                    let over = 1.0 / if across.abs() < 1e-5 { 1e-5 } else { across };
                    let slope = (speed[n].x * self.lean.y + far * self.lean.x) * over;
                    let at = MIDDLE.x + (far * self.slid.y - speed[n].x * self.slid.x - speed[n].y) * over;
                    Cut { at, slope, right: (over > 0.0) == beyond, firm: firm / max(slope.abs(), 1e-3) }
                };
                let across = 0.5 * (from + to);
                let wide = 1.0 / (LENS * LENS + across * across);
                let (over, all) = (1.0 / (UP - back), 1.0 / (UP - TALL * back / high));
                let ends = (b * over).min((mid + 0.5) * all);
                let walls = a * (1.0 / (UP - front));
                let firm = 0.8 * (1.0 + 0.72 / far) * LENS / (square(across) + square(UP * LENS / far) + LENS * LENS).sqrt();
                let toward = mid.abs() * (1.0 / far);
                let most = max(toward.x, toward.y);
                let upright = |at: f32| MIDDLE.x + (at - self.slid.x) / self.lean.x;
                // Between its two farther walls and its two nearer ones there
                // is only so much of it.
                let n = usize::from(toward.y < toward.x);
                let long = 2.0 * if n == 0 { half.y } else { half.x };
                let k = 0.496 * LENS * long / (most * most * far) * speed[n].x * self.lean.x * wide.sqrt();
                let turn = upright(turns[n]);
                let thin = min((upright(from) - turn) * k, (upright(to) - turn) * k) < 1.2;
                self.towers.push(Tower {
                    block: [block.x as i32, block.y as i32],
                    h,
                    high,
                    rising: front < high,
                    mid,
                    half,
                    way,
                    from: upright(from),
                    near: upright(near),
                    to: upright(to),
                    first: usize::from(corner.x >= 0.0),
                    street: [cut(0, (mid.x - 0.5) / UP, true, 1.0), cut(1, (mid.y - 0.5) / UP, true, 1.0)],
                    roof: [cut(0, ends.x, false, firm), cut(1, ends.y, false, firm)],
                    wall: [cut(0, walls.x, false, 1.0), cut(1, walls.y, false, 1.0)],
                    firm: 0.496 * LENS * LENS * wide * self.lean.x / (most * most),
                    through: thin.then_some((turn, k)),
                    stone: [0.07, 0.15].map(|light| s.c[1] * (light * (0.6 + 0.7 * h.x))),
                });
                rows.push((top - 1.0, foot + 1.0));
            }
        }
        rows
    }

    /// How far to one side of the first river a place is, and of the first
    /// motorway.
    #[inline(always)]
    fn beside(&self, q: V2) -> (f32, f32) {
        let at = q.y + WINDS as f32;
        let n = (at.max(0.0) as usize).min(self.winds.len() - 2);
        let wound = self.winds[n].mix(self.winds[n + 1], at - n as f32);
        (self.straight.x + q.x - 0.32 * q.y - wound.x, self.straight.y + q.x + 0.42 * q.y + wound.y)
    }
}

/// How far something is from the nearest of what there is one of in `every`,
/// the first one at `first`.
#[inline(always)]
fn apart(v: f32, every: f32, first: f32) -> f32 {
    v - every * floor(v * (1.0 / every)) - first
}

#[inline(always)]
fn square(v: f32) -> f32 {
    v * v
}

// --- a row -------------------------------------------------------------------

/// The lines of sight of a row that go below the horizon.
struct Sight {
    /// The first of them, and how many there are.
    first: usize,
    many: usize,
    /// Where in the lens the first pixel of the row is, and how far on the
    /// next.
    from: V2,
    on: V2,
    /// Of the first of them: how fast it goes along the town, both ways, and
    /// how fast down; and how much faster the next.
    speed: [V2; 2],
    down: V2,
    ends: Vec<End>,
}

/// Where a run of them begins: where on the ground that one ends, and how far
/// off that is.
#[derive(Clone, Copy)]
struct End {
    q: V2,
    reach: f32,
}

impl Sight {
    fn new(frame: &Frame, strip: &Strip) -> Sight {
        let from = frame.lens(v2(strip.x, strip.y));
        let on = frame.lean * strip.step;
        let all = strip.col.len();
        let long = |i: usize| {
            let e = from + on * i as f32;
            (e.dot(e) + LENS * LENS).sqrt()
        };
        // (The horizon is a little bent, so that it may be only the middle
        // of a row that is below it.)
        let below = |i: usize| from.y + on.y * i as f32 >= 0.004 * long(i);
        let (low, high) = (min(from.y, from.y + on.y * all as f32), max(from.y, from.y + on.y * all as f32));
        let (mut first, mut last) = (0, all);
        if high < 2.0 {
            last = 0;
        } else if low < 4.0 {
            first = (0..all).find(|i| below(*i)).unwrap_or(all);
            last = (first..all).rev().find(|i| below(*i)).map_or(first, |i| i + 1);
        }
        let start = from + on * first as f32;
        let (cos, sin) = (frame.look.x, frame.look.y);
        let speed = [v2(cos * start.x - sin * LENS, cos * on.x), v2(sin * start.x + cos * LENS, sin * on.x)];
        let down = v2(start.y, on.y);
        let ends = (0..=(last - first).div_ceil(RUN))
            .map(|n| {
                let i = (n * RUN) as f32;
                let ground = UP / max(down.x + down.y * i, 0.5);
                let q = frame.here + v2(speed[0].x + speed[0].y * i, speed[1].x + speed[1].y * i) * ground;
                End { q, reach: ground * long(first + n * RUN) }
            })
            .collect();
        Sight { first, many: last - first, from, on, speed, down, ends }
    }

    /// How far off the ground at a pixel is.
    #[inline(always)]
    fn reach(&self, i: usize) -> f32 {
        let n = i / RUN;
        mix(self.ends[n].reach, self.ends[n + 1].reach, (i % RUN) as f32 * (1.0 / RUN as f32))
    }

    /// How much longer the line of sight at a pixel is than the one through
    /// the middle of the lens.
    #[inline(always)]
    fn slant(&self, i: usize) -> f32 {
        let (across, down) = (self.from.x + self.on.x * (self.first + i) as f32, self.down.x + self.down.y * i as f32);
        (1.0 + (across * across + down * down) * (1.0 / (LENS * LENS))).sqrt()
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let sight = Sight::new(frame, &strip);
    sky(s, frame, &sight, &mut strip);
    if sight.many > 0 {
        town(s, frame, &sight, &mut strip);
    }
    clouds(s, frame, &mut strip);
    wing(s, frame, &mut strip);
    let hush = 0.5 * (1.0 - s.page[0]);
    if hush > 0.0 {
        for i in strip.within(330.0, 1.0e4) {
            let k = 1.0 - hush * smoothstep(330.0, 460.0, strip.at(i));
            strip.spark[i] *= k;
        }
    }
    strip.finish(s, row);
}

/// The sky is worked out at so many places from the horizon up.
const SKY: usize = 256;
const SKY_OVER: f32 = SKY as f32 / 0.45;

/// The sky, and the stars, which stay where they are.
fn sky(s: &Stage, frame: &Frame, sight: &Sight, strip: &mut Strip) {
    let all = strip.col.len();
    let up = |i: usize| {
        let e = sight.from + sight.on * i as f32;
        -e.y / (e.dot(e) + LENS * LENS).sqrt()
    };
    for part in [0..sight.first, sight.first + sight.many..all] {
        let color = |i: usize| {
            let at = clamp((up(i) + 0.01) * SKY_OVER, 0.0, SKY as f32);
            let n = at as usize;
            frame.sky[n].mix(frame.sky[n + 1], at - n as f32)
        };
        let mut from = part.start;
        while from < part.end {
            let to = (from + RUN).min(part.end);
            let mut now = color(from);
            let on = (color(to) - now) * (1.0 / (to - from) as f32);
            for col in &mut strip.col[from..to] {
                *col = now;
                now += on;
            }
            from = to;
        }
    }
    if sight.many < all {
        for (at, bright) in stars().get((strip.y * (1.0 / STARS)) as usize).into_iter().flatten() {
            if (strip.y - at.y).abs() < 0.1 * STARS {
                for i in strip.within(at.x - 0.1 * STARS, at.x + 0.1 * STARS) {
                    if !(sight.first..sight.first + sight.many).contains(&i) {
                        let far = v2(strip.at(i) - at.x, strip.y - at.y).length() * (1.0 / STARS);
                        strip.spark[i] = s.c[3] * (bright * smoothstep(0.1, 0.0, far) * smoothstep(0.02, 0.12, up(i)));
                    }
                }
            }
        }
    }
}

/// Where the stars are, by rows so high, and how bright each is.
const STARS: f32 = 12.0;
fn stars() -> &'static [Vec<(V2, f32)>] {
    static KEPT: OnceLock<Vec<Vec<(V2, f32)>>> = OnceLock::new();
    KEPT.get_or_init(|| {
        (0..=(crate::H / STARS) as usize)
            .map(|y| {
                let all = (0..=(crate::W / STARS) as usize).map(|x| v2(x as f32, y as f32));
                all.map(|c| (c, hash22(c))).filter(|(_, h)| h.x >= 0.92).map(|(c, h)| ((c + 0.2 + 0.6 * hash22(c + 5.0)) * STARS, 0.4 * h.y)).collect()
            })
            .collect()
    })
}

// --- the town ----------------------------------------------------------------

/// The part of a row that is below the horizon: its light, and how much of
/// what is farther off is still seen past what has been painted, less what
/// the haze takes.
struct Canvas<'a> {
    col: &'a mut [V3],
    spark: &'a mut [V3],
    left: &'a mut [f32],
}

impl Canvas<'_> {
    /// Whether anything more is seen at a pixel, and how much of it.
    #[inline(always)]
    fn left(&self, i: usize) -> Option<f32> {
        let left = self.left[i];
        // (Compared as whole numbers, which is quicker.)
        if (left.to_bits() as i32) < const { NONE.to_bits() as i32 } { None } else { Some(left) }
    }

    #[inline(always)]
    fn put(&mut self, i: usize, much: f32, col: V3, hot: V3) {
        self.col[i] += col * much;
        self.spark[i] += hot * (0.95 * much);
        self.left[i] -= much;
    }
}

fn town(s: &Stage, frame: &Frame, sight: &Sight, strip: &mut Strip) {
    let all = sight.first..sight.first + sight.many;
    let mut left = vec![0.0; sight.many];
    let ends: Vec<f32> = sight.ends.iter().map(|end| (-0.010_5 * end.reach).fexp()).chain([0.0; 2]).collect();
    along::between(&ends, RUN, &mut left);
    let far = s.c[0].mix(s.c[1], 0.5) + s.c[2] * 0.03;
    let from = strip.at(sight.first);
    let (y, step, over) = (strip.y - MIDDLE.y, strip.step, strip.over);
    let mut canvas = Canvas { col: &mut strip.col[all.clone()], spark: &mut strip.spark[all], left: &mut left };
    for (col, left) in canvas.col.iter_mut().zip(&*canvas.left) {
        *col = far - far * *left;
    }
    let on = frame.bands.at(strip.y);
    if !on.is_empty() {
        let level = Level { s, frame, sight, fall: Fall::get(), y, up: frame.upright * y, from, step, over };
        for n in on {
            frame.towers[*n as usize].paint(&level, &mut canvas);
        }
    }
    if sight.ends.iter().any(|end| end.reach < HAZE) {
        Ground { frame, sight, fall: Fall::get(), cars: cars() }.paint(&mut canvas);
    }
}

/// How something falls off, `e` to less than nothing, from a table: 128 to
/// one. It is there in fractions, and in whole numbers, 32768 to one.
struct Fall {
    light: [f32; 1024],
    whole: [i16; 1024],
}

impl Fall {
    fn get() -> &'static Fall {
        static KEPT: OnceLock<Box<Fall>> = OnceLock::new();
        KEPT.get_or_init(|| {
            let light = |n: usize| if n < 1023 { (-(n as f32 + 0.5) / 128.0).exp() } else { 0.0 };
            Box::new(Fall { light: std::array::from_fn(light), whole: std::array::from_fn(|n| (light(n) * 32_767.0) as i16) })
        })
    }

    #[inline(always)]
    fn at(&self, v: f32) -> f32 {
        self.light[((v * 128.0) as usize).min(1023)]
    }

    #[inline(always)]
    fn whole(&self, n: i32) -> i32 {
        i32::from(self.whole[(n as usize).min(1023)])
    }
}

/// `hash2` of whole numbers, which come round after 256 each way: 65536 to
/// one.
type Chances = [u16; 1 << 16];
fn chances() -> &'static Chances {
    static KEPT: OnceLock<Box<Chances>> = OnceLock::new();
    KEPT.get_or_init(|| {
        let all: Vec<u16> = (0..1 << 16).map(|n| (hash2(v2((n & 255) as f32, (n >> 8) as f32)) * ONE) as u16).collect();
        all.into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!())
    })
}

#[inline(always)]
fn chance(all: &Chances, x: i32, y: i32) -> i32 {
    i32::from(all[((y & 255) << 8 | x & 255) as usize])
}

/// `smoothstep`, given how far between its two ends something is.
#[inline(always)]
fn ease(v: f32) -> f32 {
    let v = clamp(v, 0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// A row, as the towers are painted on it.
struct Level<'a> {
    s: &'a Stage<'a>,
    frame: &'a Frame,
    sight: &'a Sight,
    fall: &'static Fall,
    /// How far below the middle it is, and how far across that moves what is
    /// upright.
    y: f32,
    up: f32,
    /// Where its first pixel below the horizon is across, how far on the next
    /// is, and one over that.
    from: f32,
    step: f32,
    over: f32,
}

/// What of a row a tower is in, and how much of it is there at a pixel.
struct Within {
    /// From where to where it is all there is to see.
    firm: Range<usize>,
    /// Lines across it: how much of it there is where the row begins, by how
    /// far inside of each that is, and how much more at the next pixel.
    edges: [V2; 5],
    many: usize,
}

impl Within {
    #[inline(always)]
    fn cover(&self, i: usize) -> f32 {
        if self.firm.contains(&i) {
            return 1.0;
        }
        let at = i as f32;
        let edges = &self.edges[..self.many];
        max(edges.iter().fold(1.0, |least, edge| min(least, edge.x + edge.y * at)), 0.0)
    }
}

impl Tower {
    /// What of it is in a row.
    fn paint(&self, level: &Level, canvas: &mut Canvas) {
        let (y, up) = (level.y, level.up);
        let sides = (self.from + up, self.to + up);
        let (mut from, mut to) = sides;
        for cut in &self.street {
            let at = cut.at + cut.slope * y;
            if cut.right { from = max(from, at) } else { to = min(to, at) }
        }
        let (mut firm_from, mut firm_to) = (sides.0 + 1.0 / self.firm, sides.1 - 1.0 / self.firm);
        let mut roofs = [0.0; 2];
        for (cut, roof) in self.roof.iter().zip(&mut roofs) {
            let at = cut.at + cut.slope * y;
            *roof = at;
            if cut.right {
                from = max(from, at);
                firm_from = max(firm_from, at + 1.0 / cut.firm);
            } else {
                to = min(to, at);
                firm_to = min(firm_to, at - 1.0 / cut.firm);
            }
        }
        // The first pixel at a place or past it.
        let many = level.sight.many as i32;
        let after = |x: f32| (((x - level.from) * level.over).max(-1.0) + 1.0) as i32;
        let pixels = after(from) as usize..after(to).min(many).max(0) as usize;
        if pixels.is_empty() {
            return;
        }
        let mut within = Within { firm: 0..0, edges: [V2::ZERO; 5], many: 4 };
        let inside = |at: f32, firm: f32| v2((level.from - at) * firm, level.step * firm);
        let signed = |cut: &Cut| if cut.right { cut.firm } else { -cut.firm };
        within.edges[..4].copy_from_slice(&[inside(sides.0, self.firm), inside(sides.1, -self.firm), inside(roofs[0], signed(&self.roof[0])), inside(roofs[1], signed(&self.roof[1]))]);
        if let Some((turn, firm)) = self.through {
            within.edges[4] = inside(turn + up, firm);
            within.many = 5;
        } else {
            within.firm = after(firm_from) as usize..after(firm_to).max(0) as usize;
        }
        let high = if self.rising { self.high * smoothstep(LAST, WHOLE, level.sight.reach((pixels.start + pixels.end) / 2)) } else { self.high };
        let near = (after(self.near + up) as usize).clamp(pixels.start, pixels.end);
        for (n, part) in [(self.first, pixels.start..near), (1 - self.first, near..pixels.end)] {
            if part.is_empty() {
                continue;
            }
            let wall = &self.wall[n];
            let at = (after(wall.at + wall.slope * y) as usize).clamp(part.start, part.end);
            let (front, top) = if wall.right { (at..part.end, part.start..at) } else { (part.start..at, at..part.end) };
            if !front.is_empty() {
                self.wall(level, n, high, front, &within, canvas);
            }
            if !top.is_empty() {
                self.top(level, high, top, &within, canvas);
            }
        }
    }

    /// Some of one of its walls: glass or stone, dim, lighter at the foot
    /// where the street is; and its windows.
    fn wall(&self, level: &Level, n: usize, high: f32, pixels: Range<usize>, within: &Within, canvas: &mut Canvas) {
        let Level { s, frame, sight, fall, .. } = *level;
        let (begin, middle) = if n == 0 { (self.mid.x - self.half.x, self.mid.y * self.way.y) } else { (self.mid.y - self.half.y, self.mid.x * self.way.x) };
        // How far up the wall one looks, and how far along it, at the first
        // of the pixels and the last: between them that goes in steps that
        // are nearly even.
        let at = |i: usize| {
            let i = i as f32;
            let speed = |n: usize| sight.speed[n].x + sight.speed[n].y * i;
            let far = begin / max(speed(n).abs(), 0.06);
            v3(UP - (sight.down.x + sight.down.y * i) * far, speed(1 - n) * far - middle, far)
        };
        let first = at(pixels.start);
        let last = if pixels.len() > 1 { at(pixels.end - 1) } else { first };
        let on = (last - first) * if pixels.len() > 1 { 1.0 / (pixels.len() - 1) as f32 } else { 0.0 };
        let point = 0.5 * (first.z + last.z) * sight.slant(pixels.start);
        let part = point * (1.0 / 0.09);
        let clear = smoothstep(0.62, 0.3, part);
        // (The table begins below the ground, where the feet of the walls
        // are.)
        let foot = s.c[2] * (0.1 * 35.565);
        let foot_at = |z: f32| fall.at((z + 0.5) * (1.0 / 0.14));
        // A line of light round the top of some of the tall ones.
        let crown = s.c[if self.h.x < 0.5 { 3 } else { 2 }] * 0.55;
        let wide = if self.h.y >= 0.45 && high >= 1.2 { 0.03 + point } else { 0.0 };
        let mut z = first.x;
        if clear <= 0.0 {
            // Too far off to be told apart, the windows run together.
            let (windows, lit) = frame.windows[n];
            let skin = self.stone[n] + windows;
            for i in pixels {
                let here = z;
                z += on.x;
                let Some(left) = canvas.left(i) else { continue };
                let mut hot = lit;
                if wide > 0.0 {
                    let off = (high - here - 0.03).abs();
                    if off < wide {
                        hot += crown * smoothstep(wide, 0.0, off);
                    }
                }
                canvas.put(i, left * within.cover(i), skin + foot * foot_at(here), hot);
            }
            return;
        }

        let chances = chances();
        let bright = if n == 0 { 0.72 } else { 1.0 } * mix(0.4, 1.0, clear);
        let hues = [0.0, 1.0].map(|cool| frame.warm.mix(s.c[3], mix(0.42, cool, clear)));
        // How much each step is longer than the last.
        let half = (pixels.len() / 2) as f32;
        let bend = if half >= 3.0 { (first + on * half - at(pixels.start + pixels.len() / 2)) * (1.0 / (half * ((pixels.len() - 1) as f32 - half))) } else { V3::ZERO };
        let on = on - bend * (pixels.len() - 1) as f32;
        // A window each way, in whole numbers (from far enough back that they
        // are never less than nothing).
        const ACROSS: f32 = 1.0 / 0.09;
        const UPWARD: f32 = 1.0 / 0.115;
        let (mut long, mut tall) = (whole(first.y * ACROSS + 8.0), whole(first.x * UPWARD + 8.0));
        let (mut step_long, mut step_tall) = (whole((on.y + bend.y) * ACROSS), whole((on.x + bend.x) * UPWARD));
        let (bend_long, bend_tall) = (whole(2.0 * bend.y * ACROSS), whole(2.0 * bend.x * UPWARD));
        let (soft_x, soft_y) = (1.0 / ((0.06 + part) * ONE), 1.0 / ((0.06 + point * (1.0 / 0.115)) * ONE));
        let own = |by: i32, more: i32| (self.block[0] * by + more - 8, self.block[1] * by + more - 8);
        let (first, second, third) = (own(7, if n == 0 { 3 } else { 41 }), own(3, 9), own(5, 23));
        let dark = whole(0.4 + 0.3 * self.h.y);
        let mut last = i32::MIN;
        let mut window = (false, V3::ZERO, V3::ZERO);
        let (low, top) = (0.05, high - 0.05);
        for i in pixels {
            let (gx, gy) = (long, tall);
            (long, tall) = (long + step_long, tall + step_tall);
            (step_long, step_tall) = (step_long + bend_long, step_tall + bend_tall);
            let Some(left) = canvas.left(i) else { continue };
            let here = (gy as f32 - 8.0 * ONE) * (0.115 / ONE);
            let mut col = self.stone[n];
            if here < 0.7 {
                col += foot * foot_at(here);
            }
            let k = gx >> 16 << 16 | gy >> 16;
            if k != last {
                last = k;
                let chance = |own: (i32, i32)| chance(chances, own.0 + (gx >> 16), own.1 + (gy >> 16));
                let on = chance(first) >= dark;
                if on || clear < 1.0 {
                    let hue = hues[usize::from(chance(second) >= whole(0.7))];
                    window = (on, hue * 0.06, hue * ((0.45 + 0.5 * mix(0.5, chance(third) as f32 * (1.0 / ONE), clear)) * bright));
                } else {
                    window = (false, V3::ZERO, V3::ZERO);
                }
            }
            let mut lit = 0.0;
            if window.0 && here >= low && here <= top {
                let (x, y) = (WIDE - ((gx & 0xffff) - 0x8000).abs(), DEEP - ((gy & 0xffff) - 0x8000).abs());
                if x > 0 && y > 0 {
                    lit = ease(x as f32 * soft_x) * ease(y as f32 * soft_y);
                }
            }
            let lit = mix(0.17, lit, clear);
            let mut hot = window.2 * lit;
            if wide > 0.0 {
                let off = (high - here - 0.03).abs();
                if off < wide {
                    hot += crown * smoothstep(wide, 0.0, off);
                }
            }
            canvas.put(i, left * within.cover(i), col + window.1 * lit, hot);
        }
    }

    /// Some of its roof, with a hut on it.
    fn top(&self, level: &Level, high: f32, pixels: Range<usize>, within: &Within, canvas: &mut Canvas) {
        let Level { s, sight, .. } = *level;
        let (half, middle) = (self.half, self.mid * self.way);
        let at = |i: usize| {
            let i = i as f32;
            let far = (UP - high) / (sight.down.x + sight.down.y * i);
            v3((sight.speed[0].x + sight.speed[0].y * i) * far - middle.x, (sight.speed[1].x + sight.speed[1].y * i) * far - middle.y, far)
        };
        let first = at(pixels.start);
        let last = if pixels.len() > 1 { at(pixels.end - 1) } else { first };
        let on = (last - first) * if pixels.len() > 1 { 1.0 / (pixels.len() - 1) as f32 } else { 0.0 };
        let point = first.z * sight.slant(pixels.start);
        let wide = 0.03 + point;
        let (over_point, over_wide) = (0.5 / (point * ONE), 1.0 / (wide * ONE));
        let (point, wide) = (whole(point), whole(wide));
        let (mut x, mut y, step_x, step_y) = (whole(first.x), whole(first.y), whole(on.x), whole(on.y));
        let hut = (whole(0.12 * (self.h.x - 0.5)), whole(0.12 * (self.h.y - 0.5)));
        let (half_x, half_y) = (whole(half.x), whole(half.y));
        let plain = 0.07 + 0.05 * self.h.x;
        for i in pixels {
            let q = (x, y);
            (x, y) = (x + step_x, y + step_y);
            let Some(left) = canvas.left(i) else { continue };
            let (mut stone, mut warm) = (plain, 0.012);
            let off = ((q.0 - hut.0).abs() - HUT.0).max((q.1 - hut.1).abs() - HUT.1);
            if off < point {
                let on = ease((point - off) as f32 * over_point);
                (stone, warm) = (mix(stone, 0.17, on), warm * (1.0 - on));
            }
            let rim = (half_x - q.0.abs()).min(half_y - q.1.abs());
            if rim < wide {
                stone += 0.08 * ease((wide - rim) as f32 * over_wide);
            }
            let mut hot = V3::ZERO;
            // A red lamp on the tallest.
            if high >= 1.35 {
                let beat = 0.3 + 0.7 * smoothstep(0.0, 1.0, (1.9 * s.time + 6.0 * self.h.x).fsin());
                let far = square(q.0 as f32 * (1.0 / ONE)) + square(q.1 as f32 * (1.0 / ONE));
                hot = s.c[4] * (beat * ((-far / max(0.001_6, 1.2 * square(point as f32 * (1.0 / ONE)))).fexp() + 0.14 * (far.sqrt() * (-1.0 / 0.12)).fexp()));
            }
            canvas.put(i, left * within.cover(i), s.c[1] * stone + s.c[2] * warm, hot);
        }
    }
}
/// How far from its middle the edge of a window is, each way, and of the hut
/// on a roof.
const WIDE: i32 = (0.42 * ONE) as i32;
const DEEP: i32 = (0.36 * ONE) as i32;
const HUT: (i32, i32) = ((0.11 * ONE) as i32, (0.08 * ONE) as i32);

// --- the ground --------------------------------------------------------------

/// What goes by how far down a line of sight goes, and so by how far it is to
/// the ground.
#[derive(Clone, Copy)]
struct Tone {
    /// How wide a point of the screen is there; the same in whole numbers;
    /// and by how much a length is to be taken to be a part of twice that,
    /// and of how far out from its bank the river is not quite dark.
    px: f32,
    point: i32,
    over: i32,
    deep: i32,
    /// How far the streets have run together there, and how much is left of
    /// them and of their lamps.
    melt: i32,
    clear: i32,
    dim: i32,
    /// How quickly the light of the lamps falls off about a street.
    spread: i32,
    lamp: Point,
    car: Point,
    /// The lamps along the river and the motorway.
    bank: Point,
    /// What all the lamps and cars come to, from where they are no longer
    /// told apart.
    all: Option<[i32; 3]>,
}

/// A light, no smaller than a point of the screen: how bright it is, how far
/// it can be seen from, and how quickly it falls off, by that squared.
#[derive(Clone, Copy)]
struct Point {
    fall: i32,
    lit: i32,
    reach: i32,
}

impl Point {
    fn new(size: f32, lit: f32, wide: f32) -> Point {
        Point { fall: (2.0 / (wide * wide) + 0.5) as i32, lit: part(size.min(wide) / wide * lit), reach: whole(2.3 * wide) }
    }

    /// How much of it there is so far from it, each way.
    #[inline(always)]
    fn at(&self, fall: &Fall, x: i32, y: i32) -> i32 {
        let square = |v: i32| i64::from(v) * i64::from(v);
        let far = ((square(x) + square(y)) >> 10) * i64::from(self.fall);
        (fall.whole((far >> 16) as i32) * self.lit) >> 15
    }
}

const TONES: usize = 2048;

fn tones() -> &'static [Tone; TONES] {
    static KEPT: OnceLock<Box<[Tone; TONES]>> = OnceLock::new();
    KEPT.get_or_init(|| {
        Box::new(std::array::from_fn(|n| {
            let reach = UP / ((n as f32 + 0.5) / TONES as f32);
            let px = reach / LENS;
            let (lamp, car, bank) = (max(0.016, 0.7 * px), max(0.02, 0.75 * px), max(0.02, 0.7 * px));
            let all = (reach >= MANY).then(|| {
                // Between two streets, and between two lamps or cars.
                let mean = |from: f32, to: f32, wide: f32| (0..24).map(|k| from + (to - from) * (k as f32 + 0.5) / 24.0).map(|x| (-x * x / (wide * wide)).exp()).sum::<f32>() / 24.0;
                let mut all = [0.0; 3];
                for (big, much) in [(0.0, 1.55), (1.0, 0.45)] {
                    let wide = 0.055 + 0.055 * big;
                    let lamps = much * (0.016 / lamp) * (0.7 + 0.6 * big) * mean(-wide, 0.5 - wide, lamp) * mean(-0.125, 0.125, lamp);
                    let half = 0.5 * (1.5 - 0.7 * big) / 1.6;
                    let cars = 0.5 * much * 0.95 * (0.024 / car) * (0.55 + 0.25 * big) * mean(-0.4 * wide, 0.5 - 0.4 * wide, car) * mean(-half, half, car);
                    all = [all[0] + 0.805 * lamps, all[1] + 0.195 * lamps + cars, all[2] + cars];
                }
                all.map(part)
            });
            let melt = smoothstep(0.03, 0.11, px);
            Tone {
                px,
                point: whole(min(px, 1.0)),
                over: (0.125 / px * 4096.0) as i32,
                deep: (1024.0 / (0.1 + px)) as i32,
                melt: part(melt),
                clear: ALL - part(melt),
                dim: ALL - part(0.8 * melt),
                spread: (128.0 / (0.09 + px)) as i32,
                lamp: Point::new(0.016, 1.0, lamp),
                car: Point::new(0.024, 0.95, car),
                bank: Point::new(0.02, 0.8, bank),
                all,
            }
        }))
    })
}

struct Ground<'a> {
    frame: &'a Frame,
    sight: &'a Sight,
    fall: &'static Fall,
    cars: &'static Cars,
}

/// A run of pixels, as the row goes over the ground.
struct Run<'a> {
    tone: &'a Tone,
    /// Which of them are to be seen, a bit for each.
    seen: u32,
    /// Where each of them is, both ways.
    at: [[i32; RUN]; 2],
    /// How far the block it is on is built on, and how far that is a park.
    built: [i16; RUN],
    park: [i16; RUN],
    /// How much there is of each of four colors in what the lamps shine on,
    /// how much lamplight lies there, and how much there is of three colors in
    /// the lamps themselves.
    col: [[i16; RUN]; 4],
    glow: [[i16; RUN]; 2],
    hot: [[i16; RUN]; 3],
}

/// The river and the motorway, where a run comes near them.
struct Odd {
    /// How far out from the banks of the one each pixel is, and how far to the
    /// side of the middle of the other.
    wet: [i32; RUN],
    way: [i32; RUN],
    /// Where only the avenues go on, where there is water or a bank of it, and
    /// where there is motorway, a bit for each.
    closed: u32,
    water: u32,
    road: u32,
    /// How much there is of an avenue at each, and of the motorway.
    bridge: [i16; RUN],
    paved: [i16; RUN],
    /// How much there is of two more colors.
    col: [[i16; RUN]; 2],
}

/// What a soft pattern came to at the end of a run, and which run is the next.
#[derive(Clone, Copy, Default)]
struct Last {
    next: usize,
    at: i16,
}

/// Each place in a run that has its bit set.
#[inline(always)]
fn each(bits: u32, mut of: impl FnMut(usize)) {
    let mut bits = bits;
    while bits != 0 {
        of(bits.trailing_zeros() as usize & (RUN - 1));
        bits &= bits - 1;
    }
}

/// So much of something there, and so much less of all else.
#[inline(always)]
fn lay(col: &mut i16, new: i32, much: i32) {
    *col = (i32::from(*col) + of(new - i32::from(*col), much)) as i16;
}

/// And more light, as far as there is room for it.
#[inline(always)]
fn light(hot: &mut i16, more: i32) {
    *hot = hot.saturating_add(more as i16);
}

/// `smoothstep` of what is in sixteen bits, given how far it is past the one
/// end and by how much that is to be taken, 256 to one.
#[inline(always)]
fn eased_from(v: i16, by: i16) -> i16 {
    let v = ((i32::from(v) * i32::from(by)) >> 8).clamp(0, ALL) as i16;
    let twice = less(v, v);
    twice + 2 * less(twice, ALL as i16 - v)
}

/// The same between two parts of what `along::noise_whole` gives.
#[inline(always)]
fn noise_between(v: &[i16; RUN], from: f32, to: f32) -> [i16; RUN] {
    let (from, by) = ((from * along::NOISE) as i16, (256.0 * ALL as f32 / ((to - from) * along::NOISE)) as i16);
    v.map(|v| eased_from(v - from, by))
}

impl<'a> Ground<'a> {
    /// Paint it wherever something of it is still to be seen.
    fn paint(&self, canvas: &mut Canvas) {
        let (frame, tones) = (self.frame, tones());
        let mut run = Run { tone: &tones[0], seen: 0, at: [[0; RUN]; 2], built: [0; RUN], park: [0; RUN], col: [[0; RUN]; 4], glow: [[0; RUN]; 2], hot: [[0; RUN]; 3] };
        let mut last = [Last::default(); 2];
        let mut next = frame.beside(self.sight.ends[0].q);
        for (n, ends) in self.sight.ends.windows(2).enumerate() {
            let pixels = n * RUN..((n + 1) * RUN).min(self.sight.many);
            let before = std::mem::replace(&mut next, frame.beside(ends[1].q));
            if ends[0].reach > HAZE {
                continue;
            }
            let seen = canvas.left[pixels.clone()].iter().rev().fold(0, |seen, left| seen << 1 | u32::from(left.to_bits() as i32 >= const { NONE.to_bits() as i32 }));
            if seen == 0 {
                continue;
            }
            let tone = &tones[((2.0 * UP * TONES as f32 / (ends[0].reach + ends[1].reach)) as usize).min(TONES - 1)];
            // (Where the wings lean, one end of it is nearer than the other,
            // and so each step is longer than the last. Past the horizon,
            // where all is haze, these can run over.)
            let bent = self.sight.down.y / (self.sight.down.x + self.sight.down.y * (n * RUN + RUN / 2) as f32);
            let line = |from: f32, step: f32, out: &mut [i32; RUN]| {
                let (mut at, mut on, bend) = (whole(from), whole(step * (1.0 + bent * (RUN - 1) as f32)), whole(-2.0 * bent * step));
                for out in out {
                    *out = at;
                    at = at.wrapping_add(on);
                    on = on.wrapping_add(bend);
                }
            };
            let step = (ends[1].q - ends[0].q) * (1.0 / RUN as f32);
            (run.tone, run.seen) = (tone, seen);
            line(ends[0].q.x + 0.5, step.x, &mut run.at[0]);
            line(ends[0].q.y + 0.5, step.y, &mut run.at[1]);
            run.glow = [[0; RUN]; 2];
            run.hot = [[0; RUN]; 3];
            let field = |of: usize| {
                let (size, from) = frame.fields[of];
                let mut out = [0; RUN];
                along::noise_whole(ends[0].q * size + from, step * size, &mut out);
                out
            };
            self.blocks(&mut run, || field(3));

            // Whether the river or the motorway is near any of it. (Neither
            // is quite straight, for as long as the run is far off.)
            let slack = 0.1 + 1.3 * step.y * step.y + 2.0 * tone.px;
            let near = |from: f32, to: f32, every: f32, first: f32, wide: f32| {
                let middle = 0.5 * (from + to);
                let off = apart(middle, every, first);
                (off.abs() < wide + slack + (from - middle).abs(), v2(off + from - middle, (to - from) * (1.0 / RUN as f32)))
            };
            let (river, way) = (near(before.0, next.0, 38.0, 19.0, 2.5), near(before.1, next.1, 31.0, 15.5, 0.42));
            let mut odd = (river.0 || way.0).then(|| {
                let (mut wet, mut off) = ([0; RUN], [0; RUN]);
                line(river.1.x, river.1.y, &mut wet);
                line(way.1.x, way.1.y, &mut off);
                Odd::new(&mut run, wet, off)
            });

            let full = tone.clear > 0;
            if let Some(all) = tone.all {
                run.hot = all.map(|all| [all as i16; RUN]);
            } else {
                for n in 0..2 {
                    match (&mut odd, full) {
                        (None, true) => self.streets::<true, false>(n, &mut run, None),
                        (None, false) => self.streets::<false, false>(n, &mut run, None),
                        (odd, true) => self.streets::<true, true>(n, &mut run, odd.as_mut()),
                        (odd, false) => self.streets::<false, true>(n, &mut run, odd.as_mut()),
                    }
                }
            }
            if full {
                for k in 0..RUN {
                    let open = ALL as i16 - less(run.park[k], part(0.6) as i16);
                    run.col[1][k] += less(run.glow[0][k], open);
                    run.col[2][k] = less(run.glow[1][k], open);
                }
            }
            if let Some(odd) = &mut odd {
                if odd.road & seen != 0 {
                    self.motorway(&mut run, odd);
                }
                if odd.water & seen != 0 {
                    self.river(&mut run, odd, || (field(4), field(5)));
                }
                if full && (odd.road | odd.water) & seen != 0 {
                    let clear = tone.clear as i16;
                    let light = [odd.col[0].map(|v| less(v, clear)), odd.col[1].map(|v| less(v, clear)), [0; RUN], [0; RUN]];
                    frame.inks[2].add(&mut canvas.col[pixels.clone()], &light, &canvas.left[pixels.clone()]);
                }
            }

            let (clear, dim, melt) = (tone.clear as i16, tone.dim as i16, tone.melt as i16);
            let (mut light, mut shine) = ([[0; RUN]; 4], [[0; RUN]; 4]);
            if full {
                for n in 0..4 {
                    light[n] = run.col[n].map(|v| less(v, clear));
                }
            }
            for n in 0..3 {
                shine[n] = run.hot[n].map(|v| less(v, dim));
            }
            // Far off there are no streets to be seen, only the glow of them.
            if melt > 0 {
                // (Two of the patterns are broad enough for every other pixel
                // to do.)
                let mut broad = |of: usize| {
                    let (size, from) = frame.fields[of];
                    let (from, on) = (ends[0].q * size + from, step * size);
                    let last = &mut last[of];
                    if last.next != n {
                        let mut one = [0; 8];
                        along::noise_whole(from, on, &mut one);
                        last.at = one[0];
                    }
                    let (mut few, mut out) = ([0; RUN / 2], [0; RUN]);
                    along::noise_whole(from + on * 2.0, on * 2.0, &mut few);
                    let mut at = last.at;
                    for (out, next) in out.chunks_exact_mut(2).zip(few) {
                        out.copy_from_slice(&[at, ((i32::from(at) + i32::from(next)) >> 1) as i16]);
                        at = next;
                    }
                    *last = Last { next: n + 1, at };
                    out
                };
                let (glow, slow) = (broad(0), broad(1));
                let patch = noise_between(&field(2), 0.5, 0.8);
                let (faint, bright) = (part(0.055 * 32_768.0 / along::NOISE) as i16, of(part(0.42 * 32_768.0 / along::NOISE), tone.melt) as i16);
                for k in 0..RUN {
                    let glow = part(0.35) as i16 + ((i32::from(glow[k]) * part(1.3 * 32_768.0 / along::NOISE)) >> 15) as i16;
                    light[1][k] += less(less(less(run.built[k], glow), faint), melt);
                    let lit = ((i32::from(less(less(run.built[k], patch[k]), bright)) * i32::from(slow[k])) >> 15) as i16;
                    shine[0][k] = shine[0][k].saturating_add(lit - (lit >> 2));
                    shine[1][k] = shine[1][k].saturating_add(lit >> 2);
                }
            }
            frame.inks[0].add(&mut canvas.col[pixels.clone()], &light, &canvas.left[pixels.clone()]);
            frame.inks[1].add(&mut canvas.spark[pixels.clone()], &shine, &canvas.left[pixels]);
        }
    }

    /// What is on the blocks a run goes over.
    #[inline(always)]
    fn blocks(&self, run: &mut Run, grass: impl Fn() -> [i16; RUN]) {
        let parks = &self.frame.parks;
        // (The town is laid out from half a block back.)
        let at = run.at.map(|at| at.map(|at| (at - 0x8000) >> 16));
        let mut green = 0;
        if parks.place(at[0][0], at[1][0]).is_some() && parks.place(at[0][RUN - 1], at[1][RUN - 1]).is_some() {
            let mut last = (i32::MIN, 0);
            let mut it = [0; 2];
            for k in 0..RUN {
                if (at[0][k], at[1][k]) != last {
                    last = (at[0][k], at[1][k]);
                    it = parks.place(last.0, last.1).map_or([0; 2], |n| parks.all[n]);
                    green |= it[0];
                }
                (run.park[k], run.built[k]) = (it[0], it[1]);
            }
        } else {
            let place = |n: usize| at[n].map(|at| (at as u32).wrapping_mul((0.21 * 16_777_216.0) as u32).wrapping_add(self.frame.greens[n]));
            let mut noise = [0; RUN];
            along::noise_each([&place(0), &place(1)], &mut noise);
            run.built = noise_between(&noise, 0.24, 0.34);
            run.park = noise_between(&noise, 0.29, 0.25);
            green = run.park.iter().fold(0, |green, park| green | park);
        }
        if run.tone.clear <= 0 {
            return;
        }
        let (blue, warm) = (part(0.035) as i16, part(0.012) as i16);
        (run.col[0], run.col[1], run.col[3]) = ([blue; RUN], [warm; RUN], [0; RUN]);
        if green != 0 {
            let grass = grass();
            for k in 0..RUN {
                let bare = ALL as i16 - run.park[k];
                run.col[0][k] = less(blue, bare);
                run.col[1][k] = less(less(warm, bare), bare);
                run.col[3][k] = less(part(0.6 / GREEN) as i16 + ((i32::from(grass[k]) * part(0.8 / GREEN)) >> 15) as i16, run.park[k]);
            }
        }
    }

    /// The streets that run one way, as a run goes over them: the light that
    /// lies on them, their lamps, down both sides of each, and their cars.
    #[inline(never)]
    fn streets<const FULL: bool, const ODD: bool>(&self, n: usize, run: &mut Run, mut odd: Option<&mut Odd>) {
        let Run { tone, seen, at, col, glow, hot, .. } = run;
        let (streets, across, along) = (&self.frame.streets[n], &at[n], &at[1 - n]);
        let closed = odd.as_ref().map_or(0, |odd| odd.closed);
        let mut line = i32::MIN;
        let mut street = &streets[0];
        each(*seen, |k| {
            let place = across[k];
            if place >> 16 != line {
                line = place >> 16;
                street = &streets[(line + STREETS).clamp(0, 2 * STREETS) as usize];
            }
            if ODD && !street.big && closed >> k & 1 != 0 {
                return;
            }
            let off = (place & 0xffff) - 0x8000;
            let far = off.abs();
            if FULL {
                let lying = self.fall.whole((far * tone.spread) >> 16);
                glow[0][k] += ((lying * street.glow[0]) >> 15) as i16;
                glow[1][k] += ((lying * street.glow[1]) >> 15) as i16;
            }
            if FULL || ODD {
                let road = street.wide + tone.point - far;
                if road > 0 {
                    let road = ((road * tone.over) >> 12).min(ALL);
                    lay(&mut col[0][k], part(0.075), road);
                    lay(&mut col[1][k], street.stone, road);
                    lay(&mut col[3][k], 0, road);
                    if let Some(odd) = odd.as_mut().filter(|_| ODD) {
                        odd.bridge[k] = odd.bridge[k].max(road as i16);
                    }
                }
            }
            // (There are four lamps to a block, down each side.)
            let edge = far - street.wide;
            if edge.abs() < tone.lamp.reach {
                let lamp = tone.lamp.at(self.fall, edge, i32::from((along[k] << 2 ^ 0x8000) as i16) >> 2);
                light(&mut hot[0][k], of(lamp, street.lamps[0]));
                light(&mut hot[1][k], of(lamp, street.lamps[1]));
            }
            let lane = far - street.lane;
            if lane.abs() < tone.car.reach {
                let side = &street.sides[usize::from(off <= 0)];
                let on = ((i64::from(along[k] - 0x8000) * i64::from(street.over)) >> 16) as i32 + side.part;
                let x = (((on & 0xffff) - 0x8000) * street.long) >> 16;
                let car = side.count + (on >> 16);
                if x.abs() < tone.car.reach && self.cars[side.cars & 511][(car >> 5 & 7) as usize] >> (car & 31) & 1 != 0 {
                    light(&mut hot[if off > 0 { 2 } else { 1 }][k], tone.car.at(self.fall, lane, x));
                }
            }
        });
    }

    /// The motorway: eight lanes of it, one half white and the other red,
    /// thick with traffic.
    #[inline(never)]
    fn motorway(&self, run: &mut Run, odd: &mut Odd) {
        let (frame, px) = (self.frame, run.tone.px);
        each(odd.road & run.seen, |k| {
            let way = odd.way[k] as f32 * (1.0 / ONE);
            let far = way.abs();
            let road = part(smoothstep(0.36 + px, 0.36 - px, far));
            odd.paved[k] = road as i16;
            for (col, new) in run.col.iter_mut().zip([part(0.1), part(0.03), 0, 0]) {
                lay(&mut col[k], new, road);
            }
            for hot in &mut run.hot {
                lay(&mut hot[k], 0, of(road, part(0.85)));
            }
            let side = usize::from(way <= 0.0);
            let y = run.at[1][k] - 0x8000;
            let lane = floor(far * (1.0 / 0.085));
            if lane <= 3.5 {
                let (count, part_way) = frame.lanes[side][lane as usize];
                let at = y as f32 * (1.08 / 0.52 / ONE) + part_way;
                let n = floor(at);
                if hash2(v2(count + n, lane + if side == 0 { 9.0 } else { -9.0 })) >= 0.32 {
                    let over = 1.0 / max(0.022, 0.8 * px);
                    let car = self.fall.at(square((far - (lane + 0.5) * 0.085) * over) + square((at - n - 0.5) * (0.52 / 1.8) * over)) * min(0.026 * over, 1.0);
                    light(&mut run.hot[2 - side][k], part(1.1 * car));
                }
            }
            light(if side == 0 { &mut odd.col[1][k] } else { &mut run.col[2][k] }, of(road, part(0.055)));
            let edge = odd.way[k].abs() - whole(0.4);
            if edge.abs() < run.tone.bank.reach {
                // (There are 2.7 of its lamps to a block.)
                let from = whole((frame.block[1] * 2.7).rem_euclid(1.0) as f32);
                let along = ((((i64::from(y) * i64::from(whole(2.7))) >> 16) as i32 + from) & 0xffff) - 0x8000;
                let lamp = run.tone.bank.at(self.fall, edge, (along * part(0.4)) >> 14);
                light(&mut run.hot[0][k], of(lamp, part(0.7)));
                light(&mut run.hot[1][k], of(lamp, part(0.3)));
            }
        });
    }

    /// The river, dark, with the lights of its banks let down into it.
    #[inline(never)]
    fn river(&self, run: &mut Run, odd: &mut Odd, ripples: impl Fn() -> ([i16; RUN], [i16; RUN])) {
        let tone = run.tone;
        let (one, two) = if tone.clear > 0 { ripples() } else { ([0; RUN], [0; RUN]) };
        each(odd.water & run.seen, |k| {
            let wet = odd.wet[k];
            let dry = if wet < whole(0.12) { ALL - i32::from(odd.bridge[k]) } else { ALL };
            if wet < 0 {
                let within = of(of(eased(((-wet).min(whole(1.0)) * tone.deep) >> 12), dry), ALL - i32::from(odd.paved[k]));
                let ripple = part(0.4) + ((((i32::from(one[k]) * i32::from(two[k])) >> 15) * part(0.9)) >> 15);
                let lamps = (of(ripple, part(0.1)) * self.fall.whole((-wet * 307) >> 16)) >> 15;
                for (col, new) in run.col.iter_mut().zip([of(ripple, part(0.14)), lamps, 0, 0]) {
                    lay(&mut col[k], new, within);
                }
                lay(&mut odd.col[0][k], ALL, within);
                lay(&mut odd.col[1][k], 0, within);
                for hot in &mut run.hot {
                    lay(&mut hot[k], 0, within);
                }
            }
            let edge = wet - whole(0.06);
            if edge.abs() < tone.bank.reach {
                // (There are three of them to a block.)
                let along = (i32::from((3 * run.at[1][k]) as i16) * 21_846) >> 16;
                light(&mut run.hot[0][k], of(tone.bank.at(self.fall, edge, along), dry));
            }
        });
    }
}

impl Odd {
    fn new(run: &mut Run, river: [i32; RUN], way: [i32; RUN]) -> Odd {
        let mut odd = Odd { wet: river.map(|river| river.abs() - whole(1.9)), way, closed: 0, water: 0, road: 0, bridge: [0; RUN], paved: [0; RUN], col: [[0; RUN]; 2] };
        let (bank, road) = (whole(0.06) + run.tone.bank.reach, whole(0.42) + 2 * run.tone.point);
        for k in 0..RUN {
            let (wet, way) = (odd.wet[k], way[k].abs());
            odd.closed |= u32::from(wet < whole(0.12) || way < whole(0.42)) << k;
            odd.water |= u32::from(wet < bank) << k;
            odd.road |= u32::from(way < road) << k;
            if wet < whole(0.6) {
                // (Nothing glows from out of the water.)
                run.built[k] = less(run.built[k], eased((wet.max(whole(-0.2)) + whole(0.2)) * 5 >> 4) as i16);
            }
        }
        odd
    }
}

// --- what is before it -------------------------------------------------------

/// How many rows apart cloud is worked out, at the most.
const CLOUD_ROWS: usize = 4;

/// Cloud between us and it, lit from below.
fn clouds(s: &Stage, frame: &Frame, strip: &mut Strip) {
    let many = strip.col.len();
    let step = strip.step;
    let place = |y: f32| frame.lens(v2(strip.x, y)) - v2(0.4 * s.pan.x, 0.12 * s.pan.y);
    let on = frame.lean * step;
    let from = place(strip.y);
    if max(from.y, from.y + on.y * many as f32) <= -60.0 {
        // Only the stars are behind it here.
        for i in 0..many {
            if strip.spark[i] != V3::ZERO {
                for k in 0..2 {
                    strip.spark[i] *= 1.0 - 0.8 * smoothstep(0.56, 0.86, fbm(cloud(frame, s.time, from + on * i as f32, k as f32)));
                }
            }
        }
        return;
    }
    // Lower down it is broader, and so worked out at fewer places.
    let least = min(from.y, from.y + on.y * many as f32);
    let (rows, apart) = if least < 60.0 { (1, 4) } else if least < 140.0 { (2, 8) } else { (CLOUD_ROWS, 8) };
    let row = (strip.y / step) as usize;
    let first = row / rows * rows;
    let part = (row - first) as f32 / rows as f32;
    // How much of what is behind the two layers of it they hide, of its
    // light and of its lamps, at so many places.
    let places = many.div_ceil(apart) + 2;
    let mut seen = vec![[1.0; 2]; places];
    for (k, kept) in frame.clouds.iter().enumerate() {
        let line = |row: usize| {
            let from = place((row as f32 + 0.5) * step);
            let mut wisp = vec![0.0; places];
            // (It is not quite a line in the cloud unless the wings are
            // level, so it is taken in pieces.)
            let long = if frame.lean.y.abs() < 0.01 { 64 } else { 16 };
            for (n, piece) in wisp.chunks_mut(long).enumerate() {
                let place = |i: usize| cloud(frame, s.time, from + on * ((long * n + i) * apart) as f32, k as f32);
                let (from, to) = (place(0), place(long));
                along::soft(5, from, (to - from) * (1.0 / long as f32), piece);
            }
            along::smooth(0.56, 0.86, &mut wisp);
            wisp
        };
        // (Only those that rows share are kept, and their places are all as
        // far apart.)
        let kept = |row: usize| kept[row].get_or_init(|| line(row));
        let own;
        let (upper, lower) = if rows > 1 {
            (kept(first), kept(first + rows))
        } else {
            own = line(row);
            (&own, &own)
        };
        for (n, seen) in seen.iter_mut().enumerate() {
            let wisp = upper[n] + (lower[n] - upper[n]) * part;
            if wisp > 0.0 {
                let cover = 0.62 * smoothstep(-60.0, 60.0, from.y + on.y * (n * apart) as f32);
                *seen = [seen[0] * (1.0 - cover * wisp), seen[1] * (1.0 - 0.8 * wisp)];
            }
        }
    }
    let color = s.c[5] * 0.32 + s.c[2] * 0.028;
    for (n, ends) in seen.windows(2).enumerate() {
        let pixels = (n * apart).min(many)..((n + 1) * apart).min(many);
        let ([mut col, mut spark], [next_col, next_spark]) = (ends[0], ends[1]);
        if min(spark, next_spark) < 1.0 {
            let on = [(next_col - col) * (1.0 / apart as f32), (next_spark - spark) * (1.0 / apart as f32)];
            for (of, light) in strip.col[pixels.clone()].iter_mut().zip(&mut strip.spark[pixels]) {
                *of = *of * col + color * (1.0 - col);
                *light *= spark;
                col += on[0];
                spark += on[1];
            }
        }
    }
}

#[inline(always)]
fn cloud(frame: &Frame, t: f32, e: V2, f: f32) -> V2 {
    let z = 260.0 / max(e.y + 150.0 - 60.0 * f, 20.0);
    let c = v2(e.x * z * 0.006 + 1.6 * frame.yaw, z * 2.2) + v2(0.03, 0.42 + 0.2 * f) * (t * (0.5 + 0.5 * f)) + 9.0 * f;
    c * v2(0.8, 1.3)
}

/// The wing, out at the right: its edge, and the light at its tip.
fn wing(s: &Stage, frame: &Frame, strip: &mut Strip) {
    let corner = v2(812.0, 330.0) + 0.05 * s.pan;
    let y = strip.y - corner.y;
    if y > 20.0 {
        for i in strip.within(corner.x - 205.0, 1.0e4) {
            let w = v2(strip.at(i) - corner.x, y);
            // Its leading edge and its trailing one draw together to the tip,
            // and the tip turns up.
            let body = max(max(w.y - 0.33 * w.x - 151.0, -(w.y + 0.4 * w.x)), -w.x - 194.0);
            let up = w - v2(-194.0, 82.0);
            let fin = max(max(-up.y - 27.0, up.y - 4.0), (up.x - 11.0 + 0.3 * (up.y + 27.0)).abs() - 5.0 - 0.13 * (up.y + 27.0));
            let within = smoothstep(0.9, -0.9, min(body, fin));
            if within > 0.0 {
                let skin = 0.5 + 0.5 * smoothstep(60.0, 0.0, w.y + 0.4 * w.x);
                let seam = 1.0 - 0.5 * smoothstep(0.8, 0.2, (modf(w.x + 0.4 * w.y, 58.0) - 29.0).abs());
                strip.col[i] = strip.col[i].mix(s.c[5] * (0.13 * skin * seam), within);
                strip.spark[i] *= 1.0 - within;
            }
        }
    }
    // The light is on the tip of it, and shines on the metal round it.
    let tip = corner + v2(-184.0, 56.0);
    let blink = frame.blink;
    let reach = if blink > 0.0 { 200.0 } else { 75.0 };
    let down = strip.y - tip.y;
    if down.abs() >= reach {
        return;
    }
    let half = (reach * reach - down * down).sqrt();
    let pixels = strip.within(tip.x - half, tip.x + half);
    if pixels.is_empty() {
        return;
    }
    let mut far = vec![0.0; pixels.len()];
    along::far(v2(strip.at(pixels.start) - tip.x, down), v2(strip.step, 0.0), &mut far);
    let mut light = |size: f32, color: V3, spark: bool| {
        let mut much: Vec<f32> = far.iter().map(|far| far * (-1.0 / size)).collect();
        along::exp(&mut much);
        along::add(if spark { &mut strip.spark[pixels.clone()] } else { &mut strip.col[pixels.clone()] }, color, &much);
    };
    light(10.0, s.c[4] * 0.22, false);
    if blink > 0.0 {
        light(30.0, s.c[3] * (0.24 * blink), false);
        light(7.0, s.c[3] * (0.6 * blink), true);
    }
    if down.abs() < 7.0 {
        for i in strip.within(tip.x - 7.0, tip.x + 7.0) {
            let across = strip.at(i) - tip.x;
            strip.spark[i] += s.c[4] * (0.55 * (-(across * across + down * down) * 0.2).fexp());
        }
    }
}
