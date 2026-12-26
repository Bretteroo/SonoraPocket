// SPDX-License-Identifier: AGPL-3.0-only

//! Threads of ink: straight, thin, thickest at their middle, each of which
//! takes a part of the light that is there, with a faint soft edge.
//!
//! Along a row, how far a point is from a straight thread goes in even
//! steps, and how thick it is there is near enough a power of how far within
//! its reach that is. So eight points of it are worked out at once, without
//! looking anything up, and most threads are not wider than that. The soft
//! edges are worked out in the same way at every second point of every second
//! row.

use std::ops::Range;
use std::sync::{Mutex, PoisonError};

use crate::eights::Held;
use crate::fours::{four, room};
use crate::glsl::*;
use crate::lines::Grid;
use crate::whole::{self, Shared, part};
use crate::Stage;

/// How far a thread reaches whose thickness is exp(-off / k), `off` being the
/// square of how far from its middle it is, in roots of k: where it is fine,
/// and where it is soft. (Between these and the power there is at most a 60th
/// of all of it, and a 30th.)
pub const FINE: f32 = 2.949;
pub const SOFT: f32 = 2.175;

/// How much of its reach there is anything to see of: the C has it too.
const SEEN: f32 = 0.75;

/// What a thread takes away of each color where it is thickest, and how deep
/// it is there.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Ink {
    takes: [i16; 3],
    deep: i16,
}

impl Ink {
    pub fn new(takes: V3, deep: f32) -> Ink {
        let one = |v: f32| part(v.clamp(0.0, 1.0));
        Ink { takes: [one(takes.x), one(takes.y), one(takes.z)], deep: one(deep) }
    }
}

/// A stretch of a row that is in a thread (`struct run` in the C).
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Run {
    x: u16,
    many: u16,
    ink: u16,
    much: i16,
    off: i16,
    on: i16,
}

/// A thread for a few rows (`struct part`).
#[repr(C)]
struct Part {
    from: i32,
    over: i32,
    wide: i32,
    ink: u16,
    much: i16,
    on: i32,
    thread: u16,
    kept: u16,
    first: u8,
    many: u8,
    clear: u8,
    clears: u8,
}

/// A thread by one of its points (`struct thread`).
#[repr(C)]
struct Point {
    x: i32,
    row: i32,
    off: [i32; 3],
    past: [i32; 2],
    along: [i32; 2],
}

/// A thread on a grid of points, given so that every row it comes into takes
/// a few steps in whole numbers.
pub struct Thread {
    ink: u16,
    /// Which stretch of a row it is kept to, of those a row is given.
    kept: u16,
    /// The rows it comes into, and the last and the first of those in which
    /// one of its ends is near.
    rows: [i16; 2],
    clear: [i16; 2],
    /// Where its middle crosses the row of its point, how much farther on
    /// that is with each row, and how far on either side it reaches.
    at: f32,
    over: f32,
    wide: f32,
    point: Point,
}

/// How far across a level thread goes with each row, in points: as good as
/// all the way.
const LEVEL: f32 = 2000.0;

