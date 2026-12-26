// SPDX-License-Identifier: AGPL-3.0-only

//! Over a sea of cloud at dawn: seven floors of heaped cloud, one behind the
//! other down to the horizon, that turn over as they go by, the quicker the
//! nearer they are; four peaks standing out between them with snow on their
//! faces; and a low sun with a little thin cloud high up.
//!
//! How high a floor's heaps are is the same for good in its own places, and it
//! turns over by reading them from places that go to and fro: every row a little
//! to one side, and every column a little up or down. So a floor is worked out
//! on a grid as it comes into sight, and kept (../drift.rs), and a row goes along
//! the grid, column by column. What it is lit by is worked out there too, for
//! every other point, or for the nearer floors, whose heaps are large, for every
//! fourth: a floor's edge is soft, and between two columns there is the mean.
//!
//! A row begins with the nearest floor. Where that hides everything, nothing
//! more is worked out. The peaks stand still, so how far down their skyline is at
//! each point is worked out once, and the rock and the snow on their faces are
//! kept. Only where a peak is to be seen is a row's light worked out at every
//! point, so that its edges are as firm as they were.

use std::sync::{Arc, Mutex, PoisonError};

use crate::drift::{self, Drift, Lies, Places, high_cloud, part15, reach, sixteens};
use crate::eights::Held;
use crate::eights::cloudsea::{self as rows, Crest, FLOORS, Face, Floor, HIGHEST, Look, Over, PEAKS, Peak, Place, Sky, Skyline, Wave};
use crate::glsl::*;
use crate::kept::{Once, keeping, shared};
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far apart the columns and rows of a floor's grid are at the most: of the two
/// farthest, whose heaps are the smallest, and of the others.
const FINE: [f32; 2] = [2.5, 1.25];
const COARSE: [f32; 2] = [5.0, 2.5];
/// How far the turning takes a place to and fro, for how large a floor's heaps are.
const TURNS: f64 = 0.17;
/// How many units there are across a floor to one down it.
const FLAT: f64 = 1.7;
/// How far the wheel moves the floors at the most, up and down.
const LIFTS: f32 = 0.05 * 70.0;

/// The sun, and how much of the page's slide it goes with.
const SUN: V2 = v2(176.0, 116.0);
const SUN_SLIDES: f32 = 0.04;

/// The high cloud: how large its places are in noise, how much it leans, how quickly
/// it goes, how much noise it begins at and how much further on it has all there is
/// of it, and down to where there is any.
const HIGH: [f64; 2] = [0.0034, 0.019];
const LEANS: f64 = 0.004;
const HIGH_GOES: f64 = 0.006;
const THINS: [f32; 2] = [0.52, 0.28];
const LOWEST: f32 = 170.0 + LIFTS;

/// A floor, from the farthest on: how large its heaps are, how far down it lies, how
/// quickly it goes, how much of the page's slide it goes with, and within how much of
/// how large its heaps are its edge goes over.
struct Lie {
    number: f32,
    near: f32,
    size: f32,
    level: f32,
    pace: f32,
    slides: f32,
    soft: f32,
}

impl Lie {
    fn new(f: usize) -> Lie {
        let number = f as f32;
        let near = number / 6.0;
        Lie {
            number,
            near,
            size: 44.0 + number * (26.0 + 5.0 * number),
            level: 188.0 + number * (24.0 + 4.4 * number),
            pace: 5.5 + 5.2 * number,
            slides: 0.1 + 0.07 * number,
            soft: 0.075 + 0.07 * (1.0 - near),
        }
    }

    /// From where on there is nothing but this floor, or a nearer one.
    fn covers(&self) -> f32 {
        self.level + (0.12 + self.soft) * self.size
    }

    /// The first and the last place down the screen that it is looked for at.
    fn seen(&self) -> [f32; 2] {
        let highest = self.level - (0.5 + 0.95 * HIGHEST - 0.12) * self.size;
        let next = self.number as usize + 1;
        [highest.max(-LIFTS), if next < FLOORS { Lie::new(next).covers() + 2.0 } else { f32::MAX }]
    }
}

