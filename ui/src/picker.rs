// SPDX-License-Identifier: AGPL-3.0-only

//! A time or a date set with steppers on a page of its own, as CR300's
//! picker: a column for each part, a press going on from one to the next
//! and from the last to Done.

use crate::draw::{DrawList, Rect};
use crate::list::Tells;
use crate::style::Style;
use crate::drum::BASELINE_SHIFT;
use crate::text::{Fonts, TextStyle};

/// What the picker sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Hours and minutes, counted to twelve or to twenty-four.
    Time { twelve: bool },
    /// Month, day and year.
    Date,
}

/// Where the value goes once Done is pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickFor {
    Alarm,
    /// A system's daily index of its music library (household id).
    Index(String),
    /// A system's clock: its time, or its date (household id).
    SysTime(String),
    SysDate(String),
}

impl PickFor {
    /// Who has to hear of what is chosen.
    pub fn tells(&self) -> Tells {
        match self {
            // Of an alarm not saved yet.
            PickFor::Alarm => Tells::Nobody,
            PickFor::Index(_) | PickFor::SysTime(_) | PickFor::SysDate(_) => Tells::Speakers,
        }
    }
}

pub struct PickerScreen {
    pub title: String,
    pub pick: Pick,
    pub goes: PickFor,
    /// Hour and minute, or year, month and day.
    pub hour: u32,
    pub minute: u32,
    pub year: i64,
    pub month: u32,
    pub day: u32,
    /// The column the wheel turns; one past the last is Done.
    pub column: usize,
    pub done_word: String,
}

