// SPDX-License-Identifier: AGPL-3.0-only

//! A rose window: three rounds of openings filled with old glass turn against
//! each other in a great wheel of stone, with the day going over behind them,
//! and what light they let in hangs in shafts before the wall.
//!
//! An opening is the same each time it comes round, so one of each is kept
//! as a small picture of its glass, without the light behind it, and read
//! wherever it has turned to (../wheel.rs). The stone and the wall stay where
//! they are and are kept too. The shafts only go by the way from the middle,
//! and are in a table. The day, and the dust the shafts are seen in, go so
//! softly that a few rows share one of theirs.

use std::sync::{Arc, OnceLock};

use crate::along::Fields;
use crate::eights::Held;
use crate::eights;
use crate::fours::{Four, four};
use crate::glsl::*;
use crate::lines::Grid;
use crate::paint::{Keeper, Kept};
use crate::threads::Pool;
use crate::wheel::{BORDER, DAY, LEAD, Lasting, OTHER, OUT, PLACES, Place, RIB, RIB_OVER, Ring, Rose, Round, Rounds, SHAFT, STONE, TONE, Wall, places, places_in, turn};
use crate::whole::{self, Before, Shared};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel, the arc its rows start on, and where the window
/// ends and the wall begins.
const MIDDLE: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
const EDGE: f32 = ARC + 100.0;
/// Where the rounds end, the outermost first, and the ribs of stone about
/// them; how often each comes round (of the first, two by two), and how fast
/// it turns.
const ENDS: [f32; 4] = [EDGE, ARC + 8.0, ARC - 208.0, 0.0];
const RIBS: [f32; 4] = [EDGE - 3.0, ARC + 4.0, ARC - 208.0, -100.0];
const MANY: [u32; 3] = [24, 24, 12];
const RATES: [f64; 3] = [0.026, -0.021, 0.016];
/// How many places of an opening are kept to a pixel.
const FINE: V2 = v2(2.5, 2.5);
/// How far apart the rows are that the day and the dust are worked out in.
const DAYS: f32 = 20.0;
const DUSTS: f32 = 5.0;
/// How large a cell with a mote in it is, and how far from its middle, in
/// cells, one is seen.
const CELL: f32 = 19.0;
const MOTE: f32 = 0.09;

struct Frame {
    window: Arc<Before<Round, 3>>,
    places: Arc<Kept<Place>>,
    still: Arc<Kept<i16>>,
    air: Arc<Kept<Air>>,
    day: Day,
    shafts: Shafts,
    dust: Shared<Vec<i16>>,
    motes: Vec<V2>,
    rib: [[i16; 2]; RIB],
    /// How much is left of each pixel, where there is a list.
    hush: OnceLock<Vec<i16>>,
    pool: Pool<Room>,
}

/// Where a place before the wall is from the middle: which way, how far, and
/// how much of a shaft is left there.
#[derive(Clone, Copy)]
struct Air {
    way: f32,
    far: f32,
    left: f32,
}

#[derive(Default)]
struct Room {
    day: Vec<i16>,
    dust: Vec<i16>,
    motes: Vec<Four>,
}

static WINDOW: Lasting<Before<Round, 3>> = Lasting::new();
static STILL: Keeper<i16> = Keeper::new();
static AIR: Keeper<Air> = Keeper::new();

pub fn prepare(s: &Stage) -> Prep {
    let shafts = Shafts::new(s);
    prepared(Frame {
        window: WINDOW.take(s, Before::new),
        places: PLACES.take(s),
        still: STILL.take(s),
        air: AIR.take(s),
        day: Day::new(s),
        dust: Shared::new(),
        motes: motes(s),
        shafts,
        rib: std::array::from_fn(|n| {
            let band = (n as f32 + 0.5) / RIB_OVER;
            [smoothstep(7.0, 5.6, band), (0.65 + 0.5 * (band * 0.45).cos()) / 1.25].map(whole::part)
        }),
        hush: OnceLock::new(),
        pool: Pool::new(),
    })
}

