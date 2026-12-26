// SPDX-License-Identifier: AGPL-3.0-only

//! Rows painted a thing at a time.
//!
//! Sonora's programs ask, at every point, what of everything there is comes
//! near it, as they have to on a graphics card. A processor is far quicker
//! the other way round: where each thing is gets worked out once a frame,
//! and each row is gone along with only the things that come into it, each
//! painted where it is and nowhere else.

use std::borrow::Cow;
use std::ops::{Add, Deref, DerefMut, Mul, Range, Sub};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::along;
use crate::glsl::*;
use crate::kept::{Keeps, keeping};
use crate::{Row, Stage};

/// The light of a row's pixels while it is being painted: the picture, and
/// apart from it what is too small to matter to the type over it.
pub struct Strip {
    pub y: f32,
    /// Where the first pixel is across, how far on the next is, and how many
    /// there are to one of Sonora's.
    pub x: f32,
    pub step: f32,
    pub over: f32,
    pub many: usize,
    pub col: Vec<V3>,
    pub spark: Vec<V3>,
}

impl Strip {
    pub fn new(row: &Row) -> Strip {
        let n = row.rgba.len() / 4;
        Strip { y: row.y, x: row.x, step: row.step, over: 1.0 / row.step, many: n, col: vec![V3::ZERO; n], spark: vec![V3::ZERO; n] }
    }

    /// Only where a row's pixels are, for a picture whose light is worked out
    /// in whole numbers.
    pub fn place(row: &Row) -> Strip {
        Strip { y: row.y, x: row.x, step: row.step, over: 1.0 / row.step, many: row.rgba.len() / 4, col: Vec::new(), spark: Vec::new() }
    }

    /// Where a pixel is across.
    #[inline(always)]
    pub fn at(&self, i: usize) -> f32 {
        self.x + i as f32 * self.step
    }

    /// The first pixel at a place or past it.
    #[inline(always)]
    pub fn from(&self, x: f32) -> usize {
        let v = (x - self.x) * self.over;
        let whole = v as i32;
        // (A place may be past all there is.)
        let i = if (whole as f32) < v { whole.saturating_add(1) } else { whole };
        (i.max(0) as usize).min(self.many)
    }

    /// The pixels from one place up to another.
    #[inline(always)]
    pub fn within(&self, from: f32, to: f32) -> Range<usize> {
        let (from, to) = (self.from(from), self.from(to));
        from..to.max(from)
    }

    /// Lay a color over some of it: `cover` of it at each pixel, by where
    /// that is across, and as much taken from the points of light.
    #[inline(always)]
    pub fn lay(&mut self, pixels: Range<usize>, mut of: impl FnMut(f32) -> (V3, f32)) {
        let mut x = self.at(pixels.start);
        for (col, spark) in self.col[pixels.clone()].iter_mut().zip(&mut self.spark[pixels]) {
            let (color, cover) = of(x);
            if cover > 0.0 {
                *col = col.mix(color, cover);
                *spark = *spark * (1.0 - cover);
            }
            x += self.step;
        }
    }

    /// Finish the row: bounded, and as the screen shows it.
    pub fn finish(self, stage: &Stage, row: &mut Row) {
        row.finish(stage, &self.col, &self.spark);
    }
}

/// Things by the rows they come into: the numbers of those that come into
/// each band of the screen, in the order they were given.
pub struct Bands {
    from: f32,
    over: f32,
    starts: Vec<u32>,
    which: Vec<u32>,
}

