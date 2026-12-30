// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of the room when its sound is lost: a paused room stays as it
//! is until Play, and an address that has run out since is asked for anew,
//! once, before anyone is told (after Sonora's localOutLost.check).

use super::*;

const HOURS: i64 = 5 * 3600;

impl Room {
    /// Song `at` of the list, 80 seconds in.
    pub(super) fn midway(at: usize) -> Room {
        let mut room = Room::begun("NORMAL", at);
        room.app.now_utc = 1_000_000;
        room.reaches(80.0);
        room
    }

    /// One song by itself, as far.
    pub(super) fn lone() -> Room {
        let mut room = Room::midway(0);
        room.press("source", r#"{"uri":"x-sonos-http:tr%3a7.mp3?sid=9","title":"High Tide"}"#);
        room.reply(0, &high_tide("/first"));
        room.forget();
        room.reaches(80.0);
        room
    }

    pub(super) fn reaches(&mut self, position: f32) {
        self.app.local_progress(position, 200.0, true);
    }

    pub(super) fn later(&mut self, seconds: i64) {
        self.app.now_utc += seconds;
    }

    /// Paused, and gone back to hours later. The host goes on with what it had
    /// fetched.
    fn gone_back_to(mut self) -> Room {
        self.pause();
        self.later(HOURS);
        self.play();
        assert!(self.sent.is_empty(), "nothing is asked while it may still play");
        assert_eq!(self.out, [LocalOut::Pause, LocalOut::Resume]);
        self.forget();
        self.later(60);
        self
    }

    /// The host has played what it had, and can fetch no more.
    pub(super) fn breaks(&mut self) {
        self.app.local_broke(false);
        self.app.local_ended(false);
        self.settle();
    }

    /// The host can fetch nothing at all.
    pub(super) fn fails(&mut self) {
        self.app.local_ended(true);
        self.settle();
    }

    /// Question `i` is about something the backend no longer holds.
    pub(super) fn unknown(&mut self, i: usize) {
        self.app.local_reply(self.sent[i].0, &Err("404".to_owned()));
        self.settle();
    }

    pub(super) fn asked(&self) -> Vec<&str> {
        self.sent.iter().map(|(_, path, _)| path.as_str()).collect()
    }

    /// What the owner has been told of since this was last asked.
    pub(super) fn told(&mut self) -> String {
        let said = if self.app.toast_title.is_empty() { String::new() } else { self.app.toast.clone() };
        self.app.put_toast_away();
        self.app.toast_title.clear();
        said
    }

    /// The host was given this address, from this place in it.
    pub(super) fn goes_on(&mut self, url: &str, at: f32) {
        assert_eq!(self.out, [LocalOut::Play(url.into()), LocalOut::SeekTo(at)]);
        assert_eq!((self.at().1.as_str(), self.app.local.as_ref().unwrap().position), (PLAYS, at));
        assert_eq!(self.told(), "");
    }
}

pub(super) fn high_tide(url: &str) -> serde_json::Value {
    serde_json::json!({ "url": url, "track": { "id": "tr:7", "title": "High Tide", "duration": 200 } })
}

const LONE: &str = "/api/stream?uri=x-sonos-http%3Atr%253a7.mp3%3Fsid%3D9&zone=";

#[test]
fn a_room_that_loses_its_sound_in_a_pause_stays_as_it_is_until_play() {
    for lose in [Room::breaks as fn(&mut Room), Room::fails] {
        let mut room = Room::midway(2);
        room.pause();
        room.forget();
        lose(&mut room);
        room.is("Song 2", PAUSED, "nothing starts by itself");
        assert!(room.sent.is_empty() && room.out.is_empty());
        assert_eq!(room.told(), "");
        room.play();
        room.is("Song 2", COMING, "Play is answered at once");
        assert_eq!(room.asked(), ["/api/stream/jump?session=S&index=2"]);
        room.answer(0);
        room.goes_on("/u2", 80.0);

        let mut room = Room::lone();
        room.pause();
        room.forget();
        lose(&mut room);
        room.is("High Tide", PAUSED, "");
        room.play();
        assert!(room.asked()[0].starts_with(LONE), "{:?}", room.asked());
        room.reply(0, &high_tide("/second"));
        room.goes_on("/second", 80.0);

        // A station has another song by then.
        let mut room = Room::midway(0);
        room.station();
        room.pause();
        room.forget();
        lose(&mut room);
        room.is("Station song", PAUSED, "");
        room.play();
        room.answer(0);
        room.is("Song 21", PLAYS, "");
        assert_eq!((room.out.len(), room.told()), (1, String::new()));
    }
}

#[test]
fn a_paused_station_does_not_turn_to_its_next_address() {
    let opened = |length: u32| {
        let mut room = Room::midway(0);
        room.press("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Radio"}"#);
        room.reply(0, &serde_json::json!({ "url": "/one", "urls": ["/one", "/two"], "track": { "title": "Harbor Radio", "duration": length } }));
        room.forget();
        room
    };
    // Its first one fails while it plays, and the next has its turn.
    let mut room = opened(0);
    room.fails();
    assert_eq!(room.out, [LocalOut::Play("/two".into())]);
    // In a pause it has not, until Play asks for the station again.
    let mut room = opened(0);
    room.pause();
    room.forget();
    room.fails();
    room.is("Harbor Radio", PAUSED, "");
    assert!(room.out.is_empty());
    room.play();
    assert!(room.asked()[0].starts_with("/api/stream?uri=x-sonosapi-stream"), "{:?}", room.asked());
    // Paused in the last moment of what comes before the station, that waits.
    let mut room = opened(10);
    room.pause();
    room.forget();
    room.ends();
    room.is("Harbor Radio", PAUSED, "");
    assert_eq!(room.out, [LocalOut::Follow("/two".into()), LocalOut::Pause]);
    room.play();
    room.is("Harbor Radio", PLAYS, "");
}

#[test]
fn an_address_that_ran_out_in_a_pause_is_asked_for_anew_once() {
    for lose in [Room::breaks as fn(&mut Room), Room::fails] {
        let mut room = Room::midway(2).gone_back_to();
        room.reaches(84.0);
        lose(&mut room);
        room.is("Song 2", COMING, "");
        assert_eq!((room.asked(), &room.sent[0].2["turns"]), (vec!["/api/stream/S/turn"], &serde_json::json!([2])));
        room.answer(0);
        room.goes_on("/u2", 84.0);
        // The new one fails as well: that is told, and the list goes on.
        room.forget();
        lose(&mut room);
        assert!(room.told().contains("Song 2"));
        assert_eq!(room.sent[0].2["turns"][0], 3);
        room.answer(0);
        room.is("Song 3", PLAYS, "");

        let mut room = Room::lone().gone_back_to();
        lose(&mut room);
        room.is("High Tide", COMING, "");
        assert!(room.asked()[0].starts_with(LONE), "{:?}", room.asked());
        room.reply(0, &high_tide("/second"));
        room.goes_on("/second", 80.0);

        // A station goes on to its next song.
        let mut room = Room::midway(0);
        room.station();
        let mut room = room.gone_back_to();
        lose(&mut room);
        assert_eq!(room.asked(), ["/api/stream/next?session=R"]);
        room.answer(0);
        room.is("Song 21", PLAYS, "");
        assert_eq!((room.out.len(), room.told()), (1, String::new()));
    }
}

#[test]
fn a_song_that_plays_to_its_end_after_a_pause_is_simply_over() {
    let mut room = Room::midway(2).gone_back_to();
    room.reaches(199.0);
    room.ends();
    room.answer(0);
    room.is("Song 3", PLAYS, "");
    assert_eq!(room.told(), "");
}

#[test]
fn a_song_never_heard_is_told_of_at_once() {
    let mut room = Room::midway(2);
    room.next();
    room.answer(0);
    room.fails();
    assert!(room.told().contains("Song 3"));
    assert_eq!(room.sent[1].2["turns"][0], 4);
    // But not one that came in paused, and was gone back to hours later.
    let mut room = Room::midway(2);
    room.next();
    room.pause();
    room.answer(0);
    room.later(HOURS);
    room.play();
    room.fails();
    assert_eq!(room.sent[1].2["turns"], serde_json::json!([3]));
    assert_eq!(room.told(), "");
}

#[test]
fn a_song_that_is_gone_as_well_keeps_its_place() {
    let mut room = Room::midway(2).gone_back_to();
    room.bad = vec![2];
    room.breaks();
    room.answer(0);
    assert!(room.told().contains("Song 2"));
    room.is("Song 2", PAUSED, "the room stays with it");
    assert!(room.out.is_empty() && room.sent.len() == 1);
    // Play asks again, and so on from where it was.
    room.bad.clear();
    room.play();
    room.answer(1);
    room.goes_on("/u2", 80.0);
    // Next, where that can't be had either, leaves it there too.
    let mut room = Room::midway(2);
    room.pause();
    room.breaks();
    room.bad = (3..SONGS).collect();
    room.next();
    room.answer(0);
    room.is("Song 2", PAUSED, "");
    room.told();
    room.forget();
    room.play();
    room.answer(0);
    room.goes_on("/u2", 80.0);
}

#[test]
fn a_press_before_the_new_address_has_come_counts() {
    let after = |press: fn(&mut Room)| {
        let mut room = Room::midway(2).gone_back_to();
        room.breaks();
        press(&mut room);
        room.answer_all();
        assert_eq!(room.told(), "");
        room
    };
    let room = after(Room::stop);
    room.is("Song 2", PAUSED, "Stop");
    assert!(room.begun_with().is_empty());
    after(Room::next).is("Song 3", PLAYS, "Next");
    after(|room| room.pick(5)).is("Song 5", PLAYS, "a song picked");
    let mut room = after(Room::pause);
    room.is("Song 2", PAUSED, "Pause");
    assert_eq!(room.out[1..], [LocalOut::Play("/u2".into()), LocalOut::Pause, LocalOut::SeekTo(80.0)]);
    room.play();
    room.is("Song 2", PLAYS, "and Play after it");
    assert_eq!(room.sent.len(), 1);
}

#[test]
fn a_move_within_a_song_may_find_its_address_run_out() {
    let to = |room: &mut Room, at: &str| room.press("seek", &format!(r#"{{"position":"{at}"}}"#));
    let mut room = Room::midway(2);
    room.later(HOURS);
    to(&mut room, "0:02:30");
    assert_eq!(room.out, [LocalOut::SeekTo(150.0)]);
    room.forget();
    room.fails();
    room.answer(0);
    room.goes_on("/u2", 150.0);
    // In a room that is paused nothing is said, and Play goes on from the
    // last place asked for.
    let mut room = Room::midway(2);
    room.pause();
    to(&mut room, "0:02:30");
    room.fails();
    room.is("Song 2", PAUSED, "");
    room.forget();
    to(&mut room, "0:01:00");
    assert!(room.out.is_empty(), "the host has nothing to move in");
    room.play();
    room.answer(0);
    room.goes_on("/u2", 60.0);
}

#[test]
fn an_address_that_ran_out_is_asked_for_under_what_is_left_to_be_heard() {
    let breaks = || {
        let mut room = Room::midway(2);
        room.press("crossfade", r#"{"enabled":true}"#);
        room.forget();
        let mut room = room.gone_back_to();
        // With crossfade on, the host still has some seconds of it.
        room.app.local_broke(false);
        room.app.local_ending();
        room.settle();
        assert_eq!(room.asked(), ["/api/stream/S/turn"]);
        room.is("Song 2", PLAYS, "it is still heard");
        room.reaches(86.0);
        room
    };
    let mut room = breaks();
    room.answer(0);
    room.goes_on("/u2", 86.0);
    let mut room = breaks();
    room.app.local_played_out();
    room.settle();
    room.is("Song 2", COMING, "and then waited for");
    room.answer(0);
    room.goes_on("/u2", 86.0);
}

#[test]
fn a_list_the_backend_has_let_go_as_well_is_given_back() {
    let mut room = Room::midway(2).gone_back_to();
    room.breaks();
    room.unknown(0);
    assert_eq!(room.asked()[1..], ["/api/stream/rebuild"]);
    room.answer(1);
    room.answer(2);
    room.goes_on("/u2", 80.0);
    // So with a station, which begins again.
    let mut room = Room::midway(0);
    room.station();
    let mut room = room.gone_back_to();
    room.breaks();
    room.unknown(0);
    assert!(room.asked()[1].starts_with("/api/stream?uri=x-sonosapi-radio"), "{:?}", room.asked());
    room.reply(1, &serde_json::json!({ "url": "/st2", "session": "R2", "track": { "title": "Another song", "duration": 100 } }));
    room.is("Another song", PLAYS, "");
    assert_eq!(room.told(), "");
}

#[test]
fn a_song_taken_out_of_the_list_has_no_new_address() {
    let mut room = Room::midway(2);
    room.app.local_edit(Some(3));
    room.settle();
    let left: Vec<serde_json::Value> = rows().as_array().unwrap().iter().enumerate().filter(|(n, _)| *n != 2).map(|(_, row)| row.clone()).collect();
    room.reply(0, &serde_json::json!({ "queue": left, "index": 2, "playing": false, "session": "S" }));
    room.forget();
    let mut room = room.gone_back_to();
    room.breaks();
    assert!(room.told().contains("Song 2"));
    room.answer(0);
    assert_eq!(room.at().1, PLAYS);
}
