// SPDX-License-Identifier: AGPL-3.0-only

//! Patchwork: a quilt of printed scraps, whole squares, halves, and quarters,
//! hung out in the wind, which goes under it in billows.
//!
//! Everything about the cloth stays where it is on it. Only where on the
//! cloth a pixel is changes, and that smoothly, so the wind is worked out on a
//! coarse grid, and a row goes over the cloth in straight pieces of eight
//! pixels, from scrap to scrap. The colors a scrap's print can have are laid
//! out once a frame, and tables by the place across a square and down it say
//! which of them it is. The weave, the seams, and the shade beside them are
//! kept for each square as a sheet of how light it is, four points to a
//! pixel; where that says a stitch may be, it is worked out.

use std::array::from_fn;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use crate::along;
use crate::eights::patchwork::{SHEET, Shades, light, threads};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How wide a square is.
const SIDE: f32 = 78.0;
/// Places on the cloth are in whole numbers, so many bits to a square.
const BITS: u32 = 20;
const WHOLE: i32 = 1 << BITS;
/// How many places across a square the tables know, and what is dropped of a
/// place to find it.
const PLACES: usize = 2048;
const TO_PLACE: u32 = BITS - 11;
/// The same for the sheets of light.
const TO_SHEET: u32 = BITS - 8;
const TO_BAND: u32 = TO_SHEET + 5;
/// How many pixels a straight piece has.
const PIECE: usize = 8;

const W1: V2 = v2(0.0088, 0.0046);
const W2: V2 = v2(-0.0062, 0.0123);
const W3: V2 = v2(0.0211, 0.0077);

// --- the prints -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Print {
    Gingham,
    Dots,
    Stripes { down: bool },
    Sprigs,
    Plaid,
    Plain,
}
/// How finely a color goes over into another.
const FINE: usize = 32;
/// In a plaid, how finely each of its bands does.
const BAND: usize = 4;
/// In a sprig, how finely the petals go over into the heart or into a leaf.
const PETAL: usize = 8;
const HEART: usize = FINE + 1;
const LEAF: usize = HEART + (PETAL + 1) * PETAL;
/// How far a sprig reaches from its middle, a sprig being 1 from the next,
/// and how many places across the table of it has.
const REACH: f32 = 0.45;
const SPRIG: usize = 256;

/// By the place across a square or down it. (The smaller ones come first,
/// where they are quicker to get at.)
#[repr(C)]
struct Tables {
    /// How light a number on a sheet is. From STITCH on, there is a stitch.
    light: [f32; 256],
    /// How much of the thread there is, by how far from the seam a place is,
    /// from THREADS on, and by how far along it.
    beside: [f32; 82],
    along: [f32; 256],
    gingham: [u8; PLACES],
    stripes: [u8; PLACES],
    /// Both of the bands of a plaid in one number.
    plaid: [u8; PLACES],
    /// The square of how far from the middle of a dot: down, and across in
    /// each of two rows, of which the first number says the one it is.
    dots_down: [(u8, u16); PLACES],
    dots: [[u16; PLACES]; 2],
    /// By the sum of two of those.
    dot: [u8; 1025],
    /// Which row of sprigs it is, and which one of either kind of row.
    sprigs_down: [u8; PLACES],
    sprigs: [[u8; PLACES]; 2],
    sprig: Vec<u8>,
}
/// Where the first thread is, in 32nds of a unit.
const THREADS: i32 = 183;
/// How far from its middle a stitch begins and where it ends, of the 8 units
/// from one to the next.
const ENDS: (f32, f32) = (0.08, 0.66);
const STITCH: usize = 192;

fn level(v: f32, many: usize) -> usize {
    (v * many as f32 + 0.5) as usize
}

