// SPDX-License-Identifier: AGPL-3.0-only

//! A made-up household for the simulator's demo mode and for tests.

use crate::model::State;

/// State as the backend would send it, with invented rooms and music.
pub fn state() -> State {
    serde_json::from_str(STATE).expect("the sample state parses")
}

pub const STATE: &str = r#"{
  "households": [{"id": "Sonos_SAMPLE", "generation": "S2",
    "zone_uuids": ["RINCON_SAMPLE01", "RINCON_SAMPLE02", "RINCON_SAMPLE03", "RINCON_SAMPLE04", "RINCON_SAMPLE05", "RINCON_SAMPLE06", "RINCON_SAMPLE07", "RINCON_SAMPLE08"],
    "players": [
      {"uuid": "RINCON_SAMPLE05", "zone": "RINCON_SAMPLE05", "name": "Study", "role": "", "model": "Five", "display_version": "16.4", "software_version": "86.1-61010", "online": true, "serial": "00-0E-58-00-00-05:A", "host": "192.0.2.15"},
      {"uuid": "RINCON_SAMPLE06", "zone": "RINCON_SAMPLE06", "name": "Studio", "role": "L", "model": "Era 100", "display_version": "16.5", "software_version": "86.2-62030", "online": true, "host": "192.0.2.16"},
      {"uuid": "RINCON_SAMPLE09", "zone": "RINCON_SAMPLE06", "name": "Studio", "role": "R", "model": "Era 100", "display_version": "16.5", "software_version": "86.2-62030", "online": true, "host": "192.0.2.19"}
    ]}],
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
     "transport": {"state": "PAUSED_PLAYBACK", "source": "queue", "title": "Slow Weather", "artist": "Ada Kestrel", "album": "Field Notes",
       "rel_time": "0:01:12", "track_duration": "0:04:05", "track_number": 2, "queue_length": 9, "media_uri": "x-rincon-queue:RINCON_SAMPLE01#0",
       "play_mode": "NORMAL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE02", "name": "Gym", "host": "192.0.2.12", "online": true, "volume": 30, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "group_volume": 27,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "queue", "title": "Small Hours", "artist": "Pale Harbor", "album": "Sunday Arcade",
       "rel_time": "0:00:40", "track_duration": "0:03:31", "track_number": 5, "queue_length": 12, "media_uri": "x-rincon-queue:RINCON_SAMPLE02#0",
       "play_mode": "SHUFFLE_NOREPEAT", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE03", "name": "Loft", "host": "192.0.2.13", "online": true, "volume": 24, "is_coordinator": false,
     "group_members": ["RINCON_SAMPLE02", "RINCON_SAMPLE03"], "group_volume": 27,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "grouped", "media_uri": "x-rincon:RINCON_SAMPLE02"}},
    {"uuid": "RINCON_SAMPLE04", "name": "Porch", "host": "192.0.2.14", "online": true, "volume": 22, "is_coordinator": true,
     "group_members": ["RINCON_SAMPLE04"], "group_volume": 22,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "queue", "title": "Last Light (Reprise) [Live from the Orchard Street Hall, Autumn Sessions]", "artist": "Mira Vale and the Orchard Street Chamber Ensemble", "album": "Neon Orchard",
       "rel_time": "0:02:03", "track_duration": "0:05:10", "track_number": 1, "queue_length": 3, "media_uri": "x-rincon-queue:RINCON_SAMPLE04#0",
       "play_mode": "REPEAT_ALL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true}},
    {"uuid": "RINCON_SAMPLE05", "name": "Study", "host": "192.0.2.15", "online": true, "volume": 23, "is_coordinator": true,
     "bass": 2, "treble": -1, "balance": 0, "loudness": true, "model": "Five", "room_icon": "x-rincon-roomicon:office",
     "group_members": ["RINCON_SAMPLE05"], "group_volume": 23,
     "transport": {"state": "PLAYING", "is_playing": true, "source": "queue", "title": "Window Seat", "artist": "The Low Tides", "album": "Glass Harbor",
       "rel_time": "0:01:47", "position_age": 0.0, "track_duration": "0:03:58", "track_number": 3, "queue_length": 11, "media_uri": "x-rincon-queue:RINCON_SAMPLE05#0",
       "play_mode": "NORMAL", "can_pause": true, "can_seek": true, "can_next": true, "can_previous": true, "can_shuffle": true, "can_repeat": true, "can_crossfade": true,
       "service_name": "Harbor Music", "track_uri": "x-sonos-http:track%3a1001.flac", "audio_codec": "flac", "audio_mime": "audio/flac", "audio_lossless": true,
       "audio_bitrate": 1411, "audio_bit_depth": 24, "audio_sample_rate": 96000}},
    {"uuid": "RINCON_SAMPLE06", "name": "Studio", "host": "192.0.2.16", "online": true, "volume": 15, "is_coordinator": true, "supports_line_in": true, "line_in_connected": true,
     "group_members": ["RINCON_SAMPLE06"], "group_volume": 15,
     "transport": {"state": "PAUSED_PLAYBACK", "source": "queue", "title": "Juniper Coast", "artist": "Paper Satellites", "album": "Low Orbit",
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
  {"id": "FV:2/1", "title": "Morning Coffee", "kind": "playlist", "uri": "x-sample:fav1", "metadata": "<DIDL-Lite/>", "summary": "Playlist", "description": "Harbor Music Playlist"},
  {"id": "FV:2/2", "title": "Harbor FM", "kind": "station", "uri": "x-sample:fav2", "metadata": "<DIDL-Lite/>", "summary": "Station", "description": "Harbor Radio Station"},
  {"id": "FV:2/3", "title": "Glass Harbor", "artist": "The Low Tides", "kind": "album", "uri": "x-sample:fav3", "metadata": "<DIDL-Lite/>", "description": "Album by The Low Tides"}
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
const SCENES: &str = r#"{"households": [{"id": "Sonos_sample", "generation": "S2", "rooms": [
    {"uuid": "RINCON_SAMPLE01", "name": "Kitchen", "soundbar": false, "line_in": false, "online": true},
    {"uuid": "RINCON_SAMPLE05", "name": "Study", "soundbar": false, "line_in": true, "online": true},
    {"uuid": "RINCON_SAMPLE07", "name": "Den", "soundbar": true, "line_in": false, "online": true}]}], "now": 0,
  "active": {"sc2": {"at": 100, "started": 100}},
  "scenes": [
    {"id": "sc1", "name": "Morning", "groups": [{"household": "Sonos_sample", "keep_levels": true, "rooms": [{"uuid": "RINCON_SAMPLE01", "name": "Kitchen", "volume": 20}], "play": {"kind": "item", "uri": "x-sonosapi-stream:sample01", "title": "Harbor FM", "service": "Sonos Radio"}, "sleep": 30}]},
    {"id": "sc2", "name": "Evening", "groups": [{"rooms": [{"name": "Den"}, {"name": "Studio"}], "play": null}, {"rooms": [{"name": "Kitchen"}], "play": {"kind": "silence"}}]}
  ]}"#;

