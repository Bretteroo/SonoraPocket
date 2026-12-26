// SPDX-License-Identifier: AGPL-3.0-only

//! What stands still in places of its own while the screen goes along over
//! it, as a layer of cloud does.
//!
//! It is worked out at the points of a grid as they come into sight, and kept
//! until they are out of it, so a frame has only a few new columns of it to
//! do, or none. The rows lie one after another in one long ring, and a place
//! is where its row begins and as many columns on. So a row goes on into the
//! room of the next one as the screen moves along, what was at the other side
//! is written over, and a row can always be read in one piece.
//!
//! The C beside it (../lanes/ahead.h) has the noise such a grid is worked out
//! from, and what a row of the screen reads it with.

use std::marker::PhantomData;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::glsl::{CORNERS, PLACES, numbers};
use crate::kept::shared;

/// Columns come so many at a time, from a multiple of it on.
const EIGHT: usize = 8;
/// How many rows are worked out in one go, and with how many places one core
/// is done sooner than all of them have begun.
const BAND: usize = 16;
const FEW: usize = 8192;

#[derive(Clone)]
pub struct Drift<T> {
    /// How far one row begins from the next, and how many there is room for.
    wide: usize,
    high: usize,
    /// The columns and rows that are there now, and where the first of them is.
    across: Range<i64>,
    down: Range<i64>,
    first: usize,
    /// All of it, and after that the first row's worth of it again.
    all: Vec<T>,
    /// Whether there is anything to be seen at a place, and a bit of it for
    /// each, eight to a byte.
    seen: fn(&T) -> bool,
    some: Vec<u8>,
}

fn len(of: &Range<i64>) -> usize {
    (of.end - of.start).max(0) as usize
}

fn within(of: &Range<i64>, all: &Range<i64>) -> bool {
    all.start <= of.start && of.end <= all.end
}

/// What there is to be of columns or rows: those asked for, and of those
/// there already as many as there is room for.
fn widened(had: &Range<i64>, asked: &Range<i64>, room: usize) -> Range<i64> {
    let room = room as i64;
    had.start.min(asked.start).max(asked.end - room)..had.end.max(asked.end).min(asked.start + room)
}

impl<T: Copy + Default + Send + Sync> Drift<T> {
    /// Nothing yet, with room for so many columns and rows at a time. `seen`
    /// says whether what a place has is anything to be seen.
    pub fn new(columns: usize, rows: usize, seen: fn(&T) -> bool) -> Drift<T> {
        let wide = (columns + 2 * EIGHT).next_multiple_of(EIGHT);
        // (What is read of `some` is read four bytes at a time.)
        let some = vec![0; wide * (rows + 1) / 8 + 4];
        Drift { wide, high: rows, across: 0..0, down: 0..0, first: 0, all: vec![T::default(); wide * (rows + 1)], seen, some }
    }

    /// See to it that these columns and rows are there. `of` works out some:
    /// so many columns from one on (whole eights, from a multiple of eight
    /// on), from a row on as many rows as it has room for. A frame that is
    /// still being drawn from what there was keeps that.
    pub fn reach(kept: &mut Arc<Drift<T>>, [across, down]: [Range<i64>; 2], of: impl Fn(Range<i64>, i64, &mut [T]) + Sync) {
        let eight = EIGHT as i64;
        let across = across.start.div_euclid(eight) * eight..-(-across.end).div_euclid(eight) * eight;
        if within(&across, &kept.across) && within(&down, &kept.down) {
            return;
        }
        if len(&across) > kept.wide || len(&down) > kept.high {
            *kept = Arc::new(Drift::new(len(&across), len(&down), kept.seen));
        }
        let this = Arc::make_mut(kept);
        let apart = |a: &Range<i64>, b: &Range<i64>| a.end <= b.start || b.end <= a.start;
        if apart(&across, &this.across) || apart(&down, &this.down) {
            (this.across, this.down) = (across.start..across.start, down.start..down.start);
        }
        let (columns, rows) = (widened(&this.across, &across, this.wide), widened(&this.down, &down, this.high));
        let had = [this.across.start.max(columns.start)..this.across.end.min(columns.end), this.down.start.max(rows.start)..this.down.end.min(rows.end)];
        // What is new above and below, all the way across, and to the left and
        // right of what is there.
        let new = [
            (columns.clone(), rows.start..had[1].start),
            (columns.clone(), had[1].end..rows.end),
            (columns.start..had[0].start, had[1].clone()),
            (had[0].end..columns.end, had[1].clone()),
        ];
        this.first = (rows.start * this.wide as i64 + columns.start).rem_euclid((this.wide * this.high) as i64) as usize;
        (this.across, this.down) = (columns, rows);
        let many: usize = new.iter().map(|(across, down)| len(across) * len(down)).sum();
        let bands = new.into_iter().filter(|(across, down)| len(across) * len(down) > 0).flat_map(|(across, down)| {
            (down.start..down.end).step_by(BAND).map(move |row| (across.clone(), row..(row + BAND as i64).min(down.end)))
        });
        let this = Mutex::new(this);
        let one = |(across, down): (Range<i64>, Range<i64>)| {
            let mut made = vec![T::default(); len(&across) * len(&down)];
            of(across.clone(), down.start, &mut made);
            let mut this = this.lock().unwrap_or_else(PoisonError::into_inner);
            for (row, made) in down.zip(made.chunks_exact(len(&across))) {
                this.put(across.start, row, made);
            }
        };
        if many <= FEW { bands.for_each(one) } else { shared(bands, one) }
    }