/// How far from its middle, squared, is so many of 1024 for a dot's table.
fn squared(v: f32) -> u16 {
    ((fract(v) - 0.5).powi(2) * 2048.0 * 16.0) as u16
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let at = |n: usize| (n as f32 + 0.5) * SIDE / PLACES as f32;
    Tables {
        gingham: from_fn(|n| step(0.5, fract(at(n) / 13.0)) as u8),
        stripes: from_fn(|n| {
            let s = fract(at(n) / 9.0);
            level(smoothstep(0.1, 0.2, s) * smoothstep(0.72, 0.62, s), FINE) as u8
        }),
        plaid: from_fn(|n| {
            let f = fract(at(n) / 25.0);
            let wide = smoothstep(0.0, 0.02, f - 0.1) * smoothstep(0.0, 0.02, 0.5 - f);
            let thin = smoothstep(0.045, 0.02, (f - 0.75).abs());
            (level(wide, BAND) + (2 * BAND + 1) * level(thin, BAND)) as u8
        }),
        dots_down: from_fn(|n| ((at(n) / 12.0) as u8 & 1, squared(at(n) / 12.0))),
        dots: from_fn(|odd| from_fn(|n| squared(at(n) / 12.0 + 0.5 * odd as f32))),
        dot: from_fn(|n| level(smoothstep(0.27, 0.2, ((n as f32 + 0.5) / 2048.0).sqrt()), FINE) as u8),
        sprigs_down: from_fn(|n| (at(n) / 21.0) as u8),
        sprigs: from_fn(|odd| from_fn(|n| (at(n) / 21.0 + 0.5 * odd as f32) as u8)),
        sprig: (0..SPRIG * SPRIG).map(|n| sprig(v2((n % SPRIG) as f32 + 0.5, (n / SPRIG) as f32 + 0.5) * (2.0 * REACH / SPRIG as f32) - REACH)).collect(),
        beside: from_fn(|n| smoothstep(1.25, 0.5, ((n as f32 + THREADS as f32 + 0.5) / 32.0 - 7.0).abs())),
        along: from_fn(|n| {
            let run = (n as f32 + 0.5) / 256.0;
            if run > ENDS.1 { 0.0 } else { smoothstep(ENDS.0, 0.16, (run - 0.5).abs()) }
        }),
        light: from_fn(|n| if n < STITCH { DARKEST.0 + n as f32 / FINER.0 } else { DARKEST.1 + (n - STITCH) as f32 / FINER.1 }),
    }
});
/// The least light a sheet has, away from the stitches and by them, and how
/// much finer than 1 its numbers are.
const DARKEST: (f32, f32) = (0.68, 0.89);
const FINER: (f32, f32) = (420.0, 400.0);

/// Five petals and a middle, and a leaf: which of its colors a sprig has at
/// some place.
fn sprig(f: V2) -> u8 {
    let r = f.length();
    // (Most of the way round it there is neither.)
    let off = f - v2(0.27, 0.16);
    if r > 0.3 && off.dot(off) > 0.12 * 0.12 {
        return 0;
    }
    let petal = r - 0.17 - 0.09 * (5.0 * f.y.fatan2(f.x)).fcos();
    let petal = smoothstep(0.04, -0.03, petal);
    let heart = level(smoothstep(0.08, 0.05, r), PETAL);
    let l = turn(off, 0.7);
    let leaf = level(smoothstep(0.03, -0.02, v2(l.x, 2.2 * l.y).length() - 0.09), PETAL);
    if leaf > 0 {
        (LEAF + (leaf - 1) * (PETAL + 1) + level(petal, PETAL)) as u8
    } else if heart > 0 {
        (HEART + (heart - 1) * (PETAL + 1) + level(petal, PETAL)) as u8
    } else {
        level(petal, FINE) as u8
    }
}

/// Where a sprig is on its square, and how it is turned: what a step across
/// the square and one down it are on the sprig, in 65536ths of its places.
#[derive(Clone, Copy)]
struct Sprig {
    x: i32,
    y: i32,
    way: [i32; 4],
}

struct Scrap {
    print: Print,
    colors: Vec<V3>,
    sprigs: Vec<Sprig>,
}

