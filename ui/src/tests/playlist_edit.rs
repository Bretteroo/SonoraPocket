// SPDX-License-Identifier: AGPL-3.0-only

//! Editing the lists that can be edited, and a playlist's songs above all.

use super::pages::{answer, asked, playlist};
use super::parity::post_for;
use super::*;
use crate::model::Failure;

const FIVE: [&str; 5] = ["tide", "reef", "cove", "dune", "moss"];

/// A page of a hundred of a playlist's songs, from `start`.
pub(super) fn page<T: AsRef<str>>(songs: &[T], start: usize) -> String {
    let rows: Vec<String> = songs.iter().skip(start).take(100).map(|id| id.as_ref()).map(|id| format!(r#"{{"id": "{id}", "title": "{id}", "item_type": "track", "uri": "x-sample:{id}"}}"#)).collect();
    format!(r#"{{"start": {start}, "total": {}, "items": [{}]}}"#, songs.len(), rows.join(","))
}

fn numbered(songs: std::ops::Range<usize>) -> Vec<String> {
    songs.map(|n| format!("song {n}")).collect()
}

fn hand(app: &mut App) -> &mut crate::list::ListScreen {
    match app.stack.last_mut() {
        Some(Screen::List(list)) => list,
        _ => panic!("a list is not on top"),
    }
}

/// A playlist with these songs, read to its end and being edited.
pub(super) fn editing<T: AsRef<str>>(app: &mut App, songs: &[T]) {
    playlist(app, page(songs, 0));
    loop {
        let last = titles(app).len() - 1;
        hand(app).jump(last);
        keys(app, &[Input::WheelCounterclockwise]);
        let Some((token, start)) = asked(app) else { break };
        answer(app, token, Ok(page(songs, start)));
    }
    focus(app, "Edit");
    keys(app, &[Input::Select]);
    assert_eq!(shown(app), songs.iter().map(|s| s.as_ref()).collect::<Vec<_>>());
}

/// The songs on the page, which is still being edited.
fn shown(app: &App) -> Vec<&str> {
    let mut rows = titles(app);
    assert_eq!((rows.pop(), rows.pop()), (Some("Done"), Some("")));
    rows
}

/// Press the row in this place, and choose this from what it asks.
pub(super) fn choose(app: &mut App, row: usize, choice: &str) {
    hand(app).jump(row);
    keys(app, &[Input::Select]);
    focus(app, choice);
    keys(app, &[Input::Select]);
}

/// What goes out: the changes to the playlist, and where the reads of it
/// begin, each with its token.
#[derive(Debug, Default)]
pub(super) struct Sent {
    pub changes: Vec<(u64, String)>,
    pub reads: Vec<(u64, usize)>,
}

impl Sent {
    pub(super) fn change(&self, what: &str) -> u64 {
        assert_eq!((self.changes.len(), self.changes[0].1.as_str(), self.reads.len()), (1, what, 0));
        self.changes[0].0
    }

    fn read(&self, start: usize) -> u64 {
        assert_eq!((self.changes.len(), self.reads.len(), self.reads[0].1), (0, 1, start));
        self.reads[0].0
    }

    pub(super) fn nothing(&self) {
        assert!(self.changes.is_empty() && self.reads.is_empty(), "{self:?}");
    }
}

pub(super) fn sent(app: &mut App) -> Sent {
    let mut sent = Sent::default();
    for request in app.take_requests() {
        match request {
            Request::PostFor { token, path, body } => {
                let body: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!((&body["id"], &body["zone"]), (&"SQ:3".into(), &"RINCON_SAMPLE05".into()));
                let to = body["to"].as_u64().map(|to| format!(" to {to}")).unwrap_or_default();
                sent.changes.push((token, format!("{} {}{to}", path.trim_start_matches("/api/playlists/"), body["index"])));
            }
            Request::Get { token, path } if path.starts_with("/api/browse?object_id=SQ") => {
                let start = path.split("start=").nth(1).and_then(|rest| rest.split('&').next()).unwrap();
                sent.reads.push((token, start.parse().unwrap()));
            }
            _ => {}
        }
    }
    sent
}

fn made(app: &mut App, token: u64) {
    answer(app, token, Ok("{}".into()));
}

/// The speaker says no to a change, and why.
fn refused(app: &mut App, token: u64) {
    let why = Failure::answer("/api/playlists/move-track", 409, r#"{"error": "conflict", "code": "701", "message": "UPnP 701"}"#);
    app.event(Event::Failed(Failure { token: Some(token), zone: "RINCON_SAMPLE05".into(), ..why }));
    answer(app, token, Err("UPnP 701".into()));
}

#[test]
fn a_song_that_is_moved_or_taken_out_shows_at_once() {
    let mut app = app();
    editing(&mut app, &FIVE);
    choose(&mut app, 2, "Move Up");
    assert_eq!(shown(&app), ["tide", "cove", "reef", "dune", "moss"]);
    assert_eq!(list(&app).count(), "2 / 5", "the wheel is still on it");
    // Nothing is seen to turn: it stands where it stood.
    keys(&mut app, &[Input::Select, Input::WheelClockwise, Input::WheelClockwise]);
    app.input(Input::Select);
    assert_eq!((shown(&app).as_slice(), list(&app).drum.focus(), list(&app).drum.moving()), (FIVE.as_slice(), 2, false));
    // One taken out has the next come under the wheel, and the last one Done.
    choose(&mut app, 2, "Remove Song");
    assert_eq!((shown(&app), list(&app).count().as_str()), (vec!["tide", "reef", "dune", "moss"], "3 / 4"));
    choose(&mut app, 3, "Remove Song");
    assert_eq!((shown(&app).len(), list(&app).focused().unwrap().title.as_str()), (3, "Done"));
}

#[test]
fn the_first_song_goes_no_higher_and_the_last_no_lower() {
    let mut app = app();
    editing(&mut app, &FIVE);
    for (row, still) in [(0, "Move Up"), (4, "Move Down")] {
        choose(&mut app, row, still);
        assert_eq!(list(&app).focused().map(|e| (e.title.as_str(), e.dim)), Some((still, true)));
        keys(&mut app, &[Input::Back]);
    }
    assert_eq!(shown(&app), FIVE);
    sent(&mut app).nothing();
}

#[test]
fn speakers_are_told_of_one_change_at_a_time_in_the_order_pressed() {
    let mut app = app();
    editing(&mut app, &FIVE);
    sent(&mut app);
    choose(&mut app, 4, "Move Up");
    let first = sent(&mut app).change("move-track 5 to 4");
    choose(&mut app, 3, "Move Up");
    choose(&mut app, 0, "Remove Song");
    sent(&mut app).nothing();
    assert_eq!(shown(&app), ["reef", "moss", "cove", "dune"]);
    made(&mut app, first);
    let second = sent(&mut app).change("move-track 4 to 3");
    made(&mut app, second);
    let third = sent(&mut app).change("remove-track 1");
    assert_eq!(app.toast, "", "a move is seen, and one taken out is not gone yet");
    made(&mut app, third);
    assert!(app.toast.contains("tide"), "{}", app.toast);
    // Only now is it read again.
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&["reef", "moss", "cove", "dune"], 0)));
    assert_eq!(shown(&app), ["reef", "moss", "cove", "dune"]);
    sent(&mut app).nothing();
}

#[test]
fn nothing_is_read_again_until_the_last_change_is_made() {
    let mut app = app();
    open_music(&mut app);
    app.act(Action::Open(Kind::Playlists, "Sonos Playlists".into()), Kind::Music);
    serve(&mut app);
    app.act(Action::Open(Kind::Browse("SQ:3".into()), "Long Way Home".into()), Kind::Playlists);
    let (read, _) = asked(&mut app).unwrap();
    answer(&mut app, read, Ok(page(&FIVE, 0)));
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    choose(&mut app, 0, "Move Down");
    let first = sent(&mut app).change("move-track 1 to 2");
    choose(&mut app, 1, "Move Down");
    made(&mut app, first);
    let all = app.take_requests();
    let [Request::PostFor { token, .. }] = &all[..] else { panic!("{all:?}") };
    made(&mut app, *token);
    let paths: Vec<String> = app.take_requests().into_iter().map(|r| match r { Request::Get { path, .. } => path.split('?').next().unwrap().to_owned(), other => panic!("{other:?}") }).collect();
    assert_eq!(paths, ["/api/playlists", "/api/browse"]);
}

#[test]
fn the_way_back_from_editing_leads_to_edit_in_a_playlist_that_is_longer_now() {
    let mut app = app();
    editing(&mut app, &numbered(0..120));
    choose(&mut app, 0, "Remove Song");
    let token = sent(&mut app).change("remove-track 1");
    refused(&mut app, token);
    // Two songs have come from elsewhere, and its end can't be read at first.
    let now = numbered(0..122);
    for (start, said) in [(0, Ok(page(&now, 0))), (100, Err("HTTP 504".into())), (0, Ok(page(&now, 0)))] {
        let read = sent(&mut app).read(start);
        answer(&mut app, read, said);
    }
    assert!(!titles(&app).contains(&"Done"));
    while list(&app).plain.is_some() {
        keys(&mut app, &[Input::Back]);
    }
    let read = sent(&mut app).read(100);
    answer(&mut app, read, Ok(page(&now, 100)));
    assert_eq!((list(&app).focused().unwrap().title.as_str(), list(&app).total), ("Edit", 122));
}

#[test]
fn a_change_that_is_not_made_is_taken_back_with_those_after_it() {
    let mut app = app();
    editing(&mut app, &FIVE);
    sent(&mut app);
    choose(&mut app, 1, "Remove Song");
    choose(&mut app, 3, "Move Up");
    choose(&mut app, 1, "Remove Song");
    choose(&mut app, 0, "Move Down");
    assert_eq!((shown(&app), list(&app).focused().unwrap().title.as_str()), (vec!["moss", "tide", "dune"], "tide"));
    let first = sent(&mut app).change("remove-track 2");
    // Sent now, those after it would move and take out other songs.
    refused(&mut app, first);
    assert_eq!((shown(&app).as_slice(), list(&app).count().as_str()), (FIVE.as_slice(), "1 / 5"));
    assert_eq!(app.toast_title, app.t(Key::NoticeConflict));
    assert!(app.toast.contains(&app.zone("RINCON_SAMPLE05").unwrap().name), "{}", app.toast);
    // Whether it was made after all is known once it is read again.
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&["tide", "cove", "dune", "moss"], 0)));
    assert_eq!(shown(&app), ["tide", "cove", "dune", "moss"]);
    choose(&mut app, 1, "Remove Song");
    sent(&mut app).change("remove-track 2");
}

