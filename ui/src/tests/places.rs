// SPDX-License-Identifier: AGPL-3.0-only

//! Where the wheel is as the page under it changes by itself, and where Back
//! held at Home puts it.

use super::*;
use crate::model::State;

/// The household with these rooms led by the first of them, and every other
/// room as the sample has it.
fn grouped(rooms: &[&str]) -> State {
    let mut state = sample::state();
    let rooms: Vec<String> = rooms.iter().map(|n| format!("RINCON_SAMPLE0{n}")).collect();
    for group in &mut state.groups {
        group.members.retain(|m| !rooms.contains(m));
        if group.coordinator == rooms[0] {
            group.members.clone_from(&rooms);
        }
    }
    state.groups.retain(|g| !g.members.is_empty() && g.members.contains(&g.coordinator));
    if !state.groups.iter().any(|g| g.coordinator == rooms[0]) {
        state.groups.push(crate::model::Group { id: "g9".into(), household: "Sonos_SAMPLE".into(), coordinator: rooms[0].clone(), members: rooms.clone(), ..Default::default() });
    }
    for zone in &mut state.zones {
        let group = state.groups.iter().find(|g| g.members.contains(&zone.uuid));
        zone.is_coordinator = group.is_none_or(|g| g.coordinator == zone.uuid);
        zone.group_members = group.map_or_else(|| vec![zone.uuid.clone()], |g| g.members.clone());
    }
    state
}

/// The speakers' word of the household, and time for a room the wheel rests
/// on to be taken in hand.
fn told(app: &mut App, state: State) {
    app.event(Event::Snapshot(Box::new(state)));
    for _ in 0..30 {
        app.tick(1.0 / 30.0);
    }
}

/// The row the wheel is on, and the room in hand.
fn at_home(app: &App) -> (String, String) {
    (list(app).focused().map(|e| e.title.clone()).unwrap_or_default(), app.controlled().map(|z| z.name.clone()).unwrap_or_default())
}

fn both(name: &str) -> (String, String) {
    (name.to_owned(), name.to_owned())
}

#[test]
fn a_room_stays_in_hand_as_others_are_grouped() {
    let mut app = app();
    focus(&mut app, "Porch");
    assert_eq!(at_home(&app), both("Porch"));
    // Den joins Gym, above it in the list, and leaves it again.
    told(&mut app, grouped(&["2", "3", "8"]));
    assert_eq!(titles(&app), ["Gym + Den + Loft", "Garage", "Hall", "Porch", "Studio", "Study", "", "Settings"]);
    assert_eq!(at_home(&app), both("Porch"));
    told(&mut app, sample::state());
    assert_eq!(at_home(&app), both("Porch"));
    // So it does where the wheel is on the settings.
    focus(&mut app, "Settings");
    told(&mut app, grouped(&["2", "3", "8"]));
    assert_eq!(at_home(&app), ("Settings".into(), "Study".into()), "the last room passed on the way");
}

#[test]
fn the_wheel_goes_with_its_room_into_a_group_and_out_of_it() {
    let mut app = app();
    focus(&mut app, "Porch");
    told(&mut app, grouped(&["2", "3", "4"]));
    assert_eq!(at_home(&app), ("Gym + Loft + Porch".into(), "Gym".into()));
    told(&mut app, sample::state());
    assert_eq!(at_home(&app), both("Porch"), "in hand again once it is on its own");
}

#[test]
fn the_wheel_goes_with_the_music_as_the_lead_leaves_its_group() {
    let mut app = app();
    focus(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Group Rooms");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Gym");
    keys(&mut app, &[Input::Select]);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE02/delegate".to_owned(), r#"{"heir":"RINCON_SAMPLE03"}"#.to_owned())]);
    // Home again before the speakers have done it, and after.
    keys(&mut app, &[Input::Home]);
    assert!(app.ring_shown());
    told(&mut app, sample::state());
    assert_eq!(at_home(&app), ("Gym + Loft".into(), "Gym".into()));
    told(&mut app, grouped(&["3"]));
    assert_eq!(titles(&app)[..5], ["Den", "Garage", "Gym", "Hall", "Loft"]);
    assert_eq!(at_home(&app), both("Loft"));
}

#[test]
fn a_menu_stays_on_its_row_as_others_come_and_go() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Mute");
    app.settings_mut().alarm_clock_off = vec!["7".into()];
    let mut zone = app.controlled().unwrap().clone();
    let rows = titles(&app).len();
    // An alarm begins, and its rows come in at the top.
    zone.transport.alarm_running = true;
    zone.transport.alarm_id = "7".into();
    app.event(Event::Zone(Box::new(zone.clone())));
    assert!(titles(&app).len() > rows);
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Mute"));
    // It ends just as the room is muted: the row is its own opposite now.
    zone.transport.alarm_running = false;
    zone.muted = true;
    app.event(Event::Zone(Box::new(zone)));
    assert_eq!(titles(&app).len(), rows);
    assert_eq!(list(&app).focused().map(|e| e.title.as_str()), Some("Unmute"));
}

