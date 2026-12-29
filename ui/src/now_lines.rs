// SPDX-License-Identifier: AGPL-3.0-only

//! What a room plays, in words: the one copy of CR300's rules for it.
//! Every screen that names what plays asks here: Now Playing's lines, the
//! line saying where the music comes from, the rooms list, the queue, the
//! lyrics page and Group Rooms. Each function follows the one of CR300's
//! (or of Sonora's shared code that CR300 calls) named above it, branch for
//! branch, and the table of tests at the foot holds a transport of every
//! kind with what CR300 says of it.
//!
//! Nothing here asks for anything: the service's own account of what plays
//! (`Provider`) is read by the app and handed in.

use std::borrow::Cow;

use serde_json::Value;

use crate::model::{format_time, parse_time, Transport};
use crate::strings::{self, Key};

/// How the words are to be said: in which language, and by which clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct Say {
    /// The locale's place in `strings::LOCALES`.
    pub locale: usize,
    /// Minutes ahead of UTC, for a date.
    pub utc_offset: i32,
}

impl Say {
    fn t(&self, key: Key) -> &'static str {
        strings::text(self.locale, key)
    }
}

/// What the service itself says of the item a room plays (the backend's
/// item-metadata answer; CR300's useProviderMetadata).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Provider {
    pub semantic_type: String,
    pub title: String,
    pub artist: String,
    pub podcast: String,
    pub author: String,
    pub narrator: String,
    pub book: String,
    pub release_date: String,
}

impl Provider {
    pub fn from_json(value: &Value) -> Provider {
        let text = |k: &str| value.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        Provider {
            semantic_type: text("semantic_type"),
            title: text("title"),
            artist: text("artist"),
            podcast: text("podcast"),
            author: text("author"),
            narrator: text("narrator"),
            book: text("book"),
            release_date: text("release_date"),
        }
    }
}

/// The first of `words` that says anything (JavaScript's `a || b || ''`).
fn first<'a>(words: &[&'a str]) -> &'a str {
    words.iter().copied().find(|w| !w.is_empty()).unwrap_or("")
}

/// The words that say anything, with a dot between them.
fn dotted(words: &[&str]) -> String {
    words.iter().copied().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" \u{b7} ")
}

const STATION_SOURCES: [&str; 4] = ["radio", "service_radio", "service_stream", "service_hls"];

fn station_source(tr: &Transport) -> bool {
    STATION_SOURCES.contains(&tr.source.as_str())
}

/// A broadcast: a station that plays what is on air, not a song at a time.
fn broadcast(tr: &Transport) -> bool {
    tr.media_uri.starts_with("x-sonosapi-stream:")
}

/// Playing or filling its buffer (CR300's `playing`; Sonora's isPlaying).
pub fn playing(tr: &Transport) -> bool {
    tr.playing_state()
}

/// Whether sound is coming out: playing, except a soundbar on a TV input
/// with no signal (Sonora's isSounding). For the marks that say a room
/// sounds.
pub fn sounding(tr: &Transport) -> bool {
    playing(tr) && !(tr.source == "tv" && tr.tv_signal == Some(false))
}

/// A Spotify Connect session, whose queue is Spotify's (Sonora's
/// isConnectSession).
pub fn connect_session(tr: &Transport) -> bool {
    tr.media_uri.starts_with("x-sonos-vli:") || (tr.media_uri.starts_with("x-rincon-queue:") && tr.media_uri.ends_with("#vli"))
}

/// The speaker's placeholder for a stream that is starting.
pub fn placeholder(text: &str) -> bool {
    text.trim().starts_with("ZPSTR_")
}

/// A station announcing itself in a keyed form, never printed as it is
/// (Sonora's isKeyedStream).
pub fn keyed_stream(text: &str) -> bool {
    let raw = text.trim();
    raw.starts_with("TYPE=") && raw.contains('|')
}

