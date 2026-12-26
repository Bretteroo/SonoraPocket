// SPDX-License-Identifier: AGPL-3.0-only

//! What Night Blossoms has worked out in C (../../lanes/nightblossoms.c), and
//! what that reads: a picture of a flower and of petals, cut into cells; every
//! flower, as it lies on its tree; and which pixels of a row each comes into.

use std::ops::Range;

use super::lie::{Lie, pick};
use super::*;
use crate::glsl::*;
use crate::spread::{Looks, curve, held};

/// How much is added to what is shown, in bytes, for as long as one thing is
/// laid over another; and how much would have to be for light to be a power of
/// it.
const MORE: f32 = 33.0;
const POWER: f32 = 14.0;

/// How many cells of a flower's picture there are across it, and of a petal's.
/// They have half as many aside from the middle.
const FLOWER: usize = 96;
const PETAL: usize = 32;
/// How many there are to a row of a picture, some of which are nothing.
const ROW: usize = 128;
/// What a cell says of how deep it is within the edge, where half of the thing
/// is seen: where nothing is, it says 0, and where all is, twice as much.
const DEEP: f32 = 54.0;

fn part15(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

// --- where things are --------------------------------------------------------

/// How the pixels of all rows lie: those of the first, how far apart the rows
/// are, and how many there are.
#[derive(Clone, Copy, PartialEq)]
pub struct Screen {
    lie: Lie,
    y: f32,
    step: f32,
    rows: usize,
}

impl Screen {
    pub fn new(row: &Row) -> Screen {
        Screen { lie: Lie::new(row), y: 0.5 * row.step, step: row.step, rows: (crate::H / row.step).round() as usize }
    }

    /// The first pixel of the first row, and what is after the last of the
    /// last.
    pub fn from(&self) -> V2 {
        v2(self.lie.x, self.y)
    }
    pub fn to(&self) -> V2 {
        self.from() + v2(self.lie.many as f32 * self.lie.step, self.rows as f32 * self.step)
    }

    /// Somewhere in pixels and rows.
    fn at(&self, p: V2) -> V2 {
        (p - self.from()) / v2(self.lie.step, self.step)
    }

    /// Where every eighth pixel is, and one more.
    fn eighths(&self) -> impl Iterator<Item = f32> + use<> {
        let lie = self.lie;
        (0..=lie.many / 8).map(move |i| lie.x + (8 * i) as f32 * lie.step)
    }
}

/// What goes evenly over the screen, in 65536ths: how much more it is at the
/// next pixel and in the next row, and rounded, at each of eight pixels.
#[repr(C)]
#[derive(Clone, Copy)]
struct Lies {
    pixel: i32,
    row: i32,
    by: [i16; 8],
}

impl Lies {
    /// Something that is so much more for each of Sonora's units, `one` being
    /// what it is told in.
    fn new(screen: &Screen, on: V2, one: f32) -> Lies {
        let (pixel, row) = ((on.x * screen.lie.step * one * 65536.0) as i32, (on.y * screen.step * one * 65536.0) as i32);
        Lies { pixel, row, by: std::array::from_fn(|i| ((i as i64 * i64::from(pixel) + 32768) >> 16) as i16) }
    }
}

/// How much of it there is at the first pixel, which is so far from where
/// there is as much as `there`. (It comes round where it is more than thirty-two
/// bits hold.)
fn first(from: V2, on: V2, there: f32, one: i32) -> i32 {
    (((there + from.dot(on)) * 65536.0) as i32).wrapping_mul(one)
}

/// An oval, in pixels and rows: its middle, half its width, how much further
/// to the right it is in the next row, and half its height.
#[repr(C)]
#[derive(Clone, Copy)]
struct Oval {
    x: f32,
    y: f32,
    wide: f32,
    lean: f32,
    high: f32,
}

impl Oval {
    /// All that is no further than `reach` from the middle, which is given by
    /// two numbers that go evenly over the screen.
    fn new(screen: &Screen, [a, b]: [V2; 2], reach: f32) -> Oval {
        let (across, down) = (v2(a.x, b.x) * screen.lie.step, v2(a.y, b.y) * screen.step);
        let (xx, xy, yy) = (across.dot(across), across.dot(down), down.dot(down));
        Oval { x: 0.0, y: 0.0, wide: reach / xx.sqrt(), lean: -xy / xx, high: reach * (xx / (xx * yy - xy * xy)).sqrt() }
    }

    fn at(self, middle: V2) -> Oval {
        Oval { x: middle.x, y: middle.y, ..self }
    }
}

/// The pixels of a row that something comes into, and which one it is.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Piece {
    which: u16,
    from: u16,
    to: u16,
    none: u16,
}

/// All of those, row after row, and in each in the order of what comes there.
struct Pieces {
    starts: Vec<u32>,
    all: Vec<Piece>,
}

impl Pieces {
    /// Those of a number of ovals.
    fn of(screen: &Screen, ovals: &[Oval]) -> Pieces {
        let (many, rows) = (ovals.len() as i32, screen.rows as i32);
        assert!(ovals.len() < 65536 && screen.lie.many < 65536);
        Pieces::new(
            screen.rows,
            // SAFETY: it goes over as many ovals as there are, and counts in
            // the rows there are, of which there is one more here.
            |counts| unsafe { sonora_nightblossoms_count(ovals.as_ptr(), many, rows, counts.as_mut_ptr()) },
            // SAFETY: and it puts in each row as many as it has counted.
            |next, all| unsafe { sonora_nightblossoms_pieces(ovals.as_ptr(), many, rows, screen.lie.many as i32, next.as_mut_ptr(), all.as_mut_ptr()) },
        )
    }

    /// Given what counts the pieces of each row, after the first number, and
    /// what puts them where the next one of a row is to go.
    fn new(rows: usize, count: impl FnOnce(&mut [u32]), put: impl FnOnce(&mut [u32], &mut [Piece])) -> Pieces {
        let mut starts = vec![0; rows + 1];
        count(&mut starts);
        let mut many = 0;
        for start in &mut starts {
            many += *start;
            *start = many;
        }
        let mut all = vec![Piece::default(); many as usize];
        put(&mut starts.clone(), &mut all);
        Pieces { starts, all }
    }