#[test]
fn a_row_that_waits_gives_way_to_what_came() {
    use crate::list::{Entry, ListScreen};
    let row = |title: &str| Entry::new(title, Action::Open(Kind::Settings, title.into()));
    let mut list = ListScreen::new(1, Kind::Settings, String::new());
    let on = |list: &ListScreen| list.focused().map(|e| e.title.clone()).unwrap_or_default();
    list.renew(vec![Entry::waits("Loading")]);
    assert_eq!(on(&list), "Loading");
    list.renew(vec![Entry::head("Five"), row("Oak"), row("Elm"), Entry::waits("Loading")]);
    assert_eq!(on(&list), "Oak");
    list.turn(2);
    assert_eq!(on(&list), "Loading");
    // More has come above, and below, where it was waited for.
    list.renew(vec![Entry::head("Three"), row("Fir"), Entry::head("Five"), row("Oak"), row("Elm"), Entry::head("Nine"), row("Ash"), Entry::waits("Loading")]);
    assert_eq!(on(&list), "Ash");
    // The row goes, then all that was there.
    list.renew(vec![Entry::head("Three"), row("Fir"), Entry::head("Five"), row("Oak"), row("Elm")]);
    assert_eq!(on(&list), "Elm", "the last one left");
    list.turn(-1);
    list.renew(vec![row("Fir"), row("Elm")]);
    assert_eq!(on(&list), "Elm", "the next one");
    list.renew(vec![row("Yew"), row("Box"), row("Bay")]);
    assert_eq!(on(&list), "Box");
    list.renew(Vec::new());
    assert_eq!(on(&list), "");
}

/// The household with these rooms playing, and no others.
fn playing(names: &[&str]) -> State {
    let mut state = sample::state();
    for zone in &mut state.zones {
        let plays = names.contains(&zone.name.as_str());
        zone.transport.state = if plays { "PLAYING" } else { "PAUSED_PLAYBACK" }.into();
        zone.transport.is_playing = plays;
    }
    state
}

#[test]
fn back_held_at_home_goes_to_the_first_room_that_plays() {
    let mut app = app();
    let house = || playing(&["Hall", "Studio"]);
    told(&mut app, house());
    for from in ["Settings", "Studio", "Study", "Den", "Gym + Loft"] {
        focus(&mut app, from);
        (app.take_sounds(), app.take_requests());
        app.input(Input::Home);
        assert_eq!(at_home(&app), both("Hall"), "from {from}, and in hand at once");
        assert!(app.ring_shown());
        assert_eq!(app.take_sounds(), [crate::sound::Sound::Key]);
        assert!(posts(&mut app).is_empty(), "no speaker hears of it");
        // The speakers' next word leaves it there.
        told(&mut app, house());
        assert_eq!(at_home(&app), both("Hall"));
    }
    // Groups come first in the list.
    told(&mut app, playing(&["Gym", "Loft", "Hall"]));
    keys(&mut app, &[Input::Home]);
    assert_eq!(at_home(&app), ("Gym + Loft".into(), "Gym".into()));
    // A room chosen so is the one to come back to.
    assert_eq!(app.settings().room_name, "Gym");
}

#[test]
fn with_two_rings_the_first_room_that_plays_is_the_lists_first_too() {
    let mut app = ring_app(true);
    assert_eq!(&titles(&app)[..3], ["S1", "Porch", "Garage"]);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Home]);
    assert_eq!(at_home(&app), both("Porch"));
}

#[test]
fn back_held_at_home_does_nothing_where_there_is_no_room_to_go_to() {
    let mut silent = playing(&["Hall"]);
    let hall = silent.zones.iter_mut().find(|z| z.name == "Hall").unwrap();
    (hall.transport.source, hall.transport.tv_signal) = ("tv".into(), Some(false));
    // None plays, a soundbar has the TV on without a sound, or the wheel is on
    // the first that plays already.
    for (house, rows) in [(playing(&[]), ["Porch", "Settings"]), (silent, ["Porch", "Settings"]), (playing(&["Porch", "Study"]), ["Porch"; 2])] {
        for row in rows {
            let mut app = app();
            app.settings.haptics = "strong".into();
            told(&mut app, house.clone());
            focus(&mut app, row);
            let before = at_home(&app);
            (app.take_sounds(), app.take_host_actions(), app.take_requests());
            keys(&mut app, &[Input::Home]);
            assert_eq!(at_home(&app), before);
            assert!(app.ring_shown(), "no page opens");
            assert!(app.take_sounds().is_empty() && app.take_host_actions().is_empty() && app.take_requests().is_empty(), "neither heard nor felt");
        }
    }
}

#[test]
fn back_held_on_a_page_goes_home_and_leaves_the_wheel_where_it_is() {
    let mut app = app();
    told(&mut app, playing(&["Hall"]));
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select, Input::Home]);
    assert!(app.ring_shown());
    assert_eq!(at_home(&app).0, "Settings");
    keys(&mut app, &[Input::Home]);
    assert_eq!(at_home(&app), both("Hall"));
}

#[test]
fn the_volume_bar_goes_as_back_held_at_home_moves_the_wheel() {
    let mut app = app();
    told(&mut app, playing(&["Hall"]));
    focus(&mut app, "Porch");
    keys(&mut app, &[Input::VolumeUp, Input::Home]);
    assert_eq!(at_home(&app), both("Hall"));
    assert!(posts(&mut app).iter().all(|(path, _)| path.contains("SAMPLE04")), "the Porch's volume");
    keys(&mut app, &[Input::WheelClockwise]);
    assert_eq!(at_home(&app).0, "Porch", "the wheel turns the list again");
    assert!(posts(&mut app).is_empty(), "and not the volume of the room it came to");
}