#[test]
fn no_change_is_taken_after_one_that_was_not_made_until_the_playlist_is_read_again() {
    // Also where it is no longer being edited when the speaker says no, and
    // is again before it has been read; and where it can't be read whole.
    for (leaves, fails) in [(false, false), (true, false), (false, true)] {
        let mut app = app();
        editing(&mut app, &FIVE);
        sent(&mut app);
        choose(&mut app, 1, "Remove Song");
        let change = sent(&mut app).change("remove-track 2");
        if leaves {
            keys(&mut app, &[Input::Back]);
        }
        refused(&mut app, change);
        if leaves {
            assert_eq!(list(&app).focused().unwrap().title, "Edit");
            keys(&mut app, &[Input::Select]);
        }
        let mut read = sent(&mut app).read(0);
        // A song says what can be done with it, and the reason stays while
        // one is not taken out. That one is not moved is said.
        choose(&mut app, 3, "Remove Song");
        assert_eq!((shown(&app).as_slice(), app.toast_title.as_str()), (FIVE.as_slice(), app.t(Key::NoticeConflict)));
        choose(&mut app, 3, "Move Up");
        assert_eq!((shown(&app).as_slice(), app.toast_title.as_str(), app.toast.as_str()), (FIVE.as_slice(), "", app.t(Key::NoticeError)));
        sent(&mut app).nothing();
        if fails {
            answer(&mut app, read, Err("HTTP 504".into()));
            read = sent(&mut app).read(0);
            choose(&mut app, 3, "Remove Song");
            assert_eq!(shown(&app), FIVE);
        }
        // It was made after all.
        answer(&mut app, read, Ok(page(&["tide", "cove", "dune", "moss"], 0)));
        assert_eq!(shown(&app), ["tide", "cove", "dune", "moss"]);
        choose(&mut app, 2, "Move Up");
        sent(&mut app).change("move-track 3 to 2");
    }
}

