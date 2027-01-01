// SPDX-License-Identifier: AGPL-3.0-only

//! A station whose service has a say in how its songs are heard: the next song
//! is had before the one playing ends, Next is the service's to allow, a song
//! in pieces counts as one, and a long pause ends where the service says
//! (after Sonora's localOutProgram.check).

use super::*;
use serde_json::{Value, json};

/// Song `n` of the station, with `rules` of its service that differ from the
/// usual ones.
pub(super) fn tune(n: usize, rules: Value) -> Value {
    let mut program = json!({ "item": format!("i{n}"), "named": true, "skip": true, "seek": false, "back": false, "pause": 0, "first": null, "every": null, "presses": false });
    for (rule, value) in rules.as_object().unwrap() {
        program[rule] = value.clone();
    }
    json!({ "url": format!("/p{n}"), "session": "P", "program": program, "track": { "title": format!("Tune {n}"), "id": format!("t{n}"), "duration": 200 } })
}

/// The same, `with` more said of it.
fn tune_with(n: usize, rules: Value, with: Value) -> Value {
    let mut answer = tune(n, rules);
    for (key, value) in with.as_object().unwrap() {
        answer[key] = value.clone();
    }
    answer
}

/// The service lets nobody skip any more.
fn no_more_skips() -> Value {
    json!({ "url": "", "reason": "skip-limit", "service": "Harbor Music", "session": "P" })
}

fn ended() -> Value {
    json!({ "url": "", "reason": "ended", "session": "P" })
}

const SOURCE: &str = "/api/stream?uri=x-sonosapi-radio";

impl Room {
    /// The station plays, and its first song is this one.
    pub(super) fn tuned(first: &Value) -> Room {
        let mut room = Room::begun("NORMAL", 0);
        room.app.now_utc = 1_000_000;
        room.press("source", r#"{"uri":"x-sonosapi-radio:st%3a7?sid=9","title":"Harbor Mix","art":"http://example.invalid/mix.png"}"#);
        room.reply(0, first);
        room.forget();
        room
    }

    /// The host has got this far in its song, which is so long.
    pub(super) fn hears(&mut self, position: f32, length: f32) {
        self.app.local_progress(position, length, true);
        self.settle();
    }

    /// Near the end of its song, the room is told of the next one.
    fn nears(&mut self, next: &Value) {
        self.forget();
        self.hears(190.0, 200.0);
        self.reply(0, next);
        self.forget();
    }

    /// The host has gone on to what it had ready.
    pub(super) fn goes_over(&mut self) {
        self.app.local_went_on();
        self.settle();
    }

    /// So many seconds go by.
    fn waits(&mut self, seconds: i64) {
        self.later(seconds);
        self.app.tick(0.05);
        self.settle();
    }

    /// Who plays what the room shows, from which album, and its picture.
    fn credits(&self) -> [&str; 3] {
        let t = &self.app.controlled().unwrap().transport;
        [&t.artist, &t.album, &t.album_art_uri]
    }

    /// The app has started again, so many seconds after the station began.
    fn started_again(self, seconds: i64) -> Room {
        let Room { mut app, .. } = self;
        app.local_leaving();
        let saved = serde_json::to_string(app.settings()).unwrap();
        let mut app = App::new(serde_json::from_str(&saved).unwrap(), crate::device::TEST);
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        app.set_clock(1_000_000 + seconds);
        app.local_resume();
        let mut room = Room { app, heard: Vec::new(), sent: Vec::new(), out: Vec::new(), ..Room::begun("NORMAL", 0) };
        room.waits(0);
        room.forget();
        room
    }

    /// What the station was asked: why, and from which of its songs on.
    fn whys(&self) -> Vec<&str> {
        self.asked().into_iter().map(|path| path.strip_prefix("/api/stream/next?session=P&").unwrap_or(path)).collect()
    }

    /// Whether Next, Previous, a move, a pause, and any going on are on.
    fn keys(&self) -> [bool; 5] {
        let t = &self.app.controlled().unwrap().transport;
        [t.can_go_next(), t.can_go_previous(), t.can_seek, t.can_pause, t.can_skip != Some(false)]
    }

    fn playing_time(&self) -> (f32, String) {
        let t = &self.app.controlled().unwrap().transport;
        (t.song_before.unwrap_or(0.0) + model::parse_time(&t.rel_time).unwrap() + t.position_age, t.track_duration.clone())
    }
}

#[test]
fn the_next_song_is_had_before_the_one_playing_ends() {
    let mut room = Room::tuned(&tune(1, json!({})));
    room.hears(100.0, 200.0);
    assert!(room.sent.is_empty(), "nothing is asked for in the middle of a song");
    room.hears(190.0, 200.0);
    room.hears(190.5, 200.0);
    assert_eq!(room.whys(), ["why=early&at=i1"], "once, ahead of the end");
    assert!(room.out.is_empty());
    room.reply(0, &tune(2, json!({})));
    room.hears(191.0, 200.0);
    assert_eq!(room.out, [LocalOut::Ready(Some("/p2".into()))]);
    room.is("Tune 1", PLAYS, "while the song plays on");
    // The host goes on to it by itself.
    room.forget();
    room.goes_over();
    room.is("Tune 2", PLAYS, "");
    assert_eq!((room.sent.len(), room.out.len(), room.playing_time().0), (0, 0, 0.0), "with nothing more to ask or to tell the host");
    room.goes_over();
    room.is("Tune 2", PLAYS, "nothing else was ready");
    // Where it is told of too late for that, the end of the song does the same.
    room.nears(&tune(3, json!({})));
    room.ends();
    room.is("Tune 3", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Follow("/p3".into())]);
    assert!(room.sent.is_empty());
}

