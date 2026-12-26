// SPDX-License-Identifier: AGPL-3.0-only

//! What planisphere has painted in C (../../lanes/planisphere.c).

use std::ops::Range;

use super::*;
use crate::spread::{self, Looks};
use crate::whole::shown;

/// How many kinds of things are given at the places where what is soft is
/// worked out: light, red, green, and blue; the glow of stars; how much the
/// gold gleams; and all that light as it is shown.
pub const KINDS: usize = 8;

/// The sky of a frame, as `places` wants it.
#[repr(C)]
pub struct Sky {
    /// Its light where there is no cloud, what more there is at all of it,
    /// that of the Milky Way, and a 16th of that of a star.
    dark: [i16; 3],
    cloud: [i16; 3],
    milk: [i16; 3],
    star: [i16; 3],
    lean: V2,
    looks: spread::Told,
}

impl Sky {
    pub fn new(looks: &Looks, [dark, cloud, milk, star]: [V3; 4], lean: V2) -> Sky {
        let part = |c: V3| {
            let [x, y, z, _] = looks.parts(c);
            [x, y, z]
        };
        Sky { dark: part(dark), cloud: part(cloud), milk: part(milk), star: part(star * (1.0 / 16.0)), lean, looks: looks.told() }
    }

    /// Fill in a row of places, `KINDS` one after the other, from how thick
    /// the clouds and the Milky Way are at each, how much glow there is, and
    /// which way it is from the pole: a cosine and a sine for each, and the
    /// rays that stay (`Ray`).
    pub fn places(&self, cloud: &[f32], milk: &[f32], glow: &[f32], rays: &[f32], out: &mut [i16]) {
        let wide = cloud.len();
        assert!(wide % 8 == 0 && milk.len() == wide && glow.len() == wide && rays.len() == 3 * wide && out.len() == KINDS * wide);
        // SAFETY: there are as many of each as it is told, and whole eights.
        unsafe { sonora_planisphere_places(self, cloud.as_ptr(), milk.as_ptr(), glow.as_ptr(), rays.as_ptr(), wide as i32, out.as_mut_ptr()) }
    }
}

/// What there is on the chart at each point of a row, in 32768ths: how much
/// gold, and how much starlight, of the kind the bound holds and of the other.
pub struct Marks {
    wide: usize,
    all: Vec<i16>,
    /// For each eight points, whether there is any, or they are at the edge.
    marked: Vec<u8>,
}

impl Marks {
    /// None yet, but for the points up to so many, which are at the edge.
    pub fn new(many: usize, edge: usize) -> Marks {
        // (As many as eight places take, if they are eight points apart.)
        let wide = many.next_multiple_of(64);
        let mut marked = vec![0; wide / 8];
        marked[..edge / 8].fill(1);
        Marks { wide, all: vec![0; 3 * wide], marked }
    }

    /// Say that there is something at some of the points.
    #[inline(always)]
    pub fn at(&mut self, points: Range<usize>) {
        if !points.is_empty() {
            self.marked[points.start / 8..=(points.end - 1) / 8].fill(1);
        }
    }

    #[inline(always)]
    pub fn gold(&mut self) -> &mut [i16] {
        &mut self.all[..self.wide]
    }
    /// The starlight of either kind.
    #[inline(always)]
    pub fn stars(&mut self) -> (&mut [i16], &mut [i16]) {
        self.all[self.wide..].split_at_mut(self.wide)
    }
}

/// The light of gold, what a whole gleam adds to that, and what it adds that
/// the bound leaves alone; and the light of a star, of either kind.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Inks {
    pub gold: [i16; 3],
    pub gleam: [i16; 3],
    pub glint: [i16; 3],
    pub white: [i16; 3],
    pub shine: [i16; 3],
}

/// The edge of the chart, from the first of its points on: how much light it
/// leaves each, and how much of the stars', in 32768ths. There are whole
/// eights of them.
#[derive(Default)]
pub struct Edge {
    pub dark: Vec<i16>,
    pub fade: Vec<i16>,
}

/// What light is shown by.
#[repr(C)]
struct Shows {
    shown: *const u8,
    held: *const i16,
    knee: i32,
    day: i32,
}

impl Shows {
    fn new(stage: &Stage, held: &Held) -> Shows {
        Shows { shown: shown(stage), held: held.table().as_ptr(), knee: held.knee(), day: i32::from(stage.look[3] >= 0.5) }
    }
}

