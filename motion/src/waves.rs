// SPDX-License-Identifier: AGPL-3.0-only

//! The waves of harmonics (../lanes/waves.c): where each is in every column,
//! worked out once a frame, and the rows, which look only at those near them.

use crate::eights::Held;
use crate::fours::Four;
use crate::whole;
use crate::{Row, Stage};

pub const WAVES: usize = 7;

/// How high a wave is, how many radians it comes on in the whole of Sonora's
/// screen, and where it begins; and for either of its echoes the sine and the
/// cosine of how far behind it is, and how high it is to the wave.
#[repr(C)]
pub struct Wave {
    pub high: f32,
    pub turns: f32,
    pub at: f32,
    pub echoes: [[f32; 3]; 2],
}

/// The colors: of the halos (of the wave they make together too, the last),
/// the ribbons, the echoes, and the light of that last wave's line, all four
/// times as light as they are; of the lines, half as light, of which 0.34 is
/// light and 0.16 is spark; and the last one's spark.
#[repr(C)]
pub struct Colors {
    pub halo: [Four; WAVES + 1],
    pub ribbon: [Four; WAVES],
    pub line: [Four; WAVES],
    pub echo: [[Four; WAVES]; 2],
    pub all: Four,
    pub spark: Four,
}

/// Eight columns: `struct block` in the C.
#[derive(Clone, Copy)]
#[repr(C, align(16))]
struct Block([[i16; 8]; 71]);

unsafe extern "C" {
    fn sonora_waves_lay(waves: *const Wave, from: f32, step: f32, blocks: i32, out: *mut Block);
    #[allow(clippy::too_many_arguments)]
    fn sonora_waves_row(block: *const Block, colors: *const Colors, base: *const i16, d: i32, tall: i32, much: i32, up: i32, shown: *const u8, held: *const i16, knee: i32, n: i32, rgba: *mut u8);
}

/// Where the waves are in every column.
pub struct Columns(Vec<Block>);

impl Columns {
    /// The first is at `from` and the next is `step` on, the whole of Sonora's
    /// screen being one.
    pub fn new(waves: &[Wave; WAVES], from: f32, step: f32, many: usize) -> Columns {
        let mut all = vec![Block([[0; 8]; 71]); many.div_ceil(8)];
        // SAFETY: it reads seven waves, and writes as many blocks as there
        // are.
        unsafe { sonora_waves_lay(waves.as_ptr(), from, step, all.len() as i32, all.as_mut_ptr()) };
        Columns(all)
    }

    /// Paint a row so far below the line they all swing about, where `base`
    /// is the light that is there without them.
    pub fn show(&self, stage: &Stage, held: &Held, colors: &Colors, base: Four, d: f32, row: &mut Row) {
        let n = row.rgba.len() / 4;
        assert!(n.div_ceil(8) <= self.0.len());
        // How high the row is to a wave: that is a number times one over how
        // high the wave is, which there is in two sizes, so that neither is
        // too small to be told exactly.
        let tall = d.abs() >= 16.0;
        let high = if tall { d / 16.0 } else { d };
        let up = (0..8).find(|up| high.abs() < (1 << up) as f32).unwrap_or(8);
        let much = high / (1 << up) as f32 * whole::ALL;
        let d = (d * 128.0).round().clamp(-32767.0, 32767.0);
        // SAFETY: it goes over the points of the row, eight at a time, for
        // which there is a block each, and writes no others; the tables are
        // read no further than sixteen bits, taken down to their size, reach.
        unsafe { sonora_waves_row(self.0.as_ptr(), colors, base.as_ptr(), d as i32, i32::from(tall), much as i32, up, whole::shown(stage), held.table().as_ptr(), held.knee(), n as i32, row.rgba.as_mut_ptr()) }
    }
}
