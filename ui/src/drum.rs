// SPDX-License-Identifier: AGPL-3.0-only

//! The drum: a list that turns under a fixed line, as CR300's lens does.
//! Every row is the same height laid flat; each is drawn where it would be
//! on a drum turned to the line, nearer the line larger and brighter, and
//! further round smaller, fainter and drawn in along the arc.

use crate::color::Color;
use crate::draw::{Cmd, DrawList, Rect};
use crate::image::ImageId;
use crate::stand_in::StandIn;
use crate::style::{surface, Style};
use crate::text::{Fonts, TextStyle};

/// CR300's screen is 450 tall; this one's measures are its by this much.
const SCALE: f32 = 0.8;
/// A row, a heading and a hairline, laid flat.
const ROW_H: f32 = 56.0 * SCALE;
const HEAD_H: f32 = 20.0 * SCALE;
const RULE_H: f32 = 13.0 * SCALE;
/// The drum's radius, the arc the rows are drawn in along, and how far
/// round a row may go before it is out of sight.
const DRUM: f32 = 230.0 * SCALE;
const ARC: f32 = 640.0 * SCALE;
const EDGE: f32 = 1.36;
/// Rows fade out over this much before the list's top or bottom edge.
const EDGE_FADE: f32 = 16.0 * SCALE;
/// The rail: the arc the rows start on and the mark at the line.
pub(crate) const RAIL_R: f32 = 652.0 * SCALE;
pub(crate) const MARK_H: f32 = 24.0 * SCALE;
pub(crate) const RAIL_X: f32 = 5.0;

/// The rail: its arc, whose leftmost point is at (`x`, `line_y`), and the
/// mark there.
pub(crate) fn draw_rail(list: &mut DrawList, style: &Style, x: f32, line_y: f32, mark: bool) {
    list.stroke(Rect::new(x, line_y - RAIL_R, RAIL_R * 2.0, RAIL_R * 2.0), RAIL_R, 1.0, style.ink.alpha(RAIL_INK));
    if mark {
        list.fill(Rect::new(x - 1.5, line_y - MARK_H / 2.0, 3.0, MARK_H), 1.5, style.accent);
    }
}

/// How strong the arc is drawn.
const RAIL_INK: f32 = 0.11;

/// The leftmost point of the arc a command draws, and how much of it shows
/// (a page coming or going fades it), if it draws one.
pub(crate) fn arc_of(cmd: &Cmd) -> Option<(f32, f32, f32)> {
    match cmd {
        Cmd::Stroke { rect, radius, color, .. } if *radius == RAIL_R => Some((rect.x, rect.y + RAIL_R, (color.a / RAIL_INK).min(1.0))),
        _ => None,
    }
}

/// The name the pane of glass under a list is kept under. The next style's
/// goes under this one and 1, and the one after that under this again, so
/// that each is still there while its style fades out.
pub(crate) const PANE_ID: crate::image::ImageId = 0x5041_4e45_0000_0000;

/// How large its picture is: enough to cover the screen from the arc on,
/// wherever on it the line is.
pub(crate) fn pane_side() -> u32 {
    let (w, h) = crate::screen();
    w.max(h * 3 / 2)
}

/// The pane, as a picture to lay with the middle of its left edge where the
/// arc is leftmost: some of the style's ground, and more toward the rim, which
/// is a line of its own over a picture that stands still.
pub(crate) fn pane(style: &Style) -> crate::image::Image {
    /// How far in from the rim it begins to be more, and how much more it is
    /// at the rim.
    const RIM: f32 = 46.0 * SCALE;
    const MORE: f32 = 0.3;
    const LINE: f32 = SCALE;
    let side = pane_side() as usize;
    let c = style.ground_bottom;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut rgba = [byte(c.r), byte(c.g), byte(c.b), byte(1.0 - (1.0 - style.glass))].repeat(side * side);
    for (n, row) in rgba.chunks_exact_mut(side * 4).enumerate() {
        let y = n as f32 + 0.5 - side as f32 / 2.0;
        // Farther in than the rim, which is most of it, it is the same all over.
        let within = ((RAIL_R - RIM).powi(2) - y * y).max(0.0).sqrt();
        let (from, to) = ((RAIL_R - within) as usize + 1, (RAIL_R + within) as usize);
        for i in (0..from.min(side)).chain(to.max(from).min(side)..side) {
            // How far inside the arc.
            let d = RAIL_R - ((i as f32 + 0.5 - RAIL_R).powi(2) + y * y).sqrt();
            let more = MORE * (1.0 - d / RIM).clamp(0.0, 1.0);
            let glass = (1.0 - (1.0 - style.glass) * (1.0 - more)) * (d + 0.5).clamp(0.0, 1.0);
            row[i * 4 + 3] = byte(glass);
            // How much of the pixel the line covers.
            let line = ((d + 0.5).min(LINE) - (d - 0.5).max(0.0)).max(0.0);
            if let Some(rim) = style.rim.filter(|_| line > 0.0) {
                let (over, under) = (rim.a * line, glass * (1.0 - rim.a * line));
                for (to, (rim, c)) in row[i * 4..].iter_mut().zip([(rim.r, c.r), (rim.g, c.g), (rim.b, c.b)]) {
                    *to = byte((rim * over + c * under) / (over + under));
                }
                row[i * 4 + 3] = byte(over + under);
            }
        }
    }
    crate::image::Image { w: side as u32, h: side as u32, rgba }
}

