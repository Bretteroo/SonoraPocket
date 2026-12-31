// SPDX-License-Identifier: AGPL-3.0-only

//! Music sent to a room: one song after another, and what is said of it.

use super::this_device::this_device;
use super::*;

/// The ways to play a playlist of three songs that its service gives no
/// address for, in the room in hand.
fn open_playlist(app: &mut App) {
    app.take_requests();
    let page = crate::model::Item { id: "p1".into(), title: "Harbor Evenings".into(), item_type: "playlist".into(), is_container: true, ..Default::default() };
    app.act(Action::Item(Box::new(page), Some(9)), Kind::Music);
    let token = asked_token(&app.take_requests());
    let songs: Vec<_> = (1..=3).map(|n| serde_json::json!({ "id": format!("t{n}"), "title": format!("Song {n}"), "uri": format!("x-sample:t{n}?sid=9"), "item_type": "track", "can_play": true })).collect();
    app.event(Event::Reply { token, result: Ok(serde_json::json!({ "items": songs, "total": 3 }).to_string()) });
    assert_eq!(titles(app), ["All Songs", "Song 1", "Song 2", "Song 3"]);
    keys(app, &[Input::Select]);
}

fn press(app: &mut App, row: &str) {
    focus(app, row);
    keys(app, &[Input::Select]);
}

/// The one song a speaker has been sent since: the number of it, and how it
/// is to be taken.
fn song(app: &mut App, answered: bool) -> String {
    let sent = posts(app);
    assert_eq!(sent.len(), 1, "one at a time: {sent:?}");
    let (path, body) = sent[0].clone();
    assert!(path.ends_with("/source"), "{path}");
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    let how: Vec<&str> = ["enqueue", "next", "replace"].into_iter().filter(|k| value[k] == true).collect();
    let said = format!("{} {}", &value["title"].as_str().unwrap()[5..], how.join(" ")).trim().to_owned();
    app.event(Event::Answered { path, body, taken: answered });
    said
}

fn toast(app: &App) -> &str {
    if app.toast_left > 0.0 { &app.toast } else { "" }
}

#[test]
fn songs_go_to_a_speaker_one_after_another() {
    let mut app = app();
    open_playlist(&mut app);
    press(&mut app, "Play Now");
    // The first plays, and the others go right after it, the last first.
    assert_eq!(toast(&app), "Playing Harbor Evenings");
    assert_eq!([song(&mut app, true), song(&mut app, true), song(&mut app, true)], ["1", "3 enqueue next", "2 enqueue next"]);
    assert!(posts(&mut app).is_empty());

    let mut app = self::app();
    open_playlist(&mut app);
    press(&mut app, "Add to Queue");
    assert_eq!([song(&mut app, true), song(&mut app, true)], ["1 enqueue", "2 enqueue"]);
    assert_eq!(toast(&app), "", "it is not all there yet");
    assert_eq!(song(&mut app, true), "3 enqueue");
    assert_eq!(toast(&app), "Added Harbor Evenings to the queue");
}

#[test]
fn a_song_that_a_speaker_refuses_is_not_said_to_play_or_to_be_queued() {
    // Nothing follows a first song that will not play.
    let mut app = app();
    open_playlist(&mut app);
    press(&mut app, "Play Now");
    assert_eq!(song(&mut app, false), "1");
    assert_eq!(toast(&app), "");
    assert!(posts(&mut app).is_empty());

    // Once it plays, the rest go on without the one refused.
    let mut app = self::app();
    open_playlist(&mut app);
    press(&mut app, "Replace Queue");
    assert_eq!([song(&mut app, true), song(&mut app, false), song(&mut app, true)], ["1 replace", "2 enqueue", "3 enqueue"]);

    let mut app = self::app();
    open_playlist(&mut app);
    press(&mut app, "Play Next");
    assert_eq!([song(&mut app, true), song(&mut app, false)], ["3 enqueue next", "2 enqueue next"]);
    assert!(posts(&mut app).is_empty());
    assert_eq!(toast(&app), "");
}

/// What the backend has been asked for this player's own room since, which
/// is one thing at most: its path, up to the song, and the song's number.
fn asked(app: &mut App) -> Option<(u64, String, String)> {
    let asked: Vec<_> = app
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Get { token, path } if path.starts_with("/api/stream?") || path.starts_with("/api/stream/jump") => Some((token, path, String::new())),
            Request::PostFor { token, path, body } if path.starts_with("/api/stream/") => Some((token, path, body)),
            _ => None,
        })
        .collect();
    assert!(asked.len() < 2, "one at a time: {asked:?}");
    asked.into_iter().next().map(|(token, path, body)| {
        let (path, question) = path.split_once('?').unwrap_or((&path, ""));
        let body: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        let uri = body["uri"].as_str().or(question.strip_prefix("uri=x-sample%3A")).unwrap_or("");
        (token, path.to_owned(), uri.trim_start_matches("x-sample:t").trim_start_matches('t').chars().take(1).collect())
    })
}