impl Thread {
    /// From one place to another on a grid, reaching so far, in its points:
    /// none if it isn't on the screen. `ends` says at which of the two it
    /// ends, rather than being cut off somewhere before.
    pub fn new(grid: &Grid, from: V2, to: V2, reach: f32, ink: usize, kept: usize, ends: [bool; 2]) -> Option<Thread> {
        if grid.misses(from.min(to), from.max(to), reach) {
            return None;
        }
        let (long, over) = ((to - from).length(), 1.0 / reach);
        let way = (to - from) * (1.0 / long);
        let out = v2(way.y, -way.x);
        let per = if out.x.abs() * LEVEL > 1.0 { 1.0 / out.x } else { LEVEL };
        // The point nearest to the middle of what is on the screen of it.
        let middle = (from + to) * 0.5;
        let row = floor(middle.y.clamp(0.0, grid.high as f32));
        let at = middle.x + (row - middle.y) * -out.y * per;
        let x = floor(at.clamp(0.0, grid.wide as f32));
        let place = v2(x, row) - middle;
        let (fine, finer) = (|v: f32| (v * 4096.0) as i32, |v: f32| (v * 1_048_576.0) as i32);
        let near = |y: f32, there: bool| if there { [floor(y - reach) as i16, (y + reach).ceil() as i16] } else { [y as i16; 2] };
        let (one, two) = (near(from.y, ends[0]), near(to.y, ends[1]));
        let (above, below) = if from.y < to.y { (one, two) } else { (two, one) };
        let along = place.dot(way);
        // (Where it doesn't end, it is as good as never past that.)
        let past = |there: bool, far: f32| if there { fine(far * over) } else { i32::MIN / 2 };
        Some(Thread {
            ink: ink as u16,
            kept: kept as u16,
            rows: [floor(min(from.y, to.y) - reach).max(0.0) as i16, ((max(from.y, to.y) + reach).ceil() as i16).min(grid.high as i16)],
            clear: [above[1], below[0]],
            at,
            over: -out.y * per,
            wide: SEEN * reach * per.abs(),
            point: Point {
                x: x as i32,
                row: row as i32,
                off: [finer(place.dot(out) * over), finer(out.x * over), finer(out.y * over)],
                past: [past(ends[0], -along - 0.5 * long), past(ends[1], along - 0.5 * long)],
                along: [fine(way.x * over), fine(way.y * over)],
            },
        })
    }
}

/// How many rows a few are.
const BAND: usize = 16;
/// How wide a stretch may be, in points, for how far its first one is from
/// the thread's middle to go by where the thread begins.
const SHALLOW: f32 = 40.0;

/// Threads by the rows they come into.
pub struct Sorted {
    points: Vec<Point>,
    starts: Vec<u32>,
    parts: Vec<Part>,
    /// How many inks they have between them, and stretches they are kept to.
    inks: usize,
    kept: usize,
}

impl Sorted {
    pub fn new(grid: &Grid, threads: Vec<Thread>) -> Sorted {
        let bands = |thread: &Thread| thread.rows[0] as usize / BAND..(thread.rows[1] as usize).div_ceil(BAND);
        let mut starts = vec![0; grid.high.div_ceil(BAND) + 1];
        for thread in &threads {
            starts[bands(thread)].iter_mut().for_each(|many| *many += 1);
        }
        let mut many = 0;
        for start in &mut starts {
            many += std::mem::replace(start, many);
        }
        let mut next = starts.clone();
        let mut order = vec![(0, 0); many as usize];
        for (n, thread) in threads.iter().enumerate() {
            for band in bands(thread) {
                order[next[band] as usize] = (band as u16, n as u16);
                next[band] += 1;
            }
        }
        let fine = |v: f32| (v * 4096.0) as i32;
        let part = |&(band, n): &(u16, u16)| {
            let (thread, top) = (&threads[usize::from(n)], i32::from(band) * BAND as i32);
            let from = thread.at + (top - thread.point.row) as f32 * thread.over - thread.wide;
            let within = |row: i16| (i32::from(row) - top).clamp(0, BAND as i32) as u8;
            let (first, end, clear) = (within(thread.rows[0]), within(thread.rows[1]), within(thread.clear[0] + 1));
            let clears = if thread.wide * 2.0 < SHALLOW { within(thread.clear[1]).saturating_sub(clear) } else { 0 };
            Part { from: fine(from) + 4095, over: fine(thread.over), wide: fine(2.0 * thread.wide), ink: thread.ink, much: i16::MAX, on: thread.point.off[1] >> 8, thread: n, kept: thread.kept, first, many: end - first, clear, clears }
        };
        Sorted {
            starts,
            parts: order.iter().map(part).collect(),
            inks: threads.iter().map(|thread| usize::from(thread.ink) + 1).max().unwrap_or(0),
            kept: threads.iter().map(|thread| usize::from(thread.kept) + 1).max().unwrap_or(0),
            points: threads.into_iter().map(|thread| thread.point).collect(),
        }
    }
}

