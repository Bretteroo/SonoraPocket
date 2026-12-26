// SPDX-License-Identifier: AGPL-3.0-only

//! The cover in dabs of paint, as the pointillists laid it: each dab one
//! color, purer than what it stands for, with the paper showing between;
//! each jitters about its own place, as a mote does in water.
//!
//! There is one dab to a cell of a grid, and it is round but where a
//! neighbor is nearer: it stops at the line halfway to that. So a dab covers
//! one stretch of each row it is in. The dabs of a row of cells are worked out
//! once a frame, by the first row of points that needs them. The paper's grain
//! never changes and is kept.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use crate::along::Fields;
use crate::eights::pointillist::*;
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How large a cell is, and over how much of one a dab's edge goes from paint
/// to paper, to either side.
const CELL: f32 = 11.0;
const SOFT: f32 = 0.07;
/// How light the paper is where its grain is darkest, and how much lighter it
/// gets.
const PAPER: (f32, f32) = (0.98, 0.03);

/// Where a dab is, in cells, how large it is, and what its cell's random
/// numbers are.
struct Site {
    at: V2,
    round: f32,
    own: V2,
}

struct Frame {
    /// The first cell, and what there is in each row of them.
    first: V2,
    columns: usize,
    sites: Vec<OnceLock<Vec<Site>>>,
    dabs: Vec<OnceLock<Dabs>>,
    /// The place in the grid of the screen's first point, and how many points
    /// a cell is wide.
    origin: V2,
    points: f32,
    drift: V2,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let step = s.to_sonora(1.0, 0.0).x - s.to_sonora(0.0, 0.0).x;
    let origin = (s.to_sonora(0.5, 0.5) + 0.3 * s.pan) / CELL;
    let end = origin + v2(whole(s.screen.0 as usize) as f32, s.screen.1 as f32) * step / CELL;
    // (One more to every side, for what comes in from there, and one for its
    // neighbors.)
    let first = origin.floor() - 2.0;
    let (columns, rows) = ((end.x - first.x) as usize + 3, (end.y - first.y) as usize + 3);
    prepared(Frame {
        first,
        columns,
        sites: (0..rows).map(|_| OnceLock::new()).collect(),
        dabs: (0..rows).map(|_| OnceLock::new()).collect(),
        origin,
        points: CELL / step,
        drift: 0.03 * v2((t * 0.07).sin(), (t * 0.06).cos()),
    })
}

impl Frame {
    fn sites(&self, s: &Stage, row: usize) -> &[Site] {
        let t = s.time;
        self.sites[row].get_or_init(|| (0..self.columns).map(|column| {
            let cell = self.first + v2(column as f32, row as f32);
            let h = hash22(cell + 3.0);
            // Each dab wanders about its own place, never far and never the
            // same way twice running.
            let walk = v2(noise(v2(t * 0.85 + 31.0 * h.x, 17.0 * h.y)), noise(v2(13.0 * h.x, t * 0.85 + 29.0 * h.y))) - 0.5;
            // Each swells and shrinks a little in its own time as well.
            let round = 0.33 + 0.08 * h.x + 0.04 * (t * (0.9 + 1.2 * h.y) + TAU * h.x).fsin();
            Site { at: cell + 0.2 + 0.6 * h + 0.36 * walk, round, own: h }
        }).collect())
    }

    /// How much of the light of each color a dab takes away.
    fn takes(&self, s: &Stage, cell: V2, own: V2) -> [i16; 3] {
        let site = cell + 0.2 + 0.6 * own;
        let at = (site * CELL - v2(400.0, 225.0)) / 800.0 + 0.5 + self.drift;
        // (As `sleeve_ink` has it.)
        let at = 1.0 - (at.modf(2.0) - 1.0).abs();
        let mut c = sample(&s.sleeve, at);
        if s.cover_look[1] < 0.999 {
            c = sample(&s.sleeve_was, at).mix(c, s.cover_look[1]);
        }
        let c = (c.fpowf(2.2) * s.cover_look[2]).clamp(0.0, 1.0);
        let c = c.mix(c / max(max(max(c.x, c.y), c.z), 0.05), 0.35);
        let c = s3(luma(c)).mix(c, 1.4 + 0.6 * (own.y - 0.5)).maxs(0.0);
        [c.x, c.y, c.z].map(|c| (0.8 * 32768.0 * (1.0 - c)) as i16)
    }

