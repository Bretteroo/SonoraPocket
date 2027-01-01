// SPDX-License-Identifier: AGPL-3.0-only

//! The app driven end to end: input and backend events in, requests out.

use crate::app::{App, Screen, Settings, Shade, Update};
use crate::draw::DrawList;
use crate::drum::Mark;
use crate::gpu::Tessellator;
use crate::input::Input;
use crate::letters::DETENTS;
use crate::list::{Action, HostAction, Kind};
use crate::entry::Purpose;
use crate::model::{Event, Request, Zone};
use crate::sample;
use crate::text::Fonts;
use crate::strings::Key;

mod battery_use;
mod info;
mod messages;
mod pages;
mod parity;
mod pictures;
mod places;
mod playlist_edit;
mod reach;
mod search;
mod sending;
mod side_words;
mod this_device;
mod turning;

fn app() -> App {
    // The motor's ticks are left out, so that a test sees only what the
    // keys themselves ask for.
    let mut app = App::new(Settings { room_name: "Study".into(), haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.take_requests();
    no_scenes(&mut app);
    app
}

/// Answer Home's first read of the scenes with none, so that the rooms
/// are the list's rows as they were before scenes.
fn no_scenes(app: &mut App) {
    app.tick(0.0);
    for request in app.take_requests() {
        if let Request::Get { token, path } = request {
            if path == "/api/scenes" {
                app.event(Event::Reply { token, result: Ok(r#"{"households": [], "active": {}, "scenes": []}"#.into()) });
            }
        }
    }
}

/// Answer every read the app has asked for from the sample household.
fn serve(app: &mut App) -> Vec<Request> {
    let requests = app.take_requests();
    for request in &requests {
        if let Request::Get { token, path } = request {
            app.event(Event::Reply { token: *token, result: sample::reply(path) });
        }
    }
    requests
}

fn posts(app: &mut App) -> Vec<(String, String)> {
    app.take_requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Post { path, body } => Some((path, body)),
            _ => None,
        })
        .collect()
}

fn keys(app: &mut App, inputs: &[Input]) {
    for input in inputs {
        app.input(*input);
        app.tick(0.5);
    }
}

fn list(app: &App) -> &crate::list::ListScreen {
    match app.top() {
        Screen::List(list) => list,
        _ => panic!("a list is not on top"),
    }
}

fn titles(app: &App) -> Vec<&str> {
    list(app).entries.iter().map(|e| e.title.as_str()).collect()
}

/// Turn the wheel until the focused row has this title, then return:
/// down the list first, then back up it.
fn focus(app: &mut App, title: &str) {
    for way in [Input::WheelClockwise, Input::WheelCounterclockwise] {
        for _ in 0..40 {
            if list(app).focused().is_some_and(|e| e.title == title) {
                return;
            }
            keys(app, &[way]);
        }
    }
    panic!("no row titled {title} in {:?}", titles(app));
}

/// From Home on the room in hand: Now Playing, its list, then Music.
fn open_music(app: &mut App) {
    keys(app, &[Input::Select, Input::Select]);
    focus(app, "Music");
    keys(app, &[Input::Select]);
    serve(app);
}

/// From Home on the room in hand: its queue, as Music's first row, with
/// the queue's own read left unanswered.
fn open_queue(app: &mut App) -> Vec<Request> {
    open_music(app);
    focus(app, "Queue");
    keys(app, &[Input::Select]);
    app.take_requests()
}

const STUDY: &str = "/api/zones/RINCON_SAMPLE05";

#[test]
fn rooms_list_groups_and_starts_on_the_remembered_room() {
    let app = app();
    assert_eq!(titles(&app), ["Gym + Loft", "Den", "Garage", "Hall", "Porch", "Studio", "Study", "", "Settings"]);
    assert!(list(&app).entries[7].head, "a hairline parts the rooms from the settings");
    assert_eq!(list(&app).entries[0].value, "2", "a group says how many rooms it holds");
    let focused = list(&app).focused().unwrap();
    assert_eq!(focused.title, "Study");
    assert_eq!(focused.detail, "Window Seat \u{b7} The Low Tides \u{b7} Glass Harbor", "the song, who by and what from, as CR300's rows say it");
    assert_eq!(focused.mark, Mark::Playing);
    assert_eq!(list(&app).entries[2].detail, "No Music Selected");
    assert_eq!(list(&app).entries[1].detail, "Line-in");
}

#[test]
fn before_any_state_it_says_connecting_and_draws() {
    let app = App::new(Settings::default(), crate::device::TEST);
    let mut fonts = Fonts::new();
    let mut draw = DrawList::default();
    app.draw(&mut draw, &mut fonts);
    assert!(draw.cmds.len() > 10);
}

#[test]
fn select_opens_now_playing_and_only_the_volume_keys_set_the_volume() {
    let mut app = app();
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    // The wheel does nothing to the volume.
    keys(&mut app, &[Input::WheelClockwise, Input::WheelClockwise, Input::WheelCounterclockwise]);
    assert_eq!(posts(&mut app), []);
    assert!(app.volume_shown <= 0.0, "no volume bar until the volume is changed");
    keys(&mut app, &[Input::VolumeUp, Input::VolumeUp, Input::VolumeDown]);
    let sent = posts(&mut app);
    assert_eq!(
        sent,
        [
            (format!("{STUDY}/volume"), "{\"level\":25}".to_owned()),
            (format!("{STUDY}/volume"), "{\"level\":27}".to_owned()),
            (format!("{STUDY}/volume"), "{\"level\":25}".to_owned()),
        ]
    );
    assert_eq!(app.volume(), Some((25, false)));
    assert!(app.volume_shown > 0.0, "the bar shows while the volume is being changed");
    // The backend's number takes over again once the speaker has answered
    // and the keys have rested, and the bar goes.
    for (path, body) in sent {
        app.event(Event::Answered { path, body, taken: true });
    }
    app.tick(2.0);
    app.tick(2.0);
    assert_eq!(app.volume(), Some((23, false)));
    assert!(app.volume_shown <= 0.0);
}

#[test]
fn volume_keys_move_a_group_as_one() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::VolumeUp]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE02/volume".to_owned(), "{\"level\":29,\"group\":true}".to_owned())]);
}

#[test]
fn volume_stops_at_its_ends_without_asking() {
    let mut app = app();
    let mut zone: Zone = app.zone("RINCON_SAMPLE05").unwrap().clone();
    zone.volume = 100;
    app.event(Event::Zone(Box::new(zone)));
    keys(&mut app, &[Input::VolumeUp]);
    assert!(posts(&mut app).is_empty());
}

#[test]
fn transport_keys_work_from_any_screen() {
    let mut app = app();
    keys(&mut app, &[Input::PlayPause, Input::Next, Input::Previous]);
    let sent: Vec<String> = posts(&mut app).into_iter().map(|p| p.0).collect();
    assert_eq!(sent, [format!("{STUDY}/transport/pause"), format!("{STUDY}/transport/next"), format!("{STUDY}/transport/previous")]);

    // Hall is paused, so the same key plays.
    focus(&mut app, "Hall");
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    assert_eq!(posts(&mut app)[0].0, "/api/zones/RINCON_SAMPLE01/transport/play");
}

#[test]
fn the_queue_loads_marks_the_playing_track_and_jumps() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::NowMenu);
    assert_eq!(list(&app).focused().unwrap().title, "Now Playing", "the list opens on Now Playing");
    let asked = open_queue(&mut app);
    assert_eq!(list(&app).kind, Kind::Queue);
    assert!(list(&app).loading);
    assert_eq!(asked, [Request::Get { token: asked_token(&asked), path: "/api/queue/RINCON_SAMPLE05?start=0&count=100".into() }]);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    assert_eq!(titles(&app), ["Harbor Lights", "Paper Boats", "Window Seat", "Salt and Static", "", "Edit Queue", "Save Queue", "Clear Queue"]);
    assert_eq!(list(&app).entries[2].mark, Mark::Playing);
    assert_eq!(list(&app).drum.focus(), 2);

    keys(&mut app, &[Input::WheelCounterclockwise, Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/seek"), "{\"track\":2}".to_owned())]);
    assert!(matches!(app.top(), Screen::Now), "the song chosen, on to Now Playing");

    // Back to the queue, where in edit mode a song's row offers removal.
    keys(&mut app, &[Input::Back]);
    focus(&mut app, "Edit Queue");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app)[5], "Done");
    focus(&mut app, "Paper Boats");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::QueueRow(2));
    assert_eq!(titles(&app), ["Remove Song", "Move Up", "Move Down", "Play", "Info & Options"]);
    focus(&mut app, "Remove Song");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_requests(), [Request::Delete { path: "/api/queue/RINCON_SAMPLE05/2".into() }]);
    assert_eq!(list(&app).kind, Kind::Queue);
}

fn asked_token(requests: &[Request]) -> u64 {
    match &requests[0] {
        Request::Get { token, .. } => *token,
        other => panic!("not a read: {other:?}"),
    }
}

#[test]
fn a_queue_notice_fetches_the_queue_again() {
    let mut app = app();
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE01".into() });
    assert!(app.take_requests().is_empty(), "another room's queue is not ours");
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE05".into() });
    assert_eq!(app.take_requests().len(), 1);
}

#[test]
fn an_s1_system_lists_tuneins_radio_with_nothing_saved_from_it() {
    let mut app = app();
    open_music(&mut app);
    // Nothing saved from TuneIn: it is not among the services in use.
    let hh = &mut app.services.as_array_mut().unwrap()[0];
    hh["in_use"].as_array_mut().unwrap().retain(|s| s["id"] != 254);
    app.refresh(|_| true);
    assert!(!titles(&app).contains(&"Harbor Radio"), "an S2 system lists it only when in use");
    app.state.households[0].generation = "S1".into();
    app.services[0]["generation"] = "S1".into();
    app.refresh(|_| true);
    assert_eq!(titles(&app), ["Queue", "Update Now", "Sonos Playlists", "Sonos Favorites", "Search All Services", "Music Library", "Radio by TuneIn", "Tidewater Music", "Line-In", "Add Music Services"]);
}

#[test]
fn a_favorite_offers_the_ways_to_play_and_a_whole_one_goes_on_to_now_playing() {
    let mut app = app();
    open_music(&mut app);
    assert_eq!(titles(&app), ["Queue", "Update Now", "Sonos Playlists", "Sonos Favorites", "Search All Services", "Music Library", "Harbor Radio", "Tidewater Music", "Line-In", "Add Music Services"]);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Favorites);
    serve(&mut app);
    assert_eq!(titles(&app), ["Morning Coffee", "Harbor FM", "Glass Harbor", "", "Edit"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Play Now", "Play Next", "Add to Queue", "Replace Queue", "Info & Options"]);
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent[0].0, format!("{STUDY}/source"));
    assert_eq!(sent[0].1, r#"{"uri":"x-sample:fav1","metadata":"<DIDL-Lite/>","title":"Morning Coffee","kind":"playlist"}"#);
    assert_eq!(app.toast, "Playing Morning Coffee");
    assert!(matches!(app.top(), Screen::Now), "a whole playlist is a queue already");

    // Back puts the message away first, then leaves.
    keys(&mut app, &[Input::Back]);
    assert!(matches!(app.top(), Screen::Now) && app.toast_left <= 0.0);
    keys(&mut app, &[Input::Back, Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
    focus(&mut app, "Play Next");
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app)[0].1.ends_with(r#""kind":"playlist","enqueue":true,"next":true}"#));
    assert_eq!(list(&app).kind, Kind::Favorites);
}

#[test]
fn a_favorite_album_of_a_service_opens_with_the_row_that_plays_the_whole_of_it() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let favorite: crate::model::Item = serde_json::from_value(serde_json::json!({
        "id": "FV:2/9", "title": "Glass Harbor", "kind": "favorite", "uri": "x-rincon-cpcontainer:a1?sid=77", "description": "Album by The Low Tides",
        "metadata": "<upnp:class>object.container.album.musicAlbum</upnp:class>", "service_id": 77, "browse_id": "a1", "available": true
    }))
    .unwrap();
    app.act(Action::Item(Box::new(favorite), None), Kind::Favorites);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.contains("/api/services/77/browse") => Some(token), _ => None }).expect("the album is read");
    app.event(Event::Reply { token, result: Ok(r#"{"items": [{"id": "t1", "title": "Undertow", "item_type": "track", "uri": "x-sample:t1"}, {"id": "t2", "title": "Pier", "item_type": "track", "uri": "x-sample:t2"}], "total": 2}"#.into()) });
    assert_eq!(titles(&app), ["Complete Album (2 songs)", "Undertow", "Pier"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app)[..4], ["Play Now", "Play Next", "Add to Queue", "Replace Queue"]);
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert!(sent[0].0.ends_with("/source") && sent[0].1.contains(r#""uri":"x-rincon-cpcontainer:a1?sid=77""#), "{sent:?}");
    assert!(matches!(app.top(), Screen::Now));
}

#[test]
fn library_albums_open_and_their_tracks_offer_the_ways_to_play() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Albums");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Field Notes", "Glass Harbor", "Neon Orchard"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Browse("A:ALBUM/Field%20Notes".into()));
    serve(&mut app);
    assert!(titles(&app)[0].starts_with("Complete Album ("), "the album's own row comes first: {:?}", titles(&app));
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
    assert_eq!(list(&app).subject.as_ref().unwrap().uri, "x-sample:album1");
    keys(&mut app, &[Input::Back, Input::WheelClockwise, Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
}

#[test]
fn a_song_plays_its_album_from_itself_and_asks_over_an_edited_queue() {
    let mut app = app();
    // Opens Field Notes, its songs read, and the menu of its second song.
    let to_song = |app: &mut App| {
        while !matches!(app.top(), Screen::List(l) if l.kind == Kind::Rooms) {
            keys(app, &[Input::Back]);
        }
        open_music(app);
        focus(app, "Music Library");
        keys(app, &[Input::Select]);
        focus(app, "Albums");
        keys(app, &[Input::Select]);
        serve(app);
        keys(app, &[Input::Select]);
        serve(app);
        focus(app, "Paper Boats");
        keys(app, &[Input::Select]);
        assert_eq!(list(app).kind, Kind::ItemMenu);
    };
    to_song(&mut app);
    assert_eq!(titles(&app), ["Play Now", "Play from Here", "Play Next", "Add to Queue", "Replace Queue", "Info & Options"]);
    focus(&mut app, "Play from Here");
    keys(&mut app, &[Input::Select]);
    assert_eq!(
        posts(&mut app),
        [(format!("{STUDY}/source"), r#"{"uri":"x-sample:album1","metadata":"","title":"Field Notes","kind":"album","replace":true,"start_track":2}"#.to_owned())]
    );
    assert!(matches!(app.top(), Screen::Now), "the album is the queue now");

    // A song taken out of the queue: the next Play from Here asks first,
    // and Cancel sends nothing.
    while !matches!(app.top(), Screen::List(l) if l.kind == Kind::Rooms) {
        keys(&mut app, &[Input::Back]);
    }
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    focus(&mut app, "Edit Queue");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Window Seat");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Remove Song");
    keys(&mut app, &[Input::Select]);
    app.take_requests();
    to_song(&mut app);
    focus(&mut app, "Play from Here");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::QueueEdited);
    assert_eq!(list(&app).title, "The Queue Has Been Edited");
    assert_eq!(app.prose(list(&app)), "Playing this will replace the queue.");
    assert_eq!(titles(&app), ["Play Anyway", "Cancel"]);
    assert!(posts(&mut app).is_empty());
    focus(&mut app, "Play Anyway");
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app)[0].1.ends_with(r#""replace":true,"start_track":2}"#));
    assert!(matches!(app.top(), Screen::Now));

    // Asked once: the queue replaced, the next one goes straight ahead.
    to_song(&mut app);
    focus(&mut app, "Play from Here");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
}

#[test]
fn play_from_here_turns_shuffle_off_and_keeps_repeat() {
    use crate::model::album_mode;
    assert_eq!(album_mode("NORMAL", false), None);
    assert_eq!(album_mode("REPEAT_ALL", false), None);
    assert_eq!(album_mode("SHUFFLE_NOREPEAT", false), Some("NORMAL"));
    assert_eq!(album_mode("SHUFFLE", false), Some("REPEAT_ALL"));
    assert_eq!(album_mode("NORMAL", true), Some("SHUFFLE_NOREPEAT"));
}

#[test]
fn a_station_or_a_whole_album_has_no_play_from_here() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    assert!(!titles(&app).contains(&"Play from Here"), "a favorite is no page's song");
}

#[test]
fn grouping_joins_leaves_and_hands_off_the_lead() {
    let mut app = app();
    // Gym leads a group with Loft.
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Group Rooms");
    assert_eq!(list(&app).focused().unwrap().value, "2");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Grouping);
    let ticked: Vec<&str> = list(&app).entries.iter().filter(|e| e.mark == Mark::Ticked).map(|e| e.title.as_str()).collect();
    assert_eq!(ticked, ["Gym", "Loft"]);
    let names: Vec<&str> = titles(&app);
    let mut sorted = names[..names.len() - 1].to_vec();
    sorted.sort_by_key(|n| n.to_lowercase());
    assert_eq!(names[..names.len() - 1], sorted[..], "the rooms in the order of their names");

    focus(&mut app, "Hall");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE01/group".to_owned(), "{\"coordinator\":\"RINCON_SAMPLE02\"}".to_owned())]);

    focus(&mut app, "Loft");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_requests(), [Request::Delete { path: "/api/zones/RINCON_SAMPLE03/group".into() }]);

    focus(&mut app, "Gym");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE02/delegate".to_owned(), "{\"heir\":\"RINCON_SAMPLE03\"}".to_owned())]);
    assert_eq!(app.settings().room, "RINCON_SAMPLE03");
}

#[test]
fn play_modes_toggle_from_the_menu() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Shuffle");
    assert_eq!(list(&app).focused().unwrap().value, "Off");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Repeat");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Crossfade");
    keys(&mut app, &[Input::Select]);
    assert_eq!(
        posts(&mut app),
        [
            (format!("{STUDY}/playmode"), "{\"mode\":\"SHUFFLE_NOREPEAT\",\"held\":false}".to_owned()),
            (format!("{STUDY}/playmode"), "{\"mode\":\"REPEAT_ALL\",\"held\":false}".to_owned()),
            (format!("{STUDY}/crossfade"), "{\"enabled\":true}".to_owned()),
        ]
    );
}

#[test]
fn a_zone_event_updates_the_rows_in_place() {
    let mut app = app();
    let mut zone: Zone = app.zone("RINCON_SAMPLE05").unwrap().clone();
    zone.transport.title = "Salt and Static".into();
    zone.transport.is_playing = false;
    zone.transport.state = "PAUSED_PLAYBACK".into();
    app.event(Event::Zone(Box::new(zone)));
    let row = list(&app).focused().unwrap();
    assert_eq!(row.detail, "Salt and Static \u{b7} The Low Tides \u{b7} Glass Harbor");
    assert_eq!(row.mark, Mark::Paused);
}

#[test]
fn settings_change_style_and_language_and_say_so_once() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).entries[0].title, "Style", "the style is the first row");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Styles);
    keys(&mut app, &[Input::Select]);
    assert!(matches!(list(&app).kind, Kind::StyleGroup(_)));
    let kept = app.settings().style;
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    assert_ne!(app.settings().style, kept);
    assert_eq!(list(&app).kind, Kind::Controller, "keeping a style closes both pages");
    assert!(app.take_settings_changed());
    assert!(!app.take_settings_changed());

    focus(&mut app, "Advanced Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Language (English (US))");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Deutsch");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ControllerAdvanced, "the language chosen, its page closes");
    keys(&mut app, &[Input::Back, Input::Back]);
    assert_eq!(list(&app).title, "Einstellungen");
    keys(&mut app, &[Input::Home]);
    assert_eq!(list(&app).kind, Kind::Rooms);
}

#[test]
fn alarms_open_to_be_changed_and_a_new_one_is_saved_whole() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Alarms");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let row = list(&app).focused().unwrap();
    assert_eq!((row.title.as_str(), row.detail.as_str()), ("7:00 AM (On)", "Study - Weekdays"));
    assert_eq!(titles(&app).last().copied(), Some("New Alarm"));

    // An alarm opens to be changed: turned off, then saved whole.
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::AlarmEdit);
    assert_eq!(list(&app).title, "Alarm: 7:00 AM");
    focus(&mut app, "Alarm");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Save Alarm");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests();
    let token = match &sent[0] {
        Request::PutFor { token, path, body } => {
            assert_eq!(path, "/api/alarms/3");
            assert!(body.contains("\"start_time\":\"07:00:00\"") && body.contains("\"recurrence\":\"WEEKDAYS\"") && body.contains("\"enabled\":false"), "{body}");
            *token
        }
        other => panic!("not a put: {other:?}"),
    };
    // The editor waits for the speakers' answer.
    assert_eq!(list(&app).kind, Kind::AlarmEdit);
    app.event(Event::Reply { token, result: Ok(sample::post_reply("/api/alarms/3").unwrap()) });
    assert_eq!(list(&app).kind, Kind::Alarms);
    serve(&mut app);

    // A new alarm: its time from the picker, its days from the frequency
    // page, then Back asks before anything is lost.
    focus(&mut app, "New Alarm");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Time (7:00 AM)");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Picker(picker)) = app.stack_top_mut() else { panic!("the picker") };
    assert_eq!(picker.value(), "07:00", "the picker opens at the alarm's time");
    // An hour back, on to the minutes, thirty on, on to the half of the
    // day, on to Done, and Done.
    keys(&mut app, &[Input::WheelCounterclockwise, Input::Select]);
    keys(&mut app, &[Input::WheelClockwise; 30]);
    keys(&mut app, &[Input::Select, Input::Select, Input::Select]);
    assert_eq!(list(&app).title, "Alarm: 6:30 AM");
    focus(&mut app, "Frequency (Daily)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Sunday");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Saturday");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Done");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Frequency (Mon, Tue, Wed, Thu, Fri)"), "{:?}", titles(&app));
    keys(&mut app, &[Input::Back]);
    assert_eq!(list(&app).kind, Kind::AlarmLeave);
    focus(&mut app, "Save Alarm");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests();
    let Some(Request::PostFor { path, body, .. }) = sent.first() else { panic!("not a post: {sent:?}") };
    assert_eq!(path, "/api/alarms");
    assert!(body.contains("\"start_time\":\"06:30:00\"") && body.contains("\"recurrence\":\"WEEKDAYS\"") && body.contains("\"room_uuid\":\"RINCON_SAMPLE05\""), "{body}");
}

/// The made-up household with a second system: an S1 system of one room,
/// the Attic.
fn two_systems() -> crate::model::State {
    let mut state: serde_json::Value = serde_json::from_str(sample::STATE).unwrap();
    state["households"].as_array_mut().unwrap().push(serde_json::json!({"id": "Sonos_OLDER", "generation": "S1", "zone_uuids": ["RINCON_OLDER01"], "players": []}));
    state["groups"].as_array_mut().unwrap().push(serde_json::json!({"id": "g9", "household": "Sonos_OLDER", "coordinator": "RINCON_OLDER01", "members": ["RINCON_OLDER01"], "name": "Attic"}));
    state["zones"].as_array_mut().unwrap().push(serde_json::json!({"uuid": "RINCON_OLDER01", "name": "Attic", "online": true, "volume": 10, "is_coordinator": true,
        "group_members": ["RINCON_OLDER01"], "group_volume": 10, "transport": {"state": "STOPPED", "source": "idle"}}));
    serde_json::from_value(state).unwrap()
}

const OLDER_ALARMS: &str = r#"{"alarms": [
  {"ID": "3", "StartTime": "06:15:00", "Recurrence": "DAILY", "Enabled": "1", "RoomUUID": "RINCON_OLDER01", "room": "Attic"},
  {"ID": "scene-1", "StartTime": "08:00:00", "Recurrence": "DAILY", "Enabled": "1", "RoomUUID": "", "scene": "sc1", "scene_name": "Morning"}
]}"#;

/// From Home to the alarms of a house of two systems, each system's read
/// answered.
fn open_both_alarms(app: &mut App) {
    focus(app, "Settings");
    keys(app, &[Input::Select]);
    focus(app, "Alarms & Timers");
    keys(app, &[Input::Select]);
    serve(app);
    focus(app, "Alarms");
    keys(app, &[Input::Select]);
    let requests = app.take_requests();
    answer_both_alarms(app, requests);
}

/// Answer the alarms' reads, each system's with its own.
fn answer_both_alarms(app: &mut App, requests: Vec<Request>) {
    let mut asked = Vec::new();
    for request in requests {
        if let Request::Get { token, path } = request {
            if path.starts_with("/api/alarms") {
                let body = if path.ends_with("RINCON_OLDER01") {
                    OLDER_ALARMS.to_owned()
                } else {
                    // The scene's alarm is listed by every system.
                    sample::reply(&path).unwrap().replace("\n]}", ",\n  {\"ID\": \"scene-1\", \"StartTime\": \"08:00:00\", \"Recurrence\": \"DAILY\", \"Enabled\": \"1\", \"RoomUUID\": \"\", \"scene\": \"sc1\", \"scene_name\": \"Morning\"}\n]}")
                };
                asked.push(path.clone());
                app.event(Event::Reply { token, result: Ok(body) });
            } else {
                app.event(Event::Reply { token, result: sample::reply(&path) });
            }
        }
    }
    asked.sort();
    assert_eq!(asked, ["/api/alarms?zone=RINCON_OLDER01", "/api/alarms?zone=RINCON_SAMPLE01"], "each system's, through one of its rooms");
}

#[test]
fn two_systems_alarms_are_listed_together_and_one_moves_between_them() {
    let mut app = app();
    app.event(Event::Snapshot(Box::new(two_systems())));
    app.take_requests();
    open_both_alarms(&mut app);
    let rows: Vec<(String, String)> = list(&app).entries.iter().map(|e| (e.title.clone(), e.detail.clone())).collect();
    assert_eq!(rows.len(), 5, "two systems' alarms, the scene's once, and New Alarm: {rows:?}");
    assert!(rows.iter().any(|(_, d)| d == "Attic - Daily") && rows.iter().any(|(_, d)| d == "Study - Weekdays"), "{rows:?}");
    assert_eq!(rows.iter().filter(|(_, d)| d.starts_with("Morning")).count(), 1, "{rows:?}");

    // The Study's alarm, given to the Attic: made anew on the S1 system,
    // then taken from the S2 system's list once that is done.
    focus(&mut app, "7:00 AM (On)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Room");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Attic") && titles(&app).contains(&"Study"), "either system's rooms: {:?}", titles(&app));
    focus(&mut app, "Attic");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Save Alarm");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests();
    let Some(Request::PostFor { token, path, body }) = sent.first() else { panic!("made anew: {sent:?}") };
    assert_eq!(path, "/api/alarms");
    assert!(body.contains("\"zone\":\"RINCON_OLDER01\"") && body.contains("\"room_uuid\":\"RINCON_OLDER01\""), "{body}");
    app.event(Event::Reply { token: *token, result: Ok(OLDER_ALARMS.into()) });
    let sent = app.take_requests();
    assert!(sent.iter().any(|r| matches!(r, Request::Delete { path } if path == "/api/alarms/3?zone=RINCON_SAMPLE05")), "{sent:?}");
    assert_eq!(list(&app).kind, Kind::Alarms);

    // A change to the S1 system's own alarm goes through its room, by the
    // speakers' own number.
    answer_both_alarms(&mut app, sent);
    focus(&mut app, "6:15 AM (On)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Delete Alarm");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Delete");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests();
    assert!(sent.iter().any(|r| matches!(r, Request::Delete { path } if path == "/api/alarms/3?zone=RINCON_OLDER01")), "{sent:?}");
}