    /// The first of a row, and the end.
    fn row(&self, n: usize) -> [*const Piece; 2] {
        let Range { start, end } = self.all[self.starts[n] as usize..self.starts[n + 1] as usize].as_ptr_range();
        [start, end]
    }
}

// --- how light is shown ------------------------------------------------------

/// How the style shows light, in bytes, going on past the last of them.
pub struct Shown {
    look: [f32; 4],
    curve: Vec<f32>,
}

impl Shown {
    pub fn new(look: [f32; 4]) -> Shown {
        Shown { look, curve: (0..2050).map(|i| 255.0 * curve(i as f32 / 1024.0)).collect() }
    }

    /// Light that is under the style's bound, and what is added to that, where
    /// there is so much of both.
    pub fn of(&self, under: V3, added: V3, hush: f32) -> V3 {
        let (mut c, (knee, held)) = (under * hush, held(self.look));
        let light = luma(c);
        if light > knee {
            c = c * held(light);
        }
        c += added * hush;
        v3(self.at(c.x), self.at(c.y), self.at(c.z))
    }

    fn at(&self, light: f32) -> f32 {
        let at = light.clamp(0.0, 2.0) * 1024.0;
        let n = at as usize;
        mix(self.curve[n], self.curve[n + 1], at - n as f32)
    }
}

/// The screen is darker to the right, where a list is: how much, at the most.
#[derive(Clone, Copy, PartialEq)]
pub struct Hush(pub f32);

/// Where it gets darker, and how much light is left there at the least.
const HUSHED: Range<f32> = 340.0..470.0;
pub const LEAST: f32 = 0.55;

impl Hush {
    /// How much of the light there is somewhere across.
    pub fn at(self, x: f32) -> f32 {
        1.0 - self.0 * smoothstep(HUSHED.start, HUSHED.end, x)
    }

    /// The same of what is shown, `POWER` being added to that.
    fn shown(self, x: f32) -> f32 {
        self.at(x).powf(1.0 / 2.4)
    }

    /// For something that reaches so far to each side of a place: how much of
    /// the way it is from all of the light to the least, and how much lighter
    /// it gets with each of Sonora's units, as a part of what it is.
    fn over(self, x: f32, wide: f32) -> (f32, f32) {
        if self.0 <= 0.0 || x < HUSHED.start - wide {
            return (0.0, 0.0);
        }
        let here = self.shown(x);
        let much = (1.0 - here) / (1.0 - LEAST.powf(1.0 / 2.4));
        if x > HUSHED.end + wide {
            return (much, 0.0);
        }
        let far = 0.7 * wide;
        (much, (self.shown(x + far) - self.shown(x - far)) / (2.0 * far * here))
    }
}

/// How much lighter something gets with every pixel, in 65536ths, and at which
/// of them it is as light as it says.
fn lighter(screen: &Screen, on: f32, x: f32) -> [i16; 2] {
    [(on * screen.lie.step * 65536.0) as i16, x as i16]
}

/// What is shown where there is `much` of one light over `rest` of another,
/// both given as they are shown.
fn over(much: f32, own: f32, rest: f32, behind: f32) -> f32 {
    let power = |v: f32| (v + POWER).powf(2.4);
    (much * power(own) + rest * power(behind)).powf(1.0 / 2.4) - POWER
}

/// How much something lacks of its own light, where there is so much of it:
/// what is left of the light behind it goes by that (`left_by` in the C), so
/// that a sum of the two, as they are shown, comes out as both lights do.
fn lacks(much: f32, own: f32, behind: f32) -> f32 {
    let shown = over(much, own, 1.0 - much, behind) + MORE;
    let (own, half) = (own + MORE, 0.5 * (behind + MORE));
    let b = own - half;
    ((b - (b * b - 4.0 * half * (own - shown)).max(0.0).sqrt()) / (2.0 * half)).clamp(0.0, 1.0)
}

/// How much there is of something out of focus, where so much of it is over
/// all but 0.6 of that of the light behind (`blurs` in the C has what is left).
fn hazy(much: f32, own: f32, behind: f32) -> f32 {
    let shown = over(much, own, 1.0 - 0.6 * much, behind) + MORE;
    let (own, behind) = (own + MORE, behind + MORE);
    let (a, b) = (0.114 * behind, own - behind);
    ((b * b + 4.0 * a * (shown - behind)).max(0.0).sqrt() - b) / (2.0 * a)
}

/// What is between a petal and the light behind it is further to the petal's by
/// this, where there is so much of it: as many times how far the two are apart,
/// both times itself, for what is shown of the petal, `POWER` being added to
/// that. (It was found by trying, and is within a byte or so of `over`, for all
/// that a petal comes to be in front of.)
fn bow(much: f32) -> f32 {
    much * (1.0 - much) * (0.4 + 0.281 / (much + 0.1))
}

/// The light to tell of something out of focus, so that what is shown comes out
/// as near as it can to what is, over the light there is behind it.
struct Fitted {
    /// How much there is of it at a few places, of which there is as much of
    /// each, and what counts there for its own light and for that behind.
    places: [[f32; 3]; 4],
}

impl Fitted {
    fn new(blurred: impl Fn(f32) -> f32) -> Fitted {
        let places = std::array::from_fn(|i| {
            let much = blurred(BLUR_SEEN * ((i as f32 + 0.5) / 4.0).sqrt());
            let own = hazy(much, 60.0, 22.0);
            [much, own, 1.0 - own + 0.114 * own * own]
        });
        Fitted { places }
    }

    fn light(&self, own: f32, behind: f32) -> f32 {
        let (mut sum, mut all) = (0.0, 0.0);
        for [much, one, two] in self.places {
            sum += (over(much, own, 1.0 - 0.6 * much, behind) + MORE - (behind + MORE) * two) * one;
            all += one * one;
        }
        sum / all - MORE
    }
}

