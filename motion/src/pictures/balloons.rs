// SPDX-License-Identifier: AGPL-3.0-only

//! Balloons: ten hot-air balloons going up over hazy hills, early, with the
//! sun low at the right.
//!
//! The sky and the hills stay as they are while no page is turned, so their
//! rows are kept, and each frame only the balloons are painted, from the
//! farthest to the nearest. A row goes over a balloon in short pieces: at the
//! ends of each it is worked out how far across the bag that is, and from one
//! end to the other that goes on evenly. Which gore a place across the bag is
//! in, and how much the sun shines there, are looked up. Only the pixels at an
//! edge, and those of the basket and its lines, are worked out in full.

use std::array::from_fn;
use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The height of Sonora's screen.
const H: f32 = 450.0;
/// How far down the screen the tops of the hills come at the highest.
const HILLS: f32 = 0.75 * H;
/// How far below the middle of a balloon its mouth is, half its width being 1.
const MOUTH: f32 = 1.32;
/// How many pixels are gone over in one piece.
const PIECE: usize = 16;

static GROUND: Keeper<V3> = Keeper::new();

/// What is looked up.
struct Tables {
    /// By the place across the bag, from edge to edge: the gore there, in
    /// 65536ths, and how much the sun shines on it.
    across: [(i32, f32); 1025],
    /// By the place across a gore: each swells between its seams.
    swell: [f32; 256],
    /// By the place down the bag, how much of that shine there is.
    shine: [f32; 1024],
    /// Half the width of the bag, from where it is widest to its mouth.
    taper: [f32; 257],
    /// How bright the flame is, by the distance from it.
    flame: [f32; 512],
}

static TABLES: LazyLock<Box<Tables>> = LazyLock::new(|| {
    Box::new(Tables {
        across: from_fn(|n| {
            let u = n as f32 / 512.0 - 1.0;
            (((u.asin() / 3.141_592_7 + 0.5) * 8.0 * 65536.0) as i32, 0.32 * (-((u - 0.42) / 0.2).powi(2)).exp())
        }),
        swell: from_fn(|n| 1.0 - 0.16 * smoothstep(0.3, 0.5, ((n as f32 + 0.5) / 256.0 - 0.5).abs())),
        shine: from_fn(|n| (-((n as f32 / 400.0 - 1.15 + 0.3) / 0.45).powi(2)).exp()),
        taper: from_fn(|n| mix(0.96, 0.17, (n as f32 / 256.0).powf(1.12))),
        flame: from_fn(|n| (-2.4 * n as f32 / 128.0).exp()),
    })
});

impl Tables {
    /// Half the width of a balloon at some height, from -1 at its crown to its
    /// mouth.
    #[inline(always)]
    fn half(&self, v: f32) -> f32 {
        if v < 0.28 {
            return max(1.0 - v * v, 0.0).sqrt();
        }
        let at = min((v - 0.28) * (256.0 / 1.04), 255.99);
        let n = at as usize;
        mix(self.taper[n], self.taper[n + 1], at - n as f32)
    }

    #[inline(always)]
    fn shine(&self, v: f32) -> f32 {
        self.shine[(((v + 1.15) * 400.0 + 0.5) as usize).min(1023)]
    }
}

/// How a bag is painted.
#[derive(Clone, Copy)]
enum Print {
    Stripes,
    Thirds,
    Chevrons,
    Checks,
}

impl Print {
    /// Which of its colors there is, by the gore and by the place down the bag
    /// as `down` gives it, both in 65536ths.
    #[inline(always)]
    fn color(self, gore: i32, down: i32) -> usize {
        match self {
            Print::Stripes => (gore >> 16) as usize & 1,
            Print::Thirds => (gore >> 16) as usize % 3,
            Print::Chevrons => {
                // A band of them round its waist.
                let z = down + (((gore & 0x1ffff) - 0x10000).abs() * 10486 >> 16) - 3277;
                match z.abs() {
                    ..7864 => 0,
                    ..19661 => 1,
                    _ if z < 0 => 2,
                    _ => 3,
                }
            }
            Print::Checks => ((gore >> 16) + (down >> 16)) as usize & 1,
        }
    }

    #[inline(always)]
    fn down(self, v: f32) -> i32 {
        match self {
            Print::Checks => ((v * 5.0 + 8.0) * 65536.0) as i32,
            _ => (v * 65536.0) as i32,
        }
    }
}

