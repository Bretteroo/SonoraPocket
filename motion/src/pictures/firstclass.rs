// SPDX-License-Identifier: AGPL-3.0-only

//! First Class: a page of an album of stamps, each a little crooked in its
//! mount and lifting off the paper at times, with what is on it moving, and
//! postmarks over some of them.
//!
//! The page and the ink of the postmarks move only with the wheel, so each row
//! of them is kept from frame to frame. A row crosses one line of stamps,
//! which are laid out once a frame, and of the page only what no stamp hides
//! is shown. On a stamp a row is a straight line, and what is on the stamp is
//! painted shape by shape, each between the two places where the line can
//! meet it.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::along::{self, Fields};
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// From one mount to the next, and half the size of a mount, of a stamp, and
/// of the picture on it.
const APART: V2 = v2(152.0, 114.0);
const MOUNT: V2 = v2(72.0, 53.0);
const HALF: V2 = v2(65.0, 47.0);
const PICTURE: V2 = v2(57.0, 39.0);
/// The paper stamps are printed on.
const PAPER: V3 = v3(1.0, 0.985, 0.95);
/// From one of the holes it was torn along to the next.
const HOLES: f32 = 6.5;
/// How far the page may move with the wheel before a row of it is worked out
/// again.
const SLACK: f32 = 0.1;

static PAGE: Keeper<Still> = Keeper::new();

struct Frame {
    /// How far the wheel has moved the page.
    slid: V2,
    /// The stamps, line by line, how many there are to one, and which line is
    /// the first.
    stamps: Vec<Stamp>,
    across: usize,
    first: f32,
    page: Arc<Kept<Still>>,
    hush: Same,
}

struct Stamp {
    /// The middle of its mount on the screen, and its own.
    mount: V2,
    at: V2,
    /// The cosine and the sine of how far it is turned.
    way: V2,
    /// How far it lifts off the page.
    lift: f32,
    kind: u32,
    worth: u32,
    /// Its inks, and its own time.
    inks: [V3; 2],
    t: f32,
}

/// What moves only with the wheel, in a row: the page, and how much ink there
/// is at which pixels, of the postmarks of each kind.
struct Still {
    page: Vec<V3>,
    marks: [Vec<(u32, f32)>; 2],
}

pub fn prepare(s: &Stage) -> Prep {
    let slid = s.pan * 0.4 + v2(3.0, 20.0);
    let (low, high) = (s.to_sonora(0.0, 0.0) + slid, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + slid);
    let first = v2(floor(low.x / APART.x + 0.1), floor(low.y / APART.y));
    let across = (floor(high.x / APART.x + 0.48) - first.x) as usize + 1;
    let down = (floor(high.y / APART.y) - first.y) as usize + 1;
    let (t, c, seed) = (s.time, &s.c, floor(s.seed));
    let stamps = (0..across * down)
        .map(|n| {
            let n = first + v2((n % across) as f32, (n / across) as f32);
            let mount = (n + v2(0.4 - 0.38 * modf(n.y, 2.0), 0.5)) * APART - slid;
            let h = hash22(n + seed);
            let (sin, cos) = (0.09 * (h.x - 0.5) + 0.012 * (t * 0.7 + 6.0 * h.y).fsin()).fsin_cos();
            Stamp {
                mount,
                at: mount + (h - 0.5) * 5.0,
                way: v2(cos, sin),
                lift: 0.5 + 0.5 * (t * 0.5 + 1.7 * n.x + 2.3 * n.y).fsin(),
                kind: modf(n.x * 3.0 + n.y * 4.0 + seed, 9.0) as u32,
                worth: (h.x * 4.0) as u32,
                inks: match (h.y * 5.0) as u32 {
                    0 => [c[2], c[1]],
                    1 => [c[3], c[4]],
                    2 => [c[5], c[4]],
                    3 => [c[1], c[2]],
                    _ => [c[2].mix(v3(0.4, 0.4, 0.45), 0.6), c[1]],
                },
                t: t + 40.0 * h.x,
            }
        })
        .collect();
    prepared(Frame { slid, stamps, across, first: first.y, page: PAGE.take(s), hush: Same::default() })
}

// --- a row -------------------------------------------------------------------

/// Places along a row, one to a pixel, as something sees them that lies there
/// turned: the first, how far on the next is, and one over that.
#[derive(Clone, Copy)]
struct Line {
    at: V2,
    on: V2,
    over: V2,
}

impl Line {
    fn new(at: V2, on: V2) -> Line {
        let on = v2(on.x, if on.y.abs() < 1e-6 { 1e-6 } else { on.y });
        Line { at, on, over: 1.0 / on }
    }

    /// The same places as seen from elsewhere, turned so far.
    fn from(&self, middle: V2, turned: f32) -> Line {
        Line::new(turn(self.at - middle, turned), turn(self.on, turned))
    }

    #[inline(always)]
    fn place(&self, i: usize) -> V2 {
        self.at + self.on * i as f32
    }

    /// The pixels from one place across to another.
    #[inline(always)]
    fn within(&self, from: f32, to: f32, many: usize) -> Range<usize> {
        let past = |x: f32| (max((x - self.at.x) * self.over.x + 1.0, 0.0) as usize).min(many);
        let (from, to) = (past(from), past(to));
        from..to.max(from)
    }

    /// The pixels no farther than this from the middle, across and down.
    fn inside(&self, half: V2, many: usize) -> Range<usize> {
        let across = self.within(-half.x, half.x, many);
        let (one, other) = ((-half.y - self.at.y) * self.over.y, (half.y - self.at.y) * self.over.y);
        let past = |v: f32| (max(v + 1.0, 0.0) as usize).min(many);
        let from = across.start.max(past(min(one, other)));
        from..across.end.min(past(max(one, other))).max(from)
    }
}

/// Lays a color over a point, by how far that is outside of a shape.
#[inline(always)]
fn st(col: &mut V3, color: V3, far: f32) {
    if far < 0.6 {
        *col = if far > -0.6 { col.mix(color, smoothstep(0.6, -0.6, far)) } else { color };
    }
}

