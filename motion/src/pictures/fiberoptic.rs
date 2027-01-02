// SPDX-License-Identifier: AGPL-3.0-only

//! Fiber Optic: twelve fans of threads about one upright axis, which stand up
//! out of one foot and hang over, a little light leaking out of each all the
//! way and most of it at its end. The lamp turns, the breath of the room moves
//! it, and now and then a thread is nudged and bobs until it has settled.
//!
//! In the measure of its fan a thread at rest is a parabola that never changes;
//! a fan that turns only shows it narrower, and the breath moves it to the side.
//! A nudge makes it another parabola that is never far from the first. So the
//! threads are cut into pieces once, for eight rows of the screen each, and for
//! every frame a piece is only taken to where the nudge, the turn, and the breath
//! have it. Well below its top, eight pieces are worked out at once, from where
//! each passes the borders of its rows and how far a nudge takes it there, and
//! painted a row at a time. Near the top, where it passes is worked out in every
//! row. Where it goes across, a piece goes along with the thread, and is painted
//! a column at a time. Which of the last two it is goes by how flat its fan is
//! seen, so near the top of a thread there are both, and what the one doesn't
//! paint the other does. Eight rows of the screen are painted at once, by one
//! core each.

use std::sync::Arc;

use crate::eights::fiberoptic::{Cut, End, Ends, FANS, Fan, Far, Ground, Hung, Level, MARGIN, Near, Own, Piece, Scene, Sparks, Tables, far_kind, reach, show};
use crate::eights::{Left, Shared, Spare, part14, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const HALF: f32 = 3.141_592_7;
/// The angles between which there are threads: from right of the foot and
/// below it, over it, to left of it and below.
const BETWEEN: (f32, f32) = (-0.9, 4.04);
/// From where on a thread is seen, and where all of its light is, in Sonora's
/// units from the foot; and about its end, how far before and behind it that
/// goes away.
const SOCKET: (f32, f32) = (4.0, 6.0);
const FADE: f32 = 0.5;
/// How far the hardest nudge would swing the end of a thread, in radians, and
/// how quickly it settles.
const NUDGE: f32 = 0.034;
const SETTLES: f32 = 1.3;
/// A piece is well below the top of its thread if it goes no more than so many
/// points across for each down, and the square of how far it is from it is this
/// at least.
const FAR_ACROSS: f32 = 2.5;
const FAR_OFF: f32 = 0.02;
/// How far the glow of an end goes, in Sonora's units.
const GLOW: f32 = 10.0;
/// How many eights of rows may be under way at once.
const PLACES: usize = 8;
/// How many steps of the ground's light are known as they are shown.
const STEPS: usize = 128;

/// How far out a fan's threads go, and how much they sag, by which it is.
fn rank(fan: usize) -> f32 {
    (5 * fan % FANS) as f32 / FANS as f32
}
fn size(fan: usize) -> f32 {
    4.6 + 4.2 * rank(fan)
}
fn sag(fan: usize) -> f32 {
    0.42 + 0.25 * rank(fan)
}

/// How long a thread is that would be so long. (None goes on past the top of its
/// fan.)
fn long(most: f32, sag: f32, sine: f32) -> f32 {
    min(most, 0.49 / (sag * max(sine, 0.3)))
}

/// A thread, let go at some angle from the foot.
struct Thread {
    sine: f32,
    cosine: f32,
    /// How long it is, and how long if its fan had no top; how much more light it
    /// leaks for each part of the way along it; and how the thread lies, at rest,
    /// and swung as far as it ever is to one side and to the other.
    long: f32,
    most: f32,
    more: f32,
    ways: [Bent; 3],
    /// What its cosine has to do with how far from its top it goes as a parabola
    /// does.
    bowed: f32,
    hue: f32,
    shade: f32,
    beat: f32,
    /// How many seconds there are between its nudges, how many of them it has
    /// had at the start, how quickly it bobs, and what it is known by where it is
    /// drawn by lot how hard each of them is.
    wait: f32,
    had: f32,
    bobs: f32,
    lot: f32,
}

impl Thread {
    /// How far it is swung at its end, in radians. Most nudges are light.
    fn swing(&self, t: f32) -> f32 {
        let count = t / self.wait + self.had;
        let since = fract(count) * self.wait;
        let hard = 2.0 * hash2(v2(floor(count), self.lot)) - 1.0;
        NUDGE * hard * hard.abs() * (-SETTLES * since).fexp() * (since * self.bobs).fsin()
    }
    /// The sine and the cosine of the angle it is at, swung so far.
    fn at(&self, swing: f32) -> (f32, f32) {
        turned((self.sine, self.cosine), swing)
    }
}

/// A sine and a cosine once their angle has been turned so far, which is never
/// much.
fn turned((sine, cosine): (f32, f32), swing: f32) -> (f32, f32) {
    let less = 0.5 * swing * swing;
    (sine + swing * cosine - less * sine, cosine - swing * sine - less * cosine)
}

/// The parabola a thread is: at rest, or swung so far that it is turned by
/// `bend` for all of its length. (Of what the nudge does, only what goes by its
/// square is left out: none is large enough for that to be seen.)
#[derive(Clone, Copy)]
struct Bent {
    bend: f32,
    sag: f32,
    /// Where its top is along it, and where its end.
    top: f32,
    long: f32,
}

/// The same for one that bobs so quickly: at rest, and swung the farthest it ever
/// is, either way.
fn ways((sine, cosine): (f32, f32), sag: f32, most: f32, bobs: f32) -> [Bent; 3] {
    let at = (bobs / SETTLES).atan() / bobs;
    let farthest = NUDGE * (-SETTLES * at).exp() * (bobs * at).sin();
    [0.0, -farthest, farthest].map(|swing| {
        let long = long(most, sag, turned((sine, cosine), swing).0);
        let bend = swing / long;
        let sag = sag - bend * cosine;
        Bent { bend, sag, top: sine / (2.0 * sag), long }
    })
}

/// The threads of a song, fan by fan. They are counted along the angle, so many
/// of them to half a round, and each is a little to the side of where it is
/// counted.
struct Song {
    threads: Vec<Thread>,
    from: [usize; FANS + 1],
}

fn song(seed: f32) -> Song {
    let mut song = Song { threads: Vec::new(), from: [0; FANS + 1] };
    for fan in 0..FANS {
        let one = HALF / (30.0 + 22.0 * rank(fan));
        for k in floor(BETWEEN.0 / one) as i32 - 1..=floor(BETWEEN.1 / one) as i32 + 2 {
            let h = hash22(v2(k as f32, 3.0 + 11.0 * fan as f32 + seed));
            let angle = (k as f32 + 0.7 * (h.x - 0.5)) * one;
            if angle >= BETWEEN.0 && angle <= BETWEEN.1 {
                let (sine, cosine) = angle.sin_cos();
                let (most, bobs) = (0.3 + 0.62 * h.y, 7.6 - 3.4 * h.y);
                let long = long(most, sag(fan), sine);
                song.threads.push(Thread {
                    sine, cosine, long, most, bobs,
                    more: 0.65 / long,
                    ways: ways((sine, cosine), sag(fan), most, bobs),
                    bowed: cosine.abs().powf(0.4),
                    hue: angle * 0.21 + 0.035 * fan as f32 + 0.1 * h.x,
                    shade: 40.0 * h.x,
                    beat: 0.64 + 1.36 * h.y,
                    wait: 3.0 + 3.6 * h.x,
                    had: 7.0 * h.y,
                    lot: (k + 13 * fan as i32) as f32,
                });
            }
        }
        song.from[fan + 1] = song.threads.len();
    }
    song
}

fn part(v: f32) -> i16 {
    (v * 32767.0).clamp(-32767.0, 32767.0) as i16
}
fn whole256(v: f32) -> i16 {
    (v * 256.0).clamp(-32767.0, 32767.0) as i16
}

/// A piece that goes through all of eight rows, well below the top of its thread:
/// where its ends are at rest, how much light leaks out there, how far a nudge
/// takes them, by the bend and by its square, and the rest as the eights want it.
struct Past {
    across: [i16; 2],
    much: [i16; 2],
    aside: [i16; 2],
    more: [i16; 2],
    bow: i16,
    lean: i16,
    kind: i16,
}

/// One that goes across: where its ends are at rest and how far its middle is off
/// the straight line, and how far a nudge takes all of these.
struct Across {
    across: [i16; 2],
    row: [i16; 2],
    much: [i16; 2],
    aside: [i16; 2],
    falls: [i16; 2],
    bow: i16,
    bows: i16,
    lean: i16,
}

/// Between how far across so many places are.
fn between(places: &[f32]) -> [i16; 2] {
    [part(places.iter().copied().fold(f32::MAX, f32::min)), part(places.iter().copied().fold(f32::MIN, f32::max))]
}

/// Where a thread passes at the border of eight rows: how far from its top that
/// is, and one over it; how far along the thread, and how far across; and how far
/// aside a nudge takes it, by the bend and by its square.
#[derive(Clone, Copy)]
struct Edge {
    off: f32,
    over: f32,
    s: f32,
    across: f32,
    aside: f32,
    more: f32,
}

/// One thread as it lies on the screen, whose rows are counted from the foot's.
struct Lie<'a> {
    of: &'a Thread,
    /// How much it sags, and one over that.
    sag: f32,
    over: f32,
    size: f32,
    /// The row of the foot.
    foot: f32,
    /// The square of how far from its top it has to be at least, to be well below
    /// it.
    least: f32,
    /// Where along it there is any light, and where all of it.
    seen: (f32, f32),
    clear: (f32, f32),
}