#[test]
fn an_alarm_given_to_the_other_system_goes_back_to_the_chime() {
    let mut app = app();
    app.event(Event::Snapshot(Box::new(two_systems())));
    app.take_requests();
    open_both_alarms(&mut app);
    focus(&mut app, "7:00 AM (On)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music (Sonos Chime)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Albums");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Field Notes");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Yes");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Music (Field Notes)"));
    // Another room of the same system keeps the music.
    focus(&mut app, "Room");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Den");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Music (Field Notes)"), "{:?}", titles(&app));
    focus(&mut app, "Room");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Attic");
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Music (Sonos Chime)"), "{:?}", titles(&app));
}

#[test]
fn a_refused_alarm_keeps_the_editor_and_says_why() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Alarms");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Save Alarm");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests();
    let Some(Request::PutFor { token, path, .. }) = sent.first() else { panic!("{sent:?}") };
    let token = *token;
    // The backend's 409 for a room that already has an alarm at the time.
    let mut failure = crate::model::Failure::answer(path, 409, r#"{"detail": {"error": "alarm_taken", "room": "Study", "message": "That room already has an alarm at this time."}}"#);
    failure.token = Some(token);
    app.event(Event::Failed(failure));
    app.event(Event::Reply { token, result: Err("That room already has an alarm at this time.".into()) });
    assert!(matches!(&list(&app).kind, Kind::Said(words) if words.starts_with("Study already has an alarm")), "{:?}", list(&app).kind);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::AlarmEdit, "OK goes back to the alarm, unsaved");
    // Asked again, it is saved again.
    focus(&mut app, "Save Alarm");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::PutFor { .. })));
}

#[test]
fn refusals_are_said_in_plain_words() {
    let mut app = app();
    let fail = |app: &mut App, path: &str, status: u16, body: &str| {
        app.event(Event::Failed(crate::model::Failure::answer(path, status, body)));
        (app.toast_title.clone(), app.toast.clone())
    };
    let refused = r#"{"error": "conflict", "message": "UPnP 701 from Play", "code": "701", "service": "AVTransport", "action": "Play", "room": "Study"}"#;
    assert_eq!(fail(&mut app, "/api/zones/RINCON_SAMPLE05/transport/play", 409, refused), ("The speaker refused that".into(), "Study can't do that with what it has loaded right now. Choose something to play, then try again.".into()));
    // Grouped, the room is named by its group.
    let refused = r#"{"error": "speaker_refused", "message": "UPnP 999", "code": "999", "room": "Gym"}"#;
    assert_eq!(fail(&mut app, "/api/zones/RINCON_SAMPLE03/volume", 502, refused).1, "Gym + 1 could not finish that. Try again in a moment.");
    let silent = r#"{"error": "speaker_silent", "message": "timed out"}"#;
    assert_eq!(fail(&mut app, "/api/zones/RINCON_SAMPLE05/transport/play", 504, silent), ("The speaker did not answer".into(), "Study stopped answering for a moment. It usually comes back on its own; try again in a few seconds.".into()));
    assert_eq!(fail(&mut app, "/api/refresh", 504, silent), (String::new(), "The speaker did not answer".into()));
    // No answer from the backend itself: it is still waiting for the
    // speaker, or it is not there.
    app.event(Event::Failed(crate::model::Failure::unanswered("/api/zones/RINCON_SAMPLE05/volume", crate::model::NO_ANSWER)));
    assert_eq!(app.toast_title, "The speaker did not answer");
    assert!(app.toast.starts_with("Study stopped answering for a moment."), "{}", app.toast);
    app.event(Event::Failed(crate::model::Failure::unanswered("/api/zones/RINCON_SAMPLE05/volume", crate::model::NOT_REACHED)));
    assert_eq!((app.toast_title.as_str(), app.toast.as_str()), ("", "Network error"));
    let other = r#"{"detail": {"error": "other_account", "service": "Harbor Music", "account": "Sam", "message": "That sign-in is Sam's"}}"#;
    assert!(fail(&mut app, "/api/services/9/link", 409, other).1.starts_with("That sign-in is Sam's, which is already on this system. Sign out of Harbor Music"));
    // Anything else is the backend's own words, for the room it was for.
    assert_eq!(fail(&mut app, "/api/zones/RINCON_SAMPLE05/source", 500, r#"{"message": "Broken"}"#), ("The speaker refused that".into(), "Study: Broken".into()));
    assert_eq!(fail(&mut app, "/api/refresh", 500, r#"{"message": "Broken"}"#), ("Something went wrong".into(), "Broken".into()));

    // Next and Previous: a skip limit is said, any other refusal is not.
    let skip = r#"{"error": "speaker_refused", "message": "UPnP 800", "code": "800", "room": "Study"}"#;
    assert_eq!(fail(&mut app, "/api/zones/RINCON_SAMPLE05/transport/next", 502, skip), ("Skip limit reached".into(), "You've reached the skip limit for this station. Try again later.".into()));
    keys(&mut app, &[Input::Back]);
    assert!(app.toast_left <= 0.0);
    let other = r#"{"error": "conflict", "message": "UPnP 701", "code": "701", "room": "Study"}"#;
    fail(&mut app, "/api/zones/RINCON_SAMPLE05/transport/previous", 409, other);
    fail(&mut app, "/api/zones/RINCON_SAMPLE05/transport/next", 504, silent);
    assert!(app.toast_left <= 0.0, "nothing new is said");
}

#[test]
fn a_page_that_gets_no_answer_says_so_in_words() {
    for (why, words) in [(crate::model::NO_ANSWER, "The speaker did not answer"), (crate::model::NOT_REACHED, "Network error")] {
        let mut app = app();
        focus(&mut app, "Settings");
        keys(&mut app, &[Input::Select]);
        focus(&mut app, "Alarms & Timers");
        keys(&mut app, &[Input::Select]);
        serve(&mut app);
        focus(&mut app, "Alarms");
        keys(&mut app, &[Input::Select]);
        let asked: Vec<u64> = app.take_requests().iter().filter_map(|r| match r { Request::Get { token, .. } => Some(*token), _ => None }).collect();
        assert!(!asked.is_empty());
        for token in asked {
            app.event(Event::Reply { token, result: Err(why.into()) });
        }
        assert_eq!(list(&app).message, words);
    }
}

#[test]
fn a_case_key_clicks_only_where_it_does_something() {
    let mut app = app();
    let clicks = |app: &mut App| app.take_sounds().iter().filter(|s| matches!(s, crate::sound::Sound::Key)).count();
    app.take_sounds();
    // The Study plays with songs either side: Next, Previous, and the
    // volume keys each click once.
    keys(&mut app, &[Input::Next]);
    assert_eq!(clicks(&mut app), 1);
    keys(&mut app, &[Input::VolumeUp]);
    assert_eq!(clicks(&mut app), 1, "the volume keys click");
    // Held, a volume key repeats without clicking again.
    app.input_repeated(Input::VolumeUp);
    assert_eq!(clicks(&mut app), 0);
    // The Garage has nothing loaded: Play/Pause, Next, and Previous do nothing there, silently.
    let mut garage = App::new(Settings { room_name: "Garage".into(), haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    garage.skip_boot();
    garage.event(Event::Online(true));
    garage.event(Event::Snapshot(Box::new(sample::state())));
    no_scenes(&mut garage);
    garage.take_sounds();
    keys(&mut garage, &[Input::Next, Input::Previous, Input::PlayPause]);
    assert_eq!(clicks(&mut garage), 0, "nothing to do, nothing heard");
    assert!(posts(&mut garage).is_empty());
    keys(&mut garage, &[Input::Back]);
    assert_eq!(clicks(&mut garage), 1, "Back still clicks");
}

#[test]
fn the_wheel_ticks_only_where_it_turns_something() {
    let mut app = app();
    let ticks = |app: &mut App, input: Input, times: usize| {
        app.take_sounds();
        keys(app, &vec![input; times]);
        app.take_sounds().iter().filter(|s| matches!(s, crate::sound::Sound::Detent { .. })).count()
    };
    // Down the menu to its end, a tick a row, then no more; and back up.
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    let rows = list(&app).entries.len();
    assert_eq!(ticks(&mut app, Input::WheelCounterclockwise, 3), 0, "already at the top");
    assert_eq!(ticks(&mut app, Input::WheelClockwise, rows + 6), rows - 1);
    assert_eq!(ticks(&mut app, Input::WheelCounterclockwise, 2), 2);
    // A slider: to its end and no further.
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Brightness");
    keys(&mut app, &[Input::Select]);
    let Screen::Slider(slider) = app.top() else { panic!("a slider") };
    let left = (slider.max - slider.value) as usize;
    assert_eq!(ticks(&mut app, Input::WheelClockwise, left + 5), left);
    // A page of words, down to its last line.
    keys(&mut app, &[Input::Home]);
    let title = app.t(Key::ThirdPartyLicenses).to_owned();
    app.act(Action::Open(Kind::Licenses, title), Kind::Rooms);
    app.draw(&mut DrawList::default(), &mut Fonts::new());
    assert_eq!(ticks(&mut app, Input::WheelCounterclockwise, 2), 0);
    assert_eq!(ticks(&mut app, Input::WheelClockwise, 4), 4);
    // Now Playing has nothing for the wheel.
    keys(&mut app, &[Input::Home]);
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    assert_eq!(ticks(&mut app, Input::WheelClockwise, 3), 0);
}

#[test]
fn a_volume_in_hand_ticks_until_it_is_all_the_way_up() {
    let mut app = app();
    app.act(Action::Open(Kind::Mixer, "Volume".into()), Kind::NowMenu);
    keys(&mut app, &[Input::Select]);
    assert!(app.mixer_held.is_some(), "the bar is in hand");
    let (uuid, group) = app.mixer_held.clone().unwrap();
    let level = |app: &App| app.zone(&uuid).map(|z| if group { z.group_volume } else { z.volume }).unwrap();
    let steps = (100 - level(&app) + 1) / 2;
    app.take_sounds();
    keys(&mut app, &vec![Input::WheelClockwise; steps as usize]);
    let mut there = app.zone(&uuid).unwrap().clone();
    (there.volume, there.group_volume) = (100, 100);
    app.event(Event::Zone(Box::new(there)));
    keys(&mut app, &[Input::WheelClockwise; 5]);
    assert_eq!(level(&app), 100);
    assert_eq!(app.take_sounds().iter().filter(|s| matches!(s, crate::sound::Sound::Detent { .. })).count(), steps as usize);
}

/// What the speakers say of a room, as the backend passes it on.
fn report(app: &mut App, name: &str, change: impl Fn(&mut crate::model::Zone)) {
    let mut zone = sample::state().zones.into_iter().find(|z| z.name == name).unwrap();
    change(&mut zone);
    app.event(Event::Zone(Box::new(zone)));
    app.tick(0.02);
}

/// The level on a row of the volume page.
fn mixer_level(app: &App, title: &str) -> i32 {
    list(app).entries.iter().find(|e| e.title == title).unwrap().value.parse().unwrap()
}

/// The volume page of Gym (30) and Loft (24), a group at 27, with hold of
/// one of its rows.
fn hold_row(title: &str) -> App {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select]);
    app.act(Action::Open(Kind::Mixer, "Volume".into()), Kind::NowMenu);
    focus(&mut app, title);
    keys(&mut app, &[Input::Select]);
    assert!(app.mixer_held.is_some(), "the bar is in hand");
    posts(&mut app);
    app
}

fn turn(app: &mut App, input: Input) {
    app.input(input);
    app.tick(0.1);
}

/// The speakers answer every level asked for. Gives what was asked.
fn answer_levels(app: &mut App, taken: bool) -> Vec<String> {
    let sent = posts(app);
    for (path, body) in &sent {
        app.event(Event::Answered { path: path.clone(), body: body.clone(), taken });
    }
    app.tick(0.1);
    sent.into_iter().map(|(_, body)| body).collect()
}

#[test]
fn late_reports_do_not_pull_back_a_room_being_turned_up_in_a_group() {
    let mut app = hold_row("Loft");
    for (turned, late) in [(26, 24), (28, 24), (30, 26), (32, 28)] {
        turn(&mut app, Input::WheelClockwise);
        report(&mut app, "Loft", |z| z.volume = late);
        assert_eq!(mixer_level(&app, "Loft"), turned, "a report of {late} came late");
    }
    // Nor is the next step counted from an old level.
    assert_eq!(answer_levels(&mut app, true), ["{\"level\":26}", "{\"level\":28}", "{\"level\":30}", "{\"level\":32}"]);
    // Down again through a level already passed, whose report is still to come.
    turn(&mut app, Input::WheelCounterclockwise);
    answer_levels(&mut app, true);
    report(&mut app, "Loft", |z| z.volume = 30);
    report(&mut app, "Loft", |z| z.volume = 32);
    assert_eq!(mixer_level(&app, "Loft"), 30);
    // Another room's news, and a new picture of the household, leave it be.
    report(&mut app, "Gym", |z| z.volume = 30);
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.tick(0.1);
    assert_eq!(mixer_level(&app, "Loft"), 30);
    // Once the speaker is there, the level is the speakers' to say again.
    report(&mut app, "Loft", |z| z.volume = 30);
    for _ in 0..4 {
        app.tick(0.5);
    }
    assert_eq!(mixer_level(&app, "Loft"), 30);
    report(&mut app, "Loft", |z| z.volume = 12);
    assert_eq!(mixer_level(&app, "Loft"), 12, "turned down from elsewhere");
}

#[test]
fn a_level_a_speaker_does_not_take_gives_way_to_its_own() {
    // It stops short, as at its Max Volume.
    let mut app = hold_row("Loft");
    turn(&mut app, Input::WheelClockwise);
    answer_levels(&mut app, true);
    report(&mut app, "Loft", |z| z.volume = 25);
    app.tick(2.0);
    assert_eq!(mixer_level(&app, "Loft"), 26);
    app.tick(1.0);
    assert_eq!(mixer_level(&app, "Loft"), 25);
    // It says no more of it.
    let mut app = hold_row("Loft");
    turn(&mut app, Input::WheelClockwise);
    answer_levels(&mut app, true);
    app.tick(3.0);
    assert_eq!(mixer_level(&app, "Loft"), 24);
}

#[test]
fn a_mute_a_speaker_does_not_take_is_not_shown() {
    let muted = |app: &App| -> Vec<bool> { ["RINCON_SAMPLE02", "RINCON_SAMPLE03", "RINCON_SAMPLE05"].iter().flat_map(|u| app.zone(u).map(|z| [z.muted, z.group_muted])).flatten().collect() };
    let answer = |app: &mut App, (path, body): &(String, String), taken: bool| app.event(Event::Answered { path: path.clone(), body: body.clone(), taken });
    // OK, while the volume of a room alone shows.
    let press = |app: &mut App, times: usize| {
        keys(app, &[Input::VolumeUp]);
        posts(app);
        keys(app, &vec![Input::Select; times]);
        posts(app)
    };
    let mut app = app();
    let sent = press(&mut app, 1);
    assert_eq!(sent, [(format!("{STUDY}/mute"), "{\"muted\":true,\"group\":false}".to_owned())]);
    assert_eq!(muted(&app), [false, false, false, false, true, false]);
    answer(&mut app, &sent[0], false);
    assert_eq!(muted(&app), [false; 6]);
    // Muted, and heard again before the first is answered: that one's answer
    // changes nothing on the screen, whichever it is.
    for first in [false, true] {
        let sent = press(&mut app, 2);
        answer(&mut app, &sent[0], first);
        assert_eq!(muted(&app), [false; 6]);
        answer(&mut app, &sent[1], false);
        assert_eq!(muted(&app), [false, false, false, false, first, false], "as the speaker is");
    }
    // Every room, of which one group does not answer.
    let mut app = self::app();
    keys(&mut app, &[Input::PlayPauseHeld]);
    assert_eq!(muted(&app), [true; 6]);
    for asked in posts(&mut app) {
        answer(&mut app, &asked, !asked.0.contains("SAMPLE02"));
    }
    assert_eq!(muted(&app), [false, false, false, false, true, true]);
    // What a speaker has said since is not taken back.
    let mut app = hold_row("Loft");
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    let sent = posts(&mut app);
    assert_eq!(muted(&app), [false, false, true, false, false, false]);
    report(&mut app, "Loft", |z| z.muted = true);
    answer(&mut app, sent.last().unwrap(), false);
    assert_eq!(muted(&app), [false, false, true, false, false, false]);
}

#[test]
fn a_level_is_shown_for_as_long_as_a_speaker_takes_to_answer() {
    let mut app = hold_row("Loft");
    turn(&mut app, Input::WheelClockwise);
    let first = posts(&mut app).remove(0);
    for _ in 0..20 {
        app.tick(1.0);
        // Other news of the room, with the level it still has.
        report(&mut app, "Loft", |_| {});
    }
    assert_eq!(mixer_level(&app, "Loft"), 26);
    // The next step counts from it, and has an answer of its own to come.
    turn(&mut app, Input::WheelClockwise);
    app.event(Event::Answered { path: first.0, body: first.1, taken: true });
    report(&mut app, "Loft", |z| z.volume = 26);
    app.tick(10.0);
    assert_eq!(mixer_level(&app, "Loft"), 28);
    // It is not taken: the speaker's own is shown again at once.
    assert_eq!(answer_levels(&mut app, false), ["{\"level\":28}"]);
    assert_eq!(mixer_level(&app, "Loft"), 26);
    // So it is with a group and its rooms.
    let mut app = hold_row("Group");
    let levels = |app: &App| ["Group", "Gym", "Loft"].map(|t| mixer_level(app, t));
    turn(&mut app, Input::WheelClockwise);
    app.tick(20.0);
    assert_eq!(levels(&app), [29, 32, 26]);
    answer_levels(&mut app, false);
    assert_eq!(levels(&app), [27, 30, 24]);
    // An answer that never comes is not waited for without end.
    turn(&mut app, Input::WheelClockwise);
    app.tick(60.0);
    assert_eq!(levels(&app), [27, 30, 24]);
}

#[test]
fn a_groups_rooms_move_with_it_as_the_speakers_will_move_them() {
    let mut app = hold_row("Group");
    let levels = |app: &App| ["Group", "Gym", "Loft"].map(|t| mixer_level(app, t));
    assert_eq!(levels(&app), [27, 30, 24]);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!(levels(&app), [29, 32, 26]);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!(levels(&app), [31, 34, 28], "from where they were when it began");
    report(&mut app, "Gym", |z| (z.volume, z.group_volume) = (32, 29));
    report(&mut app, "Loft", |z| z.volume = 26);
    assert_eq!(levels(&app), [31, 34, 28], "reports of the step before");
    // Where the speakers settle a step off, theirs is shown in the end.
    report(&mut app, "Gym", |z| (z.volume, z.group_volume) = (34, 31));
    report(&mut app, "Loft", |z| z.volume = 29);
    answer_levels(&mut app, true);
    app.tick(3.0);
    assert_eq!(levels(&app), [31, 34, 29]);
    // Down, each keeps its share of the group's level.
    turn(&mut app, Input::WheelCounterclockwise);
    assert_eq!(levels(&app), [29, 32, 27]);
    // One room turned after the group is its own again.
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Loft");
    keys(&mut app, &[Input::Select]);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!(levels(&app), [29, 32, 29]);
    let sent = posts(&mut app);
    assert_eq!(sent.last().unwrap().1, "{\"level\":29}", "{sent:?}");
}

#[test]
fn the_volume_keys_level_holds_wherever_it_is_shown() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    turn(&mut app, Input::VolumeUp);
    turn(&mut app, Input::VolumeUp);
    let (level, _) = app.volume().unwrap();
    assert!(level > 27);
    report(&mut app, "Gym", |z| z.group_volume = 27);
    assert_eq!(app.volume().unwrap().0, level);
    assert_eq!(app.zone("RINCON_SAMPLE02").unwrap().group_volume, level, "the gauge in Home's ring reads this");
    report(&mut app, "Gym", |z| z.group_volume = level);
    answer_levels(&mut app, true);
    app.tick(2.0);
    report(&mut app, "Gym", |z| z.group_volume = 10);
    assert_eq!(app.volume().unwrap().0, 10);
}

#[test]
fn repeat_goes_from_all_to_off_on_a_speaker_that_will_not_take_repeat_one() {
    let mut app = app();
    let mut state = sample::state();
    let study = state.zones.iter_mut().find(|z| z.name == "Study").unwrap();
    study.transport.play_mode = "REPEAT_ALL".into();
    study.transport.can_repeat_one = Some(false);
    app.event(Event::Snapshot(Box::new(state)));
    keys(&mut app, &[Input::Select, Input::Select]);
    app.take_requests();
    focus(&mut app, "Repeat");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    let (_, body) = sent.iter().find(|(path, _)| path.ends_with("/playmode")).expect("a mode is asked for");
    assert!(body.contains("\"NORMAL\""), "off, not Repeat One: {body}");
    // Where it has not said, it is asked.
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.name == "Study").unwrap().transport.play_mode = "REPEAT_ALL".into();
    app.event(Event::Snapshot(Box::new(state)));
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app).iter().any(|(path, body)| path.ends_with("/playmode") && body.contains("REPEAT_ONE")));
}

#[test]
fn the_status_line_asks_for_a_room_when_none_is_in_hand() {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    assert_eq!(app.status_room(), "", "nothing is known yet");
    app.event(Event::Snapshot(Box::new(crate::model::State::default())));
    assert_eq!(app.status_room(), "Select a room to browse music for it.");
    app.event(Event::Snapshot(Box::new(sample::state())));
    assert_eq!(app.status_room(), "Gym + Loft", "the first room, once there are rooms");
}

#[test]
fn alarm_music_is_chosen_from_the_chime_or_the_music_and_asked_first() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Alarms");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music (Sonos Chime)");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Albums");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Field Notes");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::AlarmUseMusic, "the whole album, asked about");
    focus(&mut app, "Yes");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::AlarmEdit);
    assert!(titles(&app).contains(&"Music (Field Notes)"), "{:?}", titles(&app));
    assert!(app.take_requests().iter().all(|r| !matches!(r, Request::Post { .. } | Request::Put { .. })), "nothing is saved until Save");
}

#[test]
fn the_clock_follows_the_locale() {
    let mut app = app();
    app.set_time(21, 5);
    assert_eq!(app.clock, "9:05 PM");
    app.set_time(0, 30);
    assert_eq!(app.clock, "12:30 AM");
}

#[test]
fn power_settings_take_the_frame_rate_from_sixty_to_thirty_to_fifteen_and_back() {
    let mut app = app();
    // It says the same on a screen that refreshes a little oftener.
    app.set_refresh(1.0 / 64.9);
    for (row, sub) in [("Settings", "Controller Settings"), ("Controller Settings", "Power Settings"), ("Power Settings", "Maximum Frame Rate")] {
        focus(&mut app, row);
        keys(&mut app, &[Input::Select]);
        assert!(titles(&app).contains(&sub), "{sub}: {:?}", titles(&app));
    }
    focus(&mut app, "Maximum Frame Rate");
    for (rate, value) in [(60, "60 fps"), (30, "30 fps"), (15, "15 fps"), (60, "60 fps")] {
        assert_eq!((app.settings.frame_rate, list(&app).focused().unwrap().value.as_str()), (rate, value));
        keys(&mut app, &[Input::Select]);
    }
    focus(&mut app, "Battery Percentage");
    for (shown, value) in [(false, "Off"), (true, "On"), (false, "Off")] {
        assert_eq!((app.settings.battery_percent, list(&app).focused().unwrap().value.as_str()), (shown, value));
        assert_eq!(app.percent_open, if shown { 1.0 } else { 0.0 });
        app.input(Input::Select);
        // It comes and goes in steps, even after a long wait.
        app.tick(1.0);
        assert!(app.percent_open > 0.0 && app.percent_open < 1.0);
        for _ in 0..30 {
            app.tick(1.0 / 60.0);
        }
    }
}

#[test]
fn a_glint_crosses_the_battery_only_while_it_fills() {
    let mut app = app();
    app.set_battery(Some(0.5));
    app.tick(0.1);
    assert_eq!(app.glint_way(), None, "nothing on battery");
    app.set_charging(true);
    app.tick(0.1);
    assert_eq!(app.glint_way(), None, "nor with the cable in and the charger stopped");
    app.set_filling(true);
    app.tick(0.3);
    let way = app.glint_way().expect("it is on its way");
    app.tick(0.3);
    assert!(app.glint_way().unwrap() > way);
    app.tick(0.5);
    assert_eq!(app.glint_way(), None, "it rests between times");
    app.tick(1.7);
    assert!(app.glint_way().is_some(), "and comes again");
    app.set_battery(Some(1.0));
    assert_eq!(app.glint_way(), None, "full, there is nothing to fill");
}

#[test]
fn debug_says_what_the_battery_charges_with_only_on_the_cable() {
    let mut app = app();
    app.settings.debug = true;
    app.set_fps(60.0);
    app.set_power(Some(crate::app::Power { volts: 4.0, amps: 0.45 }));
    assert_eq!(app.debug_words(), "60 fps", "off the cable");
    app.set_charging(true);
    assert_eq!(app.debug_words(), "60 fps \u{b7} 1.8 W \u{b7} 4.00 V \u{b7} 450 mA");
}

#[test]
fn now_playing_wakes_once_a_second_and_lists_sleep() {
    let mut app = app();
    app.settings.style = crate::style::BASIC_BLACK;
    app.tick(0.1);
    keys(&mut app, &[Input::Select]);
    // Its lines come in first, a frame at a time.
    assert_eq!(app.wake_in(), Some(0.0));
    for _ in 0..40 {
        app.tick(1.0 / 60.0);
    }
    let wake = app.wake_in().expect("Now Playing counts seconds");
    // The menu shows the song beside it, which moves on too.
    keys(&mut app, &[Input::Select]);
    for _ in 0..60 {
        app.tick(1.0 / 60.0);
    }
    assert!(app.wake_in().is_some(), "the song beside the menu counts seconds");
    // The Music menu has no playing row in it.
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    for _ in 0..60 {
        app.tick(1.0 / 60.0);
    }
    assert_eq!(app.wake_in(), None, "a still list has nothing due");
    assert!(wake > 0.0 && wake <= 1.0);
}

#[test]
fn every_screen_draws_and_tessellates() {
    let mut app = app();
    let mut fonts = Fonts::new();
    let mut draw = DrawList::default();
    let mut quads = Tessellator::new();
    let steps: [&[Input]; 7] = [
        &[],
        &[Input::VolumeUp],
        &[Input::Select],
        &[Input::Select],
        &[Input::Select],
        &[Input::Back, Input::WheelClockwise, Input::Select],
        &[Input::Home, Input::Menu],
    ];
    for step in steps {
        keys(&mut app, step);
        serve(&mut app);
        app.draw(&mut draw, &mut fonts);
        quads.build(&draw, &fonts);
        quads.uploaded();
        assert!(quads.vertices.len() > 100);
    }
}

