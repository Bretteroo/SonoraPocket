// SPDX-License-Identifier: AGPL-3.0-only

//! Galaxy: a great spiral seen from a little above, turning too slowly to see
//! it move, with a few stars of our own in front of it.
//!
//! All that is the galaxy's own lies still in its plane, and only the plane
//! turns. So its suns, and the clouds stars are made in, are found once and
//! kept in a list, and each frame only says where on the screen each is now.
//! Its light and its dust are made of noise that is too fine to be kept as a
//! picture and turned: they are worked out at every point, in whole numbers,
//! eight at a time (../../lanes/galaxy.c), with fewer sizes of noise where
//! there is little light. Where a point is in the plane before it turns stays
//! with its row.

use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::eights::galaxy::{CloudSize, Galaxy, Lie, On, Star, Sun, Suns, Tables, far, row as plane};
use crate::eights::{ALL_NOISE, Even, Rows, fbm as line, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far it is tipped to the right, and away from us.
const TIPPED: f64 = 0.42;
const AWAY: f64 = 0.47;
/// How large the cells are that have a sun each, and those with a knot.
const SUN: [f32; 2] = [5.4, 9.0];
const KNOT: f32 = 21.0;
/// How tall the bins are that the suns of a frame are sorted into.
const BIN: f32 = 1.25;

type Turn = [[f64; 2]; 2];

/// To go round by so much, and so much larger.
fn round(a: f64, large: f64) -> Turn {
    let (sin, cos) = a.sin_cos();
    [[cos * large, -sin * large], [sin * large, cos * large]]
}

/// One of these after another.
fn then(a: Turn, b: Turn) -> Turn {
    [0, 1].map(|i| [0, 1].map(|j| b[i][0] * a[0][j] + b[i][1] * a[1][j]))
}

fn of(turn: Turn, [x, y]: [f64; 2]) -> [f64; 2] {
    turn.map(|[a, b]| a * x + b * y)
}

/// From the screen to the galaxy's plane, and back.
fn into_plane() -> Turn {
    then(round(TIPPED, 1.0), [[1.0, 0.0], [0.0, 1.0 / AWAY]])
}
fn onto_screen() -> Turn {
    then([[1.0, 0.0], [0.0, AWAY]], round(-TIPPED, 1.0))
}

fn middle(stage: &Stage) -> V2 {
    v2(486.0, 118.0) - 0.3 * stage.pan
}

/// Of what part of one there is, as a whole number.
fn part(v: f32) -> i16 {
    (v * 32768.0).clamp(-32767.0, 32767.0) as i16
}

/// Of an arm so far round it (in parts of it, half a turn being one): how
/// light it is, and how dusty its inner side.
fn arm(round: f32) -> (f32, f32) {
    let near = |past: f32| 0.5 + 0.5 * (std::f32::consts::TAU * round + past).cos();
    (near(0.0).powf(2.6) + 0.34 * near(2.7).powi(5), near(-1.05).powi(7))
}

/// How light the disk is so far out, and how thick the stars at the heart.
fn disk(r: f32) -> f32 {
    (-r / 172.0).exp() * smoothstep(20.0, 95.0, r) * smoothstep(620.0, 300.0, r)
}
fn bulge(r: f32) -> f32 {
    (-(r / 62.0).powf(1.1)).exp()
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        arms: (0..2048).flat_map(|i| {
            let (light, dust) = arm((i as f32 + 0.5) / 2048.0);
            [(light * 16384.0) as i16, part(dust)]
        }).collect(),
        out: (0..1024).map(far).flat_map(|r| [part(1.6 * disk(r)), part(smoothstep(36.0, 80.0, r) * smoothstep(420.0, 180.0, r)), part(0.9 * smoothstep(190.0, 30.0, r)), ((0.2 * bulge(r) + 0.5 * (-r / 31.0).exp()) * 16384.0) as i16]).collect(),
        heart: (0..1024).map(far).flat_map(|r| [(1.2 * bulge(r) * 4096.0) as i16, (0.24 * (-r / 15.0).exp() * 16384.0) as i16]).collect(),
        sun: (0..368).map(|i| part(smoothstep(0.3, 0.05, (i as f32 * 256.0 + 128.0).sqrt() / 1024.0))).collect(),
        knot: (0..3009).flat_map(|i| {
            let e = (i as f32 * 64.0 + 32.0).sqrt() / 1024.0 * KNOT;
            let puff = smoothstep(9.0, 0.0, e);
            [part(0.09 * puff * puff), part(0.2 * smoothstep(1.9, 0.3, e) + 0.05 * (-e / 2.6).exp() * smoothstep(9.0, 5.0, e))]
        }).collect(),
    })
}

