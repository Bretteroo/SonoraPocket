// SPDX-License-Identifier: AGPL-3.0-only

//! What happens while the speakers can't be reached: after the player wakes,
//! and with Wi-Fi gone in use.

use super::*;
use crate::app::{LOCAL_UUID, LocalOut};
use crate::list::How;
use crate::model::{Failure, Item, State};
use crate::wifi::{self, Wifi};

const NOBODY: [Key; 0] = [];

/// On its network, or off it, as seen after the look of this number.
fn on(look: u32) -> Wifi {
    Wifi { connected: Some("Harbor House".into()), signal: 3, look, ..Default::default() }
}

fn off(look: u32) -> Wifi {
    Wifi { look, ..Default::default() }
}

fn pass(app: &mut App, seconds: f32) {
    for _ in 0..(seconds * 20.0).round().max(1.0) as u32 {
        app.tick(0.05);
    }
}

/// Everything asked for is answered, until nothing more is.
fn settle(app: &mut App) {
    for quiet in 0..40 {
        if take_all(app).is_empty() && quiet > 3 {
            break;
        }
        app.tick(0.05);
    }
}

/// What has been asked for, each answered as speakers in good order would.
fn take_all(app: &mut App) -> Vec<Request> {
    let requests = serve(app);
    for request in &requests {
        match request {
            Request::Post { path, body } => app.event(Event::Answered { path: path.clone(), body: body.clone(), taken: true }),
            Request::PostFor { token, path, .. } => read_answer(app, *token, path),
            _ => {}
        }
    }
    requests
}

fn on_wifi() -> App {
    let mut app = app();
    app.set_wifi(on(0));
    pass(&mut app, 0.5);
    settle(&mut app);
    app.take_wifi_requests();
    app.take_sounds();
    app
}

/// Press a key, as the player does: the time that goes by comes after it.
fn press(app: &mut App, key: Input) {
    app.input(key);
    app.tick(0.02);
}

/// To a row by its title, without resting on the ones on the way: each room
/// the wheel rests on is taken in hand.
fn straight_to(app: &mut App, title: &str) {
    assert!(app.focus_named(title), "no row {title} in {:?}", titles(app));
    pass(app, 0.6);
}

/// What the words over the page say, if they are up.
fn said(app: &App) -> &[Key] {
    if app.reach_shown() { app.reach_said().1 } else { &NOBODY }
}

/// The number of the look at Wi-Fi the app has asked for.
fn looked(app: &mut App) -> u32 {
    let number = |r| match r {
        wifi::Request::Look(number) => Some(number),
        _ => None,
    };
    app.take_wifi_requests().into_iter().filter_map(number).last().expect("a look is asked for")
}

/// Off to sleep and awake again: the number of the look asked for.
fn wake(app: &mut App) -> u32 {
    app.woke();
    looked(app)
}

/// The room asked to say how it stands, and the token of that. Nothing else
/// goes out with it.
fn asked_room(app: &mut App) -> (u64, String) {
    let sent = app.take_requests();
    match sent.as_slice() {
        [Request::PostFor { token, path, .. }] if path.ends_with("/refresh") => (*token, path.trim_end_matches("/refresh").to_owned()),
        other => panic!("one room is asked, not {other:?}"),
    }
}

/// A room of the household as its speaker says it is now.
fn room(uuid: &str, change: impl Fn(&mut serde_json::Value)) -> String {
    let state: serde_json::Value = serde_json::from_str(sample::STATE).unwrap();
    let mut zone = state["zones"].as_array().unwrap().iter().find(|z| z["uuid"] == uuid).unwrap().clone();
    change(&mut zone);
    zone.to_string()
}