impl Lie<'_> {
    fn row(&self, way: &Bent, s: f32) -> f32 {
        self.foot + self.size * s * (way.sag * s - self.of.sine)
    }
    /// The square of what a row is off the top by, along the thread.
    fn off(&self, way: &Bent, row: f32) -> f32 {
        (self.of.sine * self.of.sine + 4.0 * way.sag * (row - self.foot) / self.size).max(0.0)
    }
    fn across(&self, way: &Bent, s: f32) -> f32 {
        s * (self.of.cosine - way.bend * self.of.sine * s)
    }
    /// How much light leaks out of it, and how much of that is seen.
    fn leaks(&self, s: f32) -> f32 {
        0.35 + self.of.more * s
    }
    fn much(&self, s: f32) -> f32 {
        let socket = ((s - self.seen.0) / (self.clear.0 - self.seen.0)).clamp(0.0, 1.0);
        self.leaks(s) * socket * socket * (3.0 - 2.0 * socket)
    }

    /// Where it passes at the upper or the lower border of eight rows, on that side
    /// of its top, and what the first and the second part of a bend make of that.
    fn edge(&self, side: f32, square: f32) -> Edge {
        let (off, sine, cosine) = (square.sqrt(), self.of.sine, self.of.cosine);
        let (s, over) = (0.5 * (sine + side * off) * self.over, side / off);
        let on = cosine * s * s * over;
        Edge { off, over, s, across: cosine * s, aside: cosine * on - sine * s * s, more: (2.0 * cosine * s - self.sag * on) * on * over * cosine - 2.0 * sine * s * on }
    }

    /// Its pieces on the way up from the foot (`side` is -1) or on the way down
    /// from the top (1): all of eight rows wherever it ever is there. Well below
    /// the top, how far across it passes goes by the bend and by the square of
    /// that; `near` are the others.
    fn steep(&self, side: f32, bands: i32, far: &mut impl FnMut(usize, [i16; 2], Past), near: &mut impl FnMut(usize, [i16; 2])) {
        // The rows of its upper and its lower end, and between which rows its own
        // end is, if that is on this side.
        let (mut upper, mut lower, mut end) = (f32::MAX, f32::MIN, [f32::MAX, f32::MIN]);
        let mut always = true;
        for way in &self.of.ways {
            let (from, until) = if side < 0.0 { (self.seen.0, way.long.min(way.top)) } else { (self.seen.0.max(way.top), way.long) };
            if from >= until {
                always = false;
                continue;
            }
            let ends = [self.row(way, from), self.row(way, until)];
            (upper, lower) = (upper.min(ends[0].min(ends[1])), lower.max(ends[0].max(ends[1])));
            if until == way.long {
                end = [end[0].min(ends[1]), end[1].max(ends[1])];
            }
        }
        if upper > lower {
            return;
        }
        let (first, last) = ((upper.ceil() as i32).div_euclid(8).max(0), (lower.floor() as i32).div_euclid(8).min(bands - 1));
        let (rest, cosine) = (&self.of.ways[0], self.of.cosine);
        let (least, rise) = (self.least, 4.0 * self.sag / self.size);
        // (It comes out of the socket within a row or two.)
        let socket = self.row(rest, 0.5 * (self.seen.0 + self.clear.0));
        let most = self.of.ways[1].bend.abs().max(self.of.ways[2].bend);
        let mut before: Option<(i32, Edge)> = None;
        for band in first..=last {
            let row = (8 * band) as f32;
            let square = self.of.sine * self.of.sine + rise * (row - self.foot);
            if square < least {
                let reaches = [1, 2].map(|n| {
                    let way = &self.of.ways[n];
                    [row, row + 7.0].map(|row| self.across(way, 0.5 * (self.of.sine + side * self.off(way, row).sqrt()) / way.sag))
                });
                near(band as usize, between(reaches.as_flattened()));
                continue;
            }
            // In how many of these rows it is still in the socket. (One that is on
            // the way down comes out of it only if it hangs down from the foot.)
            let within = if side < 0.0 { row + 7.0 - socket.floor() } else if rest.top < self.clear.0 { socket.ceil() - row } else { 0.0 }.clamp(0.0, 8.0) as i16;
            if within == 8 {
                continue;
            }
            let upper = match before {
                Some((at, edge)) if at == band => edge,
                _ => self.edge(side, square),
            };
            let lower = self.edge(side, square + 8.0 * rise);
            let middle = (square + 4.0 * rise).sqrt();
            let moves = |edge: &Edge| most * (edge.aside.abs() + edge.more.abs() * most);
            far(band as usize, between(&[upper.across - moves(&upper), upper.across + moves(&upper), lower.across - moves(&lower), lower.across + moves(&lower)]), Past {
                across: [part(upper.across), part(lower.across)],
                much: [part(self.leaks(upper.s)), part(self.leaks(lower.s))],
                aside: [part(upper.aside / 8.0), part(lower.aside / 8.0)],
                more: [part(upper.more / 64.0), part(lower.more / 64.0)],
                bow: part(side * 0.5 * cosine * self.over * (middle - 0.5 * (upper.off + lower.off))),
                lean: whole256(0.5 * (cosine * (upper.over + lower.over)).abs()),
                kind: far_kind(!always || (row <= end[1] + 1.0 && row + 8.0 >= end[0] - 1.0), within, side < 0.0),
            });
            before = Some((band + 1, lower));
        }
    }

    /// What of it goes across, as it lies in every eight rows, with `reach` more
    /// above and below, where its light still comes in, and as many as a nudge
    /// may take it there.
    fn level(&self, reach: f32, bands: i32, put: &mut impl FnMut(usize, [i16; 2], Across)) {
        // From where to where it goes four points across for each one down, and
        // a little more, as that is elsewhere on it while it is swung.
        let (sine, cosine, rest) = (self.of.sine, self.of.cosine, &self.of.ways[0]);
        let (top, wide) = (rest.top, cosine.abs() / (6.4 * self.sag));
        let (from, until) = ((top - wide).max(self.seen.0), (top + wide).min(self.seen.1));
        if from >= until {
            return;
        }
        // Where a nudge takes a place on it: aside and down, by how far it is
        // bent. Its end may also come to be farther along it, or less far.
        let longer = if self.of.long < self.of.most && sine > 0.3 { -self.of.long * self.of.long * cosine / sine } else { 0.0 };
        let goes = |s: f32| {
            let more = if s >= self.clear.1 { longer } else { 0.0 };
            [more * cosine - sine * s * s, more * (2.0 * self.sag * s - sine) - cosine * s * s]
        };
        let most = [from, until].map(|s| goes(s)[1].abs()).into_iter().fold(0.0, f32::max) * self.of.ways[2].bend * self.size;
        let reach = reach + most;
        let ends = [self.row(rest, from), self.row(rest, until)];
        let highest = if top > from && top < until { self.row(rest, top) } else { ends[0].min(ends[1]) };
        let first = (((highest - reach - 7.0) / 8.0).ceil() as i32).max(0);
        let last = (((ends[0].max(ends[1]) + reach) / 8.0).floor() as i32).min(bands - 1);
        for band in first..=last {
            let base = 8.0 * band as f32;
            // Where it is above the last of these rows, less where it is still
            // above the first.
            let half = |row: f32| self.off(rest, row).sqrt() / (2.0 * self.sag);
            let (outer, inner) = (half(base + 7.0 + reach), if base - reach > self.row(rest, top) { half(base - reach) } else { 0.0 });
            let sides = if inner > 0.0 { [(top - outer, top - inner), (top + inner, top + outer)] } else { [(top - outer, top + outer), (0.0, 0.0)] };
            for (a, b) in sides {
                for (c, d) in [(self.seen.0, self.clear.0), (self.clear.0, self.clear.1), (self.clear.1, self.seen.1)] {
                    let (a, b) = (a.max(c).max(from), b.min(d).min(until));
                    if a >= b {
                        continue;
                    }
                    let (middle, near) = (0.5 * (a + b), if top > a && top < b { 0.0 } else { (a - top).abs().min((b - top).abs()) });
                    let row = |s: f32| self.row(rest, s) - base;
                    let ends = [a, b];
                    // (Its light goes away over the last of it.)
                    let much = ends.map(|s| part(self.much(s) * ((self.seen.1 - s) / (self.seen.1 - self.clear.1)).clamp(0.0, 1.0)));
                    let places = self.of.ways.each_ref().map(|way| ends.map(|s| cosine * s + way.bend * goes(s)[0]));
                    put(band as usize, between(places.as_flattened()), Across {
                        across: places[0].map(part),
                        row: ends.map(|s| whole256(row(s))),
                        much,
                        aside: ends.map(|s| part(goes(s)[0] / 8.0)),
                        falls: ends.map(|s| whole256(goes(s)[1] * self.size / 8.0)),
                        bow: whole256(row(middle) - 0.5 * (row(a) + row(b))),
                        bows: whole256(0.25 * (b - a) * (b - a) * cosine * self.size / 8.0),
                        lean: whole256(cosine.abs() / max(2.0 * self.sag * near - 0.06, 0.001)),
                    });
                }
            }
        }
    }
}

