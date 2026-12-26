// SPDX-License-Identifier: AGPL-3.0-only

//! Snapshots: instant photographs of the cover, thrown down two deep on a
//! table of painted boards. Every few seconds another falls on top of one of
//! them, and comes up slowly out of its gray.
//!
//! Nearly all of it lies still. So each row is kept as it was painted, and of
//! that only what has changed since is painted again: all of a card that
//! falls, and the picture of one that is still coming up. What does go on all
//! the time, the shine across the cards and the light over the table, is laid
//! on what is kept. A card hides what is beneath it, which is not painted
//! there.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::along;
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Cut, Keeper, Kept, Same, Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);
const PAPER: V3 = v3(0.995, 0.985, 0.965);
/// Half of a card, across and down, and half of the picture on it, whose
/// middle is so far above the card's.
const CARD: V2 = v2(69.0, 82.0);
const PICTURE: f32 = 59.0;
const ABOVE: f32 = 12.0;
/// As much of the picture as is clear of its edges.
const INNER: f32 = 56.0;
/// How far apart the cards are put down, and how far the furthest of one can
/// be from there.
const APART: V2 = v2(182.0, 196.0);
const REACH: f32 = 200.0;
const BOARD: f32 = 58.0;

/// What the shine can do at a pixel: the card whose picture is on top there,
/// and how much light comes to it past the shadows of others.
#[derive(Clone, Copy)]
struct Shine {
    card: u32,
    left: f32,
}
const NO_SHINE: Shine = Shine { card: u32::MAX, left: 0.0 };

/// The rows as they were painted, without shine. With each goes the number of
/// the last frame it was brought up to.
static KEPT: Keeper<V3> = Keeper::new();
static SHINES: Keeper<Shine> = Keeper::new();
static NUMBERS: Keeper<u32> = Keeper::new();
/// The last frame's number, and the cards as they lay in it.
static LAST: Mutex<Option<(u32, Arc<Cards>)>> = Mutex::new(None);
/// Every place for a card there is in sight, in the order they lie.
type Cards = Vec<Option<Card>>;

/// The grain of a card's paper, by every half unit, and what color that is.
static GRAIN: LazyLock<Vec<u8>> = LazyLock::new(|| (0..GRAINS.0 * GRAINS.1).map(|n| (noise(v2((n % GRAINS.0) as f32 + 0.5, (n / GRAINS.0) as f32 + 0.5) * 0.25 - MIDDLE * 0.5) * 255.0 + 0.5) as u8).collect());
const GRAINS: (usize, usize) = (284, 336);
const MIDDLE: V2 = v2(71.0, 84.0);
static PAPERS: LazyLock<[V3; 256]> = LazyLock::new(|| from_fn(|n| PAPER * (0.98 + 0.03 / 255.0 * n as f32)));

// --- the cover --------------------------------------------------------------------

/// The cover, set out to be read quickly.
struct Cover {
    /// What it was made from: the cover and the one before it, how far the one
    /// has taken the place of the other, and how much it is brought up.
    of: [Arc<[V3]>; 2],
    taken: f32,
    full: f32,
    /// A number of its own.
    mark: u32,
    wide: u32,
    high: u32,
    /// Its points, a byte of each color, with one more all round.
    points: Vec<u32>,
    /// What such a byte is as light, in finer steps.
    light: [f32; 1024],
}

static COVER: Mutex<Option<Arc<Cover>>> = Mutex::new(None);

impl Cover {
    fn take(s: &Stage) -> Arc<Cover> {
        let (taken, full) = (if s.cover_look[1] < 0.999 { s.cover_look[1] } else { 1.0 }, s.cover_look[2]);
        let mut last = COVER.lock().unwrap_or_else(PoisonError::into_inner);
        let same = |cover: &&Arc<Cover>| Arc::ptr_eq(&cover.of[0], &s.sleeve.px) && Arc::ptr_eq(&cover.of[1], &s.sleeve_was.px) && cover.taken == taken && cover.full == full;
        if let Some(cover) = last.as_ref().filter(same) {
            return cover.clone();
        }
        let (wide, high) = (s.sleeve.w.max(1), s.sleeve.h.max(1));
        let point = |n: usize| {
            let (x, y) = ((n % (wide + 2)).clamp(1, wide) - 1, (n / (wide + 2)).clamp(1, high) - 1);
            let uv = v2((x as f32 + 0.5) / wide as f32, (y as f32 + 0.5) / high as f32);
            let now = s.sleeve.sample(uv);
            let c = (if taken < 1.0 { s.sleeve_was.sample(uv).mix(now, taken) } else { now }) * 255.0 + 0.5;
            c.x as u32 | (c.y as u32) << 8 | (c.z as u32) << 16
        };
        let new = Arc::new(Cover {
            of: [s.sleeve.px.clone(), s.sleeve_was.px.clone()],
            taken,
            full,
            mark: last.as_ref().map_or(1, |cover| cover.mark.wrapping_add(1)),
            wide: wide as u32,
            high: high as u32,
            points: (0..(wide + 2) * (high + 2)).map(point).collect(),
            light: from_fn(|n| clamp(((n as f32 * 64.0 + 32.0) / 65280.0).powf(2.2) * full, 0.0, 1.0)),
        });
        if last.replace(new.clone()).is_none() {
            keeping(&COVER);
        }
        new
    }

