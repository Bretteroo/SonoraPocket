// SPDX-License-Identifier: AGPL-3.0-only

//! What is said when the player itself is asked to play what it can't, and
//! the way from there to a sign-in, where one may help.

use super::*;

/// The made-up household with the player's own room in hand and the music
/// services read. `accounts` are what the speakers have with Tidewater
/// Music.
pub(super) fn this_device(accounts: &[&str]) -> App {
    let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.take_requests();
    no_scenes(&mut app);
    let local = list(&app).entries.iter().find(|e| e.action == Action::Room(crate::app::LOCAL_UUID.into())).map(|e| e.title.clone()).unwrap();
    focus(&mut app, &local);
    keys(&mut app, &[Input::Select]);
    let in_use: Vec<_> = accounts.iter().map(|id| serde_json::json!({ "id": 9, "name": "Tidewater Music", "auth": "AppLink", "account_id": id, "on_system": true })).collect();
    app.services = serde_json::json!([{ "household": "Sonos_SAMPLE", "generation": "S2", "in_use": in_use, "available": [{ "id": 9, "name": "Tidewater Music", "auth": "AppLink" }] }]);
    app
}

/// The menu of a song of Tidewater Music's with this address.
fn song_menu(app: &mut App, uri: &str) {
    app.take_requests();
    app.take_local_out();
    app.act(Action::Open(Kind::Service { sid: 9, item: "songs".into() }, "Songs".into()), Kind::Music);
    let token = asked_token(&app.take_requests());
    let songs = serde_json::json!({ "items": [{ "id": "t1", "title": "High Tide", "uri": uri, "item_type": "track", "can_play": true }], "total": 1 });
    app.event(Event::Reply { token, result: Ok(songs.to_string()) });
    focus(app, "High Tide");
    keys(app, &[Input::Select]);
}

/// Play such a song, and give the backend's answer to it.
fn play(app: &mut App, uri: &str, answer: &str) {
    song_menu(app, uri);
    focus(app, "Play Now");
    keys(app, &[Input::Select]);
    assert_eq!(app.toast, "Playing High Tide");
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/stream?uri=") => Some(token), _ => None }).expect("the backend is asked for it");
    app.event(Event::Reply { token, result: Ok(answer.to_owned()) });
}

const NEEDS_LINK: &str = r#"{"url": "", "reason": "needs-link", "service": "Tidewater Music"}"#;

#[test]
fn a_service_that_wants_a_sign_in_here_leads_to_it() {
    // The account is the one the music came from; one the speakers don't
    // have is passed over for the one they do.
    for (held, uri, account) in [
        (&["3", "7"][..], "x-sonos-http:song%3a1.mp4?sid=9&flags=8224&sn=7", "7"),
        (&["3"][..], "x-sonos-http:song%3a1.mp4?sid=9&flags=8224&sn=7", "3"),
        (&["3"][..], "x-sonos-http:song%3a1.mp4?sid=9&flags=8224", "3"),
    ] {
        let mut app = this_device(held);
        play(&mut app, uri, NEEDS_LINK);
        assert_eq!(list(&app).title, "This device can't play that");
        let words = app.prose(list(&app));
        assert!(words.starts_with("To play Tidewater Music here, this device needs its own sign-in"), "{words}");
        assert_eq!(titles(&app), ["Set up Tidewater Music", "OK"]);
        assert!(app.take_local_out().is_empty(), "nothing plays");
        assert!(app.toast_left <= 0.0, "nor is it said to");
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::ServiceLink("Sonos_SAMPLE".into(), 9, account.into(), false), "{held:?}, {uri}");
    }
}

#[test]
fn a_song_for_the_queue_asks_for_the_same_sign_in() {
    let mut app = this_device(&["3", "7"]);
    song_menu(&mut app, "x-sonos-http:song%3a1.mp4?sid=9&sn=7");
    focus(&mut app, "Add to Queue");
    keys(&mut app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { token, path, .. } if path == "/api/stream/queue" => Some(token), _ => None }).expect("a list begins");
    app.event(Event::Reply { token, result: Ok(NEEDS_LINK.to_owned()) });
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ServiceLink("Sonos_SAMPLE".into(), 9, "7".into(), false));
}