/// Cuts all threads into pieces, for one place of the foot, in rows, and so many
/// points to the lamp's body.
fn hang(song: &Song, foot: f32, body: f32, step: f32, high: usize) -> Hung {
    let bands = high.div_ceil(8);
    // (About as many as there are, so that the room for them is had at once.)
    let mut far = Vec::with_capacity(12 * song.threads.len());
    let (mut near, mut level) = (Vec::with_capacity(5 * song.threads.len()), Vec::with_capacity(5 * song.threads.len()));
    for fan in 0..FANS {
        let (size, sag) = (size(fan) * body, sag(fan));
        let units = size * step;
        // From how far off its top on a piece goes as a parabola does, to less than
        // a sixth of a point.
        let bowed = (330.0 * sag * sag / (size * size)).powf(0.4);
        let (over, seen, clear, fade) = (1.0 / sag, SOCKET.0 / units, SOCKET.1 / units, FADE / units);
        let list = |band: usize| (FANS * band + fan) as u16;
        let lies = || (song.from[fan]..song.from[fan + 1]).map(|n| {
            let of = &song.threads[n];
            let steep = of.cosine * of.cosine * (1.0 / (FAR_ACROSS * FAR_ACROSS));
            (n as u16, Lie { of, sag, over, size, foot, least: FAR_OFF.max(steep).max(bowed * of.bowed), seen: (seen, of.long + fade), clear: (clear, of.long - fade) })
        });
        // Those that lie beside each other come one after another, so that
        // eight of them are out of sight together.
        for side in [-1.0, 1.0] {
            for (whose, lie) in lies() {
                lie.steep(side, bands as i32, &mut |band, reach, of| far.push(Piece { list: list(band), whose, reach, of }), &mut |band, reach| near.push(Piece { list: list(band), whose, reach, of: side < 0.0 }));
            }
        }
        for (whose, lie) in lies() {
            lie.level(reach(step), bands as i32, &mut |band, reach, of| level.push(Piece { list: list(band), whose, reach, of }));
        }
    }
    let far = Cut::new(FANS * bands, song.threads.len(), &far, |to: &mut Far, i, piece: &Past| {
        for end in 0..2 {
            (to.across[end].0[i], to.much[end].0[i]) = (piece.across[end], piece.much[end]);
            (to.aside[end].0[i], to.more[end].0[i]) = (piece.aside[end], piece.more[end]);
        }
        (to.bow.0[i], to.lean.0[i], to.kind.0[i]) = (piece.bow, piece.lean, piece.kind);
    });
    let near = Near::new(FANS * bands, song.threads.len(), &near);
    let level = Cut::new(FANS * bands, song.threads.len(), &level, |to: &mut Level, i, piece: &Across| {
        for end in 0..2 {
            (to.across[end].0[i], to.row[end].0[i], to.much[end].0[i]) = (piece.across[end], piece.row[end], piece.much[end]);
            (to.aside[end].0[i], to.falls[end].0[i]) = (piece.aside[end], piece.falls[end]);
        }
        (to.bow.0[i], to.bows.0[i], to.lean.0[i]) = (piece.bow, piece.bows, piece.lean);
    });
    let own = song.threads.iter().map(|of| Own { sine: of.sine, cosine: of.cosine, more: of.more }).collect();
    Hung::new(own, far, near, level, bands)
}

