// SPDX-License-Identifier: AGPL-3.0-only

//! Typing with a wheel, on CR300's keyboard: three rows of keys, wider
//! ones for shift and backspace at the ends of the third, and under them
//! a bar of four (back, the figures, the space, and the key that
//! finishes). The wheel walks the keys in reading order, OK presses the
//! one it is on, and OK held on a letter brings up its capital and its
//! accented forms over it.

use crate::draw::{DrawList, Rect};
use crate::drum::BASELINE_SHIFT;
use crate::list::{Tells, HEADING_H, STATUS_H};
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

const LETTERS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const FIGURES: [&str; 3] = ["1234567890", "-/:;()&@\"", ".,?!'#+"];
/// More figures behind the shift key: what a share's path or a password
/// may need.
const SIGNS: [&str; 3] = ["[]{}%^*=_\\", "|~<>$`@\"", ".,?!'#+"];

/// The accented forms of a letter, offered with its capital when OK is
/// held on it.
const ACCENTS: [(char, &str); 9] = [
    ('a', "\u{e0}\u{e1}\u{e2}\u{e4}\u{e3}\u{e5}\u{e6}"),
    ('c', "\u{e7}"),
    ('e', "\u{e8}\u{e9}\u{ea}\u{eb}"),
    ('i', "\u{ec}\u{ed}\u{ee}\u{ef}"),
    ('n', "\u{f1}"),
    ('o', "\u{f2}\u{f3}\u{f4}\u{f6}\u{f5}\u{f8}\u{153}"),
    ('u', "\u{f9}\u{fa}\u{fb}\u{fc}"),
    ('y', "\u{fd}\u{ff}"),
    ('s', "\u{df}"),
];

/// A row of keys, and the gaps between them.
const ROW_H: f32 = 40.0;
const GAP: f32 = 4.0;
const SIDE_PAD: f32 = 6.0;
/// The bar's keys, in tenths of the screen's width.
const BAR: [f32; 4] = [1.5, 2.0, 4.5, 2.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    Char(char),
    Shift,
    Erase,
    /// The bar's first key: leave, keeping nothing.
    Back,
    /// Letters to figures, and back.
    Figures,
    Space,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// The text is finished.
    Done,
    /// Leave, keeping nothing.
    Leave,
}

/// What the typed text is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    WifiPassword,
    /// The name of a network that does not announce itself, then its
    /// password, which is empty for an open network.
    WifiName,
    HiddenPassword,
    QueueName,
    Search,
    /// A room's name, or its line-in's.
    RoomName,
    LineInName,
    /// A share's path, its user name, and its password, one after another.
    SharePath,
    ShareUser,
    SharePass,
    /// The name of the scene being edited.
    SceneName,
    /// The name of a game of Doom being saved.
    DoomName,
    /// A postcode for local radio.
    RadioZip,
    /// The Sonos account's email, then its password.
    AccountEmail,
    AccountPass,
    /// A new name for a favorite or a playlist.
    LibName,
    /// The name of a new playlist the Info item goes into.
    PlaylistName,
}

impl Purpose {
    /// Who has to hear of what is typed, once it is done.
    pub fn tells(self) -> Tells {
        match self {
            Purpose::QueueName => Tells::Room,
            Purpose::RoomName | Purpose::LineInName | Purpose::SharePass | Purpose::RadioZip | Purpose::AccountPass | Purpose::LibName | Purpose::PlaylistName => Tells::Speakers,
            Purpose::WifiPassword | Purpose::WifiName | Purpose::HiddenPassword | Purpose::DoomName | Purpose::Search | Purpose::SharePath | Purpose::ShareUser | Purpose::SceneName | Purpose::AccountEmail => Tells::Nobody,
        }
    }

    /// It is the player's own: a network's, or a saved game's.
    pub fn of_player(self) -> bool {
        matches!(self, Purpose::WifiPassword | Purpose::WifiName | Purpose::HiddenPassword | Purpose::DoomName)
    }
}