/// What goes by one number alone: a sine, and by how far down a stamp a place
/// is, the fine lines an engraver shades with, and how dark the ground is that
/// they are most often on.
struct Tables {
    sine: [f32; 1024],
    fine: [f32; 4096],
    shade: [f32; 4096],
}

/// How many places down a stamp the last two are for, and from where on.
const FINE: f32 = 32.0;
const TOP: f32 = -48.0;

impl Tables {
    fn get() -> &'static Tables {
        static KEPT: OnceLock<Box<Tables>> = OnceLock::new();
        KEPT.get_or_init(|| {
            let y = |n: usize| (n as f32 + 0.5) / FINE + TOP;
            let fine = |y: f32| smoothstep(0.75, 0.35, (fract(y / 2.6) - 0.5).abs() * 2.6);
            Box::new(Tables {
                sine: std::array::from_fn(|n| ((n as f32 + 0.5) * TAU / 1024.0).sin()),
                fine: std::array::from_fn(|n| fine(y(n))),
                shade: std::array::from_fn(|n| 0.16 + 0.32 * fine(y(n)) * smoothstep(34.0, -40.0, y(n))),
            })
        })
    }

    #[inline(always)]
    fn sin(&self, v: f32) -> f32 {
        self.sine[floor(v * (1024.0 / TAU)) as i32 as usize & 1023]
    }

    #[inline(always)]
    fn fine(&self, y: f32) -> f32 {
        self.fine[((y - TOP) * FINE) as usize & 4095]
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let tables = Tables::get();
    let line = floor((strip.y + frame.slid.y) / APART.y) - frame.first;
    let line = (line as usize * frame.across).min(frame.stamps.len() - frame.across);
    let stamps = &frame.stamps[line..line + frame.across];
    let struck = s.mv[3];
    let place = [strip.y, strip.x + 1000.0 * struck, strip.step];
    let kept = frame.page.row_at(place, 1, [frame.slid.x, frame.slid.y], SLACK, |all| {
        all.push(Still { page: page(s, frame, &strip, stamps), marks: marks(&strip, frame.slid, struck) });
    });
    let still = &kept[0];
    for stamp in stamps {
        stamp.paint(s, &still.page, tables, &mut strip);
    }
    // One postmark for each new song is struck hard.
    for (ink, marks) in [v3(0.32, 0.34, 0.42), s.c[1] * 0.7].into_iter().zip(&still.marks) {
        for (i, much) in marks {
            let col = &mut strip.col[*i as usize];
            *col = col.mix(ink, (0.62 + 0.3 * struck) * much);
        }
    }
    drop(kept);
    if s.page[0] < 1.0 {
        let from = strip.from(340.0);
        let hush = frame.hush.along(&strip, |x| 0.55 * (1.0 - s.page[0]) * smoothstep(340.0, 470.0, x));
        along::lay(&mut strip.col[from..], s.c[0], &hush[from..]);
    }
    strip.finish(s, row);
}

impl Stamp {
    /// What of a row is its own: the page about it, and the stamp.
    fn paint(&self, s: &Stage, page: &[V3], tables: &Tables, strip: &mut Strip) {
        let many = strip.col.len();
        let mine = strip.within(self.mount.x - 0.5 * APART.x, self.mount.x + 0.5 * APART.x);
        if mine.is_empty() {
            return;
        }
        let away = v2(strip.x, strip.y) - self.at;
        let way = self.way;
        let line = Line::new(v2(way.x * away.x - way.y * away.y, way.y * away.x + way.x * away.y), way * strip.step);
        let cut = |half: V2| {
            let pixels = line.inside(half, many);
            let from = pixels.start.clamp(mine.start, mine.end);
            from..pixels.end.clamp(from, mine.end)
        };
        // All there may be of the stamp, and where there is nothing but it.
        let (torn, whole) = (cut(HALF + 0.5), cut(HALF - 2.6));
        let whole = if whole.is_empty() { torn.end..torn.end } else { whole };
        for seen in [mine.start..whole.start, whole.end..mine.end] {
            strip.col[seen.clone()].copy_from_slice(&page[seen.clone()]);
            self.shadow(&mut strip.col[seen.clone()], &Line { at: line.place(seen.start), ..line });
        }
        if torn.is_empty() {
            return;
        }

        // The paper has a grain, and a bend where it lifts.
        let first = line.place(torn.start);
        let mut grain = vec![0.0; torn.len()];
        along::soft(1, first * 0.7, line.on * 0.7, &mut grain);
        let bend = |i: usize| 0.985 + 0.03 * self.lift * tables.sin((first.x + line.on.x * (i - torn.start) as f32) * 0.05 + 1.0);

        // It was torn along the holes.
        for i in (torn.start..whole.start).chain(whole.end..torn.end) {
            let d = line.place(i);
            let k = d.abs() - HALF;
            let hole = (fract(if k.x > k.y { d.y } else { d.x } * (1.0 / HOLES) + 0.5) - 0.5) * HOLES;
            let edge = max(k.x, k.y);
            let edge = max(edge, 2.1 - v2(edge, hole).length());
            if edge < 0.5 {
                let look = (PAPER * (bend(i) - 0.02 * grain[i - torn.start])).map(|v| min(v, 1.0));
                strip.col[i] = strip.col[i].mix(look, smoothstep(0.5, -0.5, edge));
            }
        }
        if whole.is_empty() {
            return;
        }
        let picture = {
            let pixels = line.inside(PICTURE + 0.5, many);
            let from = pixels.start.clamp(whole.start, whole.end);
            from..pixels.end.clamp(from, whole.end)
        };
        strip.col[whole.start..picture.start].fill(PAPER);
        strip.col[picture.end..whole.end].fill(PAPER);
        if !picture.is_empty() {
            let line = Line { at: line.place(picture.start), ..line };
            Pen { col: &mut strip.col[picture], line, a: self.inks[0], b: self.inks[1], tables }.paint(self.kind, self.t, s);
        }
        self.frame(&mut strip.col[whole.clone()], &Line { at: line.place(whole.start), ..line });
        const EVEN: usize = 8;
        let bright = 0.985 + 0.03 * self.lift > 1.0;
        let grain = &grain[whole.start - torn.start..][..whole.len()];
        let mut now = bend(whole.start);
        for (n, (col, grain)) in strip.col[whole.clone()].chunks_mut(EVEN).zip(grain.chunks(EVEN)).enumerate() {
            let next = bend(whole.start + (n + 1) * EVEN);
            let on = (next - now) * (1.0 / EVEN as f32);
            for (col, grain) in col.iter_mut().zip(grain) {
                *col *= now - 0.02 * *grain;
                if bright {
                    *col = col.map(|v| min(v, 1.0));
                }
                now += on;
            }
            now = next;
        }
    }

