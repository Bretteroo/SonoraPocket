// SPDX-License-Identifier: AGPL-3.0-only

//! Penrose: a floor of two kinds of tiles that never repeats, with cut edges
//! that a light goes round. The floor slides under itself, so that here and
//! there three tiles turn over.
//!
//! Five sets of parallel lines say where the tiles are: there is one for
//! every crossing of two lines, and its corner is found by counting the lines
//! of every set on the way there. Once a frame, all tiles on the screen are
//! found this way, with the colors of each and of its edges. A row then
//! paints what it crosses of each (../cut.rs).

use crate::cut::{Edges, Place, Tile};
use crate::fours::Fours;
use crate::glsl::*;
use crate::lines::Grid;
use crate::paint::Bands;
use crate::whole::{ALL, Before, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How long a tile's side is, and how wide its cut edges.
const SIDE: f32 = 50.0;
const EDGE: f32 = 6.4;
struct Drawn {
    places: Vec<Place>,
    tiles: Vec<Tile>,
    bands: Bands,
    edges: Edges,
    /// How much of the way toward plain paper it goes behind the song's
    /// words, at each pixel, and from which one on.
    words: Vec<i16>,
    begin: usize,
}

struct Frame(Before<Drawn, 1>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(Before::new()))
}

/// The colors, round and round.
fn ring(s: &Stage, k: f32) -> V3 {
    let k = modf(k, 5.0);
    let i = floor(k) as usize;
    s.c[i + 1].mix(s.c[(i + 1) % 5 + 1], smoothstep(0.0, 1.0, fract(k)))
}