struct Frame {
    tables: Arc<Box<Tables>>,
    fans: [Fan; FANS],
    hung: Arc<Hung>,
    colors: Vec<[i16; 4]>,
    rows: Vec<i16>,
    ends: Ends,
    first: V2,
    ground: Ground,
    known: Arc<Vec<i16>>,
    painted: Shared<Vec<i16>, PLACES>,
}

impl Frame {
    fn scene(&self) -> Scene<'_> {
        Scene { tables: &self.tables, fans: &self.fans, hung: &self.hung, colors: &self.colors, rows: &self.rows, ends: &self.ends }
    }
}

/// How a fan is seen now: how flat, how much of its light there is, how far
/// round it has turned, and what the breath does to it.
struct Now {
    flat: f32,
    shown: f32,
    sine: f32,
    bend: f32,
    spread: f32,
}

fn now(fan: usize, t: f32) -> Now {
    let f = fan as f32;
    let (sine, flat) = (HALF * (f + 0.35 * hash1(f + 2.0)) / FANS as f32 + modf(0.104 * t, TAU)).sin_cos();
    Now { flat, shown: smoothstep(0.03, 0.34, flat.abs()), sine, bend: 0.045 * (t * 0.4 + 1.7 * f).sin(), spread: 0.07 * (t * 0.64 + 5.0 * f).sin() }
}

