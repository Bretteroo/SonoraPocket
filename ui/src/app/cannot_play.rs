// SPDX-License-Identifier: AGPL-3.0-only

//! What is said when a speaker could not play something, after Sonora's
//! `playbackSays.js`. A music service's own words for it come first, then a
//! whole sentence for a fault that has one. Of the rest it is said which room
//! could not play what, and why.

use super::*;

/// The sentence that says all there is to say of a fault, and whether it
/// names where the music was to come from. A fault is known by the end of the
/// speaker's word for it: one that has to do with a service has more before
/// that (ERROR_SONOS_BAD_ACCOUNT).
fn sentence(status: &str) -> Option<(Key, bool)> {
    const SENTENCES: [(&str, Key, bool); 7] = [
        ("CANT_REACH_SERVER", Key::CannotPlayReach, true),
        ("LOST_CONNECTION", Key::CannotPlayLost, true),
        ("ACCESS_DENIED", Key::CannotPlayDenied, false),
        ("BUFFERING", Key::CannotPlayBuffering, false),
        ("BAD_ACCOUNT", Key::CannotPlayAccount, true),
        ("TOKEN_EXPIRED", Key::CannotPlayToken, true),
        ("BAD_LOCATION", Key::CannotPlayPlace, true),
    ];
    SENTENCES.iter().find(|(ending, ..)| status.ends_with(ending)).map(|(_, key, names)| (*key, *names))
}

/// Why, for a fault told of with the room and what it could not play.
fn reason(status: &str) -> Option<Key> {
    Some(match status {
        s if s.ends_with("_STREAM_LIMIT") => Key::CannotPlayStreamLimit,
        "ERROR_UNSUPPORTED_FORMAT" => Key::CannotPlayFormat,
        // The second has a sentence, and comes here only where the speaker
        // did not say what goes into it.
        "ERROR_CANT_CONNECT" | "ERROR_CANT_REACH_SERVER" => Key::CannotPlayConnect,
        "ERROR_CANNOT_PLAY" => Key::CannotPlayRefused,
        "ERROR_NOT_FOUND" => Key::CannotPlayMissing,
        "ERROR_NO_PERMISSION" => Key::CannotPlayPermission,
        "ERROR_CORRUPT_FILE" => Key::CannotPlayCorrupt,
        "ERROR_NO_PLAYABLE_CONTENT" => Key::CannotPlayEmpty,
        _ => return None,
    })
}