fn answer(app: &mut App, path: &str, song: &str, with: serde_json::Value) {
    let (token, asked, number) = asked(app).unwrap_or_else(|| panic!("{path} is asked"));
    assert_eq!((asked.as_str(), number.as_str()), (path, song));
    app.event(Event::Reply { token, result: Ok(with.to_string()) });
}

/// The list as the backend has it, with the song at `index` last played.
fn list_of(songs: &[u32], index: i32, playing: bool) -> serde_json::Value {
    let rows: Vec<_> = songs.iter().map(|n| serde_json::json!({ "title": format!("Song {n}"), "uri": format!("x-sample:t{n}?sid=9"), "sid": 9 })).collect();
    serde_json::json!({ "session": "s1", "queue": rows, "index": index, "playing": playing })
}

/// The songs in this device's list, by number.
fn rows(app: &App) -> Vec<String> {
    let settings = serde_json::to_value(app.settings()).unwrap();
    settings["local_last"]["rows"].as_array().unwrap().iter().map(|row| row["title"].as_str().unwrap()[5..].to_owned()).collect()
}

#[test]
fn songs_go_into_this_devices_list_one_after_another() {
    let mut app = this_device(&["3"]);
    open_playlist(&mut app);
    press(&mut app, "Play Now");
    answer(&mut app, "/api/stream", "1", serde_json::json!({ "url": "http://192.0.2.7/1.mp3", "track": { "title": "Song 1" } }));
    answer(&mut app, "/api/stream/queue", "3", list_of(&[1, 3], 0, true));
    answer(&mut app, "/api/stream/s1/queue", "2", list_of(&[1, 2, 3], 0, true));
    assert_eq!(asked(&mut app), None);
    assert_eq!(rows(&app), ["1", "2", "3"]);

    // With nothing there before, what is added waits for Play.
    let mut app = this_device(&["3"]);
    open_playlist(&mut app);
    press(&mut app, "Add to Queue");
    answer(&mut app, "/api/stream/queue", "1", list_of(&[1], -1, false));
    answer(&mut app, "/api/stream/s1/queue", "2", list_of(&[1, 2], -1, false));
    assert_eq!(toast(&app), "", "it is not all there yet");
    answer(&mut app, "/api/stream/s1/queue", "3", list_of(&[1, 2, 3], -1, false));
    assert_eq!(toast(&app), "Added Harbor Evenings to the queue");
    assert_eq!(rows(&app), ["1", "2", "3"]);
}

#[test]
fn a_playlist_this_device_cannot_play_says_so_once() {
    for way in ["Play Now", "Add to Queue"] {
        let mut app = this_device(&["3"]);
        open_playlist(&mut app);
        press(&mut app, way);
        let path = if way == "Play Now" { "/api/stream" } else { "/api/stream/queue" };
        answer(&mut app, path, "1", serde_json::json!({ "url": "", "reason": "service-refused", "service": "Tidewater Music" }));
        assert_eq!(list(&app).title, "This device can't play that");
        assert_eq!(toast(&app), "", "{way}");
        assert_eq!(asked(&mut app), None, "{way}");
        keys(&mut app, &[Input::Select]);
        assert!(!matches!(app.top(), Screen::List(l) if l.title == "This device can't play that"), "{way}");
    }
}

/// Pressed again while it is still on its way, it is the same request. Once
/// the room has all of it, or has refused it, it is another.
#[test]
fn a_second_press_is_the_same_one_until_the_room_has_answered() {
    let add = |app: &mut App| {
        press(app, "All Songs");
        press(app, "Add to Queue");
    };
    let mut app = app();
    open_playlist(&mut app);
    keys(&mut app, &[Input::Back]);
    add(&mut app);
    add(&mut app);
    assert_eq!(song(&mut app, true), "1 enqueue");
    // However long the rest of it takes.
    app.tick(20.0);
    add(&mut app);
    assert_eq!([song(&mut app, true), song(&mut app, true)], ["2 enqueue", "3 enqueue"]);
    assert!(posts(&mut app).is_empty());
    for taken in [false, true] {
        add(&mut app);
        assert_eq!(song(&mut app, taken), "1 enqueue");
    }

    // The same in This device's own room,
    let play = |app: &mut App, row: &str| {
        press(app, row);
        press(app, "Play Now");
        asked(app).map(|(token, _, number)| (token, number))
    };
    let mut app = this_device(&["3"]);
    open_playlist(&mut app);
    keys(&mut app, &[Input::Back]);
    let (token, number) = play(&mut app, "Song 1").expect("the backend is asked for it");
    assert_eq!(number, "1");
    assert_eq!(play(&mut app, "Song 1"), None);
    let refused = serde_json::json!({ "url": "", "reason": "service-refused", "service": "Tidewater Music" });
    app.event(Event::Reply { token, result: Ok(refused.to_string()) });
    assert_eq!(list(&app).title, "This device can't play that");
    keys(&mut app, &[Input::Select]);
    // which lets go of a song when another one is chosen.
    for number in ["1", "2", "1"] {
        assert_eq!(play(&mut app, &format!("Song {number}")).expect("the backend is asked for it").1, number);
    }
}