#[test]
fn the_last_song_is_back_where_it_was_not_taken_out() {
    for leaves in [false, true] {
        let mut app = app();
        editing(&mut app, &["tide", "reef"]);
        sent(&mut app);
        choose(&mut app, 0, "Remove Song");
        choose(&mut app, 0, "Remove Song");
        assert!(titles(&app).is_empty());
        if leaves {
            keys(&mut app, &[Input::Back]);
        }
        let first = sent(&mut app).change("remove-track 1");
        refused(&mut app, first);
        assert_eq!(titles(&app), ["tide", "reef", "", if leaves { "Edit" } else { "Done" }]);
        let read = sent(&mut app).read(0);
        answer(&mut app, read, Ok(page(&["tide", "reef"], 0)));
        assert_eq!((titles(&app).len(), list(&app).message.as_str()), (if leaves { 5 } else { 4 }, ""));
    }
}

#[test]
fn one_playlist_s_changes_go_on_where_another_s_are_not_made() {
    let mut app = app();
    editing(&mut app, &FIVE);
    sent(&mut app);
    choose(&mut app, 1, "Remove Song");
    choose(&mut app, 1, "Remove Song");
    let first = sent(&mut app).change("remove-track 2");
    // Off to another, which is edited while the first is not answered for.
    app.act(Action::Open(Kind::Browse("SQ:4".into()), "Night Drive".into()), Kind::Playlists);
    let (read, _) = asked(&mut app).unwrap();
    answer(&mut app, read, Ok(page(&["pier", "quay", "lock"], 0)));
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    choose(&mut app, 2, "Move Up");
    assert!(post_for(&mut app).is_empty());
    refused(&mut app, first);
    let sent = post_for(&mut app);
    assert_eq!((sent.len(), &sent[0].2["id"], &sent[0].2["index"]), (1, &"SQ:4".into(), &3.into()));
    assert_eq!(shown(&app), ["pier", "lock", "quay"]);
}

