// SPDX-License-Identifier: AGPL-3.0-only

//! Torsion: a deck of cards fanned out along a wave, each turned a little
//! further than the last and edged with a bright line, so that their corners
//! draw a twisted band.
//!
//! A row goes through the cards from the front one to the back one, and
//! paints of each what no card before it has covered (../cut.rs).

use crate::cut::{Edges, Place, Tile};
use crate::fours::Fours;
use crate::glsl::*;
use crate::lines::Grid;
use crate::whole::Before;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const CARDS: usize = 96;
/// How far beyond a card's side it fades out, and how far within that its
/// bright line is no longer seen.
const FADED: f32 = 0.7;
const EDGE: f32 = 5.2;

struct Card {
    rows: [i32; 2],
    place: Place,
}

struct Drawn {
    cards: Vec<Card>,
    tiles: Vec<Tile>,
    edges: Edges,
}

struct Frame(Before<Drawn, 1>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(Before::new()))
}

fn draw(s: &Stage, grid: &Grid) -> Drawn {
    let t = s.time;
    let step = 1.0 / grid.over;
    let (mut cards, mut tiles, mut most) = (Vec::with_capacity(CARDS), Vec::with_capacity(CARDS), 0.0);
    for i in 0..CARDS {
        let f = 1.0 - i as f32 / (CARDS - 1) as f32;
        let middle = v2(-90.0 + 990.0 * f, 330.0 - 190.0 * f * f + 58.0 * (3.4 * f + 0.21 * t).sin()) - s.pan * 0.3;
        let a = 3.6 * f + 1.1 * (2.4 * f - 0.34 * t).sin() + 0.17 * t;
        let half = 74.0 + 22.0 * (5.0 * f - 0.4 * t).sin() + 30.0 * f + FADED;
        let (sin, cos) = a.sin_cos();
        // Each card is seen from a little to one side.
        let (tall, wide) = (half * (sin.abs() + cos.abs()), half * (sin.abs() + cos.abs()) / 1.75);
        let middle = grid.at(middle);
        let (tall, wide) = (tall * grid.over, wide * grid.over);
        if grid.misses(middle, middle, max(tall, wide)) {
            continue;
        }
        let k = f * 4.0;
        let part = (k as usize).min(3);
        let ink = s.c[part + 1].mix(s.c[part + 2], k - part as f32).mix(s3(1.0), 0.16 + 0.22 * (a * 2.0).sin());
        let place = Place::new(middle, [v2(1.75 * cos, sin) * step, v2(-1.75 * sin, cos) * step], half, EDGE);
        tiles.push(place.tile(half, ink, [s3(1.0); 4], [s.c[0] - ink; 4]));
        cards.push(Card { rows: [(middle.y - tall) as i32 - 1, (middle.y + tall) as i32 + 2], place });
        most = max(most, half);
    }
    let there = |far: f32| smoothstep(FADED, -0.3, FADED - far);
    let edges = Edges::new(most, |far| 0.75 * (-sq(FADED - far + 1.0) / 2.2).exp() * there(far), |far| 1.0 - there(far));
    Drawn { cards, tiles, edges }
}

fn sq(v: f32) -> f32 {
    v * v
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let [drawn] = frame.0.all(|_| draw(s, &grid));
    let (y, many) = (grid.row(row.y) as i32, grid.wide as i32);

    // What is not covered yet.
    let mut bare = Vec::with_capacity(32);
    bare.push((0, many));
    let mut cuts = Vec::with_capacity(2 * CARDS);
    for (n, card) in drawn.cards.iter().enumerate() {
        if y < card.rows[0] || y >= card.rows[1] {
            continue;
        }
        let Some([from, within, out, to]) = card.place.crossed(y, many) else { continue };
        let mut i = 0;
        while let Some(&(begin, end)) = bare.get(i) {
            let (first, last) = (begin.max(from), end.min(to));
            if first >= last {
                i += 1;
                continue;
            }
            cuts.push(card.place.cut(n, y, [first, within.clamp(first, last), out.clamp(first, last), last]));
            match (begin < first, last < end) {
                (true, true) => {
                    bare[i].1 = first;
                    bare.insert(i + 1, (last, end));
                    i += 2;
                }
                (true, false) => {
                    bare[i].1 = first;
                    i += 1;
                }
                (false, true) => {
                    bare[i].0 = last;
                    i += 1;
                }
                (false, false) => {
                    bare.remove(i);
                }
            }
        }
        if bare.is_empty() {
            break;
        }
    }
    let mut light = Fours::new(grid.wide, s.c[0]);
    drawn.edges.paint(&mut light, &drawn.tiles, &cuts);
    light.show(s, row);
}
