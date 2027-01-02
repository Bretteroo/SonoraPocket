// SPDX-License-Identifier: AGPL-3.0-only

//! What a row and the left of a list show for a picture there is not, and
//! how long one that would not come is asked for.

use super::pages::playlist;
use super::*;
use crate::draw::{Cmd, Rect};
use crate::drum::Thumb;
use crate::image::{Arrival, Cover, Image};
use crate::list::{Entry, LibList};
use crate::stand_in::StandIn;

/// A service's page with these rows, opened from its home.
fn service(items: &str) -> App {
    let mut app = app();
    open_music(&mut app);
    focus(&mut app, "Tidewater Music");
    keys(&mut app, &[Input::Select]);
    answer_page(&mut app, items);
    app
}

fn answer_page(app: &mut App, items: &str) {
    let total = serde_json::from_str::<Vec<serde_json::Value>>(items).unwrap().len();
    for request in app.take_requests() {
        match request {
            Request::Get { token, .. } => app.event(Event::Reply { token, result: Ok(format!(r#"{{"items": {items}, "total": {total}}}"#)) }),
            Request::Art { id, .. } => app.event(Event::Art { id, image: some() }),
            _ => {}
        }
    }
    app.tick(0.0);
}

/// Answer every picture asked for, with `None` for one that will not come,
/// and say which were.
pub(super) fn pictures(app: &mut App, image: impl Fn() -> Option<Image>) -> Vec<String> {
    app.take_requests()
        .into_iter()
        .filter_map(|request| match request {
            Request::Art { id, path, .. } => {
                app.event(Event::Art { id, image: image() });
                Some(path)
            }
            _ => None,
        })
        .collect()
}

pub(super) fn some() -> Option<Image> {
    all_of([255, 255, 255])
}

fn all_of([r, g, b]: [u8; 3]) -> Option<Image> {
    Some(Image { w: 2, h: 2, rgba: [r, g, b, 255].repeat(4) })
}

/// What plays in the room in hand is from this album now.
pub(super) fn song(app: &mut App, art: &str) {
    report(app, "Study", |zone| {
        zone.transport.album_art_uri = format!("https://example.com/{art}.png");
        zone.transport.provider_art_uri = String::new();
    });
    app.tick(0.0);
}

/// Its cover's name among the app's pictures.
pub(super) fn cover_of(art: &str) -> u64 {
    App::art_id(&crate::app::art_path(&format!("https://example.com/{art}.png"), 256))
}

/// Home, with the wheel come to a room whose cover is on its way.
fn home_with_a_cover_on_its_way(art: &str) -> App {
    let mut app = app();
    focus(&mut app, "Studio");
    app.tick(1.0);
    song(&mut app, art);
    focus(&mut app, "Study");
    app.tick(1.0);
    app
}

fn row<'a>(app: &'a App, title: &str) -> &'a Entry {
    list(app).entries.iter().find(|e| e.title == title).unwrap_or_else(|| panic!("no row {title} in {:?}", titles(app)))
}

/// What a row has where its picture goes.
fn head(app: &App, title: &str) -> Option<Thumb> {
    row(app, title).thumb(&app.images, |art| app.arrival(&crate::app::art_path(art, crate::app::THUMB_ART)))
}

fn stands(app: &App, title: &str) -> StandIn {
    match head(app, title) {
        Some(Thumb::Stand(stand)) => stand,
        other => panic!("{title} has {other:?}"),
    }
}

/// The pictures drawn at the left of the list, and which of these words are
/// there under them.
fn left<'a>(app: &App, words: &[&'a str]) -> (Vec<u64>, Vec<&'a str>) {
    beside(app, words, |r| r.x < 60.0 && r.w > 50.0 && r.w < 120.0, |x, y| x < 172 && y > 100)
}

/// The same of the rows. (A moving style's light on the arc is taller.)
fn among_rows<'a>(app: &App, words: &[&'a str]) -> (Vec<u64>, Vec<&'a str>) {
    beside(app, words, |r| r.x > 172.0 && r.w.max(r.h) < 60.0, |x, y| x > 172 && y > 66)
}

fn beside<'a>(app: &App, words: &[&'a str], picture: impl Fn(&Rect) -> bool, letter: impl Fn(i32, i32) -> bool) -> (Vec<u64>, Vec<&'a str>) {
    let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
    app.draw(&mut drawn, &mut fonts);
    let pictures = drawn.cmds.iter().filter_map(|c| match c {
        Cmd::Image { rect, id, .. } if picture(rect) => Some(*id),
        _ => None,
    });
    let pictures = pictures.collect();
    // The letters by their shapes, which are the same at any size.
    let shapes = |cmds: &[Cmd], there: &dyn Fn(i32, i32) -> bool| -> Vec<u16> {
        let shape = |c: &Cmd| match c {
            Cmd::Glyph { x, y, key, .. } if there(*x, *y) && key.shade == 0 => Some(key.glyph),
            _ => None,
        };
        cmds.iter().filter_map(shape).collect()
    };
    let there = shapes(&drawn.cmds, &letter);
    let said = words.iter().copied().filter(|word| {
        let mut alone = DrawList::default();
        fonts.draw(&mut alone, word, 0.0, 200.0, crate::text::TextStyle { size: 10.0, weight: 400, color: crate::color::Color::WHITE });
        let word = shapes(&alone.cmds, &|_, _| true);
        there.windows(word.len()).any(|part| part == word)
    });
    let said = said.collect();
    (pictures, said)
}

