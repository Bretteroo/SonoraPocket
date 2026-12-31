// SPDX-License-Identifier: AGPL-3.0-only

//! What CR300 does that the app does the same way.

use super::*;
use crate::stand_in::StandIn;

/// Open the controller's settings page from Home.
fn open_controller(app: &mut App) {
    focus(app, "Settings");
    keys(app, &[Input::Select]);
    focus(app, "Controller Settings");
    keys(app, &[Input::Select]);
}

#[test]
fn display_sleep_offers_cr300s_lengths_in_its_words() {
    let mut app = app();
    open_controller(&mut app);
    focus(&mut app, "Power Settings");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Turn Screen Off", "Keep Now Playing On", "Maximum Frame Rate", "Battery Percentage"]);
    app.set_can_sleep(true);
    keys(&mut app, &[Input::Back, Input::Select]);
    assert_eq!(titles(&app), ["Turn Screen Off", "Keep Now Playing On", "Player Sleep", "Maximum Frame Rate", "Battery Percentage"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Undocked", "Docked"]);
    assert_eq!(list(&app).focused().unwrap().value, "1 minute");
    keys(&mut app, &[Input::Select]);
    let rows = titles(&app);
    assert_eq!(rows.len(), 14);
    assert_eq!(rows[0], "10 seconds");
    assert_eq!(rows[2], "1 minute");
    assert_eq!(rows[3], "2 minutes");
    assert_eq!(rows[7], "1 hour");
    assert_eq!(rows[12], "12 hours");
    assert_eq!(rows[13], "Never");
    focus(&mut app, "Never");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.shade(1_000_000.0), Shade::Lit);
    assert_eq!(list(&app).focused().unwrap().value, "Never");
    // Plugged in, it goes by the other row.
    app.set_charging(true);
    assert_eq!(app.shade(301.0), Shade::Dark);
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(list(&app).focused().unwrap().value, "5 minutes");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!((app.settings.display_sleep, app.settings.display_sleep_docked), (0, 10));
    keys(&mut app, &[Input::Back, Input::WheelClockwise, Input::Select]);
    assert_eq!(list(&app).focused().unwrap().value, "Never");
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(list(&app).focused().unwrap().value, "Always");
    keys(&mut app, &[Input::Select]);
    let rows = titles(&app);
    assert_eq!((rows[0].as_ref(), rows[7].as_ref()), ("Never", "Always"));
    keys(&mut app, &[Input::Back, Input::Back, Input::WheelClockwise, Input::Select]);
    let rows = titles(&app);
    assert_eq!((rows[0].as_ref(), rows[7].as_ref()), ("5 minutes", "Never"));
}

#[test]
fn deleting_a_favorite_says_so_once_the_speakers_have_it() {
    let mut app = app();
    serve(&mut app);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let first = titles(&app)[0].to_owned();
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, &first);
    keys(&mut app, &[Input::Select, Input::WheelClockwise, Input::Select, Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { token, .. } => Some(token), _ => None }).unwrap();
    assert!(app.toast.is_empty() || app.toast_left <= 0.0, "nothing is said before the answer");
    app.event(Event::Reply { token, result: Ok("{}".into()) });
    assert_eq!(app.toast, format!("\u{201c}{first}\u{201d} was removed from Sonos Favorites."));
}

/// The app with the Study's transport changed, and Info & Options opened
/// on what it plays, every read answered from the sample but those `keep`
/// names, which are returned unanswered.
fn info_on_study(change: impl Fn(&mut crate::model::Transport), keep: &[&str]) -> (App, Vec<(u64, String)>) {
    let mut app = app();
    let mut state = sample::state();
    change(&mut state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap().transport);
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Info & Options");
    keys(&mut app, &[Input::Select]);
    let mut kept = Vec::new();
    for _ in 0..3 {
        for request in app.take_requests() {
            if let Request::Get { token, path } = request {
                if keep.iter().any(|k| path.contains(k)) {
                    kept.push((token, path));
                } else {
                    app.event(Event::Reply { token, result: sample::reply(&path) });
                }
            }
        }
    }
    (app, kept)
}