/// How thick the stars are at a place in the plane, before it turns.
fn thick(stage: &Stage, q: V2) -> f32 {
    let r = q.length();
    let lr = (max(r, 4.0) / 40.0).ln();
    let wind = q.y.atan2(q.x) - 2.15 * lr;
    let cloud = fbm(v2(wind.cos() * 2.6 + 3.1 * lr, wind.sin() * 2.6 - 2.3 * lr) * 1.35 + q * 0.0075 + stage.own(1.0));
    let fine = fbm(q * 0.031 + 5.0 * cloud);
    let light = arm((wind + 0.75 * (cloud - 0.5)) / std::f32::consts::PI).0;
    2.6 * disk(r) * (0.16 + 1.5 * light * (0.45 + 0.9 * fine)) + 1.2 * bulge(r)
}

/// All its suns, of both sizes, and its knots, where they lie in the plane.
struct Things {
    suns: [Vec<Sun>; 2],
    knots: Vec<Sun>,
}

fn things(stage: &Stage) -> Arc<Things> {
    static KEPT: Once<f32, Things> = Once::new();
    KEPT.get(stage.seed, || {
        let cells = |size: f32, past: f32, reach: f32| {
            let n = (reach / size) as i32 + 2;
            let from = floor(past) as i32;
            (from - n..=from + n).flat_map(move |y| (from - n..=from + n).map(move |x| v2(x as f32, y as f32)))
        };
        let suns = [0, 1].map(|i| {
            let past = 9.0 * i as f32;
            cells(SUN[i], past, 620.0).filter_map(|cell| {
                let o = hash22(cell + 3.0);
                let at = 0.25 + 0.5 * hash22(cell + 13.0);
                let q = (cell + at - past) * SUN[i];
                // (The stars are nowhere thicker than so.) How thick they are goes
                // by each point, so only what is not near enough can be left out.
                if o.x < 0.2 || q.length() > 622.0 || 1.0 - o.x > thick(stage, q) + 0.07 {
                    return None;
                }
                Some(Sun { x: q.x, y: q.y, least: ((1.0 - o.x) * 4096.0) as i16, much: ((0.05 + 0.3 * o.y * o.y * o.y) * 16384.0) as i16, at: [(at.x * 1024.0) as i16, (at.y * 1024.0) as i16] })
            }).collect()
        });
        let knots = cells(KNOT, 0.0, 430.0).filter_map(|cell| {
            let h = hash22(cell + 7.0 + floor(stage.seed));
            let at = 0.25 + 0.5 * hash22(cell + 27.0);
            let q = (cell + at) * KNOT;
            let r = q.length();
            let round = q.y.atan2(q.x) - 2.15 * (max(r, 4.0) / 40.0).ln();
            let near = (0.5 + 0.5 * (2.0 * round).cos()).powi(3) * smoothstep(60.0, 110.0, r) * smoothstep(430.0, 260.0, r);
            (h.x >= 0.42 && near > 0.001).then(|| Sun { x: q.x, y: q.y, least: (h.y < 0.4).into(), much: (near * 16384.0) as i16, at: [(at.x * 1024.0) as i16, (at.y * 1024.0) as i16] })
        }).collect();
        Things { suns, knots }
    })
}

/// Things of one kind where they are in this frame, sorted by how far down.
struct Near {
    of: Vec<Sun>,
    /// Where each bin begins.
    from: Vec<u32>,
    /// How far each goes across and down.
    half: f32,
    high: f32,
    /// How far in its cell the next point is, for each unit across and down.
    along: [f32; 2],
    down: [f32; 2],
}