const KINDS: &str = r#"[
    {"id": "1", "title": "Shelf", "item_type": "collection", "is_container": true},
    {"id": "2", "title": "List", "item_type": "playlist", "is_container": true},
    {"id": "3", "title": "Station", "item_type": "program", "uri": "x-sonosapi-radio:3?sid=9", "can_play": true},
    {"id": "4", "title": "Song", "item_type": "track", "uri": "x-sonos-http:4.mp3?sid=9", "can_play": true},
    {"id": "5", "title": "Barred", "item_type": "track", "art": "https://example.com/b.png", "can_play": false},
    {"id": "6", "title": "Named", "item_type": "playlist", "is_container": true, "art": "https://example.com/n.png"},
    {"id": "7", "title": "Named by a path", "item_type": "container", "is_container": true, "art": "images/likes.png"}]"#;

#[test]
fn no_row_of_a_source_is_left_empty() {
    let mut app = service(KINDS);
    for (title, stand) in [("Shelf", StandIn::Folder), ("List", StandIn::Notes), ("Station", StandIn::Station), ("Song", StandIn::Track)] {
        assert_eq!(stands(&app, title), stand);
    }
    assert!(matches!(stands(&app, "Barred"), StandIn::Barred(_)), "one that can't be played has CR300's mark, whatever its picture");
    // The page's own row has nothing there, as CR300's plain rows have.
    assert_eq!(head(&app, "Search"), None);
    // A picture on its way has the tile of its kind; one that will not come
    // is a record, whatever it was to be of.
    assert_eq!((stands(&app, "Named"), stands(&app, "Named by a path")), (StandIn::Notes, StandIn::Folder));
    let asked = pictures(&mut app, || None);
    assert!(asked.iter().any(|path| path.contains("likes.png")), "{asked:?}");
    assert_eq!((stands(&app, "Named"), stands(&app, "Named by a path")), (StandIn::Disc, StandIn::Disc));
    // One that has come is itself, on a tile where parts of it are clear.
    let mut app = service(KINDS);
    pictures(&mut app, || Some(Image { w: 1, h: 2, rgba: vec![255, 255, 255, 255, 255, 255, 255, 0] }));
    assert!(matches!(head(&app, "Named"), Some(Thumb::Clear(_))));
    let mut app = service(KINDS);
    pictures(&mut app, some);
    assert!(matches!(head(&app, "Named"), Some(Thumb::Picture(_))));
    // At the left each has what its row has.
    for (title, stand) in [("Shelf", StandIn::Folder), ("List", StandIn::Notes), ("Station", StandIn::Station), ("Song", StandIn::Track)] {
        focus(&mut app, title);
        let side = if stand.full() { 99.0 } else { 61.0 };
        assert_eq!(left(&app, &[title]), (vec![stand.picture(side).unwrap()], vec![title]));
    }
}

#[test]
fn an_albums_songs_have_their_numbers_and_its_cover_at_the_left() {
    const ALBUM: &str = r#"[{"id": "al", "title": "Harbor Lights", "item_type": "album", "is_container": true, "artist": "The Gulls", "art": "https://example.com/al.png"}]"#;
    const SONGS: &str = r#"[
        {"id": "s1", "title": "Low Tide", "item_type": "track", "uri": "x-sonos-http:s1.mp3?sid=9", "can_play": true, "artist": "The Gulls", "art": "https://example.com/al.png"},
        {"id": "s2", "title": "High Tide", "item_type": "track", "can_play": false, "artist": "The Gulls"}]"#;
    let mut app = service(ALBUM);
    pictures(&mut app, some);
    focus(&mut app, "Harbor Lights");
    keys(&mut app, &[Input::Select]);
    answer_page(&mut app, SONGS);
    pictures(&mut app, some);
    assert_eq!(titles(&app)[..3], ["Complete Album (2 songs)", "Low Tide", "High Tide"]);
    assert_eq!((stands(&app, "Low Tide"), stands(&app, "High Tide")), (StandIn::Number(1), StandIn::Number(2)));
    assert!(matches!(head(&app, "Complete Album (2 songs)"), Some(Thumb::Picture(_))));
    assert_eq!(row(&app, "Low Tide").detail, "", "a song says its name alone there");
    // The album's cover stays at the left, over the song's own name.
    let cover = App::art_id(&crate::app::art_path("https://example.com/al.png", crate::app::PREVIEW_ART));
    for (title, said) in [("Complete Album (2 songs)", "Complete"), ("Low Tide", "Low Tide")] {
        focus(&mut app, title);
        assert_eq!(left(&app, &["Harbor Lights", "Complete", "Low Tide", "The Gulls"]), (vec![cover], vec![said]));
    }
    // Beside a song's choices, and the whole album's, it is still there. The
    // name is their heading, and the artist, whom no row names, is under it.
    for title in ["Low Tide", "Complete Album (2 songs)"] {
        focus(&mut app, title);
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::ItemMenu);
        settle(&mut app);
        assert_eq!(left(&app, &["Harbor Lights", "Complete", "Low Tide", "The Gulls"]), (vec![cover], vec!["The Gulls"]));
        keys(&mut app, &[Input::Back]);
    }
}

