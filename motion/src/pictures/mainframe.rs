// SPDX-License-Identifier: AGPL-3.0-only

//! Mainframe: the cover as an old terminal shows it, in characters that are
//! fuller the lighter it is there. They are sent a line at a time, and what
//! has just been written is brightest.
//!
//! What a character is and its two colors are worked out once a frame, for a
//! line of them at a time. How much of these there is at each pixel depends
//! only on where in its cell that is, and these places come round after a few
//! lines. So a row has one small table for all characters, and every cell is
//! finished straight from it.

use std::sync::OnceLock;

use crate::fours::four;
use crate::glsl::*;
use crate::lines::Grid;
use crate::threads::Pool;
use crate::whole::{Cell, Shapes, cells, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// Ten characters, from the emptiest to the fullest, each four dots by five:
/// its rows are the digits, base sixteen, of one number.
const SHAPES: [u32; 10] = [0, 4, 16448, 3584, 20032, 57568, 675_402, 700_074, 962_222, 1_031_583];
const CELL: V2 = v2(10.0, 13.0);
/// How many lines there are, and columns, on the whole of Sonora's screen.
const LINES: f32 = 450.0 / CELL.y;
const COLUMNS: f32 = 800.0 / CELL.x;
/// How many parts of a pixel are told apart by where a cell begins, if they
/// are not all a whole number of pixels wide.
const PARTS: usize = 32;

struct Frame {
    drawn: OnceLock<Drawn>,
    /// Rows to finish cells in, with room for those cut off at either side.
    pool: Pool<Vec<u8>>,
}

struct Drawn {
    /// The first cell that is on the screen, and the first pixel of each
    /// across, counted from `ROOM` before the row, with how far on in the
    /// cell that is, in pixels.
    first: V2,
    across: Vec<(usize, f32)>,
    /// How many pixels wide each is, if all are alike.
    even: Option<usize>,
    lines: Vec<OnceLock<Vec<Cell>>>,
    /// After how many rows the places in a cell come round, and the shapes
    /// for each of these, and for each of so many parts of a pixel.
    round: usize,
    parts: usize,
    shapes: Vec<OnceLock<Shapes>>,
}

/// How many pixels there are before a row, and after it.
const ROOM: usize = 32;

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame { drawn: OnceLock::new(), pool: Pool::new() })
}

fn draw(s: &Stage, grid: &Grid) -> Drawn {
    let step = 1.0 / grid.over;
    let from = grid.to_sonora(0.0, 0.0) + s.pan * 0.3;
    let end = grid.to_sonora(grid.wide as f32 - 1.0, grid.high as f32 - 1.0) + s.pan * 0.3;
    let (first, last) = (v2(floor(from.x / CELL.x), floor(from.y / CELL.y)), v2(floor(end.x / CELL.x), floor(end.y / CELL.y)));
    let across = (0..(last.x - first.x) as usize + 1).map(|n| {
        let at = ((first.x + n as f32) * CELL.x - from.x) * grid.over;
        (((at.ceil() as i32) + ROOM as i32).max(0) as usize, at.ceil() - at)
    }).collect();
    let wide = CELL.x * grid.over;
    let whole = |v: f32| (v - floor(v + 0.5)).abs() < 1e-3;
    let round = (1..=64).find(|n| whole(*n as f32 * step / CELL.y)).unwrap_or(grid.high);
    let even = whole(wide).then_some((wide + 0.5) as usize);
    let parts = if even.is_some() { 1 } else { PARTS };
    Drawn {
        first,
        across,
        even,
        lines: (0..(last.y - first.y) as usize + 1).map(|_| OnceLock::new()).collect(),
        round,
        parts,
        shapes: (0..round * parts).map(|_| OnceLock::new()).collect(),
    }
}

/// The shapes for a row that is so far down in its cell, and for pixels of
/// which the first is so many pixels into it.
fn shapes(grid: &Grid, down: f32, on: f32) -> Shapes {
    let eights = ((CELL.x * grid.over).ceil() as usize).div_ceil(8);
    let wide = 8 * eights;
    let mut shapes = Shapes { eights, much: vec![0; SHAPES.len() * wide], lit: vec![0; SHAPES.len() * wide] };
    let y = down * 6.0 - 0.5;
    let row = floor(y);
    for i in 0..wide {
        let x = (on + i as f32) / (CELL.x * grid.over) * 5.0 - 0.5;
        let column = floor(x);
        let e = v2(x - column - 0.5, y - row - 0.5);
        let near = smoothstep(0.62, 0.3, (e * v2(0.86, 0.9)).length());
        // The glass blooms a little about whatever is lit.
        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, y)| (x, y, smoothstep(1.25, 0.35, (e - v2(x as f32, y as f32)).length())));
        for (n, shape) in SHAPES.iter().enumerate() {
            let dot = |x: i32, y: i32| if (0..4).contains(&x) && (0..5).contains(&y) { (shape >> ((4 - y) * 4 + 3 - x) & 1) as f32 } else { 0.0 };
            let lit = dot(column as i32, row as i32) * near;
            let bloom: f32 = beside.iter().map(|(x, y, much)| dot(column as i32 + x, row as i32 + y) * much).sum();
            // (A half of it, since it is more than all there is of one.)
            shapes.much[n * wide + i] = part(0.75 * lit + 0.15 * bloom);
            shapes.lit[n * wide + i] = part(lit);
        }
    }
    shapes
}

