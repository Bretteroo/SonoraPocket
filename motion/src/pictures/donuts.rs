// SPDX-License-Identifier: AGPL-3.0-only

//! Donuts: trays of them on checked paper, iced and sprinkled, going by and
//! hopping a little to the beat.
//!
//! What is a donut's own never changes: its icing's edge by the way round it,
//! its shadow, and where its sprinkles are. That is worked out when it comes
//! into sight. Each frame says where the donuts are, how far they have
//! turned, and where that leaves their sprinkles. A row is then paper and
//! shadows where no donut covers them, and across each donut the parts where
//! there is only icing, and those where its edges and the dough are, stepped
//! along in whole numbers.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::along;
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Bands, Cut, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);

/// How far apart the donuts are set out, across and down, and how large the
/// squares of the paper are.
const APART: V2 = v2(118.0, 102.0);
const CHECK: f32 = 22.0;
/// Which way the light is.
const LIGHT: V2 = v2(-0.55, -0.83);

/// A donut's lengths go in whole numbers, so many to a unit; a part of one is
/// so many of `ALL`, which is this many bits.
const PARTS: f32 = 256.0;
const ALL: i32 = 15;
const WHOLE: f32 = 32768.0;
/// What is stepped along a row has more to a unit, for the steps to come out.
const FINE: f32 = 65536.0;
/// Half of a soft edge.
const SOFT: i32 = (0.7 * PARTS) as i32;
/// How far in from its edge the icing is darker.
const DARK: i32 = (2.6 * PARTS) as i32;
/// How far in the sprinkles begin, and are all there.
const FLUNG: (i32, i32) = ((1.5 * PARTS) as i32, (3.5 * PARTS) as i32);

struct Tables {
    /// By the square of how far from its middle a place is: how far that is,
    /// and one over it, in `NEAR` parts.
    far: [(u16, u16); FARS],
    /// An edge, by how far past it a place is.
    edge: [f32; 2 * SOFT as usize + 1],
    /// How dark the icing is by its edge, by how far in.
    dark: [f32; DARK as usize / 4 + 1],
    /// How strong the shine is: by how far from its middle line a place is,
    /// and by how much it is toward the light.
    shine: ([f32; 128], [f32; 64]),
    /// A line of the thread, by how far from one to the next; and how far it
    /// sways, by the way along it.
    thread: [f32; 256],
    sway: [i32; 512],
    /// How white the dust makes it, by the noise it lies in.
    dust: [f32; 512],
    /// A sprinkle in its shade: how much is left of what is beneath, and how
    /// much there is of the sprinkle.
    bar: [[(f32, f32); BAR.1]; BAR.0],
}
const FARS: usize = 2560;
const NEAR: f32 = 524_288.0;

/// How many steps a sprinkle is known in on from where its round ends begin,
/// and from one long side to the other; how many to a unit; and where the
/// first is.
const BAR: (usize, usize) = (21, 43);
const BAR_FINE: f32 = 8.0;
const BAR_FROM: f32 = -2.0;
/// How long the straight part of it is to each side, and what it reaches
/// with its shade: along it to each side, and across from here to there.
const BAR_STRAIGHT: f32 = 2.1;
const BAR_LONG: f32 = 4.7;
const BAR_WIDE: (f32, f32) = (-1.75, 3.3);

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    far: from_fn(|n| {
        let far = (n as f32 + 0.5).sqrt();
        ((far * PARTS + 0.5) as u16, (NEAR / far) as u16)
    }),
    edge: from_fn(|n| smoothstep(0.7, -0.7, (n as i32 - SOFT) as f32 / PARTS)),
    dark: from_fn(|n| 1.0 - 0.13 * smoothstep(2.6, 0.0, (n as f32 * 4.0 + 2.0) / PARTS)),
    shine: (from_fn(|n| 0.8 * smoothstep(0.12, 0.03, (n as f32 + 0.5) / 1024.0)), from_fn(|n| smoothstep(0.35, 0.95, (n as f32 + 0.5) / 64.0))),
    thread: from_fn(|n| 0.94 * smoothstep(0.7, -0.7, ((n as f32 + 0.5) / 256.0 - 0.5).abs() * 11.0 - 1.5)),
    sway: from_fn(|n| (3.0 * ((n as f32 - 255.5) * 0.25 * 0.12).sin() * PARTS) as i32),
    dust: from_fn(|n| 0.8 * smoothstep(0.55, 0.8, 0.55 + (n as f32 * 16.0 + 8.0) / along::NOISE)),
    bar: from_fn(|x| {
        from_fn(|y| {
            let u = v2((x as f32 + if x > 0 { 0.5 } else { 0.25 }) / BAR_FINE, (y as f32 + 0.5) / BAR_FINE + BAR_FROM);
            let (shade, bar) = (0.18 * smoothstep(1.4, 0.0, (u - v2(0.0, 0.7)).length() - 1.2), smoothstep(0.6, -0.6, u.length() - 1.15));
            ((1.0 - shade) * (1.0 - bar), bar)
        })
    }),
});

