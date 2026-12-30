// SPDX-License-Identifier: AGPL-3.0-only

//! Reads the interface's strings out of the pinned Sonora sources, so the
//! translations live in one place, and adds the few that only Sonora Pocket
//! shows from `strings/pocket.json`. `strings/keys.txt` says which keys.

#[path = "build_styles.rs"]
mod styles;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

type Catalog = BTreeMap<String, String>;

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Word(String),
    Mark(char),
}

/// Enough of JavaScript's lexical rules to read a file of string maps.
fn tokens(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == '\'' || c == '"' || c == '`' {
            let mut text = String::new();
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] != '\\' {
                    text.push(chars[i]);
                    i += 1;
                    continue;
                }
                i += 1;
                let escape = chars[i];
                i += 1;
                match escape {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    '\n' => {}
                    'x' => {
                        let hex: String = chars[i..i + 2].iter().collect();
                        text.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                        i += 2;
                    }
                    'u' => {
                        let hex: String = if chars[i] == '{' {
                            let end = (i..chars.len()).find(|&j| chars[j] == '}').unwrap();
                            let hex = chars[i + 1..end].iter().collect();
                            i = end + 1;
                            hex
                        } else {
                            i += 4;
                            chars[i - 4..i].iter().collect()
                        };
                        text.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap_or('\u{fffd}'));
                    }
                    other => text.push(other),
                }
            }
            i += 1;
            out.push(Token::Text(text));
        } else if c.is_alphanumeric() || c == '_' || c == '$' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            out.push(Token::Word(chars[start..i].iter().collect()));
        } else {
            out.push(Token::Mark(c));
            i += 1;
        }
    }
    out
}

enum Value {
    Text(String),
    Name(String),
}

/// The object literal that opens at `tokens[at]` (a `{`): its entries, and
/// the index just past its `}`.
fn object(tokens: &[Token], mut at: usize) -> (Vec<(String, Value)>, usize) {
    let mut entries = Vec::new();
    at += 1;
    loop {
        let key = match &tokens[at] {
            Token::Mark('}') => return (entries, at + 1),
            Token::Mark(',') => {
                at += 1;
                continue;
            }
            Token::Text(key) | Token::Word(key) => key.clone(),
            other => panic!("unexpected {other:?} where a key should be"),
        };
        assert_eq!(tokens[at + 1], Token::Mark(':'), "after key {key}");
        at += 2;
        let value = match &tokens[at] {
            Token::Word(name) => {
                at += 1;
                Value::Name(name.clone())
            }
            Token::Text(first) => {
                let mut text = first.clone();
                at += 1;
                // Long strings are written as 'a' + 'b'.
                while tokens[at] == Token::Mark('+') {
                    let Token::Text(more) = &tokens[at + 1] else { panic!("after + in {key}") };
                    text.push_str(more);
                    at += 2;
                }
                Value::Text(text)
            }
            other => panic!("unexpected {other:?} as the value of {key}"),
        };
        entries.push((key, value));
    }
}

fn texts(entries: Vec<(String, Value)>) -> Catalog {
    entries
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Text(text) => Some((key, text)),
            Value::Name(_) => None,
        })
        .collect()
}

/// A core catalog: `export default { 'key': 'text', ... }`.
fn core_catalog(path: &Path) -> Catalog {
    let tokens = tokens(&fs::read_to_string(path).unwrap());
    let at = (0..tokens.len())
        .find(|&i| tokens[i] == Token::Word("default".into()) && tokens[i + 1] == Token::Mark('{'))
        .unwrap_or_else(|| panic!("no export default in {}", path.display()));
    texts(object(&tokens, at + 1).0)
}

/// A theme's strings: one `const name = {...}` per locale, then
/// `export default { 'tag': name, ... }`.
fn theme_catalogs(path: &Path) -> BTreeMap<String, Catalog> {
    let tokens = tokens(&fs::read_to_string(path).unwrap());
    let mut named: BTreeMap<String, Catalog> = BTreeMap::new();
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i + 3 < tokens.len() {
        if let (Token::Word(word), Token::Word(name), Token::Mark('='), Token::Mark('{')) = (&tokens[i], &tokens[i + 1], &tokens[i + 2], &tokens[i + 3]) {
            if word == "const" {
                let (entries, next) = object(&tokens, i + 3);
                named.insert(name.clone(), texts(entries));
                i = next;
                continue;
            }
        }
        if tokens[i] == Token::Word("default".into()) && tokens[i + 1] == Token::Mark('{') {
            let (entries, next) = object(&tokens, i + 1);
            for (tag, value) in entries {
                if let Value::Name(name) = value {
                    out.insert(tag, named.get(&name).cloned().unwrap_or_default());
                }
            }
            i = next;
            continue;
        }
        i += 1;
    }
    out
}

