// SPDX-License-Identifier: AGPL-3.0-only

//! Night Cab: a wet street going by, out of focus, behind a side window that
//! rain runs down.
//!
//! What is in sight is found once a frame: buildings and their windows, shops,
//! walkers, lampposts, cars, and drops. The street is painted into a row of
//! its own, thing by thing from the back, some way past both ends of the
//! screen; the glow of its lights, which is wide and soft, is worked out here
//! and there and laid evenly between. The thread of water after a drop reads
//! that row a little to the side, and a drop, which shows the street small and
//! upside down, asks for it a point at a time.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along;
use crate::glsl::*;
use crate::paint::{Bands, Strip, fade};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the road begins.
const KERB: f32 = 322.0;
/// How far out of focus the street is, and as much of it as a drop shows. (The
/// thread after one shows it a little sharper, which is not to be seen in so
/// narrow a thing.)
const SOFT: f32 = 5.2;
const SOFT_DROP: f32 = 3.4;
/// How far apart things are: buildings, their windows, shops, walkers,
/// lampposts, and cars.
const BUILDING: f32 = 158.0;
const WINDOW: V2 = v2(14.0, 19.0);
const SHOP: f32 = 206.0;
const WALKER: f32 = 118.0;
const POST: f32 = 384.0;
const CAR: f32 = 470.0;
/// No window is lit below this.
const WINDOWS: f32 = 205.0;
/// How far to the side a thread of water or a drop may show what is there.
const ASIDE: f32 = 24.0;
const LENS: f32 = 170.0;
/// The panes of a shop: half how high they are, and where their middle is.
const PANE: V2 = v2(47.0, 268.0);
/// Beyond this a glow is too faint to see.
const GLOW: f32 = 100.0;
const RED: V3 = v3(1.0, 0.07, 0.05);
/// How far down the signs of the shops are, and those hung out; how light the
/// glow of each is, and how far it goes.
const SIGN: f32 = 207.0;
const HUNG: f32 = 138.0;
const SIGN_GLOW: V2 = v2(0.05, 14.0);
const HUNG_GLOW: V2 = v2(0.045, 15.0);
/// Where the lamp of a lamppost is, from the middle of it; how far down the
/// cars drive; and where the tail light of one is.
const LAMP: V2 = v2(13.0, 84.0);
const ROAD: f32 = 352.0;
const TAIL: V2 = v2(-73.0, -2.0);

/// How deep a row of cells of spray is, and how wide each of them.
const SPRAY: f32 = 5.0;

struct Building {
    x: f32,
    top: f32,
    color: V3,
}

struct Shop {
    /// The middle of the piece of street it has.
    x: f32,
    wide: f32,
    /// The light in it, if there is any, and how much things stand in the way
    /// of it, at each place across.
    warm: Option<V3>,
    goods: Vec<f32>,
    /// The sign over it: its color, where its middle is, half how wide it and
    /// the word on it are, and where the word's letters begin.
    sign: V3,
    sign_x: f32,
    halves: V2,
    letters: f32,
    /// The one hung out, if there is one.
    hung: Option<V3>,
}

struct Walker {
    x: f32,
    up: f32,
    color: V3,
}

/// A drop, and the thread of water it draws after it.
struct Drop {
    /// Which of the four sheets of rain it is in; how far across that, and
    /// how far down.
    sheet: usize,
    u: f32,
    y: f32,
    size: f32,
    long: f32,
    /// One over that.
    over: f32,
    /// Where the waves in its thread begin.
    waves: f32,
}

struct Frame {
    t: f32,
    /// How far the street is moved.
    aside: V2,
    /// How many more pixels a row of it has at both ends than the screen.
    more: usize,
    sky: V3,
    buildings: Vec<Building>,
    /// The light of each window, from the row of them that is highest up on,
    /// and where the first of each row begins.
    windows: Vec<Vec<V3>>,
    first: f32,
    highest: i32,
    shops: Vec<Shop>,
    walkers: Vec<Walker>,
    posts: Vec<f32>,
    cars: Vec<f32>,
    /// The pixels of a row of the street that each shop and each car has, and
    /// how much things stand in the way of a shop's light at each.
    own: Vec<Range<usize>>,
    lanes: Vec<Range<usize>>,
    goods: Vec<f32>,
    glows: Glows,
    drops: Vec<Drop>,
    bands: Bands,
    spray: Spray,
    /// How far up the foot of the window is at each pixel, from where it would
    /// be if it were straight.
    foot: Vec<f32>,
    /// How much of everything is seen at each pixel, and of what shines.
    seen: Vec<f32>,
    shines: Vec<f32>,
}

/// The things that lie so far apart, sliding by, whose place is in sight:
/// which each is, and where its place begins.
fn passing(from: f32, to: f32, apart: f32, slid: f64) -> impl Iterator<Item = (f32, f32)> {
    let apart = f64::from(apart);
    let first = ((f64::from(from) + slid) / apart).floor() as i64;
    let last = ((f64::from(to) + slid) / apart).floor() as i64;
    (first..=last).map(move |n| (n as f32, (n as f64 * apart - slid) as f32))
}

fn hue(s: &Stage, h: f32) -> V3 {
    if h < 0.3 { s.c[3] } else if h < 0.55 { s.c[4] } else if h < 0.72 { s.c[5] } else if h < 0.88 { s.c[2] } else { v3(1.0, 0.12, 0.1) }
}