    /// Its light at a place, 1 << 31 being once across it. Past its edges it
    /// is met by its own mirror image, and so on.
    #[inline(always)]
    fn at(&self, u: u32, v: u32) -> V3 {
        let place = |at: u32, many: u32| (((at as i32).unsigned_abs() >> 12) * many >> 11) + 128;
        let (x, y) = (place(u, self.wide), place(v, self.high));
        // How much of each of the four points about it.
        let (part_x, part_y) = (x & 255, y & 255);
        let both = part_x * part_y >> 8;
        let much = [256 + both - part_x - part_y, part_x - both, part_y - both, both];
        let (row, at) = (self.wide as usize + 2, (y >> 8) as usize * (self.wide as usize + 2) + (x >> 8) as usize);
        let four = &self.points[at..at + row + 2];
        let four = [four[0], four[1], four[row], four[row + 1]];
        // (Red and blue go together, each with room above it.)
        let (mut red_blue, mut green) = (0, 0);
        for (point, much) in four.iter().zip(much) {
            red_blue += (point & 0x00ff_00ff) * much;
            green += (point >> 8 & 255) * much;
        }
        let light = |v: u32| self.light[(v >> 6 & 1023) as usize];
        v3(light(red_blue & 0xffff), light(green), light(red_blue >> 16))
    }
}

// --- the cards --------------------------------------------------------------------

struct Card {
    /// A number for how it lies, which is another when that changes.
    lies: u32,
    /// Its middle, its lean (the cosine and the sine), and one over how much
    /// larger it is.
    at: V2,
    way: V2,
    over: f32,
    /// How far it still has to fall, how much of it is there, and how far it
    /// has come up.
    fall: f32,
    show: f32,
    done: f32,
    h: V2,
    h2: V2,
    /// Where its shadow is, from it.
    shift: V2,
    /// What of the cover it is of: the middle of that, and how it is turned
    /// and how much of it there is to a unit.
    of: V2,
    view: V2,
    /// What its film makes of the color, or of gray.
    gray: bool,
    times: V3,
    more: V3,
    /// How far along the way the shine goes a place is, less where that is.
    shine: f32,
    along: V2,
    tape: Option<(V3, V2)>,
    /// Where a row meets it: with its shadow, itself, what it hides, its
    /// picture, and the inside of that; the shine, if there is any; and the
    /// tape.
    cuts: [[Cut; 2]; 5],
    shines: Option<[Cut; 3]>,
    taped: [Cut; 2],
    /// From which height to which it is, with its shadow.
    tall: (f32, f32),
}

/// Turned as `turn` does, by a cosine and a sine.
#[inline(always)]
fn turned(p: V2, way: V2) -> V2 {
    v2(way.x * p.x - way.y * p.y, way.y * p.x + way.x * p.y)
}

/// How far outside a box with round corners a place is.
#[inline(always)]
fn outside(p: V2, half: V2, round: f32) -> f32 {
    let (x, y) = (p.x.abs() - half.x + round, p.y.abs() - half.y + round);
    if x > 0.0 && y > 0.0 { (x * x + y * y).sqrt() - round } else { max(x, y) - round }
}