    /// Where a place is.
    fn place(&self, column: i64, row: i64) -> usize {
        let at = self.first + (row - self.down.start) as usize * self.wide + (column - self.across.start) as usize;
        let round = self.wide * self.high;
        if at < round { at } else { at - round }
    }

    fn put(&mut self, column: i64, row: i64, made: &[T]) {
        let round = self.wide * self.high;
        let mut at = self.place(column, row);
        for eight in made.chunks_exact(EIGHT) {
            let seen = eight.iter().rev().fold(0, |seen, of| seen << 1 | u8::from((self.seen)(of)));
            for at in [at, round + at].into_iter().take(1 + usize::from(at < self.wide)) {
                self.all[at..at + EIGHT].copy_from_slice(eight);
                self.some[at / 8] = seen;
            }
            at = if at + EIGHT == round { 0 } else { at + EIGHT };
        }
    }

    /// So many places of a row, from a column on.
    pub fn row(&self, column: i64, row: i64, many: usize) -> &[T] {
        assert!(within(&(column..column + many as i64), &self.across) && within(&(row..row + 1), &self.down), "a place that was asked for");
        &self.all[self.place(column, row)..][..many]
    }

    /// Whether there is anything to be seen at them: a bit for each, eight to a
    /// byte, and how many of the first byte's are of places before.
    pub fn some(&self, column: i64, row: i64, many: usize) -> (&[u8], usize) {
        assert!(within(&(column..column + many as i64), &self.across) && within(&(row..row + 1), &self.down), "a place that was asked for");
        let at = self.place(column, row);
        (&self.some[at / 8..], at % 8)
    }

    /// The rows that are there now.
    pub fn rows(&self) -> Range<i64> {
        self.down.clone()
    }

    /// The whole ring, for what goes from row to row as it goes along.
    pub fn all(&self) -> &[T] {
        &self.all
    }

    /// Where the first of these columns and rows is in it, how far one row is from the
    /// next, and after how many places it begins again.
    pub fn ring(&self, columns: &Range<i64>, rows: &Range<i64>) -> [usize; 3] {
        assert!(within(columns, &self.across) && within(rows, &self.down), "places that were asked for");
        [self.place(columns.start, rows.start), self.wide, self.wide * self.high]
    }
}

/// How the points of the screen lie over such a grid, across it or down: where
/// the first one is, and how much farther on the next, in parts of 2 to the
/// 32nd of the way from one of its places to the next.
#[derive(Clone, Copy)]
pub struct Over {
    from: i64,
    on: i64,
}

impl Over {
    pub fn new(from: f64, on: f64) -> Over {
        let round = |v: f64| (v * 4_294_967_296.0).round() as i64;
        Over { from: round(from), on: round(on) }
    }

    /// The place before a point, and how far past it that is, in 255ths.
    pub fn at(self, n: usize) -> (i64, i32) {
        let at = self.from + self.on * n as i64;
        (at >> 32, (((at as u32 >> 8) * 255 + (1 << 23)) >> 24) as i32)
    }

    /// All the places that so many points are between.
    pub fn all(self, many: usize) -> Range<i64> {
        self.at(0).0..self.at(many - 1).0 + 2
    }
}

/// Where in noise the places of a grid are: the first, and how much more it is
/// for each column and each row, in parts of 2 to the 56th of the way from one
/// corner to the next, so that it comes round after 256 (../lanes/ahead.h).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Places {
    from: [i64; 2],
    across: [i64; 2],
    down: [i64; 2],
}

impl Places {
    /// `fbm` at so many sizes, each turned from the one before and twice as
    /// fine.
    pub fn sizes<const N: usize>(mut from: [f64; 2], mut across: [f64; 2], mut down: [f64; 2]) -> [Places; N] {
        let round = |of: [f64; 2]| of.map(|v| (v.rem_euclid(256.0) * (1_u64 << 56) as f64) as u64 as i64);
        [(); N].map(|()| {
            let here = Places { from: round(from), across: round(across), down: round(down) };
            (from, across, down) = (turned(from).map(|v| v + 11.3), turned(across), turned(down));
            here
        })
    }
}

/// How `fbm` goes from one size to the next.
pub fn turned([x, y]: [f64; 2]) -> [f64; 2] {
    [1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y]
}

