// SPDX-License-Identifier: AGPL-3.0-only

//! A row's numbers in sixteen bits, worked out eight at a time.
//!
//! A small ARM's vector unit is no quicker with four fractions than its core
//! is with one after another, but it does eight whole numbers of sixteen
//! bits in the time of two. So what a picture has to work out at every point
//! goes quickest in those (../lanes/eights.h), and they are fine enough for
//! light that comes out as a byte.
//!
//! What is here is what more than one picture asks for (../lanes/eights.c).
//! Those that have a row of their own in C have a file of their own beside
//! it, and one here (eights/) that hands it what it reads.

use std::sync::{Arc, Mutex, OnceLock, PoisonError, TryLockError};

use crate::glsl::{CORNERS, PLACES, V2, V3, numbers};
use crate::kept::{Keeps, keeping};
use crate::lanes::Told;
use crate::{Row, Stage, shown_table};

pub mod chiffon;
pub mod city;
pub mod cloudnine;
pub mod cloudsea;
pub mod conservatory;
pub mod cumulus;
pub mod curtain;
pub mod dapple;
pub mod earthrise;
pub mod fiberoptic;
pub mod field;
pub mod freshtracks;
pub mod galaxy;
pub mod glass;
pub mod holofoil;
pub mod inkwash;
pub mod inkwater;
pub mod jellies;
pub mod koi;
pub mod lanterns;
pub mod lava;
pub mod lie;
pub mod lights;
pub mod loworbit;
pub mod loxodrome;
pub mod maelstrom;
pub mod marbled;
pub mod mobile;
pub mod murmuration;
pub mod nightblossoms;
pub mod nixie;
pub mod parasol;
pub mod patchwork;
pub mod peloton;
pub mod planisphere;
pub mod plasma;
pub mod plumage;
pub mod pointillist;
pub mod pool;
pub mod rainrings;
pub mod record;
pub mod rings;
pub mod saturn;
pub mod scales;
pub mod seasparkle;
pub mod shore;
pub mod silk;
pub mod slotcanyon;
pub mod snowglobe;
pub mod solarflare;
pub mod swell;
pub mod terraincognita;
pub mod trails;
pub mod windowcat;

/// How many points a row is worked out for: whole eights.
pub fn whole(n: usize) -> usize {
    n.div_ceil(8) * 8
}

/// Rows worked out once, and kept for as long as what they were worked out
/// for is the same.
pub struct Rows<K, T>(Mutex<Vec<Option<(Place, K, Arc<T>)>>>);

/// Where a row begins, how far apart its points are, and how many there are.
type Place = ([f32; 3], usize);

impl<K: Send, T: Send + Sync> Keeps for Rows<K, T> {
    fn let_go(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Vec::new();
    }
}

impl<K: PartialEq + Send, T: Send + Sync> Rows<K, T> {
    pub const fn new() -> Rows<K, T> {
        Rows(Mutex::new(Vec::new()))
    }

    pub fn get(&'static self, stage: &Stage, row: &Row, key: K, of: impl FnOnce() -> T) -> Arc<T> {
        let place = ([row.x, row.y, row.step], row.rgba.len());
        let n = (row.y / stage.to_sonora(0.0, 1.0).y) as usize;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Some((was, for_, kept))) = all.get(n) {
            if *was == place && *for_ == key {
                return kept.clone();
            }
        }
        // (The others need not wait for it.)
        drop(all);
        let new = Arc::new(of());
        all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.is_empty() {
            keeping(self);
        }
        if all.len() <= n {
            all.resize_with(n + 1, || None);
        }
        all[n] = Some((place, key, new.clone()));
        new
    }
}

/// Rows of what goes slowly, worked out again in turns: at each frame a few,
/// each when the time has come for it, so that a picture with something quick
/// in it can have many frames without all of it being worked out for each.
pub struct Turns<T>(Mutex<Vec<Option<Turn<T>>>>);

struct Turn<T> {
    place: Place,
    seed: f32,
    time: f32,
    moved: f32,
    kept: Arc<T>,
}

impl<T: Send + Sync> Keeps for Turns<T> {
    fn let_go(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Vec::new();
    }
}

impl<T: Send + Sync> Turns<T> {
    pub const fn new() -> Turns<T> {
        Turns(Mutex::new(Vec::new()))
    }