impl Card {
    /// The card put down for the `n`th time at a place: `since` that, or
    /// since the next was put down on it, if it is not the `last`.
    #[allow(clippy::too_many_arguments)]
    fn new(s: &Stage, cover: &Cover, c: V2, middle: V2, layer: f32, n: f32, since: f32, last: bool) -> Card {
        let (t, jolt) = (s.time, s.mv[3]);
        let lot = modf(n, 11.0);
        let h = hash22(c + v2(31.0 * layer + 7.0 * lot, 3.0));
        let h2 = hash22(c + v2(9.0, 5.0 + 3.0 * lot + 40.0 * layer));
        let fall = if last { 1.0 - smoothstep(0.0, 0.42, since) } else { 0.0 };
        let show = if last { smoothstep(0.0, 0.2, since) } else { 1.0 };
        // (Before a fifteenth and after fourteen, nothing of it changes.)
        let done = match min(if last { smoothstep(1.0, 13.0, since) } else { 1.0 }, 1.0 - 0.5 * jolt * h2.x) {
            done if done < 1.0 / 15.0 => 0.0,
            done if done > 14.01 / 15.0 => 1.0,
            done => done,
        };
        let lean = 0.62 * (h.y - 0.5) + 0.02 * (t * 0.5 + 9.0 * h.x).sin() * jolt;
        let large = 1.0 + 0.3 * fall + 0.02 * jolt * (9.0 * h.x).sin();
        let (at, way, over) = (middle + 44.0 * (h2 - 0.5) - v2(0.0, 40.0 * fall), v2(lean.cos(), lean.sin()), 1.0 / large);
        let shift = turned(v2(4.0, 6.0) * (1.0 + 4.0 * fall), way);

        // Taken from here, or from over there, or much too near.
        let (zoom, aside, turns) = match h.x {
            x if x < 0.3 => (1.0, 0.0, 0.0),
            x if x < 0.62 => (0.62, 0.42, 1.0),
            x if x < 0.84 => (0.36, 0.42, 1.0),
            _ => (1.5, 0.42, 1.0),
        };
        let round: f32 = turns * 0.5 * (h.y - 0.5);
        // Each packet of film had ideas of its own about color.
        let film = |much: V3, more: V3| (1.0 + 0.8 * (much - 1.0), 0.8 * more);
        let kind = (h2.y * 5.0) as i32;
        let (times, more) = match kind {
            0 => film(v3(1.12, 1.0, 0.8), v3(0.05, 0.02, 0.0)),
            1 => film(v3(0.86, 1.0, 1.14), v3(0.0, 0.03, 0.06)),
            2 => film(v3(1.06, 1.0, 0.92), s3(0.02)),
            3 => (s3(0.86), s3(0.12)),
            _ => (WHITE, V3::ZERO),
        };
        // Held down, some of them, with a bit of paper tape.
        let tape = (h.x > 0.72 && last && since > 0.5).then(|| {
            let round = 0.3 * (h2.x - 0.5);
            (if h2.y < 0.4 { s.c[2] } else if h2.y < 0.7 { s.c[3] } else { s.c[4] }, v2(round.cos(), round.sin()))
        });

        let cut = |way: V2, low: V2, high: V2| [Cut::new(v2(way.x, -way.y) * over, low.x, high.x), Cut::new(v2(way.y, way.x) * over, low.y, high.y)];
        let far = CARD + 8.0 + 14.0 * fall;
        let (low, high) = ((shift - far).min(-CARD - 0.7).max(-CARD - 22.0), (shift + far).max(CARD + 0.7).min(CARD + 22.0));
        let up = v2(0.0, ABOVE);
        let cuts = [
            cut(way, low, high),
            cut(way, -CARD - 0.7, CARD + 0.7),
            cut(way, v2(0.72 - CARD.x, 2.5 - CARD.y), v2(CARD.x - 0.72, CARD.y - 2.5)),
            cut(way, -s2(PICTURE + 1.0) - up, s2(PICTURE + 1.0) - up),
            cut(way, -s2(INNER) - up, s2(INNER) - up),
        ];
        let taped = tape.map_or(cuts[1], |(_, bent)| {
            let middle = turned(TAPE, bent);
            cut(turned(way, bent), middle - v2(25.1, 9.1), middle + v2(25.1, 9.1))
        });
        let (shine, along) = (170.0 * (t * 0.13 + 9.0 * h.x).sin(), (v2(way.x, -way.y) * 0.8 + v2(way.y, way.x) * 0.6) * over);
        let shines = (shine > -92.0 - SHINE && shine < 77.0 + SHINE).then(|| [cuts[3][0], cuts[3][1], Cut::new(along, shine - SHINE, shine + SHINE)]);
        let deep = |p: V2| (way.x * p.y - way.y * p.x) * large;
        let corners = [low, high, v2(low.x, high.y), v2(high.x, low.y)].map(deep);
        let (least, most) = corners.iter().fold((f32::MAX, f32::MIN), |(least, most), y| (min(least, *y), max(most, *y)));
        // What tells how it lies from how it lay.
        let told = [n, fall, show, lean, large, tape.is_some() as u8 as f32, cover.mark as f32];
        let lies = told.iter().fold(0x811c_9dc5u32, |sum, v| (sum ^ v.to_bits()).wrapping_mul(0x0100_0193).rotate_left(7)) | 1;
        Card {
            lies,
            at,
            way,
            over,
            fall,
            show,
            done,
            h,
            h2,
            shift,
            of: 0.5 + aside * (h2 - 0.5),
            view: v2(round.cos(), round.sin()) * (zoom / 118.0),
            gray: kind == 2,
            times: times * 0.9,
            more: more * 0.9 + v3(1.0, 0.93, 0.84) * 0.1,
            shine,
            along,
            tape,
            cuts,
            shines,
            taped,
            tall: (at.y + least, at.y + most),
        }
    }