#[test]
fn a_fast_spin_through_a_long_list_goes_by_letters() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Artists");
    keys(&mut app, &[Input::Select]);
    // Three hundred artists, a hundred to a letter, the first hundred read.
    let page = |start: usize| {
        let rows: Vec<String> = (start..start + 100)
            .map(|n| format!(r#"{{"id":"A:ARTIST/{n}","title":"{} Artist {n}","kind":"artist","is_container":true}}"#, ["Able", "Brook", "Moss"][n / 100]))
            .collect();
        format!(r#"{{"start":{start},"returned":100,"total":300,"items":[{}]}}"#, rows.join(","))
    };
    let asked = take_gets(&mut app);
    let (token, _) = asked.iter().find(|(_, p)| p.starts_with("/api/browse?object_id=A%3AALBUMARTIST")).cloned().expect("the artists");
    app.event(Event::Reply { token, result: Ok(page(0)) });
    let asked = take_gets(&mut app);
    let (token, _) = asked.iter().find(|(_, p)| p.starts_with("/api/browse/letters?")).cloned().expect("where each letter starts");
    app.event(Event::Reply { token, result: Ok(r#"{"letters":[{"letter":"A","index":0},{"letter":"B","index":100},{"letter":"M","index":200}]}"#.to_owned()) });

    // One detent is one row, as CR300's wheel goes, while the list is
    // scrolled to be read.
    for _ in 0..40 {
        app.input(Input::WheelClockwise);
        app.tick(0.09);
    }
    app.tick(0.6);
    assert_eq!(list(&app).drum.focus(), 40);
    // Spun, the wheel goes to the letters: the list stops, and the letter is
    // the row's.
    for n in 0..DETENTS {
        assert!(app.spinning().is_none(), "letters after {n} detents");
        app.input(Input::WheelClockwise);
        app.tick(0.035);
    }
    let stopped = 40 + DETENTS - 1;
    assert_eq!(list(&app).drum.focus(), stopped);
    assert_eq!(app.spinning().map(|s| s.letter), Some('A'));
    for _ in 0..2 {
        app.input(Input::WheelClockwise);
        app.tick(0.035);
    }
    assert_eq!(app.spinning().map(|s| s.letter), Some('M'));
    assert_eq!(list(&app).drum.focus(), stopped);
    // Rested, it goes to M, past the rows read: they wait in place while
    // M's page is read.
    for _ in 0..40 {
        app.tick(1.0 / 60.0);
    }
    assert!(app.spinning().is_none());
    assert_eq!(list(&app).drum.focus(), 200);
    assert_eq!(list(&app).entries.len(), 300);
    // The letter stands there by itself until they are.
    app.settings.style = crate::style::index_of("basic-black").unwrap();
    app.refresh(|_| false);
    let mut fonts = Fonts::new();
    let mut letters = |app: &App| {
        let mut frame = DrawList::default();
        app.draw(&mut frame, &mut fonts);
        frame.cmds.iter().filter(|cmd| matches!(cmd, crate::draw::Cmd::Glyph { y, .. } if *y > 66)).count()
    };
    assert_eq!((list(&app).awaited(), letters(&app)), (Some('M'), 1));
    let asked = take_gets(&mut app);
    let (token, path) = asked.iter().find(|(_, p)| p.starts_with("/api/browse?object_id=A%3AALBUMARTIST")).cloned().expect("M's page");
    assert!(path.contains("start=200"), "{path}");
    // Until it has come none of these rows has a name, and still the wheel,
    // spun on, is at M among them, and spun back up at B.
    for (way, letter) in [(Input::WheelClockwise, 'M'), (Input::WheelCounterclockwise, 'B')] {
        for _ in 0..DETENTS {
            app.input(way);
            app.tick(0.035);
        }
        assert!(list(&app).focused().unwrap().hole);
        assert_eq!(app.spinning().map(|s| s.letter), Some(letter));
        app.input(Input::Select);
        app.tick(0.3);
        assert_eq!(list(&app).awaited(), Some(letter));
        // A turn from there is one row on, as ever.
        let row = list(&app).drum.focus();
        app.input(way);
        app.tick(0.3);
        assert!(list(&app).drum.focus().abs_diff(row) == 1 && app.spinning().is_none());
        assert_eq!(list(&app).awaited(), None);
    }
    app.go_to_letter('M');
    assert_eq!(list(&app).awaited(), Some('M'));
    app.event(Event::Reply { token, result: Ok(page(200)) });
    assert_eq!(list(&app).awaited(), None);
    assert!(letters(&app) > 30);
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Moss Artist 200"));
    assert!(list(&app).entries[150].hole);
    // Turned back up into the rows not read, they are read.
    for _ in 0..25 {
        app.input(Input::WheelCounterclockwise);
        app.tick(0.3);
    }
    let asked = take_gets(&mut app);
    assert!(asked.iter().any(|(_, p)| p.contains("start=100")), "{asked:?}");
}

#[test]
fn the_time_zone_comes_from_the_speakers_unless_one_is_chosen() {
    let mut app = app();
    app.set_clock(1_782_923_400); // 2026-07-01 16:30 UTC
    app.tick(31.0);
    let asked = take_gets(&mut app);
    let (token, path) = asked.iter().find(|(_, p)| p.starts_with("/api/time?zone=")).cloned().expect("the speakers' time is asked for");
    assert!(path.contains("RINCON_"));
    app.event(Event::Reply { token, result: Ok("{\"local\": \"2026-07-01 09:30:00\"}".to_owned()) });
    assert_eq!(app.utc_offset(), Some(-420));

    // Advanced Settings is CR300's: no row of its own sets the zone.
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Advanced Settings");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Sonos Account", "Language (English (US))", "Debug", "Turn Off Controller", "Restart Controller"]);
}

#[test]
fn online_updates_checks_offers_and_installs() {
    use crate::app::{Standing, Update};
    use crate::list::HostAction;
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Online Updates");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::CheckUpdate]);
    assert_eq!(titles(&app)[0], "Sonora Pocket");
    let marks = |app: &App| app.updates_lines().into_iter().map(|(_, s)| s).collect::<Vec<_>>();
    assert_eq!(marks(&app), [Standing::Looking, Standing::Looking]);
    assert!(app.wake_in().is_some(), "the dots go around");
    app.set_update(Update::UpToDate);
    serve(&mut app);
    assert_eq!(marks(&app), [Standing::Looking, Standing::Looking], "seen to look, however soon the answers come");
    app.tick(1.0);
    assert_eq!(marks(&app), [Standing::UpToDate, Standing::Due]);
    // A slow answer is waited for.
    keys(&mut app, &[Input::Back, Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::CheckUpdate]);
    app.set_update(Update::UpToDate);
    app.tick(1.0);
    assert_eq!(marks(&app), [Standing::UpToDate, Standing::Looking], "each is marked as its own answer comes");
    assert_eq!(list(&app).entries[0].detail, "", "said at the left alone");
    // Opening the page again looks again.
    keys(&mut app, &[Input::Back, Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::CheckUpdate]);
    app.set_update(Update::Failed(crate::app::UNREACHED.into()));
    assert_eq!(list(&app).entries[0].detail, "Can't reach the update server");
    assert_eq!(marks(&app)[0], Standing::Unknown, "no tick without an answer");
    app.set_update(Update::Failed(crate::app::NO_ROOM.into()));
    assert_eq!(list(&app).entries[0].detail, "Not enough free space for the update");
    app.set_update(Update::Failed("the manifest is not readable".into()));
    assert_eq!(list(&app).entries[0].detail, "The update didn't work. Try again later.");
    app.set_update(Update::Available("9.9.9".into()));
    focus(&mut app, "Update");
    assert_eq!(list(&app).focused().unwrap().detail, "Version 9.9.9");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::InstallUpdate]);
    app.set_update(Update::Working(40));
    assert_eq!(list(&app).entries[1].value, "40%");
}

#[test]
fn settings_does_not_say_that_an_update_is_waiting() {
    let mut app = app();
    // The speakers have one, and so does this app.
    open_music(&mut app);
    serve(&mut app);
    assert!(titles(&app).contains(&"Update Now"));
    keys(&mut app, &[Input::Home]);
    app.set_update(crate::app::Update::Available("9.9.9".into()));
    app.act(Action::Open(Kind::Settings, "Settings".into()), Kind::Rooms);
    assert_eq!(titles(&app).into_iter().filter(|t| t.contains("Update")).collect::<Vec<_>>(), ["Online Updates"]);
    focus(&mut app, "Online Updates");
    keys(&mut app, &[Input::Select]);
    assert_eq!((list(&app).kind.clone(), list(&app).title.as_str()), (Kind::Updates, "Online Updates"));
}

mod wifi {
    /// Settings, then Wi-Fi.
    fn open_networks(app: &mut App) {
        focus(app, "Settings");
        keys(app, &[Input::Select]);
        focus(app, "Wi-Fi");
        keys(app, &[Input::Select]);
        assert_eq!(list(app).kind, Kind::Wifi);
    }

    use super::*;
    use crate::wifi::{Network, Request, Security, Wifi};

    fn networks() -> Vec<Network> {
        vec![
            Network { name: "Harbor House".into(), bars: 4, security: Security::Password, saved: false },
            Network { name: "Cafe Open".into(), bars: 2, security: Security::Open, saved: false },
            Network { name: "Old Place".into(), bars: 3, security: Security::Password, saved: true },
            Network { name: "Office".into(), bars: 1, security: Security::Unsupported, saved: false },
        ]
    }

    #[test]
    fn a_network_that_does_not_announce_itself_is_typed_in_by_name() {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.skip_boot();
        app.set_wifi(Wifi { needed: true, ..Default::default() });
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::Wifi);
        assert!(titles(&app).is_empty() && list(&app).loading, "nothing but Loading before the first look");
        app.set_wifi(Wifi { needed: true, scanning: true, ..Default::default() });
        assert!(titles(&app).is_empty() && list(&app).loading, "and while it runs");
        // None heard: the row is there alone.
        app.set_wifi(Wifi { needed: true, ..Default::default() });
        assert_eq!(titles(&app), ["Other Network..."]);
        assert_eq!(list(&app).message, "");
        app.take_wifi_requests();
        keys(&mut app, &[Input::Select]);
        let Screen::Entry(entry) = app.top() else { panic!("the name is typed") };
        assert_eq!((entry.title.as_str(), entry.label.as_str()), ("Other Network", "Network Name"));
        // An empty name is not taken.
        keys(&mut app, &[Input::PlayPause]);
        assert!(matches!(app.top(), Screen::Entry(e) if e.purpose == Purpose::WifiName));
        // "qq", then Done (Play/Pause): its password, which may be empty.
        keys(&mut app, &[Input::Select, Input::Select, Input::PlayPause]);
        let Screen::Entry(entry) = app.top() else { panic!("the password is typed") };
        assert_eq!((entry.purpose, entry.title.as_str(), entry.label.as_str()), (Purpose::HiddenPassword, "qq", "Password, if it has one"));
        // One to seven characters are no password.
        keys(&mut app, &[Input::Select, Input::PlayPause]);
        assert!(matches!(app.top(), Screen::Entry(e) if e.purpose == Purpose::HiddenPassword));
        assert!(app.take_wifi_requests().is_empty());
        keys(&mut app, &[Input::Select; 7]);
        keys(&mut app, &[Input::PlayPause]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "qq".into(), password: Some("qqqqqqqq".into()), hidden: true }]);
        assert!(app.connecting_shown(), "back to the screen that says how joining goes");
    }

    #[test]
    fn an_open_network_that_does_not_announce_itself_takes_an_empty_password() {
        let mut app = super::app();
        open_networks(&mut app);
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), networks: networks(), ..Default::default() });
        app.take_wifi_requests();
        focus(&mut app, "Other Network...");
        keys(&mut app, &[Input::Select, Input::Select, Input::PlayPause, Input::PlayPause]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "q".into(), password: Some(String::new()), hidden: true }]);
        assert_eq!(list(&app).kind, Kind::Wifi, "back on the networks");
        // Back from the password is the name again.
        focus(&mut app, "Other Network...");
        keys(&mut app, &[Input::Select, Input::Select, Input::PlayPause, Input::Home]);
        assert!(matches!(app.top(), Screen::Entry(e) if e.purpose == Purpose::WifiName && e.text == "q"));
    }

    #[test]
    fn a_radio_without_firmware_shows_the_last_step_of_installing_then_the_networks() {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        let firmware = crate::wifi::Firmware { step: crate::wifi::Step::Missing, file: "system.img".into(), folder: "Firmware".into() };
        app.set_wifi(Wifi { needed: true, firmware: Some(firmware), ..Default::default() });
        app.tick(0.1);
        assert!(app.setup.is_none(), "the screen comes on first");
        for _ in 0..60 {
            app.tick(1.0 / 30.0);
        }
        assert!(app.setup.as_ref().is_some_and(|s| !s.moving()));
        keys(&mut app, &[Input::Select]);
        assert!(app.connecting_shown() && app.take_wifi_requests().is_empty(), "no networks to choose from");
        app.set_wifi(Wifi { needed: true, ..Default::default() });
        for _ in 0..120 {
            app.tick(1.0 / 30.0);
        }
        assert!(app.setup.as_ref().is_some_and(|s| !s.moving()), "the sun is up");
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::Wifi);
        for _ in 0..60 {
            app.tick(1.0 / 30.0);
        }
        // A network chosen, and the speakers found on it.
        keys(&mut app, &[Input::Back]);
        app.set_wifi(Wifi { joining: Some("Harbor House".into()), needed: true, ..Default::default() });
        app.tick(0.1);
        assert_eq!(app.connecting_words(), ("Connecting...", None));
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), ..Default::default() });
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.tick(0.1);
        assert!(app.boot.as_ref().is_some_and(|b| b.rising()) && app.setup.is_some(), "they go together");
        for _ in 0..60 {
            app.tick(1.0 / 30.0);
        }
        assert!(app.boot.is_none() && app.setup.is_none());
    }

    #[test]
    fn a_network_with_no_sonos_devices_is_said_to_have_none_until_one_is_found() {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_wifi(Wifi { connected: Some("Lighthouse".into()), ..Default::default() });
        let pass = |app: &mut App, seconds: usize| {
            for _ in 0..seconds * 10 {
                app.tick(0.1);
            }
        };
        pass(&mut app, 60);
        assert!(app.setup.is_none(), "a backend that has not answered proves nothing");
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::default()));
        pass(&mut app, 25);
        assert!(app.setup.is_none());
        let looks = |app: &mut App| app.take_requests().into_iter().filter(|r| matches!(r, crate::model::Request::PostFor { path, .. } if path == "/api/refresh")).count();
        looks(&mut app);
        pass(&mut app, 10);
        assert!(app.setup.as_ref().is_some_and(|s| s.dark()));
        pass(&mut app, 90);
        assert!((2..=4).contains(&looks(&mut app)), "it goes on looking");
        // The sun comes up, and then Home.
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.tick(0.1);
        assert!(app.connecting_shown());
        keys(&mut app, &[Input::Select]);
        assert_eq!(app.stack.len(), 1, "there is nothing to choose now");
        pass(&mut app, 5);
        assert!(!app.connecting_shown() && app.setup.is_none() && app.boot.is_none());
        // OK is the way to another network.
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_wifi(Wifi { connected: Some("Lighthouse".into()), ..Default::default() });
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::default()));
        pass(&mut app, 40);
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::Wifi);
    }

    #[test]
    fn before_any_speakers_the_networks_wait_for_ok_and_a_choice_goes_back_to_connecting() {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.skip_boot();
        app.set_wifi(Wifi { joining: None, ..Default::default() });
        assert!(app.connecting_shown());
        assert_eq!(app.connecting_words(), ("Connecting...", None));
        // Nothing but OK, once offered, does anything.
        keys(&mut app, &[Input::Select, Input::Menu, Input::WheelClockwise]);
        assert!(app.connecting_shown());
        app.set_wifi(Wifi { needed: true, scanning: true, ..Default::default() });
        assert!(app.connecting_shown(), "the networks are not shown unasked");
        assert!(app.connecting_words().1.is_some(), "OK is offered");
        // The wordmark is drawn, with no household.
        app.tick(0.0);
        assert!(app.images().contains(crate::splash::WORDMARK_ID));
        let mut fonts = Fonts::new();
        let mut draw = DrawList::default();
        app.draw(&mut draw, &mut fonts);
        assert!(draw.cmds.len() > 6);
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::Wifi);
        assert_eq!(app.take_wifi_requests(), [Request::Scan]);
        assert!(list(&app).waiting());
        assert!(app.wants_networks());
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        assert_eq!(titles(&app), ["Harbor House", "Cafe Open", "Old Place", "Office", "Other Network..."]);
        assert_eq!(list(&app).entries[0].value, "\u{2022}\u{2022}\u{2022}\u{2022}");
        assert!(list(&app).entries[3].dim);
        // A network chosen: back to the screen that says it is connecting.
        focus(&mut app, "Cafe Open");
        keys(&mut app, &[Input::Select]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "Cafe Open".into(), password: Some(String::new()), hidden: false }]);
        assert!(app.connecting_shown());
        app.set_wifi(Wifi { connected: Some("Cafe Open".into()), networks: networks(), ..Default::default() });
        assert_eq!(app.connecting_words(), ("Searching for your Sonos devices...", None));
        // The speakers found, the logo goes.
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.tick(0.0);
        assert!(!app.connecting_shown());
        assert!(!app.images().ids().any(|id| id >> 16 == 0x424f_4f54_0001));
    }

    #[test]
    fn a_password_is_typed_on_the_wheel_and_the_network_is_joined() {
        let mut app = app();
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        // Off the network, the screen stays as it was: the player may only
        // be between access points.
        assert_eq!(list(&app).kind, Kind::Rooms);
        open_networks(&mut app);
        app.take_wifi_requests();
        keys(&mut app, &[Input::Select]);
        assert!(matches!(app.top(), Screen::Entry(_)));
        // Too short to be a password: Done does nothing yet.
        keys(&mut app, &[Input::Select, Input::Select, Input::PlayPause]);
        assert!(matches!(app.top(), Screen::Entry(_)));
        assert!(app.take_wifi_requests().is_empty());
        // "qq" then seven of "w", one erased with the backspace key, then
        // Done from the bar.
        keys(&mut app, &[Input::WheelClockwise]);
        keys(&mut app, &[Input::Select; 7]);
        for _ in 0..26 {
            keys(&mut app, &[Input::WheelClockwise]);
        }
        keys(&mut app, &[Input::Select]);
        for _ in 0..4 {
            keys(&mut app, &[Input::WheelClockwise]);
        }
        keys(&mut app, &[Input::Select]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "Harbor House".into(), password: Some("qqwwwwww".into()), hidden: false }]);
        assert_eq!(list(&app).kind, Kind::Wifi);

        app.set_wifi(Wifi { needed: true, networks: networks(), joining: Some("Harbor House".into()), ..Default::default() });
        assert_eq!(list(&app).entries[0].detail, "Connecting...");
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), networks: networks(), ..Default::default() });
        assert_eq!(list(&app).entries[0].mark, Mark::Checked);
    }

    #[test]
    fn the_wheel_stays_on_a_network_as_others_are_heard() {
        let mut app = app();
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        open_networks(&mut app);
        app.take_wifi_requests();
        focus(&mut app, "Cafe Open");
        // Strongest first: two others are now ahead of it.
        let mut heard = networks();
        heard.swap(1, 2);
        heard.insert(0, Network { name: "Next Door".into(), bars: 4, security: Security::Open, saved: false });
        app.set_wifi(Wifi { needed: true, networks: heard, ..Default::default() });
        assert_eq!(titles(&app)[..4], ["Next Door", "Harbor House", "Old Place", "Cafe Open"]);
        keys(&mut app, &[Input::Select]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "Cafe Open".into(), password: Some(String::new()), hidden: false }]);
    }

    #[test]
    fn an_open_network_joins_at_once_a_saved_one_from_its_page_and_a_failure_is_shown() {
        let mut app = app();
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        open_networks(&mut app);
        app.take_wifi_requests();
        keys(&mut app, &[Input::WheelClockwise, Input::Select, Input::WheelClockwise, Input::Select]);
        assert!(matches!(&list(&app).kind, Kind::NetworkMenu(n) if n == "Old Place"));
        focus(&mut app, "Join This Network");
        keys(&mut app, &[Input::Select]);
        assert_eq!(
            app.take_wifi_requests(),
            [Request::Join { name: "Cafe Open".into(), password: Some(String::new()), hidden: false }, Request::Join { name: "Old Place".into(), password: None, hidden: false }]
        );
        app.set_wifi(Wifi { needed: true, networks: networks(), failed: Some("Old Place".into()), ..Default::default() });
        assert_eq!(list(&app).entries[2].detail, "Not connected");
        // Its page also offers a new password.
        focus(&mut app, "Old Place");
        keys(&mut app, &[Input::Select]);
        assert!(matches!(&list(&app).kind, Kind::NetworkMenu(n) if n == "Old Place"));
        focus(&mut app, "Change Password");
        keys(&mut app, &[Input::Select]);
        assert!(matches!(app.top(), Screen::Entry(_)));
    }

    #[test]
    fn settings_reach_the_networks_while_connected_and_they_stay_until_left() {
        let mut app = app();
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), networks: networks(), ..Default::default() });
        assert_eq!(list(&app).kind, Kind::Rooms);
        focus(&mut app, "Settings");
        keys(&mut app, &[Input::Select]);
        focus(&mut app, "Wi-Fi");
        assert_eq!(list(&app).focused().unwrap().value, "Harbor House");
        keys(&mut app, &[Input::Select]);
        assert_eq!(app.take_wifi_requests(), [Request::Scan]);
        assert_eq!(list(&app).entries[0].mark, Mark::Checked);
        keys(&mut app, &[Input::Select]);
        assert!(app.take_wifi_requests().is_empty(), "already on it");
    }
}

#[test]
fn the_playing_bars_move_while_shown_and_rest_otherwise() {
    use crate::drum::playing_bars;
    let mut app = app();
    app.settings.style = crate::style::BASIC_BLACK;
    // A list with a room that plays: the queue, in edit mode's absence.
    assert!(list(&app).entries.iter().any(|e| e.mark == Mark::Playing));
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    for _ in 0..30 {
        app.tick(0.1);
    }
    let _ = app.tick(0.0);
    let wake = app.wake_in().expect("the bars ask for another frame");
    assert!(wake <= 0.2);
    let before = playing_bars(app.beat);
    let (mut drawn, mut shown) = (0, None);
    for _ in 0..30 {
        let tall = playing_bars(app.beat).map(|share| (12.0 * share).round());
        if app.tick(1.0 / 60.0) {
            drawn += 1;
            shown = None;
        } else if let Some(shown) = shown.replace(tall) {
            assert_eq!(shown, tall, "drawn again as soon as a bar is taller or shorter");
        }
    }
    // Half a second of them, sixty looks a second.
    assert!((12..=25).contains(&drawn), "{drawn}");
    assert_ne!(playing_bars(app.beat), before);
    assert!(playing_bars(app.beat).iter().all(|h| (0.3..=1.0).contains(h)));

    // A list with nothing playing in it leaves the player idle.
    keys(&mut app, &[Input::Home]);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    for _ in 0..60 {
        let _ = app.tick(1.0 / 60.0);
    }
    assert_eq!(app.tick(0.5), false);
}

#[test]
fn the_network_the_player_is_on_opens_its_status() {
    use crate::wifi::{Link, Network, Security, Wifi};
    let mut app = app();
    let link = Link { ip: "192.0.2.9".into(), mac: "02:00:00:00:00:aa".into(), bssid: "02:00:00:00:00:01".into(), frequency: 2437, rssi: -61, speed: 72, security: "WPA2-PSK".into() };
    let networks = vec![Network { name: "Harbor House".into(), bars: 3, security: Security::Password, saved: true }];
    app.set_wifi(Wifi { connected: Some("Harbor House".into()), signal: 3, link: Some(link), networks, ..Default::default() });
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Wi-Fi");
    keys(&mut app, &[Input::Select, Input::Select]);
    // Its page first: Details opens the connection.
    assert!(matches!(&list(&app).kind, Kind::NetworkMenu(n) if n == "Harbor House"));
    focus(&mut app, "Details");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::WifiStatus);
    assert!(app.take_wifi_requests().iter().all(|r| !matches!(r, crate::wifi::Request::Join { .. })));
    let rows: Vec<(&str, &str)> = list(&app).entries.iter().map(|e| (e.title.as_str(), e.detail.as_str())).collect();
    assert_eq!(rows, [("192.0.2.9", "IP Address"), ("02:00:00:00:00:AA", "MAC"), ("6 \u{b7} 2437 MHz", "CH"), ("-61 dBm", "RSSI"), ("72 Mbps", "TX"), ("WPA2-PSK", "KEY"), ("02:00:00:00:00:01", "BSSID")]);
}

#[test]
fn resting_on_a_style_wears_it_and_back_puts_the_kept_one_back() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Style");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert!(matches!(list(&app).kind, Kind::StyleGroup(_)));
    let kept = app.settings().style;
    assert_eq!(app.worn_index(), kept);
    app.input(Input::WheelClockwise);
    // Not while the wheel is still turning.
    app.tick(0.05);
    assert_eq!(app.worn_index(), kept);
    app.tick(0.2);
    app.tick(0.0);
    let tried = app.worn_index();
    assert_ne!(tried, kept, "the style the wheel rests on is worn");
    assert!(app.fading().is_some(), "and the one before fades out");
    assert_eq!(app.settings().style, kept, "but not kept");
    keys(&mut app, &[Input::Back]);
    app.tick(0.0);
    assert_eq!(app.worn_index(), kept);
    assert_eq!(app.settings().style, kept);
}

fn style_of(id: &str) -> usize {
    crate::style::ALL.iter().position(|s| s.id == id).unwrap()
}

/// With this style on, and a thread that makes the next one ready.
fn wearing(on: &str) -> App {
    let mut app = app();
    app.settings.style = style_of(on);
    app.refresh(|_| false);
    app.tick(0.0);
    app.draw_motion_apart(2);
    assert_eq!(app.worn_index(), style_of(on));
    app
}

#[test]
fn a_film_has_the_picture_of_each_moment() {
    let mut app = app();
    app.settings.style = style_of("murmuration");
    app.refresh(|_| false);
    app.draw_motion_whole();
    app.tick(0.0);
    // How far apart two pictures are where they are furthest apart.
    let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    let mut before: Option<Vec<u8>> = None;
    for _ in 0..4 {
        app.tick(1.0 / 60.0);
        let engine = app.motion.as_ref().unwrap();
        let (w, h) = engine.size(crate::screen().0, crate::screen().1);
        let (newest, _, _) = app.motion_frame().unwrap();
        let shown = &app.images().get(newest).unwrap().rgba;
        let now = engine.render(w, h, false).rgba;
        // (The sky is a level off in places once it is worked out anew, as it
        // is when a test beside this one changes its style.)
        assert!(apart(shown, &now) <= 2);
        assert!(before.is_none_or(|before| apart(&before, &now) > 40), "the frame before would pass for it");
        before = Some(now);
    }
}

/// The same, in the list of its kind.
fn among_styles(on: &str) -> App {
    let mut app = wearing(on);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Style");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert!(matches!(list(&app).kind, Kind::StyleGroup(_)));
    (0..60).for_each(|_| { app.settle_motion(); app.tick(1.0 / 60.0); });
    assert_eq!(app.worn_index(), app.settings.style);
    app
}

/// Whether a picture covers the whole screen, behind all else.
fn covered(app: &App, fonts: &mut Fonts) -> bool {
    let (w, h) = crate::screen();
    let mut frame = DrawList::default();
    app.draw(&mut frame, fonts);
    frame.cmds.iter().any(|cmd| matches!(cmd, crate::draw::Cmd::Image { rect, alpha, .. } if (rect.w, rect.h) == (w as f32, h as f32) && *alpha >= 1.0))
}

/// Go on for so many refreshes, the screen covered at each: how much of the
/// picture of the page before there still was.
fn went(app: &mut App, fonts: &mut Fonts, refreshes: usize) -> Vec<f32> {
    let mut left = Vec::new();
    for _ in 0..refreshes {
        app.settle_motion();
        app.tick(1.0 / 60.0);
        assert!(covered(app, fonts));
        left.push(app.motion_left().map_or(0.0, |(_, k)| k));
    }
    left
}