/// How far the wheel has turned the rounds.
fn wheel(s: &Stage) -> f64 {
    0.03 * f64::from(s.mv[1])
}

/// The day outside: cloud going over, and the sun behind one part of the
/// window. It goes across, and comes round again.
struct Day {
    sun: V2,
    high: f32,
    cloud: V2,
    /// The sun's part in each place of a row, and the light above.
    across: OnceLock<Vec<[f32; 2]>>,
    rows: Shared<Vec<i16>>,
}

impl Day {
    fn new(s: &Stage) -> Day {
        let go = fract(s.time / 26.0);
        let high = (std::f32::consts::PI * go).sin();
        Day { sun: v2(150.0 + 760.0 * go, 330.0 - 300.0 * high), high, cloud: v2(0.21 * s.time, 0.05 * s.time) + s.own(1.0), across: OnceLock::new(), rows: Shared::new() }
    }

    /// It at every eighth pixel of a row, and one more.
    fn row(&self, s: &Stage, row: &Row, y: f32, many: usize, day: &mut Vec<i16>) {
        let bell = |off: f32| (-off * off).exp();
        let step = 8.0 * row.step;
        let across = self.across.get_or_init(|| (0..places_in(many)).map(|n| row.x + n as f32 * step).map(|x| [bell((x - self.sun.x) / 190.0), bell((x - 430.0) / 330.0)]).collect());
        let at = |n: usize| self.rows.row(n, |row_n| {
            let y = n as f32 * DAYS;
            let mut cloud = vec![0.0; across.len()];
            Fields::new(s).fbm3(v2(row.x, y) * 0.0045 + self.cloud, v2(step * 0.0045, 0.0), &mut cloud);
            let down = [self.high * bell((y - self.sun.y) / 150.0), 0.4 * bell((y - 90.0) / 210.0)];
            row_n.clear();
            row_n.extend(cloud.iter().zip(across).map(|(cloud, across)| {
                let day = (0.42 + 0.82 * cloud) * (0.72 + across[0] * down[0] + across[1] * down[1]) * (1.0 + 0.4 * s.mv[3]);
                (day * DAY).min(whole::ALL) as i16
            }));
        });
        whole::mix_rows(&at((y / DAYS) as usize), &at((y / DAYS) as usize + 1), fract(y / DAYS), day);
    }
}

/// Which of the colors a glass is.
fn glass_hue(h: f32) -> usize {
    if h < 0.36 { 0 } else if h < 0.58 { 1 } else if h < 0.74 { 2 } else if h < 0.86 { 3 } else { 4 }
}

/// The color of the glass going out in long shafts, by the way from the
/// middle: a number for each `SHAFT` of that, from one on.
struct Shafts {
    from: i32,
    all: Vec<Four>,
}
/// How light they are in there, and before the wall.
const LIT: f32 = 0.25;

impl Shafts {
    fn new(s: &Stage) -> Shafts {
        let way = |y: f32| f64::from(((s.to_sonora(0.0, y).y - MIDDLE.y) / EDGE).clamp(-1.0, 1.0).asin()) / std::f64::consts::TAU * f64::from(SHAFT);
        let (from, to) = (way(0.0) as i32 - 2, way(s.screen.1 as f32) as i32 + 2);
        let turned = (RATES[0] * f64::from(s.time) + wheel(s)) / std::f64::consts::TAU;
        let mut shafts = vec![s3(0.0); (to - from) as usize + 1];
        for k in 0..3 {
            let k = k as f32;
            let on = |n: usize| ((f64::from(from + n as i32) / f64::from(SHAFT) + turned) * 48.0) as f32;
            let mut last = (f32::NAN, s3(0.0));
            for (n, shaft) in shafts.iter_mut().enumerate() {
                let at = on(n) * (1.0 + k) + 0.3 * s.time * (k - 1.0) + 7.0 * k;
                let (c, part) = (floor(at), fract(at));
                if last.0 != c {
                    last = (c, s.c[1 + glass_hue(hash1(c + 11.0 * k))] * (0.3 + 0.7 * hash1(c * 1.7 + k)));
                }
                *shaft += last.1 * (smoothstep(0.0, 0.3, part) * smoothstep(1.0, 0.7, part));
            }
        }
        Shafts { from, all: shafts.into_iter().map(|shaft| four(shaft * LIT)).collect() }
    }