/// A line of characters.
fn line(s: &Stage, drawn: &Drawn, n: usize) -> Vec<Cell> {
    let t = s.time;
    let now = t * 8.5;
    let head = modf(now, LINES + 9.0);
    let sent = fract(now) * (COLUMNS + 8.0);
    let turn = floor(now / (LINES + 9.0));
    let y = drawn.first.y + n as f32;
    let at = (y + 0.5) * CELL.y - 0.3 * s.pan.y;
    let mine = at / CELL.y;
    let since = head - mine;
    let since = if since < -0.5 { since + LINES + 9.0 } else { since };
    let fresh = (-since / 3.2).fexp();
    let power = (0.62 + 0.75 * fresh) * (1.0 + 0.5 * s.mv[3]) * s.look[0] * 2.0;
    let is_head = (mine - floor(head) - 0.5).abs() <= 0.5;
    (0..drawn.across.len()).map(|n| {
        let g = v2(drawn.first.x + n as f32, y);
        let x = (g.x + 0.5) * CELL.x - 0.3 * s.pan.x;
        let c = s.sleeve_ink((v2(x, at) - v2(400.0, 225.0)) / 800.0 + 0.5);
        let light = luma(c).clamp(0.0, 1.0).fpowf(0.42);
        // Now and then a character is mistaken for its neighbor, and put
        // right the next time round.
        let slip = hash2(g + 0.71 * modf(turn + floor(t * 1.5 + 9.0 * hash2(g)), 53.0));
        let shape = floor(light * 9.6 + 1.6 * (slip - 0.5)).clamp(0.0, 9.0);
        // The head of the line.
        let behind = sent - x / CELL.x;
        let head = if is_head && behind >= 0.0 { smoothstep(9.0, 0.0, behind) } else { 0.0 };
        if shape == 0.0 && head == 0.0 {
            return Cell { color: [0, 0, 0, -1], spark: [0; 4], base: [0; 4], glow: [0; 4] };
        }
        let top = max(max(c.x, c.y), c.z);
        let hue = s.c[1].mix(c * (1.0 / max(top, 0.03)), smoothstep(0.04, 0.2, top));
        let mut color = four(hue * (power * (0.4 + 0.75 * light)));
        color[3] = shape as i16;
        Cell {
            color,
            spark: four(hue.mix(s3(1.0), 0.25) * (0.05 * light + 0.3 * fresh * fresh)),
            base: four(s.c[0] + s.c[1] * (0.07 * head)),
            glow: four(s.c[1] * if behind <= 1.1 { 0.22 * head } else { 0.0 }),
        }
    }).collect()
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let drawn = frame.drawn.get_or_init(|| draw(s, &grid));
    let n = grid.row(row.y);
    let y = (row.y + 0.3 * s.pan.y) / CELL.y;
    let line = (floor(y) - drawn.first.y).clamp(0.0, drawn.lines.len() as f32 - 1.0) as usize;
    let all = drawn.lines[line].get_or_init(|| self::line(s, drawn, line));
    let shapes = |on: f32| {
        // (Always as the first row that has them wants them, so that it is
        // all the same which row is drawn first.)
        let first = n % drawn.round;
        let part = ((on * drawn.parts as f32) as usize).min(drawn.parts - 1);
        drawn.shapes[first * drawn.parts + part].get_or_init(|| {
            let y = (grid.to_sonora(0.0, first as f32).y + 0.3 * s.pan.y) / CELL.y;
            self::shapes(&grid, fract(y), on)
        })
    };
    // The fine dark lines of the tube.
    let light = 0.9 + 0.1 * (row.y * 2.1).sin();
    let mut bare = [255; 32];
    let plain = Cell { color: [0; 4], spark: [0; 4], base: four(s.c[0]), glow: [0; 4] };
    cells(s, &[plain], &Shapes { eights: 1, much: vec![0; 8], lit: vec![0; 8] }, light, &[0; 32], 8, &mut bare);
    frame.pool.with(|| vec![255; 4 * (grid.wide + 2 * ROOM)], |rgba| {
        if let Some(step) = drawn.even {
            let (from, on) = drawn.across[0];
            cells(s, all, shapes(on), light, &bare, step, &mut rgba[4 * from..]);
        } else {
            for (cell, (from, on)) in all.iter().zip(&drawn.across) {
                cells(s, std::slice::from_ref(cell), shapes(*on), light, &bare, 8, &mut rgba[4 * from..]);
            }
        }
        row.rgba.copy_from_slice(&rgba[4 * ROOM..4 * (ROOM + grid.wide)]);
    });
}
