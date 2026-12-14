// SPDX-License-Identifier: AGPL-3.0-only

//! What Sonora's pictures are written with on a graphics card, here on the
//! CPU: two- and three-part vectors and the shading language's own
//! functions, with its meanings (`fract`, `mod`, `smoothstep`, `step`,
//! matrices by columns), so a picture reads line for line as it does there.

use std::sync::Arc;
use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

pub const TAU: f32 = 6.283_185_3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

pub const fn s2(v: f32) -> V2 {
    V2 { x: v, y: v }
}

pub const fn s3(v: f32) -> V3 {
    V3 { x: v, y: v, z: v }
}

macro_rules! ops {
    ($t:ident, $($f:ident),+) => {
        impl Add for $t { type Output = $t; fn add(self, o: $t) -> $t { $t { $($f: self.$f + o.$f),+ } } }
        impl Sub for $t { type Output = $t; fn sub(self, o: $t) -> $t { $t { $($f: self.$f - o.$f),+ } } }
        impl Mul for $t { type Output = $t; fn mul(self, o: $t) -> $t { $t { $($f: self.$f * o.$f),+ } } }
        impl Div for $t { type Output = $t; fn div(self, o: $t) -> $t { $t { $($f: self.$f / o.$f),+ } } }
        impl Add<f32> for $t { type Output = $t; fn add(self, o: f32) -> $t { $t { $($f: self.$f + o),+ } } }
        impl Sub<f32> for $t { type Output = $t; fn sub(self, o: f32) -> $t { $t { $($f: self.$f - o),+ } } }
        impl Mul<f32> for $t { type Output = $t; fn mul(self, o: f32) -> $t { $t { $($f: self.$f * o),+ } } }
        impl Div<f32> for $t { type Output = $t; fn div(self, o: f32) -> $t { $t { $($f: self.$f / o),+ } } }
        impl Add<$t> for f32 { type Output = $t; fn add(self, o: $t) -> $t { $t { $($f: self + o.$f),+ } } }
        impl Sub<$t> for f32 { type Output = $t; fn sub(self, o: $t) -> $t { $t { $($f: self - o.$f),+ } } }
        impl Mul<$t> for f32 { type Output = $t; fn mul(self, o: $t) -> $t { $t { $($f: self * o.$f),+ } } }
        impl Div<$t> for f32 { type Output = $t; fn div(self, o: $t) -> $t { $t { $($f: self / o.$f),+ } } }
        impl Neg for $t { type Output = $t; fn neg(self) -> $t { $t { $($f: -self.$f),+ } } }
        impl AddAssign for $t { fn add_assign(&mut self, o: $t) { $(self.$f += o.$f;)+ } }
        impl SubAssign for $t { fn sub_assign(&mut self, o: $t) { $(self.$f -= o.$f;)+ } }
        impl MulAssign for $t { fn mul_assign(&mut self, o: $t) { $(self.$f *= o.$f;)+ } }
        impl MulAssign<f32> for $t { fn mul_assign(&mut self, o: f32) { $(self.$f *= o;)+ } }
        impl AddAssign<f32> for $t { fn add_assign(&mut self, o: f32) { $(self.$f += o;)+ } }
        impl $t {
            /// Each part through `f`.
            pub fn map(self, f: impl Fn(f32) -> f32) -> $t { $t { $($f: f(self.$f)),+ } }
            pub fn zip(self, o: $t, f: impl Fn(f32, f32) -> f32) -> $t { $t { $($f: f(self.$f, o.$f)),+ } }
            pub fn dot(self, o: $t) -> f32 { 0.0 $(+ self.$f * o.$f)+ }
            pub fn length(self) -> f32 { self.dot(self).sqrt() }
            pub fn normalize(self) -> $t { self / self.length() }
            pub fn floor(self) -> $t { self.map(f32::floor) }
            pub fn fract(self) -> $t { self.map(fract) }
            pub fn abs(self) -> $t { self.map(f32::abs) }
            pub fn fsin(self) -> $t { self.map(Quick::fsin) }
            pub fn fcos(self) -> $t { self.map(Quick::fcos) }
            pub fn sqrt(self) -> $t { self.map(f32::sqrt) }
            pub fn fexp(self) -> $t { self.map(Quick::fexp) }
            pub fn max(self, o: $t) -> $t { self.zip(o, f32::max) }
            pub fn min(self, o: $t) -> $t { self.zip(o, f32::min) }
            pub fn maxs(self, o: f32) -> $t { self.map(|v| v.max(o)) }
            pub fn mins(self, o: f32) -> $t { self.map(|v| v.min(o)) }
            pub fn clamp(self, lo: f32, hi: f32) -> $t { self.map(|v| v.clamp(lo, hi)) }
            pub fn fpowf(self, e: f32) -> $t { self.map(|v| v.fpowf(e)) }
            pub fn fpow(self, e: $t) -> $t { self.zip(e, |v, e| v.fpowf(e)) }
            pub fn modf(self, m: f32) -> $t { self.map(|v| modf(v, m)) }
            pub fn step(self, edge: $t) -> $t { edge.zip(self, step) }
            /// GLSL's `mix(self, o, t)`.
            pub fn mix(self, o: $t, t: f32) -> $t { self + (o - self) * t }
            pub fn mixv(self, o: $t, t: $t) -> $t { self + (o - self) * t }
        }
    };
}