    /// Whether a row meets it at all.
    fn meets(&self, y: f32) -> bool {
        y >= self.tall.0 && y <= self.tall.1
    }

    /// The pixels of a row between some lines on it.
    #[inline(always)]
    fn within(&self, strip: &Strip, cuts: &[Cut]) -> Range<usize> {
        let (from, to) = Cut::within(cuts, strip.y - self.at.y);
        if from < to { strip.within(self.at.x + from, self.at.x + to) } else { 0..0 }
    }

    /// Where on the card some pixels are: the first of them, and the step to
    /// the next.
    #[inline(always)]
    fn walk(&self, strip: &Strip, first: usize) -> (V2, V2) {
        (turned(v2(strip.at(first) - self.at.x, strip.y - self.at.y), self.way) * self.over, self.way * (strip.step * self.over))
    }

    /// Its picture is coming up out of a flat gray-green, the darks first, the
    /// reds last: how much there is of that at a place, of the picture in
    /// gray, and of its color.
    fn up(&self, first: f32, second: f32) -> V3 {
        let d = clamp(self.done * 1.5 - 0.3 * second - 0.1, 0.0, 1.0);
        let (there, red) = (smoothstep(0.0, 0.55, d), smoothstep(0.35, 1.0, d));
        let pale = there * (1.0 - red);
        v3((0.94 + 0.1 * first) * (1.0 - there + 0.4 * pale), 0.6 * pale, there * red)
    }

    /// Where on the cover a place on the picture is, as that is read.
    #[inline(always)]
    fn uv(&self, q: V2) -> (u32, u32) {
        let uv = self.of + turned(q, self.view);
        let whole = |v: f32| (modf(v, 2.0) * 2_147_483_648.0) as u32;
        (whole(uv.x), whole(uv.y))
    }

    /// The picture at a place on it, as far as it has come up.
    #[inline(always)]
    fn look(&self, cover: &Cover, (u, v): (u32, u32), q: V2, up: Option<V3>) -> V3 {
        let ink = cover.at(u, v);
        let dim = 1.0 - (0.34 / (74.0 * 74.0)) * (q.x * q.x + q.y * q.y);
        let color = if self.gray { self.times * luma(ink) } else { ink * self.times } + self.more;
        match up {
            None => color * dim,
            Some(up) => BLANK * up.x + luma(ink) * up.y + color * (dim * up.z),
        }
    }

    /// Somebody has written on it; the date, or who it was.
    fn written(&self, p: V2, paper: V3) -> V3 {
        let (x, h) = (p.x + 34.0, self.h);
        let y = p.y - 64.0 - 0.04 * x;
        if x < 0.0 || x > 40.0 + 34.0 * h.y || y.abs() > 7.0 {
            return paper;
        }
        let wave = 3.6 * (x * 0.55 + 2.0 * (x * 0.17 + 9.0 * h.x).fsin()).fsin() * (0.5 + 0.5 * noise(v2(x * 0.09, 9.0 * h.y)));
        let line = (y - wave - 1.4 * (x * 1.3 + h.x).fsin()).abs();
        if line * 0.7 >= 1.3 || noise(v2(floor(x / 13.0), 9.0 * h.x)) < 0.2 {
            return paper;
        }
        let ink = if h.y < 0.5 { v3(0.3, 0.36, 0.6) } else { v3(0.36, 0.32, 0.34) };
        paper.mix(ink, 0.85 * smoothstep(1.3, 0.4, line * 0.7))
    }
}
const BLANK: V3 = v3(0.6, 0.64, 0.58);
/// How wide the shine is to each side.
const SHINE: f32 = 30.0;
/// Where the middle of the tape is on a card.
const TAPE: V2 = v2(0.0, -80.0);