    /// Its shadow on the page.
    fn shadow(&self, page: &mut [V3], line: &Line) {
        let reach = 3.0 + 4.0 * self.lift;
        let line = Line { at: line.at - v2(2.0, 3.0) * (0.6 + 1.2 * self.lift), ..*line };
        let (deep, over) = (0.26 - 0.1 * self.lift, 1.0 / (reach + 2.0));
        let pixels = line.inside(HALF + reach, page.len());
        let mut place = line.place(pixels.start);
        for col in &mut page[pixels] {
            let k = place.abs() - HALF;
            let v = clamp((reach - max(k.x, k.y)) * over, 0.0, 1.0);
            *col *= 1.0 - deep * (v * v * (3.0 - 2.0 * v));
            place += line.on;
        }
    }

    /// The line about the picture, and what it cost, in Roman figures, on a
    /// plate in the corner.
    fn frame(&self, col: &mut [V3], line: &Line) {
        let many = col.len();
        let [a, b] = self.inks;
        let (outer, inner) = (line.inside(PICTURE + 1.5, many), line.inside(PICTURE - 0.5, many));
        let inner = if inner.is_empty() { outer.end..outer.end } else { inner };
        for i in (outer.start..inner.start).chain(inner.end..outer.end) {
            let k = line.place(i).abs() - PICTURE;
            let k = max(k.x, k.y);
            if k > -0.5 {
                let look = if k < 0.5 { PAPER.mix(col[i], smoothstep(0.5, -0.5, k)) } else { PAPER };
                col[i] = look.mix(a, 0.9 * smoothstep(0.9, 0.4, (k - 0.6).abs()));
            }
        }
        let plate = Line { at: line.at - v2(-43.0, 29.0), ..*line };
        let pixels = plate.inside(v2(12.6, 8.6), many);
        let mut e = plate.place(pixels.start);
        for col in &mut col[pixels] {
            let far = max(e.x.abs() - 12.0, e.y.abs() - 8.0);
            st(col, PAPER, far);
            st(col, a, (far + 1.4).abs() - 0.5);
            let high = e.y.abs() - 4.6;
            if high < 0.6 && far < -2.0 {
                let figure = match self.worth {
                    0 => (e.x.abs() - 0.55 * e.y.abs()).abs() - 1.0,
                    1 => (e.x.abs() - 0.36 * (4.5 - e.y)).abs() - 1.0,
                    2 => (e.x.abs() - 2.6).abs() - 0.9,
                    _ => min(((e.x + 3.6).abs() - 0.55 * e.y.abs()).abs(), (e.x - 5.0).abs()) - 1.0,
                };
                st(col, b, max(figure, high));
            }
            e += plate.on;
        }
    }
}

// --- what is kept ------------------------------------------------------------

/// The page: laid paper, ruled in faint squares for whoever writes it up, with
/// a thin double rule for each mount.
fn page(s: &Stage, frame: &Frame, strip: &Strip, stamps: &[Stamp]) -> Vec<V3> {
    let many = strip.col.len();
    let q = v2(strip.x, strip.y) + frame.slid;
    let mut grain = vec![0.0; many];
    along::soft(1, q * v2(0.6, 0.05), v2(0.6 * strip.step, 0.0), &mut grain);
    let laid = 0.985 - 0.012 * step(0.5, fract(q.y * (1.0 / 3.0)));
    let ruled = |v: f32| 0.35 * smoothstep(4.4, 5.0, (fract(v * 0.1) - 0.5).abs() * 10.0);
    let (rule, along) = (s.c[2].mix(s.c[0], 0.6), ruled(q.y));
    let (plain, more) = (s.c[0] * laid * (1.0 - along) + rule * along, s.c[0] * (0.02 * (1.0 - along)));
    let mut page: Vec<V3> = grain.iter().map(|grain| plain + more * *grain).collect();
    let mut at = floor(q.x * 0.1) * 10.0 - frame.slid.x;
    while at < strip.at(many) + 0.6 {
        for i in strip.within(at - 0.6, at + 0.6) {
            let much = ruled(strip.at(i) + frame.slid.x);
            if much > along {
                page[i] = (s.c[0] * (laid + 0.02 * grain[i])).mix(rule, much);
            }
        }
        at += 10.0;
    }

    let mount = s.c[2].mix(s3(0.5), 0.5);
    for stamp in stamps {
        let down = (strip.y - stamp.mount.y).abs() - MOUNT.y;
        let (from, to) = (stamp.mount.x - MOUNT.x, stamp.mount.x + MOUNT.x);
        let drawn = match down {
            0.9.. => continue,
            -0.9..0.9 => [strip.within(from - 0.9, to + 0.9), 0..0],
            _ => [strip.within(from - 0.9, from + 0.9), strip.within(to - 0.9, to + 0.9)],
        };
        for i in drawn.into_iter().flatten() {
            let far = max((strip.at(i) - stamp.mount.x).abs() - MOUNT.x, down).abs();
            page[i] = page[i].mix(mount, 0.5 * smoothstep(0.9, 0.3, far));
        }
    }
    page
}

