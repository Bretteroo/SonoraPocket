// SPDX-License-Identifier: AGPL-3.0-only

//! What Sonora's pictures are written with on a graphics card, here on the
//! processor: vectors of two to four parts and the shading language's own
//! functions, with its meanings (`fract`, `mod`, `smoothstep`, `step`,
//! matrices by columns), so a picture reads line for line as it does there.
//!
//! Each point of a frame needs these hundreds of times over, so they are
//! written for a small processor: no calls out to a library, few branches,
//! and no more exact than the eye can tell.

use std::sync::Arc;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

pub const TAU: f32 = 6.283_185_3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

pub const fn v4(x: f32, y: f32, z: f32, w: f32) -> V4 {
    V4 { x, y, z, w }
}

pub const fn s2(v: f32) -> V2 {
    V2 { x: v, y: v }
}

pub const fn s3(v: f32) -> V3 {
    V3 { x: v, y: v, z: v }
}

pub const fn s4(v: f32) -> V4 {
    V4 { x: v, y: v, z: v, w: v }
}

macro_rules! ops {
    ($t:ident, $first:ident $(, $f:ident)*) => {
        ops!(@two $t, Add, add, +, $first $(, $f)*);
        ops!(@two $t, Sub, sub, -, $first $(, $f)*);
        ops!(@two $t, Mul, mul, *, $first $(, $f)*);
        ops!(@two $t, Div, div, /, $first $(, $f)*);
        ops!(@set $t, AddAssign, add_assign, +, $first $(, $f)*);
        ops!(@set $t, SubAssign, sub_assign, -, $first $(, $f)*);
        ops!(@set $t, MulAssign, mul_assign, *, $first $(, $f)*);
        ops!(@set $t, DivAssign, div_assign, /, $first $(, $f)*);
        impl Neg for $t {
            type Output = $t;
            #[inline(always)]
            fn neg(self) -> $t { $t { $first: -self.$first $(, $f: -self.$f)* } }
        }
        impl $t {
            pub const ZERO: $t = $t { $first: 0.0 $(, $f: 0.0)* };
            /// Each part through `f`.
            #[inline(always)]
            pub fn map(self, f: impl Fn(f32) -> f32) -> $t { $t { $first: f(self.$first) $(, $f: f(self.$f))* } }
            #[inline(always)]
            pub fn zip(self, o: $t, f: impl Fn(f32, f32) -> f32) -> $t { $t { $first: f(self.$first, o.$first) $(, $f: f(self.$f, o.$f))* } }
            #[inline(always)]
            pub fn dot(self, o: $t) -> f32 { self.$first * o.$first $(+ self.$f * o.$f)* }
            #[inline(always)]
            pub fn length(self) -> f32 { self.dot(self).sqrt() }
            #[inline(always)]
            pub fn normalize(self) -> $t { self * (1.0 / self.length()) }
            #[inline(always)]
            pub fn floor(self) -> $t { self.map(floor) }
            #[inline(always)]
            pub fn fract(self) -> $t { self.map(fract) }
            #[inline(always)]
            pub fn abs(self) -> $t { self.map(f32::abs) }
            #[inline(always)]
            pub fn fsin(self) -> $t { self.map(Quick::fsin) }
            #[inline(always)]
            pub fn fcos(self) -> $t { self.map(Quick::fcos) }
            #[inline(always)]
            pub fn sqrt(self) -> $t { self.map(f32::sqrt) }
            #[inline(always)]
            pub fn fexp(self) -> $t { self.map(Quick::fexp) }
            #[inline(always)]
            pub fn max(self, o: $t) -> $t { self.zip(o, max) }
            #[inline(always)]
            pub fn min(self, o: $t) -> $t { self.zip(o, min) }
            #[inline(always)]
            pub fn maxs(self, o: f32) -> $t { self.map(|v| max(v, o)) }
            #[inline(always)]
            pub fn mins(self, o: f32) -> $t { self.map(|v| min(v, o)) }
            #[inline(always)]
            pub fn clamp(self, lo: f32, hi: f32) -> $t { self.map(|v| clamp(v, lo, hi)) }
            #[inline(always)]
            pub fn fpowf(self, e: f32) -> $t { self.map(|v| v.fpowf(e)) }
            #[inline(always)]
            pub fn fpow(self, e: $t) -> $t { self.zip(e, |v, e| v.fpowf(e)) }
            #[inline(always)]
            pub fn modf(self, m: f32) -> $t { self.map(|v| modf(v, m)) }
            #[inline(always)]
            pub fn step(self, edge: $t) -> $t { edge.zip(self, step) }
            /// GLSL's `mix(self, o, t)`.
            #[inline(always)]
            pub fn mix(self, o: $t, t: f32) -> $t { self + (o - self) * t }
            #[inline(always)]
            pub fn mixv(self, o: $t, t: $t) -> $t { self + (o - self) * t }
        }
    };
    // An operator between two, and between one and a number either way round.
    (@two $t:ident, $trait:ident, $name:ident, $op:tt, $($f:ident),+) => {
        impl $trait for $t {
            type Output = $t;
            #[inline(always)]
            fn $name(self, o: $t) -> $t { $t { $($f: self.$f $op o.$f),+ } }
        }
        impl $trait<f32> for $t {
            type Output = $t;
            #[inline(always)]
            fn $name(self, o: f32) -> $t { $t { $($f: self.$f $op o),+ } }
        }
        impl $trait<$t> for f32 {
            type Output = $t;
            #[inline(always)]
            fn $name(self, o: $t) -> $t { $t { $($f: self $op o.$f),+ } }
        }
    };
    (@set $t:ident, $trait:ident, $name:ident, $op:tt, $($f:ident),+) => {
        impl $trait for $t {
            #[inline(always)]
            fn $name(&mut self, o: $t) { $(self.$f = self.$f $op o.$f;)+ }
        }
        impl $trait<f32> for $t {
            #[inline(always)]
            fn $name(&mut self, o: f32) { $(self.$f = self.$f $op o;)+ }
        }
    };
}