/// What a row has of all threads: where it crosses them, and apart from that,
/// where it does so near an end of one, or where one is cut off.
#[derive(Default)]
pub struct Runs {
    runs: Vec<Run>,
    apart: Vec<Run>,
    many: Crossed,
    y: i32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Crossed {
    runs: i32,
    apart: i32,
    from: i32,
    to: i32,
}

impl Runs {
    /// Where a row crosses the threads: each only within the stretch of the
    /// row that it is kept to, of a row that is `wide`.
    pub fn cross(&mut self, threads: &Sorted, y: usize, wide: usize, kept: &[[i32; 2]]) {
        let parts = &threads.parts[threads.starts[y / BAND] as usize..threads.starts[y / BAND + 1] as usize];
        let n = parts.len();
        if self.runs.len() < n {
            self.runs.resize(n + 64, Run::default());
            self.apart.resize(n + 64, Run::default());
        }
        assert!(kept.len() >= threads.kept && kept.iter().all(|[from, to]| *from >= 0 && *to <= wide as i32));
        self.y = y as i32;
        // SAFETY: both lists have room for all, and every part is of a thread
        // that is kept to one of the stretches given.
        unsafe { sonora_threads_cross(&mut self.many, self.runs.as_mut_ptr(), self.apart.as_mut_ptr(), parts.as_ptr(), n as i32, (y % BAND) as u32, kept.as_ptr()) }
    }

    /// The points any of them comes to.
    pub fn span(&self) -> Range<usize> {
        if self.many.to > self.many.from { self.many.from as usize..self.many.to as usize } else { 0..0 }
    }
}

// --- rules --------------------------------------------------------------------------

/// Threads of a surface that is seen from the side: how much of its ink one
/// has, and how wide it is, changes along it, and where they crowd, only the
/// nearest to a point is seen there, that is, each only between two lines.
/// They are given a stretch at a time, for a few rows.
pub struct Rules {
    grid: Grid,
    /// By a few rows: those that are seen in full, those between lines, and
    /// those of which an end is near.
    bands: Vec<Band>,
    ends: Vec<End>,
    inks: usize,
}

struct Band {
    full: Vec<Rule>,
    between: Vec<Kept>,
    ending: Vec<Kept>,
}

/// A stretch of one (`struct rule` in the C).
#[derive(Clone, Copy)]
#[repr(C)]
struct Rule {
    from: i32,
    over: i32,
    wide: i32,
    ink: u32,
    more: u32,
    on: i32,
    end: u16,
    first: u8,
    many: u8,
}

#[repr(C)]
struct Kept {
    rule: Rule,
    left: [i32; 2],
    right: [i32; 2],
}

#[repr(C)]
struct End {
    at: Point,
    left: [i32; 3],
}

/// A straight line down the rows of a grid: where it crosses the first, and
/// how much farther on that is with each.
#[derive(Clone, Copy)]
pub struct Down {
    pub at: f32,
    pub over: f32,
}

impl Down {
    #[inline(always)]
    pub fn at(&self, y: f32) -> f32 {
        self.at + y * self.over
    }

    /// The same from a row on, in 4096ths, and as many more as make what is
    /// cut off the next whole number.
    #[inline(always)]
    fn from(&self, y: usize) -> [i32; 2] {
        [(self.at(y as f32).clamp(-9e4, 9e4) * 4096.0) as i32 + 4095, (self.over * 4096.0) as i32]
    }
}

/// How many rows a stretch may have. Each begins and ends within the same so
/// many of them.
pub const STRETCH: usize = 32;

/// How a stretch of a thread lies.
pub struct Stretch {
    pub rows: Range<usize>,
    /// Its middle, how far across it reaches, and how much farther from its
    /// middle each point is than the last, in parts of its reach.
    pub middle: Down,
    pub wide: f32,
    pub on: f32,
    pub ink: usize,
    /// How much of its ink there is in the first of its rows, and in the one
    /// after its last.
    pub much: [f32; 2],
    /// Which of its ends is near.
    pub end: Option<usize>,
}

impl Rules {
    pub fn new(grid: &Grid) -> Rules {
        let bands = (0..grid.high.div_ceil(STRETCH)).map(|_| Band { full: Vec::with_capacity(320), between: Vec::with_capacity(160), ending: Vec::new() }).collect();
        Rules { grid: *grid, bands, ends: Vec::with_capacity(640), inks: 0 }
    }

