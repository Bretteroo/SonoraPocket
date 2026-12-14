// SPDX-License-Identifier: AGPL-3.0-only

//! Typing with a wheel: a strip of characters turns under a fixed mark,
//! and Select takes the one in the middle.

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::list::{HEADING_H, STATUS_H};
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = " !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
/// Cells shown either side of the middle one.
const SIDE: i32 = 5;
const CELL: f32 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Done,
    Delete,
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// The text is finished.
    Done,
    /// Back was pressed on empty text.
    Leave,
}

/// What the typed text is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    WifiPassword,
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
}

pub struct EntryScreen {
    pub purpose: Purpose,
    pub title: String,
    pub label: String,
    pub text: String,
    pub limit: usize,
    cells: Vec<Cell>,
    /// Where each group of characters starts, for the skip keys.
    groups: Vec<usize>,
    focus: usize,
    position: f32,
    done_word: String,
    delete_word: String,
}

impl EntryScreen {
    pub fn new(title: String, label: String, done_word: &str, delete_word: &str, limit: usize) -> EntryScreen {
        let mut cells = vec![Cell::Done, Cell::Delete];
        let mut groups = vec![0];
        for set in [LOWER, UPPER, DIGITS, SYMBOLS] {
            groups.push(cells.len());
            cells.extend(set.chars().map(Cell::Char));
        }
        // Start on the first letter, with Done and Delete one turn back.
        EntryScreen { purpose: Purpose::WifiPassword, title, label, text: String::new(), limit, cells, groups, focus: 2, position: 2.0, done_word: done_word.to_owned(), delete_word: delete_word.to_owned() }
    }

    pub fn focused(&self) -> &Cell {
        &self.cells[self.focus]
    }

    /// Turn the strip. It goes around at the ends.
    pub fn turn(&mut self, steps: i32) {
        let n = self.cells.len() as i32;
        let target = (self.focus as i32 + steps).rem_euclid(n);
        // Keep the animation short across the wrap.
        if (target - self.focus as i32).abs() > 1 {
            self.position = target as f32 - steps.signum() as f32;
        }
        self.focus = target as usize;
    }

    /// Jump to the start of the next or previous group of characters.
    pub fn skip(&mut self, forward: bool) {
        let at = self.groups.iter().rposition(|g| *g <= self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % self.groups.len() } else if self.focus > self.groups[at] { at } else { (at + self.groups.len() - 1) % self.groups.len() };
        self.focus = self.groups[next];
        self.position = self.focus as f32;
    }

    pub fn select(&mut self) -> Outcome {
        match self.focused().clone() {
            Cell::Done => return Outcome::Done,
            Cell::Delete => {
                self.text.pop();
            }
            Cell::Char(c) => {
                if self.text.chars().count() < self.limit {
                    self.text.push(c);
                }
            }
        }
        Outcome::None
    }

    pub fn back(&mut self) -> Outcome {
        if self.text.pop().is_some() {
            Outcome::None
        } else {
            Outcome::Leave
        }
    }

