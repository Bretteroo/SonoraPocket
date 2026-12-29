// SPDX-License-Identifier: AGPL-3.0-only

//! What a page says where it has no rows: why it could not be read, that
//! there is nothing in it, or that it is waited for.

use super::*;
use crate::draw::{Cmd, Rect};
use crate::image::Arrival;
use crate::list::ListScreen;
use crate::strings::{self, Key, LOCALES};

/// The page of the made-up household's Tidewater Music, and the read of it
/// that waits for an answer.
fn open_service(app: &mut App) -> u64 {
    open_music(app);
    focus(app, "Tidewater Music");
    keys(app, &[Input::Select]);
    app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/9/browse") => Some(token), _ => None }).unwrap()
}

fn answer(app: &mut App, token: u64, body: &str) {
    app.event(Event::Reply { token, result: Ok(body.to_owned()) });
}

fn drawn(app: &App, fonts: &mut Fonts) -> Vec<Cmd> {
    let mut frame = DrawList::default();
    app.draw(&mut frame, fonts);
    frame.cmds
}

/// The part of the screen the letters drawn take up.
fn letters(cmds: &[Cmd], fonts: &Fonts) -> Option<Rect> {
    let boxes = cmds.iter().filter_map(|cmd| match cmd {
        Cmd::Glyph { x, y, key, .. } => fonts.bitmap(*key).map(|b| (*x as f32, *y as f32, *x as f32 + b.w as f32, *y as f32 + b.h as f32)),
        _ => None,
    });
    boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))).map(|(l, t, r, b)| Rect::new(l, t, r - l, b - t))
}

#[test]
fn words_in_place_of_rows_stay_inside_the_row_they_are_in() {
    let mut fonts = Fonts::new();
    let style = crate::style::ALL.iter().find(|s| s.band_line.is_some()).unwrap();
    let (w, h) = (480.0, 360.0);
    let mut tallest = 0.0f32;
    for left in [0.0, 180.0, 184.0, 244.0] {
        let mut say = |words: &str| -> usize {
            let mut list = ListScreen::new(1, Kind::Favorites, String::new());
            list.message = words.to_owned();
            let mut frame = DrawList::default();
            list.draw_from(&mut frame, &mut fonts, style, &Default::default(), |_| Arrival::Coming, left, w, h, "", "");
            // The two lines that pick the row out, and what is between them.
            let lines: Vec<Rect> = frame.cmds.iter().filter_map(|cmd| match cmd {
                Cmd::Fill { rect, .. } if rect.h == 1.0 => Some(*rect),
                _ => None,
            }).collect();
            let [top, bottom] = lines[..] else { panic!("{} lines", lines.len()) };
            let at = letters(&frame.cmds, &fonts).unwrap();
            assert!(at.y > top.y + 3.0 && at.y + at.h < bottom.y - 2.0, "{left}, {words:?}: {at:?} in {top:?} and {bottom:?}");
            assert!(at.x >= top.x + 16.0 && at.x + at.w <= w - 22.0, "{left}, {words:?}: {at:?}");
            // Nor do they touch the arc, which bends in above and below.
            let (rail, line_y, r) = frame.cmds.iter().find_map(crate::drum::arc_of).map(|(x, y, _)| (x, y, crate::drum::RAIL_R)).unwrap();
            for cmd in &frame.cmds {
                if let Cmd::Glyph { x, y, key, .. } = cmd {
                    let dy = (*y as f32 + fonts.bitmap(*key).map_or(0.0, |b| b.h as f32 / 2.0) - line_y).abs();
                    let arc = rail + r - (r * r - dy * dy).sqrt();
                    assert!(*x as f32 > arc + 15.0, "{left}, {words:?}: {x} at {y}, the arc at {arc}");
                }
            }
            // About the line, as a row is, and clear of what is above.
            assert!(((top.y + bottom.y + 1.0) / 2.0 - (62.0 + h) / 2.0).abs() < 0.51, "{left}, {words:?}: {top:?} and {bottom:?}");
            assert!(top.y > 62.0 && bottom.y < h, "{left}, {words:?}: {top:?} and {bottom:?}");
            let tall = bottom.y + 1.0 - top.y;
            tallest = tallest.max(tall);
            let more = (tall - 44.8) / 20.0;
            assert!((more - more.round()).abs() < 0.01, "{tall}");
            1 + more.round() as usize
        };
        assert_eq!(say("Nothing."), 1);
        for locale in 0..LOCALES.len() {
            for key in [Key::Empty, Key::QueueEmpty, Key::ServicesNone, Key::NoResults, Key::RefusesSonora, Key::SystemLoginRefused, Key::SilentTitle, Key::NoticeNetwork] {
                let words = strings::fill(strings::text(locale, key), &[("service", "Tidewater Music & Stories"), ("category", "Albums")]);
                say(&words);
            }
        }
        // As much of a very long one as there is room for.
        assert!(say(&"The harbor service had this to say about it. ".repeat(20)) > 9);
    }
    assert!(tallest > 200.0);
}

