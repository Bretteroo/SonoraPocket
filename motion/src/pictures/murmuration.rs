// SPDX-License-Identifier: AGPL-3.0-only

//! Murmuration: four in the afternoon, the last of the light on the marsh,
//! and thousands of starlings, none of them in charge, folding and unfolding
//! over the reeds before they all, at some one moment nobody has ever
//! explained, go to bed. They fly in small companies, and every bird keeps
//! to its own.
//!
//! The sky is worked out at places some pixels apart and kept, a few rows of
//! it anew in each frame (../eights/murmuration.rs). Once a frame the birds
//! are flown on, eight at a time, and each is painted whole, in the sky and in
//! the water; the smoke they make goes into the sky. A row is then the sky
//! between those places, straight as it is shown, but for the pixels that
//! birds, land, or reeds come into; the rows of the water have all of it
//! again, upside down.

use std::f32::consts::PI;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::day::Day;
use crate::eights;
use crate::eights::lie::Lie;
use crate::eights::murmuration::{Bird, Birds, Colors, Flight, Flock, Grid, Heaven, Places, Reed, Reeds, Rows, SUN_AT, Sky, Skyline, Smoke, Strip, Water, part15};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where the land ends, and where the water begins.
const MARSH: f32 = 338.0;
const SHORE: f32 = MARSH + 6.0;
/// How many companies there are, and how far from the middle of its company a
/// bird may be.
const MANY: usize = 50;
const WING: f32 = 41.0;
/// Where the sun is.
const SUN: V2 = v2(SUN_AT, MARSH - 34.0);
/// How far the water stirs what is seen in it, up and down.
const STIR: f32 = 1.2;

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Evening>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

struct Evening {
    lie: Lie,
    day: Arc<Day>,
    rows: Rows,
    places: Places,
    smoke: Smoke,
    flock: Flock,
    skyline: Arc<Skyline>,
    reeds: [Reeds; 2],
    /// How much of a haze there is at each place across, if there is any.
    haze: Option<Vec<i16>>,
    colors: Colors,
}

impl Evening {
    fn new(s: &Stage, row: &Row) -> Evening {
        static SKY: Mutex<Option<(Told, Sky)>> = Mutex::new(None);
        static SKYLINE: Once<Lie, Skyline> = Once::new();
        let (lie, day) = (Lie::new(row), Day::of(s));
        // (The water shows the sky from 184 on down, and the wheel moves all
        // of it by 7 at the most.)
        let grid = Grid::new(&lie, 0.1 * s.pan.x, -8.0, SHORE + 8.0);
        let rows = rows(s, &lie, row.step);
        let (smoke, flock) = fly(s, grid, &lie, &rows);
        // (With some more after the last, which are read and not used.)
        let haze = (s.page[0] < 1.0).then(|| {
            let mut haze: Vec<i16> = grid.columns().map(|x| part15(0.36 * (1.0 - s.page[0]) * smoothstep(300.0, 540.0, x - 0.1 * s.pan.x))).collect();
            haze.resize(grid.wide + 16, 0);
            haze
        });
        let slid = 0.1 * s.pan.y;
        let hazy = |y: f32| hazy(y - slid);
        let mut kept = SKY.lock().unwrap_or_else(PoisonError::into_inner);
        let told = Told { grid, seed: s.seed, colors: s.c };
        if kept.as_ref().is_none_or(|(was, _)| *was != told) && kept.replace((told, Sky::new(grid))).is_none() {
            keeping(&SKY);
        }
        let sky = &mut kept.as_mut().expect("it is there").1;
        let own = s.own(1.0);
        sky.go(
            s.time, 0.8,
            |z| 0.85 * (-((z - SUN) * v2(0.55, 1.0)).length() * (1.0 / 78.0)).fexp(),
            |z| (v2(z.x * 0.003_6 + 0.004 * s.time, z.y * 0.021) + own, 0.003_6 * grid.on.x),
            |y| heaven(s, y),
        );
        let places = Places::new(&day, sky, &smoke, &flock, haze.as_deref().map(|haze| (haze, &hazy as &dyn Fn(f32) -> f32)), (s.c[4], s.c[0]));
        drop(kept);
        let ink = |to: V3, k: f32| s.c[4].mix(to, k);
        let colors = Colors::new(
            [s.c[4], ink(s.c[2].mix(s.c[3], 0.5), 0.52), ink(v3(0.3, 0.24, 0.32), 0.4), ink(s.c[2], 0.34), ink(s.c[2], 0.14)],
            s.c[0], s.c[5],
            [s.c[1].mix(s.c[0], 0.5), ink(s.c[3], 0.55)],
        );
        Evening { lie, day, rows, places, smoke, flock, skyline: SKYLINE.get(lie, || Skyline::new(&lie, skyline)), reeds: [0, 1].map(|n| reeds(s, &lie, n)), haze, colors }
    }
}