    pub fn moving(&self) -> bool {
        (self.focus as f32 - self.position).abs() > 0.004
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let gap = self.focus as f32 - self.position;
        if gap.abs() <= 0.004 {
            self.position = self.focus as f32;
            return false;
        }
        self.position += gap * (1.0 - (-dt * 18.0).exp());
        true
    }

    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, w: f32, h: f32) {
        let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
        let title = fonts.fit(&self.title, heading, w - 32.0);
        fonts.draw(list, &title, 18.0, STATUS_H + 22.0, heading);

        // The text so far, in a field with a caret.
        let top = STATUS_H + HEADING_H + 16.0;
        let label = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(0.72) };
        fonts.draw(list, &self.label, 20.0, top, label);
        let field = Rect::new(18.0, top + 10.0, w - 36.0, 44.0);
        list.fill(field, 6.0, style.ink.alpha(0.07));
        list.stroke(field, 6.0, 1.0, style.ink.alpha(0.22));
        let typed = TextStyle { size: 20.0, weight: 400, color: style.ink };
        // Show the end of a text too long for the field.
        // A share's password is not shown as it is typed: a dot a letter,
        // the last one excepted.
        let masked: String;
        let mut shown = self.text.as_str();
        if self.purpose == Purpose::SharePass {
            let n = self.text.chars().count();
            masked = self.text.chars().enumerate().map(|(i, c)| if i + 1 < n { '\u{2022}' } else { c }).collect();
            shown = masked.as_str();
        }
        while fonts.width(shown, typed) > field.w - 28.0 {
            let mut chars = shown.chars();
            chars.next();
            shown = chars.as_str();
        }
        let text_w = fonts.draw(list, shown, field.x + 12.0, field.y + 29.0, typed);
        list.fill(Rect::new(field.x + 13.0 + text_w, field.y + 10.0, 2.0, 24.0), 1.0, style.accent);

        // The strip.
        let cy = h - 84.0;
        let cx = w / 2.0;
        list.fill(Rect::new(0.0, cy - 30.0, w, 60.0), 0.0, style.ink.alpha(if style.light { 0.06 } else { 0.0 }));
        list.fill(Rect::new(0.0, cy - 30.0, w, 60.0), 0.0, Color::BLACK.alpha(if style.light { 0.0 } else { 0.25 }));
        list.fill(Rect::new(0.0, cy - 30.0, w, 1.0), 0.0, style.accent.alpha(0.3));
        list.fill(Rect::new(0.0, cy + 30.0, w, 1.0), 0.0, style.accent.alpha(0.3));
        let n = self.cells.len() as i32;
        let base = self.position.round() as i32;
        // Word cells are wider than letters: lay the strip out from the
        // middle by each cell's own width.
        let width_of = |fonts: &mut Fonts, cell: &Cell| match cell {
            Cell::Char(_) => CELL,
            Cell::Done => fonts.width(&self.done_word, TextStyle { size: 18.0, weight: 500, color: style.ink }) + 28.0,
            Cell::Delete => fonts.width(&self.delete_word, TextStyle { size: 18.0, weight: 500, color: style.ink }) + 28.0,
        };
        let shift = self.position - base as f32;
        let mut centers: Vec<(i32, f32)> = vec![(base, 0.0)];
        let mut x = width_of(fonts, &self.cells[base.rem_euclid(n) as usize]) / 2.0;
        for k in 1..=SIDE {
            let cell_w = width_of(fonts, &self.cells[(base + k).rem_euclid(n) as usize]);
            centers.push((base + k, x + cell_w / 2.0));
            x += cell_w;
        }
        let mut x = -width_of(fonts, &self.cells[base.rem_euclid(n) as usize]) / 2.0;
        for k in 1..=SIDE {
            let cell_w = width_of(fonts, &self.cells[(base - k).rem_euclid(n) as usize]);
            centers.push((base - k, x - cell_w / 2.0));
            x -= cell_w;
        }
        let slide = shift * CELL;
        for (index, offset) in centers {
            let cell = &self.cells[index.rem_euclid(n) as usize];
            let center = cx + offset - slide;
            let near = 1.0 - ((center - cx).abs() / (w / 2.0)).min(1.0);
            let focused = index.rem_euclid(n) as usize == self.focus;
            let word = match cell {
                Cell::Char(' ') => "\u{2423}".to_owned(),
                Cell::Char(c) => c.to_string(),
                Cell::Done => self.done_word.clone(),
                Cell::Delete => self.delete_word.clone(),
            };
            let is_word = !matches!(cell, Cell::Char(_));
            let size = if is_word { 18.0 } else if focused { 30.0 } else { 22.0 };
            let color = if focused { style.ink } else if is_word { style.accent.alpha(0.35 + 0.5 * near) } else { style.ink.alpha(0.25 + 0.5 * near) };
            let text = TextStyle { size, weight: if focused { 560 } else { 400 }, color };
            fonts.draw_centered(list, &word, center, cy + size * 0.34, text);
        }
        // The mark the strip turns under.
        list.fill(Rect::new(cx - 14.0, cy + 22.0, 28.0, 3.0), 1.5, style.accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> EntryScreen {
        EntryScreen::new("Net".into(), "Password".into(), "Done", "Delete", 63)
    }

    #[test]
    fn letters_are_taken_and_deleted() {
        let mut e = entry();
        assert_eq!(e.focused(), &Cell::Char('a'));
        e.select();
        e.turn(2);
        e.select();
        assert_eq!(e.text, "ac");
        assert_eq!(e.back(), Outcome::None);
        assert_eq!(e.text, "a");
        e.turn(-3);
        assert_eq!(e.focused(), &Cell::Delete);
        e.select();
        assert_eq!(e.text, "");
        assert_eq!(e.back(), Outcome::Leave);
        e.turn(-1);
        assert_eq!(e.select(), Outcome::Done);
    }

    #[test]
    fn the_skip_keys_move_between_groups_and_the_strip_goes_around() {
        let mut e = entry();
        e.skip(true);
        assert_eq!(e.focused(), &Cell::Char('A'));
        e.skip(true);
        assert_eq!(e.focused(), &Cell::Char('0'));
        e.turn(3);
        e.skip(false);
        assert_eq!(e.focused(), &Cell::Char('0'));
        e.skip(false);
        assert_eq!(e.focused(), &Cell::Char('A'));
        let mut e = entry();
        e.turn(-3);
        assert_eq!(e.focused(), &Cell::Char('~'));
    }

    #[test]
    fn text_stops_at_its_limit() {
        let mut e = EntryScreen::new(String::new(), String::new(), "Done", "Delete", 2);
        for _ in 0..5 {
            e.select();
        }
        assert_eq!(e.text, "aa");
    }
}