#[test]
fn an_album_without_a_cover_keeps_the_record_beside_its_songs() {
    const SONGS: &str = r#"[{"id": "s1", "title": "Low Tide", "item_type": "track", "uri": "x-sonos-http:s1.mp3?sid=9", "can_play": true, "artist": "The Gulls"}]"#;
    let words = ["Complete", "Low Tide", "The Gulls"];
    let record = StandIn::Disc.picture(99.0).unwrap();
    // One that names no cover, and one whose cover will not come at first.
    for art in ["", "https://example.com/al.png"] {
        let mut app = service(&format!(r#"[{{"id": "al", "title": "Harbor Lights", "item_type": "album", "is_container": true, "artist": "The Gulls", "art": "{art}"}}]"#));
        focus(&mut app, "Harbor Lights");
        pictures(&mut app, || None);
        keys(&mut app, &[Input::Select]);
        answer_page(&mut app, SONGS);
        for (title, said) in [("Complete Album (1 song)", "Complete"), ("Low Tide", "Low Tide")] {
            focus(&mut app, title);
            pictures(&mut app, || None);
            settle(&mut app);
            assert_eq!(left(&app, &words), (vec![record], vec![said]), "{art:?}");
        }
        keys(&mut app, &[Input::Select]);
        assert_eq!(list(&app).kind, Kind::ItemMenu);
        pictures(&mut app, || None);
        settle(&mut app);
        assert_eq!(left(&app, &words), (vec![record], vec!["The Gulls"]), "{art:?}: beside its choices too");
        if !art.is_empty() {
            // It is asked for again, and takes the record's place.
            app.tick(60.0);
            app.tick(0.0);
            assert!(!pictures(&mut app, some).is_empty());
            settle(&mut app);
            let cover = App::art_id(&crate::app::art_path(art, crate::app::PREVIEW_ART));
            assert_eq!(left(&app, &words), (vec![cover], vec!["The Gulls"]));
        }
    }
}

#[test]
fn choices_go_on_showing_the_row_they_are_for() {
    const ROWS: &str = r#"[
        {"id": "1", "title": "Low Tide", "item_type": "track", "uri": "x-sonos-http:1.mp3?sid=9", "can_play": true, "artist": "The Gulls", "album": "Harbor Lights", "art": "https://example.com/1.png"},
        {"id": "2", "title": "Night Ferry", "item_type": "track", "uri": "x-sonos-http:2.mp3?sid=9", "can_play": true, "artist": "Kelp"},
        {"id": "3", "title": "Harbor FM", "item_type": "program", "uri": "x-sonosapi-radio:3?sid=9", "can_play": true, "art": "https://example.com/3.png"}]"#;
    let words = ["Low Tide", "Night Ferry", "Harbor FM", "The Gulls", "Harbor Lights", "Kelp"];
    let mut app = service(ROWS);
    for (title, under) in [("Low Tide", &["The Gulls", "Harbor Lights"][..]), ("Night Ferry", &["Kelp"]), ("Harbor FM", &[])] {
        focus(&mut app, title);
        pictures(&mut app, some);
        settle(&mut app);
        let (picture, said) = left(&app, &words);
        assert_eq!((picture.len(), &said[1..]), (1, under), "{title}");
        keys(&mut app, &[Input::Select]);
        assert_eq!((&list(&app).kind, list(&app).title.as_str()), (&Kind::ItemMenu, title));
        assert_eq!(pictures(&mut app, some), [""; 0], "{title}: its picture is here already");
        // Whichever of them the wheel is on.
        for _ in 0..list(&app).entries.len() {
            settle(&mut app);
            assert_eq!(left(&app, &words), (picture.clone(), under.to_vec()), "{title}");
            keys(&mut app, &[Input::WheelClockwise]);
        }
        keys(&mut app, &[Input::Back]);
    }
}

#[test]
fn choices_for_a_row_without_a_picture_show_none() {
    let mut app = app();
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE06").unwrap().line_in_name = "Turntable".into();
    app.event(Event::Snapshot(Box::new(state)));
    open_music(&mut app);
    focus(&mut app, "Line-In");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Turntable");
    settle(&mut app);
    assert_eq!(left(&app, &["Turntable", "Studio"]), (vec![], vec![]));
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
    settle(&mut app);
    assert_eq!(left(&app, &["Turntable", "Studio"]), (vec![], vec![]));
}

/// The cover and the arc must not let the ground through between two pages
/// that both have them.
#[test]
fn what_two_pages_have_alike_stays_as_one_turns_into_the_other() {
    let mut app = service(r#"[{"id": "1", "title": "Low Tide", "item_type": "track", "uri": "x-sonos-http:1.mp3?sid=9", "can_play": true, "art": "https://example.com/1.png"}]"#);
    focus(&mut app, "Low Tide");
    pictures(&mut app, some);
    settle(&mut app);
    let (cover, _) = left(&app, &[]);
    for (key, kind) in [(Input::Select, Kind::ItemMenu), (Input::Back, list(&app).kind.clone())] {
        app.input(key);
        app.tick(0.0);
        assert_eq!(list(&app).kind, kind);
        let mut turning = 0;
        for _ in 0..30 {
            let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
            app.draw(&mut drawn, &mut fonts);
            turning += usize::from(app.ghost.borrow().is_some());
            let covers: Vec<f32> = drawn.cmds.iter().filter_map(|c| match c {
                Cmd::Image { id, alpha, rect, .. } if *id == cover[0] && rect.x < 60.0 => Some(*alpha),
                _ => None,
            }).collect();
            let arcs: Vec<f32> = drawn.cmds.iter().filter_map(crate::drum::arc_of).map(|(_, _, there)| there).collect();
            assert_eq!((covers, arcs), (vec![1.0], vec![1.0]), "{kind:?}");
            app.tick(0.01);
        }
        assert!(turning > 4, "{kind:?}: the pages did turn, over {turning} frames");
    }
}

/// Until the page before has faded out from over the one in front.
fn settle(app: &mut App) {
    for _ in 0..30 {
        app.draw(&mut DrawList::default(), &mut Fonts::new());
        app.tick(0.05);
    }
}

const TWO: &str = r#"{"total": 2, "items": [
    {"id": "s1", "title": "Low Tide", "kind": "favorite", "item_type": "track", "uri": "x-sonos-http:s1.mp3?sid=9", "artist": "The Gulls", "album": "Harbor Lights", "art": "https://example.com/1.png"},
    {"id": "s2", "title": "High Tide", "kind": "favorite", "item_type": "track", "uri": "x-sonos-http:s2.mp3?sid=9", "artist": "The Gulls", "album": "Harbor Lights", "art": "https://example.com/2.png"}]}"#;

