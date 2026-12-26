// SPDX-License-Identifier: AGPL-3.0-only

//! Helix: a ladder of two threads twisted round each other stands in dark
//! water, along the wheel's own curve. Something round goes up it a rung at
//! a time and undoes it as it goes. Two more are further off, out of focus,
//! and loose letters drift about.
//!
//! What is soft is laid out at every fourth pixel of every fourth row (the
//! light in the water, and the glow of what is near), and goes through every
//! second one, where the letters' glow is added to it, into the rows. The
//! ladders, the letters, and what is at work are then painted only where they
//! are (../ladder.rs).

use std::sync::OnceLock;

use crate::eights;
use crate::fours::{Four, Fours, four, room, spread};
use crate::glsl::*;
use crate::ladder::{At, Ladder, Letter, Room, Soft, Twist, Water, Work};
use crate::lines::Grid;
use crate::threads::Pool;
use crate::whole::{ALL, Shared, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel, and how far from it the ladder is.
const WHEEL: V2 = v2(988.25, 263.75);
const ROUND: f32 = 700.0;
/// How far from its middle whoever is at work comes, at most.
const LARGE: f32 = 72.0;

/// The least light that is seen, of all there is.
const LEAST: f32 = 1.5e-4;

/// One of the two ladders further off.
struct Far {
    ladder: Ladder,
    /// Where its middle is, which way it leans, and its size.
    at: V2,
    way: V2,
    size: f32,
    /// How far along it that is.
    along: f32,
}

/// Loose letters of one size, each in a cell of its own, and each row of
/// cells further aside than the last.
struct Loose {
    size: f32,
    /// Where the first cell is, and how many there are to a row.
    from: V2,
    wide: usize,
    cells: Vec<Option<Floating>>,
    /// How much of a glow there is room for by how far along its cell.
    room: Vec<i16>,
}

struct Floating {
    /// Where in its cell it is, and which way it is turned.
    at: V2,
    way: V2,
    glow: Four,
    sharp: Four,
}

struct Drawn {
    far: [Far; 2],
    near: Ladder,
    loose: [Loose; 2],
    work: Work,
    water: Water,
    /// Where the near ladder's middle is, and how far along that it begins.
    wheel: V2,
    along: f32,
    /// How much lighter each column is at the end, if it is, and how much
    /// more than all of the water's own color there is at every fourth.
    lift: Option<Vec<i16>>,
    less: Vec<i16>,
}

/// A row's light, what is behind the ladder being painted, and where that is
/// at every eighth point.
type Painting = (Fours, Vec<Four>, Vec<[f32; 2]>);

struct Frame {
    drawn: OnceLock<Drawn>,
    /// Rows of all that is soft: of every fourth pixel, and of every second.
    fourths: Shared<Soft>,
    twos: Shared<Soft>,
    /// What rows are painted in, and what nothing comes in front of.
    pool: Pool<Painting>,
}

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame { drawn: OnceLock::new(), fourths: Shared::new(), twos: Shared::new(), pool: Pool::new() })
}

