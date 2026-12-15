// SPDX-License-Identifier: AGPL-3.0-only

//! Where each letter starts in a long list in letter order, for CR300's
//! fast spin: the wheel spun fast goes by letters, and when it rests the
//! list goes to the letter it rested on. The places come from the backend
//! (a service's own index, or the speakers' for their library), or failing
//! that from the rows read so far, when those are in order.

/// The letters, '#' first for anything that is not A to Z.
pub const LETTERS: [char; 27] = ['#', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z'];

/// Fewer rows than this turn well enough on their own.
pub const LONG_LIST: usize = 50;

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

/// The letter a spin starts on: the focused row's, or the nearest the list
/// holds after it, else its last.
pub fn start_letter(starts: &[(char, usize)], title: &str) -> Option<char> {
    let letter = letter_of(title, true);
    starts.iter().map(|(l, _)| *l).find(|l| rank(*l) >= rank(letter)).or_else(|| starts.last().map(|(l, _)| *l))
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
        assert_eq!(start_letter(&s, "Bach"), Some('C'));
        assert_eq!(step(&s, 'C', 2), 'Z');
        assert_eq!(step(&s, 'C', 9), 'Z');
        assert_eq!(step(&s, 'C', -5), 'A');
        assert_eq!(place_of(&s, 'M'), Some(30));
    }
}