#[test]
fn a_list_changed_while_it_is_read_is_read_once_more() {
    let mut app = app();
    playlist(&mut app, page(&FIVE, 0));
    sent(&mut app);
    app.refresh(|_| true);
    let read = sent(&mut app).read(0);
    app.refresh(|_| true);
    app.refresh(|_| true);
    sent(&mut app).nothing();
    answer(&mut app, read, Ok(page(&FIVE, 0)));
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&FIVE[1..], 0)));
    assert_eq!(titles(&app)[1..5], FIVE[1..]);
    sent(&mut app).nothing();
}

#[test]
fn a_song_met_on_an_earlier_page_has_its_row_as_well() {
    let mut app = app();
    let mut songs = numbered(0..250);
    songs[130] = "song 20".into();
    songs[220] = "song 20".into();
    editing(&mut app, &songs);
    sent(&mut app);
    choose(&mut app, 200, "Remove Song");
    let change = sent(&mut app).change("remove-track 201");
    songs.remove(200);
    made(&mut app, change);
    for start in [0, 100, 200] {
        let read = sent(&mut app).read(start);
        answer(&mut app, read, Ok(page(&songs, start)));
    }
    assert_eq!(shown(&app), songs);
    choose(&mut app, 219, "Move Down");
    sent(&mut app).change("move-track 220 to 221");
}