pub(super) fn post_for(app: &mut App) -> Vec<(u64, String, serde_json::Value)> {
    app.take_requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::PostFor { token, path, body } => Some((token, path, serde_json::from_str(&body).unwrap_or_default())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_favorite_already_kept_is_said_to_be_so_from_the_answer() {
    let (mut app, _) = info_on_study(|_| {}, &[]);
    focus(&mut app, "Add Song to Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/zones/RINCON_SAMPLE05/favorite");
    assert!(app.toast_left <= 0.0, "nothing is said before the answer");
    app.event(Event::Reply { token: sent[0].0, result: Ok(r#"{"id": "", "title": "Window Seat", "exists": true}"#.into()) });
    assert_eq!(app.toast, "\u{201c}Window Seat\u{201d} is already in Sonos Favorites.");
    // Read again, so that the row follows.
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/favorites?"))));
}

#[test]
fn the_show_on_air_on_tunein_is_added_to_my_radio_shows() {
    let station = |t: &mut crate::model::Transport| {
        t.source = "radio".into();
        t.media_uri = "x-sonosapi-stream:s1?sid=254&flags=8224&sn=0".into();
        t.title = "Harbor FM".into();
        t.container_title = "Harbor FM".into();
        t.artist.clear();
        t.album.clear();
        t.stream_show = "Night Desk".into();
        t.stream_show_id = "p77".into();
    };
    let (mut app, _) = info_on_study(station, &[]);
    assert_eq!(titles(&app), ["Add to My Radio Stations", "Add to My Radio Shows", "Add Station to Sonos Favorites"]);
    focus(&mut app, "Add to My Radio Shows");
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/radio");
    assert_eq!(sent[0].2["kind"], "shows");
    assert_eq!(sent[0].2["title"], "Night Desk");
    assert_eq!(sent[0].2["url"], "x-sonosapi-stream:p77?sid=254&flags=8224&sn=0");
    app.event(Event::Reply { token: sent[0].0, result: Ok(r#"{"id": "R:0/1/4", "title": "Night Desk", "exists": false}"#.into()) });
    assert_eq!(app.toast, "Added Night Desk to My Radio Shows");
    // Saved already.
    focus(&mut app, "Add to My Radio Stations");
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    app.event(Event::Reply { token: sent[0].0, result: Ok(r#"{"id": "", "title": "Harbor FM", "exists": true}"#.into()) });
    assert_eq!(app.toast, "Harbor FM is already in My Radio Stations");
}

fn service_song(t: &mut crate::model::Transport) {
    t.media_uri = "x-sonos-http:track%3a1001.flac?sid=9&flags=8232&sn=3".into();
    t.service_id = Some(9);
    t.service_name = "Tidewater Music".into();
}

/// How many letters are drawn between a page's title and what is below it,
/// at the left.
fn letters_under_the_title(app: &mut App) -> usize {
    let mut fonts = crate::text::Fonts::new();
    // The page before begins to fade as this one is first drawn.
    app.draw(&mut crate::draw::DrawList::default(), &mut fonts);
    for _ in 0..20 {
        app.tick(0.1);
    }
    let mut drawn = crate::draw::DrawList::default();
    app.draw(&mut drawn, &mut fonts);
    drawn.cmds.iter().filter(|c| matches!(c, crate::draw::Cmd::Glyph { x, y, .. } if *x < 180 && (57..70).contains(y))).count()
}

#[test]
fn a_line_under_the_title_names_the_service_or_the_song() {
    let song = |t: &mut crate::model::Transport| {
        service_song(t);
        t.track_uri = t.media_uri.clone();
    };
    let (mut app, kept) = info_on_study(song, &["user-playlists"]);
    assert_eq!(app.under_title(list(&app)), "Tidewater Music");
    assert_eq!(letters_under_the_title(&mut app), "TidewaterMusic".len());
    // Where there are two accounts, the row says whose playlist it is.
    let account = |id: &str, name: &str| serde_json::json!({ "id": 9, "name": "Tidewater Music", "account_id": id, "nickname": name });
    app.services = serde_json::json!([{ "household": "Sonos_SAMPLE", "in_use": [account("3", "Pat"), account("7", "Sam")] }]);
    app.event(Event::Reply { token: kept[0].0, result: Ok(r#"{"available": true, "items": []}"#.into()) });
    focus(&mut app, "Add Song to Tidewater Music (Pat) Playlist");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.under_title(list(&app)), "Window Seat");
    assert_eq!(letters_under_the_title(&mut app), "WindowSeat".len());
    keys(&mut app, &[Input::Back]);
    focus(&mut app, "Add Song to Sonos Playlist");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.under_title(list(&app)), "Window Seat");
}

#[test]
fn a_song_goes_into_one_of_the_services_own_playlists_or_a_new_one() {
    let (mut app, kept) = info_on_study(service_song, &["user-playlists"]);
    assert!(!titles(&app).iter().any(|t| t.contains("Tidewater Music Playlist")), "no row before the service says it keeps playlists");
    let (token, path) = &kept[0];
    assert_eq!(path, "/api/services/9/user-playlists?zone=RINCON_SAMPLE05&probe=true");
    app.event(Event::Reply { token: *token, result: Ok(r#"{"available": true, "items": []}"#.into()) });
    focus(&mut app, "Add Song to Tidewater Music Playlist");
    keys(&mut app, &[Input::Select]);
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } => Some((token, path)), _ => None }).unwrap();
    assert_eq!(read.1, "/api/services/9/user-playlists?zone=RINCON_SAMPLE05");
    app.event(Event::Reply { token: read.0, result: Ok(r#"{"available": true, "items": [
        {"id": "pl1", "title": "Road Mix", "owner": "Pat", "art": "", "editable": true},
        {"id": "pl2", "title": "Their Hits", "owner": "Sam", "art": "", "editable": false}]}"#.into()) });
    assert_eq!(titles(&app), ["New Playlist", "Road Mix"]);
    focus(&mut app, "Road Mix");
    app.settings.style = crate::style::BASIC_BLACK;
    app.tick(1.0);
    // It has no cover: its symbol is on the usual tile, and as large as a
    // cover at the left.
    let round = |side: std::ops::Range<f32>| super::pictures::tiles(&app, side);
    assert!(round(28.0..40.0).iter().all(|round| (round - 4.0 / 32.0).abs() < 0.001) && round(28.0..40.0).len() == 1, "{:?}", round(28.0..40.0));
    assert!(round(90.0..110.0).iter().all(|round| (round - 7.2 / 99.0).abs() < 0.001) && round(90.0..110.0).len() == 1, "{:?}", round(90.0..110.0));
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/services/9/user-playlists/add");
    assert_eq!(sent[0].2["item"], "track:1001");
    assert_eq!(sent[0].2["playlist"], "pl1");
    assert_eq!(list(&app).kind, Kind::Info, "back on Info & Options");
    app.event(Event::Reply { token: sent[0].0, result: Ok(r#"{"ok": true, "playlist": "pl1"}"#.into()) });
    assert_eq!(app.toast, "Added Window Seat to Road Mix.");

    // A new one, named first.
    focus(&mut app, "Add Song to Tidewater Music Playlist");
    keys(&mut app, &[Input::Select]);
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, .. } => Some(token), _ => None }).unwrap();
    app.event(Event::Reply { token: read, result: Ok(r#"{"available": true, "items": []}"#.into()) });
    focus(&mut app, "New Playlist");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Entry(e) if e.title == "Name this Playlist"));
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].2["title"], "q");
    assert!(sent[0].2.get("playlist").is_none());
}

#[test]
fn a_new_sonos_playlist_is_made_then_the_song_added_and_said_once_in() {
    let (mut app, _) = info_on_study(|_| {}, &[]);
    focus(&mut app, "Add Song to Sonos Playlist");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["New Playlist", "Dinner Party", "Road Trip"]);
    keys(&mut app, &[Input::Select]);
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    let made = post_for(&mut app);
    assert_eq!(made[0].1, "/api/playlists");
    assert_eq!(made[0].2["title"], "q");
    app.event(Event::Reply { token: made[0].0, result: Ok(r#"{"id": "SQ:9", "title": "q"}"#.into()) });
    let added = post_for(&mut app);
    assert_eq!(added[0].1, "/api/playlists/add");
    assert_eq!(added[0].2["id"], "SQ:9");
    app.event(Event::Reply { token: added[0].0, result: Ok(r#"{"ok": true, "added": 1}"#.into()) });
    assert_eq!(app.toast, "Added Window Seat to q.");
}

#[test]
fn a_line_in_is_titled_by_its_own_name_with_the_room_under_it() {
    let mut app = app();
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE06").unwrap().line_in_name = "Turntable".into();
    app.event(Event::Snapshot(Box::new(state)));
    open_music(&mut app);
    focus(&mut app, "Line-In");
    keys(&mut app, &[Input::Select]);
    let row = list(&app).entries.iter().find(|e| e.title == "Turntable").expect("the input's own name");
    assert_eq!(row.detail, "Studio");
}

/// The sample with the Porch and the Garage on an S1 system of their own.
fn both_systems() -> crate::model::State {
    let mut state = sample::state();
    let s1 = ["RINCON_SAMPLE04", "RINCON_SAMPLE07"];
    state.households[0].zone_uuids.retain(|u| !s1.contains(&u.as_str()));
    state.households.insert(0, crate::model::Household { id: "Sonos_OLDER".into(), generation: "S1".into(), zone_uuids: s1.iter().map(|s| s.to_string()).collect(), players: Vec::new() });
    state
}

#[test]
fn a_house_with_both_systems_names_the_system_in_its_source_pages_titles() {
    let mut app = app();
    app.event(Event::Snapshot(Box::new(both_systems())));
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Sources");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "S2");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Manage S2 Music Sources");
    focus(&mut app, "Manage Music Services");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Manage S2 Music Services");
    focus(&mut app, "My Services");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "My S2 Services");
    keys(&mut app, &[Input::Back]);
    focus(&mut app, "Available Services");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Available S2 Services");
    keys(&mut app, &[Input::Back, Input::Back]);
    focus(&mut app, "Manage Music Library");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Manage S2 Music Library");
}

#[test]
fn a_house_of_one_system_keeps_the_plain_titles() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Sources");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Manage Music Sources");
    focus(&mut app, "Manage Music Library");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Manage Music Library");
}

#[test]
fn now_playings_menu_gives_way_to_the_cover_after_eight_seconds_untouched() {
    let mut app = app();
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu));
    assert!(app.wake_in().is_some_and(|w| w <= 8.0));
    for _ in 0..14 {
        app.tick(0.5);
    }
    keys(&mut app, &[Input::WheelClockwise]);
    for _ in 0..14 {
        app.tick(0.5);
    }
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu), "a turn of the wheel starts the wait again");
    app.tick(0.6);
    app.tick(0.6);
    assert!(matches!(app.top(), Screen::Now));
}

#[test]
fn now_playings_menu_stays_where_there_is_nothing_to_show() {
    let mut app = app();
    focus(&mut app, "Garage");
    keys(&mut app, &[Input::Select]);
    if matches!(app.top(), Screen::Now) {
        keys(&mut app, &[Input::Select]);
    }
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu));
    for _ in 0..40 {
        app.tick(0.5);
    }
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu));
}

#[test]
fn a_room_opens_on_its_cover_only_while_it_plays_and_otherwise_on_its_menu() {
    let mut app = app();
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now), "a playing room opens on its cover");
    keys(&mut app, &[Input::Back]);
    // Paused, with a song to show: the menu, on Now Playing.
    focus(&mut app, "Hall");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu));
    assert_eq!(list(&app).focused().unwrap().title, "Now Playing");
    keys(&mut app, &[Input::Back]);
    assert_eq!(list(&app).kind, Kind::Rooms, "Back from the menu is Home");
    // Nothing to show: the menu, on Music.
    focus(&mut app, "Garage");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu));
    assert_eq!(list(&app).focused().unwrap().title, "Music");
}

