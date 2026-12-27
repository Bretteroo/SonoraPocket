// SPDX-License-Identifier: AGPL-3.0-only

//! Fiber Optic: twelve fans of threads about one upright axis, which stand up
//! out of one foot and hang over, a little light leaking out of each all the
//! way and most of it at its end. The lamp turns, and the breath of the room
//! moves it.
//!
//! In the measure of its fan a thread is a parabola that never changes; a fan
//! that turns only shows it narrower, and the breath moves it to the side. So
//! which rows of the screen a thread is in stays the same, and so does how far
//! along it that is. The threads are cut into pieces once: of eight rows, where
//! they go down more than across, and as they lie in eight rows where they go
//! across. For each frame every piece is only taken to where the turn and the
//! breath have it, and painted in one go, a row at a time or a column at a
//! time. Which of the two it is goes by how flat its fan is seen, so near the
//! top of a thread there are both, and what the one doesn't paint the other
//! does. Eight rows of the screen are painted at once, by one core each.

use std::sync::Arc;

use crate::eights::fiberoptic::{Cut, End, Ends, FANS, Fan, Ground, Hung, Level, MARGIN, Scene, Sparks, Steep, Tables, reach, show};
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

/// A thread, let go at some angle from the foot.
struct Thread {
    sine: f32,
    cosine: f32,
    long: f32,
    hue: f32,
    shade: f32,
    beat: f32,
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
                // (None goes on past the top of its fan.)
                let long = min(0.3 + 0.62 * h.y, 0.49 / (sag(fan) * max(sine, 0.3)));
                song.threads.push(Thread { sine, cosine, long, hue: angle * 0.21 + 0.035 * fan as f32 + 0.1 * h.x, shade: 40.0 * h.x, beat: 0.64 + 1.36 * h.y });
            }
        }
        song.from[fan + 1] = song.threads.len();
    }
    song
}

/// A piece of either kind: its two ends and what is said of all of it, as the
/// eights want them.
struct Piece {
    across: [i16; 2],
    down: [i16; 2],
    much: [i16; 2],
    /// How far across it goes for each down, at both ends, or (of the ones that
    /// go across) the rows of both.
    pair: [i16; 2],
    bow: i16,
    /// What part of it a row is, and its rows; or how level it gets.
    on: i16,
    rows: i16,
    whose: i16,
}

fn part(v: f32) -> i16 {
    (v * 32767.0).clamp(-32767.0, 32767.0) as i16
}
fn whole256(v: f32) -> i16 {
    (v * 256.0).clamp(-32767.0, 32767.0) as i16
}

/// One thread as it lies on the screen, whose rows are counted from the foot's.
struct Lie<'a> {
    of: &'a Thread,
    whose: i16,
    sag: f32,
    size: f32,
    /// The row of the foot.
    foot: f32,
    /// Where along it there is any light, and where all of it.
    seen: (f32, f32),
    clear: (f32, f32),
}