/// The icing's edge is known by quarters of the way round, each by how far
/// across its middle a place is on a circle one unit large, in so many steps.
const STEPS: f32 = 256.0;
const QUARTER: usize = 364;

/// What a donut is, wherever it has got to.
struct Look {
    cell: V2,
    told: (f32, [V3; 6]),
    /// How large it is, and how much it hops and turns for that.
    reach: f32,
    hops: f32,
    turns: V2,
    bitten: bool,
    /// The icing, by how much of the light it has.
    glaze: [V3; 128],
    top: Top,
    /// How far out the icing goes, by the way round, and how far in.
    icing: [(i16, i16); 4 * QUARTER],
    /// How pale the dough is, by how far from its middle line.
    pale: [f32; 160],
    /// How much light its shadow leaves, by the square of how far out.
    shade: [f32; SHADES],
}
const SHADES: usize = 512;

enum Top {
    Sprinkles(Vec<Sprinkle>),
    Thread(V3),
    Dust(V2),
}

struct Sprinkle {
    at: V2,
    way: V2,
    /// Which of the two layers it is of, and where in its square of that,
    /// which it is cut off by.
    layer: usize,
    within: V2,
    hue: V3,
}
const SQUARE: f32 = 8.6;
/// How the second layer is turned from the first: the cosine and the sine.
const LAYER: V2 = v2(0.696_706_7, 0.717_356_1);

struct Donut {
    look: Arc<Look>,
    at: V2,
    /// How much larger it is as it hops, and one over that.
    large: f32,
    over: f32,
    /// How far it has turned: the cosine and the sine.
    way: V2,
    /// Where its shadow falls.
    cast: V2,
}

/// A sprinkle where it lies on the screen.
struct Lying {
    at: V2,
    /// Along it, for a step across the screen and for one down.
    way: V2,
    /// Where a row meets it: along it, across it, and both ways of the square
    /// it is cut off by.
    cuts: [Cut; 4],
    hue: V3,
}

struct Frame {
    slid: V2,
    donuts: Vec<Donut>,
    sprinkles: Vec<Lying>,
    bands: Bands,
    /// The paper, by which square it is and how much grain; and the dough,
    /// by how much of the light it has.
    paper: [[V3; 2 * GRAINS]; 2],
    dough: [V3; 256],
    veil: Same,
}
const GRAINS: usize = 64;
/// What the first of the dough's colors has of the light, and how many bits
/// there are from one to the next.
const DIM: i32 = (0.78 * WHOLE) as i32;
const DIMS: i32 = 6;

static LOOKS: Mutex<Vec<Arc<Look>>> = Mutex::new(Vec::new());

fn icing(s: &Stage, h: f32) -> V3 {
    match h {
        h if h < 0.3 => s.c[2],
        h if h < 0.46 => s.c[3],
        h if h < 0.62 => s.c[4],
        h if h < 0.78 => v3(0.62, 0.38, 0.28),
        h if h < 0.9 => v3(0.99, 0.97, 0.94),
        _ => v3(0.72, 0.62, 0.95),
    }
}

fn candy(h: f32) -> V3 {
    const CANDIES: [V3; 6] = [v3(1.0, 0.3, 0.45), v3(0.25, 0.65, 1.0), v3(1.0, 0.85, 0.2), v3(0.35, 0.8, 0.45), v3(1.0, 0.55, 0.15), WHITE];
    CANDIES[((fract(h) * 6.0) as usize).min(5)]
}

/// Turned as `turn` does, by a cosine and a sine.
#[inline(always)]
fn turned(p: V2, way: V2) -> V2 {
    v2(way.x * p.x - way.y * p.y, way.y * p.x + way.x * p.y)
}