/// Whether a command is the rail's arc or its mark, as `draw_rail` draws
/// them.
pub(crate) fn is_rail(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Stroke { radius, .. } => *radius == RAIL_R,
        Cmd::Fill { rect, .. } => rect.w == 3.0 && rect.h == MARK_H,
        _ => false,
    }
}

/// How many of a page's rows as drawn, from the first command on, are its
/// line: what picks out the row there, the arc, and its mark (`draw_line`).
fn line_of(rows: &[Cmd]) -> usize {
    rows.iter().position(|cmd| arc_of(cmd).is_some()).map_or(0, |arc| arc + 1 + rows.get(arc + 1).is_some_and(is_rail) as usize)
}

/// Move a page's rows, as drawn, with the line they hang on. What picks out
/// the row there still ends where it did, at the screen's right edge.
pub(crate) fn move_rows(list: &mut DrawList, rows: std::ops::Range<usize>, (dx, dy): (f32, f32)) {
    let line = rows.start..rows.start + line_of(&list.cmds[rows.clone()]);
    list.shift_fade(rows.start, rows.end, dx, 1.0);
    list.shift_y(rows.start, rows.end, dy);
    for cmd in &mut list.cmds[line] {
        if let Cmd::Fill { rect, radius: 0.0, .. } = cmd {
            rect.w -= dx;
        }
    }
}

/// What the lines of two pages have in common, wherever each has it: where it
/// is in the rows of the one and in those of the other.
pub(crate) fn lines_alike(a: &[Cmd], b: &[Cmd]) -> (Vec<usize>, Vec<usize>) {
    let alike = |a: &Cmd, b: &Cmd| match (a, b) {
        (Cmd::Fill { rect: a, radius: ra, color: ca }, Cmd::Fill { rect: b, radius: rb, color: cb }) => a.h == b.h && ra == rb && ca == cb,
        (Cmd::Stroke { color: a, .. }, Cmd::Stroke { color: b, .. }) => a == b,
        _ => false,
    };
    let (a, b) = (&a[..line_of(a)], &b[..line_of(b)]);
    let shared = |of: &[Cmd], with: &[Cmd]| (0..of.len()).filter(|&i| with.iter().any(|cmd| alike(&of[i], cmd))).collect();
    (shared(a, b), shared(b, a))
}

const LEFT_PAD: f32 = 22.0 * SCALE;
const RIGHT_PAD: f32 = 30.0 * SCALE;
const ART: f32 = 40.0 * SCALE;
const ART_CORNER: f32 = 5.0 * SCALE;
/// A service's logo in that place.
const LOGO: f32 = 34.0 * SCALE;
const LOGO_CORNER: f32 = 6.0 * SCALE;
const GAP: f32 = 14.0 * SCALE;
const TITLE: f32 = 23.0 * SCALE;
/// The sizes tried for a title too long for its row, on up to two lines.
const TITLE_LONG: [f32; 3] = [19.0 * SCALE, 17.5 * SCALE, 16.0 * SCALE];
const DETAIL: f32 = 13.5 * SCALE;
const TRAIL: f32 = 15.0 * SCALE;
/// Words shown in place of rows, and how far apart their lines are.
const WORDS: f32 = 15.0;
const WORDS_LINE: f32 = 20.0;
const MARK_SIZE: f32 = 14.0;

/// A glide closes this share of what is left each frame of a screen
/// drawing sixty a second, and stops within this many pixels.
const GLIDE_SHARE: f32 = 0.3;
const SNAP_PX: f32 = 0.6;
/// Half of ascent minus descent, in ems: the baseline's offset below the
/// middle of a line.
pub const BASELINE_SHIFT: f32 = 0.34;

/// The heights of the three playing bars at `beat` seconds, each as a
/// share of its full height: from 0.3 to whole and back over 900 ms, eased
/// each way, each bar 300 ms ahead of the one before.
pub fn playing_bars(beat: f32) -> [f32; 3] {
    let bar = |ahead: f32| {
        let p = ((beat + ahead) / 0.9).rem_euclid(1.0);
        let half = if p < 0.5 { p * 2.0 } else { 2.0 - p * 2.0 };
        0.3 + 0.7 * crate::ease::ease_in_out(half)
    };
    [bar(0.0), bar(0.3), bar(0.6)]
}

/// How tall each bar is drawn, in pixels.
fn bars_drawn(beat: f32) -> [u8; 3] {
    playing_bars(beat).map(|share| (12.0 * share).round() as u8)
}

/// Seconds after `beat` until a bar is drawn taller or shorter than it was
/// at `was`: 0 if one is already.
pub fn bars_due(was: f32, beat: f32) -> f32 {
    let drawn = bars_drawn(was);
    (0..12).map(|n| n as f32 / 60.0).find(|after| bars_drawn(beat + after) != drawn).unwrap_or(0.2)
}

