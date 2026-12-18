// SPDX-License-Identifier: AGPL-3.0-only

//! The room that is the player itself, as Sonora's "This browser" room
//! is the browser: what it plays comes out of the player's own speaker or
//! headphones. It looks like a room everywhere a room is drawn, and it is
//! one only here: it belongs to no household and can never be grouped.
//!
//! The backend resolves a source to a URL the player can fetch
//! (`/api/stream`), with the household's own service login, through the
//! speaker the source was browsed from; the host fetches and decodes it
//! (`LocalOut`) and says how far it has got. An album or a playlist comes
//! back as a list and a session, and the session is how the next track, a
//! jump in the list, and the list's edits are asked for.

use std::collections::HashMap;

use serde::Deserialize;

use super::*;

/// The room's id, which no speaker has.
pub const LOCAL_UUID: &str = "SONORA_POCKET_PLAYER";
const LOCAL_GROUP: &str = "SONORA_POCKET_PLAYER:0";
/// A stream the backend passes on itself, whose titles it notes as they go
/// by (`/api/stream/title`).
const PASSED_ON: &str = "/api/stream/audio/";
/// How long after a stream starts its title is first asked for, and how
/// often after that, in seconds of playing.
const TITLE_FIRST: f32 = 3.0;
const TITLE_EVERY: f32 = 10.0;
/// This many empty answers in a row and the stream is taken to name nothing.
const TITLE_MISSES: u8 = 3;

/// What the host is told to do with the player's own output.
#[derive(Clone, Debug, PartialEq)]
pub enum LocalOut {
    /// Fetch this and play it from the start: a backend path, or a URL.
    Play(String),
    /// The same, for the track after one that ended by itself: what is
    /// left of that one is kept, to fade under this one or play out before it.
    Follow(String),
    Pause,
    Resume,
    Stop,
    /// The level, 0.0 to 1.0, muting included.
    Gain(f32),
    /// Whether the end of what plays overlaps the next track's start: the
    /// setting, where there is a track of the list to go to.
    Crossfade(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// An answer that names something to play.
    Stream,
    /// An answer that is the list and where the room is in it.
    List,
    /// A rating's answer.
    Rate,
    /// The list saved as a playlist.
    Saved,
    /// What a stream says is on now.
    Title,
}

/// A track as the backend describes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Track {
    title: String,
    artist: String,
    album: String,
    art: String,
    show: String,
    duration: serde_json::Value,
    /// The service's own id for it, for its rating buttons.
    id: String,
}

/// What `/api/stream` and the session's calls answer.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    url: String,
    reason: String,
    service: String,
    session: String,
    hls: bool,
    host: String,
    track: Option<Track>,
    queue: Option<Vec<Item>>,
    index: Option<i64>,
    /// A rating the service answered by skipping on.
    skip: bool,
}

/// The room's own state.
#[derive(Default)]
pub(crate) struct Local {
    /// The speaker the source was browsed through, whose household's
    /// login fetches it.
    home: String,
    session: String,
    /// The album or playlist playing, or the list "Add to Queue" began.
    queue: Vec<Item>,
    /// Where in `queue` the room is, from 0.
    index: Option<usize>,
    /// A station: the next track is asked of the session.
    station: bool,
    /// What was asked for, for the titles a station has no track for.
    asked: Item,
    /// The service and its id for the track playing, for its ratings.
    sid: i64,
    item_id: String,
    /// The name a save of the list is under way with.
    saving: String,
    url: String,
    playing: bool,
    muted: bool,
    /// Shuffle and repeat, as a speaker's play mode names them.
    mode: String,
    /// The order the list plays in while shuffled: its indexes, the track
    /// shuffle began on first.
    order: Vec<usize>,
    /// Draws the shuffled order.
    seed: u64,
    /// When the sleep timer pauses the room, in the app's UTC seconds.
    sleep_at: Option<i64>,
    /// The track asked for comes after one that ended by itself.
    following: bool,
    /// What the host was last told about crossing the end of what plays.
    crossing: bool,
    /// Seconds of playing until the stream's title is asked for again, or
    /// none for audio that names nothing (a track, or a stream found silent).
    title_due: Option<f32>,
    /// The question out now, so an answer about an earlier stream is dropped.
    title_token: Option<u64>,
    title_misses: u8,
    /// The show on air, which gives up the second line to a title.
    show: String,
    tokens: HashMap<u64, Ask>,
    out: Vec<LocalOut>,
}

impl Local {
    fn shuffled(&self) -> bool {
        self.mode.starts_with("SHUFFLE")
    }

    /// 0 off, 1 the whole list, 2 one track, as `Transport::repeat`.
    fn repeat(&self) -> u8 {
        match self.mode.as_str() {
            "REPEAT_ALL" | "SHUFFLE" => 1,
            "REPEAT_ONE" | "SHUFFLE_REPEAT_ONE" => 2,
            _ => 0,
        }
    }

    /// Draw a new order for the list, the track playing first.
    fn reshuffle(&mut self) {
        let mut rest: Vec<usize> = (0..self.queue.len()).filter(|i| Some(*i) != self.index).collect();
        // Fisher-Yates with xorshift: no two draws need be alike, only
        // unpredictable enough to listen to.
        let mut x = self.seed | 1;
        for i in (1..rest.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            rest.swap(i, (x % (i as u64 + 1)) as usize);
        }
        self.seed = x;
        self.order = self.index.filter(|i| *i < self.queue.len()).into_iter().chain(rest).collect();
    }

