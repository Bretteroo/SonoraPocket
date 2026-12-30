// SPDX-License-Identifier: AGPL-3.0-only

//! Info & Options. A song's album and artist, and an episode's podcast, have
//! pages of their own, each over the one it was opened from.

use super::parity::post_for;
use super::search::{answer, music, press, reads, two_accounts};
use super::*;
use crate::model::Item;
use serde_json::{json, Value};

/// Answer what a page asks its service with this for the item, and give back
/// what was asked. The song has a radio of its own.
fn said(app: &mut App, asked: Vec<(u64, String)>, item: Value) -> Vec<String> {
    let mut paths = Vec::new();
    for (token, path) in asked {
        let body = match path.split('?').next().unwrap() {
            "/api/services/9/item" => item.to_string(),
            "/api/services/9/extended" if path.contains("item=t1") => r#"{"related_play": {"id": "radio1", "title": "High Tide Radio", "item_type": "program"}}"#.to_owned(),
            _ => "{}".to_owned(),
        };
        answer(app, token, &body);
        paths.push(path);
    }
    paths
}

/// Info & Options on a song of the second account's, with this in what its
/// service says of it.
fn info_on(app: &mut App, services: &Value, item: Value) {
    music(app, services);
    let asked = press(app, "7", services);
    answer(app, asked[0].0, r#"{"items": [{"id": "t1", "title": "High Tide", "item_type": "track", "can_play": true, "uri": "x-sonos-http:t1.mp3?sid=9&flags=8224&sn=7"}], "total": 1}"#);
    press(app, "High Tide", services);
    let asked = press(app, "Info & Options", services);
    said(app, asked, item);
}

fn song() -> Value {
    json!({ "item_type": "track", "title": "High Tide", "artist": "Pale Harbor", "artist_id": "ar1", "album": "Low Tide", "album_id": "al1", "art": "http://192.0.2.7/al1.jpg" })
}

const ALBUM: &str = "x-rincon-cpcontainer:1004206cal1?sid=9&flags=8300&sn=7";
const ARTIST: &str = "x-rincon-cpcontainer:10052064ar1?sid=9&flags=8292&sn=7";

fn reply(app: &mut App, token: u64, body: Value) {
    answer(app, token, &body.to_string());
}

#[test]
fn a_songs_album_and_artist_have_info_pages_of_their_own() {
    let services = two_accounts();
    let mut app = app();
    info_on(&mut app, &services, song());
    let of_song = ["Start Radio", "Album Info", "Artist Info", "Add Song to Sonos Favorites", "Add Song to Sonos Playlist"];
    assert_eq!(titles(&app), of_song);

    // The album comes with nothing but its name, and is asked about as the
    // same account.
    let asked = press(&mut app, "Album Info", &services);
    assert!(list(&app).loading && list(&app).kind == Kind::Info);
    let asked = said(&mut app, asked, json!({ "item_type": "album", "is_container": true, "title": "Low Tide", "artist": "Pale Harbor", "artist_id": "ar1", "uri": ALBUM, "metadata": "<album/>", "art": "http://192.0.2.7/al1.jpg" }));
    assert!(asked.len() == 2 && asked.iter().all(|path| path.contains("item=al1") && path.contains("&account=7")), "{} questions", asked.len());
    assert_eq!(app.prose(list(&app)), "Album: Low Tide\nArtist: Pale Harbor");
    assert_eq!(list(&app).info.as_ref().unwrap().picture(), "http://192.0.2.7/al1.jpg");
    let of_album = ["View All Songs on Album", "Artist Info", "Add Album to Sonos Favorites", "Add Album to Sonos Playlist"];
    assert_eq!(titles(&app), of_album);

    // What is saved of it is what its service gave.
    focus(&mut app, "Add Album to Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/favorites/add");
    assert_eq!((&sent[0].2["uri"], &sent[0].2["metadata"], &sent[0].2["title"]), (&json!(ALBUM), &json!("<album/>"), &json!("Low Tide")));
    press(&mut app, "Add Album to Sonos Playlist", &services);
    assert_eq!(app.under_title(list(&app)), "Low Tide");
    keys(&mut app, &[Input::WheelClockwise, Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/playlists/add");
    assert_eq!((&sent[0].2["uri"], &sent[0].2["metadata"], &sent[0].2["title"]), (&json!(ALBUM), &json!("<album/>"), &json!("Low Tide")));

    // Its songs are on its page, which can play the whole of it.
    let asked = press(&mut app, "View All Songs on Album", &services);
    assert!(asked[0].1.contains("/browse?") && asked[0].1.contains("item=al1") && asked[0].1.contains("&account=7"));
    answer(&mut app, asked[0].0, r#"{"items": [{"id": "t1", "title": "High Tide", "item_type": "track", "uri": "x-sonos-http:t1.mp3?sid=9"}], "total": 1}"#);
    assert_eq!((list(&app).title.as_str(), titles(&app)[0]), ("Low Tide", "Complete Album (1 song)"));
    assert_eq!(list(&app).subject.as_ref().map(|page| page.uri.as_str()), Some(ALBUM));
    keys(&mut app, &[Input::Back]);

    // An artist can't be played: it is kept by an address for that alone.
    let asked = press(&mut app, "Artist Info", &services);
    let asked = said(&mut app, asked, json!({ "item_type": "artist", "is_container": true, "title": "Pale Harbor", "favorite_uri": ARTIST, "favorite_metadata": "<artist/>" }));
    assert!(asked.len() == 2 && asked.iter().all(|path| path.contains("item=ar1") && path.contains("&account=7")));
    assert_eq!((app.prose(list(&app)).as_str(), titles(&app)), ("Artist: Pale Harbor", vec!["Add to Sonos Favorites"]));
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!((&sent[0].2["uri"], &sent[0].2["metadata"], &sent[0].2["title"]), (&json!(ARTIST), &json!("<artist/>"), &json!("Pale Harbor")));

    // Back is to the page before, each with what it is about.
    keys(&mut app, &[Input::Back]);
    app.refresh(|_| false);
    assert_eq!((app.prose(list(&app)).as_str(), titles(&app)), ("Album: Low Tide\nArtist: Pale Harbor", of_album.to_vec()));
    keys(&mut app, &[Input::Back]);
    app.refresh(|_| false);
    assert_eq!((app.prose(list(&app)).as_str(), titles(&app)), ("Song: High Tide\nArtist: Pale Harbor\nAlbum: Low Tide\nStation: High Tide Radio", of_song.to_vec()));
}

#[test]
fn an_episodes_podcast_has_a_page_of_its_own_in_plain_words() {
    let services = two_accounts();
    let mut app = app();
    info_on(&mut app, &services, json!({ "item_type": "track", "semantic_type": "episode.podcast", "title": "Tides", "podcast": "The Shoreline Hour", "podcast_id": "pod1" }));
    assert_eq!(titles(&app), ["Start Radio", "Podcast Info", "Add Episode to Sonos Favorites", "Add Episode to Sonos Playlist"]);
    let asked = press(&mut app, "Podcast Info", &services);
    let asked = said(&mut app, asked, json!({ "item_type": "container", "is_container": true, "title": "The Shoreline Hour", "uri": "x-rincon-cpcontainer:pod1?sid=9" }));
    assert!(asked.len() == 2 && asked.iter().all(|path| path.contains("item=pod1") && path.contains("&account=7")), "a podcast is no song for the service's own playlists");
    assert_eq!(titles(&app), ["Add to Sonos Favorites", "Add to Sonos Playlist"]);
}

#[test]
fn the_rows_stay_as_the_favorites_are_read_again() {
    let services = two_accounts();
    let mut app = app();
    info_on(&mut app, &services, song());
    let asked = press(&mut app, "Artist Info", &services);
    said(&mut app, asked, json!({ "item_type": "artist", "is_container": true, "title": "Pale Harbor", "favorite_uri": ARTIST, "favorite_metadata": "<artist/>" }));
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    reply(&mut app, sent[0].0, json!({ "id": "FV:2/40", "title": "Pale Harbor", "exists": false }));
    let read = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, path } if path.starts_with("/api/favorites?") => Some(token), _ => None }).unwrap();
    app.event(Event::Snapshot(Box::new(sample::state())));
    app.refresh(|_| false);
    assert_eq!(titles(&app), ["Add to Sonos Favorites"], "until they have been");
    reply(&mut app, read, json!({ "items": [{ "id": "FV:2/40", "title": "Pale Harbor", "kind": "favorite", "uri": ARTIST }] }));
    assert_eq!(titles(&app), ["Remove from Sonos Favorites"]);
    keys(&mut app, &[Input::Select]);
    let sent = post_for(&mut app);
    assert_eq!((sent[0].1.as_str(), &sent[0].2["id"]), ("/api/favorites/remove", &json!("FV:2/40")));
}

#[test]
fn what_was_asked_for_on_a_page_is_done_though_it_was_left() {
    let services = two_accounts();
    // A song's radio plays in the room it was started for.
    let mut app = app();
    let room = app.controlled().unwrap().uuid.clone();
    info_on(&mut app, &services, song());
    let asked = press(&mut app, "Start Radio", &services);
    let other = app.state.zones.iter().find(|z| z.is_coordinator && z.uuid != room).unwrap().name.clone();
    app.choose_room_named(&other);
    assert_ne!(app.controlled().unwrap().uuid, room);
    app.take_requests();
    reply(&mut app, asked[0].0, json!({ "uri": "x-sonosapi-radio:radio1?sid=9", "metadata": "" }));
    let sent: Vec<String> = app.take_requests().into_iter().filter_map(|r| match r { Request::Post { path, .. } => Some(path), _ => None }).collect();
    assert_eq!(sent, [format!("/api/zones/{room}/source")]);

    // A new playlist takes the song it was made for.
    let mut app = super::app();
    info_on(&mut app, &services, song());
    press(&mut app, "Add Song to Sonos Playlist", &services);
    keys(&mut app, &[Input::Select, Input::Select, Input::PlayPause]);
    let sent = post_for(&mut app);
    assert_eq!(sent[0].1, "/api/playlists");
    app.stack.truncate(1);
    reply(&mut app, sent[0].0, json!({ "id": "SQ:9" }));
    let sent = post_for(&mut app);
    assert_eq!((sent[0].1.as_str(), &sent[0].2["id"], &sent[0].2["title"]), ("/api/playlists/add", &json!("SQ:9"), &json!("High Tide")));
}

#[test]
fn a_station_with_no_address_is_not_offered_to_my_radio_stations() {
    for (uri, offered) in [("", false), ("x-sonosapi-stream:s1?sid=254&flags=8224&sn=0", true)] {
        let mut app = app();
        let station = Item { id: "s1".into(), title: "Harbor Talk".into(), item_type: "stream".into(), service_id: Some(254), uri: uri.into(), ..Default::default() };
        app.act(Action::OpenInfo(Some(Box::new(station))), Kind::ItemMenu);
        reads(&mut app, &two_accounts()).into_iter().for_each(|(token, _)| answer(&mut app, token, "{}"));
        assert_eq!(titles(&app).contains(&"Add to My Radio Stations"), offered, "{:?}", titles(&app));
    }
}