/// A table of straight pieces: where each begins, in so many parts of one, and
/// how much less it is at its end.
fn pieces<const MANY: usize>(parts: f32, of: impl Fn(f32) -> f32) -> [[u8; MANY]; 2] {
    let at = |i: usize| (of(i as f32 / MANY as f32) * parts + 0.5) as i32;
    [std::array::from_fn(|i| at(i) as u8), std::array::from_fn(|i| (at(i) - at(i + 1)) as u8)]
}
/// The same for what goes up as well: how much more it is at its end.
fn bends<const MANY: usize>(parts: f32, of: impl Fn(f32) -> f32) -> [[u8; MANY]; 2] {
    let [at, less] = pieces(parts, of);
    [at, less.map(u8::wrapping_neg)]
}

// --- pictures ----------------------------------------------------------------

/// A cell of a picture (`struct cell` in the C).
#[repr(C, align(4))]
#[derive(Clone, Copy, Default)]
struct Cell {
    deep: i8,
    across: i8,
    aside: i8,
    shade: i8,
}

/// One more picture of something that is alike on both sides, cut into so many
/// cells across. It reaches so far from its middle; `deep` is how deep a place
/// is within its edge, where all of it is there at 1, and nothing at -1; and
/// `shade` is how much there is of a shade. Says where it begins.
fn cut(cells: &mut Vec<Cell>, many: usize, reach: f32, deep: impl Fn(V2) -> f32, shade: impl Fn(V2) -> f32) -> i32 {
    let from = cells.len();
    let place = |i: f32, k: f32| v2(i * 2.0 / many as f32 - 1.0, k * 2.0 / many as f32) * reach;
    let deep = |i: f32, k: f32| deep(place(i, k)).clamp(-1.6, 1.3);
    let part = |v: f32| (v * DEEP).round() as i8;
    let row = |k: usize| (0..=many).map(|i| deep(i as f32, k as f32)).collect::<Vec<f32>>();
    let mut above = row(0);
    for k in 0..many / 2 {
        let below = row(k + 1);
        cells.extend((0..many).map(|i| {
            let (a, b, c, d) = (above[i], above[i + 1], below[i], below[i + 1]);
            let (x, y) = (i as f32 + 0.5, k as f32 + 0.5);
            // (An edge is bent, so its middle isn't between its ends.)
            let middle = ((a + b + c + d) * 0.25 + 2.0 * deep(x, y)) * (1.0 / 3.0);
            Cell { deep: part(middle + 1.0), across: part(0.5 * (b + d - a - c)), aside: part(0.5 * (c + d - a - b)), shade: (shade(place(x, y)) * 64.0 + 0.5) as i8 }
        }));
        cells.resize(from + (k + 1) * ROW, Cell::default());
        above = below;
    }
    from as i32
}

/// How a flower is shown, in bytes, as a sum: what it is at its edge; how much
/// more by its heart, and in it; how much more in the shade between two petals,
/// which is less; and what the end of a thread is.
#[derive(Clone, Copy)]
struct Light {
    edge: V3,
    inward: V3,
    heart: V3,
    shade: V3,
    gold: V3,
}

impl Light {
    /// Four places tell it: two along the middle of a petal, the middle of the
    /// flower, and one between two petals.
    fn new(flowers: &impl Flowering, flower: &Flower, hush: f32) -> Light {
        let shown = |far: f32, side: f32| flowers.shown(far, side, flower.ahead, flower.lit, hush);
        let (outer, inner) = (flowers.inward(0.76), flowers.inward(0.38));
        let far = shown(0.76, 0.2);
        let inward = (shown(0.38, 0.2) - far) * (1.0 / (inner - outer));
        let edge = far - inward * outer;
        let shade = (shown(0.6, 0.95) - edge - inward * flowers.inward(0.6)) * (1.0 / flowers.shade(0.6, 0.95));
        Light { edge, inward, heart: shown(0.0, 0.2) - edge - inward, shade, gold: flowers.gold(flower.ahead, flower.lit, hush) }
    }

    fn mix(&self, to: &Light, k: f32) -> Light {
        Light { edge: self.edge.mix(to.edge, k), inward: self.inward.mix(to.inward, k), heart: self.heart.mix(to.heart, k), shade: self.shade.mix(to.shade, k), gold: self.gold.mix(to.gold, k) }
    }
}

/// The same as the C has it (`struct tone`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Tone {
    edge: [u16; 4],
    gold: [u16; 4],
    inward: [i16; 4],
    heart: [i16; 4],
    shade: [i16; 4],
}

/// How many parts what is looked up of a flower is in: how far in a place is,
/// and how much there is of its heart.
const PARTS: f32 = 127.0;

impl Tone {
    fn new(light: &Light) -> Tone {
        let parts = |v: V3, one: f32| [v.x * one, v.y * one, v.z * one];
        let near = |v: [f32; 3]| [v[0].round() as i16, v[1].round() as i16, v[2].round() as i16, 0];
        let whole = |v: [f32; 3]| [v[0] as u16, v[1] as u16, v[2] as u16, 0];
        let exact = parts(light.inward, 128.0 / PARTS);
        let inward = near(exact);
        // (What is lost where that is rounded is made up for at a third of the
        // way in, which is where most of a flower is.)
        let edge = parts(light.edge + MORE, 128.0);
        let edge = std::array::from_fn(|c| edge[c] + (exact[c] - f32::from(inward[c])) * 40.0 + 0.5);
        Tone { edge: whole(edge), gold: whole(parts(light.gold + MORE, 128.0)), inward, heart: near(parts(light.heart, 128.0 / PARTS)), shade: near(parts(light.shade, 128.0 / 64.0)) }
    }
}

/// How a flower looks: at a place that is so far from its middle, and so far
/// from the middle of a petal, which is 1 between two of them.
pub trait Flowering {
    /// How far its color is from that at its edge to that by its heart, and how
    /// much there is of the heart, each up to 1.
    fn inward(&self, far: f32) -> f32;
    fn heart(&self, far: f32) -> f32;
    /// How much there is of the shade between two petals.
    fn shade(&self, far: f32, side: f32) -> f32;
    /// How deep the place is within the edge.
    fn deep(&self, far: f32, side: f32) -> f32;
    /// How it is shown, for a flower that is so far forward and so much in the
    /// light, where there is so much of that; and the end of a thread.
    fn shown(&self, far: f32, side: f32, ahead: f32, lit: f32, hush: f32) -> V3;
    fn gold(&self, ahead: f32, lit: f32, hush: f32) -> V3;
}

