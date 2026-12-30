// SPDX-License-Identifier: AGPL-3.0-only

//! Searching the music services: where it is offered and by what. And as whose
//! account, and through which system, a service is asked for anything.

use super::*;
use serde_json::{json, Value};

/// A service in use, as the backend lists one, that can be searched or can't.
/// Its nickname is its account's number.
fn service(id: i64, name: &str, account: &str, searched: bool) -> Value {
    json!({ "id": id, "name": name, "auth": "AppLink", "account_id": account, "nickname": account, "capabilities": if searched { 513 } else { 512 }, "on_system": true })
}

fn system(id: &str, generation: &str, in_use: &[Value]) -> Value {
    // TuneIn is there on every system, to be used or not.
    let radio = json!({ "id": 254, "name": "Harbor Radio", "auth": "Anonymous", "capabilities": 513 });
    json!({ "household": id, "generation": generation, "in_use": in_use, "available": [radio] })
}

/// The made-up household's system, with these in use.
fn only(in_use: &[Value]) -> Value {
    json!([system("Sonos_SAMPLE", "S2", in_use)])
}

/// Two accounts with one service, and no login of Sonora's own for either:
/// asked as neither, the backend says that it isn't linked.
pub(super) fn two_accounts() -> Value {
    only(&[service(9, "Tidewater Music", "3", true), service(9, "Tidewater Music", "7", true)])
}

/// Answer what is asked for, the lists of services with `services`, until
/// nothing more is, and give back what is asked of one service.
pub(super) fn reads(app: &mut App, services: &Value) -> Vec<(u64, String)> {
    let mut asked = Vec::new();
    loop {
        let requests = app.take_requests();
        if requests.is_empty() {
            return asked;
        }
        for request in requests {
            let Request::Get { token, path } = request else { continue };
            if path.starts_with("/api/services/") {
                asked.push((token, path));
            } else {
                let listed = path == "/api/services" || path.starts_with("/api/services?");
                let result = if listed { Ok(json!({ "households": services }).to_string()) } else { sample::reply(&path) };
                app.event(Event::Reply { token, result });
            }
        }
    }
}

pub(super) fn answer(app: &mut App, token: u64, body: &str) {
    app.event(Event::Reply { token, result: Ok(body.to_owned()) });
}

/// From Home on the room in hand to its Music, with these services.
pub(super) fn music(app: &mut App, services: &Value) {
    keys(app, &[Input::Select]);
    if !matches!(app.top(), Screen::List(l) if l.kind == Kind::NowMenu) {
        keys(app, &[Input::Select]);
    }
    focus(app, "Music");
    keys(app, &[Input::Select]);
    reads(app, services);
}

/// Turn to the row that says this under its title, or has it for a title,
/// and press it. What that asks of a service is given back.
pub(super) fn press(app: &mut App, row: &str, services: &Value) -> Vec<(u64, String)> {
    let at = list(app).entries.iter().position(|e| e.title == row || e.detail == row).unwrap_or_else(|| panic!("no row {row} in {:?}", titles(app)));
    while list(app).drum.focus() != at {
        let way = if list(app).drum.focus() < at { Input::WheelClockwise } else { Input::WheelCounterclockwise };
        keys(app, &[way]);
    }
    keys(app, &[Input::Select]);
    reads(app, services)
}

/// Type these words and search for them.
fn search_for(app: &mut App, words: &str, services: &Value) -> Vec<(u64, String)> {
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = words.into();
    keys(app, &[Input::PlayPause]);
    reads(app, services)
}

/// The words over the keyboard, and what it asks for.
fn keyboard(app: &App) -> (&str, &str) {
    let Screen::Entry(entry) = app.top() else { panic!("the keyboard") };
    (&entry.title, &entry.label)
}

/// This device in hand, in a house of two systems.
fn this_device_of_two() -> App {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(two_systems())));
    app.take_requests();
    no_scenes(&mut app);
    let local = list(&app).entries.iter().find(|e| e.action == Action::Room(crate::app::LOCAL_UUID.into())).map(|e| e.title.clone()).unwrap();
    focus(&mut app, &local);
    app
}

const ALBUMS: &str = r#"{"items": [{"id": "albums", "title": "Albums", "is_container": true}], "total": 1}"#;

