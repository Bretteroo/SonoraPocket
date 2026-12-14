// SPDX-License-Identifier: AGPL-3.0-only

//! A made-up household for the simulator's demo mode and for tests.

use crate::model::State;

/// State as the backend would send it, with invented rooms and music.
pub fn state() -> State {
    serde_json::from_str(STATE).expect("the sample state parses")
}

pub const STATE: &str = r#"{
  "households": [{"id": "Sonos_SAMPLE", "generation": "S2",
    "zone_uuids": ["RINCON_SAMPLE01", "RINCON_SAMPLE02", "RINCON_SAMPLE03", "RINCON_SAMPLE04", "RINCON_SAMPLE05", "RINCON_SAMPLE06", "RINCON_SAMPLE07", "RINCON_SAMPLE08"]}],
  "groups": [
    {"id": "g1", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE01", "members": ["RINCON_SAMPLE01"], "name": "Hall"},
    {"id": "g2", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE02", "members": ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "name": "Gym + 1"},
    {"id": "g3", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE04", "members": ["RINCON_SAMPLE04"], "name": "Porch"},
    {"id": "g4", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE05", "members": ["RINCON_SAMPLE05"], "name": "Study"},
    {"id": "g5", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE06", "members": ["RINCON_SAMPLE06"], "name": "Studio"},
    {"id": "g6", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE07", "members": ["RINCON_SAMPLE07"], "name": "Garage"},
    {"id": "g7", "household": "Sonos_SAMPLE", "coordinator": "RINCON_SAMPLE08", "members": ["RINCON_SAMPLE08"], "name": "Den"}
  ],
  "zones": [
    {"uuid": "RINCON_SAMPLE01", "name": "Hall", "host": "192.0.2.11", "online": true, "volume": 18, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE01"], "group_volume": 18,
     "transport": {"state": "PAUSED_PLAYBACK", "source": "service_track", "title": "Slow Weather", "artist": "Ada Kestrel", "album": "Field Notes",
       "rel_time": "0:01:12", "track_duration": "0:04:05", "track_number": 2, "queue_length": 9, "media_uri": "x-rincon-queue:RINCON_SAMPLE01#0",
       "play_mode": "NORMAL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE02", "name": "Gym", "host": "192.0.2.12", "online": true, "volume": 30, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "group_volume": 27,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "service_track", "title": "Small Hours", "artist": "Pale Harbor", "album": "Sunday Arcade",
       "rel_time": "0:00:40", "track_duration": "0:03:31", "track_number": 5, "queue_length": 12, "media_uri": "x-rincon-queue:RINCON_SAMPLE02#0",
       "play_mode": "SHUFFLE_NOREPEAT", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE03", "name": "Loft", "host": "192.0.2.13", "online": true, "volume": 24, "is_coordinator": false,
     "group_members": ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "group_volume": 27,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "grouped", "media_uri": "x-rincon:RINCON_SAMPLE02"}},
    {"uuid": "RINCON_SAMPLE04", "name": "Porch", "host": "192.0.2.14", "online": true, "volume": 22, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE04"], "group_volume": 22,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "service_track", "title": "Last Light (Reprise)", "artist": "Mira Vale", "album": "Neon Orchard",
       "rel_time": "0:02:03", "track_duration": "0:05:10", "track_number": 1, "queue_length": 3, "media_uri": "x-rincon-queue:RINCON_SAMPLE04#0",
       "play_mode": "REPEAT_ALL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE05", "name": "Study", "host": "192.0.2.15", "online": true, "volume": 23, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE05"], "group_volume": 23,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "service_track", "title": "Window Seat", "artist": "The Low Tides", "album": "Glass Harbor",
       "rel_time": "0:01:47", "position_age": 0.0, "track_duration": "0:03:58", "track_number": 3, "queue_length": 11, "media_uri": "x-rincon-queue:RINCON_SAMPLE05#0",
       "play_mode": "NORMAL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE06", "name": "Studio", "host": "192.0.2.16", "online": true, "volume": 15, "is_coordinator": true, "supports_line_in": true, "line_in_connected": true,
     "group_members": ["RINCON_SAMPLE06"], "group_volume": 15,
     "transport": {"state": "PAUSED_PLAYBACK", "source": "service_track", "title": "Juniper Coast", "artist": "Paper Satellites", "album": "Low Orbit",
       "rel_time": "0:00:00", "track_duration": "0:04:44", "track_number": 1, "queue_length": 1, "media_uri": "x-rincon-queue:RINCON_SAMPLE06#0",
       "play_mode": "NORMAL", "can_pause": true, "can_seek": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE07", "name": "Garage", "host": "192.0.2.17", "online": true, "volume": 20, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE07"], "group_volume": 20, "transport": {"state": "STOPPED", "source": "idle"}},
    {"uuid": "RINCON_SAMPLE08", "name": "Den", "host": "192.0.2.18", "online": true, "volume": 35, "is_coordinator": true, "supports_line_in": true,
     "group_members": ["RINCON_SAMPLE08"], "group_volume": 35, "transport": {"state": "STOPPED", "source": "line_in", "media_uri": "x-rincon-stream:RINCON_SAMPLE08"}}
  ]
}"#;

/// A queue page for the Study, as the backend would answer.
pub const QUEUE: &str = r#"{"object_id": "Q:0", "start": 0, "returned": 4, "total": 4, "has_more": false, "items": [
  {"id": "Q:0/1", "title": "Harbor Lights", "artist": "The Low Tides", "album": "Glass Harbor", "kind": "track", "uri": "x-sample:1"},
  {"id": "Q:0/2", "title": "Paper Boats", "artist": "The Low Tides", "album": "Glass Harbor", "kind": "track", "uri": "x-sample:2"},
  {"id": "Q:0/3", "title": "Window Seat", "artist": "The Low Tides", "album": "Glass Harbor", "kind": "track", "uri": "x-sample:3"},
  {"id": "Q:0/4", "title": "Salt and Static", "artist": "The Low Tides", "album": "Glass Harbor", "kind": "track", "uri": "x-sample:4"}
]}"#;

const FAVORITES: &str = r#"{"items": [
  {"id": "FV:2/1", "title": "Morning Coffee", "kind": "playlist", "uri": "x-sample:fav1", "metadata": "<DIDL-Lite/>", "summary": "Playlist"},
  {"id": "FV:2/2", "title": "Harbor FM", "kind": "station", "uri": "x-sample:fav2", "metadata": "<DIDL-Lite/>", "summary": "Station"},
  {"id": "FV:2/3", "title": "Glass Harbor", "artist": "The Low Tides", "kind": "album", "uri": "x-sample:fav3", "metadata": "<DIDL-Lite/>"}
]}"#;

const ALBUMS: &str = r#"{"object_id": "A:ALBUM", "start": 0, "returned": 3, "total": 3, "items": [
  {"id": "A:ALBUM/Field%20Notes", "title": "Field Notes", "artist": "Ada Kestrel", "kind": "album", "is_container": true, "uri": "x-sample:album1"},
  {"id": "A:ALBUM/Glass%20Harbor", "title": "Glass Harbor", "artist": "The Low Tides", "kind": "album", "is_container": true, "uri": "x-sample:album2"},
  {"id": "A:ALBUM/Neon%20Orchard", "title": "Neon Orchard", "artist": "Mira Vale", "kind": "album", "is_container": true, "uri": "x-sample:album3"}
]}"#;