    /// Where a thread that goes a `way` ends, reaching so far: at a place,
    /// having come `long` from its other end (which is less than nothing where
    /// it begins there). There is nothing of it past a line, from which
    /// `back` points toward the rest of it and which goes through `last`.
    pub fn end(&mut self, at: V2, way: V2, long: f32, reach: f32, last: V2, back: V2) -> usize {
        let over = 1.0 / reach;
        let (fine, finer) = (|v: f32| (v * over * 4096.0) as i32, |v: f32| (v * over * 1_048_576.0) as i32);
        let near = at.floor();
        let (place, out) = (near - at, v2(way.y, -way.x));
        let along = place.dot(way);
        let past = if long > 0.0 { [-along - long, along] } else { [-along, along + long] };
        self.ends.push(End {
            at: Point { x: near.x as i32, row: near.y as i32, off: [finer(place.dot(out)), finer(out.x), finer(out.y)], past: past.map(fine), along: [fine(way.x), fine(way.y)] },
            left: [fine((near - last).dot(back)), fine(back.x), fine(back.y)],
        });
        self.ends.len() - 1
    }

    /// Put down a stretch of a thread, which is seen only between two lines
    /// where there are any.
    pub fn add(&mut self, of: &Stretch, left: Option<Down>, right: Option<Down>) {
        let (n, rows) = (of.rows.start / STRETCH, (of.rows.start % STRETCH) as u8);
        let wide = SEEN * of.wide;
        let [from, over] = Down { at: of.middle.at - wide, over: of.middle.over }.from(n * STRETCH);
        let more = ((of.much[1] - of.much[0]) * 32767.0 / of.rows.len() as f32) as i32;
        let much = (of.much[0] * 32767.0) as i32 - i32::from(rows) * more;
        self.inks = self.inks.max(of.ink + 1);
        let rule = Rule {
            from,
            over,
            wide: (2.0 * wide * 4096.0) as i32,
            ink: of.ink as u32 | (much as u32) << 16,
            more: (more as u32) << 16,
            on: (of.on * 4096.0) as i32,
            end: of.end.map_or(0, |end| end as u16 + 1),
            first: rows,
            many: of.rows.len() as u8,
        };
        let band = &mut self.bands[n];
        if of.end.is_none() && left.is_none() && right.is_none() {
            band.full.push(rule);
        } else {
            let kept = Kept { rule, left: left.map_or([0, 0], |line| line.from(n * STRETCH)), right: right.map_or([i32::MAX / 2, 0], |line| line.from(n * STRETCH)) };
            if of.end.is_some() { &mut band.ending } else { &mut band.between }.push(kept);
        }
    }
}

/// What a row has of them.
#[derive(Default)]
pub struct Ruled {
    runs: Vec<Run>,
    cuts: Vec<Run>,
    ends: Vec<Run>,
    many: [i32; 3],
    y: i32,
}

impl Ruled {
    /// Where a row crosses the threads.
    pub fn cross(&mut self, rules: &Rules, y: usize) {
        let Band { full, between, ending } = &rules.bands[y / STRETCH];
        for (runs, n) in [(&mut self.runs, full.len()), (&mut self.cuts, between.len()), (&mut self.ends, ending.len())] {
            if runs.len() < n {
                runs.resize(n + 64, Run::default());
            }
        }
        self.y = y as i32;
        // SAFETY: each list has room for all of its kind.
        unsafe { sonora_rules_cross(&mut self.many, self.runs.as_mut_ptr(), self.cuts.as_mut_ptr(), self.ends.as_mut_ptr(), full.as_ptr(), full.len() as i32, between.as_ptr(), between.len() as i32, ending.as_ptr(), ending.len() as i32, (y % STRETCH) as u32, rules.grid.wide as i32) }
    }
}

/// A hoop that is seen at a slant, on a grid.
pub struct Hoop {
    middle: V2,
    /// How far each point is on, across and up, for each across and each
    /// down, in parts of how far it is from its middle to the hoop.
    on: [V2; 2],
    over: [f32; 2],
    /// Of the outline of all that is thick, and of what is bare within: how
    /// much a place adds across, across and down, and down.
    outline: [[f32; 3]; 2],
}

impl Hoop {
    /// Its middle on the grid, how far it is from there to the hoop along
    /// the way it lies and across it, in Sonora's pixels, that way, and how
    /// far on either side it reaches.
    pub fn new(grid: &Grid, middle: V2, far: V2, way: V2, reach: f32) -> Hoop {
        let step = 1.0 / grid.over;
        let on = [v2(way.x / far.x, -way.y / far.y) * step, v2(way.y / far.x, way.x / far.y) * step];
        let outline = [reach, -reach].map(|reach| {
            let (a, b) = (step / max(far.x + reach, 0.01), step / max(far.y + reach, 0.01));
            let (one, two) = (v2(way.x * a, -way.y * b), v2(way.y * a, way.x * b));
            [one.dot(one), one.dot(two), two.dot(two)]
        });
        Hoop { middle, on, over: [1.0 / far.x, 1.0 / far.y], outline }
    }