#[test]
fn a_picture_set_about_the_cover_goes_as_its_page_does() {
    // Long Play's record is about the cover: at Home, and on Now Playing.
    let (mut app, mut fonts) = (wearing("long-play"), Fonts::new());
    assert!(went(&mut app, &mut fonts, 60).iter().all(|k| *k == 0.0));
    for (key, takes, after) in [(Input::Select, 9, 20..28), (Input::Back, 5, 0..5)] {
        app.input(key);
        let there = went(&mut app, &mut fonts, 60);
        // The last picture there was goes from over the first of the new page,
        // which is a few refreshes on its way. (Home is seen leaving for Now
        // Playing before that.)
        let from = there.iter().position(|k| *k > 0.0).unwrap();
        let left: Vec<f32> = there[from..].iter().copied().take_while(|k| *k > 0.0).collect();
        assert!(after.contains(&from) && left[0] == 1.0 && left.is_sorted_by(|a, b| a >= b), "{there:?}");
        assert_eq!(left.len(), takes, "{there:?}");
        assert!(there[from + takes..].iter().all(|k| *k == 0.0), "{there:?}");
    }
    assert!(app.ring_shown());
}

#[test]
fn a_picture_goes_along_with_the_cover_that_grows_out_of_homes_ring() {
    for style in ["orrery", "long-play"] {
        let (mut app, mut fonts) = (wearing(style), Fonts::new());
        went(&mut app, &mut fonts, 60);
        let (of_home, at) = app.motion.as_ref().unwrap().cover_at().unwrap();
        assert!(of_home && (at.2 - 59.2).abs() < 0.1, "{at:?}");
        app.input(Input::Select);
        let mut way = Vec::new();
        for _ in 0..40 {
            went(&mut app, &mut fonts, 1);
            let (of_home, at) = app.motion.as_ref().unwrap().cover_at().unwrap();
            let goal = app.now_cover_place().unwrap();
            assert!([at.0 - goal.0, at.1 - goal.1, at.2 - goal.2].iter().all(|by| by.abs() < 0.01), "{style}: {at:?} for a cover at {goal:?}");
            way.push((of_home, at.2));
        }
        // It is the cover among the rooms until it has got there, and is never
        // hidden on the way.
        let there = way.iter().position(|(of_home, _)| !of_home).unwrap();
        assert!((19..25).contains(&there) && way[there..].iter().all(|(of_home, r)| !of_home && *r == 110.0), "{style}: {way:?}");
        assert!(way[..there].windows(2).all(|w| w[1].1 >= w[0].1) && way[there - 1].1 > 109.9, "{style}: {way:?}");
        assert_eq!(app.motion_veil(), 1.0);
    }
}

#[test]
fn pages_leave_a_picture_where_it_is() {
    let (mut app, mut fonts) = (wearing("warp"), Fonts::new());
    let at = |app: &App| app.motion.as_ref().unwrap().pan();
    focus(&mut app, "Settings");
    went(&mut app, &mut fonts, 120);
    let was = at(&app);
    assert!(was.1 != 0.0, "the wheel has gone by some rows");
    // Into a list and further, and back out: what is not about a cover goes on
    // as it was.
    for key in [Input::Select, Input::Select, Input::Back, Input::Back] {
        app.input(key);
        assert!(went(&mut app, &mut fonts, 60).iter().all(|k| *k == 0.0));
        assert_eq!(at(&app), was);
    }
    app.input(Input::WheelCounterclockwise);
    went(&mut app, &mut fonts, 120);
    assert!((at(&app).1 - was.1).abs() > 1.0);
}

#[test]
fn a_still_styles_seam_lies_along_the_arc_there_is() {
    use crate::style::{calm_id, home_id, wall_id};
    let mut fonts = Fonts::new();
    // Denim's seam goes where there is no list; Oxblood's is part of the
    // picture, and stays where lists have it.
    for id in ["denim", "oxblood"] {
        let mut app = app();
        let style = style_of(id);
        app.settings.style = style;
        app.refresh(|_| false);
        let mut behind = |app: &mut App, refreshes: usize| -> Vec<(u64, f32)> {
            (0..refreshes).for_each(|_| { app.tick(1.0 / 60.0); });
            let mut frame = DrawList::default();
            app.draw(&mut frame, &mut fonts);
            let known = [calm_id(style), wall_id(style), home_id(style)];
            frame.cmds.iter().filter_map(|cmd| match cmd {
                crate::draw::Cmd::Image { id, alpha, .. } if known.contains(id) => Some((*id, *alpha)),
                _ => None,
            }).collect()
        };
        assert_eq!(behind(&mut app, 30), [(home_id(style), 1.0)], "{id}");
        // On Now Playing there is no list; with its menu one comes in.
        app.input(Input::Select);
        behind(&mut app, 1);
        let going = behind(&mut app, 4);
        assert!(going.len() == 2 && going[0] == (calm_id(style), 1.0) && going[1].0 == home_id(style) && going[1].1 < 1.0, "{id}: {going:?}");
        assert_eq!(behind(&mut app, 30), [(calm_id(style), 1.0)], "{id}");
        app.input(Input::Select);
        let coming = behind(&mut app, 4);
        if id == "denim" {
            assert!(coming.len() == 2 && coming[1].0 == wall_id(style) && (0.01..0.99).contains(&coming[1].1), "{coming:?}");
            assert_eq!(behind(&mut app, 60), [(wall_id(style), 1.0)]);
        } else {
            assert_eq!(coming, [(calm_id(style), 1.0)]);
            assert_eq!(behind(&mut app, 60), [(calm_id(style), 1.0)]);
        }
    }
}

/// Where the wheel is that the arc on a page goes about, if it has one.
fn wheel(app: &App, fonts: &mut Fonts) -> Option<(f32, f32)> {
    let mut frame = DrawList::default();
    app.draw(&mut frame, fonts);
    frame.cmds.iter().find_map(crate::drum::arc_of).map(|(x, y, _)| (x + crate::drum::RAIL_R, y))
}

#[test]
fn lists_have_their_arc_where_the_pictures_behind_them_do() {
    use crate::style::{WHEEL_HOME, WHEEL_WALL};
    let mut fonts = Fonts::new();
    let mut hold = |app: &App, drawn: (f32, f32), page: &str| {
        let (x, y) = wheel(app, &mut fonts).expect(page);
        assert!((x - drawn.0).abs() < 0.05 && (y - drawn.1).abs() < 0.05, "{page}: about {x}, {y}, and drawn for {drawn:?}");
    };
    hold(&app(), WHEEL_HOME, "Home");
    for kind in [
        Kind::NowMenu,
        Kind::Queue,
        Kind::Mixer,
        Kind::Music,
        Kind::Favorites,
        Kind::LibraryRoot,
        Kind::Browse("A:ALBUM".into()),
        Kind::Grouping,
        Kind::Alarms,
        Kind::Scenes,
        Kind::Settings,
        Kind::Styles,
        Kind::StyleGroup(0),
        Kind::Controller,
        Kind::ControllerAdvanced,
        Kind::PowerMenu,
        Kind::PowerAsk(true),
        Kind::Wifi,
        Kind::Languages,
        Kind::Updates,
        Kind::RoomList(false),
        Kind::RoomSetup("A".into()),
        Kind::FmRadio,
    ] {
        let page = format!("{kind:?}");
        let mut app = app();
        app.act(Action::Open(kind, "A title".into()), Kind::Rooms);
        hold(&app, WHEEL_WALL, &page);
    }
    // Those that move are the same behind every page, and go by a list's.
    let at = sonora_motion::to_sonora(crate::screen(), WHEEL_WALL.0, WHEEL_WALL.1);
    assert!((at.x - sonora_motion::WHEEL.x).abs() < 0.05 && (at.y - sonora_motion::WHEEL.y).abs() < 0.05);
}

#[test]
fn a_seam_is_as_far_from_the_arc_all_the_way_along_it() {
    use crate::style::{ALL, WHEEL_HOME, WHEEL_WALL, decode};
    // The first of Racing Green's gold lines is 6 of Sonora's units inside it.
    let style = &ALL[style_of("racing-green")];
    for (picture, wheel) in [(style.wall, WHEEL_WALL), (style.home, WHEEL_HOME)] {
        let image = decode(picture.unwrap()).unwrap();
        let light = |x: usize, y: usize| image.rgba[(y * 480 + x) * 4..][..3].iter().map(|v| *v as i32).sum::<i32>();
        for y in (4..356).step_by(8) {
            // Where it is lighter than on both sides by the most.
            let x = (104..476).max_by_key(|x| 2 * light(*x, y) - light(x - 4, y) - light(x + 4, y)).unwrap();
            let within = crate::drum::RAIL_R - (x as f32 + 0.5 - wheel.0).hypot(y as f32 + 0.5 - wheel.1);
            assert!((within - 6.0 * 0.8).abs() < 1.0, "{within} at {x}, {y}");
        }
    }
}

#[test]
fn a_style_stays_on_until_the_next_is_ready() {
    let (mut app, mut fonts) = (among_styles("running-neon"), Fonts::new());
    let kept = app.worn_index();
    for _ in 0..2 {
        let was = app.worn_index();
        app.input(Input::WheelClockwise);
        (0..30).for_each(|_| {
            app.tick(1.0 / 60.0);
            assert!(covered(&app, &mut fonts));
        });
        assert_eq!(app.worn_index(), was, "nothing is ready yet");
        assert!(app.fading().is_none() && app.motion_frame().is_some());
        // (Two frames of the one that is on may have been under way.)
        for _ in 0..3 {
            if app.worn_index() == was {
                app.settle_motion();
                app.tick(1.0 / 60.0);
            }
        }
        assert_ne!(app.worn_index(), was);
        assert_eq!(app.fading().map(|(gone, _)| gone), Some(was));
        assert!(app.motion_frame().is_some(), "its picture is there from the first");
        (0..30).for_each(|_| {
            assert!(covered(&app, &mut fonts));
            app.settle_motion();
            app.tick(1.0 / 60.0);
        });
        assert!(app.fading().is_none() && !app.images().contains(crate::motion::GONE_ID));
    }
    // One that is chosen and given up before it is ready is never put on, and
    // the one that is on moves again.
    let on = app.worn_index();
    app.input(Input::WheelClockwise);
    (0..30).for_each(|_| { app.tick(1.0 / 60.0); });
    app.input(Input::WheelCounterclockwise);
    // (It is given up once the wheel has come to rest again.)
    (0..12).for_each(|_| { app.tick(1.0 / 60.0); });
    let before = app.motion_pace().unwrap().0;
    (0..60).for_each(|_| {
        app.settle_motion();
        app.tick(1.0 / 60.0);
        assert_eq!(app.worn_index(), on);
    });
    assert!(app.motion_pace().unwrap().0 > before + 2);
    // Nor is one that got ready while the wheel turned on from it, and the
    // one that is on moves with the wheel meanwhile.
    let under_wheel = |app: &App| match list(app).focused().map(|e| e.action.clone()) {
        Some(Action::Style(i)) => i,
        _ => panic!("the wheel is on no style"),
    };
    app.input(Input::WheelClockwise);
    (0..12).for_each(|_| { app.tick(1.0 / 60.0); });
    let passed = under_wheel(&app);
    assert_ne!(passed, on);
    let before = app.motion_pace().unwrap().0;
    for _ in 0..10 {
        app.input(Input::WheelClockwise);
        app.settle_motion();
        app.tick(1.0 / 60.0);
        assert_eq!(app.worn_index(), on);
    }
    assert!(app.motion_pace().unwrap().0 > before + 2);
    (0..60).for_each(|_| {
        app.settle_motion();
        app.tick(1.0 / 60.0);
        assert_ne!(app.worn_index(), passed);
    });
    assert!(app.worn_index() != on && app.worn_index() == under_wheel(&app));
    // Back out of the list, and the one kept comes on again.
    keys(&mut app, &[Input::Back]);
    (0..60).for_each(|_| {
        assert!(covered(&app, &mut fonts));
        app.settle_motion();
        app.tick(1.0 / 60.0);
    });
    assert_eq!(app.worn_index(), kept);
}

#[test]
fn the_colors_go_over_with_the_picture() {
    let with_glass = |light: bool| crate::style::ALL.iter().find(|s| s.light == light && s.glass > 0.0 && s.motion.is_none() == light).unwrap();
    let light = with_glass(true);
    let (mut app, mut fonts) = (among_styles(with_glass(false).id), Fonts::new());
    let panes = |app: &App, fonts: &mut Fonts| {
        let mut frame = DrawList::default();
        app.draw(&mut frame, fonts);
        let of = |cmd: &crate::draw::Cmd| match cmd {
            crate::draw::Cmd::Image { id, alpha, .. } if id | 1 == crate::drum::PANE_ID | 1 => Some((*id, *alpha)),
            _ => None,
        };
        frame.cmds.iter().filter_map(of).collect::<Vec<_>>()
    };
    let dark = *app.style();
    // (The other is kept, rather than turned to, which would take many turns.)
    keys(&mut app, &[Input::Back, Input::Back]);
    (0..60).for_each(|_| {
        panes(&app, &mut fonts);
        app.settle_motion();
        app.tick(1.0 / 60.0);
    });
    let before = panes(&app, &mut fonts);
    assert!(before.len() == 1 && before[0].1 > 0.99, "{before:?}");
    app.settings.style = style_of(light.id);
    app.tick(0.0);
    for _ in 0..3 {
        app.settle_motion();
        app.tick(0.0);
    }
    assert_eq!(app.worn_index(), style_of(light.id));
    // At first all is as it was.
    let near = |a: crate::color::Color, b: crate::color::Color| (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 0.01;
    assert!(near(app.colors().ink, dark.ink) && near(app.colors().accent, dark.accent) && near(app.style().ink, light.ink));
    assert_eq!(panes(&app, &mut fonts), before);
    // Then there is some of each, and in the end only the new one.
    (0..7).for_each(|_| { app.tick(1.0 / 60.0); });
    let half = panes(&app, &mut fonts);
    assert!(half.len() == 2 && half.iter().all(|(_, k)| (0.3..0.7).contains(k)), "{half:?}");
    assert!((app.colors().ink.r - (dark.ink.r + light.ink.r) / 2.0).abs() < 0.2);
    (0..12).for_each(|_| { app.tick(1.0 / 60.0); });
    let after = panes(&app, &mut fonts);
    assert!(app.fading().is_none() && after.len() == 1 && after[0].1 > 0.99 && after[0].0 != before[0].0, "{after:?}");
    assert!(near(app.colors().ink, light.ink) && !app.images().contains(before[0].0));
}

#[test]
fn a_still_style_and_one_in_motion_fade_into_each_other() {
    let mut app = wearing("running-neon");
    app.tick(0.0);
    for id in ["afterglow", "basic-black", "koi-pond", "running-neon"] {
        let was = app.worn_index();
        app.settings.style = style_of(id);
        app.tick(0.0);
        assert_eq!(app.worn_index(), was);
        for _ in 0..3 {
            app.settle_motion();
            app.tick(0.0);
        }
        assert_eq!(app.worn_index(), style_of(id));
        assert_eq!(app.fading(), Some((was, 1.0)));
        assert_eq!(app.motion_frame().is_some(), crate::style::ALL[style_of(id)].motion.is_some());
        app.tick(0.125);
        assert!(app.fading().is_some_and(|(_, left)| (0.4..0.6).contains(&left)));
        app.tick(0.13);
        assert!(app.fading().is_none());
    }
}

fn take_gets(app: &mut App) -> Vec<(u64, String)> {
    app.take_requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Get { token, path } => Some((token, path)),
            _ => None,
        })
        .collect()
}

#[test]
fn lyrics_ask_first_then_follow_the_song_and_a_line_seeks() {
    use crate::lyrics::{encode, Answer};
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Lyrics");
    keys(&mut app, &[Input::Select]);
    // Nothing goes to LRCLIB before the notice is agreed to.
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Lyrics { .. })));
    assert_eq!(titles(&app), ["I understand. Proceed.", "Cancel"], "the notice is the paragraph beside them");
    focus(&mut app, "I understand. Proceed.");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_settings_changed());
    let (token, song) = app
        .take_requests()
        .into_iter()
        .find_map(|r| match r {
            Request::Lyrics { token, song } => Some((token, song)),
            _ => None,
        })
        .expect("the song is looked up once agreed");
    assert_eq!((song.title.as_str(), song.artist.as_str(), song.duration), ("Window Seat", "The Low Tides", 238.0));
    assert_eq!(titles(&app), ["Looking for lyrics…"]);
    assert_eq!(app.lyrics_notes(), (None, None), "nothing to credit until words come");

    let lines = vec![(12.0, "First line".to_owned()), (100.0, "".to_owned()), (106.0, "The line being sung".to_owned()), (130.0, "Later".to_owned())];
    app.event(Event::Reply { token, result: Ok(encode(&Answer::Timed(lines, String::new()))) });
    // A line of music before the late singing, and a note for the break.
    // The credit is under the song at the left, not a row.
    assert_eq!(titles(&app), ["\u{266a}", "First line", "\u{266a}", "The line being sung", "Later"]);
    assert_eq!(app.lyrics_notes(), (None, Some("Lyrics from LRCLIB")));
    assert_eq!(list(&app).focused().unwrap().title, "The line being sung", "the line being sung is on the line");

    // A press on the line being sung does nothing: the song is there.
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app).is_empty());
    // A hand on the words keeps them there; a press on a line takes the song to it.
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(list(&app).focused().unwrap().title, "Later");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/seek"), "{\"position\":\"0:02:10\"}".to_owned())]);
    // The song lands a little before the line: the line pressed stays.
    app.position = 129.2;
    app.tick(0.25);
    assert_eq!(list(&app).focused().unwrap().title, "Later", "not the line ahead of it");
    app.position = 130.1;
    app.tick(0.25);
    assert!(app.lyrics_jump.is_none(), "followed as usual from there");
    assert_eq!(list(&app).focused().unwrap().title, "Later");

    // Words with no timings: the rows are the words alone, and the left
    // column says they are not timed, over the credit.
    app.lyrics = app.lyrics.take().map(|(k, _)| (k, Answer::Plain("One\nTwo".into())));
    app.refresh(|_| false);
    assert_eq!(titles(&app), ["One", "Two"]);
    let (untimed, credit) = app.lyrics_notes();
    assert!(untimed.is_some_and(|w| !w.is_empty()));
    assert_eq!(credit, Some("Lyrics from LRCLIB"));
}

/// The song in hand with its words open, `lines` of them, and the same as
/// plain text.
fn words_open(app: &mut App, lines: &[(f32, &str)], plain: &str) {
    use crate::lyrics::{encode, Answer};
    app.settings.lyrics_agreed = true;
    app.act(Action::Open(Kind::Lyrics, "Lyrics".into()), Kind::NowMenu);
    app.tick(0.02);
    let token = app.take_requests().into_iter().find_map(|r| if let Request::Lyrics { token, .. } = r { Some(token) } else { None }).unwrap();
    let lines = lines.iter().map(|(at, words)| (*at, (*words).to_owned())).collect();
    app.event(Event::Reply { token, result: Ok(encode(&Answer::Timed(lines, plain.into()))) });
}

#[test]
fn the_words_of_a_song_in_pieces_follow_it_from_one_to_the_next() {
    let mut app = app();
    keys(&mut app, &[Input::Select]);
    let piece = |app: &mut App, number: u32, before: Option<f32>, at: &str| {
        report(app, "Study", |z| {
            let t = &mut z.transport;
            (t.source, t.media_uri, t.track_uri) = ("service_track".into(), "x-sonosapi-radio:harbor".into(), format!("x-sonos-http:piece{number}.mp4"));
            (t.track_duration, t.rel_time, t.position_age, t.position_exact) = ("0:00:00".into(), at.into(), 0.0, true);
            (t.song_before, t.can_seek) = (before, false);
        });
    };
    piece(&mut app, 1, Some(0.0), "0:00:12");
    words_open(&mut app, &[(0.0, "One"), (10.0, "Two"), (30.0, "Three"), (34.0, "Four")], "One\nTwo and more");
    let on = |app: &App| list(app).focused().unwrap().title.clone();
    assert_eq!((titles(&app).len(), on(&app).as_str()), (4, "Two"));
    // The next piece counts from its own start, and the song goes on.
    piece(&mut app, 2, Some(29.5), "0:00:01");
    assert!((app.position - 30.52).abs() < 0.01, "{}", app.position);
    for _ in 0..8 {
        app.tick(0.25);
    }
    assert_eq!((titles(&app).len(), on(&app).as_str()), (4, "Three"));
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Lyrics { .. })), "its words are here already");
    // It can't be moved within, so a press on a line does nothing.
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    assert_eq!((on(&app).as_str(), posts(&mut app).len(), app.lyrics_jump.is_none()), ("Four", 0, true));
    assert_eq!(app.lyrics_notes().0, None);

    // Where the place in the song is not known, the words stand still.
    piece(&mut app, 3, None, "0:00:02");
    assert_eq!(titles(&app), ["One", "Two and more"]);
    assert!(app.lyrics_notes().0.is_some(), "and the page says that they are not timed");
}

#[test]
fn the_words_turn_to_the_next_line_and_the_turn_is_shown() {
    use crate::lyrics::{encode, Answer};
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Lyrics");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "I understand. Proceed.");
    keys(&mut app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| if let Request::Lyrics { token, .. } = r { Some(token) } else { None }).unwrap();
    let lines = vec![(0.0, "One".to_owned()), (106.0, "Two".to_owned()), (130.0, "Three".to_owned())];
    app.event(Event::Reply { token, result: Ok(encode(&Answer::Timed(lines, String::new()))) });
    assert_eq!(list(&app).focused().unwrap().title, "Two");
    // Long enough since a hand was on the words.
    for _ in 0..40 {
        app.tick(0.25);
    }
    app.position = 130.1;
    // The words are read a quarter second later, by when the next line
    // is sung: the drum has begun to turn to it and is not there yet.
    app.tick(0.25);
    assert_eq!(list(&app).focused().unwrap().title, "Three");
    assert!(list(&app).drum.moving(), "the turn is shown, not skipped");
    assert_eq!(app.wake_in(), Some(0.0), "and its frames are asked for");
    for _ in 0..60 {
        app.tick(1.0 / 60.0);
    }
    assert!(!list(&app).drum.moving());
}

/// Four seconds of `app` as a player's loop runs them, after four to settle:
/// how many times it woke, and how many times it drew the screen.
fn four_seconds(app: &mut App) -> (usize, usize) {
    let mut counted = (0, 0);
    for settled in [false, true] {
        let mut left = 4.0f32;
        while left > 0.0 {
            let slept = app.wake_in().unwrap_or(1.0).clamp(1.0 / 60.0, left.max(1.0 / 60.0));
            left -= slept;
            app.settle_motion();
            let drew = app.tick(slept);
            if settled {
                counted = (counted.0 + 1, counted.1 + drew as usize);
            }
        }
    }
    counted
}

#[test]
fn the_screen_is_drawn_no_more_often_than_what_moves_on_it_needs() {
    let app = |id: &str| {
        let mut app = app();
        app.settings.style = crate::style::ALL.iter().position(|s| s.id == id).unwrap();
        app.draw_motion_apart(2);
        app.refresh(|_| false);
        focus(&mut app, "Settings");
        keys(&mut app, &[Input::Select]);
        app
    };
    // On a page where nothing else moves, a still style draws nothing, a
    // slow picture only for its fade and the light on the arc, a quick one for
    // each of its frames, and one that is quick to draw too as often as the
    // screen can.
    assert_eq!(four_seconds(&mut app("basic-black")).1, 0);
    let (_, slow) = four_seconds(&mut app("cumulus"));
    assert!((30..=80).contains(&slow), "{slow}");
    let (_, quick) = four_seconds(&mut app("swell"));
    assert!((110..=130).contains(&quick), "{quick}");
    let (_, quickest) = four_seconds(&mut app("warp"));
    assert!(quickest >= 235, "{quickest}");
    // Home, where a room plays: its halo and bars.
    let mut home = app("basic-black");
    keys(&mut home, &[Input::Back]);
    assert!(home.ring_shown());
    let (_, still) = four_seconds(&mut home);
    assert!((100..=200).contains(&still), "{still}");
}

#[test]
fn a_pictures_frames_are_whole_drawings_apart() {
    // How many refreshes of the screen lie between those of a picture that
    // can wait so long, and has to, at each of the frame rates.
    for screen in [60.0, 64.9] {
        let apart = |wait: f32, least: f32| [60, 30, 15].map(|rate| (crate::app::motion_gap(Some(wait), least, rate, 1.0 / screen).unwrap() * screen).round() as i32);
        // One that is quick to draw comes with each drawing, and the others
        // with each second or third.
        assert_eq!(apart(0.01, 0.0), [1, 2, 4]);
        assert_eq!(apart(0.01, 0.03), [2, 4, 8]);
        assert_eq!(apart(0.01, 0.046), [3, 6, 12]);
        // One that moves slowly, no more often than it needs.
        assert_eq!(apart(0.125, 0.03)[0], (0.125 * screen + 0.1) as i32);
        assert!(apart(1.0, 0.0).iter().all(|&n| (60..=68).contains(&n)));
        // And none more often at a lower rate.
        assert_eq!((apart(0.05, 0.0), apart(0.0833, 0.03)), ([3, 4, 4], [5, 6, 8]));
        for picture in crate::style::ALL.iter().filter_map(|style| Some(style.motion?.picture)) {
            let [sixty, thirty, fifteen] = apart(sonora_motion::paces::of(picture), sonora_motion::paces::least(picture));
            assert!(sixty <= thirty && thirty <= fifteen, "{picture}: {sixty}, {thirty}, {fifteen}");
        }
    }
    // The sooner the better, but for one who saves the battery.
    assert_eq!(crate::app::motion_gap(None, 0.03, 60, 1.0 / 60.0), None);
    assert!(crate::app::motion_gap(None, 0.03, 30, 1.0 / 60.0).is_some());
}

#[test]
fn a_picture_moves_on_evenly_however_unevenly_its_frames_get_done() {
    // One whose frames are shown whole, at every second refresh of the
    // player's screen, and one whose frames fade in over three.
    const REFRESH: f32 = 0.0154;
    for (id, each) in [("swell", 2), ("linked-rings", 3)] {
        let mut app = app();
        app.settings.style = crate::style::ALL.iter().position(|s| s.id == id).unwrap();
        app.set_refresh(REFRESH);
        app.draw_motion_apart(2);
        app.refresh(|_| false);
        (0..3).for_each(|_| { app.tick(REFRESH); });
        let frames = app.motion_pace().unwrap().0;
        let mut dice = 12345u32;
        // How far the picture on the screen is behind the clock, in refreshes.
        // (One shown whole stands still at every other of them: what counts
        // is the least of two.)
        let mut behind = Vec::new();
        for i in 0..1200 {
            // A frame is done one refresh after it was asked for, or two, in
            // no order, and now and then takes longer.
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            if (dice >> 16) % 20 < 13 {
                app.settle_motion();
            }
            app.tick(REFRESH);
            behind.push(i as f32 - app.motion_got() / REFRESH);
        }
        let frames = app.motion_pace().unwrap().0 - frames;
        let behind: Vec<f32> = behind.windows(2).map(|two| two[0].min(two[1])).collect();
        let uneven = behind.windows(2).filter(|two| (two[1] - two[0]).abs() > 0.3).count();
        let most = behind.iter().copied().fold(0.0, f32::max);
        // (One frame in eight is too late for its turn at every second
        // refresh, and one in 23 for each third one.)
        assert!(frames as usize * each >= 1100 && uneven <= 45 && most < 20.0, "{id}: {frames} frames, uneven {uneven} times, behind by {most} at most");
    }
}

#[test]
fn a_station_that_holds_songs_plays_where_it_is_pressed() {
    use crate::model::Item;
    let channel = Item { uri: "x-sonosapi-radio:channel%3Aabc?sid=1&sn=1".into(), is_container: true, item_type: "program".into(), can_play: Some(true), can_enumerate: Some(true), ..Default::default() };
    assert!(channel.playable_leaf());
    let album = Item { uri: "x-rincon-cpcontainer:abc".into(), is_container: true, item_type: "album".into(), can_play: Some(true), can_enumerate: Some(true), ..Default::default() };
    assert!(!album.playable_leaf(), "an album opens onto its songs");
}