fn days_in(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn wrap(n: i64, lo: i64, hi: i64) -> i64 {
    if n > hi {
        lo
    } else if n < lo {
        hi
    } else {
        n
    }
}

impl PickerScreen {
    pub fn time(title: String, goes: PickFor, hhmm: &str, twelve: bool, done_word: String) -> PickerScreen {
        let (h, m) = hhmm.split_once(':').unwrap_or(("7", "0"));
        let hour = h.trim().parse::<u32>().map(|h| h % 24).unwrap_or(7);
        let minute = m.get(..2).unwrap_or(m).parse::<u32>().map(|m| m % 60).unwrap_or(0);
        PickerScreen { title, pick: Pick::Time { twelve }, goes, hour, minute, year: 2000, month: 1, day: 1, column: 0, done_word }
    }

    pub fn date(title: String, goes: PickFor, year: i64, month: u32, day: u32, done_word: String) -> PickerScreen {
        let year = year.clamp(2000, 2099);
        let month = month.clamp(1, 12);
        let day = day.clamp(1, days_in(year, month));
        PickerScreen { title, pick: Pick::Date, goes, hour: 0, minute: 0, year, month, day, column: 0, done_word }
    }

    pub fn columns(&self) -> usize {
        match self.pick {
            Pick::Time { twelve: false } => 2,
            _ => 3,
        }
    }

    pub fn on_done(&self) -> bool {
        self.column >= self.columns()
    }

    /// The value as the speakers write it: "HH:MM" or "YYYY-MM-DD".
    pub fn value(&self) -> String {
        match self.pick {
            Pick::Time { .. } => format!("{:02}:{:02}", self.hour, self.minute),
            Pick::Date => format!("{:04}-{:02}-{:02}", self.year, self.month, self.day),
        }
    }

    /// The press: on to the next column, and from the last to Done. True
    /// when Done was pressed.
    pub fn press(&mut self) -> bool {
        if self.on_done() {
            return true;
        }
        self.column += 1;
        false
    }

    /// The wheel: a step a notch on the column in hand, going round past
    /// either end (a year stops at its ends).
    pub fn step(&mut self, by: i64) {
        match (self.pick, self.column) {
            (Pick::Time { .. }, 0) => self.hour = wrap(self.hour as i64 + by, 0, 23) as u32,
            (Pick::Time { .. }, 1) => self.minute = wrap(self.minute as i64 + by, 0, 59) as u32,
            (Pick::Time { twelve: true }, 2) => self.hour = (self.hour + 12) % 24,
            (Pick::Date, 0) => {
                self.month = wrap(self.month as i64 + by, 1, 12) as u32;
                self.day = self.day.min(days_in(self.year, self.month));
            }
            (Pick::Date, 1) => self.day = wrap(self.day as i64 + by, 1, days_in(self.year, self.month) as i64) as u32,
            (Pick::Date, 2) => {
                self.year = (self.year + by).clamp(2000, 2099);
                self.day = self.day.min(days_in(self.year, self.month));
            }
            _ => {}
        }
    }

    /// What each column shows, and whether it is the small one.
    fn shown(&self) -> Vec<(String, bool)> {
        match self.pick {
            Pick::Time { twelve: true } => vec![(((self.hour + 11) % 12 + 1).to_string(), false), (format!("{:02}", self.minute), false), ((if self.hour < 12 { "AM" } else { "PM" }).to_owned(), true)],
            Pick::Time { twelve: false } => vec![(format!("{:02}", self.hour), false), (format!("{:02}", self.minute), false)],
            Pick::Date => vec![(format!("{:02}", self.month), false), (self.day.to_string(), false), (self.year.to_string(), true)],
        }
    }

    /// CR300's picker at 0.8: the columns 108 wide and 18 apart in the
    /// space right of the side panel, an arrow up and an arrow down round
    /// what is set, and Done under them.
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, top: f32, heading_h: f32, w: f32, h: f32) {
        let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
        let title = fonts.fit(&self.title, heading, w - 30.0);
        fonts.draw(list, &title, 14.0, top + heading_h / 2.0 + 19.0 * BASELINE_SHIFT, heading);

        let k = 0.8;
        let (col_w, gap) = (108.0 * k, 18.0 * k);
        let (key_w, key_h) = (64.0 * k, 44.0 * k);
        let (big, small) = (60.0 * k, 34.0 * k);
        let inner = 10.0 * k;
        let col_h = inner + key_h + inner + big + inner + key_h + inner;
        let done_h = 38.0 * k;
        let block = col_h + 22.0 * k + done_h;
        let area = (top + heading_h, h);
        let y0 = area.0 + ((area.1 - area.0) - block) / 2.0;
        let shown = self.shown();
        let n = shown.len() as f32;
        let x0 = (w - (n * col_w + (n - 1.0) * gap)) / 2.0;
        let edge = style.ink.alpha(0.28);
        for (i, (text, is_small)) in shown.iter().enumerate() {
            let x = x0 + i as f32 * (col_w + gap);
            let here = i == self.column;
            if here {
                list.fill(Rect::new(x, y0, col_w, col_h), 20.0 * k, style.ink.alpha(0.1));
            }
            let mid = x + col_w / 2.0;
            let arrow_color = if here { style.accent } else { style.ink };
            for (j, up) in [(0, true), (1, false)] {
                let ky = if j == 0 { y0 + inner } else { y0 + col_h - inner - key_h };
                let key = Rect::new(mid - key_w / 2.0, ky, key_w, key_h);
                list.fill(key, key_h / 2.0, edge);
                list.fill(Rect::new(key.x + 1.0, key.y + 1.0, key.w - 2.0, key.h - 2.0), key_h / 2.0 - 1.0, style.ground_bottom);
                // A triangle drawn as rows of thin bars: 18 by 12, at 0.8.
                let (tw, th) = (18.0 * k, 12.0 * k);
                let ty = ky + (key_h - th) / 2.0;
                let rows = th.ceil() as i32;
                for r in 0..rows {
                    let f = (r as f32 + 0.5) / th;
                    let span = if up { tw * f } else { tw * (1.0 - f) };
                    list.fill(Rect::new(mid - span / 2.0, ty + r as f32, span, 1.0), 0.0, arrow_color);
                }
            }
            let size = if *is_small { small } else { big };
            let face = TextStyle { size, weight: if *is_small { 300 } else { 200 }, color: style.ink };
            let cy = y0 + col_h / 2.0;
            fonts.draw_centered(list, text, mid, cy + size * BASELINE_SHIFT, face);
        }
        // Done, a chip under the columns, lit while it is in hand.
        let label = TextStyle { size: 15.0 * k, weight: 500, color: if self.on_done() { style.ground_bottom } else { style.ink } };
        let tw = fonts.width(&self.done_word, label);
        let chip = Rect::new(w / 2.0 - (tw + 56.0 * k) / 2.0, y0 + col_h + 22.0 * k, tw + 56.0 * k, done_h);
        if self.on_done() {
            list.fill(chip, done_h / 2.0, style.accent);
        } else {
            list.fill(chip, done_h / 2.0, style.ink.alpha(0.3));
            list.fill(Rect::new(chip.x + 1.0, chip.y + 1.0, chip.w - 2.0, chip.h - 2.0), done_h / 2.0 - 1.0, style.ground_bottom);
        }
        fonts.draw_centered(list, &self.done_word, w / 2.0, chip.y + done_h / 2.0 + label.size * BASELINE_SHIFT, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_steps_round_and_the_press_goes_on_to_done() {
        let mut p = PickerScreen::time("T".into(), PickFor::Alarm, "23:59", true, "Done".into());
        p.step(1);
        assert_eq!(p.value(), "00:59");
        p.press();
        p.step(1);
        assert_eq!(p.value(), "00:00");
        p.press();
        p.step(1);
        assert_eq!(p.value(), "12:00", "AM to PM");
        assert!(!p.press());
        assert!(p.on_done());
        assert!(p.press());
    }

    #[test]
    fn a_date_keeps_its_day_inside_the_month() {
        let mut p = PickerScreen::date("D".into(), PickFor::SysDate("h".into()), 2024, 1, 31, "Done".into());
        p.step(1);
        assert_eq!(p.value(), "2024-02-29");
        p.column = 2;
        p.step(1);
        assert_eq!(p.value(), "2025-02-28");
        p.step(200);
        assert_eq!(p.year, 2099, "a year stops at its end");
    }
}