#[test]
fn a_song_of_a_playlist_being_edited_keeps_its_picture() {
    let words = ["Low Tide", "High Tide", "The Gulls", "Harbor Lights", "Done"];
    let mut app = app();
    // The second can't be played.
    playlist(&mut app, TWO.replace("favorite", "track").replace("x-sonos-http:s2.mp3?sid=9\"", "\", \"can_play\": false"));
    let on = |app: &mut App, row: &str| {
        focus(app, row);
        pictures(app, some);
        settle(app);
        (left(app, &words), among_rows(app, &words))
    };
    // Nothing is as bright as the row on the line, unless that one is dim.
    let dim = |app: &App| {
        let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
        app.draw(&mut drawn, &mut fonts);
        let full = |c: &Cmd| matches!(c, Cmd::Glyph { x, y, color, .. } if *x > 172 && *y > 66 && color.a > 0.99);
        !drawn.cmds.iter().any(full)
    };
    let covers = [1, 2].map(|n| App::art_id(&crate::app::art_path(&format!("https://example.com/{n}.png"), crate::app::PREVIEW_ART)));
    let before = ["Low Tide", "High Tide"].map(|song| on(&mut app, song));
    assert!(dim(&app));
    // (All Songs has a picture in its row as well, and Edit its mark.)
    for (song, ((large, beside), (small, rows))) in ["Low Tide", "High Tide"].iter().zip(&before) {
        assert_eq!((large.len(), small.len()), (1, 4));
        assert_eq!(*beside, [song, "The Gulls", "Harbor Lights"]);
        assert_eq!(rows, &words[..4]);
    }
    assert!(before[0].0.0 == covers[..1] && before[1].0.0 != covers[1..], "the one that can't be played has the sign");
    focus(&mut app, "Edit");
    keys(&mut app, &[Input::Select]);
    for (song, cover) in ["Low Tide", "High Tide"].iter().zip(covers) {
        let ((large, beside), (small, rows)) = on(&mut app, song);
        assert_eq!((large, small.len()), (vec![cover], 3), "each its own, and Done's mark");
        // CR300 names no album there.
        assert_eq!(beside, [song, "The Gulls"]);
        assert_eq!(rows, ["Low Tide", "High Tide", "The Gulls", "Done"]);
        assert!(!dim(&app), "any of them can be taken out");
        assert!(!matches!(app.top(), Screen::List(l) if l.entries.iter().any(|e| matches!(l.pictured(e).stand, Some(StandIn::Barred(_))))));
        // Its choices have the same beside them.
        keys(&mut app, &[Input::Select]);
        settle(&mut app);
        assert_eq!((&list(&app).kind, left(&app, &words)), (&Kind::LibRow(LibList::Playlist("SQ:3".into())), (vec![cover], vec!["The Gulls"])));
        keys(&mut app, &[Input::Back]);
    }
    focus(&mut app, "Done");
    keys(&mut app, &[Input::Select]);
    for (song, before) in ["Low Tide", "High Tide"].iter().zip(&before) {
        assert_eq!(on(&mut app, song), *before, "all of it is back, the sign too");
    }
}

#[test]
fn the_choices_for_a_row_being_edited_show_what_it_is() {
    let words = ["Low Tide", "The Gulls", "Harbor Lights", "From Tidewater Music"];
    // Its name is the heading, and what its row has under that is here.
    let shown = |app: &mut App, kind: Kind, under: &[&str]| {
        assert_eq!(list(app).kind, kind);
        pictures(app, some);
        settle(app);
        let (large, said) = left(app, &words);
        assert_eq!((large.len(), said.as_slice()), (1, under), "{kind:?}");
    };
    let mut song = app();
    playlist(&mut song, TWO.into());
    focus(&mut song, "Edit");
    keys(&mut song, &[Input::Select, Input::Select]);
    shown(&mut song, Kind::LibRow(LibList::Playlist("SQ:3".into())), &["The Gulls"]);

    let mut favorite = app();
    open_music(&mut favorite);
    focus(&mut favorite, "Sonos Favorites");
    favorite.take_requests();
    keys(&mut favorite, &[Input::Select]);
    let asked = favorite.take_requests();
    answer_get(&mut favorite, &asked, "/api/favorites", &TWO.replace("\"kind\"", "\"description\": \"From Tidewater Music\", \"kind\""));
    focus(&mut favorite, "Edit");
    keys(&mut favorite, &[Input::Select, Input::Select]);
    shown(&mut favorite, Kind::LibRow(LibList::Favorites), &["From Tidewater Music"]);
    focus(&mut favorite, "Delete Favorite");
    keys(&mut favorite, &[Input::Select]);
    shown(&mut favorite, Kind::LibDelete(LibList::Favorites), &["From Tidewater Music"]);

    let mut queue = app();
    let asked = open_queue(&mut queue);
    answer_get(&mut queue, &asked, "/api/queue", TWO);
    assert_eq!(row(&queue, "Low Tide").detail, "The Gulls", "a row of the queue names no album");
    queue.act(Action::QueueEdit, Kind::Queue);
    focus(&mut queue, "Low Tide");
    keys(&mut queue, &[Input::Select]);
    shown(&mut queue, Kind::QueueRow(1), &["The Gulls"]);
}

