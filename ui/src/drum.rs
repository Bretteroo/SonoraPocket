// SPDX-License-Identifier: AGPL-3.0-only

//! The drum: a list that turns under a fixed focus point. The focused row
//! is the largest, and rows shrink, dim and follow an arc as they move away.

use crate::color::{lerp, Color};
use crate::draw::{DrawList, Rect};
use crate::image::ImageId;
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

/// Row measures at 0, 1, 2 and 3 or more rows from the focus.
const HEIGHT: [f32; 4] = [54.0, 46.0, 40.0, 34.0];
const TITLE_SIZE: [f32; 4] = [22.0, 19.0, 17.0, 15.0];
const DETAIL_SIZE: [f32; 4] = [12.0, 11.0, 11.0, 10.0];
const TITLE_ALPHA: [f32; 4] = [1.0, 0.84, 0.66, 0.52];
const DETAIL_ALPHA: [f32; 4] = [0.72, 0.62, 0.52, 0.47];
const LEFT_PAD: [f32; 4] = [30.0, 33.0, 41.0, 53.0];
const THUMB_SIZE: [f32; 4] = [36.0, 30.0, 26.0, 22.0];

const RIGHT_PAD: f32 = 16.0;
const MARK_SIZE: f32 = 14.0;
const GAP: f32 = 10.0;
/// How fast the drum closes on its target, per second.
const EASE_RATE: f32 = 16.0;
const SETTLED: f32 = 0.004;
/// Half of ascent minus descent, in ems: the baseline's offset below the
/// middle of a line.
pub const BASELINE_SHIFT: f32 = 0.34;

/// How many times a second the playing bars are redrawn.
pub const BEAT_RATE: f32 = 12.0;

/// The heights of the three playing bars at `beat` seconds, each as a
/// share of its full height. They rise and fall out of step.
pub fn playing_bars(beat: f32) -> [f32; 3] {
    let wave = |rate: f32, phase: f32| 0.38 + 0.62 * (0.5 + 0.5 * (beat * rate + phase).sin());
    [wave(7.3, 0.0), wave(9.1, 2.1), wave(6.2, 4.0)]
}

/// What a row shows at its right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Playing,
    Paused,
    /// The row opens another list.
    Opens,
    Checked,
    Unchecked,
}

pub struct Row<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub mark: Mark,
    /// A short value at the right edge, such as "On".
    pub value: &'a str,
    /// A picture before the text. `Some(None)` keeps its place empty until
    /// the picture arrives.
    pub thumb: Option<Option<ImageId>>,
    /// The row cannot be chosen right now.
    pub dim: bool,
    /// A style's chip before the title: its ground with its highlight in it.
    pub chip: Option<usize>,
}

pub struct Drum {
    focus: usize,
    /// Where the drum is now, in rows. It eases toward `focus`.
    position: f32,
    /// The clock the playing bars move to, in seconds.
    pub beat: f32,
}

fn sample(table: &[f32; 4], distance: f32) -> f32 {
    let d = distance.abs().min(3.0);
    let i = (d.floor() as usize).min(2);
    lerp(table[i], table[i + 1], d - i as f32)
}

/// The distance in pixels from the focus point to the center of a row that
/// is `rows` rows away: row heights added up along the way.
fn offset(rows: f32) -> f32 {
    let d = rows.abs();
    // Past the third row every row is the same height.
    let (whole, far) = if d > 4.0 { (4.0, (d - 4.0) * HEIGHT[3]) } else { (d, 0.0) };
    let mut total = far;
    let mut at = 0.0;
    while at < whole {
        let step = (whole - at).min(1.0);
        total += step * (sample(&HEIGHT, at) + sample(&HEIGHT, at + step)) / 2.0;
        at += step;
    }
    total * rows.signum()
}

impl Default for Drum {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Drum {
    pub fn new(focus: usize) -> Drum {
        Drum { focus, position: focus as f32, beat: 0.0 }
    }

    pub fn focus(&self) -> usize {
        self.focus
    }

    /// Put the focus on a row without the turn being shown.
    pub fn jump(&mut self, focus: usize) {
        self.focus = focus;
        self.position = focus as f32;
    }

    /// Keep the focus inside a list of `len` rows.
    pub fn clamp(&mut self, len: usize) {
        if self.focus >= len {
            self.jump(len.saturating_sub(1));
        }
    }