    /// Which points of a row are within an outline.
    fn within(&self, which: usize, y: f32) -> Option<(f32, f32)> {
        let [a, b, c] = self.outline[which];
        let (b, c) = (b * y, c * y * y - 1.0);
        let root = b * b - a * c;
        (root > 0.0).then(|| {
            let (root, over) = (root.sqrt(), 1.0 / a);
            (self.middle.x + (-b - root) * over, self.middle.x + (-b + root) * over)
        })
    }
}

/// Things that are kept to be used again, as many as are used at once.
pub struct Pool<T>(Mutex<Vec<T>>);

impl<T> Pool<T> {
    pub const fn new() -> Pool<T> {
        Pool(Mutex::new(Vec::new()))
    }

    pub fn with<R>(&self, new: impl FnOnce() -> T, of: impl FnOnce(&mut T) -> R) -> R {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner).pop();
        let mut one = kept.unwrap_or_else(new);
        let out = of(&mut one);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(one);
        out
    }
}

/// How much of the way toward plain paper a row goes: `least` everywhere, and
/// more by how far across a point is, `down` of what `across` says.
pub struct Veil<'a> {
    pub least: f32,
    pub across: &'a [i16],
    pub down: f32,
}

/// A row of light, kept by color.
#[derive(Default)]
pub struct Inked {
    /// How many points there is room for in each of its four parts.
    wide: usize,
    all: Vec<i16>,
}

