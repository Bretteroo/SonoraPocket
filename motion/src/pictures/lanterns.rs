// SPDX-License-Identifier: AGPL-3.0-only

//! Paper lanterns let go over a lake at dusk: a few near ones of oiled paper
//! with a flame low down in each, hundreds far off, the hills, and all of it
//! again in the water, broken by the ripples.
//!
//! The sky is one color along a row, and everything on it is more or less of a
//! few others: the color of a glow, and that of a flame. So a row adds up how
//! much there is of each, eight points at a time, for the far lanterns in
//! their squares of the sky and for the near ones where they are; and where
//! there is nothing, it is one finished color. The lake has no such rows. Each
//! of its points shows another place of the sky, and has that worked out.
//! Where the lanterns are, how each flickers, and the line of the hills are
//! found once a frame. The rows are in C (../../lanes/lanterns.c).

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::eights::lanterns::{ACROSS, BODY, FAR, Hung, LINES, Lake, Lamp, Land, Mirrored, NEAR, PAD, PAPER, PHASES, ROUND, SKIES, Seen, Square, Squares, Tables, Water};
use crate::eights::{self, Even, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Where the lake begins.
const SHORE: f32 = 392.0;
/// The far lanterns, of two sizes.
const SIZES: [Size; 2] = [Size { wide: 15.0, seed: 3.0, rise: 1.8, moved: 0.1, bright: 0.42, fine: 9 }, Size { wide: 31.0, seed: 40.0, rise: 3.2, moved: 0.2, bright: 0.7, fine: 10 }];
/// How bright the glow of a far one is, and its flame.
const GLOW: f32 = 0.24;
const FLAME: f32 = 0.55;
/// How far off a near one's glow ends, across and down, in lanterns, and how
/// much a glow is drawn out.
const ENDS: V2 = v2(3.2, 3.4);
const DRAWN: f32 = 0.86 * 0.86;
/// What the lake's places are told from, and the height its sky begins at.
const MIDDLE: V2 = v2(400.0, 258.0);
const LOWEST: f32 = 110.0;
/// The two kinds of ripple: how fine each is across the lake.
const RIPPLES: [f32; 2] = [0.028, 0.05];

/// The far lanterns of a size: how large the square of sky is that each has,
/// where their numbers begin, how fast they rise, how far the page and the
/// wheel move them, how bright they are, and how finely the lake reads a
/// square, as a power of two.
struct Size {
    wide: f32,
    seed: f32,
    rise: f32,
    moved: f32,
    bright: f32,
    fine: i32,
}

/// The squares of a size that can be in sight: how many to a row, which is the
/// first, and how much of a glow there is at each point across one.
struct Sky {
    squares: Vec<Square>,
    wide: usize,
    first: [f64; 2],
    sides: Vec<i16>,
    line: usize,
}

/// Where a near lantern is, how large, and how it is turned.
struct Near {
    at: V2,
    r: f32,
    sin: f32,
    cos: f32,
}

struct Frame {
    skies: [Sky; 2],
    near: Vec<Near>,
    lamps: Vec<Lamp>,
    colors: Arc<Colors>,
    hills: Vec<i16>,
    highest: f32,
    lake: Lake,
    glow: [i16; 3],
    flame: [i16; 3],
    ground: [i16; 3],
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|c| (c * 16384.0).round() as i16)
}

/// A number of a lantern's own size, in 8192ths of that.
fn on_it(v: f32) -> i16 {
    (v * 8192.0).round() as i16
}

/// The glow of a far lantern and its flame, by how far off a point is times
/// itself, in 128ths; the first in 8ths from 8 on. And the glow of a near one.
static FAR_GLOW: LazyLock<Vec<i16>> = LazyLock::new(|| (0..FAR).map(|n| part((-(if n < 1024 { n as f32 / 128.0 } else { 8.0 + (n - 1024) as f32 / 8.0 }).sqrt() / 1.9).exp())).collect());
static FAR_FLAME: LazyLock<Vec<i16>> = LazyLock::new(|| (0..BODY).map(|n| part(smoothstep(1.0, 0.35, (n as f32 / 128.0).sqrt()))).collect());
static NEAR_GLOW: LazyLock<Vec<i16>> = LazyLock::new(|| (0..NEAR).map(|n| part((-1.55 * ((n as f32 + 0.5) / 128.0).sqrt()).exp())).collect());