impl Bands {
    /// For things that each go from one height to another, in bands `deep`.
    pub fn sort(stage: &Stage, deep: f32, all: impl Iterator<Item = (f32, f32)>) -> Bands {
        let (from, to) = (stage.to_sonora(0.0, 0.0).y, stage.to_sonora(0.0, stage.screen.1 as f32).y);
        let over = 1.0 / deep;
        let many = ((to - from) * over) as usize + 1;
        let mut meet: Vec<(u32, u32)> = Vec::new();
        let mut starts = vec![0; many + 1];
        for (n, (low, high)) in all.enumerate() {
            if high < from || low > to || low > high {
                continue;
            }
            let first = (max(low - from, 0.0) * over) as usize;
            let last = (((high - from) * over) as usize).min(many - 1);
            for band in first..=last {
                meet.push((band as u32, n as u32));
                starts[band + 1] += 1;
            }
        }
        for n in 1..starts.len() {
            starts[n] += starts[n - 1];
        }
        let mut next = starts.clone();
        let mut which = vec![0; meet.len()];
        for (band, n) in meet {
            which[next[band as usize] as usize] = n;
            next[band as usize] += 1;
        }
        Bands { from, over, starts, which }
    }

    /// The things that may come into a row.
    #[inline(always)]
    pub fn at(&self, y: f32) -> &[u32] {
        let band = (((y - self.from) * self.over).max(0.0) as usize).min(self.starts.len() - 2);
        &self.which[self.starts[band] as usize..self.starts[band + 1] as usize]
    }
}

/// What is soft in a picture: worked out at places set `apart`, and smooth
/// between them.
pub struct Soft<T> {
    from: V2,
    apart: V2,
    over: V2,
    across: usize,
    all: Vec<T>,
}

impl<T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>> Soft<T> {
    /// Over the whole screen.
    pub fn new(stage: &Stage, apart: V2, of: impl Fn(V2) -> T) -> Soft<T> {
        Soft::over(stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32), apart, of)
    }

    /// Over a part of it, from one corner to the other.
    pub fn over(from: V2, to: V2, apart: V2, of: impl Fn(V2) -> T) -> Soft<T> {
        let many = |v: f32, apart: f32| (v / apart) as usize + 2;
        let (across, down) = (many(to.x - from.x, apart.x), many(to.y - from.y, apart.y));
        let all = (0..across * down).map(|n| of(from + v2((n % across) as f32, (n / across) as f32) * apart)).collect();
        Soft { from, apart, over: 1.0 / apart, across, all }
    }

    /// Something else at the same places, from what is at each, at the next
    /// one across, and at the next one down.
    pub fn with_next<U>(&self, of: impl Fn(T, T, T) -> U) -> Soft<U> {
        let rows = self.rows();
        let at = |x: usize, y: usize| self.all[y.min(rows - 1) * self.across + x.min(self.across - 1)];
        let all = (0..self.all.len()).map(|n| (n % self.across, n / self.across)).map(|(x, y)| of(at(x, y), at(x + 1, y), at(x, y + 1))).collect();
        Soft { from: self.from, apart: self.apart, over: self.over, across: self.across, all }
    }

    /// How many rows it has.
    pub fn rows(&self) -> usize {
        self.all.len() / self.across
    }

    /// Its rows from one height to another.
    pub fn rows_within(&self, from: f32, to: f32) -> Range<usize> {
        let at = |y: f32| (y - self.from.y) * self.over.y;
        (at(from).max(-0.999) + 0.999_99) as usize..((at(to) + 1.0).max(0.0) as usize).min(self.rows())
    }

    /// The places in a row of its from one place across to another.
    #[inline(always)]
    pub fn places_within(&self, from: f32, to: f32) -> Range<usize> {
        let at = |x: f32| (((x - self.from.x) * self.over.x).max(-0.999) + 0.999_99) as usize;
        let to = at(to).min(self.across);
        at(from).min(to)..to
    }

    /// One of its rows, to paint on: where its first place is, and what is
    /// at each.
    pub fn row_mut(&mut self, n: usize) -> (V2, &mut [T]) {
        (self.from + v2(0.0, n as f32 * self.apart.y), &mut self.all[n * self.across..(n + 1) * self.across])
    }

    /// What is at a place.
    #[inline(always)]
    pub fn at(&self, p: V2) -> T {
        let v = (p - self.from) * self.over;
        let (x, y) = ((v.x.max(0.0) as usize).min(self.across - 2), (v.y.max(0.0) as usize).min(self.rows() - 2));
        let (part_x, part_y) = (v.x - x as f32, v.y - y as f32);
        let four = &self.all[y * self.across + x..][..self.across + 2];
        let (upper, lower) = (four[0] + (four[1] - four[0]) * part_x, four[self.across] + (four[self.across + 1] - four[self.across]) * part_x);
        upper + (lower - upper) * part_y
    }

    /// Each pixel of a row with what is there.
    #[inline(always)]
    pub fn along(&self, y: f32, x: f32, step: f32, many: usize, mut each: impl FnMut(usize, T)) {
        // Closer together than the pixels, there may be more than one place
        // from each of those to the next.
        if self.apart.x < step {
            return (0..many).for_each(|i| each(i, self.at(v2(x + i as f32 * step, y))));
        }
        let v = (y - self.from.y) * self.over.y;
        let down = (v.max(0.0) as usize).min(self.rows() - 2);
        let part = v - down as f32;
        let (upper, lower) = (&self.all[down * self.across..][..self.across], &self.all[(down + 1) * self.across..][..self.across]);
        let at = |i: usize| upper[i] + (lower[i] - upper[i]) * part;
        // Along between two places at a time, in even steps.
        let mut i = 0;
        let last = self.across - 2;
        let mut place = (((x - self.from.x) * self.over.x).max(0.0) as usize).min(last);
        let mut before = at(place);
        while i < many {
            let after = at(place + 1);
            let on = (x + i as f32 * step - self.from.x) * self.over.x - place as f32;
            let slope = after - before;
            let mut now = before + slope * on;
            let each_on = slope * (step * self.over.x);
            // The pixels before the next place.
            let to = if place == last { many } else { (i + (((1.0 - on) * self.apart.x / step) as usize) + 1).min(many) };
            for n in i..to {
                each(n, now);
                now = now + each_on;
            }
            i = to;
            before = after;
            place = (place + 1).min(last);
        }
    }
}