fn draw(s: &Stage, grid: &Grid) -> Drawn {
    let t = s.time;
    let beat = (0.5 + 0.5 * (t * 6.2832).cos()).powi(8) * s.page[2];
    let far = [0.0, 1.0].map(|f: f32| {
        let size = 0.62 - 0.15 * f;
        let at = v2(590.0 + 90.0 * f, 150.0 + 190.0 * f) - s.pan * (0.02 + 0.02 * f);
        let (sin, cos) = (0.7 - 1.25 * f).sin_cos();
        let shift = -f64::from(6.0 - 3.0 * f) * f64::from(t) / f64::from(size);
        // From where to where along it is on the screen.
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for y in 0..=20 {
            let y = grid.to_sonora(0.0, y as f32 / 20.0 * grid.high as f32).y;
            let x = Far::cross(at, v2(cos, sin), y).0;
            if grid.at(v2(x, y)).x < grid.wide as f32 + 60.0 * grid.over {
                let along = sin * (x - at.x) + cos * (y - at.y);
                (low, high) = (min(low, along), max(high, along));
            }
        }
        let (low, high) = ((low - 60.0) / size, max(high + 60.0, low) / size);
        let from = f64::from(low) + shift;
        let ladder = Ladder::new(s, &Twist {
            turned: f64::from(0.34 * t * (1.0 - 2.0 * f) + 2.0 * f + 0.09 * s.mv[1]),
            reach: &|_| (30.0 - 7.0 * f) / size,
            blur: (4.2 - 0.8 * f) / size,
            from,
            to: from + f64::from(high - low),
            light: 0.2 - 0.05 * f,
            much: 0.75,
        });
        Far { ladder, at, way: v2(cos, sin), size, along: -low }
    });

    let wheel = WHEEL - s.pan * 0.12;
    let turned = f64::from(0.42 * t + 0.16 * s.mv[1]);
    // Up it comes, one rung to a beat; by the time it is out of the top there
    // is another.
    let hop = floor(t) + smoothstep(0.0, 0.34, fract(t));
    let at = 330.0 - modf(hop * 15.4, 700.0);
    let far_along = 1.0 / (ROUND - 110.0) * (max(grid.to_sonora(0.0, grid.high as f32).y - wheel.y, wheel.y) + 5.0);
    let along = far_along.atan() * ROUND;
    let near = Ladder::new(s, &Twist {
        turned,
        // (It is open where somebody is at work on it.)
        reach: &|from| {
            let o = from - along - at;
            let k = o * if o < 0.0 { 1.0 / 40.0 } else { 1.0 / 60.0 };
            46.0 * (1.0 + 0.95 * (-k * k).fexp())
        },
        blur: 0.8,
        from: f64::from(-along),
        to: f64::from(along),
        light: 1.0,
        much: 1.0,
    });
    let work = Work::new(s, at + along, beat);
    let (thick, bright) = (s.c[2].mix(s.c[1], 0.4) * 0.075, s.c[2].mix(s.c[1], 0.5) * 0.06);
    let water = Water::new(s.c[0], thick, bright, [s.c[1], s.c[2]], &work, &near);

    let loose = [0.0, 1.0].map(|f: f32| {
        let size = 92.0 - 26.0 * f;
        let drift = f64::from(t * (7.0 - 3.0 * f));
        let on = |y: f32| (f64::from(y) - drift) / f64::from(size) + 5.0 * f64::from(f);
        let pan = s.pan * 0.05;
        let (top, end) = (grid.to_sonora(0.0, 0.0) + pan, grid.to_sonora(grid.wide as f32, grid.high as f32) + pan);
        let first = v2(floor((top.x - 9.0) / size + 5.0 * f), on(top.y).floor() as f32);
        let (wide, high) = ((floor((end.x + 9.0) / size + 5.0 * f) - first.x) as usize + 1, (on(end.y).floor() as f32 - first.y) as usize + 1);
        let light = 0.32 - 0.14 * f;
        let cells = (0..wide * high).map(|n| {
            let c = first + v2((n % wide) as f32, (n / wide) as f32);
            let h = hash22(c);
            if h.x < 0.45 {
                return None;
            }
            let hue = [s.c[3], s.c[5], s.c[4], v3(0.66, 0.42, 1.0)][(h.y * 4.0) as usize & 3] * light;
            let (sin, cos) = (t * (h.y - 0.5) + 6.0 * h.x).sin_cos();
            Some(Floating { at: (hash22(c + 17.0) * 0.36 + 0.32) * size, way: v2(cos, sin), glow: four(hue * 0.22), sharp: four(hue) })
        }).collect();
        Loose {
            size,
            from: v2((first.x - 5.0 * f) * size, ((f64::from(first.y) - 5.0 * f64::from(f)) * f64::from(size) + drift) as f32) - pan,
            wide,
            cells,
            // (With as much more of nothing as eights can reach past the end
            // of a cell.)
            room: {
                let mut room: Vec<i16> = (0..size as usize * 2 + 1).map(|i| part(smoothstep(0.5, 0.4, ((i as f32 + 0.5) * 0.5 / size - 0.5).abs()))).collect();
                room.resize(room.len() + (40.0 / grid.over) as usize + 8, 0);
                room
            },
        }
    });

    let lifted = 1.0 + 0.3 * s.mv[3];
    let lift = (s.page[0] < 1.0 || s.mv[3] > 0.0).then(|| (0..room(grid.wide)).map(|i| ((hush(s, grid.to_sonora(i as f32, 0.0).x) * lifted - 1.0) * ALL) as i16).collect());
    let less = (0..places(grid)).map(|i| hush(s, grid.to_sonora(4.0 * i as f32, 0.0).x)).map(|hush| (((0.2 + 0.8 * hush) / (hush * lifted) - 1.0) * ALL) as i16).collect();
    Drawn { far, near, loose, work, water, wheel, along, lift, less }
}