impl Near {
    fn new(stage: &Stage, things: &[Sun], size: f32, reach: f32, way: f64) -> Near {
        let back = then(round(-way, 1.0), onto_screen()).map(|row| row.map(|v| v as f32));
        let there = then(into_plane(), round(way, 65536.0 / f64::from(size))).map(|row| row.map(|v| v as f32));
        let (half, high) = (reach * back[0][0].hypot(back[0][1]), reach * back[1][0].hypot(back[1][1]));
        let mid = middle(stage);
        let end = stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32);
        let from = stage.to_sonora(0.0, 0.0);
        let bins = (end.y / BIN) as usize + 1;
        let mut starts = vec![0u32; bins + 2];
        let placed: Vec<(u32, Sun)> = things.iter().filter_map(|sun| {
            let (x, y) = (mid.x + back[0][0] * sun.x + back[0][1] * sun.y, mid.y + back[1][0] * sun.x + back[1][1] * sun.y);
            if x < from.x - half || x > end.x + half || y < -high || y > end.y + high {
                return None;
            }
            // (Those above the first bin are in it, and below the last too.)
            let bin = ((max(y, 0.0) / BIN) as usize).min(bins - 1);
            starts[bin + 2] += 1;
            Some((bin as u32, Sun { x, y, ..*sun }))
        }).collect();
        for i in 2..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut all = vec![Sun::default(); placed.len()];
        for (bin, sun) in &placed {
            let to = &mut starts[*bin as usize + 1];
            all[*to as usize] = *sun;
            *to += 1;
        }
        Near { of: all, from: starts, half, high, along: [there[0][0], there[1][0]], down: [there[0][1], there[1][1]] }
    }

    /// Those that may be on a row.
    fn on(&self, y: f32) -> Suns<'_> {
        let bin = |y: f32| ((max(y, 0.0) / BIN) as usize).min(self.from.len() - 3);
        Suns { of: &self.of[self.from[bin(y - self.high)] as usize..self.from[bin(y + self.high) + 1] as usize], half: self.half, along: self.along, down: self.down }
    }
}

struct Frame {
    galaxy: Galaxy,
    /// To turn a place in the plane as far as it has turned by now.
    way: f64,
    suns: [Near; 2],
    knots: Near,
    /// How much light there is left at each point across, where the list is
    /// not under a lens.
    hush: OnceLock<Option<Vec<i16>>>,
}

/// Every size of a noise is turned from the last one, twice as fine, and moved
/// on: how far one has been turned, how fine it is, and where it begins.
fn sizes() -> [(f64, f64, f64, f64); 5] {
    let mut at = (0.0, 1.0, 0.0, 0.0);
    std::array::from_fn(|_| {
        let here = at;
        let (turned, fine, x, y) = at;
        at = (turned + 1.2f64.atan2(1.6), fine * 2.0, 1.6 * x - 1.2 * y + 11.3, 1.2 * x + 1.6 * y + 11.3);
        here
    })
}

pub fn prepare(stage: &Stage) -> Prep {
    let way = f64::from(0.021 * stage.time + 0.02 * stage.mv[1]);
    let things = things(stage);
    let own = stage.own(1.0);
    let c = &stage.c;
    let mut galaxy = Galaxy {
        turned: ((way / TAU).rem_euclid(1.0) * 65536.0) as i32,
        more: part(0.35 * stage.mv[3]).into(),
        inks: [|c: V3| c.x, |c: V3| c.y, |c: V3| c.z].map(|of| [2, 3, 4, 5].map(|i| part(of(c[i])))),
        sky: [|c: V3| c.x, |c: V3| c.y, |c: V3| c.z].map(|of| [(of(c[0]) * 16384.0 + 0.5) as i16, (of(c[1]) * 0.02 * 16384.0 * 32768.0 / ALL_NOISE + 0.5) as i16]),
        ..Galaxy::default()
    };
    for (to, (turned, fine, x, y)) in galaxy.cloud.iter_mut().zip(sizes()) {
        // (A place is kept in 4096ths, and how far out it is about 0.2.)
        let by = round(way + turned, fine * 256.0 * 8.0);
        let far = of(round(turned, fine), [3.1 * 1.35, -2.3 * 1.35]);
        let from = of(round(turned, fine), [own.x.into(), own.y.into()]);
        let near = |v: f64| v.round().clamp(-32767.0, 32767.0) as i16;
        *to = CloudSize {
            by: [near(by[0][0]), near(by[1][0]), near(far[0] * 256.0 * 1.3), near(far[1] * 256.0 * 1.3)],
            x: ((from[0] + x + 0.2 * far[0]) * 256.0).floor() as i64 as i32,
            y: ((from[1] + y + 0.2 * far[1]) * 256.0).floor() as i64 as i32,
        };
    }
    for (to, (turned, fine, ..)) in galaxy.fine.iter_mut().zip(sizes()) {
        to.by = of(round(turned, fine), [5.0, 5.0]).map(|v| (v * 256.0 * 32768.0 / f64::from(ALL_NOISE)).round() as i16);
    }
    prepared(Frame {
        galaxy,
        way,
        suns: [0, 1].map(|i| Near::new(stage, &things.suns[i], SUN[i], 0.3 * SUN[i], way)),
        knots: Near::new(stage, &things.knots, KNOT, 9.0, way),
        hush: OnceLock::new(),
    })
}

