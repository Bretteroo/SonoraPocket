// SPDX-License-Identifier: AGPL-3.0-only

//! What a service asks to be told of the listening to a station of its own
//! (after Sonora's playReports.js).
//!
//! A speaker reports each song it plays: once it has begun, every so often
//! where the service wants that, and when it is over, with how long it was
//! heard. The service pays for the song by it, and counts what an account may
//! still hear. In the player's own room the player keeps that count, and the
//! backend passes it on (`POST /api/stream/{session}/played`).

use std::hash::{BuildHasher, Hasher, RandomState};

use super::program::Program;

/// A song heard for less than this is not reported, as no speaker would. In
/// milliseconds, as everything here is.
const HEARD: f64 = 1000.0;
/// It is not told of more often than this.
const EVERY_MOST: f64 = 10_000.0;
/// Paused for this long, a song is over.
const GONE: f64 = 30.0 * 60.0 * 1000.0;
/// The most the backend takes for a time.
const MOST: f64 = 1e9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sound {
    Heard,
    /// It is to be heard, and isn't yet, or for a moment.
    Waits,
    Paused,
    /// There is nothing to go on with.
    Over,
}

/// How the room stands, in seconds.
pub(super) struct Stands<'a> {
    pub program: Option<&'a Program>,
    pub url: &'a str,
    pub sound: Sound,
    /// Where in the song it is, and where it was last told to begin.
    pub position: f32,
    pub from: f32,
    /// What the room has came because Next was pressed.
    pub skipped: bool,
}

/// A report: the session it goes to, and what it says.
#[derive(Debug, PartialEq)]
pub(super) struct Report {
    pub session: String,
    pub body: String,
}

/// The listening that is being counted.
#[derive(Default)]
pub(super) struct Plays {
    it: Option<Play>,
    /// The address and the place at which the last one was over. A song that
    /// goes on from there has been told of up to there.
    left: Option<(String, f64)>,
}

/// One playing of a song.
struct Play {
    session: String,
    item: String,
    url: String,
    /// A name for this playing of it, drawn at random: nothing in it says
    /// which player this is.
    name: String,
    /// Where it is, and where it was when the sound last began.
    position: f64,
    start: f64,
    /// The place the host was last told to begin at.
    from: f64,
    /// How much of it has been heard, and how long ago it began.
    heard: f64,
    since: f64,
    /// It is told of next with this much heard, and then every so often.
    next: f64,
    every: f64,
    presses: bool,
    sound: Sound,
    /// How long it has been paused.
    paused: f64,
}

fn name() -> String {
    let draw = || RandomState::new().build_hasher().finish();
    let (a, b) = (draw(), draw());
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, a >> 16 & 0xffff, a & 0xfff, b >> 48 & 0x3fff | 0x8000, b & 0xffff_ffff_ffff)
}

fn millis(seconds: f32) -> f64 {
    f64::from(seconds.max(0.0)) * 1000.0
}

impl Play {
    fn tell(&self, kind: &str, skipped: bool) -> Report {
        let time = |ms: f64| ms.round().clamp(0.0, MOST) as u64;
        let mut body = serde_json::json!({
            "item": self.item, "playing": self.name, "kind": kind,
            "position": time(self.position), "start": time(self.start), "played": time(self.heard), "since": time(self.since.max(self.heard)),
        });
        if skipped {
            body["skipped"] = true.into();
        }
        Report { session: self.session.clone(), body: body.to_string() }
    }

    /// It has been heard on to here.
    fn heard_to(&mut self, position: f64) {
        self.heard += (position - self.position).max(0.0);
        self.position = self.position.max(position);
    }
}

impl Plays {
    /// The room stands so. What there is to tell of it.
    pub fn follow(&mut self, now: &Stands) -> Vec<Report> {
        let mut told = Vec::new();
        let program = now.program.filter(|program| !program.session.is_empty() && !now.url.is_empty());
        let same = self.it.as_ref().zip(program).is_some_and(|(it, program)| it.session == program.session && it.item == program.item && it.url == now.url);
        if !same {
            told.extend(self.over(now.skipped));
        }
        let Some(program) = program else { return told };
        // Stopped, it is not gone on with, and the room is at its start by now.
        if now.sound == Sound::Over {
            told.extend(self.over(false));
            return told;
        }
        let (position, from) = (millis(now.position), millis(now.from));
        if self.it.is_none() && now.sound != Sound::Heard {
            return told;
        }
        let left = self.left.take().filter(|(url, at)| url == now.url && *at > from && *at <= position).map(|(_, at)| at);
        let it = self.it.get_or_insert_with(|| {
            let begun = left.unwrap_or(from);
            let every = program.every.filter(|every| *every > 0.0);
            Play {
                session: program.session.clone(),
                item: program.item.clone(),
                url: now.url.to_owned(),
                name: name(),
                position: begun,
                start: begun,
                from,
                heard: 0.0,
                since: 0.0,
                next: match program.first {
                    None => every.unwrap_or(f64::INFINITY),
                    Some(first) if first > 0.0 => first.max(HEARD),
                    Some(_) => 0.0,
                },
                every: every.map_or(0.0, |every| every.max(EVERY_MOST)),
                presses: program.presses,
                sound: Sound::Heard,
                paused: 0.0,
            }
        });
        // The owner has moved within it, or it was begun again elsewhere.
        if it.from != from {
            (it.from, it.position, it.start) = (from, from, from);
        } else if position + HEARD < it.position {
            (it.position, it.start) = (position, position);
        }
        let was = std::mem::replace(&mut it.sound, now.sound);
        let played = was == Sound::Paused && now.sound != Sound::Paused;
        if played || (was != Sound::Heard && now.sound == Sound::Heard) {
            it.start = it.position;
        }
        if played {
            it.paused = 0.0;
            if it.presses {
                told.push(it.tell("play", false));
            }
        }
        it.heard_to(position);
        if was != Sound::Paused && now.sound == Sound::Paused && it.presses {
            told.push(it.tell("pause", false));
        }
        if now.sound == Sound::Heard && it.heard >= it.next {
            told.push(it.tell("update", false));
            it.next = if it.every > 0.0 { it.next + it.every * ((it.heard - it.next + 1.0) / it.every).ceil().max(1.0) } else { f64::INFINITY };
        }
        told
    }

    /// The song has been heard to its end, which is at `length`. The last look
    /// at it was a moment before that.
    pub fn ends(&mut self, length: f32) {
        let end = millis(length);
        if let Some(it) = self.it.as_mut().filter(|it| it.sound == Sound::Heard && (0.0..HEARD).contains(&(end - it.position))) {
            it.heard_to(end);
        }
    }

    /// So many seconds go by.
    pub fn passes(&mut self, seconds: f32) -> Vec<Report> {
        let Some(it) = &mut self.it else { return Vec::new() };
        it.since += millis(seconds);
        if it.sound != Sound::Paused {
            return Vec::new();
        }
        it.paused += millis(seconds);
        if it.paused < GONE { Vec::new() } else { self.over(false) }
    }

    /// That was all of it, because the owner has `skipped` it or not.
    pub fn over(&mut self, skipped: bool) -> Vec<Report> {
        let Some(it) = self.it.take() else { return Vec::new() };
        let told = (it.heard > HEARD).then(|| it.tell("final", skipped));
        self.left = Some((it.url, it.position));
        told.into_iter().collect()
    }
}
