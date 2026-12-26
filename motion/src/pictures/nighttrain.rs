// SPDX-License-Identifier: AGPL-3.0-only

//! Night Train: the country at night from a train, under a moon.
//!
//! What lies along the line only slides by, so where each hill, the river,
//! and the near bank begin is worked out for each column once a frame, and
//! which lamps are in sight. The clouds and the light of the moon on them are
//! soft: a row has their color at every fourth pixel and lies evenly between.
//! A row has only what can be seen in it, since the bank hides the hills and
//! the nearer hills those farther off.

use std::ops::Range;
use std::sync::OnceLock;

use crate::along;
use crate::glsl::*;
use crate::paint::{Bands, Strip, fade};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the plain begins.
const LAND: f32 = 292.0;
/// How large the moon is, to the end of its edge.
const MOON: f32 = 22.6;
/// How far apart the stars may be, and how large one is.
const STAR: f32 = 14.0;
/// How far it is from pole to pole.
const SPAN: f32 = 560.0;
/// How far below the edge of a hill it is as dark as it gets.
const DARK: f32 = 40.0;
/// How far down the mist in the glass begins.
const MIST: f32 = 330.0;
/// How far apart the rows are in which what is seen in the glass is worked
/// out.
const DEEP: f32 = 5.0;

struct Star {
    at: V2,
    much: f32,
}

struct Hill {
    /// How far down it begins at each pixel, the least of these, and the most.
    tops: Vec<f32>,
    high: f32,
    low: f32,
    color: V3,
    /// How large the places are that may each have a lamp.
    size: f32,
}

/// A lamp on a hill.
struct Lamp {
    hill: usize,
    /// The pixels of its place; how far into it the first pixel of a row is,
    /// and how far below the top of the hill it begins.
    pixels: Range<usize>,
    from: f32,
    down: f32,
    /// Where in it the lamp is.
    at: V2,
    hue: V3,
}

/// A lamp by the line that goes past close to: how far down it is, and how
/// much of its light there is at each pixel, and of its glare.
struct Flare {
    y: f32,
    light: Vec<f32>,
    glare: Vec<f32>,
}

struct Frame {
    /// How far what is outside is moved, and how far the train has gone.
    aside: V2,
    go: f64,
    moon: V2,
    stars: Vec<Star>,
    stars_by: Bands,
    hills: [Hill; 3],
    lamps: Vec<Lamp>,
    lamps_by: Bands,
    /// How much of a river there is at each pixel, where its far bank is, and
    /// how much of the moon may lie on it.
    river: Option<[Vec<f32>; 3]>,
    /// How far down the near bank begins at each pixel, the least of these,
    /// and the most.
    brush: Vec<f32>,
    near: V2,
    /// The poles in sight, and how much each hides at each pixel, by itself
    /// and with its arms; and how far down each wire is at a pole.
    poles: Vec<(f32, Vec<V2>)>,
    wires: [f32; 4],
    /// What is seen in the glass, at every eighth pixel.
    glass: Vec<OnceLock<Vec<V3>>>,
    lamp: V2,
    flare: Option<Flare>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // The carriage rocks a little on the joints of the rail.
    let jolt = 0.8 * (t * 7.3).fsin() * smoothstep(0.55, 0.8, noise(v2(t * 0.8, 3.0)));
    let aside = v2(0.06 * s.pan.x, 0.1 * s.pan.y + jolt);
    let go = f64::from(t) * 58.0;
    let many = s.screen.0 as usize;
    let first = s.to_sonora(0.5, 0.0).x + aside.x;
    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    let height = s.to_sonora(0.0, s.screen.1 as f32).y;
    // A number that goes by with the country, so fast, at each pixel.
    let along = |pace: f64, more: f32, size: f32, y: f32| -> Vec<f32> {
        let from = f64::from(first) + go * pace + f64::from(more);
        (0..many).map(|i| noise(v2((((from + i as f64 * f64::from(step)) * f64::from(size)) % 256.0) as f32, y))).collect()
    };
    let within = |from: f32, to: f32| {
        let pixel = |x: f32| ((x - first) / step).ceil().max(0.0) as usize;
        pixel(from).min(many)..pixel(to).min(many)
    };