unsafe extern "C" {
    fn sonora_threads_cross(crossed: *mut Crossed, runs: *mut Run, apart: *mut Run, parts: *const Part, n: i32, down: u32, kept: *const [i32; 2]);
    fn sonora_threads(row: *mut i16, wide: i32, inks: *const Ink, runs: *const Run, n: i32, fine: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_threads_ends(row: *mut i16, wide: i32, inks: *const Ink, runs: *const Run, n: i32, points: *const Point, y: i32, fine: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_rules_cross(ruled: *mut [i32; 3], runs: *mut Run, cuts: *mut Run, ends: *mut Run, rules: *const Rule, n: i32, between: *const Kept, m: i32, ending: *const Kept, k: i32, down: u32, wide: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_rules(row: *mut i16, wide: i32, inks: *const Ink, cuts: *const Run, n: i32, runs: *const Run, m: i32, ends: *const End, y: i32, fine: i32);
    fn sonora_hoop(row: *mut i16, wide: i32, ink: *const Ink, hoop: *const [[f32; 2]; 3], thin: f32, eights: i32);
    fn sonora_threads_ground(row: *mut i16, wide: i32, from: *const i16, to: *const i16, across: *const i16, down: i32, n: i32);
    fn sonora_threads_spread(row: *mut i16, wide: i32, above: *const i16, below: *const i16, half: i32, n: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_threads_show(shown: *const u8, held: *const i16, knee: i32, day: i32, row: *const i16, wide: i32, color: *const i16, across: *const i16, down: i32, least: i32, loose: i32, n: i32, rgba: *mut u8);
}

impl Inked {
    /// For so many points, with no light at all.
    pub fn new(many: usize) -> Inked {
        let wide = room(many) + 16;
        Inked { wide, all: vec![0; 4 * wide] }
    }

    /// All of it in one color.
    pub fn fill(&mut self, color: V3) {
        for (row, color) in self.all.chunks_exact_mut(self.wide).zip(four(color)) {
            row.fill(color);
        }
    }

    /// Lay every thread over it that it crosses, as `runs` has them.
    pub fn lay(&mut self, threads: &Sorted, inks: &[Ink], runs: &Runs, fine: bool) {
        assert!(inks.len() >= threads.inks && runs.span().end + 8 <= self.wide);
        let (row, wide, inks, fine) = (self.all.as_mut_ptr(), self.wide as i32, inks.as_ptr(), i32::from(fine));
        // SAFETY: every run is within the row, after which there is room for
        // the seven points more that may be read and written, and of an ink
        // and of a thread there is.
        unsafe {
            sonora_threads(row, wide, inks, runs.runs.as_ptr(), runs.many.runs, fine);
            sonora_threads_ends(row, wide, inks, runs.apart.as_ptr(), runs.many.apart, threads.points.as_ptr(), runs.y, fine);
        }
    }

    /// Lay the threads of a surface over it, as `ruled` has them.
    pub fn rule(&mut self, rules: &Rules, inks: &[Ink], ruled: &Ruled, fine: bool) {
        assert!(inks.len() >= rules.inks && room(rules.grid.wide) + 8 <= self.wide);
        let (row, wide, inks, fine) = (self.all.as_mut_ptr(), self.wide as i32, inks.as_ptr(), i32::from(fine));
        // SAFETY: as for the others.
        unsafe {
            sonora_threads(row, wide, inks, ruled.runs.as_ptr(), ruled.many[0], fine);
            sonora_rules(row, wide, inks, ruled.cuts.as_ptr(), ruled.many[1], ruled.ends.as_ptr(), ruled.many[2], rules.ends.as_ptr(), ruled.y, fine);
        }
    }

    /// Lay a hoop over it, exp(-off / k) thick, `off` being the square of how
    /// far a point is from it, in Sonora's pixels.
    pub fn hoop(&mut self, hoop: &Hoop, ink: &Ink, k: f32, y: usize, many: usize) {
        assert!(room(many) + 8 <= self.wide);
        let down = y as f32 - hoop.middle.y;
        let Some((from, to)) = hoop.within(0, down) else { return };
        let bare = hoop.within(1, down).filter(|(one, two)| two - one > 16.0);
        let place = |x: f32| (x.max(-1.0) + 1.0) as usize;
        for (from, to) in bare.map_or([(from, to), (0.0, -2.0)], |(one, two)| [(from, one), (two, to)]) {
            let (from, to) = (place(from), place(to).min(many));
            if from >= to {
                continue;
            }
            let x = from as f32 - hoop.middle.x;
            let at = hoop.on[0] * x + hoop.on[1] * down;
            let told = [[at.x, at.y], [hoop.on[0].x, hoop.on[0].y], hoop.over];
            // SAFETY: the points are within the row, after which there is
            // room for the seven points more that it may read and write.
            unsafe { sonora_hoop(self.all[from..].as_mut_ptr(), self.wide as i32, ink, &told, 1.0 / (k * 8.694), (to - from).div_ceil(8) as i32) }
        }
    }

    /// All of it on the way from one color to another: as far as `across`
    /// says for each point, and `down` of that.
    pub fn ground(&mut self, from: V3, to: V3, across: &[i16], down: f32) {
        assert!(across.len() % 8 == 0 && across.len() <= self.wide);
        // SAFETY: it writes as many eights as it reads, all of them within
        // the row.
        unsafe { sonora_threads_ground(self.all.as_mut_ptr(), self.wide as i32, four(from).as_ptr(), four(to).as_ptr(), across.as_ptr(), i32::from(part(down)), across.len() as i32) }
    }

    /// Finish the points from one on: first `much` of the way toward a color
    /// for each, and then the bound, which lets go of `loose` of its hold where
    /// the ink is as deep as can be and nothing is laid over it.
    pub fn show(&self, stage: &Stage, from: usize, color: V3, much: &Veil, loose: f32, rgba: &mut [u8]) {
        let n = rgba.len() / 4;
        assert!(from + room(n) <= self.wide && from + room(n) <= much.across.len());
        let held = Held::of(stage);
        // SAFETY: it reads a whole number of eights, for which there is room,
        // and writes four bytes for each of `n` points.
        unsafe { sonora_threads_show(whole::shown(stage), held.table().as_ptr(), held.knee(), i32::from(stage.look[3] >= 0.5), self.all[from..].as_ptr(), self.wide as i32, four(color).as_ptr(), much.across[from..].as_ptr(), i32::from(part(much.down)), i32::from(part(much.least)), i32::from(part(loose)), n as i32, rgba.as_mut_ptr()) }
    }
}

/// What is soft enough for every second point of every second row, each of
/// these worked out by whoever needs it first; and which of its points are
/// not as they were at first.
pub struct Halves {
    rows: Shared<(Inked, Range<usize>)>,
    /// The grid of those points.
    pub grid: Grid,
}

impl Halves {
    pub fn new(grid: &Grid) -> Halves {
        Halves { rows: Shared::new(), grid: grid.half() }
    }

    /// The colors of a row of the screen from those of the two it lies
    /// between, only from the first of its points that is not as it was at
    /// first to the last: which these are. The ink is nowhere deep, and `of`
    /// may be given a row that has been used before.
    pub fn row(&self, inked: &mut Inked, y: usize, many: usize, mut of: impl FnMut(&mut Inked, usize) -> Range<usize>) -> Range<usize> {
        let mut row = |n: usize| self.rows.row(n, |(row, span)| {
            if row.wide == 0 {
                *row = Inked::new(self.grid.wide);
            }
            *span = of(row, n);
        });
        let (one, two) = (row(y / 2), row(y.div_ceil(2)));
        let ((above, one), (below, two)) = (&*one, &*two);
        let span = match (one.is_empty(), two.is_empty()) {
            (true, true) => 0..0,
            (true, false) => two.clone(),
            (false, true) => one.clone(),
            _ => one.start.min(two.start)..one.end.max(two.end),
        };
        let (from, to) = ((2 * span.start).saturating_sub(1) & !15, (2 * span.end + 1).min(many));
        inked.all[3 * inked.wide..].fill(0);
        if from >= to {
            return 0..0;
        }
        let n = to - from;
        assert!(from + n.next_multiple_of(16) <= inked.wide && from / 2 + n.next_multiple_of(16) / 2 + 8 <= above.wide && above.wide == below.wide);
        // SAFETY: it writes a whole number of sixteens, and reads half as many
        // and eight more, for all of which there is room.
        unsafe { sonora_threads_spread(inked.all[from..].as_mut_ptr(), inked.wide as i32, above.all[from / 2..].as_ptr(), below.all[from / 2..].as_ptr(), above.wide as i32, n as i32) }
        from..to
    }
}