pub struct EntryScreen {
    pub purpose: Purpose,
    pub title: String,
    pub label: String,
    pub text: String,
    pub limit: usize,
    shift: bool,
    figures: bool,
    focus: usize,
    /// The capital and accented forms of a letter, over it, and the one
    /// the wheel is on.
    hover: Option<(Vec<char>, usize)>,
    done_word: String,
    space_word: String,
}

/// A letter's capital, then its accented forms and theirs.
fn forms(letter: char) -> Vec<char> {
    let upper = |c: char| {
        let mut u = c.to_uppercase();
        match (u.next(), u.next()) {
            (Some(one), None) if one != c => Some(one),
            _ => None,
        }
    };
    let mut out: Vec<char> = upper(letter).into_iter().collect();
    if let Some((_, accents)) = ACCENTS.iter().find(|(l, _)| *l == letter) {
        out.extend(accents.chars());
        out.extend(accents.chars().filter_map(upper));
    }
    out
}

impl EntryScreen {
    pub fn new(title: String, label: String, done_word: &str, space_word: &str, limit: usize) -> EntryScreen {
        EntryScreen {
            purpose: Purpose::WifiPassword,
            title,
            label,
            text: String::new(),
            limit,
            shift: false,
            figures: false,
            focus: 0,
            hover: None,
            done_word: done_word.to_owned(),
            space_word: space_word.to_owned(),
        }
    }

    fn rows(&self) -> [&'static str; 3] {
        match (self.figures, self.shift) {
            (false, _) => LETTERS,
            (true, false) => FIGURES,
            (true, true) => SIGNS,
        }
    }

    /// Every key in the order the wheel walks them.
    fn cells(&self) -> Vec<Cell> {
        let rows = self.rows();
        let mut cells: Vec<Cell> = rows[0].chars().chain(rows[1].chars()).map(Cell::Char).collect();
        cells.push(Cell::Shift);
        cells.extend(rows[2].chars().map(Cell::Char));
        cells.push(Cell::Erase);
        cells.extend([Cell::Back, Cell::Figures, Cell::Space, Cell::Done]);
        cells
    }

    /// Start on the figures, for something typed in numbers.
    pub fn start_on_figures(&mut self) {
        self.figures = true;
        self.focus = 0;
    }

    pub fn focused(&self) -> Cell {
        let cells = self.cells();
        cells[self.focus.min(cells.len() - 1)]
    }

    /// The forms over a held letter, and the one the wheel is on.
    pub fn hover(&self) -> Option<(&[char], usize)> {
        self.hover.as_ref().map(|(f, at)| (f.as_slice(), *at))
    }

    /// Whether the key that finishes can be pressed: a share's user name or
    /// password may finish empty; a name or a search may not (CR300's Done
    /// is off while its first field is empty).
    pub fn can_finish(&self) -> bool {
        if self.text.chars().count() < self.shortest() {
            return false;
        }
        if self.purpose == Purpose::HiddenPassword {
            return self.text.is_empty() || self.text.chars().count() >= 8;
        }
        // A network's name is at most 32 bytes.
        if self.purpose == Purpose::WifiName && self.text.len() > 32 {
            return false;
        }
        matches!(self.purpose, Purpose::ShareUser | Purpose::SharePass) || !self.text.trim().is_empty()
    }

    /// The fewest characters Done takes: a WPA password has 8 or more.
    fn shortest(&self) -> usize {
        if self.purpose == Purpose::WifiPassword { 8 } else { 0 }
    }

    fn secret(&self) -> bool {
        matches!(self.purpose, Purpose::SharePass | Purpose::WifiPassword | Purpose::HiddenPassword | Purpose::AccountPass)
    }