fn silent(app: &mut App, token: Option<u64>, path: &str) {
    let failure = Failure { token, ..Failure::answer(path, 504, r#"{"error": "speaker_silent", "message": "timed out"}"#) };
    let words = failure.message.clone();
    app.event(Event::Failed(failure));
    if let Some(token) = token {
        app.event(Event::Reply { token, result: Err(words) });
    }
}

/// Answers the question that ends the wait.
fn answer(app: &mut App) {
    pass(app, 0.1);
    let (token, path) = asked_room(app);
    app.event(Event::Reply { token, result: Ok(room(path.trim_start_matches("/api/zones/"), |_| {})) });
    pass(app, 0.5);
}

/// The answer to the question how a room stands, if that is what was asked.
fn read_answer(app: &mut App, token: u64, path: &str) {
    let Some(uuid) = path.strip_prefix("/api/zones/").and_then(|p| p.strip_suffix("/refresh")) else { return };
    let known = sample::STATE.contains(uuid);
    if !known {
        app.event(Event::Failed(Failure { token: Some(token), status: 404, ..Default::default() }));
    }
    app.event(Event::Reply { token, result: if known { Ok(room(uuid, |_| {})) } else { Err("HTTP 404".into()) } });
}

/// Whether a request changes something of the speakers.
fn commands(request: &Request) -> bool {
    match request {
        Request::Post { path, .. } | Request::PostFor { path, .. } | Request::Put { path, .. } | Request::PutFor { path, .. } | Request::Delete { path } | Request::DeleteFor { path, .. } => {
            !(path.starts_with("/api/doom") || path.starts_with("/api/stream") || path.ends_with("/refresh"))
        }
        Request::Get { .. } | Request::Art { .. } | Request::Lyrics { .. } => false,
    }
}

#[test]
fn after_a_wake_no_key_goes_out_until_the_room_in_hand_has_answered() {
    let mut app = on_wifi();
    let look = wake(&mut app);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    assert_eq!(app.reach_said().0, 1.0, "the first frame has it whole");
    // What was seen before the sleep, and comes late, is no news.
    app.set_wifi(on(look - 1));
    pass(&mut app, 0.5);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    for key in [Input::PlayPause, Input::Next, Input::VolumeUp, Input::WheelClockwise, Input::Select, Input::PlayPauseHeld] {
        app.input(key);
        app.tick(0.05);
    }
    assert!(app.take_requests().is_empty());
    assert!(app.take_sounds().is_empty(), "a key that does nothing is silent");
    assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::Rooms));

    // On the network again: the room is read from its speaker, before
    // anything else is asked.
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let (token, path) = asked_room(&mut app);
    assert_eq!(path, STUDY);
    assert_eq!(said(&app), [Key::ReconnectingWifi], "an answer that is quick changes no words");
    pass(&mut app, 0.6);
    assert_eq!(said(&app), [Key::ReconnectingSpeakers]);
    app.input(Input::VolumeUp);
    assert!(app.take_requests().is_empty(), "nor is it asked twice");

    // It was turned down from elsewhere: the next step goes on from there.
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE05", |z| {
        z["volume"] = 9.into();
        z["group_volume"] = 9.into();
    })) });
    app.tick(0.05);
    assert_eq!(said(&app), NOBODY);
    pass(&mut app, 0.3);
    assert_eq!(app.reach_said().0, 0.0, "and is gone");
    settle(&mut app);
    keys(&mut app, &[Input::VolumeUp]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/volume"), "{\"level\":11}".to_owned())]);
}

#[test]
fn the_wait_says_how_to_go_on_and_then_offers_the_networks() {
    let mut app = on_wifi();
    let look = wake(&mut app);
    app.set_wifi(off(look));
    pass(&mut app, 6.0);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    app.input(Input::Select);
    assert!(app.take_wifi_requests().is_empty(), "OK is not offered yet");
    pass(&mut app, 1.5);
    assert_eq!(said(&app), [Key::ReconnectingWifi, Key::WithoutWifi]);
    app.set_wifi(Wifi { needed: true, ..off(look) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), [Key::ReconnectingWifi, Key::OtherNetworkWords, Key::WithoutWifi]);

    // The networks, with nothing over them, and back to the wait from there.
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Wifi);
    assert_eq!(said(&app), NOBODY);
    keys(&mut app, &[Input::Back]);
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);
    // Once one is joined they go by themselves.
    keys(&mut app, &[Input::Select]);
    app.set_wifi(on(look));
    pass(&mut app, 0.5);
    assert_eq!(list(&app).kind, Kind::Rooms);
    assert_eq!(said(&app), [Key::ReconnectingSpeakers]);

    // A player that knows no network has one to choose at once.
    let look = wake(&mut app);
    app.set_wifi(Wifi { needed: true, fresh: true, ..off(look) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), [Key::NotConnected, Key::ChooseNetworkWords, Key::WithoutWifi]);
}

#[test]
fn back_puts_the_words_away_and_a_press_for_a_speaker_brings_them_up() {
    let mut app = on_wifi();
    let look = wake(&mut app);
    app.set_wifi(off(look));
    keys(&mut app, &[Input::Back]);
    assert_eq!(said(&app), NOBODY);
    assert_eq!(list(&app).kind, Kind::Rooms);
    // Rooms can be opened, and what they last played seen.
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    assert_eq!(said(&app), NOBODY);
    for key in [Input::PlayPause, Input::Next, Input::VolumeUp, Input::PlayPauseHeld] {
        press(&mut app, key);
        assert_eq!(said(&app), [Key::ReconnectingWifi], "{key:?}");
        assert!(app.volume_shown <= 0.0, "no level is shown that was not set");
        keys(&mut app, &[Input::Back]);
        assert_eq!(said(&app), NOBODY);
        assert!(matches!(app.top(), Screen::Now), "Back is only for the words");
    }
    assert!(!app.zone("RINCON_SAMPLE05").unwrap().muted, "nothing was muted on the screen alone");
    assert!(app.take_requests().is_empty());

    // A page that has to be read says so as well, and is read once it can be.
    keys(&mut app, &[Input::Home]);
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Favorites);
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);
    app.set_wifi(on(look));
    answer(&mut app);
    assert_eq!(said(&app), NOBODY);
    assert!(serve(&mut app).iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/favorites"))));
    app.tick(0.05);
    assert!(!titles(&app).is_empty());
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/transport/pause"), String::new())]);
}

