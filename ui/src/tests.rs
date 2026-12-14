// SPDX-License-Identifier: AGPL-3.0-only

//! The app driven end to end: input and backend events in, requests out.

use crate::app::{App, Screen, Settings};
use crate::draw::DrawList;
use crate::drum::Mark;
use crate::gpu::Tessellator;
use crate::input::Input;
use crate::list::Kind;
use crate::model::{Event, Request, Zone};
use crate::sample;
use crate::text::Fonts;

fn app() -> App {
    let mut app = App::new(Settings { room_name: "Study".into(), ..Default::default() });
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.take_requests();
    app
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

/// Turn the wheel until the focused row has this title, then return.
fn focus(app: &mut App, title: &str) {
    for _ in 0..40 {
        if list(app).focused().is_some_and(|e| e.title == title) {
            return;
        }
        keys(app, &[Input::WheelClockwise]);
    }
    panic!("no row titled {title} in {:?}", titles(app));
}

const STUDY: &str = "/api/zones/RINCON_SAMPLE05";

#[test]
fn rooms_list_groups_and_starts_on_the_remembered_room() {
    let app = app();
    assert_eq!(titles(&app), ["Hall", "Gym + 1", "Porch", "Study", "Studio", "Garage", "Den", "Settings"]);
    let focused = list(&app).focused().unwrap();
    assert_eq!(focused.title, "Study");
    assert_eq!(focused.detail, "Window Seat \u{b7} The Low Tides");
    assert_eq!(focused.mark, Mark::Playing);
    assert_eq!(list(&app).entries[5].detail, "No Music Selected");
    assert_eq!(list(&app).entries[6].detail, "Line-in");
}

#[test]
fn before_any_state_it_says_connecting_and_draws() {
    let app = App::new(Settings::default());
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
    assert_eq!(
        posts(&mut app),
        [
            (format!("{STUDY}/volume"), "{\"level\":25}".to_owned()),
            (format!("{STUDY}/volume"), "{\"level\":27}".to_owned()),
            (format!("{STUDY}/volume"), "{\"level\":25}".to_owned()),
        ]
    );
    assert_eq!(app.volume(), Some((25, false)));
    assert!(app.volume_shown > 0.0, "the bar shows while the volume is being changed");
    // The backend's number takes over again once the keys have rested,
    // and the bar goes.
    app.tick(2.0);
    app.tick(2.0);
    assert_eq!(app.volume(), Some((23, false)));
    assert!(app.volume_shown <= 0.0);
}

#[test]
fn volume_keys_move_a_group_as_one() {
    let mut app = app();
    keys(&mut app, &[Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::Select, Input::VolumeUp]);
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
    keys(&mut app, &[Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::Select, Input::PlayPause]);
    assert_eq!(posts(&mut app)[0].0, "/api/zones/RINCON_SAMPLE01/transport/play");
}

#[test]
fn the_queue_loads_marks_the_playing_track_and_jumps() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::NowMenu);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Queue);
    assert!(list(&app).loading);
    let asked = serve(&mut app);
    assert_eq!(asked, [Request::Get { token: asked_token(&asked), path: "/api/queue/RINCON_SAMPLE05?start=0&count=100".into() }]);
    assert_eq!(titles(&app), ["Harbor Lights", "Paper Boats", "Window Seat", "Salt and Static"]);
    assert_eq!(list(&app).entries[2].mark, Mark::Playing);
    assert_eq!(list(&app).drum.focus(), 2);

    keys(&mut app, &[Input::WheelCounterclockwise, Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/seek"), "{\"track\":2}".to_owned())]);

    // A held Select offers removal.
    keys(&mut app, &[Input::Menu]);
    assert_eq!(list(&app).kind, Kind::QueueRow(2));
    focus(&mut app, "Remove");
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
    keys(&mut app, &[Input::Select, Input::Select, Input::Select]);
    serve(&mut app);
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE01".into() });
    assert!(app.take_requests().is_empty(), "another room's queue is not ours");
    app.event(Event::Notice { kind: "queue".into(), zone: "RINCON_SAMPLE05".into() });
    assert_eq!(app.take_requests().len(), 1);
}