/// A stream's text as words (Sonora's streamText): nothing for the keyed
/// form, the speaker's ZPSTR_ placeholders as the sentence Sonora has for
/// each, and one without its own as its name with an ellipsis.
pub fn stream_text(value: &str, say: &Say) -> String {
    if keyed_stream(value) {
        return String::new();
    }
    let token = value.trim().strip_prefix("ZPSTR_").filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'));
    let Some(token) = token else { return value.to_owned() };
    match token {
        "CONNECTING" => say.t(Key::Connecting).to_owned(),
        "BUFFERING" => say.t(Key::ZpBuffering).to_owned(),
        "STARTING" => say.t(Key::ZpStarting).to_owned(),
        _ => {
            let words = token.to_lowercase().replace('_', " ");
            let mut chars = words.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str() + "...").unwrap_or_default()
        }
    }
}

/// The last part of an http(s) address's path, its query with it, as a
/// stream with no title is named (Sonora's streamFileName).
pub fn stream_file_name(uri: &str) -> String {
    let lower = uri.to_ascii_lowercase();
    let Some(scheme) = ["http://", "https://"].into_iter().find(|s| lower.starts_with(s)) else { return String::new() };
    let rest = &uri[scheme.len()..];
    let rest = rest.split('#').next().unwrap_or("");
    let (before, search) = match rest.split_once('?') {
        Some((before, query)) if !query.is_empty() => (before, format!("?{query}")),
        Some((before, _)) => (before, String::new()),
        None => (rest, String::new()),
    };
    let (authority, path) = before.split_once('/').unwrap_or((before, ""));
    let host = authority.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
    let name = path.split('/').filter(|p| !p.is_empty()).next_back().unwrap_or(host.as_str());
    match crate::info::percent_decode(name) {
        Some(name) => name + &search,
        None => uri.rsplit('/').next().unwrap_or("").to_owned(),
    }
}

/// The name of an audio format a soundbar reports on its TV input, by its
/// code (SoCo's table, as Sonora's tvFormat.js carries it).
fn tv_format(code: i64) -> Option<Key> {
    Some(match code {
        0 => Key::TvFormat0,
        2 => Key::TvFormat2,
        7 => Key::TvFormat7,
        18 => Key::TvFormat18,
        21 => Key::TvFormat21,
        22 => Key::TvFormat22,
        59 => Key::TvFormat59,
        61 => Key::TvFormat61,
        63 => Key::TvFormat63,
        33554434 => Key::TvFormat33554434,
        33554454 => Key::TvFormat33554454,
        33554488 => Key::TvFormat33554488,
        33554490 => Key::TvFormat33554490,
        33554492 => Key::TvFormat33554492,
        33554494 => Key::TvFormat33554494,
        84934658 => Key::TvFormat84934658,
        84934713 => Key::TvFormat84934713,
        84934714 => Key::TvFormat84934714,
        84934716 => Key::TvFormat84934716,
        84934718 => Key::TvFormat84934718,
        84934721 => Key::TvFormat84934721,
        118489090 => Key::TvFormat118489090,
        118489146 => Key::TvFormat118489146,
        118489148 => Key::TvFormat118489148,
        _ => return None,
    })
}

/// The one line under "TV" about the signal: that there is none, else the
/// format's name, else what the speaker says of the stream (Sonora's
/// tvSignalLine).
pub fn tv_signal_line(tr: &Transport, say: &Say) -> String {
    if tr.source != "tv" {
        return String::new();
    }
    if tr.tv_signal == Some(false) {
        return say.t(Key::NoSignal).to_owned();
    }
    match tr.tv_format_code.and_then(tv_format) {
        Some(key) => say.t(key).to_owned(),
        None => tr.tv_signal_text.clone(),
    }
}

/// The song a station names, where it names one: a title of its own
/// beside an artist (CR300's stationSong).
fn station_song(tr: &Transport) -> &str {
    if !tr.artist.is_empty() && !tr.title.is_empty() && tr.title != tr.container_title { &tr.title } else { "" }
}