/// A peak: which floor it stands behind, where its top is, how steep it is, what its
/// ridges are made from, and how much of the page's slide and the wheel's turning it
/// goes with. The nearest is the first.
struct Stands {
    behind: usize,
    top: V2,
    steep: f32,
    seed: f32,
    slides: f32,
}

const STANDS: [Stands; PEAKS] = [
    Stands { behind: 5, top: v2(62.0, 222.0), steep: 0.66, seed: 21.0, slides: 0.2 },
    Stands { behind: 3, top: v2(742.0, 142.0), steep: 0.72, seed: 12.0, slides: 0.12 },
    Stands { behind: 2, top: v2(356.0, 112.0), steep: 0.8, seed: 7.0, slides: 0.08 },
    Stands { behind: 1, top: v2(604.0, 134.0), steep: 0.66, seed: 2.0, slides: 0.05 },
];

impl Stands {
    /// How far below its top its skyline is, so far to one side of that.
    fn rise(&self, x: f32) -> f32 {
        let far = x.abs();
        let rough = 13.0 * (fbm(v2(x * 0.028, self.seed)) - 0.5) * smoothstep(0.0, 30.0, far) + 4.0 * (noise(v2(x * 0.16, self.seed + 3.0)) - 0.5);
        far * self.steep * (1.0 + 0.0016 * far) + rough
    }

    /// Where the line between its two faces is, so far down.
    fn line(&self, y: f32) -> f32 {
        10.0 * (y * 0.05 + self.seed).fsin() * smoothstep(0.0, 40.0, y) + 0.24 * y + 9.0 * (noise(v2(y * 0.09, self.seed)) - 0.5)
    }

    /// How far below its top it is ever seen.
    fn seen(&self) -> f32 {
        (Lie::new(self.behind).covers() + LIFTS).min(H) + 70.0 * self.slides - self.top.y
    }
}

/// What is worked out of the floors and of the high cloud so far, on grids whose
/// places are so far apart: a first frame of half the size has the same ones as those
/// after it.
struct Kept {
    apart: [[f32; 2]; 2],
    floors: [(Arc<Drift<Place>>, Arc<Drift<Crest>>); FLOORS],
    high: Arc<Drift<u8>>,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// What there is of the sun at every eighth point about the screen, as far as the
/// pages can take it: the warmth about it, its middle, and the glow that the floors
/// have from it. So many of them are before the screen's first point.
struct Sunlight {
    aside: usize,
    wide: usize,
    all: Vec<[i16; 4]>,
}
static SUNLIGHT: Once<(u32, u32), Sunlight> = Once::new();

impl Sunlight {
    fn new(from: V2, step: f32, across: usize, lines: usize) -> Sunlight {
        let eight = 8.0 * step;
        let aside = (4.0 * 26.0 * SUN_SLIDES / eight) as usize + 2;
        let wide = aside + across / 8 + 10;
        let of = |n: usize| {
            let at = from + v2(((n % wide) as f32 - aside as f32) * eight, (n / wide) as f32 * step) - SUN;
            let far = v2(at.x, 1.15 * at.y).length();
            [0.5 * (-far / 150.0).exp(), 0.95 * (-(far / 58.0).powf(1.6)).exp(), (-far / 210.0).exp(), 0.0].map(part15)
        };
        Sunlight { aside, wide, all: (0..wide * lines).map(of).collect() }
    }