/// How many places of every fourth pixel there are to a row.
fn places(grid: &Grid) -> usize {
    room(grid.wide.div_ceil(4) + 2)
}

/// The two shapes of loose letters: their glow, themselves, how far each is
/// seen from its outline.
fn shapes() -> &'static [(Letter, f32, Letter, f32); 2] {
    static SHAPES: OnceLock<[(Letter, f32, Letter, f32); 2]> = OnceLock::new();
    SHAPES.get_or_init(|| [0.0, 1.0].map(|f: f32| {
        let (reach, soft) = (6.0 * ((0.32 - 0.14 * f) * 0.22 / LEAST).ln(), 1.2 + 2.0 * f);
        (Letter::glow(reach, |past| (-max(past, 0.0) / 6.0).exp()), reach, Letter::sharp(soft, |past| smoothstep(soft, -soft, past)), soft)
    }))
}

/// How much of the light there is so far across, where it makes way for
/// words.
fn hush(s: &Stage, x: f32) -> f32 {
    1.0 - 0.5 * smoothstep(340.0, 470.0, x) * (1.0 - s.page[0])
}

impl Far {
    /// Where a row crosses its middle, which is bent a little, and how much
    /// further from that each place across is.
    fn cross(at: V2, way: V2, y: f32) -> (f32, f32) {
        let down = y - at.y;
        let (mut x, mut slope) = (down * way.y / way.x, way.x);
        for _ in 0..3 {
            let along = way.y * x + way.x * down;
            slope = way.x - 0.0012 * along * way.y;
            x -= (way.x * x - way.y * down - 0.0006 * along * along) / slope;
        }
        (at.x + x, slope)
    }

    /// Paint what a row has of it.
    fn paint(&self, grid: &Grid, y: f32, light: &mut [Four], under: &mut [Four], ends: &mut [[f32; 2]], soft: &[&Soft; 2]) {
        let (x, slope) = Far::cross(self.at, self.way, y);
        let reach = (self.ladder.outer() * self.size + 2.0) / (slope - 0.05);
        let Some((from, eights)) = within(grid, x - reach, x + reach) else { return };
        spread(&mut under[..8 * eights], &soft[0].rest[from / 2..], &soft[1].rest[from / 2..]);
        let over = 1.0 / self.size;
        for (k, end) in ends[..=eights].iter_mut().enumerate() {
            let d = grid.to_sonora((from + 8 * k) as f32, 0.0).x - self.at.x;
            let (across, along) = (self.way.x * d - self.way.y * (y - self.at.y), self.way.y * d + self.way.x * (y - self.at.y));
            *end = [along * over + self.along, (across - 0.0006 * along * along) * over];
        }
        self.ladder.paint(&mut light[from..], under, &mut ends[..=eights]);
    }
}

/// The pixels from one place across to another, by eights: the first of them,
/// and how many eights there are.
fn within(grid: &Grid, from: f32, to: f32) -> Option<(usize, usize)> {
    let at = |x: f32| (grid.at(v2(x, 0.0)).x.max(0.0) as usize).min(grid.wide);
    let (from, to) = (at(from) & !7, at(to));
    (from < to).then(|| (from, (to - from).div_ceil(8)))
}

