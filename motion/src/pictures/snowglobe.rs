// SPDX-License-Identifier: AGPL-3.0-only

//! Snow Globe: a village at night with the snow coming down on it: every
//! window lit, smoke going up from the chimneys, and flakes from right
//! against the glass to far off over the hill. Turn the wheel and it swirls,
//! as it would if the whole of it were a globe that had been picked up.
//!
//! Sonora works out every fir, house, and flake near a point. Here each row
//! paints those it crosses, from the back of the picture to the front, eight
//! points at a time (../../lanes/snowglobe.c). Where the land is and what
//! stands on it stays for as long as the wheel does, and what goes on there
//! (clouds, smoke, the light in the windows) goes slowly: a frame paints a
//! quarter of its rows again, and keeps the others. The flakes are laid out
//! once a frame, each where the stirred air has it by then, and only the
//! points they cover are finished again.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::along;
use crate::eights::snowglobe::{Finish, Needles, Paint, Points, Slope, Smoke, Walls};
use crate::eights::{self, ALL_NOISE, Even, Turns, part14};
use crate::glsl::*;
use crate::kept::Once;
use crate::paint::{Bands, Strip};
use crate::whole::Before;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const MOON: V2 = v2(604.0, 74.0);
/// How far apart the places are that what is soft is given at, in points.
const APART: usize = 8;

/// How high a hill is, this far across: the far one, the middle one, and the
/// near one.
fn hill(x: f32, k: usize) -> f32 {
    match k {
        0 => 262.0 - 46.0 * (x * 0.006_1 + 0.6).fsin() - 20.0 * (x * 0.013_7 + 2.0).fsin(),
        1 => 318.0 + 21.0 * (x * 0.007_1 + 2.2).fsin() + 8.0 * (x * 0.019).fsin(),
        _ => 384.0 + 17.0 * (x * 0.008_3 + 0.4).fsin() + 6.0 * (x * 0.024 + 1.0).fsin(),
    }
}

struct Frame {
    inks: Inks,
    /// How much more light a new song brings, and how much of it is taken
    /// from what is under a list.
    more: f32,
    hush: f32,
    /// What the wheel and those two move, and whether that is where it was a
    /// frame ago.
    moved: f32,
    still: bool,
    /// Everything else, once it is known how the rows lie.
    parts: Before<Part, 3>,
}

enum Part {
    Snow(Snow),
    Sky(Arc<Sky>),
    Land(Arc<Land>),
}

pub fn prepare(s: &Stage) -> Prep {
    static WAS: AtomicU32 = AtomicU32::new(0);
    let (more, hush) = (1.0 + 0.2 * s.mv[3], 0.35 * (1.0 - s.page[0]));
    let moved = s.pan.y + 3.7 * s.pan.x + 100.0 * (more + hush);
    let still = WAS.swap(moved.to_bits(), Relaxed) == moved.to_bits();
    prepared(Frame { inks: Inks::new(s), more, hush, moved, still, parts: Before::new() })
}

/// The colors things are painted in, by 16384ths.
type Ink = [i16; 3];
struct Inks {
    /// The hills, and on each the firs, the snow on those, and that on roofs.
    hills: [Slope; 3],
    firs: [[Ink; 2]; 3],
    roofs: [Ink; 3],
    /// What a window shines on, and what is behind its panes.
    lamp: Ink,
    dim: Ink,
    moon: Ink,
    smoke: Ink,
    glint: Ink,
    /// What a flake is, and how it shines, by how near it is.
    flake: Ink,
    shine: [Ink; 5],
}

/// How light the snow on a hill is, of how light it can be.
fn shade(i: usize) -> f32 {
    0.3 + 0.2 * i as f32
}

impl Inks {
    fn new(s: &Stage) -> Inks {
        let c = &s.c;
        Inks {
            hills: std::array::from_fn(|i| {
                let light = 0.4 + 0.1 * i as f32;
                let more = (c[2] - c[1]) * light;
                Slope { dark: part14(c[1] * light + more * shade(i)), more: part14(more), top: part14(c[2]), behind: part14(c[4]) }
            }),
            firs: std::array::from_fn(|i| [part14(c[4] * (0.5 + 0.3 * i as f32)), part14(c[1].mix(c[2], shade(i)) * 0.52)]),
            roofs: std::array::from_fn(|i| part14(c[1].mix(c[2], shade(i) + 0.1) * 0.6)),
            lamp: part14(c[3]),
            dim: part14(c[3] * 0.3),
            moon: part14(c[2]),
            smoke: part14(c[2] * 0.2),
            glint: part14(c[5]),
            flake: part14(c[2] * 0.14),
            shine: std::array::from_fn(|k| part14(c[5] * v3(0.8, 0.88, 1.0) * (strong(k) * (0.24 - 0.022 * k as f32)))),
        }
    }
}