// --- a frame ----------------------------------------------------------------------

struct Frame {
    number: u32,
    cards: Arc<Cards>,
    /// The cards as they lay in the frame before, and which of them have
    /// changed since: whether as a whole, or only in how far they have come up.
    before: Arc<Cards>,
    changed: Vec<(usize, bool)>,
    kept: Arc<Kept<V3>>,
    shines: Arc<Kept<Shine>>,
    numbers: Arc<Kept<u32>>,
    cover: Arc<Cover>,
    slid: V2,
    /// The boards, by the grain in them.
    boards: [V3; 256],
    /// How much light there is on it all.
    light: Soft<f32>,
    veil: Same,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let slid = 0.4 * s.pan;
    let cover = Cover::take(s);
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    // Two lots of them, one thrown down over the other.
    let mut cards = Vec::with_capacity(96);
    for layer in [0.0, 1.0] {
        let round = 0.12 - 0.26 * layer;
        let first = 5.0 * layer + v2(0.24, 0.31);
        let corners = [low, high, v2(low.x, high.y), v2(high.x, low.y)].map(|corner| turn(corner + slid, round) / APART + first);
        let least = corners.iter().fold(s2(f32::MAX), |least, c| least.min(*c)).floor() - 1.0;
        let most = corners.iter().fold(s2(f32::MIN), |most, c| most.max(*c)).floor() + 1.0;
        for down in least.y as i32..=most.y as i32 {
            for across in least.x as i32..=most.x as i32 {
                let c = v2(across as f32, down as f32);
                let middle = turn((c + 0.5 - first) * APART, -round) - slid;
                if middle.x < low.x - REACH || middle.x > high.x + REACH || middle.y < low.y - REACH || middle.y > high.y + REACH {
                    continue;
                }
                let k = hash22(c + 13.0 * layer + floor(s.seed));
                if layer == 1.0 && k.x < 0.26 {
                    continue;
                }
                // Every one of them is some time put there again: another, on
                // top of where it was. The one before it is there till this
                // one has landed.
                let per = 46.0 + 30.0 * k.y;
                let turns = t / per + k.x;
                let (n, since) = (floor(turns), fract(turns) * per);
                cards.push((since <= 0.5).then(|| Card::new(s, &cover, c, middle, layer, n - 1.0, since, false)));
                cards.push((since > 0.0).then(|| Card::new(s, &cover, c, middle, layer, n, since, true)));
            }
        }
    }
    let cards = Arc::new(cards);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.is_none() {
        keeping(&LAST);
    }
    let (number, before) = last.replace((0, cards.clone())).map_or((1, cards.clone()), |(number, before)| (number, before));
    let number = number.wrapping_add(1).max(2);
    *last = Some((number, cards.clone()));
    let looks = |card: &Option<Card>| card.as_ref().map_or((0, 0.0), |card| (card.lies, card.done));
    let changed = before.iter().zip(&*cards).map(|(was, is)| (looks(was), looks(is))).enumerate();
    let changed = changed.filter(|(_, (was, is))| was != is).map(|(n, (was, is))| (n, was.0 != is.0)).collect();
    let (own, sway) = (s.own(4.0), v2(0.12 * (t * 0.23).sin(), 0.03 * t));
    prepared(Frame {
        number,
        cards,
        before,
        changed,
        kept: KEPT.take(s),
        shines: SHINES.take(s),
        numbers: NUMBERS.take(s),
        cover,
        slid,
        boards: from_fn(|n| {
            let grain = (n as f32 + 0.5) * 128.0 / along::NOISE;
            s.c[0].mix(s.c[1], 0.18 + 0.55 * grain).mix(v3(0.76, 0.66, 0.56), 0.5 * smoothstep(0.7, 0.86, grain))
        }),
        light: Soft::new(s, s2(10.0), |p| 1.0 - 0.08 * smoothstep(0.42, 0.64, fbm3(p * 0.0066 + sway + own))),
        veil: Same::default(),
    })
}