/// How far across a sheet of rain a place on the glass is, less how far
/// across the glass.
fn lean(sheet: usize, y: f32) -> f32 {
    let f = sheet as f32;
    (0.3 + 0.03 * f) * y + 3.5 * (y * 0.031 + 2.0 * f).fsin() + 1.6 * (y * 0.083 + f).fsin()
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let long = f64::from(t);
    let aside = s.pan * 0.3;
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let (from, to) = (low.x + aside.x - LENS, high.x + aside.x + LENS);
    let buildings: Vec<Building> = passing(from, to, BUILDING, 15.0 * long).map(|(b, x)| Building { x, top: 26.0 + 118.0 * hash1(b + 3.0), color: s.c[1] * (0.1 + 0.1 * hash1(b + 9.0)) }).collect();
    let highest = floor(min(low.y + aside.y, 80.0) / WINDOW.y) as i32 - 1;
    let windows = (highest..=(WINDOWS / WINDOW.y) as i32)
        .map(|row| {
            let light = |(n, _)| if hash2(v2(n, row as f32) + 5.0) >= 0.7 { s.c[2].mix(v3(1.0, 0.9, 0.75), 0.4 * hash2(v2(n, row as f32) + 9.0)) * 0.085 } else { V3::ZERO };
            passing(from, to, WINDOW.x, 15.0 * long).map(light).collect()
        })
        .collect();
    let shops: Vec<Shop> = passing(from, to, SHOP, 74.0 * long)
        .map(|(n, x)| {
            let (h, k) = (hash22(v2(n, 5.0)), hash22(v2(n, 21.0)));
            let warm = if h.x < 0.55 {
                s.c[2].mix(v3(1.0, 0.72, 0.36), 0.4)
            } else if h.x < 0.78 {
                s.c[4].mix(v3(0.7, 0.92, 1.0), 0.3)
            } else {
                s.c[3].mix(v3(1.0, 0.7, 0.75), 0.25)
            };
            let x = x + 0.5 * SHOP;
            Shop {
                x,
                wide: 66.0 + 16.0 * h.y,
                warm: (h.y >= 0.12).then_some(warm * 0.13),
                goods: (0..=SHOP as i32 + 1).map(|i| (noise(v2((i as f32 - 0.5 * SHOP) * 0.055 + 9.0 * n, 3.0)) - 0.35) * 2.5).collect(),
                sign: hue(s, k.x),
                sign_x: x + 10.0 * (k.y - 0.5),
                halves: v2(26.0 + 30.0 * h.y, 18.0 + 28.0 * h.y),
                letters: k.x,
                hung: (k.y > 0.42).then(|| hue(s, fract(k.x + 0.4))),
            }
        })
        .collect();
    let walkers = passing(from, to, WALKER, 85.0 * long)
        .filter_map(|(m, x)| {
            let o = hash22(v2(m, 33.0));
            (o.x > 0.36).then(|| Walker { x: x + (0.3 + 0.4 * o.y) * WALKER, up: 1.6 * (3.6 * t + 9.0 * o.x).fsin().abs(), color: hue(s, o.y) * 0.012 })
        })
        .collect();
    let posts: Vec<f32> = passing(from, to, POST, 132.0 * long).map(|(_, x)| x + 0.5 * POST).collect();
    let cars: Vec<f32> = passing(from, to, CAR, 21.0 * long + 24.0 * f64::from((0.17 * t).fsin())).map(|(_, x)| x + 0.5 * CAR).collect();
    // The pixels of a row that things have.
    let step = (high.x - low.x) / s.screen.0 as f32;
    let more = (ASIDE / step) as usize + 1;
    let start = low.x + aside.x + step * (0.5 - more as f32);
    let many = s.screen.0 as usize + 2 * more;
    let pixel = |x: f32| (((x - start) / step + 1.0) as usize).min(many);
    let around = |x: f32, wide: f32| pixel(x - 0.5 * wide)..pixel(x + 0.5 * wide);
    let own: Vec<Range<usize>> = shops.iter().map(|shop| around(shop.x, SHOP)).collect();
    let goods = shops.iter().zip(&own).flat_map(|(shop, own)| own.clone().map(|i| shop.goods(start + step * i as f32 - shop.x))).collect();
    let drops = rain(s, low, high);
    let hush: Vec<f32> = (0..s.screen.0).map(|i| 1.0 - 0.6 * smoothstep(330.0, 460.0, s.to_sonora(i as f32 + 0.5, 0.0).x) * (1.0 - s.page[0])).collect();
    prepared(Frame {
        t,
        aside,
        more,
        sky: s.c[1] * 0.24,
        glows: Glows::new(min(low.y + aside.y, 90.0), [
            buildings.iter().map(|building: &Building| pixel(building.x)).collect(),
            shops.iter().map(|shop| pixel(shop.x - 0.5 * SHOP)).collect(),
            posts.iter().map(|x| pixel(x - 0.5 * POST)).collect(),
        ], many),
        own,
        lanes: cars.iter().map(|x| around(*x, CAR)).collect(),
        goods,
        buildings,
        windows,
        first: passing(from, to, WINDOW.x, 15.0 * long).next().map_or(0.0, |(_, x)| x),
        highest,
        shops,
        walkers,
        posts,
        cars,
        bands: Bands::sort(s, 8.0, drops.iter().map(|d| (d.y - d.long, d.y + 1.4 * d.size))),
        drops,
        spray: Spray::new(21.0 * long, low, high),
        foot: (0..s.screen.0).map(|i| 9.0 * (s.to_sonora(i as f32 + 0.5, 0.0).x * 0.004 + 1.0).fsin()).collect(),
        seen: hush.iter().map(|hush| (1.0 + 0.3 * s.mv[3]) * mix(1.0, *hush, 0.6)).collect(),
        shines: hush.iter().map(|hush| 0.92 * hush).collect(),
    })
}

/// The drops in sight. All of the rain runs: in slanting lanes, down and back,
/// by fits and starts but never stopping.
fn rain(s: &Stage, low: V2, high: V2) -> Vec<Drop> {
    let t = f64::from(s.time);
    let mut drops = Vec::new();
    for sheet in 0..4 {
        let f = sheet as f32;
        let lane = 12.0 + 8.0 * f + 3.0 * f * f;
        let across = |x: f32, y: f32| floor((x + lean(sheet, y)) / lane) as i32;
        for c in across(low.x, low.y)..=across(high.x, high.y) {
            let h = hash22(v2(c as f32, 7.0 + 11.0 * f + floor(s.seed)));
            let gap = 120.0 + 190.0 * h.y + 40.0 * f;
            let pace = (62.0 + 78.0 * h.x) * (0.75 + 0.3 * f);
            let waver = (t * f64::from(0.8 + h.x) + f64::from(20.0 * h.y)) % f64::from(TAU);
            let fall = f64::from(pace) * (t + f64::from((0.46 / (0.8 + h.x)) * (waver as f32).fsin()));
            let g = |y: f32| (f64::from(y) - fall) / f64::from(gap) + f64::from(9.0 * h.x);
            for j in g(low.y).floor() as i64..=g(high.y).floor() as i64 {
                let k = hash22(v2(c as f32 + 31.0 * f, j as f32));
                if k.x < 0.16 {
                    continue;
                }
                let size = (1.5 + 1.35 * f) * (0.75 + 0.55 * k.y);
                let y = ((j as f64 + 0.72 - f64::from(9.0 * h.x)) * f64::from(gap) + fall) as f32;
                let u = (c as f32 + 0.5 + 0.44 * (k.y - 0.5)) * lane;
                let long = 0.68 * gap;
                let ends = [u - lean(sheet, y), u - lean(sheet, y - long)];
                if ends[0] < high.x + 20.0 && ends[1] > low.x - 20.0 {
                    drops.push(Drop { sheet, u, y, size, long, over: 1.0 / long, waves: 9.0 * k.x });
                }
            }
        }
    }
    drops
}

