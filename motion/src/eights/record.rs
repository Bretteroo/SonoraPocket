// SPDX-License-Identifier: AGPL-3.0-only

//! What Long Play has worked out in C (../../lanes/record.c).

use super::*;
use crate::lanes::Finish;

/// Eight numbers, as the vector unit reads them soonest.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Eight(pub [i16; 8]);

/// What there is in some eights of a row, one after another.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Ground,
    Vinyl,
    Rim,
    Label,
}

/// What is kept of a row: its parts, each with the eights it goes from and to;
/// how much of the light every point gives back; and what is said of those of
/// the rim's and of the label's, one eight after another.
#[derive(Default)]
pub struct Line {
    pub parts: Vec<(Kind, usize, usize)>,
    pub back: Vec<i16>,
    pub rim: Vec<[Eight; 3]>,
    pub label: Vec<[Eight; 2]>,
}

/// How many steps the light over the grooves is known in, and the ground.
pub const LIT: usize = 2048;
pub const UNDER: usize = 1024;
/// How many places round there are for the light over the label.
pub const ROUND: usize = 512;

/// So many colors, as they are shown.
pub fn colors(stage: &Stage, many: usize, of: impl Fn(f32) -> V3) -> Vec<u32> {
    let col: Vec<V3> = (0..many).map(|n| of(n as f32 + 0.5)).collect();
    let mut bytes = vec![255; 4 * many];
    Finish::new(stage).put(&mut bytes, &col, &vec![V3::ZERO; many], V2::default(), 1.0);
    bytes.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], 255])).collect()
}

#[repr(C)]
struct LightTold {
    of: *const i16,
    fourths: i32,
}

/// What a frame has for all of its rows.
pub struct Turn {
    /// The colors by the light, and of what the record lies on.
    pub lit: Arc<Vec<u32>>,
    pub under: Arc<Vec<u32>>,
    pub colors: [[i16; 4]; 6],
    /// The light over the label.
    pub lamp: Vec<[i16; 2]>,
    /// How far the record has gone round, in 65536ths, and half of what an edge
    /// in its print takes, of the way from one to the next.
    pub gone: i32,
    pub soft: i32,
}

/// Draws a row. `light` is what there is over the grooves at every eighth point,
/// or at every fourth, from one before the first to two after the last, and
/// `ground` what the record lies on is at every eighth.
pub fn row(stage: &Stage, turn: &Turn, line: &Line, light: &[i16], fourths: bool, ground: &[i16], rgba: &mut [u8]) {
    let held = Held::of(stage);
    let many = whole(rgba.len() / 4) / 8;
    let eights = |kind: Kind| line.parts.iter().filter(|part| part.0 == kind).map(|part| part.2 - part.1).sum::<usize>();
    assert!(line.parts.iter().all(|part| part.1 <= part.2 && part.2 <= many) && line.back.len() == 8 * many);
    assert!(line.rim.len() == eights(Kind::Rim) && line.label.len() == eights(Kind::Label));
    assert!(light.len() >= if fourths { 2 * many + 3 } else { many + 3 } && ground.len() > many);
    assert!(turn.lit.len() == LIT && turn.under.len() == UNDER && turn.lamp.len() == ROUND && turn.soft > 0);
    let (light, bound) = (LightTold { of: light.as_ptr(), fourths: fourths as i32 }, bound(stage, &held));
    let (shown, colors, back) = (shown_table().as_ptr(), &turn.colors, line.back.as_ptr());
    let (mut rim, mut label) = (line.rim.as_ptr(), line.label.as_ptr());
    let mut draw = |rgba: &mut [u8]| {
        assert!(rgba.len() == 32 * many);
        let to = rgba.as_mut_ptr();
        for &(kind, from, until) in &line.parts {
            let (a, b) = (from as i32, until as i32);
            // SAFETY: every part is of eights the row has, the light is known
            // one place before them and two after, the ground one after, and
            // there is something kept for each eight of the rim's and of the
            // label's. What is looked up is held to as many places as there are.
            unsafe {
                match kind {
                    Kind::Ground => sonora_record_ground(turn.under.as_ptr(), ground.as_ptr(), a, b, to),
                    Kind::Vinyl => sonora_record_vinyl(turn.lit.as_ptr(), &light, back, a, b, to),
                    Kind::Rim => {
                        sonora_record_rim(shown, &bound, colors, &light, ground.as_ptr(), back, rim, a, b, to);
                        rim = rim.add(until - from);
                    }
                    Kind::Label => {
                        sonora_record_label(shown, &bound, colors, &light, back, label, turn.lamp.as_ptr(), turn.gone, turn.soft, a, b, to);
                        label = label.add(until - from);
                    }
                }
            }
        }
    };
    // (A point takes four bytes in one, so they have to begin where it may.)
    if rgba.as_ptr().addr() % 4 == 0 {
        fill(rgba, draw);
    } else {
        let mut room = vec![[255u8; 32]; many];
        draw(room.as_flattened_mut());
        let n = rgba.len();
        rgba.copy_from_slice(&room.as_flattened()[..n]);
    }
}

unsafe extern "C" {
    fn sonora_record_vinyl(colors: *const u32, light: *const LightTold, back: *const i16, from: i32, to: i32, rgba: *mut u8);
    fn sonora_record_ground(colors: *const u32, ground: *const i16, from: i32, to: i32, rgba: *mut u8);
    fn sonora_record_rim(shown: *const u8, bound: *const Bound, colors: *const [[i16; 4]; 6], light: *const LightTold, ground: *const i16, back: *const i16, kept: *const [Eight; 3], from: i32, to: i32, rgba: *mut u8);
    fn sonora_record_label(shown: *const u8, bound: *const Bound, colors: *const [[i16; 4]; 6], light: *const LightTold, back: *const i16, kept: *const [Eight; 2], lamp: *const [i16; 2], gone: i32, soft: i32, from: i32, to: i32, rgba: *mut u8);
}
