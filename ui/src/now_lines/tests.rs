// SPDX-License-Identifier: AGPL-3.0-only

//! A transport of every kind, with what CR300 says of it. What is expected
//! was worked out by reading CR300 (house.js, Player.jsx, Queue.jsx,
//! Lyrics.jsx, Rooms.jsx and Sonora's lib/format.js, transport.js,
//! tvFormat.js, useElapsed.js), not by running this code. Every name in
//! it is made up.

use super::*;

const EN: Say = Say { locale: 0, utc_offset: 0 };

/// What CR300 shows for one transport.
struct Case {
    name: &'static str,
    tr: Transport,
    provider: Option<Provider>,
    /// nowLines: every line it has, each with what it is.
    lines: &'static [(Key, &'static str)],
    /// The lines Now Playing draws.
    drawn: &'static [&'static str],
    /// nowSummary's title and sub.
    summary: (&'static str, &'static str),
    /// The room's row at Home.
    room: &'static str,
    /// The source and the place in the queue.
    source: &'static str,
    /// The station beside or under the source.
    station: &'static str,
}

fn tr(f: impl FnOnce(&mut Transport)) -> Transport {
    let mut t = Transport { can_pause: true, can_seek: true, ..Default::default() };
    f(&mut t);
    t
}

/// A song of the room's own queue, from a service.
fn queue_song(t: &mut Transport) {
    t.state = "PLAYING".into();
    t.source = "queue".into();
    t.media_uri = "x-rincon-queue:RINCON_TEST01#0".into();
    t.track_uri = "x-sonos-http:track%3a1.mp4?sid=9&sn=1".into();
    t.title = "Low Tide".into();
    t.artist = "Ada Kestrel".into();
    t.album = "Field Notes".into();
    t.track_number = 3;
    t.queue_length = 12;
    t.track_duration = "0:03:27".into();
    t.service_name = "Harbor Music".into();
    t.service_id = Some(9);
}

/// A station that plays what is on air: a broadcast.
fn broadcast_station(t: &mut Transport) {
    t.state = "PLAYING".into();
    t.source = "radio".into();
    t.media_uri = "x-sonosapi-stream:s100?sid=254&flags=8224".into();
    t.track_uri = "x-rincon-mp3radio://stream.example.org/harbor".into();
    t.title = "Harbor FM".into();
    t.container_title = "Harbor FM".into();
    t.service_name = "Pier Radio".into();
    t.service_id = Some(254);
    t.can_pause = false;
    t.can_seek = false;
}

/// A service's station that hands over a song at a time.
fn service_radio(t: &mut Transport) {
    t.state = "PLAYING".into();
    t.source = "service_track".into();
    t.media_uri = "x-sonosapi-radio:station%3a42?sid=9&flags=8296".into();
    t.track_uri = "x-sonos-http:track%3a7.mp4?sid=9".into();
    t.title = "Glass Harbor".into();
    t.artist = "The Low Tides".into();
    t.album = "Window Seat".into();
    t.container_title = "Quiet Hours Radio".into();
    t.service_name = "Harbor Music".into();
    t.service_id = Some(9);
    t.track_number = 1;
    t.track_duration = "0:04:02".into();
    t.can_seek = false;
}

fn tv(t: &mut Transport) {
    t.state = "PLAYING".into();
    t.source = "tv".into();
    t.media_uri = "x-sonos-htastream:RINCON_TEST03:spdif".into();
    t.track_uri = "x-sonos-htastream:RINCON_TEST03:spdif".into();
    t.container_title = "RINCON_TEST03".into();
}