fn both(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    let from = a.start.max(b.start);
    from..a.end.min(b.end).max(from)
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let many = strip.col.len();
    let at = [s.pan.x, s.pan.y];
    let mut whole = false;
    let mut kept = frame.kept.row(&strip, at, 1e-3, |all| {
        all.resize(many, V3::ZERO);
        whole = true;
    });
    let mut shines = frame.shines.row(&strip, at, 1e-3, |all| {
        all.resize(many, NO_SHINE);
        whole = true;
    });
    let mut number = frame.numbers.list(&strip, at, 1, 0);
    frame.bring_up(&strip, whole || number[0].wrapping_add(1) != frame.number && number[0] != frame.number, &mut kept, &mut shines);
    number[0] = frame.number;
    // All of it in the light there is, with the shine on it.
    let mut light = vec![1.0; many];
    frame.light.along(strip.y, strip.x, strip.step, many, |i, much| light[i] = much);
    strip.col.copy_from_slice(&kept);
    along::times(&mut strip.col, &light);
    for (n, card) in frame.cards.iter().enumerate() {
        if let Some(card) = card.as_ref().filter(|card| card.shines.is_some() && card.meets(strip.y)) {
            card.shine(n as u32, &mut strip, &shines, &light);
        }
    }
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.55 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

impl Card {
    /// Glossy: the window goes across it as you tilt it.
    fn shine(&self, n: u32, strip: &mut Strip, shines: &[Shine], light: &[f32]) {
        let Some(cuts) = &self.shines else { return };
        let pixels = self.within(strip, cuts);
        let mut off = v2(strip.at(pixels.start) - self.at.x, strip.y - self.at.y).dot(self.along) - self.shine;
        let on = self.along.x * strip.step;
        for (col, (shine, light)) in strip.col[pixels.clone()].iter_mut().zip(shines[pixels.clone()].iter().zip(&light[pixels])) {
            if shine.card == n {
                *col = col.mix(s3(shine.left * light), 0.17 * smoothstep(SHINE, 0.0, off.abs()));
            }
            off += on;
        }
    }
}

// --- painting it ------------------------------------------------------------------

/// What a row has of a card.
struct Across<'a> {
    n: u32,
    card: &'a Card,
    /// Its pixels with the shadow, those of the card itself, those it hides,
    /// those of the inside of its picture, and those with tape.
    outer: Range<usize>,
    whole: Range<usize>,
    hides: Range<usize>,
    inner: Range<usize>,
    taped: Range<usize>,
}

/// A row while some of it is painted again.
struct Painting<'a> {
    frame: &'a Frame,
    strip: &'a Strip,
    meet: &'a [Across<'a>],
    col: &'a mut [V3],
    shines: &'a mut [Shine],
    room: Vec<i16>,
}

impl Frame {
    /// Paint again what has changed of a row since the frame before, or all
    /// of it.
    fn bring_up(&self, strip: &Strip, whole: bool, col: &mut [V3], shines: &mut [Shine]) {
        let mut again = Vec::new();
        if whole {
            again.push(0..col.len());
        } else {
            for (n, lies) in &self.changed {
                let part = if *lies { 0 } else { 3 };
                for cards in [&self.before, &self.cards].into_iter().skip(usize::from(!*lies)) {
                    again.extend(cards[*n].as_ref().filter(|card| card.meets(strip.y)).map(|card| card.within(strip, &card.cuts[part])));
                }
            }
        }
        again.retain(|pixels| !pixels.is_empty());
        if again.is_empty() {
            return;
        }
        again.sort_unstable_by_key(|pixels| pixels.start);
        let meet: Vec<Across> = self.cards.iter().enumerate().filter_map(|(n, card)| {
            let card = card.as_ref().filter(|card| card.meets(strip.y))?;
            let outer = card.within(strip, &card.cuts[0]);
            again.iter().any(|again| !both(again, &outer).is_empty()).then(|| Across {
                n: n as u32,
                card,
                outer,
                whole: card.within(strip, &card.cuts[1]),
                hides: if card.show < 1.0 { 0..0 } else { card.within(strip, &card.cuts[2]) },
                inner: card.within(strip, &card.cuts[4]),
                taped: if card.tape.is_some() { card.within(strip, &card.taped) } else { 0..0 },
            })
        }).collect();
        let mut painting = Painting {
            frame: self,
            strip,
            meet: &meet,
            room: vec![0; 3 * col.len()],
            col,
            shines,
        };
        let mut done = 0;
        for pixels in again {
            let pixels = pixels.start.max(done)..pixels.end;
            if !pixels.is_empty() {
                done = pixels.end;
                painting.paint(pixels);
            }
        }
    }
}