ops!(V2, x, y);
ops!(V3, x, y, z);
ops!(V4, x, y, z, w);

impl V2 {
    pub fn distance(self, o: V2) -> f32 {
        (self - o).length()
    }
    pub fn yx(self) -> V2 {
        v2(self.y, self.x)
    }
}

impl V3 {
    pub fn distance(self, o: V3) -> f32 {
        (self - o).length()
    }
    pub fn xy(self) -> V2 {
        v2(self.x, self.y)
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
}

/// A two-by-two matrix written as GLSL writes it, by columns:
/// `mat2(a, b, c, d) * p` is `(a p.x + c p.y, b p.x + d p.y)`.
pub fn mat2(a: f32, b: f32, c: f32, d: f32, p: V2) -> V2 {
    v2(a * p.x + c * p.y, b * p.x + d * p.y)
}

/// Toward minus infinity, for numbers well inside an i32.
#[inline(always)]
pub fn floor(x: f32) -> f32 {
    let t = x as i32 as f32;
    if t > x { t - 1.0 } else { t }
}

#[inline(always)]
pub fn fract(x: f32) -> f32 {
    x - floor(x)
}

/// GLSL's `mod`: the sign of the divisor.
#[inline(always)]
pub fn modf(x: f32, m: f32) -> f32 {
    x - m * floor(x / m)
}

#[inline(always)]
pub fn min(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

#[inline(always)]
pub fn max(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[inline(always)]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline(always)]
pub fn step(edge: f32, x: f32) -> f32 {
    if x < edge { 0.0 } else { 1.0 }
}

/// As GLSL's, including with the edges the wrong way round.
#[inline(always)]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
pub fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    min(max(x, lo), hi)
}

/// GLSL's `atan(y, x)`, to about two millionths.
#[inline(always)]
pub fn atan2(y: f32, x: f32) -> f32 {
    y.fatan2(x)
}

/// Added to a number and taken away again, this leaves the nearest whole one
/// (for numbers below about four million), and the last bits of the sum are
/// that whole number's own.
const WHOLE: f32 = 12_582_912.0;

/// Pi in two parts, the first short enough that a whole number of them is
/// exact.
const PI_FIRST: f32 = 3.140_625;
const PI_REST: f32 = 0.000_967_653_6;

/// The sine of an angle within a quarter turn either way, to about a
/// millionth.
#[inline(always)]
fn sine_near(r: f32) -> f32 {
    let r2 = r * r;
    r * (0.999_996_9 + r2 * (-0.166_648_97 + r2 * (0.008_306_816 - r2 * 0.000_183_741_8)))
}

/// Two to the power of `x`, to about three millionths of itself.
#[inline(always)]
fn exp2_near(x: f32) -> f32 {
    let x = clamp(x, -126.0, 127.0);
    let sum = x + WHOLE;
    let n = sum.to_bits().wrapping_sub(WHOLE.to_bits());
    let f = x - (sum - WHOLE);
    let part = 0.999_999_26 + f * (0.693_121_8 + f * (0.240_247_45 + f * (0.055_917_86 + f * 0.009_570_102)));
    f32::from_bits(part.to_bits().wrapping_add(n << 23))
}

/// The logarithm to base two of a number above zero.
#[inline(always)]
fn log2_near(x: f32) -> f32 {
    let bits = x.to_bits();
    // The part is taken about 1, from 0.71 to 1.41, where the series is short.
    let e = bits.wrapping_sub(0x3f35_04f3) as i32 >> 23;
    let m = f32::from_bits(bits.wrapping_sub((e as u32) << 23));
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    e as f32 + t * (2.885_391_2 + t2 * (0.961_477_4 + t2 * 0.598_809_85))
}

/// The shading language's own functions as a graphics card works them
/// out: as near as the eye can tell, and several times quicker than the
/// exact ones on the player's cores. The pictures call these, never
/// `f32::sin` and the like.
pub trait Quick: Copy {
    fn fsin(self) -> Self;
    fn fcos(self) -> Self;
    fn fexp(self) -> Self;
    fn fexp2(self) -> Self;
    fn flog2(self) -> Self;
    fn fpowf(self, e: f32) -> Self;
    fn fsin_cos(self) -> (Self, Self);
    fn fatan2(self, x: f32) -> Self;
}

impl Quick for f32 {
    #[inline(always)]
    fn fsin(self) -> f32 {
        // Too many turns to take off in two parts.
        if self.abs() > 2.0e5 {
            return self.sin();
        }
        let sum = self * std::f32::consts::FRAC_1_PI + WHOLE;
        let n = sum - WHOLE;
        let v = sine_near((self - n * PI_FIRST) - n * PI_REST);
        // Every other half turn is upside down.
        f32::from_bits(v.to_bits() ^ sum.to_bits() << 31)
    }
    #[inline(always)]
    fn fcos(self) -> f32 {
        if self.abs() > 1.0e5 {
            return self.cos();
        }
        let sum = self * std::f32::consts::FRAC_1_PI - 0.5 + WHOLE;
        let n = sum - WHOLE + 0.5;
        let v = sine_near((self - n * PI_FIRST) - n * PI_REST);
        f32::from_bits(v.to_bits() ^ (!sum.to_bits()) << 31)
    }
    #[inline(always)]
    fn fexp(self) -> f32 {
        exp2_near(self * std::f32::consts::LOG2_E)
    }
    #[inline(always)]
    fn fexp2(self) -> f32 {
        exp2_near(self)
    }
    #[inline(always)]
    fn flog2(self) -> f32 {
        if self <= 0.0 { self.log2() } else { log2_near(self) }
    }
    #[inline(always)]
    fn fpowf(self, e: f32) -> f32 {
        if self <= 0.0 || e == 0.0 {
            return self.powf(e);
        }
        exp2_near(e * log2_near(self))
    }
    #[inline(always)]
    fn fsin_cos(self) -> (f32, f32) {
        (self.fsin(), self.fcos())
    }
    #[inline(always)]
    fn fatan2(self, x: f32) -> f32 {
        let y = self;
        let (ax, ay) = (x.abs(), y.abs());
        let steep = ay > ax;
        let (small, large) = if steep { (ax, ay) } else { (ay, ax) };
        // Nowhere from the middle there is no angle.
        let a = small / max(large, f32::MIN_POSITIVE);
        let a2 = a * a;
        let r = a * (0.999_981_5 + a2 * (-0.332_690_54 + a2 * (0.193_874_5 + a2 * (-0.117_130_79 + a2 * (0.053_312_875 - a2 * 0.011_951_195)))));
        let r = if steep { std::f32::consts::FRAC_PI_2 - r } else { r };
        let r = if x < 0.0 { std::f32::consts::PI - r } else { r };
        if y < 0.0 { -r } else { r }
    }
}

/// Sonora takes what it makes a number from round and round, and so its
/// numbers come again after this many whole ones: one after another, and
/// each way across a grid.
const ROUND1: usize = 719;
const ROUND2: usize = 149;

/// A number between 0 and 1 for a number: always the same one for the same,
/// and nothing like its neighbor's. It is as Sonora reckons it, with a true
/// sine (each graphics card has a rougher one of its own, and so its own
/// numbers). That is slow, so the numbers for whole ones, which are what is
/// mostly asked for, are kept.
#[inline(always)]
pub fn hash1(n: f32) -> f32 {
    let i = n as i32;
    if i as f32 == n && (i as u32) < ROUND1 as u32 {
        return firsts()[i as usize];
    }
    hash1_of(n)
}

#[inline(never)]
pub(crate) fn hash1_of(n: f32) -> f32 {
    let n = modf(n, ROUND1 as f32);
    if cfg!(sonora_check) { alike(v3(n, n, n)).x } else { fract((n * 91.3458 + 7.13).sin() * 47_453.547) }
}

/// The same for a place.
#[inline(always)]
pub fn hash2(p: V2) -> f32 {
    let (x, y) = (p.x as i32, p.y as i32);
    if x as f32 == p.x && y as f32 == p.y {
        return lattice()[corner(round(x), round(y))];
    }
    hash2_of(p)
}

#[inline(never)]
pub(crate) fn hash2_of(p: V2) -> f32 {
    let p = p.modf(ROUND2 as f32);
    if cfg!(sonora_check) { alike(v3(p.x, p.y, p.x)).x } else { fract(p.dot(v2(127.1, 311.7)).sin() * 43_758.547) }
}

/// Two numbers for a place, neither like the other.
#[inline(always)]
pub fn hash22(p: V2) -> V2 {
    let (x, y) = (p.x as i32, p.y as i32);
    if x as f32 == p.x && y as f32 == p.y {
        return pairs()[corner(round(x), round(y))];
    }
    hash22_of(p)
}

#[inline(never)]
pub(crate) fn hash22_of(p: V2) -> V2 {
    let p = p.modf(ROUND2 as f32);
    if cfg!(sonora_check) {
        return alike(v3(p.x, p.y, p.x));
    }
    v2(fract(p.dot(v2(127.1, 311.7)).sin() * 43_758.547), fract(p.dot(v2(269.5, 183.3)).sin() * 43_758.547))
}

/// Two numbers that come out alike on any machine, as those made with a sine
/// do not. With these in their place on both sides, a picture drawn here can
/// be held against the same one drawn by a browser, point for point
/// (scripts/check-pictures.py).
fn alike(p: V3) -> V2 {
    let q = (p * 0.1031).fract();
    let q = q + q.dot(v3(q.y, q.z, q.x) + 33.33);
    v2(fract((q.x + q.y) * q.z), fract((q.x + q.z) * q.y))
}

/// The side of the tables of numbers for a grid, more than once round, and
/// how far before nothing they begin: nearly every place a picture asks
/// after is within them as it stands.
pub(crate) const LATTICE: usize = 256;
const BEFORE: i32 = 64;

/// Where a corner of the grid is in a table of them all.
#[inline(always)]
fn corner(x: i32, y: i32) -> usize {
    const M: i32 = LATTICE as i32 - 1;
    ((y + BEFORE) & M) as usize * LATTICE + ((x + BEFORE) & M) as usize
}

/// The same place on the grid, where the tables have it and its neighbor.
#[inline(always)]
fn round(x: i32) -> i32 {
    if ((x + BEFORE) as u32) < LATTICE as u32 - 1 { x } else { x.rem_euclid(ROUND2 as i32) }
}

/// Something for each corner of the grid, worked out once.
fn grid<T: Copy>(of: impl Fn(V2) -> T) -> Box<[T; LATTICE * LATTICE]> {
    let at = |i: usize| (i as i32 - BEFORE).rem_euclid(ROUND2 as i32) as f32;
    let all: Vec<T> = (0..LATTICE * LATTICE).map(|i| of(v2(at(i % LATTICE), at(i / LATTICE)))).collect();
    all.into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!())
}

