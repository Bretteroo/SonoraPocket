// SPDX-License-Identifier: AGPL-3.0-only

//! Every page under Settings has words at its left.

use super::*;
use crate::draw::Cmd;

/// Something is written (or drawn) in the column at the page's left, under
/// its heading.
fn words_at_left(app: &App, fonts: &mut Fonts) -> bool {
    let mut draw = DrawList::default();
    app.draw(&mut draw, fonts);
    draw.cmds.iter().filter(|c| matches!(c, Cmd::Glyph { x, y, .. } if *x < 172 && *y > 62)).count() > 3
}

/// Let a turn of the page and the words' fading finish.
fn settle(app: &mut App) {
    for _ in 0..12 {
        app.tick(0.1);
    }
}

fn walk(app: &mut App, fonts: &mut Fonts, path: &str, seen: &mut Vec<String>, bare: &mut Vec<String>) {
    let entries: Vec<_> = list(app).entries.iter().map(|e| (e.title.clone(), e.action.clone())).collect();
    for (at, (title, action)) in entries.iter().enumerate() {
        settle(app);
        while list(app).drum.focus() < at {
            keys(app, &[Input::WheelClockwise]);
        }
        settle(app);
        if !words_at_left(app, fonts) {
            bare.push(format!("{path} [{title}] ({:?})", list(app).kind));
        }
        // A new scene's page opens by an action of its own.
        if title == "Add Scene" && !seen.contains(title) {
            seen.push(title.clone());
            keys(app, &[Input::Select]);
            settle(app);
            assert_eq!(list(app).kind, Kind::SceneEdit);
            if !words_at_left(app, fonts) {
                bare.push(format!("{path} > {title}"));
            }
            keys(app, &[Input::Back]);
            settle(app);
            assert_eq!(list(app).kind, Kind::Scenes);
        }
        if let Action::Open(kind, title) = action {
            let name = format!("{kind:?}");
            let name = name.split(|c: char| !c.is_alphanumeric()).next().unwrap().to_owned();
            if seen.contains(&name) {
                continue;
            }
            seen.push(name);
            app.act(Action::Open(kind.clone(), title.clone()), Kind::Settings);
            for _ in 0..4 {
                serve(app);
                app.tick(0.3);
            }
            if !matches!(app.top(), Screen::List(_)) {
                keys(app, &[Input::Back]);
                continue;
            }
            if list(app).entries.is_empty() && !words_at_left(app, fonts) {
                bare.push(format!("{path} > {title} (empty) ({:?})", list(app).kind));
            }
            let depth = path.matches('>').count();
            if depth < 6 {
                walk(app, fonts, &format!("{path} > {title}"), seen, bare);
            }
            let here = list(app).id;
            keys(app, &[Input::Back]);
            assert!(!matches!(app.top(), Screen::List(l) if l.id == here));
        }
    }
}

#[test]
fn every_page_under_settings_has_words_at_its_left() {
    let mut app = app();
    app.set_headphones(Some(true));
    app.set_bluetooth(crate::bluetooth::Bluetooth { ready: true, powered: true, ..Default::default() });
    focus(&mut app, "Settings");
    keys(&mut app, &[Input::Select]);
    let (mut seen, mut bare) = (Vec::new(), Vec::new());
    walk(&mut app, &mut Fonts::new(), "Settings", &mut seen, &mut bare);
    assert!(seen.len() > 40, "only {} pages seen: {}", seen.len(), seen.join(" "));
    assert!(bare.is_empty(), "{} rows with nothing at their left:\n{}", bare.len(), bare.join("\n"));
}

#[test]
fn each_row_of_the_power_menu_is_explained_at_its_left_in_every_language() {
    let mut fonts = Fonts::new();
    for locale in crate::strings::LOCALES {
        let mut app = app();
        app.settings.locale = locale.to_owned();
        keys(&mut app, &[Input::PowerHeld]);
        for row in 0..list(&app).entries.len() {
            settle(&mut app);
            assert!(words_at_left(&app, &mut fonts), "{locale}, row {row}");
            keys(&mut app, &[Input::WheelClockwise]);
        }
    }
}
