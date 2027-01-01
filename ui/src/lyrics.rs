// SPDX-License-Identifier: AGPL-3.0-only

//! The words of what plays, as Sonora's big players show them
//! (lib/lyrics.js, lrclib.js, lyricsSong.js): what to look up, LRCLIB's
//! answers made sense of, and the line being sung. The lookup itself is the
//! host's (sonora_client); nothing here touches the network.

use serde_json::Value;

use crate::model::Transport;

/// What to look up for what a room plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds; none for a live stream.
    pub duration: f32,
    /// It has a length and has not said it yet, but is about to.
    pub unmeasured: bool,
    /// It has no length, but the place in it is known all the same.
    pub placed: bool,
    /// A station's "Song - Artist" read the other way round, to try when
    /// the first reading finds nothing.
    pub turned: Option<(String, String)>,
}

impl Song {
    /// The same song, the same key.
    pub fn key(&self) -> String {
        format!("{}\u{1}{}\u{1}{}\u{1}{}", self.title, self.artist, self.album, self.duration.round())
    }

    /// Whether its words can follow the music.
    pub fn followed(&self) -> bool {
        self.duration > 0.0 || self.placed
    }
}

/// What came of looking a song up.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Words timed to the recording: when each line starts, and its words.
    /// Then the same without the times, for a song that can't be followed.
    Timed(Vec<(f32, String)>, String),
    /// Words alone.
    Plain(String),
    Instrumental,
    None,
    /// LRCLIB could not be reached.
    Error,
}

/// The song to look up, or none: a TV or a line-in has no song, and
/// neither has a station between tracks.
pub fn song_of(t: &Transport) -> Option<Song> {
    if t.source == "tv" || t.source == "line_in" {
        return None;
    }
    let (title, artist) = (t.title.trim(), t.artist.trim());
    if title.is_empty() || artist.is_empty() {
        return stream_song(&t.stream_content);
    }
    let (duration, live) = (crate::now_lines::duration(t), crate::now_lines::live(t));
    let unmeasured = duration <= 0.0 && !live;
    let placed = live && t.song_before.is_some();
    Some(Song { title: title.to_owned(), artist: artist.to_owned(), album: t.album.trim().to_owned(), duration, unmeasured, placed, turned: None })
}

/// What most stations put on their information line: "Artist - Song".
fn stream_song(text: &str) -> Option<Song> {
    let text = text.trim();
    if text.is_empty() || text.starts_with("ZPSTR_") || crate::now_lines::keyed_stream(text) {
        return None;
    }
    let (first, second) = [" - ", " \u{2013} ", " \u{2014} "].iter().filter_map(|d| text.split_once(d)).min_by_key(|(a, _)| a.len())?;
    let (first, second) = (first.trim(), second.trim());
    (!first.is_empty() && !second.is_empty()).then(|| Song {
        title: second.to_owned(),
        artist: first.to_owned(),
        album: String::new(),
        duration: 0.0,
        unmeasured: false,
        placed: false,
        turned: Some((first.to_owned(), second.to_owned())),
    })
}