/// A book's chapter, by what the service or the speaker says (the test
/// CR300's nowLines makes).
fn audiobook(tr: &Transport, provider: Option<&Provider>) -> bool {
    tr.source != "queue" && (provider.is_some_and(|p| !p.author.is_empty() || !p.narrator.is_empty()) || !tr.narrator.is_empty() || tr.track_kind == "audiobook")
}

/// A date as the language writes one in short (Intl's dateStyle
/// 'medium'), from the service's "2026-03-09" or "2026-03-09T08:00:00Z";
/// nothing for what is not a date.
fn medium_date(text: &str, say: &Say) -> String {
    let Some((year, month, day)) = local_day(text, say) else { return String::new() };
    let at = say.locale.min(strings::MEDIUM_DATE.len() - 1);
    let month = strings::MEDIUM_MONTHS[at][(month as usize).clamp(1, 12) - 1];
    strings::fill(strings::MEDIUM_DATE[at], &[("y", &year.to_string()), ("m", month), ("dd", &format!("{day:02}")), ("d", &day.to_string())])
}

/// A date in figures alone, as the language writes one (Intl's numeric
/// year, month and day), from the service's "2026-03-09" or
/// "2026-03-09T08:00:00Z"; nothing for what is not a date.
pub fn numeric_date(text: &str, say: &Say) -> String {
    let Some((year, month, day)) = local_day(text, say) else { return String::new() };
    let at = say.locale.min(strings::NUMERIC_DATE.len() - 1);
    strings::fill(strings::NUMERIC_DATE[at], &[("y", &year.to_string()), ("nn", &format!("{month:02}")), ("n", &month.to_string()), ("dd", &format!("{day:02}")), ("d", &day.to_string())])
}

/// The day here of a service's date, with or without its time.
fn local_day(text: &str, say: &Say) -> Option<(i64, i64, i64)> {
    let text = text.trim();
    let (date, time) = match text.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (text, None),
    };
    let mut parts = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (Some(Some(year)), Some(Some(month)), Some(Some(day))) = (parts.next(), parts.next(), parts.next()) else { return None };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let midnight = crate::zones::days(year, month, day) * 86_400;
    let local = match time {
        // A day alone is that day at Greenwich.
        None => midnight + say.utc_offset as i64 * 60,
        Some(time) => {
            // "08:00:00", then nothing (the clock here), "Z" or "+02:00".
            let at = time.find(['Z', '+', '-']).unwrap_or(time.len());
            let (clock, zone) = time.split_at(at);
            let mut seconds = 0;
            for (n, part) in clock.split(':').take(3).enumerate() {
                let whole = part.split('.').next().unwrap_or("").parse::<i64>().unwrap_or(0);
                seconds += whole * [3600, 60, 1][n];
            }
            match zone {
                "" => midnight + seconds,
                "Z" => midnight + seconds + say.utc_offset as i64 * 60,
                _ => {
                    let digits: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
                    let hours = digits.get(..2).and_then(|h| h.parse::<i64>().ok()).unwrap_or(0);
                    let minutes = digits.get(2..4).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0);
                    let ahead = (hours * 60 + minutes) * if zone.starts_with('-') { -1 } else { 1 };
                    midnight + seconds - ahead * 60 + say.utc_offset as i64 * 60
                }
            }
        }
    };
    Some(crate::zones::date_of(local))
}

