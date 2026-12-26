// SPDX-License-Identifier: AGPL-3.0-only

//! Knotwork: a page of an old book, where a great wheel of knots goes round
//! the lens: plaits, rings, and a field of bands over and under each other,
//! with gold between, on vellum.
//!
//! Each ring of it is one figure many times over (../wheel.rs). Of a plait,
//! one of these is kept as a small picture, and read wherever it has turned
//! to; a link of the chain, or a band of the field, is looked up by how far
//! off it a pixel is. With the colors comes how much of the ground still
//! shows, as that is stippled in a grid of its own, and grained. The gold
//! depends on nothing but how far out it is, and is laid on where a row
//! comes to it.

use std::sync::{Arc, OnceLock};

use crate::along::Fields;
use crate::eights::Held;
use crate::eights::{self, Even};
use crate::fours::{Four, four};
use crate::glsl::*;
use crate::lines::Grid;
use crate::paint::{Keeper, Kept};
use crate::threads::Pool;
use crate::wheel::{FIELD, FIELD_OVER, Figure, Knots, LINK, LINK_FROM, LINK_ON, Lasting, Leaf, PLACES, Place, Ring, Rounds, places, places_in, turn};
use crate::whole::{self, Before, Light};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel, and the arc its rows start on.
const MIDDLE: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// Where each ring ends, from the arc out, the outermost first, and where the
/// last one would.
const ENDS: [f32; 6] = [162.0, 87.0, -78.0, -152.0, -330.0, -600.0];
/// How many places of a plait are kept to a pixel, about the middle and out
/// from it.
const FINE: V2 = v2(2.0, 3.0);
/// How far off the arc the gold is, about which rings, and how far from the
/// middle of it its lines are.
const GOLD: [f32; 5] = [155.0, 87.0, -78.0, -152.0, -330.0];
/// How far from the middle of a red dot it is seen.
const DOT: f32 = 2.1;
/// How much of the page's own color is mixed into everything on it.
const PAGE: f32 = 0.08;

struct Frame {
    rings: Arc<Before<Drawn, 5>>,
    places: Arc<Kept<Place>>,
    grain: Arc<Kept<i16>>,
    tone: Arc<Kept<i16>>,
    /// How far the wheel has turned, which way that is, and the light on the
    /// gold.
    turned: f64,
    way: (f64, f64),
    light: u32,
    /// How much of the page lies over each pixel, where there is a list.
    veil: OnceLock<Vec<i16>>,
    /// The red dots, from the top down.
    dots: OnceLock<Vec<V2>>,
    pool: Pool<Room>,
}

/// A color, and how much is left of what is beneath.
type Texel = [f32; 4];

/// What is known of a ring.
struct Drawn {
    knots: Knots,
    figure: Figure,
}

#[derive(Default)]
struct Room {
    noise: Vec<i16>,
    light: Vec<Light>,
}

static RINGS: Lasting<Before<Drawn, 5>> = Lasting::new();
static GRAIN: Keeper<i16> = Keeper::new();
static TONE: Keeper<i16> = Keeper::new();

pub fn prepare(s: &Stage) -> Prep {
    let turned = 0.0045 * f64::from(s.time) + 0.045 * f64::from(s.mv[1]);
    prepared(Frame {
        rings: RINGS.take(s, Before::new),
        places: PLACES.take(s),
        grain: GRAIN.take(s),
        tone: TONE.take(s),
        turned,
        way: turned.sin_cos(),
        light: turn(0.4 * (f64::from(s.time) * 0.3).sin()),
        veil: OnceLock::new(),
        dots: OnceLock::new(),
        pool: Pool::new(),
    })
}

/// A color, with as much of the page's own in it as everything has.
fn paged(s: &Stage, color: V3) -> V3 {
    color.mix(s.c[0], PAGE)
}

/// Lay a color over what is there, `much` of it.
fn over(look: &mut Texel, color: V3, much: f32) {
    for (look, to) in look.iter_mut().zip([color.x, color.y, color.z, 0.0]) {
        *look += (to - *look) * much;
    }
}

fn shade(look: &mut Texel, much: f32) {
    for look in look {
        *look *= 1.0 - much;
    }
}