    fn at(&self, way: f32) -> V3 {
        let n = (way / TAU * SHAFT as f32) as i32 - self.from;
        let [x, y, z, _] = self.all[(n.max(0) as usize).min(self.all.len() - 1)].map(|v| f32::from(v) / (whole::FULL * LIT));
        v3(x, y, z)
    }
}

/// Where dust catches the light before the wall, from the top down.
fn motes(s: &Stage) -> Vec<V2> {
    let (top, end) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let on = v2(0.16 * s.time, 0.34 * s.time);
    let (from, to) = ((top / CELL + on).floor(), (end / CELL + on).floor());
    let mut all = Vec::new();
    for y in 0..=(to.y - from.y) as usize {
        for x in 0..=(to.x - from.x) as usize {
            let cell = from + v2(x as f32, y as f32);
            if hash2(cell + 5.0) >= 0.72 {
                let at = (cell - on + 0.2 + 0.6 * hash22(cell)) * CELL;
                if at.x < MIDDLE.x && at.distance(MIDDLE) > EDGE - MOTE * CELL {
                    all.push(at);
                }
            }
        }
    }
    all.sort_by(|a, b| a.y.total_cmp(&b.y));
    all
}

/// A place in one of the openings.
struct Opening {
    /// How far outside the glass it is.
    out: f32,
    kind: f32,
    /// Which of two of a kind it is in, and where in it.
    odd: bool,
    at: V2,
}

/// The opening of a round that comes at `on`, of which one is all there are
/// before they are the same again.
fn opening(round: usize, on: f32, r: f32) -> Opening {
    match round {
        // A ring of roundels, each of four lobes.
        0 => {
            let g = on * 2.0;
            let at = v2((fract(g) - 0.5) / 48.0 * TAU * r, r - ARC - 52.0);
            let a = at.abs();
            Opening { out: min((a - v2(15.5, 0.0)).length(), (a - v2(0.0, 15.5)).length()) - 17.5, kind: 1.0, odd: modf(floor(g), 2.0) > 0.5, at }
        }
        // Tall lights in pairs, pointed, a small round one over each pair.
        1 => {
            let x = (on - 0.5) / 24.0 * TAU * r;
            let o = v2(x, r - ARC + 27.0);
            let eye = o.length() - 15.5;
            let wide = 0.25 / 24.0 * TAU * r - 5.0;
            let y = r - (ARC - 88.0);
            let m = x.abs() - wide - 4.0;
            let d = if y < 0.0 { max(m.abs() - wide, -y - 112.0) } else { v2(m.abs() + 0.7 * wide, y).length() - 1.7 * wide };
            if eye < d {
                Opening { out: eye, kind: 2.0, odd: false, at: o }
            } else {
                Opening { out: d, kind: if x < 0.0 { 3.0 } else { 4.0 }, odd: false, at: v2(m, y) }
            }
        }
        // Twelve great petals about the middle.
        _ => {
            let x = (on - 0.5) / 12.0 * TAU * r;
            let wide = 0.5 / 12.0 * TAU * r - 7.0;
            let y = r - (ARC - 330.0);
            let d = if y < 0.0 { x.abs() - wide } else { v2(x.abs() + 0.35 * wide, y).length() - 1.35 * wide };
            Opening { out: d, kind: 5.0, odd: false, at: v2(x, y) }
        }
    }
}