/// What the sky that is kept was worked out for.
#[derive(PartialEq)]
struct Told {
    grid: Grid,
    seed: f32,
    colors: [V3; 6],
}

pub fn row(s: &Stage, row: &mut Row) {
    let evening = s.prepared::<Frame>().0.get_or_init(|| Evening::new(s, row));
    let (t, y, lie) = (s.time, row.y, &evening.lie);
    let n = (y / row.step) as usize;
    let seen = evening.rows.row(n);
    let (level, slid) = (seen.level, seen.left - lie.x);
    let mut strip = Strip::new(lie, seen, &evening.flock, n);
    let out = y - SHORE;
    let up = MARSH - level;
    if (-8.0..68.0).contains(&up) {
        strip.land(&evening.skyline, up);
        // (The mill narrows as it goes up, so it isn't in the line of the
        // land.)
        strip.more_land(lie.within(82.0 - slid, 102.0 - slid), |x| {
            let up = up + if out > 0.0 { STIR * (stirred(s, out) + STIRRED * x).fsin() } else { 0.0 };
            if up >= -6.0 && (x + slid - 92.0).abs() <= 9.0 - 0.1 * up { smoothstep(-0.7, 0.7, 33.0 - up) } else { 0.0 }
        });
    }
    jetty(s, row, lie, &mut strip);
    for (n, reeds) in evening.reeds.iter().enumerate() {
        let up = 456.0 - y - (0.35 + 0.15 * n as f32) * s.pan.y;
        if up < 141.0 {
            strip.reeds(n, reeds, up, over(up));
        }
    }

    let water = (out > 0.0).then(|| Water {
        wind: (v2(lie.x * 0.022 + 0.3 * t, out * 0.5 / (1.0 + 0.02 * out) - 0.8 * t), 0.022 * lie.step),
        near: 0.22 * (-out * (1.0 / 7.0)).fexp(),
        path: 13.0 + 0.5 * out,
    });
    let haze = evening.haze.as_deref().map(|haze| (&haze[1..], hazy(y))).filter(|(_, row)| *row > 0.0);
    let sun = ((level - SUN.y).abs() < 24.0).then(|| (SUN, heaven(s, level)));
    strip.paint(&evening.day, &evening.places, &evening.smoke, &evening.colors, haze, sun, water, row.rgba);
}

/// Where the angle that the water stirs by is at the left of the screen, and
/// how much more it is each unit.
fn stirred(s: &Stage, out: f32) -> f32 {
    out * 0.7 + 1.4 * s.time
}
const STIRRED: f32 = 0.03;

/// What each row shows: the water has the sky upside down in it, drawn out,
/// and stirred.
fn rows(s: &Stage, lie: &Lie, step: f32) -> Rows {
    let all = (H / step).round() as usize;
    let sky = ((SHORE / step + 0.5) as usize).min(all);
    let water = (sky..all).map(|n| {
        let out = (n as f32 + 0.5) * step - SHORE;
        let slid = 0.1 * s.pan.x + (0.6 + 0.03 * out) * (out * 0.55 + 1.7 * s.time).sin();
        (v2(lie.x + slid, SHORE - 1.5 * out), (stirred(s, out), STIRRED))
    });
    Rows::new(lie, (sky, v2(lie.x, 0.5 * step) + 0.1 * s.pan, v2(0.0, step)), water, STIR)
}