struct Balloon {
    at: V2,
    size: f32,
    /// The balloon's own way down, by which a place on the screen is taken to
    /// one on it.
    way: V2,
    /// How soft its edges are, and one over twice that.
    edge: f32,
    over: f32,
    print: Print,
    colors: [V3; 4],
    /// How far its gores have gone round, in 65536ths.
    round: i32,
    burn: f32,
    /// The air before it, and how much of the balloon is seen through that.
    air: V3,
    seen: f32,
    /// The light on it while there is no flame.
    still: Lit,
}

/// A place on a balloon, half its width being 1.
#[derive(Clone, Copy)]
struct Place {
    d: V2,
    /// How far across the bag it is, from edge to edge, and how far out of it.
    across: f32,
    out: f32,
}

impl Place {
    #[inline(always)]
    fn new(tables: &Tables, d: V2) -> Place {
        let half = tables.half(d.y);
        Place { d, across: d.x / max(half, 0.02), out: d.x.abs() - half }
    }
}

/// What the light at some height of a bag does to it: its colors as they are
/// there, what a shine adds, and what is over all of it.
#[derive(Clone, Copy)]
struct Lit {
    colors: [V3; 4],
    shine: V3,
    over: V3,
}

struct Frame {
    ground: Arc<Kept<V3>>,
    tops: [Same; 3],
    balloons: [Balloon; 10],
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    prepared(Frame { ground: GROUND.take(s), tops: from_fn(|_| Same::default()), balloons: from_fn(|i| Balloon::new(s, i as f32, t)) })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    // (Only the hills go aside as pages are turned.)
    let aside = if strip.y < HILLS { 0.0 } else { 0.28 * s.pan.x };
    let ground = frame.ground.row(&strip, [aside, 0.0], 0.1, |all| ground(s, frame, &strip, all));
    strip.col.copy_from_slice(&ground);
    drop(ground);
    let tables = &**TABLES;
    for balloon in &frame.balloons {
        balloon.row(tables, &mut strip);
    }
    strip.finish(s, row);
}

/// The sky, and the hills in the haze.
fn ground(s: &Stage, frame: &Frame, strip: &Strip, all: &mut Vec<V3>) {
    let y = strip.y / H;
    let sky = s.c[0].mix(s.c[1], smoothstep(0.0, 0.95, y));
    let down = (strip.y - 372.0) * (strip.y - 372.0);
    let mut sun: Vec<f32> = (0..strip.col.len()).map(|i| strip.at(i) - 700.0).map(|x| x * x + down).collect();
    along::sqrt(&mut sun);
    sun.iter_mut().for_each(|far| *far *= -1.0 / 170.0);
    along::exp(&mut sun);
    all.extend(sun.iter().map(|sun| sky.mix(v3(1.0, 0.95, 0.84), 0.75 * sun)));
    if strip.y < HILLS {
        return;
    }
    for (f, top) in frame.tops.iter().enumerate() {
        let f = f as f32;
        let own = s.own(f).x;
        let top = top.along(strip, |x| {
            let x = (x + (0.08 + 0.1 * f) * s.pan.x) * (0.0035 + 0.001 * f) + own;
            0.845 + 0.05 * f - 0.09 * fbm3(v2(x, 4.0 + f)) + 0.012 * noise(v2(x * 11.0, f))
        });
        let land = s.c[5].mix(s.c[1], 0.55).mix(s.c[5] * 0.93, 0.5 * f);
        for (col, top) in all.iter_mut().zip(&*top) {
            if y > top - 0.002 {
                *col = col.mix(land.mix(s.c[1], 0.5 * smoothstep(0.0, 0.11, y - top)), smoothstep(-0.002, 0.002, y - top));
            }
        }
    }
}

