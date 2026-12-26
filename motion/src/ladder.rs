// SPDX-License-Identifier: AGPL-3.0-only

//! What helix has painted into a row of fours, eight points at a time
//! (../lanes/ladder.c): ladders of two threads twisted round each other with
//! rungs between them, loose letters, what is at work on one of the ladders,
//! and the soft light of it all.
//!
//! Where a point is along a ladder and across it goes evenly for as far as
//! eight points reach. So both are given at every eighth, and all that hangs
//! on them (where the threads are, how steep they lie, which one is in front,
//! and which rung is nearest) is worked out between those.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use crate::eights;
use crate::fours::{Four, four};
use crate::glsl::*;
use crate::whole::{ALL, part};
use crate::Stage;

/// Half the thickness of a thread and of a rung, how far apart the rungs are,
/// and how much further round the threads are with every one along: all in the
/// ladder's own size.
const WIDE: f32 = 7.0;
const THICK: f32 = 3.3;
const GAP: f32 = 15.4;
const ROUND: f32 = 0.033;
/// The C has these in 128ths, and a whole round as 65536.
const FINE: f32 = 128.0;
const TURN: f32 = 65536.0 / TAU;

#[repr(C)]
struct Rung {
    far: i16,
    lit: i16,
    side: [Four; 2],
}

#[repr(C)]
struct Told {
    reach: *const f32,
    rungs: *const Rung,
    tube: *const [i16; 2],
    across: *const [i16; 2],
    turned: f32,
    turns: f32,
    rung: f32,
    blur: i32,
    twice: i32,
    up: i32,
    more: i16,
    much: i16,
    hue: [Four; 2],
    white: i16,
}

/// How one is to be: everything in its own size, except the light.
pub struct Twist<'a> {
    /// How far round its threads are at nothing along.
    pub turned: f64,
    /// How far they are from its middle at each place along it, by how far
    /// from `from` that is.
    pub reach: &'a dyn Fn(f32) -> f32,
    /// Over how much it is out of focus.
    pub blur: f32,
    /// From where to where along it is needed.
    pub from: f64,
    pub to: f64,
    /// How much of its own light there is, and how much it hides of what is
    /// behind it.
    pub light: f32,
    pub much: f32,
}

/// A ladder, for one frame.
pub struct Ladder {
    reach: Vec<f32>,
    rungs: Vec<Rung>,
    turned: f32,
    rung: f32,
    blur: f32,
    light: f32,
    much: f32,
    hue: [Four; 2],
}

/// What is seen across a thread and across a rung, which is the same for all.
struct Seen {
    tube: Vec<[i16; 2]>,
    across: Vec<[i16; 2]>,
}

fn seen() -> &'static Seen {
    static SEEN: OnceLock<Seen> = OnceLock::new();
    SEEN.get_or_init(|| {
        let table = |half: f32, of: &dyn Fn(f32) -> [f32; 2]| {
            let half = (half * FINE) as usize;
            (0..half).map(|i| of((2 * i + 1) as f32 / half as f32 - 1.0).map(part)).collect()
        };
        let up = |u: f32| (1.0 - u * u).sqrt();
        Seen {
            tube: table(WIDE, &|u| [0.2 + 0.36 * up(u) + 0.5 * (1.0 - up(u)).powi(3), 0.6 * smoothstep(0.3, 0.0, (u + 0.42).abs()) * up(u)]),
            across: table(THICK, &|u| [(0.26 + 0.42 * up(u)) * LIT, 0.4 * smoothstep(0.4, 0.0, (u + 0.35).abs()) * up(u)]),
        }
    })
}
/// (A rung can be lighter than all of its color, before the rest.)
const LIT: f32 = 1.25;

impl Ladder {
    pub fn new(s: &Stage, twist: &Twist) -> Ladder {
        let gap = f64::from(GAP);
        // (One more at either end, since the C may ask for the next one.)
        let first = (twist.from / gap + 0.5).floor() - 1.0;
        let turned = |along: f64| ((along * f64::from(ROUND) + twist.turned) / f64::from(TAU)).rem_euclid(1.0) as f32;
        let letter = |k: usize| four([s.c[3], s.c[5], s.c[4], v3(0.66, 0.42, 1.0)][k] * twist.light);
        let far = twist.to - twist.from;
        let rungs = (0..(far / gap) as usize + 5).map(|i| {
            let n = first + i as f64;
            let (sin, cos) = (turned(n * gap) * TAU).fsin_cos();
            let pick = (4.0 * hash1((n as i64).rem_euclid(331) as f32 + 7.0)) as usize & 3;
            let mate = [1, 0, 3, 2][pick];
            Rung { far: part(cos.abs().min(1.0)), lit: part((0.75 + 0.45 * sin.abs()) / LIT), side: (if cos > 0.0 { [pick, mate] } else { [mate, pick] }).map(letter) }
        }).collect();
        Ladder {
            reach: (0..far as usize + 3).map(|i| (twist.reach)(i as f32)).collect(),
            rungs,
            turned: turned(twist.from) * 65536.0,
            rung: (twist.from / gap + 0.5 - first) as f32,
            blur: twist.blur,
            light: twist.light,
            much: twist.much,
            hue: [s.c[1], s.c[2]].map(|hue| four(hue * twist.light)),
        }
    }