/// How much of the haze there is at a height.
fn hazy(y: f32) -> f32 {
    smoothstep(20.0, 130.0, y) * smoothstep(420.0, 280.0, y)
}

/// The sky at a height: apricot at the bottom, then rose, then a blue that is
/// nearly gray.
fn heaven(s: &Stage, y: f32) -> Heaven {
    let h = clamp((MARSH - y) * (1.0 / 340.0), 0.0, 1.0);
    let base = s.c[1].mix(s.c[2], smoothstep(0.05, 0.42, h)).mix(s.c[3], smoothstep(0.36, 0.95, h));
    Heaven::new(base, s.c[0] - base, s.c[0].mix(s.c[2], smoothstep(0.1, 0.6, h)), s.c[3].mix(v3(0.62, 0.56, 0.72), 0.5), 0.36 * h)
}

// --- the birds ---------------------------------------------------------------

/// Where the middle of the flock is.
fn heart(s: f32) -> V2 {
    v2(396.0 + 178.0 * (0.21 * s).sin() + 66.0 * (0.47 * s + 1.0).sin(), 158.0 + 58.0 * (0.33 * s + 0.5).sin() + 26.0 * (0.79 * s).sin())
}

/// Where a company is from the middle of the flock, by its number, before the
/// whole is turned to the way it is going. At rest they would fill an oval,
/// evenly. The oval is drawn out long and gathered in, goes narrow in the
/// waist, and is folded one way and then the other. `shape`: how long, how
/// high, and how narrow in the waist.
fn company(n: f32, s: f32, shape: V3) -> V2 {
    let (sin, cos) = (2.399_963_2 * n).sin_cos();
    let mut v = v2(cos, sin) * ((n + 0.5) / MANY as f32).sqrt() * v2(168.0, 66.0);
    v = v * v2(shape.x, shape.y * (1.0 - shape.z * (-v.x * v.x / 4200.0).exp()));
    v.x += 24.0 * (0.03 * v.x - 1.5 * s).sin();
    v.y += 20.0 * (0.034 * v.x - 1.17 * s).sin();
    v.x += 50.0 * (0.019_5 * v.y - 0.61 * s + 1.0).sin();
    v.y += 52.0 * (0.015_5 * v.x + 0.83 * s).sin();
    v
}

fn turn(p: V2, a: f32) -> V2 {
    let (sin, cos) = a.sin_cos();
    v2(cos * p.x - sin * p.y, sin * p.x + cos * p.y)
}

/// Each company is a scatter of birds that keeps its shape: thick in the
/// middle and thin toward its edge, and always the same ones.
fn birds() -> Birds {
    let mut birds = Birds::default();
    let reach = (WING / 7.4) as i32 + 1;
    for n in 0..MANY {
        let n = n as f32;
        let places = (-reach..reach).flat_map(|y| (-reach..reach).map(move |x| v2(x as f32, y as f32)));
        let company: Vec<Bird> = places.filter_map(|c| {
            let h = hash22(c + 17.0 * n + 9.0);
            if ((c + 0.5) * 7.4).length() > WING * (0.24 + 0.76 * h.x) {
                return None;
            }
            let g = hash22(c + 17.0 * n + 57.0);
            let (sin, cos) = (-0.9 * (g.y - 0.5)).sin_cos();
            Some(Bird {
                at: c + 0.5,
                hangs: [v2(40.0 * h.y, 0.9 * (0.5 + g.x)), v2(40.0 * h.x + 0.5 * PI, 0.8 * (0.5 + g.y))],
                beats: v2(40.0 * g.x, 9.0 + 3.0 * h.y),
                wide: 0.62 + 0.4 * g.x * g.x,
                way: v2(cos, sin),
            })
        }).collect();
        birds.add(&company);
    }
    birds
}