/// How far around something is from the middle of a petal, of which a flower
/// has five.
fn side(at: V2) -> f32 {
    (fract(atan2(at.y, at.x) * (5.0 / TAU)) - 0.5).abs() * 2.0
}

/// How far a flower's picture reaches, and a petal's, whose middle is about as
/// far from its edge as 1.
const FLOWER_REACH: f32 = 1.06;
const PETAL_REACH: f32 = 1.8;
/// Nothing is seen of a flower beyond this, of its heart, and of one out of
/// focus.
const FLOWER_SEEN: f32 = 1.047;
const HEART_SEEN: f32 = 0.2498;
const BLUR_SEEN: f32 = 0.9458;

/// The pictures of a flower and of the petals of each size, one after another,
/// and what else the C has to look up.
pub struct Pictures {
    cells: Vec<Cell>,
    petals: [i32; 3],
    edge: [[u8; 16]; 2],
    inward: [[u8; 16]; 2],
    heart: [[u8; 16]; 2],
    blur: [[u8; 16]; 2],
    petal: [[u8; 16]; 2],
    bow: [[u8; 32]; 2],
    thread: [u8; 64],
    bark: [u8; 192],
}

impl Pictures {
    /// `blurred` is how much there is of a flower out of focus so far from its
    /// middle, and `thread` of the end of a thread; `petal` is how deep a place
    /// is within the edge of one of each size, given as parts of that; and
    /// `bark` is how the wood is shown so far from its middle to its lower
    /// edge, by how light its grain is.
    pub fn new(flowers: &impl Flowering, blurred: impl Fn(f32) -> f32, thread: impl Fn(f32) -> f32, petal: impl Fn(usize, V2) -> f32, bark: impl Fn(f32, f32) -> V3) -> Pictures {
        let mut cells = Vec::new();
        cut(&mut cells, FLOWER, FLOWER_REACH, |at| flowers.deep(at.length(), side(at)), |at| flowers.shade(at.length(), side(at)));
        let petals = [0, 1, 2].map(|n| cut(&mut cells, PETAL, PETAL_REACH, |at| petal(n, at), |_| 0.0));
        // (A flower's light is about 150 where it is seen best, and the sky 20;
        // and one out of focus is about 60.)
        let much = |v: f32| smoothstep(-1.0, 1.0, v * (128.0 / DEEP) - 1.0);
        let blur = |v: f32| hazy(blurred(v.sqrt()), 60.0, 22.0);
        let bark = |n: usize| {
            // (The grain is seldom near nothing or all.)
            let [dark, light] = [0.3, 0.7].map(|grain| {
                let c = bark(((n % 32) as f32 + 0.5) / 32.0, grain);
                [c.x, c.y, c.z][n / 32 % 3] + POWER
            });
            let more = (light - dark) / 0.4;
            (2.0 * if n < 96 { dark - 0.3 * more } else { more } + 0.5) as u8
        };
        Pictures {
            cells,
            petals,
            edge: pieces(255.0, |v| lacks(much(v), 150.0, 20.0)),
            inward: pieces(PARTS, |v| flowers.inward(v.sqrt())),
            heart: pieces(PARTS, |v| flowers.heart(v.sqrt() * HEART_SEEN)),
            blur: pieces(255.0, blur),
            petal: pieces(255.0, |v| 1.0 - much(v)),
            bow: bends(1024.0, |v| bow(much(v))),
            thread: std::array::from_fn(|i| (thread(((i as f32 + 0.5) / 64.0).sqrt()) * 255.0 + 0.5) as u8),
            bark: std::array::from_fn(bark),
        }
    }
}

// --- the near tree -----------------------------------------------------------

/// How many threads a flower has: one more than there is room for, as what the
/// first has lost where the count begins is the last.
pub const THREADS: usize = 16;
/// How large the end of a thread is.
const THREAD: f32 = 0.055;

/// A flower, as its tree has it: its middle; how far a place is from that
/// across it and up it, given how far on the tree, as parts of how large it is;
/// how it is turned; how far forward it is, and how much in the light; and how
/// long its threads are, of which the first is so far around it, in turns.
pub struct Flower {
    pub middle: V2,
    pub on: [V2; 2],
    pub turned: f32,
    pub ahead: f32,
    pub lit: f32,
    pub long: [f32; THREADS],
    pub first: f32,
}

/// How many of the flowers each is in front of, and one more.
fn ranks(list: &[Flower]) -> Vec<u16> {
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|a, b| list[*a].ahead.total_cmp(&list[*b].ahead));
    let mut ranks = vec![0; list.len()];
    for (rank, n) in order.into_iter().enumerate() {
        ranks[n] = rank as u16 + 1;
    }
    ranks
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Thread {
    x: f32,
    y: f32,
    side: f32,
}

#[repr(C)]
struct Bloom {
    across: Lies,
    aside: Lies,
    reach: [f32; 2],
    square: [f32; 3],
    turned: [f32; 2],
    tall: f32,
    often: f32,
    heart: f32,
    threads: [Thread; THREADS],
    first: [u8; 32],
    top: u16,
}

/// How many cells of its picture there are to as much as a flower is large.
const CELLS: f32 = FLOWER as f32 / (2.0 * FLOWER_REACH);