#[test]
fn wi_fi_gone_in_use_is_said_only_once_it_lasts() {
    let mut app = on_wifi();
    // From one access point to the next.
    app.set_wifi(off(0));
    pass(&mut app, 1.0);
    assert_eq!(said(&app), NOBODY);
    app.set_wifi(on(0));
    pass(&mut app, 0.2);
    assert!(app.take_requests().iter().all(|r| !matches!(r, Request::PostFor { .. })), "nothing is old after that");
    settle(&mut app);
    // A press in that time is held back, and says so.
    app.set_wifi(off(0));
    pass(&mut app, 0.2);
    press(&mut app, Input::PlayPause);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    assert!(app.take_requests().is_empty());
    app.set_wifi(on(0));
    answer(&mut app);
    assert_eq!(said(&app), NOBODY);
    settle(&mut app);
    // Without one, after a while.
    app.set_wifi(off(0));
    pass(&mut app, 2.0);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    app.set_wifi(on(0));
    answer(&mut app);
    assert_eq!(said(&app), NOBODY);
}

#[test]
fn an_address_will_do_while_the_radio_is_still_busy_joining() {
    let mut app = on_wifi();
    assert_eq!(app.address_every(), None, "the radio has said which network it is");
    let look = wake(&mut app);
    app.set_wifi(off(look));
    assert_eq!(app.address_every(), Some(0.1));
    app.set_address(false);
    pass(&mut app, 2.0);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    app.set_address(true);
    answer(&mut app);
    assert_eq!(said(&app), NOBODY);
    settle(&mut app);
    // What the radio said before it knew comes late, and changes nothing.
    app.set_wifi(Wifi { scanning: true, ..off(look) });
    pass(&mut app, 3.0);
    press(&mut app, Input::VolumeUp);
    assert_eq!(posts(&mut app).len(), 1);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    assert_eq!((said(&app), app.address_every()), (NOBODY.as_slice(), None));
    // Off again, the address from before says nothing of that.
    app.set_wifi(off(look));
    pass(&mut app, 0.1);
    press(&mut app, Input::VolumeUp);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    // Nor does it bring back a network the owner has just forgotten.
    app.set_address(true);
    answer(&mut app);
    app.set_wifi(on(look));
    straight_to(&mut app, "Settings");
    app.act(Action::ForgetNetwork("Harbor House".into()), Kind::Wifi);
    app.set_address(true);
    pass(&mut app, 0.1);
    assert!(app.address_every().is_some());
}

#[test]
fn pages_about_the_player_itself_stay_in_sight() {
    let mut app = on_wifi();
    app.set_local_player();
    app.set_tuner();
    settle(&mut app);
    straight_to(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    let look = wake(&mut app);
    app.set_wifi(off(look));
    pass(&mut app, 3.0);
    assert_eq!(said(&app), NOBODY, "Settings");
    focus(&mut app, "Controller Settings");
    keys(&mut app, &[Input::Select]);
    assert_eq!(said(&app), NOBODY, "Controller Settings");
    // On the way back out of them it is there.
    keys(&mut app, &[Input::Home]);
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);
    // The power key's menu is over it.
    keys(&mut app, &[Input::PowerHeld]);
    assert_eq!(list(&app).kind, Kind::PowerMenu);
    assert_eq!(said(&app), NOBODY);
    keys(&mut app, &[Input::Back]);
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);
    // Locked, the lock is all there is.
    app.locked = true;
    app.input(Input::Back);
    assert_eq!(said(&app), NOBODY);
    app.locked = false;
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);

    // This player's own room needs no speaker.
    keys(&mut app, &[Input::Back]);
    let own = app.zone(LOCAL_UUID).unwrap().name.clone();
    straight_to(&mut app, &own);
    keys(&mut app, &[Input::Select, Input::VolumeUp]);
    assert_eq!(said(&app), NOBODY);
    assert!(app.volume_shown > 0.0);
    let look = wake(&mut app);
    app.set_wifi(off(look));
    pass(&mut app, 3.0);
    assert_eq!(said(&app), NOBODY, "with this player's own room in hand");
    // But a track of a service does: it is waited for, and then plays.
    let live = Item { title: "Harbor Live".into(), uri: "x-rincon-mp3radio://example.invalid/live".into(), ..Default::default() };
    app.act(Action::Play(Box::new(live), How::Now), Kind::Rooms);
    pass(&mut app, 0.1);
    assert_eq!(said(&app)[0], Key::ReconnectingWifi);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/stream?uri="))));
}