/// `[[seconds, line], ...]` in time order from LRC text. A line stamped
/// at several times is listed at each; tag lines and lines with no stamp
/// are dropped.
pub fn parse_lrc(text: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            let Some(at) = stamp(&body[..end]) else { break };
            stamps.push(at);
            rest = &body[end + 1..];
        }
        let words = rest.trim();
        for at in stamps {
            out.push(((at * 100.0).round() / 100.0, words.to_owned()));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// "mm:ss", "mm:ss.xx" or "mm:ss:xx" in seconds.
fn stamp(text: &str) -> Option<f32> {
    let (mm, rest) = text.split_once(':')?;
    let (ss, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(mm) || !all_digits(ss) || frac.is_some_and(|f| !all_digits(f)) {
        return None;
    }
    let mut at = mm.parse::<f32>().ok()? * 60.0 + ss.parse::<f32>().ok()?;
    if let Some(f) = frac {
        at += f.parse::<f32>().ok()? / 10f32.powi(f.len() as i32);
    }
    Some(at)
}

const DECORATIONS: [&str; 15] = ["remaster", "edit", "version", "live", "mono", "stereo", "mix", "feat", "ft.", "with ", "from ", "deluxe", "bonus", "explicit", "clean"];
const DASHED: [&str; 9] = ["remaster", "edit", "version", "live", "mono", "stereo", "mix", "deluxe", "bonus"];

/// " feat. X" and its kin, where they start.
fn featuring(text: &str) -> Option<usize> {
    let lower = text.to_lowercase();
    [" feat. ", " feat ", " ft. ", " featuring "].iter().filter_map(|m| lower.find(m)).min()
}

/// The song's own name, with what a service added to it taken off:
/// a bracketed "(2011 Remaster)", a dashed "- Radio Edit", "feat. X".
pub fn plain_title(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    // Bracketed decorations.
    while let Some(open) = rest.find(['(', '[']) {
        let close = rest[open..].find([')', ']']).map(|c| open + c);
        let Some(close) = close else { break };
        let inside = rest[open + 1..close].to_lowercase();
        out.push_str(&rest[..open]);
        if !DECORATIONS.iter().any(|d| inside.contains(d)) {
            out.push_str(&rest[open..=close]);
        } else {
            out.truncate(out.trim_end().len());
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    // A dashed one at the end.
    if let Some(dash) = out.find(" - ") {
        if DASHED.iter().any(|d| out[dash..].to_lowercase().contains(d)) {
            out.truncate(dash);
        }
    }
    if let Some(at) = featuring(&out) {
        out.truncate(at);
    }
    let cleaned = out.trim().trim_matches(|c: char| c == '-' || c.is_whitespace()).to_owned();
    if cleaned.is_empty() {
        title.trim().to_owned()
    } else {
        cleaned
    }
}

/// The first of several credited artists.
pub fn first_artist(artist: &str) -> String {
    let lead = match featuring(artist) {
        Some(at) => &artist[..at],
        None => artist,
    };
    let lower = lead.to_lowercase();
    let mut cut = lead.len();
    for sep in [",", ";", "&", "/", " and ", " x "] {
        if let Some(i) = lower.find(sep) {
            cut = cut.min(i);
        }
    }
    let first = lead[..cut].trim();
    if first.is_empty() {
        lead.trim().to_owned()
    } else {
        first.to_owned()
    }
}

/// How far, in seconds, an entry's length may be from the track's for its
/// timings to be trusted.
const TIMING_SLACK: f32 = 3.0;
/// How far apart, in seconds, the lengths of two entries of one recording may
/// be.
const SAME_LENGTH: f32 = 1.5;

fn answer(entry: &Value, timed: bool) -> Answer {
    let text = |k: &str| entry.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    if entry.get("instrumental").and_then(Value::as_bool).unwrap_or(false) {
        return Answer::Instrumental;
    }
    let synced = parse_lrc(&text("syncedLyrics"));
    let mut plain = text("plainLyrics").trim().to_owned();
    if plain.is_empty() {
        plain = synced.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>().join("\n");
    }
    if timed && !synced.is_empty() {
        Answer::Timed(synced, plain)
    } else if plain.is_empty() {
        Answer::None
    } else {
        Answer::Plain(plain)
    }
}

/// The answer of LRCLIB's exact lookup, which has matched the length.
pub fn from_get(entry: &Value) -> Answer {
    answer(entry, true)
}

/// The best of a search's entries for a track `duration` seconds long: timed
/// lyrics of the right length first, then any words. With a length of 0 (not
/// known), timed lyrics of the length most entries have.
pub fn pick(results: &Value, duration: f32, album: &str) -> Option<Answer> {
    let results = results.as_array().filter(|r| !r.is_empty())?;
    let apart = |e: &Value, from: f32| e.get("duration").and_then(Value::as_f64).map_or(f32::INFINITY, |d| (d as f32 - from).abs());
    let off = |e: &Value| apart(e, duration);
    let same_album = album.to_lowercase();
    let other = |e: &Value| e.get("albumName").and_then(Value::as_str).unwrap_or("").to_lowercase() != same_album;
    let rank = |a: &&Value, b: &&Value| {
        let by_length = if duration > 0.0 { off(a).total_cmp(&off(b)) } else { std::cmp::Ordering::Equal };
        by_length.then(other(a).cmp(&other(b)))
    };
    let has = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    let mut timed: Vec<&Value> = results.iter().filter(|e| has(e, "syncedLyrics")).collect();
    timed.sort_by(rank);
    let best = if duration > 0.0 {
        timed.first().filter(|e| off(e) <= TIMING_SLACK).copied()
    } else {
        let alike = |e: &Value| e.get("duration").and_then(Value::as_f64).map_or(0, |d| timed.iter().filter(|o| apart(o, d as f32) <= SAME_LENGTH).count());
        // (The first of those with the most.)
        timed.iter().rev().max_by_key(|e| alike(e)).copied()
    };
    if let Some(best) = best {
        return Some(answer(best, true));
    }
    let mut worded: Vec<&Value> = results.iter().filter(|e| has(e, "plainLyrics") || has(e, "syncedLyrics") || e.get("instrumental").and_then(Value::as_bool).unwrap_or(false)).collect();
    worded.sort_by(rank);
    worded.first().map(|e| answer(e, false))
}

/// The answer as the host hands it back: a small JSON object.
pub fn encode(answer: &Answer) -> String {
    let value = match answer {
        Answer::Timed(lines, plain) => serde_json::json!({ "timed": lines.iter().map(|(t, w)| serde_json::json!([t, w])).collect::<Vec<_>>(), "plain": plain }),
        Answer::Plain(text) => serde_json::json!({ "plain": text }),
        Answer::Instrumental => serde_json::json!({ "instrumental": true }),
        Answer::None => serde_json::json!({}),
        Answer::Error => serde_json::json!({ "error": true }),
    };
    value.to_string()
}

pub fn decode(text: &str) -> Answer {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let plain = value.get("plain").and_then(Value::as_str);
    if let Some(lines) = value.get("timed").and_then(Value::as_array) {
        let lines = lines.iter().filter_map(|l| Some((l.get(0)?.as_f64()? as f32, l.get(1)?.as_str()?.to_owned()))).collect();
        return Answer::Timed(lines, plain.unwrap_or("").to_owned());
    }
    if let Some(text) = plain {
        return Answer::Plain(text.to_owned());
    }
    if value.get("instrumental").is_some() {
        return Answer::Instrumental;
    }
    if value.get("error").is_some() {
        return Answer::Error;
    }
    Answer::None
}

/// The index of the line sung at `seconds`, or none before the first.
pub fn line_at(lines: &[(f32, String)], seconds: f32) -> Option<usize> {
    let n = lines.partition_point(|(at, _)| *at <= seconds);
    n.checked_sub(1)
}

/// Words too long for a row carried on to the next, broken between words
/// into rows of about the same length, so every word is read.
pub fn wrap(words: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    if fits(words) {
        return vec![words.to_owned()];
    }
    let parts: Vec<&str> = words.split_whitespace().collect();
    for rows in 2..=parts.len() {
        let share = words.chars().count() as f32 / rows as f32;
        let mut out: Vec<String> = Vec::new();
        let mut row = String::new();
        for part in &parts {
            let next = if row.is_empty() { (*part).to_owned() } else { format!("{row} {part}") };
            if !row.is_empty() && (!fits(&next) || (out.len() < rows - 1 && next.chars().count() as f32 > share + part.chars().count() as f32 / 2.0)) {
                out.push(std::mem::replace(&mut row, (*part).to_owned()));
            } else {
                row = next;
            }
        }
        out.push(row);
        if out.len() <= rows && out.iter().all(|r| fits(r)) {
            return out;
        }
    }
    parts.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_lines_come_in_time_order_each_at_every_stamp() {
        let lines = parse_lrc("[ar: Someone]\n[00:31.48] Like a phoenix\n[01:02.5][00:10.00]Chorus\nno stamp here\n[00:12:30] Third");
        assert_eq!(lines, vec![(10.0, "Chorus".into()), (12.3, "Third".into()), (31.48, "Like a phoenix".into()), (62.5, "Chorus".into())]);
        assert_eq!(line_at(&lines, 5.0), None);
        assert_eq!(line_at(&lines, 12.3), Some(1));
        assert_eq!(line_at(&lines, 99.0), Some(3));
    }

    #[test]
    fn titles_and_artists_lose_what_services_add() {
        assert_eq!(plain_title("Harbor Lights - Radio Edit"), "Harbor Lights");
        assert_eq!(plain_title("Harbor Lights (2011 Remaster)"), "Harbor Lights");
        assert_eq!(plain_title("Harbor Lights (feat. Someone)"), "Harbor Lights");
        assert_eq!(plain_title("Harbor Lights (Part Two)"), "Harbor Lights (Part Two)");
        assert_eq!(plain_title("Harbor Lights feat. Someone"), "Harbor Lights");
        assert_eq!(first_artist("The Low Tides, Ada Kestrel"), "The Low Tides");
        assert_eq!(first_artist("Mira Vale feat. Pale Harbor"), "Mira Vale");
        assert_eq!(first_artist("Sand and Stone"), "Sand");
    }

    #[test]
    fn a_station_line_is_read_both_ways() {
        let song = stream_song("Mira Vale - Last Light").unwrap();
        assert_eq!((song.artist.as_str(), song.title.as_str()), ("Mira Vale", "Last Light"));
        assert_eq!(song.turned, Some(("Mira Vale".into(), "Last Light".into())));
        assert!(stream_song("ZPSTR_CONNECTING").is_none());
    }

    #[test]
    fn timings_are_taken_only_from_an_entry_of_the_right_length() {
        let results: Value = serde_json::json!([
            { "duration": 200.0, "syncedLyrics": "[00:01.00] wrong edit", "plainLyrics": "wrong edit" },
            { "duration": 181.0, "albumName": "Glass Harbor", "syncedLyrics": "[00:02.00] right one", "plainLyrics": "right one" },
        ]);
        assert_eq!(pick(&results, 180.0, "Glass Harbor"), Some(Answer::Timed(vec![(2.0, "right one".into())], "right one".into())));
        let far: Value = serde_json::json!([{ "duration": 260.0, "syncedLyrics": "[00:01.00] words", "plainLyrics": "words" }]);
        assert_eq!(pick(&far, 180.0, ""), Some(Answer::Plain("words".into())));
        let timed = Answer::Timed(vec![(1.5, "a".into())], "A".into());
        assert_eq!(decode(&encode(&timed)), timed);
    }

    #[test]
    fn with_no_length_to_go_by_the_timings_are_of_the_length_most_entries_have() {
        let entry = |duration: f64, words: &str| serde_json::json!({ "duration": duration, "syncedLyrics": format!("[00:01.00] {words}"), "plainLyrics": words });
        let timed = |words: &str| Some(Answer::Timed(vec![(1.0, words.into())], words.into()));
        let takes = Value::Array(vec![entry(369.0, "one"), entry(249.0, "two"), entry(250.0, "three"), entry(184.0, "four")]);
        assert_eq!(pick(&takes, 0.0, ""), timed("two"), "the first of the two that agree");
        assert_eq!(pick(&serde_json::json!([entry(369.0, "one")]), 0.0, ""), timed("one"));
        let untimed = serde_json::json!([{ "duration": 200.0, "syncedLyrics": null, "plainLyrics": "words" }]);
        assert_eq!(pick(&untimed, 0.0, ""), Some(Answer::Plain("words".into())), "and where none are timed, the words alone");
    }

    #[test]
    fn a_song_with_no_length_is_followed_where_the_place_in_it_is_known() {
        let song = |length: &str, before: Option<f32>| {
            song_of(&Transport { title: "Window Seat".into(), artist: "The Low Tides".into(), track_duration: length.into(), song_before: before, ..Transport::default() }).unwrap()
        };
        let followed = [("0:00:00", Some(0.0)), ("0:00:00", Some(29.7)), ("0:00:00", None), ("0:03:58", None)].map(|(length, before)| song(length, before).followed());
        assert_eq!(followed, [true, true, false, true]);
        assert_eq!(song("0:00:00", Some(29.7)).key(), song("0:00:00", None).key(), "it is the same song all the while");
    }

    #[test]
    fn long_lines_break_into_rows_that_fit() {
        let rows = wrap("one two three four five six seven eight", |s| s.chars().count() <= 16);
        assert!(rows.len() >= 3 && rows.iter().all(|r| r.chars().count() <= 16));
        assert_eq!(rows.join(" "), "one two three four five six seven eight");
    }
}