#[test]
fn a_song_chosen_in_the_queue_shows_at_once_until_the_room_is_on_it_or_four_seconds_pass() {
    let mut app = app();
    app.services = serde_json::json!([{ "in_use": [{ "id": 9, "name": "Tidewater Music" }] }]);
    let t = &app.controlled().unwrap().transport;
    assert!(t.service_name == "Harbor Music" && crate::audio_format::of(t).is_some());
    let asked = open_queue(&mut app);
    let rows = sample::reply("/api/queue/").unwrap().replace("x-sample:4", "x-sonos-http:track%3a4.mp4?sid=9&sn=2");
    app.event(Event::Reply { token: asked_token(&asked), result: Ok(rows) });
    focus(&mut app, "Salt and Static");
    app.input(Input::Select);
    assert!(matches!(app.top(), Screen::Now));
    let t = &app.controlled().unwrap().transport;
    assert_eq!((t.title.as_str(), t.track_number, t.rel_time.as_str()), ("Salt and Static", 4, "0:00:00"));
    assert_eq!((t.service_name.as_str(), crate::audio_format::of(t)), ("Tidewater Music", None), "nothing is left of the last song's");
    // The room still says the old song: the chosen one stays.
    let mut zone = sample::state().zones.into_iter().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap();
    app.event(Event::Zone(Box::new(zone.clone())));
    assert_eq!(app.controlled().unwrap().transport.title, "Salt and Static");
    // News of another room in between makes no difference.
    let other = sample::state().zones.into_iter().find(|z| z.name == "Gym").unwrap();
    app.event(Event::Zone(Box::new(other)));
    app.event(Event::Zone(Box::new(zone.clone())));
    assert_eq!(app.controlled().unwrap().transport.title, "Salt and Static");
    app.tick(2.0);
    app.tick(2.1);
    let t = &app.controlled().unwrap().transport;
    assert_eq!((t.title.as_str(), t.service_name.as_str()), ("Window Seat", "Harbor Music"), "the room's own word after four seconds");
    // Once the room is on it, the room's word is shown as it comes.
    zone.transport.track_number = 4;
    zone.transport.title = "Salt and Static".into();
    app.event(Event::Zone(Box::new(zone.clone())));
    zone.transport.title = "Salt and Static (Live)".into();
    app.event(Event::Zone(Box::new(zone)));
    assert_eq!(app.controlled().unwrap().transport.title, "Salt and Static (Live)");
}

