// SPDX-License-Identifier: AGPL-3.0-only

//! Where each letter starts in a long list in letter order, for CR300's
//! fast spin: the wheel spun fast goes by letters, and when it rests the
//! list goes to the letter it rested on. The places come from the backend
//! (a service's own index, or the speakers' for their library), or failing
//! that from the rows read so far, when those are in order.

use std::collections::VecDeque;

/// The letters, '#' first for anything that is not A to Z.
pub const LETTERS: [char; 27] = ['#', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z'];

/// Fewer rows than this turn well enough on their own.
pub const LONG_LIST: usize = 50;

/// A spin of the wheel is this many detents one way inside this long, with no
/// stop among them. A thumb that scrolls to read goes on in strokes of a few
/// detents, 6 to 11 a second; one that spins the wheel keeps up 15 to 20.
/// (CR300 takes seven inside half a second for a spin. Its wheel is drawn on a
/// screen; a real one does that whenever a list is scrolled.)
pub(crate) const DETENTS: usize = 12;
const WITHIN: f64 = 0.85;
/// A wheel being spun catches now and then, and one that is about to stop
/// slows down. The letters don't come up after a gap longer than this.
const GOING: f64 = 0.085;
/// A wheel that gives no detent for this long has stopped.
const STOPPED: f64 = 0.22;

/// Tells a spin of the wheel from scrolling, by when its detents come.
#[derive(Default)]
pub struct Wheel {
    way: i32,
    detents: VecDeque<f64>,
}

impl Wheel {
    /// A detent `way`, at `at` seconds: true while the wheel is being spun.
    pub fn turned(&mut self, way: i32, at: f64) -> bool {
        let gap = self.detents.back().map_or(0.0, |last| at - last);
        if way != self.way || !(0.0..STOPPED).contains(&gap) {
            self.detents.clear();
        }
        if self.detents.len() == DETENTS {
            self.detents.pop_front();
        }
        self.detents.push_back(at);
        self.way = way;
        self.detents.len() == DETENTS && gap <= GOING && at - self.detents[0] <= WITHIN
    }
}

fn rank(letter: char) -> usize {
    LETTERS.iter().position(|l| *l == letter).unwrap_or(0)
}

/// A letter as the backend names it, on the strip.
pub fn letter_named(name: &str) -> char {
    let c = name.chars().next().unwrap_or('#').to_ascii_uppercase();
    if c.is_ascii_uppercase() {
        c
    } else {
        '#'
    }
}

/// The letter a title files under: its first letter with any accent taken
/// off, after a leading "The", "A" or "An" when `skip_articles`.
pub fn letter_of(title: &str, skip_articles: bool) -> char {
    let mut text = title.trim();
    if skip_articles {
        for article in ["the ", "a ", "an "] {
            if text.len() > article.len() && text.get(..article.len()).is_some_and(|s| s.eq_ignore_ascii_case(article)) {
                text = text[article.len()..].trim_start();
                break;
            }
        }
    }
    let c = text.chars().next().unwrap_or('#');
    let base = match c.to_lowercase().next().unwrap_or(c) {
        '\u{e0}'..='\u{e5}' => 'a',
        '\u{e7}' => 'c',
        '\u{e8}'..='\u{eb}' => 'e',
        '\u{ec}'..='\u{ef}' => 'i',
        '\u{f1}' => 'n',
        '\u{f2}'..='\u{f6}' | '\u{f8}' => 'o',
        '\u{f9}'..='\u{fc}' => 'u',
        '\u{fd}' | '\u{ff}' => 'y',
        other => other,
    };
    letter_named(&base.to_string())
}

/// How a run of titles is filed: in order once a leading article is
/// dropped (Some(true)), in order as written (Some(false)), or not in
/// order. A stray row or two out of place still counts as ordered.
pub fn filing(titles: &[&str]) -> Option<bool> {
    if titles.len() < 2 {
        return None;
    }
    let ordered = |skip: bool| {
        let back = titles.windows(2).filter(|w| rank(letter_of(w[1], skip)) < rank(letter_of(w[0], skip))).count();
        back <= 1.max(titles.len() * 2 / 100)
    };
    if ordered(true) {
        Some(true)
    } else if ordered(false) {
        Some(false)
    } else {
        None
    }
}

/// Where each letter the list holds starts, in letter order: from the
/// backend's index when it gave one, else from the rows in hand (place and
/// title) when they are in order.
pub fn starts(given: &[(char, usize)], rows: &[(usize, &str)]) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::new();
    if !given.is_empty() {
        for &(letter, at) in given {
            if !out.iter().any(|(l, _)| *l == letter) {
                out.push((letter, at));
            }
        }
    } else {
        let titles: Vec<&str> = rows.iter().map(|(_, t)| *t).collect();
        let Some(skip) = filing(&titles) else { return out };
        for &(at, title) in rows {
            let letter = letter_of(title, skip);
            if !out.iter().any(|(l, _)| *l == letter) {
                out.push((letter, at));
            }
        }
    }
    out.sort_by_key(|(l, _)| rank(*l));
    out
}

/// The letter a row is under, by its place: its name may not have been read
/// yet, or be filed by another word than its first. The list's own rows, such
/// as Search, are above them all, at the first.
pub fn letter_at(starts: &[(char, usize)], row: usize) -> char {
    let last = starts.iter().filter(|(_, at)| *at <= row).max_by_key(|(_, at)| *at);
    last.or(starts.first()).map_or('#', |(l, _)| *l)
}