fn book(t: &mut Transport) {
    t.state = "PLAYING".into();
    t.source = "service_track".into();
    t.media_uri = "x-rincon-cpcontainer:book%3a5?sid=31".into();
    t.track_uri = "x-sonos-http:chapter%3a4.mp3?sid=31".into();
    t.track_kind = "audiobook".into();
    t.title = "Chapter 4".into();
    t.artist = "Ada Kestrel".into();
    t.narrator = "June Marsh".into();
    t.book = "The Long Shore".into();
    t.container_title = "The Long Shore".into();
    t.service_name = "Shelf Audio".into();
    t.service_id = Some(31);
    t.track_duration = "0:21:10".into();
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a queue's song with its album",
            tr: tr(queue_song),
            provider: None,
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel"), (Key::InfoAlbum, "Field Notes")],
            drawn: &["Low Tide", "Ada Kestrel", "Field Notes"],
            summary: ("Low Tide", "Ada Kestrel \u{b7} Field Notes"),
            room: "Low Tide \u{b7} Ada Kestrel \u{b7} Field Notes",
            source: "Harbor Music  \u{b7}  3 / 12",
            station: "",
        },
        Case {
            name: "a queue's song with no album, from the library",
            tr: tr(|t| {
                queue_song(t);
                t.album.clear();
                t.service_name.clear();
                t.service_id = None;
                t.track_uri = "x-file-cifs://nas/music/low-tide.flac".into();
                t.track_number = 1;
                t.queue_length = 4;
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel")],
            drawn: &["Low Tide", "Ada Kestrel"],
            summary: ("Low Tide", "Ada Kestrel"),
            room: "Low Tide \u{b7} Ada Kestrel",
            source: "Queue  \u{b7}  1 / 4",
            station: "",
        },
        Case {
            // Nothing to say of it: Now Playing reads as a room with no
            // music, and has no place in the queue either.
            name: "a library file with no title",
            tr: tr(|t| {
                queue_song(t);
                t.title.clear();
                t.artist.clear();
                t.album.clear();
                t.service_name.clear();
                t.track_uri = "x-file-cifs://nas/music/untitled.flac".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "Queue",
            station: "",
        },
        Case {
            name: "a broadcast with only its name",
            tr: tr(broadcast_station),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", ""),
            room: "Harbor FM",
            source: "Pier Radio",
            station: "",
        },
        Case {
            name: "a broadcast with its stream's text",
            tr: tr(|t| {
                broadcast_station(t);
                t.stream_content = "Night Tide - Shoreline".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM"), (Key::LineInformation, "Night Tide - Shoreline")],
            drawn: &["Harbor FM", "Night Tide - Shoreline"],
            summary: ("Harbor FM", "Night Tide - Shoreline"),
            room: "Harbor FM \u{b7} Night Tide - Shoreline",
            source: "Pier Radio",
            station: "",
        },
        Case {
            name: "a broadcast with the show on air and its stream's text",
            tr: tr(|t| {
                broadcast_station(t);
                t.stream_show = "The Morning Tide".into();
                t.stream_content = "Night Tide - Shoreline".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM"), (Key::LineOnNow, "The Morning Tide"), (Key::LineInformation, "Night Tide - Shoreline")],
            drawn: &["Harbor FM", "The Morning Tide", "Night Tide - Shoreline"],
            summary: ("Harbor FM", "The Morning Tide"),
            room: "Harbor FM \u{b7} The Morning Tide",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // "Connecting..." is not on air: neither page prints it.
            name: "a broadcast still connecting",
            tr: tr(|t| {
                broadcast_station(t);
                t.state = "TRANSITIONING".into();
                t.stream_content = "ZPSTR_CONNECTING".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", ""),
            room: "Harbor FM",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // The keyed text is never printed; the song read from it is.
            // Five lines' worth, of which the first three are drawn.
            name: "a broadcast naming its song, with a show on air",
            tr: tr(|t| {
                broadcast_station(t);
                t.title = "Shoreline".into();
                t.artist = "Night Tide".into();
                t.stream_show = "The Morning Tide".into();
                t.stream_content = "TYPE=SNG|TITLE Shoreline|ARTIST Night Tide|ALBUM ".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM"), (Key::LineOnNow, "The Morning Tide"), (Key::InfoSong, "Shoreline"), (Key::InfoArtist, "Night Tide")],
            drawn: &["Harbor FM", "The Morning Tide", "Shoreline"],
            summary: ("Harbor FM", "The Morning Tide"),
            room: "Harbor FM \u{b7} The Morning Tide",
            source: "Pier Radio",
            station: "",
        },
        Case {
            name: "a broadcast naming its song, with no show",
            tr: tr(|t| {
                broadcast_station(t);
                t.title = "Shoreline".into();
                t.artist = "Night Tide".into();
                t.stream_content = "TYPE=SNG|TITLE Shoreline|ARTIST Night Tide|ALBUM ".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM"), (Key::InfoSong, "Shoreline"), (Key::InfoArtist, "Night Tide")],
            drawn: &["Harbor FM", "Shoreline", "Night Tide"],
            summary: ("Harbor FM", "Shoreline \u{b7} Night Tide"),
            room: "Harbor FM \u{b7} Shoreline \u{b7} Night Tide",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // An artist beside the station's own name as the title names
            // no song.
            name: "a broadcast whose title is its own name beside an artist",
            tr: tr(|t| {
                broadcast_station(t);
                t.artist = "Night Tide".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", ""),
            room: "Harbor FM",
            source: "Pier Radio",
            station: "",
        },
        Case {
            name: "a broadcast with no name, only its stream's text",
            tr: tr(|t| {
                broadcast_station(t);
                t.title.clear();
                t.container_title.clear();
                t.stream_content = "Night Tide - Shoreline".into();
            }),
            provider: None,
            lines: &[(Key::LineInformation, "Night Tide - Shoreline")],
            drawn: &["Night Tide - Shoreline"],
            summary: ("", "Night Tide - Shoreline"),
            room: "Night Tide - Shoreline",
            source: "Pier Radio",
            station: "",
        },
        Case {
            name: "a broadcast named by its title alone",
            tr: tr(|t| {
                broadcast_station(t);
                t.container_title.clear();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", ""),
            room: "Harbor FM",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // The station is said only under the service's name.
            name: "a service's radio handing over a song",
            tr: tr(service_radio),
            provider: None,
            lines: &[(Key::InfoSong, "Glass Harbor"), (Key::InfoArtist, "The Low Tides"), (Key::InfoAlbum, "Window Seat")],
            drawn: &["Glass Harbor", "The Low Tides", "Window Seat"],
            summary: ("Glass Harbor", "The Low Tides \u{b7} Window Seat"),
            room: "Glass Harbor \u{b7} The Low Tides \u{b7} Window Seat",
            source: "Harbor Music",
            station: "Quiet Hours Radio",
        },
        Case {
            // Whatever its letters' case, a station the page already
            // says is not said twice.
            name: "a service's radio whose album is the station's name",
            tr: tr(|t| {
                service_radio(t);
                t.album = "quiet hours RADIO ".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Glass Harbor"), (Key::InfoArtist, "The Low Tides"), (Key::InfoAlbum, "quiet hours RADIO ")],
            drawn: &["Glass Harbor", "The Low Tides", "quiet hours RADIO "],
            summary: ("Glass Harbor", "The Low Tides \u{b7} quiet hours RADIO "),
            room: "Glass Harbor \u{b7} The Low Tides \u{b7} quiet hours RADIO ",
            source: "Harbor Music",
            station: "",
        },
        Case {
            name: "a station held and stopped, named by its title",
            tr: tr(|t| {
                t.state = "STOPPED".into();
                t.source = "service_radio".into();
                t.media_uri = "x-sonosapi-radio:station%3a42?sid=9&flags=8296".into();
                t.title = "Quiet Hours Radio".into();
                t.container_title = "Quiet Hours Radio".into();
                t.service_name = "Harbor Music".into();
                t.service_id = Some(9);
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Quiet Hours Radio")],
            drawn: &["Quiet Hours Radio"],
            summary: ("Quiet Hours Radio", "Harbor Music"),
            room: "Quiet Hours Radio \u{b7} Harbor Music",
            source: "Harbor Music",
            station: "",
        },
        Case {
            // Its row names the station; Now Playing has nothing to say.
            name: "a station held and stopped, with no title",
            tr: tr(|t| {
                t.state = "STOPPED".into();
                t.source = "service_radio".into();
                t.media_uri = "x-sonosapi-radio:station%3a42?sid=9&flags=8296".into();
                t.container_title = "Quiet Hours Radio".into();
                t.service_name = "Harbor Music".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("Quiet Hours Radio", "Harbor Music"),
            room: "Quiet Hours Radio \u{b7} Harbor Music",
            source: "Harbor Music",
            station: "",
        },
        Case {
            name: "a broadcast held and stopped",
            tr: tr(|t| {
                broadcast_station(t);
                t.state = "STOPPED".into();
                t.source = "service_stream".into();
                t.track_uri.clear();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", "Pier Radio"),
            room: "Harbor FM \u{b7} Pier Radio",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // A station that is not a broadcast by its address: Now
            // Playing has its title and never its stream's text.
            name: "a radio address with a title and a stream's text",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "radio".into();
                t.media_uri = "x-rincon-mp3radio://stream.example.org/harbor".into();
                t.track_uri = "x-rincon-mp3radio://stream.example.org/harbor".into();
                t.title = "Harbor FM".into();
                t.container_title = "Harbor FM".into();
                t.stream_content = "Night Tide - Shoreline".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Harbor FM")],
            drawn: &["Harbor FM"],
            summary: ("Harbor FM", ""),
            room: "Harbor FM",
            source: "Radio",
            station: "",
        },
        Case {
            // The rooms list falls back on the stream's text, placeholder
            // and all; Now Playing has no line for it.
            name: "a radio address with no title, starting",
            tr: tr(|t| {
                t.state = "TRANSITIONING".into();
                t.source = "radio".into();
                t.media_uri = "x-rincon-mp3radio://stream.example.org/harbor".into();
                t.track_uri = "x-rincon-mp3radio://stream.example.org/harbor".into();
                t.stream_content = "ZPSTR_BUFFERING".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("Starting...", ""),
            room: "Starting...",
            source: "Radio",
            station: "",
        },
        Case {
            name: "an http stream with no title",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "http_stream".into();
                t.media_uri = "http://media.example.org/streams/Morning%20Mix.mp3?token=abc".into();
                t.track_uri = "http://media.example.org/streams/Morning%20Mix.mp3?token=abc".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Morning Mix.mp3?token=abc")],
            drawn: &["Morning Mix.mp3?token=abc"],
            summary: ("Morning Mix.mp3?token=abc", ""),
            room: "No Music Selected",
            source: "Network stream",
            station: "",
        },
        Case {
            name: "an http stream with a title and an artist",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "http_stream".into();
                t.media_uri = "https://media.example.org/say/1".into();
                t.track_uri = "https://media.example.org/say/1".into();
                t.title = "Morning Mix".into();
                t.artist = "Pale Harbor".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Morning Mix"), (Key::InfoArtist, "Pale Harbor")],
            drawn: &["Morning Mix", "Pale Harbor"],
            summary: ("Morning Mix", "Pale Harbor"),
            room: "Morning Mix \u{b7} Pale Harbor",
            source: "Network stream",
            station: "",
        },
        Case {
            name: "a line-in with nothing said of it",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "line_in".into();
                t.media_uri = "x-rincon-stream:RINCON_TEST02".into();
                t.track_uri = "x-rincon-stream:RINCON_TEST02".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("Line-in", ""),
            room: "Line-in",
            source: "Line-in",
            station: "",
        },
        Case {
            name: "a line-in with a title and the name of what is plugged in",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "line_in".into();
                t.media_uri = "x-rincon-stream:RINCON_TEST02".into();
                t.track_uri = "x-rincon-stream:RINCON_TEST02".into();
                t.title = "Line-In".into();
                t.container_title = "Turntable".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Line-In")],
            drawn: &["Line-In"],
            summary: ("Line-in", "Turntable"),
            room: "Line-in \u{b7} Turntable",
            source: "Line-in",
            station: "",
        },
        Case {
            name: "a television with a signal and a format the table names",
            tr: tr(|t| {
                tv(t);
                t.tv_input = "HDMI".into();
                t.tv_format_code = Some(84934718);
                t.tv_signal = Some(true);
                t.tv_signal_text = "Silence".into();
            }),
            provider: None,
            lines: &[(Key::SourceTv, "HDMI"), (Key::LineTvFormat, "Dolby Multichannel PCM 5.1")],
            drawn: &["HDMI", "Dolby Multichannel PCM 5.1"],
            summary: ("TV", "HDMI \u{b7} Dolby Multichannel PCM 5.1"),
            room: "TV \u{b7} HDMI \u{b7} Dolby Multichannel PCM 5.1",
            source: "TV",
            station: "",
        },
        Case {
            name: "a television with no signal",
            tr: tr(|t| {
                tv(t);
                t.tv_input = "HDMI".into();
                t.tv_format_code = Some(84934718);
                t.tv_signal = Some(false);
            }),
            provider: None,
            lines: &[(Key::SourceTv, "HDMI"), (Key::LineInformation, "No Signal")],
            drawn: &["HDMI", "No Signal"],
            summary: ("TV", "HDMI \u{b7} No Signal"),
            room: "TV \u{b7} HDMI \u{b7} No Signal",
            source: "TV",
            station: "",
        },
        Case {
            // A code not in the table: the speaker's own words for the
            // stream; with no input named, "TV" stands for it.
            name: "a television with no input named and a format not in the table",
            tr: tr(|t| {
                tv(t);
                t.tv_format_code = Some(1);
                t.tv_signal_text = "Stereo PCM".into();
            }),
            provider: None,
            lines: &[(Key::SourceTv, "TV"), (Key::LineTvFormat, "Stereo PCM")],
            drawn: &["TV", "Stereo PCM"],
            summary: ("TV", "Stereo PCM"),
            room: "TV \u{b7} Stereo PCM",
            source: "TV",
            station: "",
        },
        Case {
            name: "a television with nothing known of it",
            tr: tr(tv),
            provider: None,
            lines: &[(Key::SourceTv, "TV")],
            drawn: &["TV"],
            summary: ("TV", ""),
            room: "TV",
            source: "TV",
            station: "",
        },
        Case {
            // A session pushed in from another app, as an S2 room has it.
            name: "a Connect session with a source of its own",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "external_session".into();
                t.media_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into();
                t.track_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into();
                t.is_external_session = true;
                t.title = "Juniper Coast".into();
                t.artist = "Paper Satellites".into();
                t.album = "Low Orbit".into();
                t.track_number = 1;
                t.queue_length = 1;
                t.track_duration = "0:03:05".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Juniper Coast"), (Key::InfoArtist, "Paper Satellites"), (Key::InfoAlbum, "Low Orbit")],
            drawn: &["Juniper Coast", "Paper Satellites", "Low Orbit"],
            summary: ("Juniper Coast", "Paper Satellites \u{b7} Low Orbit"),
            room: "Juniper Coast \u{b7} Paper Satellites \u{b7} Low Orbit",
            source: "AirPlay or Spotify Connect",
            station: "",
        },
        Case {
            // An S1 room plays the session from a queue of its own, which
            // the speaker counts as one song: no place is shown.
            name: "a Connect session on a queue of its own",
            tr: tr(|t| {
                queue_song(t);
                t.media_uri = "x-rincon-queue:RINCON_TEST05#vli".into();
                t.track_uri = "x-sonos-spotify:spotify%3atrack%3aabc?sid=12".into();
                t.service_name = "Tidewater".into();
                t.track_number = 1;
                t.queue_length = 1;
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel"), (Key::InfoAlbum, "Field Notes")],
            drawn: &["Low Tide", "Ada Kestrel", "Field Notes"],
            summary: ("Low Tide", "Ada Kestrel \u{b7} Field Notes"),
            room: "Low Tide \u{b7} Ada Kestrel \u{b7} Field Notes",
            source: "Tidewater",
            station: "",
        },
        Case {
            // A session's address kept after it ended: a room with no
            // music, on both pages.
            name: "a Connect session that has ended",
            tr: tr(|t| {
                t.state = "STOPPED".into();
                t.source = "external_session".into();
                t.media_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into();
                t.track_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into();
                t.is_external_session = true;
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "AirPlay or Spotify Connect",
            station: "",
        },
        Case {
            name: "a book's chapter as the speaker has it",
            tr: tr(book),
            provider: None,
            lines: &[(Key::LineChapter, "Chapter 4"), (Key::InfoAuthor, "Ada Kestrel"), (Key::LineNarrator, "June Marsh"), (Key::InfoBook, "The Long Shore")],
            drawn: &["Chapter 4", "Ada Kestrel", "June Marsh"],
            summary: ("Chapter 4", "Ada Kestrel"),
            room: "Chapter 4 \u{b7} Ada Kestrel",
            source: "Shelf Audio",
            station: "",
        },
        Case {
            // The service's words come before the speaker's.
            name: "a book's chapter as the service has it",
            tr: tr(book),
            provider: Some(Provider { title: "4: The Crossing".into(), author: "A. Kestrel".into(), narrator: "J. Marsh".into(), book: "The Long Shore (Unabridged)".into(), ..Default::default() }),
            lines: &[(Key::LineChapter, "4: The Crossing"), (Key::InfoAuthor, "A. Kestrel"), (Key::LineNarrator, "J. Marsh"), (Key::InfoBook, "The Long Shore (Unabridged)")],
            drawn: &["4: The Crossing", "A. Kestrel", "J. Marsh"],
            summary: ("Chapter 4", "Ada Kestrel"),
            room: "Chapter 4 \u{b7} Ada Kestrel",
            source: "Shelf Audio",
            station: "",
        },
        Case {
            // With neither a narrator nor a book named, the book is the
            // container.
            name: "a chapter the service alone calls one",
            tr: tr(|t| {
                book(t);
                t.track_kind.clear();
                t.narrator.clear();
                t.book.clear();
            }),
            provider: Some(Provider { author: "A. Kestrel".into(), ..Default::default() }),
            lines: &[(Key::LineChapter, "Chapter 4"), (Key::InfoAuthor, "A. Kestrel"), (Key::InfoBook, "The Long Shore")],
            drawn: &["Chapter 4", "A. Kestrel", "The Long Shore"],
            summary: ("Chapter 4", "Ada Kestrel"),
            room: "Chapter 4 \u{b7} Ada Kestrel",
            source: "Shelf Audio",
            station: "",
        },
        Case {
            // From the queue a chapter is a song like any other.
            name: "a book's chapter in the queue",
            tr: tr(|t| {
                queue_song(t);
                t.track_kind = "audiobook".into();
                t.narrator = "June Marsh".into();
            }),
            provider: Some(Provider { author: "A. Kestrel".into(), narrator: "J. Marsh".into(), ..Default::default() }),
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel"), (Key::InfoAlbum, "Field Notes")],
            drawn: &["Low Tide", "Ada Kestrel", "Field Notes"],
            summary: ("Low Tide", "Ada Kestrel \u{b7} Field Notes"),
            room: "Low Tide \u{b7} Ada Kestrel \u{b7} Field Notes",
            source: "Harbor Music  \u{b7}  3 / 12",
            station: "",
        },
        Case {
            // The speaker's entry has no artist or album; the service
            // names the podcast and the day. The rooms list has no
            // service to ask and keeps the speaker's words.
            name: "a podcast's episode",
            tr: tr(|t| {
                queue_song(t);
                t.title = "Episode 12".into();
                t.artist.clear();
                t.album.clear();
                t.service_name = "Pier Casts".into();
            }),
            provider: Some(Provider { semantic_type: "episode.podcast".into(), title: "Episode 12: Tides".into(), podcast: "The Shoreline Hour".into(), release_date: "2026-03-09T08:00:00Z".into(), ..Default::default() }),
            lines: &[(Key::InfoEpisode, "Episode 12: Tides"), (Key::InfoPodcast, "The Shoreline Hour"), (Key::LineReleaseDate, "Mar 9, 2026")],
            drawn: &["Episode 12: Tides", "The Shoreline Hour", "Mar 9, 2026"],
            summary: ("Episode 12", ""),
            room: "Episode 12",
            source: "Pier Casts  \u{b7}  3 / 12",
            station: "",
        },
        Case {
            // A service with no podcast's name gives the artist; year 1
            // is no date.
            name: "an episode with no podcast named and no day",
            tr: tr(|t| {
                queue_song(t);
                t.title = "Episode 12".into();
                t.artist.clear();
                t.album.clear();
            }),
            provider: Some(Provider { semantic_type: "episode.podcast".into(), artist: "Pier Audio".into(), release_date: "0001-01-01T00:00:00Z".into(), ..Default::default() }),
            lines: &[(Key::InfoEpisode, "Episode 12"), (Key::InfoPodcast, "Pier Audio")],
            drawn: &["Episode 12", "Pier Audio"],
            summary: ("Episode 12", ""),
            room: "Episode 12",
            source: "Harbor Music  \u{b7}  3 / 12",
            station: "",
        },
        Case {
            // What the service says of a song changes nothing.
            name: "a song the service was asked about",
            tr: tr(queue_song),
            provider: Some(Provider { semantic_type: "track".into(), title: "Low Tide (Remastered)".into(), artist: "A. Kestrel".into(), ..Default::default() }),
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel"), (Key::InfoAlbum, "Field Notes")],
            drawn: &["Low Tide", "Ada Kestrel", "Field Notes"],
            summary: ("Low Tide", "Ada Kestrel \u{b7} Field Notes"),
            room: "Low Tide \u{b7} Ada Kestrel \u{b7} Field Notes",
            source: "Harbor Music  \u{b7}  3 / 12",
            station: "",
        },
        Case {
            name: "an idle room",
            tr: tr(|t| {
                t.state = "STOPPED".into();
                t.source = "idle".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "Idle",
            station: "",
        },
        Case {
            name: "a room nothing is known of",
            tr: Transport::default(),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "",
            station: "",
        },
        Case {
            // A queue with songs and none of them current.
            name: "a queue stopped with no song in hand",
            tr: tr(|t| {
                t.state = "STOPPED".into();
                t.source = "queue".into();
                t.media_uri = "x-rincon-queue:RINCON_TEST01#0".into();
                t.queue_length = 5;
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "Queue",
            station: "",
        },
        Case {
            name: "a room following another",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "grouped".into();
                t.media_uri = "x-rincon:RINCON_TEST01".into();
            }),
            provider: None,
            lines: &[],
            drawn: &["[No music selected]"],
            summary: ("", ""),
            room: "No Music Selected",
            source: "Grouped",
            station: "",
        },
        Case {
            // The player's own room playing a list: a queue like a
            // speaker's.
            name: "this device playing a track of a list",
            tr: tr(|t| {
                queue_song(t);
                t.media_uri = "x-rincon-queue:LOCAL#0".into();
                t.track_uri = "http://127.0.0.1:50205/api/stream/audio/k1".into();
                t.track_number = 2;
                t.queue_length = 5;
            }),
            provider: None,
            lines: &[(Key::InfoSong, "Low Tide"), (Key::InfoArtist, "Ada Kestrel"), (Key::InfoAlbum, "Field Notes")],
            drawn: &["Low Tide", "Ada Kestrel", "Field Notes"],
            summary: ("Low Tide", "Ada Kestrel \u{b7} Field Notes"),
            room: "Low Tide \u{b7} Ada Kestrel \u{b7} Field Notes",
            source: "Harbor Music  \u{b7}  2 / 5",
            station: "",
        },
        Case {
            // The player's own room on a service's broadcast, with the
            // show on air and what the stream says is on.
            name: "this device playing a broadcast",
            tr: tr(|t| {
                broadcast_station(t);
                t.track_uri = "/api/stream/audio/k7".into();
                t.can_pause = true;
                t.stream_show = "The Morning Tide".into();
                t.stream_content = "Night Tide - Shoreline".into();
            }),
            provider: None,
            lines: &[(Key::LineStation, "Harbor FM"), (Key::LineOnNow, "The Morning Tide"), (Key::LineInformation, "Night Tide - Shoreline")],
            drawn: &["Harbor FM", "The Morning Tide", "Night Tide - Shoreline"],
            summary: ("Harbor FM", "The Morning Tide"),
            room: "Harbor FM \u{b7} The Morning Tide",
            source: "Pier Radio",
            station: "",
        },
        Case {
            // The tuner: its name over the frequency, as a title and an
            // artist.
            name: "this device playing FM radio",
            tr: tr(|t| {
                t.state = "PLAYING".into();
                t.source = "radio".into();
                t.track_uri = "fm:98500".into();
                t.title = "FM Radio".into();
                t.artist = "98.5 MHz".into();
            }),
            provider: None,
            lines: &[(Key::InfoSong, "FM Radio"), (Key::InfoArtist, "98.5 MHz")],
            drawn: &["FM Radio", "98.5 MHz"],
            summary: ("FM Radio", "98.5 MHz"),
            room: "FM Radio \u{b7} 98.5 MHz",
            source: "Radio",
            station: "",
        },
    ]
}

#[test]
fn every_kind_of_source_reads_as_cr300_reads_it() {
    for case in cases() {
        let name = case.name;
        let provider = case.provider.as_ref();
        let lines = now_lines(&case.tr, provider, &EN);
        let had: Vec<(Key, &str)> = lines.iter().map(|(key, value)| (*key, value.as_str())).collect();
        assert_eq!(had, case.lines, "{name}: the lines");
        assert_eq!(now_values(&case.tr, provider, &EN), case.drawn, "{name}: the lines drawn");
        let (title, sub) = now_summary(&case.tr, &EN);
        assert_eq!((title.as_str(), sub.as_str()), case.summary, "{name}: the summary");
        assert_eq!(room_line(&case.tr, &EN), case.room, "{name}: the room's row");
        assert_eq!(source_line(&case.tr, shown(&case.tr, &lines), &EN), case.source, "{name}: the source");
        assert_eq!(station_line(&case.tr, provider, &EN), case.station, "{name}: the station");
    }
}

#[test]
fn an_http_stream_with_no_title_has_no_music_by_the_rooms_list() {
    // CR300's hasMusic asks for a title, a stream's text, a queue or an
    // input, and a bare address has none of them: its row reads "No Music
    // Selected" while Now Playing shows the file's name.
    let t = tr(|t| {
        t.source = "http_stream".into();
        t.track_uri = "http://media.example.org/a.mp3".into();
    });
    assert!(!crate::model::has_music(&t));
    assert_eq!(now_values(&t, None, &EN), ["a.mp3"]);
}

#[test]
fn a_streams_text_is_said_as_sonora_says_it() {
    assert_eq!(stream_text("Night Tide - Shoreline", &EN), "Night Tide - Shoreline");
    assert_eq!(stream_text("ZPSTR_CONNECTING", &EN), "Connecting...");
    assert_eq!(stream_text(" ZPSTR_BUFFERING ", &EN), "Starting...");
    assert_eq!(stream_text("ZPSTR_STARTING", &EN), "Starting...");
    assert_eq!(stream_text("ZPSTR_SOMETHING_NEW", &EN), "Something new...");
    // Not the speaker's token: as it came.
    assert_eq!(stream_text("ZPSTR_not a token", &EN), "ZPSTR_not a token");
    assert_eq!(stream_text("TYPE=SNG|TITLE Shoreline|ARTIST Night Tide|ALBUM ", &EN), "");
    assert_eq!(stream_text("TYPE=news at nine", &EN), "TYPE=news at nine");
    assert!(placeholder(" ZPSTR_not a token") && !placeholder("Night Tide"));
    let german = Say { locale: crate::strings::locale_index("de-DE"), utc_offset: 0 };
    assert_ne!(stream_text("ZPSTR_CONNECTING", &german), "Connecting...");
}

#[test]
fn a_stream_with_no_title_is_named_by_its_file() {
    assert_eq!(stream_file_name("http://media.example.org/streams/Morning%20Mix.mp3?token=abc"), "Morning Mix.mp3?token=abc");
    assert_eq!(stream_file_name("HTTPS://Media.Example.org:8000/"), "media.example.org:8000");
    assert_eq!(stream_file_name("https://media.example.org/live/#now"), "live");
    assert_eq!(stream_file_name("http://media.example.org/a/b.aac?"), "b.aac");
    assert_eq!(stream_file_name("x-rincon-mp3radio://media.example.org/live"), "");
    assert_eq!(stream_file_name("x-file-cifs://nas/music/a.flac"), "");
    assert_eq!(stream_file_name(""), "");
    // A name that will not decode: the address's last part as it is.
    assert_eq!(stream_file_name("http://media.example.org/a/%ff%fe.mp3"), "%ff%fe.mp3");
}

#[test]
fn the_station_is_said_once_and_only_for_a_station() {
    let radio = tr(service_radio);
    assert_eq!(station_of(&radio, &["Harbor Music", "Glass Harbor"]), "Quiet Hours Radio");
    assert_eq!(station_of(&radio, &["Harbor Music", " quiet hours radio"]), "");
    // By its source alone, or by what the room was set to play alone.
    for media in ["x-sonosapi-radio:a", "x-sonosapi-stream:a", "x-sonosapi-hls:a", "x-rincon-mp3radio://a", "aac://a", "hls-radio:a"] {
        let t = tr(|t| { t.source = "service_track".into(); t.media_uri = media.into(); t.container_title = " Quiet Hours Radio ".into(); });
        assert_eq!(station_of(&t, &[]), "Quiet Hours Radio", "{media}");
    }
    for source in ["radio", "service_radio", "service_stream", "service_hls"] {
        let t = tr(|t| { t.source = source.into(); t.container_title = "Quiet Hours Radio".into(); });
        assert_eq!(station_of(&t, &[]), "Quiet Hours Radio", "{source}");
    }
    // A queue's container, a book's and a static HLS item's are no station.
    for (source, media) in [("queue", "x-rincon-queue:RINCON_TEST01#0"), ("service_track", "x-rincon-cpcontainer:book"), ("service_track", "x-sonosapi-hls-static:a")] {
        let t = tr(|t| { t.source = source.into(); t.media_uri = media.into(); t.container_title = "Field Notes".into(); });
        assert_eq!(station_of(&t, &[]), "", "{media}");
    }
    // Nothing while Now Playing has nothing to show.
    let held = tr(|t| { t.source = "service_radio".into(); t.media_uri = "x-sonosapi-radio:a".into(); t.container_title = "Quiet Hours Radio".into(); });
    assert_eq!(station_line(&held, None, &EN), "");
}

#[test]
fn the_place_in_the_queue_shows_only_for_the_rooms_own_queue() {
    let song = tr(queue_song);
    assert_eq!(place(&song, true), "3 / 12");
    assert_eq!(place(&song, false), "", "nothing to show: no place");
    assert_eq!(place(&tr(|t| { queue_song(t); t.track_number = 0; }), true), "");
    assert_eq!(place(&tr(|t| { queue_song(t); t.queue_length = 0; }), true), "");
    assert_eq!(place(&tr(|t| { queue_song(t); t.media_uri = "x-rincon-queue:RINCON_TEST05#vli".into(); }), true), "");
    // A service's radio counts its songs too, and is no queue.
    assert_eq!(place(&tr(|t| { service_radio(t); t.queue_length = 20; }), true), "");
}

#[test]
fn the_songs_beside_this_one_are_the_queues_or_the_sessions() {
    let song = tr(queue_song);
    assert_eq!(next_track(&song), Next::Queue(3), "the queue's fourth song, counted from 0");
    assert_eq!(previous_track(&song), Some(1));
    let first = tr(|t| { queue_song(t); t.track_number = 1; });
    assert_eq!((next_track(&first), previous_track(&first)), (Next::Queue(1), None));
    // A Connect session: what the speaker says comes next, and nothing
    // before; with nothing said, nothing.
    let session = tr(|t| {
        queue_song(t);
        t.media_uri = "x-rincon-queue:RINCON_TEST05#vli".into();
        t.next_title = "Juniper Coast".into();
        t.next_artist = "Paper Satellites".into();
    });
    assert_eq!(next_track(&session), Next::Said("Juniper Coast \u{b7} Paper Satellites".into()));
    assert_eq!(previous_track(&session), None);
    let pushed = tr(|t| { t.source = "external_session".into(); t.media_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into(); t.next_title = "Juniper Coast".into(); });
    assert_eq!(next_track(&pushed), Next::Said("Juniper Coast".into()));
    assert_eq!(next_track(&tr(|t| { t.source = "external_session".into(); t.media_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into(); })), Next::None);
    // A station has neither, whatever the speaker says.
    let radio = tr(|t| { service_radio(t); t.next_title = "Juniper Coast".into(); });
    assert_eq!((next_track(&radio), previous_track(&radio)), (Next::None, None));
    // The lyrics page asks only that the source is a queue.
    assert_eq!(lyrics_around(&song), (Some(1), Some(3)));
    assert_eq!(lyrics_around(&first), (None, Some(1)));
    assert_eq!(lyrics_around(&session), (Some(1), Some(3)));
    assert_eq!(lyrics_around(&radio), (None, None));
    assert_eq!(named("Juniper Coast", ""), "Juniper Coast");
    assert_eq!(named("", "Paper Satellites"), "Paper Satellites");
}

#[test]
fn the_queue_page_says_when_the_queue_is_not_what_plays() {
    let song = tr(queue_song);
    assert_eq!(queue_heading(&song, &EN), "Queue");
    assert_eq!(queue_from(&song, &EN), "Harbor Music  \u{b7}  3 / 12");
    // A station plays, the queue waiting beside it.
    let radio = tr(|t| { service_radio(t); t.queue_length = 12; });
    assert_eq!(queue_heading(&radio, &EN), "Queue (Not in Use)");
    assert_eq!(queue_from(&radio, &EN), "");
    // A Connect session on a queue of its own is not the room's queue; one
    // pushed in as a source of its own counts as in use, with no place.
    let session = tr(|t| { queue_song(t); t.media_uri = "x-rincon-queue:RINCON_TEST05#vli".into(); });
    assert_eq!(queue_heading(&session, &EN), "Queue (Not in Use)");
    let pushed = tr(|t| { t.source = "external_session".into(); t.media_uri = "x-sonos-vli:RINCON_TEST04:2,spotify:abc".into(); t.track_uri = t.media_uri.clone(); t.track_number = 1; t.queue_length = 1; });
    assert_eq!(queue_heading(&pushed, &EN), "Queue");
    assert_eq!(queue_from(&pushed, &EN), "AirPlay or Spotify Connect");
    // Nothing loaded: the queue is not "not in use".
    assert_eq!(queue_heading(&tr(|t| t.source = "idle".into()), &EN), "Queue");
    assert_eq!(queue_from(&tr(|t| t.source = "idle".into()), &EN), "");
    // A queue stopped with no song in hand: its name alone.
    assert_eq!(queue_from(&tr(|t| { t.source = "queue".into(); t.queue_length = 5; }), &EN), "Queue");
}

#[test]
fn the_place_in_the_song_is_said_as_cr300s_seek_says_it() {
    let song = tr(queue_song);
    assert_eq!(seek(&song, 62.4, &EN), ("1:02".to_owned(), "-2:25".to_owned(), 62.0 / 207.0));
    assert_eq!(seek(&song, 500.0, &EN), ("3:27".to_owned(), "-0:00".to_owned(), 1.0));
    assert!(seekable(&song));
    assert!(!seekable(&tr(|t| { queue_song(t); t.state = "STOPPED".into(); })));
    assert!(!seekable(&tr(|t| { queue_song(t); t.can_seek = false; })));
    // A broadcast is live whatever length the speaker reports for it:
    // "Live", no time left, and its line whole while it plays.
    let station = tr(|t| { broadcast_station(t); t.track_duration = "0:00:30".into(); t.can_seek = true; });
    assert_eq!(seek(&station, 12.0, &EN), ("Live".to_owned(), "--:--".to_owned(), 1.0));
    assert!(!seekable(&station) && live(&station) && duration(&station) == 0.0);
    let hls = tr(|t| { service_radio(t); t.media_uri = "x-sonosapi-hls:a?sid=9".into(); });
    assert!(live(&hls));
    // An item of fixed length served as HLS has a place worth drawing.
    let fixed = tr(|t| { service_radio(t); t.media_uri = "x-sonosapi-hls-static:a?sid=9".into(); });
    assert!(!live(&fixed) && duration(&fixed) == 242.0);
    // Buffering or paused, its line is empty.
    assert_eq!(seek(&tr(|t| { broadcast_station(t); t.state = "TRANSITIONING".into(); }), 0.0, &EN).2, 0.0);
    for length in ["", "0:00:00", "NOT_IMPLEMENTED"] {
        let t = tr(|t| { broadcast_station(t); t.media_uri = "x-rincon-mp3radio://a".into(); t.track_duration = length.into(); });
        assert_eq!(seek(&t, 0.0, &EN), ("Live".to_owned(), "--:--".to_owned(), 1.0), "{length:?}");
    }
    // A soundbar on TV is a stream with no end like any other.
    assert_eq!(seek(&tr(tv), 0.0, &EN), ("Live".to_owned(), "--:--".to_owned(), 1.0));
    // Nothing loaded: no times at all.
    assert_eq!(seek(&tr(|t| t.source = "idle".into()), 0.0, &EN), ("--:--".to_owned(), "--:--".to_owned(), 0.0));
}

#[test]
fn the_audios_tags_show_while_a_track_plays_or_is_paused() {
    let flac = |state: &str| {
        tr(|t| {
            queue_song(t);
            t.state = state.into();
            t.audio_codec = "flac".into();
            t.audio_bitrate = 900.0;
        })
    };
    assert!(format_tags(&flac("PLAYING")).is_some());
    assert!(format_tags(&flac("TRANSITIONING")).is_some());
    assert!(format_tags(&flac("PAUSED_PLAYBACK")).is_some());
    assert!(format_tags(&flac("STOPPED")).is_none());
    assert!(format_tags(&tr(|t| { tv(t); t.audio_codec = "ac3".into(); })).is_none());
}

#[test]
fn a_room_sounds_while_it_plays_unless_it_is_a_tv_with_no_signal() {
    assert!(sounding(&tr(queue_song)));
    assert!(sounding(&tr(|t| { queue_song(t); t.state = "TRANSITIONING".into(); })));
    assert!(!sounding(&tr(|t| { queue_song(t); t.state = "PAUSED_PLAYBACK".into(); })));
    assert!(sounding(&tr(tv)));
    let silent = tr(|t| { tv(t); t.tv_signal = Some(false); });
    assert!(playing(&silent) && !sounding(&silent));
}

#[test]
fn group_rooms_says_its_music_in_two_lines() {
    let lines = |t: &Transport| group_line(t, &EN);
    assert_eq!(lines(&tr(queue_song)), "Low Tide \u{b7} Ada Kestrel");
    // A broadcast with no song of its own: its source over its name.
    assert_eq!(lines(&tr(broadcast_station)), "Radio \u{b7} Harbor FM");
    // Naming a song with an artist, the song.
    assert_eq!(lines(&tr(|t| { broadcast_station(t); t.title = "Shoreline".into(); t.artist = "Night Tide".into(); })), "Shoreline \u{b7} Night Tide");
    // A service's radio held is its name alone; handing over a song, the song.
    let held = tr(|t| { t.source = "service_radio".into(); t.media_uri = "x-sonosapi-radio:a".into(); t.title = "Quiet Hours Radio".into(); t.container_title = "Quiet Hours Radio".into(); });
    assert_eq!(lines(&held), "Quiet Hours Radio");
    assert_eq!(lines(&tr(service_radio)), "Glass Harbor \u{b7} The Low Tides");
    // An HLS radio station keeps its line though the speaker names a song.
    let hls = tr(|t| { t.source = "radio".into(); t.track_uri = "hls-radio:https://media.example.org/a.m3u8".into(); t.title = "Shoreline".into(); t.artist = "Night Tide".into(); t.container_title = "Harbor Hits".into(); });
    assert_eq!(lines(&hls), "Radio \u{b7} Harbor Hits");
    assert_eq!(lines(&tr(|t| { tv(t); t.tv_input = "HDMI".into(); t.tv_signal = Some(false); })), "TV \u{b7} HDMI");
    assert_eq!(lines(&tr(tv)), "TV");
    // No title: the stream's words, else the file's name, else no music.
    assert_eq!(lines(&tr(|t| { t.source = "http_stream".into(); t.stream_content = "ZPSTR_CONNECTING".into(); })), "Connecting...");
    assert_eq!(lines(&tr(|t| { t.source = "http_stream".into(); t.track_uri = "http://media.example.org/a.mp3".into(); })), "a.mp3");
    assert_eq!(lines(&tr(|t| t.source = "idle".into())), "No Music Selected");
}

#[test]
fn an_episodes_day_is_written_as_the_language_writes_dates() {
    let at = |locale: &str, utc_offset: i32| Say { locale: crate::strings::locale_index(locale), utc_offset };
    assert_eq!(medium_date("2026-03-09T08:00:00Z", &EN), "Mar 9, 2026");
    assert_eq!(medium_date("2026-03-09T08:00:00Z", &at("de-DE", 60)), "09.03.2026");
    assert_eq!(medium_date("2026-03-09T08:00:00Z", &at("ja-JP", 540)), "2026/03/09");
    assert_eq!(medium_date("2026-12-31T23:30:00.000Z", &at("fr-FR", 60)), "1 janv. 2027");
    // A day alone is that day at Greenwich, which is the evening before
    // to the west of it.
    assert_eq!(medium_date("2026-03-09", &at("en-US", -480)), "Mar 8, 2026");
    assert_eq!(medium_date("2026-03-09", &at("en-US", 600)), "Mar 9, 2026");
    // A time with no zone is the clock's own; one with a zone is carried
    // over to it.
    assert_eq!(medium_date("2026-03-09T23:30:00", &at("en-US", -480)), "Mar 9, 2026");
    assert_eq!(medium_date("2026-03-09T23:30:00+02:00", &at("en-US", 600)), "Mar 10, 2026");
    assert_eq!(medium_date("2026-03-09T01:00:00-05:00", &at("en-US", -480)), "Mar 8, 2026");
    assert_eq!(medium_date("soon", &EN), "");
    assert_eq!(medium_date("", &EN), "");
}

#[test]
fn an_address_is_put_by_before_anything_is_said() {
    // Sonora Pocket's own rule, laid over CR300's: a speaker that has
    // not read a song's tags yet gives the song's address as its title.
    let raw = tr(|t| { queue_song(t); t.title = "x-sonos-http:track%3a1.mp4?sid=9".into(); });
    let clean = without_addresses(&raw);
    assert_eq!(now_values(&clean, None, &EN), ["Ada Kestrel", "Field Notes"]);
    assert!(matches!(without_addresses(&tr(queue_song)), Cow::Borrowed(_)));
}

#[test]
fn a_style_in_motion_is_told_the_album_or_the_station_or_the_song() {
    assert_eq!(motion_subject(&tr(queue_song)), "Field Notes");
    assert_eq!(motion_subject(&tr(broadcast_station)), "Harbor FM");
    assert_eq!(motion_subject(&tr(|t| t.title = "Low Tide".into())), "Low Tide");
}
