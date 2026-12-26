// SPDX-License-Identifier: AGPL-3.0-only

//! Tiles with four sides, each side as far from the middle as the others and
//! their edges cut, painted into a row of light.
//!
//! How far a point is from the two lines through a tile's middle that go
//! along its sides grows in even steps along a row, and the side nearest to
//! the point is the one whose line it is the farther from. So the edges take
//! two additions a point, and what is within them is of one color.

use crate::fours::{Four, Fours, four};
use crate::glsl::*;
use crate::whole::part;

/// A tile as it is painted: how far its sides are from its middle, and how
/// much farther from either line each point of a row is than the last, in
/// 65536ths; and its color, and what each cut edge and what lies around the
/// tile have more than that.
#[repr(C)]
pub struct Tile {
    half: i32,
    a: i32,
    b: i32,
    spare: i32,
    flat: Four,
    cut: [Four; 4],
    around: [Four; 4],
}

/// How far across a level line goes with each row, in pixels: as good as all
/// the way.
const LEVEL: f32 = 2000.0;

/// One of the two lines through a tile's middle.
#[derive(Clone, Copy)]
struct Line {
    /// Where the middle's row crosses it, how much farther on every row after
    /// that does, how far from there on the sides are crossed, and where they
    /// stop to be cut, in 4096ths of a pixel.
    at: i32,
    on: i32,
    out: i32,
    within: i32,
    /// How far from it the middle's pixel is, and how much farther the next
    /// one across is, and the next one down, in 65536ths.
    far: i32,
    across: i32,
    down: i32,
}

/// Where a tile lies: the pixel its middle is in, and those lines.
pub struct Place {
    x: i32,
    y: i32,
    lines: [Line; 2],
}

impl Place {
    /// `middle` is among the grid's pixels, `out` how much farther from each
    /// line it is with every pixel across and down, `half` how far the sides
    /// are from the middle, and `edge` how wide the cut is.
    pub fn new(middle: V2, out: [V2; 2], half: f32, edge: f32) -> Place {
        let (x, y) = (floor(middle.x), floor(middle.y));
        let lines = out.map(|v| {
            let over = if v.x.abs() * LEVEL > 1.0 { 1.0 / v.x } else { LEVEL };
            let on = -v.y * over;
            let fine = |v: f32| (v * 4096.0) as i32;
            let far = |v: f32| (v * 65536.0) as i32;
            Line { at: fine(middle.x + on * (y - middle.y)), on: fine(on), out: fine(half * over.abs()), within: fine((half - edge) * over.abs()), far: far(v.x * (x - middle.x) + v.y * (y - middle.y)), across: far(v.x), down: far(v.y) }
        });
        Place { x: x as i32, y: y as i32, lines }
    }

    /// The tile as it is painted. The edges are those that are farther on from
    /// the first line, farther back from it, and the same for the second.
    /// `around` is what lies around it, by each of them.
    pub fn tile(&self, half: f32, flat: V3, cut: [V3; 4], around: [V3; 4]) -> Tile {
        let [a, b] = self.lines.map(|line| line.across);
        Tile { half: (half * 65536.0) as i32, a, b, spare: 0, flat: four(flat), cut: cut.map(|cut| four(cut - flat)), around: around.map(|around| four(around)) }
    }

    /// Where a row comes into the tile, comes within its edges, goes out of
    /// them, and goes out of it, among so many pixels.
    #[inline(always)]
    pub fn crossed(&self, y: i32, many: i32) -> Option<[i32; 4]> {
        let down = y - self.y;
        let [a, b] = &self.lines;
        let (at_a, at_b) = (a.at + down * a.on, b.at + down * b.on);
        let past = |x: i32| ((x + 4095) >> 12).clamp(0, many);
        let (from, to) = (past((at_a - a.out).max(at_b - b.out)), past((at_a + a.out).min(at_b + b.out)));
        if from >= to {
            return None;
        }
        let within = past((at_a - a.within).max(at_b - b.within)).clamp(from, to);
        let out = past((at_a + a.within).min(at_b + b.within)).clamp(within, to);
        Some([from, within, out, to])
    }

    /// Those points of the `n`th tile, or some of them.
    #[inline(always)]
    pub fn cut(&self, n: usize, y: i32, points: [i32; 4]) -> Cut {
        let far = |line: &Line| line.far + (points[0] - self.x) * line.across + (y - self.y) * line.down;
        let [from, within, out, to] = points.map(|x| x as u16);
        Cut { from, within, out, to, tile: n as u16, spare: 0, a: far(&self.lines[0]), b: far(&self.lines[1]) }
    }
}

/// The points of a row that are in a tile, the first and the last of them
/// that are within its edges, and how far its first is from the two lines.
#[repr(C)]
pub struct Cut {
    from: u16,
    within: u16,
    out: u16,
    to: u16,
    tile: u16,
    spare: u16,
    a: i32,
    b: i32,
}

/// How much of a cut edge there is, and of what lies around the tile, by how
/// far from a tile's side it is.
pub struct Edges {
    cut: Vec<i16>,
    around: Vec<i16>,
}

impl Edges {
    /// Of tiles whose sides are at most `half` from their middle.
    pub fn new(half: f32, cut: impl Fn(f32) -> f32, around: impl Fn(f32) -> f32) -> Edges {
        let many = (half * 64.0) as usize + 2;
        let table = |of: &dyn Fn(f32) -> f32| (0..many).map(|i| part(of((i as f32 + 0.5) / 64.0))).collect();
        Edges { cut: table(&cut), around: table(&around) }
    }

    /// Paint what a row has of every tile.
    pub fn paint(&self, row: &mut Fours, tiles: &[Tile], cuts: &[Cut]) {
        let many = row.light.len();
        assert!(cuts.iter().all(|c| c.from <= c.within && c.within <= c.out && c.out <= c.to && usize::from(c.to) <= many && usize::from(c.tile) < tiles.len()));
        assert!(self.around.len() == self.cut.len() && tiles.iter().all(|t| (t.half >> 10) < self.cut.len() as i32));
        // SAFETY: every stretch is within the row and of a tile there is, and
        // no point is farther within a tile's sides than its middle, for
        // which there is room in both tables.
        unsafe { sonora_tiles(row.light.as_mut_ptr(), tiles.as_ptr(), cuts.as_ptr(), cuts.len() as i32, self.cut.as_ptr(), self.around.as_ptr()) }
    }
}

unsafe extern "C" {
    fn sonora_tiles(light: *mut Four, tiles: *const Tile, cuts: *const Cut, n: i32, cuts_by: *const i16, around_by: *const i16);
}
