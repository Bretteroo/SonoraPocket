// SPDX-License-Identifier: AGPL-3.0-only

//! Azulejos: a wall of painted tiles, blue on white, that make one pattern
//! together. Waves go out from the cover, and each turns every tile it passes
//! a quarter round, or half, and so the pattern changes.
//!
//! At any time nearly every tile is at rest, and looks as it did in the last
//! frame. So each row is kept as it was painted, with the number of the wave
//! that each of its tiles stood at, and only those that are turning, or have
//! been passed by another wave since, are painted again. The pattern itself
//! is worked out once, finer than the screen, and read between its points.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How large a tile is with its grout.
const TILE: f32 = 82.0;
/// Half of a soft edge, on a tile that goes from -1 to 1.
const SOFT: f32 = 1.2 / TILE * 2.0;

/// The tile as it was painted, from one side to the other each way: how much
/// of the strong blue there is, in the lower half of a number, and how much
/// of the thin wash in the upper, each so many of 255.
static PAINTED: LazyLock<Vec<u32>> = LazyLock::new(|| {
    let at = |n: usize| n as f32 * (2.0 / SIDE as f32) - 1.0;
    let of = |n: usize| {
        let ink = painted(v2(at(n % (SIDE + 1)), at(n / (SIDE + 1)))) * 255.0 + 0.5;
        ink.x as u32 | (ink.y as u32) << 16
    };
    // (It is the same upside down.)
    let many = (SIDE + 1) * (SIDE + 1);
    let mut all: Vec<u32> = (0..many / 2 + 1).map(of).collect();
    all.extend_from_within(..many / 2);
    all[many / 2 + 1..].reverse();
    all
});
const SIDE: usize = 256;

fn painted(q: V2) -> V2 {
    let line = |far: f32| smoothstep(SOFT, -SOFT, far);
    let (mut blue, mut wash) = (0.0f32, 0.0f32);
    // Corners of the one kind: a quarter of a great ring, banded and
    // scalloped, and inside it leaves standing out from the corner.
    for c in [1.0, -1.0] {
        let d = (q - c).abs();
        let (r, a) = (d.length(), d.y.atan2(d.x) / 1.5708);
        blue = blue.max(line((r - 1.0).abs() - 0.055)).max(line((r - 0.73).abs() - 0.016));
        wash = wash.max(line((r - 0.845).abs() - 0.085));
        let s = a * 6.0;
        let x = (fract(s) - 0.5) / 6.0 * 1.5708;
        blue = blue.max(line(v2(x * 0.845, r - 0.845).length() - 0.038));
        blue = blue.max(line((r - 0.6 - 0.075 * (s * 3.14159).cos().abs()).abs() - 0.014));
        let y = (fract(a * 3.0) - 0.5) / 3.0 * 1.5708;
        let leaf = v2(y * r / 0.085, (r - 0.36) / 0.2).length() - 1.0;
        blue = blue.max(smoothstep(SOFT * 5.0, -SOFT * 5.0, leaf) * if y >= 0.0 { 1.0 } else { 0.55 });
        blue = blue.max(line((r - 0.135).abs() - 0.016));
    }
    // Corners of the other: a quarter of a flower.
    for c in [v2(1.0, -1.0), v2(-1.0, 1.0)] {
        let d = (q - c).abs();
        let (r, a) = (d.length(), d.y.atan2(d.x) / 1.5708 * 2.0);
        let s = (fract(a) - 0.5).abs() * 2.0;
        let edge = 0.5 * (0.6 + 0.4 * max(1.0 - s * s, 0.0).sqrt());
        wash = wash.max(line(r - edge) * (0.45 + 0.55 * smoothstep(0.45, 0.15, r)));
        blue = blue.max(line((r - edge).abs() - 0.017));
        if (0.15..=edge * 0.86).contains(&r) {
            blue = blue.max(0.9 * line(s * r * 0.4 - 0.012));
        }
        blue = blue.max(line((r - 0.17).abs() - 0.016));
    }
    // Between them, down the middle, a leaf each way and a bud where they
    // meet.
    let m = v2(q.x + q.y, q.x - q.y) * 0.7071;
    let vane = max((m - v2(0.0, 0.26)).length(), (m + v2(0.0, 0.26)).length()) - 0.36;
    wash = wash.max(line(vane) * 0.8);
    v2(blue.max(line(vane.abs() - 0.013)).max(line(m.length() - 0.06)), wash)
}