    /// What there is of it in a row, for a sun that has gone so far, and how far the
    /// first point is past the first of these.
    fn row(&self, n: usize, gone: f32, step: f32) -> (&[[i16; 4]], f32) {
        let from = (self.aside as f32 - gone / (8.0 * step)).clamp(0.0, self.aside as f32 + 1.0);
        (&self.all[n * self.wide + from as usize..][..self.wide - self.aside - 2], from.fract())
    }
}

/// The rock on both faces of the peaks.
static ROCK: Once<(u32, u32), [[Face; 2]; PEAKS]> = Once::new();

/// One face of a peak: the one toward the light, or the other.
fn face(peak: &Stands, lit: bool, from: V2, step: f32, across: usize) -> Face {
    const ABOVE: usize = 8;
    let seen = peak.seen();
    // As far to either side as the skyline comes down to that, and no further than
    // the line between the faces.
    let aside = (0..800).rev().map(|n| n as f32).find(|far| far * peak.steep * (1.0 + 0.0016 * far) < seen + 12.0).unwrap_or(0.0);
    let ends = if lit { [-aside, 0.24 * seen + 20.0] } else { [-20.0, aside] };
    let point = |x: f32| ((peak.top.x + x - from.x) / step).clamp(0.0, across as f32) as usize;
    let points = point(ends[0] - 4.0 * 26.0 * peak.slides) / 8 * 8..point(ends[1] + 8.0 * step).next_multiple_of(8);
    let lines = ABOVE + (seen / step) as usize + 3;
    let mut all = vec![0; points.len() * lines];
    if !points.is_empty() {
        let size = [0.05, 0.017].map(|v| v * f64::from(step));
        let lean = if lit { 0.7 } else { -0.7 };
        let places = Places::sizes([0.05 * f64::from(from.x), 9.0 * peak.behind as f64], [size[0], 0.0], [lean * size[0], size[1]]);
        let columns = points.start as i64..points.end as i64;
        shared(all.chunks_exact_mut(points.len()).enumerate(), |(n, out)| {
            let row = n as i64 - ABOVE as i64;
            high_cloud(&places, [0.48 - 0.0035 * row as f32 * step, 0.2], columns.clone(), row, out);
        });
    }
    Face { points, above: ABOVE, all }
}

/// The skylines of the peaks, for how far the pages and the wheel have taken them.
static SKYLINES: Once<((u32, u32), V2), [Skyline; PEAKS]> = Once::new();

/// What everything goes over to at the right, on all pages but one: how much of it
/// there is at each column, and from which run on there is any.
struct Aside {
    much: Vec<i16>,
    from: usize,
}

/// What the style's colors make of the floors and the peaks.
struct Colors {
    looks: Arc<[Look; FLOORS]>,
    peaks: [[[i16; 4]; 4]; PEAKS],
}
static COLORS: Once<[V3; 6], Colors> = Once::new();

impl Colors {
    fn new(c: &[V3; 6]) -> Colors {
        let haze = c[1].mix(c[2], 0.35);
        let look = |f: usize| {
            let Lie { near, soft, .. } = Lie::new(f);
            // Lit from the upper left, low: warm there, and violet where it turns away
            // and down in the creases. The further off, the more it is lost in haze.
            let hazy = 0.62 * (1.0 - near);
            let color = |n: usize| {
                let light = (n as f32 + 0.5) / 256.0;
                let heap = c[3].mix(c[2], smoothstep(0.12, 0.86, light)).mix(c[4], 0.4 * smoothstep(0.34, 0.62, light) * smoothstep(1.0, 0.62, light));
                rows::four(heap.mix(haze, hazy))
            };
            Look { soft, colors: (0..=256).map(color).collect(), deep: c[3].mix(c[0], 0.5).mix(haze, hazy), haze, glow: 0.24 / (1.0 - hazy) }
        };
        let peak = |peak: &Stands| {
            // Rock, and snow on it, each face with colors of its own, and all of it
            // going over to the sky's further off.
            let lost = 0.5 - 0.42 * peak.behind as f32 / 6.0;
            let (rock, snow) = ([c[5].mix(c[3], 0.25), c[5].mix(c[3], 0.6)], [c[3].mix(c[0], 0.4), c[2].mix(c[4], 0.4)]);
            let bare = [rock[0] - snow[0], rock[1] - snow[1]];
            [snow[0].mix(c[0].mix(c[1], 0.55), lost), (snow[1] - snow[0]) * (1.0 - lost), bare[0] * (1.0 - lost), (bare[1] - bare[0]) * (1.0 - lost)].map(rows::four)
        };
        Colors { looks: Arc::new(std::array::from_fn(look)), peaks: STANDS.each_ref().map(peak) }
    }
}

struct Frame {
    floors: [Floor; FLOORS],
    high: Lies<u8>,
    /// How many rows of the screen the high cloud has.
    lines: usize,
    sunlight: Arc<Sunlight>,
    rock: Arc<[[Face; 2]; PEAKS]>,
    skylines: Arc<[Skyline; PEAKS]>,
    colors: Arc<Colors>,
    aside: Aside,
    held: Arc<Held>,
    from: V2,
    wide: usize,
}

/// How many points wide a column is: two, but where the screen's own points are far
/// apart.
fn wide(step: f32) -> usize {
    if step < 1.8 { 2 } else { 1 }
}

pub fn prepare(stage: &Stage) -> Prep {
    let (t, pan) = (f64::from(stage.time), stage.pan);
    let from = stage.to_sonora(0.5, 0.5);
    let step = stage.to_sonora(1.0, 0.0).x - stage.to_sonora(0.0, 0.0).x;
    let wide = wide(step);
    let (across, lines) = (sixteens(stage.screen.0 as usize), stage.screen.1 as usize);
    let runs = across / (8 * wide);
    let column = step * wide as f32;
    // (Rows are whole points apart, or as far as they are at the most.)
    let apart = |most: f32| if step < most { step * (most / step).round() } else { most };
    let grids = [[2.0 * column, apart(COARSE[1])], [column, apart(FINE[1])]];
    let grid = |f: usize| grids[usize::from(f < 2)].map(f64::from);
    let columns = |f: usize| if f < 2 { 8 * runs } else { 8 * runs.div_ceil(2) };

    // The rows of a floor's grid, from the highest place it is looked for at to the
    // lowest, wherever the turning takes them.
    let down = |f: usize| {
        let Lie { size, level, .. } = Lie::new(f);
        let row = grid(f)[1] * FLAT / f64::from(size);
        let at = |y: f32| f64::from(y - level) / f64::from(size) * FLAT;
        let [first, last] = Lie::new(f).seen();
        ((at(first) - TURNS) / row).floor() as i64 - 1..((at(last.min(H + LIFTS)) + TURNS) / row).ceil() as i64 + 4
    };
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.as_ref().is_none_or(|kept| kept.apart != grids) {
        let floors = std::array::from_fn(|f| {
            let turns = 2.0 * TURNS * f64::from(Lie::new(f).size) / grid(f)[0];
            let rows = down(f);
            let columns = columns(f) + turns as usize + 32;
            (Arc::new(Drift::new(columns, (rows.end - rows.start) as usize, |_| true)), Arc::new(Drift::new(columns, 1, |_| true)))
        });
        let high = Arc::new(Drift::new(reach(across, wide) + 32, (LOWEST / apart(COARSE[1])) as usize + 8, |&of| of > 0));
        if kept.replace(Kept { apart: grids, floors, high }).is_none() {
            keeping(&KEPT);
        }
    }
    let kept = kept.as_mut().expect("it was just made");

    let colors = COLORS.get(stage.c, || Colors::new(&stage.c));
    let floors = std::array::from_fn(|k| {
        // (The nearest is the first.)
        let f = FLOORS - 1 - k;
        let Lie { number, size, level, pace, slides, .. } = Lie::new(f);
        let ([wide, high], size, number, many) = (grid(f), f64::from(size), f64::from(number), columns(f));
        let (a, b) = (wide / size, high * FLAT / size);
        // Where in the floor's noise the screen's first point is, across it, and how far
        // below its level.
        let along = (f64::from(from.x + slides * pan.x) - t * f64::from(pace)) / size + 11.0 * number;
        let below = f64::from(from.y + 0.05 * pan.y - level) / size;
        let first = ((along - TURNS) / a).floor() as i64 - 1;
        let rows = down(f);
        let over = Over {
            columns: first..first + many as i64 + (2.0 * TURNS / a) as i64 + 10,
            across: Wave::new(along / a - first as f64, TURNS / a, 1.7 * (below * FLAT + 11.0 * number) + 0.31 * t + number, 1.7 * FLAT * f64::from(step) / size),
            sway: Wave::new(0.0, TURNS / b, 1.3 * along - 0.36 * t + 2.0 * number, 1.3 * a),
            down: [below * FLAT / b - rows.start as f64, f64::from(step) / high],
            up: Wave::new(0.25, 0.25, f64::from(from.x) * 0.0085 / (1.0 + 0.3 * number) + 0.09 * t + 1.9 * number, wide * 0.0085 / (1.0 + 0.3 * number)),
            below: [below, f64::from(step) / size],
            deeper: (b / FLAT) as f32,
            until: ((Lie::new(f).seen()[1] - 0.05 * pan.y - from.y) / step).clamp(0.0, lines as f32) as usize,
            rows,
        };
        let (cells, crests) = &mut kept.floors[f];
        Drift::reach(cells, [over.columns.clone(), over.rows.clone()], |columns, row, out| rows::heaps([0.0, 11.0 * number], [a, b], columns, row, out));
        let down = [over.rows.start as f64 * b / FLAT, b / FLAT];
        Drift::reach(crests, [over.columns.clone(), 0..1], |columns, _, out| rows::crests(cells, over.rows.clone(), down, columns, out));
        Floor::new(cells, crests, &over, &colors.looks, f, many)
    });

    // The high cloud, as far down as there is any.
    let high = [f64::from(column), f64::from(apart(COARSE[1]))];
    let own = stage.own(1.0);
    let begins = [(f64::from(own.x) - t * HIGH_GOES - LEANS * f64::from(own.y) / HIGH[1]) / HIGH[0], f64::from(own.y) / HIGH[1]];
    let over = [0, 1].map(|k| drift::Over::new((f64::from([from.x, from.y][k]) + begins[k]) / high[k], f64::from(step) / high[k]));
    let few = (((LOWEST - from.y) / step) as usize + 1).clamp(1, lines);
    let columns = over[0].all(across).start;
    let places = Places::sizes([0.0; 2], [HIGH[0] * high[0], 0.0], [LEANS * high[1], HIGH[1] * high[1]]);
    Drift::reach(&mut kept.high, [columns..columns + reach(across, wide) as i64, over[1].all(few)], |columns, row, out| high_cloud(&places, THINS, columns, row, out));
    let high = Lies::new(&kept.high, over, wide, across);

    let sunlight = SUNLIGHT.get(stage.screen, || Sunlight::new(from, step, across, lines));
    let rock = ROCK.get(stage.screen, || STANDS.each_ref().map(|peak| [true, false].map(|lit| face(peak, lit, from, step, across))));
    let skylines = SKYLINES.get((stage.screen, pan), || {
        STANDS.each_ref().map(|peak| {
            let to = from + pan * peak.slides - peak.top;
            Skyline::new((0..across).map(|n| peak.rise(to.x + n as f32 * step)), (0..lines).map(|n| to.x - peak.line(to.y + n as f32 * step)), 8 * wide, peak.seen())
        })
    });
    let aside = 0.4 * (1.0 - stage.page[0]);
    let much: Vec<i16> = (0..=8 * runs).map(|n| part15(aside * smoothstep(340.0, 470.0, from.x + n as f32 * column))).collect();
    let aside = Aside { from: much.iter().position(|&of| of > 0).map_or(runs, |n| n / 8), much };
    prepared(Frame { floors, high, lines: few, sunlight, rock, skylines, colors, aside, held: Held::of(stage), from, wide })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let n = max((row.y - frame.from.y) / row.step + 0.5, 0.0) as usize;
    let (y, c) = (row.y + 0.05 * stage.pan.y, &stage.c);
    let (sun, past) = frame.sunlight.row(n, SUN_SLIDES * stage.pan.x, row.step);
    let sky = Sky {
        plain: c[0].mix(c[0].mix(c[1], 0.8), smoothstep(-20.0, 150.0, y)).mix(c[1], smoothstep(110.0, 220.0, y)),
        warm: c[4],
        white: c[2],
        most: if n < frame.lines { 0.6 * smoothstep(170.0, 20.0, y) } else { 0.0 },
        sun,
        past,
        right: &frame.aside.much,
        from_right: frame.aside.from,
        aside: c[1],
    };
    let peaks = std::array::from_fn(|k| {
        let peak = &STANDS[k];
        let below = row.y + peak.slides * stage.pan.y - peak.top.y;
        Peak { line: &frame.skylines[k], faces: &frame.rock[k], below, seen: peak.seen(), colors: &frame.colors.peaks[k] }
    });
    rows::row(stage, &frame.floors, &peaks, &sky, (&frame.high, n.min(frame.lines - 1)), n, frame.wide, &frame.held, row);
}