/// A near lantern by how far down it a point is, in 256ths from 1.25 above its
/// middle on: how wide it is there, and one over that; how light, and how much
/// its flame makes of that at the most.
static ON_LINES: LazyLock<Vec<[i16; 4]>> = LazyLock::new(|| {
    (0..LINES).map(|n| {
        let y = (n as f32 + 0.5) / 256.0 - 1.25;
        let wide = 0.68 - 0.13 * y - 0.16 * smoothstep(0.45, 1.0, -y);
        let low = smoothstep(-1.0, 0.9, y);
        let flame = 0.55 * (-4.5 * (y - 0.62) * (y - 0.62)).exp();
        [on_it(wide), on_it(1.0 / wide), ((0.24 + 0.85 * low * low) * 16384.0) as i16, (flame * 16384.0) as i16]
    }).collect()
});
/// By how far to either side of its middle, in 256ths: how much of what the
/// flame makes there is, and where its crown and its mouth end.
static ON_SIDES: LazyLock<Vec<[i16; 4]>> = LazyLock::new(|| {
    (0..ACROSS).map(|n| {
        let x = (n as f32 + 0.5) / 256.0;
        [part((-4.5 * x * x).exp()), on_it(0.22 * x * x - 1.02), on_it(0.92 + 0.05 * (x * 2.2).cos()), 0]
    }).collect()
});
/// By how far to its side, in 1024ths of the way: how much its round is turned
/// away, and the folds of its paper.
static FOLDS: LazyLock<Vec<i16>> = LazyLock::new(|| {
    (0..ROUND).map(|n| {
        let x = n as f32 / 1024.0;
        part((0.55 + 0.45 * (1.0 - x * x).sqrt()) * (0.93 + 0.07 * (x * 7.0).cos()))
    }).collect()
});

/// What goes by the style's colors: the paper by how lit it is, and the sky by
/// how far down it is, with how much there is there of the smallest lanterns.
struct Colors {
    of: [V3; 5],
    paper: Vec<[i16; 4]>,
    skies: Vec<[i16; 4]>,
}

fn sky(c: &[V3; 5], y: f32) -> V3 {
    let dusk = if y <= SHORE { (-(SHORE - y) / 46.0).fexp() } else { 0.0 };
    c[0].mix(c[1], smoothstep(40.0, 390.0, y)) + c[4] * (0.5 * dusk)
}

fn small_ones(y: f32) -> f32 {
    smoothstep(60.0, 330.0, y)
}

fn colors(stage: &Stage) -> Arc<Colors> {
    static KEPT: Mutex<Option<Arc<Colors>>> = Mutex::new(None);
    let of = [0, 1, 2, 3, 4].map(|n| stage.c[n]);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = kept.as_ref().filter(|kept| kept.of == of) {
        return kept.clone();
    }
    let paper = (0..PAPER).map(|n| {
        let lit = (n as f32 + 0.5) * 32.0 / 16384.0 * 1.5;
        let [r, g, b] = light(of[4].mix(of[2].mix(of[3], smoothstep(0.35, 1.25, lit)), smoothstep(0.05, 0.6, lit)) * (lit * 0.62));
        [r, g, b, part(smoothstep(0.7, 1.4, lit))]
    }).collect();
    let skies = (0..SKIES).map(|n| {
        let y = LOWEST + (n as f32 + 0.5) / 4.0;
        let [r, g, b] = light(sky(&of, y));
        [r, g, b, part(small_ones(y))]
    }).collect();
    let new = Arc::new(Colors { of, paper, skies });
    if kept.replace(new.clone()).is_none() {
        keeping(&KEPT);
    }
    new
}

/// How far across the wind has the far lanterns of a size at a height.
fn blown(stage: &Stage, size: &Size, y: f32) -> f32 {
    stage.time * 0.07 + (y + size.moved * stage.pan.y) * 0.01 + size.seed
}