#[test]
fn a_picture_that_would_not_come_is_asked_for_again_a_few_times() {
    /// How long until the pictures at a path are asked for again, up to a
    /// limit; they do not come then either.
    fn wait(app: &mut App) -> Option<f32> {
        for n in 1..=800 {
            app.tick(0.25);
            if pictures(app, || None).iter().any(|path| path.contains("likes.png")) {
                return Some(n as f32 * 0.25);
            }
        }
        None
    }
    let mut app = service(KINDS);
    focus(&mut app, "Song");
    pictures(&mut app, || None);
    for after in [3.0, 10.0, 30.0, 60.0] {
        // The loop is woken in time for it.
        assert!(app.wake_in().is_some_and(|wake| wake <= after));
        assert_eq!(stands(&app, "Named by a path"), StandIn::Disc);
        assert_eq!(wait(&mut app), Some(after));
    }
    assert_eq!(wait(&mut app), None, "then it is given up on");
    // Its page opened again asks anew, the record there meanwhile.
    keys(&mut app, &[Input::Select]);
    assert_eq!(list(&app).kind, Kind::ItemMenu);
    app.take_requests();
    keys(&mut app, &[Input::Back]);
    assert_eq!(stands(&app, "Named by a path"), StandIn::Disc);
    assert!(pictures(&mut app, some).iter().any(|path| path.contains("likes.png")));
    assert!(matches!(head(&app, "Named by a path"), Some(Thumb::Picture(_))));
    assert_eq!(wait(&mut app), None, "it is here");
}

#[test]
fn nothing_is_asked_for_again_with_the_screen_off() {
    let mut app = service(KINDS);
    pictures(&mut app, || None);
    app.set_dimmed(true);
    for _ in 0..200 {
        app.tick(0.25);
    }
    assert!(pictures(&mut app, || None).is_empty());
    app.set_dimmed(false);
    for _ in 0..13 {
        app.tick(0.25);
    }
    assert!(!pictures(&mut app, || None).is_empty());
}

#[test]
fn a_missing_cover_is_a_note_and_one_on_its_way_an_empty_place() {
    let mut app = home_with_a_cover_on_its_way("one");
    let notes: Vec<u64> = [34.0, 45.0, 67.0].iter().map(|size| crate::ring::glyph_id("Note", *size).unwrap()).collect();
    let note = |app: &App| {
        let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
        app.draw(&mut drawn, &mut fonts);
        drawn.cmds.iter().any(|c| matches!(c, Cmd::Image { id, .. } if notes.contains(id)))
    };
    assert_eq!((app.cover().now, note(&app)), (Arrival::Coming, false));
    keys(&mut app, &[Input::Select]);
    assert!(matches!(app.top(), Screen::Now));
    assert_eq!((app.cover().now, note(&app)), (Arrival::Coming, false));
    pictures(&mut app, || None);
    app.tick(1.0);
    assert_eq!((app.cover().now, note(&app)), (Arrival::Failed, true));
    keys(&mut app, &[Input::Back]);
    app.tick(1.0);
    assert_eq!((app.cover().now, note(&app)), (Arrival::Failed, true));
}

/// The next song's cover takes a moment to come. The last one stays until
/// then and fades into it, and the style's colors go from the one to the
/// other with it.
#[test]
fn a_cover_stays_until_the_next_has_come_and_fades_into_it() {
    let mut app = home_with_a_cover_on_its_way("one");
    app.settings.style = crate::style::BASIC_BLACK;
    keys(&mut app, &[Input::Select]);
    assert!(app.style().accent_from_cover);
    // Into the empty place it comes at once.
    pictures(&mut app, || all_of([200, 40, 30]));
    app.tick(0.01);
    assert_eq!(app.cover(), Cover { now: Arrival::Here(cover_of("one")), before: None });
    app.tick(1.0);
    let red = app.colors().accent;
    assert_eq!(red, app.style().accent);
    song(&mut app, "two");
    app.tick(2.0);
    assert_eq!(app.cover(), Cover { now: Arrival::Here(cover_of("one")), before: None }, "the last one, while the next is on its way");
    assert_eq!(app.colors().accent.hex(), red.hex());
    pictures(&mut app, || all_of([30, 60, 200]));
    app.tick(0.0);
    let left = |app: &App| match app.cover() {
        Cover { now, before: Some((before, left)) } if (now, before) == (Arrival::Here(cover_of("two")), Arrival::Here(cover_of("one"))) => left,
        other => panic!("{other:?}"),
    };
    assert_eq!((left(&app), app.colors().accent.hex()), (1.0, red.hex()));
    let blue = app.style().accent;
    assert!(blue.b > red.b + 0.2);
    let mut last = (1.0, red.b);
    for _ in 0..8 {
        assert_eq!(app.wake_in(), Some(0.0), "it is drawn as fast as the screen shows it");
        app.tick(0.05);
        assert!(left(&app) < last.0 && app.colors().accent.b > last.1);
        last = (left(&app), app.colors().accent.b);
    }
    app.tick(0.06);
    assert_eq!((app.cover(), app.colors().accent.hex()), (Cover { now: Arrival::Here(cover_of("two")), before: None }, blue.hex()));
    // One that will not come gives way to the note, by the same fade.
    song(&mut app, "three");
    while !pictures(&mut app, || None).is_empty() {
        app.tick(0.0);
    }
    assert!(matches!(app.cover(), Cover { now: Arrival::Failed, before: Some(_) }));
}