/// What hardly changes in a picture, kept from one frame to the next: each
/// row as it was last worked out, and what it was worked out for.
pub struct Kept<T> {
    told: Told,
    /// How many of its rows there are to one of Sonora's, one for each of
    /// the screen's.
    over: f32,
    rows: Vec<Mutex<KeptRow<T>>>,
}

/// What a style is told that stays the same while it shows: if it is not
/// this, all is to be worked out again.
type Told = ((u32, u32), f32, [V3; 6]);

pub struct KeptRow<T> {
    /// Where its first pixel is, and how far on the next.
    place: [f32; 3],
    at: [f32; 2],
    all: Vec<T>,
}

impl<T> Deref for KeptRow<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.all
    }
}

/// Where a picture has what it keeps.
pub struct Keeper<T>(Mutex<Option<Arc<Kept<T>>>>);

impl<T: Send> Keeps for Keeper<T> {
    fn let_go(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl<T: Send> Keeper<T> {
    pub const fn new() -> Keeper<T> {
        Keeper(Mutex::new(None))
    }

    /// What is kept for this style, on this day; nothing yet, if that has
    /// changed.
    pub fn take(&'static self, stage: &Stage) -> Arc<Kept<T>> {
        let told = (stage.screen, stage.seed, stage.c);
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.as_ref().filter(|kept| kept.told == told) {
            return kept.clone();
        }
        let rows = (0..stage.screen.1).map(|_| Mutex::new(KeptRow { place: [0.0; 3], at: [0.0; 2], all: Vec::new() })).collect();
        let new = Arc::new(Kept { told, over: 1.0 / (stage.to_sonora(0.0, 1.0).y - stage.to_sonora(0.0, 0.0).y), rows });
        if kept.replace(new.clone()).is_none() {
            keeping(self);
        }
        new
    }
}

impl<T> Kept<T> {
    /// A row of it. It is worked out again if either of the two numbers it
    /// goes by is now further than `slack` from what it was then. (Some rows
    /// have less of that than others, so that they don't all come due in the
    /// same frame.)
    pub fn row(&self, strip: &Strip, at: [f32; 2], slack: f32, of: impl FnOnce(&mut Vec<T>)) -> MutexGuard<'_, KeptRow<T>> {
        let n = ((strip.y * self.over) as usize).min(self.rows.len() - 1);
        let mut row = self.rows[n].lock().unwrap_or_else(PoisonError::into_inner);
        let place = [strip.y, strip.x, strip.step];
        let slack = slack * (0.5 + 0.5 * fract(n as f32 * 0.618));
        let near = (row.at[0] - at[0]).abs() < slack && (row.at[1] - at[1]).abs() < slack;
        if !near || row.place != place || row.all.len() != strip.many {
            row.all.clear();
            of(&mut row.all);
            (row.place, row.at) = (place, at);
        }
        row
    }
}

impl<T> Kept<T> {
    /// The same for a row that is not a `Strip`, given where it is (its
    /// height, its first pixel, and how far on the next is) and how many of
    /// `T` there are to be of it.
    pub fn row_at(&self, place: [f32; 3], many: usize, at: [f32; 2], slack: f32, of: impl FnOnce(&mut Vec<T>)) -> MutexGuard<'_, KeptRow<T>> {
        let n = ((place[0] * self.over) as usize).min(self.rows.len() - 1);
        let mut row = self.rows[n].lock().unwrap_or_else(PoisonError::into_inner);
        let near = (row.at[0] - at[0]).abs() < slack && (row.at[1] - at[1]).abs() < slack;
        if !near || row.place != place || row.all.len() != many {
            row.all.clear();
            of(&mut row.all);
            (row.place, row.at) = (place, at);
        }
        row
    }
}

