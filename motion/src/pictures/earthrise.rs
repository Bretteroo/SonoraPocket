// SPDX-License-Identifier: AGPL-3.0-only

//! Earthrise: the moon's own ground, from a map of it, turning slowly under a
//! low sun, large enough to fill most of the screen, and the earth coming up
//! over its edge among the stars.
//!
//! Along a row the moon's latitude is the same all the way. So its ground
//! there is one line of the map, and one of each of the two grains that make
//! it rough; those are laid out once a row, and each point reads them at its
//! own longitude, which never changes, but for how far the moon has turned.
//! Nor does how light the sun makes a point. Both are kept by the row, and one
//! product of them goes to a table of finished points. What is left is the
//! moon's edge, the stars, and the earth, which is worked out in full, but is
//! small. It is all in C (../../lanes/earthrise.c), eight points at a time.

use std::f64::consts::TAU as TURN;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::eights::earthrise::{Globe, Ground, Home, LIGHT, LIGHTS, Lights, Line, OFF, SHINE, SIZES, SOFTER, Sky, Strip, UP};
use crate::eights::{self, Even, Mote, Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The moon's middle, which is the wheel's, and how large it is.
const MIDDLE: V2 = v2(988.25, 263.75);
const R: f32 = 652.0 + 72.0;
/// How large the earth is, and how far its glow goes, by that.
const EARTH: f32 = 45.0;
const GLOW: f32 = 1.7;
/// How many points of the map go round the moon.
const ROUND: f64 = 2048.0;
/// How far either side of the moon's edge its mountains reach.
const RIM: f32 = 3.3;
const STAR: f32 = 1.1;
/// The noise its mountains are of, by how far round they are, in radians: from
/// where on, over how much, and in how many steps to each of the noise's.
const HILLS: (f32, f32, f32) = (-0.45, 0.9, 16.0);

/// What stays the same of a row.
struct Still {
    ground: Ground,
    /// Of each point of the blocks its edge comes into: how far outside it is,
    /// but for the larger mountains, and how far round.
    edge: Vec<(f32, f32)>,
    /// How far down the map the row is, of all of it, and how far down in each
    /// grain.
    down: f32,
    grains: [f32; 2],
}

struct Frame {
    lights: Arc<[Lights; 2]>,
    least: i16,
    hush: Vec<i16>,
    /// From which point of the map on the ground is, and how far on from that.
    from: usize,
    round: i32,
    grains: [i32; 2],
    night: u32,
    dark: [i16; 3],
    hills: Vec<f32>,
    stars: Vec<(V2, f32)>,
    bands: Bands,
    home: Home,
    earth: V2,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

fn light(v: f32) -> i16 {
    (v * 16384.0).round() as i16
}

static GLOBE: LazyLock<Globe> = LazyLock::new(|| {
    let table = |many: usize, of: &dyn Fn(f32) -> i16| (0..many).map(|n| of(n as f32)).collect::<Vec<i16>>();
    let up_to_us = |n: f32| max(1.0 - (n + 0.5) / 1024.0, 0.0).sqrt();
    Globe {
        off: (0..OFF).map(|n| {
            let off = ((n as f32 + 0.5) / 1024.0).sqrt();
            let within = smoothstep(1.0 + 0.8 / EARTH, 1.0 - 0.8 / EARTH, off);
            let glow = 0.5 * (-(off - 1.0).abs() * EARTH / 1.5).exp() + (1.0 - within) * 0.12 * (-(off - 1.0) * EARTH / 7.0).exp();
            [part(up_to_us(n as f32)), part(within), if off < GLOW { light(glow) } else { 0 }, part(min(0.5 / off, 1.0))]
        }).collect(),
        air: table(OFF, &|n| part(0.62 * (1.0 - up_to_us(n)).powf(2.6))),
        up: (0..UP).map(|n| {
            let up = min((n as f32 + 0.5) / 1024.0 - 1.0, 1.0);
            let down = clamp(0.5 - up.asin() / std::f32::consts::PI, 0.012, 0.988);
            [(down * 128.0 * 64.0).round() as i16, part(min(1.0 / max(1.0 - up * up, 1e-4).sqrt(), 8.0) / 8.0)]
        }).collect(),
        across: table(UP, &|n| (min((n + 0.5) / 1024.0 - 1.0, 1.0).asin() / TAU * 256.0 * 64.0).round() as i16),
        shine: table(SHINE, &|n| light((n / 1024.0).powi(26))),
        light: table(LIGHT, &|n| light(min((n + 0.5) / 1020.0, 1.0).powf(2.2))),
        softer: (0..SOFTER).map(|n| {
            let soft = max(n as f32 / 64.0, 1.0).log2();
            [soft.floor() as i16, part(fract(soft))]
        }).collect(),
    }
});

/// The ground in its colors, by how light it is, and the same with so much of
/// it left.
fn lights(stage: &Stage, least: i16) -> Arc<[Lights; 2]> {
    type Key = ([V3; 2], [f32; 4], f32, i16);
    static LIT: Mutex<Option<(Key, Arc<[Lights; 2]>)>> = Mutex::new(None);
    let key = ([stage.c[1], stage.c[2]], stage.look, stage.mv[3], least);
    let mut kept = LIT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, lights)) = kept.as_ref().filter(|(of, _)| *of == key) {
        return lights.clone();
    }
    let more = 0.16 * (1.0 + 0.2 * stage.mv[3]);
    let of = (0..LIGHTS).map(|n| {
        let shone = ((n as f32 + 0.5) * 16.0 / eights::ALL_NOISE * 1.08 * 1.07).powf(2.2) * 2.4;
        let look = stage.c[2].mix(stage.c[1], smoothstep(0.1, 0.6, shone)) * shone;
        let (color, past) = (look * more, look * 0.21 * smoothstep(0.12, 0.7, shone));
        [light(color.x), light(color.y), light(color.z), 0, light(past.x), light(past.y), light(past.z), 0]
    }).collect();
    let lights = Lights::new(stage, of);
    let lights = Arc::new([lights.dimmed(stage, least), lights]);
    if kept.replace((key, lights.clone())).is_none() {
        keeping(&LIT);
    }
    lights
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let (low, high) = (stage.to_sonora(0.0, 0.0), stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32));
    let (from, on) = (stage.to_sonora(0.5, 0.5), stage.to_sonora(1.0, 1.0) - low);

    // How far the moon has turned: its map, and its grains.
    let turned = (0.0085 * f64::from(t) + 0.022 * f64::from(stage.mv[1])) / TURN + 0.36 - 0.125;
    let left = ((turned - 0.125) * ROUND / 64.0).floor() * 64.0;
    let grain = |at: f64| (at.rem_euclid(256.0) * 256.0).round() as i32;

    let mut hills = vec![0; whole((HILLS.1 * 62.0 * HILLS.2) as usize + 2)];
    eights::noise(v2(HILLS.0 * 62.0 + 0.9 * 0.0085 * t * 62.0, 3.0), v2(1.0 / HILLS.2, 0.0), &mut hills);

    // The stars, as far as the moon's edge.
    let mut stars = Vec::new();
    let edge = MIDDLE.x - (R * R - max(MIDDLE.y - low.y, high.y - MIDDLE.y).powi(2)).max(0.0).sqrt() + RIM;
    let day = stage.seed.floor();
    for i in 0..2 {
        let (size, apart) = (24.0 + 26.0 * i as f32, 30.0 * i as f32);
        let moved = (0.06 + 0.1 * i as f32) * stage.pan;
        let (first, last) = ((low + moved) / size + apart, (v2(min(high.x, edge), high.y) + moved) / size + apart);
        for y in first.y.floor() as i32..=last.y.floor() as i32 {
            for x in first.x.floor() as i32..=last.x.floor() as i32 {
                let cell = v2(x as f32, y as f32);
                let h = hash22(cell + day);
                if h.x >= 0.8 {
                    stars.push(((cell + 0.2 + 0.6 * hash22(cell + 17.0) - apart) * size - moved, 0.45 * (0.2 + 0.8 * h.y * h.y)));
                }
            }
        }
    }
    let bands = Bands::sort(stage, 8.0, stars.iter().map(|(at, _)| (at.y - STAR, at.y + STAR)));

    // Home. It comes up over the edge, straight out from it, stands awhile,
    // and goes back the same way.
    let s = fract((t + 45.0) / 92.0);
    let up = smoothstep(0.03, 0.44, s) * (1.0 - smoothstep(0.64, 0.98, s));
    let way = -0.236_f32;
    let earth = MIDDLE + (R + mix(-EARTH - 9.0, EARTH + 27.0, up)) * v2(-way.cos(), way.sin()) - 0.08 * stage.pan;
    let more = 1.0 + 0.2 * stage.mv[3];
    let home = Home {
        across_row: Even::new(f64::from((from.x - earth.x) / EARTH) * 16384.0, f64::from(on.x / EARTH) * 16384.0),
        turned: ((0.25 + fract(0.36 + 0.0032 * t)) * 256.0 * 64.0).round() as i32,
        blue: [stage.c[3].x, stage.c[3].y, stage.c[3].z].map(part),
        more: part(0.1 * more),
    };

    let dark = [stage.c[0].x, stage.c[0].y, stage.c[0].z].map(|c| light(c * more));
    let night = Lights::new(stage, vec![[dark[0], dark[1], dark[2], 0, 0, 0, 0, 0]; 8]).done()[0];
    let gone = 0.6 * (1.0 - stage.page[0]);
    let least = part(1.0 - gone);
    let hush = if gone <= 0.0 {
        Vec::new()
    } else {
        (0..whole(stage.screen.0 as usize)).map(|n| part(1.0 - gone * smoothstep(330.0, 460.0, from.x + n as f32 * on.x))).collect()
    };
    prepared(Frame {
        lights: lights(stage, least),
        least,
        hush,
        from: (left as i64).rem_euclid(ROUND as i64) as usize,
        round: ((turned * ROUND - left) * 128.0).round() as i32,
        grains: [grain(turned * 2400.0), grain(turned * 2400.0 * 2.3 + 5.0)],
        night,
        dark,
        hills: hills.iter().map(|&n| 3.4 * (f32::from(n) / eights::ALL_NOISE - 0.5)).collect(),
        stars,
        bands,
        home,
        earth,
    })
}

