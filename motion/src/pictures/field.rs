// SPDX-License-Identifier: AGPL-3.0-only

//! The sky a long way out: three depths of stars drifting past at three
//! paces, the brightest with the glint a lens gives them, and gas and dust
//! behind.
//!
//! The clouds are soft, so they are worked out once a frame at every fourth
//! pixel both ways (what is large in them at every eighth), as they are shown,
//! and a pixel is what is between (../eights/field.rs). A star has a square of
//! its own and never leaves it, so a row has only those to draw whose squares
//! it crosses, over the clouds.

use std::ops::Range;
use std::sync::OnceLock;

use crate::eights::field::{Clouds, Drift, Made, Noise};
use crate::glsl::*;
use crate::kept::Once;
use crate::spread::{Adding, Grid, Looks, adding};
use crate::{H, Prep, PrepareFn, Row, SHOWN_STEPS, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The clouds and the stars, once it is known how the rows lie.
struct Frame(OnceLock<(Clouds, [Sky; 3])>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How finely a place within a pixel is told, and how many steps there are
/// from a star's middle to its edge, by how far off they are times itself.
const WITHIN: f32 = 256.0;
const ONE: i32 = WITHIN as i32;
const STEPS: usize = 1024;

/// The light too faint to be seen.
const FAINT: f32 = 1e-4;

/// The two colors of stars, in parts of one.
const HUES: [[i32; 3]; 2] = [[23_593, 26_870, 32_768], [32_768, 27_525, 21_627]];

/// A star, which never leaves its square: where it is and where that begins,
/// both from the first square of its sky on; how far it goes out; the share
/// of its core and of its glint; and how it twinkles.
struct Star {
    at: V2,
    square: f32,
    r: f32,
    core: f32,
    rays: f32,
    pace: f32,
    turn: f32,
    warm: bool,
}

impl Star {
    fn new(s: &Stage, cell: V2, seed: f32, size: f32) -> Option<Star> {
        // One in five holds a star, so the sky keeps its dark and the stars
        // fall unevenly.
        if hash2(cell + seed + 57.0 + s.seed) < 0.8 {
            return None;
        }
        let h = hash22(cell + seed + s.seed);
        let h4 = h.x * h.x * h.x * h.x;
        let mag = h4 * h4;
        Some(Star { at: (0.22 + 0.56 * hash22(cell + seed + 19.0)) * size, square: 0.0, r: 1.15 + 1.5 * mag, core: 0.07 + 0.93 * mag, rays: 0.5 * mag * mag, pace: 0.35 + 1.3 * h.y, turn: 50.0 * h.y, warm: h.y >= 0.72 })
    }
}

/// The same in a frame, by its pixels.
struct Now {
    /// In parts of a pixel.
    x: i32,
    y: i32,
    out: i32,
    /// How far it goes out times itself, and one over that.
    around: u32,
    near: u32,
    /// Which pixels are in its square.
    square: Range<i32>,
    /// By 16384ths of full light, and the glint as a part of it.
    core: i32,
    rays: f32,
    /// How much is left at the first pixel to its right, and to its left, of
    /// a glint that stands and of one that lies.
    sides: [[f32; 2]; 2],
    hue: &'static [i32; 3],
}

/// One depth of stars.
struct Sky {
    /// Which row of pixels the first row of squares begins at, and how many
    /// of those a square has.
    top: f32,
    size: f32,
    /// What is left of a glint from one pixel to the next (`Now::sides`).
    less: [f32; 2],
    /// Which of the stars are in each row of squares, and from which row of
    /// pixels to which there is any light of each.
    rows: Vec<Range<usize>>,
    spans: Vec<[i16; 2]>,
    stars: Vec<Now>,
}

/// Which sky it is: how large its squares are, where its numbers begin, how
/// far it drifts in a second, and how far with what is nearest; and how
/// bright it is, and its glints.
struct Depth {
    size: f32,
    seed: f32,
    pace: [f64; 2],
    slides: f64,
    much: f32,
    glint: f32,
}

const DEPTHS: [Depth; 3] = [
    Depth { size: 9.0, seed: 0.0, pace: [1.4, 0.4], slides: 0.15, much: 0.34, glint: 0.0 },
    Depth { size: 19.0, seed: 40.0, pace: [2.8, 0.8], slides: 0.4, much: 0.6, glint: 0.0 },
    Depth { size: 43.0, seed: 80.0, pace: [5.0, 1.5], slides: 1.0, much: 0.9, glint: 1.0 },
];

/// The stars of so many squares, row after row, and which each row has.
type Squares = (Vec<Star>, Vec<Range<usize>>);

impl Sky {
    fn new(s: &Stage, row: &Row, n: usize) -> Sky {
        /// The first square, how many there are, and the seed.
        type Key = ([i32; 2], [i32; 2], f32);
        static KEPT: [Once<Key, Squares>; 3] = [const { Once::new() }; 3];
        let Depth { size, seed, pace, slides, much, glint } = DEPTHS[n];
        let (step, many) = (row.step, (row.rgba.len() / 4) as i32);
        let square = |at: f32, gone: f64| ((f64::from(at) + gone) / f64::from(size)).floor() as i32;
        let gone = [f64::from(s.time) * pace[0] + f64::from(s.pan.x) * slides, f64::from(s.time) * pace[1] + f64::from(s.pan.y) * slides];
        let first = [square(row.x, gone[0]), square(0.0, gone[1])];
        let all = [square(row.x + many as f32 * step, gone[0]) - first[0] + 1, square(H, gone[1]) - first[1] + 1];
        let squares = KEPT[n].get((first, all, s.seed), || {
            let mut stars = Vec::with_capacity((all[0] * all[1] / 4 + 8) as usize);
            let rows = (0..all[1]).map(|j| {
                let before = stars.len();
                stars.extend((0..all[0]).filter_map(|i| {
                    let corner = v2(i as f32, j as f32) * size;
                    let star = Star::new(s, v2((first[0] + i) as f32, (first[1] + j) as f32), seed, size)?;
                    Some(Star { at: star.at + corner, square: corner.x, ..star })
                }));
                before..stars.len()
            }).collect();
            (stars, rows)
        });
        // Where the first square begins, from the first pixel on.
        let from = |k: usize, pixel: f32| ((f64::from(first[k]) * f64::from(size) - gone[k]) as f32 - pixel) / step;
        let (left, top, over) = (from(0, row.x), from(1, 0.5 * step), 1.0 / step);
        let lit = much * (1.0 + 0.6 * s.mv[3]);
        let parts = |v: f32| (v * WITHIN) as i32;
        // The first pixel at such a place or past it.
        let past = |parts: i32| (parts + ONE - 1).div_euclid(ONE);
        let (mut stars, mut spans) = (Vec::with_capacity(squares.0.len()), Vec::with_capacity(squares.0.len()));
        for (j, range) in squares.1.iter().enumerate() {
            let above = [j, j + 1].map(|j| past(parts(top + j as f32 * size * over)));
            for star in &squares.0[range.clone()] {
                let light = lit * (0.72 + 0.28 * (s.time * star.pace + star.turn).fsin());
                let (x, y, r, rays) = (left + star.at.x * over, parts(top + star.at.y * over), star.r * over, star.rays * glint * light);
                let around = r * r * WITHIN * WITHIN;
                let mut now = Now {
                    x: parts(x), y, out: parts(r), around: around as u32, near: ((1u32 << 31) as f32 / around) as u32,
                    square: past(parts(left + star.square * over)).max(0)..past(parts(left + (star.square + size) * over)).min(many),
                    core: (star.core * light * SHOWN_STEPS as f32) as i32, rays: 0.0, sides: [[0.0; 2]; 2], hue: &HUES[usize::from(star.warm)],
                };
                let mut reach = now.out;
                if rays > FAINT {
                    // (A glint that stands is seen as far as this.)
                    reach = reach.max(parts((rays / FAINT).ln() / 0.16 * over));
                    let right = (now.x.div_euclid(ONE) + 1) as f32 * step - x * step;
                    now.rays = rays;
                    now.sides = [right, step - right].map(|wide| [(-wide * 2.2).fexp(), (-wide * 0.16).fexp()]);
                }
                spans.push([past(y - reach).max(above[0]), past(y + reach).min(above[1])].map(|n| n as i16));
                stars.push(now);
            }
        }
        Sky { top, size: size * over, less: [(-2.2 * step).fexp(), (-0.16 * step).fexp()], rows: squares.1.clone(), spans, stars }
    }

    /// Those that have light in a row of pixels.
    fn at(&self, n: i32) -> impl Iterator<Item = &Now> {
        let square = ((n as f32 - self.top) / self.size).max(0.0) as usize;
        let which = self.rows.get(square).cloned().unwrap_or_default();
        self.spans[which.clone()].iter().zip(&self.stars[which]).filter(move |([from, to], _)| (i32::from(*from)..i32::from(*to)).contains(&n)).map(|(_, star)| star)
    }
}

/// How the light of a star falls off, by how far off times itself.
fn fall() -> &'static [u16; STEPS] {
    static FALL: OnceLock<[u16; STEPS]> = OnceLock::new();
    FALL.get_or_init(|| std::array::from_fn(|n| (smoothstep(1.0, 0.0, ((n as f32 + 0.5) / STEPS as f32).sqrt()) * 32768.0) as u16))
}

impl Now {
    /// How much there is of its core so far from its middle.
    #[inline(always)]
    fn core(&self, fall: &[u16; STEPS], dx: i32, dy: i32) -> i32 {
        let far = (dx * dx + dy * dy) as u32;
        if far < self.around { self.core * i32::from(fall[(far * self.near >> 21) as usize % STEPS]) >> 15 } else { 0 }
    }

    /// Add its light to a row of pixels, each `step` of Sonora's from the
    /// next. (`less`: `Sky::less`.)
    fn draw(&self, (fall, adding): (&[u16; STEPS], &Adding), n: i32, step: f32, less: [f32; 2], rgba: &mut [u8]) {
        let dy = n * ONE - self.y;
        if self.rays == 0.0 {
            let (from, to) = (((self.x - self.out) / ONE).max(self.square.start), ((self.x + self.out) / ONE + 1).min(self.square.end));
            for i in from..to {
                let much = self.core(fall, i * ONE - self.x, dy);
                if much > 0 {
                    adding.put(&mut rgba[4 * i as usize..][..3], much, self.hue);
                }
            }
            return;
        }
        // One with a glint goes to the ends of its square: from its middle
        // out, to either side. What there is in this row of the glint that
        // stands, and of that which lies:
        let (high, rays) = (dy.abs() as f32 * step / WITHIN, self.rays * SHOWN_STEPS as f32);
        let (stands, lies) = (rays * (-high * 0.16).fexp(), rays * (-high * 2.2).fexp());
        let middle = self.x.div_euclid(ONE) + 1;
        for (mut i, on, [stand, lie]) in [(middle, 1, self.sides[0]), (middle - 1, -1, self.sides[1])] {
            let (mut stands, mut lies) = (stands * stand, lies * lie);
            // (Its middle is in its square, but may be past the screen.)
            while i < self.square.end && on > 0 || i >= self.square.start && on < 0 {
                let (dx, light) = (i * ONE - self.x, (stands + lies) as i32);
                if light == 0 && dx.abs() > self.out {
                    break;
                }
                if self.square.contains(&i) {
                    adding.put(&mut rgba[4 * i as usize..][..3], self.core(fall, dx, dy) + light, self.hue);
                }
                (stands, lies) = (stands * less[0], lies * less[1]);
                i += on;
            }
        }
    }
}

fn clouds(s: &Stage, row: &Row) -> Clouds {
    static GLOW: Once<(Grid, [f32; 3]), Vec<i16>> = Once::new();
    static KEPT: [Once<(Grid, [i32; 2]), Vec<i16>>; 3] = [const { Once::new() }; 3];
    // (About five of Sonora's units apart.)
    let apart = if row.step > 1.5 { 2 } else if row.step > 0.75 { 4 } else { 8 };
    let grid = Grid::new(row, (H / row.step).round() as usize, [apart; 2], 16);
    let (own, gone) = (s.own(1.0), [0.0072, 0.0019].map(|pace| f64::from(s.time) * pace));
    let corner = [own.x - (400.0 - s.pan.x * 0.08) / 225.0, own.y - (225.0 - s.pan.y * 0.08) / 225.0].map(f64::from);
    let noise = |near: f64, drifts: f64, on: [f64; 2], stir: f64| Noise { near: near / 225.0, from: [0, 1].map(|k| corner[k] * near + gone[k] * drifts + on[k]), stir };
    let drift = |n: usize, noise: Noise| {
        let drift = Drift::new(&noise, &grid);
        let kept = KEPT[n].get((grid, drift.first), || drift.keep(&grid));
        (drift, kept)
    };
    let made = Made {
        drifts: [drift(0, noise(0.9, 1.0, [3.0; 2], 0.0)), drift(1, noise(0.9, 1.0, [-5.0; 2], 0.0)), drift(2, noise(2.3, 2.0, [14.0; 2], 0.0))],
        gases: [noise(0.8, 1.0, [0.0; 2], 1.9), noise(1.1, -1.4, [9.0, 2.0], 1.2)],
        // (Where there is no dust they are 1.2 times as light; and what plays
        // has a faint light of its own about it.)
        colors: [s.c[0] * 1.2, s.c[1] * (1.2 * 0.5), s.c[2] * (1.2 * 0.42), (s.c[1] + s.c[2]) * (0.2 * s.art[3])],
    };
    let most = made.colors[0] + made.colors[1] + made.colors[2] + made.colors[3];
    let looks = Looks::of(s, most.x.max(most.y).max(most.z));
    let glow = (s.art[3] != 0.0).then(|| GLOW.get((grid, [s.art[0], s.art[1], s.art[2]]), || {
        grid.places().map(|p| (32767.0 * (-s.cover_edge(p, 0.0).max(0.0) / 46.0).fexp()) as i16).collect()
    }));
    Clouds::new(grid, &made, &looks, glow.as_ref().map(|glow| &glow[..]))
}

pub fn row(s: &Stage, row: &mut Row) {
    let (clouds, skies) = s.prepared::<Frame>().0.get_or_init(|| (clouds(s, row), std::array::from_fn(|n| Sky::new(s, row, n))));
    let n = (row.y / row.step) as usize;
    clouds.row(n, row.rgba);
    let tables = (fall(), adding());
    for sky in skies {
        for star in sky.at(n as i32) {
            star.draw(tables, n as i32, row.step, sky.less, row.rgba);
        }
    }
}