/// The first of some pixels that are not hidden, up to the next that is.
fn seen(pixels: Range<usize>, above: &[Across]) -> Option<Range<usize>> {
    let mut from = pixels.start;
    while from < pixels.end {
        match above.iter().find(|across| across.hides.contains(&from)) {
            Some(across) => from = across.hides.end,
            None => {
                let next = above.iter().map(|across| across.hides.start).filter(|start| *start > from).min();
                return Some(from..next.map_or(pixels.end, |next| next.min(pixels.end)));
            }
        }
    }
    None
}

impl Painting<'_> {
    fn paint(&mut self, pixels: Range<usize>) {
        let meet = self.meet;
        let mut left = pixels.clone();
        while let Some(part) = seen(left, meet) {
            left = part.end..pixels.end;
            self.table(part);
        }
        for (n, across) in meet.iter().enumerate() {
            let all = both(&pixels, &across.outer);
            let mut left = all.clone();
            while let Some(part) = seen(left, &meet[n..]) {
                left = part.end..all.end;
                self.shadow(across.card, part);
            }
            let all = both(&pixels, &across.whole);
            let mut left = all.clone();
            while let Some(part) = seen(left, &meet[n + 1..]) {
                left = part.end..all.end;
                let inner = both(&part, &across.inner);
                if inner.is_empty() {
                    self.card(across, part.clone());
                } else {
                    self.card(across, part.start..inner.start);
                    self.picture(across, inner.clone());
                    self.card(across, inner.end..part.end);
                }
                self.tape(across.card, both(&part, &across.taped));
            }
        }
    }

    /// The table: boards, painted white some time ago.
    fn table(&mut self, pixels: Range<usize>) {
        let q = v2(self.strip.at(pixels.start), self.strip.y) + self.frame.slid;
        let (step, many) = (self.strip.step, pixels.len());
        let board = floor(q.y / BOARD);
        let (bend, rest) = self.room.split_at_mut(many);
        let (long, rest) = rest.split_at_mut(many);
        let fine = &mut rest[..many];
        along::noise_whole(q * 0.02, v2(step * 0.02, 0.0), bend);
        along::fbm_whole::<1>(v2(q.x * 0.011 + 7.0 * board, q.y * 0.42), v2(step * 0.011, 0.0), Some((bend, 0.5)), long);
        along::noise_whole(v2(q.x * 0.05, q.y * 1.6 + 9.0 * board), v2(step * 0.05, 0.0), fine);
        let seam = 1.0 - 0.24 * smoothstep(27.2, 28.8, (fract(q.y / BOARD) - 0.5).abs() * BOARD);
        self.shines[pixels.clone()].fill(NO_SHINE);
        for ((col, long), fine) in self.col[pixels].iter_mut().zip(long).zip(fine) {
            let grain = (i32::from(*long) * 39322 + i32::from(*fine) * 26214) >> 23;
            *col = self.frame.boards[grain as usize & 255] * seam;
        }
    }

    fn shadow(&mut self, card: &Card, pixels: Range<usize>) {
        let (mut e, on) = card.walk(self.strip, pixels.start);
        let (reach, much) = (8.0 + 14.0 * card.fall, (0.24 - 0.1 * card.fall) * card.show);
        for (col, shine) in self.col[pixels.clone()].iter_mut().zip(&mut self.shines[pixels]) {
            let off = outside(e - card.shift, CARD, 4.0);
            if off < reach && (card.fall <= 0.0 || outside(e, CARD, 2.5) <= 22.0) {
                let left = 1.0 - much * smoothstep(reach, -5.0, off);
                *col *= left;
                shine.left *= left;
            }
            e += on;
        }
    }

    /// The card where it is not only picture: its paper, its edges, and
    /// those of the picture.
    fn card(&mut self, across: &Across, pixels: Range<usize>) {
        let card = across.card;
        let (grain, papers) = (&**GRAIN, &*PAPERS);
        let (mut p, on) = card.walk(self.strip, pixels.start);
        for (col, shine) in self.col[pixels.clone()].iter_mut().zip(&mut self.shines[pixels]) {
            let e = p;
            p += on;
            let off = outside(e, CARD, 2.5);
            if off >= 0.7 {
                continue;
            }
            let at = (e + MIDDLE) * 2.0;
            let mut paper = papers[usize::from(grain[at.y as usize * GRAINS.0 + at.x as usize])];
            let q = v2(e.x, e.y + ABOVE);
            let edge = outside(q, s2(PICTURE), 1.5);
            let mut new = NO_SHINE;
            if edge < 1.0 {
                let up = (card.done < 1.0).then(|| card.up(noise(e * 0.03 + 9.0 * card.h), noise(e * 0.024 + 5.0 * card.h)));
                paper = paper.mix(card.look(&self.frame.cover, card.uv(q), q, up), smoothstep(0.7, -0.7, edge));
                if q.x + q.y <= 0.0 {
                    paper *= 1.0 - 0.13 * smoothstep(2.4, 0.2, (edge + 0.6).abs());
                }
                // (The shine has its own edge.)
                let gray = luma(paper);
                new = Shine { card: across.n, left: gray + (1.0 - gray) * smoothstep(1.0, -1.0, edge) };
            }
            if e.y > 52.0 && card.h2.x > 0.36 {
                paper = card.written(e, paper);
            }
            if off > -2.4 {
                paper *= 1.0 - 0.05 * smoothstep(-2.4, 0.0, off);
            }
            let there = if off > -0.7 { card.show * smoothstep(0.7, -0.7, off) } else { card.show };
            if there >= 1.0 {
                (*col, *shine) = (paper, new);
            } else {
                *col = col.mix(paper, there);
                if there > 0.5 {
                    *shine = new;
                } else {
                    shine.left = mix(shine.left, 1.0, there);
                }
            }
        }
    }

    /// The inside of its picture.
    fn picture(&mut self, across: &Across, pixels: Range<usize>) {
        let (card, cover) = (across.card, &*self.frame.cover);
        let (p, on) = card.walk(self.strip, pixels.start);
        let mut q = v2(p.x, p.y + ABOVE);
        let (mut u, mut v) = card.uv(q);
        let step = turned(on, card.view) * 2_147_483_648.0;
        let (on_u, on_v) = (step.x as i32 as u32, step.y as i32 as u32);
        let mut next = || {
            let now = ((u, v), q);
            q += on;
            u = u.wrapping_add(on_u);
            v = v.wrapping_add(on_v);
            now
        };
        if card.show > 0.5 {
            self.shines[pixels.clone()].fill(Shine { card: across.n, left: 1.0 });
        }
        let cols = &mut self.col[pixels];
        let lay = |col: &mut V3, look: V3| *col = if card.show < 1.0 { col.mix(look, card.show) } else { look };
        if card.done >= 1.0 {
            for col in cols {
                let (uv, q) = next();
                lay(col, card.look(cover, uv, q, None));
            }
            return;
        }
        // How far it has come up is known at every fourth pixel, and goes
        // evenly between.
        const RUN: usize = 4;
        let places = cols.len() / RUN + 2;
        let (first, rest) = self.room.split_at_mut(places);
        let second = &mut rest[..places];
        along::noise_whole(p * 0.03 + 9.0 * card.h, on * (0.03 * RUN as f32), first);
        along::noise_whole(p * 0.024 + 5.0 * card.h, on * (0.024 * RUN as f32), second);
        let up = |n: usize| card.up(f32::from(first[n]) * (1.0 / along::NOISE), f32::from(second[n]) * (1.0 / along::NOISE));
        let mut here = up(0);
        for (n, cols) in cols.chunks_mut(RUN).enumerate() {
            let there = up(n + 1);
            let more = (there - here) * (1.0 / RUN as f32);
            for col in cols {
                let (uv, q) = next();
                lay(col, card.look(cover, uv, q, Some(here)));
                here += more;
            }
            here = there;
        }
    }

    fn tape(&mut self, card: &Card, pixels: Range<usize>) {
        let Some((hue, bent)) = card.tape else { return };
        for i in pixels {
            let (e, _) = card.walk(self.strip, i);
            let u = turned(e - TAPE, bent);
            let ragged = if fract(u.y / 3.0) >= 0.5 { 1.4 } else { 0.0 };
            let off = max(u.x.abs() - 23.0 - ragged, u.y.abs() - 8.4);
            if off < 0.7 && outside(e, CARD, 2.5) < 0.7 {
                let light = if fract((u.x + u.y) / 9.0) >= 0.5 { 0.64 } else { 0.4 };
                self.col[i] = self.col[i].mix(hue.mix(WHITE, light), 0.8 * smoothstep(0.7, -0.7, off));
            }
        }
    }
}