/// Every player's profile, from the `device.env` in each folder under
/// `devices/`: its id, its name and its screen; and from `battery-use.txt`
/// beside it, where there is one, what the styles take of its battery.
fn profiles(devices: &Path, out: &Path) {
    println!("cargo:rerun-if-changed={}", devices.display());
    let mut found = Vec::new();
    for entry in fs::read_dir(devices).into_iter().flatten().flatten() {
        let file = entry.path().join("device.env");
        let Ok(text) = fs::read_to_string(&file) else { continue };
        println!("cargo:rerun-if-changed={}", file.display());
        let value = |key: &str| {
            text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim().trim_matches('"').to_owned())
        };
        let need = |key: &str| value(key).unwrap_or_else(|| panic!("{} has no {key}", file.display()));
        let number = |key: &str| need(key).parse::<u32>().unwrap_or_else(|_| panic!("{key} in {} is not a number", file.display()));
        let file = entry.path().join("battery-use.txt");
        let mut used = String::new();
        for line in fs::read_to_string(&file).unwrap_or_default().lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
            // (The last word is for the test that holds them against the pictures.)
            let words: Vec<&str> = line.split_whitespace().collect();
            let figures: Vec<u8> = words.iter().skip(1).take(3).filter_map(|figure| figure.parse().ok()).collect();
            assert!(words.len() == 5 && figures.len() == 3, "{}: {line}", file.display());
            used += &format!("({:?}, {figures:?}), ", words[0]);
        }
        found.push((need("DEVICE"), need("NAME"), number("SCREEN_WIDTH"), number("SCREEN_HEIGHT"), used));
    }
    found.sort();
    let mut code = String::from("pub const ALL: &[Profile] = &[\n");
    for (id, name, width, height, used) in &found {
        code += &format!("    Profile {{ id: {id:?}, name: {name:?}, width: {width}, height: {height}, battery_use: &[{used}] }},\n");
    }
    code += "];\n";
    fs::write(out.join("profiles.rs"), code).unwrap();
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    profiles(&manifest.join("../devices"), &PathBuf::from(env::var("OUT_DIR").unwrap()));
    let styles = styles::build(&manifest.join("styles"), &manifest.join("pocket-styles"), &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::wordmark(&manifest, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::fm_cover(&manifest, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    let keys_file = manifest.join("strings/keys.txt");
    println!("cargo:rerun-if-changed={}", keys_file.display());
    println!("cargo:rerun-if-env-changed=SONORA_SRC");

    let source = PathBuf::from(env::var("SONORA_SRC").expect("SONORA_SRC is not set"));
    let core_dir = source.join("app/frontend/src/i18n");
    let theme_file = source.join("app/themes/cr300/strings.js");
    if !core_dir.is_dir() {
        panic!("no Sonora sources at {}. Run scripts/fetch-sonora.sh.", source.display());
    }
    println!("cargo:rerun-if-changed={}", source.join("PIN").display());
    styles::glyphs(&source, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::row_glyphs(&source, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::stand_ins(&source, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::room_icons(&source, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    styles::flags(&manifest, &PathBuf::from(env::var("OUT_DIR").unwrap()));
    zones(&source.join("app/frontend/src/lib/timezones.js"), &PathBuf::from(env::var("OUT_DIR").unwrap()));

    let mut catalogs: BTreeMap<String, Catalog> = BTreeMap::new();
    for entry in fs::read_dir(&core_dir).unwrap().flatten() {
        let path = entry.path();
        let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
        // Locale files are named for their tag; the rest are code.
        let is_locale = stem.len() == 5 && stem.as_bytes()[2] == b'-';
        if is_locale && path.extension().is_some_and(|e| e == "js") {
            catalogs.insert(stem, core_catalog(&path));
        }
    }
    for (tag, strings) in theme_catalogs(&theme_file) {
        catalogs.entry(tag).or_default().extend(strings);
    }
    // Sonora Pocket's own, every one in every locale Sonora has.
    let pocket_file = manifest.join("strings/pocket.json");
    println!("cargo:rerun-if-changed={}", pocket_file.display());
    let pocket: BTreeMap<String, Catalog> = serde_json::from_str(&fs::read_to_string(&pocket_file).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", pocket_file.display()));
    let pocket_keys = pocket.get("en-US").expect("pocket.json has en-US").keys().cloned().collect::<Vec<_>>();
    for (tag, catalog) in catalogs.iter_mut() {
        let own = pocket.get(tag).unwrap_or_else(|| panic!("pocket.json has no {tag}"));
        for key in &pocket_keys {
            assert!(key.starts_with("pocket."), "pocket.json key {key} is not under pocket.");
            let text = own.get(key).unwrap_or_else(|| panic!("pocket.json {tag} has no {key}"));
            catalog.insert(key.clone(), text.clone());
        }
    }
    let reference = catalogs.get("en-US").expect("an en-US catalog").clone();

    let mut names = Vec::new();
    let mut keys = Vec::new();
    for line in fs::read_to_string(&keys_file).unwrap().lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, key) = line.split_once('=').unwrap_or_else(|| panic!("bad line in keys.txt: {line}"));
        let (name, key) = (name.trim(), key.trim());
        if !reference.contains_key(key) {
            panic!("keys.txt names {key}, which the pinned Sonora en-US catalog does not have");
        }
        names.push(name.to_owned());
        keys.push(key.to_owned());
    }

    // en-US first, then the rest in order.
    let mut tags: Vec<String> = vec!["en-US".into()];
    tags.extend(catalogs.keys().filter(|t| *t != "en-US").cloned());

    let mut code = String::new();
    writeln!(code, "/// Locale tags, the reference first.").unwrap();
    writeln!(code, "pub const LOCALES: [&str; {}] = {:?};", tags.len(), tags).unwrap();
    // Each locale's own name for itself, and the order the chooser lists
    // them in, from Sonora's table.
    let table = fs::read_to_string(core_dir.join("locales.js")).unwrap();
    let mut listed: Vec<(String, String)> = Vec::new();
    for line in table.lines() {
        let field = |name: &str| {
            let at = line.find(&format!("{name}: '"))? + name.len() + 3;
            Some(line[at..at + line[at..].find('\'')?].to_owned())
        };
        if let (Some(tag), Some(name)) = (field("tag"), field("name")) {
            listed.push((tag, name));
        }
    }
    let name_of = |tag: &String| listed.iter().find(|(t, _)| t == tag).map_or(tag.clone(), |(_, n)| n.clone());
    let names_of: Vec<String> = tags.iter().map(name_of).collect();
    let order: Vec<usize> = listed.iter().filter_map(|(t, _)| tags.iter().position(|x| x == t)).collect();
    writeln!(code, "/// Each locale's own name for itself.").unwrap();
    writeln!(code, "pub const LOCALE_NAMES: [&str; {}] = {:?};", names_of.len(), names_of).unwrap();
    writeln!(code, "/// The locales in the order the chooser lists them.").unwrap();
    writeln!(code, "pub const LOCALE_ORDER: [usize; {}] = {:?};", order.len(), order).unwrap();
    // How each locale says a day (scripts/make-dates.mjs, from Node's Intl
    // as CR300 has it from the browser's).
    let dates_file = manifest.join("styles/dates.json");
    println!("cargo:rerun-if-changed={}", dates_file.display());
    let dates: serde_json::Value = serde_json::from_str(&fs::read_to_string(&dates_file).unwrap_or_else(|_| panic!("{} is missing: run scripts/fetch-sonora.sh", dates_file.display()))).unwrap();
    let pattern: Vec<String> = tags.iter().map(|t| dates[t]["pattern"].as_str().unwrap_or("{w}, {m} {d}").to_owned()).collect();
    let months: Vec<Vec<String>> = tags
        .iter()
        .map(|t| (0..12).map(|m| dates[t]["months"][m].as_str().unwrap_or("").to_owned()).collect())
        .collect();
    // A date in short (Intl's dateStyle 'medium'), for an episode's release.
    let medium: Vec<String> = tags.iter().map(|t| dates[t]["medium"].as_str().unwrap_or_else(|| panic!("{} has no medium dates: run node scripts/make-dates.mjs", dates_file.display())).to_owned()).collect();
    let medium_months: Vec<Vec<String>> = tags
        .iter()
        .map(|t| (0..12).map(|m| dates[t]["mediumMonths"][m].as_str().unwrap_or("").to_owned()).collect())
        .collect();
    writeln!(code, "/// Each locale's date in short: {{y}} the year, {{m}} the month, {{d}} the day, {{dd}} the day in two digits.").unwrap();
    writeln!(code, "pub const MEDIUM_DATE: [&str; {}] = {:?};", medium.len(), medium).unwrap();
    // A date in figures alone, for an episode's row in a list; the medium
    // date stands in where dates.json was made before it had these.
    let numeric: Vec<String> = tags.iter().zip(&medium).map(|(t, m)| dates[t]["numeric"].as_str().unwrap_or(m).to_owned()).collect();
    writeln!(code, "/// Each locale's date in figures: {{y}} the year, {{n}} the month's number, {{nn}} in two digits, {{d}} the day, {{dd}} in two digits.").unwrap();
    writeln!(code, "pub const NUMERIC_DATE: [&str; {}] = {:?};", numeric.len(), numeric).unwrap();
    writeln!(code, "/// Each locale's months as its short date writes them, January first.").unwrap();
    writeln!(code, "pub const MEDIUM_MONTHS: [[&str; 12]; {}] = {:?};", medium_months.len(), medium_months).unwrap();
    writeln!(code, "/// Each locale's day as words: {{w}} the weekday, {{m}} the month, {{d}} the day.").unwrap();
    writeln!(code, "pub const DATE_PATTERN: [&str; {}] = {:?};", pattern.len(), pattern).unwrap();
    writeln!(code, "/// Each locale's months, January first.").unwrap();
    writeln!(code, "pub const MONTHS: [[&str; 12]; {}] = {:?};", months.len(), months).unwrap();
    writeln!(code, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n#[repr(usize)]\npub enum Key {{").unwrap();
    for name in &names {
        writeln!(code, "    {name},").unwrap();
    }
    writeln!(code, "}}").unwrap();
    let mut table = |head: &str, keys: &[String]| {
        writeln!(code, "{head}: [[&str; {}]; {}] = [", keys.len(), tags.len()).unwrap();
        for tag in &tags {
            // Brazilian Portuguese falls back to European Portuguese; every
            // chain ends at the reference.
            let chain: Vec<&Catalog> = [Some(tag.as_str()), (tag == "pt-BR").then_some("pt-PT"), Some("en-US")]
                .into_iter()
                .flatten()
                .filter_map(|t| catalogs.get(t))
                .collect();
            writeln!(code, "    [").unwrap();
            for key in keys {
                let text = chain.iter().find_map(|c| c.get(key)).unwrap_or_else(|| panic!("no catalog has {key}"));
                writeln!(code, "        {text:?},").unwrap();
            }
            writeln!(code, "    ],").unwrap();
        }
        writeln!(code, "];").unwrap();
    };
    table("static TEXT", &keys);
    let about: Vec<String> = styles.iter().map(|id| format!("c3.style.about.{id}")).collect();
    table("/// What each style shows, in a few words, in the order of `style::ALL`.\npub static STYLES", &about);

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("strings.rs");
    fs::write(out, code).unwrap();
}

/// Sonora's names for the speakers' table of time zones (its
/// frontend/src/lib/timezones.js): each row is `['name', minutes, dst],`.
fn zones(file: &std::path::Path, out: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(file).unwrap_or_else(|_| panic!("no {}; run scripts/fetch-sonora.sh", file.display()));
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(body) = line.strip_prefix('[').and_then(|l| l.strip_suffix("],")) else { continue };
        let quote = body.chars().next().unwrap();
        if quote != '\'' && quote != '"' {
            continue;
        }
        let end = body[1..].find(quote).expect("a closed name") + 1;
        let name = &body[1..end];
        let rest: Vec<&str> = body[end + 1..].split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        let minutes: i32 = rest[0].parse().expect("minutes");
        let dst = rest[1] == "true";
        rows.push(format!("    ({name:?}, {minutes}, {dst}),"));
    }
    assert!(rows.len() > 50, "the zone table was not read");
    fs::write(out.join("zones.rs"), format!("pub static ZONES: [(&str, i32, bool); {}] = [\n{}\n];\n", rows.len(), rows.join("\n"))).unwrap();
}