/// (What is kept may be added to: a place left open can be filled in when
/// it is first wanted.)
impl<T> DerefMut for KeptRow<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.all
    }
}

/// How much is left of something by how far it is: one over e to that,
/// looked up.
#[inline(always)]
pub fn fade(far: f32) -> f32 {
    static TABLE: [f32; 1025] = {
        let (mut table, mut left, mut n) = ([0.0; 1025], 0.996_101_369_470_117_5_f64, 0);
        while n < 1024 {
            table[n] = left as f32;
            left *= 0.992_217_938_260_243_3;
            n += 1;
        }
        table
    };
    TABLE[((far * 128.0) as usize).min(1024)]
}

/// Numbers (or colors) that are the same along every row of a frame: the first
/// row that asks for them works them out. It goes with what is worked out once
/// a frame.
pub struct Same<T = f32>(OnceLock<([f32; 2], Vec<T>)>);

impl<T> Default for Same<T> {
    fn default() -> Same<T> {
        Same(OnceLock::new())
    }
}

impl<T: Clone> Same<T> {
    /// The number at each pixel, by where that is across.
    pub fn along(&self, strip: &Strip, of: impl Fn(f32) -> T) -> Cow<'_, [T]> {
        let place = [strip.x, strip.step];
        let all = || (0..strip.many).map(|i| of(strip.at(i))).collect::<Vec<T>>();
        let (was, kept) = self.0.get_or_init(|| (place, all()));
        if *was == place && kept.len() == strip.many { Cow::Borrowed(kept) } else { Cow::Owned(all()) }
    }
}

impl Strip {
    /// Lay a color over what is to the right, as most pictures do beneath a
    /// list: nothing of it up to one place, and `most` of it from another on.
    pub fn veil(&mut self, same: &Same, color: V3, from: f32, to: f32, most: f32) {
        if most > 0.0 {
            let much = same.along(self, |x| most * smoothstep(from, to, x));
            let pixels = self.from(from)..self.many;
            along::lay(&mut self.col[pixels.clone()], color, &much[pixels]);
        }
    }
}