/// What a row shows at its right edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Playing,
    Paused,
    /// The row opens another list.
    Opens,
    /// The one chosen of several choices: CR300's dot.
    Checked,
    /// Not chosen: nothing is drawn.
    Unchecked,
    /// A row of a list where several are ticked (rooms of a group, days of
    /// an alarm): CR300's round tick box, at the row's head.
    Ticked,
    Unticked,
}

/// What a row has where a picture goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thumb {
    Picture(ImageId),
    /// One with parts that are clear, through which its tile is seen.
    Clear(ImageId),
    /// What is drawn for a picture there is not, or not yet.
    Stand(StandIn),
    /// Its place, for a logo on its way.
    Kept,
}

/// How the picture at a row's head is cut, and how much of its place it has
/// (CR300's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cut {
    /// A cover: its corners are a little round.
    #[default]
    Cover,
    /// An artist: a circle.
    Round,
    /// A service's logo: smaller than a cover, its corners rounder.
    Logo,
    /// A piece of music for a scene: a logo's size, on a tile.
    Framed,
    /// One that is drawn here, such as a room's icon: as it is.
    Whole,
}

pub struct Row<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub mark: Mark,
    /// A short value at the right edge, such as "On".
    pub value: &'a str,
    /// A picture before the text, or what stands in for it, and its cut.
    pub thumb: Option<Thumb>,
    pub cut: Cut,
    /// CR300's glyph before the text, where there is no picture: its index
    /// in `row_glyph`.
    pub glyph: Option<usize>,
    /// The same for a service's own icon: at rest, and on the line.
    pub stencil: Option<(ImageId, ImageId)>,
    /// The glyph is always in the accent (CR300's row that adds).
    pub glyph_lit: bool,
    /// The value is in the accent (a switch that is on).
    pub lit: bool,
    /// A level from 0 to 1 drawn as CR300's bar between the name and the
    /// value (a room's volume), and whether the wheel has hold of it.
    pub bar: Option<f32>,
    pub held: bool,
    /// A picture at the row's end in place of a value (a room's icon).
    pub trail_picture: Option<ImageId>,
    /// A service with no logo: its letters in CR300's round tile.
    pub initials: &'a str,
    /// An infinity at the row's end: on until it is ended.
    pub endless: bool,
    /// A line in the accent under the value, the Update glyph before it
    /// when `note_glyph`.
    pub note: &'a str,
    pub note_glyph: bool,
    /// The title is in the accent (a row that saves or finishes: CR300's
    /// row-go).
    pub go: bool,
    /// The row cannot be chosen right now.
    pub dim: bool,
    /// A style's chip before the title: its ground with its highlight in it.
    pub chip: Option<usize>,
    /// A heading the wheel passes over, small and dim; with no words, a
    /// hairline.
    pub head: bool,
    /// The second line goes on with the first (a long lyric), so it is
    /// drawn as the first is, not as the line under a name.
    pub carry: bool,
    /// The row is there until what is waited for comes: how long that has
    /// been, in seconds. A ring turns at its head.
    pub waited: Option<f32>,
}

/// What is waited for is said only once the wait is long enough to notice,
/// so that nothing flashes up before a page that is there at once: how long
/// that is, how long the ring and its words then take to come, and how long
/// the ring takes to go around (CR300's c3-busy).
pub const WAIT_FROM: f32 = 0.28;
const WAIT_IN: f32 = 0.18;
const WAIT_TURN: f32 = 0.8;

/// How much of the ring and its words there is, `waited` seconds on.
pub fn wait_shown(waited: f32) -> f32 {
    crate::ease::ease(((waited - WAIT_FROM) / WAIT_IN).clamp(0.0, 1.0))
}

/// The ring that turns while something is waited for: `lit` for a quarter
/// of the way around.
pub fn draw_ring(list: &mut DrawList, cx: f32, cy: f32, scale: f32, waited: f32, track: Color, lit: Color) {
    let (r, width) = (11.0 * scale, 2.0 * scale);
    list.stroke(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), r, width, track);
    // The lit part, as dots close enough together to read as a stroke.
    let middle = r - width / 2.0;
    let head = (waited / WAIT_TURN).fract() - 0.125;
    let dots = (0.25 * std::f32::consts::TAU * middle / (width * 0.4)).ceil();
    for i in 0..=dots as usize {
        let (sin, cos) = ((head + 0.25 * i as f32 / dots) * std::f32::consts::TAU).sin_cos();
        list.disc(cx + sin * middle, cy - cos * middle, width / 2.0, lit);
    }
}

pub struct Drum {
    focus: usize,
    /// Where the drum is now, in rows. It eases toward `focus`.
    position: f32,
    /// The clock the playing bars move to, in seconds.
    pub beat: f32,
}