fn squares(stage: &Stage, size: &Size, step: f32, from: V2, to: V2) -> Sky {
    let up = f64::from(stage.time) * f64::from(size.rise);
    let moved = size.moved * stage.pan;
    let cell = |at: f32, moved: f64| ((f64::from(at) + moved) / f64::from(size.wide)).floor();
    let (left, right) = (cell(from.x - 5.0, moved.x.into()), cell(to.x + 5.0, moved.x.into()));
    let (top, bottom) = (cell(from.y, f64::from(moved.y) + up), cell(to.y, f64::from(moved.y) + up));
    let (wide, high) = ((right - left) as usize + 1, (bottom - top) as usize + 1);
    let day = stage.seed.floor();
    let mut squares = Vec::with_capacity(wide * high);
    for y in 0..high {
        for x in 0..wide {
            let cell = v2((left + x as f64) as f32, (top + y as f64) as f32) + size.seed;
            let h = hash22(cell + day);
            squares.push(if h.x < 0.56 {
                Square::default()
            } else {
                let at = 0.25 + 0.5 * hash22(cell + 9.0);
                Square { at: [part(at.x), part(at.y)], bright: part(0.55 + 0.45 * h.y), larger: (1024.0 / (0.045 + 0.035 * h.y)) as i16 }
            });
        }
    }
    let line = PAD + (size.wide / step) as usize + 24;
    let sides = (0..PHASES * line).map(|n| {
        let at = ((n % line) as f32 - PAD as f32 + ((n / line) as f32 + 0.5) / PHASES as f32) * step / size.wide;
        part(smoothstep(0.0, 0.22, min(at, 1.0 - at)))
    }).collect();
    Sky { squares, wide, first: [left, top], sides, line }
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let from = stage.to_sonora(0.5, 0.5);
    let on = stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0);
    let many = whole(stage.screen.0 as usize);
    let last = from.x + many as f32 * on.x;

    // (The ripples show as much as 32 more to either side.)
    let skies = [0, 1].map(|k| squares(stage, &SIZES[k], on.x, v2(from.x - 34.0, 0.0), v2(last + 34.0, 404.0)));

    let day = stage.seed.floor();
    let (mut near, mut lamps) = (Vec::new(), Vec::new());
    for i in 0..11 {
        let f = i as f32;
        let h = hash22(v2(f, 11.0 + day));
        let close = f / 10.0;
        let r = 9.0 + 30.0 * close * close;
        let span = 520.0 + 5.0 * r;
        let up = (t * f64::from(4.0 + 8.5 * close) + f64::from(h.y * span)).rem_euclid(f64::from(span)) as f32;
        let at = v2(fract(0.618 * f + 0.21) * 760.0 + 20.0 + (8.0 + 14.0 * close) * (stage.time * 0.11 + 6.0 * h.x).fsin(), 400.0 + 2.0 * r - up) + (0.15 + 0.6 * close) * stage.pan;
        let flick = 0.86 + 0.14 * noise(v2(stage.time * 4.0, 9.0 * f)) + 0.35 * stage.mv[3];
        let (sin, cos) = (0.1 * (stage.time * 0.4 + 7.0 * h.y).fsin()).fsin_cos();
        let much = 0.5 + 0.5 * close;
        let place = |v: f32| (v * 64.0).clamp(-32767.0, 32767.0) as i16;
        near.push(Near { at, r, sin, cos });
        lamps.push(Lamp {
            glow: part(0.3 * 0.62 * much * flick),
            light: part(flick / 1.5),
            much: part(much),
            shine: part(0.34 * much),
            edge: part(r / 1.8 / 32.0),
            at: [place(at.x - MIDDLE.x), place(at.y - MIDDLE.y)],
            turned: [part(8.0 * cos / r), part(8.0 * sin / r)],
            unused: 0,
        });
    }

    // The hills, at every fourth point, and even between those.
    let begins = stage.own(1.0).x;
    let hill = |x: f32| {
        let x = x + 0.12 * stage.pan.x;
        -5.0 - 38.0 * fbm3(v2(x * 0.0062 + begins, 2.0)) * smoothstep(-120.0, 260.0, (x - 470.0).abs())
    };
    let nodes: Vec<f32> = (0..=many / 4).map(|n| hill(from.x + (4 * n) as f32 * on.x)).collect();
    let hills = (0..many).map(|n| (mix(nodes[n / 4], nodes[n / 4 + 1], (n % 4) as f32 / 4.0) * 512.0) as i16).collect();

    let ripples = RIPPLES.map(|fine| {
        let first = (from.x * fine).floor();
        (0..many).map(|n| {
            let at = (from.x + n as f32 * on.x) * fine - first;
            let f = fract(at);
            (at as i16, part(f * f * f * (f * (f * 6.0 - 15.0) + 10.0)))
        }).unzip()
    });
    let [(corner, past), (corners, pasts)] = ripples;
    let bright = |much: f32| SIZES.map(|size| part(size.bright * much));
    prepared(Frame {
        skies,
        near,
        lamps,
        colors: colors(stage),
        hills,
        highest: SHORE + nodes.iter().copied().fold(0.0, min),
        lake: Lake::new([corner, corners], [past, pasts], bright(GLOW), bright(FLAME)),
        glow: light(stage.c[2]),
        flame: light(stage.c[3]),
        ground: light(stage.c[0] * 0.5),
    })
}