#[test]
fn a_long_playlist_is_read_again_to_its_end_before_any_of_it_shows() {
    let mut app = app();
    let mut songs = numbered(0..250);
    editing(&mut app, &songs);
    sent(&mut app);
    choose(&mut app, 150, "Remove Song");
    let change = sent(&mut app).change("remove-track 151");
    songs.remove(150);
    assert_eq!((shown(&app), list(&app).count().as_str()), (songs.iter().map(String::as_str).collect(), "151 / 249"));
    made(&mut app, change);
    // Someone else has put two more at its top.
    songs.splice(0..0, ["pier".to_owned(), "quay".to_owned()]);
    for start in [0, 100, 200] {
        assert_eq!((shown(&app).len(), list(&app).focused().unwrap().title.as_str()), (249, "song 151"));
        let read = sent(&mut app).read(start);
        answer(&mut app, read, Ok(page(&songs, start)));
    }
    assert_eq!(shown(&app), songs);
    assert_eq!((list(&app).focused().unwrap().title.as_str(), list(&app).count().as_str()), ("song 151", "153 / 251"));
    sent(&mut app).nothing();
}

#[test]
fn what_was_read_before_a_change_does_not_undo_it() {
    let mut app = app();
    editing(&mut app, &FIVE);
    sent(&mut app);
    choose(&mut app, 0, "Move Down");
    let first = sent(&mut app).change("move-track 1 to 2");
    made(&mut app, first);
    let read = sent(&mut app).read(0);
    choose(&mut app, 4, "Remove Song");
    let second = sent(&mut app).change("remove-track 5");
    answer(&mut app, read, Ok(page(&["reef", "tide", "cove", "dune", "moss"], 0)));
    assert_eq!(shown(&app), ["reef", "tide", "cove", "dune"]);
    // Nor is it read for any other reason until the change is made.
    app.refresh(|_| true);
    sent(&mut app).nothing();
    made(&mut app, second);
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&["reef", "tide", "cove", "dune"], 0)));
    assert_eq!(shown(&app), ["reef", "tide", "cove", "dune"]);
}

#[test]
fn a_playlist_that_cant_be_read_to_its_end_is_read_as_any_list_is() {
    let mut app = app();
    let songs = numbered(0..250);
    editing(&mut app, &songs);
    sent(&mut app);
    choose(&mut app, 40, "Move Down");
    let change = sent(&mut app).change("move-track 41 to 42");
    made(&mut app, change);
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&songs, 0)));
    let read = sent(&mut app).read(100);
    answer(&mut app, read, Err("HTTP 504".into()));
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&songs, 0)));
    assert_eq!(shown(&app), songs);
    // A row not read again yet may be another's by now: OK waits for it.
    hand(&mut app).jump(180);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Edit Long Way Home");
    let read = sent(&mut app).read(100);
    answer(&mut app, read, Ok(page(&songs, 100)));
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "song 180");
}