#[test]
fn a_station_offers_only_play_now_and_dead_or_unavailable_rows_do_nothing() {
    use crate::model::{Item, Transport};
    let station = Item { uri: "x-sonosapi-stream:s1234?sid=254".into(), ..Default::default() };
    assert!(!station.queueable());
    let book = Item { uri: "x-sonos-http:book.mp4".into(), item_type: "audiobook".into(), ..Default::default() };
    assert!(!book.queueable());
    assert!(Item { uri: "x-file-cifs://nas/a.flac".into(), ..Default::default() }.queueable());
    let dead = Item { is_container: true, can_enumerate: Some(false), ..Default::default() };
    assert!(dead.dead());
    assert!(!Item { is_container: true, can_enumerate: Some(false), can_play: Some(true), uri: "x".into(), ..Default::default() }.dead());

    // The transport keys follow what the speaker allows.
    let tv = Transport { state: "PLAYING".into(), is_playing: true, source: "tv".into(), can_pause: true, can_stop: Some(false), media_uri: "x-sonos-htastream:x".into(), ..Default::default() };
    assert_eq!(tv.next_press(), None, "a soundbar on TV that refuses Stop gets nothing");
    assert!(!tv.can_go_next());
    let empty = Transport { state: "STOPPED".into(), ..Default::default() };
    assert_eq!(empty.next_press(), None, "an empty room is not told to play");
    let radio = Transport { state: "PLAYING".into(), is_playing: true, source: "radio".into(), media_uri: "x-sonosapi-stream:s1".into(), ..Default::default() };
    assert_eq!(radio.next_press(), Some("stop"));
    assert!(!radio.can_go_next() && !radio.can_go_previous());
}

#[test]
fn clearing_the_queue_and_stopping_the_last_room_ask_first() {
    let mut app = app();
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    focus(&mut app, "Clear Queue");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ConfirmClear);
    assert!(app.take_requests().is_empty(), "nothing is cleared before the answer");
    focus(&mut app, "Clear");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_requests(), [Request::Delete { path: "/api/queue/RINCON_SAMPLE05".into() }]);
    assert_eq!(list(&app).kind, Kind::Queue);

    // The room in hand plays alone: unticking it asks to stop the music.
    keys(&mut app, &[Input::Back, Input::Back]);
    focus(&mut app, "Group Rooms");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app).last().copied(), Some("All Rooms - Party Mode"));
    let me = app.controlled().unwrap().name.clone();
    focus(&mut app, &me);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ConfirmStop);
    focus(&mut app, "Yes");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/transport/stop"), String::new())]);
}

#[test]
fn a_queue_row_moves_and_the_queue_is_saved_by_name() {
    let mut app = app();
    let asked = open_queue(&mut app);
    app.event(Event::Reply { token: asked_token(&asked), result: sample::reply("/api/queue/") });
    focus(&mut app, "Edit Queue");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Window Seat");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Move Up");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/queue/RINCON_SAMPLE05/reorder".to_owned(), "{\"start\":3,\"count\":1,\"insert_before\":2}".to_owned())]);
    serve(&mut app);
    focus(&mut app, "Done");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Save Queue");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Enter a new name", "Save over an existing playlist"]);
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Entry(_)));
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    let sent = posts(&mut app);
    assert_eq!(sent[0].0, "/api/queue/RINCON_SAMPLE05/save");
    // The name offered, a mix's on a clock not yet set, with a letter typed.
    assert_eq!(sent[0].1, "{\"title\":\"Thursday Morning Mixq\"}");

    // Over a playlist already kept, once asked.
    serve(&mut app);
    focus(&mut app, "Save Queue");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Save over an existing playlist");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let first = titles(&app)[0].to_owned();
    keys(&mut app, &[Input::Select]);
    assert!(app.prose(list(&app)).contains(&first));
    focus(&mut app, "Save");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent.len(), 1);
    let body: serde_json::Value = serde_json::from_str(&sent[0].1).unwrap();
    assert_eq!(body["title"], first.as_str());
    assert!(!body["object_id"].as_str().unwrap().is_empty());
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::Queue), "back on the queue");
}

#[test]
fn a_service_home_of_shelves_opens_each_from_what_came_with_it() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    let asked = app.take_requests();
    assert!(matches!(&asked[0], Request::Get { path, .. } if path.contains("/browse?") && !path.contains("plain")), "the home, as CR300 asks: {asked:?}");
    let home = r#"{"items": [
        {"id": "shelf:a", "title": "Fresh Picks", "item_type": "container", "is_container": true, "children": [
            {"id": "st:1", "title": "Morning Tide", "item_type": "stream", "uri": "x-sonosapi-hls:st1?sid=9"},
            {"id": "st:2", "title": "Night Harbor", "item_type": "stream", "uri": "x-sonosapi-hls:st2?sid=9"}]},
        {"title": "", "children": [{"id": "st:3", "title": "Lone Buoy", "item_type": "stream", "uri": "x-sonosapi-hls:st3?sid=9"}]},
        {"id": "shelf:b", "title": "By Season", "item_type": "container", "is_container": true, "art": "https://pictures.example/season.png", "children": [
            {"id": "st:4", "title": "First Frost", "item_type": "stream", "uri": "x-sonosapi-hls:st4?sid=9"}]},
        {"id": "loose", "title": "Genres", "item_type": "container", "is_container": true}], "total": 4}"#;
    app.event(Event::Reply { token: asked_token(&asked), result: Ok(home.into()) });
    assert_eq!(titles(&app), ["Search", "Fresh Picks", "Lone Buoy", "By Season", "Genres"]);
    let picture = |name: &str| list(&app).entries.iter().find(|e| e.title == name).map(|e| (e.art.clone(), e.stand)).unwrap();
    assert_eq!(picture("Fresh Picks"), (String::new(), Some(crate::stand_in::StandIn::Folder)), "a shelf is a folder");
    assert_eq!(picture("By Season"), ("https://pictures.example/season.png".to_owned(), Some(crate::stand_in::StandIn::Folder)), "unless it has a picture of its own");
    focus(&mut app, "Fresh Picks");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_requests().iter().all(|r| !matches!(r, Request::Get { path, .. } if path.contains("/browse?"))), "nothing is asked of the service");
    app.tick(0.0);
    assert_eq!(titles(&app), ["Morning Tide", "Night Harbor"]);
}

#[test]
fn a_service_and_the_library_are_searched_by_category_from_the_wheel_keyboard() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Harbor Radio");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app)[0], "Search", "a source's list begins with Search");
    // The rows the app puts at the head of radio's list keep no place for
    // a picture, as CR300's plain rows have none; the source's own do.
    let own: Vec<(String, bool)> = list(&app).entries.iter().map(|e| (e.title.clone(), e.stand.is_some())).collect();
    assert_eq!(own[..4].iter().map(|(t, i)| (t.as_str(), *i)).collect::<Vec<_>>(), [("Search", false), ("My Radio Stations", false), ("My Radio Shows", false), ("Local Radio", false)]);
    assert!(own[4..].iter().all(|(_, item)| *item), "the source's own rows are items: {own:?}");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Stations", "Podcasts & Shows"], "Sonora's own words for the categories");
    keys(&mut app, &[Input::Select]);
    let Screen::Entry(entry) = app.top() else { panic!("the keyboard") };
    assert_eq!((entry.title.as_str(), entry.label.as_str()), ("Harbor Radio", "Stations Search"), "under the source's own heading");
    keys(&mut app, &[Input::Select, Input::PlayPause]);
    let asked = serve(&mut app);
    assert!(matches!(&asked[0], Request::Get { path, .. } if path.contains("/search?") && path.contains("term=q&category=stations")));
    assert_eq!(list(&app).title, "Search Harbor Radio");
    assert_eq!(titles(&app), ["Harbor FM", "Lighthouse Talk"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Play Now", "Info & Options"], "a station found plays and nothing else");

    // Back to the words, and on to the library's own search.
    keys(&mut app, &[Input::Back, Input::Back]);
    assert!(matches!(app.top(), Screen::Entry(_)));
}

#[test]
fn info_and_options_says_what_it_is_and_offers_the_favorite() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "Harbor FM");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Info & Options");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Info);
    assert!(list(&app).loading, "the rows wait for every answer");
    serve(&mut app);
    assert!(!list(&app).loading);
    let prose = app.prose(list(&app));
    assert!(prose.starts_with("Station: Harbor FM"), "{prose}");
    // Harbor FM is a favorite already: the row takes it out.
    assert!(titles(&app).contains(&"Remove from Sonos Favorites"), "{:?}", titles(&app));
    focus(&mut app, "Remove from Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    let sent: Vec<String> = app.take_requests().into_iter().filter_map(|r| match r { Request::PostFor { path, .. } => Some(path), _ => None }).collect();
    assert_eq!(sent[0], "/api/favorites/remove");
}

#[test]
fn scenes_list_those_on_first_and_ask_before_one_is_deleted() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Scenes");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Evening", "Morning", "Add Scene"]);
    let rows = &list(&app).entries;
    assert_eq!(rows[0].detail, "Den, Studio: Current music \u{b7} Kitchen: Silence");
    assert_eq!(rows[1].detail, "Kitchen \u{b7} Sonos Radio: Harbor FM \u{b7} 30 min");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["End", "Edit", "Delete"], "a scene that is on can be ended");
    keys(&mut app, &[Input::Back]);
    focus(&mut app, "Morning");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Set", "Edit", "Delete"]);
    focus(&mut app, "Delete");
    keys(&mut app, &[Input::Select]);
    assert!(app.prose(list(&app)).contains("Morning"));
    focus(&mut app, "Delete");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::Delete { path } if path == "/api/scenes/sc1")));
}

#[test]
fn alarms_and_timers_show_the_clock_and_the_sleep_timer_left() {
    let mut app = app();
    app.set_clock(1_797_198_090);
    app.set_time(21, 41);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app)[0], "View Clock (9:41 PM)");
    assert_eq!(titles(&app)[1], "Sleep Timer (Off)");
    focus(&mut app, "Sleep Timer (Off)");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Off", "15 minutes", "30 minutes", "45 minutes", "1 hour", "2 hours"]);
    focus(&mut app, "15 minutes");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app)[1], "Sleep Timer (15:00)");
    app.set_clock(1_797_198_090 + 61);
    app.set_time(21, 42);
    assert_eq!(titles(&app)[1], "Sleep Timer (13:59)", "the timer counts down between readings");
    keys(&mut app, &[Input::WheelCounterclockwise]);
    focus(&mut app, "View Clock (9:42 PM)");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Clock));
    assert_eq!(app.clock_face(), ("9:42".to_owned(), "PM".to_owned(), "Sunday, December 13".to_owned()));
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::List(_)), "a press leaves the clock when no alarm sounds");
}

#[test]
fn the_clocks_row_goes_on_to_the_next_minute_as_the_status_line_does() {
    // No sleep timer runs, so nothing else has this page made again.
    for every in [true, false] {
        let mut app = app();
        app.set_time(8, 44);
        app.act(Action::Open(Kind::AlarmsTimers(every), "Alarms & Timers".into()), Kind::Rooms);
        serve(&mut app);
        assert_eq!(titles(&app)[..2], ["View Clock (8:44 AM)", "Sleep Timer (Off)"]);
        app.set_time(8, 45);
        assert_eq!((titles(&app)[0], app.clock.as_str()), ("View Clock (8:45 AM)", "8:45 AM"));
        focus(&mut app, "Sleep Timer (Off)");
        app.set_time(8, 46);
        assert_eq!(titles(&app)[0], "View Clock (8:46 AM)");
        assert_eq!(list(&app).focused().unwrap().title, "Sleep Timer (Off)", "the wheel stays on its row");
        // With another page over it, too.
        focus(&mut app, "Alarms");
        keys(&mut app, &[Input::Select]);
        app.set_time(8, 47);
        keys(&mut app, &[Input::Back]);
        assert_eq!(titles(&app)[0], "View Clock (8:47 AM)");
    }
}

#[test]
fn room_settings_show_what_the_room_reports_and_change_it() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Room Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select]);
    assert!(list(&app).loading, "the page waits for the room's answer");
    serve(&mut app);
    assert_eq!(
        titles(&app),
        ["Room Name (Study)", "Room Icon", "White Status Light", "Music Equalization", "Line-In Source Name (Turntable)", "Line-In Source Level", "Create Stereo Pair"]
    );
    assert_eq!(app.player_model("RINCON_SAMPLE05"), "Five", "its model, for the column at the left");
    // The room's picture at the row's end, or its name until the picture
    // is made.
    let icon = &list(&app).entries[1];
    assert!(icon.trail_picture.is_some() || icon.value == "Office");
    focus(&mut app, "White Status Light");
    keys(&mut app, &[Input::Select]);
    let sent: Vec<_> = app.take_requests().into_iter().filter_map(|r| match r { Request::PostFor { path, body, .. } => Some((path, body)), _ => None }).collect();
    assert_eq!(sent, [("/api/zones/RINCON_SAMPLE05/settings".to_owned(), r#"{"status_light":false}"#.to_owned())]);
    focus(&mut app, "Music Equalization");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Bass", "Treble", "Balance", "Loudness", "Sub Level", "Night Sound", "Reset All"]);
    assert_eq!(list(&app).entries[0].value, "+2");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Slider(slider)) = app.stack_top_mut() else { panic!("a slider") };
    assert_eq!((slider.value, slider.text().as_str()), (2, "+2"), "the slider opens at the value set");
    app.input(Input::WheelClockwise);
    app.tick(0.1);
    app.input(Input::WheelClockwise);
    app.tick(0.1);
    assert!(posts(&mut app).is_empty(), "nothing is sent while the wheel turns");
    app.tick(0.2);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE05/tone".to_owned(), r#"{"bass":4}"#.to_owned())], "the wheel at rest sends it");
    keys(&mut app, &[Input::Back]);
    assert!(posts(&mut app).is_empty(), "Back lets go, with nothing more to send");
    assert!(matches!(list(&app).kind, Kind::RoomEq(_)));
    keys(&mut app, &[Input::Select, Input::WheelClockwise]);
    app.input(Input::Select);
    assert_eq!(posts(&mut app).len(), 1, "OK lets go too, sending what was turned to");
    assert!(matches!(list(&app).kind, Kind::RoomEq(_)), "and goes back to the page");
}

#[test]
fn online_updates_list_the_speakers_and_ask_before_updating_one() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Online Updates");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    app.tick(1.0);
    let rows = titles(&app);
    assert_eq!(app.updates_lines(), [("Sonora Pocket".to_owned(), crate::app::Standing::Looking), ("Sonos Devices".to_owned(), crate::app::Standing::Due)], "the speakers have an update, said at the left");
    let news = app.updates_news().join("\n");
    assert!(news.starts_with("An update for your Sonos device is ready:") && news.contains("16.5 (86.2-62030)"), "{news}");
    assert!(rows.contains(&"Update All"), "{rows:?}");
    assert!(rows.ends_with(&["Studio (L)", "Studio (R)", "Study"]), "{rows:?}");
    let study = list(&app).entries.iter().find(|e| e.title == "Study").unwrap();
    assert_eq!(study.value, "16.4 (86.1-61010)");
    assert_eq!((study.detail.as_str(), study.note.as_str()), ("Five", "16.5 (86.2-62030)"), "its model under it, the build waiting under its version");
    assert!(study.go, "a speaker with an update waiting is in the accent");
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Update", "Not Now"]);
    focus(&mut app, "Update");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/households/Sonos_SAMPLE/software-update".to_owned(), r#"{"player":"RINCON_SAMPLE05"}"#.to_owned())]);
}

#[test]
fn a_music_service_is_added_with_the_code_shown_and_removed_once_asked() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Sources");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Manage Music Library", "Manage Music Services"]);
    focus(&mut app, "Manage Music Services");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["My Services", "Available Services"]);
    focus(&mut app, "Available Services");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Cove Podcasts", "Reef Sounds", "Tidewater Music"], "a service with no account to add is left out once in use");
    assert_eq!(list(&app).entries[1].detail, "Sign in on the provider\u{2019}s site, if offered");
    assert_eq!(list(&app).entries[2].detail, "Another account");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Set up Cove Podcasts"]);
    keys(&mut app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r {
        Request::PostFor { token, path, body } if path == "/api/services/33/link" => {
            assert_eq!(body, r#"{"zone":"RINCON_SAMPLE01","account_id":""}"#);
            Some(token)
        }
        _ => None,
    });
    let token = token.expect("the service is asked for a link");
    app.event(Event::Reply { token, result: Ok(r#"{"linked": false, "show_link_code": true, "link_code": "QX7P", "reg_url": "https://example.com/link", "device_id": "d1"}"#.into()) });
    let prose = app.prose(list(&app));
    assert!(prose.contains("QX7P") && prose.contains("scan the QR code"), "{prose}");
    assert!(!prose.contains("https://example.com/link"), "the address is the code, never words: {prose}");
    assert_eq!(app.link_address(), Some("https://example.com/link"), "the address a phone reads from the code");
    for _ in 0..8 {
        app.tick(0.5);
    }
    let token = app.take_requests().into_iter().find_map(|r| match r {
        Request::PostFor { token, path, body } if path == "/api/services/33/link/complete" => {
            assert!(body.contains(r#""link_code":"QX7P""#) && body.contains(r#""device_id":"d1""#), "{body}");
            Some(token)
        }
        _ => None,
    });
    app.event(Event::Reply { token: token.expect("the service is asked again"), result: Ok(r#"{"linked": true, "registered": true}"#.into()) });
    assert!(app.prose(list(&app)).starts_with("Cove Podcasts has been added"), "{}", app.prose(list(&app)));
    assert_eq!(titles(&app), ["Done"]);

    keys(&mut app, &[Input::Select, Input::Back, Input::WheelCounterclockwise]);
    focus(&mut app, "My Services");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Harbor Radio", "Tidewater Music"]);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Reauthorize Account", "Delete Account"]);
    focus(&mut app, "Delete Account");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Sonora + Sonos S2", "Sonora", "Sonos S2"], "linked in both places, it asks where from");
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    let removed = app.take_requests().into_iter().find_map(|r| match r {
        Request::DeleteFor { token, path, body } if path == "/api/services/9" && body.contains(r#""account_id":"3""#) && body.contains(r#""from_sonora":true,"from_system":false"#) => Some(token),
        _ => None,
    });
    app.event(Event::Reply { token: removed.expect("the service is removed"), result: Ok("{}".into()) });
    // My Services is asked again, and the service is gone from the answer.
    let mut without: serde_json::Value = serde_json::from_str(&sample::reply("/api/services").unwrap()).unwrap();
    without["households"][0]["in_use"].as_array_mut().unwrap().retain(|s| s["id"] != 9);
    for request in app.take_requests() {
        if let Request::Get { token, path } = request {
            assert_eq!(path, "/api/services");
            app.event(Event::Reply { token, result: Ok(without.to_string()) });
        }
    }
    assert_eq!(titles(&app), ["Done"]);
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Harbor Radio"], "back on My Services, the removed service is gone");
}

/// Whether a service signs anyone in from here is learned when it is picked.
#[test]
fn a_service_that_refuses_a_sign_in_says_so_once_it_is_asked() {
    let mut app = app();
    for (row, asks) in [("Settings", false), ("Manage Music Sources", false), ("Manage Music Services", false), ("Available Services", true), ("Reef Sounds", false), ("Set up Reef Sounds", false)] {
        focus(&mut app, row);
        keys(&mut app, &[Input::Select]);
        if asks {
            serve(&mut app);
        }
    }
    let token = app.take_requests().into_iter().find_map(|r| match r {
        Request::PostFor { token, path, .. } if path == "/api/services/41/link" => Some(token),
        _ => None,
    });
    app.event(Event::Reply { token: token.expect("the service is asked for a link"), result: Ok(r#"{"linked": false, "method": "app", "service": "Reef Sounds"}"#.into()) });
    assert!(app.prose(list(&app)).starts_with("Reef Sounds does not allow signing in from Sonora"), "{}", app.prose(list(&app)));
    assert_eq!(app.link_address(), None);
    let mut fonts = Fonts::new();
    for locale in crate::strings::LOCALES {
        app.settings.locale = locale.to_owned();
        app.draw(&mut DrawList::default(), &mut fonts);
        let (lines, fit) = list(&app).lines.get();
        assert!(lines > 1 && fit == lines, "{locale}: {fit} of {lines} lines shown");
    }
}

#[test]
fn a_sign_in_shows_all_of_its_words_beside_the_code_in_every_language() {
    let mut app = app();
    for (row, asks) in [("Settings", false), ("Manage Music Sources", false), ("Manage Music Services", false), ("Available Services", true), ("Cove Podcasts", false), ("Set up Cove Podcasts", false)] {
        focus(&mut app, row);
        keys(&mut app, &[Input::Select]);
        if asks {
            serve(&mut app);
        }
    }
    let token = app.take_requests().into_iter().find_map(|r| match r {
        Request::PostFor { token, path, .. } if path.ends_with("/link") => Some(token),
        _ => None,
    });
    let answer = r#"{"linked": false, "show_link_code": true, "link_code": "QX7PKM29", "reg_url": "https://example.com/activate?code=QX7PKM29", "device_id": "d1"}"#;
    app.event(Event::Reply { token: token.expect("the service is asked for a link"), result: Ok(answer.into()) });
    let mut fonts = Fonts::new();
    for logo in [false, true] {
        if logo {
            // (The made-up services have none.)
            for service in app.services[0]["available"].as_array_mut().unwrap() {
                service["icon"] = "https://example.com/logo.png".into();
            }
            let path = app.link_logo().expect("a logo");
            app.event(Event::Art { id: App::art_id(&path), image: Some(crate::image::Image { w: 1, h: 1, rgba: vec![255; 4] }) });
        }
        for locale in crate::strings::LOCALES {
            app.settings.locale = locale.to_owned();
            app.draw(&mut DrawList::default(), &mut fonts);
            let (lines, fit) = list(&app).lines.get();
            assert!(lines >= 4 && fit == lines, "{locale}, logo {logo}: {fit} of {lines} lines shown");
        }
    }
}

#[test]
#[ignore]
fn a_saved_state_parses() {
    let path = std::env::var("STATE_FILE").expect("STATE_FILE");
    let text = std::fs::read_to_string(path).unwrap();
    let parsed: Result<crate::model::State, _> = serde_json::from_str(&text);
    if let Err(e) = &parsed {
        panic!("{e}");
    }
}

#[test]
fn a_snapshot_with_unread_settings_still_parses() {
    let zone: Zone = serde_json::from_str(r#"{"uuid": "RINCON_X", "name": "Den", "bass": null, "treble": null, "balance": null, "loudness": null, "features": null, "model": null, "room_icon": null, "paired": null}"#).unwrap();
    assert_eq!((zone.bass, zone.loudness, zone.features.len()), (0, false, 0));
}

#[test]
fn the_music_library_shows_its_settings_and_adds_a_share_typed_in() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Sources");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Library");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Music Library Setup", "Update Music Index Now", "Schedule Music Index Updates", "Music Index Update Time (2:00 AM)", "Compilation Albums", "View Contributing Artists", "Sort Folders By"]);
    assert_eq!(list(&app).entries[4].value, "iTunes\u{ae} Compilations");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["//nas.example/music", "Add New Share"]);
    focus(&mut app, "Add New Share");
    keys(&mut app, &[Input::Select, Input::Select]);
    for (word, purpose) in [("//nas.example/more", Purpose::SharePath), ("", Purpose::ShareUser), ("", Purpose::SharePass)] {
        let Screen::Entry(entry) = app.top() else { panic!("a field to type in") };
        assert_eq!(entry.purpose, purpose);
        if let Some(Screen::Entry(entry)) = app.stack_top_mut() {
            entry.text = word.to_owned();
        }
        keys(&mut app, &[Input::PlayPause]);
    }
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { path, body, .. } if path == "/api/library" => Some(body), _ => None });
    assert_eq!(sent.as_deref(), Some(r#"{"zone":"RINCON_SAMPLE01","add_path":"//nas.example/more","add_username":"","add_password":""}"#));
    assert!(app.prose(list(&app)).starts_with("Your new share will be added"));
}

#[test]
fn a_systems_date_and_time_are_shown_and_set_by_hand() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Date and Time Settings");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(
        titles(&app),
        ["Time Zone ((GMT-08:00) Pacific Time (US & Canada); Tijuana)", "Adjust For Daylight Saving", "Set Time from Internet", "Date (12/13/2026)", "Time (9:41 PM)", "Date Format", "Time Format"]
    );
    focus(&mut app, "Time (9:41 PM)");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Picker(picker)) = app.stack_top_mut() else { panic!("the picker") };
    assert_eq!(picker.value(), "21:41");
    // An hour on, then Done straight away with PlayPause.
    keys(&mut app, &[Input::WheelClockwise, Input::PlayPause]);
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { path, body, .. } if path == "/api/time" => Some(body), _ => None });
    assert_eq!(sent.as_deref(), Some(r#"{"zone":"RINCON_SAMPLE01","desired_time":"2026-12-13 22:41:00"}"#));
    assert!(matches!(&list(&app).kind, Kind::SysTime(_)), "back on the settings once the time is chosen");
}

#[test]
fn search_all_services_asks_each_and_lists_what_each_found() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Search All Services");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = "harbor".into();
    keys(&mut app, &[Input::PlayPause]);
    assert!(matches!(&list(&app).kind, Kind::SearchAll(term) if term == "harbor"));
    serve(&mut app);
    serve(&mut app);
    let rows = titles(&app);
    assert_eq!(rows, ["Harbor Radio", "Harbor FM", "Lighthouse Talk", "More from Harbor Radio"], "one that found nothing is left out");
    focus(&mut app, "More from Harbor Radio");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Search Harbor Radio");
}

#[test]
fn the_controllers_sounds_are_chosen() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Sounds");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["On", "Keyboard Only", "Off", "Volume"], "CR300's three choices, and how loud");
    assert_eq!(app.sound_gain(), 1.0);
    // Each step is heard as it is turned to, and kept.
    focus(&mut app, "Volume");
    keys(&mut app, &[Input::Select, Input::WheelCounterclockwise, Input::WheelCounterclockwise]);
    assert!((app.sound_gain() - 0.64).abs() < 0.001, "{}", app.sound_gain());
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.settings().sounds_volume, 8);
    assert_eq!(list(&app).focused().unwrap().value, "8");
    focus(&mut app, "Off");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.settings().sounds, "off");
    assert_eq!(titles(&app), ["On", "Keyboard Only", "Off"], "nothing to set the volume of");
    app.take_sounds();
    keys(&mut app, &[Input::WheelClockwise]);
    assert!(app.take_sounds().is_empty(), "off is silent");
}

fn open_scenes(app: &mut App) {
    focus(app, "Settings");
    keys(app, &[Input::Select]);
    focus(app, "Scenes");
    keys(app, &[Input::Select]);
    serve(app);
}

#[test]
fn a_new_scene_is_named_given_rooms_and_music_and_saved() {
    let mut app = app();
    open_scenes(&mut app);
    assert_eq!(titles(&app).last().copied(), Some("Add Scene"));
    focus(&mut app, "Add Scene");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "New Scene");
    let save = list(&app).entries.last().unwrap();
    assert_eq!((save.title.as_str(), save.detail.as_str(), save.dim), ("Save", "Give the Scene a name and tick at least one room before saving.", true));

    focus(&mut app, "Name (\u{2026})");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = "Dinner".into();
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(titles(&app)[0], "Name (Dinner)");

    focus(&mut app, "Rooms (0)");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Kitchen", "Study", "Den"]);
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select, Input::WheelCounterclockwise, Input::Select, Input::Back]);
    let rooms = list(&app).entries.iter().find(|e| e.title == "Rooms (2)").expect("two rooms ticked");
    assert_eq!(rooms.detail, "Kitchen, Study", "in the system's order");

    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Leave what is playing alone", "A Sonos Favorite", "A Sonos Playlist", "Line-In", "Silence"]);
    focus(&mut app, "A Sonos Favorite");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Choose Music");
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::SceneEdit);

    focus(&mut app, "Save");
    assert!(!list(&app).focused().unwrap().dim, "a name, rooms and music: it can be saved");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::Post { path, body } if path == "/api/scenes" => Some(body), _ => None }).expect("the scene is sent");
    let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(body["name"], "Dinner");
    assert_eq!(body["groups"][0]["rooms"].as_array().unwrap().len(), 2);
    assert_eq!(body["groups"][0]["play"]["kind"], "item");
    assert!(!body["groups"][0]["play"]["uri"].as_str().unwrap().is_empty());
    assert_eq!(list(&app).kind, Kind::Scenes, "back on the list of scenes");
}

