// SPDX-License-Identifier: AGPL-3.0-only

//! Long lists, read a page at a time.

use super::*;
use crate::image::Arrival;
use crate::list::{Entry, ListScreen};

/// A page of a hundred of the 250 songs of something, from `start`.
pub(super) fn songs(start: usize) -> String {
    let rows: Vec<String> = (start..250.min(start + 100)).map(|n| format!(r#"{{"id": "t{n}", "title": "Song {n}", "item_type": "track", "uri": "x-sample:t{n}"}}"#)).collect();
    format!(r#"{{"start": {start}, "returned": {}, "total": 250, "items": [{}]}}"#, rows.len(), rows.join(","))
}

/// The one read of the page on top that is under way, and where it begins.
pub(super) fn asked(app: &mut App) -> Option<(u64, usize)> {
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

pub(super) fn answer(app: &mut App, token: u64, result: Result<String, String>) {
    app.event(Event::Reply { token, result });
}

/// Open a made-up playlist whose first page is this.
pub(super) fn playlist(app: &mut App, first: String) {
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

/// A spin of the wheel, just long enough to take it to the letters.
fn spin(app: &mut App, way: Input) {
    for _ in 0..DETENTS {
        app.input(way);
        app.tick(0.035);
    }
}

/// The wheel let be until the list has gone where the letters took it.
fn rest(app: &mut App) {
    (0..60).for_each(|_| { app.tick(1.0 / 60.0); });
    assert!(app.spinning().is_none());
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
    assert_eq!((list(&app).focused().unwrap().title.as_str(), app.spinning().map(|s| s.letter)), ("Change Location", Some('A')));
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
    assert_eq!(app.spinning().map(|s| s.letter), Some('A'));
    rest(&mut app);
    // Fifty turn well enough without, Edit and all.
    app.refresh(|k| *k == Kind::Favorites);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    answer(&mut app, token, Ok(some(50)));
    spin(&mut app, Input::WheelClockwise);
    assert!(app.spinning().is_none());
}

#[test]
fn where_the_letters_start_is_worked_out_once_for_what_has_come_of_a_list() {
    let mut app = app();
    app.act(Action::Open(Kind::Browse("A:ALBUMARTIST".into()), "Artists".into()), Kind::LibraryRoot);
    let rows = |letter: &str, start: usize| {
        let rows: Vec<String> = (start..start + 100).map(|n| format!(r#"{{"id": "A:ALBUMARTIST/{n}", "title": "{letter}ble {n:03}", "kind": "artist", "is_container": true}}"#)).collect();
        format!(r#"{{"start": {start}, "total": 300, "items": [{}]}}"#, rows.join(","))
    };
    let (page, _) = asked(&mut app).unwrap();
    answer(&mut app, page, Ok(rows("A", 0)));
    let letters = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/browse/letters?") => Some(token), _ => None }).unwrap();
    app.tick(0.6);
    spin(&mut app, Input::WheelClockwise);
    let on = |app: &App| app.spinning().map(|s| s.letter);
    let found = list(&app).letter_starts().as_ptr();
    app.input(Input::WheelClockwise);
    app.draw(&mut DrawList::default(), &mut Fonts::new());
    assert_eq!((on(&app), list(&app).letter_starts().as_ptr()), (Some('A'), found), "the only one there is so far");
    // The rest of them come while the wheel is still being spun.
    answer(&mut app, letters, Ok(r#"{"letters": [{"letter": "A", "index": 0}, {"letter": "B", "index": 100}, {"letter": "M", "index": 200}]}"#.to_owned()));
    app.input(Input::WheelClockwise);
    assert_eq!(on(&app), Some('B'));
    rest(&mut app);
    // Without the backend's places it is the rows that say, as they are by
    // then: some, more of them, and all of them read again.
    let Some(Screen::List(l)) = app.stack.last_mut() else { panic!() };
    l.letters.clear();
    l.starts.take();
    assert_eq!(list(&app).letter_starts(), [('A', 0)]);
    let (page, start) = asked(&mut app).expect("the rows under B");
    answer(&mut app, page, Ok(rows("B", start)));
    assert_eq!(list(&app).letter_starts(), [('A', 0), ('B', 100)]);
    app.refresh(|_| true);
    let mut found = Vec::new();
    while let Some((page, start)) = asked(&mut app).filter(|_| found.len() < 4) {
        answer(&mut app, page, Ok(rows("C", start)));
        found.push(list(&app).letter_starts().to_vec());
    }
    assert_eq!(found, [vec![('B', 100), ('C', 0)], vec![('C', 0)]]);
}

/// Open one of these pages with sixty rows, half of them under A and half
/// under M, and spin the wheel through it: to the letters, which are at A.
fn spun_through(app: &mut App, kind: Kind) {
    app.act(Action::Open(kind.clone(), "A Long List".into()), Kind::Music);
    let (token, path) = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") || path.starts_with("/api/playlists") => Some((token, path)), _ => None }).unwrap();
    let rows: Vec<String> = (0..60).map(|n| format!(r#"{{"id": "FV:2/{n}", "title": "{} {n:02}", "kind": "favorite", "uri": "x-sample:f{n}"}}"#, if n < 30 { "Able" } else { "Moss" })).collect();
    answer(app, token, Ok(format!(r#"{{"items": [{}], "total": 60}}"#, rows.join(","))));
    assert_eq!(list(app).letter_starts(), [('A', 0), ('M', 30)], "{path}");
    app.tick(0.6);
    spin(app, Input::WheelClockwise);
    assert_eq!(app.spinning().map(|s| s.letter), Some('A'));
    app.take_requests();
}

#[test]
fn a_press_on_a_letter_goes_to_it() {
    let mut app = app();
    spun_through(&mut app, Kind::Favorites);
    app.input(Input::WheelClockwise);
    assert_eq!((app.spinning().map(|s| s.letter), list(&app).drum.focus()), (Some('M'), DETENTS - 1));
    let pages = app.stack.len();
    app.input(Input::Select);
    // At once, and that is all it does: the row behind the letter is left
    // alone.
    assert!(app.spinning().is_none());
    assert_eq!((app.stack.len(), list(&app).focused().unwrap().title.as_str()), (pages, "Moss 30"));
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Post { .. })));
    // From there the wheel goes by rows again.
    app.input(Input::WheelClockwise);
    assert_eq!(list(&app).focused().unwrap().title, "Moss 31");
}

#[test]
fn a_press_let_go_as_the_letters_leave_opens_nothing() {
    let mut app = app();
    app.settings.style = crate::style::BASIC_BLACK;
    app.refresh(|_| false);
    spun_through(&mut app, Kind::Favorites);
    app.input(Input::WheelClockwise);
    let pages = app.stack.len();
    // Pressed on the M, and told of only when the wheel has rested already.
    while app.spinning().is_some() {
        app.tick(1.0 / 60.0);
    }
    app.tick(0.1);
    app.input(Input::Select);
    assert_eq!((app.stack.len(), list(&app).focused().unwrap().title.as_str()), (pages, "Moss 30"));
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Post { .. })));
    // Nothing on the page moves any more, and still the app wakes in time
    // for the next press to count.
    let mut waited = 0.0;
    while let Some(wait) = app.wake_in().filter(|wait| *wait < 0.2 && waited < 1.0) {
        app.tick(wait.max(1.0 / 60.0));
        waited += wait.max(1.0 / 60.0);
    }
    assert!((0.14..0.2).contains(&waited), "{waited}");
    app.input(Input::Select);
    assert!(app.stack.len() > pages || !app.take_requests().is_empty());
}

#[test]
fn letters_go_with_the_page_they_are_of() {
    let mut app = app();
    spun_through(&mut app, Kind::Favorites);
    rest(&mut app);
    assert_eq!(list(&app).focused().unwrap().title, "Able 00");
    spun_through(&mut app, Kind::Playlists);
    app.input(Input::WheelClockwise);
    assert_eq!(app.spinning().map(|s| s.letter), Some('M'));
    // Back, before the wheel has rested: the page before has letters too,
    // but the wheel is not on them.
    app.input(Input::Back);
    assert!(app.spinning().is_none());
    app.tick(1.0 / 60.0);
    assert_eq!(app.spin_dim, 0.0);
    rest(&mut app);
    assert_eq!(list(&app).focused().unwrap().title, "Able 00");
}

#[test]
fn a_letter_is_seen_while_the_wheel_spins() {
    let mut app = app();
    app.settings.style = crate::style::BASIC_BLACK;
    app.refresh(|_| false);
    app.act(Action::Open(Kind::Favorites, "Everything".into()), Kind::Music);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    // Four rows to a letter.
    let rows: Vec<String> = (0..104).map(|n| format!(r#"{{"id": "FV:2/{n}", "title": "{}ble {n:03}", "kind": "favorite", "uri": "x-sample:f{n}"}}"#, char::from(b'A' + n / 4))).collect();
    answer(&mut app, token, Ok(format!(r#"{{"items": [{}], "total": 104}}"#, rows.join(","))));
    app.tick(0.6);
    spin(&mut app, Input::WheelClockwise);
    let mut fonts = Fonts::new();
    // The large letter, and how much of it there is.
    let mut look = |app: &App| {
        let mut frame = DrawList::default();
        app.draw(&mut frame, &mut fonts);
        frame.cmds.iter().filter_map(|cmd| match cmd { crate::draw::Cmd::Glyph { key, color, .. } => Some((key.size_steps, color.a)), _ => None }).max_by_key(|(size, _)| *size).unwrap().1
    };
    for _ in 0..3 {
        app.input(Input::WheelClockwise);
        app.tick(0.035);
    }
    // It is there at every moment, though none is on for long.
    for _ in 0..8 {
        app.input(Input::WheelClockwise);
        assert_eq!(look(&app), 1.0, "{:?}", app.spinning().map(|s| s.letter));
        app.tick(0.0175);
        assert_eq!(look(&app), 1.0);
        app.tick(0.0175);
    }
    // One at a time, each fades in.
    app.tick(0.15);
    app.input(Input::WheelClockwise);
    assert_eq!(look(&app), 0.0);
    app.tick(0.045);
    assert!((0.2..0.95).contains(&look(&app)));
    app.tick(0.05);
    assert_eq!(look(&app), 1.0);
}

#[test]
fn letters_stand_beside_the_rows() {
    use crate::draw::Cmd;
    for (style, moves) in [("basic-black", false), ("denim", false), ("murmuration", true)] {
        let mut app = app();
        app.settings.style = crate::style::index_of(style).unwrap();
        app.refresh(|_| false);
        app.draw_motion_whole();
        spun_through(&mut app, Kind::Favorites);
        let mut fonts = Fonts::new();
        let mut look = |app: &App| {
            let mut frame = DrawList::default();
            app.draw(&mut frame, &mut fonts);
            let arc = frame.cmds.iter().find_map(crate::drum::arc_of).unwrap().0;
            // What is written, and where it begins: in the heading, below it
            // at the left, and in the rows.
            let mut parts = [Vec::new(), Vec::new(), Vec::new()];
            for cmd in &frame.cmds {
                let Cmd::Glyph { x, y, key, color } = cmd else { continue };
                // (Not the soft shade a letter may stand in.)
                if fonts.bitmap(*key).is_none() || *key == key.shade(false) || *key == key.shade(true) {
                    continue;
                }
                let part = if *y < 66 { 0 } else if (*x as f32) < arc { 1 } else { 2 };
                parts[part].push((*x, *y, *key, color.a));
            }
            // Boxes from the left column that reach in among the rows.
            let over = frame.cmds.iter().filter(|cmd| match cmd {
                Cmd::Fill { rect, .. } | Cmd::Gradient { rect, .. } => rect.x < arc && rect.x + rect.w > arc + 2.0 && rect.y > 66.0,
                _ => false,
            }).count();
            (parts, over)
        };
        (0..12).for_each(|_| { app.tick(1.0 / 60.0); });
        let ([heading, letters, rows], over) = look(&app);
        rest(&mut app);
        spin(&mut app, Input::WheelClockwise);
        app.input(Input::Select);
        (0..60).for_each(|_| { app.tick(1.0 / 60.0); });
        let ([after, side, _], _) = look(&app);
        // The A it is on, and the M below it.
        assert_eq!(letters.len(), 2, "{style}: {letters:?}");
        assert!(side.len() > 4, "{style}: the row on the line is told of at the left again");
        assert!(rows.len() > 30 && rows.iter().all(|(.., a)| *a < 0.31), "{style}: every row is there, and dim");
        assert_eq!(over, 0, "{style}");
        // The heading is as bright as ever.
        let brightest = |part: &[(i32, i32, crate::text::GlyphKey, f32)]| part.iter().map(|(.., a)| *a).fold(0.0, f32::max);
        assert_eq!(brightest(&heading), brightest(&after), "{style}");
        assert_eq!(app.motion_frame().is_some(), moves);
    }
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

#[test]
fn only_the_rows_near_the_line_are_made() {
    // A list of 4,000 songs, each with a picture, wherever the wheel is.
    let app = app();
    let mut page = ListScreen::new(1, Kind::Queue, "Queue".into());
    page.entries = (0..4000).map(|n| Entry { art: format!("/art/{n}"), ..Entry::new(format!("Song {n}"), Action::None) }).collect();
    for at in [0, 5, 2000, 3999] {
        page.jump(at);
        let asked = std::cell::RefCell::new(Vec::new());
        let art = |art: &str| {
            asked.borrow_mut().push(art.to_owned());
            Arrival::Coming
        };
        page.draw(&mut DrawList::default(), &mut Fonts::new(), app.style(), &app.images, art, 480.0, 360.0, "", "");
        let asked = asked.into_inner();
        assert!(asked.len() < 20 && asked.contains(&format!("/art/{at}")), "{at}: {asked:?}");
    }
}

/// What the row under the wheel says.
fn on(app: &App) -> &str {
    &list(app).focused().unwrap().title
}

/// A page of a queue of `total` songs, from `start`.
fn queued(start: usize, total: usize) -> String {
    let rows: Vec<String> = (start..total.min(start + 100)).map(|n| format!(r#"{{"id": "Q:0/{}", "title": "Song {}", "uri": "x-sample:q{n}"}}"#, n + 1, n + 1)).collect();
    format!(r#"{{"start": {start}, "returned": {}, "total": {total}, "items": [{}]}}"#, rows.len(), rows.join(","))
}

/// The queue page, with this many songs and the wheel on this row.
fn queue_on(row: &str, songs: usize) -> App {
    let mut app = app();
    let token = asked_token(&open_queue(&mut app));
    answer(&mut app, token, Ok(queued(0, songs)));
    let at = titles(&app).iter().position(|title| *title == row).unwrap();
    let Some(Screen::List(list)) = app.stack.last_mut() else { panic!("a list is not on top") };
    list.jump(at);
    app
}

/// The queue has changed elsewhere, and its first page is here again, now of
/// this many songs.
fn queue_changed(app: &mut App, songs: usize) {
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE05".into() });
    let (token, start) = asked(app).expect("the queue is read again");
    assert_eq!(start, 0);
    answer(app, token, Ok(queued(0, songs)));
}

#[test]
fn the_wheel_stays_on_a_row_at_the_foot_of_a_list_read_again() {
    for row in ["Edit Queue", "Save Queue", "Clear Queue"] {
        let mut app = queue_on(row, 5);
        for songs in [6, 3, 100] {
            queue_changed(&mut app, songs);
            assert_eq!((on(&app), list(&app).total), (row, songs));
        }
    }

    // One of several pages, as the player comes back on the network.
    let mut app = app();
    playlist(&mut app, songs(0));
    while on(&app) != "Edit" {
        app.input(Input::WheelClockwise);
        if let Some((token, start)) = asked(&mut app) {
            answer(&mut app, token, Ok(songs(start)));
        }
    }
    app.event(Event::Online(false));
    app.event(Event::Online(true));
    for from in [0, 200] {
        let (token, start) = asked(&mut app).unwrap();
        assert_eq!(start, from);
        answer(&mut app, token, Ok(songs(start)));
        assert_eq!(on(&app), "Edit");
    }
}

#[test]
fn a_press_on_the_foot_of_a_longer_list_waits_until_that_is_read_so_far() {
    let mut app = queue_on("Edit Queue", 90);
    queue_changed(&mut app, 230);
    for start in [100, 200] {
        // The row on the line is a song until then, which would be played.
        app.input(Input::Select);
        let sent = app.take_requests();
        let [Request::Get { token, path }] = &sent[..] else { panic!("{sent:?}") };
        assert!(path.contains(&format!("start={start}&")), "{path}");
        answer(&mut app, *token, Ok(queued(start, 230)));
    }
    assert_eq!(on(&app), "Edit Queue");
    app.input(Input::Select);
    assert_eq!(on(&app), "Done");
}

#[test]
fn turned_meanwhile_the_wheel_does_not_go_back_to_the_foot() {
    let mut app = queue_on("Clear Queue", 90);
    queue_changed(&mut app, 130);
    app.input(Input::WheelCounterclockwise);
    let row = on(&app).to_owned();
    let (token, _) = asked(&mut app).unwrap();
    answer(&mut app, token, Ok(queued(100, 130)));
    assert_eq!(on(&app), row);
}

#[test]
fn the_wheel_goes_with_its_alarm_when_the_alarms_change() {
    let mut app = app();
    // Each at the hour of its number.
    let read = |app: &mut App, ids: &[u32]| {
        let rows: Vec<String> = ids.iter().map(|id| format!(r#"{{"ID": "{id}", "StartTime": "0{id}:00:00", "Recurrence": "DAILY", "Enabled": "1", "RoomUUID": "RINCON_SAMPLE05", "room": "Study"}}"#)).collect();
        let token = app.take_requests().into_iter().find_map(|r| match r {
            Request::Get { token, path } if path.starts_with("/api/alarms") => Some(token),
            _ => None,
        });
        answer(app, token.expect("the alarms are read"), Ok(format!(r#"{{"alarms": [{}]}}"#, rows.join(","))));
    };
    app.act(Action::Open(Kind::Alarms, "Alarms & Timers".into()), Kind::Settings);
    read(&mut app, &[3, 7]);
    for (row, before, after) in [("7:00 AM (On)", [1, 3, 7], [2, 7, 8]), ("New Alarm", [1, 2, 3], [4, 5, 6])] {
        focus(&mut app, row);
        for ids in [&before[..], &after[..], &[7]] {
            app.event(Event::Notice { kind: "alarms".into(), zone: String::new() });
            read(&mut app, ids);
            assert_eq!(on(&app), row, "{ids:?}");
        }
    }
}