/// The value at each corner of noise's grid. Fixed in size, so a picture
/// with its own copy of `noise` reads it unchecked.
pub(crate) type Lattice = [f32; LATTICE * LATTICE];

#[inline(always)]
pub(crate) fn lattice() -> &'static Lattice {
    static TABLE: std::sync::OnceLock<Box<Lattice>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| grid(hash2_of))
}

#[inline(always)]
fn pairs() -> &'static [V2; LATTICE * LATTICE] {
    static TABLE: std::sync::OnceLock<Box<[V2; LATTICE * LATTICE]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| grid(hash22_of))
}

#[inline(always)]
fn firsts() -> &'static [f32; ROUND1] {
    static TABLE: std::sync::OnceLock<[f32; ROUND1]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| hash1_of(i as f32)))
}

/// Noise between 0 and 1: a value at each corner of a grid, eased between.
#[inline]
pub fn noise(p: V2) -> f32 {
    let (mut x, mut y) = (p.x as i32, p.y as i32);
    if x as f32 > p.x {
        x -= 1;
    }
    if y as f32 > p.y {
        y -= 1;
    }
    let (fx, fy) = (p.x - x as f32, p.y - y as f32);
    let (x, y) = (round(x), round(y));
    let ux = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let uy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let t = lattice();
    let (a, b, c, d) = (t[corner(x, y)], t[corner(x + 1, y)], t[corner(x, y + 1)], t[corner(x + 1, y + 1)]);
    let (top, bottom) = (a + (b - a) * ux, c + (d - c) * ux);
    top + (bottom - top) * uy
}