impl<T: Clone> Kept<T> {
    /// A list kept with a row, of so many of anything: each is `new` again
    /// if either of the two numbers it goes by has changed.
    pub fn list(&self, strip: &Strip, at: [f32; 2], many: usize, new: T) -> MutexGuard<'_, KeptRow<T>> {
        let n = ((strip.y * self.over) as usize).min(self.rows.len() - 1);
        let mut row = self.rows[n].lock().unwrap_or_else(PoisonError::into_inner);
        let place = [strip.y, strip.x, strip.step];
        if row.place != place || row.at != at || row.all.len() != many {
            row.all.clear();
            row.all.resize(many, new);
            (row.place, row.at) = (place, at);
        }
        row
    }
}

/// What of a row is between two lines side by side: about `middle`, and `on`
/// from there for each unit down, `half` to each side.
#[derive(Clone, Copy)]
pub struct Cut {
    middle: f32,
    on: f32,
    half: f32,
}

impl Cut {
    /// Between where `way`, taken from the place that rows are counted from,
    /// comes to the one number and to the other.
    pub fn new(way: V2, from: f32, to: f32) -> Cut {
        let over = 1.0 / if way.x.abs() < 1e-4 { 1e-4 } else { way.x };
        Cut { middle: 0.5 * (from + to) * over, on: -way.y * over, half: 0.5 * ((to - from) * over).abs() }
    }

    /// What is within all of them, of the row so far down: from where to
    /// where across, or the other way round if there is nothing.
    #[inline(always)]
    pub fn within(cuts: &[Cut], down: f32) -> (f32, f32) {
        cuts.iter().fold((-1e4, 1e4), |(from, to), cut| {
            let middle = cut.middle + cut.on * down;
            (max(from, middle - cut.half), min(to, middle + cut.half))
        })
    }
}

/// What goes by beneath the screen and does not change itself: its rows are
/// kept by where they are in it, and only those that have just come into
/// sight are worked out.
impl<T: Send> Keeper<T> {
    /// What is kept of it, in so many rows, which should be a few more than
    /// are in sight at once.
    pub fn take_rows(&'static self, stage: &Stage, many: usize) -> Arc<Kept<T>> {
        let told = (stage.screen, stage.seed, stage.c);
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.as_ref().filter(|kept| kept.told == told && kept.rows.len() == many) {
            return kept.clone();
        }
        let rows = (0..many).map(|_| Mutex::new(KeptRow { place: [f32::NAN; 3], at: [0.0; 2], all: Vec::new() })).collect();
        let new = Arc::new(Kept { told, over: 1.0, rows });
        if kept.replace(new.clone()).is_none() {
            keeping(self);
        }
        new
    }
}

impl<T> Kept<T> {
    /// A row of it by its number there, given a number that all of it goes by
    /// besides. (Of two rows at once, the one before the other is to be asked
    /// for first.)
    pub fn passing(&self, n: i32, strip: &Strip, at: f32, of: impl FnOnce(&mut Vec<T>)) -> MutexGuard<'_, KeptRow<T>> {
        let mut row = self.rows[n.rem_euclid(self.rows.len() as i32) as usize].lock().unwrap_or_else(PoisonError::into_inner);
        let (place, at) = ([n as f32, strip.x, strip.step], [at, 0.0]);
        if row.place != place || row.at != at || row.all.len() != strip.many {
            row.all.clear();
            of(&mut row.all);
            (row.place, row.at) = (place, at);
        }
        row
    }
}

/// A line across the picture, by how far past it a place is: less than
/// nothing before it.
#[derive(Clone, Copy, Default)]
pub struct Edge {
    pub x: f32,
    pub y: f32,
    pub c: f32,
    /// Less one over `x`, or nothing if a row never crosses it.
    root: f32,
}