/// How the rows lie: where the first point is across, how far on the next is,
/// how many there are, and how many rows.
#[derive(Clone, Copy, PartialEq)]
struct Lie {
    x: f32,
    step: f32,
    many: usize,
    rows: usize,
}

impl Lie {
    fn of(row: &Row) -> Lie {
        Lie { x: row.x, step: row.step, many: row.rgba.len() / 4, rows: (H / row.step).round() as usize }
    }

    /// Where a point is across, and a row down.
    fn across(&self, i: usize) -> f32 {
        self.x + i as f32 * self.step
    }
    fn down(&self, n: usize) -> f32 {
        (n as f32 + 0.5) * self.step
    }

    /// How many places across, and rows of them, what is soft is given at.
    fn places(&self) -> (usize, usize) {
        ((Paint::wide(self.many).next_multiple_of(64) / APART + 1).next_multiple_of(8), (self.rows - 1) / APART + 2)
    }

    /// What each point has of its light besides all of it, and of what is
    /// apart from that, in 32768ths: nothing, if it has all.
    fn keep(&self, more: f32, hush: f32) -> Option<Vec<i16>> {
        (more != 1.0 || hush > 0.0).then(|| {
            let wide = Paint::wide(self.many);
            let part = |v: f32| (v * 32768.0) as i16;
            let mut keep = vec![0; 2 * wide];
            for i in 0..wide {
                let k = 1.0 - hush * smoothstep(340.0, 470.0, self.across(i));
                (keep[i], keep[wide + i]) = (part(more * k - 1.0), part(k - 1.0));
            }
            keep
        })
    }
}

/// How long a row of the village lasts, in seconds.
const LASTS: f32 = 0.2;

/// A row of it as it was when it was painted, without the flakes.
struct Village {
    paint: Paint,
    shown: Vec<u8>,
}

pub fn row(s: &Stage, row: &mut Row) {
    static VILLAGE: Turns<Village> = Turns::new();
    let lie = Lie::of(row);
    let Frame { inks, moved, still, parts, .. } = s.prepared::<Frame>();
    let [Part::Snow(snow), Part::Sky(sky), Part::Land(land)] = parts.all(|n| match n {
        0 => Part::Snow(Snow::new(s, &lie)),
        1 => Part::Sky(Sky::of(s, &lie)),
        _ => Part::Land(Land::of(s, &lie)),
    }) else {
        unreachable!("each part is what it was asked for");
    };
    let strip = Strip::place(row);
    let paint = || {
        let n = (strip.y / strip.step) as usize;
        let mut paint = sky.row(inks, n, &strip);
        for (i, hill) in land.0.iter().enumerate() {
            hill.row(s, inks, i, n, &strip, &mut paint);
        }
        paint
    };
    let keep = snow.keep.as_deref();
    if *still {
        // (Kept rows are written all over the memory, which takes longer than
        // painting them: so only once they last.)
        let (x, y, step) = (row.x, row.y, row.step);
        let village = VILLAGE.get(s, row, LASTS, (*moved, 1e-3), || {
            let (mut paint, mut shown) = (paint(), vec![255; 4 * lie.many]);
            paint.show(s, keep, &mut Row { y, x, step, rgba: &mut shown });
            Village { paint, shown }
        });
        row.rgba.copy_from_slice(&village.shown);
        snow.row(s, inks, &strip, &village.paint, row.rgba);
    } else {
        let mut paint = paint();
        paint.show(s, keep, row);
        snow.row(s, inks, &strip, &paint, row.rgba);
    }
}

// --- the sky -----------------------------------------------------------------

/// The sky, light with snow, and the moon somewhere behind it.
struct Sky {
    places: usize,
    light: Vec<i16>,
    cloud: Vec<f32>,
}