fn ink(s: &Stage, k: f32) -> V3 {
    match (fract(k) * 5.0) as i32 {
        0 => s.c[1],
        1 => s.c[2],
        2 => s.c[3],
        3 => s.c[4],
        _ => s.c[0],
    }
}

impl Scrap {
    fn new(s: &Stage, id: V2) -> Scrap {
        let (h, m) = (hash22(id + 3.0), hash22(id + 41.0));
        let ground = s.c[0];
        let mut one = ink(s, h.x);
        let mut two = ground.mix(one, 0.18);
        if (one - ground).length() < 0.05 {
            (one, two) = (ink(s, h.x + 0.4), ground);
        }
        let print = match m.x * 6.0 {
            kind if kind < 1.1 => Print::Gingham,
            kind if kind < 2.2 => Print::Dots,
            kind if kind < 3.1 => Print::Stripes { down: m.y >= 0.5 },
            kind if kind < 4.3 => Print::Sprigs,
            kind if kind < 5.0 => Print::Plaid,
            _ => Print::Plain,
        };
        let part = |n: usize, of: usize| n as f32 / of as f32;
        let colors = match print {
            Print::Gingham => (0..3).map(|n| two.mix(one, 0.5 * n as f32)).collect(),
            Print::Dots => (0..=FINE).map(|n| one.mix(ground, part(n, FINE))).collect(),
            Print::Stripes { .. } => (0..=FINE).map(|n| two.mix(one, part(n, FINE))).collect(),
            Print::Plaid => {
                let thin = ink(s, h.x + 0.4);
                let many = 2 * BAND + 1;
                (0..many * many).map(|n| two.mix(one, 0.36 * part(n % many, BAND)).mix(thin, 0.42 * part(n / many, BAND))).collect()
            }
            Print::Sprigs => {
                let petal = |much: f32| two.mix(one, 0.12).mix(one, much);
                let over = |onto: V3| (0..(PETAL + 1) * PETAL).map(move |n| petal(part(n % (PETAL + 1), PETAL)).mix(onto, part(n / (PETAL + 1) + 1, PETAL)));
                (0..=FINE).map(|n| petal(part(n, FINE))).chain(over(ink(s, h.x + 0.35))).chain(over(s.c[4].mix(s.c[5], 0.2))).collect()
            }
            Print::Plain => vec![one.mix(ground, 0.06)],
        };
        let sprigs = if print == Print::Sprigs { (0..4 * 5).map(|n| Sprig::new(id, n % 5, n / 5)).collect() } else { Vec::new() };
        Scrap { print, colors, sprigs }
    }
}

impl Sprig {
    fn new(id: V2, across: i32, down: i32) -> Sprig {
        let c = v2(across as f32, down as f32);
        let middle = c + 0.5 + 0.16 * (hash22(c + id) - 0.5) - v2(0.5 * (down & 1) as f32, 0.0);
        let round = 6.0 * hash2(c + 2.0 * id);
        let to_whole = 21.0 / SIDE * WHOLE as f32;
        // From places on a square, of which some bits are dropped before, to
        // those of the table.
        let over = SPRIG as f32 / (2.0 * REACH) / to_whole * 65536.0 * 16.0;
        let (x, y) = (turn(v2(over, 0.0), round), turn(v2(0.0, over), round));
        Sprig { x: (middle.x * to_whole) as i32, y: (middle.y * to_whole) as i32, way: [x.x, y.x, x.y, y.y].map(|v| v as i32) }
    }

    /// Which of its colors it has at a place on the square.
    #[inline(always)]
    fn at(&self, table: &[u8], x: i32, y: i32) -> usize {
        let (x, y) = ((x - self.x) >> 4, (y - self.y) >> 4);
        let u = ((x * self.way[0] + y * self.way[1]) >> 16) + SPRIG as i32 / 2;
        let v = ((x * self.way[2] + y * self.way[3]) >> 16) + SPRIG as i32 / 2;
        if (u | v) as u32 >= SPRIG as u32 { 0 } else { usize::from(table[v as usize * SPRIG + u as usize]) }
    }
}