/// The letter `steps` letters on from `letter`, among those the list holds.
pub fn step(starts: &[(char, usize)], letter: char, steps: i32) -> char {
    let at = starts.iter().position(|(l, _)| *l == letter).unwrap_or(0) as i32;
    let to = (at + steps).clamp(0, starts.len() as i32 - 1).max(0) as usize;
    starts.get(to).map_or(letter, |(l, _)| *l)
}

/// The row a letter starts at.
pub fn place_of(starts: &[(char, usize)], letter: char) -> Option<usize> {
    starts.iter().find(|(l, _)| *l == letter).map(|(_, at)| *at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The detent a wheel is first taken to be spun at, counting from one,
    /// when these many milliseconds go by between its detents.
    fn spun_at(gaps: &[u32]) -> Option<usize> {
        let (mut wheel, mut at) = (Wheel::default(), 5.0);
        let first = std::iter::once(&0).chain(gaps).position(|gap| {
            at += f64::from(*gap) / 1000.0;
            wheel.turned(1, at)
        });
        first.map(|n| n + 1)
    }

    #[test]
    fn a_hand_that_spins_the_wheel_brings_the_letters() {
        // Recorded: a thumb turning the wheel as it would for the letters. The
        // third caught at once, and was the slowest of them.
        for spin in [
            [41, 82, 92, 61, 51, 51, 72, 82, 102, 31, 31, 51, 72, 41].as_slice(),
            &[72, 51, 72, 31, 51, 51, 51, 41, 31, 41, 41, 51, 51, 41],
            &[82, 72, 102, 51, 41, 72, 205, 31, 61, 41, 41, 51, 41, 61],
            &[61, 61, 51, 51, 41, 41, 72, 41, 51, 51, 61, 41, 41, 51],
        ] {
            assert_eq!(spun_at(spin), Some(12), "{spin:?}");
        }
        // As fast as the wheel can tell of.
        assert_eq!(spun_at(&[31, 41, 31, 31, 153, 31, 41, 41, 122, 31, 31, 41]), Some(12));
        // They don't come on a catch, but as soon as it is over.
        assert_eq!(spun_at(&[31, 41, 31, 31, 41, 31, 41, 41, 31, 31, 184, 31, 41]), Some(13));
        // One that began slowly is a spin soon after it quickens.
        assert_eq!(spun_at(&[[133; 9].as_slice(), &[51; 12]].concat()), Some(18));
    }

    #[test]
    fn a_hand_that_scrolls_to_read_goes_by_rows() {
        // Recorded: the same thumb, reading the rows, with its pauses.
        let read = [184, 174, 164, 215, 205, 92, 810, 61, 82, 61, 174, 480, 82, 92, 102, 184, 113, 133, 830, 82, 102, 92, 530, 215, 143, 133, 143, 133];
        assert_eq!(spun_at(&read.repeat(5)), None);
        // Row by row without a pause.
        assert_eq!(spun_at(&[92, 112, 82, 133].repeat(20)), None);
        assert_eq!(spun_at(&[82; 60]), None);
        // Short strokes, however quick, with the thumb put back between them.
        assert_eq!(spun_at(&[31, 31, 41, 31, 31, 41, 31, 31, 31, 31, 260].repeat(9)), None);
        // One that began fast is slowing down before it counts.
        assert_eq!(spun_at(&[[31; 10].as_slice(), &[92, 102, 112, 122, 133]].concat()), None);
    }

    #[test]
    fn a_wheel_turned_the_other_way_begins_again() {
        let mut wheel = Wheel::default();
        let mut spun = |way: i32, detents: usize, from: f64| (0..detents).filter(|n| wheel.turned(way, from + *n as f64 * 0.031)).count();
        assert_eq!(spun(1, DETENTS - 1, 1.0), 0);
        assert_eq!(spun(-1, DETENTS + 2, 1.45), 3);
        // As does one whose clock was set back meanwhile.
        assert_eq!(spun(-1, DETENTS - 1, 0.5), 0);
    }

    #[test]
    fn titles_file_under_their_first_letter_without_articles_or_accents() {
        assert_eq!(letter_of("The Clash", true), 'C');
        assert_eq!(letter_of("The Clash", false), 'T');
        assert_eq!(letter_of("\u{c9}tienne", true), 'E');
        assert_eq!(letter_of("99 Problems", true), '#');
        assert_eq!(letter_of("A", true), 'A');
    }

    #[test]
    fn rows_in_order_give_their_letters_and_rows_out_of_order_none() {
        let rows = [(0, "Abba"), (1, "Alpha"), (2, "The Beatles"), (3, "Cream"), (4, "Doves")];
        assert_eq!(starts(&[], &rows), [('A', 0), ('B', 2), ('C', 3), ('D', 4)]);
        let mixed = [(0, "Zed"), (1, "Abba"), (2, "Mu"), (3, "Beta"), (4, "Yak")];
        assert!(starts(&[], &mixed).is_empty());
        // The backend's own places win.
        assert_eq!(starts(&[('B', 40), ('A', 0)], &mixed), [('A', 0), ('B', 40)]);
    }

    #[test]
    fn a_spin_steps_among_the_letters_the_list_holds() {
        let s = [('A', 0), ('C', 10), ('M', 30), ('Z', 90)];
        assert_eq!([5, 10, 29, 30, 400].map(|row| letter_at(&s, row)), ['A', 'C', 'C', 'M', 'Z']);
        assert_eq!(letter_at(&[('B', 2), ('C', 9)], 0), 'B');
        assert_eq!(step(&s, 'C', 2), 'Z');
        assert_eq!(step(&s, 'C', 9), 'Z');
        assert_eq!(step(&s, 'C', -5), 'A');
        assert_eq!(place_of(&s, 'M'), Some(30));
    }
}