#[test]
fn what_could_not_be_had_early_is_asked_for_at_the_end() {
    for early in [Ok(ended()), Err("502")] {
        let mut room = Room::tuned(&tune(1, json!({})));
        room.hears(190.0, 200.0);
        match early {
            Ok(answer) => room.reply(0, &answer),
            Err(_) => room.unknown(0),
        }
        room.hears(192.0, 200.0);
        assert_eq!(room.whys(), ["why=early&at=i1"]);
        room.ends();
        assert_eq!(room.whys()[1..], ["why=next&at=i1"]);
        room.reply(1, &tune(2, json!({})));
        room.is("Tune 2", PLAYS, "");
        assert_eq!((room.out.clone(), room.told()), (vec![LocalOut::Follow("/p2".into())], String::new()), "and nobody is told");
    }
    // One that is still on its way as the song ends is not waited for, and
    // changes nothing if it comes after all.
    let mut room = Room::tuned(&tune(1, json!({})));
    room.hears(190.0, 200.0);
    room.ends();
    assert_eq!(room.whys(), ["why=early&at=i1", "why=next&at=i1"]);
    room.reply(1, &tune(2, json!({})));
    room.reply(0, &tune(2, json!({})));
    room.is("Tune 2", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Follow("/p2".into())]);
    // The station has nothing more.
    room.forget();
    room.ends();
    room.reply(0, &ended());
    room.is("Tune 2", PAUSED, "");
    assert_eq!((room.told(), room.out.last()), (String::new(), Some(&LocalOut::Stop)));
}