/// The birds as they are now, and where they are thickest and the far ones
/// run together, their smoke.
fn fly(s: &Stage, grid: Grid, lie: &Lie, rows: &Rows) -> (Smoke, Flock) {
    static BIRDS: Once<(), Birds> = Once::new();
    let t = s.time;
    let mid = heart(t);
    let way = heart(t + 0.35) - heart(t - 0.35);
    let head = way.y.atan2(way.x);
    let lean = 0.95 * way.y.atan2(way.x.abs() + 12.0) * way.x / (way.x.abs() + 14.0) + 0.4 * (0.27 * t).sin();
    let long = 1.0 + 0.38 * (0.37 * t).sin();
    let shape = v3(long, 1.0 / long.sqrt(), 0.6 * smoothstep(-0.2, 0.9, (0.31 * t + 1.0).sin()));
    // A darkness goes through the whole flock like wind over barley.
    let wave = v2(0.021, 0.03);
    let mut smoke = Smoke::new(grid);
    let companies: Vec<(V2, V2, f32)> = (0..MANY).map(|n| {
        let n = n as f32;
        let from = turn(company(n, t, shape), lean);
        smoke.add(mid + from, 0.05);
        // They turn as they go, and close up and spread out a little.
        let k = hash1(n + 3.0);
        let gap = 7.4 * (0.92 + 0.15 * (0.9 * t + 9.0 * k).sin());
        let (sin, cos) = (lean - 0.5 * (0.23 * t + 6.0 * k).sin() - 6.0 * k).sin_cos();
        (mid + from, v2(cos, sin) * gap, wave.dot(from) - 2.3 * t)
    }).collect();
    let (sin, cos) = (-head).sin_cos();
    (smoke, Flock::new(&BIRDS.get((), birds), &Flight { time: t, way: v2(cos, sin), wave }, &companies, lie, rows))
}

// --- the land ----------------------------------------------------------------

/// How high the land stands: a line of poplars, a church, a windmill that has
/// lost its sails; all of it paper-thin.
fn skyline(x: f32) -> f32 {
    let mut high = 5.0 + 6.0 * noise(v2(x * 0.02, 1.0)) + 5.0 * noise(v2(x * 0.11, 2.0));
    if hash1(floor(x / 170.0) + 3.0) > 0.5 {
        let round = (fract(x / 17.0) - 0.5) * 2.4;
        high = max(high, (24.0 + 15.0 * hash1(floor(x / 17.0))) * max(1.0 - round * round, 0.0).sqrt());
    }
    let church = (x - 541.0).abs();
    if (x - 566.0).abs() <= 17.0 {
        high = max(high, 18.0);
    }
    if church <= 7.4 {
        high = max(high, max(66.0 - 4.2 * church, if church <= 7.0 { 37.0 } else { 0.0 }));
    }
    if (x - 92.0).abs() <= 4.0 { max(high, 38.0) } else { high }
}

/// A jetty, and two who have come every evening this week.
fn jetty(s: &Stage, row: &Row, lie: &Lie, strip: &mut Strip) {
    static ROWS: eights::Rows<[f32; 2], Vec<u8>> = eights::Rows::new();
    let slid = 0.2 * s.pan - v2(152.0, 394.0);
    let y = row.y + slid.y;
    if !(-31.0..23.0).contains(&y) {
        return;
    }
    strip.jetty(&ROWS.get(s, row, [s.pan.x, s.pan.y], || {
        (0..lie.within(lie.x, 75.0 - slid.x).end).map(|i| (smoothstep(0.7, -0.7, wood(v2(lie.x + i as f32 * lie.step + slid.x, y))) * 255.0 + 0.5) as u8).collect()
    }));
}