impl Bloom {
    fn new(screen: &Screen, flower: &Flower, on: [V2; 2], top: u16) -> Bloom {
        let [across, aside] = on;
        // How far on in the picture the next pixel is, and the next row.
        let (pixel, row) = (v2(across.x, aside.x) * screen.lie.step, v2(across.y, aside.y) * screen.step);
        let (xx, xy, yy) = (pixel.dot(pixel), pixel.dot(row), row.dot(row));
        let whole = pixel.x * row.y - pixel.y * row.x;
        let reach = [yy, xx].map(|v| THREAD * v.sqrt() / whole.abs());
        let mut threads: [Thread; THREADS] = std::array::from_fn(|n| {
            let (sin, cos) = (TAU * (flower.first + (n as f32 + 0.5) / (THREADS - 1) as f32)).sin_cos();
            let at = v2(cos, sin) * flower.long[n];
            let side = if n == 0 { -1.0 } else if n == THREADS - 1 { 1.0 } else { 0.0 };
            Thread { x: (at.x * row.y - at.y * row.x) / whole, y: (at.y * pixel.x - at.x * pixel.y) / whole, side }
        });
        threads.sort_by(|a, b| a.y.total_cmp(&b.y));
        let tall = reach[1] + threads[0].y.abs().max(threads[THREADS - 1].y.abs());
        let first = |i: usize| threads.iter().take_while(|thread| thread.y + reach[1] < tall * (i as f32 / 16.0 - 1.0)).count() as u8;
        Bloom {
            across: Lies::new(screen, across * CELLS, 512.0),
            aside: Lies::new(screen, aside * CELLS, 128.0),
            reach,
            square: [xx, 2.0 * xy, yy].map(|v| v * (1.0 / (THREAD * THREAD))),
            turned: [flower.on[1].x * screen.lie.step, flower.on[1].y * screen.step],
            tall,
            often: 16.0 / tall,
            heart: Oval::new(screen, flower.on, HEART_SEEN).high,
            threads,
            first: std::array::from_fn(first),
            top,
        }
    }
}

#[repr(C)]
struct Stand {
    at: [i32; 2],
    x: f32,
    y: f32,
    tone: Tone,
    lighter: [i16; 2],
}

/// A flower of the near tree: its middle, how far a place is across its picture
/// and aside in it, how it is shown in all of the light and in the least, and
/// the first of those as the C has it.
struct Own {
    middle: V2,
    on: [V2; 2],
    lights: [Light; 2],
    tone: Tone,
}

/// The near tree's flowers, as they lie on it.
pub struct Near {
    own: Vec<Own>,
    ovals: Vec<Oval>,
    blooms: Vec<Bloom>,
}

impl Near {
    pub fn new(screen: &Screen, flowers: &impl Flowering, list: &[Flower]) -> Near {
        let own: Vec<Own> = list.iter().map(|flower| {
            let lights = [1.0, LEAST].map(|hush| Light::new(flowers, flower, hush));
            let (sin, cos) = flower.turned.sin_cos();
            let on = [flower.on[0] * cos - flower.on[1] * sin, flower.on[0] * sin + flower.on[1] * cos];
            Own { middle: flower.middle, on, lights, tone: Tone::new(&lights[0]) }
        }).collect();
        Near {
            ovals: list.iter().map(|flower| Oval::new(screen, flower.on, FLOWER_SEEN)).collect(),
            blooms: list.iter().zip(&own).zip(ranks(list)).map(|((flower, own), rank)| Bloom::new(screen, flower, own.on, rank)).collect(),
            own,
        }
    }

    /// Where they all are now, the screen being so far `away` on the tree.
    fn stands(&self, screen: &Screen, away: V2, hush: Hush) -> (Vec<Stand>, Pieces) {
        let from = screen.from() + away;
        let stands = self.own.iter().map(|own| {
            let at = screen.at(own.middle - away);
            let (much, on) = hush.over(own.middle.x - away.x, 16.0);
            let tone = if much <= 0.0 { own.tone } else { Tone::new(&own.lights[0].mix(&own.lights[1], much)) };
            let far = from - own.middle;
            Stand { at: [first(far, own.on[0] * CELLS, 0.5 * FLOWER as f32, 512), first(far, own.on[1] * CELLS, 0.0, 128)], x: at.x, y: at.y, tone, lighter: lighter(screen, on, at.x) }
        }).collect();
        (stands, placed(screen, &self.ovals, self.own.iter().map(|own| own.middle - away)))
    }
}

/// The pieces of ovals, given where their middles are.
fn placed(screen: &Screen, ovals: &[Oval], middles: impl Iterator<Item = V2>) -> Pieces {
    Pieces::of(screen, &ovals.iter().zip(middles).map(|(oval, middle)| oval.at(screen.at(middle))).collect::<Vec<Oval>>())
}

// --- the far tree ------------------------------------------------------------

#[repr(C)]
struct Blur {
    x: Lies,
    y: Lies,
    top: u16,
}

#[repr(C)]
struct Hazy {
    at: [i32; 2],
    light: [i16; 4],
    lighter: [i16; 2],
}

/// The far tree's flowers, which are out of focus: the middle of each, how far
/// a place is from it, and how it is shown in all of the light and in the
/// least.
pub struct Far {
    own: Vec<(V2, [V2; 2], [V3; 2])>,
    ovals: Vec<Oval>,
    blurs: Vec<Blur>,
}

impl Far {
    /// `shown` is how one is shown where there is so much light, and what is
    /// behind it; and `blurred` how much there is of one so far from its middle.
    pub fn new(screen: &Screen, list: &[Flower], shown: impl Fn(&Flower, f32) -> [V3; 2], blurred: impl Fn(f32) -> f32) -> Far {
        let fitted = Fitted::new(blurred);
        let light = |flower: &Flower, hush: f32| {
            let [own, behind] = shown(flower, hush);
            own.zip(behind, |own, behind| fitted.light(own, behind))
        };
        Far {
            own: list.iter().map(|flower| (flower.middle, flower.on, [1.0, LEAST].map(|hush| light(flower, hush)))).collect(),
            ovals: list.iter().map(|flower| Oval::new(screen, flower.on, BLUR_SEEN)).collect(),
            blurs: list.iter().zip(ranks(list)).map(|(flower, top)| Blur { x: Lies::new(screen, flower.on[0], 8192.0), y: Lies::new(screen, flower.on[1], 8192.0), top }).collect(),
        }
    }

    fn stands(&self, screen: &Screen, away: V2, hush: Hush) -> (Vec<Hazy>, Pieces) {
        let from = screen.from() + away;
        let stands = self.own.iter().map(|(middle, on, lights)| {
            let (much, more) = hush.over(middle.x - away.x, 17.0);
            let light = lights[0].mix(lights[1], much);
            let part = |v: f32| ((v + MORE) * 128.0).min(32767.0) as i16;
            let far = from - *middle;
            Hazy { at: [first(far, on[0], 0.0, 8192), first(far, on[1], 0.0, 8192)], light: [part(light.x), part(light.y), part(light.z), 0], lighter: lighter(screen, more, screen.at(*middle - away).x) }
        }).collect();
        (stands, placed(screen, &self.ovals, self.own.iter().map(|own| own.0 - away)))
    }
}