// --- the squares ------------------------------------------------------------------

/// Some squares are whole, some two triangles, and some four small squares.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Whole,
    /// Along a line from corner to corner: what of the place down is added
    /// to the one across, and what to that, for it to be nothing on the line.
    Halves(i32, i32),
    Quarters,
}

struct Square {
    cut: Cut,
    /// Two of them, if it is cut.
    scraps: [Scrap; 2],
    /// The number of the square across the cloth and down it.
    id: (i32, i32),
    sheet: Arc<Sheet>,
}

/// How light a square is all over, in bands of so many rows, each made when a
/// row of the picture first comes to it.
type Sheet = [OnceLock<Box<Band>>; SHEET / BAND_ROWS];
type Band = [u8; SHEET * BAND_ROWS];
const BAND_ROWS: usize = 32;
/// The sheets of the squares in sight.
static SHEETS: LazyLock<Mutex<HashMap<(i32, i32), Arc<Sheet>>>> = LazyLock::new(Mutex::default);

impl Square {
    fn new(s: &Stage, id: (i32, i32), sheet: Arc<Sheet>) -> Square {
        let at = v2(id.0 as f32, id.1 as f32);
        let kind = hash2(at + 17.0);
        let (cut, first, second) = if kind < 0.34 {
            (if hash2(at + 23.0) < 0.5 { Cut::Halves(-1, 0) } else { Cut::Halves(1, -WHOLE) }, 7.0, 61.0)
        } else if kind < 0.6 {
            (Cut::Quarters, 71.0, 11.0)
        } else {
            (Cut::Whole, 0.0, 0.0)
        };
        let scrap = |more: f32| Scrap::new(s, at + more);
        Square { cut, scraps: [scrap(first), if cut == Cut::Whole { Scrap { print: Print::Plain, colors: Vec::new(), sprigs: Vec::new() } } else { scrap(second) }], id, sheet }
    }

    /// How light some of it is: the weave, and what the seams do to that.
    fn light(&self, band: usize) -> Box<Band> {
        let mut all = Box::new([0; SHEET * BAND_ROWS]);
        let apart = SIDE / SHEET as f32;
        let from = v2(self.id.0 as f32, self.id.1 as f32) * SIDE + 0.5 * apart;
        let first = band * BAND_ROWS;
        // The weave is two noises, one drawn out along the threads that go
        // across, and one along those that go down.
        let threads = [v2(0.9, 0.35), v2(0.35, 0.9)].map(|times| Threads::new(from + v2(0.0, first as f32 * apart), apart, times));
        let [sewn_across, sewn_down] = [self.id.0, self.id.1].map(|n| &SEWN[n as usize & 3]);
        let seams = &SEAMS[match self.cut {
            Cut::Whole => 0,
            Cut::Quarters => 1,
            Cut::Halves(-1, _) => 2,
            Cut::Halves(..) => 3,
        }];
        for (n, (row, seams)) in all.chunks_exact_mut(SHEET).zip(seams[first * SHEET..].chunks_exact(SHEET)).enumerate() {
            let (one, two) = (threads[0].at(n), threads[1].at(n));
            // The stitches of a row are those along the seam that is nearest:
            // one at either side near the ends of it, and one above or below
            // between those.
            let n = n + first;
            let mut stitches = *sewn_across;
            stitches[..(n + 1).min(SHEET - n)].fill(sewn_down[n]);
            stitches[(n + 1).max(SHEET - n)..].fill(sewn_down[n]);
            light([one.0, one.1, two.0, two.1], [one.2, two.2], seams, &stitches, &SHADES, STITCH, row);
        }
        all
    }
}