impl Now {
    /// The same as the C wants it: `size` is how many points the fan's own is,
    /// `units` how many of Sonora's, and `foot` where the foot is on a screen so
    /// many points wide.
    fn fan(&self, size: f32, units: f32, sag: f32, foot: V2, wide: usize) -> Fan {
        let whole = |v: f32| (v + if v < 0.0 { -0.5 } else { 0.5 }).clamp(-32767.0, 32767.0) as i16;
        // How far across, as a part of the size, can still be on the screen,
        // the breath taking it a little to either side.
        let (left, right) = ((-8.0 - foot.x) / size - 0.08, (wide as f32 + 8.0 - foot.x) / size + 0.08);
        let (left, right) = (if left < 0.0 { left * 1.17 } else { left / 1.17 }, if right > 0.0 { right * 1.17 } else { right / 1.17 });
        let over = 1.0 / if self.flat < 0.0 { min(self.flat, -0.001) } else { max(self.flat, 0.001) };
        let (one, other) = (left * over, right * over);
        Fan {
            foot: ((foot.x + MARGIN as f32) * 524_288.0) as i32,
            wide: whole(self.flat * size * 16.0),
            spread: whole(self.spread * 65_536.0),
            bend: whole(self.bend / size * 67_108_864.0),
            push: whole(self.bend * size * 32.0),
            side: whole(1.6 * self.sine * 2048.0),
            flat: whole(self.flat.abs() * 32_767.0),
            shown: (0.72 * self.shown * 32_767.0) as i16,
            less: (0.28 * self.shown * 32_767.0) as i16,
            least: part(min(one, other)),
            most: part(max(one, other)),
            down: whole(2_097_152.0 / size),
            across: foot.x + MARGIN as f32,
            row: foot.y,
            sag,
            over: 1.0 / size,
            points: self.flat * size,
            spreads: self.spread / size,
            bends: self.bend / size,
            flatness: self.flat,
            socket: [units / (SOCKET.1 - SOCKET.0), SOCKET.0 / (SOCKET.1 - SOCKET.0)],
        }
    }
}

