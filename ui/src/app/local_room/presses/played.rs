// SPDX-License-Identifier: AGPL-3.0-only

//! What a service is told of the listening to its station: when each report is
//! due, and how long a song is said to have been heard (after Sonora's
//! playReports.check).

use super::program::tune;
use super::*;
use serde_json::{Value, json};

/// The reports since this was last asked: what each is of, where the song was,
/// how long it had been heard, and where the sound last began.
fn brief(room: &mut Room) -> Vec<String> {
    std::mem::take(&mut room.heard)
        .iter()
        .map(|(_, report)| {
            let from = if report["start"] == 0 { String::new() } else { format!(" from {}", report["start"]) };
            let skipped = if report["skipped"] == true { " skipped" } else { "" };
            format!("{} {} at {} heard {}{from}{skipped}", report["kind"].as_str().unwrap(), report["item"].as_str().unwrap(), report["position"], report["played"])
        })
        .collect()
}

fn listens(rules: Value) -> Room {
    let mut room = Room::tuned(&tune(1, rules));
    room.heard.clear();
    room
}

impl Room {
    /// The song is heard on for so many seconds, which the host tells of twice
    /// a second.
    fn hears_on(&mut self, seconds: u32) {
        for _ in 0..seconds * 2 {
            let position = self.app.local.as_ref().unwrap().position + 0.5;
            self.passes(0.5);
            self.hears(position, 200.0);
        }
    }
}

#[test]
fn a_song_is_told_of_once_it_is_over() {
    let mut room = listens(json!({}));
    room.hears_on(30);
    assert!(room.heard.is_empty(), "a service that wants nothing more hears of it once");
    room.next();
    room.reply(0, &tune(2, json!({})));
    assert_eq!(room.heard[0].0, "/api/stream/P/played");
    assert_eq!(brief(&mut room), ["final i1 at 30000 heard 30000 skipped"]);
    // Heard for a second or less, it is not told of.
    room.hears_on(1);
    room.next();
    room.reply(1, &tune(3, json!({})));
    assert!(room.heard.is_empty());
    // To its end, it was not skipped, and nothing of it is left out.
    room.hears(199.6, 200.0);
    room.ends();
    room.reply(room.sent.len() - 1, &tune(4, json!({})));
    assert_eq!(brief(&mut room), ["final i3 at 200000 heard 200000"]);
    room.hears_on(3);
    room.hears(199.6, 200.0);
    room.reply(room.sent.len() - 1, &tune(5, json!({})));
    room.goes_over();
    assert_eq!(brief(&mut room), ["final i4 at 200000 heard 200000"], "nor where the host goes on by itself");
}

#[test]
fn a_song_is_told_of_as_often_as_its_service_wants() {
    let told = |rules: Value, seconds: u32| {
        let mut room = listens(rules);
        room.hears_on(seconds);
        brief(&mut room)
    };
    assert_eq!(told(json!({ "first": 0 }), 9), ["update i1 at 500 heard 500"], "as it starts");
    assert_eq!(told(json!({ "first": 500, "every": 20000 }), 65), ["update i1 at 1000 heard 1000", "update i1 at 21000 heard 21000", "update i1 at 41000 heard 41000", "update i1 at 61000 heard 61000"], "a second being the least that counts");
    assert_eq!(told(json!({ "every": 3000 }), 25), ["update i1 at 3000 heard 3000", "update i1 at 13000 heard 13000", "update i1 at 23000 heard 23000"], "and ten seconds the most often");
}

#[test]
fn a_pause_is_no_part_of_what_was_heard() {
    let mut room = listens(json!({}));
    room.hears_on(10);
    room.pause();
    room.passes(60.0);
    room.play();
    room.hears_on(5);
    assert!(room.heard.is_empty(), "nor is it told of to a service that has not asked");
    room.stop();
    let (since, name) = (room.heard[0].1["since"].as_u64().unwrap(), room.heard[0].1["playing"].clone());
    assert!((74_000..77_000).contains(&since), "it began so long ago: {since}");
    assert_eq!(brief(&mut room), ["final i1 at 15000 heard 15000 from 10000"]);
    // Played again after a stop, it is another playing of it.
    room.play();
    room.reply(room.sent.len() - 1, &tune(1, json!({ "same": true })));
    room.hears_on(2);
    room.stop();
    assert!(room.heard[0].1["playing"] != name, "with a name of its own");
    assert_eq!(brief(&mut room), ["final i1 at 2000 heard 2000"]);
}

#[test]
fn a_service_that_wants_to_hears_of_pause_and_play() {
    let mut room = listens(json!({ "presses": true }));
    room.hears_on(4);
    room.pause();
    room.passes(2.0);
    room.play();
    room.hears_on(1);
    assert!(room.heard[0].1["playing"] == room.heard[1].1["playing"], "as of one playing");
    assert_eq!(brief(&mut room), ["pause i1 at 4000 heard 4000", "play i1 at 4000 heard 4000 from 4000"]);
    // Half an hour on, it is over, and what is heard after that is told of as
    // another.
    room.pause();
    room.passes(31.0 * 60.0);
    assert_eq!(brief(&mut room), ["pause i1 at 5000 heard 5000 from 4000", "final i1 at 5000 heard 5000 from 4000"]);
    room.play();
    room.hears_on(3);
    room.stop();
    assert_eq!(brief(&mut room), ["final i1 at 8000 heard 3000 from 5000"]);
}

#[test]
fn a_move_in_a_song_and_a_wait_for_it_are_not_listening() {
    let mut room = listens(json!({ "seek": true, "back": true }));
    room.hears_on(10);
    room.press("seek", r#"{"position":"0:02:00"}"#);
    room.passes(5.0);
    room.hears_on(4);
    room.previous();
    room.hears_on(2);
    room.stop();
    assert_eq!(brief(&mut room), ["final i1 at 2000 heard 16000"]);
}

#[test]
fn a_further_piece_is_told_of_from_its_own_start() {
    let mut room = listens(json!({}));
    room.hears(19.5, 20.0);
    room.reply(0, &tune(2, json!({ "part": true })));
    room.goes_over();
    assert_eq!(brief(&mut room), ["final i1 at 20000 heard 20000"]);
    room.hears_on(5);
    room.stop();
    assert_eq!(brief(&mut room), ["final i2 at 5000 heard 5000"]);
}

#[test]
fn what_was_heard_is_told_of_before_the_app_goes_or_the_player_sleeps() {
    let mut room = listens(json!({}));
    room.hears_on(5);
    room.app.local_leaving();
    assert!(room.app.local_telling(), "an answer is still to come");
    room.settle();
    assert_eq!(brief(&mut room), ["final i1 at 5000 heard 5000"]);
    let mut room = listens(json!({}));
    room.hears_on(5);
    room.pause();
    room.app.local_slept();
    room.settle();
    assert_eq!(brief(&mut room), ["final i1 at 5000 heard 5000"]);
}

#[test]
fn nobody_is_told_of_anything_else() {
    let mut room = Room::begun("NORMAL", 0);
    room.hears_on(40);
    room.station();
    room.hears_on(40);
    room.stop();
    assert!(room.heard.is_empty());
}