#[test]
fn a_page_that_failed_says_why_in_the_color_for_it() {
    let mut fonts = Fonts::new();
    for id in ["", "above-the-clouds"] {
        let mut app = app();
        if !id.is_empty() {
            app.settings.style = style_of(id);
            app.refresh(|_| false);
        }
        let style = crate::style::ALL[app.settings.style];
        assert_eq!(style.light, !id.is_empty());
        let tide = r#"{"service": {"id": 9, "name": "Tidewater Music", "ended": false}, "error": {"message": "The tide is out.", "ended": "", "from_service": true}}"#;
        let mut says_why = |app: &mut App| {
            assert_eq!((list(app).message.as_str(), list(app).failed), ("The tide is out.", true));
            (0..30).for_each(|_| { app.tick(0.1); });
            let red = drawn(app, &mut fonts).iter().filter(|cmd| matches!(cmd, Cmd::Glyph { color, .. } if *color == style.error())).count();
            assert_eq!(red, "Thetideisout.".len());
        };
        // A service whose own list can't be read may still be searched, and
        // a fault that may pass offers nothing to remove.
        let token = open_service(&mut app);
        answer(&mut app, token, tide);
        assert_eq!(titles(&app), ["Search"]);
        assert_eq!(app.prose(list(&app)), "The tide is out.");
        says_why(&mut app);
        // So may one with nothing in it, which is no failure.
        app.refresh(|k| matches!(k, Kind::Service { .. }));
        let token = asked_token(&app.take_requests());
        answer(&mut app, token, r#"{"items": [], "total": 0}"#);
        assert_eq!(titles(&app), ["Search"]);
        assert_eq!((app.prose(list(&app)).as_str(), list(&app).failed), (app.t(Key::Empty), false));
        // Further in, the words are all there is.
        app.act(Action::Open(Kind::Service { sid: 9, item: "albums".into() }, "Albums".into()), Kind::Music);
        let token = asked_token(&app.take_requests());
        answer(&mut app, token, tide);
        assert!(titles(&app).is_empty());
        says_why(&mut app);
    }
}

#[test]
fn radio_keeps_its_own_rows_and_says_why_the_rest_is_missing() {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Harbor Radio");
    keys(&mut app, &[Input::Select]);
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/254/browse") => Some(token), _ => None }).unwrap();
    answer(&mut app, token, r#"{"items": [], "error": {"message": "The tide is out."}}"#);
    let own = ["Search", "My Radio Stations", "My Radio Shows", "Local Radio"];
    assert_eq!(titles(&app), own);
    assert_eq!((app.prose(list(&app)).as_str(), list(&app).failed), ("The tide is out.", true));
    app.refresh(|k| matches!(k, Kind::Service { .. }));
    let token = asked_token(&app.take_requests());
    answer(&mut app, token, r#"{"items": [], "total": 0}"#);
    assert_eq!((titles(&app).as_slice(), app.prose(list(&app)).as_str()), (own.as_slice(), ""));
    // The way to another place comes before the stations of this one.
    focus(&mut app, "Local Radio");
    keys(&mut app, &[Input::Select]);
    let token = asked_token(&app.take_requests());
    answer(&mut app, token, r#"{"items": [{"id": "s1", "title": "Harbor FM", "uri": "x-sonosapi-stream:s1?sid=254", "item_type": "stream"}], "total": 1}"#);
    assert_eq!(titles(&app), ["Change Location", "Harbor FM"]);
}

#[test]
fn a_refusal_is_said_in_the_readers_words() {
    for (flag, key) in [("refuses_caller", Key::RefusesSonora), ("system_login_refused", Key::SystemLoginRefused)] {
        let mut app = app();
        let token = open_service(&mut app);
        app.settings.locale = "de-DE".into();
        answer(&mut app, token, &format!(r#"{{"service": {{"id": 9, "name": "Tidewater Music"}}, "error": {{"message": "In English", "from_service": true, "{flag}": true}}}}"#));
        let german = LOCALES.iter().position(|l| *l == "de-DE").unwrap();
        assert_eq!(list(&app).message, strings::fill(strings::text(german, key), &[("service", "Tidewater Music")]));
    }
}

/// What the page of a service that has closed down is answered with.
const ENDED: &str = r#"{"service": {"id": 9, "name": "Tidewater Music", "ended": true}, "error": {"message": "This service has ended. Go and remove it somewhere else.", "ended": "This service has ended.", "needs_auth": false, "from_service": true}}"#;

/// The made-up household's Tidewater Music has closed down: the speakers
/// have it still, and it can't be added.
fn close_down(app: &mut App) {
    let tidewater = |s: &serde_json::Value| s["id"] == 9;
    app.services[0]["available"].as_array_mut().unwrap().retain(|s| !tidewater(s));
    app.services[0]["in_use"].as_array_mut().unwrap().iter_mut().find(|s| tidewater(s)).unwrap()["ended"] = true.into();
}

/// Say that the services have changed, and answer with these.
fn services_change(app: &mut App, to: impl FnOnce(&mut serde_json::Value)) {
    let mut services = app.services.clone();
    to(&mut services[0]);
    app.event(Event::Notice { kind: "services".into(), zone: String::new() });
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path == "/api/services" => Some(token), _ => None }).expect("the services are read again");
    answer(app, token, &serde_json::json!({ "households": services }).to_string());
}

fn without_tidewater(system: &mut serde_json::Value) {
    for list in ["in_use", "available"] {
        system[list].as_array_mut().unwrap().retain(|s| s["id"] != 9);
    }
}

#[test]
fn a_service_that_has_ended_is_removed_from_its_own_page() {
    let mut app = app();
    let token = open_service(&mut app);
    close_down(&mut app);
    answer(&mut app, token, ENDED);
    // What happened, and a row in place of where to go about it.
    assert_eq!(titles(&app), ["Remove from Sonos"]);
    assert_eq!(app.prose(list(&app)), "This service has ended.");
    assert!(!list(&app).failed);
    let mut fonts = Fonts::new();
    (0..30).for_each(|_| { app.tick(0.1); });
    let words: Vec<Cmd> = drawn(&app, &mut fonts).into_iter().filter(|cmd| matches!(cmd, Cmd::Glyph { x, y, .. } if *y > 62 && *x < 184)).collect();
    let at = letters(&words, &fonts).unwrap();
    assert!(at.x + at.w < 176.0, "at the left of the row: {at:?}");
    // It asks first, as My Services does, and No changes nothing.
    keys(&mut app, &[Input::Select]);
    assert!(matches!(&list(&app).kind, Kind::ServiceRemove(h, 9, account) if h == "Sonos_SAMPLE" && account == "3"), "{:?}", list(&app).kind);
    assert_eq!(titles(&app), ["Sonora + Sonos S2", "Sonora", "Sonos S2"], "linked in both places, it asks where from");
    keys(&mut app, &[Input::Back]);
    assert_eq!(titles(&app), ["Remove from Sonos"]);
    assert!(!app.take_requests().iter().any(|r| matches!(r, Request::DeleteFor { .. })));
    keys(&mut app, &[Input::Select, Input::Select]);
    let removed = app.take_requests().into_iter().find_map(|r| match r {
        Request::DeleteFor { token, path, body } if path == "/api/services/9" => {
            assert!(body.contains(r#""account_id":"3""#) && body.contains(r#""from_sonora":true,"from_system":true"#), "{body}");
            Some(token)
        }
        _ => None,
    });
    answer(&mut app, removed.expect("the service is removed"), "{}");
    services_change(&mut app, without_tidewater);
    assert_eq!((titles(&app).as_slice(), list(&app).title.as_str()), (["Done"].as_slice(), "Tidewater Music"));
    // And on to Music, past the page of what is gone.
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::Music);
    serve(&mut app);
}

#[test]
fn a_service_removed_elsewhere_takes_its_pages_with_it() {
    // From its page, from the question about it, and with Now Playing over
    // them, which stays.
    for over in [0, 1, 2] {
        let mut app = app();
        let token = open_service(&mut app);
        close_down(&mut app);
        answer(&mut app, token, ENDED);
        match over {
            1 => keys(&mut app, &[Input::Select]),
            2 => app.stack.push(Screen::Now),
            _ => {}
        }
        // Another service gone changes nothing here, but the page is read
        // again.
        services_change(&mut app, |system| system["available"].as_array_mut().unwrap().retain(|s| s["id"] != 41));
        let asked: Vec<u64> = app.take_requests().into_iter().filter_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/9/browse") => Some(token), _ => None }).collect();
        assert_eq!(asked.len(), 1);
        answer(&mut app, asked[0], ENDED);
        assert!(app.stack.iter().any(|s| matches!(s, Screen::List(l) if matches!(l.kind, Kind::Service { sid: 9, .. }) && l.entries.len() == 1)));
        services_change(&mut app, without_tidewater);
        assert!(!app.stack.iter().any(|s| matches!(s, Screen::List(l) if matches!(l.kind, Kind::Service { .. } | Kind::ServiceRemove(..)))));
        if over == 2 {
            assert!(matches!(app.top(), Screen::Now));
            keys(&mut app, &[Input::Back]);
        }
        assert_eq!(list(&app).kind, Kind::Music, "{over}");
    }
}

#[test]
fn a_page_that_needs_a_sign_in_is_read_again_once_it_is_signed_in() {
    let mut app = app();
    let token = open_service(&mut app);
    answer(&mut app, token, r#"{"items": [], "total": 0, "error": {"message": "It needs a login", "needs_auth": true}}"#);
    assert_eq!(titles(&app), ["Set up Tidewater Music"]);
    // Signed in at a computer, say.
    services_change(&mut app, |_| {});
    let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/services/9/browse") => Some(token), _ => None }).unwrap();
    answer(&mut app, token, r#"{"items": [{"id": "albums", "title": "Albums", "is_container": true}], "total": 1}"#);
    assert_eq!((titles(&app).as_slice(), app.prose(list(&app)).as_str()), (["Search", "Albums"].as_slice(), ""));
}

#[test]
fn a_service_that_has_ended_and_is_not_on_the_system_only_says_so() {
    let mut app = app();
    let token = open_service(&mut app);
    // Only Sonora's own login is left of it, so there is nothing on the
    // system to remove.
    close_down(&mut app);
    for service in app.services[0]["in_use"].as_array_mut().unwrap() {
        service["on_system"] = false.into();
    }
    answer(&mut app, token, ENDED);
    assert_eq!(titles(&app), ["Search"]);
    assert_eq!((app.prose(list(&app)).as_str(), list(&app).failed), ("This service has ended.", true));
}

/// How much is drawn at the right of the list, under its heading.
fn beside(app: &App, fonts: &mut Fonts) -> usize {
    drawn(app, fonts).iter().filter(|cmd| matches!(cmd, Cmd::Glyph { x, y, .. } if *x > 200 && *y > 62)).count()
}

#[test]
fn a_ring_turns_once_a_page_has_been_waited_for_a_moment() {
    let mut app = app();
    let mut fonts = Fonts::new();
    let token = open_service(&mut app);
    assert!(list(&app).waiting());
    // A wait too short to notice says nothing. (The key's own step came
    // before the page, and does not count.)
    for _ in 0..8 {
        app.tick(1.0 / 30.0);
        assert_eq!(beside(&app, &mut fonts), 0);
    }
    for _ in 0..12 {
        app.tick(1.0 / 30.0);
    }
    assert_eq!(beside(&app, &mut fonts), "Loading\u{2026}".chars().count());
    // The ring goes on turning, and wakes the app for each step.
    let ring = |app: &App, fonts: &mut Fonts| -> Vec<(f32, f32)> {
        let accent = crate::style::ALL[app.settings.style].accent;
        drawn(app, fonts).iter().filter_map(|cmd| match cmd {
            Cmd::Disc { cx, cy, radius, color } if *radius < 1.0 && *color == accent => Some((*cx, *cy)),
            _ => None,
        }).collect()
    };
    let was = ring(&app, &mut fonts);
    assert!(was.len() > 10, "{}", was.len());
    assert!(app.wake_in().is_some_and(|t| t <= 1.0 / 30.0 + 0.001), "{:?}", app.wake_in());
    assert!(app.tick(1.0 / 30.0));
    let now = ring(&app, &mut fonts);
    assert_eq!(was.len(), now.len());
    assert!((was[0].0 - now[0].0).hypot(was[0].1 - now[0].1) > 1.0);
    // The rows take its place by a fade, and then nothing waits.
    answer(&mut app, token, r#"{"items": [{"id": "a", "title": "Glass Harbor", "is_container": true}], "total": 1}"#);
    app.tick(1.0 / 60.0);
    let both = beside(&app, &mut fonts);
    assert!(app.ghost.borrow().is_some());
    (0..30).for_each(|_| { app.tick(1.0 / 60.0); });
    assert!(app.ghost.borrow().is_none() && !list(&app).waiting());
    assert!(beside(&app, &mut fonts) < both);
}

#[test]
fn pages_that_wait_for_more_than_rows_have_the_ring_too() {
    let mut app = app();
    app.settings.lyrics_agreed = true;
    keys(&mut app, &[Input::Select]);
    app.act(Action::Open(Kind::Lyrics, "Lyrics".into()), Kind::NowMenu);
    assert!(list(&app).waiting());
    assert_eq!(titles(&app), ["Looking for lyrics\u{2026}"]);
    // What a service tells of an album, which may be nothing.
    for text in ["Recorded beside a harbor.", ""] {
        let mut app = super::app();
        app.act(Action::Open(Kind::InfoText { sid: 9, item: "a".into(), kind: "albumNotes".into() }, "Notes".into()), Kind::Info);
        assert!(list(&app).waiting());
        let token = asked_token(&app.take_requests());
        answer(&mut app, token, &format!(r#"{{"text": "{text}"}}"#));
        assert!(!list(&app).waiting());
        assert_eq!(app.prose(list(&app)), text);
        assert_eq!(list(&app).message, if text.is_empty() { "No selections are available." } else { "" });
    }
}

#[test]
fn doom_has_a_ring_until_its_first_picture() {
    let mut app = app();
    let mut fonts = Fonts::new();
    app.set_doom_program(true);
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Doom");
    keys(&mut app, &[Input::Select]);
    assert!(list(&app).waiting());
    let token = asked_token(&app.take_requests());
    answer(&mut app, token, r#"{"wad": true, "state": "idle"}"#);
    assert!(matches!(app.top(), Screen::Game));
    let discs = |app: &App, fonts: &mut Fonts| drawn(app, fonts).iter().filter(|cmd| matches!(cmd, Cmd::Disc { cx, cy, .. } if (cx - 240.0).hypot(cy - 180.0) < 12.0)).count();
    app.tick(0.2);
    app.tick(0.5);
    assert!(discs(&app, &mut fonts) > 10 && app.wake_in().is_some_and(|t| t < 0.02));
    app.doom_frame(crate::image::Image { w: 1, h: 1, rgba: vec![255; 4] }, 0, "");
    assert_eq!(discs(&app, &mut fonts), 0);
}

#[test]
fn rows_that_come_with_their_page_do_not_fade_in_twice() {
    let mut app = app();
    let mut fonts = Fonts::new();
    drawn(&app, &mut fonts);
    let token = open_service(&mut app);
    app.tick(1.0 / 60.0);
    drawn(&app, &mut fonts);
    let left = |app: &App| app.ghost.borrow().as_ref().map(|(was, ..)| was.len());
    let was = left(&app).expect("the page turns");
    answer(&mut app, token, r#"{"items": [{"id": "a", "title": "Glass Harbor", "is_container": true}], "total": 1}"#);
    app.tick(1.0 / 60.0);
    drawn(&app, &mut fonts);
    assert_eq!(left(&app), Some(was), "the page before is still the one that goes");
}

#[test]
fn a_search_of_every_service_says_that_it_is_still_going() {
    let mut app = app();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Music");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Search All Services");
    keys(&mut app, &[Input::Select]);
    let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
    entry.text = "harbor".into();
    keys(&mut app, &[Input::PlayPause]);
    assert!(list(&app).waiting() && titles(&app).is_empty());
    let get = |app: &mut App, start: &str| -> Vec<u64> {
        app.take_requests().into_iter().filter_map(|r| match r { Request::Get { token, path } if path.starts_with(start) => Some(token), _ => None }).collect()
    };
    let asked = get(&mut app, "/api/services?");
    answer(&mut app, asked[0], r#"{"households": [{"household": "Sonos_SAMPLE", "in_use": [{"id": 254, "name": "Example Radio", "capabilities": 1}, {"id": 9, "name": "Tidewater Music", "capabilities": 1}]}]}"#);
    let asked = get(&mut app, "/api/services/");
    assert_eq!(asked.len(), 2);
    let found = r#"{"categories": [{"id": "stations", "items": [{"id": "s1", "title": "Harbor FM"}]}]}"#;
    answer(&mut app, asked[0], found);
    assert_eq!(titles(&app), ["Example Radio", "Harbor FM", "More from Example Radio", "Loading\u{2026}"]);
    assert!(list(&app).waiting());
    answer(&mut app, asked[1], found);
    assert!(!list(&app).waiting() && !titles(&app).contains(&"Loading\u{2026}"), "{:?}", titles(&app));
}

#[test]
fn a_search_that_finds_nothing_names_what_it_searched() {
    let mut app = app();
    let token = open_service(&mut app);
    answer(&mut app, token, r#"{"items": [{"id": "a", "title": "Glass Harbor", "is_container": true}], "total": 1}"#);
    let kinds = r#"{"available": [{"id": "albums", "title": "Albums"}, {"id": "tracks", "title": "Tracks"}]}"#;
    // By a kind of thing; and where there is none to choose, all there is.
    for (kinds, said) in [(kinds, "Albums"), (r#"{"available": []}"#, "Tidewater Music")] {
        app.act(Action::Open(Kind::SearchBy(Some(9)), "Search".into()), Kind::Rooms);
        let asked = asked_token(&app.take_requests());
        answer(&mut app, asked, kinds);
        if matches!(app.top(), Screen::List(_)) {
            keys(&mut app, &[Input::Select]);
        }
        let Some(Screen::Entry(entry)) = app.stack_top_mut() else { panic!("the keyboard") };
        entry.text = "tide".into();
        keys(&mut app, &[Input::PlayPause]);
        let asked = asked_token(&app.take_requests());
        answer(&mut app, asked, r#"{"categories": []}"#);
        assert_eq!(list(&app).message, format!("No results found in {said}. Please retype, or try a different category."));
        keys(&mut app, &[Input::Back, Input::Back]);
    }
}