    /// What is kept for a row, or that worked out: once in so many seconds,
    /// and as soon as `moved`, which is what the wheel moves, is further from
    /// what it was then than `most`. Rows beside each other are a quarter of
    /// that time apart at the most, so nothing that moves looks torn.
    pub fn get(&'static self, stage: &Stage, row: &Row, lasts: f32, (moved, most): (f32, f32), of: impl FnOnce() -> T) -> Arc<T> {
        const ORDER: [f32; 8] = [0.0, 0.25, 0.5, 0.75, 0.75, 0.5, 0.25, 0.0];
        let place = ([row.x, row.y, row.step], row.rgba.len());
        let n = (row.y / stage.to_sonora(0.0, 1.0).y) as usize;
        let turn = |time: f32| (time / lasts + ORDER[n % 8]).floor();
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Some(was)) = all.get(n) {
            let soon = (stage.time - was.time).abs() <= lasts && turn(stage.time) == turn(was.time);
            if was.place == place && was.seed == stage.seed && soon && (moved - was.moved).abs() <= most {
                return was.kept.clone();
            }
        }
        // (The others need not wait for it.)
        drop(all);
        let kept = Arc::new(of());
        all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.is_empty() {
            keeping(self);
        }
        if all.len() <= n {
            all.resize_with(n + 1, || None);
        }
        all[n] = Some(Turn { place, seed: stage.seed, time: stage.time, moved, kept: kept.clone() });
        kept
    }
}

/// What some rows of one frame share, each made by the first that asks for it
/// and let go of a few later, so that a frame goes through little memory. What
/// it was in is left for the next frame's. There are places for so many at once.
pub struct Shared<T: Send + Sync + 'static, const PLACES: usize = 16>([Mutex<Option<(usize, Arc<T>)>>; PLACES], Option<&'static Left<T>>);

/// What the last frame's shared rows were in.
pub struct Left<T>(Mutex<(bool, Vec<Arc<T>>)>);

impl<T> Left<T> {
    pub const fn new() -> Left<T> {
        Left(Mutex::new((false, Vec::new())))
    }
}

impl<T: Send + Sync, const PLACES: usize> Shared<T, PLACES> {
    pub fn new(left: &'static Left<T>) -> Self {
        // (Each goes where it was, as there may be more to some rows than to
        // others. No row is the last there could be.)
        let mut old = std::mem::take(&mut left.0.lock().unwrap_or_else(PoisonError::into_inner).1).into_iter();
        Shared(std::array::from_fn(|_| Mutex::new(old.next().map(|old| (usize::MAX, old)))), Some(left))
    }

    /// For rows that hold on to others: they go when the frame does.
    pub fn brief() -> Self {
        Shared(std::array::from_fn(|_| Mutex::new(None)), None)
    }

    /// The nth of them. `of` makes it, and is handed one that nobody needs any
    /// longer, if there is one, to be written over.
    pub fn get(&self, n: usize, of: impl FnOnce(Option<T>) -> T) -> Arc<T> {
        let mut place = self.0[n % self.0.len()].lock().unwrap_or_else(PoisonError::into_inner);
        let kept = match place.take() {
            Some((was, kept)) if was == n => kept,
            old => Arc::new(of(old.and_then(|(_, old)| Arc::try_unwrap(old).ok()))),
        };
        *place = Some((n, kept.clone()));
        kept
    }