/// The same at five sizes laid over each other, each turned a little.
#[inline]
pub fn fbm(mut p: V2) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..5 {
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v * (1.0 / 0.96875)
}

#[inline]
pub fn fbm3(mut p: V2) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..3 {
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v * (1.0 / 0.875)
}

#[inline(always)]
pub fn turn(p: V2, a: f32) -> V2 {
    let (s, c) = a.fsin_cos();
    v2(c * p.x - s * p.y, s * p.x + c * p.y)
}

#[inline(always)]
pub fn luma(c: V3) -> f32 {
    c.dot(v3(0.2126, 0.7152, 0.0722))
}

/// A color as light (linear), from `0xRRGGBB`.
pub fn light_of(hex: u32) -> V3 {
    let f = |v: u32| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    v3(f(hex >> 16 & 255), f(hex >> 8 & 255), f(hex & 255))
}

/// A picture to read from, as a graphics card reads a texture: linear
/// between texels, clamped at the edges. Values are as stored (0 to 1, not
/// yet made linear). Smaller copies are kept for reading it soft. A copy
/// shares the points, so a frame drawn apart costs no copy of a photograph.
#[derive(Clone, Default)]
pub struct Tex {
    pub w: usize,
    pub h: usize,
    pub px: Arc<[V3]>,
    levels: Arc<[Tex]>,
}

