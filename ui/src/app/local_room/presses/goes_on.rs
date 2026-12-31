// SPDX-License-Identifier: AGPL-3.0-only

//! What is cut off while it plays goes on by itself, on the network or once
//! the player is back on it (after Sonora's localOutLost.check).

use super::lost::high_tide;
use super::*;
use crate::model::{Failure, NOT_REACHED};

impl Room {
    /// A broadcast, which has no length, five minutes in.
    fn broadcast() -> Room {
        let mut room = Room::midway(0);
        room.press("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Radio"}"#);
        room.reply(0, &harbor("/live"));
        room.forget();
        room.app.local_progress(300.0, 0.0, true);
        room
    }

    /// The player is on its network, and says so.
    pub(super) fn on_wifi(mut self) -> Room {
        self.net = Some(true);
        self.passes(0.1);
        self
    }

    /// Song 2 of the list, cut off as Wi-Fi went, some seconds ago.
    fn away() -> Room {
        let mut room = Room::midway(2).on_wifi();
        room.net = Some(false);
        room.breaks();
        room.passes(5.0);
        room.is("Song 2", COMING, "it is waited for");
        assert!(room.app.local_waits() && room.sent.is_empty());
        assert_eq!(room.told(), "");
        room.forget();
        room
    }

    /// The network is there again, and so is the backend with its answers.
    fn back(&mut self) {
        self.net = Some(true);
        self.passes(0.2);
        self.answer_all();
        self.passes(0.2);
    }

    /// Nothing has been heard of what plays for so long.
    fn dry(&mut self, seconds: f32, begun: bool, live: bool) {
        self.app.local_dry(seconds, begun, live);
        self.settle();
    }

    /// Question `i` did not get to the backend.
    fn not_reached(&mut self, i: usize) {
        let (token, path, _) = self.sent[i].clone();
        self.app.event(Event::Failed(Failure { token: Some(token), ..Failure::unanswered(&path, NOT_REACHED) }));
        self.app.event(Event::Reply { token, result: Err(NOT_REACHED.to_owned()) });
        self.settle();
    }

    fn place(&self) -> f32 {
        self.app.local.as_ref().unwrap().position
    }
}

fn harbor(url: &str) -> serde_json::Value {
    serde_json::json!({ "url": url, "track": { "title": "Harbor Radio" } })
}

const HARBOR: &str = "/api/stream?uri=x-sonosapi-stream";

#[test]
fn a_broadcast_cut_off_is_begun_again_and_then_asked_for_anew() {
    let mut room = Room::broadcast();
    room.breaks();
    assert_eq!((&room.out[..], room.sent.len()), (&[LocalOut::Play("/live".into())][..], 0));
    room.is("Harbor Radio", PLAYS, "");
    // It can't be had there any more.
    room.forget();
    room.fails();
    room.is("Harbor Radio", COMING, "");
    assert!(room.asked()[0].starts_with(HARBOR), "{:?}", room.asked());
    assert_eq!(room.told(), "");
    room.reply(0, &harbor("/other"));
    assert_eq!(room.out, [LocalOut::Play("/other".into())]);
    // Nor at its new address.
    room.forget();
    room.fails();
    assert!(room.told().contains("Harbor Radio"));
    room.is("Harbor Radio", PAUSED, "");
    assert_eq!((&room.out[..], room.sent.len()), (&[LocalOut::Stop][..], 0));
    room.play();
    assert!(room.asked()[0].starts_with(HARBOR), "{:?}", room.asked());
    // Its server says that there is nothing there: that is not tried again.
    let mut room = Room::broadcast();
    room.app.local_broke(true);
    room.ends();
    assert!(room.out.is_empty() && room.asked()[0].starts_with(HARBOR), "{:?}", room.asked());
}

