// SPDX-License-Identifier: AGPL-3.0-only

//! What trails has worked out in C (../../lanes/trails.c).

use super::*;

pub const TRAILS: usize = 9;

/// What is so of every trail at each eighth column: how far along it is, the
/// sine and the cosine all of them swing by, how steep those are, and how far
/// a tail has come on by there.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Column {
    pub x: f32,
    pub sine: f32,
    pub cosine: f32,
    pub sine_on: f32,
    pub cosine_on: f32,
    pub tail: f32,
}

/// And of one of them: how far down it is before it swings, how steep that
/// is, and the color of its glow.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Own {
    pub down: f32,
    pub steep: f32,
    pub ink: [f32; 3],
}

/// A trail in this frame: how far it swings, by which sine and cosine, where
/// its runner is, and how much of a tail that has at the left.
#[repr(C)]
pub struct Now {
    pub swing: f32,
    pub sine: f32,
    pub cosine: f32,
    pub runner: f32,
    pub tail: f32,
}

/// A trail in eight columns, or in every other one of sixteen.
#[derive(Clone, Copy)]
#[repr(C)]
struct Trail([[i16; 8]; 5]);

/// Where the trails are in a frame: their glows for each sixteen columns and
/// their lines for each eight, and which are near in each row of those.
pub struct Laid {
    halo: Vec<Trail>,
    line: Vec<Trail>,
    glows: Vec<u16>,
    shines: Vec<u16>,
    rows: usize,
}

impl Laid {
    /// `at` is so many times sixteen columns, and one more, and `own` has as
    /// many for each trail.
    pub fn new(at: &[Column], own: &[Own], now: &[Now; TRAILS], rows: usize) -> Laid {
        let pairs = at.len() / 2;
        assert!(at.len() == 2 * pairs + 1 && own.len() == TRAILS * at.len());
        let none = Trail([[0; 8]; 5]);
        let mut laid = Laid { halo: vec![none; TRAILS * pairs], line: vec![none; TRAILS * 2 * pairs], glows: vec![0; rows * pairs], shines: vec![0; rows * 2 * pairs], rows };
        // SAFETY: all of what it reads and writes is as long as that takes.
        unsafe { sonora_trails_lay(at.as_ptr(), own.as_ptr(), now.as_ptr(), pairs as i32, rows as i32, laid.halo.as_mut_ptr(), laid.line.as_mut_ptr(), laid.glows.as_mut_ptr(), laid.shines.as_mut_ptr()) };
        laid
    }
}

/// The ground, which stays as it is: for each row how light it is at each
/// eighth column, and in runs of one color as it is shown, where each ends
/// and which color it is.
pub struct Ground {
    eights: usize,
    color: [i16; 3],
    shown: Vec<u32>,
    fall: Vec<i16>,
    ends: Vec<u16>,
    which: Vec<u16>,
    first: Vec<usize>,
}

impl Ground {
    /// `color` times how light it is makes 32768ths; `shown` are those that
    /// are seen of it.
    pub fn new(eights: usize, color: [i16; 3], shown: Vec<u32>) -> Ground {
        Ground { eights, color, shown, fall: Vec::new(), ends: Vec::new(), which: Vec::new(), first: Vec::new() }
    }

    /// The next row.
    pub fn row(&mut self, fall: impl Iterator<Item = i16>, runs: impl Iterator<Item = (usize, usize)>) {
        self.fall.extend(fall);
        self.first.push(self.ends.len());
        let (all, mut at) = (self.eights * 8, 0);
        for (end, which) in runs {
            assert!(which < self.shown.len());
            let end = end.min(all);
            if end > at {
                self.ends.push(end as u16);
                self.which.push(which as u16);
                at = end;
            }
        }
        assert!(at == all && self.fall.len() == self.first.len() * (self.eights + 1));
    }
}

#[repr(C)]
struct Told {
    halo: *const Trail,
    line: *const Trail,
    glows: *const u16,
    shines: *const u16,
    rows: i32,
    fall: *const i16,
    ends: *const u16,
    which: *const u16,
    shown: *const u32,
    ground: [i16; 3],
}

pub fn row(stage: &Stage, held: &Held, laid: &Laid, ground: &Ground, n: usize, rgba: &mut [u8]) {
    fill(rgba, |rgba| {
        let eights = rgba.len() / 32;
        assert!(n < laid.rows && laid.halo.len() == TRAILS * eights.div_ceil(2) && ground.eights == eights);
        let first = ground.first[n];
        let told = Told {
            halo: laid.halo.as_ptr(),
            line: laid.line.as_ptr(),
            glows: laid.glows.as_ptr(),
            shines: laid.shines.as_ptr(),
            rows: laid.rows as i32,
            fall: ground.fall[n * (eights + 1)..].as_ptr(),
            ends: ground.ends[first..].as_ptr(),
            which: ground.which[first..].as_ptr(),
            shown: ground.shown.as_ptr(),
            ground: ground.color,
        };
        // SAFETY: there is something in all of it for each of the eights and
        // this row of them, and its runs go on to the last column.
        unsafe { sonora_trails(crate::whole::shown(stage), &bound(stage, held), &told, n as i32, eights as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn sonora_trails_lay(at: *const Column, own: *const Own, now: *const Now, pairs: i32, rows: i32, halo: *mut Trail, line: *mut Trail, glows: *mut u16, shines: *mut u16);
    fn sonora_trails(shown: *const u8, bound: *const Bound, told: *const Told, row: i32, eights: i32, rgba: *mut u8);
}