impl Balloon {
    fn new(s: &Stage, f: f32, t: f32) -> Balloon {
        let h = hash22(v2(f, 3.0 + floor(s.seed)));
        let near = f / 9.0;
        let size = 13.0 + 58.0 * near * near + 5.0 * h.x;
        let span = H + 5.0 * size + 60.0;
        // Each goes up at its own pace, and wanders with what air there is.
        let rise = modf(t * (2.6 + 6.5 * near) + h.y * span, span);
        let at = v2(modf(0.618 * f + 0.09, 1.0) * 740.0 + 30.0 + (10.0 + 24.0 * near) * (t * 0.045 + 6.0 * h.x).sin(), H + 1.6 * size - rise);
        let (sin, cos) = (0.045 * (t * 0.21 + 5.0 * h.y).sin()).sin_cos();
        let white = v3(1.0, 0.98, 0.94);
        let (print, colors) = match hash1(f + 4.0) {
            kind if kind < 0.25 => (Print::Stripes, [s.c[2], s.c[3], white, white]),
            kind if kind < 0.5 => (Print::Thirds, [s.c[4], white, s.c[3], white]),
            kind if kind < 0.75 => (Print::Chevrons, [white, s.c[3], s.c[4], s.c[2]]),
            _ => (Print::Checks, [s.c[2], white, white, white]),
        };
        // The far ones are paler for the air between.
        let air = 0.52 * (1.0 - near);
        let mut balloon = Balloon {
            at: at + s.pan * (0.1 + 0.6 * near),
            size,
            way: v2(sin, cos) * (1.0 / size),
            edge: 0.8 / size,
            over: size / 1.6,
            print,
            colors,
            round: (modf(0.16 * t * (h.x - 0.5) + 8.0 * h.y, 6.0) * 65536.0) as i32,
            burn: smoothstep(0.7, 0.85, noise(v2(t * 0.55, 7.0 * f))) * (0.8 + 0.2 * (t * 23.0 + f).sin()),
            air: s.c[1].mix(s.c[0], 0.4) * air,
            seen: 1.0 - air,
            still: Lit { colors, shine: V3::ZERO, over: V3::ZERO },
        };
        balloon.still = balloon.burning(0.0);
        balloon
    }

    fn row(&self, tables: &Tables, strip: &mut Strip) {
        let down = strip.y - self.at.y;
        if down < -1.16 * self.size || down > 1.95 * self.size {
            return;
        }
        // Below its mouth, there are only the basket and its lines.
        let wide = if down * self.way.y > MOUTH + 0.02 { 0.16 + 2.0 * self.edge } else { 1.0 + self.edge };
        let (middle, wide) = (self.at.x + down * self.way.x / self.way.y, wide / self.way.y);
        let pixels = strip.within(middle - wide, middle + wide);
        let on = v2(self.way.y, self.way.x) * strip.step;
        let start = v2(self.way.y, self.way.x) * (strip.at(pixels.start) - self.at.x) + v2(-self.way.x, self.way.y) * down;
        let (cols, sparks) = (&mut strip.col[pixels.clone()], &mut strip.spark[pixels]);
        let mut here = Place::new(tables, start);
        for (n, (cols, sparks)) in cols.chunks_mut(PIECE).zip(sparks.chunks_mut(PIECE)).enumerate() {
            let next = Place::new(tables, start + on * ((n + 1) * PIECE) as f32);
            self.piece(tables, cols, sparks, PIECE, on, here, next);
            here = next;
        }
    }

    /// A piece of a row, so many pixels long, or fewer at the end of a row,
    /// from one place to another. If it goes over an edge, each half of it is
    /// looked at by itself.
    #[allow(clippy::too_many_arguments)]
    fn piece(&self, tables: &Tables, cols: &mut [V3], sparks: &mut [V3], long: usize, on: V2, from: Place, to: Place) {
        let above = max(from.d.y, to.d.y) < MOUTH - self.edge;
        if above && max(from.out, to.out) < -self.edge {
            self.inside(tables, cols, long, &from, &to);
            if self.burn > 0.0 {
                sparks.iter_mut().enumerate().for_each(|(n, spark)| *spark += self.flame(tables, from.d + on * n as f32));
            }
        } else if above && min(from.out, to.out) > self.edge && from.d.x * to.d.x > 0.0 {
            // It is all beside the bag.
        } else if above && long > 2 {
            let half = long / 2;
            let middle = Place::new(tables, from.d + on * half as f32);
            let (cols, more_cols) = cols.split_at_mut(half.min(cols.len()));
            let (sparks, more_sparks) = sparks.split_at_mut(half.min(sparks.len()));
            self.piece(tables, cols, sparks, half, on, from, middle);
            self.piece(tables, more_cols, more_sparks, half, on, middle, to);
        } else {
            for (n, (col, spark)) in cols.iter_mut().zip(sparks).enumerate() {
                self.pixel(tables, from.d + on * n as f32, col, spark);
            }
        }
    }