/// The glass at a place: its color, how light it is, how far from the lead it
/// is, and the number its quarry goes by.
struct Pane {
    hue: usize,
    tone: f32,
    lead: f32,
    h: f32,
}

/// Small quarries set cornerwise, and a medallion at intervals.
fn pane(o: &Opening) -> Pane {
    let (q, kind) = (o.at, o.kind);
    let eighths = |v: V2| atan2(v.x, v.y) / TAU * 8.0;
    let spoke = |v: V2, ring: f32| (fract(eighths(v) + 0.5) - 0.5).abs() / 8.0 * TAU * ring;
    let u = v2(q.x + q.y, q.x - q.y) / 13.5;
    let (cell, f) = (u.floor(), u.fract());
    let mut lead = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y)) * 9.5;
    let h = hash2(cell + 3.0 * kind);
    let mut hue = if modf(cell.x + cell.y, 2.0) < 0.5 { 0 } else { glass_hue(h) };
    let mut tone = 0.55 + 0.6 * hash2(cell + 17.0);
    if kind > 2.5 {
        let (my, large) = if kind > 4.5 { (46.0, 17.0) } else { (33.0, 11.5) };
        let row = floor(q.y / my);
        let m = v2(q.x, (fract(q.y / my) - 0.5) * my);
        let ring = m.length();
        if ring < large {
            lead = min(large - ring, (ring - 0.42 * large).abs());
            hue = 2;
            if ring >= 0.42 * large {
                hue = if modf(row, 2.0) < 0.5 { 1 } else { 4 };
            }
            if ring > 0.42 * large {
                lead = min(lead, spoke(m, ring));
            }
            tone = 0.7 + 0.5 * hash2(v2(row, floor(eighths(m) + 0.5) + kind));
        } else {
            lead = min(lead, ring - large);
        }
    } else {
        let ring = q.length();
        let mid = if kind < 1.5 { 9.0 } else { 6.5 };
        if ring < mid {
            (hue, tone, lead) = (2, 0.95, mid - ring);
        } else {
            lead = min(lead, ring - mid);
        }
        if ring > mid && kind < 1.5 {
            hue = if modf(floor(eighths(q)) + f32::from(u8::from(o.odd)), 2.0) < 0.5 { 1 } else { 0 };
            lead = min(ring - mid, spoke(q, ring));
            tone = 0.65 + 0.4 * h;
        }
    }
    Pane { hue, tone, lead, h }
}

/// One of the rounds.
fn draw(s: &Stage, n: usize) -> Round {
    let pixel = s.to_sonora(0.0, 1.0).y - s.to_sonora(0.0, 0.0).y;
    let nearest = MIDDLE.x - s.to_sonora(s.screen.0 as f32, 0.0).x;
    let ring = Ring::new(max(ENDS[n + 1], nearest - pixel), ENDS[n], MANY[n], FINE, pixel, |on, far, all| {
        for (all, r) in all.iter_mut().zip(far) {
            let o = opening(n, on, *r);
            // (There is no glass out here, nor any near.)
            if o.out > 3.0 {
                continue;
            }
            let pane = pane(&o);
            // Old glass: streaked and full of seed, never the same thickness
            // twice. The border round it all is of one tone.
            let seedy = 0.72 + 0.5 * noise(o.at * v2(0.23, 0.09) + 9.0 * pane.h);
            *all = [if o.out > -5.0 { 0.75 } else { pane.tone } * seedy * TONE, pane.lead * LEAD];
        }
    });
    let outs = ring.also(0.0, |on, r| ((opening(n, on, r).out + 5.0) * OUT) as i16);
    let kinds = ring.also(0.5, |on, r| {
        let o = opening(n, on, r);
        // (From the middle of a cell to its corners is less than a unit.)
        if o.out > 6.0 {
            return BORDER | STONE;
        }
        pane(&o).hue as u8 | if o.kind > 2.5 { OTHER } else { 0 } | if o.out > -6.0 { BORDER } else { 0 }
    });
    let hues = [|c: V3| c.x, |c: V3| c.y, |c: V3| c.z].map(|part| {
        let of: [[u8; 2]; 8] = std::array::from_fn(|k| if k < 5 { whole::part(part(s.c[1 + k])).to_le_bytes() } else { [0; 2] });
        [of.map(|two| two[0]), of.map(|two| two[1])]
    });
    Round { ring, outs, kinds, edges: [RIBS[n], RIBS[n + 1]].map(|r| (r * 128.0) as i32), hues }
}