/// Another room's is there at once: it is another page's.
#[test]
fn a_cover_does_not_fade_into_another_rooms() {
    let mut app = home_with_a_cover_on_its_way("one");
    pictures(&mut app, some);
    report(&mut app, "Studio", |zone| {
        zone.transport.album_art_uri = "https://example.com/two.png".into();
        zone.transport.provider_art_uri = String::new();
    });
    focus(&mut app, "Studio");
    pictures(&mut app, some);
    app.tick(1.0);
    // In the middle of the ring.
    let drawn = |app: &App| -> Vec<(u64, f32)> {
        let mut drawn = DrawList::default();
        app.draw(&mut drawn, &mut Fonts::new());
        let middle = drawn.cmds.iter().filter_map(|c| match c {
            Cmd::Image { rect, id, alpha, .. } if rect.x > 40.0 && rect.x < 90.0 && rect.w > 100.0 && rect.w < 130.0 => Some((*id, *alpha)),
            _ => None,
        });
        middle.collect()
    };
    assert_eq!(drawn(&app), [(cover_of("two"), 1.0)]);
    turn(&mut app, Input::WheelClockwise);
    assert_eq!(drawn(&app), [(cover_of("one"), 1.0)]);
}

/// A service can take long over its own picture of a song. The speaker's copy
/// is asked for as well then, and stands in until the better one is here.
#[test]
fn a_slow_cover_has_the_speakers_copy_in_its_place_meanwhile() {
    let mut app = app();
    let plays = |app: &mut App, n: u32| report(app, "Study", |zone| {
        zone.transport.provider_art_uri = format!("https://example.com/best{n}.png");
        zone.transport.album_art_uri = format!("https://example.com/copy{n}.png");
    });
    let asked = |app: &mut App, name: &str| {
        let asked = app.take_requests().into_iter().filter_map(|request| match request {
            Request::Art { id, path, .. } if path.contains("best") || path.contains("copy") => Some((id, path)),
            _ => None,
        });
        let asked: Vec<_> = asked.collect();
        assert!(matches!(&asked[..], [(_, path)] if path.contains(name)), "{name}, not {asked:?}");
        asked[0].0
    };
    let nothing = |app: &mut App| !app.take_requests().iter().any(|request| matches!(request, Request::Art { path, .. } if path.contains("best") || path.contains("copy")));
    plays(&mut app, 1);
    let best = asked(&mut app, "best1");
    for _ in 0..28 {
        app.tick(0.1);
        assert!(nothing(&mut app));
    }
    assert!(app.wake_in().is_some_and(|wake| wake <= 0.25), "the loop is woken for it");
    app.tick(0.25);
    let copy = asked(&mut app, "copy1");
    app.event(Event::Art { id: copy, image: some() });
    app.tick(1.0);
    app.tick(1.0);
    assert_eq!(app.cover(), Cover { now: Arrival::Here(copy), before: None });
    app.event(Event::Art { id: best, image: some() });
    app.tick(0.0);
    assert_eq!(app.cover(), Cover { now: Arrival::Here(best), before: Some((Arrival::Here(copy), 1.0)) });
    // The next song's has its own time.
    plays(&mut app, 2);
    asked(&mut app, "best2");
    app.tick(1.0);
    assert!(nothing(&mut app));
}

/// A service has its logo or, where that will not come, its glyph or its
/// letters. Its place is kept meanwhile, with no tile in it.
#[test]
fn a_logo_that_will_not_come_gives_way_to_a_glyph() {
    let mut app = app();
    open_music(&mut app);
    for household in app.services.as_array_mut().unwrap() {
        for service in household["in_use"].as_array_mut().unwrap() {
            service["icon"] = format!("/api/services/logo/{}", service["id"]).into();
        }
    }
    keys(&mut app, &[Input::Back, Input::Select]);
    assert_eq!(head(&app, "Tidewater Music"), Some(Thumb::Kept));
    let mut logos = 0;
    for request in app.take_requests() {
        if let Request::Art { id, path, square, .. } = request {
            if path.starts_with("/api/services/logo/") {
                assert!(!square, "a logo keeps its shape");
                logos += 1;
            }
            app.event(Event::Art { id, image: None });
        }
    }
    assert!(logos > 0);
    assert_eq!(head(&app, "Tidewater Music"), None);
    assert!(row(&app, "Tidewater Music").glyph.is_some());
}