fn wood(e: V2) -> f32 {
    let post = (fract(e.x * (1.0 / 31.0)) - 0.5).abs() * 31.0 - 1.5;
    let mut wood = min(max(e.y.abs() - 2.0, e.x - 74.0), max(post, max(-e.y - if e.x >= 48.0 { 9.0 } else { 0.0 }, max(e.y - 22.0, e.x - 74.0))));
    for i in 0..2 {
        let k = i as f32;
        let m = e - v2(34.0 + 13.0 * k, -2.0);
        let tall = 25.0 - 5.0 * k;
        let body = max(m.x.abs() - 3.0 - 0.07 * (m.y + tall), max(m.y, -m.y - tall + 4.0));
        wood = min(wood, min((m + v2(0.0, tall)).length() - 3.2, body));
        if i == 0 {
            wood = min(wood, max((m.y + tall - 9.0 + 0.5 * (m.x - 3.0)).abs() - 1.1, max(-m.x, m.x - 12.0)));
        }
    }
    wood
}

// --- the reeds ---------------------------------------------------------------

/// How much of the way over the wind has the reeds, so far up.
fn over(up: f32) -> f32 {
    clamp((up + 6.0) * (1.0 / 120.0), 0.0, 1.0).powf(1.6)
}

/// A reed as it always is: where it stands, how tall it is, whether it has a
/// head, and how far its own place goes to either side.
struct Stands {
    at: f32,
    tall: f32,
    head: bool,
    place: (f32, f32),
}

/// Reeds, near, moving together: one of the two rows of them.
fn reeds(s: &Stage, lie: &Lie, n: usize) -> Reeds {
    static STANDS: [Once<(Lie, f32), Vec<Stands>>; 2] = [const { Once::new() }; 2];
    let (t, f) = (s.time, n as f32);
    let slid = (0.35 + 0.15 * f) * s.pan.x;
    let stands = STANDS[n].get((*lie, slid), || {
        let gap = 7.0 + 3.0 * f;
        let (first, last) = ((lie.x + slid - 13.0) / gap, (lie.x + slid + lie.many as f32 * lie.step + 13.0) / gap);
        (floor(first) as i32..=last as i32).map(|m| {
            let m = m as f32;
            let k = hash22(v2(m, 5.0 + f));
            let place = smoothstep(0.32, 0.62, noise(v2(m * gap * 0.011, 3.0 + f)));
            let left = (0.3 + 0.4 * k.y) * gap;
            Stands { at: m * gap + left, tall: (52.0 + 74.0 * k.x) * place * (1.0 - 0.22 * f) + 10.0, head: k.y > 0.45, place: (-left, gap - left) }
        }).collect()
    });
    let all = stands.iter().map(|reed| {
        // How far over the wind would have its tip where it stands, and how
        // that changes from there on: by the place it has come to.
        let ((slow, on), (quick, more)) = ((t * 0.8 + reed.at * 0.012 + f).fsin_cos(), (t * 1.9 + reed.at * 0.03).fsin_cos());
        let (slow, on, quick, more) = (9.0 * slow, 9.0 * 0.012 * on, 4.0 * quick, 4.0 * 0.03 * more);
        let (first, second) = (on + more, -0.012 * 0.012 * slow - 0.03 * 0.03 * quick);
        let third = -0.012 * 0.012 * on - 0.03 * 0.03 * more;
        let sway = |x: f32| slow + quick + x * (first + x * (second * 0.5 + x * third * (1.0 / 6.0)));
        let sways = |x: f32| first + x * (second + x * third * 0.5);
        let over = [0.5, 1.0].map(|over| {
            let mut from = over * sway(0.0);
            for _ in 0..3 {
                from -= (from - over * sway(from)) / (1.0 - over * sways(from));
            }
            v2(from, sways(from))
        });
        Reed::new(reed.at - slid - lie.x, over, reed.tall, reed.head, reed.place)
    }).collect();
    Reeds::new(lie, 0.85 + 0.15 * f, all)
}
