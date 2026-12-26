// SPDX-License-Identifier: AGPL-3.0-only

//! Guilloche: the engraver's work on a banknote. Two bands of lines braided
//! from side to side, and about the cover a rosette of three sets of nine,
//! each a circle drawn in and out many times as it goes round, on paper
//! tinted with the finest lines of all.
//!
//! Sonora measures how far each point is from every one of the 63 lines.
//! Here each line is gone along once a frame, and the pixels it touches are
//! put down for their rows (../lines.rs). The lines of a set are alike from
//! lobe to lobe, so one lobe is worked out, and turned to where the others
//! are.

use std::sync::Arc;

use crate::along::Fields;
use crate::glsl::*;
use crate::lines::{Across, Grid, Lines, turned, way};
use crate::paint::{Keeper, Kept};
use crate::whole::{self, Before, Ground, Light, Ruled, Whole, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far from its middle a line of the braids is seen, and one of the
/// rosette; and how far each is whole.
const BRAID: f32 = 0.9;
const ROSETTE: f32 = 0.95;
const WHOLE: f32 = 0.15;
/// How near the cover's middle all lines of a set come together in a dot.
const HEART: f32 = 4.0;
/// How much of its color each braid is drawn with, and each set of the
/// rosette, the outermost first.
const INKS: [f32; 7] = [0.8, 0.7, 0.75, 0.75, 0.8, 0.85, 0.92];
/// How many lines there are to a braid, and to a set of the rosette.
const LINES: usize = 9;
/// How far apart the places are that a braid is looked at.
const APART: f32 = 12.0;
/// At how many places a lobe is looked at for how much it turns.
const STEPS: usize = 64;

/// A set of lines about the cover, all in lengths of half its side.
struct Set {
    from: f32,
    gap: f32,
    deep: f32,
    lobes: f32,
    shift: f32,
    turn: f32,
}

impl Set {
    /// How much of its lines is at a place near the cover's middle, as Sonora
    /// reckons it: how far off a line is straight out from there, by how
    /// steep it is.
    fn at(&self, p: V2, body: f32) -> f32 {
        let r = p.length();
        let (next, twice) = (way(self.shift), way(self.turn));
        let mut on = way(self.lobes * atan2(p.y, p.x) + self.turn);
        let mut much = 0.0;
        for k in 0..LINES {
            let double = turned(turned(on, on), twice);
            let off = body * (self.from + self.gap * k as f32 + self.deep * (on.y + 0.28 * double.y)) - r;
            let steep = body * self.deep * self.lobes * (on.x + 0.56 * double.x) / max(r, 1.0);
            if off * off < ROSETTE * ROSETTE * (1.0 + steep * steep) {
                much = max(much, smoothstep(ROSETTE, WHOLE, off.abs() / (1.0 + steep * steep).sqrt()));
            }
            on = turned(on, next);
        }
        much
    }
}

/// What is worked out before the first row.
enum Drawn {
    /// The braids; how high the tint's lines are lifted at each pixel across;
    /// and the paper, and what a line of the tint adds to it.
    Under(Lines, Vec<i16>, Ground<2>),
    /// A set of the rosette.
    Set(Lines),
}

struct Frame {
    middle: V2,
    body: f32,
    sets: [Set; 3],
    /// What the lines are drawn in, the braids' and then the rosette's.
    colors: [Light; 7],
    drawn: Before<Drawn, 4>,
    grain: Arc<Kept<i16>>,
    rest: Arc<Kept<i16>>,
}

/// The paper's grain, and how much of what is under the rosette still shows.
static GRAIN: Keeper<i16> = Keeper::new();
static REST: Keeper<i16> = Keeper::new();

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let middle = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0], s.art[1]), s.art[3]);
    let body = mix(s.ring[2], s.art[2], s.art[3]);
    let breath = 1.0 + 0.05 * (0.21 * t).sin();
    let set = |from, gap, deep, lobes, shift, rate: f32| Set { from, gap, deep, lobes, shift, turn: modf(rate * t, TAU) };
    let sets = [set(2.25, 0.05, 0.3, 8.0, 0.3, 0.19), set(1.72, 0.055, 0.24 * breath, 18.0, -0.26, -0.27), set(1.36, 0.052, 0.19 * breath, 12.0, 0.22, 0.33)];
    let c = s.c.map(Light::of);
    let (grain, rest) = (GRAIN.take(s), REST.take(s));
    prepared(Frame { middle, body, sets, colors: [c[3], c[1], c[2], c[5], c[2], c[3], c[1]], drawn: Before::new(), grain, rest })
}

/// How much there is of a line in an ink, by how far from its middle.
fn across(grid: &Grid, ink: usize) -> Across {
    let wide = if ink < 4 { BRAID } else { ROSETTE };
    Across::new(grid, wide, |off| INKS[ink] * smoothstep(wide, WHOLE, off))
}