    /// How far from its middle there is anything of it where it begins.
    pub fn outer(&self) -> f32 {
        self.reach[0] + WIDE + self.blur + 1.0
    }

    /// Paint what a row has of it from one point on: `ends` has how far along
    /// from where it begins and how far across every eighth point is, and one
    /// more (both in its own size), and `under` the light that it does not
    /// come in front of.
    pub fn paint(&self, light: &mut [Four], under: &[Four], ends: &mut [[f32; 2]]) {
        let eights = ends.len() - 1;
        assert!(light.len() >= 8 * eights && under.len() >= 8 * eights);
        let far = (self.reach.len() - 2) as f32;
        ends.iter_mut().for_each(|end| end[0] = end[0].clamp(0.0, far));
        assert!((far / GAP + self.rung) as usize + 1 < self.rungs.len() && self.rung >= 1.0);
        let seen = seen();
        let twice = (2.0 * self.blur * FINE) as i32;
        let up = 32767 / twice;
        let told = Told {
            reach: self.reach.as_ptr(),
            rungs: self.rungs.as_ptr(),
            tube: seen.tube.as_ptr(),
            across: seen.across.as_ptr(),
            turned: self.turned,
            turns: ROUND * TURN,
            rung: self.rung,
            blur: (self.blur * FINE) as i32,
            twice,
            up,
            more: part(32767.0 / (twice * up) as f32 - 1.0),
            much: part(self.much),
            hue: self.hue,
            white: part(0.5 * self.light),
        };
        // SAFETY: it paints as many eights as there are of both rows, and
        // every place along is one there is a reach for, with a rung before
        // it and one after it. It looks up nothing past the last of a table.
        let paint = |light: &mut [Four], under: &[Four], ends: &[[f32; 2]], eights: usize| unsafe { sonora_ladder(light.as_mut_ptr(), under.as_ptr(), &told, ends.as_ptr(), eights as i32) };
        // How many rungs eight points go by: it knows of two at the most.
        let by = |k: usize| (ends[k + 1][0] - ends[k][0]).abs() / GAP;
        let rungs = by(0).max(by(eights - 1));
        if rungs <= 1.0 {
            paint(light, under, ends, eights);
            return;
        }
        // Where pixels are so large, it is given eights of which only the
        // first few count.
        let few = if rungs <= 2.0 { 4 } else if rungs <= 4.0 { 2 } else { 1 };
        for from in (0..8 * eights).step_by(few) {
            let (k, on) = (from / 8, (from % 8) as f32 / 8.0);
            let (one, more) = (ends[k], [0, 1].map(|n| ends[k + 1][n] - ends[k][n]));
            let end = |on: f32| [(one[0] + more[0] * on).clamp(0.0, far), one[1] + more[1] * on];
            let (mut some, mut behind) = ([[0; 4]; 8], [[0; 4]; 8]);
            some[..few].copy_from_slice(&light[from..from + few]);
            behind[..few].copy_from_slice(&under[from..from + few]);
            paint(&mut some, &behind, &[end(on), end(on + 1.0)], 1);
            light[from..from + few].copy_from_slice(&some[..few]);
        }
    }
}

// --- loose letters -----------------------------------------------------------------

/// Where some points of a row are in a letter's own terms.
#[repr(C)]
pub struct At {
    at: [f32; 2],
    on: [f32; 2],
}

impl At {
    /// The first of them, and how much further the next one is.
    #[inline(always)]
    pub fn new(at: V2, on: V2) -> At {
        At { at: [at.x * FINE, at.y * FINE], on: [on.x * 8.0 * FINE, on.y * 8.0 * FINE] }
    }
}