/// A plait of three about a circle `mid` out from the arc, `high` its half
/// height, `wide` half a band. The band on top at a place is painted, with
/// its edges and its shadow.
fn plait(s: &Stage, on: f32, far: &[f32], looks: &mut [Texel], many: f32, mid: f32, high: f32, wide: f32, hues: [usize; 3]) {
    let bands: [(f32, f32, f32, V3); 3] = std::array::from_fn(|i| {
        let ph = (on + i as f32 / 3.0) * TAU;
        (high * ph.sin(), high * many * ph.cos(), (2.0 * ph).sin(), s.c[hues[i]])
    });
    for (look, r) in looks.iter_mut().zip(far) {
        let v = r - ARC - mid;
        let mut top = -9.0;
        for (y, steep, z, hue) in &bands {
            let long = 1.0 + (steep / r) * (steep / r);
            let off = v - y;
            if off * off >= (wide + 5.0) * (wide + 5.0) * long || *z <= top {
                continue;
            }
            let d = off.abs() / long.sqrt();
            if d < wide + 0.8 {
                let side = off / wide;
                // A band is a color between two fine lines, with a paler line
                // down its middle.
                let paint = (*hue * (0.99 - 0.07 * side)).mix(s.c[0], 0.72 * smoothstep(0.24, 0.1, side.abs()));
                over(look, paint.mix(s.c[5], smoothstep(wide - 2.6, wide - 1.4, d)), smoothstep(wide + 0.7, wide - 0.7, d));
                top = *z;
            } else {
                // Just beside one that goes over, what is beneath is in its
                // shade, and has a gap.
                shade(look, 0.34 * smoothstep(wide + 5.0, wide, d));
            }
        }
    }
}

/// The rings laced through every eye of the great plait.
fn bosses(s: &Stage, on: f32, far: &[f32], looks: &mut [Texel]) {
    let x = (fract(on * 3.0 + 0.25) - 0.5) / 3.0 * TAU / 25.0;
    for (look, r) in looks.iter_mut().zip(far) {
        let at = v2(x * r, r - ARC - 4.0);
        let boss = at.length() - 5.2;
        if boss < 0.7 {
            over(look, s.c[5], smoothstep(0.7, -0.7, boss));
            let light = 0.35 * smoothstep(3.0, 0.0, (at + v2(1.2, 1.2)).length());
            over(look, s.c[4].mix(s3(1.0), light), smoothstep(0.7, -0.7, boss + 1.5));
        }
    }
}

/// What a band is by how far off its middle: its paint, as much as there is
/// of it, and how much is left of what is beneath, in `ALL`.
fn band(s: &Stage, hue: usize, pale: f32, inked: f32, covers: f32, shadow: f32) -> Four {
    let paint = s.c[hue].mix(s.c[0], pale).mix(s.c[5], inked) * (covers * (1.0 - PAGE));
    let mut out = four(paint);
    out[3] = whole::part((1.0 - covers) * (1.0 - shadow));
    out
}

/// Rings, each through the next: over its neighbor above, and under it below.
fn chain(s: &Stage) -> Vec<Four> {
    [3, 4].into_iter().flat_map(|hue| [0.0, 0.3].map(|shadow| (hue, shadow))).flat_map(|(hue, shadow)| {
        (0..LINK).map(move |n| {
            // (What is before the first and after the last is there too.)
            if n == 0 || n == LINK - 1 {
                return [0, 0, 0, i16::MAX];
            }
            let l = ((LINK_FROM + (n as f32 + 0.5) * LINK_ON).sqrt() - 27.0).abs();
            band(s, hue, 0.7 * smoothstep(0.26, 0.1, l / 5.4), smoothstep(3.6, 4.6, l), smoothstep(6.1, 4.8, l), if l >= 5.4 { shadow * smoothstep(10.0, 5.4, l) } else { 0.0 })
        })
    }).collect()
}

/// A field of knots: every band laid cornerwise, over one and under one.
fn field(s: &Stage) -> Vec<Four> {
    [2, 4].into_iter().flat_map(|hue| [0.0, 0.3].map(|shadow| (hue, shadow))).flat_map(|(hue, shadow)| {
        (0..FIELD).map(move |n| {
            let l = (n as f32 + 0.5) / FIELD_OVER;
            band(s, hue, 0.7 * smoothstep(2.2, 1.0, l), smoothstep(5.6, 6.8, l), smoothstep(8.2, 6.9, l), if l >= 7.6 { shadow * smoothstep(12.0, 7.6, l) } else { 0.0 })
        })
    }).collect()
}