#[test]
fn done_with_the_sign_in_the_music_is_there_to_be_chosen() {
    let mut app = this_device(&["3"]);
    play(&mut app, "x-sonos-http:song%3a1.mp4?sid=9&sn=3", NEEDS_LINK);
    // Left without signing in, the page is there still.
    keys(&mut app, &[Input::Select, Input::Back]);
    assert!(matches!(list(&app).kind, Kind::LocalNeedsLink { .. }));
    keys(&mut app, &[Input::Select, Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { token, path, .. } if path == "/api/services/9/link" => Some(token), _ => None }).expect("a sign-in begins");
    app.event(Event::Reply { token, result: Ok(r#"{"linked": true, "registered": true}"#.into()) });
    assert_eq!(titles(&app), ["Done"]);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["High Tide"]);
}

#[test]
fn a_service_that_plays_only_on_speakers_offers_no_sign_in() {
    const SONG: &str = "x-sonos-http:song%3a1.mp4?sid=9&sn=3";
    fn says_so(app: &App) {
        assert_eq!(list(app).title, "This device can't play that");
        assert!(app.prose(list(app)).starts_with("Tidewater Music does not allow Sonora to stream this"), "{}", app.prose(list(app)));
        assert_eq!(titles(app), ["OK"]);
    }
    // It says so when it is asked for the song,
    let mut app = this_device(&["3"]);
    play(&mut app, SONG, r#"{"url": "", "reason": "service-refused", "service": "Tidewater Music"}"#);
    says_so(&app);
    // or when it is asked for a sign-in, which is offered only once then.
    let mut app = this_device(&["3"]);
    play(&mut app, SONG, NEEDS_LINK);
    keys(&mut app, &[Input::Select, Input::Select]);
    let link = |app: &mut App, answer: &str| {
        let token = app.take_requests().into_iter().find_map(|r| match r { Request::PostFor { token, path, .. } if path == "/api/services/9/link" => Some(token), _ => None }).expect("a sign-in begins");
        app.event(Event::Reply { token, result: Ok(answer.to_owned()) });
    };
    link(&mut app, r#"{"linked": false, "method": "app", "service": "Tidewater Music"}"#);
    says_so(&app);
    keys(&mut app, &[Input::Select]);
    assert_eq!(titles(&app), ["High Tide"], "where the music was chosen");
    play(&mut app, SONG, NEEDS_LINK);
    says_so(&app);
    // One that comes to sign in after all is offered it again.
    app.act(Action::Open(Kind::ServiceLink("Sonos_SAMPLE".into(), 9, "3".into(), false), "Tidewater Music".into()), Kind::Settings);
    keys(&mut app, &[Input::Select]);
    link(&mut app, r#"{"linked": true, "registered": true}"#);
    play(&mut app, SONG, NEEDS_LINK);
    assert_eq!(titles(&app), ["Set up Tidewater Music", "OK"]);
}

/// What this player played last is there again after a start, with its cover,
/// which only the backend can give. That starts after the app, and answers
/// before it has found the speakers.
#[test]
fn the_cover_of_what_played_last_waits_for_the_backend() {
    let last = serde_json::json!({ "home": "RINCON_SAMPLE05", "uri": "x-file-cifs://share/high-tide.mp3", "name": "High Tide", "now": { "title": "High Tide", "art": "http://192.0.2.15:1400/getaa?s=1&u=high-tide" } });
    let settings = Settings { room: crate::app::LOCAL_UUID.into(), local_last: serde_json::from_value(last).unwrap(), haptics: "off".into(), ..Default::default() };
    let mut app = App::new(settings, crate::device::TEST);
    app.skip_boot();
    app.set_local_player();
    /// What is asked for in the next few seconds, in which Home comes up.
    fn covers(app: &mut App) -> Vec<u64> {
        for _ in 0..50 {
            app.tick(0.1);
        }
        let cover = |r: Request| match r {
            Request::Art { id, path, .. } if path.contains("high-tide") => Some(id),
            _ => None,
        };
        app.take_requests().into_iter().filter_map(cover).collect()
    }
    assert!(covers(&mut app).is_empty(), "there is no backend to ask yet");
    app.event(Event::Online(true));
    app.event(Event::Snapshot(Box::default()));
    assert!(covers(&mut app).is_empty(), "nor a speaker that could have it");
    app.event(Event::Snapshot(Box::new(sample::state())));
    let asked = covers(&mut app);
    assert_eq!(asked.len(), 1);
    // The backend goes before it has given the picture, and comes back.
    app.event(Event::Art { id: asked[0], image: None });
    app.event(Event::Online(false));
    assert!(covers(&mut app).is_empty());
    app.event(Event::Online(true));
    assert_eq!(covers(&mut app), asked);
}