/// The lines under a piece of music, each with what it is: a queue track
/// is Song, Artist, Album; a broadcast Station, On Now, Song, Artist,
/// Information; a chapter Chapter, Author, Narrator, Book; an episode
/// Episode, Podcast, Release Date; a soundbar on TV its input and its
/// signal. A line with nothing to say is left out (CR300's nowLines).
pub fn now_lines(tr: &Transport, provider: Option<&Provider>, say: &Say) -> Vec<(Key, String)> {
    let p = |pick: fn(&Provider) -> &String| provider.map(|p| pick(p).as_str()).unwrap_or("");
    let lines: Vec<(Key, String)> = if tr.source == "tv" {
        let signal = tv_signal_line(tr, say);
        let about = if tr.tv_signal == Some(false) { Key::LineInformation } else { Key::LineTvFormat };
        vec![(Key::SourceTv, first(&[&tr.tv_input, say.t(Key::SourceTv)]).to_owned()), (about, signal)]
    } else if audiobook(tr, provider) {
        vec![
            (Key::LineChapter, first(&[p(|p| &p.title), &tr.title]).to_owned()),
            (Key::InfoAuthor, first(&[p(|p| &p.author), &tr.artist]).to_owned()),
            (Key::LineNarrator, first(&[p(|p| &p.narrator), &tr.narrator]).to_owned()),
            (Key::InfoBook, first(&[p(|p| &p.book), &tr.book, &tr.container_title]).to_owned()),
        ]
    } else if provider.is_some_and(|p| p.semantic_type.starts_with("episode.")) {
        let released = p(|p| &p.release_date);
        let date = if !released.is_empty() && !released.starts_with("0001") { medium_date(released, say) } else { String::new() };
        vec![
            (Key::InfoEpisode, first(&[p(|p| &p.title), &tr.title]).to_owned()),
            (Key::InfoPodcast, first(&[p(|p| &p.podcast), p(|p| &p.artist)]).to_owned()),
            (Key::LineReleaseDate, date),
        ]
    } else if broadcast(tr) {
        let info = if placeholder(&tr.stream_content) { String::new() } else { stream_text(&tr.stream_content, say) };
        let song = station_song(tr);
        vec![
            (Key::LineStation, first(&[&tr.container_title, &tr.title]).to_owned()),
            (Key::LineOnNow, tr.stream_show.clone()),
            (Key::InfoSong, song.to_owned()),
            (Key::InfoArtist, if song.is_empty() { String::new() } else { tr.artist.clone() }),
            (Key::LineInformation, info),
        ]
    } else {
        let file = stream_file_name(&tr.track_uri);
        vec![(Key::InfoSong, first(&[&tr.title, &file]).to_owned()), (Key::InfoArtist, tr.artist.clone()), (Key::InfoAlbum, tr.album.clone())]
    };
    lines.into_iter().filter(|(_, value)| !value.is_empty()).collect()
}

/// Whether Now Playing has something to show: a room can hold a source
/// and still have nothing to say about it (CR300's `shown`).
pub fn shown(tr: &Transport, lines: &[(Key, String)]) -> bool {
    tr.loaded() && !lines.is_empty()
}

/// The lines Now Playing draws: the first three of what there is to say,
/// or that no music is selected (CR300's `values.slice(0, 3)`).
pub fn now_values(tr: &Transport, provider: Option<&Provider>, say: &Say) -> Vec<String> {
    let lines = now_lines(tr, provider, say);
    if shown(tr, &lines) { lines.into_iter().take(3).map(|(_, value)| value).collect() } else { vec![say.t(Key::NoMusicNow).to_owned()] }
}

/// One line naming what plays and one naming who, for the rooms list
/// (CR300's nowSummary).
pub fn now_summary(tr: &Transport, say: &Say) -> (String, String) {
    if tr.source == "tv" {
        return (say.t(Key::SourceTv).to_owned(), dotted(&[&tr.tv_input, &tv_signal_line(tr, say)]));
    }
    if tr.source == "line_in" {
        return (say.t(Key::SourceLineIn).to_owned(), tr.container_title.clone());
    }
    // A stopped station has no track, only the station it will play.
    if tr.track_uri.is_empty() && !tr.media_uri.is_empty() && station_source(tr) && !tr.container_title.is_empty() {
        return (tr.container_title.clone(), service_shown(tr));
    }
    if broadcast(tr) {
        let info = if placeholder(&tr.stream_content) { String::new() } else { stream_text(&tr.stream_content, say) };
        let song = station_song(tr);
        let named = if song.is_empty() { String::new() } else { format!("{song} \u{b7} {}", tr.artist) };
        return (first(&[&tr.container_title, &tr.title]).to_owned(), first(&[&tr.stream_show, &named, &info]).to_owned());
    }
    let file = stream_file_name(&tr.track_uri);
    let stream = if tr.stream_content.is_empty() { String::new() } else { stream_text(&tr.stream_content, say) };
    (first(&[&tr.title, &file, &stream]).to_owned(), dotted(&[&tr.artist, &tr.album]))
}

