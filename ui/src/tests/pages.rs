// SPDX-License-Identifier: AGPL-3.0-only

//! Long lists, read a page at a time.

use super::*;

/// A page of a hundred of the 250 songs of something, from `start`.
fn songs(start: usize) -> String {
    let rows: Vec<String> = (start..250.min(start + 100)).map(|n| format!(r#"{{"id": "t{n}", "title": "Song {n}", "item_type": "track", "uri": "x-sample:t{n}"}}"#)).collect();
    format!(r#"{{"start": {start}, "returned": {}, "total": 250, "items": [{}]}}"#, rows.len(), rows.join(","))
}

/// The one read of the page on top that is under way, and where it begins.
fn asked(app: &mut App) -> Option<(u64, usize)> {
    let reads: Vec<(u64, usize)> = app.take_requests().into_iter().filter_map(|r| match r {
        Request::Get { token, path } if path.contains("count=100") => {
            let of = |name: &str| path.split(name).nth(1).map(|rest| rest.split('&').next().unwrap().parse().unwrap());
            Some((token, of("start=").or(of("index=")).unwrap()))
        }
        _ => None,
    }).collect();
    assert!(reads.len() < 2, "{reads:?}");
    reads.first().copied()
}

fn answer(app: &mut App, token: u64, result: Result<String, String>) {
    app.event(Event::Reply { token, result });
}

/// Open a made-up playlist whose first page is this.
fn playlist(app: &mut App, first: String) {
    open_music(app);
    let item: crate::model::Item = serde_json::from_value(serde_json::json!({ "id": "SQ:3", "title": "Long Way Home", "kind": "playlist", "uri": "x-sample:long", "is_container": true })).unwrap();
    app.act(Action::Item(Box::new(item), None), Kind::Playlists);
    let (token, start) = asked(app).expect("the playlist is read");
    assert_eq!(start, 0);
    answer(app, token, Ok(first));
}

/// Open one of 250 songs, and go down to where its second page is asked
/// for.
fn long_playlist(app: &mut App) -> (u64, usize) {
    playlist(app, songs(0));
    for _ in 0..90 {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
        if let Some(read) = asked(app) {
            return read;
        }
    }
    panic!("the second page is not asked for");
}

/// The rows a list of these songs has: its own first one, then each song
/// once, in its place, and the row to change it by once all are read.
fn in_order(app: &App, songs: usize) {
    let rows = titles(app);
    assert_eq!(rows[0], "All Songs");
    for (n, row) in rows[1..=songs].iter().enumerate() {
        assert_eq!(*row, format!("Song {n}"), "row {}", n + 1);
    }
    let rest: &[&str] = if songs == 250 { &["", "Edit"] } else { &[] };
    assert_eq!(&rows[songs + 1..], rest);
}

#[test]
fn a_long_playlist_goes_on_where_the_page_before_ended() {
    let mut app = app();
    let (token, start) = long_playlist(&mut app);
    in_order(&app, 100);
    assert_eq!(start, 100);
    answer(&mut app, token, Ok(songs(100)));
    in_order(&app, 200);
    let last = loop {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
        if let Some(read) = asked(&mut app) {
            break read;
        }
    };
    assert_eq!(last.1, 200);
    answer(&mut app, last.0, Ok(songs(200)));
    in_order(&app, 250);
    // The heading counts songs, and a song plays from its own place.
    let mut fonts = Fonts::new();
    for (row, count) in [(0, "1 / 250"), (1, "1 / 250"), (151, "151 / 250"), (250, "250 / 250")] {
        let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
        l.jump(row);
        assert_eq!(l.count(), count);
        app.draw(&mut DrawList::default(), &mut fonts);
    }
    let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
    l.jump(151);
    assert_eq!(l.focused().unwrap().title, "Song 150");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Play from Here");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert!(sent.iter().any(|(path, body)| path.ends_with("/source") && body.ends_with(r#""start_track":151}"#)), "{sent:?}");
}

#[test]
fn a_services_own_list_goes_on_where_the_page_before_ended() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    let (token, _) = asked(&mut app).unwrap();
    answer(&mut app, token, Ok(songs(0)));
    let next = loop {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
        if let Some(read) = asked(&mut app) {
            break read;
        }
    };
    answer(&mut app, next.0, Ok(songs(next.1)));
    let rows = titles(&app);
    assert_eq!((rows.len(), rows[0], rows[1], rows[100], rows[101], rows[200]), (201, "Search", "Song 0", "Song 99", "Song 100", "Song 199"));
}

#[test]
fn a_later_page_that_fails_leaves_the_rows_shown_and_is_asked_for_again() {
    let mut app = app();
    let (mut token, start) = long_playlist(&mut app);
    let at = list(&app).drum.focus();
    for _ in 0..2 {
        answer(&mut app, token, Err("no answer".to_owned()));
        in_order(&app, 100);
        assert_eq!((list(&app).drum.focus(), list(&app).message.as_str(), list(&app).failed), (at, "", false));
        assert!(asked(&mut app).is_none(), "not again by itself");
        app.input(Input::WheelCounterclockwise);
        app.input(Input::WheelClockwise);
        let (again, from) = asked(&mut app).expect("asked for again as the wheel turns");
        assert_eq!(from, start);
        token = again;
    }
    answer(&mut app, token, Ok(songs(100)));
    in_order(&app, 200);
}

#[test]
fn a_long_list_read_again_keeps_its_place() {
    // All 250 songs read, and the wheel on the 180th.
    let read_all = || {
        let mut app = app();
        let (token, _) = long_playlist(&mut app);
        answer(&mut app, token, Ok(songs(100)));
        let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
        l.jump(175);
        for _ in 0..5 {
            app.input(Input::WheelClockwise);
            app.tick(0.6);
            if let Some((token, start)) = asked(&mut app) {
                answer(&mut app, token, Ok(songs(start)));
            }
        }
        in_order(&app, 250);
        assert_eq!(list(&app).focused().unwrap().title, "Song 179");
        app
    };
    // As after a sleep: the stream of events begins again, and what is shown
    // is read again.
    let again = |app: &mut App| {
        app.event(Event::Online(false));
        app.event(Event::Online(true));
        asked(app).expect("the page is read again")
    };
    let mut app = read_all();
    let (token, start) = again(&mut app);
    assert_eq!(start, 0);
    let named = |start: usize, name: &str| songs(start).replace("Song", name);
    answer(&mut app, token, Ok(named(0, "Tune")));
    // Its first page is as it is now. The rest is shown as it was, and read
    // again beginning with the page the wheel is on.
    assert_eq!(list(&app).focused().unwrap().title, "Song 179");
    assert_eq!((titles(&app)[100], titles(&app)[101], titles(&app).len()), ("Tune 99", "Song 100", 253));
    let (token, start) = asked(&mut app).expect("the wheel's page");
    assert_eq!(start, 100);
    answer(&mut app, token, Ok(named(100, "Tune")));
    assert_eq!(list(&app).focused().unwrap().title, "Tune 179");
    assert_eq!((titles(&app)[200], titles(&app)[201]), ("Tune 199", "Song 200"));
    // The last one as the wheel comes near it, and once only.
    app.input(Input::WheelClockwise);
    let (token, start) = asked(&mut app).expect("the last page");
    assert_eq!(start, 200);
    answer(&mut app, token, Ok(named(200, "Tune")));
    for _ in 0..80 {
        app.input(Input::WheelClockwise);
        app.tick(0.1);
        assert_eq!(asked(&mut app), None);
    }
    let rows = titles(&app);
    assert!(rows[1..251].iter().enumerate().all(|(n, row)| *row == format!("Tune {n}")));
    assert_eq!(rows[251..], ["", "Edit"]);

    // It has become shorter meanwhile, or nothing at all.
    let mut app = read_all();
    let (token, _) = again(&mut app);
    answer(&mut app, token, Ok(songs(0).replace("\"total\": 250", "\"total\": 150")));
    assert_eq!(list(&app).focused().unwrap().title, "Song 149");
    let mut app = read_all();
    let (token, _) = again(&mut app);
    answer(&mut app, token, Ok(r#"{"start": 0, "returned": 0, "total": 0, "items": []}"#.to_owned()));
    assert!(!titles(&app).iter().any(|row| row.starts_with("Song")), "{:?}", titles(&app));
}

#[test]
fn a_song_of_a_changed_queue_is_not_pressed_before_it_is_read_again() {
    // A queue of 250 songs under edit, the wheel far down in it.
    let mut app = app();
    let first = open_queue(&mut app);
    answer(&mut app, asked_token(&first), Ok(songs(0)));
    app.act(Action::QueueEdit, Kind::Queue);
    for row in [95, 180] {
        let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
        l.jump(row);
        app.input(Input::WheelClockwise);
        let (token, start) = asked(&mut app).expect("the next page");
        answer(&mut app, token, Ok(songs(start)));
    }
    assert_eq!((list(&app).focused().unwrap().title.as_str(), titles(&app).len()), ("Song 181", 252));
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::QueueRow(182));
    keys(&mut app, &[Input::Back]);

    // It has changed. A press on a row from before does nothing, whether its
    // page is on the way or did not come, for which it asks again.
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE05".into() });
    let (token, _) = asked(&mut app).expect("read again");
    let changed = |start: usize| songs(start).replace("Song", "Tune");
    answer(&mut app, token, Ok(changed(0)));
    let (token, start) = asked(&mut app).expect("the wheel's page");
    assert_eq!(start, 100);
    keys(&mut app, &[Input::Select]);
    assert_eq!((list(&app).kind.clone(), asked(&mut app)), (Kind::Queue, None));
    answer(&mut app, token, Err(String::new()));
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Queue);
    let (token, start) = asked(&mut app).expect("asked for again");
    assert_eq!(start, 100);
    answer(&mut app, token, Ok(changed(100)));
    keys(&mut app, &[Input::Select]);
    assert_eq!((list(&app).kind.clone(), list(&app).title.as_str()), (Kind::QueueRow(182), "Tune 181"));
}

/// Press the row of this title, choose this from what it asks, and return
/// what is sent for it.
fn edited(app: &mut App, row: usize, choice: &str) -> (String, serde_json::Value) {
    let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
    l.jump(row);
    keys(app, &[Input::Select]);
    focus(app, choice);
    keys(app, &[Input::Select]);
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { path, body, .. } => Some((path, body)), _ => None }).expect("something is sent");
    (sent.0, serde_json::from_str(&sent.1).unwrap())
}