/// How a sheet's numbers say how light it is, away from the stitches and by
/// them.
const SHADES: [Shades; 2] = [Shades::new(DARKEST.0, FINER.0), Shades::new(DARKEST.1, FINER.1)];

/// What the seams do to the light, for each way a square can be cut: they are
/// sunk, and the quilting makes a groove beside them. 16384 is all the light,
/// and with BESIDE, that is where the stitches go.
static SEAMS: LazyLock<[Vec<u16>; 4]> = LazyLock::new(|| {
    // By how many points something is away: how far that is, in 32nds of a
    // unit, up to where it makes no difference.
    let far = |points: f32| (points.abs() * (SIDE / SHEET as f32) * 32.0 + 0.5).min(14.0 * 32.0) as usize;
    let middle = SHEET as f32 / 2.0;
    let edge: [usize; SHEET] = from_fn(|n| far(middle - (n as f32 + 0.5 - middle).abs()));
    let half: [usize; SHEET] = from_fn(|n| far(n as f32 + 0.5 - middle));
    let line: [usize; SHEET + 1] = from_fn(|n| far(n as f32 * 0.7071));
    let light: [u16; 14 * 32 + 1] = from_fn(|n| {
        let seam = n as f32 / 32.0;
        let sunk = (1.0 - 0.3 * smoothstep(3.6, 0.0, seam)) * (1.0 + 0.05 * smoothstep(3.0, 14.0, seam));
        let much = sunk * (1.0 - 0.09 * smoothstep(3.0, 0.5, (seam - 7.0).abs()));
        (much * 16384.0 + 0.5) as u16 | if (seam - 7.0).abs() < 1.45 { BESIDE } else { 0 }
    });
    from_fn(|cut| {
        (0..SHEET * SHEET).map(|at| {
            let (i, n) = (at % SHEET, at / SHEET);
            let seam = edge[i].min(edge[n]).min(match cut {
                0 => usize::MAX,
                1 => half[i].min(half[n]),
                2 => line[i.abs_diff(n)],
                _ => line[(i + n + 1).abs_diff(SHEET)],
            });
            light[seam]
        }).collect()
    })
});
const BESIDE: u16 = 1 << 15;

/// Where along a side of a square there is a stitch (with a little room, as a
/// place can be half a point off): eight units are a stitch, and so every
/// fourth square has them alike.
static SEWN: LazyLock<[[u16; SHEET]; 4]> = LazyLock::new(|| {
    from_fn(|square| {
        from_fn(|n| {
            let run = fract((square as f32 * SIDE + (n as f32 + 0.5) * (SIDE / SHEET as f32)) / 8.0);
            if (run - 0.5).abs() > ENDS.0 - 0.025 && (run < ENDS.1 + 0.025 || run > 0.975) { BESIDE } else { 0 }
        })
    })
});

/// Noise over a sheet, by the rows its random numbers are in: at each of
/// those it is worked out all along, and between two of them it goes over from
/// the one to the other.
struct Threads {
    first: f32,
    /// How many of those rows there are to one of the sheet's.
    down: f32,
    rows: Vec<i16>,
}

impl Threads {
    fn new(from: V2, apart: f32, times: V2) -> Threads {
        let (first, last) = (floor(from.y * times.y), floor((from.y + BAND_ROWS as f32 * apart) * times.y) + 1.0);
        let rows = threads(from.x * times.x, apart * times.x, first as i32, (last - first) as usize + 1);
        Threads { first: from.y * times.y - first, down: apart * times.y, rows }
    }

    /// The two that one row of the sheet's is between, and how far it is from
    /// the upper one to the lower.
    fn at(&self, n: usize) -> (&[i16], &[i16], f32) {
        let down = self.first + n as f32 * self.down;
        let (upper, lower) = self.rows[down as usize * SHEET..][..2 * SHEET].split_at(SHEET);
        (upper, lower, smoothstep(0.0, 1.0, fract(down)))
    }
}
const THREAD: V3 = v3(1.0, 0.99, 0.96);