// --- petals ------------------------------------------------------------------

/// A petal on its way down: its middle; how far a place is from that along it
/// and across it, given how far on the screen, as parts of how large it is;
/// which size it has; and how it is shown so far down the screen.
pub struct Falling {
    pub middle: V2,
    pub on: [V2; 2],
    pub size: usize,
    pub shown: [V3; 2],
}

#[repr(C)]
struct Petal {
    across: Lies,
    aside: Lies,
    at: [i32; 2],
    light: [i32; 3],
    more: [i32; 3],
    cells: i32,
    of_own: [i16; 3],
    lighter: [i16; 2],
}

/// How far above and below its middle it is said how a petal is shown.
pub const APART: f32 = 6.0;

fn petals(screen: &Screen, pictures: &Pictures, all: &[Falling], hush: Hush) -> (Vec<Petal>, Pieces) {
    let one = PETAL as f32 / (2.0 * PETAL_REACH);
    let ovals: Vec<Oval> = all.iter().map(|petal| Oval::new(screen, petal.on, PETAL_REACH)).collect();
    let told = all.iter().map(|petal| {
        let far = screen.from() - petal.middle;
        let [above, below] = petal.shown;
        let more = (below - above) * (0.5 / APART);
        let own = (above + below) * 0.5;
        let light = own + more * far.y + MORE;
        let (part, (_, on)) = (|v: f32| (v * 32768.0) as i32, hush.over(petal.middle.x, 8.0));
        Petal {
            across: Lies::new(screen, petal.on[0] * one, 512.0),
            aside: Lies::new(screen, petal.on[1] * one, 128.0),
            at: [first(far, petal.on[0] * one, 0.5 * PETAL as f32, 512), first(far, petal.on[1] * one, 0.0, 128)],
            light: [light.x, light.y, light.z].map(part),
            more: [more.x, more.y, more.z].map(|v| part(v * screen.step)),
            cells: pictures.petals[petal.size],
            of_own: [own.x, own.y, own.z].map(|v| part15(64.0 / (v + POWER).max(64.0))),
            lighter: lighter(screen, on, screen.at(petal.middle).x),
        }
    }).collect();
    (told, placed(screen, &ovals, all.iter().map(|petal| petal.middle)))
}

// --- the sky, and the wood ---------------------------------------------------

/// A lantern: where its middle is, bobbing up and down apart, and how large it
/// is.
#[derive(Clone, Copy)]
pub struct Lantern {
    pub at: V2,
    pub wide: f32,
}

#[repr(C)]
struct Lit {
    x: f32,
    y: f32,
    wide: f32,
    high: f32,
    lighter: [i16; 2],
}

/// How far from a lantern its glow is seen; and how much lower a lantern is
/// than it is wide.
const GLOW: f32 = 140.0;
const LOW: f32 = 0.86;
/// The glow is worked out as if it were even within so much of a lantern, and
/// what more there is of it goes with the lantern.
const EVEN: f32 = 0.8;

/// How much there is of the glow of a lantern of such a size, so far from its
/// middle, and how much the sky has of that.
fn glow(wide: f32, far: f32) -> (f32, f32) {
    let inner = EVEN * wide;
    let even = (-far.max(inner) / 24.0).exp() * (1.0 + (inner * inner - far * far).max(0.0) / (48.0 * inner));
    ((-far / 24.0).exp(), even)
}

/// What a lantern is laid over the sky by, in all of the light and in the
/// least: for each 256th of the way from its middle to its edge, both times
/// themselves, how much less there is of the sky, and what is added to it.
pub struct Laid([Vec<i16>; 2]);

impl Laid {
    /// `shown` is how it is shown so far from the middle of the nth, given how
    /// much there is of its glow, and whether the lantern itself is there.
    pub fn new(lanterns: &[Lantern; 7], shown: impl Fn(usize, f32, f32, bool, f32) -> V3) -> Laid {
        Laid([1.0, LEAST].map(|hush| {
            let mut table = Vec::with_capacity(7 * 1024);
            for (n, lantern) in lanterns.iter().enumerate() {
                for i in 0..256 {
                    let far = lantern.wide * ((i as f32 + 0.5) / 256.0).sqrt();
                    let (all, even) = glow(lantern.wide, far);
                    let of = |more: f32| [shown(n, far, even + more, false, hush) + MORE, shown(n, far, all + more, true, hush) + MORE];
                    let ([sky, lit], [more_sky, more_lit]) = (of(0.0), of(0.1));
                    // How much of what more there is of the sky still shows.
                    let sum = |v: V3| v.x + v.y + v.z;
                    let left = (sum(more_lit - lit) / sum(more_sky - sky).max(1e-3)).clamp(0.0, 1.0);
                    let own = (lit - sky * left) * 64.0;
                    let part = |v: f32| v.round().clamp(-32768.0, 32767.0) as i16;
                    table.extend([part15(1.0 - left), part(own.x), part(own.y), part(own.z)]);
                }
            }
            table
        }))
    }

    /// As they are laid with the list there is to the right.
    pub fn at(&self, lanterns: &[Lantern; 7], hush: Hush) -> Vec<i16> {
        let mut all = self.0[0].clone();
        for ((lantern, all), dark) in lanterns.iter().zip(all.chunks_exact_mut(1024)).zip(self.0[1].chunks_exact(1024)) {
            let (much, _) = hush.over(lantern.at.x, lantern.wide);
            let much = (much * 256.0) as i32;
            if much > 0 {
                all.iter_mut().zip(dark).for_each(|(v, dark)| *v += ((i32::from(*dark) - i32::from(*v)) * much >> 8) as i16);
            }
        }
        all
    }
}