#[test]
fn a_song_asked_about_is_changed_where_it_is_by_then() {
    let mut app = app();
    editing(&mut app, &FIVE);
    sent(&mut app);
    choose(&mut app, 4, "Remove Song");
    let change = sent(&mut app).change("remove-track 5");
    made(&mut app, change);
    let read = sent(&mut app).read(0);
    hand(&mut app).jump(0);
    keys(&mut app, &[Input::Select]);
    let up = |app: &App| list(app).entries.iter().find(|e| e.title == "Move Up").unwrap().dim;
    assert!(up(&app), "it is the first");
    // It has another before it once the playlist has been read.
    answer(&mut app, read, Ok(page(&["pier", "tide", "reef"], 0)));
    assert!(!up(&app));
    focus(&mut app, "Move Up");
    keys(&mut app, &[Input::Select]);
    assert_eq!((shown(&app), list(&app).focused().unwrap().title.as_str()), (vec!["tide", "pier", "reef"], "tide"));
    let change = sent(&mut app).change("move-track 2 to 1");
    made(&mut app, change);
    let read = sent(&mut app).read(0);
    // And one that is no longer there is not changed at all.
    keys(&mut app, &[Input::Select]);
    answer(&mut app, read, Ok(page(&["pier", "reef"], 0)));
    keys(&mut app, &[Input::Select]);
    assert_eq!((shown(&app), app.toast.as_str()), (vec!["pier", "reef"], app.t(Key::NoticeError)));
    sent(&mut app).nothing();
}

