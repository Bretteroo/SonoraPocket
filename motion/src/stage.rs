// SPDX-License-Identifier: AGPL-3.0-only

//! What a picture is told, and what is done to every picture alike.

use std::any::Any;
use std::sync::Arc;

use crate::glsl::*;
use crate::lanes::{Finish, Lanes};

/// Sonora's screen, the space every picture is worked out in.
pub const W: f32 = 800.0;
pub const H: f32 = 450.0;

/// The middle of the wheel, off the screen to the right, which the arc of a
/// list goes about: where a player has it on every page but Home.
pub const WHEEL: V2 = v2(988.25, 263.75);

/// Where a point of a player's screen is on Sonora's. A player shows the
/// middle of it, as tall as Sonora's and as wide as its own shape allows
/// (on a 4:3 screen, the middle 600 by 450).
pub fn to_sonora(screen: (u32, u32), x: f32, y: f32) -> V2 {
    let k = scale(screen);
    v2(x / k + (W - screen.0 as f32 / k) / 2.0, y / k)
}

/// How large a point of Sonora's screen is on a player's.
pub fn scale(screen: (u32, u32)) -> f32 {
    screen.1 as f32 / H
}

/// Everything a picture is told, for one frame.
pub struct Stage<'a> {
    /// The frame, in points of its own: the player's screen, or one that is
    /// drawn coarser and spread over it.
    pub screen: (u32, u32),
    pub time: f32,
    /// The time of day, in seconds since midnight, and whether a clock goes
    /// round every twelve hours (1) or twenty-four (0).
    pub hours: V2,
    /// Which way the sun is from the middle of the earth, one unit long: how
    /// much toward the equator at 90 degrees east, the north pole, and the
    /// equator at Greenwich.
    pub sun: V3,
    /// The lens showing, a quiet page, music playing, how far through its song.
    pub page: [f32; 4],
    /// Which cover a picture that is set about one is set about (1 is Now
    /// Playing's and 0 the one at Home; a page with neither leaves it at the
    /// last there was), rows the wheel has gone, the wheel's stir, a new song's
    /// moment.
    pub mv: [f32; 4],
    /// Where the rows that go by under the wheel have carried it: from 0 to 1,
    /// and halfway to begin with.
    pub place: f32,
    /// The cover on Now Playing: its middle, half its side, how much it is there.
    pub art: [f32; 4],
    /// The same for the cover among the rooms at Home.
    pub ring: [f32; 4],
    pub spin: f32,
    pub seed: f32,
    /// The figure to draw for the song, the one before, how far over.
    pub tune: [f32; 4],
    /// The bound, the rings' strength, how far a record is out of its sleeve, light (1) or dark (0).
    pub look: [f32; 4],
    pub rim: [f32; 4],
    pub ground: V3,
    pub c: [V3; 6],
    /// The cover as a soft field of color, 32 points a side.
    pub cover: &'a Tex,
    /// How far to lift the cover's light, how far the cover has taken the place of the last, what brings it to full.
    pub cover_look: [f32; 4],
    /// The cover itself, 128 points a side, and the one before it.
    pub sleeve: &'a Tex,
    pub sleeve_was: &'a Tex,
    pub photo: &'a Tex,
    /// One in shades of gray, for a picture that keeps a map in it.
    pub gray: Option<&'a Gray>,
    /// How soft it is read where a picture doesn't say.
    pub photo_lod: f32,
    pub photo_on: f32,
    /// What the picture worked out once for this frame (its `prepare`).
    pub prep: Option<Prep>,
    /// How far what is nearest has slid.
    pub pan: V2,
    /// The wheel's middle: `WHEEL`, or, for the picture behind Home of a style
    /// that stands still, where it is there. (One that moves stays where it is
    /// from page to page. Those written by hand go by `WHEEL` itself.)
    pub wheel: V2,
}