impl Tex {
    pub fn new(w: usize, h: usize, px: Vec<V3>) -> Tex {
        Tex { w, h, px: px.into(), levels: Arc::new([]) }
    }

    /// From bytes, four to a point (red, green, blue, unused).
    pub fn from_rgba(w: usize, h: usize, bytes: &[u8]) -> Tex {
        Tex::new(w, h, bytes.chunks(4).map(|p| v3(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0)).collect())
    }

    /// With halved copies down to a point, for `level`.
    pub fn with_levels(mut self) -> Tex {
        let mut levels = Vec::new();
        let mut at = self.clone();
        while at.w > 1 || at.h > 1 {
            let (w, h) = ((at.w / 2).max(1), (at.h / 2).max(1));
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let get = |dx: usize, dy: usize| at.px[(y * 2 + dy).min(at.h - 1) * at.w + (x * 2 + dx).min(at.w - 1)];
                    px.push((get(0, 0) + get(1, 0) + get(0, 1) + get(1, 1)) * 0.25);
                }
            }
            at = Tex::new(w, h, px);
            levels.push(at.clone());
        }
        self.levels = levels.into();
        self
    }

    fn texel(&self, x: i64, y: i64) -> V3 {
        self.px[y.clamp(0, self.h as i64 - 1) as usize * self.w + x.clamp(0, self.w as i64 - 1) as usize]
    }

    /// `texture2D(tex, uv)`.
    pub fn sample(&self, uv: V2) -> V3 {
        if self.px.is_empty() {
            return V3::default();
        }
        let x = uv.x * self.w as f32 - 0.5;
        let y = uv.y * self.h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let top = self.texel(x0, y0).mix(self.texel(x0 + 1, y0), fx);
        let bottom = self.texel(x0, y0 + 1).mix(self.texel(x0 + 1, y0 + 1), fx);
        top.mix(bottom, fy)
    }

    /// Read at a level of softness: 0 the picture itself, each step half
    /// as sharp, between steps a mix of the two.
    pub fn level(&self, uv: V2, lod: f32) -> V3 {
        let lod = lod.clamp(0.0, self.levels.len() as f32);
        let at = |n: usize| if n == 0 { self.sample(uv) } else { self.levels[n - 1].sample(uv) };
        let n = lod.floor() as usize;
        if n >= self.levels.len() {
            return at(n);
        }
        at(n).mix(at(n + 1), lod - n as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_means_what_it_means_there() {
        assert_eq!(modf(-1.0, 3.0), 2.0);
        assert_eq!(fract(-0.25), 0.75);
        assert_eq!(smoothstep(1.0, 0.0, 0.25), 0.84375);
        assert_eq!(mat2(1.6, 1.2, -1.2, 1.6, v2(1.0, 0.0)), v2(1.6, 1.2));
        // What is kept is what would be worked out, once round and past it.
        for (x, y) in [(0.0, 0.0), (3.0, 148.0), (149.0, 7.0), (-1.0, -64.0), (-70.0, 400.0)] {
            assert_eq!(hash2(v2(x, y)), hash2_of(v2(x, y)));
            assert_eq!(hash22(v2(x, y)), hash22_of(v2(x, y)));
        }
        assert_eq!(hash1(718.0), hash1_of(718.0));
    }

    #[test]
    fn the_quick_functions_are_near_the_exact_ones() {
        for i in -200_000..200_000 {
            let x = i as f32 * 0.0137;
            assert!((x.fsin() - x.sin()).abs() < 2e-6, "sin {x}");
            assert!((x.fcos() - x.cos()).abs() < 2e-6, "cos {x}");
            let e = (x * 0.03).fexp();
            assert!((e / (x * 0.03).exp() - 1.0).abs() < 3e-6 + (x * 0.03).abs() * 1e-7, "exp {x} {}", e / (x * 0.03).exp() - 1.0);
            let b = (x.abs() + 1e-6).fpowf(2.2);
            assert!((b / (x.abs() + 1e-6).powf(2.2) - 1.0).abs() < 1e-5 + x.abs() * 1e-8, "pow {x}");
            let a = x.fatan2(1.7);
            assert!((a - x.atan2(1.7)).abs() < 2e-6, "atan2 {x}");
            assert!((x.fatan2(-0.3) - x.atan2(-0.3)).abs() < 2e-6, "atan2 {x}");
            assert!(((-0.3f32).fatan2(x) - (-0.3f32).atan2(x)).abs() < 2e-6, "atan2 {x}");
        }
        assert!((-200.0f32).fexp() < 1e-37);
        assert!(1e5f32.fsin().is_finite());
    }

    #[test]
    fn noise_stays_within_its_bounds_and_is_smooth() {
        let mut last = noise(v2(0.0, 0.3));
        for i in 1..1000 {
            let n = noise(v2(i as f32 * 0.01, 0.3));
            assert!((0.0..=1.0).contains(&n));
            assert!((n - last).abs() < 0.05);
            last = n;
            assert!((0.0..=1.0).contains(&fbm(v2(i as f32 * 0.13, 7.0))));
        }
    }

    #[test]
    fn a_texture_reads_between_its_points() {
        let t = Tex::new(2, 1, vec![s3(0.0), s3(1.0)]).with_levels();
        assert_eq!(t.sample(v2(0.25, 0.5)).x, 0.0);
        assert_eq!(t.sample(v2(0.5, 0.5)).x, 0.5);
        assert_eq!(t.level(v2(0.5, 0.5), 1.0).x, 0.5);
    }
}