/// The braids: each line is a wave that swells and shrinks as it goes, and
/// the next one a ninth of a turn on.
fn braids(s: &Stage, row: &Whole, lines: &mut Lines) {
    let (t, grid) = (s.time, lines.grid);
    let slid = v2(0.4, 0.25) * s.pan;
    let braids = [(61.0, 31.0, 0.031, 0.31 * t, 1.0), (61.0, 31.0, 0.031, 0.31 * t + 0.35, -1.0), (389.0, 36.0, 0.026, -0.27 * t, 1.0), (389.0, 36.0, 0.026, -0.27 * t + 0.35, -1.0)];
    for (ink, (mid, tall, wave, t, flip)) in braids.into_iter().enumerate() {
        let across = across(&grid, ink);
        // Where it is looked at: how far round its turn it is, how far it
        // swells there, and how fast that grows.
        let places: Vec<(f32, V2, V2)> = (0..(row.many as f32 * row.step / APART) as usize + 3)
            .map(|n| {
                let x = row.x + (n as f32 - 1.0) * APART;
                let q = x + slid.x;
                let (sin, cos) = (q * wave + modf(t, TAU)).fsin_cos();
                let (rise, fall) = (q * 0.011 + modf(0.3 * t, TAU)).fsin_cos();
                (x, v2(cos, sin), v2(0.62 + 0.38 * rise, 0.38 * 0.011 * fall) * flip * tall)
            })
            .collect();
        for k in 0..LINES {
            let on = way(k as f32 / LINES as f32 * TAU);
            let mut pen = lines.pen(&across, ink);
            for (x, at, swell) in &places {
                let at = turned(*at, on);
                let slope = swell.x * wave * at.x + swell.y * at.y;
                pen.go(grid.at(v2(*x, mid - slid.y + swell.x * at.y)), v2(1.0, slope) * (1.0 / (1.0 + slope * slope).sqrt()));
            }
        }
    }
}

/// A set of the rosette. Its lines are alike from lobe to lobe, so one lobe
/// is worked out, and turned to where the others are.
fn rosette(frame: &Frame, n: usize, lines: &mut Lines) {
    let (set, grid) = (&frame.sets[n], lines.grid);
    let across = across(&grid, 4 + n);
    let (body, middle) = (frame.body * grid.over, grid.at(frame.middle));
    // How far out or in a line is from its circle, and how that grows, and
    // how that does, by how far through a lobe.
    let at = |th: f32| {
        let ((sin, cos), (sin2, cos2)) = (th.fsin_cos(), (2.0 * th + set.turn).fsin_cos());
        let deep = set.deep * body;
        (deep * (sin + 0.28 * sin2), deep * set.lobes * (cos + 0.56 * cos2), -deep * set.lobes * set.lobes * (sin + 1.12 * sin2))
    };
    // The more a line turns, the shorter the pieces it is drawn in.
    let turning: [V2; STEPS] = std::array::from_fn(|n| {
        let (wave, rise, bend) = at((n as f32 + 0.5) * TAU / STEPS as f32);
        let r = (set.from + 4.0 * set.gap) * body + wave;
        let long = (r * r + rise * rise).sqrt();
        v2(long * TAU / (STEPS as f32 * set.lobes), (r * r + 2.0 * rise * rise - r * bend).abs() / (long * long * long))
    });
    let mut so_far = vec![0.0];
    for n in 0..STEPS {
        let most = (0..5).fold(0.0, |most, k| max(most, turning[(n + STEPS + k - 2) % STEPS].y));
        so_far.push(so_far[n] + turning[n].x * (1.2 * most.powf(0.75) + 0.02));
    }
    let many = so_far[STEPS].ceil() as usize;
    let mut step = 0;
    let places: Vec<(f32, f32, V2)> = (0..=many)
        .map(|n| {
            let to = so_far[STEPS] * n as f32 / many as f32;
            while step + 1 < STEPS && so_far[step + 1] < to {
                step += 1;
            }
            let th = (step as f32 + (to - so_far[step]) / (so_far[step + 1] - so_far[step])) * TAU / STEPS as f32;
            let (wave, rise, _) = at(th);
            (wave, rise, way(th / set.lobes))
        })
        .collect();
    for k in 0..LINES {
        let k = k as f32;
        let from = (set.from + set.gap * k) * body;
        // Where a lobe goes, by places from the cover's middle, and which way
        // it goes there.
        let lobe: Vec<(V2, V2)> = places
            .iter()
            .map(|(wave, rise, to)| {
                let r = from + wave;
                (*to * r, turned(v2(*rise, r) * (1.0 / (r * r + rise * rise).sqrt()), *to))
            })
            .collect();
        let about = lobe[many / 2].0;
        let far = lobe.iter().fold(0.0, |far, (at, _)| max(far, at.distance(about))) + 3.0;
        let mut pen = lines.pen(&across, 4 + n);
        for n in 0..=set.lobes as usize {
            let on = way((n as f32 * TAU - set.shift * k - set.turn) / set.lobes);
            let about = middle + turned(about, on);
            if grid.misses(about, about, far) {
                pen.lift();
                continue;
            }
            for (at, way) in &lobe {
                pen.go(middle + turned(*at, on), turned(*way, on));
            }
        }
    }
}