// --- a frame ----------------------------------------------------------------------

struct Frame {
    /// Where the pieces of the rows begin, for rows so far apart from the
    /// first one on, and how many pieces there are to one.
    wind: Vec<Place>,
    from: V2,
    pieces: usize,
    /// How far everything is slid.
    slid: V2,
    /// The number of the first square across and down, and how many there are
    /// across.
    first: (i32, i32),
    across: i32,
    squares: Vec<Square>,
    veil: Same,
}
const APART: f32 = 8.0;

/// The furthest the wind moves the cloth.
const BLOWN: f32 = 15.0;

pub fn prepare(s: &Stage) -> Prep {
    let slid = 0.4 * s.pan;
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let (first, last) = ((low + slid - BLOWN) / SIDE, (high + slid + BLOWN) / SIDE);
    let (first, last) = ((floor(first.x) as i32, floor(first.y) as i32), (floor(last.x) as i32, floor(last.y) as i32));
    let mut sheets = SHEETS.lock().unwrap_or_else(PoisonError::into_inner);
    if sheets.is_empty() {
        keeping(&*SHEETS);
    }
    sheets.retain(|id, _| (first.0..=last.0).contains(&id.0) && (first.1..=last.1).contains(&id.1));
    let ids = (first.1..=last.1).flat_map(|y| (first.0..=last.0).map(move |x| (x, y)));
    let squares = ids.map(|id| Square::new(s, id, sheets.entry(id).or_default().clone())).collect();
    // The wind as far as it is needed, at rows so far apart.
    let from = s.to_sonora(0.5, 0.5);
    let step = s.to_sonora(1.5, 0.5).x - from.x;
    let pieces = (s.screen.0 as usize).div_ceil(PIECE) + 1;
    let rows = ((high.y - from.y) / APART) as usize + 2;
    let wind = (0..rows).flat_map(|n| wind(s.time, from + slid + v2(0.0, n as f32 * APART), step, pieces)).collect();
    prepared(Frame { wind, from, pieces, slid, first, across: last.0 - first.0 + 1, squares, veil: Same::default() })
}

/// Where on the cloth a pixel is, and what the light does to it there: how
/// much of its color is left, and how much white there is with that.
#[derive(Clone, Copy)]
struct Place {
    x: i32,
    y: i32,
    times: f32,
    more: f32,
}

/// The wind under a row, at the first pixel of each of its pieces: slow
/// billows, and quicker ripples that run across.
fn wind(t: f32, q: V2, step: f32, pieces: usize) -> Vec<Place> {
    let x = |i: usize| q.x + i as f32 * step * PIECE as f32;
    let angles = |way: V2, more: f32| (0..pieces).map(|i| v2(x(i), q.y).dot(way) + more).collect::<Vec<f32>>();
    let (mut sin, mut two) = (angles(W1, -t * 0.52), angles(W2, t * 0.37));
    let mut one = sin.clone();
    along::sin(&mut sin);
    along::cos(&mut one);
    along::cos(&mut two);
    let mut three = angles(W3, -t * 1.05);
    three.iter_mut().zip(&sin).for_each(|(angle, sin)| *angle += 1.2 * sin);
    along::cos(&mut three);
    (0..pieces).map(|i| {
        let slope = W1 * (21.0 * one[i]) + W2 * (17.0 * two[i]) + W3 * (4.2 * three[i]);
        let at = (v2(x(i), q.y) + 26.0 * slope) * (WHOLE as f32 / SIDE);
        // Lit from the upper left, each billow with its bright side and its
        // dim one.
        let lit = slope.dot(v2(-0.6, -0.8));
        let more = clamp(1.3 * lit, 0.0, 0.24);
        Place { x: at.x as i32, y: at.y as i32, times: (1.0 + 0.95 * clamp(lit, -0.26, 0.1)) * (1.0 - more), more }
    }).collect()
}