/// Where there is ink of postmarks: over some of the stamps, always; and one
/// that is another with each song.
fn marks(strip: &Strip, slid: V2, struck: f32) -> [Vec<(u32, f32)>; 2] {
    let mut all = [Vec::new(), Vec::new()];
    let many = strip.col.len();
    let q = v2(strip.x, strip.y) + slid;
    for (f, marks) in all.iter_mut().enumerate() {
        let (apart, from) = if f == 0 { (v2(456.0, 342.0), v2(70.0, 40.0)) } else { (v2(312.0, 228.0), v2(-130.0, -60.0)) };
        let hit = if f == 0 { 1.0 + 0.5 * struck * struck } else { 1.0 };
        let f = f as f32;
        let line = Line::new(q + from, v2(strip.step, 0.0));
        let end = line.at.x + strip.step * many as f32;
        let mut n = (line.at / apart).floor();
        while n.x * apart.x < end {
            let o = hash22(n + 13.0 + 5.0 * f);
            if f == 0.0 || o.x <= 0.55 {
                let own = line.within(n.x * apart.x, (n.x + 1.0) * apart.x, many);
                let line = line.from((n + 0.35 + o * 0.3) * apart, 0.5 * (o.x - 0.5));
                let line = Line::new(line.at / hit, line.on / hit);
                // The rings about its middle, and waves off to the right.
                let near = Line { at: line.at - v2(45.0, 0.0), ..line }.inside(v2(74.0, 29.0), many);
                for i in near.start.max(own.start)..near.end.min(own.end) {
                    let ring = mark(line.place(i), f);
                    if ring < 0.7 {
                        let worn = noise(v2(q.x + i as f32 * strip.step, q.y) * 0.35 + 9.0 * f);
                        marks.push((i as u32, smoothstep(0.7, -0.4, ring) * (0.5 + 0.5 * smoothstep(0.3, 0.6, worn))));
                    }
                }
            }
            n.x += 1.0;
        }
    }
    all
}

/// How far a place is from the ink of a postmark.
fn mark(e: V2, f: f32) -> f32 {
    let mut ring = 9.0;
    if e.x > 29.3 && e.y.abs() < 22.7 {
        let wave = (fract((e.y - 3.2 * (e.x * 0.13).fsin()) * (1.0 / 9.0)) - 0.5).abs() * 9.0 - 1.0;
        ring = max(wave, max(e.y.abs() - 22.0, max(30.0 - e.x, e.x - 118.0)));
    }
    let l = e.length();
    if l < 28.8 {
        ring = min(ring, min((l - 27.0).abs() - 1.1, (l - 17.5).abs() - 0.7));
        let text = (l - 22.3).abs() - 2.6;
        if text < 0.7 && e.y.abs() < 0.86 * 22.0 {
            let an = atan2(e.x, -e.y) * (30.0 / TAU);
            let text = max(text, (fract(an) - 0.5).abs() - 0.32);
            ring = min(ring, max(text, 0.36 - hash1(floor(an) + 30.0 * floor((l - 19.7) * (1.0 / 1.8)) + 7.0 * f)));
        }
        if e.x.abs() < 11.7 && e.y.abs() < 7.1 {
            for j in [0.0, 1.0] {
                let gone = 0.3 - hash1(floor(e.x * (1.0 / 2.4)) + 9.0 * j + 3.0);
                ring = min(ring, max((e.y - 5.0 + 10.0 * j).abs() - 1.4, max(e.x.abs() - 11.0, gone)));
            }
        }
    }
    ring
}

// --- what is on them ---------------------------------------------------------

/// A row of the picture on a stamp, while it is painted: 118 by 82 with
/// nothing in its middle, in inks `a` and `b`.
struct Pen<'a> {
    col: &'a mut [V3],
    line: Line,
    a: V3,
    b: V3,
    tables: &'a Tables,
}

/// All the way across, and down.
const ALL: [f32; 2] = [-100.0, 100.0];