/// A row's height laid flat.
fn height(row: &Row) -> f32 {
    match (row.head, row.title.is_empty()) {
        (false, _) => ROW_H,
        (true, false) => HEAD_H,
        (true, true) => RULE_H,
    }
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

    /// The rows about the focus are now `by` places further down: nothing
    /// is seen to turn.
    pub fn shift(&mut self, by: i32) {
        self.focus = self.focus.saturating_add_signed(by as isize);
        self.position = (self.position + by as f32).max(0.0);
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
        moved
    }

    /// Turn to a row, the turn shown.
    pub fn glide(&mut self, focus: usize, len: usize) {
        self.turn(focus as i32 - self.focus as i32, len);
    }

    pub fn moving(&self) -> bool {
        (self.focus as f32 - self.position).abs() * ROW_H >= SNAP_PX
    }

    /// Advance the glide: a share of what is left each frame (at sixty a
    /// second; a slower screen closes more each frame), so a fast turn
    /// runs on into the next step without a stop. True while it moves.
    pub fn tick(&mut self, dt: f32) -> bool {
        let target = self.focus as f32;
        let gap = target - self.position;
        if gap.abs() * ROW_H < SNAP_PX {
            self.position = target;
            return false;
        }
        let share = 1.0 - (1.0 - GLIDE_SHARE).powf((dt * 60.0).max(0.0));
        self.position += gap * share;
        if (target - self.position).abs() * ROW_H < SNAP_PX {
            self.position = target;
        }
        true
    }

    /// The rows near enough to the line to be drawn.
    pub fn visible(&self, len: usize) -> std::ops::Range<usize> {
        let from = (self.position - 9.0).max(0.0) as usize;
        let to = ((self.position + 10.0).max(0.0) as usize).min(len);
        from.min(to)..to
    }

    /// Draw a list of `len` rows inside `area`, the line at its middle, with
    /// the rail: the arc the rows start on and the mark at the line. `row`
    /// makes one of them, and is asked only for those near enough to the line
    /// to be drawn: a page may have thousands.
    pub fn draw<'a>(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, area: Rect, len: usize, row: impl Fn(usize) -> Row<'a>) {
        let range = self.visible(len);
        let rows: Vec<Row> = range.clone().map(row).collect();
        let line_y = area.y + area.h / 2.0;
        let area = draw_line(list, style, area, ROW_H, rows.iter().any(|row| row.waited.is_none()));
        if rows.is_empty() {
            return;
        }

        // Where the line is among the rows laid flat, measured from the
        // middle of the row the drum has passed.
        let passed = (self.position.floor().max(0.0) as usize).min(len - 1);
        let frac = (self.position - passed as f32).clamp(0.0, 1.0);
        let base = passed - range.start;
        let step = |n: usize| if n + 1 < rows.len() { (height(&rows[n]) + height(&rows[n + 1])) / 2.0 } else { ROW_H };
        let line = frac * step(base);
        // Each row's middle, from that row's.
        let mut mids = vec![0.0f32; rows.len()];
        for n in base + 1..rows.len() {
            mids[n] = mids[n - 1] + step(n - 1);
        }
        for n in (0..base).rev() {
            mids[n] = mids[n + 1] - step(n);
        }
        let near = self.position.round() as usize;
        for ((i, row), mid) in range.zip(&rows).zip(mids) {
            let flat = mid - line;
            let turn = flat / DRUM;
            if turn.abs() >= EDGE {
                continue;
            }
            let y = DRUM * turn.sin();
            let k = turn.cos();
            let x = along_arc(y);
            let scale = 0.36 + 0.64 * k;
            let cy = line_y + y;
            let half = height(row) * scale / 2.0;
            let edge = (cy - half - area.y).min(area.y + area.h - cy - half);
            let alpha = k.powf(1.7) * (edge / EDGE_FADE).clamp(0.0, 1.0);
            if alpha <= 0.004 {
                continue;
            }
            let place = Place { x: area.x + x, w: area.w, cy, scale, alpha, near: i == near };
            draw_row(list, fonts, style, row, place, self.beat);
        }
    }
}

/// How much further right than on the line something starts that is `y`
/// above or below it.
fn along_arc(y: f32) -> f32 {
    ARC - (ARC * ARC - y * y).sqrt()
}

/// The rail, and the row on the line picked out as the style has it, `tall`
/// high. The rail stands in from the screen's edge, and the rows with it:
/// what it leaves of `area` is theirs.
fn draw_line(list: &mut DrawList, style: &Style, area: Rect, tall: f32, mark: bool) -> Rect {
    let line_y = area.y + area.h / 2.0;
    let area = Rect::new(area.x + RAIL_X, area.y, area.w - RAIL_X, area.h);
    let top = line_y - tall / 2.0;
    if let Some(fill) = style.band_fill {
        list.fill(Rect::new(area.x, top, area.w, tall), 0.0, fill);
    }
    if let Some(line) = style.band_line {
        list.fill(Rect::new(area.x, top, area.w, 1.0), 0.0, line);
        list.fill(Rect::new(area.x, top + tall - 1.0, area.w, 1.0), 0.0, line);
    }
    draw_rail(list, style, area.x, line_y, mark);
    area
}