/// The random numbers noise is made of: at each corner of its grid its own and
/// that of the next one across, as parts of 32767. After the last row there is
/// the first one again.
pub fn pairs() -> &'static [[i16; 2]] {
    static PAIRS: OnceLock<Vec<[i16; 2]>> = OnceLock::new();
    PAIRS.get_or_init(|| {
        let one = |i: usize| (numbers().corners[i] * 32767.0 + 0.5) as i16;
        (0..(PLACES + 1) * PLACES).map(|n| n / PLACES * CORNERS + n % PLACES).map(|i| [one(i), one(i + 1)]).collect()
    })
}

/// How many columns and rows it takes to hold so much.
pub(crate) fn sides<T>(columns: &Range<i64>, out: &[T]) -> [i32; 2] {
    let wide = len(columns);
    assert!(wide > 0 && wide % EIGHT == 0 && out.len() % wide == 0);
    [wide as i32, (out.len() / wide) as i32]
}

/// High thin cloud at these columns of so many rows of its grid, from one row
/// on: how much of it there is, in 255ths, where it begins at so much noise and
/// has all there is of it so much further on.
pub fn high_cloud(of: &[Places; 5], [from, further]: [f32; 2], columns: Range<i64>, row: i64, out: &mut [u8]) {
    let [wide, high] = sides(&columns, out);
    let [from, further] = [from, further].map(|v| (v * 32768.0 + 0.5) as i32);
    // SAFETY: it writes a byte for each place.
    unsafe { sonora_high_cloud(pairs().as_ptr().cast(), of.as_ptr(), from, further, columns.start, row, wide, high, out.as_mut_ptr()) }
}

unsafe extern "C" {
    fn sonora_high_cloud(pairs: *const i16, of: *const Places, from: i32, further: i32, column: i64, row: i64, wide: i32, high: i32, out: *mut u8);
}

/// Such a grid of bytes, and how the points of the screen lie over it.
pub struct Lies<T> {
    on: Arc<Drift<T>>,
    /// The column before the first point, how far past it that one and the
    /// next are, in 255ths, and whether the next is past another column.
    column: i64,
    right: [i32; 2],
    next: i32,
    down: Over,
    /// How many of its columns a row can read.
    many: usize,
}

impl<T: Copy + Default + Send + Sync> Lies<T> {
    /// `wide` is how many points wide a place is, and `many` how many points a
    /// row has.
    pub fn new(on: &Arc<Drift<T>>, [across, down]: [Over; 2], wide: usize, many: usize) -> Lies<T> {
        let [(column, right), (after, next)] = [0, wide - 1].map(|n| across.at(n));
        Lies { on: on.clone(), column, right: [right, next], next: (after - column) as i32, down, many: reach(many, wide) }
    }

    /// Whether there is enough of it for a row of so many points.
    pub(crate) fn reaches(&self, many: usize, wide: usize) -> bool {
        self.many >= reach(many, wide)
    }

    pub(crate) fn row(&self, n: usize) -> Spot<'_> {
        let (row, down) = self.down.at(n);
        let read = |row| self.on.row(self.column, row, self.many).as_ptr().cast();
        let some = |row| self.on.some(self.column, row, self.many);
        let mut much = [0; 8];
        for (k, right) in self.right.into_iter().enumerate() {
            // (Together they are all there is.)
            let both = (right * down + 127) / 255;
            for (n, of) in [255 - right - down + both, right - both, down - both, both].into_iter().enumerate() {
                much[2 * n + k] = of as u8;
            }
        }
        Spot { above: read(row), below: read(row + 1), some: [some(row).0.as_ptr(), some(row + 1).0.as_ptr()], past: some(row).1 as i32, next: self.next, much, of: PhantomData }
    }
}

/// How many columns are read for so many points.
pub fn reach(many: usize, wide: usize) -> usize {
    many / wide + 10
}

/// Where a row reads a grid: the two rows of it that it is between, and a bit
/// for each of their places that has something to see, of which so many are of
/// places before; how many places on from one point the next one is; and how
/// much each of the four places about a point has of it (`spot` in ahead.h).
#[repr(C)]
pub(crate) struct Spot<'a> {
    above: *const u8,
    below: *const u8,
    some: [*const u8; 2],
    past: i32,
    next: i32,
    much: [u8; 8],
    of: PhantomData<&'a [u8]>,
}

/// (What a byte twice as large as 255 comes to is a little less than all.)
pub const ROUND: f32 = 32767.0 / 32512.0;

/// A part of one, in 32768ths.
pub fn part15(v: f32) -> i16 {
    (v * 32768.0 + 0.5).floor().clamp(-32768.0, 32767.0) as i16
}

/// How many points a row is worked out for: whole sixteens.
pub fn sixteens(n: usize) -> usize {
    n.next_multiple_of(16)
}

/// Have a row's pixels filled in, as many as makes whole sixteens.
pub(crate) fn fill(rgba: &mut [u8], of: impl FnOnce(&mut [u8])) {
    let n = rgba.len();
    if n % 64 == 0 {
        return of(rgba);
    }
    let mut more = vec![255; 4 * sixteens(n / 4)];
    of(&mut more);
    rgba.copy_from_slice(&more[..n]);
}