impl Stage<'_> {
    /// Somewhere of the day's own in a field of noise.
    #[inline]
    pub fn own(&self, k: f32) -> V2 {
        v2(hash1(self.seed + k), hash1(self.seed * 1.37 + k + 4.1)) * 37.0
    }

    #[inline(always)]
    pub fn pal(&self, i: f32) -> V3 {
        let n = if i < 0.5 { 0 } else if i < 1.5 { 1 } else if i < 2.5 { 2 } else if i < 3.5 { 3 } else if i < 4.5 { 4 } else { 5 };
        self.c[n]
    }

    /// The cover as a field of color, read smoothly; uv runs 0 to 1.
    pub fn cover_at(&self, uv: V2) -> V3 {
        let at = uv.clamp(0.0, 1.0) * 31.0 + 1.0;
        let i = at.floor();
        let f = at.fract();
        let f = f * f * (3.0 - 2.0 * f);
        self.cover.sample((i + f - 0.5) / 32.0).fpowf(2.2)
    }

    /// The cover itself as light, mirrored past its edges.
    pub fn sleeve_mix(&self, uv: V2, k: f32) -> V3 {
        let uv = 1.0 - (uv.modf(2.0) - 1.0).abs();
        let mut c = self.sleeve.sample(uv);
        if k < 0.999 {
            c = self.sleeve_was.sample(uv).mix(c, k);
        }
        c.fpowf(2.2)
    }

    pub fn sleeve_at(&self, uv: V2) -> V3 {
        self.sleeve_mix(uv, self.cover_look[1]) * self.cover_look[0]
    }

    pub fn sleeve_ink(&self, uv: V2) -> V3 {
        (self.sleeve_mix(uv, self.cover_look[1]) * self.cover_look[2]).clamp(0.0, 1.0)
    }

    /// What the picture's `prepare` made for this frame.
    #[inline(always)]
    pub fn prepared<T: 'static>(&self) -> &T {
        self.prep.as_ref().and_then(|p| p.downcast_ref::<T>()).expect("the picture's prepare ran for this frame")
    }

    /// Where a point of the frame is on Sonora's screen.
    pub fn to_sonora(&self, x: f32, y: f32) -> V2 {
        to_sonora(self.screen, x, y)
    }

    #[inline]
    pub fn edge_of(&self, p: V2, art: [f32; 4], more: f32) -> f32 {
        let d = (p - v2(art[0], art[1])).abs() - (art[2] + more - 10.0);
        d.maxs(0.0).length() + d.x.max(d.y).min(0.0) - 10.0
    }

    pub fn cover_edge(&self, p: V2, more: f32) -> f32 {
        self.edge_of(p, self.art, more)
    }

    /// The bound of lightness: no lighter than the style's most on a dark
    /// screen, no darker than its least on a light one. (Every point of a
    /// picture is given it in lanes/lanes.h; this is for what is laid over
    /// one.)
    pub fn bound(&self, col: V3) -> V3 {
        let l = luma(col);
        if self.look[3] < 0.5 {
            let most = self.look[0];
            let knee = 0.55 * most;
            if l > knee {
                return col * ((knee + (most - knee) * (1.0 - (-(l - knee) / (most - knee)).fexp())) / l);
            }
        } else {
            let m = 1.0 - l;
            let most = 1.0 - self.look[0];
            let knee = 0.55 * most;
            if m > knee {
                return s3(1.0) - (s3(1.0) - col) * ((knee + (most - knee) * (1.0 - (-(m - knee) / (most - knee)).fexp())) / m);
            }
        }
        col
    }
}

/// A picture in shades of gray, a byte a point, and smaller copies of it,
/// each half as large as the last.
#[derive(Clone, Default)]
pub struct Gray {
    pub levels: Vec<Shades>,
}

#[derive(Clone)]
pub struct Shades {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize, px: Vec<u8>) -> Gray {
        assert_eq!(px.len(), w * h);
        let mut levels = vec![Shades { w, h, px }];
        while levels.len() < 12 && levels.last().is_some_and(|l| l.w > 1 && l.h > 1) {
            let from = &levels[levels.len() - 1];
            let (w, h) = (from.w / 2, from.h / 2);
            let at = |x: usize, y: usize| u32::from(from.px[y * from.w + x]);
            let px = (0..w * h).map(|i| { let (x, y) = (i % w * 2, i / w * 2); ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8 }).collect();
            levels.push(Shades { w, h, px });
        }
        Gray { levels }
    }
}

/// What a picture works out once a frame, for every point to read.
pub type Prep = Arc<dyn Any + Send + Sync>;
pub type PrepareFn = fn(&Stage) -> Prep;

pub fn prepared<T: Any + Send + Sync>(frame: T) -> Prep {
    Arc::new(frame)
}

/// Draws a row of a frame.
pub type RowFn = fn(&Stage, &mut Row);

/// A picture, and how many pixels of the screen each way one point of it is
/// spread over.
#[derive(Clone, Copy)]
pub struct Picture {
    pub drawn: Drawn,
    pub grid: f32,
}

/// How a picture is drawn: by a program carried over by hand, or by one
/// made from Sonora's.
#[derive(Clone, Copy)]
pub enum Drawn {
    ByHand(RowFn, Option<PrepareFn>),
    Made(Lanes),
}

impl Picture {
    /// Let it work out what it does once a frame.
    pub fn prepare(&self, stage: &mut Stage) {
        stage.prep = match self.drawn {
            Drawn::ByHand(_, prepare) => prepare.map(|prepare| prepare(stage)),
            Drawn::Made(lanes) => Some(lanes.prepare(stage)),
        };
    }

    pub fn row(&self, stage: &Stage, row: &mut Row) {
        match self.drawn {
            Drawn::ByHand(draw, _) => draw(stage, row),
            Drawn::Made(lanes) => lanes.row(stage, row),
        }
    }
}

/// A row of a frame being drawn: where it is on Sonora's screen, and its
/// pixels.
pub struct Row<'a> {
    pub y: f32,
    /// The first point across, and how far on the next is.
    pub x: f32,
    pub step: f32,
    pub rgba: &'a mut [u8],
}

impl Row<'_> {
    /// Put down a row whose light is all worked out: at each point, and what of
    /// it is too small to matter to the type over it.
    pub fn finish(&mut self, stage: &Stage, col: &[V3], spark: &[V3]) {
        Finish::new(stage).put(self.rgba, col, spark, v2(self.x, self.y), self.step);
    }
}

/// The light as the screen shows it.
pub fn shown_exactly(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v < 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// How finely the light is read in the table below: fine enough that
/// the darkest, steepest part is still within a step of the exact value.
pub const SHOWN_STEPS: usize = 16_384;

type Shown = [u8; SHOWN_STEPS + 1];

/// The same from the table.
pub fn shown(v: f32) -> u8 {
    shown_table()[((v * SHOWN_STEPS as f32 + 0.5) as usize).min(SHOWN_STEPS)]
}

/// The table, worked out once, as every point of every frame reads it three
/// times. (Asking for it takes as long as reading it, so a row asks once.)
pub fn shown_table() -> &'static Shown {
    static TABLE: std::sync::OnceLock<Box<Shown>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| Box::new(std::array::from_fn(|i| shown_exactly(i as f32 / SHOWN_STEPS as f32))))
}
