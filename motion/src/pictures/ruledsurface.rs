// SPDX-License-Identifier: AGPL-3.0-only

//! Ruled Surface: three surfaces, one within the other, each of threads that
//! are straight and go from one hoop to another. The hoops turn, and as the
//! one goes ahead of the other the surface closes in at its waist and opens
//! again.
//!
//! Every thread is a straight line on the screen too. Once a frame, each is
//! cut into stretches of a few rows, by how near it is there. A row lists
//! where it crosses them, and lays them over the ground (../threads.rs). Only
//! the nearest thread to a point is seen on the front of a surface and on its
//! back: so where they crowd, toward the sides, each is kept between the two
//! lines that lie half way to its neighbors.

use std::sync::OnceLock;

use crate::glsl::*;
use crate::lines::{Grid, way};
use crate::threads::{Down, FINE, Halves, Hoop, Ink, Inked, Pool, Ruled, Rules, SOFT, STRETCH, Stretch, Veil};
use crate::whole::{Before, part};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far a hoop's edge is seen, a little more than is thick.
const EDGE: f32 = 4.6;
/// How much further than a hoop a surface goes, up and down.
const PAST: f32 = 3.0;

/// How it is seen: from the front and from below, and leaning.
struct View {
    middle: V2,
    lean: V2,
    tilt: V2,
}

impl View {
    fn new(s: &Stage) -> View {
        let t = s.time;
        View { middle: v2(520.0, 226.0) - s.pan * 0.3, lean: way(0.24 * (0.071 * t).sin() + 0.12), tilt: way(0.42 + 0.2 * (0.09 * t).sin()) }
    }

    /// Where a place is on the screen, and how near.
    fn see(&self, x: f32, y: f32, z: f32) -> (V2, f32) {
        let up = self.tilt.x * y - self.tilt.y * z;
        (self.middle + v2(self.lean.x * x - self.lean.y * up, self.lean.y * x + self.lean.x * up), self.tilt.y * y + self.tilt.x * z)
    }
}

/// One of the three surfaces.
struct Surface {
    /// How far its threads are from its middle at the hoops, how far up and
    /// down these are, and how many threads go each way round.
    round: f32,
    high: f32,
    many: usize,
    /// How far round the hoops have come, and how far the lower one is ahead.
    turn: f32,
    ahead: f32,
    /// How much it is bent in between them.
    bend: f32,
    /// Where its light is, as a number of threads.
    light: f32,
}

fn surfaces(s: &Stage) -> [Surface; 3] {
    let t = f64::from(s.time);
    [(262.0, 176.0, 64, 0.05, 1.0), (184.0, 198.0, 50, 0.07, -1.0), (106.0, 220.0, 36, 0.09, 1.0)].map(|(round, high, many, speed, way)| Surface {
        round,
        high,
        many,
        turn: (way * speed * t).rem_euclid(std::f64::consts::TAU) as f32,
        ahead: 0.0,
        bend: 0.0,
        light: (0.05 * t * way).rem_euclid(1.0) as f32 * many as f32,
    })
}

/// A line from the one hoop to the other, on a grid.
struct Line {
    from: V2,
    to: V2,
    /// How near it is at either end.
    near: [f32; 2],
    down: Down,
    /// Whether it is on the front, where this is more than nothing, or on the
    /// back, by rows.
    front: Down,
}

/// How far across a level line goes with each row, in points: as good as all
/// the way.
const LEVEL: f32 = 2000.0;

fn line(view: &View, grid: &Grid, of: &Surface, turned: f32, ahead: f32) -> Line {
    let ((sin, cos), (sin2, cos2)) = (turned.fsin_cos(), (turned + ahead).fsin_cos());
    let (from, near) = view.see(of.round * cos, -of.high, of.round * sin);
    let (to, near2) = view.see(of.round * cos2, of.high, of.round * sin2);
    let (from, to) = (grid.at(from), grid.at(to));
    // Which way the surface faces there changes evenly along it.
    let bend = of.bend * view.tilt.y;
    let faces = [bend + of.round * view.tilt.x * sin, -bend + of.round * view.tilt.x * sin2];
    let (way, middle) = (to - from, (from + to) * 0.5);
    let per = if way.y.abs() * LEVEL > way.x.abs() && way.y != 0.0 { 1.0 / way.y } else { LEVEL / max(way.x.abs(), 1e-6) };
    let (over, more) = (way.x * per, (faces[1] - faces[0]) * per);
    Line { from, to, near: [near, near2], down: Down { at: middle.x - middle.y * over, over }, front: Down { at: 0.5 * (faces[0] + faces[1]) - middle.y * more, over: more } }
}

/// The threads on a grid, or their soft edges.
struct Strung {
    grid: Grid,
    rules: Rules,
    inks: Vec<Ink>,
}