    let moon = v2(566.0 + 6.0 * (t * 0.04).fsin(), 92.0);
    let mut stars = Vec::new();
    for row in floor((s.to_sonora(0.0, 0.0).y + aside.y) / STAR) as i32..=(240.0 / STAR) as i32 {
        for x in floor(first / STAR) as i32..=floor((first + many as f32 * step) / STAR) as i32 {
            let cell = v2(x as f32, row as f32);
            let h = hash22(cell);
            if h.x >= 0.92 {
                let at = (cell + 0.2 + hash22(cell + 5.0) * 0.6) * STAR;
                stars.push(Star { at, much: 0.4 * h.y * smoothstep(240.0, 120.0, at.y) * smoothstep(40.0, 130.0, (at - moon).length()) });
            }
        }
    }

    // Hills at three distances, each going by at its own pace, with here a
    // farm and there a village.
    let mut lamps = Vec::new();
    let hills: [Hill; 3] = std::array::from_fn(|n| {
        let f = n as f32;
        let (pace, more) = (f64::from(0.045 + 0.1 * f + 0.09 * f * f), 500.0 * f + (0.1 + 0.2 * f) * s.pan.x);
        let from = f64::from(first) + go * pace + f64::from(more);
        let bumps = along(pace, more, 0.045 + 0.02 * f, 9.0 + f);
        let tops: Vec<f32> = bumps
            .iter()
            .enumerate()
            .map(|(i, bump)| {
                let slow = fbm3(v2(((from + i as f64 * f64::from(step)) * f64::from(0.0045 + 0.0025 * f)) as f32, 3.0 + 5.0 * f));
                LAND - 46.0 + 27.0 * f - (52.0 - 13.0 * f) * (slow - 0.42) - (3.0 + 5.0 * f) * smoothstep(0.5, 0.72, *bump)
            })
            .collect();
        let size = 11.0 + 9.0 * f;
        for x in (from / f64::from(size)).floor() as i64..=((from + many as f64 * f64::from(step)) / f64::from(size)).floor() as i64 {
            let town = smoothstep(0.42, 0.6, noise(v2((x as f64 * f64::from(size * 0.0062) % 256.0) as f32, 21.0 + f)));
            if town <= 0.0 {
                continue;
            }
            for y in 1..=3 {
                let place = v2(x as f32, y as f32);
                let m = hash22(place + 7.0 * f);
                if m.x >= 0.62 {
                    let from = (from - x as f64 * f64::from(size)) as f32;
                    let hue = if m.y < 0.84 { s.c[2] } else if m.y < 0.95 { s.c[3] } else { s.c[5] };
                    lamps.push(Lamp { hill: n, pixels: within(first - from, first - from + size), from, down: y as f32 * size, at: (hash22(place + 19.0) * 0.5 + 0.25) * size, hue: hue * town });
                }
            }
        }
        let color = (s.c[1] * 0.42).mix(s.c[4], 0.35 + 0.32 * f);
        Hill { high: tops.iter().copied().fold(f32::MAX, min), low: tops.iter().copied().fold(f32::MIN, max), tops, color, size }
    });
    let ends = |lamp: &Lamp| {
        let hill = &hills[lamp.hill];
        let tops = &hill.tops[lamp.pixels.clone()];
        let down = lamp.down - aside.y;
        (tops.iter().copied().fold(f32::MAX, min) + down, tops.iter().copied().fold(f32::MIN, max) + down + hill.size)
    };
    let lamps_by = Bands::sort(s, 8.0, lamps.iter().map(ends));