#[test]
fn a_service_that_cant_be_searched_has_no_search_row() {
    let refused = |how: &str| format!(r#"{{"items": [], "error": {{"message": "No.", "{how}": true}}}}"#);
    // By what the list of services says, and by the service's own answer,
    // which can be ahead of that list.
    for (searched, page, offered) in [(true, ALBUMS.to_owned(), true), (false, ALBUMS.to_owned(), false), (true, refused("refuses_caller"), false), (true, refused("system_login_refused"), false)] {
        let services = only(&[service(9, "Tidewater Music", "3", searched)]);
        let mut app = app();
        music(&mut app, &services);
        let asked = press(&mut app, "Tidewater Music", &services);
        answer(&mut app, asked[0].0, &page);
        assert_eq!(titles(&app).contains(&"Search"), offered, "{page}");
    }
}

#[test]
fn search_all_services_is_there_where_one_of_them_can_be_searched() {
    for (in_use, offered) in [(vec![service(9, "Tidewater Music", "3", true)], true), (vec![service(9, "Tidewater Music", "3", false)], false), (vec![], false)] {
        let services = only(&in_use);
        let mut app = app();
        music(&mut app, &services);
        assert_eq!(titles(&app).contains(&"Search All Services"), offered, "{} in use", in_use.len());
        // An S1 system always has its radio to search.
        let services = json!([system("Sonos_SAMPLE", "S1", &in_use)]);
        app.services = services;
        app.refresh(|_| false);
        assert!(titles(&app).contains(&"Search All Services"));
    }
    // Until the services have been read, one of them may.
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Search All Services"));
}

#[test]
fn every_page_of_a_service_is_read_as_the_account_it_was_opened_as() {
    let services = two_accounts();
    let mut app = app();
    music(&mut app, &services);
    let asked = press(&mut app, "7", &services);
    assert!(asked[0].1.starts_with("/api/services/9/browse?") && asked[0].1.ends_with("&account=7"));
    answer(&mut app, asked[0].0, ALBUMS);
    let asked = press(&mut app, "Albums", &services);
    assert!(asked[0].1.contains("item=albums") && asked[0].1.ends_with("&account=7"), "a page further in");
    keys(&mut app, &[Input::Back]);

    // What it can be searched by, and what is found.
    let asked = press(&mut app, "Search", &services);
    assert!(asked[0].1.contains("/search?") && asked[0].1.ends_with("&term=&account=7"));
    answer(&mut app, asked[0].0, r#"{"available": [{"id": "albums"}, {"id": "artists"}]}"#);
    press(&mut app, "Albums", &services);
    assert_eq!(keyboard(&app), ("Tidewater Music", "Albums Search"));
    let asked = search_for(&mut app, "tide", &services);
    assert!(asked[0].1.contains("term=tide&category=albums") && asked[0].1.ends_with("&account=7"));
    assert_eq!(list(&app).title, "Search Tidewater Music");
    answer(&mut app, asked[0].0, r#"{"categories": [{"id": "albums", "items": [{"id": "a1", "title": "Low Tide", "is_container": true}]}]}"#);
    let asked = press(&mut app, "Low Tide", &services);
    assert!(asked[0].1.contains("item=a1") && asked[0].1.ends_with("&account=7"), "and what was found is opened so");
}

#[test]
fn info_and_options_asks_as_the_account_the_song_is_from() {
    let services = two_accounts();
    let mut app = app();
    music(&mut app, &services);
    let asked = press(&mut app, "7", &services);
    answer(&mut app, asked[0].0, r#"{"items": [{"id": "t1", "title": "High Tide", "item_type": "track", "can_play": true, "uri": "x-sonos-http:t1.mp3?sid=9&flags=8224&sn=7"}], "total": 1}"#);
    press(&mut app, "High Tide", &services);
    let asked = press(&mut app, "Info & Options", &services);
    assert!(asked.len() == 3 && asked.iter().all(|(_, path)| path.contains("&account=7")), "what it is, its rows, and the playlists");
    for (token, path) in asked {
        answer(&mut app, token, match path {
            path if path.contains("/extended?") => r#"{"related": [{"label": "More by Pale Harbor", "id": "artist1"}], "text": "t1", "text_label": "About the Song", "related_play": {"id": "radio1"}}"#,
            path if path.contains("/user-playlists?") => r#"{"available": false}"#,
            _ => r#"{"title": "High Tide"}"#,
        });
    }
    // What can be opened from there, the words about it, and its radio.
    for (row, path) in [("More by Pale Harbor", "/browse?"), ("About the Song", "/text?"), ("Start Radio", "/item?")] {
        let asked = press(&mut app, row, &services);
        assert!(asked[0].1.contains(path) && asked[0].1.contains("&account=7"), "{row}");
        if list(&app).kind != Kind::Info {
            keys(&mut app, &[Input::Back]);
        }
    }
}

#[test]
fn the_account_last_used_with_a_service_is_kept() {
    let services = two_accounts();
    let mut app = app();
    music(&mut app, &services);
    app.take_settings_changed();
    press(&mut app, "7", &services);
    assert!(app.take_settings_changed());
    // The next time the app starts, it is the one asked where nothing says
    // whose to ask.
    let kept: Settings = serde_json::from_str(&serde_json::to_string(app.settings()).unwrap()).unwrap();
    let mut app = App::new(kept, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.take_requests();
    no_scenes(&mut app);
    music(&mut app, &services);
    press(&mut app, "Search All Services", &services);
    let asked = search_for(&mut app, "tide", &services);
    assert!(asked.len() == 1 && asked[0].1.ends_with("&account=7"), "asked once, as that account");
    // An only account needs no keeping.
    let services = only(&[service(9, "Tidewater Music", "3", true)]);
    let mut app = super::app();
    music(&mut app, &services);
    app.take_settings_changed();
    press(&mut app, "Tidewater Music", &services);
    assert!(!app.take_settings_changed());
}

/// Sonos Favorites with one that opens a page of the service, saved from
/// this address.
fn favorite(app: &mut App, address: &str, services: &Value) {
    focus(app, "Sonos Favorites");
    keys(app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites") => Some(token), _ => None }).unwrap();
    let saved = json!({ "items": [{ "id": "FV:2/1", "title": "Morning Mix", "kind": "favorite", "uri": address, "browse_id": "mix1", "service_id": 9, "is_container": true }], "total": 1 });
    answer(app, token, &saved.to_string());
    reads(app, services);
}

#[test]
fn a_favorite_is_read_as_the_account_it_was_saved_from() {
    let mut with_a_login = two_accounts();
    with_a_login[0]["in_use"][1]["sonora_token"] = true.into();
    for (services, address, asked_as) in [
        (two_accounts(), "x-rincon-cpcontainer:mix1?sid=9&flags=8300&sn=7", "&account=7"),
        // It names one the system no longer has, or none: the first there is a
        // login for, or the first of all.
        (two_accounts(), "x-rincon-cpcontainer:mix1?sid=9&flags=8300&sn=4", "&account=3"),
        (two_accounts(), "x-rincon-cpcontainer:mix1?sid=9&flags=8300", "&account=3"),
        (with_a_login.clone(), "x-rincon-cpcontainer:mix1?sid=9&flags=8300&sn=4", "&account=7"),
        (with_a_login, "x-rincon-cpcontainer:mix1?sid=9&flags=8300", "&account=7"),
    ] {
        let mut app = app();
        music(&mut app, &services);
        favorite(&mut app, address, &services);
        let asked = press(&mut app, "Morning Mix", &services);
        assert!(asked[0].1.contains("item=mix1") && asked[0].1.ends_with(asked_as), "{address}");
    }
}

#[test]
fn a_page_opened_before_the_services_are_known_is_read_again_as_one_of_theirs() {
    let services = two_accounts();
    // Before its answer comes, or once that says that nobody is signed in.
    for answered in [false, true] {
        let mut app = app();
        keys(&mut app, &[Input::Select, Input::Select]);
        focus(&mut app, "Music");
        keys(&mut app, &[Input::Select]);
        let listing = app.take_requests().into_iter().filter_map(|r| match r { Request::Get { token, path } if path == "/api/services" => Some(token), _ => None }).last().unwrap();
        favorite(&mut app, "x-rincon-cpcontainer:mix1?sid=9&flags=8300", &services);
        let first = press(&mut app, "Morning Mix", &services);
        assert!(!first[0].1.contains("&account="), "nobody's yet");
        let unlinked = r#"{"items": [], "error": {"message": "It isn't linked.", "needs_auth": true}}"#;
        if answered {
            answer(&mut app, first[0].0, unlinked);
        }
        answer(&mut app, listing, &json!({ "households": services }).to_string());
        let again = reads(&mut app, &services);
        assert!(again.len() == 1 && again[0].1.ends_with("&account=3"));
        answer(&mut app, again[0].0, r#"{"items": [{"id": "t1", "title": "High Tide", "item_type": "track", "uri": "x-sample:t1"}], "total": 1}"#);
        // The first answer, late, changes nothing.
        answer(&mut app, first[0].0, unlinked);
        assert!(titles(&app).contains(&"High Tide"), "{:?}", titles(&app));
    }
}

#[test]
fn a_search_of_all_services_asks_each_once_through_its_own_system() {
    let services = json!([
        system("Sonos_SAMPLE", "S2", &[
            service(9, "Tidewater Music", "3", true), service(9, "Tidewater Music", "7", true), service(40, "Cove Podcasts", "2", false),
            service(303, "Sonos Radio", "1", true), service(12, "coral Songs", "5", true)]),
        system("Sonos_OLDER", "S1", &[service(9, "Tidewater Music", "8", true)]),
    ]);
    let mut app = this_device_of_two();
    music(&mut app, &services);
    press(&mut app, "Search All Services", &services);
    let asked = search_for(&mut app, "low tide", &services);
    let words = "term=low%20tide&count=6";
    let expected = [
        // The S1 system's first, the radio it comes with among them; then
        // the S2 system's, its own radio leading.
        format!("/api/services/254/search?zone=RINCON_OLDER01&{words}"),
        format!("/api/services/9/search?zone=RINCON_OLDER01&{words}&account=8"),
        format!("/api/services/303/search?zone=RINCON_SAMPLE01&{words}&account=1"),
        format!("/api/services/12/search?zone=RINCON_SAMPLE01&{words}&account=5"),
        format!("/api/services/9/search?zone=RINCON_SAMPLE01&{words}&account=3"),
    ];
    assert!(asked.iter().map(|(_, path)| path).eq(expected.iter()), "each service that can be searched, in this order");

    // The last to be asked answers first. Its rows are five of what it found,
    // a kind at a time, with their lines as the service lays them out.
    let found = |kind: &str, n: usize| -> Vec<Value> { (1..=n).map(|i| json!({ "id": format!("{kind}{i}"), "title": format!("{kind} {i}"), "is_container": true, "artist": "Pale Harbor", "summary": "Said of it", "display_type": "Shown" })).collect() };
    let tidewater = json!({ "display_types": { "Shown": { "mode": "LIST", "lines": ["title", "summary"] } }, "categories": [{ "id": "albums", "items": found("Album", 4) }, { "id": "artists", "items": found("Artist", 1) }] }).to_string();
    answer(&mut app, asked[4].0, &tidewater);
    assert_eq!(titles(&app), ["Tidewater Music", "Album 1", "Artist 1", "Album 2", "Album 3", "Album 4", "More from Tidewater Music", "Loading\u{2026}"]);
    assert_eq!(list(&app).entries[1].detail, "Said of it");
    // The wheel passes over the service's name, and stays on the row it is on
    // as others' finds come in above it.
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Album 1"));
    keys(&mut app, &[Input::WheelClockwise]);
    let radio = json!({ "categories": [{ "id": "stations", "items": found("Station", 1) }] }).to_string();
    answer(&mut app, asked[2].0, &radio);
    answer(&mut app, asked[1].0, &tidewater);
    answer(&mut app, asked[0].0, r#"{"categories": []}"#);
    answer(&mut app, asked[3].0, r#"{"error": {"message": "It failed."}}"#);
    let heads: Vec<&str> = list(&app).entries.iter().filter(|e| e.head).map(|e| e.title.as_str()).collect();
    assert_eq!(heads, ["Tidewater Music", "Sonos Radio", "Tidewater Music"], "in the order they were asked");
    let artists: Vec<usize> = list(&app).entries.iter().enumerate().filter(|(_, e)| e.title == "Artist 1").map(|(at, _)| at).collect();
    assert_eq!((artists.len(), list(&app).drum.focus()), (2, artists[1]));

    // Each opens through the system it was found on, as the account asked.
    let albums: Vec<usize> = list(&app).entries.iter().enumerate().filter(|(_, e)| e.title == "Album 1").map(|(at, _)| at).collect();
    for (at, zone, account) in [(albums[1], "RINCON_SAMPLE01", "&account=3"), (albums[0], "RINCON_OLDER01", "&account=8")] {
        while list(&app).drum.focus() != at {
            let way = if list(&app).drum.focus() < at { Input::WheelClockwise } else { Input::WheelCounterclockwise };
            keys(&mut app, &[way]);
        }
        keys(&mut app, &[Input::Select]);
        let opened = reads(&mut app, &services);
        assert!(opened[0].1.contains(&format!("zone={zone}")) && opened[0].1.contains("item=Album1") && opened[0].1.ends_with(account));
        keys(&mut app, &[Input::Back]);
    }
}

#[test]
fn a_service_is_searched_by_each_kind_of_thing_once_or_straight_away() {
    let services = only(&[service(9, "Tidewater Music", "3", true)]);
    // What the service offers, and what of that is shown to choose from.
    let kinds = |ids: &[&str]| json!({ "available": ids.iter().map(|id| json!({ "id": id, "title": id })).collect::<Vec<_>>() }).to_string();
    let open = |kinds: &str| {
        let mut app = app();
        music(&mut app, &services);
        let asked = press(&mut app, "Tidewater Music", &services);
        answer(&mut app, asked[0].0, ALBUMS);
        let asked = press(&mut app, "Search", &services);
        answer(&mut app, asked[0].0, kinds);
        app
    };
    let app = open(&kinds(&["all", "albums", "artists", "albums", "all"]));
    assert_eq!((list(&app).title.as_str(), titles(&app)), ("Search", vec!["Albums", "Artists"]));

    // With one kind, or none, there is nothing to choose: the keyboard comes,
    // and Back from it goes to the service's page.
    for (offered, prompt, category) in [(&["all", "stations"][..], "Stations Search", "category=stations&"), (&["all"][..], "Search Tidewater Music", "category=&"), (&[][..], "Search Tidewater Music", "category=&")] {
        let mut app = open(&kinds(offered));
        assert_eq!(keyboard(&app), ("Tidewater Music", prompt));
        let asked = search_for(&mut app, "tide", &services);
        assert!(asked[0].1.contains(category), "{offered:?}");
        keys(&mut app, &[Input::Back]);
        assert_eq!(keyboard(&app), ("Tidewater Music", prompt), "back to the words");
        keys(&mut app, &[Input::Back]);
        assert_eq!(titles(&app), ["Search", "Albums"]);
    }

    // What went wrong is said, rather than after a word has been typed.
    let app = open(r#"{"error": {"message": "The service did not answer."}}"#);
    assert_eq!((titles(&app).len(), list(&app).message.as_str()), (0, "The service did not answer."));
}

#[test]
fn the_heading_stays_in_its_place_as_the_keyboard_comes() {
    use crate::draw::Cmd;
    let services = only(&[service(9, "Tidewater Music", "3", true)]);
    let mut app = app();
    let mut fonts = Fonts::new();
    // Where its letters are, once the page before has faded out.
    let mut heading = |app: &mut App| {
        let mut frame = DrawList::default();
        for _ in 0..30 {
            app.tick(1.0 / 30.0);
            frame = DrawList::default();
            app.draw(&mut frame, &mut fonts);
        }
        let letters = frame.cmds.iter().filter_map(|cmd| match *cmd {
            Cmd::Glyph { x, y, key, .. } if (29..62).contains(&y) && x < 240 => Some((x, y, key)),
            _ => None,
        });
        letters.collect::<Vec<_>>()
    };
    music(&mut app, &services);
    let asked = press(&mut app, "Tidewater Music", &services);
    answer(&mut app, asked[0].0, ALBUMS);
    let before = heading(&mut app);
    assert!(before.len() >= "TidewaterMusic".len());
    let asked = press(&mut app, "Search", &services);
    answer(&mut app, asked[0].0, r#"{"available": []}"#);
    assert_eq!(keyboard(&app).0, "Tidewater Music");
    assert!(heading(&mut app) == before);
}

#[test]
fn a_search_of_the_library_is_headed_as_one() {
    let mut app = app();
    open_music(&mut app);
    for row in ["Music Library", "Search"] {
        focus(&mut app, row);
        keys(&mut app, &[Input::Select]);
    }
    assert_eq!(titles(&app), ["Artists", "Albums", "Genres", "Composers", "Songs", "Imported Playlists"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(keyboard(&app), ("Music Library", "Artists Search"));
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = "tide".into();
    app.take_requests();
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(list(&app).title, "Search Music Library");
    // Among the artists its own list of them has.
    assert!(matches!(&app.take_requests()[0], Request::Get { path, .. } if path.starts_with("/api/browse?object_id=A%3AALBUMARTIST%3Atide&")));
}

#[test]
fn news_of_the_services_leaves_an_s1_systems_radio_open() {
    // It comes with the system, and is not listed as in use before something
    // from it is saved.
    let services = json!([system("Sonos_OLDER", "S1", &[service(9, "Tidewater Music", "8", true)])]);
    let mut app = app();
    app.event(Event::Snapshot(Box::new(two_systems())));
    app.act(Action::Room("RINCON_OLDER01".into()), Kind::Rooms);
    app.act(Action::Open(Kind::Music, "Music".into()), Kind::NowMenu);
    reads(&mut app, &services);
    press(&mut app, "Radio by TuneIn", &services);
    app.event(Event::Notice { kind: "services".into(), zone: String::new() });
    reads(&mut app, &services);
    assert!(matches!(&list(&app).kind, Kind::Service { sid: 254, .. }));
    // One that has been taken off the system is closed.
    keys(&mut app, &[Input::Back]);
    press(&mut app, "Tidewater Music", &services);
    app.event(Event::Notice { kind: "services".into(), zone: String::new() });
    reads(&mut app, &json!([system("Sonos_OLDER", "S1", &[service(12, "Coral Songs", "5", true)])]));
    assert_eq!(list(&app).kind, Kind::Music);
}

#[test]
fn an_alarms_music_is_asked_of_the_system_its_room_is_on() {
    let services = json!([system("Sonos_SAMPLE", "S2", &[service(9, "Tidewater Music", "3", true)]), system("Sonos_OLDER", "S1", &[service(12, "Coral Songs", "5", true)])]);
    let mut app = app();
    app.event(Event::Snapshot(Box::new(two_systems())));
    app.take_requests();
    // The room in hand is on the one system, the alarm's on the other.
    assert_ne!(app.browse_room(), "RINCON_OLDER01");
    open_both_alarms(&mut app);
    let alarm = list(&app).entries.iter().find(|e| e.detail.starts_with("Attic")).unwrap().title.clone();
    focus(&mut app, &alarm);
    keys(&mut app, &[Input::Select]);
    let music = titles(&app).iter().find(|t| t.starts_with("Music (")).unwrap().to_string();
    focus(&mut app, &music);
    keys(&mut app, &[Input::Select]);
    // What there is to choose from is asked for as it opens, since Music may
    // not have been open yet.
    for request in app.take_requests() {
        let Request::Get { token, path } = request else { continue };
        let body = match path.as_str() {
            "/api/services" => json!({ "households": services }),
            "/api/library?zone=RINCON_OLDER01" => json!({ "shares": [] }),
            _ => continue,
        };
        answer(&mut app, token, &body.to_string());
    }
    let rows: Vec<(&str, &str)> = list(&app).entries.iter().map(|e| (e.title.as_str(), e.detail.as_str())).collect();
    assert_eq!(rows, [("Sonos Chime", ""), ("Radio by TuneIn", ""), ("Coral Songs", "5"), ("Sonos Playlists", "")], "no library, and whose the service is");
    let asked = press(&mut app, "Coral Songs", &services);
    assert!(asked[0].1.contains("zone=RINCON_OLDER01") && asked[0].1.ends_with("&account=5"));
    // Switched off, it can't be asked: the room in hand is.
    app.state.zones.retain(|z| z.uuid != "RINCON_OLDER01");
    assert_eq!(app.browse_room(), app.room);
}

#[test]
fn a_system_chosen_in_music_is_asked_only_while_its_pages_are_open() {
    let services = json!([system("Sonos_SAMPLE", "S2", &[service(9, "Tidewater Music", "3", true)]), system("Sonos_OLDER", "S1", &[service(12, "Coral Songs", "5", true)])]);
    let mut app = this_device_of_two();
    let before = app.browse_room();
    assert_ne!(before, "RINCON_OLDER01");
    music(&mut app, &services);
    press(&mut app, "Coral Songs", &services);
    assert_eq!(app.browse_room(), "RINCON_OLDER01", "through a speaker of the system the service is on");
    // Back in the menu, its Queue is of neither system.
    keys(&mut app, &[Input::Back]);
    focus(&mut app, "Queue");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.browse_room(), before);
    keys(&mut app, &[Input::Back]);
    // And away from the menu altogether.
    press(&mut app, "Coral Songs", &services);
    keys(&mut app, &[Input::Home, Input::WheelClockwise]);
    assert_eq!(app.browse_room(), before);
}