    /// The dabs of a row of cells (not the first nor the last one).
    fn dabs(&self, s: &Stage, row: usize) -> &Dabs {
        self.dabs[row].get_or_init(|| {
            let near = [self.sites(s, row - 1), self.sites(s, row), self.sites(s, row + 1)];
            let fixed = |v: f32| (v * 65536.0) as i32;
            let mut dabs = Dabs::default();
            for column in 1..self.columns - 1 {
                let site = &near[1][column];
                let reach = (site.round + SOFT) * self.points;
                let middle = (site.at - self.origin) * self.points;
                let (first, last) = (down(middle.y - reach) + 1, down(middle.y + reach));
                // The lines halfway to those near enough, to the left and to
                // the right.
                let mut lines = [[Halfway::default(); 8]; 2];
                let mut many = [0; 2];
                let enough = 4.0 * (site.round + SOFT) * (site.round + SOFT);
                for (j, near) in near.iter().enumerate() {
                    for (i, other) in near[column - 1..=column + 1].iter().enumerate() {
                        let to = other.at - site.at;
                        if to.dot(to) >= enough || (i, j) == (1, 1) {
                            continue;
                        }
                        let halfway = middle + 0.5 * to * self.points;
                        let by = if to.x == 0.0 { -to.y * 1000.0 } else { -to.y / to.x }.clamp(-100.0, 100.0);
                        let side = (to.x >= 0.0) as usize;
                        lines[side][many[side]] = Halfway { at: fixed(halfway.x + (first as f32 - halfway.y) * by), by: fixed(by) };
                        many[side] += 1;
                    }
                }
                // The soft edge's two sides are where the square is one less
                // and one more than in its middle.
                let two = 1.0 / (2.0 * SOFT * site.round);
                let bend = SOFT / (2.0 * site.round);
                let dab = Dab {
                    x: fixed(middle.x),
                    y: fixed(middle.y),
                    first,
                    rows: last - first + 1,
                    reach: fixed(reach),
                    sixty_fourth: (64.0 * 16.0 / reach) as i32,
                    apart: fixed(two.sqrt() / self.points).min(65535),
                    edge: ((site.round * site.round + SOFT * SOFT) * two * 512.0 + 0.5) as i32,
                    bend: [(0.75 * 32768.0 * bend) as i16, (2.25 * 32768.0 * bend * bend) as i16],
                    takes: self.takes(s, self.first + v2(column as f32, row as f32), site.own),
                    lines: [0; 2],
                    none: 0,
                };
                dabs.push(dab, &lines[0][..many[0]], &lines[1][..many[1]]);
            }
            dabs
        })
    }
}

/// The whole number below one that is not far below nothing.
fn down(v: f32) -> i32 {
    (v + 256.0) as i32 - 256
}

/// What `Tex::sample` gives, for a place that is on the picture.
fn sample(of: &Tex, at: V2) -> V3 {
    if of.px.is_empty() {
        return V3::ZERO;
    }
    let (x, y) = (at.x * of.w as f32 + 0.5, at.y * of.h as f32 + 0.5);
    let (i, j) = (x as usize, y as usize);
    let (left, right) = (i.max(1) - 1, i.min(of.w - 1));
    let (above, below) = (&of.px[(j.max(1) - 1) * of.w..][..of.w], &of.px[j.min(of.h - 1) * of.w..][..of.w]);
    let on = x - i as f32;
    above[left].mix(above[right], on).mix(below[left].mix(below[right], on), y - j as f32)
}

pub fn row(s: &Stage, row: &mut Row) {
    static GRAIN: Rows<(), Vec<u8>> = Rows::new();
    let f = s.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let grain = GRAIN.get(s, row, (), || {
        let mut grain = vec![0.0; many];
        Fields::new(s).noise(v2(row.x, row.y) * 0.8, v2(row.step * 0.8, 0.0), &mut grain);
        grain.iter().map(|v| (v * PAPER.1 * 8192.0).round() as u8).collect()
    });
    let part = |v: f32| (v * 32767.0 + 0.5) as i16;
    let paper = Paper { color: [s.c[0].x, s.c[0].y, s.c[0].z].map(part), least: (PAPER.0 * 16384.0 + 0.5) as i16, grain: &grain };
    // (No dab is within .02 of its cell's edge, or reaches further than .52.)
    let y = (row.y + 0.3 * s.pan.y) / CELL;
    let above = (floor(y - 0.5) - f.first.y) as usize;
    let n = ((y - f.origin.y) * f.points).round() as usize;
    crate::eights::pointillist::row(s, &paper, &[f.dabs(s, above), f.dabs(s, above + 1)], n, row.rgba);
}
