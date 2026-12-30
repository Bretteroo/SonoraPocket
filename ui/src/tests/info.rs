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

/// Info & Options on a song of account 7's, with this in what its service
/// says of it.
fn info_on(app: &mut App, services: &Value, item: Value) {
    music(app, services);
    // Music names the account only where there are several.
    let several = list(app).entries.iter().any(|e| e.detail == "7");
    let asked = press(app, if several { "7" } else { "Tidewater Music" }, services);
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
    assert_eq!((app.prose(list(&app)).as_str(), titles(&app)), ("Artist: Pale Harbor", vec!["Add Artist to Sonos Favorites"]));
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
    assert_eq!(titles(&app), ["Add Artist to Sonos Favorites"], "until they have been");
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

/// Info & Options on a song of the Study's queue, whose service says this of
/// it. What it was asked is given back.
fn info_on_queue(services: &Value, extended: Value, item: Value, favorites: Value) -> (App, Vec<String>) {
    let mut app = app();
    let mut state = sample::state();
    let t = &mut state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap().transport;
    (t.source, t.service_id) = ("queue".into(), Some(9));
    (t.media_uri, t.track_uri) = ("x-rincon-queue:RINCON_SAMPLE05#0".into(), "x-sonos-http:t1.mp3?sid=9&flags=8224&sn=7".into());
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    keys(&mut app, &[Input::Select, Input::Select]);
    focus(&mut app, "Info & Options");
    keys(&mut app, &[Input::Select]);
    let mut paths = Vec::new();
    for request in app.take_requests() {
        let Request::Get { token, path } = request else { continue };
        let body = match path.split('?').next().unwrap() {
            "/api/services/9/item" => item.clone(),
            "/api/services/9/extended" => extended.clone(),
            "/api/favorites" => json!({ "items": favorites }),
            "/api/services" => json!({ "households": services }),
            _ => json!({}),
        };
        reply(&mut app, token, body);
        paths.push(path);
    }
    (app, paths)
}

#[test]
fn a_song_of_the_queue_is_known_by_its_own_address() {
    let services = two_accounts();
    // Its service is asked about it, as the account it is from, and says
    // whether it is kept there.
    let menu = json!({ "menu": [{ "item": "AddTrackToFavorites", "label": "Save to Your Music" }, { "item": "RemoveTrackFromFavorites", "label": "Remove from Your Music" }] });
    let mut kept = song();
    kept["properties"] = json!({ "isHearted": "0" });
    let (app, asked) = info_on_queue(&services, menu.clone(), kept.clone(), json!([]));
    for path in ["/api/services/9/extended?item=t1&zone=RINCON_SAMPLE05&account=7", "/api/services/9/item?item=t1&zone=RINCON_SAMPLE05&account=7"] {
        assert!(asked.iter().any(|asked| asked == path), "{path}");
    }
    assert_eq!(titles(&app), ["Save to Your Music", "Album Info", "Artist Info", "Add Song to Sonos Favorites", "Add Song to Sonos Playlist"]);
    // A favorite of that song is this one, and the queue's address is none.
    kept["properties"]["isHearted"] = json!("1");
    let favorites = json!([{ "id": "FV:2/8", "title": "High Tide", "uri": "x-sonos-http:t1.mp3?sid=9&flags=32&sn=7" }]);
    let (mut app, _) = info_on_queue(&services, menu, kept, favorites);
    assert_eq!(titles(&app), ["Remove from Your Music", "Album Info", "Artist Info", "Remove from Sonos Favorites", "Add Song to Sonos Playlist"]);
    focus(&mut app, "Remove from Sonos Favorites");
    keys(&mut app, &[Input::Select]);
    assert_eq!(post_for(&mut app)[0].2["id"], json!("FV:2/8"));
}

#[test]
fn an_artists_page_leads_to_the_music() {
    let services = two_accounts();
    let mut app = app();
    info_on(&mut app, &services, song());
    let asked = press(&mut app, "Artist Info", &services);
    // Only what the rows lead to is said, and Pocket words them. What it has
    // no words for has no row.
    let related = json!({ "related": [
        { "id": "ar1", "type": "BROWSE_ARTIST", "label": "", "title": "Pale Harbor" },
        { "id": "rel:ar1", "type": "RELATED_ARTISTS", "label": "" },
        { "id": "x1", "type": "SOMETHING_ELSE", "label": "" },
        { "id": "tour1", "type": "TOUR", "label": "On Tour" }] });
    for (token, path) in asked {
        let item = json!({ "item_type": "artist", "is_container": true, "title": "Pale Harbor", "favorite_uri": ARTIST, "favorite_metadata": "<artist/>" });
        reply(&mut app, token, if path.contains("/extended?") { related.clone() } else { item });
    }
    assert_eq!(titles(&app), ["Browse the Artist", "Related Artists", "On Tour", "Add Artist to Sonos Favorites"]);
    for (row, id, title) in [("Browse the Artist", "item=ar1", "Pale Harbor"), ("Related Artists", "item=rel%3Aar1", "Related Artists"), ("On Tour", "item=tour1", "On Tour")] {
        let asked = press(&mut app, row, &services);
        assert!(asked[0].1.contains("/browse?") && asked[0].1.contains(id) && asked[0].1.contains("&account=7"), "{row}");
        assert_eq!(list(&app).title, title);
        keys(&mut app, &[Input::Back]);
    }
}

#[test]
fn an_album_or_a_playlist_goes_whole_into_one_of_its_services_own() {
    let services = two_accounts();
    let page = |item: Value| {
        let mut app = app();
        info_on(&mut app, &services, song());
        let asked = press(&mut app, "Album Info", &services);
        said(&mut app, asked, item);
        let asked = reads(&mut app, &services);
        (app, asked)
    };
    let whole = |kind: &str, uri: &str| json!({ "item_type": kind, "is_container": true, "title": "Low Tide", "uri": uri });
    for (kind, row) in [("album", "Add Album to Tidewater Music (7) Playlist"), ("playlist", "Add to Tidewater Music (7) Playlist")] {
        let (mut app, asked) = page(whole(kind, ALBUM));
        // Its service is asked, once, whether the account has any.
        let zone = &list(&app).info.as_ref().unwrap().zone;
        assert_eq!(asked.iter().map(|(_, path)| path.clone()).collect::<Vec<_>>(), [format!("/api/services/9/user-playlists?zone={zone}&account=7&probe=true")]);
        assert!(!titles(&app).contains(&row), "{kind}: not before it has said so");
        reply(&mut app, asked[0].0, json!({ "available": true, "items": [] }));
        assert_eq!(titles(&app)[0], row);
        let asked = press(&mut app, row, &services);
        reply(&mut app, asked[0].0, json!({ "available": true, "items": [{ "id": "pl1", "title": "Road Mix", "editable": true }] }));
        assert_eq!(app.under_title(list(&app)), "Low Tide");
        focus(&mut app, "Road Mix");
        keys(&mut app, &[Input::Select]);
        let sent = post_for(&mut app);
        assert_eq!((sent[0].1.as_str(), &sent[0].2["item"], &sent[0].2["playlist"], &sent[0].2["account"]), ("/api/services/9/user-playlists/add", &json!("al1"), &json!("pl1"), &json!("7")));
        reply(&mut app, sent[0].0, json!({ "ok": true, "playlist": "pl1" }));
        assert_eq!(app.toast, "Added Low Tide to Road Mix.");
    }
    // One that can't be played has nothing to add, and an artist is no list.
    for item in [whole("album", ""), whole("artist", ARTIST), whole("container", ALBUM)] {
        assert_eq!(page(item.clone()).1.len(), 0, "{item}");
    }
}

/// The rows for a playlist on Album Info, opened from a song, where the
/// service has playlists of the account's own and says this of the album.
fn playlist_rows(services: &Value, state: crate::model::State, album: Value) -> Vec<String> {
    let mut app = app();
    app.event(Event::Snapshot(Box::new(state)));
    info_on(&mut app, services, song());
    let asked = press(&mut app, "Album Info", services);
    said(&mut app, asked, album);
    for (token, path) in reads(&mut app, services) {
        assert!(path.contains("/user-playlists?"), "{path}");
        reply(&mut app, token, json!({ "available": true, "items": [] }));
    }
    titles(&app).iter().filter(|row| row.ends_with("Playlist")).map(|row| row.to_string()).collect()
}

fn low_tide() -> Value {
    json!({ "item_type": "album", "is_container": true, "title": "Low Tide", "uri": ALBUM, "metadata": "<album/>" })
}

#[test]
fn an_album_opened_from_a_song_goes_into_no_playlist_on_s2() {
    let both = ["Add Album to Tidewater Music (7) Playlist", "Add Album to Sonos Playlist"];
    let page = |album: Value| playlist_rows(&two_accounts(), sample::state(), album);
    assert_eq!(page(low_tide()), both, "a backend that says nothing of it");
    let says = |yes: bool| {
        let mut album = low_tide();
        album["playlists_from_link"] = json!(yes);
        album
    };
    assert_eq!(page(says(true)), both);
    assert_eq!(page(says(false)), [""; 0]);
    // One opened from a list has its own address, and a song is no album.
    let info = |uri: &str, folder: bool| crate::info::Info { item: Some(Item { uri: uri.into(), is_container: folder, ..Default::default() }), meta: json!({ "playlists_from_link": false }), ..Default::default() };
    assert_eq!([info("", true), info(ALBUM, true), info("", false)].map(|info| info.linked()), [true, false, false]);
}

#[test]
fn an_account_is_named_where_its_own_system_has_several() {
    let house = |own: &[&str], other: &[&str]| {
        let system = |id: &str, generation: &str, accounts: &[&str]| {
            let in_use: Vec<Value> = accounts.iter().map(|a| json!({ "id": 9, "name": "Tidewater Music", "auth": "AppLink", "account_id": a, "nickname": a, "capabilities": 513, "on_system": true })).collect();
            json!({ "household": id, "generation": generation, "in_use": in_use, "available": [] })
        };
        json!([system("Sonos_SAMPLE", "S2", own), system("Sonos_OLDER", "S1", other)])
    };
    for (own, other, row) in [(&["3", "7"][..], &[][..], "Add Album to Tidewater Music (7) Playlist"), (&["7"], &["3", "4"], "Add Album to Tidewater Music Playlist")] {
        assert_eq!(playlist_rows(&house(own, other), two_systems(), low_tide())[0], row);
    }
}

#[test]
fn a_playlist_is_kept_by_a_row_that_says_so() {
    let services = two_accounts();
    let mut app = app();
    let playlist = json!({ "item_type": "playlist", "is_container": true, "title": "Winter", "uri": "x-rincon-cpcontainer:pl1?sid=9", "metadata": "<playlist/>" });
    info_on(&mut app, &services, playlist);
    assert!(titles(&app).contains(&"Add Playlist to Sonos Favorites"), "{:?}", titles(&app));
}