impl Sky {
    /// As it was at some moment not long ago: clouds go slowly.
    fn of(s: &Stage, lie: &Lie) -> Arc<Sky> {
        static KEPT: Once<(Lie, i32, f32, [V3; 3]), Sky> = Once::new();
        KEPT.get((*lie, (s.time / LASTS) as i32, s.seed, [s.c[0], s.c[1], s.c[2]]), || Sky::new(s, lie))
    }

    fn new(s: &Stage, lie: &Lie) -> Sky {
        let (places, high) = lie.places();
        let apart = APART as f32 * lie.step;
        let own = s.own(1.0);
        let (mut light, mut cloud, mut moon) = (vec![0; 3 * places * high], vec![0.0; places * high], vec![0.0; places]);
        for (j, (light, cloud)) in light.chunks_mut(3 * places).zip(cloud.chunks_mut(places)).enumerate() {
            let y = lie.down(j * APART);
            along::soft(3, v2(lie.x * 0.004_2 + s.time * 0.012, y * 0.007_5) + own, v2(apart * 0.004_2, 0.0), cloud);
            along::far(v2((lie.x - MOON.x) / 1.25, y - MOON.y), v2(apart / 1.25, 0.0), &mut moon);
            moon.iter_mut().for_each(|far| *far *= -1.0 / 92.0);
            along::exp(&mut moon);
            let ground = 0.19 + 0.5 * smoothstep(-40.0, 330.0, y);
            for (i, (cloud, moon)) in cloud.iter().zip(&moon).enumerate() {
                let here = part14(s.c[0].mix(s.c[1], ground + 0.26 * cloud) + s.c[2] * (0.11 * moon * (0.7 + 0.6 * cloud)));
                (light[i], light[places + i], light[2 * places + i]) = (here[0], here[1], here[2]);
            }
        }
        Sky { places, light, cloud }
    }

    fn row(&self, inks: &Inks, n: usize, strip: &Strip) -> Paint {
        let (above, on) = (n / APART, n % APART);
        let mut paint = Paint::sky(strip.many, &self.light[above * 3 * self.places..][..6 * self.places], on * 32768 / APART);
        let down = strip.y - MOON.y;
        let half = 23.0 * 23.0 - down * down;
        if half > 0.0 {
            let (upper, lower) = self.cloud[above * self.places..][..2 * self.places].split_at(self.places);
            let part = |i: usize| (i % APART) as f32 / APART as f32;
            let cloud = |i: usize| upper[i].mixed(lower[i], part(on));
            for i in strip.within(MOON.x - half.sqrt(), MOON.x + half.sqrt()) {
                let cloud = cloud(i / APART).mixed(cloud(i / APART + 1), part(i));
                let much = 0.16 * smoothstep(23.0, 19.0, v2(strip.at(i) - MOON.x, down).length()) * (0.5 + 0.5 * cloud);
                paint.change(i, |point| point.shine(inks.moon, (much * 32768.0) as i32));
            }
        }
        paint
    }
}

trait Mixed {
    fn mixed(self, o: f32, t: f32) -> f32;
}
impl Mixed for f32 {
    fn mixed(self, o: f32, t: f32) -> f32 {
        self + (o - self) * t
    }
}

// --- the hills ---------------------------------------------------------------

struct Fir {
    at: V2,
    tall: f32,
}

struct House {
    /// The middle of its foot, and how large it is drawn.
    at: V2,
    size: f32,
    /// Half its width, how high its eaves are, and its number.
    wide: f32,
    tall: f32,
    k: f32,
    h: V2,
    /// Which windows have light in them, on the left and on the right, a bit
    /// for each floor.
    lit: [u8; 2],
}

/// A point of light on the snow: which point of its row, and how bright at the
/// most, in 32768ths.
struct Glint {
    at: u16,
    much: i16,
}

struct Hill {
    /// From the screen to where the hill and what is on it are.
    slid: V2,
    firs: Vec<Fir>,
    houses: Vec<House>,
    /// How far down its line is at each point, in 64ths, and where it is
    /// highest and lowest in each eight of them.
    line: Vec<i16>,
    ends: Vec<[i16; 2]>,
    /// The light about its windows, at so many places across.
    glow: Vec<i16>,
    places: usize,
    /// Its points of light, and where those of each row begin.
    glints: Vec<Glint>,
    rows: Vec<u32>,
}

/// What stays where it is for as long as the wheel does.
struct Land([Hill; 3]);