impl Lie<'_> {
    fn row(&self, s: f32) -> f32 {
        self.foot + self.size * s * (self.sag * s - self.of.sine)
    }
    /// The square of what a row is off the top by, along the thread.
    fn off(&self, row: f32) -> f32 {
        (self.of.sine * self.of.sine + 4.0 * self.sag * (row - self.foot) / self.size).max(0.0)
    }
    fn much(&self, s: f32) -> f32 {
        let socket = ((s - self.seen.0) / (self.clear.0 - self.seen.0)).clamp(0.0, 1.0);
        let end = ((self.seen.1 - s) / (self.seen.1 - self.clear.1)).clamp(0.0, 1.0);
        let ease = |x: f32| x * x * (3.0 - 2.0 * x);
        (0.35 + 0.65 * s / self.of.long) * ease(socket) * ease(end)
    }

    /// Its pieces of so many rows, on the way up from the foot (`side` is -1)
    /// or on the way down from the top (1).
    fn steep(&self, side: f32, high: i32, put: &mut impl FnMut(usize, Piece)) {
        let top = self.of.sine / (2.0 * self.sag);
        let (from, until) = if side < 0.0 { (self.seen.0, self.seen.1.min(top)) } else { (self.seen.0.max(top), self.seen.1) };
        if from >= until {
            return;
        }
        // From the upper end to the lower.
        let (upper, lower) = if side < 0.0 { (self.row(until), self.row(from)) } else { (self.row(from), self.row(until)) };
        let first = (upper.ceil() as i32).max(0);
        let last = (lower.floor() as i32).min(high - 1);
        // Where its light begins to go away it is cut, too.
        let cuts = [(self.clear.0, side > 0.0), (self.clear.1, side < 0.0)].map(|(s, below)| {
            let row = self.row(s);
            if s <= from || s >= until { -1 } else if below { row.ceil() as i32 } else { row.floor() as i32 }
        });
        let along = |row: f32| {
            let u = self.off(row).sqrt();
            (u, (self.of.sine + side * u) / (2.0 * self.sag))
        };
        let mut at = first;
        while at <= last {
            let band = at / 8;
            let mut to = (8 * (band + 1)).min(last);
            for cut in cuts {
                if cut > at && cut < to {
                    to = cut;
                }
            }
            let (u, s) = along(at as f32);
            // Below its top it goes across less and less for each row down, and
            // no piece is so long that this is seen to go otherwise.
            loop {
                let much = self.off(to as f32) - u * u;
                if to <= at + 1 || u * u > much {
                    break;
                }
                let f = |t: f32| (u * u + t * much).sqrt();
                let off = (f(0.2) - 0.48 * u - 0.64 * f(0.5) + 0.12 * f(1.0)).abs();
                if off * self.size / (2.0 * self.sag) * min(self.of.cosine.abs(), 8.0 * f(1.0)) < 0.15 {
                    break;
                }
                to = at + (to - at + 1) / 2;
            }
            let (v, z) = along(to as f32);
            let middle = along(0.5 * (at + to) as f32).1;
            let many = if to == last { to - at + 1 } else { to - at };
            let many = many.min(8 * (band + 1) - at);
            let across = |s: f32| self.of.cosine * s;
            let lean = |u: f32| whole256(self.of.cosine.abs() / max(u, 0.001));
            let down = |row: i32| ((row as f32 - self.foot) / self.size * 16384.0).clamp(-32767.0, 32767.0) as i16;
            put(band as usize, Piece {
                across: [part(across(s)), part(across(z))],
                down: [down(at), down(to)],
                much: [part(self.much(s)), part(self.much(z))],
                pair: [lean(u), lean(v)],
                bow: part(across(middle) - 0.5 * (across(s) + across(z))),
                on: if to > at { part(1.0 / (to - at) as f32) } else { 0 },
                rows: ((at - 8 * band) << 8 | many) as i16,
                whose: self.whose,
            });
            at += many;
        }
    }

    /// What of it goes across, as it lies in every eight rows, with `reach` more
    /// above and below, where its light still comes in.
    fn level(&self, reach: f32, bands: i32, put: &mut impl FnMut(usize, Piece)) {
        // From where to where it goes four points across for each one down.
        let (top, wide) = (self.of.sine / (2.0 * self.sag), self.of.cosine.abs() / (8.0 * self.sag));
        let (from, until) = ((top - wide).max(self.seen.0), (top + wide).min(self.seen.1));
        if from >= until {
            return;
        }
        let ends = [self.row(from), self.row(until)];
        let highest = if top > from && top < until { self.row(top) } else { ends[0].min(ends[1]) };
        let first = (((highest - reach - 7.0) / 8.0).ceil() as i32).max(0);
        let last = (((ends[0].max(ends[1]) + reach) / 8.0).floor() as i32).min(bands - 1);
        for band in first..=last {
            let base = 8.0 * band as f32;
            // Where it is above the last of these rows, less where it is still
            // above the first.
            let half = |row: f32| (self.off(row)).sqrt() / (2.0 * self.sag);
            let (outer, inner) = (half(base + 7.0 + reach), if base - reach > self.row(top) { half(base - reach) } else { 0.0 });
            let sides = if inner > 0.0 { [(top - outer, top - inner), (top + inner, top + outer)] } else { [(top - outer, top + outer), (0.0, 0.0)] };
            for (a, b) in sides {
                for (c, d) in [(self.seen.0, self.clear.0), (self.clear.0, self.clear.1), (self.clear.1, self.seen.1)] {
                    let (a, b) = (a.max(c).max(from), b.min(d).min(until));
                    if a >= b {
                        continue;
                    }
                    let (middle, near) = (0.5 * (a + b), if top > a && top < b { 0.0 } else { (a - top).abs().min((b - top).abs()) });
                    let row = |s: f32| self.row(s) - base;
                    let down = |s: f32| (s * (self.sag * s - self.of.sine) * 16384.0).clamp(-32767.0, 32767.0) as i16;
                    put(band as usize, Piece {
                        across: [part(self.of.cosine * a), part(self.of.cosine * b)],
                        down: [down(a), down(b)],
                        much: [part(self.much(a)), part(self.much(b))],
                        pair: [whole256(row(a)), whole256(row(b))],
                        bow: whole256(row(middle) - 0.5 * (row(a) + row(b))),
                        on: whole256(self.of.cosine.abs() / max(2.0 * self.sag * near, 0.001)),
                        rows: 0,
                        whose: self.whose,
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
    let (mut steep, mut level) = (Vec::new(), Vec::new());
    for fan in 0..FANS {
        let (size, sag) = (size(fan) * body, sag(fan));
        let units = size * step;
        let lies = || (song.from[fan]..song.from[fan + 1]).map(|n| {
            let of = &song.threads[n];
            Lie { of, whose: n as i16, sag, size, foot, seen: (SOCKET.0 / units, of.long + FADE / units), clear: (SOCKET.1 / units, of.long - FADE / units) }
        });
        // Those that lie beside each other come one after another, so that
        // eight of them are out of sight together.
        for side in [-1.0, 1.0] {
            for lie in lies() {
                lie.steep(side, high as i32, &mut |band, piece| steep.push(((FANS * band + fan) as u16, piece)));
            }
        }
        for lie in lies() {
            lie.level(reach(step), bands as i32, &mut |band, piece| level.push(((FANS * band + fan) as u16, piece)));
        }
    }
    let steep = Cut::new(FANS * bands, &steep, |of: &mut Steep, i, piece| {
        for end in 0..2 {
            (of.across[end].0[i], of.down[end].0[i], of.much[end].0[i], of.lean[end].0[i]) = (piece.across[end], piece.down[end], piece.much[end], piece.pair[end]);
        }
        (of.bow.0[i], of.on.0[i], of.rows.0[i], of.whose.0[i]) = (piece.bow, piece.on, piece.rows, piece.whose);
    });
    let level = Cut::new(FANS * bands, &level, |of: &mut Level, i, piece| {
        for end in 0..2 {
            (of.across[end].0[i], of.down[end].0[i], of.much[end].0[i], of.row[end].0[i]) = (piece.across[end], piece.down[end], piece.much[end], piece.pair[end]);
        }
        (of.bow.0[i], of.lean.0[i], of.whose.0[i]) = (piece.bow, piece.on, piece.whose);
    });
    Hung::new(steep, level, song.threads.len(), bands)
}

struct Frame {
    tables: Arc<Box<Tables>>,
    fans: [Fan; FANS],
    hung: Arc<Hung>,
    colors: Vec<[i16; 4]>,
    ends: Ends,
    first: V2,
    ground: Ground,
    known: Arc<Vec<i16>>,
    painted: Shared<Vec<i16>, PLACES>,
}

impl Frame {
    fn scene(&self) -> Scene<'_> {
        Scene { tables: &self.tables, fans: &self.fans, hung: &self.hung, colors: &self.colors, ends: &self.ends }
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
    /// and `foot` where the foot is across a screen so many of them wide.
    fn fan(&self, size: f32, foot: f32, wide: usize) -> Fan {
        let whole = |v: f32| (v + if v < 0.0 { -0.5 } else { 0.5 }).clamp(-32767.0, 32767.0) as i16;
        // How far across, as a part of the size, can still be on the screen,
        // the breath taking it a little to either side.
        let (left, right) = ((-8.0 - foot) / size - 0.08, (wide as f32 + 8.0 - foot) / size + 0.08);
        let (left, right) = (if left < 0.0 { left * 1.17 } else { left / 1.17 }, if right > 0.0 { right * 1.17 } else { right / 1.17 });
        let over = 1.0 / if self.flat < 0.0 { min(self.flat, -0.001) } else { max(self.flat, 0.001) };
        let (one, other) = (left * over, right * over);
        Fan {
            foot: ((foot + MARGIN as f32) * 524_288.0) as i32,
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
    let mut colors = Vec::with_capacity(song.threads.len());
    let mut ends = Vec::new();
    let four = |c: V3| { let [r, g, b] = part14(c); [r, g, b, 0] };
    let (deep, stir) = (GLOW / step, 1.0 + 0.6 * s.mv[3]);
    for fan in 0..FANS {
        let (now, size, sag) = (now(fan, t), size(fan) * points, sag(fan));
        fans[fan] = now.fan(size, at.x, wide);
        for thread in &song.threads[song.from[fan]..song.from[fan + 1]] {
            let hue = hue(s, thread.hue + 0.044 * t);
            colors.push(four(hue * 0.055));
            // Its end.
            let (x, y) = (now.flat * thread.cosine * thread.long, thread.long * (sag * thread.long - thread.sine));
            let across = at.x + size * (x * (1.0 - now.spread * y) - now.bend * (x * x + y * y));
            let down = at.y + size * y;
            let seen = across > -deep && across < wide as f32 + deep && down > -deep && down < high as f32 + deep;
            if now.shown > 0.0 && seen {
                let near = now.shown * (0.72 + 0.28 * (thread.cosine * now.sine * thread.long * 1.6).clamp(-1.0, 1.0));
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