    // A river or a lake now and then, with the moon in it.
    let water: Vec<f32> = {
        let from = f64::from(first) + go * 0.42;
        (0..many).map(|i| smoothstep(0.56, 0.62, noise(v2((((from + i as f64 * f64::from(step)) * 0.0016 + 3.0) % 256.0) as f32, 31.0)))).collect()
    };
    let river = water.iter().any(|water| *water > 0.0).then(|| {
        let bank = along(0.42, 0.0, 0.02, 1.0).iter().map(|far| 338.0 + 5.0 * far).collect();
        let shines = (0..many).map(|i| 0.13 * fade(((first + i as f32 * step - moon.x) / 34.0).powi(2))).collect();
        [water, bank, shines]
    });

    // The near bank: grass and brush.
    let (large, small) = (along(3.4, 0.9 * s.pan.x, 0.0085, 5.0), along(3.4, 0.9 * s.pan.x, 0.031, 8.0));
    let brush: Vec<f32> = large.iter().zip(&small).map(|(large, small)| 392.0 - 26.0 * large - 9.0 * small).collect();

    // The poles, a pair of seconds apart. They pass too quickly to be seen
    // sharp.
    let blur = 5.0 + 5.0 * s.page[2];
    let wire = f64::from(first) + go * 4.3 + f64::from(0.9 * s.pan.x);
    let reach = 24.0 + blur;
    let poles = ((wire / f64::from(SPAN)).floor() as i64..=((wire + many as f64 * f64::from(step)) / f64::from(SPAN)).floor() as i64 + 1)
        .map(|n| {
            let x = first + (n as f64 * f64::from(SPAN) - wire) as f32;
            let hides = within(x - reach, x + reach).map(|i| {
                let far = (first + i as f32 * step - x).abs();
                v2(smoothstep(4.0 + blur, 4.0 - 0.6 * blur, far), smoothstep(24.0 + blur, 24.0 - blur, far))
            });
            (x, hides.collect())
        })
        .collect();

    // Now and then a lamp by the line goes past close to.
    let (pass, which) = (fract(t / 9.5 + 0.2), floor(t / 9.5 + 0.2));
    let x = 900.0 - 9000.0 * (pass - 0.02) + aside.x;
    let far = |i: usize| (first + i as f32 * step - x).abs();
    let flare = (x > first - 1000.0 && x < first + many as f32 * step + 1000.0).then(|| Flare {
        y: 236.0 + 60.0 * hash1(which),
        light: (0..many).map(|i| fade(far(i) / 170.0)).collect(),
        glare: (0..many).map(|i| fade(far(i) / 110.0)).collect(),
    });
    prepared(Frame {
        aside,
        go,
        moon,
        stars_by: Bands::sort(s, 8.0, stars.iter().map(|star| (star.at.y - aside.y - 0.1 * STAR, star.at.y - aside.y + 0.1 * STAR))),
        stars,
        hills,
        lamps,
        lamps_by,
        river,
        near: v2(brush.iter().copied().fold(f32::MAX, min), brush.iter().copied().fold(f32::MIN, max)),
        brush,
        poles,
        wires: std::array::from_fn(|n| 58.0 + 23.0 * n as f32 + 1.5 * (t * 1.3 + n as f32).fsin()),
        glass: (0..(height / DEEP) as usize + 2).map(|_| OnceLock::new()).collect(),
        lamp: v2(708.0, 96.0) - s.pan * 0.15,
        flare,
    })
}

// --- what is outside ---------------------------------------------------------

