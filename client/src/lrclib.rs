// SPDX-License-Identifier: AGPL-3.0-only

//! Song lyrics from LRCLIB (https://lrclib.net), asked by the player
//! itself, as Sonora's browser asks (its lib/lrclib.js): a free,
//! community-kept library with no account and no key. Only made while the
//! lyrics are open, and only once their owner has agreed to it; the answers
//! are kept in memory and nowhere else.
//!
//! Finding the song: the exact lookup with title, artist, album and length,
//! then searches on the title and artist, then on the title without what
//! services add to it and the first of several artists. Asked politely:
//! one request at a time, a moment apart, and a 429 or 503 holds every
//! request for as long as its Retry-After says.

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sonora_ui::lyrics::{self, Answer, Song};

const API: &str = "https://lrclib.net/api";
const GAP: Duration = Duration::from_millis(1100);
const LONGEST: f32 = 3600.0;

/// Who is asking, as LRCLIB asks clients to say.
fn client_name() -> String {
    format!("Sonora-Pocket/{} (https://github.com/Bretteroo/SonoraPocket)", env!("CARGO_PKG_VERSION"))
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

enum Got {
    Found(Value),
    Missing,
    /// Asked for quiet: stop.
    Limited,
    Failed,
}

struct Pacer {
    api: String,
    agent: ureq::Agent,
    next: Instant,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build()
}

impl Pacer {
    fn ask(&mut self, path: &str, params: &[(&str, &str)]) -> Got {
        let query: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
        let url = format!("{}{path}?{}", self.api, query.join("&"));
        for attempt in 1..=2 {
            let now = Instant::now();
            if self.next > now {
                thread::sleep(self.next - now);
            }
            let result = self.agent.get(&url).set("User-Agent", &client_name()).call();
            self.next = self.next.max(Instant::now() + GAP);
            match result {
                Ok(response) => return response.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).map_or(Got::Failed, Got::Found),
                Err(ureq::Error::Status(404, _)) => return Got::Missing,
                Err(ureq::Error::Status(code, response)) => {
                    let wait = response.header("Retry-After").and_then(|s| s.parse::<u64>().ok()).unwrap_or(if code == 429 { 30 } else { 1 });
                    if code == 429 || code == 503 {
                        self.next = self.next.max(Instant::now() + Duration::from_secs(wait));
                    }
                    if code == 429 {
                        return Got::Limited;
                    }
                    if code >= 500 && attempt == 1 {
                        continue;
                    }
                    return Got::Failed;
                }
                Err(ureq::Error::Transport(_)) => return Got::Failed,
            }
        }
        Got::Failed
    }

    fn find(&mut self, title: &str, artist: &str, album: &str, duration: f32) -> Option<Answer> {
        let mut failed = false;
        let seconds = duration.round();
        if !album.is_empty() && (1.0..=LONGEST).contains(&seconds) {
            let seconds = (seconds as u32).to_string();
            match self.ask("/get", &[("track_name", title), ("artist_name", artist), ("album_name", album), ("duration", &seconds)]) {
                Got::Found(entry) => return Some(lyrics::from_get(&entry)),
                Got::Missing => {}
                Got::Limited => return Some(Answer::Error),
                Got::Failed => failed = true,
            }
        }
        let mut searched: Vec<(String, String)> = Vec::new();
        for pair in [(title.to_owned(), artist.to_owned()), (lyrics::plain_title(title), artist.to_owned()), (lyrics::plain_title(title), lyrics::first_artist(artist))] {
            if searched.contains(&pair) {
                continue;
            }
            match self.ask("/search", &[("track_name", &pair.0), ("artist_name", &pair.1)]) {
                Got::Found(results) => {
                    if let Some(found) = lyrics::pick(&results, duration, album) {
                        return Some(found);
                    }
                }
                Got::Missing => {}
                Got::Limited => return Some(Answer::Error),
                Got::Failed => failed = true,
            }
            searched.push(pair);
        }
        failed.then_some(Answer::Error)
    }
}

/// Look songs up as they are asked for, one at a time, answering each
/// through `answer`. A song already answered is answered again from memory.
pub fn run(queue: Receiver<(u64, Song)>, answer: impl Fn(u64, Answer)) {
    look_up(API, queue, answer);
}

fn look_up(api: &str, queue: Receiver<(u64, Song)>, answer: impl Fn(u64, Answer)) {
    let mut pacer = Pacer { api: api.to_owned(), agent: agent(), next: Instant::now() };
    let mut kept: HashMap<String, Answer> = HashMap::new();
    while let Ok((token, song)) = queue.recv() {
        let key = song.key();
        if let Some(found) = kept.get(&key) {
            answer(token, found.clone());
            continue;
        }
        // A connection kept since the song before may have died in the
        // player's sleep, and asking over it would wait in vain.
        pacer.agent = agent();
        let mut found = pacer.find(&song.title, &song.artist, &song.album, song.duration);
        if found.is_none() {
            if let Some((title, artist)) = &song.turned {
                found = pacer.find(title, artist, "", 0.0);
            }
        }
        let found = found.unwrap_or(Answer::None);
        // A failure is not kept, so the next opening tries again.
        if found != Answer::Error {
            kept.insert(key, found.clone());
        }
        answer(token, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc::channel;

    #[test]
    fn a_connection_that_died_since_the_last_song_is_not_waited_on() {
        // One answer comes over each connection, and then nothing more, as
        // over one that was lost while the player slept.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", server.local_addr().unwrap());
        thread::spawn(move || {
            let mut silent = Vec::new();
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 2048]);
                let words = r#"{"plainLyrics":"La la"}"#;
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{words}", words.len()).unwrap();
                silent.push(stream);
            }
        });
        let (songs, queue) = channel();
        let (found, heard) = channel();
        thread::spawn(move || look_up(&api, queue, |token, answer| found.send((token, answer)).unwrap()));
        for token in 1..=2 {
            let song = Song { title: format!("Song {token}"), artist: "The Gulls".into(), album: "Low Tide".into(), duration: 200.0, unmeasured: false, placed: false, turned: None };
            songs.send((token, song)).unwrap();
            assert_eq!(heard.recv_timeout(Duration::from_secs(8)), Ok((token, Answer::Plain("La la".into()))));
        }
    }
}