    /// The same where one takes longer to make than its rows to show: a core
    /// that would have to wait for another to make it makes one of the next
    /// meanwhile. `many` is how many there are in all.
    pub fn get_ahead(&self, n: usize, many: usize, of: impl Fn(usize, Option<T>) -> T) -> Arc<T> {
        let free = |n: usize| match self.0[n % PLACES].try_lock() {
            Ok(place) => Some(place),
            Err(TryLockError::Poisoned(place)) => Some(place.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        for next in n..many.min(n + PLACES / 2) {
            let is_free = free(next).is_some_and(|place| next == n || place.as_ref().is_none_or(|(was, _)| *was != next));
            if is_free {
                let kept = self.get(next, |old| of(next, old));
                if next == n {
                    return kept;
                }
            }
            // (It may be there by now.)
            if next > n && free(n).is_some() {
                break;
            }
        }
        self.get(n, |old| of(n, old))
    }
}

impl<T: Send + Sync, const PLACES: usize> Drop for Shared<T, PLACES> {
    fn drop(&mut self) {
        let Some(Left(all)) = self.1 else { return };
        let mut left = all.lock().unwrap_or_else(PoisonError::into_inner);
        if !std::mem::replace(&mut left.0, true) {
            keeping(all);
        }
        // (Two frames may have been under way at once.)
        let more = self.0.len() - left.1.len().min(self.0.len());
        left.1.extend(self.0.iter_mut().filter_map(|row| row.get_mut().unwrap_or_else(PoisonError::into_inner).take()).map(|(_, row)| row).take(more));
    }
}

/// Room to work in, for as many rows as are drawn at once: it is used again
/// and again, so that a frame goes through little memory.
pub struct Spare<T>(Mutex<(bool, Vec<T>)>);

impl<T: Default + Send> Spare<T> {
    pub const fn new() -> Spare<T> {
        Spare(Mutex::new((false, Vec::new())))
    }

    /// Does something in it: what is in it is what the last one left.
    pub fn with<R>(&'static self, of: impl FnOnce(&mut T) -> R) -> R {
        let all = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut room = all().1.pop().unwrap_or_default();
        let made = of(&mut room);
        let mut all = all();
        if !std::mem::replace(&mut all.0, true) {
            keeping(&self.0);
        }
        all.1.push(room);
        made
    }
}

/// What is `down` of the way from one row of numbers to another.
pub fn between(rows: [&[i16]; 2], down: f32, out: &mut [i16]) {
    assert!(out.len() % 8 == 0 && rows.iter().all(|row| row.len() == out.len()));
    // SAFETY: all three have as many as it is told, in whole eights.
    unsafe { sonora8_between(rows[0].as_ptr(), rows[1].as_ptr(), (down * 32767.0) as i16, out.len() as i32, out.as_mut_ptr()) }
}

/// How many points come before a row's first where every other one is worked
/// out: four of those.
pub const BEFORE: usize = 8;

/// How many of those a row of so many points takes, with the ones before it,
/// and what is read past its end.
pub fn halves(n: usize) -> usize {
    whole(n.div_ceil(16) * 8 + 6)
}

/// Shows a row from what was worked out at every other point of every other
/// row, in 128ths of a step of 255: three rows of so many, one for each color,
/// that begin `BEFORE` points early. A row that was itself worked out is given
/// alone; one that wasn't is between the middle two of four, and `room` is for
/// working that out. The eights that `done` marks are left as they are.
pub fn from_halves(rows: &[&[i16]], many: usize, done: &[u8], room: &mut Vec<i16>, rgba: &mut [u8]) {
    let n = rgba.len() / 4;
    assert!(matches!(rows.len(), 1 | 4) && many % 8 == 0 && many >= halves(n) && rows.iter().all(|row| row.len() >= 3 * many) && done.len() >= n.div_ceil(8));
    let of: [_; 4] = std::array::from_fn(|k| rows.get(k).map_or(std::ptr::null(), |row| row.as_ptr()));
    room.resize(3 * many, 0);
    // SAFETY: it reads no further into the rows than `halves` allows for, has
    // room for one between them if there are four, and writes whole eights.
    fill_over(rgba, |rgba| unsafe { sonora8_from_halves(of.as_ptr(), many as i32, done.as_ptr(), (rgba.len() / 4) as i32, room.as_mut_ptr(), rgba.as_mut_ptr()) });
}

/// How much of its light a point keeps under a style's bound, by how light
/// it is (how dark, on a light screen): a number for every eighth of what
/// 16384 is one of.
pub struct Held {
    look: [f32; 4],
    knee: i32,
    held: Vec<i16>,
}

impl Held {
    /// For this style: made once, and kept until another is shown.
    pub fn of(stage: &Stage) -> Arc<Held> {
        static KEPT: Mutex<Option<Arc<Held>>> = Mutex::new(None);
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.as_ref().filter(|kept| kept.look[0] == stage.look[0] && kept.look[3] == stage.look[3]) {
            return kept.clone();
        }
        let most = if stage.look[3] < 0.5 { stage.look[0] } else { 1.0 - stage.look[0] };
        let knee = 0.55 * most;
        let held = |i: usize| {
            let l = (i as f32 + 0.5) / 2048.0;
            if l <= knee { 1.0 } else { (knee + (most - knee) * (1.0 - (-(l - knee) / (most - knee)).exp())) / l }
        };
        let new = Arc::new(Held { look: stage.look, knee: (knee * 16384.0) as i32, held: (0..4096).map(|i| (held(i) * 32767.0 + 0.5) as i16).collect() });
        *kept = Some(new.clone());
        new
    }

    /// All of it, and how light a point is before any is taken from it.
    pub fn table(&self) -> &[i16] {
        &self.held
    }
    pub fn knee(&self) -> i32 {
        self.knee
    }
}

/// What a style bounds its light by, as the lanes want it.
#[repr(C)]
pub(crate) struct Bound {
    held: *const i16,
    knee: i32,
    day: i32,
}

pub(crate) fn bound(stage: &Stage, held: &Held) -> Bound {
    Bound { held: held.table().as_ptr(), knee: held.knee(), day: (stage.look[3] >= 0.5) as i32 }
}

/// A color, or a share of one, in 16384ths.
pub fn part14(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|v| (v * 16384.0 + 0.5).floor().clamp(-32768.0, 32767.0) as i16)
}

/// Have a row's pixels filled in, as many as makes whole eights.
fn fill(rgba: &mut [u8], of: impl FnOnce(&mut [u8])) {
    let n = rgba.len();
    if n % 32 == 0 {
        return of(rgba);
    }
    let mut more = vec![255; whole(n / 4) * 4];
    of(&mut more);
    rgba.copy_from_slice(&more[..n]);
}

/// The same where some of them are left as they are.
fn fill_over(rgba: &mut [u8], of: impl FnOnce(&mut [u8])) {
    let n = rgba.len();
    if n % 32 == 0 {
        return of(rgba);
    }
    let mut more = vec![255; whole(n / 4) * 4];
    more[..n].copy_from_slice(rgba);
    of(&mut more);
    rgba.copy_from_slice(&more[..n]);
}

/// The random numbers noise is made of, four to a corner of its grid: its own,
/// and those of the corners after it (across, below, and both), a byte each.
pub fn corners() -> &'static [u32] {
    static FOUR: OnceLock<Vec<u32>> = OnceLock::new();
    FOUR.get_or_init(|| {
        let one = &numbers().corners;
        let byte = |i: usize| (one[i] * 255.0 + 0.5) as u32;
        let place = |n: usize| n / PLACES * CORNERS + n % PLACES;
        (0..PLACES * PLACES).map(place).map(|i| byte(i) | byte(i + 1) << 8 | byte(i + CORNERS) << 16 | byte(i + CORNERS + 1) << 24).collect()
    })
}

