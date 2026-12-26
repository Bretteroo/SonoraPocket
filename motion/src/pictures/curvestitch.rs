// SPDX-License-Identifier: AGPL-3.0-only

//! Curve Stitching: threads sewn from hole to hole along the spokes of a
//! star, all of them straight, that draw curves between them. The star turns,
//! its spokes grow longer and shorter, and a needle's light goes through the
//! stitches.
//!
//! The star is one eighth of itself, laid eight times, every other time
//! mirrored. Once a frame, all of its threads are worked out in each of the
//! eighths. A row lists where it crosses each, only within the thread's own
//! eighth, and lays them over the paper (../threads.rs).

use std::sync::OnceLock;

use crate::glsl::*;
use crate::lines::{Grid, turned, way};
use crate::threads::{FINE, Halves, Ink, Inked, Pool, Runs, SOFT, Sorted, Thread, Veil};
use crate::whole::{Before, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How many threads there are of each of three kinds.
const MANY: usize = 27;
/// An eighth of a turn.
const EIGHTH: f32 = 0.785_398_2;

/// The threads as they lie on a grid, and what each is laid with.
struct Sewn {
    grid: Grid,
    middle: V2,
    threads: Sorted,
    inks: Vec<Ink>,
}

struct Rest {
    halves: Halves,
    /// How far across each spoke goes with each row, and whether it goes down.
    spokes: [(f32, bool); 8],
    /// The bare paper as it is shown.
    paper: [u8; 4],
    /// How much of the way toward it the picture goes for the song's words,
    /// across.
    words: Vec<i16>,
    /// What rows are worked out in.
    pool: Pool<(Inked, Runs)>,
}

struct Frame {
    /// The threads themselves, and their soft edges.
    sewn: Before<Sewn, 2>,
    rest: OnceLock<Rest>,
}

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame { sewn: Before::new(), rest: OnceLock::new() })
}

/// The threads on a grid, or their soft edges.
fn sew(s: &Stage, grid: &Grid, soft: bool) -> Sewn {
    let t = s.time;
    let needle = 0.24 * t;
    let holes = || (0..MANY).map(|i| (i as f32 + 0.5) / MANY as f32);
    let inks = holes().flat_map(|f| {
        let near = |v: f32| (-14.0 * (fract(v) - 0.5).abs()).exp();
        let (n1, n2) = (near(f - needle), near(f + needle + 0.3));
        [(s.c[1].mix(s.c[2], f), 0.55 + 0.45 * n1), (s.c[4].mix(s.c[5], f), 0.55 + 0.45 * n2), (s.c[3].mix(s.c[4], f), 0.42 + 0.4 * n2)]
    }).map(|(ink, light)| {
        let takes = 1.0 - ink;
        let edge = takes * (0.035 * light);
        // (Both together take their sum, one after another a little less.)
        if soft { Ink::new(edge, 0.0) } else { Ink::new(takes * (0.9 * light) * (1.0 + edge), light) }
    }).collect();

    let middle = v2(520.0, 226.0) - s.pan * 0.3;
    let (s1, s2) = ((0.29 * t).sin(), (0.22 * t + 1.3).sin());
    let (long, short) = ((330.0 + 120.0 * s1, 330.0 - 120.0 * s1), (170.0 + 70.0 * s2, 170.0 - 70.0 * s2));
    let up = way(EIGHTH);
    let reach = if soft { SOFT * 14.0f32.sqrt() } else { FINE * 0.62f32.sqrt() } * grid.over;
    let mut threads = Vec::with_capacity(8 * 3 * MANY);
    for eighth in 0..8 {
        // Every other one is mirrored on the spoke after it.
        let turn = way(EIGHTH * 2.0 * ((eighth + 1) / 2) as f32 - 0.045 * t);
        let at = |z: V2| grid.at(middle + turned(if eighth % 2 == 1 { v2(z.x, -z.y) } else { z }, turn));
        for (i, f) in holes().enumerate() {
            // From one long spoke across the short one to the next, of which
            // this is the part before the short one.
            let across = (long.0 + 60.0) * f * (1.0 - f);
            let sewn = [
                (v2(long.0 * f, 0.0), up * (long.1 * (1.0 - f)), [true, true]),
                (v2(short.0 * f, 0.0), up * (short.1 * (1.0 - f)), [true, true]),
                (v2((long.0 + 60.0) * f, 0.0), v2(across, across), [true, false]),
            ];
            for (kind, (from, to, ends)) in sewn.into_iter().enumerate() {
                threads.extend(Thread::new(grid, at(from), at(to), reach, 3 * i + kind, eighth, ends));
            }
        }
    }
    Sewn { grid: *grid, middle: grid.at(middle), threads: Sorted::new(grid, threads), inks }
}