impl Frame {
    /// The sky in a row, `y` being how far down it is out there, and `x` where
    /// the first pixel is.
    fn sky(&self, s: &Stage, strip: &mut Strip, x: f32, y: f32) {
        const EVERY: usize = 4;
        let few = strip.col.len().div_ceil(EVERY) + 1;
        let on = EVERY as f32 * strip.step;
        let (mut clouds, mut far) = (vec![0.0; few], vec![0.0; few]);
        along::soft(5, v2(((f64::from(x) * 0.0047 + self.go * 0.0007) % 4096.0) as f32, y * 0.015) + s.own(1.0), v2(on * 0.0047, 0.0), &mut clouds);
        along::far(v2(x, y) - self.moon, v2(on, 0.0), &mut far);
        let (sky, veil) = (s.c[0].mix(s.c[1], 0.2 + 0.95 * smoothstep(0.0, LAND, y)), s.c[1].mix(s.c[3], 0.14));
        let colors: Vec<V3> = clouds
            .iter_mut()
            .zip(&far)
            .map(|(cloud, far)| {
                *cloud = smoothstep(0.46, 0.78, *cloud);
                let glow = (0.075 * fade(far * (1.0 / 60.0)) + 0.03 * fade(far * (1.0 / 190.0))) * (0.7 + 0.7 * *cloud);
                (sky + s.c[3] * glow).mix(veil * (0.4 + 0.6 * fade(far * (1.0 / 150.0))), 0.5 * *cloud)
            })
            .collect();
        along::shade(&mut strip.col, &colors, EVERY);
        let cloud = |i: usize| mix(clouds[i / EVERY], clouds[i / EVERY + 1], (i % EVERY) as f32 * (1.0 / EVERY as f32));
        for star in self.stars_by.at(strip.y).iter().map(|n| &self.stars[*n as usize]) {
            let (at, dy) = (star.at.x - self.aside.x, y - star.at.y);
            for i in strip.within(at - 0.1 * STAR, at + 0.1 * STAR) {
                let far = v2(strip.at(i) - at, dy).length() * (1.0 / STAR);
                strip.spark[i] += s.c[3] * (star.much * smoothstep(0.1, 0.0, far) * (1.0 - cloud(i)));
            }
        }
        let dy = y - self.moon.y;
        if dy.abs() < MOON {
            let (at, half) = (self.moon.x - self.aside.x, (MOON * MOON - dy * dy).sqrt());
            let white = s.c[3].mix(s.c[2], 0.18) * 0.62;
            for i in strip.within(at - half, at + half) {
                let d = v2(strip.at(i) - at, dy);
                let disc = smoothstep(MOON, 21.4, d.length()) * (1.0 - 0.62 * cloud(i));
                strip.col[i] = strip.col[i].mix(s.c[3] * 0.2, disc);
                strip.spark[i] += white * (disc * (0.7 + 0.3 * smoothstep(0.62, 0.38, fbm3(d * 0.075 + 3.0))));
            }
        }
    }

    /// One of the hills in a row, over what is behind it.
    fn hill(&self, strip: &mut Strip, hill: &Hill, y: f32) {
        let color = |down: f32| hill.color * (0.75 + 0.5 * smoothstep(DARK, 0.0, down));
        for ((col, spark), top) in strip.col.iter_mut().zip(&mut strip.spark).zip(&hill.tops) {
            let down = y - top;
            if down >= 0.8 {
                *col = color(down);
                *spark = V3::ZERO;
            } else if down > -0.8 {
                let much = smoothstep(-0.8, 0.8, down);
                *col = col.mix(color(down), much);
                *spark *= 1.0 - much;
            }
        }
    }

    fn lamp(&self, strip: &mut Strip, lamp: &Lamp, y: f32) {
        let hill = &self.hills[lamp.hill];
        let f = lamp.hill as f32;
        let (wide, goes) = (0.9 + 0.5 * f, 1.0 / (2.6 + 1.6 * f));
        for i in lamp.pixels.clone() {
            let at = v2(lamp.from + i as f32 * strip.step, y - hill.tops[i] - lamp.down);
            if at.y < 0.0 || at.y >= hill.size {
                continue;
            }
            let far = (at - lamp.at).dot(at - lamp.at);
            let edge = min(min(at.x, hill.size - at.x), min(at.y, hill.size - at.y)) / hill.size;
            let near = far / (wide * wide);
            strip.col[i] += lamp.hue * (0.3 * fade(near) + 0.075 * smoothstep(0.0, 0.24, edge) * fade(far.sqrt() * goes));
            strip.spark[i] += lamp.hue * (0.62 * fade(near * (1.0 / 0.7)));
        }
    }