// --- lights ------------------------------------------------------------------

/// How far into a box a place is: well inside it one, outside it nothing.
#[inline(always)]
fn into(d: f32, soft: f32) -> f32 {
    smoothstep(soft, -soft, d)
}

/// How far a place is from a tube of light bent round a board of such a size;
/// less than nothing inside of it.
#[inline(always)]
fn tube(p: V2, half: V2) -> f32 {
    let d = p.abs() - half;
    if d.x > 0.0 && d.y > 0.0 { d.length() - 3.0 } else { max(d.x, d.y) - 3.0 }
}

/// How much the glow of one is, so far from it, if it goes so far.
#[inline(always)]
fn glow(away: f32, far: f32) -> f32 {
    fade(max(away, 0.0) / far)
}

/// A piece of a row that is all of one building, and in the part of the street
/// that one shop and one lamppost have.
struct Piece {
    pixels: Range<usize>,
    of: [usize; 3],
}

/// The glow of the shops' signs and of the lamps. It is wide and soft, so it
/// is worked out at every eighth pixel of a piece, in rows a few units apart,
/// when it is first asked for there.
struct Glows {
    /// How far down the first row of them is.
    from: f32,
    pieces: Vec<Piece>,
    rows: Vec<OnceLock<Vec<V3>>>,
}

impl Glows {
    const DEEP: f32 = 5.0;

    /// With the pixel at which each building begins, each shop's part of the
    /// street, and each lamppost's.
    fn new(from: f32, starts: [Vec<usize>; 3], many: usize) -> Glows {
        let mut all: Vec<usize> = starts.iter().flatten().copied().filter(|start| *start < many).collect();
        all.sort_unstable();
        all.dedup();
        let ends = all[1..].iter().copied().chain([many]);
        let piece = |(start, end)| Piece { pixels: start..end, of: starts.each_ref().map(|starts| starts.partition_point(|own| *own <= start) - 1) };
        Glows { from, pieces: all.iter().copied().zip(ends).map(piece).collect(), rows: (0..=((KERB - from) / Glows::DEEP) as usize + 2).map(|_| OnceLock::new()).collect() }
    }
}

/// Add a light to some of a row that is as strong as told at every eighth
/// pixel, and changes evenly between.
fn shine(street: &mut Strip, pixels: Range<usize>, color: V3, much: impl Fn(f32) -> f32) {
    let mut here = much(street.at(pixels.start));
    for start in pixels.clone().step_by(8) {
        let next = much(street.at(start + 8));
        let on = (next - here) * 0.125;
        for col in &mut street.col[start..pixels.end.min(start + 8)] {
            *col += color * here;
            here += on;
        }
        here = next;
    }
}

// --- the street --------------------------------------------------------------