fn draw(s: &Stage, grid: &Grid) -> Drawn {
    let t = s.time;
    let turn = |j: usize| (j as f32 * 1.256_637_1).sin_cos();
    let way: [V2; 5] = std::array::from_fn(|j| v2(turn(j).1, turn(j).0));
    let slid: [f32; 5] = std::array::from_fn(|j| {
        let j = j as f32;
        0.2 + 0.36 * (0.083 * t + 1.256_637_1 * j).sin() + 0.2 * (0.057 * t + 2.513_274_1 * j).cos() + 0.13 * hash1(j + floor(s.seed))
    });
    let mid = (0..5).fold(V2::ZERO, |sum, j| sum + way[j] * (slid[j] + 0.5));
    let shift = v2(400.0, 225.0) - s.pan * 0.4;
    // The crossings whose tiles can be on the screen.
    let low = ((grid.to_sonora(0.0, 0.0) - shift) * (1.0 / SIDE) - mid) * 0.4 - s2(1.05);
    let high = ((grid.to_sonora(grid.wide as f32, grid.high as f32) - shift) * (1.0 / SIDE) - mid) * 0.4 + s2(1.05);
    let span = |j: usize| {
        let (x, y) = (way[j].x * low.x, way[j].y * low.y);
        let (x2, y2) = (way[j].x * high.x, way[j].y * high.y);
        ((min(x, x2) + min(y, y2) + slid[j]).ceil() as i32, floor(max(x, x2) + max(y, y2) + slid[j]) as i32)
    };
    let light = v2((0.8 * t).cos(), (0.8 * t).sin());
    let light2 = v2((0.5 * t).cos(), -(0.5 * t).sin());

    let (mut places, mut tiles, mut from_to) = (Vec::with_capacity(256), Vec::with_capacity(256), Vec::with_capacity(256));
    for (j, k) in (0..5).flat_map(|j| (j + 1..5).map(move |k| (j, k))) {
        let (a, b) = (way[j], way[k]);
        let det = a.x * b.y - a.y * b.x;
        let sign = det.signum();
        let half = 0.5 * det.abs() * SIDE;
        // Straight in from the one side of each pair.
        let ins = [v2(b.y, -b.x) * sign, v2(-a.y, a.x) * sign];
        let tall = 0.5 * (a.y.abs() + b.y.abs()) * SIDE * grid.over;
        let wide = 0.5 * (a.x.abs() + b.x.abs()) * SIDE * grid.over;
        let face = (a + b).normalize();
        let fat = if det.abs() > 0.8 { 1.0 } else { 0.0 };
        let (lit, lit2) = (0.5 + 0.5 * face.dot(light), 0.5 + 0.5 * face.dot(light2));
        let tone = mix(0.75 * lit2, lit, 0.35 + 0.65 * fat);
        let ((m0, m1), (n0, n1)) = (span(j), span(k));
        for (m, n) in (m0..=m1).flat_map(|m| (n0..=n1).map(move |n| (m as f32, n as f32))) {
            let r = v2(m - slid[j], n - slid[k]);
            let x = v2(r.x * b.y - r.y * a.y, a.x * r.y - b.x * r.x) * (1.0 / det);
            if x.x < low.x || x.x > high.x || x.y < low.y || x.y > high.y {
                continue;
            }
            let mut corner = a * m + b * n;
            let mut near = 1.0;
            for l in (0..5).filter(|l| *l != j && *l != k) {
                let f = x.dot(way[l]) + slid[l];
                corner = corner + way[l] * f.ceil();
                near = min(near, (f - floor(f + 0.5)).abs());
            }
            let key = corner + (a + b) * 0.5;
            let middle = grid.at(key * SIDE + shift);
            if middle.x < -wide || middle.x > grid.wide as f32 + wide || middle.y < -tall || middle.y > grid.high as f32 + tall {
                continue;
            }
            // Three tiles about to turn over go pale, all three together,
            // and come back turned.
            let calm = smoothstep(0.0, 0.014, near);
            let ink = ring(s, 0.22 * key.x + 0.13 * key.y + 0.17 * t + 0.35 * (1.0 - fat));
            let deep = ink * v3(0.84, 0.8, 0.92);
            let flat = deep.mix(ink.mix(s3(1.0), 0.86), tone);
            let cut = |slope: f32| s.c[0].mix(flat.mix(if slope > 0.0 { s3(1.0) } else { deep }, 0.55 * slope.abs()), calm);
            let slopes = ins.map(|v| v.dot(light));
            let edges = [cut(-slopes[0]), cut(slopes[0]), cut(-slopes[1]), cut(slopes[1])];
            let place = Place::new(middle, ins.map(|v| v * (1.0 / grid.over)), half, EDGE);
            // (Between two tiles it is white.)
            tiles.push(place.tile(half, s.c[0].mix(flat, calm), edges, edges.map(|edge| 1.0 - edge)));
            places.push(place);
            from_to.push((middle.y - tall, middle.y + tall));
        }
    }
    let begin = (grid.at(v2(345.0, 0.0)).x.max(0.0) as usize).min(grid.wide);
    Drawn {
        places,
        tiles,
        bands: Bands::sort(s, 4.0 / grid.over, from_to.into_iter().map(|(from, to)| (grid.to_sonora(0.0, from - 1.0).y, grid.to_sonora(0.0, to + 1.0).y))),
        edges: Edges::new(0.5 * SIDE, |far| smoothstep(EDGE, 5.4, far), |far| 1.0 - smoothstep(0.35, 1.5, far)),
        words: (begin..grid.wide).map(|i| part(smoothstep(345.0, 440.0, grid.to_sonora(i as f32, 0.0).x))).collect(),
        begin,
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let [drawn] = frame.0.all(|_| draw(s, &grid));
    let (y, many) = (grid.row(row.y) as i32, grid.wide as i32);

    // (Between two tiles it is white.)
    let mut light = Fours::new(grid.wide, s3(1.0));
    let mut cuts = Vec::with_capacity(64);
    for &n in drawn.bands.at(row.y) {
        let place = &drawn.places[n as usize];
        cuts.extend(place.crossed(y, many).map(|points| place.cut(n as usize, y, points)));
    }
    drawn.edges.paint(&mut light, &drawn.tiles, &cuts);
    // Toward plain paper behind the song's words.
    let words = 0.32 * (1.0 - s.page[0]) * smoothstep(62.0, 112.0, row.y) * smoothstep(384.0, 344.0, row.y);
    if words > 1e-4 {
        let words = (words * ALL) as i32;
        let much: Vec<i16> = drawn.words.iter().map(|&much| (i32::from(much) * words >> 15) as i16).collect();
        light.lay(drawn.begin, s.c[0], &much);
    }
    light.show(s, row);
}