/// One of the rings.
fn draw(s: &Stage, n: usize) -> Drawn {
    let pixel = s.to_sonora(0.0, 1.0).y - s.to_sonora(0.0, 0.0).y;
    let nearest = MIDDLE.x - s.to_sonora(s.screen.0 as f32, 0.0).x;
    let (inside, outside) = (max(ARC + ENDS[n + 1], nearest - pixel), ARC + ENDS[n]);
    let kept = |many, of: &dyn Fn(f32, &[f32], &mut [Texel])| {
        Figure::Plait(Ring::new(inside, outside, many, FINE, pixel, |on, far, looks| {
            looks.fill([0.0, 0.0, 0.0, 1.0]);
            of(on, far, looks);
            for look in looks {
                for (look, page) in look.iter_mut().zip([s.c[0].x, s.c[0].y, s.c[0].z, 0.0]) {
                    *look += (page - *look) * PAGE;
                }
            }
        }))
    };
    let figure = match n {
        0 => kept(54, &|on, far, looks| plait(s, on, far, looks, 54.0, 121.0, 20.0, 7.6, [2, 4, 2])),
        1 => kept(25, &|on, far, looks| {
            plait(s, on, far, looks, 25.0, 4.0, 46.0, 12.5, [2, 3, 4]);
            bosses(s, on, far, looks);
        }),
        2 => Figure::Chain(chain(s)),
        3 => Figure::Field(field(s)),
        _ => kept(22, &|on, far, looks| plait(s, on, far, looks, 22.0, -376.0, 24.0, 8.6, [3, 2, 3])),
    };
    // Behind each run of knots the ground is filled: a deep color, or
    // stippled.
    let (hue, pale, dots) = [(3, 0.7, 0.0), (4, 0.72, 0.5), (2, 0.74, 0.0), (3, 0.76, 0.42), (4, 0.7, 0.0)][n];
    let ground = s.c[hue].mix(s.c[0], pale);
    // (A plait has what is left of it as a byte, and half as large.)
    let as_kept = |v: f32| (v * 256.0 + 0.5).floor() / 256.0;
    let (page, left) = match figure {
        Figure::Plait(_) => (v3(as_kept(s.c[0].x * PAGE), as_kept(s.c[0].y * PAGE), as_kept(s.c[0].z * PAGE)), 0.5 * as_kept(1.0 - PAGE)),
        _ => (s.c[0] * PAGE, 1.0),
    };
    let ground_of = |color: V3| four(color * (1.03 / left));
    let parts = |v: f32| (v * 128.0 + 0.5) as i16;
    let gain = |v: f32| (32767.0 / f32::from(parts(v))) as i16;
    let knots = Knots {
        ground: ground_of(paged(s, ground) - page),
        dots: ground_of((s.c[hue] - ground) * (dots * (1.0 - PAGE))),
        page: four(s.c[0] * PAGE),
        gilt: four(paged(s, s.c[4])),
        glint: four((v3(1.0, 0.92, 0.7) - s.c[4]) * (1.0 - PAGE)),
        ink: four(paged(s, s.c[5])),
        edges: [n, n + 1].map(|k| ((ARC + GOLD.get(k).copied().unwrap_or(-9000.0)) * 128.0) as i32),
        reach: parts(4.2),
        soft: parts(1.0),
        gain: gain(1.0),
        line: parts(4.0),
        line_reach: parts(1.3),
        line_soft: parts(0.8),
        line_gain: gain(0.8),
        dotted: i16::from(dots > 0.0),
    };
    Drawn { knots, figure }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let many = grid.wide;
    let from = v2(row.x, row.y) - MIDDLE;
    let places = frame.places.row_at([row.y, row.x, row.step], places_in(many), [0.0; 2], 1.0, |kept| places(from, row.step, many, kept));
    let rings = frame.rings.all(|n| draw(s, n));
    let rounds = Rounds::new(&grid, row, MIDDLE);
    // Where a pixel is on the wheel itself, however that has turned.
    let (sin, cos) = frame.way;
    let (x, y) = (f64::from(from.x), f64::from(from.y));
    let (at, on) = ([-x * cos - y * sin, -x * sin + y * cos], [-f64::from(row.step) * cos, -f64::from(row.step) * sin]);
    let veil = (s.page[0] < 1.0).then(|| {
        frame.veil.get_or_init(|| (0..many.next_multiple_of(8)).map(|i| whole::part(0.58 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - s.page[0]))).collect::<Vec<_>>())
    });
    frame.pool.with(Room::default, |room| {
        room.noise.resize((many / 2 + 1).next_multiple_of(8) + 8, 0);
        eights::noise(v2(at[0] as f32, at[1] as f32) * 0.3, v2(on[0] as f32, on[1] as f32) * 0.6, &mut room.noise);
        let leaf = Leaf {
            grain: &room.noise,
            places: &places,
            dots: [0, 1].map(|k| Even::new((at[k] / 6.2 - 0.5) * 65536.0, on[k] / 6.2 * 65536.0)),
            turn: turn(frame.turned),
            light: frame.light,
            paper: four(s.c[0]),
        };
        let held = Held::of(s);
        for (n, Drawn { knots, figure }) in rings.into_iter().enumerate() {
            let (from, to) = (rounds.first(ARC + ENDS[n]), rounds.first(ARC + ENDS[n + 1]));
            if from < to {
                let veil = veil.filter(|veil| veil[to - 1] > 0).map(|veil| &veil[..]);
                leaf.show(s, &held, knots, figure, veil, from..to, row.rgba);
            }
        }
        vellum(s, frame, row, rounds.first(ARC + ENDS[0]), &mut room.light);
    });
}