impl Frame {
    /// A row of the street, some way past both ends of the screen.
    fn row(&self, s: &Stage, x: f32, y: f32, step: f32, many: usize) -> Strip {
        let down = max(y - KERB, 0.0);
        let (qy, soft) = (if down > 0.0 { KERB - down * 1.5 } else { y }, SOFT + 0.16 * down);
        let mut street = Strip { y: qy, x, step, over: 1.0 / step, many, col: vec![V3::ZERO; many], spark: vec![V3::ZERO; many] };
        // Buildings, far back, and the glow of all lights before them.
        let dusk = 0.85 * smoothstep(196.0, 204.0, qy);
        let (sky, dark) = (s.c[0] + self.sky * smoothstep(-40.0, 260.0, qy), s.c[1] * 0.1);
        self.behind(s, &mut street, |building| sky.mix(building.color, smoothstep(-4.0, 4.0, qy - building.top)).mix(dark, dusk));
        // A window lit here and there.
        let g = floor(qy / WINDOW.y);
        let (panes, dy) = (0.45 * soft, (qy - (g + 0.5) * WINDOW.y).abs() - 5.4);
        if qy <= WINDOWS && dy < panes {
            let half = min(3.4 + panes, 0.5 * WINDOW.x);
            let row = &self.windows[(g as i32 - self.highest).max(0) as usize];
            for (n, color) in row.iter().enumerate().filter(|(_, color)| color.x.to_bits() != 0) {
                let x = self.first + (n as f32 + 0.5) * WINDOW.x;
                for i in street.within(x - half, x + half) {
                    let wall = &self.buildings[(((street.at(i) - self.buildings[0].x) * (1.0 / BUILDING)) as usize).min(self.buildings.len() - 1)];
                    let light = smoothstep(-4.0, 4.0, qy - wall.top) * (1.0 - dusk) * into(max((street.at(i) - x).abs() - 3.4, dy), panes);
                    street.col[i] += *color * light;
                }
            }
        }
        // The shops: each with its window lit, its things in it, a sign over
        // it, and some with one hung out.
        for (shop, own) in self.shops.iter().zip(&self.own) {
            if !own.is_empty() {
                shop.paint(&mut street, own, &self.goods, soft);
            }
        }
        for walker in &self.walkers {
            let fy = qy - KERB + walker.up;
            if fy > -68.0 && fy < 0.5 + 0.45 * soft {
                let half = 21.5 + 0.6 * soft;
                let color = s.c[0] * 0.6 + walker.color * smoothstep(-52.0, -66.0, fy);
                for i in street.within(walker.x - half, walker.x + half + 2.0) {
                    let man = Walker::man(v2(street.at(i) - walker.x, fy), soft);
                    if man > 0.0 {
                        street.col[i] = street.col[i].mix(color, 0.94 * man);
                        street.spark[i] *= 1.0 - 0.95 * man;
                    }
                }
            }
        }
        // Lampposts, near, and quick.
        for &x in &self.posts {
            let edge = 0.4 * soft + 0.5;
            let dy = (qy - 210.0).abs() - 130.0;
            if dy < edge {
                // (The glow of the lamp is there already, and is before it.)
                let color = s.c[0] * 0.7 + s.c[2] * lamp(v2(x, qy), x);
                for i in street.within(x - 1.9 - edge, x + 1.9 + edge) {
                    let post = into(max((street.at(i) - x).abs() - 1.9, dy), edge);
                    street.col[i] = street.col[i].mix(color, 0.9 * post);
                    street.spark[i] *= 1.0 - 0.9 * post;
                }
            }
            let (reach, dy) = (6.0 + soft, qy - LAMP.y);
            if dy.abs() < reach {
                let white = s.c[2].mix(s3(1.0), 0.5) * 0.42;
                let half = 1.5 * (reach * reach - dy * dy).sqrt();
                for i in street.within(x + LAMP.x - half, x + LAMP.x + half) {
                    let far = v2((street.at(i) - x - LAMP.x) * (1.0 / 1.5), dy).length();
                    street.col[i] += s.c[2] * (0.14 * smoothstep(reach, 6.0 - 0.6 * soft, far));
                    street.spark[i] += white * smoothstep(6.0 + 0.8 * soft, 5.0 - 0.6 * soft, far);
                }
            }
        }
        // The road: everything over again in it, long and broken; and a car
        // or two, their lights lying toward us.
        if down > 0.0 {
            let x = f64::from(x) + 74.0 * f64::from(self.t);
            let (mut run, mut waves) = (vec![0.0; many], vec![0.0; many]);
            along::soft(1, v2(((x * 0.11) % 256.0) as f32, down * 0.034), v2(step * 0.11, 0.0), &mut run);
            along::soft(1, v2(((x * 0.021) % 256.0) as f32, modf(down * 0.2 - 2.0 * self.t, 256.0)), v2(step * 0.021, 0.0), &mut waves);
            let far = 0.72 * (-down / 78.0).fexp();
            let ground = s.c[0] * 1.2;
            for ((col, spark), (run, waves)) in street.col.iter_mut().zip(&mut street.spark).zip(run.iter().zip(&waves)) {
                let k = (0.35 + run * (0.495 + 0.405 * waves)) * far;
                *col = ground.mix(*col, k);
                *spark *= k * (0.62 / 0.72);
            }
        }
        for (&x, own) in self.cars.iter().zip(&self.lanes) {
            if !own.is_empty() {
                self.car(s, &mut street, x, own, y - ROAD, soft);
            }
        }
        street
    }

    /// What is behind everything in a row: each building's color, and the glow.
    fn behind(&self, s: &Stage, street: &mut Strip, color: impl Fn(&Building) -> V3) {
        let down = max((street.y - self.glows.from) * (1.0 / Glows::DEEP), 0.0);
        let (n, part) = (down as usize, fract(down));
        let row = |n: usize| {
            self.glows.rows[n].get_or_init(|| {
                let y = self.glows.from + n as f32 * Glows::DEEP;
                let mut few = Vec::with_capacity(street.col.len() / 8 + 2 * self.glows.pieces.len());
                for Piece { pixels, of: [_, shop, post] } in &self.glows.pieces {
                    let (shop, post) = (&self.shops[*shop], self.posts[*post]);
                    few.extend((0..=pixels.len().div_ceil(8)).map(|i| v2(street.at(pixels.start + 8 * i), y)).map(|at| shop.glow(at) + s.c[2] * lamp(at, post)));
                }
                few
            })
        };
        let (mut upper, mut lower) = (&row(n)[..], &row(n + 1)[..]);
        let mut few = Vec::with_capacity(upper.len());
        for Piece { pixels, of: [building, ..] } in &self.glows.pieces {
            let color = color(&self.buildings[*building]);
            let (a, b);
            (a, upper) = upper.split_at(pixels.len().div_ceil(8) + 1);
            (b, lower) = lower.split_at(a.len());
            few.clear();
            few.extend(a.iter().zip(b).map(|(a, b)| a.mix(*b, part) + color));
            along::shade(&mut street.col[pixels.clone()], &few, 8);
        }
    }

    /// A car.
    fn car(&self, s: &Stage, street: &mut Strip, x: f32, own: &Range<usize>, ry: f32, soft: f32) {
        let edge = 0.6 * soft;
        let (body, cabin) = (ry.abs() - 13.0, (ry + 17.0).abs() - 11.0);
        let within = |street: &Strip, from: f32, to: f32| {
            let pixels = street.within(from, to);
            pixels.start.clamp(own.start, own.end)..pixels.end.clamp(own.start, own.end)
        };
        if body < edge || cabin < edge {
            let half = if body < edge { 74.0 + edge } else { 46.0 + max(0.5 * ry, 0.0) + edge };
            for i in within(street, x - half, x + half) {
                let rx = street.at(i) - x;
                let above = (rx + 4.0).abs();
                let car = max(into(max(rx.abs() - 74.0, body), edge), into(max(above - 40.0 - 0.5 * ry, cabin), edge));
                street.col[i] = street.col[i].mix(s.c[1] * 0.1, 0.96 * car) + s.c[4] * (0.018 * into(max(above - 34.0, cabin + 4.0), edge));
                street.spark[i] *= 1.0 - car;
            }
        }
        // Its tail light, and that lying on the road.
        let (light, dy, reach) = (x + TAIL.x, ry - TAIL.y, 5.0 + soft);
        if dy.abs() < GLOW {
            let glow = within(street, light - 0.7 * GLOW, light + 0.7 * GLOW);
            shine(street, glow, RED * 0.055, |at| fade(v2((at - light) * (1.0 / 0.7), dy).length() * (1.0 / 20.0)));
        }
        if dy.abs() < reach {
            let half = 0.7 * (reach * reach - dy * dy).sqrt();
            for i in within(street, light - half, light + half) {
                let far = v2((street.at(i) - light) * (1.0 / 0.7), dy).length();
                street.col[i] += RED * (0.18 * smoothstep(reach, 4.0 - 0.5 * soft, far));
                street.spark[i] += RED * (0.5 * smoothstep(5.0 + 0.8 * soft, 4.0 - 0.5 * soft, far));
            }
        }
        if ry >= 4.0 {
            let (over, much) = (1.0 / (6.0 + 0.07 * ry), 0.13 * fade(ry * (1.0 / 46.0)));
            let half = 2.7 / over;
            for i in within(street, light - half, light + half) {
                let rx = street.at(i) - light;
                street.col[i] += RED * (much * fade(rx * rx * over * over) * (0.5 + 0.8 * noise(v2((rx + TAIL.x) * 0.3, ry * 0.16 - 3.0 * self.t))));
            }
        }
    }