    /// The river, or the lake.
    fn river(&self, s: &Stage, strip: &mut Strip, x: f32, y: f32, [water, bank, shines]: &[Vec<f32>; 3]) {
        let near = 0.9 * smoothstep(384.0, 380.0, y);
        for i in 0..strip.col.len() {
            let lake = near * water[i] * smoothstep(-1.0, 1.0, y - bank[i]);
            if lake <= 0.0 {
                continue;
            }
            let mut color = s.c[1] * 0.42;
            if shines[i] > 0.0 {
                let chop = noise(v2((x + i as f32 * strip.step) * 0.06 + s.time * 0.4, y * 0.6 - s.time));
                color += s.c[3] * (shines[i] * smoothstep(0.4, 0.8, chop));
            }
            strip.col[i] = strip.col[i].mix(color, lake);
        }
    }

    /// The near bank, gone to streaks.
    fn bank(&self, s: &Stage, strip: &mut Strip, x: f32, y: f32) {
        const EVERY: usize = 8;
        let few = strip.col.len().div_ceil(EVERY) + 1;
        let from = f64::from(x) + self.go * 3.4 + f64::from(0.9 * s.pan.x);
        let (mut long, mut short) = (vec![0.0; few], vec![0.0; few]);
        for (streaks, size) in [(&mut long, v2(0.011, 0.42)), (&mut short, v2(0.03, 0.9))] {
            along::soft(1, v2((from * f64::from(size.x) % 256.0) as f32, y * size.y), v2(EVERY as f32 * strip.step * size.x, 0.0), streaks);
        }
        let (dark, light) = (s.c[4] * 0.5, s.c[4] * 0.8 + s.c[2] * 0.012);
        let colors: Vec<V3> = long.iter().zip(&short).map(|(long, short)| dark + light * (0.6 * long + 0.4 * short)).collect();
        if y >= self.near.y + 5.0 {
            along::shade(&mut strip.col, &colors, EVERY);
            return;
        }
        let mut grass = vec![V3::ZERO; strip.col.len()];
        along::shade(&mut grass, &colors, EVERY);
        for (i, brush) in self.brush.iter().enumerate() {
            let near = smoothstep(-3.0, 5.0, y - brush);
            if near > 0.0 {
                strip.col[i] = strip.col[i].mix(grass[i], near);
                strip.spark[i] *= 1.0 - near;
            }
        }
    }

    /// The wires from pole to pole, down in the middle and up again to the
    /// next, and the poles.
    fn poles(&self, s: &Stage, strip: &mut Strip, y: f32) {
        for (n, high) in self.wires.iter().enumerate() {
            let deep = 62.0 - 4.0 * n as f32;
            let (from, to) = ((y - high - 1.35) / deep, (y - high + 1.35) / deep);
            if to <= 0.0 || from >= 1.0 {
                continue;
            }
            // How far from the middle between two poles it is so far down.
            let half = |sag: f32| 0.5 * SPAN * max(1.0 - sag, 0.0).sqrt();
            let (far, near) = (half(max(from, 0.0)), half(to));
            for (pole, _) in &self.poles {
                let middle = pole + 0.5 * SPAN - self.aside.x;
                let both = if near > 0.0 { [strip.within(middle - far, middle - near), strip.within(middle + near, middle + far)] } else { [strip.within(middle - far, middle + far), 0..0] };
                for i in both.into_iter().flatten() {
                    let u = (strip.at(i) - middle) * (1.0 / SPAN);
                    let wire = smoothstep(1.35, 0.35, (y - high - deep * (1.0 - 4.0 * u * u)).abs());
                    strip.col[i] = strip.col[i].mix(s.c[0] * 0.55, 0.85 * wire);
                    strip.spark[i] *= 1.0 - 0.8 * wire;
                }
            }
        }
        if y < 36.0 {
            return;
        }
        let arms = smoothstep(3.0, 1.5, min((y - 60.0).abs(), (y - 106.0).abs()));
        for (x, hides) in &self.poles {
            let start = strip.from(x - self.aside.x - 24.0 - 5.0 - 5.0 * s.page[2]);
            for (i, hides) in (start..strip.col.len()).zip(hides) {
                let hidden = max(hides.x, hides.y * arms);
                strip.col[i] = strip.col[i].mix(s.c[0] * 0.5, 0.92 * hidden);
                strip.spark[i] *= 1.0 - 0.9 * hidden;
            }
        }
    }