    /// Walk the keys; at the ends, round to the other end. Over a held
    /// letter the wheel walks its forms instead.
    pub fn turn(&mut self, steps: i32) {
        if let Some((forms, at)) = &mut self.hover {
            *at = (*at as i32 + steps).clamp(0, forms.len() as i32 - 1) as usize;
            return;
        }
        // A step at a time, passing over a Done that cannot be pressed.
        let cells = self.cells();
        let n = cells.len() as i32;
        let way = steps.signum();
        for _ in 0..steps.abs() {
            self.focus = (self.focus as i32 + way).rem_euclid(n) as usize;
            if cells[self.focus] == Cell::Done && !self.can_finish() {
                self.focus = (self.focus as i32 + way).rem_euclid(n) as usize;
            }
        }
    }

    /// Which key the wheel is on, or which of a letter's forms.
    pub fn turned_to(&self) -> i64 {
        self.hover.as_ref().map_or(self.focus as i64, |(_, at)| -1 - *at as i64)
    }

    /// Go to the first key of the next row, or of this or the last one.
    pub fn skip(&mut self, forward: bool) {
        if self.hover.is_some() {
            return;
        }
        let rows = self.rows();
        let a = rows[0].len();
        let b = a + rows[1].len();
        let c = b + 1 + rows[2].len() + 1;
        let starts = [0, a, b, c];
        let at = starts.iter().rposition(|s| *s <= self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % starts.len() } else if self.focus > starts[at] { at } else { (at + starts.len() - 1) % starts.len() };
        self.focus = starts[next];
    }

    fn put(&mut self, c: char) {
        if self.text.chars().count() < self.limit {
            self.text.push(c);
        }
    }

    pub fn select(&mut self) -> Outcome {
        if let Some((forms, at)) = self.hover.take() {
            self.put(forms[at]);
            self.shift = false;
            return Outcome::None;
        }
        match self.focused() {
            Cell::Char(c) => {
                let c = if self.shift && !self.figures { c.to_uppercase().next().unwrap_or(c) } else { c };
                self.put(c);
                if !self.figures {
                    self.shift = false;
                }
            }
            Cell::Shift => self.shift = !self.shift,
            Cell::Erase => {
                self.text.pop();
            }
            Cell::Back => return Outcome::Leave,
            Cell::Figures => {
                self.figures = !self.figures;
                self.shift = false;
                // The wheel stays on the key it pressed.
                self.focus = self.cells().iter().position(|c| *c == Cell::Figures).unwrap_or(0);
            }
            Cell::Space => self.put(' '),
            Cell::Done if self.can_finish() => return Outcome::Done,
            Cell::Done => {}
        }
        Outcome::None
    }

    /// OK held: on a letter, its capital and accented forms come up over
    /// it. True if they did.
    pub fn hold(&mut self) -> bool {
        if self.hover.is_some() || self.figures {
            return false;
        }
        let Cell::Char(c) = self.focused() else { return false };
        let forms = forms(c);
        if forms.is_empty() {
            return false;
        }
        self.hover = Some((forms, 0));
        true
    }

    /// Back puts away a letter's forms; otherwise it leaves, keeping
    /// nothing, as the bar's back key does.
    pub fn back(&mut self) -> Outcome {
        if self.hover.take().is_some() {
            return Outcome::None;
        }
        Outcome::Leave
    }

    pub fn moving(&self) -> bool {
        false
    }

    pub fn tick(&mut self, _dt: f32) -> bool {
        false
    }