ops!(V2, x, y);
ops!(V3, x, y, z);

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

pub fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// GLSL's `mod`: the sign of the divisor.
pub fn modf(x: f32, m: f32) -> f32 {
    x - m * (x / m).floor()
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn step(edge: f32, x: f32) -> f32 {
    if x < edge {
        0.0
    } else {
        1.0
    }
}

/// As GLSL's, including with the edges the wrong way round.
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    x.clamp(lo, hi)
}

/// GLSL's `atan(y, x)`, to about two millionths of a turn.
pub fn atan2(y: f32, x: f32) -> f32 {
    y.fatan2(x)
}

/// The shading language's own functions as a graphics card works them
/// out: as near as the eye can tell, and several times quicker than the
/// exact ones on the player's cores. The pictures call these, never
/// `f32::sin` and the like.
pub trait Quick: Copy {
    fn fsin(self) -> Self;
    fn fcos(self) -> Self;
    fn fexp(self) -> Self;
    fn fpowf(self, e: f32) -> Self;
}

/// Whole part toward minus infinity, for numbers well inside an i32.
#[inline(always)]
fn floor_small(x: f32) -> f32 {
    let t = x as i32 as f32;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

/// An angle taken into -pi..pi: a turn taken off in two parts, the first
/// short enough to be exact. None for angles too large to do so.
#[inline(always)]
fn reduce(x: f32) -> Option<f32> {
    if !x.is_finite() || x.abs() > 4.0e5 {
        return None;
    }
    let k = floor_small(x * (1.0 / TAU) + 0.5);
    Some((x - k * 6.281_25) - k * 0.001_935_307_2)
}

/// The sine of an angle in -pi..pi (a little past is fine): folded into
/// -pi/2..pi/2, where the series to the eleventh power is good to a few
/// parts in a hundred million.
#[inline(always)]
fn sin_r(mut r: f32) -> f32 {
    const PI: f32 = std::f32::consts::PI;
    if r > PI / 2.0 {
        r = PI - r;
    } else if r < -PI / 2.0 {
        r = -PI - r;
    }
    let r2 = r * r;
    r * (1.0 + r2 * (-1.0 / 6.0 + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0 - r2 * (1.0 / 39_916_800.0))))))
}

#[inline(always)]
fn exp2_f(x: f32) -> f32 {
    if x.is_nan() {
        return x;
    }
    if x < -126.0 {
        return if x < -150.0 { 0.0 } else { x.exp2() };
    }
    if x > 127.0 {
        return f32::INFINITY;
    }
    let n = floor_small(x);
    let f = x - n;
    // 2^f on 0..1, good to a few parts in a hundred million.
    let p = 1.0 + f * (0.693_147_03 + f * (0.240_229_4 + f * (0.055_485_32 + f * (0.009_674_55 + f * (0.001_248_284 + f * 0.000_215_406_7)))));
    p * f32::from_bits(((n as i32 + 127) as u32) << 23)
}

#[inline(always)]
fn log2_f(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() || x < f32::MIN_POSITIVE {
        return x.log2();
    }
    let bits = x.to_bits();
    let e = ((bits >> 23) & 255) as i32 - 127;
    let mut m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let mut e = e as f32;
    // About 1, so the series below works on -0.17..0.17.
    if m > std::f32::consts::SQRT_2 {
        m *= 0.5;
        e += 1.0;
    }
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    e + t * (2.885_390_1 + t2 * (0.961_796_7 + t2 * (0.577_078_0 + t2 * (0.412_198_6 + t2 * 0.320_598_5))))
}

impl Quick for f32 {
    #[inline(always)]
    fn fsin(self) -> f32 {
        reduce(self).map_or_else(|| self.sin(), sin_r)
    }
    #[inline(always)]
    fn fcos(self) -> f32 {
        reduce(self).map_or_else(
            || self.cos(),
            |r| {
                let r = r + std::f32::consts::FRAC_PI_2;
                sin_r(if r > std::f32::consts::PI { r - TAU } else { r })
            },
        )
    }
    #[inline(always)]
    fn fexp(self) -> f32 {
        exp2_f(self * std::f32::consts::LOG2_E)
    }
    #[inline(always)]
    fn fpowf(self, e: f32) -> f32 {
        if self <= 0.0 || e == 0.0 {
            return self.powf(e);
        }
        exp2_f(e * log2_f(self))
    }
}

/// The rest of what the pictures need quickly.
pub trait QuickMore {
    fn fsin_cos(self) -> (f32, f32);
    fn fatan2(self, x: f32) -> f32;
}