    // --- what is in the glass --------------------------------------------------

    /// The lamp over the seat, its shade, and a breath of mist low down; and
    /// the lamp that goes past.
    fn glass(&self, s: &Stage, strip: &mut Strip) {
        const EVERY: usize = 8;
        let (n, part) = ((strip.y / DEEP) as usize, fract(strip.y / DEEP));
        let row = |n: usize| {
            self.glass[n].get_or_init(|| {
                let y = n as f32 * DEEP;
                let mist = 0.012 * smoothstep(MIST, 450.0, y);
                (0..=strip.col.len().div_ceil(EVERY))
                    .map(|i| {
                        let p = v2(strip.at(i * EVERY), y);
                        let l = p - self.lamp;
                        let warm = 0.05 * (-(l * v2(0.8, 1.0)).length() / 48.0).fexp() + 0.02 * (-(l - v2(0.0, 60.0)).length() / 90.0).fexp();
                        s.c[2] * warm + s.c[3] * if mist > 0.0 { mist * (0.5 + 0.5 * fbm3(p * 0.012)) } else { 0.0 }
                    })
                    .collect()
            })
        };
        // (Above the mist there is nothing of it so far from the lamp.)
        let start = if strip.y < MIST - DEEP { strip.from(self.lamp.x - 400.0) / EVERY } else { 0 };
        let few: Vec<V3> = row(n).iter().zip(row(n + 1)).skip(start).map(|(a, b)| a.mix(*b, part)).collect();
        along::shine(&mut strip.col[start * EVERY..], &few, EVERY);
        let down = strip.y - self.lamp.y;
        if down.abs() < 15.5 {
            let half = 21.0 + 0.45 * (down + 12.0);
            for i in strip.within(self.lamp.x - half - 2.5, self.lamp.x + half + 2.5) {
                let shade = max((strip.at(i) - self.lamp.x).abs() - half, down.abs() - 13.0);
                strip.col[i] += s.c[2] * (0.055 * smoothstep(2.5, -2.5, shade));
            }
        }
        if let Some(flare) = &self.flare {
            let far = (strip.y - flare.y).abs();
            if far < 100.0 {
                along::add(&mut strip.col, s.c[2] * (0.2 * fade(far * (1.0 / 13.0))), &flare.light);
            }
            if far < 28.0 {
                along::add(&mut strip.spark, s.c[2] * (0.3 * fade(far * (1.0 / 3.5))), &flare.glare);
            }
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (x, y) = (strip.x + frame.aside.x, strip.y + frame.aside.y);
    let hills = &frame.hills;
    if y < frame.near.y + 5.0 {
        if hills.iter().all(|hill| y < hill.low + 0.8) {
            frame.sky(s, &mut strip, x, y);
        }
        let lamps = frame.lamps_by.at(strip.y);
        for (n, hill) in hills.iter().enumerate() {
            // (Not if nearer ones hide all of it.)
            if y > hill.high - 0.8 && hills[n + 1..].iter().all(|nearer| y < nearer.low + 0.8) {
                frame.hill(&mut strip, hill, y);
                for lamp in lamps.iter().map(|n| &frame.lamps[*n as usize]).filter(|lamp| lamp.hill == n) {
                    frame.lamp(&mut strip, lamp, y);
                }
            }
        }
        if let Some(river) = frame.river.as_ref().filter(|_| y > 337.0 && y < 384.0) {
            frame.river(s, &mut strip, x, y, river);
        }
    }
    if y > frame.near.x - 3.0 {
        frame.bank(s, &mut strip, x, y);
    }
    frame.poles(s, &mut strip, y);
    frame.glass(s, &mut strip);
    strip.finish(s, row);
}
