// SPDX-License-Identifier: AGPL-3.0-only

//! What is known of each song this player has: the system it came from, its
//! length, which may come late, and whether anything follows it. And its
//! list saved over a playlist.

use super::*;
use crate::list::ListScreen;

/// A house of two systems with a room each, and a list with a song of either.
fn of_both() -> App {
    let mut app = two_systems();
    for uuid in ["RINCON_ONE", "RINCON_TWO"] {
        app.state.zones.push(model::Zone { uuid: uuid.into(), name: uuid.into(), is_coordinator: true, online: true, ..Default::default() });
    }
    app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:mix?sid=9","title":"Mix","from_zone":"RINCON_ONE"}"#);
    let rows = r#"[{"id":"BQ:1","title":"One","sid":9,"uri":"tr:0","from_zone":"RINCON_ONE"},{"id":"BQ:2","title":"Two","sid":9,"uri":"tr:1","from_zone":"RINCON_TWO"}]"#;
    answer(&mut app, &format!(r#"{{"url":"/api/stream/audio/0","session":"s1","index":0,"queue":{rows}}}"#));
    app
}

/// Song `index` of that list is on.
fn on(app: &mut App, index: usize) {
    app.take_requests();
    app.local_command("seek", &format!(r#"{{"track":{}}}"#, index + 1));
    answer(app, &format!(r#"{{"url":"/api/stream/audio/{index}","session":"s1","index":{index},"track":{{"id":"tr:{index}","title":"Song","duration":200}}}}"#));
    app.take_requests();
}

fn top(app: &App) -> &ListScreen {
    let Screen::List(list) = app.top() else { panic!("a list") };
    list
}

fn titles(app: &App) -> Vec<&str> {
    top(app).entries.iter().map(|e| e.title.as_str()).collect()
}

/// Turn to the row of this title and press it.
fn press(app: &mut App, title: &str) {
    assert!(app.focus_named(title), "no row {title} in {:?}", titles(app));
    app.tick(1.0);
    app.input(Input::Select);
    app.tick(0.5);
}

#[test]
fn each_song_of_a_list_belongs_to_the_system_it_came_from() {
    let mut app = of_both();
    for (index, room, system) in [(0, "RINCON_ONE", "S1"), (1, "RINCON_TWO", "S2"), (0, "RINCON_ONE", "S1")] {
        on(&mut app, index);
        assert_eq!(app.source_name(), format!("Tidewater Music ({system})"));
        let of_room = |path: &str| path.contains(&format!("zone={room}"));
        assert!(of_room(&app.local_rating_path().unwrap()), "its ratings");
        // Info & Options, with the favorites of that system, and so all
        // that is opened from there.
        app.act(Action::OpenInfo(None), Kind::NowMenu);
        let sent = asked(&mut app);
        assert!(sent.len() > 3 && sent.iter().all(|(_, path, _)| of_room(path)), "song {index}: {} questions", sent.len());
        assert_eq!(app.info().unwrap().zone, room);
        app.act(Action::Open(Kind::Service { sid: 9, item: "ar1".into() }, "Pale Harbor".into()), Kind::Info);
        let sent = asked(&mut app);
        assert!(!sent.is_empty() && sent.iter().all(|(_, path, _)| of_room(path)), "a page opened from there");
        app.input(Input::Back);
        app.input(Input::Back);
        app.take_requests();
    }
    // The pages opened from there name the service as it does.
    app.act(Action::OpenInfo(None), Kind::NowMenu);
    let album = Item { id: "al1".into(), title: "Low Tide".into(), kind: "album".into(), service_id: Some(9), ..Item::default() };
    for (page, item) in [("the song", None), ("its album", Some(album.clone())), ("the album's artist", Some(album.clone()))] {
        if let Some(item) = item {
            app.act(Action::OpenInfo(Some(Box::new(item))), Kind::Info);
        }
        assert_eq!(app.under_title(top(&app)), "Tidewater Music (S1)", "{page}");
    }
    (0..3).for_each(|_| app.input(Input::Back));
    app.take_requests();
    // One of a list is named without it.
    app.act(Action::OpenInfo(Some(Box::new(album))), Kind::Queue);
    assert_eq!(app.under_title(top(&app)), "Tidewater Music");
    app.input(Input::Back);
    app.take_requests();
    // A song by itself is from the system it was played from, whichever is
    // open in Music.
    app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a7.mp3?sid=9","title":"High Tide","from_zone":"RINCON_TWO"}"#);
    answer(&mut app, r#"{"url":"/api/stream/audio/7","track":{"id":"tr:7","title":"High Tide","duration":200}}"#);
    app.browse_system = Some("Sonos_ONE".into());
    assert_eq!(app.browse_room(), "RINCON_ONE");
    app.act(Action::OpenInfo(None), Kind::NowMenu);
    assert_eq!(app.info().unwrap().zone, "RINCON_TWO");
    app.input(Input::Back);
    app.take_requests();
    // A row of the list says it for itself, whatever plays.
    let row = app.local_queue_item(2).unwrap();
    app.act(Action::OpenInfo(Some(Box::new(row))), Kind::QueueRow(2));
    assert_eq!(app.info().unwrap().zone, "RINCON_TWO");
    assert!(asked(&mut app).iter().all(|(_, path, _)| path.contains("zone=RINCON_TWO")));
}

#[test]
fn a_restart_keeps_the_system_of_each_song() {
    let mut app = of_both();
    app.local_remember();
    let mut app = restarted(&app);
    app.local_command("transport/play", "");
    let sent = asked(&mut app);
    assert_eq!(sent[0].1, "/api/stream/rebuild");
    let body: serde_json::Value = serde_json::from_str(&sent[0].2).unwrap();
    let rooms: Vec<&str> = body["rows"].as_array().unwrap().iter().map(|row| row["from_zone"].as_str().unwrap()).collect();
    assert_eq!(rooms, ["RINCON_ONE", "RINCON_TWO"]);
}

#[test]
fn a_song_that_has_not_said_its_length_is_no_broadcast() {
    let source = |uri: &str| {
        let mut app = app();
        app.local_command("source", &format!(r#"{{"uri":"{uri}","title":"High Tide"}}"#));
        answer(&mut app, r#"{"url":"/api/stream/audio/a"}"#);
        app.local_progress(3.0, 0.0, true);
        app
    };
    let known = |app: &App| {
        let t = &app.controlled().unwrap().transport;
        (now_lines::live(t), t.can_pause, t.can_seek, t.can_previous, now_lines::duration(t))
    };
    for uri in ["x-sonos-http:tr%3a1.mp3?sid=9", "X-SONOSPROG-HTTP:tr%3a1.mp3?sid=9", "x-sonosapi-hls-static:tr%3a1?sid=9", "x-sonos-spotify:tr%3a1?sid=9"] {
        let mut app = source(uri);
        assert_eq!(known(&app), (false, true, false, true, 0.0), "{uri}");
        assert_eq!(now_lines::seek(&app.controlled().unwrap().transport, 3.0, &app.say()), ("--:--".into(), "--:--".into(), 0.0));
        // It says it a little later, and can be moved in from then on.
        app.local_progress(4.0, 200.0, true);
        assert_eq!(known(&app), (false, true, true, true, 200.0), "{uri}");
        app.local_command("transport/pause", "{}");
        assert_eq!(state(&app), "PAUSED_PLAYBACK");
    }
    for uri in ["x-sonosapi-stream:s1?sid=254", "x-rincon-mp3radio://example.invalid/live"] {
        assert_eq!(known(&source(uri)), (true, false, false, false, 0.0), "{uri}");
    }
    // So with a song of a list, whose place says nothing of it either.
    let mut app = app();
    app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:al1","title":"Low Tide"}"#);
    answer(&mut app, r#"{"url":"/api/stream/audio/a","session":"s1","index":0,"queue":[{"id":"BQ:1","title":"High Tide"},{"id":"BQ:2","title":"Undertow"}],"track":{"title":"High Tide"}}"#);
    app.local_progress(3.0, 0.0, true);
    assert_eq!(known(&app), (false, true, false, true, 0.0));
}

#[test]
fn what_gives_out_for_good_is_told_of_by_name() {
    let why = "The source may be offline, or in a format this device can't play. Try again, or play something else.";
    let gives_out = |app: &mut App| {
        app.local_progress(300.0, 0.0, true);
        app.take_requests();
        app.take_local_out();
        app.local_broke(false);
        app.local_ended(false);
    };
    let station = |answered: &str| {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor Talk"}"#);
        answer(&mut app, answered);
        app
    };
    // It is begun again first, and then its source is asked for it anew.
    let mut app = station(r#"{"url":"http://example.invalid/live"}"#);
    gives_out(&mut app);
    assert_eq!((told(&mut app).1.as_str(), app.take_local_out()), ("", vec![LocalOut::Play("http://example.invalid/live".into())]));
    app.local_ended(true);
    answer(&mut app, r#"{"url":"http://example.invalid/other"}"#);
    assert_eq!((told(&mut app).1.as_str(), app.take_local_out()), ("", vec![LocalOut::Play("http://example.invalid/other".into())]));
    app.local_ended(true);
    assert_eq!(told(&mut app), ("That would not play".to_owned(), format!("This device could not play Harbor Talk. {why}")));
    assert_eq!((state(&app).as_str(), app.take_local_out()), ("PAUSED_PLAYBACK", vec![LocalOut::Stop]));
    // One that comes to its end stops without a word.
    let mut app = station(r#"{"url":"http://example.invalid/live"}"#);
    app.local_ended(false);
    assert_eq!((state(&app).as_str(), told(&mut app).1.as_str()), ("PAUSED_PLAYBACK", ""));
    // Nothing is said of a stream where the station's list has another.
    let mut app = station(r#"{"url":"http://example.invalid/a","urls":["http://example.invalid/a","http://example.invalid/b"]}"#);
    gives_out(&mut app);
    assert_eq!((told(&mut app).1.as_str(), app.take_local_out()), ("", vec![LocalOut::Play("http://example.invalid/b".into())]));
    // Nor of what the owner has just left for something else.
    let mut app = station(r#"{"url":"http://example.invalid/live"}"#);
    app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/other","title":"Ebb Radio"}"#);
    app.local_broke(false);
    app.local_ended(false);
    assert_eq!(told(&mut app).1, "");
    // A list goes on past a song, and says which.
    let mut app = station("{}");
    album(&mut app, 3);
    gives_out(&mut app);
    answer(&mut app, r#"{"url":"/api/stream/audio/b","session":"s1","index":0,"track":{"title":"T0","duration":100}}"#);
    assert_eq!(told(&mut app).1, "");
    app.local_ended(true);
    assert_eq!(told(&mut app).1, format!("This device could not play T0. {why}"));
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::PostFor { path, .. } if path == "/api/stream/s1/turn")));
}

#[test]
fn the_words_of_a_song_wait_for_its_length() {
    let looked_up = |app: &mut App| -> Vec<f32> {
        app.take_requests().into_iter().filter_map(|r| if let Request::Lyrics { song, .. } = r { Some(song.duration) } else { None }).collect()
    };
    let begun = || {
        let mut app = app();
        app.settings.lyrics_agreed = true;
        app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a1.mp3?sid=9","title":"High Tide"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/a","track":{"id":"tr:1","title":"High Tide","artist":"Pale Harbor"}}"#);
        app.local_progress(1.0, 0.0, true);
        app.stack.push(Screen::Now);
        app.push(Kind::Lyrics, "Lyrics".into(), None);
        app
    };
    // It comes, and the song is looked up once, by that.
    let mut app = begun();
    app.tick(0.5);
    assert!(looked_up(&mut app).is_empty() && titles(&app) == ["Looking for lyrics\u{2026}"]);
    app.local_progress(2.0, 200.0, true);
    app.tick(0.5);
    assert_eq!(looked_up(&mut app), [200.0]);
    app.tick(6.0);
    assert!(looked_up(&mut app).is_empty());
    // It does not come: looked up without, in the end.
    let mut app = begun();
    for _ in 0..8 {
        app.tick(0.5);
    }
    assert!(looked_up(&mut app).is_empty());
    for _ in 0..4 {
        app.tick(0.5);
    }
    assert_eq!(looked_up(&mut app), [0.0]);
}

#[test]
fn nothing_follows_a_song_by_itself_or_the_last_of_a_list() {
    let can = |app: &App| {
        let t = &app.controlled().unwrap().transport;
        (t.can_go_previous(), t.can_go_next())
    };
    let mut app = app();
    app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a1.mp3?sid=9","title":"High Tide"}"#);
    answer(&mut app, r#"{"url":"/api/stream/audio/a","track":{"id":"tr:1","title":"High Tide","duration":200}}"#);
    assert!(app.controlled().unwrap().transport.can_seek);
    assert_eq!(can(&app), (true, false));
    listed_album(&mut app, 3);
    assert_eq!(can(&app), (true, true));
    goes_to(&mut app, 2);
    assert_eq!(can(&app), (true, false));
    app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
    assert_eq!(can(&app), (true, true));
    // A station always has another song.
    app.local_command("source", r#"{"uri":"x-sonosapi-radio:st%3a1?sid=9","title":"Harbor Radio"}"#);
    answer(&mut app, r#"{"url":"/api/stream/audio/r","session":"r1","track":{"title":"Air","duration":200}}"#);
    assert_eq!(can(&app), (true, true));
}

#[test]
fn a_song_picked_after_a_book_shows_none_of_it() {
    let mut app = app();
    listed_album(&mut app, 3);
    let t = &mut app.local_zone().transport;
    (t.track_kind, t.narrator, t.book) = ("audiobook".into(), "Ada Kestrel".into(), "Field Notes".into());
    app.local_command("seek", r#"{"track":3}"#);
    app.local_ahead(3);
    let t = &app.controlled().unwrap().transport;
    assert_eq!((t.title.as_str(), t.track_kind.as_str(), t.narrator.as_str(), t.book.as_str()), ("T2", "", "", ""));
}

#[test]
fn the_list_is_saved_over_a_playlist_of_its_own_system() {
    let mut app = of_both();
    app.take_requests();
    app.push(Kind::Queue, "Queue".into(), None);
    press(&mut app, "Save Queue");
    assert_eq!(titles(&app), ["Enter a new name", "Save over an existing playlist"]);
    press(&mut app, "Save over an existing playlist");
    let sent = asked(&mut app);
    assert_eq!(sent[0].1, "/api/playlists?zone=RINCON_ONE");
    app.event(Event::Reply { token: sent[0].0, result: Ok(r#"{"items":[{"id":"SQ:4","title":"Road Trip"},{"id":"SQ:7","title":"Dinner"}]}"#.into()) });
    press(&mut app, "Road Trip");
    press(&mut app, "Save");
    let sent = asked(&mut app);
    assert_eq!((sent[0].1.as_str(), sent[0].2.as_str()), ("/api/stream/s1/save", r#"{"object_id":"SQ:4","title":"Road Trip","zone":"RINCON_ONE"}"#));
    assert_eq!(top(&app).kind, Kind::Queue, "back at the queue");
    assert!(app.toast.is_empty(), "not said before it is so");
    assert!(app.local_reply(sent[0].0, &Ok(r#"{"id":"SQ:4"}"#.into())));
    assert!(app.toast.contains("Road Trip"), "{}", app.toast);

    // A new one, by a name.
    press(&mut app, "Save Queue");
    press(&mut app, "Enter a new name");
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = "Winter".into();
    app.input(Input::PlayPause);
    let sent = asked(&mut app);
    assert_eq!((sent[0].1.as_str(), sent[0].2.as_str()), ("/api/stream/s1/save", r#"{"object_id":"","title":"Winter","zone":"RINCON_ONE"}"#));
}