/// The same turned about, across for down: for a picture whose rows run down
/// the noise, which would read a row of the table for every point or two.
/// (Its places are given the other way round, too.)
pub fn corners_down() -> &'static [u32] {
    static FOUR: OnceLock<Vec<u32>> = OnceLock::new();
    FOUR.get_or_init(|| {
        let four = corners();
        (0..four.len()).map(|i| {
            let [here, across, below, both] = four[(i & 255) << 8 | i >> 8].to_le_bytes();
            u32::from_le_bytes([here, below, across, both])
        }).collect()
    })
}

/// A number of sixteen bits that changes evenly along a row: what it is at
/// the first point, and how much more at each after that, in 65536ths of its
/// last bit. (It comes round, as a place in noise does.)
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Even {
    at: i32,
    on: i32,
}

impl Even {
    pub fn new(at: f64, on: f64) -> Even {
        Even { at: (at * 65536.0) as i64 as i32, on: (on * 65536.0) as i64 as i32 }
    }

    /// The same, of what is known no better than a fraction of 32 bits is, and
    /// changes by less than sixteen bits hold: that is quicker.
    pub fn near(at: f32, on: f32) -> Even {
        let whole = at as i32;
        Even { at: (whole << 16).wrapping_add(((at - whole as f32) * 65536.0) as i32), on: (on * 65536.0) as i32 }
    }

    /// The same of a place in noise, which is given in 256ths.
    pub fn place(at: f64, on: f64) -> Even {
        Even::new(at * 256.0, on * 256.0)
    }

