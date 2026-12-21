// SPDX-License-Identifier: AGPL-3.0-only

//! What CR300 does that the app does the same way.

use super::*;

/// Open the controller's settings page from Home.
fn open_controller(app: &mut App) {
    focus(app, "Settings");
    keys(app, &[Input::Select]);
    focus(app, "Controller Settings");
    keys(app, &[Input::Select]);
}

#[test]
fn display_sleep_offers_cr300s_thirteen_lengths_in_its_words() {
    let mut app = app();
    open_controller(&mut app);
    focus(&mut app, "Display Sleep Timer");
    assert_eq!(list(&app).focused().unwrap().value, "30 seconds");
    keys(&mut app, &[Input::Select]);
    let rows = titles(&app);
    assert_eq!(rows.len(), 13);
    assert_eq!(rows[0], "10 seconds");
    assert_eq!(rows[2], "1 minute");
    assert_eq!(rows[3], "2 minutes");
    assert_eq!(rows[7], "1 hour");
    assert_eq!(rows[12], "12 hours");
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