    /// The street at one place, so far out of focus, and what of it dazzles.
    fn street(&self, s: &Stage, p: V2, soft: f32) -> (V3, V3) {
        let down = max(p.y - KERB, 0.0);
        let (q, soft) = if down > 0.0 { (v2(p.x, KERB - down * 1.5), soft + 0.16 * down) } else { (p, soft) };
        let place = |first: f32, over: f32, many: usize| (((q.x - first) * over) as usize).min(many - 1);
        let building = &self.buildings[place(self.buildings[0].x, 1.0 / BUILDING, self.buildings.len())];
        let wall = smoothstep(-4.0, 4.0, q.y - building.top);
        let mut col = (s.c[0] + self.sky * smoothstep(-40.0, 260.0, q.y)).mix(building.color, wall);
        if q.y <= WINDOWS && wall > 0.0 {
            let g = floor(q.y / WINDOW.y);
            let dy = (q.y - (g + 0.5) * WINDOW.y).abs() - 5.4;
            let n = (q.x - self.first) * (1.0 / WINDOW.x);
            let color = self.windows[(g as i32 - self.highest).max(0) as usize][n as usize];
            if color.x.to_bits() != 0 {
                col += color * (wall * into(max((fract(n) - 0.5).abs() * WINDOW.x - 3.4, dy), 0.45 * soft));
            }
        }
        col = col.mix(s.c[1] * 0.1, 0.85 * smoothstep(196.0, 204.0, q.y));
        let shop = &self.shops[place(self.shops[0].x - 0.5 * SHOP, 1.0 / SHOP, self.shops.len())];
        col += shop.glow(q);
        let mut lit = V3::ZERO;
        let at = q.x - shop.x;
        let ey = q.y - PANE.y;
        let edge = max(at.abs() - shop.wide, ey.abs() - PANE.x);
        if let Some(warm) = shop.warm.filter(|_| edge < soft) {
            let bars = smoothstep(0.6 * soft + 2.2, 0.6 * soft, ((fract(at / 44.0 + 0.5) - 0.5) * 44.0).abs());
            let light = warm * (into(edge, soft) * (1.0 - 0.7 * bars) * past(shop.goods(at), ey) * (0.62 + 0.38 * smoothstep(50.0, -50.0, ey)));
            (col, lit) = (col + light, light);
        }
        let spread = 1.0 / (0.55 * soft * soft + 1.0);
        let letters = 0.4 * soft + 0.6;
        let board = v2(q.x - shop.sign_x, q.y - SIGN);
        let mut signs = |color: V3, far: f32, glows: V2, dazzles: f32, word: f32| {
            let neon = fade(far * far * spread);
            let inside = if far < 0.0 { glows.x * (fade(-far / glows.y) - 1.0) } else { 0.0 };
            col += color * (0.1 * neon + inside + 0.09 * word);
            lit += color * (dazzles * neon + (0.52 - dazzles) * word);
        };
        let far = tube(board, v2(shop.halves.x, 6.0));
        if far * far * spread < 7.0 || far < 0.0 {
            let word = if fract(board.x / 8.7 + shop.letters) >= 0.3 { into(max(board.x.abs() - shop.halves.y, board.y.abs() - 2.2), letters) } else { 0.0 };
            signs(shop.sign, far, SIGN_GLOW, 0.3, word);
        }
        if let Some(hung) = shop.hung {
            let v = v2(at - shop.wide - 17.0, q.y - HUNG);
            let far = tube(v, v2(5.0, 40.0));
            if far * far * spread < 7.0 || far < 0.0 {
                let marks = if v.y.abs() <= 38.0 { into(max(v.x.abs() - 3.4, ((fract(v.y / 15.0) - 0.5) * 15.0).abs() - 3.8), letters) } else { 0.0 };
                signs(hung, far, HUNG_GLOW, 0.28, marks);
            }
        }
        for walker in &self.walkers {
            let f = v2(q.x - walker.x, q.y - KERB + walker.up);
            if f.x.abs() < 32.0 && f.y > -68.0 {
                let man = Walker::man(f, soft);
                col = col.mix(s.c[0] * 0.6 + walker.color * smoothstep(-52.0, -66.0, f.y), 0.94 * man);
                lit *= 1.0 - 0.95 * man;
            }
        }
        let l = q.x - self.posts[place(self.posts[0] - 0.5 * POST, 1.0 / POST, self.posts.len())];
        if l.abs() < 2.4 + 0.4 * soft {
            let post = into(max(l.abs() - 1.9, (q.y - 210.0).abs() - 130.0), 0.4 * soft + 0.5);
            col = col.mix(s.c[0] * 0.7, 0.9 * post);
            lit *= 1.0 - 0.9 * post;
        }
        let far = v2((l - LAMP.x) * (1.0 / 1.5), q.y - LAMP.y).length();
        col += s.c[2] * (0.05 * fade(far * (1.0 / 30.0)));
        if far < 6.0 + soft {
            col += s.c[2] * (0.14 * smoothstep(6.0 + soft, 6.0 - 0.6 * soft, far));
            lit += s.c[2].mix(s3(1.0), 0.5) * (0.42 * smoothstep(6.0 + 0.8 * soft, 5.0 - 0.6 * soft, far));
        }
        if down > 0.0 {
            let x = ((f64::from(p.x) + 74.0 * f64::from(self.t)) % 25_600.0) as f32;
            let run = 0.35 + 0.9 * noise(v2(x * 0.11, down * 0.034)) * (0.55 + 0.45 * noise(v2(x * 0.021, down * 0.2 - 2.0 * self.t)));
            let far = run * fade(down * (1.0 / 78.0));
            col = (s.c[0] * 1.2).mix(col, 0.72 * far);
            lit *= 0.62 * far;
        }
        let r = v2(p.x - self.cars[place(self.cars[0] - 0.5 * CAR, 1.0 / CAR, self.cars.len())], p.y - ROAD);
        if r.y > -100.0 {
            let above = v2((r.x + 4.0).abs(), (r.y + 17.0).abs());
            let car = max(into(max(r.x.abs() - 74.0, r.y.abs() - 13.0), 0.6 * soft), into(max(above.x - 40.0 - 0.5 * r.y, above.y - 11.0), 0.6 * soft));
            col = col.mix(s.c[1] * 0.1, 0.96 * car) + s.c[4] * (0.018 * into(max(above.x - 34.0, above.y - 7.0), 0.6 * soft));
            lit *= 1.0 - car;
            let tail = v2((r.x - TAIL.x) * (1.0 / 0.7), r.y - TAIL.y).length();
            let mut red = 0.18 * smoothstep(5.0 + soft, 4.0 - 0.5 * soft, tail) + 0.055 * fade(tail * (1.0 / 20.0));
            if r.y >= 4.0 {
                let far = (r.x - TAIL.x) / (6.0 + 0.07 * r.y);
                red += 0.13 * fade(far * far + r.y * (1.0 / 46.0)) * (0.5 + 0.8 * noise(v2(r.x * 0.3, r.y * 0.16 - 3.0 * self.t)));
            }
            col += RED * red;
            lit += RED * (0.5 * smoothstep(5.0 + 0.8 * soft, 4.0 - 0.5 * soft, tail));
        }
        (col, lit)
    }
}