fn hue(s: &Stage, h: f32) -> V3 {
    let h = fract(h) * 4.0;
    let n = (h as usize).min(3);
    let of = [s.c[1], s.c[2], s.c[3], s.c[4], s.c[1]];
    of[n].mix(of[n + 1], h - n as f32)
}

pub fn prepare(s: &Stage) -> Prep {
    static SONG: Once<f32, Song> = Once::new();
    static TABLES: Once<f32, Box<Tables>> = Once::new();
    static HUNG: Once<(f32, f32, f32, (u32, u32)), Hung> = Once::new();
    static KNOWN: Once<([V2; 2], [V3; 2], [f32; 4], (u32, u32)), Vec<i16>> = Once::new();
    static PAINTED: Left<Vec<i16>> = Left::new();
    let seed = floor(s.seed);
    let song = SONG.get(seed, || song(seed));
    let first = s.to_sonora(0.5, 0.5);
    let step = s.to_sonora(1.5, 0.5).x - first.x;
    let (wide, high) = (s.screen.0 as usize, s.screen.1 as usize);
    let (ring, art) = (s.ring, s.art);
    let of = |n: usize| mix(ring[n], art[n], s.mv[0]);
    let body = of(2);
    let foot = v2(of(0), of(1) + 0.72 * body);
    // (In points of the screen, for all that is painted.)
    let (at, points) = ((foot - first) / step, body / step);
    let hung = HUNG.get((seed, at.y, points, s.screen), || hang(&song, at.y, points, step, high));
    let t = s.time;
    let mut fans = [Fan::default(); FANS];
    // Of each thread: the color of the light that leaks out of it and how far it
    // is bent, and the row it ends in (`Scene` says how).
    let (mut colors, mut rows) = (Vec::with_capacity(song.threads.len()), Vec::with_capacity(song.threads.len()));
    let mut ends = Vec::new();
    let four = |c: V3| { let [r, g, b] = part14(c); [r, g, b, 0] };
    let (deep, stir) = (GLOW / step, 1.0 + 0.6 * s.mv[3]);
    for fan in 0..FANS {
        let (now, size, sag) = (now(fan, t), size(fan) * points, sag(fan));
        fans[fan] = now.fan(size, size * step, sag, at, wide);
        let threads = &song.threads[song.from[fan]..song.from[fan + 1]];
        if now.shown <= 0.0 {
            colors.resize(colors.len() + threads.len(), [0; 4]);
            rows.resize(rows.len() + threads.len(), 0);
            continue;
        }
        for thread in threads {
            let hue = hue(s, thread.hue + 0.044 * t);
            let swing = thread.swing(t);
            let (sine, cosine) = thread.at(swing);
            let long = long(thread.most, sag, sine);
            let [r, g, b] = part14(hue * 0.055);
            colors.push([r, g, b, (swing / long * 262_144.0) as i16]);
            // Its end.
            let (x, y) = (now.flat * cosine * long, long * (sag * long - sine));
            let across = at.x + size * (x * (1.0 - now.spread * y) - now.bend * (x * x + y * y));
            let down = at.y + size * y;
            let past = 2.0 * (sag - swing / long * thread.cosine) * long > thread.sine;
            rows.push((down * 32.0) as i16 & !1 | past as i16);
            let seen = across > -deep && across < wide as f32 + deep && down > -deep && down < high as f32 + deep;
            if seen {
                let near = now.shown * (0.72 + 0.28 * (cosine * now.sine * long * 1.6).clamp(-1.0, 1.0));
                let twinkle = near * (0.62 + 0.38 * (t * thread.beat + thread.shade).sin()) * stir;
                let spark = hue * 0.34 + hue.mix(s3(1.0), 0.45) * 0.55;
                ends.push(End { across: ((across + MARGIN as f32) * 32.0) as i32, down: (down * 32.0).floor() as i32, glow: four(hue * (0.12 * twinkle)), spark: four(spark * twinkle) });
            }
        }
    }
    let known = KNOWN.get(([first, foot], [s.c[0], s.c[5]], s.look, s.screen), || ground(s, first, foot, step));
    prepared(Frame {
        tables: TABLES.get(step, || Tables::new(step)),
        fans,
        hung,
        colors,
        rows,
        ends: Ends::new(ends, high.div_ceil(8), deep.ceil() as i32),
        first,
        ground: Ground { dark: four(s.c[0]), glow: four(s.c[5]) },
        known,
        painted: Shared::new(&PAINTED),
    })
}