#[test]
fn next_is_the_services_to_allow() {
    let mut room = Room::tuned(&tune(1, json!({})));
    room.nears(&tune(2, json!({})));
    room.next();
    assert_eq!((room.whys(), &room.out[..]), (vec!["why=skip&at=i1"], &[LocalOut::Ready(None)][..]), "the host waits for the answer");
    room.reply(0, &no_more_skips());
    room.is("Tune 1", PLAYS, "a refused Next leaves the song playing");
    assert_eq!(room.app.toast_title, room.app.t(Key::SkipLimitTitle));
    assert_eq!(room.told(), room.app.t(Key::SkipLimitBody));
    // What was made ready follows it all the same.
    room.forget();
    room.hears(191.0, 200.0);
    assert_eq!((room.sent.len(), &room.out[..]), (0, &[LocalOut::Ready(Some("/p2".into()))][..]));
    room.goes_over();
    room.is("Tune 2", PLAYS, "");
    // It does so too where the song ends before the answer is there.
    room.nears(&tune(3, json!({})));
    room.next();
    room.ends();
    room.is("Tune 2", PLAYS, "");
    room.reply(0, &no_more_skips());
    room.is("Tune 3", PLAYS, "");
    assert_eq!(room.told(), room.app.t(Key::SkipLimitBody));
    assert_eq!(room.begun_with(), ["/p3"]);
    // One that is allowed goes on at once.
    room.forget();
    room.next();
    room.is("Tune 3", PLAYS, "the song plays until it is known");
    room.reply(0, &tune(4, json!({})));
    room.is("Tune 4", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Play("/p4".into())]);
}