    /// How much more it is at each of eight points (`w8_even_by` in the C).
    fn by(self) -> [i16; 8] {
        std::array::from_fn(|i| ((i as i64 * i64::from(self.on) + 32768) >> 16) as i16)
    }
}

/// One of noise, in the numbers `noise` and `fbm` give.
pub const ALL_NOISE: f32 = 32512.5;

/// `noise` at places along a line, from one on and so far apart.
pub fn noise(from: V2, apart: V2, out: &mut [i16]) {
    assert!(out.len() % 8 == 0);
    let of = |at: f32, on: f32| Even::place(f64::from(at), f64::from(on));
    // SAFETY: it writes whole eights of numbers.
    unsafe { sonora8_noise(corners().as_ptr(), of(from.x, apart.x), of(from.y, apart.y), out.len() as i32, out.as_mut_ptr()) }
}

/// `fbm` (or, with three sizes, `fbm3`) at places along a line, from one on
/// and so far apart.
pub fn fbm(from: V2, apart: V2, sizes: usize, out: &mut [i16]) {
    let of = |v: V2| [f64::from(v.x), f64::from(v.y)];
    let at = self::sizes::<5>(of(from), of(apart));
    assert!(out.len() % 8 == 0 && sizes <= at.len());
    // SAFETY: it reads two for each size, and writes whole eights of numbers.
    unsafe { sonora8_fbm(corners().as_ptr(), at.as_ptr(), sizes as i32, out.len() as i32, out.as_mut_ptr()) }
}

/// Where such places are in the noise of each size.
fn sizes<const MANY: usize>(mut from: [f64; 2], mut apart: [f64; 2]) -> [[Even; 2]; MANY] {
    let turned = |[x, y]: [f64; 2], on: f64| [1.6 * x - 1.2 * y + on, 1.2 * x + 1.6 * y + on];
    std::array::from_fn(|_| {
        let here = [0, 1].map(|k| Even::place(from[k], apart[k]));
        (from, apart) = (turned(from, 11.3), turned(apart, 0.0));
        here
    })
}

/// `noise` at a height, at each corner across and at the one after it, from
/// the one before a place on.
fn corners_across(at: V2, field: &mut [i16]) {
    let corners = &numbers().corners;
    let (x, y) = (at.x.floor(), at.y.floor());
    let part = at.y - y;
    let gone = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    let of = |i: usize| {
        let corner = |down: i32| corners[(y as i32 + down) as usize % PLACES * CORNERS + (x as i32 + i as i32) as usize % PLACES];
        ((corner(0) + (corner(1) - corner(0)) * gone) * ALL_NOISE) as i16
    };
    let mut here = of(0);
    for (i, field) in field.chunks_exact_mut(2).enumerate() {
        let next = of(i + 1);
        (field[0], field[1]) = (here, next);
        here = next;
    }
}

unsafe extern "C" {
    fn sonora8_from_halves(of: *const *const i16, many: i32, done: *const u8, n: i32, between: *mut i16, rgba: *mut u8);
    fn sonora8_between(upper: *const i16, lower: *const i16, down: i16, n: i32, out: *mut i16);
    fn sonora8_noise(corners: *const u32, x: Even, y: Even, n: i32, out: *mut i16);
    fn sonora8_fbm(corners: *const u32, at: *const [Even; 2], sizes: i32, n: i32, out: *mut i16);
}

/// A mote in a row: which point, and how bright, in 16384ths.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Mote {
    pub at: u16,
    pub much: i16,
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::Shared;

    #[test]
    fn what_is_made_ahead_is_what_is_asked_for() {
        const MANY: usize = 300;
        let (shared, next) = (Shared::<usize, 8>::brief(), AtomicUsize::new(0));
        std::thread::scope(|cores| {
            for _ in 0..3 {
                cores.spawn(|| {
                    // Four rows after one another ask for each.
                    while let Some(n) = Some(next.fetch_add(1, Relaxed) / 4).filter(|n| *n < MANY) {
                        let made = shared.get_ahead(n, MANY, |n, _| {
                            assert!(n < MANY);
                            std::thread::yield_now();
                            n * n
                        });
                        assert_eq!(*made, n * n);
                    }
                });
            }
        });
    }
}