/// What a room's row says under its name: what plays and who, or that no
/// music is selected (the row of CR300's Home).
pub fn room_line(tr: &Transport, say: &Say) -> String {
    let (title, sub) = now_summary(tr, say);
    let line = if crate::model::has_music(tr) { dotted(&[&title, &sub]) } else { String::new() };
    if line.is_empty() { say.t(Key::NoMusic).to_owned() } else { line }
}

/// The name of a kind of source (Sonora's `source.` strings).
fn source_key(source: &str) -> Option<Key> {
    Some(match source {
        "" => return None,
        "queue" => Key::SourceQueue,
        "grouped" => Key::SourceGrouped,
        "line_in" => Key::SourceLineIn,
        "radio" | "service_stream" | "service_radio" | "service_hls" => Key::SourceRadio,
        "service_track" => Key::SourceServiceTrack,
        "service_container" => Key::SourceServiceContainer,
        "library_track" => Key::SourceLibraryTrack,
        "http_stream" => Key::SourceStream,
        "external_session" => Key::SourceExternal,
        "tv" => Key::SourceTv,
        "playlist" => Key::SourcePlaylist,
        "idle" => Key::SourceIdle,
        _ => Key::SourceUnknown,
    })
}

/// The service by its own name, with the system whose account it is where
/// This device could be playing from either.
pub fn service_shown(tr: &Transport) -> String {
    if tr.service_name.is_empty() || tr.service_system.is_empty() { tr.service_name.clone() } else { format!("{} ({})", tr.service_name, tr.service_system) }
}

/// Where the music comes from: the service by its own name, else the kind
/// of source (CR300's `source`).
pub fn source_name(tr: &Transport, say: &Say) -> String {
    if !tr.service_name.is_empty() {
        return service_shown(tr);
    }
    source_key(&tr.source).map(|k| say.t(k).to_owned()).unwrap_or_default()
}

/// The place in the queue, "3 / 12": never for a Connect session, whose
/// queue is Spotify's and which the speaker counts as one song.
fn place_in_queue(tr: &Transport) -> String {
    if !connect_session(tr) && tr.track_number > 0 && tr.queue_length > 0 { format!("{} / {}", tr.track_number, tr.queue_length) } else { String::new() }
}

/// The place Now Playing shows beside the source: the queue's, while the
/// queue plays and the page has something to show (CR300's `place`).
pub fn place(tr: &Transport, shown: bool) -> String {
    if shown && tr.source == "queue" { place_in_queue(tr) } else { String::new() }
}