/// A bough somewhere along it: how far down it is there; how far off it
/// something is that is one unit above or below; and half of how thick it is.
#[derive(Clone, Copy)]
pub struct Bough {
    pub y: f32,
    pub off: f32,
    pub wide: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Limb {
    y: f32,
    off: f32,
    wide: f32,
}

/// The wood of the near tree: each of its boughs at every eighth pixel, one
/// after another.
struct Wood {
    limbs: Vec<Limb>,
    pieces: Pieces,
}

impl Wood {
    fn new(screen: &Screen, boughs: usize, at: impl Fn(usize, f32) -> Bough) -> Wood {
        let places = screen.lie.many / 8 + 1;
        let mut limbs = Vec::with_capacity(boughs * places);
        for k in 0..boughs {
            limbs.extend(screen.eighths().map(|x| at(k, x)).map(|bough| Limb { y: (bough.y - screen.y) / screen.step, off: 1024.0 * bough.off * screen.step, wide: 1024.0 * bough.wide }));
        }
        // The rows that eight pixels of it are in. (Its edge is soft by 0.8.)
        let rows = |n: usize| {
            let high = |limb: &Limb| (limb.wide + 820.0) / limb.off;
            let (a, b) = (&limbs[n], &limbs[n + 1]);
            let (from, to) = ((a.y - high(a)).min(b.y - high(b)), (a.y + high(a)).max(b.y + high(b)));
            (from.max(0.0) as usize).min(screen.rows)..((to + 1.0).max(0.0) as usize).min(screen.rows)
        };
        let all: Vec<(u16, u16, Range<usize>)> = (0..boughs * places).filter(|n| (n + 1) % places != 0).map(|n| ((n / places) as u16, (n % places) as u16, rows(n))).collect();
        let pieces = Pieces::new(
            screen.rows,
            |counts| all.iter().for_each(|(_, _, rows)| rows.clone().for_each(|n| counts[n + 1] += 1)),
            |next, pieces| {
                for (which, from, rows) in &all {
                    for n in rows.clone() {
                        pieces[next[n] as usize] = Piece { which: *which, from: *from, to: *from, none: 0 };
                        next[n] += 1;
                    }
                }
            },
        );
        Wood { limbs, pieces }
    }
}

/// The sky at every eighth pixel of some rows, as it is shown, and which turn
/// each of those rows has had.
pub struct Heaven {
    screen: Screen,
    looks: Arc<Looks>,
    knee: f32,
    most: f32,
    glow: V3,
    hush: Vec<f32>,
    down: usize,
    wide: usize,
    rows: Vec<i16>,
    turns: Vec<Option<f32>>,
}

#[repr(C)]
struct HeavenTold {
    looks: *const crate::spread::Told,
    hush: *const f32,
    part: f32,
    knee: f32,
    most: f32,
    x: f32,
    on: f32,
    glow: [f32; 3],
}

#[repr(C)]
#[derive(Default)]
struct HeavenRow {
    color: [f32; 3],
    low: f32,
    lanterns: i32,
    at: [[f32; 2]; 7],
    inner: [f32; 7],
}

impl Heaven {
    /// `glow` is the color of what glows; no light there is lighter than
    /// `most`.
    pub fn new(stage: &Stage, screen: Screen, glow: V3, most: f32, hush: Hush) -> Heaven {
        let wide = whole(screen.lie.many / 8 + 2);
        // Rows of places are ten units apart, or as near to that as rows are.
        let down = (10.0 / screen.step).round().max(1.0) as usize;
        let high = (screen.rows - 1) / down + 2;
        Heaven {
            screen,
            looks: Looks::of(stage, most),
            knee: held(stage.look).0,
            most: stage.look[0],
            glow,
            hush: (0..wide).map(|i| hush.at(screen.lie.x + (8 * i) as f32 * screen.lie.step)).collect(),
            down,
            wide,
            rows: vec![0; 3 * wide * high],
            turns: vec![None; high],
        }
    }

    /// Have it as it is at a time. The rows the lanterns shine in are worked
    /// out again by turns, each once in `lasts` seconds and for halfway through
    /// those, as a lantern's bobbing is slow. `color` is that of the sky at a
    /// height, and `bob` how far down the nth lantern has gone.
    pub fn go(&mut self, time: f32, lasts: f32, lanterns: &[Lantern; 7], color: impl Fn(f32) -> V3, bob: impl Fn(usize, f32) -> f32) {
        let told = self.looks.told();
        let (x, on) = (self.screen.lie.x, 8.0 * self.screen.lie.step);
        let heaven = HeavenTold { looks: &told, hush: self.hush.as_ptr(), part: 1.0 / self.looks.most(), knee: self.knee, most: self.most, x, on, glow: [self.glow.x, self.glow.y, self.glow.z] };
        for (k, (row, had)) in self.rows.chunks_exact_mut(3 * self.wide).zip(&mut self.turns).enumerate() {
            let y = self.screen.y + (k * self.down) as f32 * self.screen.step;
            let late = [0.0, 0.5, 0.25, 0.75][k % 4];
            let shone = lanterns.iter().any(|lantern| ((y - lantern.at.y) * LOW).abs() < GLOW);
            let turn = if shone { (time / lasts + late).floor() } else { 0.0 };
            if *had == Some(turn) {
                continue;
            }
            *had = Some(turn);
            let (c, low) = (color(y), (y - 520.0) * (1.0 / 210.0));
            let mut of = HeavenRow { color: [c.x, c.y, c.z], low: low * low, ..HeavenRow::default() };
            if shone {
                let time = (turn - late + 0.5) * lasts;
                for (n, lantern) in lanterns.iter().enumerate() {
                    let (down, inner) = ((y - lantern.at.y - bob(n, time)) * LOW, EVEN * lantern.wide);
                    (of.at[n], of.inner[n]) = ([lantern.at.x, down * down], inner * inner);
                }
                of.lanterns = 7;
            }
            // SAFETY: there are as many places as it is told, which are whole
            // eights, and three numbers for each.
            unsafe { sonora_nightblossoms_sky(&heaven, &of, self.wide as i32, row.as_mut_ptr()) }
        }
    }
}

// --- all of it ---------------------------------------------------------------

/// What there is in a frame: each tree, and how far the screen is away on it;
/// the lanterns where they are now, and what they are laid by; and the sky.
pub struct Now<'a> {
    pub pictures: Arc<Pictures>,
    pub hush: Hush,
    pub near: (Arc<Near>, V2),
    pub far: (Arc<Far>, V2),
    pub petals: Vec<Falling>,
    pub lanterns: [Lantern; 7],
    pub laid: Arc<Vec<i16>>,
    pub sky: &'a Heaven,
}