/// Where the picture with this name is drawn, and how round its corners are:
/// among the rows, and at the left of them.
fn cuts(app: &App, art: &str) -> [Option<(Rect, f32)>; 2] {
    let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
    app.draw(&mut drawn, &mut fonts);
    [crate::app::THUMB_ART, crate::app::PREVIEW_ART].map(|size| {
        let picture = App::art_id(&crate::app::art_path(art, size));
        drawn.cmds.iter().find_map(|c| match c {
            Cmd::Image { rect, id, radius, .. } if *id == picture => Some((*rect, *radius)),
            _ => None,
        })
    })
}

/// The tiles as large as these pictures, by how round they are.
pub(super) fn tiles(app: &App, side: std::ops::Range<f32>) -> Vec<f32> {
    let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
    app.draw(&mut drawn, &mut fonts);
    let tile = |c: &Cmd| match c {
        Cmd::Fill { rect, radius, .. } if rect.w == rect.h && side.contains(&rect.w) => Some(radius / rect.w),
        _ => None,
    };
    drawn.cmds.iter().filter_map(tile).collect()
}

/// An artist's picture is a circle and any other's has round corners, in the
/// row and at the left, on the page of its choices too.
#[test]
fn an_artist_is_a_circle_and_a_cover_has_round_corners() {
    const ROWS: &str = r#"[
        {"id": "1", "title": "Ana Reef", "item_type": "artist", "is_container": true, "art": "https://example.com/1.png"},
        {"id": "2", "title": "Harbor Lights", "item_type": "album", "is_container": true, "art": "https://example.com/2.png"},
        {"id": "3", "title": "Kelp", "item_type": "artist", "is_container": true},
        {"id": "4", "title": "The Gulls", "item_type": "artist", "uri": "x-sonosapi-radio:4?sid=9", "can_play": true, "art": "https://example.com/4.png"}]"#;
    let mut app = service(ROWS);
    app.settings.style = crate::style::BASIC_BLACK;
    focus(&mut app, "Ana Reef");
    let art = |n: u32| format!("https://example.com/{n}.png");
    // The tile it has meanwhile is a circle as well.
    app.tick(1.0);
    assert!(tiles(&app, 90.0..110.0).iter().all(|round| *round == 0.5));
    pictures(&mut app, some);
    settle(&mut app);
    let [Some((small, a)), Some((large, b))] = cuts(&app, &art(1)) else { panic!("no picture") };
    assert_eq!((a, b), (small.w / 2.0, large.w / 2.0));
    assert_eq!((large.x.fract(), large.y.fract(), large.w), (0.0, 0.0, 99.0));
    focus(&mut app, "Harbor Lights");
    pictures(&mut app, some);
    settle(&mut app);
    let [Some((small, a)), Some((large, b))] = cuts(&app, &art(2)) else { panic!("no picture") };
    assert!((a / small.w - 0.125).abs() < 0.01 && (b - 7.2).abs() < 0.01 && large.w == 99.0, "{a} of {small:?}, {b} of {large:?}");
    // One without a picture has the drawing that all such rows have.
    focus(&mut app, "Kelp");
    settle(&mut app);
    assert!(tiles(&app, 28.0..40.0).iter().all(|round| (round - 0.125).abs() < 0.01));
    // Beside its choices it is the same circle.
    focus(&mut app, "The Gulls");
    pictures(&mut app, some);
    settle(&mut app);
    let [_, beside] = cuts(&app, &art(4));
    assert!(beside.is_some_and(|(at, round)| round == at.w / 2.0));
    keys(&mut app, &[Input::Select]);
    settle(&mut app);
    assert_eq!((&list(&app).kind, cuts(&app, &art(4))[1]), (&Kind::ItemMenu, beside));
}

