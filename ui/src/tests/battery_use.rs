// SPDX-License-Identifier: AGPL-3.0-only

//! How much of the battery a style uses: what the page of styles says of it,
//! and that each was measured on the player as it is now.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use sonora_motion::{paces, pictures};

use super::*;
use crate::app::motion_gap;
use crate::battery_use::level;
use crate::device::{ALL as PLAYERS, Profile, TEST};
use crate::draw::Cmd;
use crate::strings::{self, LOCALES};
use crate::style::ALL;
use crate::text::{MARKS, TextStyle};

const HERE: &str = env!("CARGO_MANIFEST_DIR");

/// The code of the pictures by the name its files have, which is a picture's
/// or that of something several of them share. Comments, white space, tests,
/// and the lists of what there is are left out.
fn code() -> BTreeMap<String, String> {
    let mut code = BTreeMap::<String, String>::new();
    for folder in ["src", "src/eights", "src/pictures", "lanes", "made/moving"] {
        let folder = Path::new(HERE).join("../motion").join(folder);
        let mut files: Vec<_> = fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).filter(|file| file.is_file()).collect();
        files.sort();
        for file in files {
            let name = file.file_stem().unwrap().to_str().unwrap();
            // (What these say of a picture is asked of them by its name.)
            if !["mod", "paces", "grids"].contains(&name) {
                *code.entry(name.to_owned()).or_default() += &bare(&fs::read_to_string(&file).unwrap());
            }
        }
    }
    code
}

fn bare(source: &str) -> String {
    let (mut rest, mut text) = (source.split("#[cfg(test)]\nmod ").next().unwrap(), String::new());
    while let Some(at) = [rest.find("//"), rest.find("/*")].into_iter().flatten().min() {
        let ends = if rest[at..].starts_with("//") { "\n" } else { "*/" };
        text = text + &rest[..at] + "\n";
        rest = rest[at..].split_once(ends).map_or("", |(_, after)| after);
    }
    text += rest;
    let list = |line: &str| line.trim_start_matches("pub ").starts_with("mod ");
    text.lines().map(str::trim).filter(|line| !line.is_empty() && !list(line)).fold(String::new(), |all, line| all + line + "\n")
}

/// Whether some of the code is worked out with what goes by this name: it
/// takes something from there, or calls it there, or includes it.
fn names(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.lines().any(|line| {
        let takes = line.contains("use crate::") || line.contains("use super::");
        line.match_indices(name).any(|(at, _)| {
            let (before, after) = (&line[..at], &line[at + name.len()..]);
            let whole = !before.ends_with(word) && !after.starts_with(word);
            whole && (takes || after.starts_with("::") || after.starts_with(".h\"") || before.ends_with("crate::") || before.ends_with("super::"))
        })
    })
}