#[test]
fn a_favorite_plays_at_once_and_a_held_select_offers_the_ways() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::Favorites);
    serve(&mut app);
    assert_eq!(titles(&app), ["Morning Coffee", "Harbor FM", "Glass Harbor"]);
    keys(&mut app, &[Input::Select]);
    let sent = posts(&mut app);
    assert_eq!(sent[0].0, format!("{STUDY}/source"));
    assert_eq!(sent[0].1, r#"{"uri":"x-sample:fav1","metadata":"<DIDL-Lite/>","title":"Morning Coffee","kind":"playlist"}"#);
    assert_eq!(app.toast, "Playing Morning Coffee");

    keys(&mut app, &[Input::Menu]);
    assert_eq!(titles(&app), ["Play Now", "Play Next", "Add to End of Queue", "Replace Queue"]);
    focus(&mut app, "Play Next");
    keys(&mut app, &[Input::Select]);
    assert!(posts(&mut app)[0].1.ends_with(r#""kind":"playlist","enqueue":true,"next":true}"#));
    assert_eq!(list(&app).kind, Kind::Favorites);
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
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
}

#[test]
fn grouping_joins_leaves_and_hands_off_the_lead() {
    let mut app = app();
    // Gym leads a group with Loft.
    keys(&mut app, &[Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::Menu]);
    assert_eq!(list(&app).kind, Kind::Grouping);
    let marks: Vec<Mark> = list(&app).entries.iter().map(|e| e.mark).collect();
    assert_eq!(marks[..4], [Mark::Unchecked, Mark::Checked, Mark::Checked, Mark::Unchecked]);

    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE01/group".to_owned(), "{\"coordinator\":\"RINCON_SAMPLE02\"}".to_owned())]);

    focus(&mut app, "Loft");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_requests(), [Request::Delete { path: "/api/zones/RINCON_SAMPLE03/group".into() }]);

    keys(&mut app, &[Input::WheelCounterclockwise, Input::Select]);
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
    assert_eq!(row.detail, "Salt and Static \u{b7} The Low Tides");
    assert_eq!(row.mark, Mark::Paused);
}

#[test]
fn settings_change_style_and_language_and_say_so_once() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select, Input::Select]);
    assert_eq!(list(&app).kind, Kind::Styles);
    keys(&mut app, &[Input::Select]);
    assert!(matches!(list(&app).kind, Kind::StyleGroup(_)));
    let kept = app.settings().style;
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    assert_ne!(app.settings().style, kept);
    assert_eq!(list(&app).kind, Kind::Settings, "keeping a style closes both pages");
    assert!(app.take_settings_changed());
    assert!(!app.take_settings_changed());

    focus(&mut app, "Language");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Deutsch");
    keys(&mut app, &[Input::Select, Input::Back]);
    assert_eq!(list(&app).title, "Einstellungen");
    keys(&mut app, &[Input::Home]);
    assert_eq!(list(&app).kind, Kind::Rooms);
}