/// One that would not come is a record: still in a circle in its row, and
/// with a cover's corners at the left.
#[test]
fn an_artist_whose_picture_fails_is_a_record() {
    let mut app = service(r#"[{"id": "1", "title": "Ana Reef", "item_type": "artist", "is_container": true, "art": "https://example.com/1.png"}]"#);
    app.settings.style = crate::style::BASIC_BLACK;
    focus(&mut app, "Ana Reef");
    app.tick(1.0);
    pictures(&mut app, || None);
    settle(&mut app);
    assert_eq!(stands(&app, "Ana Reef"), StandIn::Disc);
    assert_eq!(tiles(&app, 28.0..40.0), [0.5]);
    assert!(tiles(&app, 90.0..110.0).iter().all(|round| (round - 7.2 / 99.0).abs() < 0.001));
}

/// A service's logo is smaller than a cover in its place, in the middle of
/// it, and has corners of its own.
#[test]
fn a_logo_in_a_row_is_smaller_than_a_cover() {
    let mut app = app();
    open_music(&mut app);
    for household in app.services.as_array_mut().unwrap() {
        for service in household["in_use"].as_array_mut().unwrap() {
            service["icon"] = format!("/api/services/logo/{}", service["id"]).into();
        }
    }
    keys(&mut app, &[Input::Back, Input::Select]);
    focus(&mut app, "Tidewater Music");
    pictures(&mut app, some);
    settle(&mut app);
    let logo = row(&app, "Tidewater Music").art.clone();
    assert!(logo.starts_with("/api/services/logo/"));
    let [Some((small, a)), Some((large, b))] = cuts(&app, &logo) else { panic!("no logo") };
    assert!((27.0..30.0).contains(&small.w) && (a / small.w - 0.176).abs() < 0.01, "{a} of {small:?}");
    assert_eq!((large.w, b), (99.0, 9.0 * 0.8));
}

/// Now Playing's cover has a shadow and a line about it, but on black. It is
/// asked for as a square, whatever the shape of what the service has.
#[test]
fn a_large_cover_stands_off_the_ground() {
    let about = |style: usize| {
        let mut app = app();
        app.settings.style = style;
        song(&mut app, "1");
        focus(&mut app, "Study");
        keys(&mut app, &[Input::Select]);
        assert!(matches!(app.top(), Screen::Now));
        let asked: Vec<bool> = app
            .take_requests()
            .into_iter()
            .filter_map(|request| match request {
                Request::Art { id, path, square, .. } => {
                    app.event(Event::Art { id, image: some() });
                    path.contains("example.com").then_some(square)
                }
                _ => None,
            })
            .collect();
        assert!(!asked.is_empty() && asked.iter().all(|square| *square), "{asked:?}");
        settle(&mut app);
        let (mut drawn, mut fonts) = (DrawList::default(), Fonts::new());
        app.draw(&mut drawn, &mut fonts);
        let cover = cover_of("1");
        let (at, rect, radius) = drawn.cmds.iter().enumerate().find_map(|(n, c)| match c {
            Cmd::Image { rect, id, radius, .. } if *id == cover => Some((n, *rect, *radius)),
            _ => None,
        }).expect("its cover");
        assert!((radius / rect.w - 14.0 / 300.0).abs() < 0.001, "{radius} of {rect:?}");
        let shadows = drawn.cmds[..at].iter().filter(|c| matches!(c, Cmd::Shadow { rect: of, .. } if *of == rect)).count();
        let lines = drawn.cmds[..at].iter().filter(|c| matches!(c, Cmd::Stroke { rect: of, width: 1.0, .. } if *of == rect.grown(1.0))).count();
        (shadows, lines)
    };
    let of = |id: &str| crate::style::index_of(id).unwrap();
    assert_eq!((about(of("abyss")), about(of("apricot")), about(crate::style::BASIC_BLACK)), ((1, 1), (2, 1), (0, 0)));
}

/// A service's rating picture is read through when it has come, when the one
/// of the button's other state has, and when the style's colors change, and
/// in none of the ticks between.
#[test]
fn a_rating_picture_is_read_only_when_something_about_it_is_new() {
    // A square this large, and nothing else, in a larger picture.
    let square = |side: usize| {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for at in (0..side * side).map(|n| n / side * 16 + n % side) {
            rgba[at * 4..at * 4 + 4].fill(255);
        }
        Some(Image { w: 16, h: 16, rgba })
    };
    let read = |app: &mut App, ticks: usize| {
        let before = crate::app::STENCILS_READ.get();
        for _ in 0..ticks {
            app.tick(0.016);
        }
        crate::app::STENCILS_READ.get() - before
    };
    let cut = |app: &App| {
        let (id, _) = app.rating_icon(&app.rating_buttons()[0])?;
        app.images().get(id).map(|i| (i.w, i.rgba[..3].to_vec()))
    };
    let mut app = app();
    app.settings.style = crate::style::BASIC_BLACK;
    let mut state = sample::state();
    state.zones.iter_mut().find(|z| z.uuid == "RINCON_SAMPLE05").unwrap().transport.service_id = Some(9);
    app.event(Event::Snapshot(Box::new(state)));
    app.take_requests();
    keys(&mut app, &[Input::Select]);
    app.tick(0.0);
    let token = app.take_requests().iter().find_map(|r| match r { Request::Get { token, path } if path.ends_with("/item-metadata") => Some(*token), _ => None }).expect("the song's rating buttons are read");
    let reply = r#"{"item_id": "track:1001", "ratings": [
        {"id": "1", "icon": "https://example.com/love.png", "toggled_icon": "https://example.com/loved.png", "label": "Love track"},
        {"id": "0", "icon": "https://example.com/blank.png", "label": "Ban track"}]}"#;
    app.event(Event::Reply { token, result: Ok(reply.into()) });
    app.tick(0.0);
    let asked = app.take_requests();
    let come = |app: &mut App, name: &str, image: Option<Image>| {
        let id = asked.iter().find_map(|r| match r { Request::Art { id, path, .. } if path.contains(name) => Some(*id), _ => None }).unwrap();
        app.event(Event::Art { id, image });
    };
    assert_eq!((read(&mut app, 50), cut(&app)), (0, None), "none has come");

    come(&mut app, "love.png", square(4));
    assert!(read(&mut app, 1) > 0);
    let (side, before) = cut(&app).unwrap();
    assert_eq!((side, read(&mut app, 50)), (4, 0), "the first has come");

    // Both are cut to the larger.
    come(&mut app, "loved.png", square(9));
    assert!(read(&mut app, 1) > 0);
    assert_eq!((cut(&app).unwrap().0, read(&mut app, 50)), (9, 0), "its other state has come");

    // One with nothing in it isn't looked at again either.
    come(&mut app, "blank.png", square(0));
    assert!(read(&mut app, 1) > 0);
    assert_eq!(read(&mut app, 50), 0, "an empty one has come");

    app.settings.style = crate::style::index_of("apricot").unwrap();
    assert!(read(&mut app, 200) > 0);
    assert_ne!(cut(&app).unwrap().1, before);
    assert_eq!(read(&mut app, 50), 0, "the style has changed");

    // The same picture put again, as after it was let go of.
    come(&mut app, "love.png", square(12));
    assert!(read(&mut app, 1) > 0);
    assert_eq!((cut(&app).unwrap().0, read(&mut app, 50)), (12, 0), "it has come again");
}
