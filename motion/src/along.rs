// SPDX-License-Identifier: AGPL-3.0-only

//! A row's numbers, worked out four at a time.
//!
//! Rust does not reach the vector unit of a 32-bit ARM, and C does
//! (../lanes/lanes.h), so what a picture written by hand has to work out at
//! every point of a row, and cannot lay out so as not to, is asked for here:
//! one step of it for the whole row, then the next, each a few times quicker
//! than a point at a time.

use crate::eights::corners;
use crate::glsl::{V2, V3, hash2, modf, v2};
use crate::lanes::{Finish, Told};
use crate::Stage;

unsafe extern "C" {
    fn sonora_noise(told: *const Told, x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_fbm(told: *const Told, x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_fbm3(told: *const Told, x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_noise_by(told: *const Told, x: *const f32, y: *const f32, size: *const f32, on: *const f32, n: i32, out: *mut f32);
    fn sonora_fbm_by(told: *const Told, x: *const f32, y: *const f32, size: *const f32, on: *const f32, n: i32, out: *mut f32);
    fn sonora_fbm3_by(told: *const Told, x: *const f32, y: *const f32, size: *const f32, on: *const f32, n: i32, out: *mut f32);
    fn sonora_soft(four: *const u32, sizes: i32, x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_noise_each(four: *const u32, x: *const u32, y: *const u32, n: i32, out: *mut i16);
    fn sonora_inks(col: *mut f32, colors: *const [i16; 4], much: *const i16, apart: i32, times: *const f32, n: i32);
    fn sonora_between(few: *const f32, every: i32, n: i32, out: *mut f32);
    fn sonora_steps(from: f32, on: f32, n: i32, out: *mut f32);
    fn sonora_fall(first: f32, each: f32, n: i32, row: *mut f32);
    fn sonora_by(much: *const f32, n: i32, row: *mut f32);
    fn sonora_sum(col: *mut f32, ground: *const f32, times: *const f32, colors: *const f32, a: *const f32, b: *const f32, c: *const f32, d: *const f32, n: i32);
    fn sonora_hash2(x: f32, y: f32, n: i32, out: *mut f32);
    fn sonora_bright(col: *const f32, bound: f32, much: *const f32, n: i32, out: *mut f32);
    fn sonora_read(upper: *const f32, lower: *const f32, down: *const f32, across: *const f32, n: i32, out: *mut f32);
    fn sonora_far(x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_round(x: f32, y: f32, dx: f32, dy: f32, n: i32, out: *mut f32);
    fn sonora_sin(n: i32, v: *mut f32);
    fn sonora_cos(n: i32, v: *mut f32);
    fn sonora_exp(n: i32, v: *mut f32);
    fn sonora_sqrt(n: i32, v: *mut f32);
    fn sonora_smooth(low: f32, high: f32, n: i32, v: *mut f32);
    fn sonora_lay(col: *mut f32, color: *const f32, much: *const f32, n: i32);
    fn sonora_add(col: *mut f32, color: *const f32, much: *const f32, n: i32);
    fn sonora_add_two(col: *mut f32, colors: *const f32, one: *const f32, two: *const f32, n: i32);
    fn sonora_shade(col: *mut f32, few: *const f32, every: i32, n: i32);
    fn sonora_shine(col: *mut f32, few: *const f32, every: i32, n: i32);
    fn sonora_times(col: *mut f32, much: *const f32, n: i32);
    fn sonora_noise_whole(four: *const u32, x: u32, y: u32, dx: u32, dy: u32, n: i32, out: *mut i16);
    fn sonora_sizes_whole(four: *const u32, sizes: *const Size, many: i32, aside: *const i16, n: i32, out: *mut i16);
}

/// The noise at places along a line, from one on and so far apart.
pub struct Fields {
    told: Told,
}

macro_rules! fields {
    ($($(#[$says:meta])* $name:ident $c:ident;)+) => {
        impl Fields {
            /// (Made once a row; not once a frame, as it goes by what the
            /// stage points at.)
            pub fn new(stage: &Stage) -> Fields {
                Fields { told: Told::of(stage) }
            }
            $($(#[$says])*
            pub fn $name(&self, from: V2, apart: V2, out: &mut [f32]) {
                // SAFETY: it reads the tables `Told` points at, which are
                // never freed, and writes as many numbers as there is room for.
                unsafe { $c(&self.told, from.x, from.y, apart.x, apart.y, out.len() as i32, out.as_mut_ptr()) }
            })+
        }
    };
}
fields! {
    /// `noise` (glsl.rs).
    noise sonora_noise;
    /// `fbm`, of five sizes.
    fbm sonora_fbm;
    /// `fbm3`, of three.
    fbm3 sonora_fbm3;
}

macro_rules! fields_by {
    ($($(#[$says:meta])* $name:ident $c:ident;)+) => {
        impl Fields {
            $($(#[$says])*
            pub fn $name(&self, x: &[f32], y: &[f32], size: V2, on: V2, out: &mut [f32]) {
                assert!(x.len() == out.len() && y.len() == out.len());
                // SAFETY: as above, and it reads as many places as it writes
                // numbers.
                unsafe { $c(&self.told, x.as_ptr(), y.as_ptr(), (&raw const size).cast(), (&raw const on).cast(), out.len() as i32, out.as_mut_ptr()) }
            })+
        }
    };
}
fields_by! {
    /// `noise` at places of their own, each `size` times as far out and then
    /// so far on.
    noise_by sonora_noise_by;
    fbm_by sonora_fbm_by;
    fbm3_by sonora_fbm3_by;
}

/// Noise of so many `sizes` laid over each other (one is `noise`, three
/// `fbm3`, and five `fbm`) along a line, from one place on and so far apart:
/// a few times as quick as those of `Fields`, more so where the places lie
/// close together, and to within a hundredth.
pub fn soft(sizes: usize, from: V2, apart: V2, out: &mut [f32]) {
    // SAFETY: it goes round in the table it reads, and writes as many numbers
    // as there is room for.
    unsafe { sonora_soft(corners().as_ptr(), sizes as i32, from.x, from.y, apart.x, apart.y, out.len() as i32, out.as_mut_ptr()) }
}

/// How many of what `noise_whole` gives make one.
pub const NOISE: f32 = crate::eights::ALL_NOISE;

/// A place on that grid, and how far on another is: once round it is as far
/// as 32 bits go.
fn whole_place(v: f32) -> u32 {
    (modf(v, 256.0) * 16_777_216.0) as u32
}
fn whole_on(v: f32) -> u32 {
    (v * 16_777_216.0) as i32 as u32
}

/// `noise` along a line as well, but in whole numbers of sixteen bits, which
/// the vector unit does eight of at a time: it takes a quarter as long.
pub fn noise_whole(from: V2, apart: V2, out: &mut [i16]) {
    // SAFETY: it writes as many numbers as there is room for, and reads the
    // table by two numbers of eight bits, which is as many as it has.
    unsafe { sonora_noise_whole(corners().as_ptr(), whole_place(from.x), whole_place(from.y), whole_on(apart.x), whole_on(apart.y), out.len() as i32, out.as_mut_ptr()) }
}

/// The same at places that are not along a line, 1 << 24 to the way from one
/// corner of its grid to the next: whole eights of them.
pub fn noise_each<const N: usize>(at: [&[u32; N]; 2], out: &mut [i16; N]) {
    const { assert!(N % 8 == 0) };
    // SAFETY: there are as many places as there is room for, and whole eights.
    unsafe { sonora_noise_each(corners().as_ptr(), at[0].as_ptr(), at[1].as_ptr(), N as i32, out.as_mut_ptr()) }
}

/// One of the sizes that `fbm` lays over each other.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Size {
    x: u32,
    y: u32,
    dx: u32,
    dy: u32,
    aside: [i16; 2],
    much: i16,
    none: i16,
}

/// `fbm` in whole numbers, or `fbm3` if `SIZES` is 3. Each place may be moved
/// across first, by so much of what there is for it in a row like this one.
pub fn fbm_whole<const SIZES: usize>(from: V2, apart: V2, aside: Option<(&[i16], f32)>, out: &mut [i16]) {
    let turned = |p: V2| v2(1.6 * p.x - 1.2 * p.y, 1.2 * p.x + 1.6 * p.y);
    let (mut from, mut apart, mut moved) = (from, apart, v2(aside.map_or(0.0, |(_, by)| by), 0.0));
    let (mut much, all) = (0.5, 1.0 - 0.5f32.powi(SIZES as i32));
    let sizes: [Size; SIZES] = std::array::from_fn(|_| {
        let part = |v: f32| (v * (16_777_216.0 / NOISE)) as i16;
        let size = Size { x: whole_place(from.x), y: whole_place(from.y), dx: whole_on(apart.x), dy: whole_on(apart.y), aside: [part(moved.x), part(moved.y)], much: (much / all * 32768.0) as i16, none: 0 };
        (from, apart, moved, much) = (turned(from) + 11.3, turned(apart), turned(moved), much * 0.5);
        size
    });
    let aside = aside.map_or(std::ptr::null(), |(aside, _)| {
        assert!(aside.len() >= out.len());
        aside.as_ptr()
    });
    // SAFETY: as above, and it reads as many numbers of `aside` as it writes,
    // if there are any.
    unsafe { sonora_sizes_whole(corners().as_ptr(), sizes.as_ptr(), SIZES as i32, aside, out.len() as i32, out.as_mut_ptr()) }
}

/// Four colors in whole numbers, 16384 to one: the red of each of them, the
/// green, and the blue.
pub struct Inks([[i16; 4]; 3]);

impl Inks {
    pub fn new(colors: [V3; 4]) -> Inks {
        let whole = |of: fn(V3) -> f32| colors.map(|color| (of(color) * 16384.0 + 0.5) as i16);
        Inks([whole(|c| c.x), whole(|c| c.y), whole(|c| c.z)])
    }

    /// Add to a row as much of them as there is of each at every point, 16384
    /// to one, and all of it so many times.
    pub fn add<const N: usize>(&self, col: &mut [V3], much: &[[i16; N]; 4], times: &[f32]) {
        const { assert!(N % 4 == 0) };
        assert!(col.len() <= N && col.len() == times.len());
        // SAFETY: it reads whole fours of each of the rows, no more than are
        // needed for all of `col`, and a color is three numbers.
        unsafe { sonora_inks(col.as_mut_ptr().cast(), self.0.as_ptr(), much.as_ptr().cast(), N as i32, times.as_ptr(), col.len() as i32) }
    }
}

/// What lies evenly between numbers given for one place in `every` (which is
/// one, two, or a number of fours). There have to be two more of them than
/// there are such places in the row.
pub fn between(few: &[f32], every: usize, out: &mut [f32]) {
    assert!(every == 1 || every == 2 || every % 4 == 0 && every > 0);
    assert!(few.len() >= out.len().div_ceil(every) + 2);
    // SAFETY: it reads no more of them than that, and writes as many numbers
    // as there is room for.
    unsafe { sonora_between(few.as_ptr(), every as i32, out.len() as i32, out.as_mut_ptr()) }
}

/// Numbers in even steps, from one on.
pub fn steps(from: f32, on: f32, out: &mut [f32]) {
    // SAFETY: it writes as many numbers as there is room for.
    unsafe { sonora_steps(from, on, out.len() as i32, out.as_mut_ptr()) }
}

/// Add to a row a number that is at each point so many times what it was at
/// the point before.
pub fn fall(first: f32, each: f32, row: &mut [f32]) {
    // SAFETY: it reads and writes as many numbers as there are.
    unsafe { sonora_fall(first, each, row.len() as i32, row.as_mut_ptr()) }
}

/// Multiply one row by another.
pub fn by(row: &mut [f32], much: &[f32]) {
    assert_eq!(row.len(), much.len());
    // SAFETY: the two are as long.
    unsafe { sonora_by(much.as_ptr(), row.len() as i32, row.as_mut_ptr()) }
}

/// Fill a row with the sum of a color and of four others, as much of each as
/// there is at every point, all of it so many times, over a ground.
pub fn sum(col: &mut [V3], ground: V3, times: &[f32], first: V3, others: [(V3, &[f32]); 4]) {
    assert!(times.len() == col.len() && others.iter().all(|(_, much)| much.len() == col.len()));
    let colors = [first, others[0].0, others[1].0, others[2].0, others[3].0];
    let [a, b, c, d] = others.map(|(_, much)| much.as_ptr());
    // SAFETY: all are as long, and a color is three numbers.
    unsafe { sonora_sum(col.as_mut_ptr().cast(), (&raw const ground).cast(), times.as_ptr(), colors.as_ptr().cast(), a, b, c, d, col.len() as i32) }
}

/// `hash2` (glsl.rs) for places one apart along a row.
pub fn hash2_along(from: V2, out: &mut [f32]) {
    if from == from.floor() {
        return out.iter_mut().enumerate().for_each(|(i, v)| *v = hash2(from + v2(i as f32, 0.0)));
    }
    // SAFETY: it writes as many numbers as there is room for.
    unsafe { sonora_hash2(from.x, from.y, out.len() as i32, out.as_mut_ptr()) }
}

/// What a sheet of colors has along a line between two of its rows, evenly
/// between its own: how far `down` from the upper to the lower the first place
/// is, and how much farther each next one; and how far `across`, and how far
/// on from there (which is no less than nothing).
pub fn read(upper: &[V3], lower: &[V3], down: V2, across: V2, out: &mut [V3]) {
    assert!(across.x >= 0.0 && across.y >= 0.0 && across.x + across.y * out.len() as f32 + 3.0 < upper.len().min(lower.len()) as f32);
    // SAFETY: a `V3` is three numbers one after another. It reads the two at
    // each place and one number after them, and writes what there is room for.
    unsafe { sonora_read(upper.as_ptr().cast(), lower.as_ptr().cast(), (&raw const down).cast(), (&raw const across).cast(), out.len() as i32, out.as_mut_ptr().cast()) }
}

/// What of each point's light is over a bound, so many times: given for every
/// fourth point, and evenly between them.
pub fn bright(col: &[V3], bound: f32, much: &[f32], out: &mut [V3]) {
    assert!(col.len() == out.len() && much.len() > out.len().div_ceil(4));
    // SAFETY: as below, and it reads one of `much` more than there are fours.
    unsafe { sonora_bright(col.as_ptr().cast(), bound, much.as_ptr(), out.len() as i32, out.as_mut_ptr().cast()) }
}

/// How far each place along a line is from nothing.
pub fn far(from: V2, apart: V2, out: &mut [f32]) {
    // SAFETY: it writes as many numbers as there is room for.
    unsafe { sonora_far(from.x, from.y, apart.x, apart.y, out.len() as i32, out.as_mut_ptr()) }
}

/// Which way each is from there: `atan2(y, x)`.
pub fn round(from: V2, apart: V2, out: &mut [f32]) {
    // SAFETY: as above.
    unsafe { sonora_round(from.x, from.y, apart.x, apart.y, out.len() as i32, out.as_mut_ptr()) }
}

macro_rules! each {
    ($($(#[$says:meta])* $name:ident $c:ident;)+) => {
        $($(#[$says])*
        pub fn $name(v: &mut [f32]) {
            // SAFETY: it reads and writes each of the numbers there are.
            unsafe { $c(v.len() as i32, v.as_mut_ptr()) }
        })+
    };
}
each! {
    /// The sine of each, in its place.
    sin sonora_sin;
    cos sonora_cos;
    exp sonora_exp;
    sqrt sonora_sqrt;
}

/// `smoothstep` of each, in its place.
pub fn smooth(low: f32, high: f32, v: &mut [f32]) {
    // SAFETY: as above.
    unsafe { sonora_smooth(low, high, v.len() as i32, v.as_mut_ptr()) }
}

/// Ask for the memory a thing is in, which is about to be read, so that it is
/// there by then. Nothing waits for it. Worth it for a table too large for the
/// processor to keep near, read here and there in it: a few pixels ahead.
#[inline(always)]
pub fn soon<T>(thing: &T) {
    // SAFETY: it only says that this will be read, and changes nothing.
    #[cfg(target_arch = "arm")]
    unsafe {
        std::arch::asm!("pld [{}]", in(reg) std::ptr::from_ref(thing), options(nostack, preserves_flags, readonly));
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = thing;
}

/// Lay a color over a row, `much` of it at each point.
pub fn lay(col: &mut [V3], color: V3, much: &[f32]) {
    assert_eq!(col.len(), much.len());
    // SAFETY: a `V3` is three numbers one after another, and it goes by how
    // many there are of both.
    unsafe { sonora_lay(col.as_mut_ptr().cast(), (&raw const color).cast(), much.as_ptr(), col.len() as i32) }
}

/// Add a light to a row, `much` of it at each point.
pub fn add(col: &mut [V3], color: V3, much: &[f32]) {
    assert_eq!(col.len(), much.len());
    // SAFETY: as above.
    unsafe { sonora_add(col.as_mut_ptr().cast(), (&raw const color).cast(), much.as_ptr(), col.len() as i32) }
}

/// The same with two colors, and how much there is of each.
pub fn add_two(col: &mut [V3], colors: [V3; 2], much: [&[f32]; 2]) {
    assert!(much.iter().all(|much| much.len() == col.len()));
    // SAFETY: as above.
    unsafe { sonora_add_two(col.as_mut_ptr().cast(), colors.as_ptr().cast(), much[0].as_ptr(), much[1].as_ptr(), col.len() as i32) }
}

/// Fill a row with what lies evenly between colors given for every fourth or
/// every eighth point. There has to be one of them past the end.
pub fn shade(col: &mut [V3], few: &[V3], every: usize) {
    assert!((every == 4 || every == 8) && few.len() > col.len().div_ceil(every));
    // SAFETY: it reads no further than the last color, and writes three
    // numbers for each point there is.
    unsafe { sonora_shade(col.as_mut_ptr().cast(), few.as_ptr().cast(), every as i32, col.len() as i32) }
}

/// The same, added to what is there.
pub fn shine(col: &mut [V3], few: &[V3], every: usize) {
    assert!((every == 4 || every == 8) && few.len() > col.len().div_ceil(every));
    // SAFETY: as above.
    unsafe { sonora_shine(col.as_mut_ptr().cast(), few.as_ptr().cast(), every as i32, col.len() as i32) }
}

/// Make each point of a row so many times as light.
pub fn times(col: &mut [V3], much: &[f32]) {
    assert_eq!(col.len(), much.len());
    // SAFETY: as above.
    unsafe { sonora_times(col.as_mut_ptr().cast(), much.as_ptr(), col.len() as i32) }
}

/// Points in a row as the screen shows them, by the light at each: for a
/// picture without rings that keeps what it has finished.
pub fn finish(stage: &Stage, col: &[V3], spark: &[V3], rgba: &mut [u8]) {
    Finish::new(stage).put(rgba, col, spark, V2::ZERO, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glsl::{Tex, noise, smoothstep, v2, v3};

    /// They give what the functions for one number do, at the end of a row
    /// that is no whole number of fours too.
    #[test]
    fn a_row_at_once_is_the_same_as_a_point_at_a_time() {
        let (from, apart) = (v2(-3.2, 7.7), v2(0.37, 0.11));
        for n in [1, 3, 4, 30, 31, 480] {
            let place = |i: usize| from + apart * i as f32;
            let near = |v: &[f32], of: &dyn Fn(usize) -> f32, by: f32| v.iter().enumerate().for_each(|(i, v)| assert!((v - of(i)).abs() < by, "{i} of {n}: {v} is not {}", of(i)));
            let mut v = vec![0.0; n];
            far(from, apart, &mut v);
            near(&v, &|i| place(i).length(), 1e-2);
            round(from, apart, &mut v);
            near(&v, &|i| place(i).y.atan2(place(i).x), 1e-3);
            let line = || (0..n).map(|i| i as f32 * 0.21 - 9.0).collect::<Vec<f32>>();
            for (of, one) in [(sin as fn(&mut [f32]), f32::sin as fn(f32) -> f32), (cos, f32::cos)] {
                let mut v = line();
                of(&mut v);
                near(&v, &|i| one(line()[i]), 1e-3);
            }
            let mut v: Vec<f32> = line().iter().map(|x| -x.abs()).collect();
            exp(&mut v);
            near(&v, &|i| (-line()[i].abs()).exp(), 1e-3);
            let mut v = line();
            smooth(3.0, -5.0, &mut v);
            near(&v, &|i| smoothstep(3.0, -5.0, line()[i]), 1e-3);
            let much: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
            let (was, color) = (v3(0.1, 0.5, 0.9), v3(1.0, 0.2, 0.4));
            let mut col = vec![was; n];
            lay(&mut col, color, &much);
            add(&mut col, color, &much);
            times(&mut col, &much);
            col.iter().zip(&much).for_each(|(c, k)| assert!((*c - (was.mix(color, *k) + color * *k) * *k).length() < 1e-5));
        }
    }

    /// The noise in whole numbers is the noise, wherever the line goes.
    #[test]
    fn noise_in_whole_numbers_is_the_same() {
        use crate::glsl::{fbm, fbm3, noise};
        for (from, apart) in [(v2(-3.2, 7.7), v2(0.37, 0.11)), (v2(60.3, -20.2), v2(-0.25, 0.0)), (v2(2.0, 148.7), v2(-0.1, -0.4))] {
            for n in [1, 7, 8, 30, 480] {
                let mut v = vec![0; n];
                noise_whole(from, apart, &mut v);
                for (i, v) in v.iter().enumerate() {
                    let is = noise(from + apart * i as f32);
                    assert!((f32::from(*v) / NOISE - is).abs() < 0.03, "{i} of {n} from {from:?}: {} is not {is}", f32::from(*v) / NOISE);
                }
                let mut aside = vec![0; n];
                fbm_whole::<3>(from * 0.1, apart * 0.1, None, &mut aside);
                fbm_whole::<5>(from * 0.1, apart * 0.1, Some((&aside, 0.35)), &mut v);
                for (i, (v, aside)) in v.iter().zip(&aside).enumerate() {
                    let at = (from + apart * i as f32) * 0.1;
                    let first = fbm3(at);
                    let is = [first, fbm(at + v2(0.35 * first, 0.0))];
                    let near = [*aside, *v].map(|v| f32::from(v) / NOISE);
                    assert!((near[0] - is[0]).abs() < 0.02 && (near[1] - is[1]).abs() < 0.02, "{i} of {n} from {from:?}: {near:?} is not {is:?}");
                }
            }
        }
    }

    /// And what goes from a few numbers to a row, or takes several rows.
    #[test]
    fn rows_from_a_few_numbers_and_from_several_rows_are_the_same() {
        let some = |i: usize| v3((i as f32 * 0.7).sin(), (i as f32 * 0.31).cos(), i as f32 * 0.01);
        let near = |a: &[V3], of: &dyn Fn(usize) -> V3| a.iter().enumerate().for_each(|(i, v)| assert!((*v - of(i)).length() < 3e-3, "{i} of {}", a.len()));
        for n in [1, 3, 4, 30, 31, 480] {
            let was: Vec<V3> = (0..n).map(some).collect();
            let numbers = |k: f32| (0..n).map(|i| 0.5 + 0.5 * (i as f32 * k).sin()).collect::<Vec<f32>>();
            let (a, b, c, d) = (numbers(0.3), numbers(0.11), numbers(0.7), numbers(1.9));
            for every in [4, 8] {
                let few: Vec<V3> = (0..=n.div_ceil(every)).map(some).collect();
                let of = |i: usize| few[i / every].mix(few[i / every + 1], (i % every) as f32 / every as f32);
                let mut col = was.clone();
                shade(&mut col, &few, every);
                near(&col, &of);
                shine(&mut col, &few, every);
                near(&col, &|i| of(i) * 2.0);
            }
            let much: Vec<f32> = (0..=n.div_ceil(4)).map(|i| 1.0 + i as f32 * 0.1).collect();
            let mut col = vec![V3::ZERO; n];
            bright(&was, 0.2, &much, &mut col);
            near(&col, &|i| (was[i] - 0.2).maxs(0.0) * (1.0 + i as f32 * 0.025));
            let colors = [some(5), some(9), some(12), some(20)];
            sum(&mut col, some(3), &d, some(4), [(colors[0], &a), (colors[1], &b), (colors[2], &c), (colors[3], &d)]);
            near(&col, &|i| some(3) + (some(4) + colors[0] * a[i] + colors[1] * b[i] + colors[2] * c[i] + colors[3] * d[i]) * d[i]);
            let mut col = was.clone();
            add_two(&mut col, [colors[0], colors[1]], [&a, &b]);
            near(&col, &|i| was[i] + colors[0] * a[i] + colors[1] * b[i]);
            // A line down through a sheet, from its first row to its second.
            let (upper, lower): (Vec<V3>, Vec<V3>) = (0..n + 8).map(|i| (some(i), some(i + 40))).unzip();
            read(&upper, &lower, v2(0.1, 0.5 / n as f32), v2(0.4, 0.9), &mut col);
            near(&col, &|i| {
                let (x, down) = (0.4 + 0.9 * i as f32, 0.1 + 0.5 * i as f32 / n as f32);
                let at = |i: usize| upper[i].mix(lower[i], down);
                at(x as usize).mix(at(x as usize + 1), x.fract())
            });
            let mut row = a.clone();
            by(&mut row, &b);
            fall(0.5, 0.97, &mut row);
            row.iter().enumerate().for_each(|(i, v)| assert!((v - (a[i] * b[i] + 0.5 * 0.97f32.powi(i as i32))).abs() < 1e-4, "{i} of {n}"));
            for from in [v2(-3.0, 7.0), v2(-3.3, 7.7)] {
                hash2_along(from, &mut row);
                row.iter().enumerate().for_each(|(i, v)| assert!((v - hash2(from + v2(i as f32, 0.0))).abs() < 1e-3, "{i} of {n}"));
            }
        }
    }

    /// So does noise, at places of their own and where they lie close
    /// together.
    #[test]
    fn noise_along_a_row_is_the_same() {
        let none = Tex::default();
        let nothing = [0.0; 4];
        let stage = Stage {
            screen: (480, 360),
            time: 0.0,
            hours: v2(0.0, 0.0),
            sun: V3::ZERO,
            page: nothing,
            mv: nothing,
            place: 0.0,
            art: nothing,
            ring: nothing,
            spin: 0.0,
            seed: 0.0,
            tune: nothing,
            look: nothing,
            rim: nothing,
            ground: V3::ZERO,
            c: [V3::ZERO; 6],
            cover: &none,
            cover_look: nothing,
            sleeve: &none,
            sleeve_was: &none,
            photo: &none,
            gray: None,
            photo_lod: 0.0,
            photo_on: 0.0,
            prep: None,
            pan: v2(0.0, 0.0),
            wheel: crate::WHEEL,
        };
        let fields = Fields::new(&stage);
        for apart in [v2(0.001, 0.0), v2(0.013, -0.002), v2(0.05, 0.04), v2(-0.7, 0.3)] {
            for n in [1, 5, 256, 257, 480] {
                let from = v2(-3.2, 7.7);
                let (mut exact, mut v) = (vec![0.0; n], vec![0.0; n]);
                for (sizes, field) in [(1, Fields::noise as fn(&Fields, V2, V2, &mut [f32])), (3, Fields::fbm3), (5, Fields::fbm)] {
                    field(&fields, from, apart, &mut exact);
                    soft(sizes, from, apart, &mut v);
                    exact.iter().zip(&v).for_each(|(a, b)| assert!((a - b).abs() < 0.016, "{sizes} {a} {b}"));
                }
                let (mut x, mut y) = (vec![0.0; n], vec![0.0; n]);
                steps(from.x, apart.x, &mut x);
                steps(from.y, apart.y, &mut y);
                fields.fbm_by(&x, &y, v2(1.0, 1.0), v2(0.0, 0.0), &mut v);
                exact.iter().zip(&v).for_each(|(a, b)| assert!((a - b).abs() < 1e-3, "{a} {b}"));
            }
        }
    }

    /// And so do those that go in whole numbers.
    #[test]
    fn whole_numbers_come_to_the_same() {
        for apart in [v2(0.001, 0.0), v2(0.05, -0.04), v2(-0.7, 0.3)] {
            let from = v2(-3.2, 7.7);
            let near = |v: &[i16]| v.iter().enumerate().for_each(|(i, v)| assert!((f32::from(*v) / NOISE - noise(from + apart * i as f32)).abs() < 0.012, "{i} of {apart:?}"));
            for n in [1, 8, 31, 480] {
                let mut v = vec![0; n];
                noise_whole(from, apart, &mut v);
                near(&v);
            }
            let place = |of: fn(V2) -> f32| std::array::from_fn(|i| whole_place(of(from + apart * i as f32)));
            let mut v = [0; 16];
            noise_each::<16>([&place(|p| p.x), &place(|p| p.y)], &mut v);
            near(&v);
        }
        let colors = [v3(0.1, 0.5, 0.9), v3(1.0, 0.2, 0.4), v3(0.3, 0.0, 0.0), v3(0.7, 0.6, 1.5)];
        let much: [[i16; 16]; 4] = std::array::from_fn(|n| std::array::from_fn(|i| (900 * i + 700 * n) as i16));
        for n in [1, 4, 7, 16] {
            let (mut col, times) = (vec![colors[0]; n], vec![0.5; n]);
            Inks::new(colors).add(&mut col, &much, &times);
            for (i, col) in col.iter().enumerate() {
                let sum = colors.iter().zip(&much).fold(V3::ZERO, |sum, (color, much)| sum + *color * (f32::from(much[i]) / 16384.0));
                assert!((*col - colors[0] - sum * 0.5).length() < 1e-3, "{i} of {n}");
            }
        }
    }
}