impl Frame {
    /// Where the pieces of a row begin.
    fn pieces(&self, s: &Stage, strip: &Strip) -> Vec<Place> {
        let many = strip.col.len().div_ceil(PIECE) + 1;
        if strip.x != self.from.x || many != self.pieces {
            return wind(s.time, v2(strip.x, strip.y) + self.slid, strip.step, many);
        }
        let down = max((strip.y - self.from.y) / APART, 0.0);
        let row = (down as usize).min(self.wind.len() / many - 2);
        let part = down - row as f32;
        let fine = (part * 4096.0) as i32;
        let (upper, lower) = self.wind[row * many..][..2 * many].split_at(many);
        upper.iter().zip(lower).map(|(a, b)| Place {
            x: a.x + ((b.x - a.x) * fine >> 12),
            y: a.y + ((b.y - a.y) * fine >> 12),
            times: a.times + (b.times - a.times) * part,
            more: a.more + (b.more - a.more) * part,
        }).collect()
    }
}

/// The way of a row over the cloth: where each of its pieces begins, and how
/// far it has come.
struct Way<'a> {
    pieces: Vec<Place>,
    cols: &'a mut [V3],
    n: usize,
    at: Place,
}

pub fn row(s: &Stage, row: &mut Row) {
    let (frame, tables) = (s.prepared::<Frame>(), &*TABLES);
    let mut strip = Strip::new(row);
    let pieces = frame.pieces(s, &strip);
    let mut way = Way { at: pieces[0], pieces, cols: &mut strip.col, n: 0 };
    while way.n < way.cols.len() {
        frame.paint(tables, &mut way);
    }
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.6 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

impl Frame {
    /// Go on along a row to where the next scrap begins.
    fn paint(&self, tables: &Tables, way: &mut Way) {
        let (x, y) = (way.at.x >> BITS, way.at.y >> BITS);
        let square = &self.squares[((y - self.first.1) * self.across + x - self.first.0) as usize];
        // (Over the line, or always, if there is none.)
        let (down, line) = match square.cut {
            Cut::Halves(down, more) => (down, more - ((x + y * down) << BITS)),
            _ => (0, 1 << 29),
        };
        let second = match square.cut {
            Cut::Quarters => (way.at.x ^ way.at.y) >> (BITS - 1) & 1 == 1,
            Cut::Halves(..) => way.at.x + way.at.y * down + line >= 0,
            Cut::Whole => false,
        };
        let band = (way.at.y >> TO_BAND) as usize % (SHEET / BAND_ROWS);
        let sheet = square.sheet[band].get_or_init(|| square.light(band));
        let part = Part { square, tables, sheet, scrap: &square.scraps[usize::from(second)], down, line };
        let place = |v: i32| (v >> TO_PLACE) as usize & (PLACES - 1);
        match part.scrap.print {
            Print::Gingham => part.paint(way, |x, y| usize::from(tables.gingham[place(x)] + tables.gingham[place(y)])),
            Print::Dots => part.paint(way, |x, y| {
                let (odd, down) = tables.dots_down[place(y)];
                usize::from(tables.dot[usize::from(tables.dots[usize::from(odd & 1)][place(x)] + down) >> 4])
            }),
            Print::Stripes { down: false } => part.paint(way, |x, _| usize::from(tables.stripes[place(x)])),
            Print::Stripes { down: true } => part.paint(way, |_, y| usize::from(tables.stripes[place(y)])),
            Print::Plaid => part.paint(way, |x, y| usize::from(tables.plaid[place(x)] + tables.plaid[place(y)])),
            Print::Sprigs => part.paint(way, |x, y| {
                let down = usize::from(tables.sprigs_down[place(y)]);
                let sprig = &part.scrap.sprigs[down * 5 + usize::from(tables.sprigs[down & 1][place(x)])];
                sprig.at(&tables.sprig, x & (WHOLE - 1), y & (WHOLE - 1))
            }),
            Print::Plain => part.paint(way, |_, _| 0),
        }
    }
}

/// A scrap where a row crosses it.
struct Part<'a> {
    square: &'a Square,
    tables: &'a Tables,
    sheet: &'a Band,
    scrap: &'a Scrap,
    /// What of the place down is added to the one across, and what to that,
    /// for the line it is cut along to be where that is nothing.
    down: i32,
    line: i32,
}