impl Drawn {
    /// Where a place is about the near ladder: how far along from where it
    /// begins, and how far across.
    #[inline(always)]
    fn about(&self, x: f32, y: f32) -> [f32; 2] {
        let d = v2(x, y) - self.wheel;
        [d.y.fatan2(-d.x) * ROUND + self.along, d.length() - ROUND]
    }

    /// A row of all that is soft, at every fourth pixel.
    fn fourths(&self, s: &Stage, grid: &Grid, n: usize, soft: &mut Soft) {
        let p = grid.to_sonora(0.0, 4.0 * n as f32);
        let step = 4.0 / grid.over;
        let mut murk = vec![0; self.less.len()];
        eights::fbm((p + s.pan * 0.05) * 0.0052 + v2(0.02 * s.time, -0.013 * s.time) + s.own(2.0), v2(step * 0.0052, 0.0), 5, &mut murk);
        let ends: Vec<[f32; 2]> = (0..=murk.len() / 8).map(|k| self.about(p.x + 8.0 * step * k as f32, p.y)).collect();
        self.water.row(soft, &self.work, &murk, &self.less, &ends);
    }

    /// The same at every second one, with the letters' glow.
    fn twos(&self, s: &Stage, grid: &Grid, n: usize, soft: &mut Soft, fourths: &Shared<Soft>) {
        let [above, below] = [n / 2, n.div_ceil(2)].map(|n| fourths.row(n, |soft| self.fourths(s, grid, n, soft)));
        let have = 2 * self.less.len() - 2;
        for (to, above, below) in [(&mut soft.water, &above.water, &below.water), (&mut soft.rest, &above.rest, &below.rest), (&mut soft.close, &above.close, &below.close)] {
            to.resize(have + 8, [0; 4]);
            spread(&mut to[..have], above, below);
        }
        let y = grid.to_sonora(0.0, 2.0 * n as f32).y;
        for (loose, shape) in self.loose.iter().zip(shapes()) {
            loose.glow(s, grid, y, shape, &mut soft.rest);
        }
        for (all, more) in soft.water.iter_mut().zip(&soft.rest) {
            for (all, more) in all.iter_mut().zip(more) {
                *all += *more;
            }
        }
    }
}

impl Loose {
    /// The letters in a row: how far down in its cell the row is, where each
    /// cell begins, and what is in it.
    fn row(&self, s: &Stage, y: f32) -> (f32, impl Iterator<Item = (f32, &Floating)>) {
        let down = (y - self.from.y) / self.size;
        let n = down as usize;
        let from = self.from.x - 9.0 * (0.3 * s.time + (y + 0.05 * s.pan.y) * 0.01).sin();
        let cells = &self.cells[n * self.wide..(n + 1) * self.wide];
        ((down - n as f32) * self.size, cells.iter().enumerate().filter_map(move |(i, cell)| cell.as_ref().map(|cell| (from + i as f32 * self.size, cell))))
    }

    /// Their glow, at every second pixel.
    fn glow(&self, s: &Stage, grid: &Grid, y: f32, shape: &(Letter, f32, Letter, f32), light: &mut [Four]) {
        let (down, all) = self.row(s, y);
        let high = part(smoothstep(0.5, 0.4, (down / self.size - 0.5).abs()));
        if high == 0 {
            return;
        }
        let (step, over) = (2.0 / grid.over, 0.5 * grid.over);
        let left = grid.to_sonora(0.0, 0.0).x;
        // (The ball at the end of one is as far as 13 from its middle.)
        let reach = shape.1 + 13.4;
        for (x, one) in all {
            let far = down - one.at.y;
            if far.abs() > reach {
                continue;
            }
            let off = |to: f32| (((to - left) * over).max(-1.0) + 1.0) as usize;
            let half = (reach * reach - far * far).sqrt();
            let (from, to) = (off(x + max(one.at.x - half, 0.0)), off(x + min(one.at.x + half, self.size)).min(light.len() - 8));
            if from >= to {
                continue;
            }
            let along = left + from as f32 * step - x;
            let d = v2(along - one.at.x, far);
            let at = At::new(v2(one.way.x * d.x - one.way.y * d.y, one.way.y * d.x + one.way.x * d.y), one.way * step);
            let room = Room { by: &self.room, at: max(2.0 * along, 0.0), on: 2.0 * step, end: 2.0 * self.size, high };
            shape.0.add_glow(&mut light[from..], to - from, &one.glow, &at, &room);
        }
    }

