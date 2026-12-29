// SPDX-License-Identifier: AGPL-3.0-only

//! What the backend says, and what the app asks of its host.
//!
//! The shapes follow Sonora's HTTP API. Nothing here talks to a network:
//! the host carries `Request`s out and brings `Event`s back.

use serde::Deserialize;

use crate::image::{Image, ImageId};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct State {
    pub households: Vec<Household>,
    pub zones: Vec<Zone>,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Household {
    pub id: String,
    pub generation: String,
    pub zone_uuids: Vec<String>,
    /// Each speaker on its own, a pair's two halves apart.
    pub players: Vec<Player>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Player {
    #[serde(deserialize_with = "or_default")]
    pub uuid: String,
    #[serde(deserialize_with = "or_default")]
    pub name: String,
    /// A pair's half: "L" or "R"; empty for a speaker alone.
    #[serde(deserialize_with = "or_default")]
    pub role: String,
    #[serde(deserialize_with = "or_default")]
    pub model: String,
    #[serde(deserialize_with = "or_default")]
    pub serial: String,
    #[serde(deserialize_with = "or_default")]
    pub display_version: String,
    #[serde(deserialize_with = "or_default")]
    pub software_version: String,
    #[serde(deserialize_with = "or_default")]
    pub hardware_version: String,
    #[serde(deserialize_with = "or_default")]
    pub host: String,
    #[serde(deserialize_with = "or_default")]
    pub online: bool,
    /// The room (its coordinator's id) the speaker is part of.
    #[serde(deserialize_with = "or_default")]
    pub zone: String,
}

impl Player {
    /// Its name, with its half of a pair (Sonora's playerLabel).
    pub fn label(&self) -> String {
        if self.role.is_empty() { self.name.clone() } else { format!("{} ({})", self.name, self.role) }
    }

    /// Its software: the release, and the build if it differs (Sonora's
    /// versionLabel).
    pub fn version(&self) -> String {
        version_label(&self.display_version, &self.software_version)
    }
}

pub fn version_label(release: &str, build: &str) -> String {
    let (r, b) = (release.trim(), build.trim());
    if !r.is_empty() && !b.is_empty() && r != b {
        format!("{r} ({b})")
    } else if r.is_empty() {
        b.to_owned()
    } else {
        r.to_owned()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub household: String,
    pub coordinator: String,
    pub members: Vec<String>,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Zone {
    pub uuid: String,
    pub name: String,
    pub host: String,
    pub online: bool,
    pub volume: i32,
    pub muted: bool,
    pub fixed_output: bool,
    pub supports_line_in: bool,
    /// Something is plugged in to the input.
    pub line_in_connected: bool,
    /// The input's own name, where the zone carries it.
    #[serde(deserialize_with = "or_default")]
    pub line_in_name: String,
    pub is_coordinator: bool,
    pub group_members: Vec<String>,
    pub group_volume: i32,
    pub group_muted: bool,
    pub transport: Transport,
    #[serde(deserialize_with = "or_default")]
    pub bass: i32,
    #[serde(deserialize_with = "or_default")]
    pub treble: i32,
    #[serde(deserialize_with = "or_default")]
    pub balance: i32,
    #[serde(deserialize_with = "or_default")]
    pub loudness: bool,
    /// None where the backend does not say; only `false` hides balance.
    pub has_balance: Option<bool>,
    #[serde(deserialize_with = "or_default")]
    pub paired: bool,
    #[serde(deserialize_with = "or_default")]
    pub model: String,
    #[serde(deserialize_with = "or_default")]
    pub room_icon: String,
    /// What the speaker declares it can do; empty on S1.
    #[serde(deserialize_with = "or_default")]
    pub features: Vec<String>,
}

impl Zone {
    /// Whether it can be one half of a stereo pair (Sonora's canStereoPair).
    pub fn can_stereo_pair(&self) -> bool {
        self.features.is_empty() || self.features.iter().any(|f| f == "STEREO_PAIR")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Transport {
    pub state: String,
    pub is_playing: bool,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_art_uri: String,
    pub provider_art_uri: String,
    pub rel_time: String,
    pub position_age: f32,
    pub position_waiting: bool,
    /// The reading was taken as the speaker's second ticked over.
    pub position_exact: bool,
    pub track_duration: String,
    pub track_number: u32,
    pub queue_length: u32,
    pub media_uri: String,
    #[serde(deserialize_with = "text")]
    pub play_mode: String,
    /// The queue's own play mode, kept while a station plays.
    #[serde(deserialize_with = "text")]
    pub queue_play_mode: String,
    pub crossfade: bool,
    pub can_pause: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    /// Whether the speaker takes Repeat One for what it plays; absent
    /// means it has not said, and it is asked.
    pub can_repeat_one: Option<bool>,
    pub can_crossfade: bool,
    pub service_name: String,
    /// S1 or S2, for This device where both are found: the system whose
    /// account the music comes from. The backend doesn't send it.
    #[serde(skip)]
    pub service_system: String,
    pub container_title: String,
    /// The album or playlist the queue holds alone, where the backend saw
    /// it handed over: the name Save Queue offers.
    #[serde(deserialize_with = "or_default")]
    pub queue_source: String,
    /// What kind of thing the track is, where the speaker says: "audiobook".
    pub track_kind: String,
    pub narrator: String,
    pub book: String,
    pub stream_content: String,
    /// The show a station says is on air.
    #[serde(deserialize_with = "or_default")]
    pub stream_show: String,
    /// The provider's id for that show, which Add to My Radio Shows saves.
    #[serde(deserialize_with = "or_default")]
    pub stream_show_id: String,
    /// The song the speaker says comes next, where the queue it plays is
    /// not its own (a Connect session's).
    #[serde(deserialize_with = "or_default")]
    pub next_title: String,
    #[serde(deserialize_with = "or_default")]
    pub next_artist: String,
    pub tv_signal_text: String,
    /// A soundbar on its TV input: the input's name (HDMI, Optical), the
    /// code of the audio format it receives, and whether anything comes
    /// in at all.
    pub tv_input: String,
    pub tv_format_code: Option<i64>,
    pub tv_signal: Option<bool>,
    /// The music service playing, by its Sonos id.
    pub service_id: Option<i64>,
    pub track_uri: String,
    /// Absent means the speaker can.
    pub can_stop: Option<bool>,
    pub can_skip: Option<bool>,
    pub is_external_session: bool,
    pub alarm_running: bool,
    pub snooze_running: bool,
    /// The speakers' number for the alarm sounding or snoozed.
    pub alarm_id: String,
    /// What the audio is, as the backend found it (audio_format.rs): the
    /// encoding read from its header, the type a speaker named, whether it
    /// is lossless, its bitrate (an average where `audio_variable`), bit
    /// depth and sample rate; `audio_pending` while still being read.
    #[serde(deserialize_with = "or_default")]
    pub audio_codec: String,
    #[serde(deserialize_with = "or_default")]
    pub audio_mime: String,
    pub audio_lossless: Option<bool>,
    #[serde(deserialize_with = "or_default")]
    pub audio_bitrate: f32,
    #[serde(deserialize_with = "or_default")]
    pub audio_variable: bool,
    #[serde(deserialize_with = "or_default")]
    pub audio_bit_depth: f32,
    #[serde(deserialize_with = "or_default")]
    pub audio_sample_rate: f32,
    #[serde(deserialize_with = "or_default")]
    pub audio_pending: bool,
}

/// Whether a room has anything to play: a track, a station, a queue, or
/// an input (CR300's hasMusic).
pub fn has_music(t: &Transport) -> bool {
    let held_station = !t.media_uri.is_empty() && !t.container_title.is_empty() && matches!(t.source.as_str(), "radio" | "service_radio" | "service_stream" | "service_hls");
    !t.title.is_empty() || !t.stream_content.is_empty() || t.queue_length > 0 || matches!(t.source.as_str(), "tv" | "line_in" | "external_session") || held_station
}

impl Transport {
    /// A television or line-in input: never paused, whatever else is true.
    pub fn fixed(&self) -> bool {
        matches!(self.source.as_str(), "tv" | "line_in")
    }

    /// Playing, or filling its buffer to.
    pub fn playing_state(&self) -> bool {
        matches!(self.state.as_str(), "PLAYING" | "TRANSITIONING") || (self.state.is_empty() && self.is_playing)
    }

    /// Whether there is anything on the deck to act on at all.
    pub fn loaded(&self) -> bool {
        let station = self.track_uri.is_empty() && !self.media_uri.is_empty() && matches!(self.source.as_str(), "radio" | "service_radio" | "service_stream" | "service_hls");
        !self.track_uri.is_empty() || self.queue_length > 0 || station
    }

    pub fn pausable(&self) -> bool {
        !self.fixed() && self.can_pause
    }

    /// What the next press of Play/Pause does, or None where it can do
    /// nothing (a playing soundbar on TV that refuses Stop, an empty room).
    pub fn next_press(&self) -> Option<&'static str> {
        if !self.playing_state() {
            return (self.loaded() || self.fixed()).then_some("play");
        }
        if self.pausable() {
            Some("pause")
        } else if self.can_stop != Some(false) {
            Some("stop")
        } else {
            None
        }
    }

    fn can_skip_now(&self) -> bool {
        self.loaded() && self.can_skip != Some(false) && !self.fixed() && !self.is_external_session && self.state != "STOPPED"
    }

    /// Where the position cannot be moved, the speaker's word on Next decides.
    /// On the room's own queue, its last song with the queue not repeating
    /// has no next one: the speaker refuses Next there (UPnP 711), so it
    /// is not sent.
    pub fn can_go_next(&self) -> bool {
        self.can_skip_now() && (self.can_seek || self.can_next) && !self.at_queue_end()
    }

    /// The last song of the room's own queue plays, in an order that ends
    /// there, and the speaker says there is no next one.
    fn at_queue_end(&self) -> bool {
        !self.can_next && self.on_queue() && self.queue_length > 0 && self.track_number >= self.queue_length && matches!(self.play_mode.as_str(), "" | "NORMAL" | "REPEAT_ONE")
    }

    pub fn can_go_previous(&self) -> bool {
        self.can_skip_now() && (self.can_seek || self.can_previous)
    }

    /// True when the room's own queue is what plays.
    pub fn on_queue(&self) -> bool {
        self.media_uri.starts_with("x-rincon-queue:") && !self.media_uri.ends_with("#vli")
    }

    pub fn shuffle(&self) -> bool {
        self.play_mode.starts_with("SHUFFLE")
    }

    /// 0 off, 1 all, 2 one.
    pub fn repeat(&self) -> u8 {
        match self.play_mode.as_str() {
            "REPEAT_ALL" | "SHUFFLE" => 1,
            "REPEAT_ONE" | "SHUFFLE_REPEAT_ONE" => 2,
            _ => 0,
        }
    }
}

/// The play mode name for a shuffle flag and a repeat setting.
pub fn play_mode(shuffle: bool, repeat: u8) -> &'static str {
    match (shuffle, repeat) {
        (false, 0) => "NORMAL",
        (false, 1) => "REPEAT_ALL",
        (false, _) => "REPEAT_ONE",
        (true, 0) => "SHUFFLE_NOREPEAT",
        (true, 1) => "SHUFFLE",
        (true, _) => "SHUFFLE_REPEAT_ONE",
    }
}

/// The mode to set before an album replaces a queue (Sonora's albumMode):
/// shuffle on or off as asked, repeat as it was. `None` when it is so already.
pub fn album_mode(mode: &str, shuffle: bool) -> Option<&'static str> {
    let repeats = mode != "NORMAL" && mode != "SHUFFLE_NOREPEAT";
    let want = match (shuffle, mode.contains("SHUFFLE")) {
        (true, _) => if repeats { "SHUFFLE" } else { "SHUFFLE_NOREPEAT" },
        (false, true) => if repeats { "REPEAT_ALL" } else { "NORMAL" },
        (false, false) => return None,
    };
    (want != mode).then_some(want)
}

/// A row of a queue or a browse list.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub is_container: bool,
    pub uri: String,
    pub art: String,
    pub artist: String,
    pub album: String,
    pub metadata: String,
    // Rows from a music service name these differently.
    pub item_type: String,
    pub can_play: Option<bool>,
    pub can_enumerate: Option<bool>,
    pub summary: String,
    /// A favorite whose service is on the system; absent means it is.
    pub available: Option<bool>,
    /// A favorite album or playlist, as the service names it, to open there.
    pub browse_id: String,
    pub service_id: Option<i64>,
    /// Whose account a row of this player's own list is, where its service
    /// has more than one.
    #[serde(deserialize_with = "or_default")]
    pub sn: String,
    pub origin: String,
    /// What a service says of a book or an episode.
    #[serde(deserialize_with = "or_default")]
    pub author: String,
    #[serde(deserialize_with = "or_default")]
    pub narrator: String,
    #[serde(deserialize_with = "or_default")]
    pub podcast: String,
    #[serde(deserialize_with = "or_default")]
    pub semantic_type: String,
    /// A track's length, as "h:mm:ss"; a service gives it in seconds.
    #[serde(deserialize_with = "length")]
    pub duration: String,
    /// What a favorite is, as it was saved ("Spotify Playlist").
    #[serde(deserialize_with = "or_default")]
    pub description: String,
    /// The service's display type for the row, which names its lines.
    #[serde(deserialize_with = "or_default")]
    pub display_type: String,
    /// When an episode came out.
    #[serde(deserialize_with = "or_default")]
    pub release_date: String,
    /// How many items a container holds, where the speakers say.
    pub child_count: Option<u64>,
    /// A collection with no address of its own, played by these songs.
    #[serde(skip)]
    pub songs: Vec<Item>,
    /// A shelf of a service's home: the rows on it.
    pub children: Vec<serde_json::Value>,
}

impl Item {
    /// Played as a whole where it is pressed, though it may hold more: a
    /// plain item, a collection that cannot be opened, or a program or
    /// audiobook (Sonora's lib/items.js).
    /// A collection the provider will neither open nor play: pressing it
    /// does nothing (Sonora's dead rows).
    pub fn dead(&self) -> bool {
        self.kind != "favorite" && self.is_container && self.can_enumerate == Some(false) && self.can_play != Some(true) && self.origin != "browse"
    }

    /// Whether it can go in the queue: not a station, a line-in or an
    /// audiobook (Sonora's isQueueable).
    pub fn queueable(&self) -> bool {
        const STATIONS: [&str; 6] = ["x-sonos-htastream:", "x-rincon-stream:", "x-sonosapi-radio:", "x-sonosapi-stream:", "x-sonosapi-hls:", "x-rincon-mp3radio:"];
        self.item_type != "audiobook" && !self.uri.is_empty() && !STATIONS.iter().any(|s| self.uri.starts_with(s))
    }

    pub fn playable_leaf(&self) -> bool {
        if self.uri.is_empty() {
            return false;
        }
        if !self.is_container {
            return true;
        }
        if self.can_enumerate == Some(false) && self.can_play == Some(true) {
            return true;
        }
        matches!(self.item_type.as_str(), "program" | "audiobook")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Page {
    pub start: usize,
    pub index: usize,
    pub total: usize,
    #[serde(deserialize_with = "each")]
    pub items: Vec<Item>,
}

/// A service search's answer: what it can be searched by and, with words,
/// what each category found.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Found {
    pub available: Vec<Category>,
    pub categories: Vec<Category>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Category {
    pub id: String,
    pub title: String,
    pub custom: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Service {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ServiceHousehold {
    pub household: String,
    pub generation: String,
    pub in_use: Vec<Service>,
    pub available: Vec<Service>,
}

impl ServiceHousehold {
    /// The services the household lists: those in use, and on S1 TuneIn
    /// too, which is built in and needs no account, whether or not
    /// anything from it has been saved.
    pub fn listed(self) -> Vec<Service> {
        let mut list = self.in_use;
        if self.generation == "S1" && !list.iter().any(|s| s.id == TUNEIN) {
            list.extend(self.available.into_iter().find(|s| s.id == TUNEIN));
        }
        list
    }
}

/// TuneIn's service id.
pub const TUNEIN: i64 = 254;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Services {
    pub households: Vec<ServiceHousehold>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Alarm {
    #[serde(rename = "ID")]
    pub id: String,
    pub start_time: String,
    pub recurrence: String,
    pub enabled: serde_json::Value,
    #[serde(rename = "RoomUUID")]
    pub room_uuid: String,
    #[serde(rename = "room")]
    pub room: String,
    #[serde(deserialize_with = "text")]
    pub duration: String,
    #[serde(rename = "ProgramURI")]
    pub program_uri: String,
    #[serde(rename = "ProgramMetaData")]
    pub program_metadata: String,
    pub play_mode: String,
    #[serde(deserialize_with = "text")]
    pub volume: String,
    #[serde(deserialize_with = "text")]
    pub include_linked_zones: String,
    #[serde(rename = "program_title")]
    pub program_title: String,
    #[serde(rename = "scene")]
    pub scene: String,
    #[serde(rename = "scene_name")]
    pub scene_name: String,
}

/// A field read as text whether it comes as a string, a number or a flag.
/// A field that may come as null, which then reads as its default: a
/// snapshot sent before every room's settings are read has nulls in it.
fn or_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(de: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// A length as "h:mm:ss", whether it comes so or in seconds; none is empty.
fn length<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(de)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Number(n) => {
            let s = n.as_f64().unwrap_or(0.0).max(0.0) as u64;
            if s == 0 { String::new() } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
        }
        _ => String::new(),
    })
}

/// The rows of a page, each read by itself: one that cannot be read is left
/// out, and the rest of the page stays.
fn each<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(de: D) -> Result<Vec<T>, D::Error> {
    let rows = Option::<Vec<serde_json::Value>>::deserialize(de)?.unwrap_or_default();
    Ok(rows.into_iter().filter_map(|row| serde_json::from_value(row).ok()).collect())
}

fn text<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(de)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Bool(b) => if b { "1".into() } else { "0".into() },
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

impl Alarm {
    pub fn is_enabled(&self) -> bool {
        match &self.enabled {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::String(s) => s == "1",
            serde_json::Value::Number(n) => n.as_i64() == Some(1),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Alarms {
    pub alarms: Vec<Alarm>,
}

/// Something for the host to carry to the backend.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A command. `body` is JSON, or empty for none.
    Post { path: String, body: String },
    Delete { path: String },
    /// A whole definition put in place of the old (an alarm).
    Put { path: String, body: String },
    /// A command whose answer is wanted, as `Event::Reply` with `token`
    /// (a scene's report).
    PostFor { token: u64, path: String, body: String },
    /// A whole definition put in place of the old, whose answer is wanted
    /// likewise (an alarm saved from its editor).
    PutFor { token: u64, path: String, body: String },
    /// A removal with a body, whose answer is wanted likewise.
    DeleteFor { token: u64, path: String, body: String },
    /// A read whose JSON answer comes back as `Event::Reply` with `token`.
    Get { token: u64, path: String },
    /// A picture, wanted no larger than `size` pixels a side, and with
    /// `square` only the middle of one that is not. `path` is a backend path.
    Art { id: ImageId, path: String, size: u32, square: bool },
    /// The words of a song, from LRCLIB; the answer comes back as
    /// `Event::Reply` with `token`, its body `lyrics::encode`d.
    Lyrics { token: u64, song: crate::lyrics::Song },
}

/// Why a request failed that got no answer: the time for one ran out, or a
/// speaker did not give the backend one. The app has words for it.
pub const NO_ANSWER: &str = "no answer";
/// Why a request failed that never got to the backend.
pub const NOT_REACHED: &str = "not reached";

/// What the backend said of a request it refused or could not carry
/// out, as Sonora's ApiError reads it (lib/api.js).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Failure {
    /// The request's path.
    pub path: String,
    /// The room the request was for, by the `zone` in its body.
    pub zone: String,
    /// The reply this is for, when the request's answer was wanted.
    pub token: Option<u64>,
    /// The HTTP status, or 0 when the backend did not answer.
    pub status: u16,
    /// The backend's name for it: "conflict", "speaker_refused",
    /// "speaker_silent", "alarm_taken", "other_account", and so on.
    pub error: String,
    /// The speaker's UPnP error, where it refused.
    pub code: String,
    /// The room the backend names: the one that refused.
    pub room: String,
    pub service: String,
    pub account: String,
    /// The backend's own words, or why there are none.
    pub message: String,
}

impl Failure {
    /// An answer of `status` with `body`. A refusal the backend words
    /// itself arrives as an object under `detail`.
    pub fn answer(path: &str, status: u16, body: &str) -> Failure {
        let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let payload = match value.get("detail") {
            Some(detail @ serde_json::Value::Object(_)) => detail,
            _ => &value,
        };
        let text = |key: &str| match payload.get(key) {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let error = Some(text("error")).filter(|e| !e.is_empty()).unwrap_or_else(|| text("kind"));
        let message = match error.as_str() {
            // The backend's words name the speaker's address and the action
            // it was asked for, which say nothing to anyone here.
            "speaker_silent" => NO_ANSWER.to_owned(),
            _ => Some(text("message")).filter(|m| !m.is_empty()).or_else(|| Some(text("detail")).filter(|d| !d.is_empty())).unwrap_or_else(|| format!("HTTP {status}")),
        };
        Failure {
            path: path.to_owned(),
            status,
            error,
            code: text("code"),
            room: text("room"),
            service: text("service"),
            account: text("account"),
            message,
            ..Default::default()
        }
    }

    /// Nothing came back from the backend: `why` is `NO_ANSWER` or
    /// `NOT_REACHED`.
    pub fn unanswered(path: &str, why: &str) -> Failure {
        Failure { path: path.to_owned(), message: why.to_owned(), ..Default::default() }
    }

    /// The room of a request's JSON body, if it names one.
    pub fn with_body(mut self, body: &str) -> Failure {
        let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        self.zone = value.get("zone").and_then(|z| z.as_str()).unwrap_or("").to_owned();
        self
    }
}

/// A speaker's own account of a source it could not open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackError {
    pub room: String,
    pub title: String,
    pub service: String,
    pub host: String,
    /// The speaker's status, "ERROR_CANT_CONNECT" and the like.
    pub status: String,
    /// A music service's own words for its fault, which say it all.
    pub service_text: String,
}

pub enum Event {
    /// The event stream connected or dropped.
    Online(bool),
    Snapshot(Box<State>),
    Zone(Box<Zone>),
    /// A list changed on the speakers: "queue", "favorites", "alarms"...
    Notice { kind: String, zone: String },
    /// A speaker could not play something.
    PlaybackError(PlaybackError),
    /// Every room of a scene that is on has stopped or paused: whether to
    /// end it is asked once (the scene's key and name). `over` takes the
    /// question back.
    SceneQuiet { key: String, name: String, over: bool },
    Reply { token: u64, result: Result<String, String> },
    CommandFailed(String),
    /// A volume, a mute, or music sent to a room was answered: the speaker
    /// took it, or it did not, and `Failed` says why next. Of levels set in
    /// quick succession only the last is sure to be sent, and so to be
    /// answered.
    Answered { path: String, body: String, taken: bool },
    /// The backend's account of a request that failed. For a request whose
    /// answer is wanted it comes just before that request's `Reply`.
    Failed(Failure),
    Art { id: ImageId, image: Option<Image> },
}

/// Seconds in an "H:MM:SS" string, if it is one.
pub fn parse_time(text: &str) -> Option<f32> {
    let mut seconds = 0u32;
    let mut parts = 0;
    for part in text.split(':') {
        seconds = seconds * 60 + part.parse::<u32>().ok()?;
        parts += 1;
    }
    (parts >= 2).then_some(seconds as f32)
}

/// Seconds as "M:SS", or "H:MM:SS" from an hour up.
pub fn format_time(seconds: f32) -> String {
    let s = seconds.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Whether words from the speakers are a URI the speakers play from
/// ("x-sonos-http:...", "http://...", "aac:..."): never shown as words.
pub fn is_uri(text: &str) -> bool {
    let text = text.trim();
    let Some((scheme, rest)) = text.split_once(':') else { return false };
    let plain = !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+')) && !text.contains(' ');
    plain && (scheme.starts_with("x-") || rest.starts_with("//") || matches!(scheme, "aac" | "hls-radio" | "file"))
}

/// Words from the speakers to show, with a URI put by: empty instead.
pub fn words(text: &str) -> &str {
    if is_uri(text) { "" } else { text }
}

/// Percent-encode a string for use as one query value.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A JSON string literal for `text`.
pub fn json_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_stops_at_the_end_of_a_queue_that_does_not_repeat() {
        // One song in the queue, Play Now's way, on repeat one: the speaker
        // says there is no next song and refuses one (UPnP 711).
        let mut t = Transport { state: "PLAYING".into(), source: "queue".into(), media_uri: "x-rincon-queue:RINCON_SAMPLE01#0".into(), track_uri: "x-sonos-http:a.flac".into(), track_number: 1, queue_length: 1, play_mode: "REPEAT_ONE".into(), can_seek: true, can_next: false, can_previous: false, ..Default::default() };
        assert!(!t.can_go_next(), "the last song of a queue that ends");
        assert!(t.can_go_previous(), "Previous still goes to the song's start");
        t.play_mode = "NORMAL".into();
        assert!(!t.can_go_next());
        t.play_mode = "REPEAT_ALL".into();
        assert!(t.can_go_next(), "a repeating queue goes round");
        t.play_mode = "NORMAL".into();
        t.queue_length = 4;
        assert!(t.can_go_next(), "songs after it");
        t.queue_length = 1;
        t.can_next = true;
        assert!(t.can_go_next(), "the speaker's yes is taken");
    }

    #[test]
    fn a_uri_is_never_words() {
        assert!(is_uri("x-sonos-http:abc%3a3%3atrack.flac?sid=212&flags=8232"));
        assert!(is_uri("x-rincon-mp3radio://example.org/live"));
        assert!(is_uri("https://example.org/stream"));
        assert!(is_uri("aac://example.org/a"));
        assert!(!is_uri("Forever Young"));
        assert!(!is_uri("Live: Side A"));
        assert!(!is_uri("Re: Stacks"));
        assert_eq!(words("x-sonos-http:abc.flac"), "");
    }

    #[test]
    fn times_parse_and_format() {
        assert_eq!(parse_time("0:03:27"), Some(207.0));
        assert_eq!(parse_time("NOT_IMPLEMENTED"), None);
        assert_eq!(parse_time(""), None);
        assert_eq!(format_time(207.9), "3:27");
        assert_eq!(format_time(3725.0), "1:02:05");
    }

    #[test]
    fn play_modes_round_trip() {
        for mode in ["NORMAL", "REPEAT_ALL", "REPEAT_ONE", "SHUFFLE_NOREPEAT", "SHUFFLE", "SHUFFLE_REPEAT_ONE"] {
            let t = Transport { play_mode: mode.to_owned(), ..Transport::default() };
            assert_eq!(play_mode(t.shuffle(), t.repeat()), mode);
        }
    }

    #[test]
    fn encoding_keeps_only_safe_characters() {
        assert_eq!(encode("http://a/b?c=d e"), "http%3A%2F%2Fa%2Fb%3Fc%3Dd%20e");
    }

    #[test]
    fn a_zone_parses_with_fields_missing() {
        let zone: Zone = serde_json::from_str(r#"{"uuid":"RINCON_X","name":"Den","volume":12,"transport":{"state":"PLAYING","is_playing":true,"play_mode":"SHUFFLE","extra":1}}"#).unwrap();
        assert_eq!(zone.volume, 12);
        assert!(zone.transport.shuffle() && zone.transport.repeat() == 1);
    }

    #[test]
    fn alarms_read_their_enabled_flag_in_any_form() {
        let list: Alarms = serde_json::from_str(r#"{"alarms":[{"ID":"1","StartTime":"07:00:00","Enabled":"1","room":"Den"},{"ID":"2","Enabled":false}]}"#).unwrap();
        assert!(list.alarms[0].is_enabled() && !list.alarms[1].is_enabled());
        assert_eq!(list.alarms[0].room, "Den");
    }
}
