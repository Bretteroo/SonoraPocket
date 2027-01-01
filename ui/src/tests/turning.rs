// SPDX-License-Identifier: AGPL-3.0-only

//! How one page gives way to the next: the arc goes from where the one has it
//! to where the other does, with the rows that hang on it, and Home leaves for
//! Now Playing.

use super::pictures::{cover_of, pictures, some, song};
use super::*;
use crate::draw::{Cmd, Rect};

/// The next frames, as a player draws them.
fn film(app: &mut App, fonts: &mut Fonts, frames: usize) -> Vec<Vec<Cmd>> {
    let mut frame = || {
        let mut frame = DrawList::default();
        app.tick(1.0 / 60.0);
        app.draw(&mut frame, fonts);
        frame.cmds
    };
    (0..frames).map(|_| frame()).collect()
}

/// Where the one arc in a frame is.
fn arc(frame: &[Cmd]) -> (f32, f32) {
    let arcs: Vec<_> = frame.iter().filter_map(crate::drum::arc_of).collect();
    assert!(matches!(arcs[..], [(.., shown)] if shown == 1.0), "one arc, as strong as ever: {arcs:?}");
    (arcs[0].0, arcs[0].1)
}

/// The same with what is on its line: its mark, and what picks out the row
/// there, which ends at the screen's edge. (Now Playing has no row there.)
fn line(frame: &[Cmd]) -> (f32, f32) {
    let (x, y) = arc(frame);
    let fills = |is: &dyn Fn(&Rect) -> bool| -> Vec<Rect> {
        frame.iter().filter_map(|cmd| match cmd { Cmd::Fill { rect, .. } if is(rect) => Some(*rect), _ => None }).collect()
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let marks = fills(&|r| r.w == 3.0 && r.h == crate::drum::MARK_H);
    assert!(matches!(marks[..], [r] if near(r.x + 1.5, x) && near(r.y + r.h / 2.0, y)), "one mark, on the arc at {x}, {y}: {marks:?}");
    let bands = fills(&|r| near(r.x, x) && r.h > 30.0);
    assert!(bands.len() <= 1 && bands.iter().all(|r| near(r.x + r.w, 480.0) && near(r.y + r.h / 2.0, y)), "{bands:?}");
    (x, y)
}

/// That the arc goes from here to another place: at its pace, one way only,
/// and with no leap. Returns where it comes to.
fn slides(from: (f32, f32), frames: &[Vec<Cmd>]) -> (f32, f32) {
    let places: Vec<_> = frames.iter().map(|frame| line(frame)).collect();
    let to = *places.last().unwrap();
    let way = to.0 - from.0;
    assert!(way.abs() > 3.0, "{from:?} to {to:?}");
    assert_eq!(places[0], from, "it sets off from where it was");
    let steps: Vec<f32> = places.windows(2).map(|p| (p[1].0 - p[0].0) / way).collect();
    assert!(steps.iter().all(|step| (0.0..0.15).contains(step)), "{places:?}");
    assert!(steps.iter().filter(|step| **step > 0.0).count() >= 12, "{places:?}");
    to
}

#[test]
fn the_arc_goes_to_its_place_on_the_next_page_and_back() {
    let mut fonts = Fonts::new();
    for row in ["Garage", "Settings", "Study"] {
        let mut app = app();
        focus(&mut app, row);
        let mut at = line(&film(&mut app, &mut fonts, 30)[29]);
        let home = at;
        for key in [Input::Select, Input::Back] {
            app.input(key);
            at = slides(at, &film(&mut app, &mut fonts, 30));
            assert!(app.arc_move.get().is_none() && app.ghost.borrow().is_none(), "and then it rests");
        }
        assert_eq!(at, home, "{row}");
    }
}

/// The first letter of the rows of the page last drawn, and how far it is from
/// the arc.
fn hangs(app: &App) -> (crate::text::GlyphKey, i32, i32) {
    let last = app.last_frame.borrow();
    let (x, y) = arc(&last.cmds);
    let letter = last.cmds[last.rows.clone()].iter().find_map(|cmd| match cmd { Cmd::Glyph { x, y, key, .. } => Some((*key, *x, *y)), _ => None });
    let (key, across, down) = letter.expect("a row with words");
    (key, across - x.round() as i32, down - y.round() as i32)
}

/// Whether that letter is drawn as far from the arc as this.
fn hangs_there(frame: &[Cmd], (letter, across, down): (crate::text::GlyphKey, i32, i32)) -> bool {
    let (x, y) = arc(frame);
    frame.iter().any(|cmd| matches!(cmd, Cmd::Glyph { x: gx, y: gy, key, .. } if *key == letter && (gx - x.round() as i32 - across).abs() <= 1 && (gy - y.round() as i32 - down).abs() <= 1))
}

#[test]
fn the_rows_of_both_pages_hang_on_the_arc() {
    let (mut fonts, mut app) = (Fonts::new(), app());
    focus(&mut app, "Garage");
    film(&mut app, &mut fonts, 30);
    for key in [Input::Select, Input::Back] {
        let before = hangs(&app);
        app.input(key);
        let frames: Vec<_> = (0..30).map(|_| (film(&mut app, &mut fonts, 1).remove(0), app.ghost.borrow().is_some())).collect();
        let after = hangs(&app);
        assert!(frames.iter().all(|(frame, _)| hangs_there(frame, after)), "those of the page that comes");
        let going: Vec<_> = frames.iter().filter(|(_, fades)| *fades).collect();
        assert!(going.len() > 4 && going.iter().all(|(frame, _)| hangs_there(frame, before)), "and those of the page that goes");
    }
}

#[test]
fn rows_that_come_while_the_arc_moves_take_the_place_of_what_was_said_there() {
    let (mut fonts, mut app) = (Fonts::new(), app());
    let mut at = line(&film(&mut app, &mut fonts, 30)[29]);
    app.act(Action::Open(Kind::Favorites, "Sonos Favorites".into()), Kind::Rooms);
    // (Until it has been waited for a while, nothing is said.)
    for frame in film(&mut app, &mut fonts, 19) {
        at = arc(&frame);
    }
    assert!(list(&app).waiting() && app.ghost.borrow().is_none() && app.arc_move.get().is_some());
    let waited = hangs(&app);
    serve(&mut app);
    assert!(!list(&app).waiting());
    let frames = film(&mut app, &mut fonts, 20);
    assert!(app.arc_move.get().is_none());
    assert!((arc(&frames[0]).0 - at.0).abs() < 2.0 && hangs_there(&frames[0], waited), "the one goes where it was");
}

#[test]
fn pages_with_their_arc_in_one_place_have_it_stand_still() {
    let (mut fonts, mut app) = (Fonts::new(), app());
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    focus(&mut app, "Controller Settings");
    let at = line(&film(&mut app, &mut fonts, 30)[29]);
    for key in [Input::Select, Input::Back] {
        app.input(key);
        assert!(film(&mut app, &mut fonts, 30).iter().all(|frame| line(frame) == at) && app.arc_move.get().is_none());
    }
    // Nor does one move to a page that has none.
    app.act(Action::Open(Kind::About, "About My Sonos System".into()), Kind::Settings);
    film(&mut app, &mut fonts, 3);
    assert!(app.arc_move.get().is_none() && app.ghost.borrow().is_some());
}

#[test]
fn a_page_turned_on_its_way_goes_on_from_where_the_arc_is() {
    let (mut fonts, mut app) = (Fonts::new(), app());
    focus(&mut app, "Garage");
    let home = line(&film(&mut app, &mut fonts, 30)[29]);
    for (to, after) in [(Input::Back, 7), (Input::Home, 9)] {
        app.input(Input::Select);
        let at = line(film(&mut app, &mut fonts, after).last().unwrap());
        assert!(at.0 < home.0 - 10.0 && at.0 > 190.0, "{at:?}");
        app.input(to);
        assert_eq!(slides(at, &film(&mut app, &mut fonts, 30)), home);
    }
}

/// What plays in the Study has a cover, and the wheel is on that room.
fn study_with_a_cover(app: &mut App) -> u64 {
    song(app, "a");
    pictures(app, some);
    focus(app, "Study");
    cover_of("a")
}

/// Where the one picture of that name in a frame is, as strong as ever.
fn cover(frame: &[Cmd], id: u64) -> (Rect, f32) {
    let covers: Vec<_> = frame.iter().filter_map(|cmd| match cmd { Cmd::Image { rect, id: of, alpha, radius } if *of == id => Some((*rect, *radius, *alpha)), _ => None }).collect();
    assert!(matches!(covers[..], [(_, _, alpha)] if alpha == 1.0), "one cover: {covers:?}");
    (covers[0].0, covers[0].1)
}

/// How strong the letters on the screen are, but for the status line's, by
/// where they are across.
fn letters(frame: &[Cmd]) -> Vec<(i32, f32)> {
    frame.iter().filter_map(|cmd| match cmd { Cmd::Glyph { x, y, color, .. } if *y > 30 && *x < 480 && color.a > 0.004 => Some((*x, color.a)), _ => None }).collect()
}

#[test]
fn a_room_that_plays_is_opened_with_its_cover_growing_out_of_the_ring() {
    for rings in [false, true] {
        let (mut fonts, mut app) = (Fonts::new(), ring_app(rings));
        let id = study_with_a_cover(&mut app);
        let home = film(&mut app, &mut fonts, 60).pop().unwrap();
        assert_eq!(app.rings_split(), rings);
        app.input(Input::Select);
        let frames = film(&mut app, &mut fonts, 70);
        let covers: Vec<_> = frames.iter().map(|frame| cover(frame, id)).collect();
        assert_eq!(covers[0], cover(&home, id), "it begins as it is in the ring");
        let (stage, _) = covers[69];
        assert!(stage.w > 200.0);
        assert!(covers.windows(2).all(|c| c[1].0.w >= c[0].0.w && (c[1].1 - c[0].1).abs() < 0.5 && c[1].0.w - c[0].0.w < 20.0), "{covers:?}");
        // The rooms go off to the right meanwhile, and nothing is written
        // until the cover is in its place.
        let there = covers.iter().position(|(rect, _)| *rect == stage).unwrap();
        assert!((18..24).contains(&there), "{there}");
        let rooms: Vec<_> = frames[..there].iter().map(|frame| letters(frame)).collect();
        let leftmost = |letters: &[(i32, f32)]| letters.iter().map(|l| l.0).min().unwrap_or(999);
        assert!(rooms.windows(2).all(|w| w[1].len() <= w[0].len() && leftmost(&w[1]) >= leftmost(&w[0])));
        assert!(rooms[0].len() > 50 && rooms.last().unwrap().is_empty(), "{:?}", rooms.last());
        assert!(frames[there..there + 3].iter().all(|frame| letters(frame).is_empty()));
        // Then the words come, and the place in the song last.
        let strength = |frame: &[Cmd]| letters(frame).iter().map(|l| l.1).sum::<f32>();
        assert!(frames[there..].windows(2).all(|w| strength(&w[1]) >= strength(&w[0]) - 0.01) && strength(&frames[69]) > 10.0);
        assert!(frames[there + 7].iter().any(|cmd| matches!(cmd, Cmd::Glyph { y, color, .. } if (60..200).contains(y) && color.a > 0.1)));
        assert!(!frames[there + 7].iter().any(|cmd| matches!(cmd, Cmd::Glyph { y, color, .. } if *y > 320 && color.a > 0.004)));
    }
}

#[test]
fn its_menu_may_be_opened_or_home_gone_back_to_before_the_cover_is_there() {
    for key in [Input::Select, Input::Back] {
        for after in [1, 4, 9, 22, 30] {
            let (mut fonts, mut app) = (Fonts::new(), app());
            let id = study_with_a_cover(&mut app);
            film(&mut app, &mut fonts, 60);
            app.input(Input::Select);
            let first = film(&mut app, &mut fonts, after).pop().unwrap();
            app.input(key);
            let frames = film(&mut app, &mut fonts, 60);
            let mut at = line(&first);
            for frame in &frames {
                let next = line(frame);
                assert!((next.0 - at.0).abs() < 45.0, "{at:?} {next:?}");
                at = next;
            }
            if key == Input::Select {
                let mut was = cover(&first, id).0;
                for frame in &frames {
                    let now = cover(frame, id).0;
                    assert!([now.x - was.x, now.y - was.y, now.w - was.w].iter().all(|by| by.abs() < 25.0), "{was:?} {now:?}");
                    was = now;
                }
            }
            // And it ends as it does when there is no hurry.
            let mut slow = super::app();
            study_with_a_cover(&mut slow);
            for key in [Input::Select, key] {
                film(&mut slow, &mut fonts, 60);
                slow.input(key);
            }
            let end = film(&mut slow, &mut fonts, 90).pop().unwrap();
            assert_eq!(arc(frames.last().unwrap()), arc(&end), "{key:?} after {after}");
            assert_eq!(cover(frames.last().unwrap(), id), cover(&end, id));
            assert!(app.leaving().is_none() && app.stage_move.is_none());
        }
    }
}

#[test]
fn home_held_as_now_playing_moves_turns_the_page_as_ever() {
    let (mut fonts, mut app) = (Fonts::new(), app());
    let home = line(&film(&mut app, &mut fonts, 30)[29]);
    app.input(Input::Select);
    film(&mut app, &mut fonts, 60);
    app.input(Input::Select);
    let at = line(film(&mut app, &mut fonts, 4).last().unwrap());
    assert!(app.stage_move.is_some());
    app.input(Input::Home);
    assert_eq!(slides(at, &film(&mut app, &mut fonts, 30)), home);
}

#[test]
fn now_playing_opened_while_nothing_is_drawn_is_there_when_something_is() {
    // A page turned in the dark: there is no frame of Home to leave from.
    let (mut fonts, mut app) = (Fonts::new(), app());
    let id = study_with_a_cover(&mut app);
    app.input(Input::Select);
    (0..90).for_each(|_| { app.tick(1.0 / 60.0); });
    assert!(app.leaving().is_none());
    let frame = film(&mut app, &mut fonts, 1).remove(0);
    assert!(cover(&frame, id).0.w > 200.0 && !letters(&frame).is_empty());
}

/// Of a still style, what a frame has behind its page: each picture, where it
/// lies, and how much it is seen. The glass under the rows lies over them all.
fn backdrops(app: &App, frame: &[Cmd], style: usize) -> Vec<(u64, Rect, f32)> {
    let known = crate::style::calm_id(style)..crate::style::calm_id(style + 1);
    let glass = frame.iter().position(|cmd| matches!(cmd, Cmd::Image { id, .. } if *id == app.pane()));
    assert_eq!(glass.is_some(), crate::style::ALL[style].glass > 0.0);
    let (at, behind): (Vec<_>, Vec<_>) = frame.iter().enumerate().filter_map(|(at, cmd)| match cmd { Cmd::Image { id, rect, alpha, .. } if known.contains(id) => Some((at, (*id, *rect, *alpha))), _ => None }).unzip();
    assert!(glass.is_none_or(|glass| at.iter().all(|at| *at < glass)), "{at:?}, {glass:?}");
    behind
}

#[test]
fn what_a_style_has_drawn_about_the_arc_goes_along_with_it() {
    use crate::drum::RAIL_R;
    use crate::style::{ALL, WHEEL_WALL, calm_id, home_id, index_of, seam_ids, wall_id};
    // (Two of them have it in the one picture there is for a list.)
    for style in ["denim", "racing-green", "oxblood", "supergraphic"].map(|name| index_of(name).unwrap()) {
        let (mut fonts, mut app) = (Fonts::new(), app());
        app.settings.style = style;
        app.refresh(|_| false);
        focus(&mut app, "Settings");
        film(&mut app, &mut fonts, 30);
        let [seam, rest, bare] = seam_ids(style);
        let (listed, ground) = if ALL[style].wall.is_some() { (wall_id(style), calm_id(style)) } else { (calm_id(style), bare) };
        for (key, to) in [(Input::Select, listed), (Input::Back, home_id(style))] {
            app.input(key);
            let frames = film(&mut app, &mut fonts, 30);
            let (mut before, mut way, mut between) = (if key == Input::Select { 1.0 } else { 0.0 }, 0, 0);
            for frame in &frames {
                let behind = backdrops(&app, frame, style);
                if behind[0].0 == to {
                    assert!(behind.len() == 1 && behind[0].2 == 1.0 && arc(frame) == arc(&frames[29]), "{behind:?}");
                    continue;
                }
                assert!(behind[0].0 == ground && behind[0].2 == 1.0, "{behind:?}");
                let Some((id, lies, 1.0)) = behind.last().copied() else { panic!("{behind:?}") };
                let ((x, y), (across, down)) = (arc(frame), crate::seam::AROUND);
                assert!(id == seam && (lies.x + across + WHEEL_WALL.0 - RAIL_R - x).abs() < 0.01 && (lies.y + down + WHEEL_WALL.1 - y).abs() < 0.01, "{lies:?} for the arc at {x}, {y}");
                assert!(lies.x < 0.01 && lies.y < 0.01 && lies.x + lies.w > 479.99 && lies.y + lies.h > 359.99, "{lies:?}");
                // What else Home has comes and goes where it is.
                let shown = match behind[1..behind.len() - 1] {
                    [] => 0.0,
                    [(id, rect, much)] => { assert!(id == rest && (rect.x, rect.y) == (0.0, 0.0)); much }
                    _ => panic!("{behind:?}"),
                };
                assert!(if key == Input::Select { shown <= before } else { shown >= before }, "{before}, then {shown}");
                (before, way, between) = (shown, way + 1, between + usize::from((0.05..0.95).contains(&shown)));
            }
            assert!(way > 15, "{way}");
            assert!((between > 5) == ["denim", "supergraphic"].contains(&ALL[style].id), "{}: {between}", ALL[style].id);
        }
    }
}

#[test]
fn a_picture_that_is_drawn_about_the_arc_goes_along_as_a_whole() {
    use crate::drum::RAIL_R;
    use crate::style::{WHEEL_HOME, WHEEL_WALL, calm_id, home_id, index_of};
    for style in ["petrol", "swiss"].map(|name| index_of(name).unwrap()) {
        let (mut fonts, mut app) = (Fonts::new(), app());
        app.settings.style = style;
        app.refresh(|_| false);
        focus(&mut app, "Settings");
        film(&mut app, &mut fonts, 30);
        let (lists, homes) = (calm_id(style), home_id(style));
        for (key, to) in [(Input::Select, lists), (Input::Back, homes)] {
            app.input(key);
            let frames = film(&mut app, &mut fonts, 30);
            let (mut before, mut way, mut between) = (if key == Input::Select { 1.0 } else { 0.0 }, 0, 0);
            for frame in &frames {
                let (behind, (x, y)) = (backdrops(&app, frame, style), arc(frame));
                if behind.len() == 1 {
                    assert!(behind[0].0 == to && behind[0].2 == 1.0 && (x, y) == arc(&frames[29]), "{behind:?}");
                    continue;
                }
                // Each lies by the arc as it does where it is at home, so that
                // the two are alike wherever both are seen.
                for (id, rect, _) in &behind[1..] {
                    let wheel = if *id == homes { WHEEL_HOME } else { WHEEL_WALL };
                    assert!((rect.x + wheel.0 - RAIL_R - x).abs() < 0.01 && (rect.y + wheel.1 - y).abs() < 0.01 && (rect.w, rect.h) == (480.0, 360.0), "{rect:?} for the arc at {x}, {y}");
                }
                let shown: Vec<_> = behind.iter().map(|(id, _, much)| (*id, *much)).collect();
                assert_eq!(shown[..3], [(lists, 1.0), (homes, 1.0), (lists, 1.0)]);
                let much = shown.get(3).map_or(0.0, |(id, much)| { assert_eq!(*id, homes); *much });
                assert!(if key == Input::Select { much <= before } else { much >= before }, "{before}, then {much}");
                (before, way, between) = (much, way + 1, between + usize::from((0.05..0.95).contains(&much)));
            }
            assert!(way > 15 && between > 5, "{way}, {between}");
        }
        // Now Playing has its arc elsewhere, and the picture as a list has it.
        focus(&mut app, "Study");
        film(&mut app, &mut fonts, 30);
        for (key, to) in [(Input::Select, lists), (Input::Back, homes)] {
            app.input(key);
            let frames = film(&mut app, &mut fonts, 30);
            for frame in &frames {
                assert!(backdrops(&app, frame, style).iter().all(|(_, rect, _)| (rect.x, rect.y) == (0.0, 0.0)));
            }
            assert_eq!(backdrops(&app, &frames[29], style), [(to, Rect::new(0.0, 0.0, 480.0, 360.0), 1.0)]);
        }
    }
}

#[test]
fn a_ground_on_its_way_goes_back_from_what_is_seen_of_it() {
    use crate::style::{calm_id, home_id, index_of};
    let style = index_of("denim").unwrap();
    for after in [3, 6, 9, 14] {
        let (mut fonts, mut app) = (Fonts::new(), app());
        app.settings.style = style;
        study_with_a_cover(&mut app);
        film(&mut app, &mut fonts, 40);
        // Its seam goes as Home leaves, and comes back with it.
        app.input(Input::Select);
        let mut frames = film(&mut app, &mut fonts, after);
        app.input(Input::Back);
        frames.extend(film(&mut app, &mut fonts, 30));
        let seen: Vec<f32> = frames.iter().map(|frame| match backdrops(&app, frame, style)[..] {
            [(id, _, 1.0)] => f32::from(id == home_id(style)),
            [(id, _, 1.0), (_, _, over)] if id == home_id(style) => 1.0 - over,
            [(id, _, 1.0), (_, _, over)] if id == calm_id(style) => over,
            ref other => panic!("{other:?}"),
        }).collect();
        assert!(seen.windows(2).all(|two| (two[1] - two[0]).abs() < 0.2), "{seen:?}");
        assert!(after < 6 || seen.iter().any(|seen| *seen < 0.8), "{seen:?}");
        assert_eq!(seen.last(), Some(&1.0));
    }
}
