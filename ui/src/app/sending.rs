// SPDX-License-Identifier: AGPL-3.0-only

//! Music on its way to a room, and what is said of it.
//!
//! What is played by its songs, such as a playlist its service gives no
//! address for, goes one song at a time, the next once the room has the one
//! before. Playing is said at once, as a stream can take seconds to start,
//! and taken back where the room refuses it. Music for the queue is said to
//! be there once it is. (CR300's `playItems`, and its Library.)

use std::collections::VecDeque;

use super::*;

/// One press to play or to queue something.
pub(super) struct Sending {
    /// What was pressed, and for which room. Nothing, where a second press is
    /// a request of its own.
    press: String,
    /// The room it is for: a speaker's, or this player's own.
    room: String,
    /// The song the room has been asked to take, and those that follow it,
    /// each the body of its command.
    song: String,
    left: VecDeque<String>,
    /// What this player's own room still has to hear before it has the song.
    asks: Vec<u64>,
    /// It is to play, and not only to go into the queue.
    plays: bool,
    /// The first song has been taken.
    begun: bool,
    words: String,
}

fn source_path(room: &str) -> String {
    format!("/api/zones/{}/source", encode(room))
}

/// The command that gives a room something to play. `extra` says how.
pub(super) fn source_body(item: &Item, extra: &str) -> String {
    let kind = if item.kind.is_empty() { &item.item_type } else { &item.kind };
    format!(
        "{{\"uri\":{},\"metadata\":{},\"title\":{},\"kind\":{}{extra}}}",
        json_string(&item.uri),
        json_string(&item.metadata),
        json_string(&item.title),
        json_string(kind)
    )
}

impl App {
    /// Whether what this press asked for is still on its way. Pressed again
    /// meanwhile, it is the same request and not another (Sonora's Library).
    pub(super) fn is_sending(&self, press: &str) -> bool {
        // This player's own room lets go of a song when it is stopped, or when
        // something else is chosen.
        let asked = self.local_asked(0);
        self.sending.iter().any(|s| s.press == press && (s.room != LOCAL_UUID || s.asks.iter().any(|ask| asked.contains(ask))))
    }

    /// Send the room in hand these songs, in this order. `words` are said of
    /// them all.
    pub(super) fn send_music(&mut self, press: String, songs: Vec<String>, plays: bool, words: String) {
        let Some(room) = self.controlled().map(|z| z.uuid.clone()) else { return };
        if plays {
            self.show_toast(words.clone());
        }
        self.send_song(Sending { press, room, song: String::new(), left: songs.into(), asks: Vec::new(), plays, begun: false, words });
    }

    fn send_song(&mut self, mut sending: Sending) {
        let Some(song) = sending.left.pop_front() else { return };
        if sending.room == LOCAL_UUID {
            let from = self.next_id;
            self.local_command("source", &song);
            sending.asks = self.local_asked(from);
            if sending.asks.is_empty() {
                return;
            }
        } else {
            self.post(source_path(&sending.room), song.clone());
        }
        sending.song = song;
        self.sending.push(sending);
    }

    /// The room has the song it was sent last, or has refused it.
    fn song_sent(&mut self, mut sending: Sending, taken: bool) {
        // The songs after one that plays go on without any that is refused.
        if !taken && !(sending.plays && sending.begun) {
            if sending.plays && self.toast == sending.words {
                self.put_toast_away();
            }
            return;
        }
        sending.begun = true;
        if !sending.left.is_empty() {
            return self.send_song(sending);
        }
        if !sending.plays {
            self.show_toast(sending.words);
        }
    }

    /// A speaker has answered a command, which may be a song it was sent.
    pub(super) fn song_answered(&mut self, path: &str, body: &str, taken: bool) {
        if let Some(at) = self.sending.iter().position(|s| s.song == body && path == source_path(&s.room)) {
            let sending = self.sending.remove(at);
            self.song_sent(sending, taken);
        }
    }

    /// The address of the song that this player's own room asked `token`
    /// for.
    pub(super) fn own_song(&self, token: u64) -> String {
        let song = self.sending.iter().find(|s| s.asks.contains(&token)).map(|s| s.song.as_str());
        let body: serde_json::Value = song.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        body["uri"].as_str().unwrap_or("").to_owned()
    }

    /// This player's own room has heard the answer to `token`. What it had
    /// to ask next has the numbers from `from` on.
    pub(super) fn own_song_answered(&mut self, token: u64, from: u64, refused: bool) {
        if let Some(at) = self.sending.iter().position(|s| s.asks.contains(&token)) {
            let mut sending = self.sending.remove(at);
            sending.asks.retain(|ask| *ask != token);
            sending.asks.extend(self.local_asked(from));
            if refused || sending.asks.is_empty() {
                self.song_sent(sending, !refused);
            } else {
                self.sending.insert(at, sending);
            }
        }
        // Something chosen since then plays instead.
        let asked = self.local_asked(0);
        self.sending.retain(|s| s.room != LOCAL_UUID || s.asks.iter().any(|ask| asked.contains(ask)));
    }
}