/// A near lantern in a row of so many points, if it comes into it.
fn hung(n: usize, near: &Near, row: &Row, many: usize) -> Option<Hung> {
    let Near { at, r, sin, cos } = *near;
    let dy = row.y - at.y;
    // Its glow ends at the sides of a box that is turned as it is.
    let (mut low, mut high) = ((sin * dy - ENDS.x * r) / cos, (sin * dy + ENDS.x * r) / cos);
    if sin.abs() > 1e-5 {
        let (a, b) = ((-ENDS.y * r - cos * dy) / sin, (ENDS.y * r - cos * dy) / sin);
        (low, high) = (max(low, min(a, b)), min(high, max(a, b)));
    } else if (cos * dy).abs() > ENDS.y * r {
        return None;
    }
    let point = |x: f32| (at.x + x - row.x) / row.step;
    let (first, last) = (max(point(low), 0.0).ceil(), min(point(high), many as f32 - 1.0).floor());
    if first > last {
        return None;
    }
    let (first, last) = (first as usize, last as usize);
    let dx = |n: usize| row.x + n as f32 * row.step - at.x;
    // How far from its middle a point is, as its glow goes, times itself: that
    // is so much, and more by how far across it is from the nearest, times
    // itself.
    let (a, b, c) = (cos * cos + DRAWN * sin * sin, cos * sin * dy * (DRAWN - 1.0), (sin * sin + DRAWN * cos * cos) * dy * dy);
    let out = Even::new(f64::from(a.sqrt() * (dx(first / 8 * 8) + b / a) / r) * 4096.0, f64::from(a.sqrt() * row.step / r) * 4096.0);

    let half = 0.82 * r + 1.0;
    let aslant = sin.abs() * half;
    let blocks = if cos * dy > -1.03 * r - 1.0 - aslant && cos * dy < 0.98 * r + 1.0 + aslant {
        let middle = sin * dy / cos;
        let block = |x: f32| max(point(x), 0.0) as usize / 8;
        block(middle - half / cos).max(first / 8)..(block(middle + half / cos) + 1).min(last / 8 + 1)
    } else {
        0..0
    };
    let begins = dx(8 * blocks.start);
    let on = |at: f32, step: f32| Even::new(f64::from(at / r) * 8192.0, f64::from(step * row.step / r) * 8192.0);
    Some(Hung::new(n, first..last + 1, out, (c - b * b / a) / (r * r) * 512.0, blocks, [on(cos * begins - sin * dy, cos), on(sin * begins + cos * dy, sin)]))
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let tables = Tables {
        far: &FAR_GLOW,
        body: &FAR_FLAME,
        near: &NEAR_GLOW,
        lines: &ON_LINES,
        across: &ON_SIDES,
        round: &FOLDS,
        paper: &frame.colors.paper,
        glow: frame.glow,
        flame: frame.flame,
    };
    if row.y > SHORE {
        return water(stage, frame, &tables, many, row);
    }
    let squares = [0, 1].map(|k| {
        let (size, sky) = (&SIZES[k], &frame.skies[k]);
        let much = size.bright * if k == 0 { small_ones(row.y) } else { 1.0 };
        let down = (f64::from(row.y + size.moved * stage.pan.y) + f64::from(stage.time) * f64::from(size.rise)) / f64::from(size.wide) - sky.first[1];
        let f = down.fract() as f32;
        let left = (sky.first[0] * f64::from(size.wide)) as f32 - size.moved * stage.pan.x - 5.0 * blown(stage, size, row.y).fsin();
        Squares {
            at: &sky.squares[down as usize * sky.wide..][..sky.wide],
            left: (left - row.x) / row.step,
            wide: size.wide / row.step,
            sides: &sky.sides,
            line: sky.line,
            down: part(f),
            side: part(smoothstep(0.0, 0.22, min(f, 1.0 - f))),
            glow: part(much * GLOW),
            flame: part(much * FLAME),
        }
    });
    let hung: Vec<Hung> = frame.near.iter().enumerate().filter_map(|(n, near)| hung(n, near, row, many)).collect();
    let land = (row.y > frame.highest - 0.7).then(|| Land { hills: &frame.hills, high: row.y - SHORE, ground: frame.ground });
    eights::lanterns::sky(stage, &tables, &squares, &frame.lamps, &hung, light(sky(&frame.colors.of, row.y)), land, row);
}