/// How many numbers there are of each kind in a row of what is known of the
/// ground.
fn apart(s: &Stage) -> usize {
    whole(whole(s.screen.0 as usize) / 8 + 1)
}

/// The ground at every eighth point of every eighth row: how much of its glow
/// there is in the row, and then how each of three colors is shown.
fn ground(s: &Stage, first: V2, foot: V2, step: f32) -> Vec<i16> {
    let shown: Vec<[f32; 3]> = (0..=STEPS).map(|n| {
        let c = s.bound(s.c[0] + s.c[5] * (0.5 * n as f32 / STEPS as f32));
        [c.x, c.y, c.z].map(|v| {
            let v = v.clamp(0.0, 1.0);
            128.0 * 255.0 * if v < 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
        })
    }).collect();
    let (rows, many) = (s.screen.1.div_ceil(8) as usize + 1, apart(s));
    let mut out = vec![0; 4 * many * rows];
    for (n, row) in out.chunks_mut(4 * many).enumerate() {
        let down = first.y + 8.0 * n as f32 * step - foot.y;
        for e in 0..many {
            let across = first.x + 8.0 * e as f32 * step - foot.x;
            let glow = 0.5 * (-(across * across + down * down).sqrt() / 330.0).fexp();
            row[e] = (glow * 32767.0) as i16;
            let at = 2.0 * STEPS as f32 * glow;
            let k = (at as usize).min(STEPS - 1);
            for c in 0..3 {
                row[(c + 1) * many + e] = mix(shown[k][c], shown[k + 1][c], at - k as f32) as i16;
            }
        }
    }
    out
}

pub fn row(s: &Stage, row: &mut Row) {
    static ROOM: Spare<(Sparks, Vec<i16>)> = Spare::new();
    let frame = s.prepared::<Frame>();
    let y = ((row.y - frame.first.y) / row.step + 0.5).max(0.0) as usize;
    let (known, wide, bands) = (4 * apart(s), s.screen.0 as usize, s.screen.1.div_ceil(8) as usize);
    let light = frame.painted.get_ahead(y / 8, bands, |band, old| {
        let mut light = old.unwrap_or_default();
        frame.scene().paint(band, wide, &mut light);
        light
    });
    ROOM.with(|(sparks, ground)| {
        ground.resize(known, 0);
        crate::eights::between([y / 8, y / 8 + 1].map(|n| &frame.known[n * known..(n + 1) * known]), (y % 8) as f32 / 8.0, ground);
        show(s, y, &frame.scene(), &light, &frame.ground, ground, sparks, row.rgba);
    });
}