/// Words in place of rows, from where a row begins to where one ends. The
/// row they are in is one row tall for one line of them, and a line taller
/// for each line more (CR300's), so that they stay inside it. Their lines
/// start along the arc, as rows do.
pub fn draw_words(list: &mut DrawList, fonts: &mut Fonts, style: &Style, area: Rect, words: &str, color: Color) {
    let text = TextStyle { size: WORDS, weight: 400, color };
    let width = area.w - RAIL_X - LEFT_PAD - RIGHT_PAD;
    let most = 1 + ((area.h - ROW_H) / WORDS_LINE).max(0.0) as usize;
    let more = |lines: &[String]| lines.len().saturating_sub(1) as f32 * WORDS_LINE;
    let mut lines = Vec::new();
    // The more lines there are, the further in the first and the last start,
    // and the less room they have.
    while !words.is_empty() && width > 0.0 {
        let before = lines.len();
        lines = fonts.wrap(words, text, width - along_arc(more(&lines) / 2.0), most);
        if lines.len() <= before {
            break;
        }
    }
    let more = more(&lines);
    let at = draw_line(list, style, area, ROW_H + more, false);
    for (n, line) in lines.iter().enumerate() {
        let y = n as f32 * WORDS_LINE - more / 2.0;
        fonts.draw(list, line, at.x + LEFT_PAD + along_arc(y), at.y + at.h / 2.0 + y + text.size * BASELINE_SHIFT, text);
    }
}

/// Where a row is drawn: its left edge and width laid flat, its middle,
/// how large it is drawn about its left edge, and how bright.
struct Place {
    x: f32,
    w: f32,
    cy: f32,
    scale: f32,
    alpha: f32,
    near: bool,
}

/// The largest size at which all of a long title fits its row, and its
/// lines; cut short at the smallest if none will do.
fn long_title(fonts: &mut Fonts, title: &str, style: TextStyle, width: f32) -> (f32, Vec<String>) {
    let mut tried = (0.0, Vec::new());
    for size in TITLE_LONG {
        tried = (size, fonts.wrap(title, TextStyle { size, ..style }, width, 2));
        if !tried.1.iter().any(|line| line.ends_with('\u{2026}')) {
            break;
        }
    }
    tried
}