#[test]
fn a_saved_scene_is_edited_with_sliders_and_put_back() {
    let mut app = app();
    open_scenes(&mut app);
    focus(&mut app, "Morning");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).title, "Morning", "the editor is named for the scene");
    focus(&mut app, "Don\u{2019}t change volume or tone");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Kitchen");
    assert_eq!(list(&app).focused().unwrap().value, "20");
    keys(&mut app, &[Input::Select, Input::WheelClockwise, Input::WheelClockwise, Input::Select]);
    assert_eq!(list(&app).focused().unwrap().value, "24", "a level moves two points a detent");
    focus(&mut app, "Save");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::Put { path, body } if path == "/api/scenes/sc1" => Some(body), _ => None }).expect("the scene is put back");
    let body: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!((body["groups"][0]["keep_levels"].as_bool(), body["groups"][0]["rooms"][0]["volume"].as_i64()), (Some(false), Some(24)));
}

#[test]
fn a_system_that_arrives_late_is_asked_for_its_updates() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Online Updates");
    keys(&mut app, &[Input::Select]);
    let asked: Vec<String> = take_gets(&mut app).into_iter().map(|(_, p)| p).filter(|p| p.contains("software-update")).collect();
    assert_eq!(asked.len(), 1);
    let mut state = app.state.clone();
    state.households.push(crate::model::Household { id: "Sonos_LATE".into(), generation: "S1".into(), ..Default::default() });
    app.event(Event::Snapshot(Box::new(state)));
    let asked: Vec<String> = take_gets(&mut app).into_iter().map(|(_, p)| p).filter(|p| p.contains("software-update")).collect();
    assert_eq!(asked, ["/api/households/Sonos_LATE/software-update"], "only the new system is asked");
}

#[test]
fn the_library_root_lists_contributing_artists_only_when_asked() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Search", "Artists", "Albums", "Composers", "Genres", "Songs", "Imported Playlists", "Folders"]);
    assert_eq!(list(&app).entries[1].action, crate::list::Action::Open(Kind::Browse("A:ALBUMARTIST".into()), "Artists".into()));

    keys(&mut app, &[Input::Home]);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Sources");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Manage Music Library");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    focus(&mut app, "View Contributing Artists");
    keys(&mut app, &[Input::Select]);
    assert!(app.settings().library_contributing);
    focus(&mut app, "Sort Folders By");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "File Name");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.settings().folder_sort, "fileName");

    keys(&mut app, &[Input::Home]);
    while list(&app).focused().map(|e| e.title.as_str()) != Some("Study") {
        keys(&mut app, &[Input::WheelCounterclockwise]);
    }
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Music Library");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app)[2], "Contributing Artists");
}

#[test]
fn a_sounding_alarm_brings_up_the_clock_in_its_room_once() {
    let mut app = app();
    let held = app.controlled().unwrap().uuid.clone();
    let mut zone: Zone = app.zones().iter().find(|z| z.is_coordinator && z.uuid != held).unwrap().clone();
    let room = zone.uuid.clone();
    app.take_host_actions();
    zone.transport.alarm_running = true;
    zone.transport.alarm_id = "7".into();
    app.event(Event::Zone(Box::new(zone.clone())));
    assert!(matches!(app.top(), Screen::Clock));
    assert_eq!(app.settings().room, room, "the clock is of the room the alarm sounds in");
    assert!(app.take_host_actions().contains(&HostAction::Wake), "the screen is lit");

    // Left, it does not come back while the same alarm goes on sounding. The
    // room it sounds in stays in hand, and Home's wheel is on that one.
    keys(&mut app, &[Input::Back]);
    assert!(app.settings().room == room && room != held);
    assert!(list(&app).focused().is_some_and(|e| e.action == Action::Room(room.clone())), "Home's wheel went along");
    app.tick(1.0);
    assert!(app.settings().room == room, "and hands no other room over");
    app.event(Event::Zone(Box::new(zone.clone())));
    assert!(!matches!(app.top(), Screen::Clock));
    assert!(app.take_host_actions().is_empty());

    // An alarm set not to show the clock here sounds without it.
    zone.transport.alarm_running = false;
    app.event(Event::Zone(Box::new(zone.clone())));
    app.settings_mut().alarm_clock_off = vec!["7".into()];
    zone.transport.alarm_running = true;
    app.event(Event::Zone(Box::new(zone)));
    assert!(!matches!(app.top(), Screen::Clock));
    assert!(app.take_host_actions().is_empty());
}

#[test]
fn doom_asks_for_its_data_then_plays_and_asks_before_leaving() {
    let mut app = app();
    app.set_doom_program(true);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Doom");
    keys(&mut app, &[Input::Select]);
    let token = match app.take_requests().as_slice() {
        [Request::Get { token, path }] if path == "/api/doom" => *token,
        other => panic!("asked {other:?}"),
    };
    app.event(Event::Reply { token, result: Ok(r#"{"program":false,"wad":false,"state":"idle"}"#.into()) });
    assert_eq!(titles(&app), ["Download", "Cancel"]);
    assert!(app.prose(list(&app)).contains("DOOM1.WAD"));
    assert!(!app.prose(list(&app)).contains('['), "the link's brackets go");

    keys(&mut app, &[Input::Select]);
    let token = match app.take_requests().as_slice() {
        [Request::PostFor { token, path, .. }] if path == "/api/doom/wad" => *token,
        other => panic!("asked {other:?}"),
    };
    app.event(Event::Reply { token, result: Ok(r#"{"wad":false,"state":"fetching","received":1,"total":4}"#.into()) });
    assert!(list(&app).waiting() && titles(&app)[0].ends_with(" 25%"), "{:?}", titles(&app));
    app.tick(1.0);
    let token = match app.take_requests().as_slice() {
        [Request::Get { token, path }] if path == "/api/doom" => *token,
        other => panic!("asked {other:?}"),
    };
    app.take_host_actions();
    app.event(Event::Reply { token, result: Ok(r#"{"wad":true,"state":"idle"}"#.into()) });
    assert!(matches!(app.top(), Screen::Game), "the game takes the page's place");
    assert!(app.take_host_actions().contains(&HostAction::DoomStart));
    assert!(app.wants_pad());

    // The wheel is the game's, not the list's.
    keys(&mut app, &[Input::Pad(crate::doom::Pad::Select, true)]);
    app.tick(0.02);
    assert_eq!(app.take_doom_messages().first(), Some(&crate::doom::Message::Key { down: true, key: crate::doom::key::ENTER }), "at the title, Select chooses");

    keys(&mut app, &[Input::Home]);
    assert_eq!(titles(&app), ["Yes", "No"]);
    assert!(!app.wants_pad());
    let held = |app: &mut App| {
        let said: Vec<bool> = app.take_doom_messages().into_iter().filter_map(|m| if let crate::doom::Message::Hold(on) = m { Some(on) } else { None }).collect();
        said
    };
    assert_eq!(held(&mut app), [true]);
    keys(&mut app, &[Input::Back]);
    assert!(matches!(app.top(), Screen::Game), "Back plays on");
    assert_eq!(held(&mut app), [false]);
    // It waits under the power key's menu, and for as long as the
    // controller is locked.
    keys(&mut app, &[Input::PowerHeld]);
    assert_eq!(held(&mut app), [true]);
    focus(&mut app, "Lock Controller");
    keys(&mut app, &[Input::Select, Input::Home, Input::Back]);
    assert!(matches!(app.top(), Screen::Game));
    app.doom_screen(false);
    app.doom_screen(true);
    app.tick(0.1);
    assert_eq!(held(&mut app), [true; 0], "still held, the screen off and on again");
    keys(&mut app, &[Input::PowerHeld]);
    assert_eq!(held(&mut app), [false]);
    keys(&mut app, &[Input::Home]);
    focus(&mut app, "Yes");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_host_actions().contains(&HostAction::DoomStop));
    assert!(!app.doom_running());
    assert!(matches!(app.top(), Screen::List(_)));
}

#[test]
fn doom_says_so_when_it_is_not_on_the_player() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Doom");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_requests().is_empty());
    assert_eq!(titles(&app), ["OK"]);
}

#[test]
fn the_screen_comes_on_with_the_wordmark_which_waits_for_the_speakers_then_rises() {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    assert!(app.boot.is_some());
    assert!(app.images().contains(crate::splash::WORDMARK_ID));
    assert_eq!(app.wake_in(), Some(0.0));
    for _ in 0..120 {
        app.tick(1.0 / 30.0);
    }
    assert!(app.boot.is_some(), "no speakers yet: the wordmark waits");
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    for _ in 0..40 {
        app.tick(1.0 / 30.0);
    }
    assert!(app.boot.is_none(), "risen and gone");
}

/// The sample house with Porch and Garage moved into an S1 household of
/// their own, and Home on the ring.
fn ring_app(split: bool) -> App {
    let mut state = sample::state();
    let s1 = ["RINCON_SAMPLE04", "RINCON_SAMPLE07"];
    state.households[0].zone_uuids.retain(|u| !s1.contains(&u.as_str()));
    state.households.push(crate::model::Household { id: "Sonos_OLDER".into(), generation: "S1".into(), zone_uuids: s1.iter().map(|s| s.to_string()).collect(), players: Vec::new() });
    let settings = Settings { room_name: "Study".into(), split_rings: split, ..Default::default() };
    let mut app = App::new(settings, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    no_scenes(&mut app);
    app
}

#[test]
fn the_ring_holds_every_room_and_the_settings_and_follows_the_wheel() {
    let mut app = ring_app(false);
    assert!(app.ring_shown());
    let view = app.ring_view();
    assert_eq!(view.rings.len(), 1);
    let marks: Vec<&str> = view.rings[0].marks.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(marks.len(), 8, "seven groups and the settings: {marks:?}");
    assert_eq!(marks.last(), Some(&"settings"));
    assert_eq!(view.rings[0].marks[0].rooms, 2, "groups come first");
    assert_eq!(view.shown, "RINCON_SAMPLE05");
    focus(&mut app, "Settings");
    assert_eq!(app.ring_view().shown, "settings");
}

#[test]
fn two_rings_put_the_s1_rooms_inside_and_list_them_first() {
    let mut app = ring_app(true);
    let view = app.ring_view();
    assert_eq!(view.rings.len(), 2);
    let inner: Vec<&str> = view.rings[0].marks.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(inner, ["RINCON_SAMPLE04", "RINCON_SAMPLE07", "settings"]);
    assert_eq!(view.rings[1].marks.len(), 5);
    assert_eq!(&titles(&app)[..3], ["S1", "Porch", "Garage"], "a word over each system's first room");
    // Off again, the rooms go back to the house's order.
    app.settings.split_rings = false;
    app.refresh(|_| false);
    assert_eq!(titles(&app)[0], "Gym + Loft");
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Study"));
}

#[test]
fn one_ring_lists_the_rooms_by_name_whichever_system_they_are_of() {
    let app = ring_app(false);
    let rows = titles(&app);
    let alone: Vec<String> = rows[1..rows.len() - 1].iter().filter(|t| !t.is_empty()).map(|t| t.to_lowercase()).collect();
    assert!(alone.contains(&"porch".to_owned()) && alone.contains(&"garage".to_owned()), "{rows:?}");
    let mut sorted = alone.clone();
    sorted.sort();
    assert_eq!(alone, sorted, "the S1 rooms are among the S2 rooms, by name: {rows:?}");
    assert_eq!(rows[0], "Gym + Loft", "groups stay first");
}

#[test]
fn resting_on_a_room_on_the_ring_takes_it_in_hand() {
    let mut app = ring_app(false);
    app.input(Input::WheelCounterclockwise);
    app.tick(0.05);
    assert_eq!(app.controlled().map(|z| z.name.as_str()), Some("Study"), "not while the wheel turns");
    assert!(app.wake_in().is_some_and(|w| w <= 0.17));
    for _ in 0..10 {
        app.tick(1.0 / 30.0);
    }
    assert_eq!(app.controlled().map(|z| z.name.as_str()), Some("Studio"));
    assert!(app.take_requests().iter().all(|r| matches!(r, Request::Art { .. })), "taking a room in hand sends nothing");
}

#[test]
fn now_playing_can_dim_and_stay_on_and_lyrics_never_sleep() {
    use crate::app::Shade;
    let mut app = app();
    app.settings.display_sleep = 30;
    assert_eq!(app.shade(29.0), Shade::Lit);
    assert_eq!(app.shade(31.0), Shade::Dark);
    // Now Playing with no dimming asked for: the same timer.
    focus(&mut app, "Study");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    assert_eq!(app.shade(31.0), Shade::Dark);
    // Kept on, it dims when it would have gone dark, then goes dark ten
    // minutes later, or never.
    app.settings.keep_now = 600;
    app.tick(0.1);
    assert_eq!(app.shade(29.0), Shade::Lit);
    assert_eq!(app.shade(31.0), Shade::Dim);
    assert_eq!(app.shade(629.0), Shade::Dim);
    assert_eq!(app.shade(631.0), Shade::Dark);
    app.settings.keep_now = u32::MAX;
    assert_eq!(app.shade(100_000.0), Shade::Dim);
    // Paused, it is a page like any other, but not for the moment between
    // two songs.
    let mut paused = sample::state();
    paused.zones.iter_mut().find(|z| z.name == "Study").unwrap().transport.state = "PAUSED_PLAYBACK".into();
    app.event(Event::Snapshot(Box::new(paused)));
    app.tick(5.0);
    assert_eq!(app.shade(31.0), Shade::Dim);
    app.tick(6.0);
    assert_eq!(app.shade(29.0), Shade::Lit);
    assert_eq!(app.shade(31.0), Shade::Dark);
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.tick(0.1);
    assert_eq!(app.shade(31.0), Shade::Dim, "playing again");
}

#[test]
fn how_now_playing_dimmed_before_becomes_how_long_it_is_kept_on() {
    let kept = |old: &str| {
        let settings: Settings = serde_json::from_str(old).unwrap();
        let app = App::new(settings, crate::device::TEST);
        assert!(!serde_json::to_string(app.settings()).unwrap().contains("now_dim"));
        app.settings().keep_now
    };
    assert_eq!(kept(r#"{"now_dim":600,"now_dim_sleep":7200}"#), 7200);
    assert_eq!(kept(r#"{"now_dim":15,"now_dim_sleep":60}"#), 300, "the shortest there is now");
    assert_eq!(kept(r#"{"now_dim":15,"now_dim_sleep":0}"#), u32::MAX);
    assert_eq!(kept(r#"{"now_dim":0,"now_dim_sleep":7200}"#), 0);
    assert_eq!(kept(r#"{"keep_now":1800}"#), 1800);
}

/// Bring up the offer of a new version, and leave it in sight long enough
/// that it takes an answer.
fn see_offer(app: &mut App) {
    app.tick(10.0);
    assert_eq!(list(app).kind, Kind::UpdateOffer);
    for _ in 0..12 {
        app.tick(0.1);
    }
}

#[test]
fn a_new_version_is_offered_once_and_installed_only_when_asked() {
    let mut app = app();
    app.set_update(Update::Available("9.9.9".into()));
    see_offer(&mut app);
    assert!(app.take_host_actions().is_empty(), "nothing is installed without asking");
    // Not now: gone, and the same version is not offered again.
    let words = app.t(Key::UpdateNotNow).to_owned();
    focus(&mut app, &words);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Rooms);
    app.set_update(Update::UpToDate);
    app.set_update(Update::Available("9.9.9".into()));
    app.tick(10.0);
    assert_eq!(list(&app).kind, Kind::Rooms);
    // A newer one is; Update installs it, shown on the Updates page.
    app.set_update(Update::Available("9.9.10".into()));
    see_offer(&mut app);
    let words = app.t(Key::UpdateStart).to_owned();
    focus(&mut app, &words);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Updates);
    assert!(app.take_host_actions().contains(&HostAction::InstallUpdate));
}

#[test]
fn an_updates_changes_can_be_read_before_it_is_installed() {
    let mut app = app();
    app.set_update_changes("## 9.9.9\n\n- One `thing`.\n- Another.\n\n## 9.9.8\n\n- An older one.\n".into());
    app.set_update(Update::Available("9.9.9".into()));
    see_offer(&mut app);
    assert_eq!(list(&app).entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["What's new?", "Update", "Not Now"]);
    assert_eq!(list(&app).focused().unwrap().title, "What's new?", "read first, then installed");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::UpdateChanges);
    assert_eq!(app.prose(list(&app)), "\u{2}Version 9.9.9\n\u{2022} One thing.\n\u{2022} Another.\n\u{2}Version 9.9.8\n\u{2022} An older one.");
    assert!(app.take_host_actions().is_empty(), "reading installs nothing");
    // Back is the offer again, still to be answered.
    keys(&mut app, &[Input::Back]);
    assert_eq!(list(&app).kind, Kind::UpdateOffer);
    // The Updates page has the same row in the same place.
    see_offer(&mut app);
    keys(&mut app, &[Input::Back]);
    let title = app.t(Key::OnlineUpdates).to_owned();
    app.act(Action::Open(Kind::Updates, title), Kind::Rooms);
    assert_eq!(list(&app).entries.iter().take(3).map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Sonora Pocket", "What's new?", "Update"]);
    // Update stays under the wheel while it installs.
    focus(&mut app, "Update");
    keys(&mut app, &[Input::Select]);
    assert!(app.take_host_actions().contains(&HostAction::InstallUpdate));
    app.set_update(Update::Working(40));
    let row = list(&app).focused().unwrap();
    assert_eq!((row.title.as_str(), row.value.as_str()), ("Update", "40%"));
}

#[test]
fn holding_the_power_key_asks_to_lock_turn_off_or_restart_and_cancel_comes_first() {
    let mut app = app();
    keys(&mut app, &[Input::PowerHeld]);
    assert_eq!(list(&app).kind, Kind::PowerMenu);
    assert_eq!(list(&app).title, "Lock, Turn Off, or Restart", "says what it is for, not the player's model");
    assert_eq!(titles(&app), ["Cancel", "Lock Controller", "Turn Off Controller", "Restart Controller"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Rooms);
    assert!(app.take_host_actions().is_empty(), "Cancel does nothing");
    keys(&mut app, &[Input::PowerHeld]);
    let words = app.t(Key::Restart).to_owned();
    focus(&mut app, &words);
    keys(&mut app, &[Input::Select]);
    assert!(app.take_host_actions().contains(&HostAction::Restart));
}

#[test]
fn a_locked_controller_answers_only_the_power_key_held() {
    let mut app = App::new(Settings { room_name: "Study".into(), haptics: "strong".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    keys(&mut app, &[Input::PowerHeld]);
    focus(&mut app, "Lock Controller");
    keys(&mut app, &[Input::Select]);
    assert!(app.locked && matches!(app.top(), Screen::Now), "the menu closes, and the page under it stays");
    app.take_requests();
    app.take_host_actions();
    keys(
        &mut app,
        &[
            Input::Select, Input::Menu, Input::Back, Input::Home, Input::WheelClockwise, Input::WheelCounterclockwise, Input::VolumeUp, Input::VolumeDown, Input::PlayPause,
            Input::PlayPauseHeld, Input::Next, Input::Previous, Input::Power,
        ],
    );
    assert!(app.locked, "Home held is no way out");
    assert!(matches!(app.top(), Screen::Now));
    assert!(!app.take_requests().iter().any(|r| !matches!(r, Request::Get { .. })), "nothing changes a room");
    assert!(app.take_host_actions().is_empty(), "nor does the motor tick");
    keys(&mut app, &[Input::PowerHeld]);
    assert!(!app.locked && matches!(app.top(), Screen::Now), "unlocked, with no menu over the page");
    keys(&mut app, &[Input::PowerHeld]);
    assert_eq!(list(&app).kind, Kind::PowerMenu);
}

#[test]
fn a_locked_screen_goes_dark_after_five_seconds_whatever_is_under_it() {
    let mut app = app();
    app.settings.display_sleep = 30;
    app.settings.keep_now = 7200;
    app.settings.lyrics_agreed = true;
    keys(&mut app, &[Input::Select]);
    app.act(Action::Open(Kind::Lyrics, "Lyrics".into()), Kind::NowMenu);
    assert_eq!(app.shade(1e6), Shade::Lit, "lyrics keep the screen on");
    app.act(Action::Open(Kind::PowerMenu, "x".into()), Kind::Lyrics);
    app.act(Action::Lock, Kind::PowerMenu);
    assert_eq!(list(&app).kind, Kind::Lyrics);
    for display_sleep in [30, 0] {
        app.settings.display_sleep = display_sleep;
        assert_eq!(app.shade(4.9), Shade::Lit);
        assert_eq!(app.shade(5.0), Shade::Dark, "it says that it is locked for five seconds");
    }
}

#[test]
fn a_speakers_about_page_asks_for_its_details_and_lists_them() {
    let mut app = app();
    let uuid = app.state.households[0].players[0].uuid.clone();
    app.take_requests();
    app.act(Action::Open(Kind::AboutPlayer(uuid.clone()), "x".into()), Kind::Rooms);
    let token = app
        .take_requests()
        .into_iter()
        .find_map(|r| match r {
            Request::Get { token, path } if path.ends_with("/details") => Some(token),
            _ => None,
        })
        .expect("the details are asked for");
    app.event(Event::Reply { token, result: Ok(r#"{"color": "Moss", "max_volume": 80, "picture": "/api/products/x.png"}"#.into()) });
    let shown = titles(&app).join("|");
    assert!(shown.contains("Moss") && shown.contains("80%"), "{shown}");
}

#[test]
fn the_licenses_are_a_page_of_words_on_the_player() {
    let mut app = app();
    let title = app.t(Key::ThirdPartyLicenses).to_owned();
    assert_eq!(title, "Third-party licenses");
    app.act(Action::Open(Kind::Licenses, title), Kind::Rooms);
    assert!(list(&app).entries.is_empty());
    let words = app.prose(list(&app));
    assert!(words.contains("Roboto Flex") && words.contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
    let mut fonts = Fonts::new();
    let mut draw = DrawList::default();
    app.draw(&mut draw, &mut fonts);
    let (lines, fit) = list(&app).lines.get();
    assert!(lines > 500 && fit > 5, "{lines} lines, {fit} shown");
    keys(&mut app, &[Input::WheelClockwise; 3]);
    assert_eq!(list(&app).scroll, 3);
}

#[test]
fn about_is_one_page_of_words_naming_every_speaker_and_it_scrolls() {
    let mut app = app();
    let title = app.t(Key::AboutSystem).to_owned();
    app.act(Action::Open(Kind::About, title), Kind::Rooms);
    assert!(list(&app).entries.is_empty(), "no rows to choose");
    let words = app.prose(list(&app));
    assert!(words.contains("Studio (L): Era 100") && words.contains("Studio (R): Era 100") && words.contains("-----"), "{words}");
    // The system under the app is named once the host says what it is.
    assert!(!words.contains("Madeup OS"));
    app.set_system("Madeup OS 1.2.3".into());
    assert_eq!(app.prose(list(&app)).lines().nth(1), Some("Madeup OS 1.2.3"));
    assert_eq!(app.about_sonora_lines()[1], "Madeup OS 1.2.3");
    let mut fonts = Fonts::new();
    let mut draw = DrawList::default();
    app.draw(&mut draw, &mut fonts);
    let (lines, fit) = list(&app).lines.get();
    assert!(lines > fit, "the page is longer than the screen");
    keys(&mut app, &[Input::WheelClockwise, Input::WheelClockwise]);
    assert_eq!(list(&app).scroll, 2);
    keys(&mut app, &[Input::WheelCounterclockwise; 5]);
    assert_eq!(list(&app).scroll, 0);
}

#[test]
fn a_pairs_room_page_shows_each_half_of_it_at_the_left() {
    let mut app = app();
    app.take_requests();
    app.act(Action::Open(Kind::RoomSetup("RINCON_SAMPLE06".into()), "Studio".into()), Kind::Rooms);
    let asked: Vec<String> = app.take_requests().into_iter().filter_map(|r| match r { Request::Get { path, .. } => Some(path), _ => None }).collect();
    let halves = app.room_sides("RINCON_SAMPLE06");
    assert_eq!(halves.iter().map(|(_, role)| role.as_str()).collect::<Vec<_>>(), ["L", "R"]);
    for (id, _) in &halves {
        assert!(asked.iter().any(|p| *p == format!("/api/players/{id}/details")), "{id} is asked what it is: {asked:?}");
    }
}

#[test]
fn favorites_are_renamed_and_deleted_from_edit_at_their_foot() {
    let mut app = app();
    serve(&mut app);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let rows = titles(&app);
    assert_eq!(rows.last().copied(), Some("Edit"));
    let first = rows[0].to_owned();
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app).last().copied(), Some("Done"));
    focus(&mut app, &first);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Rename Favorite", "Delete Favorite"]);
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    assert_eq!(titles(&app), ["Delete", "Cancel"]);
    keys(&mut app, &[Input::Select]);
    let sent: Vec<_> = app.take_requests().into_iter().filter_map(|r| match r { Request::PostFor { path, body, .. } => Some((path, body)), _ => None }).collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "/api/favorites/remove");
    // Back leaves editing before it leaves the list.
    keys(&mut app, &[Input::Back]);
    assert_eq!(list(&app).kind, Kind::Favorites);
    assert_eq!(titles(&app).last().copied(), Some("Edit"));
}

#[test]
fn a_message_drains_over_four_and_a_half_seconds_and_goes() {
    let mut app = app();
    serve(&mut app);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    keys(&mut app, &[Input::Select]);
    app.input(Input::Select);
    assert!(app.toast_left > 4.4);
    for _ in 0..150 {
        app.tick(1.0 / 60.0);
    }
    assert!((app.toast_left - 2.0).abs() < 0.05, "{}", app.toast_left);
    for _ in 0..125 {
        app.tick(1.0 / 60.0);
    }
    assert!(app.toast_left <= 0.0 && app.toast_leaving.is_some());
    for _ in 0..15 {
        app.tick(1.0 / 60.0);
    }
    assert!(app.toast_leaving.is_none());
}

#[test]
fn alarms_from_settings_list_every_rooms_sleep_timer() {
    let mut app = app();
    serve(&mut app);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    let asked = take_gets(&mut app);
    let (token, _) = asked.iter().find(|(_, p)| p == "/api/sleep").cloned().expect("every room's timers");
    app.event(Event::Reply { token, result: Ok(r#"{"items":[{"zone":"RINCON_SAMPLE01","remaining":"0:20:00"}]}"#.to_owned()) });
    let rows: Vec<String> = titles(&app).iter().map(|s| s.to_string()).collect();
    assert!(rows[1].starts_with("Sleep Timer (20:00)") || rows[1].starts_with("Sleep Timer (19:"), "{rows:?}");
    assert_ne!(list(&app).entries[1].detail, "", "the room is named under it");
    // A press sets that room's timer, not the one in hand's.
    focus(&mut app, &rows[1]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Sleep);
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent[0].0, "/api/zones/RINCON_SAMPLE01/sleep");
    assert_eq!(sent[0].1, r#"{"duration":null}"#);
}

#[test]
fn a_speaker_that_does_not_say_its_color_is_told_it() {
    let mut app = app();
    serve(&mut app);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Room Settings");
    keys(&mut app, &[Input::Select]);
    keys(&mut app, &[Input::Select]);
    let asked = take_gets(&mut app);
    for (token, path) in &asked {
        let result = if path.contains("/details") {
            Ok(r#"{"model":"Sample One","color_reported":false,"colors":[{"key":"black","name":"Black"},{"key":"white","name":"White"}],"color_choice":""}"#.to_owned())
        } else {
            sample::reply(path)
        };
        app.event(Event::Reply { token: *token, result });
    }
    assert!(titles(&app).contains(&"Color"), "{:?}", titles(&app));
    focus(&mut app, "Color");
    assert_eq!(list(&app).focused().unwrap().value, "Unknown");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Unknown", "Black", "White"]);
    focus(&mut app, "White");
    keys(&mut app, &[Input::Select]);
    let sent = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { path, body, .. } if path.ends_with("/color") => Some(body), _ => None });
    assert_eq!(sent.as_deref(), Some(r#"{"color":"white"}"#));
}

#[test]
fn a_speakers_playback_error_stays_under_its_title_until_put_away() {
    let mut app = app();
    serve(&mut app);
    app.event(Event::PlaybackError(crate::model::PlaybackError { room: "Study".into(), title: "Harbor FM".into(), status: "ERROR_UNSUPPORTED_FORMAT".into(), ..Default::default() }));
    assert_eq!(app.toast_title, "That would not play");
    assert_eq!(app.toast, "Study could not play Harbor FM. The speaker does not support that format.");
    for _ in 0..60 {
        app.tick(0.1);
    }
    assert!(app.toast_left > 0.0, "a notice is not timed");
    app.input(Input::Back);
    assert!(app.toast_left <= 0.0 && app.toast_leaving.is_some(), "Back puts it away");
}

#[test]
fn nothing_moves_while_the_screen_is_dimmed() {
    let mut app = app();
    serve(&mut app);
    app.tick(0.5);
    assert!(app.wake_in().is_some_and(|w| w < 0.1), "the playing bars ask for frames");
    app.set_dimmed(true);
    app.tick(0.1);
    let beat = app.beat;
    app.tick(0.5);
    assert_eq!(app.beat, beat, "the bars hold still");
    assert!(app.wake_in().is_none_or(|w| w > 0.5), "{:?}", app.wake_in());
}

#[test]
fn the_sonos_account_signs_in_with_an_email_and_a_password_kept_nowhere() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Advanced Settings");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let row = list(&app).entries.iter().find(|e| e.title == "Sonos Account").expect("the account's row");
    assert_eq!(row.detail, "not signed in");
    focus(&mut app, "Sonos Account");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    assert_eq!(titles(&app), ["Sign in"]);
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the email's keyboard") };
    entry.text = "someone@example.com".into();
    keys(&mut app, &[Input::PlayPause]);
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the password's keyboard") };
    entry.text = "not-a-real-password".into();
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(list(&app).kind, Kind::Account, "back on the account's page");
    assert_eq!(titles(&app), ["Signing in…"]);
    let requests = app.take_requests();
    let token = requests
        .iter()
        .find_map(|r| match r {
            Request::PostFor { token, path, body } if path == "/api/cloud/login" => {
                assert!(body.contains("someone@example.com") && body.contains("not-a-real-password"));
                Some(*token)
            }
            _ => None,
        })
        .expect("a sign-in");
    app.event(Event::Reply { token, result: Ok(r#"{"signed_in": true, "email": "someone@example.com"}"#.into()) });
    assert_eq!(titles(&app), ["Sign out"]);
    assert!(app.prose(list(&app)).contains("Signed in as: someone@example.com"));
    assert!(posts(&mut app).iter().any(|(p, _)| p == "/api/refresh"), "the household is read again");
}

#[test]
fn a_soundbar_on_tv_says_its_input_and_format_and_never_its_own_id() {
    let app = app();
    let tv = crate::model::Transport {
        source: "tv".into(),
        track_uri: "x-sonos-htastream:RINCON_000000000000001400:spdif".into(),
        container_title: "RINCON_000000000000001400".into(),
        tv_input: "HDMI".into(),
        tv_format_code: Some(84934718),
        tv_signal: Some(true),
        tv_signal_text: "Silence".into(),
        ..Default::default()
    };
    assert_eq!(app.summary(&tv), "TV \u{b7} HDMI \u{b7} Dolby Multichannel PCM 5.1");
    // The input is Now Playing's first line, as CR300 has it.
    assert_eq!(app.now_lines(&tv), ["HDMI".to_owned(), "Dolby Multichannel PCM 5.1".into(), String::new()]);
    let silent = crate::model::Transport { tv_signal: Some(false), ..tv.clone() };
    assert_eq!(app.now_lines(&silent)[1], "No Signal");
    let unknown = crate::model::Transport { tv_format_code: Some(1), ..tv };
    assert_eq!(app.now_lines(&unknown)[1], "Silence", "a code not in the table: the speaker's own words");
}

#[test]
fn the_player_buzzes_as_the_screen_comes_on_with_its_chime() {
    let mut app = App::new(Settings::default(), crate::device::TEST);
    assert!(app.boot.is_some());
    assert_eq!(app.take_host_actions(), [HostAction::Rumble(400, 0xffff)]);
}

#[test]
fn a_followed_version_installs_unshown_and_an_offer_follows_the_install() {
    // From a computer this player follows: it only ever says it is working.
    let mut app = app();
    app.set_update(Update::Working(40));
    app.tick(0.0);
    assert_eq!(list(&app).kind, Kind::Rooms);

    // An owner's offer, left open while the update starts: it says how far
    // it has come, and it goes once there is nothing to offer.
    let mut app = self::app();
    app.set_update(Update::Available("9.9.9".into()));
    app.tick(0.0);
    assert_eq!(list(&app).kind, Kind::UpdateOffer);
    app.set_update(Update::Working(40));
    let rows = &list(&app).entries;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].value, "40%");
    app.set_update(Update::UpToDate);
    assert_eq!(list(&app).kind, Kind::Rooms);
}

#[test]
fn a_next_song_that_failed_to_come_is_asked_for_again() {
    let mut app = app();
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    app.tick(0.0);
    // Asked for while the network is still coming back: it fails.
    let asked = app.take_requests();
    let token = asked.iter().find_map(|r| match r { Request::Get { token, path } if path.contains("count=1") => Some(*token), _ => None }).expect("the next song is asked for");
    app.event(Event::Reply { token, result: Err("offline".into()) });
    assert_eq!(app.next_up(), None);
    // Not asked again at once; asked again a little later, and shown.
    app.tick(1.0);
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.contains("count=1"))));
    app.tick(5.0);
    app.tick(0.0);
    serve(&mut app);
    assert!(app.next_up().is_some_and(|w| !w.is_empty()));
}

#[test]
fn a_room_ticked_in_group_rooms_shows_at_once_and_follows_the_speakers_later() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Group Rooms");
    keys(&mut app, &[Input::Select]);
    let ticked = |app: &App| -> Vec<String> { list(app).entries.iter().filter(|e| e.mark == Mark::Ticked).map(|e| e.title.clone()).collect() };
    // Hall is ticked before the speakers say anything.
    focus(&mut app, "Hall");
    keys(&mut app, &[Input::Select]);
    assert_eq!(ticked(&app), ["Gym", "Hall", "Loft"]);
    app.take_requests();
    // A second press takes it back out at once.
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_requests(), [Request::Delete { path: "/api/zones/RINCON_SAMPLE01/group".into() }]);
    assert_eq!(ticked(&app), ["Gym", "Loft"]);
    // Ticked again, and the speakers never join it: after a while the tick
    // shows what they say.
    keys(&mut app, &[Input::Select]);
    assert_eq!(ticked(&app), ["Gym", "Hall", "Loft"]);
    app.tick(16.0);
    assert_eq!(ticked(&app), ["Gym", "Loft"]);
}

#[test]
fn a_room_is_muted_and_unmuted_from_the_now_playing_menu() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Mute");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/mute"), "{\"muted\":true,\"group\":false}".to_owned())]);
    // A group mutes as one, from the menu or its volume page.
    let mut app = self::app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Mute");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE02/mute".to_owned(), "{\"muted\":true,\"group\":true}".to_owned())]);
}

#[test]
fn a_services_rating_buttons_are_rows_of_now_playings_menu_and_rate_the_song() {
    let mut app = app();
    let mut state = sample::state();
    let study = state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap();
    study.transport.service_id = Some(9);
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    keys(&mut app, &[Input::Select]);
    app.tick(0.0);
    let asked = app.take_requests();
    let token = asked.iter().find_map(|r| match r { Request::Get { token, path } if path == "/api/zones/RINCON_SAMPLE05/item-metadata" => Some(*token), _ => None }).expect("the song's rating buttons are read");
    let reply = r#"{"item_id": "track:1001", "ratings": [
        {"id": "1", "icon": "https://example.com/love.png", "toggled_icon": "https://example.com/loved.png", "label": "Love track", "message": "We'll play this more", "inert": false},
        {"id": "0", "icon": "https://example.com/ban.png", "label": "Ban track", "message": "", "inert": false}]}"#;
    app.event(Event::Reply { token, result: Ok(reply.into()) });
    keys(&mut app, &[Input::Select]);
    assert!(titles(&app).contains(&"Love track"));
    assert!(titles(&app).contains(&"Ban track"));
    focus(&mut app, "Love track");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "/api/services/9/rate");
    let body: serde_json::Value = serde_json::from_str(&sent[0].1).unwrap();
    assert_eq!(body, serde_json::json!({"zone": "RINCON_SAMPLE05", "item_id": "track:1001", "rating": "1"}));
    // Its icon turns at once.
    assert_eq!(app.rating_buttons()[0].icon, "https://example.com/loved.png");
}

#[test]
fn the_speakers_last_known_stay_while_the_player_is_between_access_points() {
    let mut app = app();
    let mut empty = sample::state();
    empty.zones.clear();
    app.event(Event::Snapshot(Box::new(empty.clone())));
    app.tick(30.0);
    assert!(!app.connecting(), "a moment without speakers keeps the screen");
    assert_eq!(list(&app).kind, Kind::Rooms);
    // They come back: nothing changed.
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.tick(100.0);
    assert!(!app.connecting());
    // Gone for long: the screen that looks for them.
    app.event(Event::Snapshot(Box::new(empty)));
    app.tick(60.0);
    app.tick(31.0);
    assert!(app.connecting());
}

#[test]
fn a_saved_network_offers_to_join_it_change_its_password_or_forget_it() {
    use crate::wifi::{Network, Request, Security, Wifi};
    let mut app = app();
    let networks = vec![
        Network { name: "Harbor House".into(), bars: 4, security: Security::Password, saved: true },
        Network { name: "Old Place".into(), bars: 2, security: Security::Password, saved: true },
    ];
    app.set_wifi(Wifi { connected: Some("Harbor House".into()), networks, ..Default::default() });
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Wi-Fi");
    keys(&mut app, &[Input::Select]);
    app.take_wifi_requests();
    // The network the player is on: its details, not Join.
    focus(&mut app, "Harbor House");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(&list(&app).kind, Kind::NetworkMenu(n) if n == "Harbor House"));
    assert_eq!(titles(&app), ["Details", "Change Password", "Forget This Network"]);
    keys(&mut app, &[Input::Back]);
    // Another: Join, then a new password typed.
    focus(&mut app, "Old Place");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Join This Network", "Change Password", "Forget This Network"]);
    focus(&mut app, "Change Password");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Entry(_)));
    keys(&mut app, &[Input::Back]);
    // Forgotten, after asking.
    focus(&mut app, "Old Place");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Forget This Network");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(&list(&app).kind, Kind::ForgetNetworkAsk(_)));
    assert!(app.prose(list(&app)).starts_with("Forget Old Place?"));
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_wifi_requests(), [Request::Forget { name: "Old Place".into() }]);
    assert_eq!(list(&app).kind, Kind::Wifi);
}

/// CR300 heads every row of these pages with a glyph or a picture; a row
/// added here without one is caught.
#[test]
fn every_row_of_now_playings_menu_the_music_menu_and_info_has_a_lead_as_in_cr300() {
    let lead = |e: &crate::list::Entry| e.head || e.glyph.is_some() || e.picture.is_some() || !e.art.is_empty();
    for room in ["Study", "Gym + Loft"] {
        let mut app = app();
        focus(&mut app, room);
        keys(&mut app, &[Input::Select, Input::Select]);
        assert_eq!(list(&app).kind, Kind::NowMenu);
        for e in &list(&app).entries {
            assert!(lead(e), "{room}: Now Playing's row {:?} has no glyph", e.title);
        }
        focus(&mut app, "Music");
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::Music);
        for e in &list(&app).entries {
            assert!(lead(e), "{room}: the Music row {:?} has no glyph", e.title);
        }
    }
    let mut app = app();
    focus(&mut app, "Settings");
    assert!(lead(list(&app).focused().unwrap()), "Settings on the rooms list has no glyph");
}

#[test]
fn forgetting_the_network_the_player_is_on_goes_back_to_where_a_new_player_starts() {
    use crate::wifi::{Network, Request, Security, Wifi};
    let mut app = app();
    let networks = vec![Network { name: "Harbor House".into(), bars: 4, security: Security::Password, saved: true }];
    let on = Wifi { connected: Some("Harbor House".into()), networks: networks.clone(), ..Default::default() };
    app.set_wifi(on.clone());
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Wi-Fi");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Harbor House");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Forget This Network");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(app.take_wifi_requests().last(), Some(&Request::Forget { name: "Harbor House".into() }));
    assert!(app.connecting_shown(), "the screen a new player starts on");
    assert_eq!(app.connecting_words(), ("", Some("Press OK to choose a network.")));
    // The radio still says it is on it for a moment, and the backend still
    // has the speakers: neither brings the rooms back.
    app.set_wifi(on);
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.tick(0.1);
    assert!(app.connecting_shown());
    // On another network, the household is back.
    app.set_wifi(Wifi { connected: Some("Lighthouse".into()), networks, ..Default::default() });
    assert!(!app.connecting());
}

#[test]
fn the_volume_page_has_a_bar_a_room_held_with_ok_and_turned_by_the_wheel_as_in_cr300() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select]);
    // Every room's volume is the Volume row of the group's menu.
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Volume");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Mixer);
    assert_eq!(titles(&app), ["Group", "Gym", "Loft"]);
    for e in &list(&app).entries {
        assert!(e.bar.is_some() && e.glyph.is_some(), "{} has its bar and its glyph", e.title);
    }
    assert_eq!(app.prose(list(&app)), "Gym + Loft\nPlay/Pause: Mute");
    // OK takes hold of Loft's bar; the wheel turns it two at a step and
    // stays on the row.
    focus(&mut app, "Loft");
    keys(&mut app, &[Input::Select]);
    assert!(list(&app).entries[2].held);
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE03/volume".to_owned(), "{\"level\":26}".to_owned())]);
    assert_eq!(list(&app).entries[list(&app).drum.focus()].title, "Loft");
    // Back lets go and stays on the page.
    keys(&mut app, &[Input::Back]);
    assert!(!list(&app).entries[2].held);
    assert_eq!(list(&app).kind, Kind::Mixer);
    // Play/Pause mutes the room the wheel is on, alone.
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE03/mute".to_owned(), "{\"muted\":true,\"group\":false}".to_owned())]);
    assert_eq!(list(&app).entries[2].glyph, crate::row_glyph::find("Muted", crate::row_glyph::LIST));
    // The words beside the rows say what it does on the one the wheel is on.
    assert_eq!(app.prose(list(&app)), "Gym + Loft\nPlay/Pause: Unmute");
    focus(&mut app, "Gym");
    assert_eq!(app.prose(list(&app)), "Gym + Loft\nPlay/Pause: Mute");
    focus(&mut app, "Loft");
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE03/mute".to_owned(), "{\"muted\":false,\"group\":false}".to_owned())]);
    assert_eq!(app.prose(list(&app)), "Gym + Loft\nPlay/Pause: Mute");
    // On the group's own row, it is every room's.
    focus(&mut app, "Group");
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE02/mute".to_owned(), "{\"muted\":true,\"group\":true}".to_owned())]);
    assert_eq!(app.prose(list(&app)), "Gym + Loft\nPlay/Pause: Unmute");
}