    /// Move the focus by `steps` rows, stopping at the ends of a list of
    /// `len` rows. Returns true if it moved.
    pub fn turn(&mut self, steps: i32, len: usize) -> bool {
        if len == 0 {
            self.focus = 0;
            return false;
        }
        let target = (self.focus as i64 + steps as i64).clamp(0, len as i64 - 1) as usize;
        let moved = target != self.focus;
        self.focus = target;
        // A long jump is not worth showing row by row.
        if (self.position - target as f32).abs() > 8.0 {
            self.position = target as f32 - 8.0 * (target as f32 - self.position).signum();
        }
        moved
    }

    /// Turn to a row, the turn shown.
    pub fn glide(&mut self, focus: usize, len: usize) {
        self.turn(focus as i32 - self.focus as i32, len);
    }

    pub fn moving(&self) -> bool {
        (self.focus as f32 - self.position).abs() >= SETTLED
    }

    /// Advance the animation. Returns true while the drum is still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        let target = self.focus as f32;
        let gap = target - self.position;
        if gap.abs() < SETTLED {
            self.position = target;
            return false;
        }
        self.position += gap * (1.0 - (-dt * EASE_RATE).exp());
        true
    }

    /// The rows near enough to the focus to be on screen.
    pub fn visible(&self, len: usize) -> std::ops::Range<usize> {
        let from = (self.position - 6.0).max(0.0) as usize;
        let to = ((self.position + 7.0).max(0.0) as usize).min(len);
        from.min(to)..to
    }

    /// Draw the rows inside `area`, with the focus point at its vertical
    /// center.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, area: Rect, rows: &[Row]) {
        let center = area.y + area.h / 2.0;
        let focus_h = HEIGHT[0];

        // The row on the line, picked out as the style has it.
        let top = center - focus_h / 2.0;
        if let Some(fill) = style.band_fill {
            list.fill(Rect::new(area.x, top, area.w, focus_h), 0.0, fill);
        }
        if let Some(line) = style.band_line {
            list.fill(Rect::new(area.x, top, area.w, 1.0), 0.0, line);
            list.fill(Rect::new(area.x, top + focus_h - 1.0, area.w, 1.0), 0.0, line);
        }

        // The arc the rows follow, and the mark at the focus point.
        list.stroke(Rect::new(area.x + 12.0, center - 450.0, 900.0, 900.0), 450.0, 1.0, style.ink.alpha(0.14));
        if !rows.is_empty() {
            list.fill(Rect::new(area.x + 18.0, center - 15.0, 3.0, 30.0), 1.5, style.accent);
        }

        for i in self.visible(rows.len()) {
            let distance = i as f32 - self.position;
            let height = sample(&HEIGHT, distance);
            let cy = center + offset(distance);
            // A row that would run under what is above the list is left out.
            if cy - height * 0.3 < area.y || cy - height / 2.0 > area.y + area.h {
                continue;
            }
            draw_row(list, fonts, style, area, &rows[i], distance, cy, self.beat);
        }
    }
}