fn rest(s: &Stage, grid: &Grid) -> Rest {
    let mut one = [255; 4];
    let mut paper = Inked::new(1);
    paper.fill(s.c[0]);
    paper.show(s, 0, s.c[0], &Veil { least: 0.0, across: &[0; 8], down: 0.0 }, 0.0, &mut one);
    let room = grid.wide.next_multiple_of(8) + 16;
    Rest {
        halves: Halves::new(grid),
        spokes: std::array::from_fn(|k| {
            let to = way(EIGHTH * k as f32 - 0.045 * s.time);
            // (One that lies along the rows goes a little up or down too.)
            let (goes, down) = (to.y > 0.0, to.y.abs().max(1e-6));
            (to.x / if goes { down } else { -down }, goes)
        }),
        paper: one,
        words: (0..room).map(|i| part(smoothstep(345.0, 440.0, grid.to_sonora(i as f32, 0.0).x))).collect(),
        pool: Pool::new(),
    }
}

impl Rest {
    /// Which points of a row are in each eighth, that is, from one spoke to
    /// the next.
    fn eighths(&self, sewn: &Sewn, y: usize) -> [[i32; 2]; 8] {
        let many = sewn.grid.wide as i32;
        let down = y as f32 - sewn.middle.y;
        let below = down >= 0.0;
        let at = self.spokes.map(|(on, goes)| (goes == below).then(|| {
            let x = sewn.middle.x + down * on;
            let i = x as i32;
            (if (i as f32) < x { i + 1 } else { i }).clamp(0, many)
        }));
        std::array::from_fn(|k| {
            let (one, two) = (at[k], at[(k + 1) % 8]);
            if one.is_none() && two.is_none() {
                return [0, 0];
            }
            let (left, right) = if below { (two, one) } else { (one, two) };
            [left.unwrap_or(0), right.unwrap_or(many)]
        })
    }

    /// Lay the threads over a row that crosses them.
    fn lay(&self, inked: &mut Inked, runs: &mut Runs, sewn: &Sewn, y: usize, fine: bool) {
        runs.cross(&sewn.threads, y, sewn.grid.wide, &self.eighths(sewn, y));
        inked.lay(&sewn.threads, &sewn.inks, runs, fine);
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let [fine, soft] = frame.sewn.all(|n| if n == 0 { sew(s, &grid, false) } else { sew(s, &grid.half(), true) });
    let rest = frame.rest.get_or_init(|| rest(s, &grid));
    let y = grid.row(row.y);
    // Toward plain paper behind the song's words.
    let words = 0.42 * (1.0 - s.page[0]) * smoothstep(62.0, 112.0, row.y) * smoothstep(384.0, 344.0, row.y);
    let veil = Veil { least: 0.04, across: &rest.words, down: 0.96 * words };
    rest.pool.with(|| (Inked::new(grid.wide), Runs::default()), |(inked, runs)| {
        let there = rest.halves.row(inked, y, grid.wide, |inked, y| {
            inked.fill(s.c[0]);
            rest.lay(inked, runs, soft, y, false);
            runs.span()
        });
        rest.lay(inked, runs, fine, y, true);
        let (before, on) = row.rgba.split_at_mut(4 * there.start);
        let (within, after) = on.split_at_mut(4 * there.len());
        // (As deep as the ink is where nothing is laid over it, there is 0.96
        // of it left by then.)
        inked.show(s, there.start, s.c[0], &veil, 0.62 / 0.96, within);
        for pixel in before.chunks_exact_mut(4).chain(after.chunks_exact_mut(4)) {
            pixel[..3].copy_from_slice(&rest.paper[..3]);
        }
    });
}