/// How far down the ground is, from the row's place on the moon: that of the
/// map, and that of its grains.
fn still(row: &Row, many: usize) -> Still {
    static FINER: Mutex<Option<Arc<Vec<i16>>>> = Mutex::new(None);
    let finer = FINER.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| {
        let mut finer = vec![0; whole((HILLS.1 * 190.0 * HILLS.2) as usize + 2)];
        eights::noise(v2(HILLS.0 * 190.0, 7.0), v2(1.0 / HILLS.2, 0.0), &mut finer);
        keeping(&FINER);
        Arc::new(finer)
    }).clone();
    let y = (row.y - MIDDLE.y) / R;
    let at = |n: usize| (row.x + n as f32 * row.step - MIDDLE.x) / R;
    let first = (0..many).find(|&n| at(n).hypot(y) < 1.0 + RIM / R).unwrap_or(many) / 8;
    let points = 8 * first..many;
    let up = |n: usize| max(1.0 - at(n) * at(n) - y * y, 0.0).sqrt();
    // How far round, in turns.
    let round: Vec<f64> = points.clone().map(|n| f64::from(at(n)).atan2(f64::from(max(up(n), 0.002))) / TURN).collect();
    let sun = v3(-0.9, -0.3, 0.2).normalize();
    let shade = points.clone().map(|n| {
        let day = max(v3(at(n), y, up(n)).dot(sun), 0.0);
        let shade = smoothstep(0.0, 0.85, day) * (0.55 + 0.6 * day) * smoothstep(-0.02, 0.16, up(n) + 0.03);
        part(shade.powf(1.0 / 2.2) / 1.07)
    }).collect();

    // The map is read as a graphics card would: the softer the further apart
    // two points beside each other are in it.
    let (mut size, mut toward) = (Vec::new(), Vec::new());
    for four in round.chunks_exact(4) {
        let apart = (min((four[1] - four[0]).abs() as f32, (four[3] - four[2]).abs() as f32)) * ROUND as f32;
        let soft = if apart > 1.0 { max(apart.log2() - 0.6, 0.0) } else { 0.0 };
        size.push(soft.floor() as i16);
        toward.push(part(fract(soft)));
    }
    let soft = (0..size.len()).rev().find(|&n| size[n] > 0 || toward[n] > 0).map_or(0, |n| n / 2 + 1);
    size.truncate(2 * soft);
    toward.truncate(2 * soft);

    let outside = |n: usize| (at(n).hypot(y) - 1.0) * R;
    let rim = points.clone().rev().find(|&n| outside(n) > -RIM).map_or(0, |n| n / 8 + 1 - first);
    let edge = (8 * first..8 * (first + rim)).map(|n| {
        let round = y.atan2(-at(n));
        let hill = f32::from(finer[((round - HILLS.0) * 190.0 * HILLS.2 + 0.5).clamp(0.0, finer.len() as f32 - 1.0) as usize]) / eights::ALL_NOISE - 0.5;
        (outside(n) - 1.6 * hill, (round - HILLS.0) * 62.0 * HILLS.2)
    }).collect();

    // (No further round than a place in the map has room for: that is past the
    // right edge of Sonora's own screen.)
    let round = round.iter().map(|&round| ((round + 0.125) * 262_144.0).round().clamp(-32767.0, 24_500.0) as i16).collect();
    let north = clamp(-y, -1.0, 1.0).asin().to_degrees();
    Still {
        ground: Ground::new(first, round, shade, size, toward),
        edge,
        down: 0.75 * clamp((33.75 - north) / 67.5, 0.002, 0.985),
        grains: [north * 6.6, north * 6.6 * 2.3 + 5.0],
    }
}