const ALARMS: &str = r#"{"alarms": [
  {"ID": "3", "StartTime": "07:00:00", "Recurrence": "WEEKDAYS", "Enabled": "1", "RoomUUID": "RINCON_SAMPLE05", "room": "Study"},
  {"ID": "7", "StartTime": "09:30:00", "Recurrence": "WEEKENDS", "Enabled": "0", "RoomUUID": "RINCON_SAMPLE08", "room": "Den"}
]}"#;

/// What the demo household answers to a read, standing in for a backend.
pub fn reply(path: &str) -> Result<String, String> {
    let body = if path.starts_with("/api/queue/") {
        QUEUE
    } else if path.starts_with("/api/favorites") {
        FAVORITES
    } else if path.starts_with("/api/alarms") {
        ALARMS
    } else if path.starts_with("/api/browse?object_id=A%3AALBUM&") {
        ALBUMS
    } else if path.starts_with("/api/browse?object_id=A%3AALBUM%2F") {
        QUEUE
    } else if path.starts_with("/api/services?") {
        r#"{"households": [{"in_use": [{"id": 254, "name": "Example Radio"}]}]}"#
    } else {
        r#"{"items": [], "total": 0}"#
    };
    Ok(body.to_owned())
}

/// Made-up words for any song of the made-up household, timed every few
/// seconds from the start, as the host would answer a lookup.
pub fn lyrics() -> String {
    let words = [
        "", "Window seat and the harbor lights", "Counting boats on a Sunday night", "Paper tickets in a coat of blue",
        "Every station leads me back to you", "", "Hold the line while the tide comes in", "Glass and water and the evening wind",
        "Say the word and I'll stay right here", "Window seat for another year",
    ];
    let lines = (0..60).map(|i| (8.0 + i as f32 * 4.0, words[i % words.len()].to_owned())).collect();
    crate::lyrics::encode(&crate::lyrics::Answer::Timed(lines))
}