fn water(stage: &Stage, frame: &Frame, tables: &Tables, many: usize, row: &mut Row) {
    let deep = row.y - SHORE;
    let t = f64::from(stage.time);
    // How far the ripples move what is seen: across, and down.
    let sway = [(1.2 + 0.2 * deep) * 5.0, 22.0];
    let corners = frame.lake.corners();
    let lines = [f64::from(deep) * 0.8 - t * 0.9, f64::from(deep) * 0.55 + t * 0.7];
    let line: [Vec<i16>; 2] = [0, 1].map(|k| {
        let (first, y) = ((frame_left(stage) * RIPPLES[k]).floor(), lines[k].floor());
        let f = (lines[k] - y) as f32;
        let on = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        let at = |n: usize, y: f64| hash2(v2(first + n as f32, y as f32));
        (0..corners[k]).map(|n| part(mix(at(n, y), at(n, y + 1.0), on))).collect()
    });
    let shows = SHORE - deep * 4.6;
    let far = [0, 1].map(|k| {
        let (size, sky) = (&SIZES[k], &frame.skies[k]);
        let places = (1 << size.fine) as f32 / size.wide;
        let moved = size.moved * stage.pan;
        // The wind has them farther across by how high they are; close to one
        // height that is as good as even.
        let (sin, cos) = blown(stage, size, shows).fsin_cos();
        let left = MIDDLE.x + moved.x + 5.0 * sin + 0.05 * cos * (MIDDLE.y - shows);
        let up = f64::from(MIDDLE.y + moved.y) + t * f64::from(size.rise);
        Mirrored {
            at: &sky.squares,
            wide: sky.wide,
            fine: size.fine,
            across: part(places / 64.0),
            down: part(places / 128.0),
            aslant: part(0.05 * cos * places / 128.0),
            from: [(f64::from(left), 0), (up, 1)].map(|(at, n)| ((at / f64::from(size.wide) - sky.first[n]) * f64::from(1 << size.fine)) as f32),
        }
    });
    let seen: Vec<Seen> = frame.near.iter().enumerate().filter_map(|(n, near)| {
        let (cos, sin) = (near.cos * near.r, near.sin.abs() * near.r);
        let ends = v2(ENDS.x * cos + ENDS.y * sin + 0.5 * sway[0], ENDS.y * cos + ENDS.x * sin + 0.5 * sway[1]);
        let block = |x: f32| (max((x - row.x) / row.step, 0.0) as usize / 8).min(many / 8);
        let (from, to) = (block(near.at.x - ends.x), (block(near.at.x + ends.x) + 1).min(many / 8));
        ((near.at.y - shows).abs() < ends.y && from < to).then(|| Seen { lamp: n as i32, from: from as i32, to: to as i32 })
    }).collect();
    let water = Water {
        far,
        line: [&line[0], &line[1]],
        sway: [(sway[0] * 64.0) as i16, (sway[1] * 128.0) as i16],
        across: Even::new(f64::from(row.x - MIDDLE.x - 0.5 * sway[0]) * 64.0, f64::from(row.step) * 64.0),
        down: (shows - 0.5 * sway[1] - MIDDLE.y) * 128.0,
        much: part(0.6 * smoothstep(-2.0, 7.0, deep)),
        seen: &seen,
    };
    eights::lanterns::lake(stage, tables, &frame.lake, &frame.colors.skies, &frame.lamps, &water, row);
}

/// How far across Sonora's screen the first point of a row is.
fn frame_left(stage: &Stage) -> f32 {
    stage.to_sonora(0.5, 0.5).x
}