    /// What the light does at some height of it.
    #[inline(always)]
    fn lit(&self, v: f32) -> Cow<'_, Lit> {
        if self.burn > 0.0 { Cow::Owned(self.burning(self.burn * smoothstep(-0.8, 1.25, v))) } else { Cow::Borrowed(&self.still) }
    }

    /// The burner: a warm light inside, from the mouth up.
    #[inline(never)]
    fn burning(&self, burn: f32) -> Lit {
        let shine = (v3(0.3, 0.12, -0.2) * burn + 1.0) * self.seen;
        Lit { colors: self.colors.map(|color| color * shine), shine, over: v3(0.28, 0.16, 0.0) * (burn * self.seen) + self.air }
    }

    /// A piece that is all of it on the bag.
    fn inside(&self, tables: &Tables, cols: &mut [V3], long: usize, from: &Place, to: &Place) {
        match self.print {
            Print::Stripes => self.fill(Print::Stripes, tables, cols, long, from, to),
            Print::Thirds => self.fill(Print::Thirds, tables, cols, long, from, to),
            Print::Chevrons => self.fill(Print::Chevrons, tables, cols, long, from, to),
            Print::Checks => self.fill(Print::Checks, tables, cols, long, from, to),
        }
    }

    #[inline(always)]
    fn fill(&self, print: Print, tables: &Tables, cols: &mut [V3], long: usize, from: &Place, to: &Place) {
        let (from, to) = (v2(from.across, from.d.y), v2(to.across, to.d.y));
        let lit = &*self.lit(0.5 * (from.y + to.y));
        let (bits, part) = match long {
            PIECE => (4, 1.0 / 16.0),
            8 => (3, 1.0 / 8.0),
            4 => (2, 1.0 / 4.0),
            _ => (1, 1.0 / 2.0),
        };
        let (mut shade, mut shine) = (shade(from), tables.shine(from.y));
        let (on_shade, on_shine) = ((self::shade(to) - shade) * part, (tables.shine(to.y) - shine) * part);
        let across = |u: f32| ((u + 1.0) * 512.0 * 65536.0) as i32 + 0x8000;
        let (mut u, mut down) = (across(from.x), print.down(from.y));
        let (on_u, on_down) = ((across(to.x) - u) >> bits, (print.down(to.y) - down) >> bits);
        for col in cols {
            let (gore, sun) = tables.across[(u >> 16) as usize & 1023];
            let gore = gore + self.round;
            let sun = sun * shine;
            let light = tables.swell[(gore >> 8) as usize & 255] * shade * (1.0 - sun);
            *col = lit.colors[print.color(gore, down)] * light + lit.shine * sun + lit.over;
            (u, down, shade, shine) = (u + on_u, down + on_down, shade + on_shade, shine + on_shine);
        }
    }

    /// The burner's flame, as it shows through the bag.
    #[inline(always)]
    fn flame(&self, tables: &Tables, d: V2) -> V3 {
        let far = v2(3.2 * d.x, 2.0 * (d.y - 1.3)).length();
        v3(0.5, 0.35, 0.12) * (self.burn * tables.flame.get((far * 128.0 + 0.5) as usize).copied().unwrap_or(0.0))
    }

    /// One pixel, worked out in full.
    #[inline(never)]
    fn pixel(&self, tables: &Tables, d: V2, col: &mut V3, spark: &mut V3) {
        if d.y < -1.1 || d.y > 2.0 {
            return;
        }
        let ease = |v: f32| {
            let v = clamp(v, 0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        };
        let soft = |far: f32| ease(0.5 - far * self.over);
        // The basket and its lines.
        let mut hung = 0.0;
        if d.y > MOUTH - self.edge {
            let basket = max(d.x.abs() - 0.115, (d.y - 1.72).abs() - 0.1);
            let line = max((d.x.abs() - mix(0.16, 0.11, (d.y - MOUTH) / 0.3)).abs() - 0.6 * self.edge, max(MOUTH - d.y, d.y - 1.62));
            hung = max(soft(basket), 0.6 * ease(1.0 - 2.0 * line * self.over));
        }
        let (mut look, mut there) = (self.air, 0.0);
        if d.y < MOUTH {
            let half = tables.half(d.y);
            there = soft(d.x.abs() - half) * soft(d.y - MOUTH);
            if there + hung > 0.0 {
                let u = v2(d.x / max(half, 0.02), d.y);
                let lit = self.lit(d.y);
                let (gore, sun) = tables.across[((clamp(u.x, -1.0, 1.0) + 1.0) * 512.0 + 0.5) as usize];
                let gore = gore + self.round;
                let sun = sun * tables.shine(d.y);
                let light = tables.swell[(gore >> 8) as usize & 255] * shade(u) * (1.0 - sun);
                look = lit.colors[self.print.color(gore, self.print.down(d.y))] * light + lit.shine * sun + lit.over;
                *spark += self.flame(tables, d) * there;
            }
        }
        look = look.mix(v3(0.42, 0.3, 0.2) * self.seen + self.air, hung * (1.0 - there));
        *col = col.mix(look, max(there, hung));
    }
}

/// A bag is lit from the low sun at the right, with its own shade at the left
/// and under it.
#[inline(always)]
fn shade(at: V2) -> f32 {
    0.95 + 0.185 * at.x + 0.065_625 * at.y
}