    /// Themselves.
    fn paint(&self, s: &Stage, grid: &Grid, y: f32, shape: &(Letter, f32, Letter, f32), light: &mut [Four]) {
        let (down, all) = self.row(s, y);
        let step = 1.0 / grid.over;
        let left = grid.to_sonora(0.0, 0.0).x;
        let soft = shape.3;
        for (x, one) in all {
            let far = down - one.at.y;
            if far.abs() > 13.4 + soft {
                continue;
            }
            // Within the ball's thickness of the line through it, and between
            // its two ends.
            let (cos, sin) = (one.way.x, one.way.y);
            let thick = 4.4 + soft;
            let (mut low, mut high) = (-13.4 - soft, 13.4 + soft);
            let mut cut = |slope: f32, on: f32, from: f32, to: f32| {
                if slope.abs() > 0.05 {
                    let over = 1.0 / slope;
                    let (a, b) = ((from - on) * over, (to - on) * over);
                    (low, high) = (max(low, min(a, b)), min(high, max(a, b)));
                }
            };
            cut(sin, cos * far, -thick, thick);
            cut(cos, -sin * far, -8.0 - soft, 13.4 + soft);
            let off = |to: f32| (((to - left) * grid.over).max(-1.0) + 1.0) as usize;
            let (from, to) = (off(x + one.at.x + low), off(x + one.at.x + high).min(grid.wide));
            if from >= to {
                continue;
            }
            let d = v2(left + from as f32 * step - x - one.at.x, far);
            let at = At::new(v2(cos * d.x - sin * d.y, sin * d.x + cos * d.y), one.way * step);
            shape.2.add(&mut light[from..], to - from, &one.sharp, &at);
        }
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let drawn = frame.drawn.get_or_init(|| draw(s, &grid));
    let y = grid.row(row.y);
    let soft = [y / 2, y.div_ceil(2)].map(|n| frame.twos.row(n, |soft| drawn.twos(s, &grid, n, soft, &frame.fourths)));
    let soft = [&*soft[0], &*soft[1]];
    // (With room to go on for a whole number of eights from anywhere, and for
    // the ends of these and one more.)
    let new = || (Fours { light: vec![[0; 4]; room(grid.wide) + 8], spark: Vec::new() }, vec![[0; 4]; room(grid.wide) + 8], vec![[0.0; 2]; grid.wide / 8 + 4]);
    frame.pool.with(new, |(light, under, ends)| {
        let all = &mut light.light;
        spread(&mut all[..room(grid.wide)], &soft[0].water, &soft[1].water);
        for far in &drawn.far {
            far.paint(&grid, row.y, all, under, ends, &soft);
        }
        for (loose, shape) in drawn.loose.iter().zip(shapes()) {
            loose.paint(s, &grid, row.y, shape, all);
        }

        // The one we came to see.
        let down = row.y - drawn.wheel.y;
        let middle = drawn.wheel.x - (ROUND * ROUND - down * down).sqrt();
        if let Some((from, eights)) = within(&grid, middle - 108.0, middle + 108.0) {
            for k in (0..eights + 2).step_by(2) {
                ends[k] = drawn.about(grid.to_sonora((from + 8 * k) as f32, 0.0).x, row.y);
                if k > 0 {
                    ends[k - 1] = std::array::from_fn(|n| 0.5 * (ends[k - 2][n] + ends[k][n]));
                }
            }
            let ends = &mut ends[..=eights];
            spread(&mut under[..8 * eights], &soft[0].close[from / 2..], &soft[1].close[from / 2..]);
            drawn.near.paint(&mut all[from..], under, ends);
            if ends.iter().any(|end| (end[0] - drawn.work.at).abs() < LARGE + 10.0) {
                drawn.work.paint(&mut all[from..], ends);
            }
        }
        light.show_free(s, drawn.lift.as_deref(), row);
    });
}