impl Pen<'_> {
    fn paint(mut self, kind: u32, t: f32, s: &Stage) {
        match kind {
            0 => self.mountains(t),
            1 => self.ship(t),
            2 => self.bird(t),
            3 => self.flower(t),
            4 => self.world(t, s),
            5 => self.airplane(t),
            6 => self.lyre(t),
            7 => self.fish(t),
            _ => self.lighthouse(t),
        }
    }

    /// Paints each pixel from one place across to another, if the row comes
    /// between two places down.
    #[inline(always)]
    fn over(&mut self, line: &Line, x: [f32; 2], y: [f32; 2], mut paint: impl FnMut(V2, &mut V3)) {
        let many = self.col.len();
        let last = line.at.y + line.on.y * many as f32;
        if max(line.at.y, last) < y[0] || min(line.at.y, last) > y[1] {
            return;
        }
        let pixels = line.within(x[0], x[1], many);
        let mut place = line.place(pixels.start);
        for col in &mut self.col[pixels] {
            paint(place, col);
            place += line.on;
        }
    }

    /// From how far down to how far down the row goes.
    fn down(&self) -> [f32; 2] {
        let (from, to) = (self.line.at.y, self.line.at.y + self.line.on.y * self.col.len() as f32);
        [min(from, to), max(from, to)]
    }

    /// The ground, which the fine lines of the engraver shade.
    fn ground(&mut self) {
        let (line, tables, ink) = (self.line, self.tables, self.a - PAPER);
        let whole = |v: f32| (v * FINE * 65_536.0) as i32;
        let (mut y, on) = (whole(line.at.y - TOP), whole(line.on.y));
        for col in &mut *self.col {
            *col = PAPER + ink * tables.shade[(y >> 16) as usize & 4095];
            y += on;
        }
    }

    /// Mountains, and a sun with its rays going round.
    fn mountains(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        let (many, [from, to]) = (self.col.len(), self.down());
        // How far to each side of its top a mountain is wide, at the least and
        // at the most.
        let wide = |f: f32, down: f32| max(down - 8.0 * f + 26.0, 0.0) * (1.0 / 0.95);
        let top = |f: f32| 42.0 * f - 30.0;
        if from < 28.2 {
            let hidden = [0.0, 1.0].map(|f| {
                let wide = wide(f, from - 2.3);
                line.within(top(f) - wide, top(f) + wide, many)
            });
            let sun = line.at - v2(24.0, -14.0);
            let (mut way, mut far) = (vec![0.0; many], vec![0.0; many]);
            along::round(sun, line.on, &mut way);
            along::far(sun, line.on, &mut far);
            let on = fract(0.04 * t) + 18.0;
            for (i, ((col, way), far)) in self.col.iter_mut().zip(way).zip(far).enumerate() {
                if hidden[0].contains(&i) || hidden[1].contains(&i) {
                    continue;
                }
                let ray = (fract(way * (18.0 / TAU) + on) - 0.5).abs();
                *col = PAPER;
                if ray > 0.2 {
                    *col = PAPER.mix(b, 0.6 * smoothstep(0.2, 0.26, ray) * smoothstep(80.0, 14.0, far));
                }
                if far < 14.4 {
                    st(col, b, far - 11.0);
                    st(col, PAPER, (far - 13.0).abs() - 0.8);
                }
            }
        }
        for f in [0.0, 1.0] {
            let wide = wide(f, to + 3.8);
            self.over(&line, [top(f) - wide, top(f) + wide], ALL, |p, col| {
                let x = p.x + 30.0 - 42.0 * f;
                let y = p.y - 8.0 * f + 26.0 - x.abs() * 0.95 - 1.6 * tables.sin(x * 0.5);
                st(col, PAPER, -y - 1.6);
                if y > -0.6 {
                    let lit = x - 0.24 * y + 2.4 * tables.sin(y * 0.45) >= 0.0;
                    st(col, if lit { a.mix(PAPER, 0.5 * tables.fine(p.y)) } else { a }, -y);
                    let snow = p.y - 8.0 * f + 14.0;
                    if snow < 4.6 {
                        st(col, PAPER, max(1.2 - y, snow - 4.0 * tables.sin(x * 0.42 + f).abs()));
                    }
                }
            });
        }
        self.over(&line, ALL, [23.9, 100.0], |p, col| {
            st(col, a.mix(PAPER, 0.35 * tables.fine(p.y)), 26.0 - p.y + 1.5 * tables.sin(p.x * 0.2));
        });
    }

    /// A ship under sail.
    fn ship(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        self.ground();
        let swell = 1.6 * (t * 1.1).fsin();
        let own = line.from(v2(-2.0, 12.0 + swell), 0.05 * (t * 1.1 + 1.0).fsin());
        for f in [-1.0f32, 0.0, 1.0] {
            let (at, top) = (16.0 * f, -36.0 + 5.0 * f.abs());
            self.over(&own, [at - 1.3, at + 1.3], [top - 1.3, 7.3], |q, col| {
                let past = max(max(top - q.y, q.y - 6.0), 0.0);
                st(col, a, v2(q.x - at, past).length() - 0.7);
            });
            let belly = 2.4 + 1.2 * (t * 1.4 + f).fsin();
            let at = v2(at - 1.0, -13.0);
            self.over(&own, [at.x - belly - 9.0, at.x + 9.4], [at.y - 14.0, at.y + 14.0], |q, col| {
                let e = q - at;
                let high = e.y.abs() - 13.0;
                if high < 0.9 {
                    let sail = max(high, (e.x + belly * (1.0 - e.y * e.y * (1.0 / 169.0))).abs() - 6.6 - 0.09 * e.y);
                    st(col, PAPER, sail);
                    st(col, a, min((sail + 0.2).abs() - 0.5, max((e.y - 0.5).abs() - 0.5, sail)));
                }
            });
        }
        self.over(&own, [-33.0, 33.0], [-1.2, 15.6], |q, col| {
            let hull = max((q.x - 0.12 * q.y).abs() - 27.0 + 0.55 * (q.y - 4.0), max(4.0 - q.y - 0.006 * q.x * q.x, q.y - 15.0));
            st(col, b, hull);
            st(col, PAPER, max((q.y - 8.0).abs() - 0.7, hull));
        });
        self.over(&own, [-0.6, 10.6], [-37.1, -28.9], |q, col| {
            let flag = (q.y + 33.0 - 1.2 * tables.sin(q.x * 0.6 + fract(t * (4.0 / TAU)) * TAU)).abs() - 2.2;
            st(col, b, max(flag, (q.x - 5.0).abs() - 5.0));
        });
        for f in [0.0, 1.0, 2.0] {
            let (sea, on) = (a.mix(PAPER, 0.18 * f), (0.5 - f) * 1.1 * t + 2.0 * f);
            self.over(&line, ALL, [22.4 + 6.5 * f, 100.0], |p, col| {
                let y = p.y - 23.0 - 6.5 * f - 1.8 * tables.sin(p.x * 0.13 + on).abs();
                st(col, sea, -y);
                st(col, PAPER, (y - 1.6).abs() - 0.5);
            });
        }
    }

    /// A bird, on its way.
    fn bird(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        self.ground();
        let flap = (t * 4.2 + 0.8 * (t * 0.5).fsin()).fsin();
        for f in [0.0, 1.0, 2.0] {
            let (at, on) = (26.0 - 9.0 * f, f + t * 0.6);
            self.over(&line, ALL, [at - 3.6, at + 3.6], |p, col| st(col, PAPER, (p.y - at - 2.0 * tables.sin(p.x * 0.09 + on)).abs() - 1.0));
        }
        let own = Line { at: line.at - v2(0.0, 3.0 + 2.5 * flap), ..line };
        self.over(&own, [-22.9, 37.6], [-8.9, 7.4], |q, col| {
            let body = v2((q.x - 2.0) * (1.0 / 3.1), q.y).length() - 6.0;
            let body = if q.x < 0.0 { min(body, (q - v2(-17.0, -3.0)).length() - 5.2) } else { min(body, max((q.y + 1.0).abs() - 0.24 * (q.x - 14.0), q.x - 37.0)) };
            st(col, a, body);
        });
        for f in [0.0, 1.0] {
            let up = flap * 0.6 + 0.55;
            let high = (if up < 0.0 { -1.0 } else { 1.0 }) / (0.25 + 0.75 * up.abs()) / if f == 0.0 { 1.0 } else { 0.7 };
            let ink = if f == 0.0 { b } else { a };
            let wing = Line { at: (own.at - v2(3.0 + 7.0 * f, -3.0)) * v2(1.0, high), on: own.on * v2(1.0, high), over: own.over };
            let last = wing.at.y + wing.on.y * self.col.len() as f32;
            let lean = [min(wing.at.y, last), max(wing.at.y, last)].map(|y| 2.0 + 0.22 * clamp(y, -35.0, 1.0));
            self.over(&wing, [lean[0] - 9.7, lean[1] + 9.7], [-34.6, 0.6], |e, col| {
                let wing = max(max(e.y, -e.y - 34.0), (e.x - 0.22 * e.y - 2.0).abs() - 9.0 * clamp(1.0 + e.y * (1.0 / 35.0), 0.0, 1.0).sqrt());
                if wing < 0.6 {
                    let quill = (fract((e.x - 0.5 * e.y) * (1.0 / 4.2)) - 0.5).abs() * 4.2;
                    st(col, ink.mix(PAPER, 0.6 * smoothstep(0.7, 0.2, quill)), wing);
                }
            });
        }
        self.over(&own, [-20.4, -16.6], [-5.9, -2.1], |q, col| st(col, PAPER, (q - v2(-18.5, -4.0)).length() - 1.3));
        self.over(&own, [-29.1, -20.4], [-4.8, 0.8], |q, col| {
            st(col, b, max((q.y + 2.0).abs() - 0.26 * (q.x + 28.5), max(-28.5 - q.x, q.x + 21.0)));
        });
    }

    /// A flower, all petals.
    fn flower(&mut self, t: f32) {
        let (line, a, b) = (self.line, self.a, self.b);
        let many = self.col.len();
        let (mut way, mut far) = (vec![0.0; many], vec![0.0; many]);
        along::round(line.at, line.on, &mut way);
        along::far(line.at, line.on, &mut far);
        let swell = 1.0 + 0.03 * (t * 0.9).fsin();
        let ground = [PAPER.mix(a, 0.2), PAPER.mix(a, 0.5)];
        // Two rounds of them: their ink, how far round they are, how wide,
        // how far out their middles are, and how long.
        let petals = [(b, 0.05 * t * (8.0 / TAU), 9.0, 21.0, 1.0 / 16.0), (b.mix(PAPER, 0.5), 0.5 - 0.05 * t * (8.0 / TAU), 7.0, 16.0, 1.0 / 13.0)].map(|(ink, on, wide, out, over)| (ink, fract(on) + 8.0, wide, out, over));
        let (sin, cos) = 0.4f32.fsin_cos();
        for (i, ((col, way), far)) in self.col.iter_mut().zip(way).zip(far).enumerate() {
            let l = far * swell;
            *col = ground[(l * (2.0 / 5.2)) as usize & 1];
            for (ink, on, wide, out, over) in petals {
                let m = (fract(way * (8.0 / TAU) + on) - 0.5).abs() * (TAU / 8.0) * l;
                if m < wide + 0.6 {
                    let along = (l - out) * over;
                    let petal = m - wide * max(1.0 - along * along, 0.0).sqrt();
                    st(col, ink, petal);
                    st(col, PAPER, max(m - 0.5, petal + 1.5));
                }
            }
            if l < 8.6 {
                st(col, a, l - 8.0);
                let p = line.place(i) * (1.0 / 3.6);
                let dot = v2(cos * p.x - sin * p.y, sin * p.x + cos * p.y).fract() - 0.5;
                st(col, PAPER, dot.length() * 3.6 - 0.9 + max(l - 6.5, 0.0));
            }
        }
    }

    /// The world, turning.
    fn world(&mut self, t: f32, s: &Stage) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        let many = self.col.len();
        self.over(&line, ALL, ALL, |p, col| *col = PAPER.mix(b, 0.22 + 0.4 * tables.fine(p.y)));
        let globe = line.inside(v2(31.5, 31.5), many);
        if !globe.is_empty() {
            let (sin, cos) = (0.22 * t).fsin_cos();
            let (mut x, mut y) = (vec![0.0; globe.len()], vec![0.0; globe.len()]);
            let deep: Vec<f32> = globe.clone().map(|i| line.place(i) * (1.0 / 31.0)).map(|p| max(1.0 - p.dot(p), 0.0).sqrt()).collect();
            // Where each place is on the world as it is turned now, which is
            // where there is land or not.
            for (n, z) in deep.iter().enumerate() {
                let p = line.place(globe.start + n) * (1.0 / 31.0);
                (x[n], y[n]) = (z * cos - p.x * sin, 1.4 * (p.x * cos + z * sin) + p.y * 1.9);
            }
            let mut land = vec![0.0; globe.len()];
            Fields::new(s).fbm3_by(&x, &y, v2(1.4, 1.0), v2(3.0, 5.0), &mut land);
            let (sea, on) = (a.mix(PAPER, 0.55), fract(0.22 * t * (12.0 / TAU)) + 12.0);
            for ((i, z), land) in globe.zip(deep).zip(land) {
                let p = line.place(i);
                let l = p.length();
                if l >= 31.1 {
                    continue;
                }
                let mut e = if land >= 0.51 { b } else { sea.mix(a, smoothstep(0.0, 1.0, 1.0 - z)) };
                if land > 0.49 && land < 0.51 {
                    e = e.mix(b, smoothstep(0.49, 0.51, land));
                }
                let round = (fract(atan2(p.x * (1.0 / 31.0), z) * (12.0 / TAU) + on) - 0.5).abs() * (TAU / 12.0 * 31.0) * z;
                let level = (fract(p.y * (3.0 / 31.0)) - 0.5).abs() * 10.0;
                if min(round, level) < 0.9 {
                    e = e.mix(PAPER, 0.55 * smoothstep(0.9, 0.3, round) + 0.55 * smoothstep(0.8, 0.3, level));
                }
                self.col[i] = self.col[i].mix(e, smoothstep(0.6, -0.6, l - 30.5));
            }
        }
        // Its edge, and a ring that goes round it.
        self.over(&line, [-51.0, 51.0], ALL, |p, col| {
            let l = p.dot(p);
            if l > 29.6 * 29.6 && l < 32.4 * 32.4 {
                st(col, a, (l.sqrt() - 31.0).abs() - 0.8);
            }
            let ring = v2(p.x * 0.72 + p.y * 0.3, (p.y - 0.4 * p.x) * 3.0);
            let o = ring.dot(ring);
            if o > 38.4 * 38.4 && o < 41.6 * 41.6 && !(l < 31.0 * 31.0 && ring.y < 0.0) {
                st(col, a, (o.sqrt() - 40.0).abs() - 1.0);
            }
        });
        let (sin, cos) = (t * 0.7).fsin_cos();
        let moon = v2(40.0 * cos, 40.0 / 3.0 * sin);
        let x = moon.x * (1.0 / 0.84) - 0.3 / 0.84 * moon.y;
        let at = v2(x, moon.y + 0.4 * x);
        if sin > -0.1 || at.length() > 33.0 {
            self.over(&line, [at.x - 3.6, at.x + 3.6], [at.y - 3.6, at.y + 3.6], |p, col| st(col, b, (p - at).length() - 3.0));
        }
    }

    /// An airplane over somebody's fields.
    fn airplane(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        self.ground();
        for f in [0.0f32, 1.0] {
            let gone = f64::from(t) * (5.0 + 6.0 * f64::from(f));
            let (hill, furrow) = (((gone * 0.05) % f64::from(TAU)) as f32 + 2.0 * f, ((gone / 4.4) % 1.0) as f32 + 32.0);
            let ink = if f == 0.0 { a.mix(PAPER, 0.35) } else { a };
            self.over(&line, ALL, [8.4 + 11.0 * f, 100.0], |p, col| {
                let y = p.y - 14.0 - 11.0 * f - 5.0 * tables.sin(p.x * 0.05 + hill);
                if y > -0.6 {
                    let furrow = (fract((p.x + 1.4 * y) * (1.0 / 4.4) + furrow) - 0.5).abs() * 4.4;
                    st(col, ink.mix(PAPER, 0.5 * smoothstep(0.7, 0.3, furrow)), -y);
                }
            });
        }
        let own = line.from(v2(0.0, -10.0 + 2.0 * (t * 0.8).fsin()), -0.1 + 0.05 * (t * 0.8 + 1.0).fsin());
        self.over(&own, [-35.8, 35.8], [-13.6, 6.6], |q, col| {
            let tail = max((q.x - 27.0 - 0.5 * q.y).abs() - 4.0, max(q.y, -q.y - 13.0));
            st(col, b, if q.y > -6.6 { min(v2(q.x * (1.0 / 5.4), q.y).length() - 6.0, tail) } else { tail });
            st(col, PAPER, max((q.y - 0.5).abs() - 1.0, q.x.abs() - 24.0));
        });
        self.over(&own, [-12.4, 15.3], [0.9, 18.6], |q, col| {
            st(col, a, max((q.x + 4.0 - 0.7 * (q.y - 2.0)).abs() - 7.0, max(1.5 - q.y, q.y - 18.0)));
        });
        let blade = 9.0 * (t * 9.0).fsin().abs() + 2.0;
        self.over(&own, [-34.5, -31.5], [-11.7, 11.7], |q, col| st(col, a, v2((q.x + 33.0) * (1.0 / 0.12), q.y).length() - blade));
    }

    /// A lyre, for the postal union of the muses; its strings have just been
    /// touched.
    fn lyre(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        let many = self.col.len();
        // Which way each place is, from straight up and to the right.
        let mut way = vec![0.0; many];
        along::round(v2(-line.at.y, line.at.x), v2(-line.on.y, line.on.x), &mut way);
        let ground = [PAPER.mix(a, 0.18), PAPER.mix(a, 0.5)];
        let mut p = line.at;
        for (col, way) in self.col.iter_mut().zip(way) {
            let l = p.dot(p);
            *col = PAPER;
            if l > 31.6 * 31.6 {
                *col = ground[(way * (48.0 / TAU) + 48.0) as usize & 1];
                if l < 34.7 * 34.7 {
                    let l = l.sqrt();
                    st(col, PAPER, l - 34.0);
                    st(col, a, (l - 33.0).abs() - 0.7);
                }
            }
            p += line.on;
        }
        // Its horns, each of three arcs, the right one and the left one.
        for side in [1.0f32, -1.0] {
            let x = |from: f32, to: f32| if side > 0.0 { [from, to] } else { [-to, -from] };
            self.over(&line, x(0.0, 27.1), [-30.3, 26.7], |p, col| {
                let q = v2(p.x * side, p.y);
                let mut horn = 9.0;
                if q.y >= -2.0 {
                    horn = ((q - v2(6.0, 8.0)).length() - 15.0).abs() - 3.0;
                }
                if q.y <= 2.0 && q.x <= 27.0 && q.y > -25.1 {
                    horn = min(horn, ((q - v2(27.0, -11.0)).length() - 11.0).abs() - 2.4);
                }
                if q.y <= -18.0 {
                    horn = min(horn, ((q - v2(11.0, -21.0)).length() - 6.6).abs() - 2.0);
                }
                st(col, b, horn);
            });
        }
        self.over(&line, [-19.6, 19.6], [-18.4, -13.6], |p, col| st(col, b, max((p.y + 16.0).abs() - 1.8, p.x.abs() - 19.0)));
        self.over(&line, [-11.3, 11.3], [16.4, 29.6], |p, col| st(col, b, v2(p.x * (1.0 / 1.7), p.y - 23.0).length() - 6.0));
        for f in [-2.0f32, -1.0, 0.0, 1.0, 2.0] {
            let much = 0.9 * (t * (17.0 + 3.0 * f)).fsin() * (0.4 + 0.6 * (t * 0.9 + f).fsin());
            let at = 4.4 * f;
            self.over(&line, [at - 2.1, at + 2.1], [-16.6, 20.6], |p, col| {
                st(col, a, max((p.x - at - much * tables.sin(p.y * 0.1 + 2.0)).abs() - 0.55, (p.y - 2.0).abs() - 18.0));
            });
        }
    }

    /// A fish that is mostly a drawing of a fish.
    fn fish(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        self.ground();
        for f in [0.0, 1.0, 2.0, 3.0] {
            let (at, on) = (17.0 * f - 27.0, f * 1.7 - t * 1.3);
            self.over(&line, ALL, [at - 3.6, at + 3.6], |p, col| st(col, PAPER, (p.y - at - 2.2 * tables.sin(p.x * 0.12 + on)).abs() - 0.8));
        }
        let [from, to] = self.down();
        if to < -28.0 || from > 28.0 {
            return;
        }
        // It bends as it swims, more so toward the tail.
        let on = fract(t * (2.4 / TAU)) * TAU;
        let bent = |p: V2| v2(p.x, p.y - 3.6 * tables.sin(on - 0.06 * p.x) * smoothstep(-0.8, 1.2, p.x * (1.0 / 40.0)));
        let body = |q: V2| {
            let x = q.x + 7.0;
            let along = x * (1.0 / 29.0);
            max(q.y.abs() - 15.5 * max(1.0 - along * along, 0.0).sqrt() * (1.0 - 0.006 * x), x.abs() - 28.0)
        };
        self.over(&line, [16.4, 52.0], ALL, |p, col| {
            let q = bent(p);
            let y = q.y.abs();
            let tail = max(y - 2.0 - 0.72 * (q.x - 17.0), max(17.0 - q.x, q.x - 36.0 - 0.4 * y));
            if tail < 0.6 {
                st(col, a, tail);
                if tail < -1.4 {
                    st(col, PAPER, max((fract(atan2(q.y, q.x - 6.0) * 9.0) - 0.5).abs() - 0.12, tail + 1.6) * 3.0);
                }
            }
        });
        self.over(&line, [-27.2, 19.2], [-28.0, 0.0], |p, col| {
            let q = bent(p);
            st(col, a, max(-q.y - 23.0 + 0.03 * (q.x + 4.0) * (q.x + 4.0), q.y + 8.0));
        });
        self.over(&line, [-35.7, 21.7], [-20.0, 20.0], |p, col| {
            let q = bent(p);
            let body = body(q);
            if body >= 0.6 {
                return;
            }
            let mut ink = b;
            if q.x >= -20.0 {
                let down = q.y * (1.0 / 4.6);
                let row = floor(down);
                let g = v2(fract(q.x * (1.0 / 6.4) + if row as i32 & 1 != 0 { 0.5 } else { 0.0 }) - 0.1, (down - row - 0.5) * 0.8);
                ink = b.mix(PAPER, 0.75 * smoothstep(0.16, 0.06, (g.length() - 0.46).abs()));
            }
            st(col, ink, body);
            if q.x < -18.0 {
                st(col, a, max(((q - v2(-40.0, 0.0)).length() - 20.0).abs() - 0.8, body));
                st(col, PAPER, (q - v2(-26.5, -3.0)).length() - 3.2);
                st(col, a, (q - v2(-27.0, -3.0)).length() - 1.6);
            }
        });
    }

    /// A lighthouse, and its light.
    fn lighthouse(&mut self, t: f32) {
        let (line, tables, a, b) = (self.line, self.tables, self.a, self.b);
        self.ground();
        let lamp = v2(16.0, -22.0);
        let (sin, cos) = (3.3 - 0.24 * (t * 0.8).fsin()).fsin_cos();
        let light = b.mix(PAPER, 0.35);
        self.over(&line, [-100.0, 16.6], [-58.0, 12.0], |p, col| {
            let l = p - lamp;
            // How far it is off the middle of the beam: the cosine of that.
            let (along, far) = (l.x * cos + l.y * sin, l.dot(l));
            if along > 0.0 && along * along > far * (0.972 * 0.972) {
                *col = if along * along > far * (0.984 * 0.984) { light } else { col.mix(light, smoothstep(0.972, 0.984, along / far.sqrt())) };
            }
        });
        self.over(&line, ALL, [12.4, 100.0], |p, col| {
            let high = if p.y > 20.6 { -1.0 } else { 20.0 - p.y - 7.0 * (-((p.x - 18.0) * (1.0 / 22.0)).powi(2)).fexp() };
            st(col, a.mix(PAPER, 0.3 * tables.fine(p.y)), high);
        });
        self.over(&line, [5.0, 27.0], [-33.6, 18.6], |p, col| {
            let aside = (p.x - 16.0).abs();
            if p.y > -18.7 {
                let tower = max(aside - 6.0 - 0.09 * (p.y + 18.0), max(-p.y - 17.0, p.y - 18.0));
                st(col, PAPER, tower);
                st(col, b, max(tower + 0.6, (fract(p.y * (1.0 / 13.0)) - 0.5).abs() * 13.0 - 3.3));
            }
            if p.y < -15.3 {
                st(col, a, max(aside - 7.6, (p.y + 17.0).abs() - 1.1));
                st(col, b, max(aside - 3.6, (p.y + 22.0).abs() - 4.0));
                st(col, a, max(aside - 5.4 + 0.8 * (-p.y - 26.0), max(p.y + 26.0, -p.y - 33.0)));
            }
        });
        for f in [0.0, 1.0] {
            let at = 28.0 + 6.0 * f;
            self.over(&line, ALL, [at - 0.6, at + 2.2], |p, col| st(col, PAPER, (p.y - at - 1.6 * tables.sin(p.x * 0.14 + (f - 0.5) * t).abs()).abs() - 0.6));
        }
    }
}