/// A star of our own on one row: how light each of its points is, how quickly
/// it twinkles and from where on, and how yellow it is.
struct Ours {
    from: usize,
    light: Vec<i16>,
    pace: f32,
    start: f32,
    yellow: f32,
}

fn ours(stage: &Stage, row: &Row, many: usize) -> Vec<Ours> {
    let mut stars = Vec::new();
    for i in [0.0, 1.0] {
        let size = 23.0 + 30.0 * i;
        let g = (v2(row.x, row.y) + (0.2 + 0.4 * i) * stage.pan) / size + 40.0 * i;
        let on = row.step / size;
        for n in floor(g.x) as i32..=floor(g.x + many as f32 * on) as i32 {
            let cell = v2(n as f32, floor(g.y));
            let h = hash22(cell + floor(stage.seed));
            if h.x < 0.72 {
                continue;
            }
            let at = cell + 0.15 + 0.7 * hash22(cell + 17.0);
            let pixel = |x: f32| (max((x - g.x) / on, 0.0).ceil() as usize).min(many);
            let from = pixel(cell.x);
            let light: Vec<i16> = (from..pixel(cell.x + 1.0)).map(|i| {
                let d = v2(g.x + i as f32 * on, g.y).distance(at) * size;
                part((0.55 * smoothstep(1.3, 0.3, d) + 0.05 * (-d / 2.4).fexp()) * (0.3 + 0.7 * h.y))
            }).collect();
            // (Farther off than this it is less than can be seen.)
            let first = light.iter().position(|light| *light > 1).unwrap_or(light.len());
            let last = light.iter().rposition(|light| *light > 1).map_or(first, |last| last + 1);
            stars.push(Ours { from: from + first, light: light[first..last].to_vec(), pace: 0.5 + 1.4 * h.y, start: 30.0 * h.y, yellow: h.y });
        }
    }
    stars
}

pub fn row(stage: &Stage, row: &mut Row) {
    static LIES: Rows<(V2, f32), (Lie, Vec<Ours>)> = Rows::new();
    static SKIES: Rows<f32, Vec<i16>> = Rows::new();
    let f = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let from = v2(row.x, row.y) - middle(stage);
    let (at, on) = (of(into_plane(), [from.x.into(), from.y.into()]), of(into_plane(), [row.step.into(), 0.0]));
    let near = |v: [f64; 2]| v2(v[0] as f32, v[1] as f32);
    let lie = LIES.get(stage, row, (stage.pan, stage.seed), || (Lie::new(near(at), near(on), many, tables()), ours(stage, row, many)));
    let sky = SKIES.get(stage, row, stage.seed, || {
        let mut sky = vec![0; many];
        line(v2(row.x, row.y) * 0.006 + stage.own(3.0), v2(row.step * 0.006, 0.0), 3, &mut sky);
        sky
    });
    let mut galaxy = f.galaxy;
    for (to, (turned, fine, x, y)) in galaxy.fine.iter_mut().zip(sizes()) {
        let turn = round(f.way + turned, fine * 0.031);
        let (at, on) = (of(turn, at), of(turn, on));
        (to.x, to.y) = (Even::place(at[0] + x, on[0]), Even::place(at[1] + y, on[1]));
    }
    let lens = stage.page[0];
    let hush = f.hush.get_or_init(|| (lens < 1.0).then(|| (0..many).map(|i| part(1.0 - 0.3 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - lens))).collect()));
    let stars = lie.1.iter().map(|star| {
        let much = 0.75 + 0.25 * (stage.time * star.pace + star.start).fsin();
        Star { from: star.from, light: &star.light, blue: (much * (1.0 - star.yellow) * 16384.0) as i32, yellow: (much * star.yellow * 16384.0) as i32 }
    }).collect();
    let on = On { suns: [f.suns[0].on(row.y), f.suns[1].on(row.y)], knots: f.knots.on(row.y), stars, sky: &sky, hush: hush.as_deref() };
    let here = Row { x: row.x, y: row.y, step: row.step, rgba: &mut [] };
    plane(stage, &galaxy, tables(), &lie.0, &on, &here, row.rgba);
}