impl Land {
    fn of(s: &Stage, lie: &Lie) -> Arc<Land> {
        static KEPT: Once<(Lie, f32, V2), Land> = Once::new();
        let day = floor(s.seed);
        KEPT.get((*lie, day, s.pan), || Land::new(s, lie, day))
    }

    fn new(s: &Stage, lie: &Lie, day: f32) -> Land {
        let wide = Paint::wide(lie.many);
        let slid = |i: usize| (0.15 + 0.3 * i as f32) * s.pan * v2(1.0, 0.35);
        let lines: [Vec<i16>; 3] = std::array::from_fn(|i| {
            let slid = slid(i);
            (0..wide).map(|n| ((hill(lie.across(n) + slid.x, i) - slid.y) * 64.0) as i16).collect()
        });
        Land(std::array::from_fn(|i| {
            let k = i as f32;
            let slid = slid(i);
            let along = |gap: f32| ((lie.x + slid.x) / gap).floor() as i32 - 1..=((lie.across(lie.many) + slid.x) / gap).floor() as i32 + 1;
            // The firs along the top of it.
            let gap = 34.0 + 15.0 * k;
            let firs = along(gap)
                .filter_map(|m| {
                    let m = m as f32;
                    let h = hash22(v2(m + 60.0, k * 9.0 + 4.0 + day));
                    let x = (m + 0.5 + 0.5 * (h.y - 0.5)) * gap;
                    (h.x >= 0.42).then(|| Fir { at: v2(x, hill(x, i) + 3.0), tall: (24.0 + 13.0 * k) * (0.75 + 0.6 * h.y) })
                })
                .collect();
            // The houses, along the two nearer hills.
            let lot = 96.0 + 30.0 * k;
            let size = 0.72 + 0.34 * k;
            let houses: Vec<House> = if i == 0 { 0..=-1 } else { along(lot) }
                .filter_map(|m| {
                    let m = m as f32;
                    let h = hash22(v2(m + 20.0, k * 5.0 + 2.0 + day));
                    let x = (m + 0.5 + 0.36 * (h.y - 0.5)) * lot;
                    let number = m + 11.0 * k;
                    let lit = [0.0, 7.0].map(|side| (0..3).filter(|floor| hash2(v2(*floor as f32 + side, number + 3.0 + day)) >= 0.24).map(|floor| 1 << floor).sum());
                    (h.x >= 0.2).then(|| House { at: v2(x, hill(x, i)), size, wide: 17.0 + 8.0 * h.y, tall: if h.x > 0.7 { 42.0 } else { 23.0 }, k: number, h, lit })
                })
                .collect();
            let (places, high) = lie.places();
            let mut glow = vec![0.0; if houses.is_empty() { 0 } else { places * high }];
            for house in &houses {
                house.glow(lie, slid, places, &mut glow);
            }
            let (glints, rows) = glints(lie, k, slid, &lines[i], lines.get(i + 1));
            let ends = lines[i].chunks(8).map(|line| line.iter().fold([i16::MAX, i16::MIN], |[low, high], v| [low.min(*v), high.max(*v)])).collect();
            Hill { slid, firs, houses, line: lines[i].clone(), ends, glow: glow.into_iter().map(|glow: f32| min(glow * 0.045 * 32768.0, 32767.0) as i16).collect(), places, glints, rows }
        }))
    }
}