/// A dot of yellow in each corner, larger in those of the other kind.
#[inline(always)]
fn yellow(b: V2) -> f32 {
    let r = (1.0 - b.abs()).length();
    smoothstep(SOFT, -SOFT, r - if (b.x > 0.0) == (b.y > 0.0) { 0.12 } else { 0.15 })
}
/// How near a corner that is, both ways.
const CORNER: i32 = ((1.0 - 0.15 - SOFT) * ONE) as i32;

/// Places on a tile go in whole numbers, so many to one; what is a part of
/// one in so many of `ALL`, which is this many bits.
const ONE: f32 = 65536.0;
const ALL: i32 = 15;
const WHOLE: f32 = 32768.0;

struct Tile {
    cell: V2,
    /// Where it begins across.
    left: f32,
    /// How many waves have gone by, and whether the last is still turning it.
    waves: i32,
    turning: bool,
    /// How it stands: the cosine and the sine, larger for being smaller as
    /// it turns.
    way: V2,
    /// Its own lot, and what the light in it is moved by.
    lot: f32,
    tilt: f32,
}

struct Frame {
    kept: Arc<Kept<V3>>,
    /// At the first pixel of each tile in a row, the waves it was painted at.
    waves: Arc<Kept<i32>>,
    slid: V2,
    tiles: Vec<Tile>,
    /// The first row of them there is, and how many there are in each.
    first: i32,
    across: usize,
    /// The glaze between white and cream, and the grout.
    glaze: [V3; GLAZES],
    wall: V3,
    /// The window in a tile, by how far across the light a place is.
    window: [f32; WINDOW],
    veil: Same,
}
const GLAZES: usize = 128;
/// How far the window reaches, from where, and how many steps to a unit.
const WINDOW: usize = 320;
const WINDOW_FROM: f32 = 260.0;
const WINDOW_FINE: f32 = 2.0;

static KEPT: Keeper<V3> = Keeper::new();
static WAVES: Keeper<i32> = Keeper::new();
/// Not painted at all, or while it was turning.
const NONE: i32 = i32::MIN;