#[test]
fn a_long_queue_opens_at_the_song_playing_with_those_about_it() {
    let songs = |start: usize, total: usize| {
        let rows: Vec<_> = (start..total.min(start + 100)).map(|n| serde_json::json!({ "id": format!("Q:0/{}", n + 1), "title": format!("Song {}", n + 1), "uri": format!("x-sample:t{n}") })).collect();
        serde_json::json!({ "start": start, "returned": rows.len(), "total": total, "items": rows }).to_string()
    };
    let read = |app: &mut App| -> (u64, String) {
        let asked = app.take_requests();
        let Some(Request::Get { token, path }) = asked.into_iter().find(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/queue/"))) else { panic!("a read of the queue") };
        (token, path)
    };
    let opened = |song: u32, length: u32| {
        let mut app = app();
        let mut zone = sample::state().zones.into_iter().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap();
        (zone.transport.track_number, zone.transport.queue_length) = (song, length);
        app.event(Event::Zone(Box::new(zone)));
        let asked = open_queue(&mut app);
        let Some(Request::Get { token, path }) = asked.into_iter().next_back() else { panic!("a read of the queue") };
        (app, token, path)
    };

    let (mut app, token, path) = opened(180, 250);
    assert_eq!(path, "/api/queue/RINCON_SAMPLE05?start=130&count=100");
    assert!(list(&app).loading && list(&app).entries.is_empty(), "it waits as any other page does");
    app.event(Event::Reply { token, result: Ok(songs(130, 250)) });
    let page = list(&app);
    assert_eq!((page.focused().unwrap().title.as_str(), page.focused().unwrap().mark), ("Song 180", Mark::Playing));
    assert_eq!(titles(&app)[250..], ["", "Edit Queue", "Save Queue", "Clear Queue"]);
    // The rows before those, and after them, are read as the wheel nears them.
    assert!(app.take_requests().is_empty());
    for _ in 0..21 {
        app.input(Input::WheelCounterclockwise);
    }
    let (token, path) = read(&mut app);
    assert_eq!(path, "/api/queue/RINCON_SAMPLE05?start=30&count=100");
    app.event(Event::Reply { token, result: Ok(songs(30, 250)) });
    assert_eq!((list(&app).focused().unwrap().title.as_str(), titles(&app)[30], titles(&app)[129]), ("Song 159", "Song 31", "Song 130"));
    assert_eq!(titles(&app)[250..], ["", "Edit Queue", "Save Queue", "Clear Queue"]);

    // As far down as the first page has it with some after it, it is read from its top.
    assert_eq!(opened(92, 250).2, "/api/queue/RINCON_SAMPLE05?start=0&count=100");
    assert_eq!(opened(93, 250).2, "/api/queue/RINCON_SAMPLE05?start=43&count=100");

    // Changed while it is looked at, it is read again from its top and then
    // about the wheel, which stays on its row.
    let (mut app, token, _) = opened(180, 250);
    app.event(Event::Reply { token, result: Ok(songs(130, 250)) });
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE05".into() });
    for start in [0, 100] {
        let (token, path) = read(&mut app);
        assert_eq!(path, format!("/api/queue/RINCON_SAMPLE05?start={start}&count=100"));
        app.event(Event::Reply { token, result: Ok(songs(start, 250)) });
        assert_eq!((list(&app).focused().unwrap().title.as_str(), list(&app).focused().unwrap().mark), ("Song 180", Mark::Playing));
        assert_eq!(titles(&app)[250..], ["", "Edit Queue", "Save Queue", "Clear Queue"]);
    }
    assert!(app.take_requests().is_empty());

    // Shorter by the time it is read, or empty.
    let (mut app, token, _) = opened(180, 250);
    app.event(Event::Reply { token, result: Ok(songs(130, 90)) });
    let (token, path) = read(&mut app);
    assert_eq!(path, "/api/queue/RINCON_SAMPLE05?start=0&count=100");
    app.event(Event::Reply { token, result: Ok(songs(0, 90)) });
    assert_eq!((list(&app).focused().unwrap().title.as_str(), titles(&app).len()), ("Song 90", 94));
    let (mut app, token, _) = opened(180, 250);
    app.event(Event::Reply { token, result: Ok(songs(130, 0)) });
    assert_eq!((list(&app).message.as_str(), titles(&app).len()), ("The Queue is empty.", 0));
    let (mut app, token, _) = opened(180, 250);
    app.event(Event::Reply { token, result: Err("No answer".into()) });
    assert_eq!((list(&app).message.as_str(), titles(&app).len()), ("No answer", 0));
}

#[test]
fn play_pause_held_mutes_every_room_or_unmutes_them_all_once_all_are_muted() {
    let mut app = app();
    keys(&mut app, &[Input::PlayPauseHeld]);
    let sent = posts(&mut app);
    assert_eq!(sent.len(), sample::state().groups.len(), "one for each group");
    for (path, body) in &sent {
        assert!(path.starts_with("/api/zones/") && path.ends_with("/mute"));
        assert_eq!(body, "{\"muted\":true,\"group\":true}");
    }
    assert!(app.state.zones.iter().all(|z| z.muted), "shown muted at once");
    // All muted: held again, all are unmuted.
    keys(&mut app, &[Input::PlayPauseHeld]);
    assert!(posts(&mut app).iter().all(|(_, body)| body == "{\"muted\":false,\"group\":true}"));
}

#[test]
fn save_queue_offers_the_queues_source_or_the_weekdays_mix() {
    let mut app = app();
    // Saturday 2026-12-19, 18:30 in the time zone chosen (UTC).
    app.settings.time_zone = Some((0..crate::zones::ZONES.len()).find(|&i| crate::zones::offset_at(i, 1_797_705_000) == 0).unwrap());
    app.set_clock(1_797_705_000);
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    focus(&mut app, "Save Queue");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Enter a new name");
    keys(&mut app, &[Input::Select]);
    let Screen::Entry(entry) = app.top() else { panic!("no keyboard") };
    assert_eq!(entry.text, "Saturday Night Mix");
    let mut app = super::app();
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap().transport.queue_source = "Glass Harbor".into();
    app.event(Event::Snapshot(Box::new(state)));
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    focus(&mut app, "Save Queue");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Enter a new name");
    keys(&mut app, &[Input::Select]);
    let Screen::Entry(entry) = app.top() else { panic!("no keyboard") };
    assert_eq!(entry.text, "Glass Harbor");
}

#[test]
fn a_service_sonora_has_no_login_for_says_so_and_offers_to_set_it_up() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/9/browse") => Some(token), _ => None }).unwrap();
    app.event(Event::Reply { token: read, result: Ok(r#"{"items": [], "total": 0, "error": {"message": "Tidewater Music needs a login", "needs_auth": true}}"#.into()) });
    assert_eq!(titles(&app), ["Set up Tidewater Music"]);
    let words = app.prose(list(&app));
    assert!(words.starts_with("Tidewater Music is linked to your Sonos S2 system."), "{words}");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(&list(&app).kind, Kind::ServiceLink(h, 9, account, false) if h == "Sonos_SAMPLE" && account == "3"), "signs in to the account there, and adds none");
    // What the speakers will not take is said in the reader's words.
    keys(&mut app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { token, path, .. } if path == "/api/services/9/link" => Some(token), _ => None }).unwrap();
    let mut refused = crate::model::Failure::answer("/api/services/9/link", 502, r#"{"detail": {"error": "speakers_refused", "service": "Tidewater Music", "message": "raw"}}"#);
    refused.token = Some(token);
    app.event(Event::Failed(refused));
    app.event(Event::Reply { token, result: Err("raw".into()) });
    let words = app.prose(list(&app));
    assert!(words.contains("Your Sonos system didn't accept Tidewater Music, so it wasn't added."), "{words}");
}

/// Answer every read of TuneIn's tree of places from this table of what
/// each place holds.
fn serve_places(app: &mut App, places: &[(&str, &str)]) {
    for _ in 0..3 {
        for request in app.take_requests() {
            if let Request::Get { token, path } = request {
                let item = path.split("item=").nth(1).and_then(|r| r.split('&').next()).unwrap_or("");
                let body = places.iter().find(|(id, _)| *id == item).map(|(_, b)| *b).unwrap_or(r#"{"items": [], "total": 0}"#);
                app.event(Event::Reply { token, result: Ok(body.to_owned()) });
            }
        }
    }
}

#[test]
fn local_radio_moves_by_a_zip_code_or_a_city_picked_from_tunein_s_places() {
    let mut app = app();
    app.act(Action::Open(Kind::LocationHow, "Change Location".into()), Kind::Rooms);
    assert_eq!(titles(&app), ["Enter ZIP Code", "Pick a City"]);
    focus(&mut app, "Pick a City");
    keys(&mut app, &[Input::Select]);
    let places = [
        ("r0", r#"{"items": [{"id": "r1", "title": "Coastland", "is_container": true}, {"id": "r9", "title": "Nowhere", "is_container": true}], "total": 2}"#),
        ("r1", r#"{"items": [{"id": "c1", "title": "Harborton", "is_container": true}], "total": 1}"#),
        ("c1", r#"{"items": [{"id": "s1", "title": "Harbor FM", "uri": "x-sonosapi-stream:s1?sid=254", "item_type": "stream"}], "total": 1}"#),
    ];
    serve_places(&mut app, &places);
    assert_eq!(titles(&app), ["Coastland"], "a place with nothing in it is not shown");
    keys(&mut app, &[Input::Select]);
    serve_places(&mut app, &places);
    let row = list(&app).focused().unwrap();
    assert_eq!((row.title.as_str(), &row.action), ("Harborton", &Action::SetCity("c1".into(), "Harborton".into())));
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent[0].0, "/api/radio-location");
    let body: serde_json::Value = serde_json::from_str(&sent[0].1).unwrap();
    assert_eq!((body["node"].as_str(), body["city"].as_str()), (Some("c1"), Some("Harborton")));
    assert_eq!(app.toast, "Local radio is now Harborton.");
}

/// Open Tidewater Music's home and answer it with this body.
fn service_page(body: &str) -> App {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/9/browse") => Some(token), _ => None }).unwrap();
    app.event(Event::Reply { token: read, result: Ok(body.to_owned()) });
    app
}

fn detail_of<'a>(app: &'a App, title: &str) -> &'a str {
    list(app).entries.iter().find(|e| e.title == title).map(|e| e.detail.as_str()).unwrap_or_else(|| panic!("no row {title} in {:?}", titles(app)))
}

#[test]
fn browse_rows_say_under_their_titles_what_cr300s_do() {
    let app = service_page(r#"{"total": 6, "display_types": {"Mixes": {"mode": "", "lines": ["title", "summary"]}, "Shows": {"mode": "LIST", "lines": ["title", "artist", "summary"]}},
      "items": [
        {"id": "e1", "title": "Tide Tables", "item_type": "track", "semantic_type": "episode.podcast", "release_date": "2026-03-09", "uri": "x-sonos-http:e1?sid=9", "can_play": true},
        {"id": "c1", "title": "Deep Cuts", "item_type": "container", "is_container": true, "child_count": 12},
        {"id": "m1", "title": "Morning Mix", "display_type": "Mixes", "item_type": "container", "is_container": true, "summary": "Fresh each day"},
        {"id": "s1", "title": "Harbor Hour", "display_type": "Shows", "item_type": "program", "is_container": true, "artist": "Pat Reed", "summary": "Weekly", "uri": "x-sonosapi-radio:s1?sid=9", "can_play": true},
        {"id": "t1", "title": "Locked Song", "item_type": "track", "uri": "x-sonos-http:t1?sid=9", "can_play": false},
        {"id": "a1", "title": "Glass Harbor", "item_type": "album", "is_container": true, "artist": "The Low Tides", "uri": "x-rincon-cpcontainer:a1"}
      ]}"#);
    assert_eq!(detail_of(&app, "Tide Tables"), "3/9/2026");
    assert_eq!(detail_of(&app, "Deep Cuts"), "12 items");
    assert_eq!(detail_of(&app, "Morning Mix / Fresh each day"), "", "a container whose type has no mode reads its lines on one");
    assert_eq!(detail_of(&app, "Harbor Hour"), "Pat Reed \u{b7} Weekly");
    assert_eq!(detail_of(&app, "Glass Harbor"), "The Low Tides");
    let locked = list(&app).entries.iter().find(|e| e.title == "Locked Song").unwrap();
    assert!(locked.dim && matches!(locked.stand, Some(StandIn::Barred(_))) && locked.art.is_empty(), "restricted: dim, with the mark in place of a picture");
}

#[test]
fn a_favorite_says_what_it_is_and_one_whose_service_is_gone_is_marked() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    app.event(Event::Reply { token: read, result: Ok(r#"{"items": [
        {"id": "FV:2/1", "title": "Morning Coffee", "kind": "favorite", "description": "Tidewater Music Playlist", "uri": "x-sample:fav1", "is_container": true},
        {"id": "FV:2/2", "title": "Gone Station", "kind": "favorite", "description": "Old Radio Station", "uri": "x-sample:fav2", "available": false}]}"#.into()) });
    assert_eq!(detail_of(&app, "Morning Coffee"), "Tidewater Music Playlist");
    let gone = list(&app).entries.iter().find(|e| e.title == "Gone Station").unwrap();
    assert!(gone.dim && matches!(gone.stand, Some(StandIn::Barred(_))));
}

#[test]
fn this_players_music_menu_lists_every_systems_sources_each_under_its_heading() {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(both_systems())));
    app.take_requests();
    no_scenes(&mut app);
    let local = list(&app).entries.iter().find(|e| e.action == Action::Room(crate::app::LOCAL_UUID.into())).map(|e| e.title.clone()).unwrap();
    focus(&mut app, &local);
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let rows = list(&app);
    let heads: Vec<&str> = rows.entries.iter().filter(|e| e.head).map(|e| e.title.as_str()).collect();
    assert_eq!(heads, ["S1", "S2"], "{:?}", titles(&app));
    let at = |title: &str| rows.entries.iter().enumerate().filter(|(_, e)| e.title == title).map(|(i, _)| i).collect::<Vec<_>>();
    let s2 = at("S2")[0];
    assert_eq!(at("Queue").len(), 1);
    assert!(at("Queue")[0] < at("S1")[0], "the queue once, at the top");
    assert_eq!(at("Search All Services").len(), 1);
    assert!(at("Search All Services")[0] < s2, "Search All Services in the first system's rows");
    let adds = at("Add Music Services");
    assert_eq!(adds.len(), 2);
    assert!(adds[0] < s2 && adds[1] == rows.entries.len() - 1, "Add Music Services ends each system's rows");
    // A row of the second system reads through that system's speakers.
    let favorites = at("Sonos Favorites");
    assert_eq!(favorites.len(), 2);
    let second = favorites[1];
    for _ in 0..60 {
        if list(&app).drum.focus() == second {
            break;
        }
        keys(&mut app, &[Input::WheelClockwise]);
    }
    assert_eq!(list(&app).drum.focus(), second);
    keys(&mut app, &[Input::Select]);
    let s2_room = app.system_room(&both_systems().households[1].id).unwrap();
    let path = app.take_requests().into_iter().find_map(|r| match r { Request::Get { path, .. } if path.starts_with("/api/favorites") => Some(path), _ => None }).unwrap();
    assert!(path.contains(&s2_room), "{path}");
}

#[test]
fn a_speakers_music_menu_still_shows_only_its_own_system() {
    let mut app = app();
    app.event(Event::Snapshot(Box::new(both_systems())));
    open_music(&mut app);
    assert!(list(&app).entries.iter().all(|e| !e.head), "{:?}", titles(&app));
    assert_eq!(list(&app).entries.iter().filter(|e| e.title == "Add Music Services").count(), 1);
}

#[test]
fn play_pause_held_mutes_this_device_itself_and_asks_the_backend_only_for_the_speakers() {
    let mut app = app();
    app.set_local_player();
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.take_local_out();
    posts(&mut app);
    keys(&mut app, &[Input::PlayPauseHeld]);
    let sent = posts(&mut app);
    assert_eq!(sent.len(), sample::state().groups.len());
    assert!(sent.iter().all(|(path, _)| !path.contains(super::super::app::LOCAL_UUID)), "the backend knows no such room");
    assert!(app.settings.local_muted);
    assert!(app.take_local_out().contains(&crate::app::LocalOut::Gain(0.0)), "the player falls silent");
    keys(&mut app, &[Input::PlayPauseHeld]);
    assert!(!app.settings.local_muted);
}

#[test]
fn a_page_whose_rows_give_their_length_in_seconds_is_read_and_a_bad_row_loses_only_itself() {
    let page: crate::model::Page = serde_json::from_str(r#"{"index":0,"total":4,"items":[{"title":"Live Radio","duration":0,"is_container":true},{"title":"A song","duration":245},{"title":"Kept","duration":"0:03:01"},{"title":7}]}"#).unwrap();
    let read: Vec<(&str, &str)> = page.items.iter().map(|i| (i.title.as_str(), i.duration.as_str())).collect();
    assert_eq!(read, [("Live Radio", ""), ("A song", "0:04:05"), ("Kept", "0:03:01")]);
}

#[test]
fn the_seek_bar_reads_as_time_and_goes_on_with_the_song() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Seek");
    keys(&mut app, &[Input::Select]);
    let read = |app: &App| match app.top() {
        Screen::Slider(s) => (s.text(), s.ends.clone()),
        _ => panic!("the seek bar is up"),
    };
    let (was, ends) = read(&app);
    assert_eq!(ends, ("0:00".to_owned(), "3:58".to_owned()));
    for _ in 0..12 {
        app.tick(0.25);
    }
    let (now, _) = read(&app);
    assert_ne!(now, was, "it goes on");
    // Turned, it is the wheel's until it is let go.
    keys(&mut app, &[Input::WheelClockwise]);
    let (turned, _) = read(&app);
    app.tick(0.1);
    assert_eq!(read(&app).0, turned);
}

#[test]
fn the_rings_and_power_rows_fit_in_every_language() {
    let mut fonts = Fonts::new();
    let mut width = |text: &str, size: f32, weight: u16| fonts.width(text, crate::text::TextStyle { size, weight, color: crate::color::Color::rgb(0xffffff) });
    for locale in 0..crate::strings::LOCALES.len() {
        let t = |key| crate::strings::text(locale, key);
        let minutes = t(Key::LengthMinutes).replace("{count}", "10");
        for (title, value) in [(Key::SplitRings, t(Key::On)), (Key::SplitRings, t(Key::Off)), (Key::DeviceSleepWords, minutes.as_str()), (Key::ScreenOffWords, minutes.as_str()), (Key::KeepNowWords, minutes.as_str())] {
            // The drum's own measures at 480 across: its width, less the
            // pads, the value, and the gap before it.
            let room = 290.0 - 17.6 - 24.0 - width(value, 12.0, 400) - 6.4;
            let wide = width(t(title), 18.4, 540);
            assert!(wide <= room, "{}: {wide} of {room}", t(title));
        }
    }
}

#[test]
fn a_service_is_asked_about_a_song_just_chosen_once_the_room_is_on_it() {
    let mut app = app();
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap().transport.service_id = Some(9);
    app.event(Event::Snapshot(Box::new(state.clone())));
    let asked = open_queue(&mut app);
    let Some(Request::Get { token, .. }) = asked.into_iter().next_back() else { panic!("a read of the queue") };
    app.event(Event::Reply { token, result: sample::reply("/api/queue/") });
    app.take_requests();
    keys(&mut app, &[Input::WheelCounterclockwise, Input::Select]);
    let asks = |app: &mut App| {
        app.tick(0.1);
        app.take_requests().iter().filter(|r| matches!(r, Request::Get { path, .. } if path.ends_with("/item-metadata"))).count()
    };
    assert!(matches!(app.top(), Screen::Now));
    // The speaker is still on the song before, and so is the backend.
    assert_eq!(asks(&mut app), 0);
    let study = state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap();
    (study.transport.track_number, study.transport.title, study.transport.track_uri) = (2, "Paper Boats".into(), "x-sample:t2".into());
    app.event(Event::Zone(Box::new(study.clone())));
    assert_eq!(asks(&mut app), 1);
}

#[test]
fn what_a_service_says_of_a_song_is_read_again_only_for_its_rating_buttons() {
    let mut app = app();
    let mut state = sample::state();
    let study = state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap();
    study.transport.service_id = Some(9);
    let mut study = study.clone();
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    keys(&mut app, &[Input::Select]);
    // The reads asked for in so many seconds.
    let asks = |app: &mut App, seconds: usize| -> Vec<u64> {
        let mut asked = Vec::new();
        for _ in 0..seconds {
            app.tick(1.0);
            asked.extend(app.take_requests().into_iter().filter_map(|r| match r { Request::Get { token, path } if path.ends_with("/item-metadata") => Some(token), _ => None }));
        }
        asked
    };
    let mut on = |app: &mut App, song: &str| {
        study.transport.track_uri = song.into();
        app.event(Event::Zone(Box::new(study.clone())));
    };
    let answer = |app: &mut App, token: u64, body: &str| app.event(Event::Reply { token, result: Ok(body.into()) });

    // One without them is read once.
    let asked = asks(&mut app, 1);
    assert_eq!(asked.len(), 1);
    answer(&mut app, asked[0], r#"{"item_id":"track:1","ratings":[]}"#);
    assert_eq!(asks(&mut app, 40).len(), 0);

    // One with them every ten seconds, but not on a screen no one looks at.
    let buttons = r#"{"item_id":"track:2","ratings":[{"id":"1","icon":"https://example.com/love.png","label":"Love track"}]}"#;
    on(&mut app, "x-sample:rated");
    let asked = asks(&mut app, 1);
    answer(&mut app, asked[0], buttons);
    assert_eq!(asks(&mut app, 9).len(), 0);
    let asked = asks(&mut app, 2);
    assert_eq!(asked.len(), 1);
    answer(&mut app, asked[0], buttons);
    app.set_dimmed(true);
    assert_eq!(asks(&mut app, 40).len(), 0);
    app.set_dimmed(false);
    let asked = asks(&mut app, 1);
    assert_eq!(asked.len(), 1);
    answer(&mut app, asked[0], buttons);

    // One that could not be read is asked for again shortly.
    on(&mut app, "x-sample:refused");
    let asked = asks(&mut app, 1);
    app.event(Event::Reply { token: asked[0], result: Err("no answer".into()) });
    assert_eq!((asks(&mut app, 2).len(), asks(&mut app, 2).len()), (0, 1));
}