#[test]
fn a_song_that_is_to_be_heard_out_cannot_be_left() {
    let mut room = Room::tuned(&tune(1, json!({ "skip": false })));
    room.hears(50.0, 200.0);
    assert_eq!(room.keys(), [false, false, false, true, false], "the keys say what may be done");
    for (verb, body) in [("transport/next", "{}"), ("transport/previous", "{}"), ("seek", r#"{"position":"0:02:00"}"#)] {
        room.press(verb, body);
        assert!(room.sent.is_empty() && room.out.is_empty(), "{verb} does nothing");
    }
    room.is("Tune 1", PLAYS, "");
    // Its end is still followed by the next one, which may be left.
    room.nears(&tune(2, json!({})));
    room.goes_over();
    assert_eq!(room.keys(), [true, false, false, true, true]);
    // One that may be moved in, and not gone back in.
    let mut room = Room::tuned(&tune(1, json!({ "seek": true })));
    room.hears(50.0, 200.0);
    assert_eq!(room.keys(), [true, false, true, true, true]);
    // One that is as any other.
    let mut room = Room::tuned(&tune(1, json!({ "seek": true, "back": true })));
    room.hears(50.0, 200.0);
    assert_eq!(room.keys(), [true; 5]);
    room.press("seek", r#"{"position":"0:02:00"}"#);
    room.previous();
    assert_eq!(room.out, [LocalOut::SeekTo(120.0), LocalOut::SeekTo(0.0)]);
    // Stopped, it has nothing to go on from.
    room.stop();
    assert!(!room.app.controlled().unwrap().transport.can_next);
    room.forget();
    room.next();
    assert!(room.sent.is_empty());
}

#[test]
fn a_move_in_a_song_near_its_end_has_the_next_one_made_ready_again() {
    let mut room = Room::tuned(&tune(1, json!({ "seek": true, "back": true })));
    room.nears(&tune(2, json!({})));
    room.press("seek", r#"{"position":"0:01:00"}"#);
    room.hears(61.0, 200.0);
    assert_eq!(room.out, [LocalOut::SeekTo(60.0)], "the host lets go of it by itself");
    room.hears(195.0, 200.0);
    assert_eq!(room.out[1..], [LocalOut::Ready(Some("/p2".into()))]);
    assert!(room.sent.is_empty(), "it is known already");
}

#[test]
fn a_song_in_pieces_counts_as_one() {
    let piece = |n: usize, part: bool| {
        let mut answer = tune(n, json!({ "part": part }));
        answer["track"] = json!({ "title": "High Tide", "duration": 0 });
        answer
    };
    let mut room = Room::tuned(&piece(1, false));
    room.hears(12.0, 20.0);
    assert_eq!(room.playing_time(), (12.0, "0:00:00".to_owned()), "no length is said, and a piece's is not the song's");
    let line = |room: &Room| {
        let t = &room.app.controlled().unwrap().transport;
        crate::now_lines::seek(t, 12.0, &room.app.say())
    };
    assert_eq!(line(&room), ("Live".to_owned(), "--:--".to_owned(), 1.0), "so it is shown as on a speaker, and seen to play");
    assert!(!room.app.controlled().unwrap().transport.can_seek);
    assert_eq!(room.whys(), ["why=early&at=i1"], "though the piece's own is known");
    room.reply(0, &piece(2, true));
    room.goes_over();
    room.is("High Tide", PLAYS, "");
    room.hears(5.0, 130.0);
    assert_eq!(room.playing_time(), (25.0, "0:00:00".to_owned()), "the second piece counts on from the first");
    let before = |room: &Room| room.app.controlled().unwrap().transport.song_before;
    assert_eq!((before(&room), room.app.position), (Some(20.0), 25.0), "and its words can follow it");
    room.pause();
    assert_eq!(line(&room).2, 0.0, "a pause is seen too");
    room.play();
    assert_eq!(line(&room).2, 1.0);
    room.forget();
    room.hears(125.0, 130.0);
    room.reply(0, &tune(3, json!({})));
    room.ends();
    room.hears(4.0, 200.0);
    assert_eq!(room.playing_time(), (4.0, "0:03:20".to_owned()), "and the next song from its own start");
    assert_eq!(before(&room), None, "whose length is known");
}

#[test]
fn after_a_long_pause_the_service_says_where_to_go_on() {
    let paused = |seconds: i64| {
        let mut room = Room::tuned(&tune(1, json!({ "pause": 5 })));
        room.hears(50.0, 200.0);
        room.pause();
        room.forget();
        room.later(seconds);
        room.play();
        room
    };
    let room = paused(4);
    room.is("Tune 1", PLAYS, "");
    assert_eq!((room.sent.len(), &room.out[..]), (0, &[LocalOut::Resume][..]), "a short pause is nobody else's business");
    // The station has moved on.
    let mut room = paused(6);
    room.is("Harbor Mix", COMING, "");
    assert_eq!((room.whys(), room.out.len()), (vec!["why=resume&at=i1"], 0));
    room.next();
    assert_eq!(room.sent.len(), 1, "there is nothing to skip yet");
    room.reply(0, &tune(9, json!({})));
    room.is("Tune 9", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Play("/p9".into())]);
    // It has not, or has no answer.
    let same = tune(1, json!({ "same": true }));
    for answer in [Some(same.clone()), Some(ended()), None] {
        let mut room = paused(6);
        match &answer {
            Some(answer) => room.reply(0, answer),
            None => {
                room.unknown(0);
                assert!(room.asked()[1].starts_with(SOURCE), "{:?}", room.asked());
                room.unknown(1);
            }
        }
        room.is("Tune 1", PLAYS, "");
        assert_eq!((room.told(), &room.out[..], room.playing_time().0), (String::new(), &[LocalOut::Resume][..], 50.0), "{answer:?}");
    }
    // It has the song go on from elsewhere.
    let mut room = paused(6);
    room.reply(0, &tune_with(1, json!({ "same": true }), json!({ "from": 72.5 })));
    assert_eq!(room.out, [LocalOut::Play("/p1".into()), LocalOut::SeekTo(72.5)]);
    assert_eq!(room.playing_time().0, 72.5);
    // It will not have it played on.
    let mut room = paused(6);
    room.reply(0, &json!({ "url": "", "reason": "stream-limit", "service": "Harbor Music", "session": "P" }));
    room.is("Harbor Mix", STOPPED, "");
    assert!(room.out.is_empty() && !room.told().is_empty());
    room.play();
    assert_eq!((room.whys(), room.out.len()), (vec!["why=resume&at=i1"; 2], 0), "and is asked again");
    // Paused again in the meantime, it stays so, and the pause counts from
    // there.
    let mut room = paused(6);
    room.pause();
    room.is("Harbor Mix", STOPPED, "");
    room.play();
    room.is("Harbor Mix", COMING, "");
    assert!(!room.sounds() && room.sent.len() == 1, "the song is not heard under the name of its station");
    room.pause();
    room.reply(0, &same);
    room.is("Tune 1", PAUSED, "");
    room.forget();
    room.later(4);
    room.play();
    assert_eq!((room.sent.len(), &room.out[..]), (0, &[LocalOut::Resume][..]));
}

/// Song 1, with all that is said of a song, of a station that keeps its place
/// for five seconds.
fn kept_shortly() -> Room {
    let track = json!({ "title": "Tune 1", "artist": "The Gulls", "album": "Low Tide", "art": "http://example.invalid/1.jpg", "id": "t1", "duration": 200 });
    let mut room = Room::tuned(&tune_with(1, json!({ "pause": 5, "back": true, "seek": true }), json!({ "track": track, "service": "Harbor Music", "sid": 9 })));
    room.hears(50.0, 200.0);
    room
}

const SONG: [&str; 3] = ["The Gulls", "Low Tide", "http://example.invalid/1.jpg"];
const STATION: [&str; 3] = ["", "", "http://example.invalid/mix.png"];

#[test]
fn after_a_long_pause_the_station_is_all_there_is_to_show() {
    let mut room = kept_shortly();
    assert_eq!((room.app.local_lapses_in(), room.keys()), (None, [true; 5]));
    room.pause();
    room.forget();
    assert_eq!(room.app.local_lapses_in(), Some(6.0), "it wakes up for it");
    room.waits(5);
    room.is("Tune 1", PAUSED, "its place is kept for so long");
    room.waits(1);
    room.is("Harbor Mix", STOPPED, "");
    assert_eq!((room.credits(), room.playing_time()), (STATION, (0.0, "0:00:00".to_owned())));
    assert_eq!((room.app.local_lapses_in(), room.app.local_rating_path(), room.keys()), (None, None, [false; 5]));
    // What is still said of the song is not said of the station.
    room.app.local_says_length(201.0);
    room.next();
    room.previous();
    room.stop();
    room.waits(3600);
    room.is("Harbor Mix", STOPPED, "");
    assert_eq!((room.credits(), room.playing_time()), (STATION, (0.0, "0:00:00".to_owned())));
    assert_eq!((room.sent.len(), room.out.len()), (0, 0), "and only Play does anything");
    room.play();
    room.is("Harbor Mix", COMING, "until its service has said where to go on from");
    assert_eq!(room.whys(), ["why=resume&at=i1"]);
    room.reply(0, &tune(1, json!({ "same": true, "pause": 5 })));
    room.is("Tune 1", PLAYS, "");
    assert_eq!((room.credits(), room.playing_time().0, &room.out[..]), (SONG, 50.0, &[LocalOut::Resume][..]));
    assert!(room.app.local_rating_path().is_some());
    // Lost in the pause, it is asked for anew, and goes on from its place.
    let mut room = kept_shortly();
    room.pause();
    room.app.local_ended(true);
    room.waits(6);
    room.is("Harbor Mix", STOPPED, "");
    room.forget();
    room.play();
    room.is("Harbor Mix", COMING, "");
    room.reply(0, &tune_with(1, json!({}), json!({ "url": "/p1-again" })));
    room.is("Tune 1", PLAYS, "");
    assert_eq!(room.out, [LocalOut::Play("/p1-again".into()), LocalOut::SeekTo(50.0)]);
}

#[test]
fn a_station_without_a_picture_has_it_from_its_service() {
    let lapsed = || {
        let mut room = Room::begun("NORMAL", 0);
        room.press("source", r#"{"uri":"x-sonosapi-radio:st%3a7?sid=9","title":"Harbor Mix"}"#);
        room.reply(0, &tune_with(1, json!({ "pause": 5 }), json!({ "sid": 9 })));
        room.pause();
        room.forget();
        room.waits(6);
        room.is("Harbor Mix", STOPPED, "");
        assert!(room.asked()[0].starts_with("/api/stream/item-metadata?sid=9&item=st%3A7&zone="), "{:?}", room.asked());
        room
    };
    let known = json!({ "title": "Harbor Mix", "art": "http://example.invalid/mix.png" });
    let mut room = lapsed();
    room.reply(0, &known);
    assert_eq!(room.credits(), STATION);
    room.waits(60);
    assert_eq!((room.sent.len(), room.started_again(600).credits()), (1, STATION), "and it is kept");
    // Nobody is told of a service that doesn't say.
    let mut room = lapsed();
    room.unknown(0);
    room.is("Harbor Mix", STOPPED, "");
    assert_eq!(room.credits()[2], "");
    assert_eq!(room.told(), "");
    // What is said once the song is back is not said of the song.
    let mut room = lapsed();
    room.play();
    room.reply(1, &tune_with(1, json!({ "same": true, "pause": 5 }), json!({ "sid": 9 })));
    room.reply(0, &known);
    room.is("Tune 1", PLAYS, "");
    assert_eq!(room.credits()[2], "");
}

#[test]
fn a_song_stays_where_nothing_ends_its_pause() {
    // Stopped by hand, it stays as on a speaker; and a station may set no time.
    let mut room = kept_shortly();
    room.stop();
    room.waits(3600);
    room.is("Tune 1", PAUSED, "");
    assert_eq!(room.credits(), SONG);
    let mut room = Room::tuned(&tune(1, json!({})));
    room.pause();
    room.waits(3600);
    room.is("Tune 1", PAUSED, "");
}

#[test]
fn a_remembered_station_has_no_song_once_its_time_is_over() {
    let paused = || {
        let mut room = kept_shortly();
        room.pause();
        room
    };
    let mut room = paused().started_again(3);
    room.is("Tune 1", PAUSED, "");
    assert_eq!(room.app.local_lapses_in(), Some(3.0));
    room.waits(3);
    room.is("Harbor Mix", STOPPED, "");
    let room = paused().started_again(600);
    room.is("Harbor Mix", STOPPED, "");
    let mut room = room.started_again(1200);
    room.is("Harbor Mix", STOPPED, "and so it is the next time");
    assert_eq!((room.credits(), room.keys()), (STATION, [false; 5]));
    room.next();
    assert!(room.sent.is_empty());
    room.play();
    room.is("Harbor Mix", COMING, "");
    assert!(room.asked()[0].starts_with(SOURCE), "{:?}", room.asked());
    // One that was playing is taken up again, and not let go of meanwhile.
    let mut room = kept_shortly().started_again(20);
    room.waits(60);
    room.is("Tune 1", COMING, "");
}

#[test]
fn a_station_left_playing_waits_for_somebody() {
    let mut room = Room::tuned(&tune(1, json!({})));
    let waits = tune_with(2, json!({ "pause": 5 }), json!({ "hold": true }));
    room.nears(&waits);
    room.hears(195.0, 200.0);
    assert!(room.out.is_empty(), "the host is not to go on to it by itself");
    room.ends();
    room.is("Tune 2", PAUSED, "");
    assert_eq!(room.out, [LocalOut::Play("/p2".into()), LocalOut::Pause]);
    let mut other = Room::tuned(&tune(1, json!({})));
    other.nears(&waits);
    other.ends();
    room.play();
    room.is("Tune 2", PLAYS, "until it is played");
    // That counts as a pause like any other.
    other.forget();
    other.later(6);
    other.play();
    assert_eq!(other.whys(), ["why=resume&at=i2"]);
    // So does one that comes after a song paused in its last moment.
    let mut room = Room::tuned(&tune(1, json!({})));
    room.nears(&tune(2, json!({})));
    room.pause();
    room.forget();
    room.ends();
    room.is("Tune 2", PAUSED, "");
    assert_eq!(room.out, [LocalOut::Play("/p2".into()), LocalOut::Pause]);
}

#[test]
fn stop_lets_go_of_the_next_song() {
    let mut room = Room::tuned(&tune(1, json!({ "skip": false })));
    room.nears(&tune(2, json!({})));
    room.stop();
    assert_eq!(room.out, [LocalOut::Stop]);
    room.goes_over();
    room.is("Tune 1", PAUSED, "");
    // Play begins the song that it had, which is no way to skip it.
    room.forget();
    room.play();
    room.is("Tune 1", COMING, "");
    assert_eq!(room.whys(), ["why=again&at=i1"]);
    room.reply(0, &tune_with(1, json!({ "same": true }), json!({ "url": "/p1-again" })));
    room.is("Tune 1", PLAYS, "");
    assert_eq!((&room.out[..], room.playing_time().0), (&[LocalOut::Play("/p1-again".into())][..], 0.0));
    // It may not be had any more: the station begins afresh.
    room.stop();
    room.forget();
    room.play();
    room.reply(0, &ended());
    assert!(room.asked()[1].starts_with(SOURCE), "{:?}", room.asked());
    room.reply(1, &tune(5, json!({})));
    room.is("Tune 5", PLAYS, "");
}

#[test]
fn a_song_that_will_not_play_is_gone_past() {
    let mut room = Room::tuned(&tune(1, json!({})));
    room.nears(&tune(2, json!({})));
    room.ends();
    room.fails();
    assert!(room.told().contains("Tune 2"));
    assert_eq!(room.whys(), ["why=next&at=i2"]);
    // An ad has no name to be told of by.
    room.reply(0, &tune(3, json!({ "named": false })));
    room.fails();
    assert_eq!((room.told(), &room.whys()[1..]), (String::new(), &["why=next&at=i3"][..]));
    room.reply(1, &tune(4, json!({})));
    room.is("Tune 4", PLAYS, "");
    // Three running are enough, once something has been heard since.
    room.hears(190.0, 200.0);
    room.forget();
    room.ends();
    for n in 5..9 {
        room.reply(room.sent.len() - 1, &tune(n, json!({ "named": false })));
        assert_eq!(room.told(), "");
        room.fails();
    }
    assert_eq!(room.whys(), ["why=next&at=i4", "why=next&at=i5", "why=next&at=i6", "why=next&at=i7"]);
    room.is("Tune 8", PAUSED, "");
    assert_eq!(room.out.last(), Some(&LocalOut::Stop));
    assert_ne!(room.told(), "", "an ad is told of once there is nothing after it");
}

#[test]
fn a_station_with_nothing_after_a_song_that_will_not_play_says_so_once() {
    for named in [true, false] {
        let mut room = Room::tuned(&tune(1, json!({ "named": named })));
        room.fails();
        let first = room.told();
        room.reply(0, &ended());
        let then = room.told();
        room.is("Tune 1", PAUSED, "");
        assert_eq!((first.is_empty(), then.is_empty()), (!named, named));
        assert_eq!(room.out.last(), Some(&LocalOut::Stop));
    }
}

#[test]
fn a_song_cut_off_is_asked_for_again_and_goes_on_from_its_place() {
    let cut = || {
        let mut room = Room::tuned(&tune(1, json!({}))).on_wifi();
        room.hears(80.0, 200.0);
        room.breaks();
        room.passes(0.1);
        room.is("Tune 1", COMING, "");
        assert_eq!((room.told(), room.whys()), (String::new(), vec!["why=again&at=i1"]));
        room
    };
    let mut room = cut();
    room.reply(0, &tune_with(1, json!({ "same": true }), json!({ "url": "/p1-again" })));
    room.goes_on("/p1-again", 80.0);
    // It gives out there as well: the station goes on to the next.
    room.forget();
    room.fails();
    room.passes(0.1);
    assert!(room.told().contains("Tune 1"));
    assert_eq!(room.whys(), ["why=next&at=i1"]);
    // The station has begun afresh meanwhile. Its song is the same by its
    // name, or another one, which is heard from its start.
    for (n, at) in [(1, 80.0), (4, 0.0)] {
        let mut room = cut();
        room.unknown(0);
        assert!(room.asked()[1].starts_with(SOURCE), "{:?}", room.asked());
        let mut answer = tune(n, json!({}));
        answer["session"] = "Q".into();
        room.reply(1, &answer);
        assert_eq!((room.begun_with(), room.playing_time().0), (vec![answer["url"].as_str().unwrap()], at));
        room.forget();
        room.next();
        assert_eq!(room.asked(), [format!("/api/stream/next?session=Q&why=skip&at=i{n}")]);
    }
    // One of which only the host knew the length has a place to go back to.
    let mut unsaid = tune(1, json!({}));
    unsaid["track"]["duration"] = 0.into();
    let mut room = Room::tuned(&unsaid).on_wifi();
    room.hears(80.0, 200.0);
    room.breaks();
    room.passes(0.1);
    unsaid["program"]["same"] = true.into();
    room.reply(0, &unsaid);
    room.goes_on("/p1", 80.0);
}

#[test]
fn each_press_of_next_is_asked_of_the_song_before() {
    let mut room = Room::tuned(&tune(1, json!({})));
    room.next();
    room.next();
    room.next();
    assert_eq!(room.whys(), ["why=skip&at=i1"], "one after the other");
    room.reply(0, &tune(2, json!({})));
    room.reply(1, &tune(3, json!({})));
    assert_eq!(room.whys()[1..], ["why=skip&at=i2", "why=skip&at=i3"]);
    room.is("Tune 1", PLAYS, "");
    // The last is one too many: the song before it plays, and nothing is said.
    room.reply(2, &no_more_skips());
    room.is("Tune 3", PLAYS, "");
    assert_eq!((room.told(), room.begun_with()), (String::new(), vec!["/p3"]));
    // A station that has to begin afresh in between still counts them.
    room.forget();
    room.next();
    room.next();
    room.unknown(0);
    let mut answer = tune(7, json!({}));
    answer["session"] = "Q".into();
    room.reply(1, &answer);
    assert_eq!(room.asked()[2], "/api/stream/next?session=Q&why=skip&at=i7");
    let mut answer = tune(8, json!({}));
    answer["session"] = "Q".into();
    room.reply(2, &answer);
    room.is("Tune 8", PLAYS, "");
}

#[test]
fn a_restart_goes_back_to_the_song_that_played() {
    let again = |rules: Value, at: f32| {
        let mut room = Room::tuned(&tune(1, rules));
        room.hears(at, 200.0);
        room.app.local_leaving();
        let saved = serde_json::to_string(room.app.settings()).unwrap();
        let mut app = App::new(serde_json::from_str(&saved).unwrap(), crate::device::TEST);
        app.now_utc = 1_000_010;
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        app.local_resume();
        let mut room = Room { app, heard: Vec::new(), sent: Vec::new(), out: Vec::new(), ..room };
        room.settle();
        room.out.retain(|out| !matches!(out, LocalOut::Gain(_)));
        room.is("Tune 1", COMING, "");
        assert_eq!(room.whys(), ["why=back&at=i1"]);
        room
    };
    let mut room = again(json!({}), 64.0);
    room.reply(0, &tune_with(1, json!({ "same": true }), json!({ "url": "/p1-again" })));
    room.is("Tune 1", PLAYS, "");
    assert_eq!((&room.out[..], room.playing_time().0), (&[LocalOut::Play("/p1-again".into()), LocalOut::SeekTo(64.0)][..], 64.0));
    // The station has moved on, or does not know the song any more.
    let mut room = again(json!({}), 64.0);
    room.reply(0, &tune(6, json!({})));
    assert_eq!((&room.out[..], room.at().0.as_str()), (&[LocalOut::Play("/p6".into())][..], "Tune 6"));
    let mut room = again(json!({}), 64.0);
    room.unknown(0);
    assert!(room.asked()[1].starts_with(SOURCE), "{:?}", room.asked());
    room.reply(1, &tune(1, json!({})));
    assert_eq!((&room.out[..], room.at().1.as_str()), (&[LocalOut::Play("/p1".into())][..], PLAYS), "a station begun afresh is heard from its start");
}

#[test]
fn the_next_song_of_a_station_brings_up_no_words_while_wifi_is_away() {
    let mut room = Room::tuned(&tune(1, json!({}))).on_wifi();
    room.net = Some(false);
    room.passes(3.0);
    room.hears(190.0, 200.0);
    room.passes(1.0);
    room.is("Tune 1", PLAYS, "");
    assert!(!room.app.local_held_up());
}