pub fn prepare(s: &Stage) -> Prep {
    let slid = 0.4 * s.pan + v2(17.0, 21.0);
    let from = v2(s.ring[0], s.ring[1]).mix(v2(s.art[0], s.art[1]), s.art[3]);
    let cell = |p: V2| ((p + slid) * (1.0 / TILE)).floor();
    let (low, high) = (cell(s.to_sonora(0.0, 0.0)), cell(s.to_sonora(s.screen.0 as f32, s.screen.1 as f32)));
    let across = (high.x - low.x) as usize + 1;
    let tiles = (0..across * ((high.y - low.y) as usize + 1))
        .map(|n| {
            let c = low + v2((n % across) as f32, (n / across) as f32);
            // The waves: out from the cover, one after another, slowly; each
            // turns every tile it passes a quarter round, or half, as chance
            // has it.
            let far = ((c + 0.5) * TILE - slid - from).length() / 108.0;
            let clock = s.time * 0.11 - 0.115 * far + 0.02 * hash2(c + 3.0);
            let (n, since) = (floor(clock), fract(clock));
            // Which way it is set after so many: summed over the last eight,
            // and before that by lot.
            let turns = |k: f32| 1.0 + step(0.7, hash2(c + k * 1.7));
            let eights = floor(n / 8.0);
            let mut way = floor(4.0 * hash2(c + eights * 3.0 + 5.0));
            for k in 0..modf(n, 8.0) as i32 {
                way += turns(eights * 8.0 + k as f32);
            }
            // The turn comes at the start of the wave's time: so what stands
            // now is what was turned to.
            let go = smoothstep(0.0, 1.0, clamp(since / 0.075, 0.0, 1.0));
            let lift = 4.0 * go * (1.0 - go);
            let angle = 1.5708 * (way + (go - 1.0) * turns(n - 1.0));
            Tile {
                cell: c,
                left: c.x * TILE - slid.x,
                waves: n as i32,
                turning: go < 1.0,
                way: v2(angle.cos(), angle.sin()) / (1.0 - 0.09 * lift),
                lot: hash2(c + 41.0),
                tilt: (hash2(c + 7.0) - 0.5) * 260.0 + 150.0 * lift,
            }
        })
        .collect();
    prepared(Frame {
        kept: KEPT.take(s),
        waves: WAVES.take(s),
        slid,
        tiles,
        first: low.y as i32,
        across,
        glaze: from_fn(|n| s.c[0].mix(s.c[1], (n as f32 + 0.5) * (0.35 / GLAZES as f32))),
        wall: s.c[1].mix(v3(0.78, 0.76, 0.72), 0.45),
        window: from_fn(|n| {
            let at = (n as f32 + 0.5) / WINDOW_FINE;
            0.4 * smoothstep(0.0, 34.0, at) * smoothstep(0.0, 34.0, 160.0 - at)
        }),
        veil: Same::default(),
    })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let many = strip.col.len();
    let at = [s.pan.x, s.pan.y];
    let mut kept = frame.kept.row(&strip, at, 1e-3, |all| all.resize(many, V3::ZERO));
    let mut waves = frame.waves.row(&strip, at, 1e-3, |all| all.resize(many, NONE));
    let down = floor((strip.y + frame.slid.y) * (1.0 / TILE)) as i32 - frame.first;
    let mut room = Vec::new();
    for tile in frame.tiles.iter().skip(down.max(0) as usize * frame.across).take(frame.across) {
        let pixels = strip.within(tile.left, tile.left + TILE);
        if pixels.is_empty() || (!tile.turning && waves[pixels.start] == tile.waves) {
            continue;
        }
        waves[pixels.start] = if tile.turning { NONE } else { tile.waves };
        tile.paint(s, frame, &strip, &mut kept[pixels.clone()], pixels, &mut room);
    }
    strip.col.copy_from_slice(&kept);
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.62 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

impl Tile {
    /// Paint what a row has of it.
    fn paint(&self, s: &Stage, frame: &Frame, strip: &Strip, all: &mut [V3], pixels: Range<usize>, room: &mut Vec<i16>) {
        let c = self.cell;
        let q = v2(strip.at(pixels.start), strip.y) + frame.slid;
        let f = (q * (1.0 / TILE) - c - 0.5) * 2.0;
        let step = strip.step * (2.0 / TILE);
        let turned = |p: V2| v2(self.way.x * p.x - self.way.y * p.y, self.way.y * p.x + self.way.x * p.y);
        let (e, on) = (turned(f), self.way * step);
        // The brush was never quite as full in one place as in another, nor
        // the hand quite steady; and some have fine cracks.
        let many = pixels.len();
        let cracked = self.lot >= 0.55;
        room.resize(6 * many, 0);
        let (aside, rest) = room.split_at_mut(many);
        let (below, rest) = rest.split_at_mut(many);
        let (full, rest) = rest.split_at_mut(many);
        let (fine, rest) = rest.split_at_mut(many);
        let (cream, craze) = rest.split_at_mut(many);
        along::noise_whole(e * 5.0 + 7.0 * c, on * 5.0, aside);
        along::noise_whole(e * 5.0 + 7.0 * c + 9.0, on * 5.0, below);
        along::noise_whole(e * 3.3 + 11.0 * c, on * 3.3, full);
        along::noise_whole(e * 14.0 + c, on * 14.0, fine);
        along::noise_whole(e * 2.0 + c, on * 2.0, cream);
        if cracked {
            along::noise_whole(e * 7.0 + 17.0 * c, on * 7.0, craze);
        }

        let table = &PAINTED[..];
        let whole = |v: f32| (v * ONE) as i32;
        let (mut x, mut y, on_x, on_y) = (whole(e.x), whole(e.y), whole(on.x), whole(on.y));
        let glaze = (0.25 * self.lot * WHOLE) as i32;
        // How far across the window it is.
        let across = |x: f32| x * 0.7 + strip.y + self.tilt - WINDOW_FROM;
        let mut window = (across(strip.at(pixels.start)) * (WINDOW_FINE * 1024.0)) as i32;
        let window_on = (strip.step * (0.7 * WINDOW_FINE * 1024.0)) as i32;
        // On this side of it the edge catches the light.
        let mut toward = f.dot(v2(-0.6, -0.8)) - 0.45;
        for i in 0..many {
            let (ex, ey) = (x, y);
            let (sheen, lit) = (window >> 10, toward);
            x += on_x;
            y += on_y;
            window += window_on;
            toward -= 0.6 * step;
            let edge = ex.abs().max(ey.abs());
            if edge >= OUTSIDE {
                all[i] = self.wall(frame, strip, pixels.start + i);
                continue;
            }
            let wobble = |noise: i16| (i32::from(noise) * (0.012 * ONE * 65536.0 / along::NOISE) as i32 >> 16) - (0.006 * ONE) as i32;
            let (bx, by) = (ex + wobble(aside[i]), ey + wobble(below[i]));
            let (blue, wash) = ink(table, bx, by);
            // How full the brush was.
            let full = ((0.62 * WHOLE) as i32 + (i32::from(full[i]) * (0.55 * WHOLE * 1.0079) as i32 >> ALL) - (i32::from(fine[i]) * (0.12 * WHOLE * 1.0079) as i32 >> ALL)) as u32;
            let mut look = frame.glaze[((glaze + (i32::from(cream[i]) * (0.1 * WHOLE * 1.0079) as i32 >> ALL)) as usize * GLAZES / (0.35 * WHOLE) as usize).min(GLAZES - 1)];
            // (So much of the ink, times that: 255 * 256 of the one, and
            // 32768 of the other, are all.)
            const INK: f32 = 1.0 / (255.0 * 256.0 * 128.0);
            if wash > 0 {
                look = look.mix(s.c[3], ((wash >> 2) * (full >> 1) >> 5) as f32 * (0.62 * INK));
            }
            if bx.abs() > CORNER && by.abs() > CORNER {
                let much = yellow(v2(bx as f32, by as f32) * (1.0 / ONE)) * (1.0 - blue as f32 * (1.0 / (255.0 * 256.0)));
                look = look.mix(s.c[4], 0.92 * much);
            }
            if blue > 0 {
                look = look.mix(s.c[2], min(((blue >> 2) * (full >> 1) >> 5) as f32 * (1.12 * INK), 0.96));
            }
            if cracked {
                let off = (i32::from(craze[i]) - (0.5 * along::NOISE) as i32).abs();
                if off < (0.02 * along::NOISE) as i32 {
                    look *= 1.0 - 0.07 * smoothstep(0.02, 0.0, off as f32 * (1.0 / along::NOISE));
                }
            }
            if (sheen as u32) < WINDOW as u32 {
                look = look.mix(s.c[5], frame.window[sheen as usize]);
            }
            if edge > RIM {
                look = self.rim(s, frame, strip, pixels.start + i, look, edge as f32 * (1.0 / ONE), lit);
            }
            all[i] = look;
        }
    }

    /// The glaze, rounded over at the edge, and the grout beside it.
    fn rim(&self, s: &Stage, frame: &Frame, strip: &Strip, i: usize, look: V3, edge: f32, lit: f32) -> V3 {
        // (The window is laid over the dark of the edge, and here beneath it;
        // it is as good as the same.)
        let mut look = look * (1.0 - 0.13 * smoothstep(0.93, 0.985, edge));
        if lit >= 0.0 {
            look = look.mix(s.c[5], 0.55 * smoothstep(0.955, 0.93, edge) * smoothstep(0.88, 0.925, edge));
        }
        let cover = smoothstep(0.985 + 0.012, 0.985 - 0.012, edge);
        if cover < 1.0 { self.wall(frame, strip, i).mix(look, cover) } else { look }
    }

    /// The wall behind.
    fn wall(&self, frame: &Frame, strip: &Strip, i: usize) -> V3 {
        frame.wall * (0.95 + 0.08 * noise((v2(strip.at(i), strip.y) + frame.slid) * 0.6))
    }
}
/// Past here there is only grout, and up to here only glaze.
const OUTSIDE: i32 = (0.997 * ONE) as i32;
const RIM: i32 = (0.88 * ONE) as i32;

/// How much there is of the blue and of the wash at a place on the tile, each
/// so many of 255 * 256: read between the four points about it.
#[inline(always)]
fn ink(table: &[u32], x: i32, y: i32) -> (u32, u32) {
    let place = |v: i32| ((v + ONE as i32) >> 1).clamp(0, 65535) as u32;
    let (x, y) = (place(x), place(y));
    let (part_x, part_y) = (x & 255, y & 255);
    let at = (y >> 8) as usize * (SIDE + 1) + (x >> 8) as usize;
    let four = &table[at..at + SIDE + 3];
    const HALVES: u32 = 0x00ff_00ff;
    let upper = (four[0] * (256 - part_x) + four[1] * part_x) >> 8 & HALVES;
    let lower = (four[SIDE + 1] * (256 - part_x) + four[SIDE + 2] * part_x) >> 8 & HALVES;
    let both = upper * (256 - part_y) + lower * part_y;
    (both & 0xffff, both >> 16)
}