impl Edge {
    /// Through a place, and past it this way.
    pub fn new(at: V2, way: V2) -> Edge {
        Edge { x: way.x, y: way.y, c: -at.dot(way), root: if way.x.abs() > 1e-5 { -1.0 / way.x } else { 0.0 } }
    }

    /// How far past it a row is where it begins, at nothing across.
    #[inline(always)]
    pub fn on(&self, y: f32) -> f32 {
        self.y * y + self.c
    }

    /// Where a row crosses it, given how far past it the row begins.
    #[inline(always)]
    pub fn cross(&self, on: f32) -> f32 {
        on * self.root
    }

    /// Whether a row crosses it at all.
    #[inline(always)]
    pub fn level(&self) -> bool {
        self.root == 0.0
    }
}

/// A stretch of a row, cut down by one edge after another.
#[derive(Clone, Copy)]
pub struct Stretch {
    pub from: f32,
    pub to: f32,
}

impl Stretch {
    /// What of it is past an edge, or on it.
    #[inline(always)]
    pub fn past(&mut self, edge: &Edge, on: f32) {
        if edge.level() {
            if on < 0.0 {
                self.to = f32::MIN;
            }
        } else if edge.x > 0.0 {
            self.from = max(self.from, edge.cross(on));
        } else {
            self.to = min(self.to, edge.cross(on));
        }
    }

    /// What of it is before an edge.
    #[inline(always)]
    pub fn before(&mut self, edge: &Edge, on: f32) {
        if edge.level() {
            if on >= 0.0 {
                self.to = f32::MIN;
            }
        } else if edge.x > 0.0 {
            self.to = min(self.to, edge.cross(on));
        } else {
            self.from = max(self.from, edge.cross(on));
        }
    }
}

/// `noise` at a grid of points that are close together, `wide` to a row, row
/// after row: a corner of the noise is asked for once, and how far a column or
/// a row is on its way to the next is worked out once.
pub fn noise_grid(from: V2, apart: V2, wide: usize, high: usize) -> Vec<f32> {
    let line = |from: f32, apart: f32, many: usize| -> (f32, Vec<(usize, f32)>) {
        let first = from.floor();
        let places = (0..many).map(|n| {
            let at = from + n as f32 * apart - first;
            let f = at - at.floor();
            (at as usize, f * f * f * (f * (f * 6.0 - 15.0) + 10.0))
        });
        (first, places.collect())
    };
    let ((left, columns), (top, rows)) = (line(from.x, apart.x, wide), line(from.y, apart.y, high));
    let corners = columns.last().map_or(0, |&(at, _)| at + 2);
    let mut above_and_below: [(usize, Vec<f32>); 2] = [(usize::MAX, Vec::new()), (usize::MAX, Vec::new())];
    let mut between = vec![0.0; corners];
    let mut out = Vec::with_capacity(wide * high);
    for &(row, on) in &rows {
        for (n, line) in above_and_below.iter_mut().enumerate() {
            if line.0 != row + n {
                *line = (row + n, (0..corners).map(|x| hash2(v2(left + x as f32, top + (row + n) as f32))).collect());
            }
        }
        for ((between, a), b) in between.iter_mut().zip(&above_and_below[0].1).zip(&above_and_below[1].1) {
            *between = a + (b - a) * on;
        }
        out.extend(columns.iter().map(|&(x, on)| between[x] + (between[x + 1] - between[x]) * on));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of noise is the noise, at every point of it.
    #[test]
    fn noise_on_a_grid() {
        let (from, apart) = (v2(-3.7, 141.2), v2(0.13, 0.41));
        for (n, v) in noise_grid(from, apart, 50, 9).iter().enumerate() {
            let at = from + v2((n % 50) as f32, (n / 50) as f32) * apart;
            assert!((v - noise(at)).abs() < 1e-3, "{at:?}: {v} is not {}", noise(at));
        }
    }
}
