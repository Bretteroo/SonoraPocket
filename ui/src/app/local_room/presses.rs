// SPDX-License-Identifier: AGPL-3.0-only

//! What is pressed while the room waits for a song it was asked for: the
//! last press counts, Next and Previous go on from that song, and a Pause or
//! a Stop holds (after Sonora's localOutTurns.check).

use super::*;

mod goes_on;
mod lost;
mod played;
mod program;

/// The room, and the backend it asks. A question waits in `sent` until it is
/// answered, and those answered may come in any order.
struct Room {
    app: App,
    sent: Vec<(u64, String, serde_json::Value)>,
    /// The songs that can't be played, by their number.
    bad: Vec<usize>,
    /// The songs a station has served, and how many it has left.
    served: usize,
    left: usize,
    /// What services were told of the listening, each with its path.
    heard: Vec<(String, serde_json::Value)>,
    /// All that the host was told.
    out: Vec<LocalOut>,
    /// Whether the player is on its network, where it sees to one, and the
    /// last look at it that was asked for.
    net: Option<bool>,
    look: u32,
}

const SONGS: usize = 8;

fn rows() -> serde_json::Value {
    (0..SONGS).map(|n| serde_json::json!({ "id": format!("BQ:{}", n + 1), "title": format!("Song {n}"), "uri": format!("s{n}"), "sid": 9, "duration": "0:03:20" })).collect()
}

fn song(n: usize) -> serde_json::Value {
    serde_json::json!({ "url": format!("/u{n}"), "index": n, "session": "S", "track": { "title": format!("Song {n}"), "id": format!("s{n}"), "duration": 200 } })
}

fn refused(n: usize) -> serde_json::Value {
    serde_json::json!({ "url": "", "title": format!("Song {n}"), "reason": "service-refused", "service": "Harbor Music" })
}