#[test]
fn what_this_player_plays_itself_can_be_paused_while_it_waits() {
    let mut app = on_wifi();
    app.set_local_player();
    settle(&mut app);
    let own = app.zone(LOCAL_UUID).unwrap().name.clone();
    straight_to(&mut app, &own);
    let live = Item { title: "Harbor Live".into(), uri: "x-rincon-mp3radio://example.invalid/live".into(), ..Default::default() };
    app.act(Action::Play(Box::new(live), How::Now), Kind::Rooms);
    pass(&mut app, 0.1);
    let asked = |app: &mut App| {
        app.take_requests().iter().find_map(|r| match r {
            Request::Get { token, path } if path.starts_with("/api/stream?uri=") => Some(*token),
            _ => None,
        })
    };
    let state = |app: &App| app.zone(LOCAL_UUID).unwrap().transport.state.clone();
    let token = asked(&mut app).unwrap();
    app.event(Event::Reply { token, result: Ok(r#"{"url":"/live","track":{"title":"Harbor Live"}}"#.into()) });
    app.local_progress(30.0, 0.0, true);
    assert_eq!(state(&app), "PLAYING");
    // What was fetched of it is heard with Wi-Fi gone, and nothing is said.
    app.set_wifi(off(0));
    pass(&mut app, 4.0);
    assert_eq!(said(&app), NOBODY);
    app.local_dry(1.5, true, false);
    pass(&mut app, 0.5);
    let waits = |app: &App| assert_eq!((said(app)[0], state(app).as_str()), (Key::ReconnectingWifi, "TRANSITIONING"));
    waits(&app);
    // The other keys go nowhere.
    let (depth, was) = (app.stack.len(), app.room.clone());
    for key in [Input::WheelClockwise, Input::VolumeUp] {
        press(&mut app, key);
    }
    assert_eq!((app.stack.len(), &app.room, app.volume_shown), (depth, &was, 0.0));
    waits(&app);
    // Paused, the room waits for nothing, and nothing begins once Wi-Fi is
    // back.
    let paused = |app: &mut App| {
        press(app, Input::PlayPause);
        pass(app, 0.5);
        assert_eq!((said(app), state(app).as_str()), (&NOBODY[..], "PAUSED_PLAYBACK"));
    };
    paused(&mut app);
    press(&mut app, Input::PlayPause);
    pass(&mut app, 0.5);
    waits(&app);
    paused(&mut app);
    app.take_local_out();
    app.set_wifi(on(0));
    pass(&mut app, 0.5);
    let token = asked(&mut app).expect("it is fetched for the next Play");
    app.event(Event::Reply { token, result: Ok(r#"{"url":"/live","track":{"title":"Harbor Live"}}"#.into()) });
    assert_eq!(state(&app), "PAUSED_PLAYBACK");
    assert_eq!(app.take_local_out().last(), Some(&LocalOut::Pause));
}

#[test]
fn a_room_that_gives_no_answer_is_asked_again_and_let_be_in_the_end() {
    let mut app = on_wifi();
    let look = wake(&mut app);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let mut asked = 0;
    for _ in 0..200 {
        for request in app.take_requests() {
            if let Request::PostFor { token, path, .. } = request {
                asked += 1;
                silent(&mut app, Some(token), &path);
            }
        }
        if said(&app).is_empty() {
            break;
        }
        app.tick(0.1);
    }
    assert!((12..25).contains(&asked), "asked {asked} times in ten seconds");
    assert_eq!(said(&app), NOBODY);
    assert!(app.toast.is_empty(), "the wait said enough");
    // It is not asked for again by itself.
    for _ in 0..50 {
        assert!(!serve(&mut app).iter().any(|r| matches!(r, Request::PostFor { .. })));
        app.tick(0.1);
    }

    // One that never answers at all is waited for no longer.
    let look = wake(&mut app);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let (token, _) = asked_room(&mut app);
    pass(&mut app, 9.0);
    assert_eq!(said(&app), [Key::ReconnectingSpeakers]);
    pass(&mut app, 1.5);
    assert_eq!(said(&app), NOBODY);
    // Its answer is good whenever it comes.
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE05", |z| z["volume"] = 31.into())) });
    assert_eq!(app.zone("RINCON_SAMPLE05").unwrap().volume, 31);

    // A backend that knows no such question is as good as one that has
    // answered it.
    let look = wake(&mut app);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let (token, path) = asked_room(&mut app);
    app.event(Event::Failed(Failure { token: Some(token), ..Failure::answer(&path, 404, r#"{"detail": "Not Found"}"#) }));
    app.event(Event::Reply { token, result: Err("Not Found".into()) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), NOBODY);
    assert!(app.toast.is_empty());
}

#[test]
fn another_room_taken_in_hand_soon_after_is_read_as_well() {
    let mut app = on_wifi();
    let look = wake(&mut app);
    app.set_wifi(on(look));
    answer(&mut app);
    settle(&mut app);
    straight_to(&mut app, "Hall");
    press(&mut app, Input::Select);
    let sent = app.take_requests();
    let read = sent.iter().find_map(|r| match r {
        Request::PostFor { token, path, .. } if path == "/api/zones/RINCON_SAMPLE01/refresh" => Some(*token),
        _ => None,
    });
    let read = read.expect("the Hall is read");
    press(&mut app, Input::PlayPause);
    assert_eq!(said(&app), [Key::ReconnectingSpeakers], "or a press waits for it");
    app.event(Event::Reply { token: read, result: Ok(room("RINCON_SAMPLE01", |z| z["transport"]["state"] = "STOPPED".into())) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), NOBODY);
    settle(&mut app);
    // Later on the events have told of every room.
    pass(&mut app, 12.0);
    keys(&mut app, &[Input::Home]);
    straight_to(&mut app, "Porch");
    keys(&mut app, &[Input::Select]);
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::PostFor { .. })));
}

/// Awake again at Home, with the room in hand read and the words gone.
fn back_home() -> App {
    let mut app = on_wifi();
    let look = wake(&mut app);
    app.set_wifi(on(look));
    answer(&mut app);
    settle(&mut app);
    assert_eq!(said(&app), NOBODY);
    app
}

#[test]
fn the_page_stays_once_it_is_back() {
    // The wheel comes to rest on a room that is slow to answer.
    let mut app = back_home();
    straight_to(&mut app, "Hall");
    let (token, path) = asked_room(&mut app);
    assert_eq!(path, "/api/zones/RINCON_SAMPLE01");
    for _ in 0..60 {
        pass(&mut app, 0.05);
        assert_eq!(said(&app), NOBODY, "the words do not come back for that");
    }
    // Only a press for it brings them, and does nothing else.
    press(&mut app, Input::VolumeUp);
    assert_eq!(said(&app), [Key::ReconnectingSpeakers]);
    assert!(!app.take_requests().iter().any(commands));
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE01", |_| {})) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), NOBODY);
    press(&mut app, Input::VolumeUp);
    pass(&mut app, 0.5);
    assert!(app.take_requests().iter().any(commands), "the next one goes out");
}

#[test]
fn a_household_that_comes_in_otherwise_leaves_the_page_there() {
    // The room in hand has another to lead it now, or is gone.
    for gone in [false, true] {
        let mut app = back_home();
        let hand = app.room.clone();
        let mut state: serde_json::Value = serde_json::from_str(sample::STATE).unwrap();
        if gone {
            state["zones"].as_array_mut().unwrap().retain(|z| z["uuid"] != hand.as_str());
            state["groups"].as_array_mut().unwrap().retain(|g| g["coordinator"] != hand.as_str());
        } else {
            state["groups"].as_array_mut().unwrap().rotate_left(1);
        }
        app.event(Event::Snapshot(Box::new(serde_json::from_value(state).unwrap())));
        for _ in 0..60 {
            pass(&mut app, 0.05);
            assert_eq!(said(&app), NOBODY, "gone: {gone}, in hand: {}", app.room);
        }
    }
}

#[test]
fn pages_are_read_while_a_room_is() {
    // A room slow to answer, and a page opened in it meanwhile.
    let mut app = back_home();
    straight_to(&mut app, "Hall");
    asked_room(&mut app);
    for row in ["Music", "Sonos Favorites"] {
        press(&mut app, Input::Select);
        straight_to(&mut app, row);
    }
    app.take_requests();
    press(&mut app, Input::Select);
    pass(&mut app, 0.1);
    assert_eq!(said(&app), NOBODY);
    assert!(app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/favorites"))), "it does not wait for the room");
}

#[test]
fn a_grouped_room_is_read_with_the_one_that_leads_it() {
    let mut app = on_wifi();
    // The Loft, which plays what the Gym leads.
    straight_to(&mut app, "Gym + Loft");
    keys(&mut app, &[Input::Select]);
    app.room = "RINCON_SAMPLE03".into();
    let look = wake(&mut app);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let (token, path) = asked_room(&mut app);
    assert_eq!(path, "/api/zones/RINCON_SAMPLE03");
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE03", |_| {})) });
    pass(&mut app, 0.1);
    assert!(!said(&app).is_empty(), "what plays is the Gym's to say");
    let (token, path) = asked_room(&mut app);
    assert_eq!(path, "/api/zones/RINCON_SAMPLE02");
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE02", |z| z["transport"]["state"] = "STOPPED".into())) });
    pass(&mut app, 0.1);
    assert_eq!(said(&app), NOBODY);
    assert_eq!(app.controlled().unwrap().transport.state, "STOPPED");
}

#[test]
fn levels_are_as_the_speakers_have_them_before_they_can_be_changed() {
    // A group's volumes, one of them in hand, as the player goes to sleep.
    let mut app = hold_row("Loft");
    app.set_wifi(on(0));
    pass(&mut app, 0.1);
    settle(&mut app);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!((posts(&mut app).len(), mixer_level(&app, "Loft")), (1, 26));
    // Its answer never came.
    let look = wake(&mut app);
    app.set_wifi(on(look));
    let mut read = Vec::new();
    for _ in 0..10 {
        app.tick(0.05);
        if said(&app).is_empty() {
            break;
        }
        turn(&mut app, Input::WheelClockwise);
        for request in app.take_requests() {
            assert!(!commands(&request), "{request:?}");
            if let Request::PostFor { token, path, .. } = request {
                let uuid = path.trim_start_matches("/api/zones/").trim_end_matches("/refresh").to_owned();
                app.event(Event::Reply { token, result: Ok(room(&uuid, |z| z["volume"] = 12.into())) });
                read.push(uuid);
            }
        }
    }
    assert_eq!(read, ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "each room of the group");
    app.take_requests();
    assert_eq!(mixer_level(&app, "Loft"), 12);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!(posts(&mut app), [("/api/zones/RINCON_SAMPLE03/volume".to_owned(), "{\"level\":14}".to_owned())]);
}

#[test]
fn a_slider_left_open_shows_the_speakers_value_and_forgets_what_was_not_sent() {
    let mut app = on_wifi();
    keys(&mut app, &[Input::Select, Input::Menu]);
    focus(&mut app, "Volume");
    app.input(Input::Select);
    app.tick(0.05);
    let value = |app: &App| match app.top() {
        Screen::Slider(s) => s.value,
        _ => panic!("a slider is in front"),
    };
    assert_eq!(value(&app), 23);
    settle(&mut app);
    app.input(Input::WheelClockwise);
    assert_eq!(value(&app), 25);
    // To sleep before the wheel had rested, and turned down since.
    let look = wake(&mut app);
    app.set_wifi(on(look));
    pass(&mut app, 0.1);
    let (token, _) = asked_room(&mut app);
    app.event(Event::Reply { token, result: Ok(room("RINCON_SAMPLE05", |z| z["volume"] = 9.into())) });
    pass(&mut app, 1.0);
    assert_eq!(value(&app), 9);
    assert_eq!(posts(&mut app), []);
    // Wi-Fi that is gone for no more than a moment costs nothing.
    app.input(Input::WheelClockwise);
    app.set_wifi(off(look));
    pass(&mut app, 0.8);
    assert_eq!(posts(&mut app), []);
    app.set_wifi(on(look));
    pass(&mut app, 0.2);
    assert_eq!(posts(&mut app), [(format!("{STUDY}/volume"), "{\"level\":11}".to_owned())]);
}

#[test]
fn a_page_keeps_its_place_and_one_that_failed_is_read_again() {
    let mut app = on_wifi();
    open_music(&mut app);
    focus(&mut app, "Sonos Favorites");
    app.input(Input::Select);
    app.tick(0.05);
    let token = asked_token(&app.take_requests());
    // Its read went the way of the network.
    app.event(Event::Failed(Failure { token: Some(token), ..Failure::answer("/api/favorites", 504, r#"{"error": "speaker_silent"}"#) }));
    app.event(Event::Reply { token, result: Err("no answer".into()) });
    app.tick(0.05);
    assert!(list(&app).failed);
    let look = wake(&mut app);
    app.set_wifi(on(look));
    answer(&mut app);
    settle(&mut app);
    assert!(!list(&app).failed && titles(&app).len() > 1);
    // Read once, it is not read again, and the wheel stays where it was.
    keys(&mut app, &[Input::WheelClockwise]);
    let at = list(&app).drum.focus();
    let look = wake(&mut app);
    app.set_wifi(on(look));
    answer(&mut app);
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/favorites"))));
    assert_eq!(list(&app).drum.focus(), at);
}

#[test]
fn a_command_that_gets_no_answer_as_wi_fi_goes_is_put_down_to_that() {
    let mut app = on_wifi();
    keys(&mut app, &[Input::PlayPause]);
    app.take_requests();
    // The radio has not noticed yet: it is asked.
    silent(&mut app, None, &format!("{STUDY}/transport/pause"));
    let look = looked(&mut app);
    app.tick(0.05);
    assert!(app.toast.is_empty());
    app.set_wifi(off(look));
    app.tick(0.05);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    assert!(app.toast.is_empty());
    app.set_wifi(on(look));
    answer(&mut app);
    settle(&mut app);
    // On the network, it is the speaker.
    silent(&mut app, None, &format!("{STUDY}/transport/pause"));
    let look = looked(&mut app);
    app.set_wifi(on(look));
    assert!(app.toast.contains("Study"), "{:?}", app.toast);
    // A host that does not look holds the notice up for no more than a moment.
    app.toast.clear();
    silent(&mut app, None, &format!("{STUDY}/transport/pause"));
    pass(&mut app, 1.0);
    assert!(app.toast.is_empty());
    pass(&mut app, 1.5);
    assert!(app.toast.contains("Study"));
}

#[test]
fn what_the_system_says_of_the_address_is_there_before_the_radio_has_answered() {
    let mut app = on_wifi();
    keys(&mut app, &[Input::PlayPause]);
    app.take_requests();
    silent(&mut app, None, &format!("{STUDY}/transport/pause"));
    let look = looked(&mut app);
    app.set_looked(look, false);
    app.tick(0.05);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    // The radio still says what it was asked before that.
    app.set_wifi(Wifi { signal: 2, ..on(look - 1) });
    pass(&mut app, 3.0);
    assert_eq!(said(&app), [Key::ReconnectingWifi]);
    assert_eq!(app.address_every(), Some(0.1));
    // It has an address again, and the radio comes round to it later.
    app.set_address(true);
    answer(&mut app);
    settle(&mut app);
    assert_eq!(said(&app), NOBODY);
    app.set_wifi(on(look));
    pass(&mut app, 1.0);
    assert_eq!(said(&app), NOBODY);
    assert!(app.toast.is_empty());
    // With an address, it is the speaker.
    silent(&mut app, None, &format!("{STUDY}/transport/pause"));
    let look = looked(&mut app);
    app.set_looked(look, true);
    assert!(app.toast.contains("Study"), "{:?}", app.toast);
}

#[test]
fn a_player_that_sees_to_no_wi_fi_is_left_alone() {
    let mut app = app();
    app.woke();
    app.tick(0.05);
    assert_eq!(said(&app), NOBODY);
    assert!(app.take_wifi_requests().is_empty());
    keys(&mut app, &[Input::PlayPause]);
    assert_eq!(posts(&mut app).len(), 1);
}

#[test]
fn the_words_fit_in_every_language() {
    for locale in 0..crate::strings::LOCALES.len() {
        let mut app = App::new(Settings { locale: crate::strings::LOCALES[locale].to_owned(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.set_wifi(on(0));
        let look = wake(&mut app);
        app.set_wifi(Wifi { needed: true, ..off(look) });
        pass(&mut app, 0.1);
        let mut fonts = Fonts::new();
        for key in [Key::ReconnectingWifi, Key::ReconnectingSpeakers, Key::NotConnected] {
            let head = crate::text::TextStyle { size: 16.0, weight: 300, color: crate::color::Color::WHITE };
            assert!(fonts.width(app.t(key), head) <= 440.0, "{}", app.t(key));
            assert!(key == Key::NotConnected || app.t(key).ends_with("..."), "its dots move: {}", app.t(key));
        }
        for key in [Key::OtherNetworkWords, Key::ChooseNetworkWords, Key::WithoutWifi] {
            let hint = crate::text::TextStyle { size: 15.0, weight: 400, color: crate::color::Color::WHITE };
            let whole: String = fonts.wrap(app.t(key), hint, 400.0, 2).concat().split_whitespace().collect();
            assert_eq!(whole, app.t(key).split_whitespace().collect::<String>(), "two lines hold it");
        }
        app.draw(&mut DrawList::default(), &mut fonts);
    }
}

/// Walks through the whole app, in which every fourth key is pressed with the
/// network gone: whatever page it is on, it must not reach a speaker, and must
/// not change what the screen says of one. `WALKS=60` takes more of them, on
/// four cores, and prints the pages they came to.
#[test]
fn no_key_reaches_a_speaker_that_is_out_of_reach() {
    let asked: Option<u64> = std::env::var("WALKS").ok().and_then(|n| n.parse().ok());
    let walks = asked.unwrap_or(4);
    let next = std::sync::atomic::AtomicU64::new(0);
    let some = || {
        let (mut held, mut seen) = (0, std::collections::BTreeSet::new());
        loop {
            let walk = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if walk >= walks {
                return (held, seen);
            }
            held += walk_about(walk, if asked.is_some() { 400 } else { 150 }, &mut seen);
        }
    };
    let found: Vec<_> = std::thread::scope(|on| (0..4).map(|_| on.spawn(some)).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect());
    let held: u32 = found.iter().map(|(held, _)| held).sum();
    assert!(held > 0);
    if asked.is_some() {
        let seen: std::collections::BTreeSet<_> = found.into_iter().flat_map(|(_, seen)| seen).collect();
        println!("{held} presses held back, on {} pages: {seen:?}", seen.len());
    }
}

/// One such walk. Gives how many presses brought the words up, and adds the
/// pages it came to.
fn walk_about(walk: u64, steps: u32, seen: &mut std::collections::BTreeSet<String>) -> u32 {
    let mut dice = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(walk + 1);
    let mut roll = |sides: u64| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice >> 32) % sides
    };
    let mut app = on_wifi();
    if walk % 2 == 1 {
        app.set_local_player();
        app.set_tuner();
    }
    if walk % 3 == 2 {
        app.event(Event::Snapshot(Box::new(two_systems())));
    }
    let (mut look, mut held) = (0, 0);
    for step in 0..steps {
        let key = match roll(40) {
            0..=13 => Input::Select,
            14..=23 => Input::WheelClockwise,
            24..=27 => Input::WheelCounterclockwise,
            28..=31 => Input::Back,
            32 => Input::Home,
            33 | 34 => Input::VolumeUp,
            35 => Input::VolumeDown,
            36 => Input::PlayPause,
            37 => Input::Next,
            38 => Input::PlayPauseHeld,
            _ => Input::Menu,
        };
        // Some way down a list, not only its first rows.
        if key == Input::WheelClockwise {
            for _ in 0..roll(9) {
                app.input(key);
                app.tick(0.02);
            }
        }
        let page = match app.top() {
            Screen::List(l) => format!("{:?}", l.kind).split(['(', ' ', '{']).next().unwrap_or("").to_owned(),
            Screen::Entry(e) => format!("Entry {:?}", e.purpose),
            Screen::Slider(_) => "Slider".into(),
            Screen::Picker(_) => "Picker".into(),
            Screen::Now => "Now".into(),
            Screen::Clock => "Clock".into(),
            Screen::Game => "Game".into(),
        };
        // (`ListScreen::waiting` and `explains` go by this.)
        if let Screen::List(l) = app.top() {
            assert!(!l.kind.fetched() || l.entries.iter().all(|e| !e.waits && e.say.is_empty()), "{page} is read from the backend, and has a row of the app's own");
        }
        if roll(4) > 0 {
            app.input(key);
            take_all(&mut app);
            app.tick(0.05);
            take_all(&mut app);
            app.tick(0.3);
            continue;
        }
        let what = format!("walk {walk}, step {step}: {key:?} on {page}");
        seen.insert(page);
        settle(&mut app);
        // The words are put away, or not up yet.
        if roll(2) == 0 {
            look = wake(&mut app);
            app.set_wifi(off(look));
            if app.reach_shown() {
                app.input(Input::Back);
            }
        } else {
            app.set_wifi(off(look));
            app.tick(0.05);
        }
        let before = levels(&app.state);
        app.input(key);
        assert_eq!(levels(&app.state), before, "{what} changed the screen alone");
        app.tick(0.05);
        held += app.reach_shown() as u32;
        let sent = app.take_requests();
        assert!(!sent.iter().any(commands), "{what} sent {sent:?}");
        // The address may be known before the radio says anything.
        let early = roll(2) == 0;
        if early {
            app.set_address(true);
        } else {
            app.set_wifi(on(look));
        }
        for quiet in 0..40 {
            if early && quiet == 3 {
                app.set_wifi(on(look));
            }
            app.tick(0.1);
            let sent = take_all(&mut app);
            if sent.is_empty() && quiet > 4 && !app.reach_shown() {
                break;
            }
            let late: Vec<&Request> = sent.iter().filter(|r| commands(r)).collect();
            // The end of a scene's test has to reach the speakers some time.
            assert!(late.iter().all(|r| matches!(r, Request::PostFor { path, .. } if path == "/api/scenes/try/end")), "{what} sent after the wait {late:?}");
        }
        assert!(!app.reach_shown(), "{what}: the words went");
    }
    held
}

/// What the screen says of each room that a key might change by itself.
fn levels(state: &State) -> Vec<(String, i32, i32, bool, bool, String)> {
    let mut rooms: Vec<_> = state.zones.iter().filter(|z| z.uuid != LOCAL_UUID).map(|z| (z.uuid.clone(), z.volume, z.group_volume, z.muted, z.group_muted, z.transport.state.clone())).collect();
    rooms.sort();
    rooms
}

#[test]
fn what_waits_behind_a_change_is_not_sent_late() {
    use super::playlist_edit::{choose, editing, page, sent};
    let reply = |app: &mut App, token, body: String| app.event(Event::Reply { token, result: Ok(body) });
    let mut app = on_wifi();
    editing(&mut app, &["tide", "reef", "cove", "dune", "moss"]);
    sent(&mut app);
    choose(&mut app, 4, "Move Up");
    let first = sent(&mut app).change("move-track 5 to 4");
    choose(&mut app, 0, "Remove Song");
    sent(&mut app).nothing();
    // The player sleeps, and the first is answered for as it wakes.
    let look = wake(&mut app);
    reply(&mut app, first, "{}".into());
    assert_eq!((app.toast.as_str(), titles(&app)[0]), (app.t(Key::NoticeNetwork), "tide"));
    app.set_wifi(on(look));
    let mut reads = 0;
    for _ in 0..80 {
        app.tick(0.1);
        for request in app.take_requests() {
            match request {
                Request::PostFor { token, path, .. } if path.ends_with("/refresh") => read_answer(&mut app, token, &path),
                Request::Get { token, path } if path.starts_with("/api/browse?object_id=SQ") => {
                    reads += 1;
                    reply(&mut app, token, page(&["tide", "reef", "cove", "moss", "dune"], 0));
                }
                Request::Get { .. } | Request::Art { .. } => {}
                late => panic!("{late:?}"),
            }
        }
    }
    assert_eq!((reads, titles(&app)[..5].to_vec()), (1, vec!["tide", "reef", "cove", "moss", "dune"]));
}