/// How light each pixel of a row is by itself: the stone, gray and deep, and
/// the wall about it, in courses, and the dark.
fn still(s: &Stage, row: &Row, wall: usize, kept: &mut Vec<i16>, many: usize) {
    let mut noise = vec![0.0; many];
    let at = |i: usize| v2(row.x + i as f32 * row.step, row.y);
    let fields = Fields::new(s);
    fields.noise(at(0) * 0.4, v2(row.step, 0.0) * 0.4, &mut noise[..wall]);
    kept.extend(noise[..wall].iter().enumerate().map(|(i, noise)| {
        let d = at(i) - MIDDLE;
        let o = d.length() - EDGE;
        let course = floor(o / 30.0);
        let g = atan2(d.y, -d.x) * (EDGE + 30.0 * course) / 74.0 + 0.5 * modf(course, 2.0);
        let joint = min((0.5 - (fract(g) - 0.5).abs()) * 74.0, (0.5 - (fract(o / 30.0) - 0.5).abs()) * 30.0);
        let tone = 0.7 + 0.5 * hash2(v2(floor(g), course)) + 0.4 * (noise - 0.5);
        whole::part(tone * (1.0 - 0.6 * smoothstep(1.6, 0.4, joint)) * (-o / 420.0).exp() / 1.5)
    }));
    fields.noise(at(wall) * 0.5, v2(row.step, 0.0) * 0.5, &mut noise[wall..]);
    kept.extend(noise[wall..].iter().map(|noise| whole::part((0.8 + 0.4 * noise) / 1.25)));
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let many = Grid::of(s, row).wide;
    let (from, place) = (v2(row.x, row.y) - MIDDLE, [row.y, row.x, row.step]);
    let places = frame.places.row_at(place, places_in(many), [0.0; 2], 1.0, |kept| places(from, row.step, many, kept));
    let window = frame.window.all(|n| draw(s, n));
    let rounds = Rounds::new(&Grid::of(s, row), row, MIDDLE);
    let ends = ENDS.map(|far| rounds.first(far));
    let still = frame.still.row_at(place, many.next_multiple_of(8), [0.0; 2], 1.0, |kept| still(s, row, ends[0], kept, many.next_multiple_of(8)));
    let hush = (s.page[0] < 1.0).then(|| {
        frame.hush.get_or_init(|| (0..many.next_multiple_of(8)).map(|i| whole::part(1.0 - 0.5 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - s.page[0]))).collect::<Vec<_>>())
    });
    let held = Held::of(s);
    frame.pool.with(Room::default, |room| {
        frame.day.row(s, row, row.y, many, &mut room.day);
        let mut rose = Rose {
            still: &still,
            hush: None,
            day: &room.day,
            places: &places,
            rib: &frame.rib,
            stone: four(v3(0.022, 0.021, 0.027) * 5.0),
            ribs: four(v3(0.03, 0.028, 0.034) * 6.25),
            wall: four(v3(0.016, 0.015, 0.021) * 1.5),
        };
        if ends[0] > 0 {
            dust(s, frame, row, many, &mut room.dust);
            let motes = motes_of(frame, row, ends[0], &mut room.motes);
            let wall = Wall { shafts: &frame.shafts.all, from: frame.shafts.from, dust: &room.dust, motes: motes.then_some(&room.motes[..]) };
            rose.wall(s, &held, &wall, ends[0], row.rgba);
        }
        rose.hush = hush.map(|hush| &hush[..]);
        for (n, round) in window.into_iter().enumerate() {
            if ends[n] < ends[n + 1] {
                rose.round(s, &held, round, turn(RATES[n] * f64::from(s.time) + wheel(s)), ends[n]..ends[n + 1], row.rgba);
            }
        }
    });
}