pub fn row(stage: &Stage, row: &mut Row) {
    static STILL: Rows<(), Still> = Rows::new();
    // What there is where the map has not come: gray all over.
    static PLAIN: [u8; 2048] = [102; 2048];
    let frame = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let still = STILL.get(stage, row, (), || still(row, many));

    let levels = stage.gray.filter(|gray| gray.levels.len() >= SIZES && gray.levels[0].w == PLAIN.len());
    let map = std::array::from_fn(|n| {
        let (wide, from) = (PLAIN.len() >> n, (frame.from >> n) + (PLAIN.len() >> n) - 1);
        let from = from % wide;
        let Some(level) = levels.map(|gray| &gray.levels[n]) else {
            return Strip { above: &PLAIN[..wide], below: &PLAIN[..wide], down: 0.0, from };
        };
        let down = still.down * level.h as f32 - 0.5;
        let line = |n: f32| &level.px[clamp(n, 0.0, level.h as f32 - 1.0) as usize * level.w..][..level.w];
        Strip { above: line(down.floor()), below: line(down.floor() + 1.0), down: down - down.floor(), from }
    });

    let disk: Vec<i16> = still.edge.iter().map(|&(far, round)| {
        if far.abs() > RIM {
            return if far < 0.0 { 32767 } else { 0 };
        }
        let at = clamp(round, 0.0, frame.hills.len() as f32 - 2.0);
        let n = at as usize;
        part(smoothstep(0.7, -0.7, far - mix(frame.hills[n], frame.hills[n + 1], fract(at))))
    }).collect();

    let mut stars = Vec::new();
    for &n in frame.bands.at(row.y) {
        let (at, bright) = frame.stars[n as usize];
        let down = row.y - at.y;
        if down.abs() >= STAR {
            continue;
        }
        let first = max((at.x - STAR - row.x) / row.step, 0.0) as usize;
        for i in first..many.min(first + (2.0 * STAR / row.step) as usize + 2) {
            let much = bright * smoothstep(STAR, 0.3, (row.x + i as f32 * row.step - at.x).hypot(down));
            if much > 0.0 {
                stars.push(Mote { at: i as u16, much: light(much) });
            }
        }
    }
    stars.sort_unstable_by_key(|star| star.at);

    let on_earth = (row.y - frame.earth.y) / EARTH;
    let block = |x: f32| (max((frame.earth.x + x * EARTH - row.x) / row.step, 0.0) as usize / 8).min(many / 8);
    let earth = if on_earth.abs() < GLOW { block(-GLOW)..(block(GLOW) + 1).min(many / 8) } else { 0..0 };

    let [dimmed, lights] = &*frame.lights;
    let sky = Sky { lights, dimmed, least: frame.least, hush: &frame.hush, round: frame.round, grains: frame.grains, night: frame.night, dark: frame.dark };
    let line = Line { map, grains: still.grains, disk: &disk, stars: &stars, earth, on_earth };
    eights::earthrise::row(stage, &sky, &still.ground, &GLOBE, &frame.home, &line, row);
}