/// Now Playing's source line: the source, and the place in the queue.
pub fn source_line(tr: &Transport, shown: bool, say: &Say) -> String {
    [source_name(tr, say), place(tr, shown)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  \u{b7}  ")
}

/// The station a song comes from, for the line beside or under the
/// service's name; nothing where `said`, the page's other words, has it
/// already. A station is told by its source or by what the room was set
/// to play (CR300's stationOf).
pub fn station_of(tr: &Transport, said: &[&str]) -> String {
    const STATION_MEDIA: [&str; 6] = ["x-sonosapi-radio:", "x-sonosapi-stream:", "x-sonosapi-hls:", "x-rincon-mp3radio:", "aac:", "hls-radio:"];
    let station = station_source(tr) || STATION_MEDIA.iter().any(|p| tr.media_uri.starts_with(p));
    let name = if station { tr.container_title.trim() } else { "" };
    let lower = name.to_lowercase();
    if !name.is_empty() && !said.iter().any(|word| word.trim().to_lowercase() == lower) { name.to_owned() } else { String::new() }
}

/// The station line of Now Playing, from the transport alone: nothing
/// while the page has nothing to show.
pub fn station_line(tr: &Transport, provider: Option<&Provider>, say: &Say) -> String {
    let lines = now_lines(tr, provider, say);
    if !shown(tr, &lines) {
        return String::new();
    }
    let source = source_name(tr, say);
    let said: Vec<&str> = std::iter::once(source.as_str()).chain(lines.iter().map(|(_, value)| value.as_str())).collect();
    station_of(tr, &said)
}

/// A song beside the one that plays, as its line names it.
pub fn named(title: &str, artist: &str) -> String {
    dotted(&[title, artist])
}

/// Where Now Playing's Next line comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// The song the speaker says comes next in a Connect session, if it
    /// says one.
    Said(String),
    /// The queue's song after this one: the one at this place, from 0.
    Queue(u32),
    None,
}

/// What plays next (CR300's nextTrack).
pub fn next_track(tr: &Transport) -> Next {
    if connect_session(tr) {
        if tr.next_title.is_empty() { Next::None } else { Next::Said(named(&tr.next_title, &tr.next_artist)) }
    } else if tr.source == "queue" {
        Next::Queue(tr.track_number)
    } else {
        Next::None
    }
}

/// The place, from 0, of the queue's song before this one, where there is
/// one (CR300's prevTrack).
pub fn previous_track(tr: &Transport) -> Option<u32> {
    (!connect_session(tr) && tr.source == "queue" && tr.track_number > 1).then(|| tr.track_number - 2)
}

/// The places, from 0, of the queue's songs on either side of this one for
/// the lyrics page, which asks only that the queue plays (CR300's
/// LyricsWindow).
pub fn lyrics_around(tr: &Transport) -> (Option<u32>, Option<u32>) {
    let at = if tr.source == "queue" { tr.track_number } else { 0 };
    ((at > 1).then(|| at - 2), (at > 0).then_some(at))
}

/// Whether the room's own queue is what plays, or a session that leaves
/// it be (CR300's `inUse`).
pub fn queue_in_use(tr: &Transport) -> bool {
    (tr.source == "queue" && !connect_session(tr)) || tr.source == "external_session"
}

/// The queue page's heading: with "(Not in Use)" while something other
/// than the queue plays (CR300's QueueProgram).
pub fn queue_heading(tr: &Transport, say: &Say) -> String {
    if queue_in_use(tr) || !tr.loaded() { say.t(Key::Queue).to_owned() } else { format!("{} {}", say.t(Key::Queue), say.t(Key::QueueNotInUse)) }
}