    /// Where each key is on a screen `w` by `h`, in the wheel's order.
    fn layout(&self, w: f32, h: f32) -> Vec<(Cell, Rect)> {
        let rows = self.rows();
        let unit = (w - SIDE_PAD * 2.0) / 10.0;
        let top = h - SIDE_PAD - 4.0 * ROW_H - 3.0 * GAP;
        let mut out = Vec::new();
        let row_y = |r: usize| top + r as f32 * (ROW_H + GAP);
        let key = |x: f32, y: f32, units: f32| Rect::new((x + GAP / 2.0).round(), y.round(), (units * unit - GAP).round(), ROW_H);
        for (r, keys) in rows.iter().take(2).enumerate() {
            let n = keys.chars().count() as f32;
            let x0 = SIDE_PAD + (10.0 - n) * unit / 2.0;
            for (i, c) in keys.chars().enumerate() {
                out.push((Cell::Char(c), key(x0 + i as f32 * unit, row_y(r), 1.0)));
            }
        }
        let n = rows[2].chars().count() as f32;
        let wide = (10.0 - n) / 2.0;
        out.push((Cell::Shift, key(SIDE_PAD, row_y(2), wide)));
        for (i, c) in rows[2].chars().enumerate() {
            out.push((Cell::Char(c), key(SIDE_PAD + (wide + i as f32) * unit, row_y(2), 1.0)));
        }
        out.push((Cell::Erase, key(SIDE_PAD + (wide + n) * unit, row_y(2), wide)));
        let mut x = SIDE_PAD;
        for (cell, units) in [Cell::Back, Cell::Figures, Cell::Space, Cell::Done].into_iter().zip(BAR) {
            out.push((cell, key(x, row_y(3), units)));
            x += units * unit;
        }
        out
    }

    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, w: f32, h: f32) {
        let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
        let title = fonts.fit(&self.title, heading, w - 30.0);
        fonts.draw(list, &title, 14.0, STATUS_H + HEADING_H / 2.0 + 19.0 * BASELINE_SHIFT, heading);

        // The line typed on: what is wanted, faint, until something is
        // typed; a password a dot a letter.
        let field = Rect::new(14.0, STATUS_H + HEADING_H + 4.0, w - 28.0, 40.0);
        list.fill(field, 6.0, style.ink.alpha(0.07));
        list.stroke(field, 6.0, 1.0, style.accent.alpha(0.6));
        let typed = TextStyle { size: 20.0, weight: 400, color: style.ink };
        let baseline = field.y + 27.0;
        if self.text.is_empty() {
            list.fill(Rect::new(field.x + 12.0, field.y + 9.0, 2.0, 22.0), 1.0, style.accent);
            let hint = TextStyle { size: 17.0, weight: 400, color: style.ink.alpha(0.45) };
            let line = fonts.fit(&self.label, hint, field.w - 32.0);
            fonts.draw(list, &line, field.x + 18.0, baseline, hint);
        } else {
            let masked: String;
            let mut shown = self.text.as_str();
            if self.secret() {
                masked = "\u{2022}".repeat(self.text.chars().count());
                shown = masked.as_str();
            }
            // Show the end of a text too long for the line.
            // Room at the line's end for how many have been typed of the
            // fewest it takes, until there are enough.
            let short = self.text.chars().count() < self.shortest();
            let count = format!("{}/{}", self.text.chars().count(), self.shortest());
            let count_style = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(0.5) };
            let room = if short { fonts.width(&count, count_style) + 14.0 } else { 0.0 };
            while fonts.width(shown, typed) > field.w - 30.0 - room {
                let mut chars = shown.chars();
                chars.next();
                shown = chars.as_str();
            }
            let text_w = fonts.draw(list, shown, field.x + 12.0, baseline, typed);
            list.fill(Rect::new(field.x + 13.0 + text_w, field.y + 9.0, 2.0, 22.0), 1.0, style.accent);
            if short {
                fonts.draw_right(list, &count, field.x + field.w - 12.0, baseline - 2.0, count_style);
            }
        }

        let keys = self.layout(w, h);
        let focus = self.focus.min(keys.len() - 1);
        for (i, (cell, rect)) in keys.iter().enumerate() {
            let on = i == focus && self.hover.is_none();
            let lit = matches!(cell, Cell::Shift) && self.shift;
            let dead = *cell == Cell::Done && !self.can_finish();
            let ground = if on {
                style.accent
            } else if *cell == Cell::Done && !dead {
                style.accent.alpha(0.45)
            } else {
                style.ink.alpha(if lit { 0.3 } else { 0.1 })
            };
            list.fill(*rect, 6.0, ground);
            let ink = if on { on_accent(style) } else { style.ink.alpha(if dead { 0.35 } else { 0.92 }) };
            let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            match cell {
                Cell::Char(c) => {
                    let c = if self.shift && !self.figures { c.to_uppercase().next().unwrap_or(*c) } else { *c };
                    let text = TextStyle { size: 21.0, weight: if on { 560 } else { 400 }, color: ink };
                    fonts.draw_centered(list, &c.to_string(), cx, cy + 21.0 * 0.34, text);
                }
                Cell::Shift => arrow_up(list, cx, cy, ink),
                Cell::Erase => {
                    let text = TextStyle { size: 30.0, weight: 400, color: ink };
                    fonts.draw_centered(list, "\u{2039}", cx, cy + 30.0 * 0.3, text);
                }
                Cell::Back => arrow_left(list, cx, cy, ink),
                Cell::Figures => {
                    let text = TextStyle { size: 15.0, weight: 500, color: ink };
                    fonts.draw_centered(list, if self.figures { "ABC" } else { ".?123" }, cx, cy + 15.0 * 0.34, text);
                }
                Cell::Space => {
                    let text = TextStyle { size: 15.0, weight: 400, color: ink };
                    fonts.draw_centered(list, &self.space_word, cx, cy + 15.0 * 0.34, text);
                }
                Cell::Done if self.purpose == Purpose::Search => magnifier(list, cx, cy, ink),
                Cell::Done => {
                    let text = TextStyle { size: 16.0, weight: 560, color: ink };
                    let word = fonts.fit(&self.done_word, text, rect.w - 8.0);
                    fonts.draw_centered(list, &word, cx, cy + 16.0 * 0.34, text);
                }
            }
        }

        // A held letter's forms, in a row over its key.
        if let Some((forms, at)) = &self.hover {
            let (_, key) = keys[focus];
            let cell_w = 34.0;
            let panel_w = forms.len() as f32 * cell_w + 8.0;
            let x = (key.x + key.w / 2.0 - panel_w / 2.0).clamp(4.0, w - 4.0 - panel_w);
            let panel = Rect::new(x.round(), (key.y - ROW_H - 14.0).round(), panel_w.round(), ROW_H + 8.0);
            list.fill(Rect::new(panel.x - 1.0, panel.y - 1.0, panel.w + 2.0, panel.h + 2.0), 9.0, style.ink.alpha(0.25));
            list.fill(panel, 8.0, style.ground_bottom);
            for (i, c) in forms.iter().enumerate() {
                let cell = Rect::new(panel.x + 4.0 + i as f32 * cell_w, panel.y + 4.0, cell_w, ROW_H);
                let on = i == *at;
                if on {
                    list.fill(cell, 6.0, style.accent);
                }
                let text = TextStyle { size: 21.0, weight: if on { 560 } else { 400 }, color: if on { on_accent(style) } else { style.ink } };
                fonts.draw_centered(list, &c.to_string(), cell.x + cell_w / 2.0, cell.y + ROW_H / 2.0 + 21.0 * 0.34, text);
            }
        }
    }
}