/// And turned back.
#[inline(always)]
fn back(p: V2, way: V2) -> V2 {
    turned(p, v2(way.x, -way.y))
}

fn way(round: f32) -> V2 {
    v2(round.cos(), round.sin())
}

impl Look {
    fn new(s: &Stage, cell: V2) -> Look {
        let (h, h2) = (hash22(cell + 7.0 + floor(s.seed)), hash22(cell + 37.0));
        let reach = 45.0 + 4.0 * h2.x;
        let hue = icing(s, h.x);
        let top = match h.y {
            y if y < 0.55 => Top::Sprinkles(sprinkles(cell, h2.x, reach)),
            y if y < 0.8 => Top::Thread(icing(s, fract(h.x + 0.47))),
            _ => Top::Dust(3.0 * cell),
        };
        Look {
            cell,
            told: (s.seed, s.c),
            reach,
            hops: 0.5 + 0.5 * h2.y,
            turns: h,
            bitten: h2.y >= 0.89,
            glaze: from_fn(|n| hue * (1.0 + 0.12 * ((n as f32 + 0.5) / 64.0 - 1.0))),
            top,
            icing: from_fn(|n| {
                let across = ((n % QUARTER) as f32 + 0.5 - (QUARTER / 2) as f32) / STEPS;
                let a = match n / QUARTER {
                    0 => across.asin(),
                    1 => across.acos(),
                    2 => 0.5 * TAU - across.asin(),
                    _ => -across.acos(),
                };
                let run = 3.6 * (a * 5.0 + 9.0 * h.x).fsin() + 2.2 * (a * 9.0 + 5.0 * h.y).fsin() + 1.2 * (a * 14.0).fsin();
                (((0.885 * reach + 0.62 * run) * PARTS) as i16, ((0.355 * reach + 0.4 * run) * PARTS) as i16)
            }),
            pale: from_fn(|n| 0.55 * smoothstep(0.72, 0.9, (n as f32 + 0.5) / 8.0 / (0.385 * reach))),
            shade: from_fn(|n| {
                let far = ((n as f32 + 0.5) / SHADES as f32).sqrt() * (reach + 7.0);
                1.0 - 0.2 * smoothstep(7.0, -7.0, (far - 0.62 * reach).abs() - 0.38 * reach)
            }),
        }
    }
}

/// The sprinkles of a donut, flung in two layers: at most one in each square.
fn sprinkles(cell: V2, hue: f32, reach: f32) -> Vec<Sprinkle> {
    let mut all = Vec::new();
    let most = 0.885 * reach + 4.4;
    let least = 0.355 * reach - 2.9;
    for layer in 0..2 {
        let b = layer as f32;
        let lie = way(0.8 * b);
        let many = (most / SQUARE) as i32 + 2;
        for n in 0..(2 * many + 1) * (2 * many + 1) {
            let square = v2((n % (2 * many + 1) - many) as f32, (n / (2 * many + 1) - many) as f32) + floor(5.0 * b);
            let z = hash22(square + 3.0 * cell);
            if z.x < 0.34 {
                continue;
            }
            let within = 0.35 + 0.3 * hash22(square + 5.0 + cell);
            let at = back((square + within - 5.0 * b) * SQUARE, lie);
            let far = at.length();
            if far > most + 4.0 || far < least - 4.0 {
                continue;
            }
            all.push(Sprinkle { at, way: way(6.3 * z.y + 0.8 * b), layer, within: within * SQUARE, hue: candy(z.x * 7.0 + hue) });
        }
    }
    all
}

impl Lying {
    fn new(one: &Sprinkle, donut: &Donut) -> Lying {
        let way = turned(one.way, donut.way) * donut.over;
        // In its square, which is turned as its layer is.
        let lie = if one.layer == 0 { donut.way } else { turned(donut.way, LAYER) } * donut.over;
        let along = |way: V2| v2(way.x, -way.y);
        let across = |way: V2| v2(way.y, way.x);
        Lying {
            at: donut.at + back(one.at, donut.way) * donut.large,
            way,
            cuts: [
                Cut::new(along(way), -BAR_LONG, BAR_LONG),
                Cut::new(across(way), BAR_WIDE.0, BAR_WIDE.1),
                Cut::new(along(lie), -one.within.x, SQUARE - one.within.x),
                Cut::new(across(lie), -one.within.y, SQUARE - one.within.y),
            ],
            hue: one.hue,
        }
    }