/// How much of a shop's light is seen past the things in its window, by how
/// much of them there is and how far above the middle of the pane.
#[inline(always)]
fn past(goods: f32, ey: f32) -> f32 {
    let t = clamp(goods + (ey + 6.0) * (0.017 * 2.5), 0.0, 1.0);
    1.0 - 0.7 * t * t * (3.0 - 2.0 * t)
}

/// The glow of a lamppost's lamp.
#[inline(always)]
fn lamp(at: V2, post: f32) -> f32 {
    0.05 * fade(v2((at.x - post - LAMP.x) * (1.0 / 1.5), at.y - LAMP.y).length() * (1.0 / 30.0))
}

impl Shop {
    /// How much there is in the way of its light in its window at a place
    /// across: nothing up to nought, and it all from one.
    #[inline(always)]
    fn goods(&self, at: f32) -> f32 {
        let at = max(at + 0.5 * SHOP, 0.0);
        let n = (at as usize).min(self.goods.len() - 2);
        mix(self.goods[n], self.goods[n + 1], at - n as f32)
    }

    /// The glow of its signs. (Within them, as at the tube itself.)
    fn glow(&self, p: V2) -> V3 {
        let sign = self.sign * (SIGN_GLOW.x * glow(tube(p - v2(self.sign_x, SIGN), v2(self.halves.x, 6.0)), SIGN_GLOW.y));
        self.hung.map_or(sign, |hung| sign + hung * (HUNG_GLOW.x * glow(tube(p - v2(self.x + self.wide + 17.0, HUNG), v2(5.0, 40.0)), HUNG_GLOW.y)))
    }

    /// The rest of it.
    fn paint(&self, street: &mut Strip, own: &Range<usize>, goods: &[f32], soft: f32) {
        let within = |street: &Strip, from: f32, to: f32| {
            let pixels = street.within(from, to);
            pixels.start.clamp(own.start, own.end)..pixels.end.clamp(own.start, own.end)
        };
        let ey = street.y - PANE.y;
        let tall = ey.abs() - PANE.x;
        if let Some(warm) = self.warm.filter(|_| tall < soft) {
            let tall = into(tall, soft);
            let warm = warm * (0.62 + 0.38 * smoothstep(50.0, -50.0, ey));
            let (x, wide) = (self.x, self.wide);
            let pane = within(street, x - wide - soft, x + wide + soft);
            // What the bars leave, and the edges at both sides.
            let mut left = vec![tall; pane.len()];
            for side in [within(street, x - wide - soft, x - wide + soft), within(street, x + wide - soft, x + wide + soft)] {
                for i in side {
                    left[i - pane.start] = min(tall, into((street.at(i) - x).abs() - wide, soft));
                }
            }
            let reach = 0.6 * soft + 2.2;
            for bar in [-88.0, -44.0, 0.0, 44.0, 88.0].map(|bar| x + bar) {
                let bars = street.within(bar - reach, bar + reach);
                for i in bars.start.clamp(pane.start, pane.end)..bars.end.clamp(pane.start, pane.end) {
                    left[i - pane.start] *= 1.0 - 0.7 * smoothstep(reach, reach - 2.2, (street.at(i) - bar).abs());
                }
            }
            for (((col, spark), left), goods) in street.col[pane.clone()].iter_mut().zip(&mut street.spark[pane.clone()]).zip(&left).zip(&goods[pane]) {
                *spark = warm * (left * past(*goods, ey));
                *col += *spark;
            }
        }
        let spread = 1.0 / (0.55 * soft * soft + 1.0);
        let letters = 0.4 * soft + 0.6;
        let y = street.y - SIGN;
        light(street, own, v2(self.sign_x, y), v2(self.halves.x, 6.0), self.sign, 0.3, SIGN_GLOW, spread);
        if y.abs() - 2.2 < letters {
            let half = self.halves.y + letters;
            for i in within(street, self.sign_x - half, self.sign_x + half) {
                let x = street.at(i) - self.sign_x;
                if fract(x * (1.0 / 8.7) + self.letters) >= 0.3 {
                    let word = into(max(x.abs() - self.halves.y, y.abs() - 2.2), letters);
                    street.col[i] += self.sign * (0.09 * word);
                    street.spark[i] += self.sign * (0.22 * word);
                }
            }
        }
        let Some(hung) = self.hung else { return };
        let (x, y) = (self.x + self.wide + 17.0, street.y - HUNG);
        light(street, own, v2(x, y), v2(5.0, 40.0), hung, 0.28, HUNG_GLOW, spread);
        let mark = ((fract(y / 15.0) - 0.5) * 15.0).abs() - 3.8;
        if y.abs() <= 38.0 && mark < letters {
            for i in within(street, x - 3.4 - letters, x + 3.4 + letters) {
                let marks = into(max((street.at(i) - x).abs() - 3.4, mark), letters);
                street.col[i] += hung * (0.09 * marks);
                street.spark[i] += hung * (0.24 * marks);
            }
        }
    }
}