fn draw(s: &Stage, frame: &Frame, row: &Whole, part: usize) -> Drawn {
    let t = s.time;
    let mut lines = Lines::new(Grid::new(s, row.x, row.step, row.many));
    if part != 1 {
        rosette(frame, [1, 0, 0, 2][part], &mut lines);
        return Drawn::Set(lines);
    }
    braids(s, row, &mut lines);
    let wave = (0..row.light.len()).map(|i| whole::part((row.at(i) * 0.011 + modf(0.09 * t, TAU)).fsin())).collect();
    let own = s.own(1.0);
    let ground = Ground::new(s, row, 12.5, |p| {
        let paper = s.c[0].mix(s.c[4], 0.3 + 0.4 * noise(p * 0.004 + own));
        let tint = s.c[1].mix(s.c[3], 0.5 + 0.5 * (p.x * 0.006 + modf(0.07 * t, TAU)).fsin());
        [paper, (tint - paper) * 0.2]
    });
    Drawn::Under(lines, wave, ground)
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut whole = Whole::new(row);
    let (y, many) = (whole.y, whole.light.len());
    let place = [y, whole.x, whole.step];
    let [Drawn::Set(two), Drawn::Under(braids, wave, ground), Drawn::Set(one), Drawn::Set(three)] = frame.drawn.all(|part| draw(s, frame, &whole, part)) else { unreachable!() };
    let grain = frame.grain.row_at(place, many, [0.0; 2], 1.0, |kept| grain(s, &whole, kept));
    let rest = frame.rest.row_at(place, many, [frame.middle.x + 7.0 * frame.middle.y, frame.body], 1e-3, |kept| rest(frame, &whole, kept));

    // The paper, and its tint of fine lines, that rise and fall.
    let (ground, braids) = (ground.row(y), braids.row(y));
    let clear = braids.all.is_empty();
    let ruled = Ruled { at: (y + 0.4 * s.pan.y) / 4.4, lift: 5.0 / 4.4 * (y * 0.017 - 0.05 * s.time).sin(), low: 0.24, high: 0.42 };
    ruled.fill(&mut whole.light, &ground, wave, clear.then_some(&rest));
    if !clear {
        whole.dots(braids, &frame.colors);
        whole::back(&mut whole.light, &ground, &rest);
    }
    for set in [one, two, three] {
        whole.dots(set.row(y), &frame.colors);
    }
    if (y - frame.middle.y).abs() < HEART {
        heart(frame, &mut whole);
    }

    let words = 0.42 * (1.0 - s.page[0]) * smoothstep(80.0, 110.0, y) * smoothstep(372.0, 345.0, y);
    if words > 0.0 {
        let from = whole.from(340.0);
        let mut much = vec![0; many - from];
        whole::between(&mut much, |i| words * smoothstep(340.0, 470.0, whole.at(from + i)));
        whole::lay(&mut whole.light[from..], Light::of(s.c[0]), &much);
    }
    whole::show(s, &whole.light, None, Some(&grain), row);
}

/// The dot at the cover's middle, where every line of the rosette is so steep
/// that it is near.
fn heart(frame: &Frame, row: &mut Whole) {
    let off = row.y - frame.middle.y;
    let half = (HEART * HEART - off * off).sqrt();
    for i in row.within(frame.middle.x - half, frame.middle.x + half) {
        let p = v2(row.at(i), row.y) - frame.middle;
        for ((set, color), much) in frame.sets.iter().zip(&frame.colors[4..]).zip(&INKS[4..]) {
            row.light[i] = row.light[i].mix(*color, i32::from(part(much * set.at(p, frame.body))));
        }
    }
}

fn grain(s: &Stage, row: &Whole, kept: &mut Vec<i16>) {
    let mut grain = vec![0.0; row.light.len()];
    Fields::new(s).noise(v2(row.x, row.y) * 0.8, v2(row.step, 0.0) * 0.8, &mut grain);
    kept.extend(grain.iter().map(|noise| ((0.03 * noise - 0.015) * 32768.0) as i16));
}

fn rest(frame: &Frame, row: &Whole, kept: &mut Vec<i16>) {
    let body = frame.body;
    kept.resize(row.light.len(), 0);
    whole::between(kept, |i| {
        let r = v2(row.at(i), row.y).distance(frame.middle);
        1.0 - 0.72 * smoothstep(3.1 * body, 2.2 * body, r) * smoothstep(0.8 * body, body, r)
    });
}
