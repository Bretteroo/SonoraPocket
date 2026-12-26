// SPDX-License-Identifier: AGPL-3.0-only

//! Beams in three directions, woven so that each lies over the next and under
//! the one before, as no real ones could, drifting by with light running along
//! them.
//!
//! The colors along each beam on the screen are worked out once a frame. A row
//! then goes over them eight pixels at a time (../lattice.rs): most eights lie
//! on one side of one beam, or on the ground between them, and only the others
//! need to know what each of a pixel's four samples falls on.

use std::sync::OnceLock;

use crate::eights::Held;
use crate::fours::{Four, four};
use crate::glsl::*;
use crate::lattice::{APART, Even, Lattice, RING, RUN, Ring, SETS, Set, Way};
use crate::whole::part;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The way across each set of beams.
const ACROSS: [V2; SETS] = [v2(1.0, 0.0), v2(-0.5, 0.866_025_4), v2(-0.5, -0.866_025_4)];
/// How light the two sides of a beam are, the one below its middle first:
/// each set shows two of the three sides that a cube would, lit from above.
const TONES: [[f32; 2]; SETS] = [[0.0, 0.42], [1.0, 0.0], [0.42, 1.0]];

struct Frame {
    sets: [Set; SETS],
    lattice: OnceLock<Lattice>,
    veil: OnceLock<Vec<i16>>,
}

pub fn prepare(s: &Stage) -> Prep {
    let time = f64::from(s.time);
    let (sin, cos) = (0.1 + 0.05 * (0.05 * time).sin()).sin_cos();
    let middle = [400.0 - 0.4 * f64::from(s.pan.x), 225.0 - 0.4 * f64::from(s.pan.y)];
    let gone = [0.5 * 8.0 * time, f64::from(0.866_025_4_f32) * 8.0 * time];
    let sets = std::array::from_fn(|k| {
        let way = ACROSS[k];
        // How far a place is in a direction, once all has been turned and has
        // drifted on.
        let toward = |way: [f64; 2], size: f64, more: f64| {
            let (right, down) = (way[0] * cos + way[1] * sin, way[1] * cos - way[0] * sin);
            Even { right: right / size, down: down / size, from: (way[0] * gone[0] + way[1] * gone[1] - right * middle[0] - down * middle[1]) / size + more }
        };
        // The last set slides past the other two and back.
        let slide = if k == SETS - 1 { 0.5 + 0.24 * (0.42 * time).sin() } else { 0.0 };
        let (x, y) = (f64::from(way.x), f64::from(way.y));
        Set {
            across: toward([x, y], f64::from(APART), slide),
            along: toward([-y, x], 1.0, 0.0),
            samples: [(-0.21, -0.21), (0.21, -0.21), (-0.21, 0.21), (0.21, 0.21)].map(|(x, y)| v2(x, y).dot(way)),
        }
    });
    prepared(Frame { sets, lattice: OnceLock::new(), veil: OnceLock::new() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let many = row.rgba.len() / 4;
    let lattice = frame.lattice.get_or_init(|| {
        // The ground is darker next to a beam.
        let near = s.c[0] * v3(0.9, 0.9, 0.95);
        let ground: [Four; 2] = [four(near), four(s.c[0] - near)];
        // Each side of a beam is between a deeper shade of its color and a
        // lighter one.
        let side = |tone: f32| [s3(0.5 * tone) + v3(0.78, 0.72, 0.88) * (1.0 - tone), s3(0.5 * tone)].map(|v| [v.x, v.y, v.z, 0.0]);
        let ring = Ring { inks: [1, 2, 3, 4, 5, 1, 2].map(|i| [s.c[i].x, s.c[i].y, s.c[i].z, 0.0]), sides: TONES.map(|tones| tones.map(side)) };
        let time = f64::from(s.time);
        Lattice::new(frame.sets, ground, v2(row.x, 0.0), v2(row.x + many as f32 * row.step, H), row.step, &ring, |set, beam, along| {
            Way { ring: RING * along - 0.3 * time + 1.7 * set as f64 + 0.6 * beam, run: RUN * along - 1.9 * time + 2.1 * beam + 1.3 * set as f64 }
        })
    });
    // Toward plain paper behind the song's words.
    let words = 0.38 * (1.0 - s.page[0]) * smoothstep(62.0, 112.0, row.y) * smoothstep(384.0, 344.0, row.y);
    let veil = (words > 0.0).then(|| {
        let veil = frame.veil.get_or_init(|| (0..many.next_multiple_of(8)).map(|i| part(smoothstep(345.0, 440.0, row.x + i as f32 * row.step))).collect());
        (&veil[..], words)
    });
    lattice.show(s, &Held::of(s), veil, row);
}