/// The tube of light round a board, whose middle is at a place across and so
/// far above the row, less its glow.
#[expect(clippy::too_many_arguments)]
fn light(street: &mut Strip, own: &Range<usize>, middle: V2, half: V2, color: V3, dazzles: f32, glows: V2, spread: f32) {
    let reach = 3.0 + (7.0 / spread).sqrt();
    let dy = middle.y.abs() - half.y;
    if dy >= reach {
        return;
    }
    let much = |far: f32| {
        let neon = fade(far * far * spread);
        (0.1 * neon + if far < 0.0 { glows.x * (fade(-far / glows.y) - 1.0) } else { 0.0 }, dazzles * neon)
    };
    let within = |street: &Strip, half: f32| {
        let pixels = street.within(middle.x - half, middle.x + half);
        pixels.start.clamp(own.start, own.end)..pixels.end.clamp(own.start, own.end)
    };
    // Over the middle of the board, it is as far everywhere; near its ends it
    // is not.
    let (all, flat) = (within(street, half.x + reach), within(street, half.x + min(dy, 0.0)));
    let (seen, shines) = much(dy - 3.0);
    let (seen, shines) = (color * seen, color * shines);
    street.col[flat.clone()].iter_mut().zip(&mut street.spark[flat.clone()]).for_each(|(col, spark)| (*col, *spark) = (*col + seen, *spark + shines));
    for i in (all.start..flat.start).chain(flat.end..all.end) {
        let (seen, shines) = much(tube(v2(street.at(i) - middle.x, middle.y), half));
        street.col[i] += color * seen;
        street.spark[i] += color * shines;
    }
}

impl Walker {
    /// Somebody walking home, or waiting, dark against the glass under an
    /// umbrella: how much of what is behind they hide.
    fn man(f: V2, soft: f32) -> f32 {
        let body = into(max(f.x.abs() - 6.4 - 0.06 * f.y, (f.y + 21.5).abs() - 22.0), 0.45 * soft);
        let head = into(v2(f.x, f.y + 45.5).length() - 5.0, 0.45 * soft);
        let dome = max(((f - v2(1.0, -46.0)) / v2(1.2, 0.95)).length() - 17.0, f.y + 48.5);
        max(max(body, head), into(dome, 0.5 * soft))
    }
}

// --- the window --------------------------------------------------------------

/// What a pixel sees through a drop: how much of it, where in the drop it is,
/// and how large that one is.
struct Lens {
    i: usize,
    over: f32,
    n: V2,
    size: f32,
}

/// The lenses of a row. A pixel that several drops cover has the one that
/// covers the most of it.
struct Lenses {
    all: Vec<Lens>,
    /// Which of them each pixel has, counted from one. Zero is none.
    at: Vec<u16>,
}

impl Lenses {
    fn new(many: usize) -> Lenses {
        // With room from the start for what most rows have. (A list that grows
        // is moved each time.)
        Lenses { all: Vec::with_capacity(many / 8), at: vec![0; many] }
    }

    #[inline(always)]
    fn put(&mut self, lens: Lens) {
        let at = &mut self.at[lens.i];
        if *at > 0 {
            let had = &mut self.all[usize::from(*at) - 1];
            if lens.over > had.over {
                *had = lens;
            }
        } else if lens.over > 0.0 {
            self.all.push(lens);
            *at = self.all.len() as u16;
        }
    }
}

/// The sine of what is not less than nothing, near enough for a ripple.
#[inline(always)]
fn wave(x: f32) -> f32 {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|n| ((n as f32 + 0.5) * TAU / 256.0).sin()))[(x * (256.0 / TAU)) as usize & 255]
}

impl Drop {
    /// What it does to a row: its thread to `water`, which is how much of a
    /// thread there is and how far to the side it shows what is there.
    fn row(&self, strip: &Strip, lean: f32, water: &mut [V2], lenses: &mut Lenses) {
        let (x, down) = (self.u - lean, strip.y - self.y);
        // Long, and narrower above than below.
        let (tall, reach) = (down * if down < 0.0 { 0.55 } else { 0.85 }, self.size + 0.3);
        if tall.abs() < reach {
            let narrow = 1.0 + 0.34 * clamp(-down / self.size, 0.0, 1.6);
            let half = (reach * reach - tall * tall).sqrt() / narrow;
            for i in strip.within(x - half, x + half) {
                let across = strip.at(i) - x;
                let over = smoothstep(reach, self.size - 0.8, v2(across * narrow, tall).length());
                lenses.put(Lens { i, over, n: v2(across, down * 0.7) * (1.0 / self.size), size: self.size });
            }
        }
        let above = -down;
        if above > 0.0 && above <= self.long {
            let f = self.sheet as f32;
            let half = 0.62 * self.size * (1.0 - above * self.over) * (0.8 + 0.3 * wave(above * 0.23 + self.waves));
            let (much, bends) = (0.35 + 0.16 * f, (2.0 + 2.0 * f) / max(half, 0.6));
            for i in strip.within(x - half - 0.7, x + half + 0.7) {
                let across = strip.at(i) - x;
                let line = smoothstep(half + 0.7, half - 0.7, across.abs());
                water[i] = v2(max(water[i].x, line * much), water[i].y + line * across * bends);
            }
        }
    }
}

/// Spray, too fine to see as drops, sliding too: one in each of some of the
/// cells of a grid.
struct Spray {
    slid: f64,
    low: V2,
    high: V2,
    first: i64,
    rows: Vec<OnceLock<Vec<V2>>>,
}

impl Spray {
    fn new(slid: f64, low: V2, high: V2) -> Spray {
        let row = |y: f32| ((f64::from(y) - slid) / f64::from(SPRAY)).floor() as i64;
        Spray { slid, low, high, first: row(low.y), rows: (row(low.y)..=row(high.y)).map(|_| OnceLock::new()).collect() }
    }

