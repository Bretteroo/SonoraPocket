// SPDX-License-Identifier: AGPL-3.0-only

//! The time in four glowing tubes on a black, polished bench, which shows
//! them again upside down, with two small lamps between the hour and the
//! minutes.
//!
//! From one second to the next only the lamps change, and how bright each
//! tube is, by a few parts of a hundred. So every row of a tube is worked out
//! once, as it is shown, with how far that goes to either side as it
//! flickers, and kept for as long as the minute, the page, and what the wheel
//! has moved are the same (../eights/nixie.rs). In each frame the glow behind
//! them, which is soft, is worked out at every eighth pixel each way, the
//! rows of the tubes are laid over it, and the lamps, the dust, and the edge
//! of the bench are added.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::eights::nixie::{Across, Colors, Column, Dark, Down, Glass, Glow, Light, Lit, Piece, Shown, glass};
use crate::glsl::*;
use crate::kept::Once;
use crate::spread::{Grid, Looks, adding};
use crate::{H, Prep, PrepareFn, Row, SHOWN_STEPS, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Now>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How many tubes there are, how far across the middle of each is in the
/// bank's own measures, and how far down; how far down the bench begins; and
/// how large a figure's wire is bent, whose own measures are ten high.
const TUBES: usize = 4;
const STANDS: [f32; TUBES] = [92.0, 278.0, 498.0, 684.0];
const MIDDLE: f32 = 206.0;
const DESK: f32 = 358.0;
const BIG: f32 = 14.2;

/// Where the lamps are, how far above and below the middle, and how far their
/// light is seen, which is kept for every 16th part of what that is counted
/// in.
const LAMPS: f32 = 388.0;
const LAMP: f32 = 34.0;
const REACH: usize = 72;
const PARTS: usize = 16;

/// How large a grain of dust is.
const GRAIN: f32 = 2.6;

/// How much a tube flickers, and the most a tube's light is multiplied by
/// (with a new song's flare).
const FLICKER: f32 = 0.04;
const BRIGHTEST: f32 = 1.4;

/// The wire of a figure, about the middle of its tube. Each stands a little
/// behind the next.
fn wire(n: usize) -> Vec<Piece> {
    // (A nine is a six turned about.)
    let (turn, figure) = if n == 9 { (-BIG, 6) } else { (BIG, n) };
    let at = |x: f32, y: f32| v2(x, y) * turn + v2(0.52, 0.3) * (n as f32 - 4.5);
    let line = |x: f32, y: f32, to_x: f32, to_y: f32| Piece::straight(at(x, y), at(to_x, to_y));
    let oval = |x: f32, y: f32, wide: f32, high: f32| Piece::oval(at(x, y), v2(wide, high) * BIG);
    let half = |x: f32, y: f32, wide: f32, high: f32, way: V2| Piece::half(at(x, y), v2(wide, high) * BIG, way);
    match figure {
        0 => vec![oval(0.0, 0.0, 3.0, 5.0)],
        1 => vec![line(0.0, -5.0, 0.0, 5.0)],
        2 => vec![half(0.0, -2.1, 2.8, 2.9, v2(0.3, -1.0)), line(2.5, -0.9, -2.8, 5.0), line(-2.8, 5.0, 3.0, 5.0)],
        3 => vec![line(-2.6, -5.0, 2.6, -5.0), line(2.6, -5.0, 0.0, -1.1), half(0.0, 1.9, 2.9, 3.1, v2(1.0, 0.25))],
        4 => vec![line(1.3, -5.0, -3.0, 2.1), line(-3.0, 2.1, 3.1, 2.1), line(1.5, -5.0, 1.5, 5.0)],
        5 => vec![line(-1.9, -5.0, 2.6, -5.0), line(-1.9, -5.0, -2.3, -0.6), half(-0.2, 1.9, 3.0, 3.1, v2(1.0, 0.1))],
        6 => vec![oval(0.0, 2.0, 2.9, 3.0), line(1.8, -5.0, -0.9, -2.9), line(-0.9, -2.9, -2.4, -0.4), line(-2.4, -0.4, -2.9, 2.0)],
        7 => vec![line(-2.8, -5.0, 2.9, -5.0), line(2.9, -5.0, -0.8, 5.0)],
        _ => vec![oval(0.0, -2.6, 2.4, 2.4), oval(0.0, 2.3, 2.9, 2.7)],
    }
}

/// What never changes: the wires of the ten figures, how they stand before
/// what is behind them when none is lit, and the light of one that is.
struct Always {
    wires: Vec<Vec<Piece>>,
    dark: Dark,
    lit: Lit,
}

impl Always {
    fn new() -> Always {
        let wires: Vec<_> = (0..10).map(wire).collect();
        let dark = Dark::new(&wires);
        let lit = Lit::new(|l| [smoothstep(2.7, 1.0, l), 0.62 * (-l / 4.2).exp() + 0.13 * (-l / 19.0).exp(), smoothstep(1.3, 0.2, l)], |l| (-l / 80.0).exp());
        Always { wires, dark, lit }
    }
}

/// All that the light of the tubes goes by, but for what flickers.
#[derive(Clone, Copy, PartialEq)]
struct Bank {
    /// The first pixel, how far apart they are, how many there are across and
    /// down, and how far the bank has slid.
    x: f32,
    step: f32,
    many: usize,
    rows: usize,
    slid: V2,
    /// How far across the screen it begins, where that is in its own
    /// measures, and how large those are.
    from: f32,
    first: f32,
    k: f32,
    /// The lens, and how far no cover is there: there is less light beside
    /// the words.
    page: f32,
    bare: f32,
    /// How much of the first tube there is, how far all of them are lit, how
    /// bright one is when it is, and which figures burn in each, and how much.
    here: f32,
    lamps: f32,
    hum: f32,
    figures: [[(usize, f32); 2]; TUBES],
    colors: [V3; 5],
    look: [f32; 4],
}

impl Bank {
    fn new(s: &Stage, row: &Row) -> Bank {
        let twelve = s.hours.y > 0.5;
        // A figure of the time so many minutes into the day: the hour's two,
        // and then the minute's two.
        let figure = |minute: i32, n: usize| {
            let minute = minute.rem_euclid(1440);
            let hour = minute / 60;
            let of = if n > 1 { minute % 60 } else if twelve { (hour + 11) % 12 + 1 } else { hour };
            (if n % 2 == 0 { of / 10 } else { of % 10 }) as usize
        };
        // On a twelve-hour clock there are three until ten.
        let tubes = |minute: i32| if twelve && figure(minute, 0) == 0 { 3.0 } else { 4.0 };
        let minute = (s.hours.x / 60.0).floor();
        let (sec, minute) = (s.hours.x - 60.0 * minute, minute as i32);
        let many = mix(tubes(minute - 1), tubes(minute), smoothstep(0.0, 1.4, sec));
        // The next figure takes a moment to light, and the last to go out.
        let over = smoothstep(0.0, 0.45, sec);
        let figures = std::array::from_fn(|n| {
            // (There is no nought in front of a twelve-hour clock's hour, not
            // even on its way out.)
            let on = |figure: usize, much: f32| (figure, if n == 0 && twelve && figure == 0 { 0.0 } else { much });
            let (says, was) = (figure(minute, n), figure(minute - 1, n));
            if says == was { [on(says, 1.0), (0, 0.0)] } else { [on(says, over), on(was, 1.0 - over)] }
        });
        // They stand to the right of the cover, if there is one, and as large
        // as there is room for; beside a song's own words, small enough to
        // stand under them. With no cover there are words down the left side,
        // and they are a little smaller and dimmer for those. They are out on
        // the page that is the screen's own clock.
        let cover = max(s.art[3] * (s.art[0] + s.art[2] + 24.0 - 12.0 * s.page[0]), s.ring[3] * (s.ring[0] + s.ring[2] + 12.0));
        let from = max(126.0, cover);
        let first = 25.0 + 186.0 * (4.0 - many);
        let bare = 1.0 - max(s.art[3], s.ring[3]);
        let lamps = 1.0 - bare * (1.0 - s.page[0]) * (1.0 - s.page[1]);
        let k = mix(1.0, 0.56, s.art[3] * (1.0 - s.page[0])).min(1.0 - 0.2 * bare).min((690.0 - from) / (751.0 - first));
        Bank {
            x: row.x,
            step: row.step,
            many: row.rgba.len() / 4,
            rows: (H / row.step).round() as usize,
            slid: s.pan * 0.12,
            from,
            first,
            k,
            page: s.page[0],
            bare,
            here: smoothstep(3.0, 4.0, many),
            lamps,
            hum: 0.96 + 0.35 * s.mv[3],
            figures,
            colors: [s.c[0], s.c[1], s.c[2], s.c[3], s.c[4]],
            look: s.look,
        }
    }

    /// How far across the bank a place on the screen is, and how far down,
    /// with how much there is of what is there: below the edge of the bench,
    /// what that shows of it.
    fn across(&self, x: f32) -> f32 {
        self.first + (x + self.slid.x - self.from) / self.k
    }
    fn down(&self, y: f32, below: bool) -> (f32, f32) {
        let past = y + self.slid.y - DESK;
        if below { (DESK - past / self.k, 0.34 * (-past / 46.0).fexp()) } else { (DESK + past / self.k, 1.0) }
    }

    /// The first row of the bench, and how far down the middle of a row is.
    fn desk(&self) -> usize {
        ((DESK - self.slid.y) / self.step - 0.5).ceil() as usize
    }
    fn y(&self, n: usize) -> f32 {
        (n as f32 + 0.5) * self.step
    }

    /// How much is left of all light, by how far across the screen it is:
    /// less beside the words.
    fn hush(&self, x: f32) -> f32 {
        (1.0 - 0.62 * smoothstep(340.0, 470.0, x) * (1.0 - self.page)) * (1.0 - 0.52 * self.bare * (1.0 - 0.6 * smoothstep(300.0, 360.0, x)))
    }

    /// How far to either side of an edge of the glass it is soft.
    fn soft(&self) -> f32 {
        0.8 / self.k
    }

    /// How much of a tube there is, and how bright it is.
    fn here(&self, tube: usize) -> f32 {
        if tube == 0 { self.here } else { 1.0 }
    }
    fn bright(&self, tube: usize) -> f32 {
        self.here(tube) * self.lamps * self.hum
    }

    /// Behind the tubes, so far down the screen: how much there is at a place
    /// across it of the ground, of what the bench has of its own, and of the
    /// glow of each.
    fn behind(&self, y: f32, below: bool) -> impl Fn(f32) -> [f32; 2 + TUBES] {
        let (y, keep) = self.down(y, below);
        let (glow, far) = (0.35 + 0.65 * smoothstep(DESK, 60.0, y), (y - MIDDLE) * 0.72);
        move |x| {
            let hush = self.hush(x);
            let (much, x) = (hush * keep, self.across(x));
            let [a, b, c, d] = STANDS.map(|at| much * glow * (-v2(x - at, far).length() / 92.0).fexp());
            [much, if below { hush } else { 0.0 }, a, b, c, d]
        }
    }
}

/// How bright the glow about a tube is, and what the bench has of its own, as
/// a part of the first color.
const GLOW: f32 = 0.09;
const BENCH: f32 = 0.004;

/// Where a tube is on the screen: the pixels from side to side of it, and
/// what goes by how far across it they are.
struct Tube {
    run: Range<usize>,
    /// How far from its middle the first of those is, and how far on the next.
    x: f32,
    on: f32,
    columns: Vec<Column>,
    /// The glass in every row from its shoulders down to the socket.
    straight: Vec<Glass>,
}

impl Tube {
    fn new(bank: &Bank, tube: usize) -> Tube {
        let (first, on) = (bank.across(bank.x) - STANDS[tube], bank.step / bank.k);
        // The socket is the widest of it.
        let wide = 67.0 + bank.soft();
        let place = |x: f32| ((x - first) / on).clamp(0.0, bank.many as f32) as usize;
        let run = place(-wide)..if bank.here(tube) > 0.0 { place(wide + on) } else { 0 };
        let run = run.start.min(run.end)..run.end;
        let x = first + run.start as f32 * on;
        let columns: Vec<_> = (0..run.len().div_ceil(8)).map(|n| Column::new(|i| {
            let i = 8 * n + i;
            let x = x + i as f32 * on;
            let beside = x.abs() - 47.0;
            let (rod, u) = ((x.abs() - 41.0).abs() - 1.7, x / 62.0);
            let bump = |at: f32, wide: f32, x: f32| (-((x - at) / wide) * ((x - at) / wide)).exp();
            Across {
                x,
                beside,
                plate: smoothstep(0.8, -0.8, beside),
                line: smoothstep(0.8, -0.8, beside.abs() - 1.4),
                rods: smoothstep(0.8, -0.8, rod),
                shine: 0.5 + 0.5 * (-rod * rod).exp(),
                streak: bump(-0.72, 0.05, u) + 0.5 * bump(0.8, 0.035, u),
                round: bump(-0.4, 0.2, x / 67.0) + 0.5 * bump(0.6, 0.12, x / 67.0),
                hush: bank.hush(bank.x + (run.start + i) as f32 * bank.step),
                net: (fract(x / 7.0) - 0.5).abs(),
            }
        })).collect();
        let mut straight = vec![Glass::default(); columns.len()];
        glass(x, on, 0.0, None, bank.soft(), bank.here(tube), &mut straight);
        Tube { run, x, on, columns, straight }
    }
}

/// A row of a tube where there is any of it: which tube, the pixels, and how
/// many before those it is worked out for.
struct Stretch {
    tube: usize,
    run: Range<usize>,
    skip: usize,
    shown: Shown,
}

/// A pixel with a little light of its own, by 16384ths, and in which color.
struct Dot {
    x: u16,
    much: i16,
    hue: usize,
}

/// A row of the picture, but for the glow behind.
struct Strip {
    tubes: Vec<Stretch>,
    dots: Vec<Dot>,
    /// The light of the lamps, from a pixel on.
    lamps: (usize, Vec<[i32; 3]>),
}

/// Everything that is kept until the minute is another, or the page.
struct Set {
    bank: Bank,
    looks: Arc<Looks>,
    always: Arc<Always>,
    tubes: [Tube; TUBES],
    colors: Colors,
    /// The light of a lamp so far from its middle, by 16384ths.
    lamp: Vec<V3>,
    /// How much is left of the light in each column of pixels.
    hush: Vec<f32>,
    /// The glow above the edge of the bench, and below.
    glows: [Glow; 2],
    desk: usize,
    strips: Vec<OnceLock<Strip>>,
}

impl Set {
    fn new(s: &Stage, row: &Row, bank: Bank) -> Set {
        static ALWAYS: Once<(), Always> = Once::new();
        let [_, c1, c2, _, c4] = bank.colors;
        let desk = bank.desk().min(bank.rows);
        let across = if bank.step > 2.0 { 2 } else if bank.step > 1.5 { 4 } else { 8 };
        // (A stretch of a row may begin at any place.)
        let mut grid = Grid::new(row, desk.max(1), [across, across], 8);
        grid.wide += 8;
        let under = Grid { y: grid.y + desk as f32 * bank.step, high: (bank.rows - desk) / across + 4, ..grid };
        Set {
            bank,
            looks: Looks::of(s, 0.9),
            always: ALWAYS.get((), Always::new),
            tubes: std::array::from_fn(|tube| Tube::new(&bank, tube)),
            colors: Colors { behind: v3(0.004, 0.003, 0.003), steel: c4, rim: c1 * 0.06, mesh: c1 * 0.03, core: c2 * 0.95, about: c1, white: v3(1.0, 0.85, 0.6) * 0.35, shine: c1 * 0.16 },
            lamp: (0..REACH * PARTS + 2).map(|n| {
                let l = n as f32 / PARTS as f32;
                (c2 * (0.95 * smoothstep(8.4, 5.6, l)) + c1 * (0.36 * (-l / 10.0).exp())) * SHOWN_STEPS as f32
            }).collect(),
            hush: (0..bank.many).map(|i| bank.hush(bank.x + i as f32 * bank.step)).collect(),
            glows: [(grid, false), (under, true)].map(|(grid, below)| Glow::new(grid, |y| bank.behind(y, below))),
            desk,
            strips: (0..bank.rows).map(|_| OnceLock::new()).collect(),
        }
    }

    fn strip(&self, n: usize) -> Strip {
        let bank = &self.bank;
        let (below, row) = (n >= self.desk, bank.y(n));
        let (y, keep) = bank.down(row, below);
        let tubes = (0..TUBES).filter_map(|tube| self.stretch(tube, row, y - MIDDLE, below, keep)).collect();
        let mut dots = Vec::new();
        let place = |x: f32| ((x - bank.x) / bank.step).ceil().clamp(0.0, bank.many as f32) as usize;
        let at = |i: usize| bank.x + i as f32 * bank.step;
        let mut put = |i: usize, much: f32, hue: usize| {
            let much = (much * self.hush[i] * SHOWN_STEPS as f32) as i16;
            if much > 0 {
                dots.push(Dot { x: i as u16, much, hue });
            }
        };
        // The lamps, and the ring about each.
        let e = (y - MIDDLE).abs() - LAMP;
        let wide = max((REACH * REACH) as f32 - e * e, 0.0).sqrt() * bank.k;
        let middle = bank.from + (LAMPS - bank.first) * bank.k - bank.slid.x;
        let (first, on) = (bank.across(bank.x) - LAMPS, bank.step / bank.k);
        let far = |i: usize| v2(first + i as f32 * on, e).length();
        if e.abs() < 11.0 {
            for i in place(middle - 11.0 * bank.k)..place(middle + 11.0 * bank.k) {
                put(i, keep * 0.1 * smoothstep(1.6, 0.4, (far(i) - 9.4).abs()), 2);
            }
        }
        let run = if bank.lamps > 0.0 { place(middle - wide)..place(middle + wide) } else { 0..0 };
        let lamps = (run.start, run.map(|i| {
            let light = self.lamp[(far(i) * PARTS as f32 + 0.5) as usize] * (keep * self.hush[i]);
            [light.x, light.y, light.z].map(|v| v as i32)
        }).collect());
        // The edge of the bench, and the dust on it, which only shows where
        // the light is.
        let past = row + bank.slid.y - DESK;
        if past.abs() < 1.6 {
            let much = 0.05 * smoothstep(1.6, 0.3, past.abs());
            (0..bank.many).for_each(|i| put(i, much * (-(at(i) - 330.0).abs() / 340.0).fexp(), 0));
        }
        if below {
            let much = 0.07 * (-past / 40.0).fexp();
            let grain = |x: f32| ((x + bank.slid.x) / GRAIN).floor();
            let down = ((row + bank.slid.y) / GRAIN).floor();
            for n in grain(bank.x) as i32..=grain(at(bank.many)) as i32 {
                if hash2(v2(n as f32, down)) >= 0.985 {
                    let start = |n: i32| place(n as f32 * GRAIN - bank.slid.x);
                    (start(n)..start(n + 1)).for_each(|i| put(i, much, 1));
                }
            }
        }
        Strip { tubes, dots, lamps }
    }

    /// A row of one tube, so far down from its middle.
    fn stretch(&self, tube: usize, row: f32, y: f32, below: bool, keep: f32) -> Option<Stretch> {
        let (bank, Tube { run, x, on, columns, straight }) = (&self.bank, &self.tubes[tube]);
        let (soft, here) = (bank.soft(), bank.here(tube));
        // How far to either side there is any of the jar, of the pip on top
        // of it, and of the socket.
        let above = min(y + 86.0, 0.0) * 0.92;
        let jar = if y < 120.0 + soft { (62.0 + soft) * (62.0 + soft) - above * above } else { 0.0 };
        let pip = [5.0 - 0.24 * (-y - 150.0), max(-y - 169.0, y + 146.0)];
        let foot = 67.0 - 4.0 * smoothstep(128.0, 122.0, y);
        let ends = (y - 136.0).abs() - 16.0;
        let wide = max(jar, 0.0).sqrt().max(if pip[1] < soft { pip[0] + soft } else { 0.0 }).max(if ends < soft { foot + soft } else { 0.0 });
        let place = |at: f32| ((at - x) / on).ceil().clamp(0.0, run.len() as f32) as usize;
        let seen = place(-wide)..place(wide);
        if seen.is_empty() {
            return None;
        }
        let eights = seen.start / 8..seen.end.div_ceil(8);
        let (columns, before) = (&columns[eights.clone()], 8 * eights.start);
        let x = x + before as f32 * on;
        let mut light = Light::new(eights.len());
        let mut jars = Cow::Borrowed(&straight[eights.clone()]);
        if above < 0.0 {
            glass(x, *on, above, (pip[1] < soft).then_some(pip), soft, here, jars.to_mut());
        }
        let mut sockets = Vec::new();
        if ends < soft {
            // Where the two meet, there is what the socket leaves of the glass.
            let end = here * smoothstep(soft, -soft, y - 120.0);
            sockets = jars.to_mut().iter_mut().enumerate().map(|(n, jar)| {
                let mut socket = Glass::default();
                for i in 0..8 {
                    let across = (x + (8 * n + i) as f32 * on).abs();
                    let foot = here * smoothstep(soft, -soft, max(across - foot, ends));
                    let glass = min(f32::from(jar.lit[i]) / 32768.0, end);
                    let cover = max(foot, glass);
                    let part = |v: f32| (v * 32767.0) as i16;
                    (jar.lit[i], jar.body[i]) = (part(glass * (1.0 - foot)), part(glass * (1.0 - foot) * cover));
                    (socket.lit[i], socket.body[i], socket.edge[i]) = (part(foot), part(foot * cover), part(cover));
                }
                socket
            }).collect();
        }
        // The bench has some light of its own, and where the edges are soft,
        // what is behind shows. (That is soft too, and asked for only at every
        // fourth pixel.)
        let [c0, c1, c2, c3, _] = bank.colors;
        if below {
            light.bench(columns, c1 * BENCH);
        }
        let (behind, mut near) = (bank.behind(row, below), (usize::MAX, V3::ZERO));
        for i in seen.start - before..seen.end - before {
            let cover = if ends < soft { sockets[i / 8].edge[i % 8] } else { jars[i / 8].lit[i % 8] };
            if cover < 32700 {
                if near.0 != i / 4 {
                    let [ground, _, glows @ ..] = behind(bank.x + ((run.start + before + i / 4 * 4) as f32 + 1.5) * bank.step);
                    let glow: f32 = glows.iter().enumerate().map(|(tube, glow)| glow * bank.bright(tube)).sum();
                    near = (i / 4, c0 * ground + c1 * (GLOW * glow));
                }
                light.add(i, near.1 * (1.0 - f32::from(cover) / 32768.0));
            }
        }
        let bright = bank.bright(tube);
        if y < 120.0 + soft {
            let ends = (y + 4.0).abs() - 88.0;
            let plate = smoothstep(0.8, -0.8, ends);
            let down = Down {
                y,
                plate,
                line: smoothstep(0.8, -0.8, ends.abs() - 1.4),
                rods: smoothstep(0.8, -0.8, y.abs() - 116.0),
                beside: ends,
                net: (fract(y / 12.1244) - 0.5).abs(),
                mesh: if plate > 0.0 { smoothstep(0.4, 0.8, bank.k) } else { 0.0 },
                edge: smoothstep(-7.0, 0.0, y - 120.0),
                keep,
                violet: c3 * (0.035 * bright * (-max(116.0 - y, 0.0) / 17.0).fexp()),
                streak: v3(0.5, 0.52, 0.6) * (0.2 * smoothstep(-118.0, -84.0, y) * smoothstep(118.0, 70.0, y)),
            };
            let wires: Vec<_> = bank.figures[tube].iter().filter(|(_, on)| on * bright > 0.0).map(|(figure, on)| (&self.always.wires[*figure][..], on * bright)).collect();
            light.tube(&self.looks, &self.always.lit, &self.always.dark, &self.colors, bright, columns, &jars, &down, &wires, (x, *on));
        }
        if ends < soft {
            // Turned brass and black.
            let ring = smoothstep(2.4, 1.2, (y - 124.0).abs()) + smoothstep(2.0, 1.0, (y - 149.0).abs());
            let more = c2 * (0.03 * ring) + 0.012;
            light.socket(&self.looks, columns, &sockets, [more * 0.3 + 0.006 + c1 * (0.02 * smoothstep(134.0, 120.0, y)), more, c2 * (0.24 * ring)], keep);
        }
        let shown = light.shown(&self.looks, FLICKER / bank.hum);
        Some(Stretch { tube, run: run.start + seen.start..run.start + seen.end, skip: seen.start - before, shown })
    }
}

/// One frame of it.
struct Now {
    set: Arc<Set>,
    /// The glow above the edge of the bench and below, as it is shown.
    glows: [Vec<i16>; 2],
    /// How far each tube is on the way that it flickers.
    sways: [f32; TUBES],
    /// How bright the lamps are, of 32768.
    tick: i32,
    hues: [[i32; 3]; 3],
}

impl Now {
    fn new(s: &Stage, row: &Row) -> Now {
        static SET: Once<Bank, Set> = Once::new();
        let bank = Bank::new(s, row);
        let set = SET.get(bank, || Set::new(s, row, bank));
        let sways = std::array::from_fn(|n| (s.time * 47.0 + n as f32).fsin() * (s.time * 13.0 + 2.0 * n as f32).fsin());
        let hums = std::array::from_fn(|n| bank.bright(n) * (1.0 + FLICKER / bank.hum * sways[n]) / BRIGHTEST);
        let [c0, c1, c2, _, c4] = bank.colors;
        let glows = set.glows.each_ref().map(|glow| glow.shown(&set.looks, hums, BENCH / (GLOW * BRIGHTEST), c0, c1 * (GLOW * BRIGHTEST)));
        // Once a second they are lit, and out again.
        let f = fract(s.hours.x);
        let tick = (bank.lamps * (0.24 + 0.76 * smoothstep(0.0, 0.07, f) * smoothstep(0.66, 0.5, f)) * 32768.0) as i32;
        Now { set, glows, sways, tick, hues: [c1, c2, c4].map(|c| [c.x, c.y, c.z].map(|v| (v * 32768.0) as i32)) }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let now = s.prepared::<Frame>().0.get_or_init(|| Now::new(s, row));
    let (n, set, adding) = ((row.y / row.step) as usize, &*now.set, adding());
    let strip = set.strips[n].get_or_init(|| set.strip(n));
    // The glow, where no tube is before it.
    let below = usize::from(n >= set.desk);
    let (glow, shown, n) = (&set.glows[below], &now.glows[below], n - below * set.desk);
    let mut from = 0;
    for run in strip.tubes.iter().map(|tube| tube.run.clone()).chain([set.bank.many..set.bank.many]) {
        if run.start > from {
            glow.row(shown, n, from..run.start, row.rgba);
        }
        from = run.end;
    }
    for Stretch { tube, run, skip, shown } in &strip.tubes {
        shown.lay(now.sways[*tube], *skip, &mut row.rgba[4 * run.start..4 * run.end]);
    }
    for dot in &strip.dots {
        adding.put(&mut row.rgba[4 * usize::from(dot.x)..][..3], i32::from(dot.much), &now.hues[dot.hue]);
    }
    if now.tick > 0 {
        let (from, lamps) = &strip.lamps;
        for (pixel, light) in row.rgba[4 * from..].chunks_exact_mut(4).zip(lamps) {
            adding.put(&mut pixel[..3], now.tick, light);
        }
    }
}