fn draw_row(list: &mut DrawList, fonts: &mut Fonts, style: &Style, area: Rect, row: &Row, distance: f32, cy: f32, beat: f32) {
    let near = distance.abs() < 0.5;
    let dim = if row.dim { 0.45 } else { 1.0 };
    let fade = sample(&TITLE_ALPHA, distance) * dim;
    let title = TextStyle {
        size: sample(&TITLE_SIZE, distance),
        weight: if near { 500 } else { 400 },
        color: style.ink.alpha(fade),
    };
    let detail = TextStyle {
        size: sample(&DETAIL_SIZE, distance),
        weight: 400,
        color: style.ink.alpha(sample(&DETAIL_ALPHA, distance) * dim),
    };

    let mut left = area.x + sample(&LEFT_PAD, distance);
    let mut right = area.x + area.w - RIGHT_PAD;

    if let Some(thumb) = row.thumb {
        let size = sample(&THUMB_SIZE, distance).round();
        let rect = Rect::new(left.round(), (cy - size / 2.0).round(), size, size);
        match thumb {
            Some(id) => list.image(rect, id, fade),
            None => list.fill(rect, 3.0, style.ink.alpha(0.08 * fade)),
        }
        left += size + GAP;
    }

    if let Some(index) = row.chip {
        let chip = &crate::style::ALL[index % crate::style::ALL.len()];
        let size = (sample(&TITLE_SIZE, distance) * 0.8).round();
        let rect = Rect::new(left.round(), (cy - size / 2.0).round(), size, size);
        list.fill(rect, size / 2.0, chip.ground_bottom.fade(fade));
        list.stroke(rect, size / 2.0, 1.0, style.ink.alpha(0.3 * fade));
        let mark = (size * 0.4).round();
        list.fill(Rect::new(rect.x + (size - mark) / 2.0, rect.y + (size - mark) / 2.0, mark, mark), mark / 2.0, chip.accent.fade(fade));
        left += size + GAP;
    }

    // The mark, then the value to its left.
    let x = right - MARK_SIZE;
    let y = (cy - MARK_SIZE / 2.0).round();
    match row.mark {
        Mark::None => {}
        Mark::Playing => {
            for (n, share) in playing_bars(beat).iter().enumerate() {
                let bar = (12.0 * share).round();
                let bx = x + 1.0 + n as f32 * 4.5;
                list.fill(Rect::new(bx, y + MARK_SIZE - 1.0 - bar, 3.0, bar), 1.0, style.accent.fade(fade));
            }
        }
        Mark::Paused => {
            let color = style.ink.alpha(0.5 * fade);
            list.fill(Rect::new(x + 3.0, y + 2.0, 3.0, 10.0), 1.0, color);
            list.fill(Rect::new(x + 8.0, y + 2.0, 3.0, 10.0), 1.0, color);
        }
        Mark::Opens => {
            let chevron = TextStyle { size: 18.0, weight: 300, color: style.ink.alpha(0.5 * fade) };
            fonts.draw(list, "\u{203a}", x + 4.0, cy + 18.0 * BASELINE_SHIFT - 1.0, chevron);
        }
        Mark::Checked => {
            list.fill(Rect::new(x, y, MARK_SIZE, MARK_SIZE), 7.0, style.accent.fade(fade));
            let dot = if crate::style::contrast(Color::BLACK, style.accent) >= crate::style::contrast(Color::WHITE, style.accent) { Color::BLACK } else { Color::WHITE };
            list.fill(Rect::new(x + 4.0, y + 4.0, 6.0, 6.0), 3.0, dot.alpha(0.75 * fade));
        }
        Mark::Unchecked => {
            list.stroke(Rect::new(x, y, MARK_SIZE, MARK_SIZE), 7.0, 1.4, style.ink.alpha(0.5 * fade));
        }
    }
    if row.mark != Mark::None {
        right -= MARK_SIZE + GAP;
    }
    if !row.value.is_empty() {
        let value = TextStyle { size: (title.size - 5.0).max(11.0), weight: 400, color: style.accent.fade(fade) };
        let text = fonts.fit(row.value, value, 150.0);
        let w = fonts.draw_right(list, &text, right, cy + value.size * BASELINE_SHIFT, value);
        right -= w + GAP;
    }

    let max = (right - left).max(0.0);
    let title_line = title.size * 1.15;
    let detail_line = detail.size * 1.25;
    let has_detail = !row.detail.is_empty();
    let block = if has_detail { title_line + 2.0 + detail_line } else { title_line };
    let top = cy - block / 2.0;

    let text = fonts.fit(row.title, title, max);
    fonts.draw(list, &text, left, top + title_line / 2.0 + title.size * BASELINE_SHIFT, title);
    if has_detail {
        let text = fonts.fit(row.detail, detail, max);
        let line_top = top + title_line + 2.0;
        fonts.draw(list, &text, left, line_top + detail_line / 2.0 + detail.size * BASELINE_SHIFT, detail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_one_apart_are_spaced_by_their_mean_height() {
        assert_eq!(offset(0.0), 0.0);
        assert_eq!(offset(1.0), 50.0);
        assert_eq!(offset(-1.0), -50.0);
        assert_eq!(offset(2.0), 93.0);
        assert_eq!(offset(4.0), 93.0 + 37.0 + 34.0);
        assert_eq!(offset(6.0), 93.0 + 37.0 + 34.0 * 3.0);
    }

    #[test]
    fn turning_stops_at_the_ends() {
        let mut drum = Drum::new(1);
        assert!(drum.turn(-5, 4));
        assert_eq!(drum.focus(), 0);
        assert!(!drum.turn(-1, 4));
        drum.turn(9, 4);
        assert_eq!(drum.focus(), 3);
        drum.turn(1, 0);
        assert_eq!(drum.focus(), 0);
    }

    #[test]
    fn the_drum_settles_on_its_focus() {
        let mut drum = Drum::new(0);
        drum.turn(2, 5);
        let mut frames = 0;
        while drum.tick(1.0 / 30.0) {
            frames += 1;
            assert!(frames < 60, "still moving after two seconds");
        }
        assert_eq!(drum.position, 2.0);
        assert!(frames > 3);
    }

    #[test]
    fn only_rows_near_the_focus_are_visible() {
        let drum = Drum::new(500);
        let range = drum.visible(1000);
        assert!(range.contains(&500) && range.len() < 16);
        assert_eq!(Drum::new(0).visible(3), 0..3);
    }
}