impl QuickMore for f32 {
    #[inline(always)]
    fn fsin_cos(self) -> (f32, f32) {
        (self.fsin(), self.fcos())
    }
    fn fatan2(self, x: f32) -> f32 {
        let y = self;
        if x.is_nan() || y.is_nan() || (x == 0.0 && y == 0.0) || x.is_infinite() || y.is_infinite() {
            return y.atan2(x);
        }
        let (ax, ay) = (x.abs(), y.abs());
        let (a, swap) = if ay > ax { (ax / ay, true) } else { (ay / ax, false) };
        // atan on 0..1, by halving the angle once and a short series.
        let h = a / (1.0 + (1.0 + a * a).sqrt());
        let h2 = h * h;
        let mut r = 2.0 * h * (1.0 + h2 * (-1.0 / 3.0 + h2 * (1.0 / 5.0 + h2 * (-1.0 / 7.0 + h2 * (1.0 / 9.0 + h2 * (-1.0 / 11.0 + h2 * (1.0 / 13.0)))))));
        if swap {
            r = std::f32::consts::FRAC_PI_2 - r;
        }
        if x < 0.0 {
            r = std::f32::consts::PI - r;
        }
        if y < 0.0 {
            -r
        } else {
            r
        }
    }
}

/// A sine for hashing only: quick, and as good as a true one for that.
fn hsin(x: f32) -> f32 {
    // Into -pi..pi, then a parabola with its correction.
    let x = x - TAU * (x / TAU + 0.5).floor();
    let y = 1.273_239_5 * x - 0.405_284_73 * x * x.abs();
    0.225 * (y * y.abs() - y) + y
}

pub fn hash1(n: f32) -> f32 {
    fract(hsin(n * 91.3458 + 7.13) * 47453.5453)
}

pub fn hash2(p: V2) -> f32 {
    fract(hsin(p.dot(v2(127.1, 311.7))) * 43758.5453)
}

pub fn hash22(p: V2) -> V2 {
    v2(fract(hsin(p.dot(v2(127.1, 311.7))) * 43758.5453), fract(hsin(p.dot(v2(269.5, 183.3))) * 43758.5453))
}

/// The side of the grid noise draws its corners' values from: the grid
/// repeats this far apart, further than a picture ever spans.
pub(crate) const LATTICE: usize = 256;

/// The value at each corner of noise's grid, worked out once. Fixed in
/// size, so a picture with its own copy of `noise` reads it unchecked.
pub(crate) type Lattice = [f32; LATTICE * LATTICE];

pub(crate) fn lattice() -> &'static Lattice {
    static TABLE: std::sync::OnceLock<Box<Lattice>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Box::new([0.0; LATTICE * LATTICE]);
        for y in 0..LATTICE {
            for x in 0..LATTICE {
                t[y * LATTICE + x] = hash2(v2(x as f32, y as f32));
            }
        }
        t
    })
}

/// Noise between 0 and 1: a value at each corner of a grid, eased between.
pub fn noise(p: V2) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let t = lattice();
    let m = LATTICE as i32 - 1;
    let (x, y) = (i.x as i32, i.y as i32);
    let (x0, x1) = ((x & m) as usize, ((x + 1) & m) as usize);
    let (y0, y1) = (((y & m) as usize) * LATTICE, (((y + 1) & m) as usize) * LATTICE);
    let (a, b, c, d) = (t[y0 + x0], t[y0 + x1], t[y1 + x0], t[y1 + x1]);
    mix(mix(a, b, u.x), mix(c, d, u.x), u.y)
}

/// The same at five sizes laid over each other, each turned a little.
pub fn fbm(mut p: V2) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..5 {
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / 0.96875
}

pub fn fbm3(mut p: V2) -> f32 {
    let mut v = 0.0;
    let mut a = 0.5;
    for _ in 0..3 {
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    v / 0.875
}

pub fn turn(p: V2, a: f32) -> V2 {
    let (s, c) = a.fsin_cos();
    v2(c * p.x - s * p.y, s * p.x + c * p.y)
}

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
        for i in 0..200 {
            let x = i as f32 * 0.37 - 30.0;
            assert!((hsin(x) - x.sin()).abs() < 0.002, "{x}");
        }
    }

    #[test]
    fn the_quick_functions_are_near_the_exact_ones() {
        for i in -200_000..200_000 {
            let x = i as f32 * 0.0137;
            assert!((x.fsin() - x.sin()).abs() < 2e-6, "sin {x}");
            assert!((x.fcos() - x.cos()).abs() < 2e-6, "cos {x}");
            let e = (x * 0.03).fexp();
            assert!((e / (x * 0.03).exp() - 1.0).abs() < 2e-6 + (x * 0.03).abs() * 1e-7, "exp {x} {}", e / (x * 0.03).exp() - 1.0);
            let b = (x.abs() + 1e-6).fpowf(2.2);
            assert!((b / (x.abs() + 1e-6).powf(2.2) - 1.0).abs() < 1e-5 + x.abs() * 1e-8, "pow {x}");
            let a = x.fatan2(1.7);
            assert!((a - x.atan2(1.7)).abs() < 2e-6, "atan2 {x}");
            assert!((x.fatan2(-0.3) - x.atan2(-0.3)).abs() < 2e-6, "atan2 {x}");
            assert!(((-0.3f32).fatan2(x) - (-0.3f32).atan2(x)).abs() < 2e-6, "atan2 {x}");
        }
        assert_eq!((-200.0f32).fexp(), 0.0);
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