#[test]
fn a_song_of_a_long_playlist_is_edited_where_it_is() {
    let mut app = app();
    let (mut token, _) = long_playlist(&mut app);
    for start in [100, 200] {
        answer(&mut app, token, Ok(songs(start)));
        for _ in 0..100 {
            app.input(Input::WheelClockwise);
            app.tick(0.6);
        }
        token = asked(&mut app).map_or(0, |a| a.0);
    }
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    let rows = titles(&app);
    assert_eq!((rows.len(), rows[0], rows[249], rows[251]), (252, "Song 0", "Song 249", "Done"));
    assert_eq!((list(&app).title.as_str(), list(&app).focused().unwrap().title.as_str()), ("Edit Long Way Home", "Done"));
    let (path, body) = edited(&mut app, 150, "Remove Song");
    assert_eq!((path.as_str(), &body["index"]), ("/api/playlists/remove-track", &151.into()));
    let (path, body) = edited(&mut app, 220, "Move Down");
    assert_eq!((path.as_str(), &body["index"], &body["to"]), ("/api/playlists/move-track", &221.into(), &222.into()));
    // Back leaves the editing first, with the wheel where it was.
    keys(&mut app, &[Input::Back]);
    in_order(&app, 250);
    assert_eq!((list(&app).title.as_str(), list(&app).focused().unwrap().title.as_str()), ("Long Way Home", "Song 220"));
}