/// A word for all that makes a style's picture take what it does of the
/// battery, which is another one once any of that has changed. Its colors are
/// no part of that.
fn fingerprints() -> BTreeMap<&'static str, String> {
    let code = code();
    let moving = || ALL.iter().filter_map(|style| Some((style, style.motion?)));
    let named: BTreeMap<&str, Vec<&str>> = code.iter().map(|(name, text)| (name.as_str(), code.keys().map(String::as_str).filter(|other| names(text, other)).collect())).collect();
    let worked_out_with = |picture: &'static str| {
        let (mut found, mut next) = (BTreeSet::new(), vec![picture]);
        while let Some(name) = next.pop() {
            if found.insert(name) {
                next.extend(&named[name]);
            }
        }
        found
    };
    // What none of them names is a part of all.
    let reached: BTreeSet<&str> = moving().flat_map(|(_, motion)| worked_out_with(motion.picture)).collect();
    let rest: Vec<&str> = named.keys().copied().filter(|name| !reached.contains(name)).collect();
    moving().map(|(style, motion)| {
        let picture = motion.picture;
        let mut with = worked_out_with(picture);
        with.extend(&rest);
        let cover = motion.cover.as_ref().map(|cover| (cover.sharp, cover.own));
        let kind = (style.light, motion.rings > 0.0, cover, motion.photo.map(<[u8]>::len), motion.map);
        let (wait, least) = (paces::of(picture), paces::least(picture));
        // (How many refreshes of a screen its frames are apart.)
        let apart = [60, 30, 15].map(|rate| (motion_gap(Some(wait), least, rate, 1.0 / 60.0).unwrap() * 60.0).round());
        let often = (wait, least, apart, pictures::get(picture).unwrap().grid);
        let all = with.iter().map(|name| code[*name].as_str()).collect::<String>() + &format!("{kind:?} {often:?}");
        // (FNV-1a.)
        let word = all.bytes().fold(0x811c_9dc5u32, |word, byte| (word ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        (style.id, format!("{word:08x}"))
    }).collect()
}

const HEAD: &str = "\
# How much sooner the battery is empty with each style that moves than with one
# that stands still, while the screen is lit: in percent, at a Maximum Frame Rate
# of 60, 30, and 15. The page of styles shows it (ui/src/battery_use.rs).
#
# Written by scripts/measure-styles.sh. The word at the end of a line says what
# the picture was made of when it was measured, and a test finds the styles that
# have changed since (ui/src/tests/battery_use.rs).
";

/// scripts/measure-styles.sh runs this test with SONORA_POCKET_MEASURED, a
/// player and a file, to have what is in the file written down for the player:
/// a line for each style measured, with its three figures, or with none where
/// it keeps those it has.
#[test]
fn every_style_that_moves_was_measured_as_it_is_now() {
    let now = fingerprints();
    let new = std::env::var("SONORA_POCKET_MEASURED").unwrap_or_default();
    for player in PLAYERS {
        let file = Path::new(HERE).join("../devices").join(player.id).join("battery-use.txt");
        let read = |text: &str| -> BTreeMap<String, Vec<String>> {
            let lines = text.lines().filter(|line| !line.starts_with('#')).map(|line| line.split_whitespace().map(str::to_owned));
            lines.filter_map(|mut words| Some((words.next()?, words.collect()))).collect()
        };
        let mut lines = read(&fs::read_to_string(&file).unwrap_or_default());
        if let Some((_, new)) = new.split_once(' ').filter(|(id, _)| *id == player.id) {
            for (id, figures) in read(&fs::read_to_string(new).unwrap()) {
                let Some(word) = now.get(id.as_str()) else { continue };
                let figures = if figures.is_empty() { lines[&id][..3].to_vec() } else { figures };
                lines.insert(id, [figures, vec![word.clone()]].concat());
            }
            lines.retain(|id, _| now.contains_key(id.as_str()));
            fs::write(&file, lines.iter().fold(HEAD.to_owned(), |all, (id, words)| all + id + " " + &words.join(" ") + "\n")).unwrap();
        }
        // (The page says nothing of it on a player nobody has measured.)
        if lines.is_empty() {
            continue;
        }
        let changed: Vec<&str> = now.iter().filter(|(id, word)| lines.get(**id).and_then(|line| line.get(3)) != Some(word)).map(|(id, _)| *id).collect();
        assert!(changed.is_empty(), "\nNot measured on {} as they are now: {}\nMeasure them with scripts/measure-styles.sh {}\n", player.id, changed.join(" "), player.id);
        let gone: Vec<&String> = lines.keys().filter(|id| !now.contains_key(id.as_str())).collect();
        assert!(gone.is_empty(), "{} says how much these use, which don't move: {gone:?}", file.display());
    }
}

/// A player on which two styles have been measured.
const MEASURED: Profile = Profile { battery_use: &[("running-neon", [9, 10, 100]), ("night-flight", [48, 34, 0])], ..TEST };

#[test]
fn each_part_of_the_ring_is_a_tenth_of_a_charge() {
    let parts = |id: &str, rate: u8| level(&MEASURED, &ALL[style_of(id)], rate);
    assert_eq!([60, 30, 15].map(|rate| parts("running-neon", rate)), [Some(1), Some(2), Some(5)]);
    assert_eq!([60, 30, 15].map(|rate| parts("night-flight", rate)), [Some(5), Some(4), Some(1)]);
    // One that stands still lights none, and of one not measured nothing is said.
    assert_eq!(parts("denim", 60), Some(0));
    assert_eq!(parts("koi-pond", 60), None);
    assert_eq!(level(&TEST, &ALL[style_of("denim")], 60), None);
}

/// How many parts of the ring are lit, if it is there, bolt and all; and the
/// words beside it.
fn ring(cmds: &[Cmd], lit: crate::color::Color) -> Option<usize> {
    let marks: Vec<_> = cmds.iter().filter_map(|cmd| match cmd {
        Cmd::Glyph { key, color, .. } if key.font == MARKS => Some((key.glyph, *color)),
        _ => None,
    }).collect();
    let numbers: Vec<u16> = marks.iter().map(|(number, _)| *number).collect();
    (numbers == [0, 1, 2, 3, 4, 5]).then(|| marks[..5].iter().take_while(|(_, color)| *color == lit).count())
}

#[test]
fn the_page_of_styles_says_how_much_of_the_battery_the_one_on_the_line_uses() {
    let mut fonts = Fonts::new();
    for (player, rate, lit) in [(MEASURED, 60, Some(1)), (MEASURED, 30, Some(2)), (MEASURED, 15, Some(5)), (TEST, 60, None)] {
        let on = style_of("running-neon");
        let mut app = App::new(Settings { style: on, frame_rate: rate, ..Default::default() }, player);
        app.skip_boot();
        app.act(Action::Open(Kind::StyleGroup(2), String::new()), Kind::Styles);
        focus(&mut app, "Running Neon");
        (0..20).for_each(|_| { app.tick(0.1); });
        let mut frame = DrawList::default();
        app.draw(&mut frame, &mut fonts);
        assert_eq!(ring(&frame.cmds, ALL[on].accent), lit, "at {rate}");
    }
}

/// What is said of any style, in any language, leaves room for the ring, and
/// the words beside that stop short of the list.
#[test]
fn there_is_room_for_the_ring_under_every_style_in_every_language() {
    let player = Profile { battery_use: crate::device::by_id("y2").unwrap().battery_use, ..TEST };
    let (mut fonts, mut frame, worn) = (Fonts::new(), DrawList::default(), &ALL[style_of("denim")]);
    let mut nearest = f32::MAX;
    for locale in LOCALES {
        let app = App::new(Settings { locale: locale.to_owned(), ..Default::default() }, player);
        for (index, style) in ALL.iter().enumerate() {
            frame.clear();
            app.draw_about_style(&mut frame, &mut fonts, worn, index, (21.0, 151.0));
            let page = format!("{}, {locale}", style.id);
            assert_eq!(ring(&frame.cmds, worn.accent), level(&player, style, 60), "{page}");
            assert!(ring(&frame.cmds, worn.accent).is_some(), "{page}");
            let ring_top = 290.0;
            let mut above = 0.0f32;
            for cmd in &frame.cmds {
                let (right, bottom) = match cmd {
                    Cmd::Glyph { x, y, key, .. } if key.font != MARKS => {
                        let Some(letter) = fonts.bitmap(*key) else { continue };
                        ((*x + letter.w as i32) as f32, (*y + letter.h as i32) as f32)
                    }
                    Cmd::Fill { rect, .. } => (rect.x + rect.w, rect.y + rect.h),
                    _ => continue,
                };
                assert!(right <= if bottom > ring_top { 185.0 } else { 173.0 }, "{page}: as far as {right}");
                if bottom <= ring_top { above = above.max(bottom) }
            }
            nearest = nearest.min(ring_top - above);
        }
    }
    assert!(nearest >= 10.0, "{nearest}");
}

#[test]
fn lines_are_shared_out_evenly_and_are_no_more_than_they_were() {
    let mut fonts = Fonts::new();
    let style = TextStyle { size: 13.75, weight: 400, color: ALL[0].ink };
    let even = fonts.wrap_evenly("Light running along lines of neon.", style, 151.0, 4);
    assert_eq!(even, ["Light running along", "lines of neon."]);
    for locale in 0..LOCALES.len() {
        for words in strings::STYLES[locale] {
            let (plain, even) = (fonts.wrap(words, style, 151.0, 4), fonts.wrap_evenly(words, style, 151.0, 4));
            assert_eq!(plain.len(), even.len(), "{words}");
            assert!(plain.concat().replace(' ', "") == even.concat().replace(' ', "") && !even.concat().contains('\u{2026}'), "{words}: {even:?}");
            let wide = |lines: &[String], fonts: &mut Fonts| lines.iter().map(|line| fonts.width(line, style)).fold(0.0, f32::max);
            assert!(wide(&even, &mut fonts) <= wide(&plain, &mut fonts), "{words}: {even:?}");
        }
    }
}