/// The points of light on a hill's snow, but for those behind the `next` hill.
fn glints(lie: &Lie, k: f32, slid: V2, line: &[i16], next: Option<&Vec<i16>>) -> (Vec<Glint>, Vec<u32>) {
    const CELL: f32 = 7.0;
    const REACH: f32 = 0.17 * CELL;
    let mut all: Vec<(u32, Glint)> = Vec::new();
    let cells = |from: f32, to: f32| floor(from / CELL) as i32..=floor(to / CELL) as i32;
    let point = |x: f32| ((x - lie.x) / lie.step).clamp(0.0, lie.many as f32 - 1.0) as usize;
    for down in cells(slid.y, H + slid.y) {
        let top = down as f32 * CELL - slid.y;
        for x in cells(lie.x + slid.x, lie.across(lie.many) + slid.x) {
            // (A line goes up or down by less than the width of a cell in it.)
            let middle = point((x as f32 + 0.5) * CELL - slid.x);
            let behind = next.is_some_and(|next| top > f32::from(next[middle]) / 64.0 + CELL);
            if top + 2.0 * CELL < f32::from(line[middle]) / 64.0 || behind {
                continue;
            }
            let c = v2(x as f32, down as f32);
            if hash2(c) < 0.86 {
                continue;
            }
            let at = (c + 0.2 + 0.6 * hash22(c + 3.0)) * CELL - slid;
            let (from, to) = ((at.y - REACH) / lie.step - 0.5, (at.y + REACH) / lie.step - 0.5);
            for n in max(from + 1.0, 0.0) as usize..=(max(to, -1.0) + 1.0) as usize {
                let y = lie.down(n);
                if n >= lie.rows || (y - at.y).abs() >= REACH {
                    continue;
                }
                for i in point(at.x - REACH)..=point(at.x + REACH) {
                    let within = smoothstep(-0.8, 0.8, y - f32::from(line[i]) / 64.0);
                    let glint = smoothstep(0.17, 0.04, v2(lie.across(i) - at.x, y - at.y).length() / CELL);
                    let much = 0.2 * glint * within * (0.4 + 0.3 * k);
                    if much > 0.0 {
                        all.push((n as u32, Glint { at: i as u16, much: (much * 32768.0) as i16 }));
                    }
                }
            }
        }
    }
    all.sort_by_key(|(n, _)| *n);
    let rows = (0..=lie.rows as u32).map(|n| all.partition_point(|(row, _)| *row < n) as u32).collect();
    (all.into_iter().map(|(_, glint)| glint).collect(), rows)
}

impl Hill {
    fn row(&self, s: &Stage, inks: &Inks, i: usize, n: usize, strip: &Strip, paint: &mut Paint) {
        let y = strip.y + self.slid.y;
        for fir in &self.firs {
            self.fir(inks.firs[i], fir, strip, paint);
        }
        if !self.houses.is_empty() {
            paint.glow(&self.glow[n / APART * self.places..][..2 * self.places], n % APART * 32768 / APART, inks.lamp);
        }
        for house in &self.houses {
            house.row(s, inks, i, self, y, strip, paint);
        }

        // The hill itself: snow, blue in the hollows.
        let mut uneven = vec![0; self.places];
        eights::noise(v2((strip.x + self.slid.x) * 0.012, y * 0.03), v2(APART as f32 * strip.step * 0.012, 0.0), &mut uneven);
        uneven.iter_mut().for_each(|v| *v = (i32::from(*v) * (0.16 * 32768.0 * 32768.0 / ALL_NOISE) as i32 >> 15) as i16);
        paint.snow(&inks.hills[i], &self.line, &self.ends, (strip.y * 64.0) as i16, &uneven);
        for glint in &self.glints[self.rows[n] as usize..self.rows[n + 1] as usize] {
            let at = usize::from(glint.at);
            let much = smoothstep(0.5, 0.62, noise(v2(strip.at(at) + self.slid.x, y) * 0.09 + s.time * 0.12));
            if much > 0.0 {
                paint.change(at, |point| point.shine(inks.glint, (f32::from(glint.much) * much) as i32));
            }
        }
    }

    fn fir(&self, [green, white]: [Ink; 2], fir: &Fir, strip: &Strip, paint: &mut Paint) {
        let y = strip.y + self.slid.y;
        let u = (fir.at.y - y) / fir.tall;
        if !(0.0..=1.05).contains(&u) {
            return;
        }
        let tier = fract(u * 4.0);
        let wide = fir.tall * 0.31 * (1.0 - u) * (0.72 + 0.5 * (1.0 - tier));
        let middle = fir.at.x - self.slid.x;
        let points = strip.within(middle - wide - 0.8, middle + wide + 0.8);
        if points.is_empty() {
            return;
        }
        let x = strip.at(points.start);
        let lean = 0.2 / max(wide, 1.0);
        let even = |at: f32, on: f32, parts: f32| Even::new(f64::from(at * parts), f64::from(on * parts));
        paint.fir(
            green,
            white,
            &Needles {
                across: even(x - middle, strip.step, 128.0),
                x: even((x + self.slid.x) * 0.4, strip.step * 0.4, 256.0),
                snow: even(tier - 0.2 - lean * (x - middle), -lean * strip.step, 8192.0),
                y: (y * 0.4 * 256.0) as i32,
                wide: (wide * 128.0) as i32,
                on: Points { from: points.start as i32, many: points.len() as i32 },
            },
        );
    }
}