pub fn reply(path: &str) -> Result<String, String> {
    let body = if path.starts_with("/api/queue/") {
        QUEUE
    } else if path.starts_with("/api/favorites") {
        FAVORITES
    } else if path.starts_with("/api/alarms") && path.ends_with("=RINCON_OLDER01") {
        // A second system's, for a house of two: an S1 system's Attic.
        r#"{"alarms": [{"ID": "3", "StartTime": "06:15:00", "Recurrence": "DAILY", "Enabled": "1", "RoomUUID": "RINCON_OLDER01", "room": "Attic"}]}"#
    } else if path.starts_with("/api/alarms") {
        ALARMS
    } else if path == "/api/cloud/status" {
        r#"{"signed_in": false, "email": ""}"#
    } else if path.ends_with("/software-update") {
        r#"{"pending": true, "version": "86.2-62030", "display": "16.5", "players": ["Study"], "targets": [{"uuid": "RINCON_SAMPLE05", "name": "Study", "version": "86.2-62030", "display": "16.5"}], "updating": []}"#
    } else if path.starts_with("/api/zones/") && path.ends_with("/settings") {
        r#"{"status_light": true, "line_in_level": 4, "line_in_name": "Turntable", "eq": {"NightMode": 0, "SubGain": 2}}"#
    } else if path.starts_with("/api/playlists?") {
        r#"{"items": [{"id": "SQ:1", "title": "Dinner Party", "kind": "playlist", "uri": "file:///jffs/settings/savedqueues.rsq#1", "is_container": true},
            {"id": "SQ:2", "title": "Road Trip", "kind": "playlist", "uri": "file:///jffs/settings/savedqueues.rsq#2", "is_container": true}], "total": 2}"#
    } else if path == "/api/scenes" {
        SCENES
    } else if path.starts_with("/api/browse?object_id=A%3AALBUM&") {
        ALBUMS
    } else if path.starts_with("/api/browse?object_id=A%3AALBUM%2F") {
        QUEUE
    } else if path.starts_with("/api/browse?object_id=A%3AALBUM%3A") {
        ALBUMS
    } else if path.starts_with("/api/services/254/search?") && path.ends_with("&term=") {
        r#"{"available": [{"id": "stations", "title": "Stations"}, {"id": "shows", "title": "Shows"}], "categories": []}"#
    } else if path.starts_with("/api/services/254/search?") {
        r#"{"available": [{"id": "stations", "title": "Stations"}], "categories": [{"id": "stations", "title": "Stations", "items": [
            {"id": "s1", "title": "Harbor FM", "uri": "x-sonosapi-stream:s1?sid=254", "item_type": "stream"},
            {"id": "s2", "title": "Lighthouse Talk", "uri": "x-sonosapi-stream:s2?sid=254", "item_type": "stream"}]}]}"#
    } else if path.starts_with("/api/time?") {
        r#"{"index": 4, "auto_dst": true, "local": "2026-12-13 21:41:30", "server": "", "server_fixed": false, "time_format": "12H", "date_format": "MDY",
            "zones": [{"index": 3, "offset": -540, "dst": true}, {"index": 4, "offset": -480, "dst": true}, {"index": 5, "offset": -420, "dst": false}]}"#
    } else if path.starts_with("/api/library?") {
        r#"{"shares": [{"id": "S1", "path": "//nas.example/music", "title": "music"}], "pending_shares": [], "indexing": false, "index_error": "", "album_artist_option": "ITUNES", "daily_refresh": "02:00:00"}"#
    } else if path == "/api/services" || path.starts_with("/api/services?") {
        // The lowest bit of the capabilities says that it can be searched.
        r#"{"households": [{"household": "Sonos_SAMPLE", "generation": "S2",
          "in_use": [{"id": 254, "name": "Harbor Radio", "auth": "Anonymous", "capabilities": 513, "account_id": null, "nickname": "", "sonora_linked": false, "on_system": true},
                     {"id": 9, "name": "Tidewater Music", "auth": "AppLink", "capabilities": 513, "account_id": "3", "nickname": "Pat", "sonora_linked": true, "on_system": true}],
          "available": [{"id": 254, "name": "Harbor Radio", "auth": "Anonymous", "capabilities": 513},
                        {"id": 9, "name": "Tidewater Music", "auth": "AppLink", "capabilities": 513},
                        {"id": 33, "name": "Cove Podcasts", "auth": "DeviceLink", "capabilities": 512},
                        {"id": 41, "name": "Reef Sounds", "auth": "AppLink", "capabilities": 513, "pairable": false}]}]}"#
    } else {
        r#"{"items": [], "total": 0}"#
    };
    Ok(body.to_owned())
}

/// What the made-up household answers a post that wants an answer: a
/// service's sign-in waits at a made-up address, and an alarm saved
/// answers with the alarms.
pub fn post_reply(path: &str) -> Option<String> {
    // An alarm saved: the speakers' list as it was.
    if path.starts_with("/api/alarms") {
        return Some(ALARMS.to_owned());
    }
    (path.starts_with("/api/services/") && path.ends_with("/link")).then(|| {
        r#"{"method": "web", "link_code": "HARBOR", "show_link_code": false, "device_id": "sample-device",
            "reg_url": "https://link.example.invalid/sonos/register?household=Sonos_SAMPLE&device=sample-device&code=HARBOR&return=https%3A%2F%2Fexample.invalid%2Fdone"}"#.to_owned()
    })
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