#[test]
fn a_broadcast_has_all_of_its_chances_again_once_it_has_played() {
    let mut room = Room::broadcast();
    for _ in 0..5 {
        room.breaks();
        assert_eq!((room.begun_with(), room.sent.len()), (vec!["/live"], 0));
        room.forget();
        room.app.local_progress(11.0, 0.0, true);
    }
    // One that gives out each time soon after is let go in the end, whatever
    // comes before it.
    let mut room = Room::midway(0);
    let opened = serde_json::json!({ "url": "/hello", "urls": ["/hello", "/live"], "track": { "title": "Harbor Radio" } });
    room.press("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Radio"}"#);
    room.reply(0, &opened);
    room.forget();
    let mut heard = Vec::new();
    for _ in 0..12 {
        heard.extend(room.begun_with().into_iter().map(str::to_owned));
        room.out.clear();
        if room.at().1 != PLAYS {
            break;
        }
        let greets = room.app.local.as_ref().unwrap().url == "/hello";
        room.app.local_progress(if greets { 15.0 } else { 1.0 }, 0.0, true);
        if greets { room.ends() } else { room.breaks() }
        if !room.sent.is_empty() {
            room.reply(0, &opened);
            room.sent.clear();
        }
    }
    assert_eq!(heard, ["/live", "/live", "/hello", "/live"]);
    assert!(room.told().contains("Harbor Radio"));
}

#[test]
fn a_song_cut_off_goes_on_from_its_place_however_often() {
    let mut room = Room::midway(2);
    for at in [80.0, 95.0, 120.0] {
        room.reaches(at);
        room.forget();
        room.breaks();
        room.is("Song 2", COMING, "");
        assert_eq!((room.asked(), &room.sent[0].2["turns"]), (vec!["/api/stream/S/turn"], &serde_json::json!([2])));
        room.answer(0);
        room.goes_on("/u2", at);
    }
    // Soon after that it is given up: the list goes on, and says so.
    room.forget();
    room.reaches(125.0);
    room.breaks();
    assert!(room.told().contains("Song 2"));
    assert_eq!(room.sent[0].2["turns"][0], 3);
    // A song by itself keeps its place.
    let mut room = Room::lone();
    room.breaks();
    room.reply(0, &high_tide("/second"));
    room.goes_on("/second", 80.0);
    room.forget();
    room.reaches(85.0);
    room.breaks();
    assert!(room.told().contains("High Tide"));
    room.is("High Tide", PAUSED, "");
    room.play();
    room.reply(0, &high_tide("/third"));
    room.goes_on("/third", 85.0);
}

#[test]
fn what_is_cut_off_waits_for_wi_fi() {
    // The app knows that it is gone, or finds out when it looks.
    for knows in [true, false] {
        let mut room = Room::midway(2).on_wifi();
        room.net = Some(false);
        if knows {
            room.passes(0.1);
        }
        room.dry(1.2, true, false);
        room.passes(0.1);
        room.dry(1.3, true, false);
        assert_eq!(room.out, [LocalOut::Stop], "the host is not left to find out");
        room.is("Song 2", COMING, "");
        room.passes(60.0);
        room.is("Song 2", COMING, "");
        assert!(room.app.local_waits() && room.sent.is_empty());
        room.forget();
        room.back();
        room.goes_on("/u2", 80.0);
        assert!(!room.app.local_waits());

        let mut room = Room::broadcast().on_wifi();
        room.net = Some(false);
        if knows {
            room.passes(0.1);
        }
        room.breaks();
        room.passes(20.0);
        room.is("Harbor Radio", COMING, "");
        assert!(room.out.is_empty() && room.sent.is_empty());
        room.back();
        assert_eq!(room.out, [LocalOut::Play("/live".into())]);
        room.is("Harbor Radio", PLAYS, "");
        // That was the network's doing, and does not count against it.
        room.forget();
        room.breaks();
        room.passes(0.1);
        assert_eq!(room.begun_with(), ["/live"]);
        assert_eq!(room.told(), "");
    }
}