impl House {
    /// Add the light about its windows.
    fn glow(&self, lie: &Lie, slid: V2, places: usize, all: &mut [f32]) {
        let at = self.at - v2(0.0, 0.5 * self.tall * self.size) - slid;
        let (reach, apart) = (115.0 * self.size, APART as f32 * lie.step);
        let from = |v: f32, first: f32| (((v - first) / apart).ceil().max(0.0)) as usize;
        let (first, last) = (from(at.x - reach, lie.x), from(at.x + reach, lie.x).min(places));
        if first >= last {
            return;
        }
        let mut far = vec![0.0; last - first];
        for (j, row) in all.chunks_mut(places).enumerate().skip(from(at.y - reach, lie.down(0))) {
            let down = lie.down(j * APART) - at.y;
            if down > reach {
                break;
            }
            along::far(v2(lie.x + first as f32 * apart - at.x, down), v2(apart, 0.0), &mut far);
            far.iter_mut().for_each(|far| *far *= -1.0 / (22.0 * self.size));
            along::exp(&mut far);
            row[first..last].iter_mut().zip(&far).for_each(|(glow, far)| *glow += max(far - 0.005, 0.0));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, s: &Stage, inks: &Inks, i: usize, hill: &Hill, y: f32, strip: &Strip, paint: &mut Paint) {
        let over = 1.0 / self.size;
        let middle = self.at.x - hill.slid.x;
        let down = (y - self.at.y) * over;
        let (w, h) = (self.wide, self.tall);
        self.smoke(s, inks, middle, over, down, strip, paint);

        // How much of it is here, its windows, and the snow on it.
        let pitch = w * 0.95;
        if down < 6.7 && down > -(h + pitch + 6.0) {
            let reach = (w + 7.4) * self.size;
            let points = strip.within(middle - reach, middle + reach);
            if !points.is_empty() {
                self.walls(s, inks, i, middle, over, down, points, strip, paint);
            }
        }

        // The light from its windows on the snow before it.
        let g = (down - 9.0 * over) * (1.0 / 9.0);
        if g.abs() < 2.5 {
            let reach = 2.5 * 27.0 * self.size;
            let points = strip.within(middle - reach, middle + reach);
            if !points.is_empty() {
                let part = |v: f32| f64::from(v * over * (4096.0 / 27.0));
                let on = Points { from: points.start as i32, many: points.len() as i32 };
                paint.spill(part14(s.c[3] * (0.05 * (-g * g).fexp())), Even::new(part(strip.at(points.start) - middle), part(strip.step)), &hill.line, (strip.y * 64.0) as i16, on);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walls(&self, s: &Stage, inks: &Inks, i: usize, middle: f32, over: f32, down: f32, points: std::ops::Range<usize>, strip: &Strip, paint: &mut Paint) {
        let (w, h, pitch) = (self.wide, self.tall, self.wide * 0.95);
        let units = |v: f32| (v * 128.0) as i16;
        let x = (strip.at(points.start) - middle) * over;
        let on = strip.step * over;
        // Windows in twos, one of them a door on the ground, and a small
        // one under the roof.
        let level = floor(-down * (1.0 / 21.0));
        let pane = (-down - 21.0 * level - 12.0).abs();
        let windows = down > -h + 3.0 && down < -4.0 && pane < 5.9;
        let lit = self.lit.map(|lit| if windows && lit >> level as i32 & 1 == 1 { -1 } else { 0 });
        let high = down + h;
        let attic = high + 0.3 * pitch;
        let lamp = if lit != [0, 0] || attic.abs() < 3.4 { part14(s.c[3] * (0.5 + 0.06 * (s.time * 1.3 + 9.0 * self.h.x).fsin())) } else { [0; 3] };
        paint.house(&Walls {
            across: Even::new(f64::from(x) * 128.0, f64::from(on) * 128.0),
            waves: Even::new(f64::from(x * 0.5 + self.k) * (65536.0 / std::f64::consts::TAU), f64::from(on * 0.5) * (65536.0 / std::f64::consts::TAU)),
            wall: part14(s.c[4] * 0.8 + s.c[3] * (0.012 * smoothstep(-h, 0.0, down))),
            white: inks.roofs[i],
            dim: inks.dim,
            lamp,
            wide: units(w),
            foot: units(max(-high, down - 6.0)),
            roof: units((pitch + 5.0 + high) * 0.72),
            high: units(high),
            chimney: units(0.5 * w),
            stack: units(max(high, -high - pitch * 0.94)),
            cap: units((high + pitch * 0.94).abs() - 2.0),
            snowy: i16::from(high < 0.7),
            side: units(0.48 * w),
            pane: units(pane - 5.2),
            bar: if lit == [0, 0] { 0 } else { (max(smoothstep(0.35, 0.9, pane), 0.35) * 32767.0) as i16 },
            lit,
            from: points.start as i32,
            many: points.len() as i32,
        });
        if attic.abs() < 3.4 {
            for i in strip.within(middle - 3.4 * self.size, middle + 3.4 * self.size) {
                let light = smoothstep(0.7, -0.6, v2((strip.at(i) - middle) * over, attic).length() - 2.7);
                paint.change(i, |point| {
                    point.lay(inks.dim, (light * 32768.0) as i32);
                    point.shine(lamp, (light * 32768.0) as i32);
                });
            }
        }
    }

    /// Its smoke, leaning with the wind.
    #[allow(clippy::too_many_arguments)]
    fn smoke(&self, s: &Stage, inks: &Inks, middle: f32, over: f32, down: f32, strip: &Strip, paint: &mut Paint) {
        let w = self.wide;
        let e = down + self.tall + 0.94 * 0.95 * w;
        if e >= 0.0 || e <= -110.0 {
            return;
        }
        let up = -e * (1.0 / 110.0);
        let bend = 26.0 * up * up + 7.0 * (up * 9.0 - s.time * 0.7 + 5.0 * self.h.x).fsin() * up;
        let wide = 2.6 + 13.0 * up;
        let from = middle + (0.5 * w + bend) * self.size;
        let reach = 2.5 * wide * self.size;
        let points = strip.within(from - reach, from + reach);
        if points.is_empty() {
            return;
        }
        let (x, on) = ((strip.at(points.start) - from) * over, strip.step * over);
        paint.smoke(&Smoke {
            part: Even::new(f64::from(x / wide) * 4096.0, f64::from(on / wide) * 4096.0),
            x: Even::place(f64::from((x + bend) * 0.14), f64::from(on * 0.14)),
            y: ((e * 0.1 + s.time * 1.1) * 256.0) as i32,
            on: Points { from: points.start as i32, many: points.len() as i32 },
            color: inks.smoke,
            strong: (0.75 * (1.0 - up) * smoothstep(0.0, 0.05, up) * 32768.0) as i16,
        });
    }
}

// --- the snow ----------------------------------------------------------------

/// A flake: where it is on the screen, how far off its middle a place is in
/// the air it falls in (`a` xx + 2 `b` xy + `c` yy, squared), how far it goes,
/// how soft its edge is, how far up and down it is seen, and how near it is.
struct Flake {
    at: V2,
    a: f32,
    b: f32,
    c: f32,
    from: f32,
    over: f32,
    high: f32,
    k: usize,
}

/// The snow, five deep, and what each point has of its light (`Lie::keep`).
struct Snow {
    all: Vec<Flake>,
    bands: Bands,
    keep: Option<Vec<i16>>,
}

/// How strong what is so near is.
fn strong(k: usize) -> f32 {
    0.75 - 0.1 * k as f32
}

impl Snow {
    fn new(s: &Stage, lie: &Lie) -> Snow {
        let (t, day) = (s.time, floor(s.seed));
        let mut all = Vec::with_capacity(1500);
        for n in 0..5 {
            let k = n as f32;
            let size = 17.0 + 13.0 * k + 5.0 * k * k;
            let soft = 0.5 + 0.11 * k * k;
            // Stirred, they go round. (A place in the air is where one on the
            // screen would be, were the air still.)
            let slid = (0.2 + 0.32 * k) * s.pan;
            let swirl = s.mv[2] * (26.0 + 16.0 * k);
            let fallen = v2(t * (4.0 + 2.5 * k), -t * (13.0 + 9.0 * k)) + 13.0 * k * size;
            let low = v2(lie.x, 0.0) + slid - swirl + fallen - v2(11.0, 0.0);
            let high = v2(lie.across(lie.many), H) + slid + swirl + fallen + v2(11.0, 0.0);
            for down in floor(low.y / size) as i32..=floor(high.y / size) as i32 {
                for across in floor(low.x / size) as i32..=floor(high.x / size) as i32 {
                    let cell = v2(across as f32, down as f32);
                    let h = hash22(cell + 5.0 * k + day);
                    if h.x < 0.26 {
                        continue;
                    }
                    let from = (0.6 + 0.62 * k) * (0.6 + 0.6 * h.y) + soft;
                    let mut air = (cell + 0.22 + 0.56 * hash22(cell + 41.0)) * size - fallen;
                    let (sway, swaying) = (air.y * 0.011 + t * 0.32 + 2.0 * k).fsin_cos();
                    air.x -= 11.0 * sway;
                    let (at, [lean, lift]) = stirred(air, swirl, t, k);
                    // How the air changes there with a step across and one down.
                    let sway = 0.121 * swaying;
                    let (x, y) = (v2(1.0 + sway * lift, lift), v2(lean + sway, 1.0));
                    let (a, b, c) = (x.dot(x), x.dot(y), y.dot(y));
                    let high = from * (a / max(a * c - b * b, 1e-4)).sqrt();
                    let at = at - slid;
                    if at.y + high > 0.0 && at.y - high < H {
                        all.push(Flake { at, a, b, c, from, over: 0.5 / soft, high, k: n });
                    }
                }
            }
        }
        let bands = Bands::sort(s, 6.0, all.iter().map(|flake| (flake.at.y - flake.high, flake.at.y + flake.high)));
        let Frame { more, hush, .. } = s.prepared::<Frame>();
        Snow { all, bands, keep: lie.keep(*more, *hush) }
    }

    fn row(&self, s: &Stage, inks: &Inks, strip: &Strip, village: &Paint, rgba: &mut [u8]) {
        // The points with flakes on them, and which of those each point is,
        // counted from one.
        let (mut points, mut which) = (Vec::with_capacity(64), vec![0u16; strip.many]);
        for n in self.bands.at(strip.y) {
            let flake = &self.all[*n as usize];
            let y = strip.y - flake.at.y;
            if y.abs() >= flake.high {
                continue;
            }
            // Where the row goes through it.
            let (over, side) = (1.0 / flake.a, flake.b * y);
            let half = (side * side - flake.a * (flake.c * y * y - flake.from * flake.from)) * over * over;
            if half <= 0.0 {
                continue;
            }
            let (middle, half) = (flake.at.x - side * over, half.sqrt());
            for i in strip.within(middle - half, middle + half) {
                let x = strip.at(i) - flake.at.x;
                let far = (x * (flake.a * x + 2.0 * side) + flake.c * y * y).max(0.0).sqrt();
                let v = clamp((flake.from - far) * flake.over, 0.0, 1.0);
                let much = v * v * (3.0 - 2.0 * v) * 32768.0;
                if which[i] == 0 {
                    points.push((i, village.point(i)));
                    which[i] = points.len() as u16;
                }
                let point = &mut points[usize::from(which[i]) - 1].1;
                point.lay(inks.flake, (much * strong(flake.k) * 0.5) as i32);
                point.shine(inks.shine[flake.k], much as i32);
            }
        }
        let finish = Finish::new(s);
        for (i, point) in points {
            let keep = self.keep.as_ref().map_or([0, 0], |keep| [keep[i], keep[keep.len() / 2 + i]]);
            finish.point(&point, keep, &mut rgba[4 * i..][..3]);
        }
    }
}

/// Where stirring the air has taken a place in it, and how much further across
/// one a step further down was, and further down one a step further across.
fn stirred(air: V2, swirl: f32, t: f32, k: f32) -> (V2, [f32; 2]) {
    if swirl == 0.0 {
        return (air, [0.0, 0.0]);
    }
    // (It is known where a place goes, and what is asked is where one came
    // from: guessed at, and mended by how far off that comes out.)
    let mut at = air;
    let (mut lean, mut lift) = (0.0, 0.0);
    for _ in 0..12 {
        let (across, across_on) = ((at.y - 260.0) * 0.012 + t * 0.9 + k).fsin_cos();
        let (down_on, down) = ((at.x - 300.0) * 0.01 - t * 0.8 + 2.0 * k).fsin_cos();
        (lean, lift) = (swirl * 0.012 * across_on, -swirl * 0.01 * down_on);
        let off = at + swirl * v2(across, down) - air;
        let over = 1.0 / max(1.0 - lean * lift, 0.25);
        at -= v2(off.x - lean * off.y, off.y - lift * off.x) * over;
        if off.x.abs() + off.y.abs() < 0.05 {
            break;
        }
    }
    (at, [lean, lift])
}