    /// Where each is that a row at such a height comes near, in cells, and how
    /// far down the row is in them.
    fn row(&self, y: f32) -> (&[V2], f32) {
        let down = (f64::from(y) - self.slid) / f64::from(SPRAY);
        let row = down.floor();
        let all = self.rows[(row as i64 - self.first) as usize].get_or_init(|| {
            let top = (row * f64::from(SPRAY) + self.slid) as f32;
            let cell = |x: f32, y: f32| floor((x + 0.3 * y) / SPRAY) as i32;
            (cell(self.low.x, top)..=cell(self.high.x, top + SPRAY))
                .map(|x| v2(x as f32, row as f32))
                .filter(|cell| hash2(*cell + 9.0) >= 0.45)
                .map(|cell| hash22(cell) * 0.5 + 0.25 + v2(cell.x, 0.0))
                .collect()
        });
        (all, (down - row) as f32)
    }
}

// --- a row -------------------------------------------------------------------

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let (y, many, more) = (row.y, row.rgba.len() / 4, frame.more);
    let street = frame.row(s, row.x + frame.aside.x - row.step * more as f32, y + frame.aside.y, row.step, many + 2 * more);
    let own = more..more + many;
    let mut strip = Strip { y, x: row.x, step: row.step, over: 1.0 / row.step, many, col: street.col[own.clone()].to_vec(), spark: street.spark[own].to_vec() };
    // The rain on the glass. In the thread after a drop, what is there is
    // seen to the side of where it is.
    let mut water = vec![V2::default(); many];
    let mut lenses = Lenses::new(many);
    let leans: [f32; 4] = std::array::from_fn(|sheet| lean(sheet, y));
    for drop in frame.bands.at(y).iter().map(|n| &frame.drops[*n as usize]) {
        drop.row(&strip, leans[drop.sheet], &mut water, &mut lenses);
    }
    for (i, V2 { x: thread, y: bend }) in water.iter().enumerate() {
        if thread.to_bits() != 0 {
            let at = clamp((i + more) as f32 + 2.6 * bend * strip.over, 0.0, (many + 2 * more - 2) as f32);
            let (n, part) = (at as usize, fract(at));
            strip.col[i] = street.col[n].mix(street.col[n + 1], part);
            strip.spark[i] = street.spark[n].mix(street.spark[n + 1], part) * (1.0 + (0.5 / 0.92) * thread);
        }
    }
    // Spray takes the light, and spreads it.
    let (spray, down) = frame.spray.row(y);
    let (lean, faint) = (0.3 * y, s.c[1] * (0.05 * 0.4));
    for cell in spray {
        let dy = down - cell.y;
        let left = 0.32 * 0.32 - dy * dy;
        if left > 0.0 {
            let (half, first) = (left.sqrt(), floor(cell.x));
            for i in strip.within(max(cell.x - half, first) * SPRAY - lean, min(cell.x + half, first + 1.0) * SPRAY - lean) {
                let dx = (strip.at(i) + lean) * (1.0 / SPRAY) - cell.x;
                let fine = smoothstep(0.32, 0.1, (dx * dx + dy * dy).sqrt());
                let thread = water[i].x;
                strip.spark[i] *= 1.0 + fine * if thread.to_bits() == 0 { 0.5 / 0.92 } else { 0.5 / (0.92 + 0.5 * thread) };
                strip.col[i] = strip.col[i] * (1.0 + 0.04 * fine) + faint * fine;
            }
        }
    }
    // A drop is a lens: the street in it, small and the wrong way up, dark at
    // the brim, with a glint.
    for Lens { i, over, n, size } in lenses.all {
        let l = min(n.length(), 1.0);
        let (seen, hot) = frame.street(s, v2(strip.at(i) + frame.aside.x - n.x * (60.0 + 11.0 * size), 236.0 - n.y * 150.0), SOFT_DROP);
        let (col, lit) = (&mut strip.col[i], &mut strip.spark[i]);
        *col = col.mix(seen * (1.5 * (1.0 - 0.6 * smoothstep(0.6, 1.0, l))) + s.c[1] * 0.03, over);
        // (What shines is made 0.92 of what it is at the end.)
        let glint = v3(0.9, 0.95, 1.0) * (0.6 * smoothstep(0.34, 0.1, (n - v2(-0.3, -0.42)).length()) * smoothstep(1.4, 3.4, size));
        let brim = s.c[3] * (0.1 * smoothstep(0.55, 0.95, l) * smoothstep(0.1, 0.9, n.y));
        *lit = lit.mix((hot * (1.15 * (1.0 - 0.6 * smoothstep(0.7, 1.0, l))) + glint + brim) * (1.0 / 0.92), over);
    }
    // The foot of the window, dark, and one light from the dash lying along
    // it.
    if y > 419.0 {
        let color = s.c[0] * 0.7 + s.c[3] * (0.014 * (-(y - 434.0).abs() / 3.0).fexp());
        for ((col, spark), up) in strip.col.iter_mut().zip(&mut strip.spark).zip(&frame.foot) {
            let k = smoothstep(428.0, 436.0, y + up);
            *col = col.mix(color, k);
            *spark *= 1.0 - k;
        }
    }
    along::times(&mut strip.col, &frame.seen);
    along::times(&mut strip.spark, &frame.shines);
    strip.finish(s, row);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where drops lie over one another, the one that covers the most of a
    /// pixel is seen there, whichever came first, and no other. Of two that
    /// cover it alike, it is the first.
    #[test]
    fn a_pixel_has_one_lens() {
        let mut lenses = Lenses::new(6);
        for (size, i, over) in [(1.0, 2, 0.2), (1.0, 3, 0.5), (1.0, 4, 0.0), (2.0, 2, 0.7), (2.0, 3, 0.1), (2.0, 5, 1.0), (3.0, 2, 0.6), (3.0, 5, 1.0)] {
            lenses.put(Lens { i, over, n: V2::default(), size });
        }
        let has: Vec<_> = lenses.all.iter().map(|lens| (lens.i, lens.over, lens.size)).collect();
        assert_eq!(has, [(2, 0.7, 2.0), (3, 0.5, 1.0), (5, 1.0, 2.0)]);
    }
}