#[test]
fn the_radio_is_not_waited_for_where_the_system_knows_of_the_address() {
    for there in [true, false] {
        let mut room = Room::midway(2).on_wifi();
        room.breaks();
        let looks = room.app.take_wifi_requests();
        let [wifi::Request::Look(look)] = looks[..] else { panic!("{looks:?}") };
        room.app.set_looked(look, there);
        room.app.tick(0.05);
        room.settle();
        if there {
            assert_eq!(room.asked(), ["/api/stream/S/turn"]);
            continue;
        }
        // The radio has not noticed for some seconds more.
        room.passes(5.0);
        room.is("Song 2", COMING, "");
        assert!(room.sent.is_empty() && room.app.local_waits());
        room.forget();
        room.look = look;
        room.back();
        room.goes_on("/u2", 80.0);
    }
}

#[test]
fn a_press_meanwhile_counts() {
    let mut room = Room::away();
    room.pause();
    room.is("Song 2", PAUSED, "Pause");
    assert!(!room.app.local_waits());
    room.back();
    room.is("Song 2", PAUSED, "nothing begins by itself");
    assert!(room.begun_with().is_empty());
    room.play();
    room.answer(0);
    room.is("Song 2", PLAYS, "");
    assert_eq!(room.place(), 80.0);

    let mut room = Room::away();
    room.stop();
    room.back();
    room.is("Song 2", PAUSED, "Stop");
    assert!(room.begun_with().is_empty() && room.sent.is_empty());

    let mut room = Room::away();
    room.previous();
    room.is("Song 2", COMING, "back to its top");
    room.back();
    assert_eq!(room.out, [LocalOut::Play("/u2".into())]);

    let mut room = Room::away();
    room.press("seek", r#"{"position":"0:02:00"}"#);
    room.back();
    room.goes_on("/u2", 120.0);

    // What is asked for meanwhile waits as well, the last press alone.
    let mut room = Room::away();
    room.next();
    room.pick(6);
    room.pick(5);
    room.is("Song 5", COMING, "");
    assert!(room.sent.is_empty());
    room.back();
    room.is("Song 5", PLAYS, "");
    assert_eq!(room.asked(), ["/api/stream/jump?session=S&index=5"]);
    let mut room = Room::away();
    room.next();
    room.stop();
    room.back();
    assert!(room.sent.is_empty(), "nobody waits for it any more");
}

#[test]
fn a_song_asked_for_anew_is_moved_within_as_if_it_were_here() {
    let asked = || {
        let mut room = Room::midway(2);
        room.breaks();
        room.is("Song 2", COMING, "");
        room
    };
    let mut room = asked();
    room.press("seek", r#"{"position":"0:02:00"}"#);
    room.answer(0);
    room.goes_on("/u2", 120.0);
    let mut room = asked();
    room.previous();
    assert_eq!(room.sent.len(), 1, "its top, and not the song before");
    room.out.clear();
    room.answer(0);
    room.is("Song 2", PLAYS, "");
    assert_eq!((&room.out[..], room.place()), (&[LocalOut::Play("/u2".into())][..], 0.0));
    // That comes from there.
    let mut room = Room::begun("NORMAL", 2);
    room.reaches(1.5);
    room.breaks();
    room.previous();
    assert_eq!(room.sent[1].2["turns"][0], 1);
}

#[test]
fn a_station_with_another_address_is_asked_for_anew_once_that_fails_as_well() {
    let opened = serde_json::json!({ "url": "/one", "urls": ["/one", "/two"], "track": { "title": "Harbor Radio" } });
    let mut room = Room::midway(0);
    room.press("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Radio"}"#);
    room.reply(0, &opened);
    room.app.local_progress(300.0, 0.0, true);
    room.forget();
    room.breaks();
    assert_eq!((room.begun_with(), room.sent.len()), (vec!["/two"], 0));
    room.fails();
    room.is("Harbor Radio", COMING, "");
    assert!(room.asked()[0].starts_with(HARBOR), "{:?}", room.asked());
    room.reply(0, &opened);
    assert_eq!(room.begun_with(), ["/two", "/one"]);
    assert_eq!(room.told(), "");
    // Where neither of them is there, that is told of.
    room.fails();
    room.fails();
    assert_eq!(room.begun_with(), ["/two", "/one", "/two"]);
    assert!(room.told().contains("Harbor Radio"));
    // One that has never been heard is not asked for again.
    let mut room = Room::midway(0);
    room.press("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Radio"}"#);
    room.reply(0, &opened);
    room.fails();
    room.fails();
    assert_eq!((room.begun_with(), room.sent.len()), (vec!["/one", "/two"], 1));
    room.is("Harbor Radio", PAUSED, "");
}

#[test]
fn the_room_does_not_wait_for_ever() {
    let mut room = Room::away();
    room.passes(170.0);
    room.is("Song 2", COMING, "");
    room.passes(6.0);
    assert!(room.told().contains("Song 2"));
    room.is("Song 2", PAUSED, "");
    assert!(!room.app.local_waits());
    room.back();
    assert!(room.out.is_empty() && room.sent.is_empty(), "nothing begins by itself");
    room.play();
    room.answer(0);
    room.goes_on("/u2", 80.0);

    // Something else ends the wait before that.
    let ended = |by: &dyn Fn(&mut Room), at: f32| {
        let mut room = Room::away();
        by(&mut room);
        room.passes(0.1);
        room.is("Song 2", PAUSED, "");
        room.back();
        assert!(room.begun_with().is_empty() && room.sent.is_empty());
        assert_eq!((room.place(), room.told()), (at, String::new()));
    };
    ended(&|room| room.app.local_pause(), 80.0);
    ended(&|room| room.app.woke(), 80.0);
    ended(&|room| {
        room.press("sleep", r#"{"duration":"0:00:30"}"#);
        room.later(31);
    }, 0.0);
}

#[test]
fn a_song_that_ends_while_wi_fi_is_gone_is_followed_once_it_is_back() {
    // The next one is asked for before anyone knows, and refused.
    let mut room = Room::midway(2).on_wifi();
    room.net = Some(false);
    room.ends();
    room.bad = (0..SONGS).collect();
    room.answer(0);
    room.is("Song 2", COMING, "");
    room.passes(30.0);
    assert_eq!((room.sent.len(), room.told()), (1, String::new()));
    room.bad.clear();
    room.net = Some(true);
    room.passes(0.1);
    assert_eq!(room.sent.len(), 2);
    assert_eq!(room.sent[0], room.sent[1], "the same question");
    room.answer(1);
    room.is("Song 3", PLAYS, "");

    // Or it is not asked for before then, and not at all in the end.
    let mut room = Room::midway(2).on_wifi();
    room.net = Some(false);
    room.passes(2.0);
    room.ends();
    room.passes(1.0);
    room.is("Song 2", COMING, "");
    room.passes(180.0);
    assert!(room.told().contains("Song 3"));
    room.is("Song 2", PAUSED, "");
    room.back();
    assert!(room.sent.is_empty());
    room.play();
    assert_eq!(room.sent[0].2["turns"][0], 3, "Play goes on to what follows");
    room.answer(0);
    room.is("Song 3", PLAYS, "");
}

#[test]
fn a_refusal_that_nobody_pressed_for_is_believed_the_second_time() {
    let mut room = Room::midway(2).on_wifi();
    room.bad = (0..SONGS).collect();
    room.ends();
    room.answer(0);
    room.passes(1.0);
    room.is("Song 2", COMING, "");
    assert_eq!((room.sent.len(), room.told()), (1, String::new()));
    room.passes(3.0);
    assert_eq!(room.sent.len(), 2);
    room.answer(1);
    room.passes(0.1);
    assert!(room.told().contains("Song 3"));
    room.is("Song 2", PAUSED, "");
    assert!(!room.app.local_waits());
    // One that was pressed for is told of at once, with Wi-Fi there.
    let mut room = Room::midway(2).on_wifi();
    room.bad = (0..SONGS).collect();
    room.next();
    room.answer(0);
    room.passes(0.1);
    assert!(room.told().contains("Song 3"));
    room.is("Song 2", PLAYS, "");
    // And so is what no network has to do with.
    let mut room = Room::midway(2).on_wifi();
    room.ends();
    room.reply(0, &serde_json::json!({ "url": "", "title": "Song 3", "reason": "protected" }));
    assert!(room.told().contains("Song 3"));
}

#[test]
fn a_song_that_plays_on_is_not_held_up_by_a_doubt() {
    // Next is pressed as Wi-Fi goes, and what plays has enough for a while.
    let mut room = Room::midway(2).on_wifi();
    room.net = Some(false);
    room.next();
    room.bad = (0..SONGS).collect();
    room.answer(0);
    room.passes(1.0);
    room.reaches(81.0);
    assert!(room.app.local_waits() && !room.app.local_held_up() && room.sounds());
    assert_eq!(room.told(), "");
    // Then nothing of it is left, and the screen says what is waited for.
    room.dry(1.5, true, false);
    assert!(room.app.local_held_up() && room.out.is_empty());
    room.bad.clear();
    room.back();
    room.is("Song 3", PLAYS, "");
}

#[test]
fn a_backend_that_is_not_there_is_asked_until_it_is() {
    // (A player that sees to no Wi-Fi has one of its own as well.)
    let mut room = Room::midway(2);
    room.ends();
    for n in 1..4 {
        room.not_reached(n - 1);
        room.is("Song 2", COMING, "");
        room.passes(1.8);
        assert_eq!(room.sent.len(), n);
        room.passes(0.4);
        assert_eq!(room.sent.len(), n + 1);
    }
    // It is asked at once when it is known to be back.
    room.not_reached(3);
    room.app.event(Event::Online(true));
    room.passes(0.1);
    assert_eq!((room.sent.len(), room.told()), (5, String::new()));
    // It does not know the list any more, and is gone once more.
    room.unknown(4);
    assert_eq!(room.asked()[5], "/api/stream/rebuild");
    room.not_reached(5);
    room.passes(2.2);
    assert_eq!(room.asked()[6], "/api/stream/rebuild");
    room.answer(6);
    room.answer(7);
    room.is("Song 3", PLAYS, "");

    // What a key let go of is not asked again.
    let mut room = Room::midway(2);
    room.ends();
    room.not_reached(0);
    room.stop();
    room.passes(5.0);
    assert_eq!(room.sent.len(), 1);
    // Nor for ever.
    let mut room = Room::midway(2);
    room.breaks();
    let (mut seconds, mut answered) = (0, 0);
    let said = loop {
        while answered < room.sent.len() {
            room.not_reached(answered);
            answered += 1;
        }
        room.passes(1.0);
        seconds += 1;
        let said = room.told();
        if !said.is_empty() || seconds > 300 {
            break said;
        }
    };
    assert!(said.contains("Song 2") && (175..200).contains(&seconds), "{said} after {seconds} s");
    room.is("Song 2", PAUSED, "");
    assert_eq!(room.place(), 80.0);
    assert!(room.sent.len() < 95, "{}", room.sent.len());
}

#[test]
fn a_connection_that_gives_nothing_any_more_is_given_up() {
    let mut room = Room::midway(2).on_wifi();
    let mut looks = room.look;
    for seconds in [0.5, 1.0, 3.0, 7.9] {
        room.dry(seconds, true, false);
        room.passes(0.1);
    }
    looks = room.look - looks;
    assert!(room.out.is_empty() && looks == 1, "it is looked at once: {looks}");
    room.dry(8.0, true, false);
    assert_eq!(room.out, [LocalOut::Stop, LocalOut::Play("/u2".into()), LocalOut::SeekTo(80.0)]);
    room.is("Song 2", PLAYS, "");
    // The next one gives nothing at all, which is for the host to say.
    room.forget();
    room.dry(15.0, false, false);
    assert!(room.out.is_empty() && room.sent.is_empty());
    room.fails();
    room.passes(0.1);
    assert_eq!(room.sent[0].2["turns"], serde_json::json!([2]));
    // A song that has not begun yet is left alone.
    let mut room = Room::midway(2).on_wifi();
    room.next();
    room.answer(0);
    room.forget();
    room.dry(15.0, false, false);
    assert!(room.out.is_empty() && room.sent.is_empty());
}

#[test]
fn a_playlist_without_an_end_is_begun_again_only_for_the_network() {
    // On the network, the host goes on asking for its pieces.
    let mut room = Room::broadcast().on_wifi();
    room.dry(15.0, true, true);
    assert!(room.out.is_empty());
    room.net = Some(false);
    room.passes(0.1);
    room.dry(16.0, true, true);
    assert_eq!(room.out, [LocalOut::Stop]);
    // What was heard until then changes nothing any more.
    room.app.local_progress(300.5, 0.0, true);
    room.is("Harbor Radio", COMING, "");
    assert!(room.app.local_waits());
    room.forget();
    room.back();
    assert_eq!(room.out, [LocalOut::Play("/live".into())]);
    room.is("Harbor Radio", PLAYS, "");
}

#[test]
fn the_last_seconds_of_a_song_are_heard_before_the_room_waits() {
    let last = || {
        let mut room = Room::midway(2).on_wifi();
        room.press("crossfade", r#"{"enabled":true}"#);
        room.forget();
        room.net = Some(false);
        room.app.local_broke(false);
        room.app.local_ending();
        room.settle();
        room.passes(1.0);
        room.reaches(85.0);
        room.is("Song 2", PLAYS, "it is still heard");
        assert!(room.app.local_waits() && !room.app.local_held_up());
        room
    };
    let mut room = last();
    room.app.local_played_out();
    room.settle();
    room.is("Song 2", COMING, "");
    assert!(room.app.local_held_up());
    room.back();
    room.goes_on("/u2", 85.0);
    // Wi-Fi is back before they are over.
    let mut room = last();
    room.back();
    room.goes_on("/u2", 85.0);
    // Paused under them, it is seen to when they have been heard.
    let mut room = last();
    room.pause();
    room.back();
    room.is("Song 2", PAUSED, "");
    assert!(room.begun_with().is_empty());
    room.play();
    room.app.local_played_out();
    room.settle();
    room.passes(0.1);
    assert_eq!(room.sent[0].2["turns"], serde_json::json!([2]));
}

#[test]
fn a_stations_own_song_gives_way_to_its_next() {
    let song = || {
        let mut room = Room::midway(0);
        room.station();
        room.app.local_progress(40.0, 100.0, true);
        room.on_wifi()
    };
    let mut room = song();
    room.breaks();
    room.passes(0.1);
    assert_eq!(room.asked(), ["/api/stream/next?session=R"]);
    assert_eq!(room.told(), "");
    room.answer(0);
    room.is("Song 21", PLAYS, "");
    // But not for Wi-Fi alone.
    let mut room = song();
    room.net = Some(false);
    room.breaks();
    room.passes(3.0);
    room.back();
    room.goes_on("/st", 40.0);
}

#[test]
fn a_restart_takes_up_what_was_waited_for() {
    let kept = |room: &mut Room| {
        room.app.local_leaving();
        room.app.settings.local_last.as_ref().unwrap().resume.as_ref().map(|resume| resume.position)
    };
    let mut room = Room::away();
    assert_eq!(kept(&mut room), Some(80.0));
    room.pause();
    assert_eq!(kept(&mut room), None);
    let mut room = Room::midway(2);
    room.breaks();
    assert_eq!(kept(&mut room), Some(80.0));
}