#[test]
fn turn_off_says_the_player_shuts_down_and_how_to_start_it() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Advanced Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Turn Off Controller");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.prose(list(&app)), "The player will shut down. To turn it on again, hold its power button.");
}

#[test]
fn long_lines_on_now_playing_move_one_at_a_time_after_a_wait() {
    use crate::app::marquee_at;
    // The title fits; the artist travels 80 px, the album 40.
    let runs = [None, Some(80.0), Some(40.0)];
    assert_eq!(marquee_at(1.0, &runs), None, "all at rest at first");
    let (line, s) = marquee_at(3.1, &runs).unwrap();
    assert_eq!(line, 1, "the first long line goes first");
    assert!((s - 0.1).abs() < 1e-4);
    // The artist's turn is 0.3 s whole and 2 s moving; then a wait.
    assert_eq!(marquee_at(5.4, &runs), None);
    assert_eq!(marquee_at(8.4, &runs).map(|m| m.0), Some(2), "then the next");
    assert_eq!(marquee_at(1.0e3, &[None, None, None]), None, "lines that fit never move");
}

#[test]
fn a_moving_line_is_drawn_every_frame_and_its_wait_is_slept_through() {
    use crate::app::marquee_due;
    let runs = [None, Some(80.0), Some(40.0)];
    assert_eq!(marquee_due(1.0, &runs), Some(2.0), "the wait before the first turn");
    assert_eq!(marquee_due(3.1, &runs), Some(0.0), "a line on its way wants every frame");
    assert!((marquee_due(5.4, &runs).unwrap() - 2.9).abs() < 1e-4, "the wait before the next");
    assert_eq!(marquee_due(1.0, &[None, None, None]), None, "lines that fit want nothing");
    // On the device the app is asked when to wake: while a line moves, at
    // once, however still the rest of the screen is.
    let mut app = App::new(Settings { room_name: "Study".into(), haptics: "off".into(), style: crate::style::index_of("aurora").unwrap(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.stack = vec![Screen::Now];
    for _ in 0..200 {
        app.tick(0.05);
    }
    let still = app.wake_in();
    assert!(still.is_none_or(|w| w > 0.01), "a still screen with lines that fit sleeps: {still:?}");
    *app.scroll_runs.borrow_mut() = runs.to_vec();
    app.scroll_time.set(3.5);
    app.tick(0.0);
    assert!(app.wake_in().is_some_and(|w| w <= 0.01), "{:?}", app.wake_in());
}

#[test]
fn a_button_ticks_the_motor_at_the_strength_chosen_and_the_wheel_does_not() {
    let mut app = app();
    app.settings.haptics = "light".into();
    keys(&mut app, &[Input::WheelClockwise]);
    assert!(app.take_host_actions().is_empty(), "the wheel is quiet");
    keys(&mut app, &[Input::Back]);
    assert_eq!(app.take_host_actions(), [HostAction::Rumble(60, 0x2000)]);
    app.settings.haptics = "strong".into();
    keys(&mut app, &[Input::Back]);
    assert_eq!(app.take_host_actions(), [HostAction::Rumble(60, 0xffff)]);
    app.settings.haptics = "off".into();
    keys(&mut app, &[Input::Back]);
    assert!(app.take_host_actions().is_empty());
}

#[test]
fn a_charger_plugged_in_is_felt_but_not_one_in_at_the_start() {
    let mut app = app();
    app.settings.haptics = "strong".into();
    app.set_charging(true);
    assert!(app.take_host_actions().is_empty(), "already in when the app started");
    app.set_charging(true);
    app.set_charging(false);
    assert!(app.take_host_actions().is_empty(), "taken out: nothing");
    app.set_charging(true);
    assert_eq!(app.take_host_actions(), [HostAction::Rumble(180, 0xffff)]);
    app.set_charging(false);
    app.cable_was_in();
    app.set_charging(true);
    assert!(app.take_host_actions().is_empty(), "charging again by itself");
    app.set_charging(false);
    app.set_charging(true);
    assert_eq!(app.take_host_actions().len(), 1, "the next is felt again");
    app.set_charging(false);
    app.settings.haptics = "off".into();
    app.set_charging(true);
    assert!(app.take_host_actions().is_empty(), "haptics off");
}

#[test]
fn a_long_address_in_a_paragraph_is_broken_over_lines_and_never_cut() {
    let mut fonts = crate::text::Fonts::new();
    let style = crate::text::TextStyle { size: 13.0, weight: 400, color: crate::color::Color::rgb(0xffffff) };
    let url = "https://link.example.invalid/sonos/register?household=Sonos_SAMPLE0000000000&device=RINCON_SAMPLE01&code=ABCDEFGHIJKLMNOP";
    let lines = fonts.wrap(&format!("Visit {url} now."), style, 200.0, 40);
    assert!(lines.len() > 2, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains('\u{2026}')), "nothing is cut: {lines:?}");
    assert_eq!(lines.concat().replace(' ', ""), format!("Visit{url}now."));
    assert!(lines.iter().all(|l| fonts.width(l, style) <= 200.0));
}

#[test]
fn haptics_are_light_until_chosen_otherwise() {
    assert_eq!(Settings::default().haptics, "light");
}

#[test]
fn the_screen_stays_on_for_a_while_when_the_speakers_are_looked_for() {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    assert!(app.connecting_shown());
    assert_eq!(app.shade(299.0), Shade::Lit);
    assert_eq!(app.shade(301.0), Shade::Dark, "they may be out of reach");
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    assert_eq!(app.shade(3600.0), Shade::Dark, "the sleep timer again once they are found");
}

#[test]
fn a_player_that_joins_wifi_says_connecting_then_searching_and_nothing_twice() {
    use crate::wifi::Wifi;
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    assert_eq!(app.connecting_words().0, "Searching for your Sonos devices...", "a host with no Wi-Fi of its own");
    app.expect_wifi();
    assert_eq!(app.connecting_words().0, app.t(Key::Connecting), "before the radio has said anything");
    app.set_wifi(Wifi::default());
    assert_eq!(app.connecting_words().0, app.t(Key::Connecting));
    app.set_wifi(Wifi { connected: Some("Harbor House".into()), ..Default::default() });
    assert_eq!(app.connecting_words().0, "Searching for your Sonos devices...");
}

#[test]
fn this_player_stands_in_until_speakers_are_found_and_is_never_remembered_for_it() {
    // Nothing remembered: the first room.
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    app.event(Event::Online(true));
    // The backend has found nothing yet: this player's room is all there is,
    // and the wheel resting on it while the speakers are looked for does not
    // make it the room remembered.
    app.event(Event::Snapshot(Box::default()));
    assert_eq!(app.room, crate::app::LOCAL_UUID);
    app.tick(5.0);
    assert_ne!(app.settings.room, crate::app::LOCAL_UUID);
    app.event(Event::Snapshot(Box::new(sample::state())));
    let rooms = list(&app);
    let first = rooms.entries.iter().find(|e| matches!(e.action, Action::Room(_))).unwrap();
    assert_eq!(rooms.focused().map(|e| e.title.as_str()), Some(first.title.as_str()));
    assert_eq!(first.action, Action::Room(app.room.clone()));
    // A speaker remembered: that one.
    let mut app = App::new(Settings { room_name: "Study".into(), haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::default()));
    app.event(Event::Snapshot(Box::new(sample::state())));
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Study"));
}

/// The room that was chosen can be gone for a while: its speaker starts again,
/// or its system is found some seconds after the other. As in Sonora, only
/// choosing another room keeps it from coming back.
#[test]
fn the_room_that_was_chosen_is_in_hand_again_once_it_is_there() {
    const STUDY: &str = "RINCON_SAMPLE05";
    let show_grouped = |app: &mut App, study: bool, grouped: bool| {
        let mut state = sample::state();
        state.zones.retain(|z| study || z.uuid != STUDY);
        state.groups.retain(|g| study || g.coordinator != STUDY);
        for group in &mut state.groups {
            group.members.retain(|m| grouped || *m == group.coordinator);
        }
        app.event(Event::Snapshot(Box::new(state)));
        app.tick(0.1);
    };
    let show = |app: &mut App, study: bool| show_grouped(app, study, true);
    // The room in hand, where the wheel is at Home as well.
    let in_hand = |app: &App| {
        assert_eq!(list(app).focused().map(|e| e.action.clone()), Some(Action::Room(app.room.clone())));
        app.zone(&app.room).unwrap().name.clone()
    };
    // Long enough for the wheel to have come to rest, and the volume to be gone.
    let rest = |app: &mut App| {
        for _ in 0..80 {
            app.tick(0.1);
        }
    };
    let start = |room: &str| {
        let mut app = App::new(Settings { room: room.into(), haptics: "off".into(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.event(Event::Online(true));
        show(&mut app, false);
        app
    };
    let mut app = start(STUDY);
    let other = in_hand(&app);
    assert_ne!(other, "Study");
    assert_eq!(app.settings.room, STUDY, "the one in its place is not remembered");
    // Rooms are taken apart from elsewhere, so another is the first now.
    let first = |app: &App| list(app).entries.iter().find(|e| matches!(e.action, Action::Room(_))).map(|e| e.action.clone());
    assert_eq!(first(&app), Some(Action::Room(app.room.clone())));
    show_grouped(&mut app, false, false);
    assert_ne!(first(&app), Some(Action::Room(app.room.clone())));
    assert_eq!(in_hand(&app), other);
    show(&mut app, true);
    assert_eq!(in_hand(&app), "Study");
    // Whatever the keys did meanwhile in the room in its place.
    show(&mut app, false);
    assert_eq!(in_hand(&app), other);
    app.take_requests();
    keys(&mut app, &[Input::VolumeUp]);
    assert!(!posts(&mut app).is_empty());
    rest(&mut app);
    // A turn there and back that stops nowhere on the way.
    app.input(Input::WheelClockwise);
    app.input(Input::WheelCounterclockwise);
    rest(&mut app);
    // (It is the first that plays, so there is nowhere for this to go.)
    keys(&mut app, &[Input::Home]);
    assert_eq!(in_hand(&app), other);
    show(&mut app, true);
    assert_eq!(in_hand(&app), "Study");

    // A room that the wheel comes to rest on is chosen.
    let mut app = start(STUDY);
    keys(&mut app, &[Input::WheelClockwise]);
    rest(&mut app);
    let next = in_hand(&app);
    assert_ne!(next, other);
    show(&mut app, true);
    assert_eq!(in_hand(&app), next);

    // And so is the one in its place, once it is opened.
    let mut app = start(STUDY);
    keys(&mut app, &[Input::Select, Input::Back]);
    show(&mut app, true);
    assert_eq!(in_hand(&app), other);
    assert_eq!(app.settings.room_name, other);

    // This player's own room can be there later than the speakers.
    let own = crate::app::LOCAL_UUID;
    let mut app = start(own);
    assert_ne!(app.room, own);
    app.set_local_player();
    show(&mut app, true);
    in_hand(&app);
    assert_eq!(app.room, own);
}

#[test]
fn now_playing_asks_for_the_services_again_while_the_playing_ones_logo_is_missing() {
    let mut app = app();
    let mut state = sample::state();
    let room = app.room.clone();
    state.zones.iter_mut().find(|z| z.uuid == room).unwrap().transport.service_id = Some(9);
    app.event(Event::Snapshot(Box::new(state)));
    let name = app.zone(&room).unwrap().name.clone();
    focus(&mut app, &name);
    keys(&mut app, &[Input::Select]);
    let services = |app: &mut App| app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path == "/api/services" => Some(token), _ => None });
    app.tick(0.0);
    let token = services(&mut app).expect("asked for the logo");
    // The backend has not learned that service yet.
    app.event(Event::Reply { token, result: Ok(r#"{"households": [{"household": "", "in_use": [], "available": []}]}"#.into()) });
    app.tick(1.0);
    assert!(services(&mut app).is_none(), "not at once");
    app.tick(5.0);
    let token = services(&mut app).expect("asked again");
    app.event(Event::Reply { token, result: Ok(r#"{"households": [{"household": "", "in_use": [{"id": 9, "icon": "/api/services/logo/9"}], "available": []}]}"#.into()) });
    assert!(app.zone(&room).and_then(|z| app.service_logo(z)).is_some());
    app.tick(300.0);
    assert!(services(&mut app).is_none(), "found: no more asks");
}

#[test]
fn joining_a_network_before_any_speakers_are_known_asks_the_backend_to_look_now() {
    use crate::wifi::Wifi;
    let refreshes = |app: &mut App| app.take_requests().iter().filter(|r| matches!(r, Request::PostFor { path, .. } if path == "/api/refresh")).count();
    // Either order: the network first, or the backend first.
    for network_first in [true, false] {
        let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.expect_wifi();
        app.set_wifi(Wifi::default());
        if network_first {
            app.set_wifi(Wifi { connected: Some("Harbor House".into()), ..Default::default() });
            app.tick(0.1);
            assert_eq!(refreshes(&mut app), 0, "no backend to ask yet");
            app.event(Event::Online(true));
        } else {
            app.event(Event::Online(true));
            app.tick(0.1);
            assert_eq!(refreshes(&mut app), 0, "not on a network yet");
            app.set_wifi(Wifi { connected: Some("Harbor House".into()), ..Default::default() });
        }
        app.tick(0.1);
        assert_eq!(refreshes(&mut app), 1, "looked for at once");
        app.tick(5.0);
        assert_eq!(refreshes(&mut app), 0, "once");
        // With speakers known, a network joined again is left to the backend.
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.set_wifi(Wifi::default());
        app.tick(0.1);
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), ..Default::default() });
        app.tick(0.1);
        assert_eq!(refreshes(&mut app), 0);
    }
}

#[test]
fn ok_while_the_volume_shows_mutes_and_unmutes_a_room_alone() {
    let mut app = app();
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    // Without the bar, OK opens the room's menu as before.
    keys(&mut app, &[Input::VolumeUp]);
    posts(&mut app);
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/mute"), "{\"muted\":true,\"group\":false}".to_owned())]);
    assert!(matches!(app.top(), Screen::Now), "nothing opens");
    assert_eq!(app.volume(), Some((25, true)), "shown muted at once");
    assert!(app.volume_shown > 0.0, "the bar stays to show it");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/mute"), "{\"muted\":false,\"group\":false}".to_owned())]);
    // Once the bar has gone, OK is the menu again.
    app.tick(2.0);
    app.tick(2.0);
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), []);
    assert_eq!(list(&app).kind, Kind::NowMenu);
}