/// Paint the chart's part of a row: `two` rows of places it is between, one at
/// every `apart` points, of which the `first`th is that of the first point, and
/// how much of the way from the one to the other it is.
#[allow(clippy::too_many_arguments)]
pub fn chart(stage: &Stage, looks: &Looks, inks: &Inks, two: [&[i16]; 2], first: usize, part: usize, apart: usize, marks: &Marks, edge: &Edge, rgba: &mut [u8]) {
    #[repr(C)]
    struct Chart {
        above: *const i16,
        below: *const i16,
        marks: *const i16,
        dark: *const i16,
        fade: *const i16,
        marked: *const u8,
        places: i32,
        first: i32,
        part: i32,
        apart: i32,
        wide: i32,
        edge: i32,
        most: i16,
        inks: Inks,
    }
    let (places, many) = (two[0].len() / KINDS, rgba.len() / 4);
    assert!(two[0].len() == KINDS * places && two[1].len() == two[0].len() && places % 8 == 0 && matches!(apart, 2 | 4 | 8));
    assert!(places > first + many.div_ceil(8 * apart) * 8 && marks.wide >= many.next_multiple_of(8 * apart));
    assert!(edge.dark.len() % 8 == 0 && edge.fade.len() == edge.dark.len() && edge.dark.len() <= marks.wide);
    let told = Chart {
        above: two[0].as_ptr(),
        below: two[1].as_ptr(),
        marks: marks.all.as_ptr(),
        dark: edge.dark.as_ptr(),
        fade: edge.fade.as_ptr(),
        marked: marks.marked.as_ptr(),
        places: places as i32,
        first: first as i32,
        part: part as i32,
        apart: apart as i32,
        wide: marks.wide as i32,
        edge: edge.dark.len() as i32,
        // (Of 16384ths, by 32768ths.)
        most: (looks.most() * 16384.0) as i16,
        inks: *inks,
    };
    let held = Held::of(stage);
    // SAFETY: it reads the places of whole eights of them and the one after,
    // as many marks as those are for, and both tables no further than sixteen
    // bits, taken down to their size, reach. It writes as many points as there
    // are.
    unsafe { sonora_planisphere_chart(&told, &Shows::new(stage, &held), many as i32, rgba.as_mut_ptr()) }

    unsafe extern "C" {
        fn sonora_planisphere_chart(chart: *const Chart, shows: *const Shows, many: i32, rgba: *mut u8);
    }
}

/// Waxed wood, and brass let into it.
#[repr(C)]
pub struct Wood {
    /// Where among the places of its grain the first point is, and how far on
    /// the next is (`Even::place`).
    pub at: Even,
    /// From which point on it has an edge, and how many it is given for.
    pub from: i32,
    pub wide: i32,
    /// Twice its light, and that of the brass.
    pub light: [i16; 3],
    pub brass: [i16; 3],
}

impl Wood {
    /// Paint some of a row: `grain` is what its grain is at each of 128 places
    /// and at the one after, `bend` how much it is bent at every eighth point
    /// and `shade` how light it is there, and `edge` how much of its light each
    /// point has and then how much there is of the brass, all in 32768ths.
    pub fn row(&self, stage: &Stage, grain: &[[i16; 2]; 128], bend: &[i16], shade: &[i16], edge: &[i16], rgba: &mut [u8]) {
        let many = whole(rgba.len() / 4);
        assert!(bend.len() > many / 8 && shade.len() > many / 8 && self.from % 8 == 0 && self.wide >= 0);
        assert!(edge.len() >= 2 * self.wide as usize && self.from + self.wide >= many as i32);
        let held = Held::of(stage);
        // SAFETY: there are as many of each as there are whole eights of
        // points, and it takes the place in the grain down to those it has.
        fill(rgba, |rgba| unsafe { sonora_planisphere_wood(self, grain.as_ptr().cast(), bend.as_ptr(), shade.as_ptr(), edge.as_ptr(), &Shows::new(stage, &held), many as i32, rgba.as_mut_ptr()) });

        unsafe extern "C" {
            #[allow(clippy::too_many_arguments)]
            fn sonora_planisphere_wood(wood: *const Wood, grain: *const i16, bend: *const i16, shade: *const i16, edge: *const i16, shows: *const Shows, n: i32, rgba: *mut u8);
        }
    }
}

unsafe extern "C" {
    fn sonora_planisphere_places(sky: *const Sky, cloud: *const f32, milk: *const f32, glow: *const f32, rays: *const f32, wide: i32, out: *mut i16);
}