/// Black or white, whichever reads better on the style's highlight.
fn on_accent(style: &Style) -> crate::color::Color {
    use crate::color::Color;
    if crate::style::contrast(Color::BLACK, style.accent) >= crate::style::contrast(Color::WHITE, style.accent) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// The shift key's arrow: a head over a stem, its head laid down a line
/// of pixels at a time.
fn arrow_up(list: &mut DrawList, cx: f32, cy: f32, color: crate::color::Color) {
    let tall = 10;
    for n in 0..tall {
        let wide = 18.0 * (n as f32 + 1.0) / tall as f32;
        list.fill(Rect::new((cx - wide / 2.0).round(), cy - 10.0 + n as f32, wide.round().max(1.0), 1.0), 0.0, color);
    }
    list.fill(Rect::new((cx - 4.0).round(), cy, 8.0, 9.0), 0.0, color);
}

/// The back key's arrow: a head pointing left, and its shaft.
fn arrow_left(list: &mut DrawList, cx: f32, cy: f32, color: crate::color::Color) {
    let tall = 10;
    for n in 0..tall {
        let high = 18.0 * (n as f32 + 1.0) / tall as f32;
        list.fill(Rect::new(cx - 12.0 + n as f32, (cy - high / 2.0).round(), 1.0, high.round()), 0.0, color);
    }
    list.fill(Rect::new(cx - 2.0, (cy - 4.0).round(), 14.0, 8.0), 0.0, color);
}

/// A looking glass, for the key that searches.
fn magnifier(list: &mut DrawList, cx: f32, cy: f32, color: crate::color::Color) {
    list.stroke(Rect::new(cx - 10.0, cy - 10.0, 15.0, 15.0), 7.5, 2.5, color);
    for n in 0..6 {
        let d = n as f32 * 1.4;
        list.disc(cx + 4.0 + d, cy + 4.0 + d, 1.6, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> EntryScreen {
        EntryScreen::new("Net".into(), "Password".into(), "Done", "space", 63)
    }

    #[test]
    fn letters_are_typed_shifted_and_erased() {
        let mut e = entry();
        assert_eq!(e.focused(), Cell::Char('q'));
        e.select();
        e.turn(2);
        e.select();
        assert_eq!(e.text, "qe");
        // Shift makes the next letter a capital, and only that one.
        e.turn(17);
        assert_eq!(e.focused(), Cell::Shift);
        e.select();
        e.turn(1);
        e.select();
        e.select();
        assert_eq!(e.text, "qeZz");
        e.turn(7);
        assert_eq!(e.focused(), Cell::Erase);
        e.select();
        assert_eq!(e.text, "qeZ");
        // Back leaves, keeping nothing.
        assert_eq!(e.back(), Outcome::Leave);
    }

    #[test]
    fn the_bar_switches_to_figures_types_a_space_and_finishes() {
        let mut e = entry();
        e.purpose = Purpose::RoomName;
        e.turn(-1);
        assert_eq!(e.focused(), Cell::Space, "nothing typed: Done is passed over");
        e.select();
        e.turn(-1);
        e.select();
        assert_eq!(e.focused(), Cell::Figures, "the wheel stays on the key it pressed");
        e.skip(true);
        assert_eq!(e.focused(), Cell::Char('1'));
        e.select();
        assert_eq!(e.text, " 1");
        e.turn(-1);
        assert_eq!(e.focused(), Cell::Done);
        assert_eq!(e.select(), Outcome::Done);
        e.turn(-3);
        assert_eq!(e.focused(), Cell::Back);
        assert_eq!(e.select(), Outcome::Leave);
    }

    #[test]
    fn a_wifi_password_finishes_only_at_eight_characters() {
        let mut e = entry();
        e.text = "1234567".into();
        assert!(!e.can_finish());
        e.turn(-1);
        assert_eq!(e.focused(), Cell::Space, "the wheel passes over a dim Done");
        e.turn(1);
        assert_eq!(e.focused(), Cell::Char('q'), "both ways");
        e.text.push('8');
        e.turn(-1);
        assert_eq!(e.focused(), Cell::Done);
        assert_eq!(e.select(), Outcome::Done);
    }

    #[test]
    fn ok_held_on_a_letter_offers_its_capital_and_accents() {
        let mut e = entry();
        e.turn(2);
        assert_eq!(e.focused(), Cell::Char('e'));
        assert!(e.hold());
        let (forms, at) = e.hover().unwrap();
        assert_eq!((forms[0], at), ('E', 0));
        assert!(forms.contains(&'\u{e9}') && forms.contains(&'\u{c9}'));
        e.turn(2);
        e.select();
        assert_eq!(e.text, "\u{e9}");
        assert!(e.hover().is_none());
        // Back puts the forms away and types nothing.
        e.hold();
        assert_eq!(e.back(), Outcome::None);
        assert_eq!(e.text, "\u{e9}");
    }

    #[test]
    fn text_stops_at_its_limit() {
        let mut e = EntryScreen::new(String::new(), String::new(), "Done", "space", 2);
        for _ in 0..5 {
            e.select();
        }
        assert_eq!(e.text, "qq");
    }
}