impl Room {
    /// Song `at` of a list of eight plays, with nothing on its way.
    fn begun(mode: &str, at: usize) -> Room {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        let mut room = Room { app, sent: Vec::new(), bad: Vec::new(), served: 20, left: usize::MAX, heard: Vec::new(), out: Vec::new(), net: None, look: 0 };
        room.press("playmode", &format!(r#"{{"mode":"{mode}"}}"#));
        room.album("album", at);
        room
    }

    /// An album begins at song `at`, or shuffled, at one drawn for it. What
    /// was asked before is forgotten.
    fn album(&mut self, name: &str, at: usize) {
        self.press("source", &format!(r#"{{"uri":"x-rincon-cpcontainer:{name}?sid=9","title":"{name}"}}"#));
        let mut answer = song(at);
        answer["queue"] = rows();
        self.reply(self.sent.len() - 1, &answer);
        if self.at().1 != PLAYS {
            self.answer(self.sent.len() - 1);
        }
        self.forget();
    }

    /// A station plays its first song.
    fn station(&mut self) {
        self.press("source", r#"{"uri":"x-sonosapi-radio:st%3a1?sid=9","title":"Harbor Radio"}"#);
        self.reply(self.sent.len() - 1, &serde_json::json!({ "url": "/st", "session": "R", "track": { "title": "Station song", "duration": 100 } }));
        self.forget();
    }

    fn forget(&mut self) {
        self.sent.clear();
        self.out.clear();
    }

    /// What has come of the last thing done: the questions asked and what the
    /// host was told.
    fn settle(&mut self) {
        for request in self.app.take_requests() {
            match request {
                Request::Get { token, path } if !path.starts_with("/api/stream/format") => self.sent.push((token, path, serde_json::Value::Null)),
                Request::PostFor { path, body, .. } if path.ends_with("/played") => self.heard.push((path, serde_json::from_str(&body).unwrap())),
                Request::PostFor { token, path, body } => self.sent.push((token, path, serde_json::from_str(&body).unwrap())),
                _ => {}
            }
        }
        self.out.extend(self.app.take_local_out());
    }

    fn press(&mut self, verb: &str, body: &str) {
        self.app.local_command(verb, body);
        self.settle();
    }

    fn pick(&mut self, n: usize) {
        self.press("seek", &format!(r#"{{"track":{}}}"#, n + 1));
        self.app.local_ahead(n as u32 + 1);
    }

    fn next(&mut self) {
        self.press("transport/next", "{}");
    }

    fn previous(&mut self) {
        self.press("transport/previous", "{}");
    }

    fn play(&mut self) {
        self.press("transport/play", "{}");
    }

    fn pause(&mut self) {
        self.press("transport/pause", "{}");
    }

    fn stop(&mut self) {
        self.press("transport/stop", "{}");
    }

    /// The song playing has come to its end.
    fn ends(&mut self) {
        self.app.local_ended(false);
        self.settle();
    }

    fn reply(&mut self, i: usize, answer: &serde_json::Value) {
        self.app.event(Event::Reply { token: self.sent[i].0, result: Ok(answer.to_string()) });
        self.settle();
    }

    /// Time goes by, in which the player looks at its network when it is told
    /// to, and says how that is.
    fn passes(&mut self, seconds: f32) {
        let step = if seconds > 10.0 { 0.25 } else { 0.05 };
        for _ in 0..(seconds / step).round() as u32 {
            for request in self.app.take_wifi_requests() {
                if let wifi::Request::Look(number) = request {
                    self.look = number;
                }
            }
            if let Some(on) = self.net {
                self.app.set_wifi(Wifi { connected: on.then(|| "Harbor House".to_owned()), look: self.look, ..Default::default() });
            }
            self.app.tick(step);
            self.settle();
        }
    }

    /// Question `i` is answered as the backend would.
    fn answer(&mut self, i: usize) {
        let (_, path, body) = self.sent[i].clone();
        let answer = if let Some((_, index)) = path.split_once("&index=") {
            let n: usize = index.parse().unwrap();
            if self.bad.contains(&n) { refused(n) } else { song(n) }
        } else if path.ends_with("/turn") {
            let turns: Vec<usize> = body["turns"].as_array().unwrap().iter().map(|t| t.as_u64().unwrap() as usize).collect();
            turns.iter().find(|n| !self.bad.contains(n)).map_or_else(|| refused(turns[0]), |n| song(*n))
        } else if path.starts_with("/api/stream/next") {
            if self.left == 0 {
                serde_json::json!({ "url": "", "reason": "ended" })
            } else {
                self.left -= 1;
                self.served += 1;
                serde_json::json!({ "url": format!("/u{}", self.served), "session": "R", "track": { "title": format!("Song {}", self.served), "duration": 100 } })
            }
        } else if path == "/api/stream/rebuild" {
            serde_json::json!({ "session": "S", "queue": rows(), "index": body["index"], "playing": false, "reason": "" })
        } else {
            panic!("nothing answers {path}");
        };
        self.reply(i, &answer);
    }

    fn answer_all(&mut self) {
        let mut i = 0;
        while i < self.sent.len() {
            self.answer(i);
            i += 1;
        }
    }

    /// What the room shows: its song and its state.
    fn at(&self) -> (String, String) {
        let t = &self.app.controlled().unwrap().transport;
        (t.title.clone(), t.state.clone())
    }

    fn is(&self, song: &str, state: &str, what: &str) {
        assert_eq!(self.at(), (song.to_owned(), state.to_owned()), "{what}");
    }

    /// The songs the host was given, by their address.
    fn begun_with(&self) -> Vec<&str> {
        self.out.iter().filter_map(|out| match out {
            LocalOut::Play(url) | LocalOut::Follow(url) => Some(url.as_str()),
            _ => None,
        }).collect()
    }

    /// The host has sound to play and plays it.
    fn sounds(&self) -> bool {
        self.out.iter().fold(true, |sounds, out| match out {
            LocalOut::Play(_) | LocalOut::Follow(_) | LocalOut::Resume => true,
            LocalOut::Pause | LocalOut::Stop => false,
            _ => sounds,
        })
    }
}

const PLAYS: &str = "PLAYING";
const PAUSED: &str = "PAUSED_PLAYBACK";
const COMING: &str = "TRANSITIONING";
const STOPPED: &str = "STOPPED";

#[test]
fn of_two_songs_picked_the_last_one_plays() {
    for order in [[0, 1], [1, 0]] {
        let mut room = Room::begun("NORMAL", 0);
        room.pick(3);
        room.is("Song 3", COMING, "shown at once");
        room.pick(5);
        room.is("Song 5", COMING, "and so is the next");
        for i in order {
            room.answer(i);
        }
        room.is("Song 5", PLAYS, "");
        assert_eq!(room.begun_with(), ["/u5"], "song 3 is never begun");
    }
}

#[test]
fn a_song_picked_again_on_its_way_is_asked_for_once() {
    let mut room = Room::begun("NORMAL", 0);
    room.pick(3);
    room.pick(3);
    assert_eq!(room.sent.len(), 1);
    room.is("Song 3", COMING, "");
    // Held, it is asked for anew, and plays.
    room.pause();
    room.pick(3);
    assert_eq!(room.sent.len(), 2);
    room.answer_all();
    room.is("Song 3", PLAYS, "");
}

#[test]
fn each_press_of_next_is_a_song_on() {
    for order in [vec![0, 1], vec![1, 0], vec![0, 1, 2], vec![2, 0, 1]] {
        let mut room = Room::begun("NORMAL", 0);
        for _ in &order {
            room.next();
        }
        for i in &order {
            room.answer(*i);
        }
        room.is(&format!("Song {}", order.len()), PLAYS, &format!("answered {order:?}"));
    }
}

#[test]
fn each_press_of_next_is_a_turn_on_in_a_shuffled_list() {
    let mut room = Room::begun("SHUFFLE_NOREPEAT", 0);
    let order = room.app.local.as_ref().unwrap().turns();
    room.next();
    room.next();
    room.answer(1);
    room.answer(0);
    let mut heard = vec![room.app.local.as_ref().unwrap().index.unwrap()];
    while room.app.controlled().unwrap().transport.can_next {
        room.forget();
        room.next();
        room.answer(0);
        heard.push(room.app.local.as_ref().unwrap().index.unwrap());
    }
    assert_eq!(heard, order[2..], "and the rest keep their turns");
}

#[test]
fn next_and_previous_count_from_the_song_on_its_way() {
    let mut room = Room::begun("NORMAL", 0);
    room.pick(5);
    room.next();
    room.answer(1);
    room.answer(0);
    room.is("Song 6", PLAYS, "Next after picking 5");
    let mut room = Room::begun("NORMAL", 0);
    room.pick(5);
    room.previous();
    room.answer(1);
    room.answer(0);
    room.is("Song 4", PLAYS, "Previous after picking 5");
    let mut room = Room::begun("NORMAL", 5);
    room.next();
    room.next();
    assert!(!room.app.controlled().unwrap().transport.can_next, "none past the last while that is on its way");
}

#[test]
fn a_song_left_for_another_keeps_its_turn_in_a_shuffled_list() {
    let mut room = Room::begun("SHUFFLE_NOREPEAT", 0);
    let turns = room.app.local.as_ref().unwrap().turns();
    let (first, second) = (turns[4], turns[6]);
    room.pick(first);
    room.pick(second);
    room.answer_all();
    assert_eq!(room.app.local.as_ref().unwrap().index, Some(second));
    room.forget();
    room.next();
    assert_eq!(room.sent[0].2["turns"][0], first);
}

#[test]
fn pause_holds_the_song_on_its_way_and_play_lets_it_go_on() {
    for (what, title) in [("picked", "Song 3"), ("gone on to", "Song 1")] {
        let press = |room: &mut Room| if title == "Song 3" { room.pick(3) } else { room.next() };
        let mut room = Room::begun("NORMAL", 0);
        press(&mut room);
        room.pause();
        room.is(title, PAUSED, &format!("{what}: Pause is answered at once"));
        assert!(!room.sounds());
        room.answer(0);
        room.is(title, PAUSED, &format!("{what}: it comes in paused"));
        assert!(!room.sounds());
        room.play();
        room.is(title, PLAYS, &format!("{what}: and Play plays it"));
        assert_eq!((room.sent.len(), room.sounds()), (1, true), "the host had it");

        let mut room = Room::begun("NORMAL", 0);
        press(&mut room);
        room.pause();
        room.play();
        room.is(title, COMING, &format!("{what}: held no longer"));
        assert_eq!((room.sent.len(), room.sounds()), (1, true), "the song before it plays until it is here");
        room.answer(0);
        room.is(title, PLAYS, &format!("{what}: Pause and then Play"));
    }
}

#[test]
fn a_song_that_comes_in_paused_shows_its_length() {
    let mut room = Room::begun("NORMAL", 0);
    room.next();
    room.pause();
    // The service says none.
    let mut answer = song(1);
    answer["track"]["duration"] = 0.into();
    room.reply(0, &answer);
    let shown = |room: &Room| {
        let t = &room.app.zone(LOCAL_UUID).unwrap().transport;
        (t.track_duration.clone(), t.can_seek, room.at().1)
    };
    assert_eq!(shown(&room), (UNSAID.to_owned(), false, PAUSED.to_owned()));
    // The host has not looked at it yet, and then it has.
    room.app.local_says_length(0.0);
    assert_eq!(shown(&room), (UNSAID.to_owned(), false, PAUSED.to_owned()));
    room.app.local_says_length(228.4);
    assert_eq!(shown(&room), ("0:03:48".to_owned(), true, PAUSED.to_owned()));
    assert_eq!(room.app.settings.local_last.as_ref().unwrap().duration, "0:03:48");
    // Once, however often it is told.
    room.app.settings_dirty = false;
    room.app.local_says_length(228.4);
    assert!(!room.app.settings_dirty);
}

#[test]
fn pause_as_a_song_ends_holds_the_one_after_it() {
    let mut room = Room::begun("NORMAL", 0);
    room.ends();
    room.pause();
    room.is("Song 0", PAUSED, "");
    room.answer(0);
    room.is("Song 1", PAUSED, "");
    assert!(!room.sounds());
    // Paused in the song's last moment, too.
    let mut room = Room::begun("NORMAL", 0);
    room.pause();
    room.ends();
    room.answer(0);
    room.is("Song 1", PAUSED, "");
    assert!(!room.sounds());
}

#[test]
fn next_while_a_song_is_held_plays_the_one_after_it() {
    let mut room = Room::begun("NORMAL", 0);
    room.next();
    room.pause();
    room.next();
    room.answer_all();
    room.is("Song 2", PLAYS, "");
}

#[test]
fn stop_lets_go_of_the_song_on_its_way() {
    let mut room = Room::begun("NORMAL", 0);
    room.pick(3);
    room.stop();
    room.is("Song 0", PAUSED, "the room is where it was");
    room.answer(0);
    room.is("Song 0", PAUSED, "nothing begins");
    assert!(room.begun_with().is_empty() && !room.sounds());
    room.forget();
    room.play();
    room.is("Song 0", COMING, "Play is answered at once");
    room.answer_all();
    room.is("Song 0", PLAYS, "");
    room.forget();
    room.next();
    room.answer(0);
    room.is("Song 1", PLAYS, "Next counts from the song it stopped on");
}

#[test]
fn a_song_that_ends_while_another_is_on_its_way_asks_for_nothing() {
    let mut room = Room::begun("NORMAL", 0);
    room.pick(5);
    room.ends();
    assert_eq!(room.sent.len(), 1);
    room.is("Song 5", COMING, "");
    room.answer(0);
    room.is("Song 5", PLAYS, "");
    // One that fails is waited past as quietly.
    let mut room = Room::begun("NORMAL", 0);
    room.pick(5);
    room.app.local_ended(true);
    room.settle();
    assert_eq!((room.sent.len(), room.app.toast.as_str()), (1, ""));
}

#[test]
fn something_new_lets_go_of_a_song_picked_before_it() {
    let mut room = Room::begun("NORMAL", 0);
    room.pick(3);
    room.press("source", r#"{"uri":"x-rincon-cpcontainer:other?sid=9","title":"Other"}"#);
    room.is("Song 0", PLAYS, "the song picked is not shown any more");
    let mut album = song(7);
    album["queue"] = rows();
    room.reply(1, &album);
    room.answer(0);
    room.is("Song 7", PLAYS, "");
    assert_eq!(room.begun_with(), ["/u7"]);
}

#[test]
fn a_song_that_cannot_be_had_leaves_the_one_playing() {
    let mut room = Room::begun("NORMAL", 0);
    room.bad = vec![3];
    room.pick(3);
    room.answer(0);
    room.is("Song 0", PLAYS, "");
    assert!(room.out.is_empty());
    room.next();
    room.answer(1);
    room.is("Song 1", PLAYS, "and Next counts from it");
    // Paused meanwhile, that one is the one paused.
    let mut room = Room::begun("NORMAL", 0);
    room.bad = vec![3];
    room.pick(3);
    room.pause();
    room.answer(0);
    room.is("Song 0", PAUSED, "");
    room.play();
    assert_eq!((room.sent.len(), room.sounds()), (1, true), "and Play takes it up where it was");
}

#[test]
fn the_list_goes_on_where_a_song_ended_as_one_that_cannot_be_had_was_asked_for() {
    let mut room = Room::begun("NORMAL", 0);
    room.bad = vec![5];
    room.pick(5);
    room.ends();
    room.answer(0);
    room.answer(1);
    room.is("Song 1", PLAYS, "");
    // Paused by then, it stops.
    let mut room = Room::begun("NORMAL", 0);
    room.bad = vec![5];
    room.pick(5);
    room.ends();
    room.pause();
    room.answer(0);
    assert_eq!(room.sent.len(), 1);
    room.is("Song 0", PAUSED, "");
}

#[test]
fn each_press_of_next_is_one_more_of_a_stations_songs() {
    let mut room = Room::begun("NORMAL", 0);
    room.station();
    room.next();
    room.next();
    assert_eq!(room.sent.len(), 1, "one after the other");
    room.is("Station song", PLAYS, "");
    room.answer(0);
    assert_eq!(room.sent.len(), 2);
    room.answer(1);
    room.is("Song 22", PLAYS, "");
    assert_eq!(room.begun_with(), ["/u22"]);
    // Pressed on one that Pause held, it plays.
    room.forget();
    room.next();
    room.pause();
    room.next();
    room.answer_all();
    room.is("Song 24", PLAYS, "");
    // The last of a station or a book is not passed over for nothing.
    for lost in [false, true] {
        let mut room = Room::begun("NORMAL", 0);
        room.station();
        room.left = 1;
        room.next();
        room.next();
        room.answer(0);
        if lost {
            room.app.local_reply(room.sent[1].0, &Err("gone".into()));
            room.settle();
        } else {
            room.answer(1);
        }
        room.is("Song 21", PLAYS, "");
        assert_eq!(room.sent.len(), 2);
    }
}

#[test]
fn of_two_albums_the_last_one_asked_for_plays() {
    for order in [[0, 1], [1, 0]] {
        let mut room = Room::begun("NORMAL", 0);
        for name in ["older", "newer"] {
            room.press("source", &format!(r#"{{"uri":"x-rincon-cpcontainer:{name}?sid=9","title":"{name}"}}"#));
        }
        for i in order {
            let mut album = song(i);
            album["queue"] = rows();
            album["track"]["title"] = ["Older", "Newer"][i].into();
            room.reply(i, &album);
        }
        room.is("Newer", PLAYS, "");
        assert_eq!(room.begun_with(), ["/u1"]);
    }
    // One that Pause was pressed on comes in paused.
    let mut room = Room::begun("NORMAL", 0);
    room.press("source", r#"{"uri":"x-rincon-cpcontainer:new?sid=9","title":"new"}"#);
    room.pause();
    room.is("Song 0", PAUSED, "");
    let mut album = song(4);
    album["queue"] = rows();
    room.reply(0, &album);
    room.is("Song 4", PAUSED, "");
    assert!(!room.sounds());
    // One that came to nothing leaves the room as it was, and says why.
    let mut room = Room::begun("NORMAL", 0);
    room.press("source", r#"{"uri":"x-rincon-cpcontainer:new?sid=9","title":"new"}"#);
    room.reply(0, &refused(0));
    room.is("Song 0", PLAYS, "");
    assert!(matches!(room.app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
    // One let go of has nobody waiting for it.
    let mut room = Room::begun("NORMAL", 0);
    room.press("source", r#"{"uri":"x-rincon-cpcontainer:new?sid=9","title":"new"}"#);
    room.pick(4);
    room.reply(0, &refused(0));
    room.answer(1);
    room.is("Song 4", PLAYS, "a song picked since stands");
    assert!(!matches!(room.app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
}

#[test]
fn nothing_is_known_to_come_after_something_new() {
    let mut room = Room::begun("NORMAL", 3);
    room.press("source", r#"{"uri":"x-rincon-cpcontainer:new?sid=9","title":"new"}"#);
    room.forget();
    room.next();
    room.previous();
    assert!(room.sent.is_empty() && room.out.is_empty());
}

#[test]
fn a_song_played_from_a_page_goes_into_the_list_and_the_last_one_plays() {
    let mut room = Room::begun("NORMAL", 0);
    let track = |uri: &str| serde_json::json!({ "uri": uri, "title": uri, "metadata": "<upnp:class>object.item.audioItem.musicTrack</upnp:class>" }).to_string();
    room.press("source", &track("x-sonos-http:new%3a1.mp3?sid=9"));
    assert_eq!((&room.sent[0].2["action"], &room.sent[0].2["next"]), (&"add".into(), &true.into()));
    // The list takes it, and the room does not go to it.
    room.pick(5);
    let mut list = rows();
    list.as_array_mut().unwrap().insert(1, serde_json::json!({ "title": "New", "uri": "new:1", "sid": 9 }));
    room.reply(0, &serde_json::json!({ "queue": list, "index": 0, "playing": true }));
    assert_eq!((room.sent.len(), room.app.local_queue_rows().len()), (2, SONGS + 1));
    // Pause holds the next one through both its questions.
    let mut room = Room::begun("NORMAL", 0);
    room.press("source", &track("x-sonos-http:new%3a1.mp3?sid=9"));
    room.pause();
    room.reply(0, &serde_json::json!({ "queue": rows(), "index": 0, "playing": true }));
    room.answer(1);
    room.is("Song 1", PAUSED, "");
    assert!(!room.sounds());
}

/// Song 0 of the list in its last seconds, with crossfade on: the next one is
/// asked for.
fn near_its_end() -> Room {
    let mut room = Room::begun("NORMAL", 0);
    room.press("crossfade", r#"{"enabled":true}"#);
    room.forget();
    room.app.local_ending();
    room.settle();
    room.app.local_progress(188.0, 200.0, true);
    assert_eq!(room.sent.len(), 1);
    room.is("Song 0", PLAYS, "the room says nothing of it");
    room
}

#[test]
fn a_press_in_a_songs_last_seconds_counts_from_that_song() {
    // It follows, as it would have.
    let mut room = near_its_end();
    room.answer(0);
    room.is("Song 1", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Follow("/u1".into())]);
    // Next goes to that song and not past it, and cuts the last seconds.
    let mut room = near_its_end();
    room.next();
    room.answer(0);
    assert!(room.begun_with().is_empty());
    room.answer(1);
    room.is("Song 1", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Play("/u1".into())]);
    // Pause holds the song playing, which goes on to the next at its end.
    let mut room = near_its_end();
    room.pause();
    room.answer(0);
    room.is("Song 0", PAUSED, "");
    room.play();
    assert_eq!(room.out, [LocalOut::Pause, LocalOut::Resume], "with the seconds it has left");
    room.app.local_progress(199.0, 200.0, true);
    assert_eq!(room.sent.len(), 1);
    room.app.local_played_out();
    room.settle();
    assert_eq!(room.sent.len(), 2);
    room.answer(1);
    room.is("Song 1", PLAYS, "");
    // A move within it, or back to its top, is a move within that song.
    for press in [("seek", r#"{"position":"0:01:00"}"#), ("transport/previous", "{}")] {
        let mut room = near_its_end();
        room.press(press.0, press.1);
        room.answer(0);
        room.is("Song 0", PLAYS, press.0);
        assert!(matches!(room.out[..], [LocalOut::SeekTo(_)]), "{:?}", room.out);
        // It comes to its last seconds again.
        room.app.local_ending();
        room.settle();
        assert_eq!(room.sent.len(), 2);
    }
}

#[test]
fn a_song_that_ends_before_the_next_has_come_waits_for_it() {
    let mut room = near_its_end();
    room.app.local_played_out();
    room.settle();
    assert_eq!(room.sent.len(), 1);
    room.answer(0);
    room.is("Song 1", PLAYS, "");
    // Next then goes to that song too.
    let mut room = near_its_end();
    room.app.local_played_out();
    room.next();
    room.is("Song 1", COMING, "");
    room.answer(0);
    room.answer(1);
    room.is("Song 1", PLAYS, "");
}

#[test]
fn nothing_is_asked_for_early_in_a_room_that_is_paused_or_on_its_way_elsewhere() {
    let ending = |press: fn(&mut Room)| {
        let mut room = Room::begun("NORMAL", 0);
        room.press("crossfade", r#"{"enabled":true}"#);
        room.forget();
        press(&mut room);
        let sent = room.sent.len();
        room.app.local_ending();
        room.settle();
        assert_eq!(room.sent.len(), sent);
        room
    };
    // Paused as the last of the song was fetched: it stays paused, and goes
    // on at the end.
    let mut room = ending(Room::pause);
    room.is("Song 0", PAUSED, "");
    room.play();
    room.app.local_played_out();
    room.settle();
    room.answer(0);
    room.is("Song 1", PLAYS, "");
    // A song picked before is waited for, and the last seconds of this one
    // are cut by it.
    let mut room = ending(|room| room.pick(4));
    room.answer(0);
    room.is("Song 4", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Play("/u4".into())]);
    // Where it can't be had, the list goes on at this one's end.
    let mut room = ending(|room| {
        room.bad = vec![4];
        room.pick(4);
    });
    room.answer(0);
    room.is("Song 0", PLAYS, "");
    room.app.local_played_out();
    room.settle();
    room.answer(1);
    room.is("Song 1", PLAYS, "");
}

/// The app started again, with song 1 of the list to come back to.
fn started_again() -> Room {
    let mut before = Room::begun("NORMAL", 1);
    before.app.local_remember();
    let saved = serde_json::to_string(before.app.settings()).unwrap();
    let mut room = Room::begun("NORMAL", 0);
    room.app = App::new(serde_json::from_str(&saved).unwrap(), crate::device::TEST);
    room.app.set_local_player();
    room.app.set_room(LOCAL_UUID.to_owned());
    room.settle();
    room.forget();
    room.is("Song 1", PAUSED, "");
    room
}

#[test]
fn the_last_press_counts_while_the_list_is_given_back_after_a_start() {
    let after = |press: fn(&mut Room)| {
        let mut room = started_again();
        press(&mut room);
        assert_eq!(room.sent.len(), 1, "the list is given back once");
        room.answer_all();
        room
    };
    after(Room::play).is("Song 1", PLAYS, "Play");
    after(|room| room.pick(3)).is("Song 3", PLAYS, "a song picked");
    after(|room| {
        room.pick(3);
        room.pick(6);
    })
    .is("Song 6", PLAYS, "and another before it has begun");
    let room = after(|room| {
        room.play();
        room.is("Song 1", COMING, "Play is answered at once");
        room.pause();
        room.is("Song 1", PAUSED, "");
    });
    room.is("Song 1", PAUSED, "Pause while it is starting");
    assert!(!room.sounds());
    let room = after(|room| {
        room.play();
        room.stop();
    });
    room.is("Song 1", PAUSED, "Stop");
    assert!(room.begun_with().is_empty());
    after(|room| {
        room.play();
        room.next();
    })
    .is("Song 2", PLAYS, "Next counts from the song it is starting");
    // An edit made meanwhile is made after it, and neither is lost.
    let mut room = started_again();
    room.play();
    room.app.local_edit(Some(8));
    room.settle();
    assert_eq!(room.sent.len(), 1);
    room.answer(0);
    let asked: Vec<&str> = room.sent[1..].iter().map(|(_, path, _)| path.as_str()).collect();
    assert_eq!(asked, ["/api/stream/jump?session=S&index=1", "/api/stream/S/queue"]);
}

#[test]
fn an_edit_names_the_song_that_is_on() {
    let mut room = Room::begun("NORMAL", 2);
    // The backend has put its own place on a song that was let go of.
    room.pick(6);
    room.stop();
    room.app.local_edit(Some(5));
    room.settle();
    let edit = &room.sent[1].2;
    assert_eq!((&edit["at"], &edit["on"], &edit["index"]), (&2.into(), &"s2".into(), &4.into()));
    // A station plays beside the list, which has no song on then.
    room.station();
    room.app.local_edit(Some(5));
    room.settle();
    assert!(room.sent[0].2.get("at").is_none());
}