#[test]
fn the_wheel_turns_the_volume_while_the_bar_shows() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::NowMenu);
    let row = list(&app).drum.focus();
    keys(&mut app, &[Input::VolumeUp]);
    let (level, _) = app.volume().unwrap();
    posts(&mut app);
    keys(&mut app, &[Input::WheelClockwise, Input::WheelClockwise, Input::WheelCounterclockwise]);
    assert_eq!(app.volume().unwrap().0, level + 2);
    assert_eq!(posts(&mut app).last().unwrap().0, format!("{STUDY}/volume"));
    assert_eq!(list(&app).drum.focus(), row, "the row under the bar stays");
    // Turning keeps the bar up.
    app.tick(1.5);
    keys(&mut app, &[Input::WheelCounterclockwise]);
    app.tick(1.5);
    assert!(app.volume_shown > 0.0);
    // Louder is clockwise with the wheel inverted too.
    app.settings.invert_wheel = true;
    let (level, _) = app.volume().unwrap();
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(app.volume().unwrap().0, level + 2);
    app.settings.invert_wheel = false;
    // Once the bar has gone, the wheel is the list's again.
    app.tick(2.0);
    app.tick(2.0);
    posts(&mut app);
    keys(&mut app, &[Input::WheelClockwise]);
    assert_ne!(list(&app).drum.focus(), row);
    assert_eq!(posts(&mut app), []);
}

#[test]
fn ok_while_a_groups_volume_shows_opens_every_rooms_volume_as_in_cr300() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::VolumeDown]);
    posts(&mut app);
    assert!(app.volume_shown > 0.0);
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app).is_empty(), "nothing is muted");
    assert_eq!(list(&app).kind, Kind::Mixer);
    assert_eq!(list(&app).title, "Volume");
    assert_eq!(titles(&app), ["Group", "Gym", "Loft"]);
    assert_eq!(app.volume_shown, 0.0, "the bar is put away");
    // OK takes hold of a room, and Back lets go, then leaves the page.
    focus(&mut app, "Gym");
    keys(&mut app, &[Input::Select]);
    assert!(app.mixer_held.is_some());
    keys(&mut app, &[Input::Back]);
    assert!(app.mixer_held.is_none());
    assert_eq!(list(&app).kind, Kind::Mixer);
    keys(&mut app, &[Input::Back]);
    assert!(matches!(app.top(), Screen::Now));
    // The group is muted from the Mute row of its menu, as in CR300.
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Mute");
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert!(sent.iter().any(|(path, body)| path.ends_with("/mute") && body == "{\"muted\":true,\"group\":true}"), "{sent:?}");
}

#[test]
fn the_chime_sounds_when_the_name_rises_off_the_screen_not_before() {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    let chimes = |app: &mut App| app.take_sounds().iter().filter(|s| matches!(s, crate::sound::Sound::Boot)).count();
    assert_eq!(chimes(&mut app), 0, "not on coming on");
    // The name waits while the speakers are looked for.
    for _ in 0..30 {
        app.tick(0.1);
    }
    assert_eq!(chimes(&mut app), 0, "not while the name waits");
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    let mut heard = 0;
    for _ in 0..30 {
        app.tick(0.1);
        heard += chimes(&mut app);
    }
    assert_eq!(heard, 1, "once, as it rises");
}

#[test]
fn a_starting_streams_placeholder_is_never_shown_as_it_is() {
    use crate::model::Transport;
    let app = app();
    let starting = Transport { state: "PLAYING".into(), source: "radio".into(), media_uri: "x-rincon-mp3radio://example.com/live".into(), stream_content: "ZPSTR_BUFFERING".into(), ..Default::default() };
    assert_eq!(app.summary(&starting), "Starting...", "Sonora's words for it, with no station name yet");
    let named = Transport { container_title: "Harbor FM".into(), ..starting.clone() };
    assert_eq!(app.summary(&named), "Harbor FM", "the station's name before the placeholder");
    let song = Transport { title: "Window Seat".into(), ..named.clone() };
    assert_eq!(app.now_lines(&song)[1], "", "under a song it says nothing");
    assert_eq!(crate::now_lines::stream_text("ZPSTR_SOMETHING_NEW", &app.say()), "Something new...");
}

#[test]
fn words_only_sonora_pocket_shows_come_in_every_language() {
    for (n, _) in crate::strings::LOCALES.iter().enumerate() {
        let about = crate::strings::text(n, Key::AboutPocket);
        assert!(about.contains("Sonora Pocket"), "{about}");
        assert!(!crate::strings::text(n, Key::LocalName).is_empty());
    }
    let mut app = app();
    app.settings.locale = "de-DE".into();
    assert_eq!(app.t(Key::PowerTitle), "Sperren, ausschalten oder neu starten");
}

#[test]
fn the_search_lasts_until_home_has_a_speakers_row() {
    let mut app = App::new(Settings::default(), crate::device::TEST);
    app.skip_boot();
    // The speakers are known, their household's groups not yet read.
    let mut early = sample::state();
    early.groups.clear();
    app.event(Event::Snapshot(Box::new(early)));
    app.tick(0.1);
    assert!(app.connecting_shown(), "Home would list no speaker yet");
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.tick(0.1);
    assert!(!app.connecting());
    assert!(list(&app).entries.iter().filter(|e| matches!(&e.action, Action::Room(u) if u != crate::app::LOCAL_UUID)).count() > 0);
}

/// The reads asked for, by path.
fn gets(app: &mut App) -> Vec<String> {
    app.take_requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Get { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

#[test]
fn home_reads_the_scenes_at_the_start_and_again_when_they_change() {
    let mut app = App::new(Settings { room_name: "Study".into(), haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    assert!(!titles(&app).contains(&"Scenes"), "no row before the scenes are read");
    app.tick(0.1);
    let asked = serve(&mut app);
    assert!(asked.iter().any(|r| matches!(r, Request::Get { path, .. } if path == "/api/scenes")));
    // The scenes have a row on Home and a mark on the ring, before the
    // settings, as CR300's extras.
    assert_eq!(&titles(&app)[titles(&app).len() - 2..], ["Scenes", "Settings"]);
    let marks: Vec<String> = app.ring_view().rings[0].marks.iter().map(|m| m.key.clone()).collect();
    assert_eq!(&marks[marks.len() - 2..], ["scenes", "settings"]);
    focus(&mut app, "Scenes");
    assert_eq!(app.ring_view().shown, "scenes");
    assert!(matches!(app.ring_view().middle, crate::ring::Middle::Glyph("Sparkle", _)));
    assert_eq!(app.ring_view().level, None, "the scenes have no volume");
    // Every scene deleted elsewhere: the push reads them again, and the
    // row and the mark go.
    app.event(Event::Notice { kind: "scenes".into(), zone: String::new() });
    let asked = app.take_requests();
    assert_eq!(asked.len(), 1);
    let Request::Get { token, path } = &asked[0] else { panic!("{asked:?}") };
    assert_eq!(path, "/api/scenes");
    app.event(Event::Notice { kind: "scenes".into(), zone: String::new() });
    assert!(app.take_requests().is_empty(), "asked once at a time");
    app.event(Event::Reply { token: *token, result: Ok(r#"{"households": [], "active": {}, "scenes": []}"#.into()) });
    assert!(!titles(&app).contains(&"Scenes"));
    assert!(!app.ring_view().rings[0].marks.iter().any(|m| m.key == "scenes"));
}

#[test]
fn a_scenes_push_reads_the_open_scenes_page_again() {
    let mut app = app();
    open_scenes(&mut app);
    app.event(Event::Notice { kind: "scenes".into(), zone: String::new() });
    assert_eq!(gets(&mut app), ["/api/scenes"]);
    assert_eq!(list(&app).kind, Kind::Scenes);
}

#[test]
fn a_quiet_scene_is_asked_about_once_and_yes_ends_it() {
    let mut app = app();
    keys(&mut app, &[Input::Select]);
    app.event(Event::SceneQuiet { key: "sc2".into(), name: "Evening".into(), over: false });
    // As CR300's Confirm: the scene's name over the question, the action
    // first and on the line, then No.
    assert_eq!(list(&app).kind, Kind::SceneQuiet);
    assert_eq!(list(&app).title, "Evening");
    assert_eq!(titles(&app), ["Yes", "No"]);
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Yes"));
    let prose = app.prose(list(&app));
    assert!(prose.contains("\u{201c}Evening\u{201d} scene") && prose.contains("end Evening now?"), "{prose}");
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now), "the question goes");
    let asked = app.take_requests();
    let token = asked
        .iter()
        .find_map(|r| match r {
            Request::PostFor { token, path, .. } if path == "/api/scenes/sc2/end" => Some(*token),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the scene is ended: {asked:?}"));
    app.event(Event::Reply { token, result: Ok(r#"{"name":"Evening","set":[],"failed":[]}"#.into()) });
    assert!(app.toast.contains("Evening"), "the report is told: {}", app.toast);
    // Asked once: put away, it does not come back.
    for _ in 0..3 {
        app.tick(0.5);
    }
    assert!(matches!(app.top(), Screen::Now));
}

#[test]
fn no_or_back_leaves_a_quiet_scene_on_and_the_backend_can_take_the_question_back() {
    for leave in [Input::Select, Input::Back] {
        let mut app = app();
        app.event(Event::SceneQuiet { key: "sc2".into(), name: "Evening".into(), over: false });
        if leave == Input::Select {
            focus(&mut app, "No");
        }
        keys(&mut app, &[leave]);
        assert_eq!(list(&app).kind, Kind::Rooms);
        assert!(app.take_requests().iter().all(|r| !matches!(r, Request::PostFor { .. } | Request::Post { .. })), "nothing is ended");
        keys(&mut app, &[Input::WheelClockwise]);
        assert_eq!(list(&app).kind, Kind::Rooms, "not asked again");
    }
    // Music again in one of its rooms: the question is taken back, and
    // one about another scene is left alone.
    let mut app = app();
    app.event(Event::SceneQuiet { key: "sc2".into(), name: "Evening".into(), over: false });
    app.event(Event::SceneQuiet { key: "sc1".into(), name: String::new(), over: true });
    assert_eq!(list(&app).kind, Kind::SceneQuiet);
    app.event(Event::SceneQuiet { key: "sc2".into(), name: String::new(), over: true });
    assert_eq!(list(&app).kind, Kind::Rooms);
    app.tick(0.5);
    assert_eq!(list(&app).kind, Kind::Rooms);
}

/// Answer the read of this path with this body.
fn answer_get(app: &mut App, requests: &[Request], start: &str, body: &str) {
    let token = requests
        .iter()
        .find_map(|r| match r {
            Request::Get { token, path } if path.starts_with(start) => Some(*token),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no read of {start}: {requests:?}"));
    app.event(Event::Reply { token, result: Ok(body.into()) });
}

#[test]
fn sleep_timers_are_read_again_on_the_push_and_every_thirty_seconds() {
    let mut app = app();
    // From Settings, every room's timers.
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms & Timers");
    keys(&mut app, &[Input::Select]);
    let asked = app.take_requests();
    answer_get(&mut app, &asked, "/api/sleep", r#"{"items": []}"#);
    answer_get(&mut app, &asked, &format!("{STUDY}/sleep"), r#"{"remaining": ""}"#);
    assert!(titles(&app).iter().any(|t| t.ends_with("(Off)")), "{:?}", titles(&app));
    // A timer set from another controller: the speaker says so, and the
    // page reads every timer again.
    app.event(Event::Notice { kind: "sleep".into(), zone: "RINCON_SAMPLE05".into() });
    let asked = app.take_requests();
    answer_get(&mut app, &asked, "/api/sleep", r#"{"items": [{"zone": "RINCON_SAMPLE05", "remaining": "0:14:30"}]}"#);
    answer_get(&mut app, &asked, &format!("{STUDY}/sleep"), r#"{"remaining": "0:14:30"}"#);
    assert!(titles(&app).iter().any(|t| t.contains("14:30")), "{:?}", titles(&app));
    // Read again every thirty seconds while the page shows.
    assert!(app.wake_in().is_some_and(|w| w <= 30.0));
    for _ in 0..29 {
        app.tick(1.0);
    }
    assert!(gets(&mut app).is_empty(), "not before the thirty seconds");
    app.tick(1.0);
    let paths = gets(&mut app);
    assert!(paths.contains(&"/api/sleep".to_owned()) && paths.contains(&format!("{STUDY}/sleep")), "{paths:?}");
    // Home shows no timer: the push asks for nothing there.
    let mut app = self::app();
    app.event(Event::Notice { kind: "sleep".into(), zone: "RINCON_SAMPLE05".into() });
    assert!(app.take_requests().is_empty());
}

#[test]
fn now_playings_menu_reads_the_rooms_sleep_timer_as_it_opens() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::NowMenu);
    let asked = app.take_requests();
    answer_get(&mut app, &asked, &format!("{STUDY}/sleep"), r#"{"remaining": "0:05:00"}"#);
    let row = list(&app).entries.iter().find(|e| e.title == "Alarms & Timers").expect("the row");
    assert_eq!(row.value, "5:00");
}

#[test]
fn a_services_push_reads_the_services_again() {
    let mut app = app();
    open_music(&mut app);
    app.event(Event::Notice { kind: "services".into(), zone: String::new() });
    assert_eq!(gets(&mut app), ["/api/services"]);
    // The page of the services in use is fetched again where it is open.
    let mut app = self::app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    for title in ["Manage Music Sources", "Manage Music Services", "My Services"] {
        focus(&mut app, title);
        keys(&mut app, &[Input::Select]);
        serve(&mut app);
    }
    assert!(matches!(list(&app).kind, Kind::MyServices(_)));
    app.event(Event::Notice { kind: "services".into(), zone: String::new() });
    assert!(gets(&mut app).iter().any(|p| p == "/api/services"));
}

#[test]
fn library_and_speaker_update_pushes_read_again_what_has_been_read() {
    let mut app = app();
    // Nothing read yet: nothing asked.
    app.event(Event::Notice { kind: "library".into(), zone: String::new() });
    app.event(Event::Notice { kind: "softwareUpdate".into(), zone: String::new() });
    assert!(app.take_requests().is_empty());
    // Music reads the system's library and its updates.
    open_music(&mut app);
    app.event(Event::Notice { kind: "library".into(), zone: String::new() });
    let paths = gets(&mut app);
    assert_eq!(paths.len(), 1);
    assert!(paths[0].starts_with("/api/library?zone="), "{paths:?}");
    app.event(Event::Notice { kind: "softwareUpdate".into(), zone: String::new() });
    let paths = gets(&mut app);
    assert!(!paths.is_empty() && paths.iter().all(|p| p.ends_with("/software-update")), "{paths:?}");
}

#[test]
fn a_turning_page_leaves_the_ground_alone() {
    let mut app = app();
    let mut fonts = Fonts::new();
    let mut frame = DrawList::default();
    // The ground is the one gradient over the whole screen. A second, from
    // the page fading out, would wash out the style's picture: a flash.
    let grounds = |list: &DrawList| list.cmds.iter().filter(|c| matches!(c, crate::draw::Cmd::Gradient { rect, .. } if rect.w >= 480.0 && rect.h >= 360.0)).count();
    app.draw(&mut frame, &mut fonts);
    assert_eq!(grounds(&frame), 1);
    let still = frame.cmds.len();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    for _ in 0..4 {
        app.draw(&mut frame, &mut fonts);
        assert_eq!(grounds(&frame), 1);
        app.tick(1.0 / 60.0);
    }
    assert!(app.ghost.borrow().is_some() && frame.cmds.len() > still, "both pages are there");
}

/// Every arc in the frame, with the light laid under it: where each is
/// across, and how much of the light shows.
fn lit_arcs(app: &App, fonts: &mut Fonts) -> Vec<(f32, Option<(f32, f32)>)> {
    let mut frame = DrawList::default();
    app.draw(&mut frame, fonts);
    (0..frame.cmds.len())
        .filter_map(|i| {
            let (x, ..) = crate::drum::arc_of(&frame.cmds[i])?;
            let light = i.checked_sub(1).and_then(|b| match frame.cmds[b] {
                crate::draw::Cmd::Image { rect, id: crate::motion::GLINT_ID, alpha, .. } => Some((rect.x, alpha)),
                _ => None,
            });
            Some((x, light))
        })
        .collect()
}

#[test]
fn the_light_on_an_arc_goes_wherever_the_arc_does() {
    let mut app = app();
    app.settings.style = crate::style::index_of("shoreline").unwrap();
    let mut fonts = Fonts::new();
    for _ in 0..4 {
        lit_arcs(&app, &mut fonts);
        app.tick(0.5);
    }
    let home = lit_arcs(&app, &mut fonts);
    assert!(matches!(home[..], [(_, Some(_))]), "one arc, with its light: {home:?}");
    // Now Playing's menu: its arc slides in from the screen's edge, and the
    // light is on it all the way, and still there at rest.
    keys(&mut app, &[Input::Select]);
    for _ in 0..4 {
        app.tick(0.5);
    }
    assert!(matches!(app.top(), Screen::Now));
    app.input(Input::Select);
    let (mut places, mut lit) = (Vec::new(), 0);
    for _ in 0..60 {
        for (x, light) in lit_arcs(&app, &mut fonts) {
            if places.last() != Some(&x) {
                places.push(x);
            }
            if let Some((at, _)) = light {
                assert!((at - x - app.glint().unwrap().0.0).abs() < 0.01, "the light at {at}, the arc at {x}");
                lit += 1;
            }
        }
        app.tick(1.0 / 60.0);
    }
    assert!(places.len() > 5, "the arc slides: {places:?}");
    assert!(lit > 40, "lit in {lit} frames");
    let rest = lit_arcs(&app, &mut fonts);
    assert!(rest.iter().all(|(_, light)| light.is_some_and(|(_, shown)| shown > 0.9)), "{rest:?}");
    // And from a list to Home and back, where it has no reason to go out.
    keys(&mut app, &[Input::Home]);
    focus(&mut app, "Settings");
    for _ in 0..40 {
        lit_arcs(&app, &mut fonts);
        app.tick(1.0 / 60.0);
    }
    for (key, goes) in [(Input::Select, -1.0), (Input::Back, 1.0)] {
        let (mut last, mut way) = (lit_arcs(&app, &mut fonts)[0].0, 0);
        app.input(key);
        for _ in 0..40 {
            let arcs = lit_arcs(&app, &mut fonts);
            let [(x, Some((at, shown)))] = arcs[..] else { panic!("{arcs:?}") };
            assert!((at - x - app.glint().unwrap().0.0).abs() < 0.01 && shown > 0.9, "{arcs:?}");
            assert!((x - last) * goes >= 0.0, "{last}, then {x}");
            way += (x != last) as usize;
            last = x;
            app.tick(1.0 / 60.0);
        }
        assert!(way > 15, "{way}");
    }
    assert_eq!(lit_arcs(&app, &mut fonts)[0].0, home[0].0);
}

#[test]
fn a_still_style_has_no_light_on_its_arc() {
    let mut app = app();
    app.settings.style = crate::style::index_of("basic-black").unwrap();
    app.tick(0.5);
    assert!(lit_arcs(&app, &mut Fonts::new()).iter().all(|(_, light)| light.is_none()));
}

#[test]
fn light_type_over_a_picture_lighter_than_others_stands_in_a_shade() {
    use crate::draw::Cmd;
    let mut fonts = Fonts::new();
    let mut drawn = |style: &str, inputs: &[Input]| {
        let mut app = app();
        app.settings.style = crate::style::index_of(style).unwrap();
        app.refresh(|_| false);
        keys(&mut app, inputs);
        for _ in 0..4 {
            app.tick(0.5);
        }
        let mut frame = DrawList::default();
        app.draw(&mut frame, &mut fonts);
        frame.cmds
    };
    let is_shade = |cmd: &Cmd| matches!(cmd, Cmd::Glyph { key, .. } if key.shade > 0);
    assert!(!drawn("first-snow", &[]).iter().any(is_shade));
    // A list's page has a pane of glass, and Now Playing none.
    for (inputs, which, reach) in [(&[][..], 1, 7), (&[Input::Select][..], 2, 20)] {
        let cmds = drawn("low-orbit", inputs);
        let (mut light, mut dark) = (0, 0);
        for (at, cmd) in cmds.iter().enumerate().filter(|(_, cmd)| !is_shade(cmd)) {
            let Cmd::Glyph { x, y, key, color } = *cmd else { continue };
            // All of a run's are under all of its letters.
            let before = cmds[..at].iter().rev().skip_while(|cmd| matches!(cmd, Cmd::Glyph { .. }) && !is_shade(cmd)).take_while(|cmd| is_shade(cmd));
            let mut shades = before.filter(|cmd| matches!(cmd, Cmd::Glyph { x: left, y: top, key: of, .. } if (left + reach, top + reach) == (x, y) && *of == crate::text::GlyphKey { shade: which, ..key }));
            if crate::style::luminance(color) >= 0.18 {
                assert!(shades.next().is_some(), "{cmd:?} has none");
                light += 1;
            } else {
                assert!(shades.next().is_none(), "{cmd:?} has one");
                dark += 1;
            }
        }
        assert!(light > 40, "{light} letters");
        assert!(which == 1 || dark > 0, "a tag with dark letters");
    }
}

#[test]
fn a_style_in_motion_goes_on_from_the_one_before() {
    let mut app = app();
    let mut wear = |name: &str| {
        app.settings.style = crate::style::index_of(name).unwrap();
        app.refresh(|_| false);
        app.tick(0.0);
        let from = app.motion.as_ref().map(|m| m.clock());
        for _ in 0..20 {
            app.tick(0.25);
        }
        (from, app.motion.as_ref().map(|m| m.clock()))
    };
    let (_, left) = wear("shoreline");
    let (from, _) = wear("first-snow");
    assert!(left.unwrap() > 61.0);
    assert_eq!(from, left);
    // After a style that stands still, it starts over, as Sonora's does.
    assert_eq!(wear("basic-black"), (None, None));
    assert_eq!(wear("shoreline").0, Some(60.0));
}

#[test]
fn a_rating_icon_is_a_stencil_in_the_styles_colors() {
    use crate::color::Color;
    use crate::image::Image;
    // White on black where it is drawn, clear about it, off to one side.
    let mut rgba = vec![0u8; 8 * 6 * 4];
    for (x, y, a) in [(2usize, 1usize, 255u8), (3, 1, 128), (2, 2, 255), (3, 2, 255), (2, 3, 255)] {
        rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[255, 255, 255, a]);
    }
    let cut = crate::app::stencil(&Image { w: 8, h: 6, rgba }, Color::rgb(0x102030), 0).unwrap();
    assert_eq!((cut.w, cut.h), (3, 3));
    assert!(cut.rgba.chunks_exact(4).all(|p| p[..3] == [0x10, 0x20, 0x30]));
    assert_eq!(cut.rgba.chunks_exact(4).map(|p| p[3]).collect::<Vec<_>>(), [255, 128, 0, 255, 255, 0, 255, 0, 0]);
    // One with nothing clear: what is not its ground.
    let mut rgba = [0u8, 0, 0, 255].repeat(16);
    rgba[5 * 4..5 * 4 + 3].copy_from_slice(&[255, 255, 255]);
    let cut = crate::app::stencil(&Image { w: 4, h: 4, rgba }, Color::WHITE, 3).unwrap();
    // No smaller than its other state, and in the middle.
    assert_eq!((cut.w, cut.h, cut.rgba[4 * 4 + 3], cut.rgba[3]), (3, 3, 255, 0));
}

#[test]
fn a_reaction_is_cr300s_own_drawing_filled_once_it_is_given() {
    use crate::row_glyph::{find, reaction, LIST};
    let at = |name: &str| find(name, LIST).unwrap();
    assert_eq!(reaction("https://example.com/THUMBSUP_UNSELECTED_dark.png"), Some((at("ThumbUp"), false)));
    assert_eq!(reaction("https://example.com/thumbsdown_selected.svg?x=1"), Some((at("ThumbDownGiven"), true)));
    assert_eq!(reaction("https://example.com/HEART_SELECTED.png"), Some((at("HeartGiven"), true)));
    // A line drawing that filling would hide keeps its shape.
    assert_eq!(reaction("https://example.com/PROHIBITED_SELECTED.png"), Some((at("Prohibit"), true)));
    assert_eq!(reaction("https://example.com/love.png"), None, "the service's own picture then");
    assert_eq!(reaction("https://example.com/STARLIGHT.png"), None);
}