fn draw_row(list: &mut DrawList, fonts: &mut Fonts, style: &Style, row: &Row, at: Place, beat: f32) {
    let s = at.scale;
    let fade = at.alpha;
    let x = |u: f32| at.x + u * s;
    if row.head {
        if row.title.is_empty() {
            list.fill(Rect::new(x(LEFT_PAD).round(), (at.cy - 0.5).round(), ((at.w - LEFT_PAD - RIGHT_PAD) * s).round(), 1.0), 0.0, style.ink.alpha(0.2 * fade));
        } else {
            let size = 10.5 * SCALE * s;
            let text = TextStyle { size, weight: 600, color: style.ink.alpha(style.dim * 0.8 * fade) };
            fonts.draw(list, &row.title.to_uppercase(), x(LEFT_PAD), at.cy + 3.0 * s + size * BASELINE_SHIFT, text);
        }
        return;
    }
    if let Some(waited) = row.waited {
        let shown = fade * wait_shown(waited);
        if shown > 0.0 {
            draw_ring(list, x(LEFT_PAD + 11.0 * SCALE), at.cy, SCALE * s, waited, style.ink.alpha(0.18 * shown), style.accent.fade(shown));
            let left = LEFT_PAD + 22.0 * SCALE + GAP;
            let text = TextStyle { size: WORDS * s, weight: 400, color: style.ink.alpha(style.dim * shown) };
            let words = fonts.fit(row.title, text, (at.w - RIGHT_PAD - left) * s);
            fonts.draw(list, &words, x(left), at.cy + text.size * BASELINE_SHIFT, text);
        }
        return;
    }
    let dim = if row.dim { 0.45 } else { 1.0 };
    let title_color = if row.go && !row.dim { style.accent } else { style.ink };
    let title = TextStyle { size: TITLE * s, weight: if at.near { 540 } else { 400 }, color: title_color.alpha(fade * dim) };
    let detail = if row.carry { title } else { TextStyle { size: DETAIL * s, weight: 400, color: style.ink.alpha(style.dim * fade * dim) } };

    let mut left = LEFT_PAD;
    let mut right = at.w - RIGHT_PAD;

    if !row.initials.is_empty() {
        let size = (ART * s).round();
        let rect = Rect::new(x(left).round(), (at.cy - size / 2.0).round(), size, size);
        list.fill(rect, size / 2.0, style.surface(surface::INITIALS).fade(fade * dim));
        let text = TextStyle { size: 15.0 * SCALE * s, weight: 400, color: style.ink.alpha(style.dim * fade * dim) };
        fonts.draw_centered(list, row.initials, rect.x + size / 2.0, at.cy + text.size * BASELINE_SHIFT, text);
        left += ART + GAP;
    } else if let Some(thumb) = row.thumb {
        let size = (ART * s).round();
        let rect = Rect::new(x(left).round(), (at.cy - size / 2.0).round(), size, size);
        let corner = if row.cut == Cut::Round { size / 2.0 } else { ART_CORNER * s };
        let picture = |list: &mut DrawList, id: ImageId| match row.cut {
            Cut::Cover | Cut::Round => list.cut_image(rect, corner, id, fade),
            Cut::Logo | Cut::Framed => {
                let logo = (LOGO * s).round();
                let at = Rect::new((rect.x + (size - logo) / 2.0).round(), (rect.y + (size - logo) / 2.0).round(), logo, logo);
                list.cut_image(at, LOGO_CORNER * s, id, fade);
            }
            Cut::Whole => list.image(rect, id, fade),
        };
        if row.cut == Cut::Framed && thumb != Thumb::Stand(StandIn::Disc) {
            list.fill(rect, corner, style.surface(surface::TILE).fade(fade));
        }
        match thumb {
            Thumb::Picture(id) => picture(list, id),
            Thumb::Clear(id) => {
                if row.cut != Cut::Framed {
                    list.fill(rect, corner, style.surface(surface::DEFART).fade(fade));
                }
                picture(list, id);
            }
            Thumb::Stand(StandIn::Plain) if row.cut == Cut::Framed => {}
            Thumb::Stand(stand) => stand.draw(list, fonts, style, rect, corner, s, fade),
            Thumb::Kept => {}
        }
        left += ART + GAP;
    } else if let Some(index) = row.glyph {
        let size = (ART * s).round();
        let rect = Rect::new(x(left).round(), (at.cy - size / 2.0).round(), size, size);
        list.image(rect, crate::row_glyph::id(index, (at.near || row.glyph_lit) && !row.dim), fade * dim);
        left += ART + GAP;
    } else if let Some((rest, near)) = row.stencil {
        // Across the glyph's own 22, where a glyph's picture has 40.
        let size = (22.0 * SCALE * s).round();
        let rect = Rect::new((x(left) + (ART * s - size) / 2.0).round(), (at.cy - size / 2.0).round(), size, size);
        list.image(rect, if at.near && !row.dim { near } else { rest }, fade * dim);
        left += ART + GAP;
    }

    // A tick box at the head (CR300's c3-tick, 26 across).
    if matches!(row.mark, Mark::Ticked | Mark::Unticked) {
        let size = (26.0 * SCALE * s).round();
        let rect = Rect::new(x(left).round(), (at.cy - size / 2.0).round(), size, size);
        if row.mark == Mark::Ticked {
            list.fill(rect, size / 2.0, style.accent.fade(fade * dim));
            if let Some(check) = crate::row_glyph::find("Check", crate::row_glyph::LIST) {
                // The check's glyph is 22 of its picture's 40.
                let side = (size * 0.62 * 40.0 / 22.0).round();
                list.image(Rect::new((rect.x + (size - side) / 2.0).round(), (rect.y + (size - side) / 2.0).round(), side, side), crate::row_glyph::on_accent(check), fade * dim);
            }
        } else {
            list.stroke(rect, size / 2.0, 1.5, style.ink.alpha(0.45 * fade * dim));
        }
        left += 26.0 * SCALE + GAP;
    }

    if let Some(index) = row.chip {
        let chip = &crate::style::ALL[index % crate::style::ALL.len()];
        let size = (TITLE * 0.8 * s).round();
        let rect = Rect::new(x(left).round(), (at.cy - size / 2.0).round(), size, size);
        list.fill(rect, size / 2.0, chip.ground_bottom.fade(fade));
        list.stroke(rect, size / 2.0, 1.0, style.ink.alpha(0.3 * fade));
        let mark = (size * 0.4).round();
        list.fill(Rect::new(rect.x + (size - mark) / 2.0, rect.y + (size - mark) / 2.0, mark, mark), mark / 2.0, chip.accent.fade(fade));
        left += TITLE * 0.8 + GAP;
    }

    // What trails the row: its mark, then its value to the mark's left.
    let mark = MARK_SIZE * s;
    let mx = x(right - MARK_SIZE);
    let my = (at.cy - mark / 2.0).round();
    match row.mark {
        Mark::None => {}
        Mark::Playing => {
            for (n, share) in playing_bars(beat).iter().enumerate() {
                let bar = (12.0 * s * share).round().max(1.0);
                list.fill(Rect::new(mx + (1.0 + n as f32 * 5.0) * s, my + mark - bar, 3.0 * s, bar), 1.0, style.accent.fade(fade));
            }
        }
        Mark::Paused => {
            let color = style.ink.alpha(style.dim * fade);
            list.fill(Rect::new(mx + 3.0 * s, my + 2.0 * s, 3.0 * s, 10.0 * s), 1.0, color);
            list.fill(Rect::new(mx + 8.0 * s, my + 2.0 * s, 3.0 * s, 10.0 * s), 1.0, color);
        }
        Mark::Opens => {
            let size = 20.0 * SCALE * s;
            let chevron = TextStyle { size, weight: 300, color: style.ink.alpha(style.dim * 0.75 * fade) };
            fonts.draw(list, "\u{203a}", mx + 4.0 * s, at.cy + size * BASELINE_SHIFT - 1.0, chevron);
        }
        Mark::Checked => {
            // A 9-pixel dot in the accent with its glow about it.
            let d = (9.0 * SCALE * s).round();
            let (cx, cy) = (mx + mark - d / 2.0, at.cy);
            list.disc(cx, cy, d * 1.4, style.accent.alpha(0.45 * fade));
            list.fill(Rect::new((cx - d / 2.0).round(), (cy - d / 2.0).round(), d, d), d / 2.0, style.accent.fade(fade));
        }
        Mark::Unchecked | Mark::Ticked | Mark::Unticked => {}
    }
    if !matches!(row.mark, Mark::None | Mark::Unchecked | Mark::Ticked | Mark::Unticked) {
        right -= MARK_SIZE + 8.0 * SCALE;
    }
    if row.endless {
        // Two rings side by side, in the value's color.
        let r = (4.2 * SCALE * s).max(2.5);
        let ink = style.ink.alpha(style.dim * fade);
        let cx = x(right) - 2.0 * r;
        for dx in [-r, r] {
            list.stroke(Rect::new(cx + dx - r, at.cy - r, 2.0 * r, 2.0 * r), r, 1.4, ink);
        }
        right -= 4.0 * r / s + 8.0 * SCALE;
    }
    if let Some(id) = row.trail_picture {
        // 30 across in CR300's row.
        let size = (30.0 * SCALE * s).round();
        list.image(Rect::new((x(right) - size).round(), (at.cy - size / 2.0).round(), size, size), id, fade * dim);
        right -= 30.0 * SCALE + 8.0 * SCALE;
    }
    if !row.value.is_empty() && !row.note.is_empty() {
        // Two lines at the end: the value, and the note in the accent.
        let value = TextStyle { size: 13.5 * SCALE * s, weight: 400, color: style.ink.alpha(style.dim * fade) };
        let note = TextStyle { color: style.accent.fade(fade), ..value };
        let line = value.size * 1.15;
        let top = at.cy - line;
        let text = fonts.fit(row.value, value, 180.0 * SCALE * s);
        let w1 = fonts.draw_right(list, &text, x(right), top + line / 2.0 + value.size * BASELINE_SHIFT, value);
        let text = fonts.fit(row.note, note, 160.0 * SCALE * s);
        let base = top + line + line / 2.0 + note.size * BASELINE_SHIFT;
        let mut w2 = fonts.draw_right(list, &text, x(right), base, note);
        if row.note_glyph {
            if let Some(index) = crate::row_glyph::find("Update", crate::row_glyph::LIST) {
                // 13 across, the glyph being 22 of its picture's 40.
                let g = 13.0 * SCALE * s;
                let side = (g * 40.0 / 22.0).round();
                let cx = x(right) - w2 - 4.0 * SCALE * s - g / 2.0;
                list.image(Rect::new((cx - side / 2.0).round(), (top + line * 1.5 - side / 2.0).round(), side, side), crate::row_glyph::id(index, true), fade);
                w2 += g + 4.0 * SCALE * s;
            }
        }
        right -= w1.max(w2) / s + 8.0 * SCALE;
    } else if !row.value.is_empty() {
        let value = TextStyle { size: TRAIL * s, weight: 400, color: if row.lit { style.accent.fade(fade) } else { style.ink.alpha(style.dim * fade) } };
        let text = fonts.fit(row.value, value, 180.0 * SCALE * s);
        let w = fonts.draw_right(list, &text, x(right), at.cy + value.size * BASELINE_SHIFT, value);
        right -= w / s + 8.0 * SCALE;
    }

    // CR300's bar: a thin track, the accent to the level, the ink's round
    // head there, ringed in the accent while the wheel has hold of it.
    if let Some(level) = row.bar {
        let name_w = ((right - left) * 0.42).round();
        let (l, r) = (x(left + name_w + 8.0 * SCALE), x(right));
        if r > l {
            let level = level.clamp(0.0, 1.0);
            let track = (4.0 * SCALE * s).max(2.0);
            list.fill(Rect::new(l, at.cy - track / 2.0, r - l, track), track / 2.0, style.ink.alpha(0.18 * fade * dim));
            let head = l + (r - l) * level;
            list.fill(Rect::new(l, at.cy - track / 2.0, head - l, track), track / 2.0, style.accent.fade(fade * dim));
            let radius = 8.0 * SCALE * s;
            if row.held {
                list.disc(head, at.cy, radius + 5.0 * SCALE * s, style.accent.alpha(0.45 * fade));
            }
            list.disc(head, at.cy, radius, style.ink.alpha(fade * dim));
        }
        right = left + name_w;
    }

    let max = ((right - left) * s).max(0.0);
    let title_line = title.size * if row.carry { 1.08 } else { 1.16 };
    let detail_line = detail.size * if row.carry { 1.08 } else { 1.2 };
    let has_detail = !row.detail.is_empty();
    let block = if has_detail { title_line + detail_line } else { title_line };
    let top = at.cy - block / 2.0;

    // A title too long for its row, with nothing under it, is drawn a little
    // smaller, on two lines if it takes them. Where it breaks is worked out for the row as it is on
    // the line, so that it stays the same as the row goes by.
    let here = TextStyle { size: TITLE, weight: 540, ..title };
    if !has_detail && !row.carry && fonts.width(row.title, here) > right - left {
        let (size, lines) = long_title(fonts, row.title, here, right - left);
        let small = TextStyle { size: size * s, ..title };
        let step = small.size * 1.14;
        let top = at.cy - step * lines.len() as f32 / 2.0;
        for (n, line) in lines.iter().enumerate() {
            let text = fonts.fit(line, small, max + 1.0);
            fonts.draw(list, &text, x(left), top + step * (n as f32 + 0.5) + small.size * BASELINE_SHIFT, small);
        }
        return;
    }
    let text = fonts.fit(row.title, title, max);
    fonts.draw(list, &text, x(left), top + title_line / 2.0 + title.size * BASELINE_SHIFT, title);
    if has_detail {
        let text = fonts.fit(row.detail, detail, max);
        fonts.draw(list, &text, x(left), top + title_line + detail_line / 2.0 + detail.size * BASELINE_SHIFT, detail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_is_of_more_ground_toward_its_rim() {
        let style = crate::style::ALL.iter().find(|s| s.glass > 0.0 && s.rim.is_none()).unwrap();
        let pane = pane(style);
        let side = pane_side() as usize;
        let mut kinds = [0; 3];
        for (i, px) in pane.rgba.chunks_exact(4).enumerate() {
            let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5 - side as f32 / 2.0);
            let d = RAIL_R - ((x - RAIL_R).powi(2) + y * y).sqrt();
            let more = 0.3 * (1.0 - d / (46.0 * SCALE)).clamp(0.0, 1.0);
            let want = (1.0 - (1.0 - style.glass) * (1.0 - more)) * (d + 0.5).clamp(0.0, 1.0);
            assert!((px[3] as f32 - want * 255.0).abs() <= 0.51, "{x} {y}: {} for {}", px[3], want * 255.0);
            kinds[if d <= -0.5 { 0 } else if more > 0.0 { 1 } else { 2 }] += 1;
        }
        assert!(kinds.iter().all(|n| *n > 1000), "{kinds:?}");
    }

    #[test]
    fn the_pane_over_a_still_picture_has_a_line_for_a_rim() {
        let (mut lined, mut plain) = (0, 0);
        for style in crate::style::ALL.iter().filter(|s| s.glass > 0.0) {
            let pane = pane(style);
            let side = pane_side() as usize;
            // Level with the wheel, the line is most of the first pixel, and
            // none of the next.
            let at = |i: usize| <[u8; 4]>::try_from(&pane.rgba[(side * side / 2 + i) * 4..][..4]).unwrap();
            let c = [style.ground_bottom.r, style.ground_bottom.g, style.ground_bottom.b].map(|v| v * 255.0);
            let off = |px: [u8; 4]| px.iter().zip(c).map(|(a, b)| (*a as f32 - b).abs()).fold(0.0, f32::max);
            assert!(off(at(1)) <= 0.51, "{}", style.id);
            match style.rim {
                Some(rim) => {
                    let share = rim.a * 0.8;
                    let toward = [rim.r, rim.g, rim.b].iter().zip(c).map(|(rim, c)| (rim * 255.0 - c).abs()).fold(0.0, f32::max);
                    assert!(off(at(0)) > toward * share * 0.95, "{}: {} of {}", style.id, off(at(0)), toward);
                    assert!(at(0)[3] > at(1)[3], "{}", style.id);
                    lined += 1;
                }
                None => {
                    assert!(off(at(0)) <= 0.51, "{}", style.id);
                    plain += 1;
                }
            }
        }
        // The other style that moves is Pocket's own, and has no pane.
        assert_eq!((lined, plain), (75, 99));
    }

    #[test]
    fn the_bars_rise_and_fall_over_900_ms_each_a_third_ahead() {
        let at = |t: f32| playing_bars(t);
        assert!((at(0.0)[0] - 0.3).abs() < 1e-3);
        assert!((at(0.45)[0] - 1.0).abs() < 1e-3);
        assert!((at(0.9)[0] - 0.3).abs() < 1e-3);
        assert!((at(0.0)[1] - at(0.3)[0]).abs() < 1e-4);
    }

    #[test]
    fn the_rows_that_add_to_favorites_and_playlists_fit_in_every_language() {
        use crate::strings::{text, Key, LOCALES};
        let mut fonts = Fonts::new();
        let style = TextStyle { size: TITLE, weight: 540, color: crate::color::Color::WHITE };
        // Beside a list's left column, with a glyph before it and a chevron
        // after it.
        let width = 480.0 - 187.0 - LEFT_PAD - RIGHT_PAD - ART - GAP - MARK_SIZE - 8.0 * SCALE;
        for locale in 0..LOCALES.len() {
            for key in [
                Key::RemoveFavorite,
                Key::AddStationFavorite,
                Key::AddAlbumFavorite,
                Key::AddBookFavorite,
                Key::AddEpisodeFavorite,
                Key::AddSongFavorite,
                Key::AddSongPlaylist,
                Key::AddAlbumPlaylist,
                Key::AddEpisodePlaylist,
                Key::AddMyStations,
                Key::AddMyShows,
            ] {
                let title = text(locale, key);
                let (_, lines) = long_title(&mut fonts, title, style, width);
                assert!(!lines.iter().any(|line| line.ends_with('\u{2026}')), "{} {title}: {lines:?}", LOCALES[locale]);
            }
        }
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
        while drum.tick(1.0 / 60.0) {
            frames += 1;
            assert!(frames < 60, "still moving after two seconds");
        }
        assert_eq!(drum.position, 2.0);
        // 0.3 of what is left a frame: about seventeen frames for two rows.
        assert!((14..=20).contains(&frames), "{frames} frames");
    }

    #[test]
    fn only_rows_near_the_focus_are_visible() {
        let drum = Drum::new(500);
        let range = drum.visible(1000);
        assert!(range.contains(&500) && range.len() < 20);
        assert_eq!(Drum::new(0).visible(3), 0..3);
    }
}