/// How much light there is of a letter by how far away a point is, times
/// itself, from the bar it is and from the ball at its one end.
pub struct Letter {
    bar: Vec<i16>,
    ball: Vec<i16>,
}

/// How much of a letter's glow there is room for in its cell: by how far
/// along that each point is, in halves, of so many, and never more than
/// `high`.
pub struct Room<'a> {
    pub by: &'a [i16],
    pub at: f32,
    pub on: f32,
    pub end: f32,
    pub high: i16,
}

impl Letter {
    /// `of` how far past its outline a point is, for points this far from it
    /// at the most, of which there are `fine` numbers to one.
    fn new(far: f32, fine: f32, of: impl Fn(f32) -> f32) -> Letter {
        let table = |thick: f32| {
            let last = ((thick + far) * (thick + far) * fine) as usize + 1;
            (0..=last).map(|i| if i == last { 0 } else { part(of(((i as f32 + 0.5) / fine).sqrt() - thick)) }).collect::<Vec<i16>>()
        };
        let (mut bar, ball) = (table(3.0), table(4.4));
        bar.resize(ball.len(), 0);
        Letter { bar, ball }
    }

    /// What `add_glow` is given.
    pub fn glow(far: f32, of: impl Fn(f32) -> f32) -> Letter {
        Letter::new(far, 1.0, of)
    }

    /// What `add` is given.
    pub fn sharp(far: f32, of: impl Fn(f32) -> f32) -> Letter {
        Letter::new(far, 32.0, of)
    }

    /// Add one to some points of a row, after which there is room for a whole
    /// number of eights.
    pub fn add(&self, light: &mut [Four], n: usize, color: &Four, at: &At) {
        assert!(light.len() >= n.next_multiple_of(8));
        // SAFETY: there are as many points as it goes over, and it looks up
        // nothing past the last in either table.
        unsafe { sonora_letter(light.as_mut_ptr(), color.as_ptr(), at, self.bar.as_ptr(), self.ball.as_ptr(), self.ball.len() as i32 - 1, n as i32) }
    }

    /// Add the glow of one.
    pub fn add_glow(&self, light: &mut [Four], n: usize, color: &Four, at: &At, room: &Room) {
        assert!(light.len() >= n.next_multiple_of(8) && room.at >= 0.0 && room.on >= 0.0 && room.at + room.on * (n + 8) as f32 + 1.0 < room.by.len() as f32);
        // SAFETY: as above, and none of the points is past the last of `by`.
        unsafe { sonora_letter_glow(light.as_mut_ptr(), color.as_ptr(), at, self.bar.as_ptr(), self.ball.as_ptr(), self.ball.len() as i32 - 1, room.by.as_ptr(), room.at, room.on * 8.0, room.end, i32::from(room.high), n as i32) }
    }
}

// --- what is at work ---------------------------------------------------------------

/// Whoever is undoing the ladder.
#[repr(C)]
struct WorkTold {
    corners: *const u32,
    skin: *const [i16; 4],
    site: *const i16,
    at: f32,
    size: f32,
    three: [f32; 2],
    five: [f32; 2],
    grain: [[f32; 2]; 2],
    middle: f32,
    color: Four,
    hot: Four,
    white: Four,
}

pub struct Work {
    /// Where it is along the ladder.
    pub at: f32,
    size: f32,
    three: (f32, f32),
    five: (f32, f32),
    grain: [[f32; 2]; 2],
    skin: Vec<[i16; 4]>,
    color: V3,
    hot: V3,
}

/// How light it is all about it (`sonora_ladder_water` has it too).
const ABOUT: f32 = 0.09;

impl Work {
    pub fn new(s: &Stage, at: f32, beat: f32) -> Work {
        let t = s.time;
        let skin = (0..34 * 16).map(|i| {
            let past = (i as f32 + 0.5) / 16.0 - 32.0;
            let there = smoothstep(1.2, -1.2, past);
            let skin = smoothstep(-26.0, 0.0, past) * there;
            // (Its light on what is about it is there already, and none of
            // that is where it is itself.)
            [there * (0.055 + 0.3 * skin * skin + 0.05 * beat - ABOUT * (-max(past, 0.0) / 17.0).exp()), 0.2 * there * there, there, 0.0].map(|v| (v * ALL) as i16)
        }).collect();
        let three = (1.7 * t).sin_cos();
        let five = (-2.3 * t).sin_cos();
        // (Noise comes round after so many of its corners.)
        let round = |v: f32| modf(v, 256.0);
        let slow = round(-0.2 * t);
        Work { at, size: 58.0 + 5.0 * beat, three: (4.0 * three.0, 4.0 * three.1), five: (2.6 * five.0, 2.6 * five.1), grain: [[0.0, round(0.4 * t)], [slow, slow]], skin, color: s.c[4].mix(s.c[3], 0.35), hot: s.c[3] * (0.6 + 0.6 * beat) }
    }