impl App {
    /// A speaker's playback failure in words.
    pub(super) fn cannot_play(&self, e: &model::PlaybackError) -> String {
        if !e.service_text.is_empty() {
            return e.service_text.clone();
        }
        // A stream that is no service's is named by the machine it is on.
        let from = if e.service.is_empty() { &e.host } else { &e.service };
        if let Some((key, names)) = sentence(&e.status)
            && !e.title.is_empty()
            && !(names && from.is_empty())
        {
            return strings::fill(self.t(key), &[("item", &e.title), ("service", from)]);
        }
        // A fault there are no words for keeps the speaker's name for it.
        let reason = reason(&e.status).map_or(e.status.as_str(), |key| self.t(key));
        // The machine is named only when reaching it was the trouble.
        let reach = !e.host.is_empty() && matches!(e.status.as_str(), "ERROR_CANT_CONNECT" | "ERROR_NOT_FOUND");
        let key = if e.title.is_empty() {
            // A speaker does not always say what would not play: of a station
            // at an address where nobody answers it gives the fault alone.
            Key::CannotPlayUntitled
        } else if reach {
            Key::CannotPlayStream
        } else {
            Key::CannotPlayDetail
        };
        strings::fill(self.t(key), &[("room", &e.room), ("item", &e.title), ("service", &e.service), ("host", &e.host), ("reason", reason)]).trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PlaybackError;

    /// The faults that have a sentence, as speakers name them.
    const WITH_SENTENCE: [(&str, Key, bool); 7] = [
        ("ERROR_CANT_REACH_SERVER", Key::CannotPlayReach, true),
        ("ERROR_LOST_CONNECTION", Key::CannotPlayLost, true),
        ("ERROR_ACCESS_DENIED", Key::CannotPlayDenied, false),
        ("ERROR_BUFFERING", Key::CannotPlayBuffering, false),
        ("ERROR_SONOS_BAD_ACCOUNT", Key::CannotPlayAccount, true),
        ("ERROR_SONOS_TOKEN_EXPIRED", Key::CannotPlayToken, true),
        ("ERROR_SONOS_BAD_LOCATION", Key::CannotPlayPlace, true),
    ];
    /// Those that are told of with the room and a reason.
    const WITH_REASON: [(&str, Key); 8] = [
        ("ERROR_UNSUPPORTED_FORMAT", Key::CannotPlayFormat),
        ("ERROR_CANT_CONNECT", Key::CannotPlayConnect),
        ("ERROR_CANNOT_PLAY", Key::CannotPlayRefused),
        ("ERROR_NOT_FOUND", Key::CannotPlayMissing),
        ("ERROR_NO_PERMISSION", Key::CannotPlayPermission),
        ("ERROR_CORRUPT_FILE", Key::CannotPlayCorrupt),
        ("ERROR_NO_PLAYABLE_CONTENT", Key::CannotPlayEmpty),
        ("ERROR_SONOS_STREAM_LIMIT", Key::CannotPlayStreamLimit),
    ];

    fn app_in(locale: &str) -> App {
        App::new(Settings { locale: locale.to_owned(), ..Default::default() }, crate::device::TEST)
    }

    /// A song of a service's that would not play.
    fn fault(status: &str) -> PlaybackError {
        PlaybackError { room: "Den".into(), title: "Harbor Lights".into(), service: "Tidewater Music".into(), host: "music.example".into(), status: status.into(), ..Default::default() }
    }

    fn filled(app: &App, key: Key, from: &str) -> String {
        strings::fill(app.t(key), &[("item", "Harbor Lights"), ("service", from)])
    }

    #[test]
    fn a_fault_with_a_sentence_names_the_song_and_its_service() {
        let app = app_in("en-US");
        for (status, key, names) in WITH_SENTENCE {
            let said = app.cannot_play(&fault(status));
            assert_eq!(said, filled(&app, key, "Tidewater Music"));
            assert!(said.contains("Harbor Lights") && said.contains("Tidewater Music") == names, "{said}");
            assert!(!said.contains(['{', '_']), "{said}");
            let stream = app.cannot_play(&PlaybackError { service: String::new(), ..fault(status) });
            assert_eq!(stream, filled(&app, key, "music.example"), "no service's: named by its machine");
        }
    }

    #[test]
    fn a_sentence_is_said_only_where_nothing_is_missing_from_it() {
        let app = app_in("en-US");
        for (status, key, names) in WITH_SENTENCE {
            let untitled = app.cannot_play(&PlaybackError { title: String::new(), ..fault(status) });
            let from_nowhere = app.cannot_play(&PlaybackError { service: String::new(), host: String::new(), ..fault(status) });
            assert!(untitled.starts_with("Den "), "{untitled}");
            assert_eq!(from_nowhere.starts_with("Den "), names, "{from_nowhere}");
            if !names {
                assert_eq!(from_nowhere, filled(&app, key, ""));
            }
        }
        // A server out of reach has words even then.
        let untitled = app.cannot_play(&PlaybackError { title: String::new(), ..fault("ERROR_CANT_REACH_SERVER") });
        assert!(untitled.ends_with(app.t(Key::CannotPlayConnect)), "{untitled}");
    }

    #[test]
    fn a_fault_that_names_nothing_leaves_no_gap_where_the_name_goes() {
        let app = app_in("en-US");
        let untitled = |status: &str| app.cannot_play(&PlaybackError { title: String::new(), ..fault(status) });
        for (status, key) in WITH_REASON {
            assert_eq!(untitled(status), format!("Den could not play it. {}", app.t(key)));
        }
        assert_eq!(untitled("ERROR_NEW_KIND"), "Den could not play it. ERROR_NEW_KIND");
    }

    #[test]
    fn the_other_faults_are_told_with_the_room_and_the_reason() {
        let app = app_in("en-US");
        for (status, key) in WITH_REASON {
            let said = app.cannot_play(&fault(status));
            assert!(said.starts_with("Den could not play Harbor Lights") && said.ends_with(app.t(key)), "{said}");
            // The machine is named only when reaching it was the trouble.
            assert_eq!(said.contains("music.example"), matches!(key, Key::CannotPlayConnect | Key::CannotPlayMissing), "{said}");
        }
        assert_eq!(app.cannot_play(&fault("ERROR_NEW_KIND")), "Den could not play Harbor Lights. ERROR_NEW_KIND");
        let own = PlaybackError { service_text: "Renew your plan.".into(), ..fault("ERROR_CANT_REACH_SERVER") };
        assert_eq!(app.cannot_play(&own), "Renew your plan.", "the service's own words before all others");
    }

    #[test]
    fn every_fault_is_shown_to_its_end_in_every_language() {
        let mut fonts = crate::text::Fonts::new();
        let text = crate::text::TextStyle { size: 12.0, weight: 400, color: crate::color::Color::rgb(0xffffff) };
        for locale in crate::strings::LOCALES {
            let app = app_in(locale);
            for status in WITH_SENTENCE.map(|f| f.0).into_iter().chain(WITH_REASON.map(|f| f.0)) {
                let long = PlaybackError {
                    room: "Upstairs Reading Room + 3".into(),
                    title: "The Long Way Down to the Water (Live)".into(),
                    service: "Tidewater Music and Radio".into(),
                    host: "streams-west.tidewater.example".into(),
                    ..fault(status)
                };
                let untitled = PlaybackError { title: String::new(), ..long.clone() };
                for words in [app.cannot_play(&long), app.cannot_play(&untitled)] {
                    let shown = crate::view::message_lines(&mut fonts, &words, text).concat();
                    assert_eq!(shown.replace(' ', ""), words.replace(' ', ""), "{locale}");
                    assert!(!words.contains(['{', '}']) && !words.contains("  "), "{locale}: {words}");
                }
            }
        }
    }
}