/// The same, sorted by rows.
pub struct Night {
    screen: Screen,
    pictures: Arc<Pictures>,
    near: Arc<Near>,
    stands: (Vec<Stand>, Pieces),
    far: Arc<Far>,
    hazy: (Vec<Hazy>, Pieces),
    petals: (Vec<Petal>, Pieces),
    lanterns: [Lit; 7],
    laid: Arc<Vec<i16>>,
    wood: Wood,
    grain: Even,
    hush: Vec<i16>,
    sky: Vec<i16>,
    down: usize,
    wide: usize,
}

impl Night {
    /// `bough` is each of so many boughs of the near tree, given how far
    /// across that it is.
    pub fn new(now: Now, boughs: usize, bough: impl Fn(usize, f32) -> Bough) -> Night {
        let (screen, hush) = (now.sky.screen, now.hush);
        let ((near, away), (far, gone)) = (now.near, now.far);
        Night {
            screen,
            stands: near.stands(&screen, away, hush),
            near,
            hazy: far.stands(&screen, gone, hush),
            far,
            petals: petals(&screen, &now.pictures, &now.petals, hush),
            pictures: now.pictures,
            lanterns: now.lanterns.map(|lantern| {
                let (at, (_, on)) = (screen.at(lantern.at), hush.over(lantern.at.x, lantern.wide));
                Lit { x: at.x, y: at.y, wide: lantern.wide / screen.lie.step, high: lantern.wide / (LOW * screen.step), lighter: lighter(&screen, on, at.x) }
            }),
            laid: now.laid,
            wood: Wood::new(&screen, boughs, |k, x| {
                let bough = bough(k, x + away.x);
                Bough { y: bough.y - away.y, ..bough }
            }),
            grain: Even::place(f64::from((screen.lie.x + away.x) * 0.03) + 0.5 / 256.0, f64::from(0.03 * screen.lie.step)),
            hush: screen.eighths().map(|x| part15(hush.shown(x + 3.5 * screen.lie.step))).collect(),
            sky: now.sky.rows.clone(),
            down: now.sky.down,
            wide: now.sky.wide,
        }
    }

    pub fn row(&self, row: &mut Row) {
        let n = ((row.y / self.screen.step) as usize).min(self.screen.rows - 1);
        let (above, on) = (n / self.down, n % self.down);
        let places = |k: usize| self.sky[3 * self.wide * k..][..3 * self.wide].as_ptr();
        let pictures = &*self.pictures;
        let night = NightTold {
            cells: pictures.cells.as_ptr(),
            blooms: self.near.blooms.as_ptr(),
            stands: self.stands.0.as_ptr(),
            blurs: self.far.blurs.as_ptr(),
            hazy: self.hazy.0.as_ptr(),
            petals: self.petals.0.as_ptr(),
            lanterns: self.lanterns.as_ptr(),
            laid: self.laid.as_ptr(),
            wood: WoodTold { limbs: self.wood.limbs.as_ptr(), corners: corners().as_ptr(), hush: self.hush.as_ptr(), bark: pictures.bark.as_ptr(), grain: self.grain, places: self.hush.len() as i32 },
            edge: pictures.edge.as_ptr().cast(),
            inward: pictures.inward.as_ptr().cast(),
            heart: pictures.heart.as_ptr().cast(),
            thread: pictures.thread.as_ptr(),
            blur: pictures.blur.as_ptr().cast(),
            petal: pictures.petal.as_ptr().cast(),
            bow: pictures.bow.as_ptr().cast(),
        };
        let here = Here {
            sky: [places(above), places(above + 1)],
            part: (on * 32768 / self.down) as i32,
            wide: self.wide as i32,
            row: n as i32,
            many: self.screen.lie.many as i32,
            blooms: self.stands.1.row(n),
            blurs: self.hazy.1.row(n),
            wood: self.wood.pieces.row(n),
            petals: self.petals.1.row(n),
        };
        pick(row.rgba, &self.screen.lie, |rgba| {
            assert!(rgba.len() == 4 * self.screen.lie.many && self.laid.len() == 7 * 1024);
            // SAFETY: the pixels are whole eights, as many as it is told; all
            // pieces are within them, and each is of something there is; and
            // there is a place of the sky and of each bough for every eight,
            // and one more.
            unsafe { sonora_nightblossoms_row(&night, &here, rgba.as_mut_ptr()) }
        });
    }
}

#[repr(C)]
struct WoodTold {
    limbs: *const Limb,
    corners: *const u32,
    hush: *const i16,
    bark: *const u8,
    grain: Even,
    places: i32,
}

#[repr(C)]
struct NightTold {
    cells: *const Cell,
    blooms: *const Bloom,
    stands: *const Stand,
    blurs: *const Blur,
    hazy: *const Hazy,
    petals: *const Petal,
    lanterns: *const Lit,
    laid: *const i16,
    wood: WoodTold,
    edge: *const u8,
    inward: *const u8,
    heart: *const u8,
    thread: *const u8,
    blur: *const u8,
    petal: *const u8,
    bow: *const u8,
}

#[repr(C)]
struct Here {
    sky: [*const i16; 2],
    part: i32,
    wide: i32,
    row: i32,
    many: i32,
    blooms: [*const Piece; 2],
    blurs: [*const Piece; 2],
    wood: [*const Piece; 2],
    petals: [*const Piece; 2],
}

unsafe extern "C" {
    fn sonora_nightblossoms_row(night: *const NightTold, here: *const Here, rgba: *mut u8);
    fn sonora_nightblossoms_sky(heaven: *const HeavenTold, row: *const HeavenRow, wide: i32, out: *mut i16);
    fn sonora_nightblossoms_count(ovals: *const Oval, many: i32, rows: i32, counts: *mut u32);
    fn sonora_nightblossoms_pieces(ovals: *const Oval, many: i32, rows: i32, across: i32, next: *mut u32, out: *mut Piece);
}