    fn told(&self, corners: *const u32) -> WorkTold {
        static SITE: OnceLock<Vec<i16>> = OnceLock::new();
        WorkTold {
            corners,
            skin: self.skin.as_ptr(),
            site: SITE.get_or_init(|| (0..2304).map(|i| part(0.12 * (-(i as f32 + 0.5).sqrt() / 8.0).exp())).collect()).as_ptr(),
            at: self.at,
            size: self.size,
            three: [self.three.0, self.three.1],
            five: [self.five.0, self.five.1],
            grain: self.grain,
            middle: 0.7 * ALL,
            color: four(self.color),
            hot: four(self.hot),
            white: four(s3(1.0)),
        }
    }

    /// Paint what a row has of it, `ends` being as for the ladder.
    pub fn paint(&self, light: &mut [Four], ends: &[[f32; 2]]) {
        let eights = ends.len() - 1;
        assert!(light.len() >= 8 * eights);
        let told = self.told(eights::corners().as_ptr());
        // SAFETY: it paints as many eights as there are, and looks up nothing
        // past the last of a table.
        unsafe { sonora_ladder_work(light.as_mut_ptr(), &told, ends.as_ptr(), eights as i32) }
    }
}

// --- what is soft --------------------------------------------------------------------

/// The colors of the soft light: of the water where it is clear, how much
/// lighter it is where it is murky, and what of that nothing comes in front
/// of; of the glow of the near ladder; and of whoever is at work.
#[repr(C)]
pub struct Water {
    ground: Four,
    glow: Four,
    spark: Four,
    hue: [Four; 2],
    body: Four,
    turned: f32,
    turns: f32,
}

/// A row of it, at places so far apart that it goes evenly between them.
#[derive(Default)]
pub struct Soft {
    /// What the ladders further off come in front of, what is left of the
    /// light, and what of that the near one does not come in front of.
    pub water: Vec<Four>,
    pub rest: Vec<Four>,
    pub close: Vec<Four>,
}

impl Water {
    pub fn new(ground: V3, glow: V3, spark: V3, hue: [V3; 2], work: &Work, ladder: &Ladder) -> Water {
        Water { ground: four(ground), glow: four(glow), spark: four(spark), hue: hue.map(four), body: four(work.color), turned: ladder.turned, turns: ROUND * TURN }
    }

    /// A row of it: `murk` says how murky the water is at each place (in what
    /// noise is given in), `less` how much more of its color there is than
    /// all of it, and `ends` where every eighth place is about the near ladder.
    pub fn row(&self, soft: &mut Soft, work: &Work, murk: &[i16], less: &[i16], ends: &[[f32; 2]]) {
        let n = murk.len();
        assert!(n % 8 == 0 && less.len() == n && ends.len() == n / 8 + 1);
        for light in [&mut soft.water, &mut soft.rest, &mut soft.close] {
            light.resize(n, [0; 4]);
        }
        let told = work.told(std::ptr::null());
        // SAFETY: it goes over as many eights as there are of each.
        unsafe { sonora_ladder_water(soft.water.as_mut_ptr(), soft.rest.as_mut_ptr(), soft.close.as_mut_ptr(), self, &told, murk.as_ptr(), less.as_ptr(), ends.as_ptr(), n as i32 / 8) }
    }
}

unsafe extern "C" {
    fn sonora_ladder(light: *mut Four, under: *const Four, ladder: *const Told, ends: *const [f32; 2], eights: i32);
    fn sonora_letter(light: *mut Four, color: *const i16, letter: *const At, bar: *const i16, ball: *const i16, last: i32, n: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_letter_glow(light: *mut Four, color: *const i16, letter: *const At, bar: *const i16, ball: *const i16, last: i32, room: *const i16, room_at: f32, room_on: f32, room_end: f32, high: i32, n: i32);
    fn sonora_ladder_work(light: *mut Four, work: *const WorkTold, ends: *const [f32; 2], eights: i32);
    #[allow(clippy::too_many_arguments)]
    fn sonora_ladder_water(water: *mut Four, rest: *mut Four, close: *mut Four, of: *const Water, work: *const WorkTold, murk: *const i16, less: *const i16, ends: *const [f32; 2], eights: i32);
}