#[test]
fn alarms_list_and_toggle() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Alarms");
    keys(&mut app, &[Input::Select]);
    serve(&mut app);
    let row = list(&app).focused().unwrap();
    assert_eq!((row.title.as_str(), row.detail.as_str(), row.value.as_str()), ("07:00", "Study \u{b7} Weekdays", "On"));
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/alarms/3".to_owned(), "{\"zone\":\"RINCON_SAMPLE05\",\"enabled\":false}".to_owned())]);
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
fn now_playing_wakes_once_a_second_and_lists_sleep() {
    let mut app = app();
    app.tick(0.1);
    keys(&mut app, &[Input::Select]);
    let wake = app.wake_in().expect("Now Playing counts seconds");
    // The menu has no playing row in it.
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
fn a_long_spin_through_a_long_list_speeds_up() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select, Input::Select]);
    let asked = app.take_requests();
    let rows: Vec<String> = (1..=100).map(|n| format!(r#"{{"id":"Q:0/{n}","title":"Track {n}","kind":"track","uri":"x-sample:{n}"}}"#)).collect();
    let body = format!(r#"{{"start":0,"returned":100,"total":100,"items":[{}]}}"#, rows.join(","));
    app.event(Event::Reply { token: asked_token(&asked), result: Ok(body) });
    let start = list(&app).drum.focus();
    for _ in 0..20 {
        app.input(Input::WheelClockwise);
        app.tick(0.03);
    }
    assert_eq!(list(&app).drum.focus() - start, 12 + 8 * 2);
    // A pause, and it is one row a detent again.
    app.tick(0.25);
    let before = list(&app).drum.focus();
    app.input(Input::WheelClockwise);
    assert_eq!(list(&app).drum.focus(), before + 1);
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

    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Time Zone");
    keys(&mut app, &[Input::Select]);
    let rows = &list(&app).entries;
    assert_eq!(rows[0].title, "Set Time from Internet");
    assert_eq!(rows[0].mark, Mark::Checked, "the speakers' zone is the default");
    assert_eq!(rows[0].detail, "(GMT-07:00)");
    assert!(rows.iter().any(|r| r.title == "(GMT+09:00) Osaka, Sapporo, Tokyo"));
    focus(&mut app, "(GMT+01:00) Brussels, Copenhagen, Madrid, Paris");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.utc_offset(), Some(120), "a zone chosen by hand keeps its summer time");
    assert!(app.take_settings_changed());
}

#[test]
fn online_updates_checks_offers_and_installs() {
    use crate::app::Update;
    use crate::list::HostAction;
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Online Updates");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::CheckUpdate]);
    assert_eq!(titles(&app), ["Version", "Loading\u{2026}"]);
    app.set_update(Update::UpToDate);
    assert_eq!(titles(&app), ["Version", "Up to date"]);
    app.set_update(Update::Available("9.9.9".into()));
    focus(&mut app, "Update");
    assert_eq!(list(&app).focused().unwrap().detail, "Version 9.9.9");
    keys(&mut app, &[Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::InstallUpdate]);
    app.set_update(Update::Working(40));
    assert_eq!(list(&app).entries[1].value, "40%");
}

mod wifi {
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
    fn with_no_connection_the_networks_show_unasked_even_before_any_speakers() {
        let mut app = App::new(Settings::default());
        app.set_wifi(Wifi { needed: true, scanning: true, ..Default::default() });
        assert_eq!(list(&app).kind, Kind::Wifi);
        assert_eq!(app.take_wifi_requests(), [Request::Scan]);
        assert_eq!(list(&app).message, "Loading\u{2026}");
        assert!(app.wants_networks());
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        assert_eq!(titles(&app), ["Harbor House", "Cafe Open", "Old Place", "Office"]);
        assert_eq!(list(&app).entries[0].value, "\u{2022}\u{2022}\u{2022}\u{2022}");
        assert!(list(&app).entries[3].dim);
        // It draws without any household.
        let mut fonts = Fonts::new();
        let mut draw = DrawList::default();
        app.draw(&mut draw, &mut fonts);
        assert!(draw.cmds.len() > 20);
    }

    #[test]
    fn a_password_is_typed_on_the_wheel_and_the_screen_leaves_once_joined() {
        let mut app = app();
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        app.take_wifi_requests();
        keys(&mut app, &[Input::Select]);
        assert!(matches!(app.top(), Screen::Entry(_)));
        // Too short to be a password: Done does nothing yet.
        keys(&mut app, &[Input::Select, Input::Select, Input::Menu]);
        assert!(matches!(app.top(), Screen::Entry(_)));
        assert!(app.take_wifi_requests().is_empty());
        // "aa" then "bbbbbb", a delete and one more, then Done from the strip.
        keys(&mut app, &[Input::WheelClockwise]);
        keys(&mut app, &[Input::Select; 7]);
        keys(&mut app, &[Input::Back]);
        keys(&mut app, &[Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::WheelCounterclockwise, Input::Select]);
        assert_eq!(app.take_wifi_requests(), [Request::Join { name: "Harbor House".into(), password: Some("aabbbbbb".into()) }]);
        assert_eq!(list(&app).kind, Kind::Wifi);

        app.set_wifi(Wifi { needed: true, networks: networks(), joining: Some("Harbor House".into()), ..Default::default() });
        assert_eq!(list(&app).entries[0].detail, "Connecting...");
        app.set_wifi(Wifi { connected: Some("Harbor House".into()), networks: networks(), ..Default::default() });
        assert_eq!(list(&app).kind, Kind::Rooms);
        assert!(!app.wants_networks());
    }

    #[test]
    fn open_and_saved_networks_join_at_once_and_a_failure_is_shown() {
        let mut app = app();
        app.set_wifi(Wifi { needed: true, networks: networks(), ..Default::default() });
        app.take_wifi_requests();
        keys(&mut app, &[Input::WheelClockwise, Input::Select, Input::WheelClockwise, Input::Select, Input::WheelClockwise, Input::Select]);
        assert_eq!(
            app.take_wifi_requests(),
            [Request::Join { name: "Cafe Open".into(), password: Some(String::new()) }, Request::Join { name: "Old Place".into(), password: None }]
        );
        app.set_wifi(Wifi { needed: true, networks: networks(), failed: Some("Old Place".into()), ..Default::default() });
        assert_eq!(list(&app).entries[2].detail, "Not connected");
        // Held Select on a saved network asks for its password again.
        keys(&mut app, &[Input::WheelCounterclockwise, Input::Menu]);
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
fn another_app_gets_a_settings_row_that_asks_first() {
    use crate::list::HostAction;
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    assert!(!titles(&app).contains(&"Reborn"));
    app.set_other_app(Some("Reborn".into()));
    focus(&mut app, "Reborn");
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["Cancel", "OK"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Settings);
    assert!(app.take_host_actions().is_empty());
    keys(&mut app, &[Input::Select, Input::WheelClockwise, Input::Select]);
    assert_eq!(app.take_host_actions(), [HostAction::SwitchApp]);
}

#[test]
fn the_playing_bars_move_while_shown_and_rest_otherwise() {
    use crate::drum::playing_bars;
    let mut app = app();
    // Rooms: the sample household has a room that plays.
    assert!(list(&app).entries.iter().any(|e| e.mark == Mark::Playing));
    let _ = app.tick(0.0);
    let wake = app.wake_in().expect("the bars ask for another frame");
    assert!(wake <= 1.0 / 12.0 + 0.001);
    let before = playing_bars(app.beat);
    let mut drawn = 0;
    for _ in 0..30 {
        drawn += app.tick(1.0 / 60.0) as u32;
    }
    // Half a second at twelve a second, not at sixty.
    assert!((5..=7).contains(&drawn), "{drawn}");
    assert_ne!(playing_bars(app.beat), before);
    assert!(playing_bars(app.beat).iter().all(|h| (0.3..=1.0).contains(h)));

    // A list with nothing playing in it leaves the player idle.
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
    assert_eq!(list(&app).kind, Kind::WifiStatus);
    assert!(app.take_wifi_requests().iter().all(|r| !matches!(r, crate::wifi::Request::Join { .. })));
    let rows: Vec<(&str, &str)> = list(&app).entries.iter().map(|e| (e.title.as_str(), e.detail.as_str())).collect();
    assert_eq!(rows, [("192.0.2.9", "IP Address"), ("02:00:00:00:00:AA", "MAC"), ("6 \u{b7} 2437 MHz", "CH"), ("-61 dBm", "RSSI"), ("72 Mbps", "TX"), ("WPA2-PSK", "KEY"), ("02:00:00:00:00:01", "BSSID")]);
}

#[test]
fn resting_on_a_style_wears_it_and_back_puts_the_kept_one_back() {
    let mut app = app();
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select, Input::Select, Input::Select]);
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
    assert_eq!(titles(&app), ["Yes", "No"], "the notice is the paragraph beside them");
    focus(&mut app, "Yes");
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

    let lines = vec![(12.0, "First line".to_owned()), (100.0, "".to_owned()), (106.0, "The line being sung".to_owned()), (130.0, "Later".to_owned())];
    app.event(Event::Reply { token, result: Ok(encode(&Answer::Timed(lines))) });
    // A line of music before the late singing, a note for the break, the credit last.
    assert_eq!(titles(&app), ["\u{266a}", "First line", "\u{266a}", "The line being sung", "Later", "Lyrics from LRCLIB"]);
    assert_eq!(list(&app).focused().unwrap().title, "The line being sung", "the line being sung is on the line");

    // A hand on the words keeps them there; a press on a line takes the song to it.
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(list(&app).focused().unwrap().title, "Later");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/seek"), "{\"position\":\"0:02:10\"}".to_owned())]);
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