    /// From which height to which it is.
    fn tall(&self, large: f32) -> (f32, f32) {
        let half = (self.way.y.abs() * BAR_LONG + self.way.x.abs() * 0.5 * (BAR_WIDE.1 - BAR_WIDE.0)) * large * large;
        let middle = self.at.y + self.way.x * 0.5 * (BAR_WIDE.0 + BAR_WIDE.1) * large * large;
        (middle - half, middle + half)
    }
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let slid = 0.4 * s.pan + v2(9.0 * t, -4.0 * t);
    let beat = fract(t * 1.75);
    let hop = s.page[2] * (-5.0 * beat).exp() * min(beat * 9.0, 3.14159).sin();
    let (low, high) = (s.to_sonora(0.0, 0.0) + slid, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + slid);

    let mut looks = LOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    if looks.is_empty() {
        keeping(&LOOKS);
    }
    let mut donuts = Vec::with_capacity(48);
    let mut sprinkles = Vec::with_capacity(2048);
    let mut tall = Vec::with_capacity(2048);
    for down in floor(low.y / APART.y) as i32 - 1..=floor(high.y / APART.y) as i32 + 1 {
        let shift = 0.5 * (down & 1) as f32;
        for across in floor(low.x / APART.x - shift) as i32 - 1..=floor(high.x / APART.x - shift) as i32 + 1 {
            let cell = v2(across as f32, down as f32);
            let middle = v2((cell.x + 0.5 + shift) * APART.x, (cell.y + 0.5) * APART.y) + 7.0 * (hash22(cell + 37.0) - 0.5);
            let far = v2(max(low.x - middle.x, middle.x - high.x), max(low.y - middle.y, middle.y - high.y));
            if max(far.x, far.y) > 76.0 {
                continue;
            }
            let at = middle - slid;
            let look = looks.iter().find(|look| look.cell == cell && look.told == (s.seed, s.c)).cloned().unwrap_or_else(|| Arc::new(Look::new(s, cell)));
            let up = hop * look.hops;
            let large = 1.0 + 0.045 * up;
            let donut = Donut { at, large, over: 1.0 / large, way: way(0.09 * t * (look.turns.x - 0.5) + 6.0 * look.turns.y), cast: at + v2(6.0, 8.5) * (1.0 + 0.8 * up), look };
            if let Top::Sprinkles(all) = &donut.look.top {
                for one in all {
                    let lying = Lying::new(one, &donut);
                    tall.push(lying.tall(large));
                    sprinkles.push(lying);
                }
            }
            donuts.push(donut);
        }
    }
    *looks = donuts.iter().map(|donut| donut.look.clone()).collect();
    let paper = from_fn(|down| {
        from_fn(|n| {
            let across = n / GRAINS;
            let grain = ((n % GRAINS) as f32 + 0.5) * 512.0 / along::NOISE;
            s.c[0].mix(s.c[1], 0.18 + 0.32 * (across + down) as f32) * (0.985 + 0.03 * grain)
        })
    });
    let dough = from_fn(|n| s.c[5] * (((n << DIMS) as f32 + 32.0 + DIM as f32) / WHOLE));
    prepared(Frame { slid, donuts, sprinkles, bands: Bands::sort(s, 4.0, tall.into_iter()), paper, dough, veil: Same::default() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let mut room = Room { grain: vec![0; strip.col.len()], dust: vec![0; strip.col.len()], ice: vec![i16::MAX; strip.col.len()] };
    let meet: Vec<Across> = frame.donuts.iter().filter_map(|donut| Across::new(donut, &strip)).collect();
    // The paper, where no donut hides it.
    let mut hidden: Vec<Range<usize>> = meet.iter().flat_map(|across| across.hides.clone()).filter(|pixels| !pixels.is_empty()).collect();
    hidden.sort_unstable_by_key(|pixels| pixels.start);
    let mut from = 0;
    for pixels in hidden {
        paper(frame, &mut strip, &mut room, from..pixels.start);
        from = from.max(pixels.end);
    }
    let end = strip.col.len();
    paper(frame, &mut strip, &mut room, from..end);
    for donut in &frame.donuts {
        donut.shadow(&mut strip);
    }
    for across in &meet {
        across.paint(frame, &mut strip, &mut room);
    }
    let y = strip.y;
    for n in frame.bands.at(y) {
        frame.sprinkles[*n as usize].paint(&mut strip, &room.ice);
    }
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.55 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

/// Room for what is worked out along a part of a row, and how far past the
/// icing's edge each of its pixels is.
struct Room {
    grain: Vec<i16>,
    dust: Vec<i16>,
    ice: Vec<i16>,
}

/// Paper on the trays, waxed, with a check in it.
fn paper(frame: &Frame, strip: &mut Strip, room: &mut Room, pixels: Range<usize>) {
    if pixels.is_empty() {
        return;
    }
    const ONE: f32 = 16_777_216.0;
    let q = v2(strip.at(pixels.start), strip.y) + frame.slid;
    let grain = &mut room.grain[pixels.clone()];
    along::noise_whole(q * 0.6, v2(strip.step * 0.6, 0.0), grain);
    let paper = &frame.paper[modf(floor(q.y / CHECK), 2.0) as usize & 1];
    let (mut square, on) = ((modf(q.x / CHECK, 2.0) * ONE) as u32, (strip.step / CHECK * ONE) as u32);
    for (col, grain) in strip.col[pixels].iter_mut().zip(grain) {
        *col = paper[(square >> 24 & 1) as usize * GRAINS + (*grain >> 9) as usize % GRAINS];
        square += on;
    }
}

/// Half of a line across a circle, so far from its middle.
#[inline(always)]
fn half(reach: f32, down: f32) -> f32 {
    max(reach * reach - down * down, 0.0).sqrt()
}

/// The square of how far each pixel of a row is from a place, each found from
/// the one before it.
struct Squares {
    now: u32,
    on: u32,
    more: u32,
}
/// How many bits there are below a whole one of them.
const SQUARES: u32 = 20;

impl Squares {
    /// From a place on, in steps across; `one` is the square of how many
    /// steps the answer has to a unit.
    #[inline(always)]
    fn new(from: V2, step: f32, one: f32) -> Squares {
        let one = one * (1 << SQUARES) as f32;
        Squares { now: (from.dot(from) * one) as u32, on: ((2.0 * from.x + step) * step * one) as i32 as u32, more: (2.0 * step * step * one) as u32 }
    }

    #[inline(always)]
    fn next(&mut self) -> usize {
        let now = self.now;
        self.now = now.wrapping_add(self.on);
        self.on = self.on.wrapping_add(self.more);
        (now >> SQUARES) as usize
    }
}

impl Donut {
    fn shadow(&self, strip: &mut Strip) {
        let reach = self.look.reach + 7.0;
        let down = strip.y - self.cast.y;
        let wide = half(reach, down);
        if wide == 0.0 {
            return;
        }
        let pixels = strip.within(self.cast.x - wide, self.cast.x + wide);
        // It need not be painted where the donut itself will be.
        let mut from = pixels.start;
        for hidden in Across::new(self, strip).map_or([0..0, 0..0], |across| across.hides) {
            if !hidden.is_empty() {
                self.shade(strip, from..hidden.start.min(pixels.end), down);
                from = from.max(hidden.end);
            }
        }
        self.shade(strip, from..pixels.end, down);
    }

    fn shade(&self, strip: &mut Strip, pixels: Range<usize>, down: f32) {
        if pixels.is_empty() {
            return;
        }
        let reach = self.look.reach + 7.0;
        let mut squares = Squares::new(v2(strip.at(pixels.start) - self.cast.x, down), strip.step, SHADES as f32 / (reach * reach));
        for col in &mut strip.col[pixels] {
            *col *= self.look.shade[squares.next().min(SHADES - 1)];
        }
    }
}

/// What a row has of a donut: all of it, what there is only icing on up to
/// near the icing's edges, and the hole and what is near that.
struct Across<'a> {
    donut: &'a Donut,
    all: Range<usize>,
    iced: Range<usize>,
    inner: Range<usize>,
    hole: Range<usize>,
    /// What it hides altogether, to the left of its hole and to the right.
    hides: [Range<usize>; 2],
}

impl<'a> Across<'a> {
    fn new(donut: &'a Donut, strip: &Strip) -> Option<Across<'a>> {
        let reach = donut.look.reach;
        let down = (strip.y - donut.at.y) * donut.over;
        if down.abs() >= 1.005 * reach + 0.7 {
            return None;
        }
        let within = |far: f32, at: usize| {
            let wide = half(far, down) * donut.large;
            let pixels = strip.within(donut.at.x - wide, donut.at.x + wide);
            if pixels.is_empty() { at..at } else { pixels }
        };
        let all = within(1.005 * reach + 0.7, 0);
        if all.is_empty() {
            return None;
        }
        let end = all.end;
        let iced = if donut.look.bitten { end..end } else { within(0.885 * reach - 7.9, end) };
        let inner = if donut.look.bitten { end..end } else { within(0.355 * reach + 6.4, iced.end) };
        let hole = within(0.235 * reach - 0.7, inner.end);
        // (All but its soft edges, unless it is bitten.)
        let hides = if donut.look.bitten {
            [0..0, 0..0]
        } else {
            let hid = within(1.005 * reach - 0.75, end);
            let open = within(0.235 * reach + 0.75, hid.end);
            [hid.start..open.start, open.end..hid.end]
        };
        Some(Across { donut, all, iced, inner, hole, hides })
    }

    fn paint(&self, frame: &Frame, strip: &mut Strip, room: &mut Room) {
        match &self.donut.look.top {
            Top::Sprinkles(_) => self.with(frame, strip, room, |color, _, _, _| color),
            Top::Thread(hue) => self.with(frame, strip, room, |color, e, ice, _| {
                let tables = &*TABLES;
                let sway = tables.sway[((e[1] >> 14) + 256) as usize & 511];
                let line = tables.thread[(((e[0] >> 8) + sway) * 5958 >> 16) as usize & 255];
                if line.to_bits() == 0 {
                    return color;
                }
                let line = if ice > -DARK { line * smoothstep(-0.5, -2.5, ice as f32 * (1.0 / PARTS)) } else { line };
                color.mix(*hue, line)
            }),
            Top::Dust(_) => self.with(frame, strip, room, |color, _, _, dust| {
                const FROM: i32 = (0.55 * along::NOISE) as i32;
                if dust <= FROM {
                    return color;
                }
                color.mix(WHITE, TABLES.dust[((dust - FROM) >> 4).min(511) as usize])
            }),
        }
    }

    /// With what is on top of the icing, at a place on the donut, so far past
    /// the icing's edge, in so much noise.
    #[inline(always)]
    fn with(&self, frame: &Frame, strip: &mut Strip, room: &mut Room, onto: impl Fn(V3, [i32; 2], i32, i32) -> V3) {
        let (all, iced, inner, hole) = (&self.all, &self.iced, &self.inner, &self.hole);
        if self.donut.look.bitten {
            let hole = if hole.is_empty() { all.end..all.end } else { hole.clone() };
            self.rim::<true>(frame, strip, room, all.start..hole.start, &onto);
            self.rim::<true>(frame, strip, room, hole.end..all.end, &onto);
            return;
        }
        self.rim::<false>(frame, strip, room, all.start..iced.start, &onto);
        self.only_iced(strip, room, iced.start..inner.start, &onto);
        self.rim::<false>(frame, strip, room, inner.start..hole.start, &onto);
        self.rim::<false>(frame, strip, room, hole.end..inner.end, &onto);
        self.only_iced(strip, room, inner.end..iced.end, &onto);
        self.rim::<false>(frame, strip, room, iced.end..all.end, &onto);
    }

    /// Go along some pixels: from where on the donut, as that has turned.
    #[inline(always)]
    fn walk(&self, strip: &Strip, room: &mut Room, pixels: &Range<usize>) -> Walk {
        let donut = self.donut;
        let d = v2(strip.at(pixels.start) - donut.at.x, strip.y - donut.at.y) * donut.over;
        let step = strip.step * donut.over;
        let (e, on) = (turned(d, donut.way), donut.way * step);
        if let Top::Dust(from) = donut.look.top {
            along::noise_whole(e * 0.65 + from, on * 0.65, &mut room.dust[pixels.clone()]);
        }
        let fine = |v: f32| (v * FINE) as i32;
        Walk { squares: Squares::new(d, step, 1.0), from: e, step: on, e: [fine(e.x), fine(e.y)], on: [fine(on.x), fine(on.y)], light: fine(d.dot(LIGHT)), light_on: fine(step * LIGHT.x) }
    }

    /// Where there is only icing.
    #[inline(always)]
    fn only_iced(&self, strip: &mut Strip, room: &mut Room, pixels: Range<usize>, onto: impl Fn(V3, [i32; 2], i32, i32) -> V3) {
        if pixels.is_empty() {
            return;
        }
        let tables = &*TABLES;
        let mut walk = self.walk(strip, room, &pixels);
        room.ice[pixels.clone()].fill(i16::MIN);
        let tube = Tube::new(self.donut.look.reach);
        for (col, dust) in strip.col[pixels.clone()].iter_mut().zip(&room.dust[pixels]) {
            let e = walk.e;
            let (far, over, light) = walk.next(tables);
            let place = Place::new(&tube, far, over, light);
            *col = onto(place.glaze(tables, &self.donut.look), e, i32::MIN, i32::from(*dust));
        }
    }

    /// Where there may be dough as well, and an edge.
    #[inline(always)]
    fn rim<const BITTEN: bool>(&self, frame: &Frame, strip: &mut Strip, room: &mut Room, pixels: Range<usize>, onto: impl Fn(V3, [i32; 2], i32, i32) -> V3) {
        if pixels.is_empty() {
            return;
        }
        let (tables, look) = (&*TABLES, &*self.donut.look);
        let mut walk = self.walk(strip, room, &pixels);
        along::noise_whole(walk.from * 0.5 + 9.0 * look.turns, walk.step * 0.5, &mut room.grain[pixels.clone()]);
        let tube = Tube::new(look.reach);
        let rows = strip.col[pixels.clone()].iter_mut().zip(&mut room.ice[pixels.clone()]).zip(room.grain[pixels.clone()].iter().zip(&room.dust[pixels]));
        for ((col, kept), (grain, dust)) in rows {
            let e = walk.e;
            let (far, over, light) = walk.next(tables);
            let mut ring = (far - tube.line).abs() - tube.wide;
            // Which way from the middle it is, for the icing's edge.
            let [x, y] = [e[0] >> 8, e[1] >> 8];
            let (quarter, across) = if x.abs() > y.abs() { (if x > 0 { 0 } else { 2 }, y) } else { (if y > 0 { 1 } else { 3 }, x) };
            let (out, inner) = look.icing[((quarter * QUARTER + QUARTER / 2) as i32 + (across * over >> 19)) as usize % (4 * QUARTER)];
            let mut ice = (far - i32::from(out)).max(i32::from(inner) - far);
            // A bite out of one in nine, or of whatever was playing when
            // somebody walked by.
            let mut bite = 99.0;
            if BITTEN && x as f32 > (0.77 * look.reach - 6.0) * PARTS {
                let place = v2(e[0] as f32, e[1] as f32) * (1.0 / FINE);
                for b in [-1.0f32, 0.0, 1.0] {
                    bite = min(bite, (place - look.reach * v2(1.02 - 0.05 * b.abs(), 0.29 * b)).length() - 0.2 * look.reach);
                }
                let past = (-bite * PARTS) as i32;
                ring = ring.max(past);
                ice = ice.max(past + (1.4 * PARTS) as i32);
            }
            *kept = ice as i16;
            if ring >= SOFT {
                continue;
            }
            let place = Place::new(&tube, far, over, light);
            let mut color = V3::ZERO;
            if ice > -SOFT {
                // The dough: gold, paler round its waist; it is a tube, and is
                // lit as one.
                let light = ((0.98 * WHOLE) as i32 + (place.slope * (0.16 * WHOLE) as i32 >> ALL)) * ((0.96 * WHOLE) as i32 + (i32::from(*grain) * (0.0806 * WHOLE) as i32 >> ALL)) >> ALL;
                let own = frame.dough[((light - DIM) >> DIMS).clamp(0, 255) as usize];
                color = own.mix(v3(1.0, 0.88, 0.66), look.pale[(place.off.unsigned_abs() as usize >> 5).min(159)]);
                if BITTEN && bite < 5.0 {
                    color = color.mix(v3(1.0, 0.92, 0.76), smoothstep(5.0, 1.5, bite));
                }
            }
            if ice < SOFT {
                let mut glaze = place.glaze(tables, look);
                if ice > -DARK {
                    glaze *= tables.dark[(-ice).max(0) as usize / 4];
                }
                let glaze = onto(glaze, e, ice, i32::from(*dust));
                color = if ice > -SOFT { color.mix(glaze, tables.edge[(ice + SOFT) as usize]) } else { glaze };
            }
            *col = if ring > -SOFT { col.mix(color, tables.edge[(ring + SOFT) as usize]) } else { color };
        }
    }
}

struct Walk {
    squares: Squares,
    /// Where on the donut the first pixel is, and the step to the next; and
    /// the same in whole numbers, going along.
    from: V2,
    step: V2,
    e: [i32; 2],
    on: [i32; 2],
    /// How far toward the light.
    light: i32,
    light_on: i32,
}

impl Walk {
    /// How far from the middle the next pixel is, one over that, and how far
    /// toward the light.
    #[inline(always)]
    fn next(&mut self, tables: &Tables) -> (i32, i32, i32) {
        let (far, over) = tables.far[self.squares.next().min(FARS - 1)];
        let light = self.light;
        self.e = [self.e[0] + self.on[0], self.e[1] + self.on[1]];
        self.light += self.light_on;
        (i32::from(far), i32::from(over), light)
    }
}

/// A donut is a tube: how far out its middle line is, half of how wide it is,
/// and one over that.
struct Tube {
    line: i32,
    wide: i32,
    over: i32,
}

impl Tube {
    #[inline(always)]
    fn new(reach: f32) -> Tube {
        let wide = 0.385 * reach * PARTS;
        Tube { line: (0.62 * reach * PARTS) as i32, wide: wide as i32, over: (WHOLE * 4096.0 / wide) as i32 }
    }
}

/// A place on a tube.
struct Place {
    /// How far outside its middle line, and what part that is of the way to
    /// its side.
    off: i32,
    tube: i32,
    /// How much it is toward the light, and how much it leans that way.
    lit: i32,
    slope: i32,
}

impl Place {
    #[inline(always)]
    fn new(tube: &Tube, far: i32, over: i32, light: i32) -> Place {
        let off = far - tube.line;
        let part = off * tube.over >> 12;
        let lit = (light >> 8) * over >> 12;
        Place { off, tube: part, lit, slope: part * lit >> ALL }
    }

    /// The icing there, with the light on it.
    #[inline(always)]
    fn glaze(&self, tables: &Tables, look: &Look) -> V3 {
        let glaze = look.glaze[((self.slope + 32768) >> 9).clamp(0, 127) as usize];
        if self.lit > (0.35 * WHOLE) as i32 {
            let off = (self.tube + (self.lit * (0.36 * WHOLE) as i32 >> ALL) - (0.02 * WHOLE) as i32).unsigned_abs() as usize >> 5;
            if off < 123 {
                return glaze.mix(WHITE, tables.shine.0[off] * tables.shine.1[(self.lit >> 9).min(63) as usize]);
            }
        }
        glaze
    }
}

impl Lying {
    fn paint(&self, strip: &mut Strip, ice: &[i16]) {
        let down = strip.y - self.at.y;
        let (from, to) = Cut::within(&self.cuts, down);
        if from >= to {
            return;
        }
        let tables = &*TABLES;
        let pixels = strip.within(self.at.x + from, self.at.x + to);
        let d = v2(strip.at(pixels.start) - self.at.x, down);
        let u = turned(d, self.way);
        const BITS: i32 = 13;
        const _: () = assert!(FINE / BAR_FINE == (1 << BITS) as f32);
        let fine = |v: f32| (v * FINE) as i32;
        let (mut x, mut y) = (fine(u.x), fine(u.y - BAR_FROM));
        let (on_x, on_y) = (fine(self.way.x * strip.step), fine(self.way.y * strip.step));
        for (col, ice) in strip.col[pixels.clone()].iter_mut().zip(&ice[pixels]) {
            let past = (x.abs() - (BAR_STRAIGHT * FINE) as i32).max(0) >> BITS;
            let (left, bar) = tables.bar[(past as usize).min(BAR.0 - 1)][((y >> BITS).max(0) as usize).min(BAR.1 - 1)];
            x += on_x;
            y += on_y;
            let ice = i32::from(*ice);
            if ice < -FLUNG.1 {
                *col = *col * left + self.hue * bar;
            } else if ice < -FLUNG.0 {
                let there = smoothstep(-1.5, -3.5, ice as f32 * (1.0 / PARTS));
                *col = col.mix(*col * left + self.hue * bar, there);
            }
        }
    }
}