#[test]
fn a_song_a_playlist_has_twice_is_the_one_chosen() {
    let mut app = app();
    let song = |id: &str| format!(r#"{{"id": "{id}", "title": "{id}", "item_type": "track", "uri": "x-sample:{id}"}}"#);
    playlist(&mut app, format!(r#"{{"start": 0, "total": 4, "items": [{}]}}"#, ["tide", "reef", "tide", "cove"].map(song).join(",")));
    assert_eq!(titles(&app), ["All Songs", "tide", "reef", "tide", "cove", "", "Edit"]);
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    assert_eq!(edited(&mut app, 2, "Remove Song").1["index"], 3);
    keys(&mut app, &[Input::Back]);
    let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
    l.jump(3);
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Play from Here");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert!(sent.iter().any(|(path, body)| path.ends_with("/source") && body.ends_with(r#""start_track":3}"#)), "{sent:?}");
}

#[test]
fn a_list_opened_again_is_not_being_edited() {
    let mut app = app();
    for _ in 0..2 {
        playlist(&mut app, r#"{"start": 0, "total": 1, "items": [{"id": "tide", "title": "Tide", "item_type": "track", "uri": "x-sample:tide"}]}"#.to_owned());
        assert_eq!((titles(&app).as_slice(), list(&app).title.as_str()), (["All Songs", "Tide", "", "Edit"].as_slice(), "Long Way Home"));
        focus(&mut app, "Edit");
        keys(&mut app, &[Input::Select]);
        assert_eq!((titles(&app).as_slice(), list(&app).title.as_str()), (["Tide", "", "Done"].as_slice(), "Edit Long Way Home"));
        keys(&mut app, &[Input::Home]);
    }
}

#[test]
fn a_later_page_a_service_refuses_is_the_end_of_its_list() {
    let mut app = app();
    let (token, _) = long_playlist(&mut app);
    answer(&mut app, token, Ok(r#"{"items": [], "error": {"message": "The tide is out."}}"#.to_owned()));
    in_order(&app, 100);
    assert_eq!((list(&app).message.as_str(), list(&app).failed), ("", false));
    for _ in 0..40 {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
    }
    assert!(asked(&mut app).is_none(), "its service is left alone");
}

#[test]
fn a_home_of_shelves_is_read_once_and_keeps_its_rows() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    let (token, _) = asked(&mut app).unwrap();
    // A shelf without a name of its own is its rows, so the page has more
    // rows than the service said.
    let stations: Vec<String> = (0..20).map(|n| format!(r#"{{"id": "st{n}", "title": "Station {n}", "item_type": "stream", "uri": "x-sample:st{n}"}}"#)).collect();
    answer(&mut app, token, Ok(format!(r#"{{"index": 0, "total": 2, "items": [{{"title": "", "children": [{}]}}, {{"id": "g", "title": "Genres", "is_container": true}}]}}"#, stations.join(","))));
    let rows = titles(&app).len();
    assert_eq!(rows, 22);
    for _ in 0..25 {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
    }
    assert!(asked(&mut app).is_none(), "there is no more to read");
    assert_eq!(titles(&app).iter().filter(|t| **t == "Search").count(), 1);
}

/// Seven quick detents, as many as take the wheel to the letters.
fn spin(app: &mut App, way: Input) {
    for _ in 0..7 {
        app.input(way);
        app.tick(0.02);
    }
}

/// The wheel let be until the list has gone where the letters took it.
fn rest(app: &mut App) {
    (0..60).for_each(|_| { app.tick(1.0 / 60.0); });
    assert!(app.spin.is_none());
}

#[test]
fn a_letter_is_found_below_a_lists_own_rows() {
    let mut app = app();
    app.act(Action::Open(Kind::Service { sid: 254, item: "local".into() }, "Local Radio".into()), Kind::Music);
    // Three hundred stations, a hundred to a letter.
    let page = |start: usize| {
        let rows: Vec<String> = (start..start + 100).map(|n| format!(r#"{{"id": "s{n}", "title": "{} FM {n}", "item_type": "stream", "uri": "x-sample:s{n}"}}"#, ["Able", "Brook", "Moss"][n / 100])).collect();
        format!(r#"{{"index": {start}, "total": 300, "items": [{}]}}"#, rows.join(","))
    };
    let (token, _) = asked(&mut app).unwrap();
    answer(&mut app, token, Ok(page(0)));
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/254/letters?") => Some(token), _ => None }).expect("where each letter starts");
    answer(&mut app, token, Ok(r#"{"letters": [{"letter": "A", "index": 0}, {"letter": "B", "index": 100}, {"letter": "M", "index": 200}]}"#.to_owned()));
    // A spin that has come up to a row of the list's own is at the first
    // letter there is, and rests on the first row of what is listed.
    for _ in 0..6 {
        app.input(Input::WheelClockwise);
        app.tick(0.6);
    }
    spin(&mut app, Input::WheelCounterclockwise);
    assert_eq!((list(&app).focused().unwrap().title.as_str(), app.spin.map(|s| s.0)), ("Change Location", Some('A')));
    rest(&mut app);
    assert_eq!(list(&app).focused().unwrap().title, "Able FM 0");
    app.go_to_letter('M');
    let (token, start) = asked(&mut app).expect("M's page");
    assert_eq!((start, list(&app).entries.len()), (200, 301));
    answer(&mut app, token, Ok(page(200)));
    assert_eq!(list(&app).focused().unwrap().title, "Moss FM 200");
    // Up from there, the page before it.
    let (token, start) = asked(&mut app).or_else(|| {
        app.input(Input::WheelCounterclockwise);
        asked(&mut app)
    }).expect("the page above");
    assert_eq!(start, 100);
    answer(&mut app, token, Ok(page(100)));
    let rows = titles(&app);
    assert_eq!((rows.len(), rows[0], rows[1], rows[100], rows[101], rows[200], rows[201], rows[300]), (301, "Change Location", "Able FM 0", "Able FM 99", "Brook FM 100", "Brook FM 199", "Moss FM 200", "Moss FM 299"));
    assert!(list(&app).entries.iter().all(|e| !e.hole));
    assert_eq!(list(&app).next, None);
}

#[test]
fn a_long_list_of_favorites_has_letters_too() {
    let mut app = app();
    app.act(Action::Open(Kind::Favorites, "Sonos Favorites".into()), Kind::Music);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    let some = |count: usize| {
        let rows: Vec<String> = (0..count).map(|n| format!(r#"{{"id": "FV:2/{n}", "title": "{} {n:02}", "kind": "favorite", "uri": "x-sample:f{n}"}}"#, if n < 30 { "Able" } else { "Moss" })).collect();
        format!(r#"{{"items": [{}], "total": {count}}}"#, rows.join(","))
    };
    answer(&mut app, token, Ok(some(60)));
    assert_eq!(titles(&app).last().copied(), Some("Edit"));
    assert_eq!(list(&app).letter_starts(), [('A', 0), ('M', 30)], "Edit is not one of them");
    spin(&mut app, Input::WheelClockwise);
    assert_eq!(app.spin.map(|s| s.0), Some('A'));
    rest(&mut app);
    // Fifty turn well enough without, Edit and all.
    app.refresh(|k| *k == Kind::Favorites);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    answer(&mut app, token, Ok(some(50)));
    spin(&mut app, Input::WheelClockwise);
    assert!(app.spin.is_none());
}

#[test]
fn a_letter_with_nothing_there_is_not_asked_for_without_end() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Artists");
    keys(&mut app, &[Input::Select]);
    let artists: Vec<String> = (0..100).map(|n| format!(r#"{{"id": "A:ARTIST/{n}", "title": "Able {n}", "kind": "artist", "is_container": true}}"#)).collect();
    let (token, _) = asked(&mut app).unwrap();
    answer(&mut app, token, Ok(format!(r#"{{"start": 0, "total": 300, "items": [{}]}}"#, artists.join(","))));
    let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
    l.letters = vec![('A', 0), ('M', 200)];
    app.take_requests();
    app.go_to_letter('M');
    let (token, start) = asked(&mut app).expect("M's page");
    assert_eq!(start, 200);
    // The library has shrunk since.
    answer(&mut app, token, Ok(r#"{"start": 200, "total": 100, "items": []}"#.to_owned()));
    assert!(asked(&mut app).is_none());
}