#[test]
fn a_song_a_playlist_has_twice_is_the_one_chosen() {
    let songs = ["tide", "reef", "tide", "cove"];
    let mut app = app();
    editing(&mut app, &songs);
    sent(&mut app);
    choose(&mut app, 2, "Remove Song");
    sent(&mut app).change("remove-track 3");
    assert_eq!(shown(&app), ["tide", "reef", "cove"]);

    let mut app = super::app();
    playlist(&mut app, page(&songs, 0));
    assert_eq!(titles(&app), ["All Songs", "tide", "reef", "tide", "cove", "", "Edit"]);
    choose(&mut app, 3, "Play from Here");
    let sent = posts(&mut app);
    assert!(sent.iter().any(|(path, body)| path.ends_with("/source") && body.ends_with(r#""start_track":3}"#)), "{sent:?}");
}

#[test]
fn the_last_song_taken_out_leaves_nothing_to_edit() {
    let mut app = app();
    editing(&mut app, &["tide"]);
    sent(&mut app);
    choose(&mut app, 0, "Remove Song");
    let empty = |app: &App| titles(app).is_empty() && list(app).message == app.t(Key::Empty) && list(app).count().is_empty();
    assert!(empty(&app));
    let change = sent(&mut app).change("remove-track 1");
    made(&mut app, change);
    let read = sent(&mut app).read(0);
    answer(&mut app, read, Ok(page(&[""; 0], 0)));
    assert!(empty(&app));
    keys(&mut app, &[Input::Back, Input::Back]);
    assert_eq!((list(&app).title.as_str(), empty(&app)), ("Long Way Home", true), "the message goes first, and then the editing");
    keys(&mut app, &[Input::Back]);
    assert_eq!(list(&app).kind, Kind::Music);
}

#[test]
fn edit_begins_at_the_first_row_and_is_what_the_wheel_goes_back_to() {
    let mut app = app();
    editing(&mut app, &FIVE);
    let on = |app: &App| (list(app).title.clone(), list(app).focused().unwrap().title.clone());
    let is = |title: &str, row: &str| (title.to_owned(), row.to_owned());
    for leave in ["Done", "Back"] {
        assert_eq!(on(&app), is("Edit Long Way Home", "tide"));
        keys(&mut app, &[Input::WheelClockwise, Input::WheelClockwise]);
        if leave == "Done" {
            focus(&mut app, "Done");
        }
        keys(&mut app, &[if leave == "Done" { Input::Select } else { Input::Back }]);
        assert_eq!(titles(&app), ["All Songs", "tide", "reef", "cove", "dune", "moss", "", "Edit"]);
        assert_eq!(on(&app), is("Long Way Home", "Edit"));
        keys(&mut app, &[Input::Select]);
    }

    let mut app = super::app();
    serve(&mut app);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    assert_eq!(on(&app), is("Edit Sonos Favorites", "Morning Coffee"));
    keys(&mut app, &[Input::Back]);
    assert_eq!(on(&app), is("Sonos Favorites", "Edit"));
}

#[test]
fn a_list_being_edited_opens_and_closes_as_a_page_does() {
    let mut app = app();
    playlist(&mut app, page(&FIVE, 0));
    focus(&mut app, "Edit");
    let mut fonts = Fonts::new();
    let mut fade = |app: &mut App, key: Input| {
        app.draw(&mut DrawList::default(), &mut fonts);
        *app.ghost.borrow_mut() = None;
        app.input(key);
        app.draw(&mut DrawList::default(), &mut fonts);
        let time = app.ghost.borrow().as_ref().map(|(_, _, time)| *time);
        time
    };
    let (opens, closes) = (Some(crate::app::PAGE_OPEN), Some(crate::app::PAGE_CLOSE));
    assert_eq!(fade(&mut app, Input::Select), opens, "Edit");
    assert_eq!(fade(&mut app, Input::Select), opens, "a song's menu");
    assert_eq!(fade(&mut app, Input::Back), closes, "out of the menu");
    assert_eq!(fade(&mut app, Input::Back), closes, "out of editing");
}

#[test]
fn a_list_opened_again_is_not_being_edited() {
    let mut app = app();
    for _ in 0..2 {
        playlist(&mut app, page(&["tide"], 0));
        assert_eq!((titles(&app).as_slice(), list(&app).title.as_str()), (["All Songs", "tide", "", "Edit"].as_slice(), "Long Way Home"));
        focus(&mut app, "Edit");
        keys(&mut app, &[Input::Select]);
        assert_eq!((titles(&app).as_slice(), list(&app).title.as_str()), (["tide", "", "Done"].as_slice(), "Edit Long Way Home"));
        keys(&mut app, &[Input::Home]);
    }
}

#[test]
fn a_favorite_that_cant_be_played_any_more_can_be_deleted() {
    let mut app = app();
    serve(&mut app);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    let favorites = |app: &mut App, rows: &str| {
        let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
        answer(app, token, Ok(format!(r#"{{"items": [{rows}]}}"#)));
    };
    let gone = |n: usize| format!(r#"{{"id": "FV:2/{n}", "title": "Old Pier {n}", "kind": "favorite", "uri": "x-sample:gone{n}", "available": false}}"#);
    favorites(&mut app, &[gone(1), gone(2)].join(","));
    keys(&mut app, &[Input::Select]);
    assert_eq!((list(&app).title.as_str(), list(&app).focused().unwrap().dim), ("Sonos Favorites", true), "it opens nothing");
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    // Both are taken out, the second before the first has been answered for,
    // and each is told of.
    let mut tokens = Vec::new();
    for n in [1, 2] {
        focus(&mut app, &format!("Old Pier {n}"));
        keys(&mut app, &[Input::Select]);
        focus(&mut app, "Delete Favorite");
        keys(&mut app, &[Input::Select, Input::Select]);
        let mut sent = post_for(&mut app);
        assert_eq!((sent.len(), sent[0].1.as_str(), &sent[0].2["id"]), (1, "/api/favorites/remove", &format!("FV:2/{n}").into()));
        tokens.push(sent.remove(0).0);
    }
    for (token, n) in tokens.into_iter().zip([1, 2]) {
        made(&mut app, token);
        assert_eq!(app.toast, format!("\u{201c}Old Pier {n}\u{201d} was removed from Sonos Favorites."));
    }
}

#[test]
fn nothing_is_edited_while_an_alarm_s_music_is_picked() {
    let mut app = app();
    serve(&mut app);
    app.act(Action::Open(Kind::AlarmMusic, "Select Music".into()), Kind::AlarmEdit);
    app.act(Action::Open(Kind::Browse("SQ:3".into()), "Long Way Home".into()), Kind::AlarmMusic);
    let (read, _) = asked(&mut app).unwrap();
    answer(&mut app, read, Ok(page(&FIVE, 0)));
    assert!(titles(&app).ends_with(&FIVE), "{:?}", titles(&app));
}