impl Part<'_> {
    #[inline(always)]
    fn paint(&self, way: &mut Way, print: impl Fn(i32, i32) -> usize) {
        let (colors, light, sheet) = (&*self.scrap.colors, &self.tables.light, self.sheet);
        let on_sheet = |x: i32, y: i32| (y >> TO_SHEET) as usize % BAND_ROWS * SHEET + (x >> TO_SHEET) as usize % SHEET;
        let Place { mut x, mut y, mut times, mut more } = way.at;
        // Into another square or quarter (or another band of the sheet, which
        // are smaller), or over the line. As a scrap has no hollows, a piece
        // that begins and ends on it is all on it.
        let (first_x, first_y, down, line) = (x, y, self.down, self.line);
        let side = x + y * down + line;
        let past = move |x: i32, y: i32| (x ^ first_x) >> (BITS - 1) | (y ^ first_y) >> TO_BAND | (x + y * down + line ^ side) >> 31 != 0;
        loop {
            let piece = way.n / PIECE;
            let (from, to) = (way.pieces[piece], way.pieces[piece + 1]);
            let (on_x, on_y) = ((to.x - from.x) >> 3, (to.y - from.y) >> 3);
            let (on_times, on_more) = ((to.times - from.times) * (1.0 / PIECE as f32), (to.more - from.more) * (1.0 / PIECE as f32));
            let end = way.cols.len().min((piece + 1) * PIECE);
            let whole = !past(to.x, to.y);
            // (What the piece after this one reads of the sheet, most likely.)
            for n in [1, 4, 7] {
                along::soon(&sheet[on_sheet(to.x + n * on_x, to.y + n * on_y)]);
            }
            for (n, col) in way.cols[way.n..end].iter_mut().enumerate() {
                if !whole && past(x, y) {
                    (way.at, way.n) = (Place { x, y, times, more }, way.n + n);
                    return;
                }
                let much = usize::from(sheet[on_sheet(x, y)]);
                let color = colors[print(x, y)];
                let light = light[much];
                *col = if much < STITCH { color * (light * times) + more } else { (color * light).mix(THREAD, self.sewn(x, y)) * times + more };
                (x, y, times, more) = (x + on_x, y + on_y, times + on_times, more + on_more);
            }
            (way.at, way.n) = (to, end);
            if end == way.cols.len() || !whole {
                return;
            }
            Place { x, y, times, more } = to;
        }
    }

    /// How much of the thread there is at a place with a stitch in it: they
    /// go beside every seam.
    #[inline(never)]
    fn sewn(&self, x: i32, y: i32) -> f32 {
        let line = x + y * self.down + self.line;
        let (on_x, on_y) = (x & (WHOLE - 1), y & (WHOLE - 1));
        let run = if (on_x > on_y) == (on_x + on_y > WHOLE) { y } else { x };
        // (Eight units are a stitch, and 9.75 of those a square.)
        let along = self.tables.along[((run * 39) >> (BITS - 6)) as usize & 255];
        let edge = |v: i32| v.min(WHOLE - v);
        let seam = edge(on_x).min(edge(on_y));
        let seam = match self.square.cut {
            Cut::Whole => seam,
            Cut::Halves(..) => seam.min((line.abs() >> 8) * 181),
            Cut::Quarters => seam.min((on_x - WHOLE / 2).abs().min((on_y - WHOLE / 2).abs())),
        };
        let beside = ((seam >> 8) * (32 * SIDE as i32) >> (BITS - 8)) - THREADS;
        0.85 * self.tables.beside.get(beside as usize).map_or(0.0, |beside| beside * along)
    }
}