    /// The track `by` places along (1 the next, -1 the one before) in the
    /// order the list plays in, or none at its end. `asked` is a key press:
    /// repeat one then moves on as it does on a speaker.
    fn step(&self, by: i32, asked: bool) -> Option<usize> {
        let count = self.queue.len();
        let index = self.index?;
        if count == 0 {
            return None;
        }
        if self.repeat() == 2 && !asked {
            return Some(index);
        }
        let order: Vec<usize> = if self.shuffled() && self.order.len() == count { self.order.clone() } else { (0..count).collect() };
        let at = order.iter().position(|i| *i == index)? as i32 + by;
        if (0..count as i32).contains(&at) {
            return Some(order[at as usize]);
        }
        (self.repeat() != 0).then(|| order[at.rem_euclid(count as i32) as usize])
    }
}

fn seconds(value: &serde_json::Value) -> f32 {
    match value {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        serde_json::Value::String(s) => model::parse_time(s).or_else(|| s.parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    }
}

fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0) as u32;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl App {
    /// The host can play: the room appears.
    pub fn set_local_player(&mut self) {
        self.local.get_or_insert_with(Local::default);
        let gain = self.local_gain();
        if let Some(local) = &mut self.local {
            local.out.push(LocalOut::Gain(gain));
        }
        self.place_local();
        if self.settings.room == LOCAL_UUID && self.room != LOCAL_UUID {
            self.room = LOCAL_UUID.to_owned();
            self.sync_position();
        }
        self.refresh(|k| *k == Kind::Rooms);
        self.dirty = true;
    }

    /// What the host is to do with its output, oldest first.
    pub fn take_local_out(&mut self) -> Vec<LocalOut> {
        self.local.as_mut().map(|l| std::mem::take(&mut l.out)).unwrap_or_default()
    }

    /// How far the host has got: seconds in, the length when the audio
    /// says it, and whether it is playing.
    pub fn local_progress(&mut self, position: f32, length: f32, playing: bool) {
        let now = self.now_utc;
        let Some(local) = &mut self.local else { return };
        local.playing = playing;
        if local.sleep_at.is_some_and(|at| now >= at) {
            local.sleep_at = None;
            return self.local_pause();
        }
        let zone = self.local_zone();
        if length > 0.0 && model::parse_time(&zone.transport.track_duration).unwrap_or(0.0) <= 0.0 {
            zone.transport.track_duration = clock(length);
        }
        self.local_mark(Some(position));
    }

    /// The track came to its end, or could not be played.
    pub fn local_ended(&mut self, failed: bool) {
        let Some(local) = &mut self.local else { return };
        local.playing = false;
        if failed {
            local.url.clear();
            let detail = self.t(Key::PlayerCannotPlay).to_owned();
            self.local_refused(detail);
        }
        if self.local_next(false) {
            // What is left of the track that ended is kept for this one.
            if let Some(local) = &mut self.local {
                local.following = !failed;
            }
        } else {
            if let Some(local) = &mut self.local {
                local.out.push(LocalOut::Stop);
            }
            self.local_mark(Some(0.0));
        }
    }

    pub(crate) fn is_local(&self) -> bool {
        self.room == LOCAL_UUID && self.local.is_some()
    }

    /// The room a listing is fetched through: the room in hand, or for
    /// the player itself a speaker of the household it last played from.
    pub(crate) fn browse_room(&self) -> String {
        if !self.is_local() {
            return self.controlled().map(|z| z.uuid.clone()).unwrap_or_else(|| self.room.clone());
        }
        let home = self.local.as_ref().map(|l| l.home.clone()).unwrap_or_default();
        if self.zone(&home).is_some() && home != LOCAL_UUID {
            return home;
        }
        if self.zone(&self.last_speaker).is_some() {
            return self.last_speaker.clone();
        }
        self.state.groups.iter().map(|g| g.coordinator.clone()).find(|u| u != LOCAL_UUID).unwrap_or_default()
    }

    fn local_gain(&self) -> f32 {
        let muted = self.local.as_ref().is_some_and(|l| l.muted);
        if muted {
            return 0.0;
        }
        let level = self.settings.local_volume.min(100) as f32 / 100.0;
        level * level
    }

    /// The room's zone, made where it is missing.
    fn local_zone(&mut self) -> &mut Zone {
        if !self.state.zones.iter().any(|z| z.uuid == LOCAL_UUID) {
            self.place_local();
        }
        self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID).expect("placed")
    }

    /// Put the room among the rooms, after the speakers, as a group of
    /// its own (after each snapshot, which knows nothing of it).
    pub(super) fn place_local(&mut self) {
        let Some(local) = &self.local else { return };
        let name = self.t(Key::LocalName).to_owned();
        let muted = local.muted;
        let volume = self.settings.local_volume as i32;
        if !self.state.zones.iter().any(|z| z.uuid == LOCAL_UUID) {
            let mut zone = Zone { uuid: LOCAL_UUID.to_owned(), online: true, is_coordinator: true, ..Zone::default() };
            zone.group_members = vec![LOCAL_UUID.to_owned()];
            zone.transport.state = "STOPPED".to_owned();
            zone.transport.can_pause = true;
            zone.features = vec!["LOCAL".to_owned()];
            self.state.zones.push(zone);
            self.local_mark(None);
        }
        if !self.state.groups.iter().any(|g| g.coordinator == LOCAL_UUID) {
            self.state.groups.push(model::Group { id: LOCAL_GROUP.to_owned(), coordinator: LOCAL_UUID.to_owned(), members: vec![LOCAL_UUID.to_owned()], name: name.clone(), ..Default::default() });
        }
        if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID) {
            zone.name = name;
            zone.volume = volume;
            zone.group_volume = volume;
            zone.muted = muted;
            zone.group_muted = muted;
        }
    }

    /// Bring the zone's transport in line with the room's state, and the
    /// position with it when `position` is given.
    fn local_mark(&mut self, position: Option<f32>) {
        let Some(local) = &self.local else { return };
        let playing = local.playing;
        let loaded = !local.url.is_empty();
        let count = local.queue.len();
        let index = local.index;
        let station = local.station;
        let mode = local.mode.clone();
        let crossfade = self.settings.local_crossfade;
        let can_next = station || local.step(1, true).is_some();
        // The end of what plays is crossed where the room plays through
        // its list, the track is not repeated on itself, and there is a
        // track to go to (Sonora's own room).
        let crossing = crossfade && !station && count > 0 && local.repeat() != 2 && local.step(1, false).is_some();
        let told = local.crossing;
        let can_previous = local.step(-1, true).is_some();
        if crossing != told {
            if let Some(local) = &mut self.local {
                local.crossing = crossing;
                local.out.push(LocalOut::Crossfade(crossing));
            }
        }
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID) else { return };
        let t = &mut zone.transport;
        let state = match (loaded, playing) {
            (true, true) => "PLAYING",
            (true, false) => "PAUSED_PLAYBACK",
            _ => "STOPPED",
        };
        let changed = t.state != state;
        t.state = state.to_owned();
        t.is_playing = loaded && playing;
        t.can_pause = true;
        t.can_next = can_next;
        t.can_previous = can_previous;
        // A list can be shuffled and repeated; a station cannot.
        t.can_shuffle = !station && count > 0;
        t.can_repeat = !station && count > 0;
        // Offered while the room plays through a list: a station, a live
        // stream and a lone track have nothing to fade into.
        t.can_crossfade = !station && count > 0;
        t.crossfade = crossfade;
        t.play_mode = if station || mode.is_empty() { "NORMAL".to_owned() } else { mode };
        t.queue_length = count as u32;
        t.track_number = index.map_or(0, |i| i as u32 + 1);
        t.media_uri = if count > 0 { format!("x-rincon-queue:{LOCAL_UUID}#0") } else { String::new() };
        if !loaded {
            t.track_uri.clear();
        }
        if let Some(p) = position {
            t.rel_time = clock(p);
            t.position_age = 0.0;
            t.position_exact = true;
            t.position_waiting = false;
        }
        if self.is_local() {
            self.sync_position();
        }
        // The rooms list says what each room plays.
        if changed {
            self.refresh(|_| false);
        }
        self.dirty = true;
    }

    fn local_ask(&mut self, path: String, ask: Ask) {
        let token = self.next_id;
        self.next_id += 1;
        if let Some(local) = &mut self.local {
            local.tokens.insert(token, ask);
            // A track asked for is the owner's choice unless the one
            // before it ended by itself (`local_ended` says so after).
            if ask == Ask::Stream {
                local.following = false;
            }
        }
        self.requests.push(Request::Get { token, path });
    }

    fn local_post(&mut self, path: String, body: String, ask: Ask) {
        let token = self.next_id;
        self.next_id += 1;
        if let Some(local) = &mut self.local {
            local.tokens.insert(token, ask);
        }
        self.requests.push(Request::PostFor { token, path, body });
    }

    /// Whether this answer is the room's, which it then takes.
    pub(super) fn local_reply(&mut self, token: u64, result: &Result<String, String>) -> bool {
        let Some(ask) = self.local.as_mut().and_then(|l| l.tokens.remove(&token)) else { return false };
        let answer: Answer = match result {
            Ok(body) => serde_json::from_str(body).unwrap_or_default(),
            Err(_) => Answer { reason: "unknown".into(), ..Answer::default() },
        };
        match ask {
            Ask::Stream => self.local_take(answer),
            Ask::List => self.local_list(answer),
            Ask::Title => {
                let title = result.as_ref().ok().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()).and_then(|v| v.get("title").and_then(|t| t.as_str()).map(str::to_owned));
                self.local_title(token, title.unwrap_or_default());
            }
            Ask::Rate => {
                if answer.skip {
                    self.local_next(true);
                }
            }
            Ask::Saved => {
                let title = self.local.as_mut().map(|l| std::mem::take(&mut l.saving)).unwrap_or_default();
                if result.is_ok() {
                    self.show_toast(strings::fill(self.t(Key::QueueSaved), &[("title", &title)]));
                } else {
                    self.event(Event::CommandFailed(result.clone().err().unwrap_or_default()));
                }
            }
        }
        true
    }

    /// A source refused, in Sonora's words.
    fn local_refused(&mut self, detail: String) {
        let title = self.t(Key::LocalCannotPlay).to_owned();
        self.push(Kind::LocalRefused(detail), title, None);
    }

    fn refusal(&self, answer: &Answer) -> String {
        let key = match answer.reason.as_str() {
            "needs-speaker" => Key::LocalNeedsSpeaker,
            "needs-queue" => Key::LocalNeedsQueue,
            "needs-link" => Key::LocalNeedsLink,
            "service-refused" => Key::LocalServiceRefused,
            "protected" => Key::LocalProtected,
            _ => Key::PlayerCannotPlay,
        };
        strings::fill(self.t(key), &[("service", &answer.service)])
    }

    /// An answer that names a track or a station to play.
    fn local_take(&mut self, answer: Answer) {
        if answer.url.is_empty() || answer.hls {
            if answer.reason == "ended" {
                return self.local_ended(false);
            }
            let detail = self.refusal(&answer);
            return self.local_refused(detail);
        }
        let Some(local) = &mut self.local else { return };
        if !answer.session.is_empty() {
            local.session = answer.session.clone();
        }
        if let Some(queue) = answer.queue.clone() {
            let fresh = queue.len() != local.queue.len();
            local.queue = queue;
            local.station = false;
            if fresh && local.shuffled() {
                local.index = answer.index.and_then(|i| usize::try_from(i).ok());
                local.reshuffle();
            }
        } else if answer.index.is_none() && !answer.session.is_empty() && local.queue.is_empty() {
            local.station = true;
        }
        if let Some(i) = answer.index {
            local.index = usize::try_from(i).ok();
        }
        local.url = answer.url.clone();
        local.playing = true;
        // A stream with no length that comes through the backend may name
        // what is on, as a speaker reads it from the stream itself.
        let track_length = answer.track.as_ref().map_or(0.0, |t| seconds(&t.duration));
        let titled = answer.url.starts_with(PASSED_ON) && track_length <= 0.0 && local.queue.is_empty();
        local.title_due = titled.then_some(TITLE_FIRST);
        local.title_token = None;
        local.title_misses = 0;
        local.show = answer.track.as_ref().map(|t| t.show.clone()).unwrap_or_default();
        let follow = std::mem::take(&mut local.following);
        local.out.push(if follow { LocalOut::Follow(answer.url.clone()) } else { LocalOut::Play(answer.url.clone()) });
        let asked = local.asked.clone();
        let listed = local.index.and_then(|i| local.queue.get(i)).cloned();
        let track = answer.track.clone().unwrap_or_default();
        let station = local.station;
        let listed_any = !local.queue.is_empty();
        let zone = self.local_zone();
        let t = &mut zone.transport;
        let pick = |a: &str, b: &str, c: &str| [a, b, c].into_iter().find(|s| !s.is_empty()).unwrap_or("").to_owned();
        let listed = listed.unwrap_or_default();
        t.title = pick(&track.title, &listed.title, &asked.title);
        if t.title.is_empty() {
            t.title = answer.host.clone();
        }
        t.artist = if track.show.is_empty() { pick(&track.artist, &listed.artist, &asked.artist) } else { track.show.clone() };
        t.album = pick(&track.album, &listed.album, &asked.album);
        t.stream_content.clear();
        t.album_art_uri = pick(&track.art, &listed.art, &asked.art);
        // The service, and its id for the track, for the rating buttons.
        let uri = if listed.uri.is_empty() { asked.uri.clone() } else { listed.uri.clone() };
        let sid = listed.service_id.filter(|s| *s > 0).unwrap_or_else(|| crate::info::sid_of(&uri));
        let item_id = if track.id.is_empty() { crate::info::provider_id(&uri) } else { track.id.clone() };
        t.service_id = (sid > 0).then_some(sid);
        let length = seconds(&track.duration);
        t.track_duration = if length > 0.0 { clock(length) } else { String::new() };
        t.track_uri = answer.url;
        // Named as a speaker names what it plays, for the source line: the
        // service by its own name, a list as a queue with its place, and a
        // stream with no length as radio.
        t.service_name = answer.service.clone();
        t.source = if station || (!listed_any && length <= 0.0) {
            "radio"
        } else if listed_any {
            "queue"
        } else {
            "service_track"
        }
        .to_owned();
        if let Some(local) = &mut self.local {
            local.sid = sid;
            local.item_id = item_id;
        }
        self.local_mark(Some(0.0));
        self.refresh(|_| false);
    }

    /// Time passing: a stream that may name what is on is asked for its
    /// title now and then while it plays. True if the screen changed.
    pub(super) fn local_tick(&mut self, dt: f32) -> bool {
        let Some(local) = &mut self.local else { return false };
        if local.url.is_empty() || !local.playing || local.title_token.is_some() {
            return false;
        }
        let Some(left) = local.title_due.as_mut() else { return false };
        *left -= dt;
        if *left > 0.0 {
            return false;
        }
        local.title_due = Some(TITLE_EVERY);
        let url = local.url.clone();
        // The station's own name, which many streams send first, is passed over.
        let station = [local.asked.title.clone(), self.zone(LOCAL_UUID).map(|z| z.transport.title.clone()).unwrap_or_default()].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
        let token = self.next_id;
        self.local_ask(format!("/api/stream/title?url={}&station={}", encode(&url), encode(&station)), Ask::Title);
        if let Some(local) = &mut self.local {
            local.title_token = Some(token);
        }
        false
    }

    /// What the stream says is on, or nothing: it takes the second line of
    /// Now Playing, as a speaker's own reading of the stream does.
    fn local_title(&mut self, token: u64, title: String) {
        let Some(local) = &mut self.local else { return };
        if local.title_token != Some(token) {
            return;
        }
        local.title_token = None;
        if title.is_empty() {
            local.title_misses += 1;
            if local.title_misses >= TITLE_MISSES {
                local.title_due = None;
            }
        } else {
            local.title_misses = 0;
        }
        let show = local.show.clone();
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID) else { return };
        let t = &mut zone.transport;
        if t.stream_content == title {
            return;
        }
        t.stream_content = title;
        // The show on air stands in the same line while nothing is named.
        if !show.is_empty() {
            t.artist = if t.stream_content.is_empty() { show } else { String::new() };
        }
        self.refresh(|_| false);
        self.dirty = true;
    }

    /// What plays now, as an item of the list or the source asked for, for
    /// Info & Options.
    pub(super) fn local_item(&self) -> Option<Item> {
        let local = self.local.as_ref()?;
        if local.url.is_empty() {
            return None;
        }
        local.index.and_then(|i| local.queue.get(i)).cloned().or_else(|| Some(local.asked.clone()).filter(|i| !i.uri.is_empty()))
    }

    /// The song after this one in the order the list plays, for Now
    /// Playing: its title and artist.
    pub(super) fn local_next_words(&self) -> Option<String> {
        let local = self.local.as_ref()?;
        if local.station || local.url.is_empty() {
            return None;
        }
        let item = local.queue.get(local.step(1, false).filter(|i| Some(*i) != local.index).or_else(|| local.step(1, true))?)?;
        let words: Vec<&str> = [model::words(&item.title), model::words(&item.artist)].into_iter().filter(|s| !s.is_empty()).collect();
        (!words.is_empty()).then(|| words.join(" \u{b7} "))
    }

    /// The service's id for the track playing.
    pub(super) fn local_item_id(&self) -> String {
        self.local.as_ref().map(|l| l.item_id.clone()).unwrap_or_default()
    }

    /// Where the rating buttons are read: the service, its id for the
    /// track, and the room it was browsed through.
    pub(super) fn local_rating_path(&self) -> Option<String> {
        let local = self.local.as_ref()?;
        (local.sid > 0 && !local.item_id.is_empty()).then(|| format!("/api/stream/item-metadata?sid={}&item={}&zone={}", local.sid, encode(&local.item_id), encode(&local.home)))
    }

    /// Rate the track playing: straight to the service, as there is no
    /// speaker to rate through. A rating the service skips on moves on.
    pub(super) fn local_rate(&mut self, rating: &str, current: i64) {
        let Some(local) = &self.local else { return };
        let body = serde_json::json!({ "sid": local.sid, "item_id": local.item_id, "rating": rating, "current": current, "zone": local.home }).to_string();
        self.local_post("/api/stream/rate".to_owned(), body, Ask::Rate);
    }

    /// A track of the list moved: `from` and `before` from 0.
    pub(super) fn local_move(&mut self, from: usize, before: usize) {
        let Some(local) = &self.local else { return };
        if local.session.is_empty() {
            return;
        }
        let path = format!("/api/stream/{}/queue", encode(&local.session));
        let body = serde_json::json!({ "action": "move", "start": from, "count": 1, "insert_before": before }).to_string();
        self.local_post(path, body, Ask::List);
    }

    /// The list saved as a Sonos playlist, written through a speaker of the
    /// household it was browsed on.
    pub(super) fn local_save(&mut self, title: &str) -> bool {
        let Some(local) = &self.local else { return false };
        if local.session.is_empty() {
            return false;
        }
        let path = format!("/api/stream/{}/save", encode(&local.session));
        let body = serde_json::json!({ "title": title, "zone": local.home }).to_string();
        if let Some(local) = &mut self.local {
            local.saving = title.to_owned();
        }
        self.local_post(path, body, Ask::Saved);
        true
    }

    /// An answer that is the list and where the room is in it.
    fn local_list(&mut self, answer: Answer) {
        if !answer.reason.is_empty() && answer.queue.is_none() {
            let detail = self.refusal(&answer);
            return self.local_refused(detail);
        }
        let Some(local) = &mut self.local else { return };
        if !answer.session.is_empty() {
            local.session = answer.session.clone();
        }
        if let Some(queue) = answer.queue {
            local.queue = queue;
            local.station = false;
        }
        if let Some(i) = answer.index {
            local.index = usize::try_from(i).ok();
        }
        if local.shuffled() && local.order.len() != local.queue.len() {
            local.reshuffle();
        }
        let start = local.url.is_empty() && !local.queue.is_empty();
        self.local_mark(None);
        self.refresh(|k| *k == Kind::Queue);
        // A list begun with nothing playing starts at its first track.
        if start {
            self.local_jump(0);
        }
    }

    /// Play the list's track at `index`, from 0.
    fn local_jump(&mut self, index: usize) {
        let Some(local) = &self.local else { return };
        if local.session.is_empty() {
            return;
        }
        let path = format!("/api/stream/jump?session={}&index={index}", encode(&local.session));
        self.local_ask(path, Ask::Stream);
    }

    /// On to the next track, if there is one to go to: in the shuffled
    /// order while shuffled, round again with repeat, and the same track
    /// again with repeat one when it ends by itself (Next still moves on).
    fn local_next(&mut self, asked: bool) -> bool {
        let Some(local) = &self.local else { return false };
        if local.session.is_empty() {
            return false;
        }
        if let Some(i) = local.step(1, asked) {
            self.local_jump(i);
            return true;
        }
        if local.station {
            let path = format!("/api/stream/next?session={}", encode(&local.session));
            self.local_ask(path, Ask::Stream);
            return true;
        }
        false
    }

    /// A command for the room in hand, when that is the player itself.
    pub(super) fn local_command(&mut self, verb: &str, body: &str) {
        let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let Some(local) = &mut self.local else { return };
        match verb {
            "transport/play" if !local.url.is_empty() => {
                local.playing = true;
                local.out.push(LocalOut::Resume);
                self.local_mark(None);
            }
            "transport/pause" | "transport/stop" => {
                local.playing = false;
                local.out.push(LocalOut::Pause);
                self.local_mark(None);
            }
            "transport/next" => {
                self.local_next(true);
            }
            "transport/previous" => {
                if let Some(i) = local.step(-1, true) {
                    self.local_jump(i);
                }
            }
            "crossfade" => {
                let on = value.get("enabled").and_then(|v| v.as_bool()).unwrap_or(!self.settings.local_crossfade);
                self.settings.local_crossfade = on;
                self.settings_dirty = true;
                self.local_mark(None);
                self.refresh(|_| false);
            }
            "playmode" => {
                let mode = value.get("mode").and_then(|v| v.as_str()).unwrap_or("NORMAL").to_owned();
                let was = local.shuffled();
                local.mode = mode;
                if local.shuffled() && !was {
                    local.seed = local.seed.wrapping_add(self.now_utc as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
                    local.reshuffle();
                }
                self.local_mark(None);
                self.refresh(|_| false);
            }
            "seek" => {
                if let Some(n) = value.get("track").and_then(|v| v.as_u64()).filter(|n| *n > 0) {
                    self.local_jump(n as usize - 1);
                }
            }
            "volume" => {
                if let Some(level) = value.get("level").and_then(|v| v.as_i64()) {
                    self.settings.local_volume = level.clamp(0, 100) as u8;
                    self.settings_dirty = true;
                    self.local_level();
                }
            }
            "mute" => {
                local.muted = value.get("muted").and_then(|v| v.as_bool()).unwrap_or(!local.muted);
                self.local_level();
            }
            "source" => self.local_source(&value),
            // A sleep timer of its own: "H:MM:SS", or null for none.
            "sleep" => {
                let left = value.get("duration").and_then(|v| v.as_str()).and_then(model::parse_time);
                local.sleep_at = left.map(|s| self.now_utc + s as i64);
            }
            _ => {
                let title = self.t(Key::LocalCannotDo).to_owned();
                let detail = self.t(Key::LocalCannotDoMore).to_owned();
                self.push(Kind::LocalRefused(detail), title, None);
            }
        }
    }

    /// Pause the player's own output, if it plays (Pause All, the sleep timer).
    pub(super) fn local_pause(&mut self) {
        let Some(local) = &mut self.local else { return };
        if local.playing {
            local.playing = false;
            local.out.push(LocalOut::Pause);
            self.local_mark(None);
        }
    }

    fn local_level(&mut self) {
        let gain = self.local_gain();
        if let Some(local) = &mut self.local {
            local.out.push(LocalOut::Gain(gain));
        }
        self.place_local();
        self.dirty = true;
    }

    /// Something chosen to play, or to add to the room's list.
    fn local_source(&mut self, value: &serde_json::Value) {
        let text = |k: &str| value.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let flag = |k: &str| value.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let uri = text("uri");
        if uri.is_empty() {
            return;
        }
        let home = self.browse_room();
        let Some(local) = &mut self.local else { return };
        local.home = home.clone();
        if flag("enqueue") {
            let next = flag("next");
            if !local.session.is_empty() && !local.station {
                let path = format!("/api/stream/{}/queue", encode(&local.session));
                let body = serde_json::json!({ "action": "add", "uri": uri, "zone": home, "next": next }).to_string();
                return self.local_post(path, body, Ask::List);
            }
            // No list yet: one begins, headed by the track playing.
            let now = if local.station || local.url.is_empty() { String::new() } else { local.asked.uri.clone() };
            let body = serde_json::json!({ "uri": uri, "zone": home, "now_uri": now, "now_zone": home }).to_string();
            return self.local_post("/api/stream/queue".to_owned(), body, Ask::List);
        }
        local.asked = Item { uri: uri.clone(), title: text("title"), metadata: text("metadata"), ..Item::default() };
        local.session.clear();
        local.queue.clear();
        local.index = None;
        local.station = false;
        let path = format!("/api/stream?uri={}&zone={}", encode(&uri), encode(&home));
        self.local_ask(path, Ask::Stream);
    }

    /// The rows of the room's list, numbered as a speaker's queue is.
    pub(super) fn local_queue_rows(&self) -> Vec<Entry> {
        let Some(local) = &self.local else { return Vec::new() };
        local.queue.iter().enumerate().map(|(i, item)| self.item_entry(item.clone(), None, Some(i + 1))).collect()
    }

    /// A track taken out of the room's list (`n` from 1), or the list
    /// emptied, which stops the room.
    pub(super) fn local_edit(&mut self, remove: Option<u32>) {
        let Some(local) = &mut self.local else { return };
        if local.session.is_empty() {
            return;
        }
        let path = format!("/api/stream/{}/queue", encode(&local.session));
        let body = match remove {
            Some(n) => serde_json::json!({ "action": "remove", "index": n.saturating_sub(1) }),
            None => {
                local.out.push(LocalOut::Stop);
                local.url.clear();
                local.playing = false;
                serde_json::json!({ "action": "clear" })
            }
        };
        self.local_post(path, body.to_string(), Ask::List);
        self.local_mark(Some(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        app.take_requests();
        app.take_local_out();
        app
    }

    fn answer(app: &mut App, body: &str) {
        let token = app
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                Request::Get { token, .. } | Request::PostFor { token, .. } => Some(token),
                _ => None,
            })
            .expect("a request");
        assert!(app.local_reply(token, &Ok(body.to_owned())));
    }

    #[test]
    fn a_station_plays_on_the_player_and_asks_for_its_next_track() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        let asked = app.take_requests();
        assert!(matches!(&asked[0], Request::Get { path, .. } if path.starts_with("/api/stream?uri=x-sonosapi-radio")));
        app.requests = asked;
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","artist":"Band","duration":200}}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/k1".into())]);
        let zone = app.controlled().unwrap();
        assert_eq!(zone.transport.title, "Song A");
        assert!(zone.transport.is_playing && zone.transport.can_next);
        app.local_ended(false);
        assert!(matches!(&app.take_requests()[0], Request::Get { path, .. } if path == "/api/stream/next?session=s9"));
    }

    #[test]
    fn an_album_lists_its_tracks_and_jumps_among_them() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album","title":"Album"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/a","session":"s1","index":0,"queue":[{"title":"One"},{"title":"Two"}]}"#);
        assert_eq!(app.local_queue_rows().len(), 2);
        assert_eq!(app.controlled().unwrap().transport.track_number, 1);
        app.local_command("seek", r#"{"track":2}"#);
        assert!(matches!(&app.take_requests()[0], Request::Get { path, .. } if path == "/api/stream/jump?session=s1&index=1"));
    }

    #[test]
    fn a_refusal_is_explained_and_nothing_plays() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-file-cifs://share/a.mp3"}"#);
        answer(&mut app, r#"{"url":"","reason":"needs-speaker"}"#);
        assert!(app.take_local_out().is_empty());
        assert!(matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
    }

    #[test]
    fn the_sleep_timer_pauses_the_player() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.take_local_out();
        app.local_command("sleep", r#"{"duration":"0:15:00"}"#);
        app.now_utc += 14 * 60;
        app.local_progress(10.0, 0.0, true);
        assert!(app.take_local_out().is_empty());
        app.now_utc += 60;
        app.local_progress(11.0, 0.0, true);
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(!app.controlled().unwrap().transport.is_playing);
    }

    #[test]
    fn volume_and_mute_stay_on_the_player() {
        let mut app = app();
        app.local_command("volume", r#"{"level":50}"#);
        app.local_command("mute", r#"{"muted":true}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.25), LocalOut::Gain(0.0)]);
        assert!(app.take_requests().is_empty());
        assert_eq!(app.settings().local_volume, 50);
    }

    #[test]
    fn ok_on_the_volume_bar_mutes_and_unmutes_the_player() {
        // With speakers known, past the screen that looks for them.
        let mut app = app();
        app.skip_boot();
        app.event(crate::model::Event::Snapshot(Box::new(crate::sample::state())));
        app.set_room(LOCAL_UUID.to_owned());
        app.input(Input::VolumeUp);
        app.take_local_out();
        app.input(Input::Select);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.0)]);
        assert!(app.take_requests().is_empty(), "nothing goes to the backend");
        assert!(app.volume().is_some_and(|(_, muted)| muted));
        app.input(Input::Select);
        assert!(app.volume().is_some_and(|(_, muted)| !muted));
        assert!(matches!(app.take_local_out().as_slice(), [LocalOut::Gain(g)] if *g > 0.0));
    }

    #[test]
    fn a_stream_from_a_service_is_named_by_its_service_and_never_as_unknown() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s1?sid=321","title":"Reggae"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","service":"Harbor Radio","track":{"title":"Reggae","duration":0}}"#);
        assert_eq!(app.source_line(), "Harbor Radio");
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.com/live","title":"Live"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k2","track":{"title":"Live","duration":0}}"#);
        assert_eq!(app.source_line(), app.t(Key::SourceRadio), "a stream with no service is radio");
    }

    fn album(app: &mut App, tracks: usize) {
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album","title":"Album"}"#);
        let queue: Vec<String> = (0..tracks).map(|i| format!(r#"{{"title":"T{i}"}}"#)).collect();
        answer(app, &format!(r#"{{"url":"/api/stream/audio/a","session":"s1","index":0,"queue":[{}],"track":{{"title":"T0","duration":100}}}}"#, queue.join(",")));
        app.take_local_out();
    }

    fn jumped(app: &mut App) -> Option<usize> {
        app.take_requests().into_iter().find_map(|r| match r {
            Request::Get { path, .. } => path.split("index=").nth(1).and_then(|n| n.parse().ok()),
            _ => None,
        })
    }

    #[test]
    fn repeat_goes_round_the_list_and_repeat_one_plays_the_track_again_until_next() {
        let mut app = app();
        album(&mut app, 3);
        assert!(app.controlled().unwrap().transport.can_repeat);
        app.local.as_mut().unwrap().index = Some(2);
        app.local_ended(false);
        assert_eq!(jumped(&mut app), None, "the end of the list, with no repeat");
        app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
        app.local.as_mut().unwrap().index = Some(2);
        app.local_ended(false);
        assert_eq!(jumped(&mut app), Some(0), "round again");
        app.local_command("playmode", r#"{"mode":"REPEAT_ONE"}"#);
        app.local.as_mut().unwrap().index = Some(1);
        app.local_ended(false);
        assert_eq!(jumped(&mut app), Some(1), "the same track again");
        app.local_command("transport/next", "{}");
        assert_eq!(jumped(&mut app), Some(2), "Next still moves on");
        assert_eq!(app.controlled().unwrap().transport.repeat(), 2);
    }

    #[test]
    fn shuffle_plays_every_track_once_starting_from_the_one_playing() {
        let mut app = app();
        album(&mut app, 8);
        app.local.as_mut().unwrap().index = Some(3);
        app.local_command("playmode", r#"{"mode":"SHUFFLE_NOREPEAT"}"#);
        assert!(app.controlled().unwrap().transport.shuffle());
        let mut heard = vec![3];
        loop {
            app.local_ended(false);
            let Some(next) = jumped(&mut app) else { break };
            heard.push(next);
            app.local.as_mut().unwrap().index = Some(next);
        }
        let mut sorted = heard.clone();
        sorted.sort();
        assert_eq!(sorted, (0..8).collect::<Vec<_>>(), "each once: {heard:?}");
        assert_ne!(heard, (3..8).chain(0..3).collect::<Vec<_>>(), "not in order");
        // Previous goes back the way it came.
        app.local_command("transport/previous", "{}");
        assert_eq!(jumped(&mut app), Some(heard[6]));
    }

    #[test]
    fn crossfade_is_this_devices_own_and_kept() {
        let mut app = app();
        album(&mut app, 2);
        assert!(app.controlled().unwrap().transport.can_crossfade);
        app.take_local_out();
        app.local_command("crossfade", r#"{"enabled":true}"#);
        // The first of two tracks has one to fade into.
        assert_eq!(app.take_local_out(), vec![LocalOut::Crossfade(true)]);
        assert!(app.controlled().unwrap().transport.crossfade);
        assert!(app.settings().local_crossfade, "kept for the next start");
        // Repeated on itself, a track is not crossed.
        app.local_command("playmode", r#"{"mode":"REPEAT_ONE"}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Crossfade(false)]);
        app.local_command("playmode", r#"{"mode":"NORMAL"}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Crossfade(true)]);
        // The track after one that ended by itself keeps what is left of
        // it; one the owner chose does not. The last has nothing after it.
        assert!(app.take_requests().is_empty(), "nothing goes to a speaker");
        let next = |app: &mut App, to: usize, body: &str| {
            let (token, path) = app.take_requests().into_iter().find_map(|r| match r {
                Request::Get { token, path } => Some((token, path)),
                _ => None,
            }).expect("the track is asked for");
            assert!(path.ends_with(&format!("index={to}")), "{path}");
            assert!(app.local_reply(token, &Ok(body.to_owned())));
        };
        app.local_ended(false);
        next(&mut app, 1, r#"{"url":"/api/stream/audio/k2","index":1}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Follow("/api/stream/audio/k2".into()), LocalOut::Crossfade(false)]);
        app.local_command("transport/previous", "{}");
        next(&mut app, 0, r#"{"url":"/api/stream/audio/k1","index":0}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/k1".into()), LocalOut::Crossfade(true)]);
    }

    fn posted(app: &mut App) -> Vec<(String, String)> {
        app.take_requests().into_iter().filter_map(|r| match r {
            Request::PostFor { path, body, .. } => Some((path, body)),
            _ => None,
        }).collect()
    }

    #[test]
    fn this_devices_list_moves_saves_and_names_the_next_song() {
        let mut app = app();
        album(&mut app, 3);
        app.local_move(0, 2);
        let sent = posted(&mut app);
        assert_eq!(sent[0].0, "/api/stream/s1/queue");
        assert!(sent[0].1.contains(r#""action":"move""#) && sent[0].1.contains(r#""insert_before":2"#), "{}", sent[0].1);
        assert!(app.local_save("Road Trip"));
        let sent = posted(&mut app);
        assert_eq!(sent[0].0, "/api/stream/s1/save");
        assert!(sent[0].1.contains("Road Trip"));
        assert_eq!(app.local_next_words().as_deref(), Some("T1"));
    }

    #[test]
    fn this_devices_track_is_rated_through_its_service() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:st1?sid=236","title":"Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","service":"Harbor Radio","track":{"title":"Song A","id":"tr:42","duration":200}}"#);
        assert_eq!(app.controlled().unwrap().transport.service_id, Some(236));
        let path = app.local_rating_path().unwrap();
        assert!(path.starts_with("/api/stream/item-metadata?sid=236&item=tr%3A42"), "{path}");
        app.local_rate("1", 0);
        let sent = posted(&mut app);
        assert_eq!(sent[0].0, "/api/stream/rate");
        assert!(sent[0].1.contains(r#""item_id":"tr:42""#));
    }

    #[test]
    fn what_this_device_plays_stays_when_a_speaker_is_taken_in_hand_and_the_household_is_read_again() {
        let mut app = app();
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.set_room(LOCAL_UUID.to_owned());
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.local_progress(42.0, 0.0, true);
        // Another room is taken in hand and played to; the backend sends
        // its picture of the speakers again, which has no such room as this.
        let speaker = app.state.zones.iter().find(|z| z.uuid != LOCAL_UUID).unwrap().uuid.clone();
        app.set_room(speaker);
        app.zone_post("transport/play", String::new());
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.local_progress(43.0, 0.0, true);
        app.set_room(LOCAL_UUID.to_owned());
        let zone = app.controlled().unwrap();
        assert_eq!(zone.uuid, LOCAL_UUID);
        assert_eq!(app.state.zones.iter().filter(|z| z.uuid == LOCAL_UUID).count(), 1);
        assert!(zone.transport.is_playing);
        assert!(model::has_music(&zone.transport), "never \"No music selected\" while it plays");
        assert_eq!(app.now_lines(&zone.transport)[0], "Harbor FM");
        assert_eq!(zone.transport.track_uri, "http://example.invalid/live");
        assert_eq!(zone.transport.source, "radio");
    }

    /// The path of the title question out now, answered with `title`.
    fn title(app: &mut App, title: &str) -> String {
        let (token, path) = app
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                Request::Get { token, path } if path.starts_with("/api/stream/title") => Some((token, path)),
                _ => None,
            })
            .expect("the title asked for");
        assert!(app.local_reply(token, &Ok(serde_json::json!({ "title": title }).to_string())));
        path
    }

    #[test]
    fn a_radio_stream_on_this_device_shows_what_the_stream_says_is_on() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/reggae","title":"Harbor Reggae"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k7","upstream":"http://example.invalid/reggae"}"#);
        app.take_requests();
        // Not at once: the stream opens with its own name.
        app.tick(1.0);
        assert!(app.take_requests().is_empty());
        app.tick(2.5);
        let path = title(&mut app, "Night Tide - Low Sun");
        assert_eq!(path, "/api/stream/title?url=%2Fapi%2Fstream%2Faudio%2Fk7&station=Harbor%20Reggae");
        let lines = app.now_lines(&app.controlled().unwrap().transport);
        assert_eq!(lines[0], "Harbor Reggae");
        assert_eq!(lines[1], "Night Tide - Low Sun");
        // Asked again as it plays, and not while paused.
        app.tick(9.0);
        assert!(app.take_requests().is_empty());
        app.local_command("transport/pause", "");
        app.tick(5.0);
        assert!(app.take_requests().is_empty());
        app.local_command("transport/play", "");
        app.tick(1.5);
        title(&mut app, "Night Tide - Shoreline");
        assert_eq!(app.now_lines(&app.controlled().unwrap().transport)[1], "Night Tide - Shoreline");
        // An answer about a stream since replaced is dropped, and the new
        // stream starts with nothing named.
        app.tick(10.0);
        let stale = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, .. } => Some(token), _ => None }).unwrap();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/other","title":"Other FM"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k8"}"#);
        assert!(app.local_reply(stale, &Ok(r#"{"title":"Old Song"}"#.to_owned())));
        assert_eq!(app.now_lines(&app.controlled().unwrap().transport)[1], "");
        // Three empty answers in a row and the stream is left alone.
        for _ in 0..3 {
            app.tick(10.0);
            title(&mut app, "");
        }
        app.tick(30.0);
        assert!(app.take_requests().is_empty());
    }

    #[test]
    fn only_a_stream_the_backend_passes_on_is_asked_for_its_title() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Live"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.tick(20.0);
        assert!(app.take_requests().is_empty(), "a stream fetched from its station directly");
        album(&mut app, 3);
        app.take_requests();
        app.tick(20.0);
        assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.starts_with("/api/stream/title"))), "a track of a list");
    }
}