/// How much of the shafts is seen before the wall: the dust in them, at every
/// eighth pixel of a row, and one more.
fn dust(s: &Stage, frame: &Frame, row: &Row, many: usize, dust: &mut Vec<i16>) {
    let step = 8.0 * row.step;
    let turned = (RATES[0] * f64::from(s.time) + wheel(s)) as f32;
    let at = |n: usize| frame.dust.row(n, |dust| {
        let y = n as f32 * DUSTS;
        // (The wall is widest at one end of the rows that share this one.)
        let rounds = Rounds::new(&Grid::of(s, row), row, MIDDLE);
        let wide = [y - DUSTS, y + DUSTS].map(|y| rounds.down(y - row.y).first(EDGE)).into_iter().fold(0, usize::max);
        let places = places_in(wide);
        let air = frame.air.row_at([y, row.x, row.step], places, [0.0; 2], 1.0, |air| air.extend((0..places).map(|n| {
            let d = v2(row.x + n as f32 * step, y) - MIDDLE;
            let far = d.length();
            Air { way: atan2(d.y, -d.x), far, left: (-(far - EDGE) / 190.0).exp() }
        })));
        let mut day = Vec::new();
        frame.day.row(s, row, y, many, &mut day);
        let mut some = [0; 8];
        dust.clear();
        for (n, air) in air.chunks(8).enumerate() {
            // (Even steps are near enough for so few.)
            let place = |air: &Air| v2((air.way + turned) * 38.0, air.far * 0.011 + 0.32 * s.time);
            let first = place(&air[0]);
            let apart = if air.len() > 1 { (place(&air[air.len() - 1]) - first) / (air.len() - 1) as f32 } else { s2(0.0) };
            eights::fbm(first, apart, 3, &mut some);
            dust.extend(air.iter().zip(&some).zip(&day[8 * n..]).map(|((air, dust), day)| {
                whole::part((0.032 / LIT / DAY) * (0.6 + 0.8 / eights::ALL_NOISE * f32::from(*dust)) * air.left * f32::from(*day))
            }));
        }
    });
    whole::mix_rows(&at((row.y / DUSTS) as usize), &at((row.y / DUSTS) as usize + 1), fract(row.y / DUSTS), dust);
}

/// The motes of a row before the wall, if there are any.
fn motes_of(frame: &Frame, row: &Row, many: usize, motes: &mut Vec<Four>) -> bool {
    let high = MOTE * CELL;
    let near = &frame.motes[frame.motes.partition_point(|mote| mote.y < row.y - high)..];
    let mut any = false;
    for mote in near.iter().take_while(|mote| mote.y < row.y + high) {
        let half = max(high * high - (row.y - mote.y) * (row.y - mote.y), 0.0).sqrt();
        let to = |x: f32| (((x - row.x) / row.step).ceil().max(0.0) as usize).min(many);
        for i in to(mote.x - half)..to(mote.x + half) {
            if !any {
                motes.clear();
                motes.resize(many.next_multiple_of(8), [0; 4]);
                any = true;
            }
            let d = v2(row.x + i as f32 * row.step, row.y) - MIDDLE;
            let much = smoothstep(MOTE, 0.02, (d + MIDDLE).distance(*mote) / CELL);
            let shaft = frame.shafts.at(atan2(d.y, -d.x));
            motes[i] = four(shaft * (0.09 * much * (-(d.length() - EDGE) / 210.0).exp()));
        }
    }
    any
}