/// Where the music in the queue comes from, and the place in it, at the
/// foot of the queue page while the queue is in use (CR300's QueueFrom).
pub fn queue_from(tr: &Transport, say: &Say) -> String {
    if !queue_in_use(tr) {
        return String::new();
    }
    [source_name(tr, say), place_in_queue(tr)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  \u{b7}  ")
}

/// A stream with no end (Sonora's isLiveStream): a broadcast whatever
/// length the speaker reports for it, and anything with no length.
pub fn live(tr: &Transport) -> bool {
    tr.media_uri.starts_with("x-sonosapi-stream:") || tr.media_uri.starts_with("x-sonosapi-hls:") || matches!(tr.track_duration.as_str(), "" | "0:00:00" | "NOT_IMPLEMENTED")
}

/// The length of what plays in seconds, or 0 for a live stream (Sonora's
/// useElapsed).
pub fn duration(tr: &Transport) -> f32 {
    if live(tr) { 0.0 } else { parse_time(&tr.track_duration).unwrap_or(0.0) }
}

/// Whether the place in the song can be set (CR300's `seekable`).
pub fn seekable(tr: &Transport) -> bool {
    duration(tr) > 0.0 && tr.can_seek && tr.state != "STOPPED"
}

/// The place in the song, `at` seconds in: the time gone, the time left,
/// and how much of the line is filled, from 0 to 1. With no length the
/// times are "--:--", a live stream that is loaded says so in place of
/// the first, and its line is full while it plays (CR300's Seek).
pub fn seek(tr: &Transport, at: f32, say: &Say) -> (String, String, f32) {
    let length = duration(tr);
    if length > 0.0 {
        // Whole seconds, as CR300 counts them: the two times add up.
        let at = at.floor().clamp(0.0, length);
        return (format_time(at), format!("-{}", format_time(length - at)), at / length);
    }
    let live = live(tr);
    let gone = if live && tr.loaded() { say.t(Key::Live) } else { "--:--" };
    (gone.to_owned(), "--:--".to_owned(), if live && tr.state == "PLAYING" { 1.0 } else { 0.0 })
}

/// The tags saying what the audio is, while a track is loaded and plays
/// or is paused, and never for the television (CR300's FormatTags).
pub fn format_tags(tr: &Transport) -> Option<crate::audio_format::Format> {
    let show = tr.loaded() && tr.source != "tv" && (playing(tr) || tr.state == "PAUSED_PLAYBACK");
    if show { crate::audio_format::of(tr) } else { None }
}

/// The two lines Group Rooms says its music in (Sonora's twoLineMetadata):
/// a track is its title over its artist, a station with no track of its
/// own its source over its name, a service's radio its name alone.
pub fn two_lines(tr: &Transport, say: &Say) -> (String, String) {
    if tr.source == "tv" {
        return (say.t(Key::SourceTv).to_owned(), tr.tv_input.clone());
    }
    let station = if station_source(tr) { first(&[&tr.container_title, &tr.title]) } else { "" };
    let hls_radio = tr.track_uri.starts_with("hls-radio:");
    if !station.is_empty() && (hls_radio || (tr.artist.is_empty() && (tr.title.is_empty() || tr.title == station))) {
        if tr.source == "service_radio" {
            return (station.to_owned(), String::new());
        }
        return (source_key(&tr.source).map(|k| say.t(k).to_owned()).unwrap_or_default(), station.to_owned());
    }
    if !tr.title.is_empty() {
        return (tr.title.clone(), tr.artist.clone());
    }
    let streamed = stream_text(&tr.stream_content, say);
    if !streamed.is_empty() {
        return (streamed, String::new());
    }
    (stream_file_name(&tr.track_uri), String::new())
}

/// What Group Rooms says the rooms chosen will play.
pub fn group_line(tr: &Transport, say: &Say) -> String {
    let (one, two) = two_lines(tr, say);
    let line = dotted(&[&one, &two]);
    if line.is_empty() { say.t(Key::NoMusic).to_owned() } else { line }
}

/// The picture a style in motion is told of: the album, else the station,
/// else the song (CR300's MotionWall).
pub fn motion_subject(tr: &Transport) -> &str {
    first(&[&tr.album, &tr.container_title, &tr.title])
}

/// A transport with any title, artist or album that is an address the
/// speakers play from put by. This rule is Sonora Pocket's own, not
/// CR300's: a speaker that has not yet read a song's tags gives its
/// address as its title, and an address is never shown as words here.
pub fn without_addresses(tr: &Transport) -> Cow<'_, Transport> {
    use crate::model::is_uri;
    if !is_uri(&tr.title) && !is_uri(&tr.artist) && !is_uri(&tr.album) && !is_uri(&tr.next_title) {
        return Cow::Borrowed(tr);
    }
    let mut clean = tr.clone();
    for words in [&mut clean.title, &mut clean.artist, &mut clean.album, &mut clean.next_title] {
        if is_uri(words) {
            words.clear();
        }
    }
    Cow::Owned(clean)
}

#[cfg(test)]
mod tests;