/// The skin itself, grained, and warmer in places, with lines pricked and
/// ruled that nobody wrote on, and small red dots about the edge of the work.
fn vellum(s: &Stage, frame: &Frame, row: &mut Row, many: usize, light: &mut Vec<Light>) {
    if many == 0 {
        return;
    }
    let (place, wide) = ([row.y, row.x, row.step], many.next_multiple_of(8));
    let at = |i: usize| v2(row.x + i as f32 * row.step, row.y);
    let grain = frame.grain.row_at(place, wide, [0.0; 2], 1.0, |kept| {
        let mut grain = vec![0.0; wide];
        Fields::new(s).noise(at(0) * 0.8, v2(row.step, 0.0) * 0.8, &mut grain);
        kept.extend(grain.iter().map(|noise| ((0.03 * noise - 0.018) * (1.0 - PAGE) * 32768.0) as i16));
    });
    let tone = frame.tone.row_at(place, wide, [s.pan.x, s.pan.y], 0.1, |kept| {
        let mut warm = vec![0.0; wide / 8 + 1];
        Fields::new(s).fbm(at(0) * 0.0062 + 0.05 * s.pan + 3.0, v2(8.0 * row.step, 0.0) * 0.0062, &mut warm);
        kept.resize(wide, 0);
        whole::between(kept, |i| 0.12 + 0.62 * if i % 8 == 0 { warm[i / 8] } else { 0.5 * (warm[i / 8] + warm[i / 8 + 1]) });
    });
    let rule = (fract((row.y + 0.12 * s.pan.y) / 27.0) - 0.5).abs() * 27.0;
    let rule = 0.09 * smoothstep(1.0, 0.3, 13.5 - rule);
    let shade = |v: V3| Light::of(paged(s, v.mix(s.c[5], rule)));
    light.clear();
    light.resize(wide, shade(s.c[0]));
    whole::lay(light, shade(s.c[1]), &tone);
    let red = Light::of(paged(s, v3(0.8, 0.25, 0.16)));
    let dots = frame.dots.get_or_init(|| dots(s, frame));
    for dot in dots[dots.partition_point(|dot| dot.y < row.y - DOT)..].iter().take_while(|dot| dot.y < row.y + DOT) {
        let off = row.y - dot.y;
        let half = max(DOT * DOT - off * off, 0.0).sqrt();
        let to = |x: f32| (((x - row.x) / row.step).ceil().max(0.0) as usize).min(many);
        for i in to(dot.x - half)..to(dot.x + half) {
            let much = 0.8 * smoothstep(DOT, 1.1, at(i).distance(*dot));
            light[i] = light[i].mix(red, i32::from(whole::part(much)));
        }
    }
    whole::show(s, &light[..many], None, Some(&grain), &mut Row { y: row.y, x: row.x, step: row.step, rgba: &mut row.rgba[..4 * many] });
}

/// The red dots there are on the screen, from the top down: three circles of
/// them, of the last only every second two.
fn dots(s: &Stage, frame: &Frame) -> Vec<V2> {
    let (top, end) = (s.to_sonora(0.0, 0.0).y - DOT, s.to_sonora(0.0, s.screen.1 as f32).y + DOT);
    let round = 330.0 / std::f64::consts::TAU;
    let mut all = Vec::new();
    for i in 0..3 {
        let far = ARC + 172.0 + 8.0 * i as f32;
        let shift = if i == 1 { 0.5 } else { 0.0 };
        let at = |y: f32| ((f64::from((y - MIDDLE.y) / far).asin() + frame.turned) * round + shift).floor();
        let (from, to) = (at(top), at(end));
        for n in 0..=(to - from) as usize {
            let n = from + n as f64;
            if i < 2 || n.rem_euclid(4.0) > 1.5 {
                let (sin, cos) = (((n + 0.5 - shift) / round - frame.turned) as f32).fsin_cos();
                all.push(MIDDLE + v2(-cos, sin) * far);
            }
        }
    }
    all.sort_by(|a, b| a.y.total_cmp(&b.y));
    all
}