fn string(s: &Stage, grid: &Grid, soft: bool) -> Strung {
    let view = View::new(s);
    let ring = |k: f32| {
        let (k, all) = (modf(k, 5.0), [s.c[1], s.c[2], s.c[3], s.c[4], s.c[5]]);
        let i = k as usize % 5;
        all[i].mix(all[(i + 1) % 5], fract(k))
    };
    let mut rules = Rules::new(grid);
    let mut inks = Vec::with_capacity(300);
    for (k, mut of) in surfaces(s).into_iter().enumerate() {
        of.ahead = 1.5 + 1.2 * (0.115 * s.time + 1.5 * k as f32).sin();
        of.bend = (1.0 - of.ahead.cos()) * 0.5 * of.round * of.round / of.high;
        let step = TAU / of.many as f32;
        for (other, ahead) in [(0.0, of.ahead), (1.0, -of.ahead)] {
            // All of its threads, and the lines half way between them.
            let lines: Vec<Line> = (0..2 * of.many).map(|i| line(&view, grid, &of, of.turn + 0.5 * step * i as f32, ahead)).collect();
            for i in 0..of.many {
                let n = i as f32;
                let past = modf(if other == 0.0 { of.light - n } else { of.light + n }, of.many as f32);
                let light = 0.62 + 0.38 * (-past / 6.0).fexp();
                let takes = 1.0 - ring(5.0 * n / of.many as f32 + 1.6 * k as f32 + other);
                let edge = takes * (0.05 * light);
                // (Both together take their sum, one after another a little
                // less.)
                inks.push(if soft { Ink::new(edge, 0.0) } else { Ink::new(takes * (0.92 * light) * (1.0 + edge * 0.7), light) });
                let before = &lines[(2 * i + 2 * of.many - 1) % (2 * of.many)];
                lay(&mut rules, grid, &of, &lines[2 * i], [before, &lines[2 * i + 1]], inks.len() - 1, soft);
            }
        }
    }
    Strung { grid: *grid, rules, inks }
}

/// Put down a thread, given the lines half way to the ones beside it.
fn lay(rules: &mut Rules, grid: &Grid, of: &Surface, thread: &Line, beside: [&Line; 2], ink: usize, soft: bool) {
    let (from, to) = (thread.from, thread.to);
    let near = |along: f32| 0.36 + 0.64 * smoothstep(-0.9 * of.round, 0.9 * of.round, mix(thread.near[0], thread.near[1], along.clamp(0.0, 1.0)));
    let reach = |near: f32| if soft { SOFT * 3.0 } else { FINE * (0.45 + 0.4 * near).sqrt() } * grid.over;
    let far = [reach(near(0.0)), reach(near(1.0))];
    if grid.misses(from.min(to), from.max(to), max(far[0], far[1])) {
        return;
    }
    let long = (to - from).length();
    let way = (to - from) * (1.0 / max(long, 1e-3));
    let per = 1.0 / max(way.y.abs(), 1.0 / LEVEL);
    let over = 1.0 / if (to.y - from.y).abs() > 1e-3 { to.y - from.y } else { 1e-3 };

    // The rows it comes into, and those with neither end near.
    let row = |y: f32| y.clamp(0.0, grid.high as f32) as usize;
    let down = to.y >= from.y;
    let (top, low) = if down { ((from.y, far[0]), (to.y, far[1])) } else { ((to.y, far[1]), (from.y, far[0])) };
    let rows = row(top.0 - top.1)..row(low.0 + low.1 + 1.0);
    let clear = row(top.0 + top.1 + 2.0)..row(low.0 - low.1);
    // Those in which a line beside it is no further off than it reaches, and
    // where that goes from the front to the back.
    let most = reach(1.0) * per;
    let close = beside.map(|line| {
        let (at, over) = (line.down.at - thread.down.at, 1.0 / (line.down.over - thread.down.over));
        let (one, two) = ((-most - at) * over, (most - at) * over);
        row(min(one, two))..row(max(one, two) + 1.0)
    });
    let turns = beside.map(|line| row(1.0 - line.front.at / line.front.over));
    let mut stops = [clear.start, clear.end, close[0].start, close[0].end, close[1].start, close[1].end, turns[0], turns[1]];
    stops.sort_unstable();
    let mut stops = stops.into_iter().peekable();

    let mut ends = [None; 2];
    let mut end = |rules: &mut Rules, last: usize| {
        *ends[last].get_or_insert_with(|| {
            let at = [from, to][last];
            let past = (to - from) * (PAST / (2.0 * of.high));
            let edge = if last == 0 { beside[1].from - beside[0].from } else { beside[1].to - beside[0].to };
            let out = v2(edge.y, -edge.x) * (1.0 / max(edge.length(), 1e-6));
            let (long, last_at, inward) = if last == 0 { (-long, at - past, way) } else { (long, at + past, way * -1.0) };
            rules.end(at, way, long, far[last], last_at, if out.dot(inward) > 0.0 { out } else { out * -1.0 })
        })
    };

    let mut y = rows.start;
    let mut there = near((y as f32 - from.y) * over);
    while y < rows.end {
        while stops.next_if(|stop| *stop <= y).is_some() {}
        let next = rows.end.min((y / STRETCH + 1) * STRETCH);
        let next = stops.peek().map_or(next, |stop| next.min(*stop));
        let much = [there, near((next as f32 - from.y) * over)];
        there = much[1];
        let reach = reach(0.5 * (much[0] + much[1]));
        let middle = 0.5 * (y + next - 1) as f32;
        let is_end = if clear.contains(&y) { None } else { Some(end(rules, usize::from((middle > 0.5 * (from.y + to.y)) == down))) };
        let stretch = Stretch { rows: y..next, middle: thread.down, wide: reach * per, on: way.y / reach, ink, much, end: is_end };
        let near = close.each_ref().map(|close| close.contains(&y));
        y = next;
        if !near[0] && !near[1] {
            rules.add(&stretch, None, None);
            continue;
        }
        let x = beside.map(|line| line.down.at(middle) - thread.down.at(middle));
        let kept = |n: usize| Some(beside[n].down).filter(|_| near[n]);
        if (beside[0].front.at(middle) > 0.0) == (beside[1].front.at(middle) > 0.0) {
            // It is between the two, or past both of them.
            let (left, right) = match (x[0] < 0.0, x[1] < 0.0) {
                (true, false) => (kept(0), kept(1)),
                (false, true) => (kept(1), kept(0)),
                (true, true) => (kept(usize::from(x[1] > x[0])), None),
                (false, false) => (None, kept(usize::from(x[1] < x[0]))),
            };
            rules.add(&stretch, left, right);
        } else {
            // It goes round the side here, and is on the front as far as the
            // one line and on the back as far as the other.
            for line in [kept(0), kept(1)] {
                if x[0] + x[1] < 0.0 { rules.add(&stretch, line, None) } else { rules.add(&stretch, None, line) }
            }
        }
    }
}

