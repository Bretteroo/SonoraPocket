// SPDX-License-Identifier: AGPL-3.0-only

//! What Sonora's pictures are written with on a graphics card, here on the
//! CPU: two- and three-part vectors and the shading language's own
//! functions, with its meanings (`fract`, `mod`, `smoothstep`, `step`,
//! matrices by columns), so a picture reads line for line as it does there.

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
            pub fn sin(self) -> $t { self.map(f32::sin) }
            pub fn cos(self) -> $t { self.map(f32::cos) }
            pub fn sqrt(self) -> $t { self.map(f32::sqrt) }
            pub fn exp(self) -> $t { self.map(f32::exp) }
            pub fn max(self, o: $t) -> $t { self.zip(o, f32::max) }
            pub fn min(self, o: $t) -> $t { self.zip(o, f32::min) }
            pub fn maxs(self, o: f32) -> $t { self.map(|v| v.max(o)) }
            pub fn mins(self, o: f32) -> $t { self.map(|v| v.min(o)) }
            pub fn clamp(self, lo: f32, hi: f32) -> $t { self.map(|v| v.clamp(lo, hi)) }
            pub fn powf(self, e: f32) -> $t { self.map(|v| v.powf(e)) }
            pub fn pow(self, e: $t) -> $t { self.zip(e, f32::powf) }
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

/// GLSL's `atan(y, x)`.
pub fn atan2(y: f32, x: f32) -> f32 {
    y.atan2(x)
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

/// Noise between 0 and 1: a value at each corner of a grid, eased between.
pub fn noise(p: V2) -> f32 {
    let i = p.floor();
    let f = p.fract();
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash2(i);
    let b = hash2(i + v2(1.0, 0.0));
    let c = hash2(i + v2(0.0, 1.0));
    let d = hash2(i + v2(1.0, 1.0));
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
    let (s, c) = a.sin_cos();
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
/// yet made linear). Smaller copies are kept for reading it soft.
#[derive(Clone, Default)]
pub struct Tex {
    pub w: usize,
    pub h: usize,
    pub px: Vec<V3>,
    levels: Vec<Tex>,
}

impl Tex {
    pub fn new(w: usize, h: usize, px: Vec<V3>) -> Tex {
        Tex { w, h, px, levels: Vec::new() }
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
        self.levels = levels;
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