struct Rest {
    halves: Halves,
    hoops: Vec<Hoop>,
    hoop: Ink,
    /// How light the ground is across, at every second point.
    across: Vec<i16>,
    /// How much of the way toward plain paper the picture goes for the song's
    /// words, across.
    words: Vec<i16>,
    pool: Pool<(Inked, Ruled)>,
}

fn rest(s: &Stage, grid: &Grid) -> Rest {
    let view = View::new(s);
    let hoops = surfaces(s).iter().flat_map(|of| [-of.high, of.high].map(|y| Hoop::new(grid, grid.at(view.see(0.0, y, 0.0).0), v2(of.round, of.round * view.tilt.y), view.lean, EDGE))).collect();
    let half = grid.half();
    Rest {
        halves: Halves::new(grid),
        hoops,
        hoop: Ink::new((1.0 - v3(0.62, 0.36, 0.1)) * (0.7 * 0.8), 0.7),
        across: (0..half.wide.next_multiple_of(8)).map(|i| half.to_sonora(i as f32, 0.0).x - view.middle.x).map(|x| part((-x * x / 50000.0).fexp())).collect(),
        words: (0..grid.wide.next_multiple_of(8) + 16).map(|i| part(smoothstep(345.0, 440.0, grid.to_sonora(i as f32, 0.0).x))).collect(),
        pool: Pool::new(),
    }
}

struct Frame {
    /// The threads themselves, and their soft edges.
    strung: Before<Strung, 2>,
    rest: OnceLock<Rest>,
}

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame { strung: Before::new(), rest: OnceLock::new() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let grid = Grid::of(s, row);
    let [fine, soft] = frame.strung.all(|n| if n == 0 { string(s, &grid, false) } else { string(s, &grid.half(), true) });
    let rest = frame.rest.get_or_init(|| rest(s, &grid));
    let y = grid.row(row.y);
    let words = 0.42 * (1.0 - s.page[0]) * smoothstep(62.0, 112.0, row.y) * smoothstep(384.0, 344.0, row.y);
    rest.pool.with(|| (Inked::new(grid.wide), Ruled::default()), |(inked, ruled)| {
        rest.halves.row(inked, y, grid.wide, |inked, y| {
            let down = soft.grid.to_sonora(0.0, y as f32).y - (226.0 - 0.3 * s.pan.y);
            inked.ground(s.c[0], s3(1.0), &rest.across, 0.4 * (-down * down / 50000.0).exp());
            ruled.cross(&soft.rules, y);
            inked.rule(&soft.rules, &soft.inks, ruled, false);
            0..soft.grid.wide
        });
        ruled.cross(&fine.rules, y);
        inked.rule(&fine.rules, &fine.inks, ruled, true);
        for hoop in &rest.hoops {
            inked.hoop(hoop, &rest.hoop, 1.5, y, grid.wide);
        }
        inked.show(s, 0, s.c[0], &Veil { least: 0.0, across: &rest.words, down: words }, 0.6, row.rgba);
    });
}
