// SPDX-License-Identifier: AGPL-3.0-only

//! The app: its state, what input and backend events do to it, and what it
//! asks of the backend in return.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::drum::{Mark, BEAT_RATE};
use crate::entry::{EntryScreen, Outcome};
use crate::wifi::{self, Security, Wifi};
use crate::image::{ImageId, Images};
use crate::input::Input;
use crate::list::{Action, Entry, HostAction, How, Kind, ListScreen};
use crate::model::{self, encode, json_string, Event, Item, Request, State, Transport, Zone};
use crate::strings::{self, Key, LOCALES};
use crate::sound::{Sound, Wanted};
use crate::style::{self, Picture, Style};
use crate::zones;
use crate::motion;
use crate::lyrics::{self, Answer};

/// Rows asked for at a time.
const PAGE: usize = 100;
/// Fetch the next page when the focus is this close to the end.
/// Detents closer together than this, in seconds, are one spin.
const WHEEL_RUN_GAP: f32 = 0.16;
const PAGE_AHEAD: usize = 30;
const VOLUME_SHOWN: f32 = 1.8;
/// How long the app's own idea of the volume outranks the backend's.
const VOLUME_HOLD: f32 = 1.5;
const TOAST_SHOWN: f32 = 2.6;
/// How long the wheel rests on a style before the screen wears it, and
/// how long one style takes to fade into the next.
const STYLE_REST: f32 = 0.14;
const STYLE_FADE: f32 = 0.25;
/// How long a tick may spend drawing the picture in motion, in milliseconds.
const MOTION_BUDGET_MS: f32 = 7.0;
const MOTION_BUDGET_GLIDING_MS: f32 = 2.5;

/// How the picture in motion is coming along.
struct MotionRun {
    /// Seconds since the last frame was handed over, and how long the one
    /// before took; how far the newest frame has faded in.
    age: f32,
    period: f32,
    fade: f32,
    /// What a row costs, in milliseconds, as measured.
    row_ms: f32,
}

impl Default for MotionRun {
    fn default() -> Self {
        MotionRun { age: 0.0, period: 1.0, fade: 1.0, row_ms: 1.0 }
    }
}

/// Lyrics: how long a hand on them keeps them where it left them; a song
/// whose singing starts this late has a line of music first; and the
/// letters in a row.
const LYRICS_HOLD: f32 = 5.0;
const LYRICS_LEAD: f32 = 2.0;
const LYRICS_ROW: usize = 34;
const KEY_VOLUME_STEP: i32 = 2;
pub const COVER_SIZE: u32 = 164;
pub const THUMB_ART: u32 = 64;
/// Pictures kept before the least recently drawn are dropped.
const ART_KEPT: usize = 72;

/// Where the host stands with updating the app.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Update {
    /// Not looked yet, or this host cannot update.
    #[default]
    Unknown,
    Checking,
    UpToDate,
    Available(String),
    /// Downloading and installing, with percent done.
    Working(u8),
    Failed(String),
}

/// A style in a settings file: its id. A number, from before styles had
/// ids, is still read.
mod style_id {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::style;

    pub fn serialize<S: Serializer>(index: &usize, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(style::ALL[*index % style::ALL.len()].id)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<usize, D::Error> {
        let name = match serde_json::Value::deserialize(from)? {
            serde_json::Value::String(id) => id,
            other => other.to_string(),
        };
        Ok(style::index_of(&name).unwrap_or(style::BASIC_BLACK))
    }
}

/// What survives a restart. The host stores it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The style's place in `style::ALL`. Stored by its id.
    #[serde(with = "style_id")]
    pub style: usize,
    pub locale: String,
    /// The room last controlled, by id and by name.
    pub room: String,
    pub room_name: String,
    pub home_ring: bool,
    pub invert_wheel: bool,
    /// The frame rate is shown in the status line.
    pub debug: bool,
    /// Lyrics may be looked up (the owner has read what that sends).
    pub lyrics_agreed: bool,
    /// The controller's sounds: "on", "keyboard" or "off", as Sonora stores it.
    pub sounds: String,
    pub brightness: u8,
    pub display_sleep: u32,
    /// Minutes east of UTC for the clock; None is the system's own zone.
    /// A zone of the speakers' table chosen by hand; with none, the
    /// player keeps the zone the speakers keep.
    pub time_zone: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            style: 0,
            locale: "en-US".into(),
            room: String::new(),
            room_name: String::new(),
            home_ring: false,
            invert_wheel: false,
            debug: false,
            lyrics_agreed: false,
            sounds: "on".to_owned(),
            brightness: 8,
            display_sleep: 30,
            time_zone: None,
        }
    }
}

pub enum Screen {
    List(ListScreen),
    Now,
    /// Typing a Wi-Fi password for the named network.
    Entry(EntryScreen),
}

enum Fetch {
    Page,
    Whole,
    Services,
    Alarms,
}

#[derive(Clone, Copy, PartialEq)]
enum Art {
    Asked,
    Here,
    Failed,
}

pub struct App {
    pub(crate) settings: Settings,
    settings_dirty: bool,
    pub(crate) state: State,
    pub(crate) have_state: bool,
    pub(crate) online: bool,
    /// A room in the group being controlled.
    pub(crate) room: String,
    pub(crate) stack: Vec<Screen>,
    requests: Vec<Request>,
    host_actions: Vec<HostAction>,
    next_id: u64,
    pending: HashMap<u64, (u64, Fetch)>,
    /// Sounds made since the host last took them.
    sounds: Vec<Sound>,
    pub(crate) images: Images,
    /// The style as worn now: the chosen one, its highlight taken from
    /// the cover of what plays where the style has it so.
    worn: Style,
    /// What `worn` was made from: the style and the cover.
    worn_from: (usize, Option<ImageId>),
    /// The style the wheel rests on in a kind's list, worn before it is kept.
    tried: Option<usize>,
    /// Frames drawn in the last second, as the host counts them.
    pub(crate) fps: f32,
    /// The words of the song in hand, once looked up, by its key; and the lookup out.
    lyrics: Option<(String, lyrics::Answer)>,
    lyrics_token: Option<(u64, String)>,
    /// Seconds since a hand last turned the lyrics.
    lyrics_hand: f32,
    /// The time now, seconds since 1970 in UTC, as the host last said.
    now_utc: i64,
    /// The offset from UTC the speakers keep, once read, and the read out.
    speaker_offset: Option<i32>,
    time_token: Option<u64>,
    time_asked: f32,
    /// The style faded out of, and how much of it is still showing.
    fading: Option<(usize, f32)>,
    art: HashMap<ImageId, (Art, u64)>,
    frame: u64,
    /// Seconds into the track, counted locally between reports.
    pub(crate) position: f32,
    pub(crate) volume_shown: f32,
    volume_local: Option<(i32, f32)>,
    pub(crate) toast: String,
    update: Update,
    /// The name of another app the host can hand the player to.
    other_app: Option<String>,
    pub(crate) wifi: Wifi,
    wifi_requests: Vec<wifi::Request>,
    /// The Wi-Fi screen on the stack was put there unasked, at this depth.
    wifi_shown: Option<usize>,
    pub(crate) toast_left: f32,
    /// Wheel detents in a row in one direction, and how long since the last.
    wheel_run: (i32, u32, f32),
    pub(crate) clock: String,
    pub(crate) battery: Option<f32>,
    /// The style in motion, running, and the frame it last made.
    motion: Option<motion::Engine>,
    motion_frame: u64,
    motion_run: MotionRun,
    /// The clock the playing bars move to, running while any are shown.
    pub(crate) beat: f32,
    dirty: bool,
    shown_second: i64,
}

fn hash(text: &str) -> ImageId {
    // FNV-1a.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        h = (h ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The backend path that serves a picture at `size`, from an item's `art`
/// field or an absolute URL.
pub fn art_path(art: &str, size: u32) -> String {
    if art.starts_with("/api/art?") {
        format!("{art}&s={size}")
    } else {
        format!("/api/art?u={}&s={size}", encode(art))
    }
}

impl App {
    pub fn new(settings: Settings) -> App {
        let mut app = App {
            settings,
            settings_dirty: false,
            state: State::default(),
            have_state: false,
            online: false,
            room: String::new(),
            stack: Vec::new(),
            requests: Vec::new(),
            host_actions: Vec::new(),
            next_id: 1,
            pending: HashMap::new(),
            sounds: Vec::new(),
            images: Images::default(),
            worn: style::ALL[style::BASIC_BLACK],
            worn_from: (usize::MAX, None),
            tried: None,
            fps: 0.0,
            lyrics: None,
            lyrics_token: None,
            lyrics_hand: f32::MAX,
            now_utc: 0,
            speaker_offset: None,
            time_token: None,
            time_asked: f32::MAX,
            fading: None,
            art: HashMap::new(),
            frame: 0,
            position: 0.0,
            volume_shown: 0.0,
            volume_local: None,
            toast: String::new(),
            update: Update::Unknown,
            other_app: None,
            wifi: Wifi::default(),
            wifi_requests: Vec::new(),
            wifi_shown: None,
            toast_left: 0.0,
            wheel_run: (0, 0, 0.0),
            clock: String::new(),
            battery: None,
            motion: None,
            motion_frame: 0,
            motion_run: MotionRun::default(),
            beat: 0.0,
            dirty: true,
            shown_second: -1,
        };
        app.settings.style %= style::ALL.len();
        app.room = app.settings.room.clone();
        let rooms = app.new_list(Kind::Rooms, String::new());
        app.stack.push(Screen::List(rooms));
        app.wear();
        app.sound(Sound::Boot);
        app
    }

    // ---- what the host reads and sets ----

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// True once after each change to the settings.
    pub fn take_settings_changed(&mut self) -> bool {
        std::mem::take(&mut self.settings_dirty)
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// The style in motion: told what the screen shows and what plays, a
    /// step on, and a new frame made of it.
    fn run_motion(&mut self, dt: f32) {
        let playing = self.controlled().is_some_and(|z| z.transport.is_playing);
        let song = self.controlled().and_then(|z| {
            let length = model::parse_time(&z.transport.track_duration).filter(|d| *d > 0.0)?;
            Some((self.position / length, if z.transport.is_playing { 1.0 / length } else { 0.0 }))
        });
        let (album, room) = self.controlled().map(|z| (z.transport.album.clone(), z.uuid.clone())).unwrap_or_default();
        let cover = self.cover().filter(|c| c.1).map(|c| c.0);
        let (lens, quiet, place) = match self.top() {
            Screen::List(l) => (true, false, if l.entries.len() > 1 { l.drum.focus() as f32 / (l.entries.len() - 1) as f32 } else { 0.0 }),
            Screen::Entry(_) => (false, true, 0.0),
            Screen::Now => (false, false, 0.0),
        };
        let art = matches!(self.top(), Screen::Now).then(|| crate::view::now_cover());
        let want = motion::Want { lens, quiet, depth: (self.stack.len() - 1) as f32, place, art, playing, song };
        // Less time for the picture while the list glides, so its frames come on time.
        let budget = if self.gliding() { MOTION_BUDGET_GLIDING_MS } else { MOTION_BUDGET_MS };
        let images = &self.images;
        let Some(engine) = &mut self.motion else { return };
        engine.subject(cover.and_then(|id| images.get(id).map(|image| (id, image))), &album, &room);
        engine.step(dt, &want);
        let (w, h) = engine.size(crate::view::W as u32, crate::view::H as u32);
        let (screen_w, screen_h) = (crate::view::W, crate::view::H);
        let m = &mut self.motion_run;
        m.age += dt;
        m.fade = (m.fade + dt / m.period).min(1.0);
        let frame = if self.motion_frame == 0 {
            // The first frame at once, coarse, so the style is seen at once.
            Some(engine.render((w / 2).max(1), (h / 2).max(1), screen_w, screen_h, quiet))
        } else {
            // A few rows a tick, as many as fit the time a tick can spare.
            let m = &mut self.motion_run;
            let rows = ((budget / m.row_ms.max(0.01)) as u32).clamp(1, h);
            let started = std::time::Instant::now();
            let frame = engine.work(w, h, screen_w, screen_h, quiet, rows);
            let spent = started.elapsed().as_secs_f32() * 1000.0;
            m.row_ms = m.row_ms * 0.8 + spent / rows as f32 * 0.2;
            frame
        };
        let Some(frame) = frame else { return };
        // The new frame fades in over the time this one took, so the
        // picture moves on smoothly however slow the frames come.
        let m = &mut self.motion_run;
        if self.motion_frame > 0 {
            m.period = m.age.clamp(0.1, 4.0);
        }
        m.age = 0.0;
        m.fade = if self.motion_frame == 0 { 1.0 } else { 0.0 };
        // Three names in turn: the frame shown, the one it fades from, and
        // one free, so the screen sees each new frame as new.
        self.motion_frame += 1;
        self.images.insert(motion::FRAME_ID + self.motion_frame % 3, frame);
        self.images.remove(motion::FRAME_ID + (self.motion_frame + 1) % 3);
    }

    /// The frames of the style in motion to draw: the one fading in, how
    /// far it is in, and the one it fades in over.
    pub(crate) fn motion_frame(&self) -> Option<(ImageId, f32, Option<ImageId>)> {
        let id = motion::FRAME_ID + self.motion_frame % 3;
        let was = motion::FRAME_ID + (self.motion_frame + 2) % 3;
        if self.motion.is_none() || !self.images.contains(id) {
            return None;
        }
        let fade = self.motion_run.fade;
        Some((id, fade, (fade < 1.0 && self.images.contains(was)).then_some(was)))
    }

    /// The song in hand, to look up.
    fn lyrics_song(&self) -> Option<lyrics::Song> {
        self.controlled().and_then(|z| lyrics::song_of(&z.transport))
    }

    /// Look up the words of the song in hand, unless they are known or
    /// being looked up, or the owner has not agreed to it.
    fn want_lyrics(&mut self) {
        let Some(song) = self.lyrics_song() else { return };
        let key = song.key();
        if !self.settings.lyrics_agreed || self.lyrics.as_ref().is_some_and(|(k, _)| *k == key) || self.lyrics_token.as_ref().is_some_and(|(_, k)| *k == key) {
            return;
        }
        let token = self.next_id;
        self.next_id += 1;
        self.lyrics_token = Some((token, key));
        self.requests.push(Request::Lyrics { token, song });
    }

    /// The lines of timed words, with a line of music before the singing
    /// when the singing starts late.
    fn timed_lines(&self) -> Option<Vec<(f32, String)>> {
        let key = self.lyrics_song()?.key();
        match &self.lyrics {
            Some((k, Answer::Timed(lines))) if *k == key => {
                let mut lines = lines.clone();
                if lines.first().is_some_and(|l| l.0 >= LYRICS_LEAD) {
                    lines.insert(0, (0.0, String::new()));
                }
                Some(lines)
            }
            _ => None,
        }
    }

    fn lyrics_entries(&self) -> Vec<Entry> {
        let t = |key| self.t(key);
        let note = |key| Entry::new(t(key), Action::None).dim();
        // A row is one line of type; longer is carried to the next.
        let fits = |s: &str| s.chars().count() <= LYRICS_ROW;
        if !self.settings.lyrics_agreed {
            // The notice is the page's paragraph (`prose`); these are its answers.
            return vec![Entry::new(t(Key::Yes), Action::LyricsAgree), Entry::new(t(Key::No), Action::Cancel)];
        }
        let Some(song) = self.lyrics_song() else { return vec![note(Key::LyricsNone)] };
        let answer = match &self.lyrics {
            Some((k, a)) if *k == song.key() => a,
            _ => return vec![note(Key::LyricsLoading)],
        };
        let credit = Entry::new(t(Key::LyricsCredit), Action::None).dim();
        match answer {
            Answer::Timed(_) => {
                let mut rows: Vec<Entry> = self
                    .timed_lines()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(at, words)| {
                        // A break in the singing is a note; a long line goes on below.
                        let parts = if words.is_empty() { vec!["\u{266a}".to_owned()] } else { lyrics::wrap(&words, fits) };
                        let entry = Entry::new(parts[0].clone(), Action::SeekTo(at));
                        if parts.len() > 1 { entry.detail(parts[1..].join(" ")) } else { entry }
                    })
                    .collect();
                rows.push(credit);
                rows
            }
            Answer::Plain(text) => {
                let mut rows = vec![note(Key::LyricsUntimed)];
                for line in text.lines() {
                    if line.trim().is_empty() {
                        rows.push(Entry::new("", Action::None));
                    } else {
                        rows.extend(lyrics::wrap(line.trim(), fits).into_iter().map(|w| Entry::new(w, Action::None)));
                    }
                }
                rows.push(credit);
                rows
            }
            Answer::Instrumental => vec![note(Key::LyricsInstrumental)],
            Answer::None => vec![note(Key::LyricsNone)],
            Answer::Error => vec![note(Key::LyricsError)],
        }
    }

    /// The paragraph a list shows beside its choices, if any.
    pub(crate) fn prose(&self, list: &ListScreen) -> String {
        if list.kind == Kind::Lyrics && !self.settings.lyrics_agreed {
            return self.t(Key::LyricsNotice).to_owned();
        }
        String::new()
    }

    /// Keep the line being sung on the line, unless a hand has just put
    /// the words somewhere else. `now` brings it there at once.
    fn follow_lyrics(&mut self, now: bool) {
        let Some(lines) = self.timed_lines() else { return };
        if !now && self.lyrics_hand < LYRICS_HOLD {
            return;
        }
        let at = lyrics::line_at(&lines, self.position).unwrap_or(0);
        if let Some(Screen::List(list)) = self.stack.last_mut() {
            if list.kind == Kind::Lyrics && list.drum.focus() != at {
                if now {
                    list.drum.jump(at);
                } else {
                    let len = list.entries.len();
                    list.drum.glide(at, len);
                }
                self.dirty = true;
            }
        }
    }

    /// Tell the app the time: seconds since 1970, UTC.
    pub fn set_clock(&mut self, now_utc: i64) {
        self.now_utc = now_utc;
    }

    /// The offset from UTC the player's clock shows, in minutes: the zone
    /// chosen, or the speakers' own. None until either is known.
    pub fn utc_offset(&self) -> Option<i32> {
        match self.settings.time_zone {
            Some(zone) => Some(zones::offset_at(zone, self.now_utc)),
            None => self.speaker_offset,
        }
    }

    /// Ask the speakers for their time now and then, to keep their zone.
    fn ask_time(&mut self, dt: f32) {
        self.time_asked += dt;
        let due = if self.speaker_offset.is_some() { 3600.0 } else { 30.0 };
        if self.settings.time_zone.is_some() || self.time_token.is_some() || self.time_asked < due || self.now_utc == 0 {
            return;
        }
        let Some(uuid) = self.state.zones.first().map(|z| z.uuid.clone()) else { return };
        self.time_asked = 0.0;
        let token = self.next_id;
        self.next_id += 1;
        self.time_token = Some(token);
        self.requests.push(Request::Get { token, path: format!("/api/time?zone={}", encode(&uuid)) });
    }

    /// Make a sound, if the owner wants that one.
    pub fn sound(&mut self, sound: Sound) {
        if Wanted::from_setting(&self.settings.sounds).allows(sound) {
            self.sounds.push(sound);
        }
    }

    /// The sounds to play, in order.
    pub fn take_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }

    pub fn take_host_actions(&mut self) -> Vec<HostAction> {
        std::mem::take(&mut self.host_actions)
    }

    pub fn images(&self) -> &Images {
        &self.images
    }

    pub fn style(&self) -> &Style {
        &self.worn
    }

    /// Put on the chosen style: its backdrop among the pictures, and its
    /// highlight. Nothing happens if neither the style nor the cover has
    /// changed.
    /// The style on the screen: the one tried, or else the one kept.
    pub(crate) fn worn_index(&self) -> usize {
        self.tried.unwrap_or(self.settings.style) % style::ALL.len()
    }

    /// The style being faded out of, with how much of it shows.
    pub(crate) fn fading(&self) -> Option<(usize, f32)> {
        self.fading.map(|(index, left)| (index, (left / STYLE_FADE).clamp(0.0, 1.0)))
    }

    fn wear(&mut self) {
        let index = self.worn_index();
        let chosen = &style::ALL[index];
        let cover = match self.cover() {
            Some((id, true)) if chosen.accent_from_cover => Some(id),
            _ => None,
        };
        if self.worn_from == (index, cover) {
            return;
        }
        if self.worn_from.0 != index {
            // One style fades into the next. The one before is kept until
            // it has gone; one faded out of earlier goes now.
            if let Some((gone, _)) = self.fading.take() {
                if gone != index {
                    for id in [style::wall_id(gone), style::calm_id(gone)] {
                        self.images.remove(id);
                    }
                }
            }
            if self.worn_from.0 < style::ALL.len() {
                self.fading = Some((self.worn_from.0, STYLE_FADE));
            }
            for (id, picture) in [(style::wall_id(index), chosen.wall), (style::calm_id(index), chosen.calm)] {
                if let Some(image) = picture.and_then(style::decode) {
                    self.images.insert(id, image);
                }
            }
        }
        if self.worn_from.0 != index {
            // A style in motion starts its picture; another stops it.
            self.motion = chosen.motion.and_then(|m| {
                let (y, mo, d) = zones::date_of(self.now_utc + self.utc_offset().unwrap_or(0) as i64 * 60);
                motion::Engine::new(m, chosen.light, chosen.ground_bottom.hex(), &format!("{y}-{mo}-{d}"))
            });
            for id in [motion::FRAME_ID, motion::FRAME_ID + 1, motion::FRAME_ID + 2] {
                self.images.remove(id);
            }
            self.motion_frame = 0;
            self.motion_run = MotionRun::default();
        }
        self.worn = *chosen;
        if let Some(accent) = cover.and_then(|id| self.images.get(id)).and_then(|image| style::cover_accent(image, chosen)) {
            self.worn.accent = accent;
        }
        self.worn_from = (index, cover);
        self.dirty = true;
    }

    pub fn locale(&self) -> usize {
        strings::locale_index(&self.settings.locale)
    }

    pub fn t(&self, key: Key) -> &'static str {
        strings::text(self.locale(), key)
    }

    /// The time of day, for the status line.
    pub fn set_time(&mut self, hour: u32, minute: u32) {
        let clock = if self.locale() == 0 {
            format!("{}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" })
        } else {
            format!("{hour:02}:{minute:02}")
        };
        if clock != self.clock {
            self.clock = clock;
            self.dirty = true;
        }
    }

    /// Draw on the next tick whether or not anything changed.
    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// The host's news about Wi-Fi. With no connection the networks are
    /// shown unasked; they go away again once one is joined.
    pub fn set_wifi(&mut self, wifi: Wifi) {
        if wifi == self.wifi {
            return;
        }
        let joined = self.wifi.connected.is_none() && wifi.connected.is_some();
        self.wifi = wifi;
        let showing = self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::Wifi));
        if self.wifi.needed && !showing {
            self.wifi_shown = Some(self.stack.len());
            let title = self.t(Key::Wifi).to_owned();
            self.push(Kind::Wifi, title, None);
            self.wifi_requests.push(wifi::Request::Scan);
        } else if joined {
            if let Some(depth) = self.wifi_shown.take() {
                self.stack.truncate(depth.max(1));
            }
        }
        if !self.wifi.needed && self.wifi.connected.is_some() {
            self.wifi_shown = None;
        }
        self.refresh(|_| false);
        let scanning = self.wifi.scanning;
        let loading = self.t(Key::Loading).to_owned();
        for screen in &mut self.stack {
            if let Screen::List(list) = screen {
                if list.kind == Kind::Wifi {
                    list.message = if list.entries.is_empty() && scanning { loading.clone() } else { String::new() };
                }
            }
        }
    }

    /// Show the networks now.
    pub fn open_wifi(&mut self) {
        if !self.wants_networks() {
            let title = self.t(Key::Wifi).to_owned();
            self.push(Kind::Wifi, title, None);
            self.wifi_requests.push(wifi::Request::Scan);
            self.dirty = true;
        }
    }

    pub fn take_wifi_requests(&mut self) -> Vec<wifi::Request> {
        std::mem::take(&mut self.wifi_requests)
    }

    /// True while the networks or the password screen is on top, which is
    /// when the host should keep looking for networks.
    pub fn wants_networks(&self) -> bool {
        matches!(self.top(), Screen::List(l) if l.kind == Kind::Wifi) || matches!(self.top(), Screen::Entry(_))
    }

    /// Name another app the host can hand the player to, or none. It gets
    /// a row at the end of Settings.
    pub fn set_other_app(&mut self, name: Option<String>) {
        if name != self.other_app {
            self.other_app = name;
            self.refresh(|_| false);
        }
    }

    /// The host's news about updating the app.
    pub fn set_update(&mut self, update: Update) {
        if update != self.update {
            self.update = update;
            self.refresh(|_| false);
        }
    }

    /// Tell the app how many frames the host drew in the last second.
    pub fn set_fps(&mut self, fps: f32) {
        if self.settings.debug && (fps - self.fps).abs() >= 0.5 {
            self.dirty = true;
        }
        self.fps = fps;
    }

    pub fn set_battery(&mut self, level: Option<f32>) {
        if level != self.battery {
            self.battery = level;
            self.dirty = true;
        }
    }

    pub fn top(&self) -> &Screen {
        self.stack.last().expect("the stack always holds Rooms")
    }

    // ---- state lookups ----

    pub(crate) fn zone(&self, uuid: &str) -> Option<&Zone> {
        self.state.zones.iter().find(|z| z.uuid == uuid)
    }

    /// The coordinator of the group a room is in.
    pub(crate) fn coordinator_of(&self, uuid: &str) -> Option<&Zone> {
        let zone = self.zone(uuid)?;
        if zone.is_coordinator {
            return Some(zone);
        }
        zone.group_members.iter().filter_map(|m| self.zone(m)).find(|z| z.is_coordinator).or(Some(zone))
    }

    /// The coordinator of the group being controlled.
    pub(crate) fn controlled(&self) -> Option<&Zone> {
        self.coordinator_of(&self.room)
    }

    pub(crate) fn group_name(&self, coordinator: &Zone) -> String {
        let others = coordinator.group_members.len().saturating_sub(1);
        if others == 0 {
            coordinator.name.clone()
        } else {
            strings::fill(self.t(Key::RoomAndCount), &[("room", &coordinator.name), ("count", &others.to_string())])
        }
    }

    /// One line saying what a room is playing.
    pub(crate) fn summary(&self, t: &Transport) -> String {
        if !t.title.is_empty() {
            return if t.artist.is_empty() { t.title.clone() } else { format!("{} \u{b7} {}", t.title, t.artist) };
        }
        match t.source.as_str() {
            "line_in" => self.t(Key::SourceLineIn).into(),
            "tv" => self.t(Key::SourceTv).into(),
            "external_session" => self.t(Key::SourceExternal).into(),
            "radio" | "service_stream" | "service_radio" | "service_hls" | "http_stream" => {
                [&t.stream_content, &t.container_title].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| self.t(Key::SourceRadio).into())
            }
            _ => self.t(Key::NoMusic).into(),
        }
    }

    /// The volume to show and whether it is muted: the group's when rooms
    /// are grouped.
    pub(crate) fn volume(&self) -> Option<(i32, bool)> {
        let zone = self.controlled()?;
        let grouped = zone.group_members.len() > 1;
        let level = match self.volume_local {
            Some((level, _)) => level,
            None if grouped => zone.group_volume,
            None => zone.volume,
        };
        let muted = if grouped { zone.group_muted } else { zone.muted };
        Some((level, muted))
    }

    // ---- lists ----

    fn new_list(&mut self, kind: Kind, title: String) -> ListScreen {
        let id = self.next_id;
        self.next_id += 1;
        let mut list = ListScreen::new(id, kind, title);
        if list.kind.fetched() {
            list.loading = true;
            self.fetch(&mut list, 0);
        } else {
            list.entries = self.static_entries(&list);
            if list.kind == Kind::Rooms {
                self.focus_room(&mut list);
            }
        }
        list
    }

    fn focus_room(&self, list: &mut ListScreen) {
        let Some(lead) = self.controlled().map(|z| z.uuid.clone()) else { return };
        if let Some(i) = list.entries.iter().position(|e| e.action == Action::Room(lead.clone())) {
            list.drum.jump(i);
        }
    }

    fn on_off(&self, on: bool) -> &'static str {
        self.t(if on { Key::On } else { Key::Off })
    }

    /// The rows of a list that is built from what the app already knows.
    fn static_entries(&self, list: &ListScreen) -> Vec<Entry> {
        let t = |key| self.t(key);
        match &list.kind {
            Kind::Rooms => self
                .state
                .groups
                .iter()
                .filter_map(|g| self.zone(&g.coordinator))
                .map(|lead| {
                    let mark = match lead.transport.state.as_str() {
                        "PLAYING" | "TRANSITIONING" => Mark::Playing,
                        "PAUSED_PLAYBACK" => Mark::Paused,
                        _ => Mark::None,
                    };
                    Entry::new(self.group_name(lead), Action::Room(lead.uuid.clone())).detail(self.summary(&lead.transport)).mark(mark)
                })
                // The player's own settings belong to no room: they come
                // last, after every room.
                .chain([Entry::opens(t(Key::Settings), Kind::Settings)])
                .collect(),
            Kind::NowMenu => {
                let Some(zone) = self.controlled() else { return Vec::new() };
                let tr = &zone.transport;
                let repeat = match tr.repeat() {
                    0 => t(Key::Off).to_owned(),
                    1 => t(Key::On).to_owned(),
                    _ => format!("{} 1", t(Key::On)),
                };
                let muted = self.volume().is_some_and(|v| v.1);
                let mut rows = vec![
                    Entry::opens(t(Key::Queue), Kind::Queue),
                    Entry::opens(t(Key::Music), Kind::Music),
                    Entry::opens(t(Key::GroupRooms), Kind::Grouping),
                ];
                if tr.can_shuffle {
                    rows.push(Entry::new(t(Key::Shuffle), Action::Shuffle).value(self.on_off(tr.shuffle())));
                }
                if tr.can_repeat {
                    rows.push(Entry::new(t(Key::Repeat), Action::Repeat).value(repeat));
                }
                if tr.can_crossfade {
                    rows.push(Entry::new(t(Key::Crossfade), Action::Crossfade).value(self.on_off(tr.crossfade)));
                }
                rows.push(Entry::new(t(if muted { Key::Unmute } else { Key::Mute }), Action::Mute));
                rows.push(Entry::new(t(Key::PauseAll), Action::PauseAll));
                rows.push(Entry::opens(t(Key::SleepTimer), Kind::Sleep));
                if lyrics::song_of(tr).is_some() {
                    rows.insert(1, Entry::opens(t(Key::Lyrics), Kind::Lyrics));
                }
                rows
            }
            Kind::QueueRow(n) => vec![
                Entry::new(t(Key::Play), Action::Jump(*n)),
                Entry::new(t(Key::Remove), Action::RemoveTrack(*n)),
                Entry::new(t(Key::ClearQueue), Action::ClearQueue),
            ],
            Kind::Music => vec![
                Entry::opens(t(Key::Favorites), Kind::Favorites),
                Entry::opens(t(Key::Playlists), Kind::Playlists),
                Entry::opens(t(Key::Library), Kind::LibraryRoot),
                Entry::opens(t(Key::Radio), Kind::SavedRadio),
                Entry::opens(t(Key::Sources), Kind::Services),
                Entry::opens(t(Key::LineIn), Kind::LineIn),
            ],
            Kind::LibraryRoot => [
                (Key::Artists, "A:ARTIST"),
                (Key::Albums, "A:ALBUM"),
                (Key::Songs, "A:TRACKS"),
                (Key::Genres, "A:GENRE"),
                (Key::Composers, "A:COMPOSER"),
                (Key::ImportedPlaylists, "A:PLAYLISTS"),
                (Key::Folders, "S:"),
            ]
            .into_iter()
            .map(|(key, id)| Entry::opens(t(key), Kind::Browse(id.into())))
            .collect(),
            Kind::ItemMenu => {
                let Some(item) = &list.subject else { return Vec::new() };
                // A station, a line-in or an audiobook plays and nothing else.
                let ways = if item.queueable() { 4 } else { 1 };
                [(Key::PlayNow, How::Now), (Key::PlayNext, How::Next), (Key::AddToQueue, How::AtEnd), (Key::ReplaceQueue, How::Replace)]
                    .into_iter()
                    .take(ways)
                    .map(|(key, how)| Entry::new(t(key), Action::Play(item.clone(), how)))
                    .collect()
            }
            Kind::LineIn => self
                .household_zones()
                .into_iter()
                .filter(|z| z.supports_line_in && z.line_in_connected)
                .map(|z| Entry::new(z.name.clone(), Action::LineIn(z.uuid.clone())))
                .collect(),
            Kind::Grouping => {
                let Some(lead) = self.controlled() else { return Vec::new() };
                self.household_zones()
                    .into_iter()
                    .map(|z| {
                        let mut entry = Entry::new(z.name.clone(), Action::ToggleMember(z.uuid.clone())).check(lead.group_members.contains(&z.uuid));
                        entry.dim = !z.online;
                        entry
                    })
                    .collect()
            }
            Kind::Settings => vec![
                Entry::opens(t(Key::Style), Kind::Styles).value(style::ALL[self.settings.style % style::ALL.len()].name),
                Entry::new(t(Key::Brightness), Action::Host(HostAction::Brightness(self.settings.brightness % 10 + 1))).value(self.settings.brightness.to_string()),
                Entry::new(t(Key::DisplaySleep), Action::Host(HostAction::DisplaySleep(next_display_sleep(self.settings.display_sleep))))
                    .value(format!("{} s", self.settings.display_sleep)),
Entry::new(t(Key::ControllerSounds), Action::Sounds).value(match Wanted::from_setting(&self.settings.sounds) {
                    Wanted::On => t(Key::On),
                    Wanted::KeyboardOnly => t(Key::KeyboardOnly),
                    Wanted::Off => t(Key::Off),
                }),
                                Entry::new(t(Key::InvertWheel), Action::InvertWheel).value(self.on_off(self.settings.invert_wheel)),
                Entry::opens(t(Key::Alarms), Kind::Alarms),
                Entry::opens(t(Key::Language), Kind::Languages).value(strings::LOCALE_NAMES[strings::locale_index(&self.settings.locale)]),
                Entry::opens(t(Key::TimeZone), Kind::TimeZones).value(self.utc_offset().map(|m| zones::offset_label(m).trim_matches(['(', ')']).to_owned()).unwrap_or_default()),
                Entry::opens(t(Key::Wifi), Kind::Wifi).value(self.wifi.connected.clone().unwrap_or_default()),
                Entry::opens(t(Key::OnlineUpdates), Kind::Updates).value(match &self.update {
                    Update::Available(_) => t(Key::UpdateAvailable),
                    _ => "",
                }),
                Entry::opens(t(Key::About), Kind::About),
                Entry::new(t(Key::Restart), Action::Host(HostAction::Restart)),
                Entry::new(t(Key::TurnOff), Action::Host(HostAction::PowerOff)),
                // A developer's switch, named as developers name it.
                Entry::new("Debug", Action::Debug).value(self.on_off(self.settings.debug)),
            ]
            .into_iter()
            .chain(self.other_app.iter().map(|name| Entry::opens(name.clone(), Kind::OtherApp)))
            .collect(),
            Kind::OtherApp => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::Ok), Action::Host(HostAction::SwitchApp))],
            Kind::Lyrics => self.lyrics_entries(),
            Kind::Styles => {
                // A row for each kind; the kind of the style kept names it.
                let kept = style_group(&style::ALL[self.settings.style % style::ALL.len()]);
                [Key::AppearanceDark, Key::AppearanceLight, Key::DarkMotion, Key::LightMotion]
                    .into_iter()
                    .enumerate()
                    .map(|(g, key)| {
                        let entry = Entry::opens(t(key), Kind::StyleGroup(g as u8));
                        if g as u8 == kept { entry.detail(style::ALL[self.settings.style % style::ALL.len()].name) } else { entry }
                    })
                    .collect()
            }
            Kind::StyleGroup(g) => style::ALL
                .iter()
                .enumerate()
                .filter(|(_, s)| style_group(s) == *g)
                .map(|(i, s)| {
                    let mut entry = Entry::new(s.name, Action::Style(i));
                    entry.chip = Some(i);
                    if i == self.settings.style { entry.mark(Mark::Checked) } else { entry }
                })
                .collect(),
            Kind::TimeZones => {
                // First the speakers' own zone, kept as they keep it; then
                // their table, each zone named.
                let own = Entry::new(t(Key::InternetTime), Action::TimeZone(None))
                    .detail(self.speaker_offset.map(zones::offset_label).unwrap_or_default())
                    .check(self.settings.time_zone.is_none());
                std::iter::once(own)
                    .chain((0..zones::ZONES.len()).map(|i| Entry::new(zones::label(i), Action::TimeZone(Some(i))).check(self.settings.time_zone == Some(i))))
                    .collect()
            }
            Kind::Languages => strings::LOCALE_ORDER.iter().map(|&i| Entry::new(strings::LOCALE_NAMES[i], Action::Locale(i)).check(LOCALES[i] == self.settings.locale)).collect(),
            Kind::Sleep => [0u32, 15, 30, 45, 60, 90, 120]
                .into_iter()
                .map(|minutes| {
                    let title = if minutes == 0 { t(Key::Off).to_owned() } else { strings::fill(t(Key::SleepMinutes), &[("minutes", &minutes.to_string())]) };
                    Entry::new(title, Action::Sleep(minutes))
                })
                .collect(),
            Kind::WifiStatus => {
                let Some(link) = &self.wifi.link else { return Vec::new() };
                // Each row is a value with its name under it. The names
                // are the ones on any router's own pages.
                let mut rows = Vec::new();
                let mut row = |value: String, name: &str| {
                    if !value.is_empty() {
                        rows.push(Entry::new(value, Action::None).detail(name));
                    }
                };
                row(link.ip.clone(), t(Key::IpAddress));
                row(link.mac.to_uppercase(), "MAC");
                if link.frequency > 0 {
                    row(link.channel().map(|c| format!("{c} \u{b7} {} MHz", link.frequency)).unwrap_or_else(|| format!("{} MHz", link.frequency)), "CH");
                }
                if link.rssi < 0 {
                    row(format!("{} dBm", link.rssi), "RSSI");
                }
                if link.speed > 0 {
                    row(format!("{} Mbps", link.speed), "TX");
                }
                row(link.security.clone(), "KEY");
                row(link.bssid.to_uppercase(), "BSSID");
                rows
            }
            Kind::Wifi => self
                .wifi
                .networks
                .iter()
                .enumerate()
                .map(|(at, network)| {
                    let here = self.wifi.connected.as_deref() == Some(network.name.as_str());
                    let mut entry = Entry::new(network.name.clone(), Action::Network(at)).value("\u{2022}".repeat(network.bars.clamp(1, 4) as usize));
                    if self.wifi.joining.as_deref() == Some(network.name.as_str()) {
                        entry = entry.detail(t(Key::Connecting));
                    } else if self.wifi.failed.as_deref() == Some(network.name.as_str()) {
                        entry = entry.detail(t(Key::NotConnected));
                    }
                    if here {
                        entry = entry.mark(Mark::Checked);
                    }
                    if network.security == Security::Unsupported {
                        entry.action = Action::None;
                        entry.dim = true;
                    }
                    entry
                })
                .collect(),
            Kind::Updates => {
                let mut rows = vec![Entry::new(t(Key::Version), Action::None).value(env!("CARGO_PKG_VERSION"))];
                rows.push(match &self.update {
                    Update::Unknown | Update::Checking => Entry::new(t(Key::Loading), Action::None),
                    Update::UpToDate => Entry::new(t(Key::UpToDate), Action::Host(HostAction::CheckUpdate)),
                    Update::Available(version) => {
                        Entry::new(t(Key::UpdateStart), Action::Host(HostAction::InstallUpdate)).detail(strings::fill(t(Key::VersionOf), &[("version", version)]))
                    }
                    Update::Working(percent) => Entry::new(t(Key::UpdateStart), Action::None).value(format!("{percent}%")),
                    Update::Failed(why) => Entry::new(t(Key::UpdateAvailable), Action::Host(HostAction::CheckUpdate)).detail(why.clone()),
                });
                rows
            }
            Kind::About => vec![
                Entry::new("Sonora", Action::None).detail("Innioasis Y2"),
                Entry::new(t(Key::Version), Action::None).value(env!("CARGO_PKG_VERSION")),
                Entry::new(t(Key::Rooms), Action::None).value(self.state.zones.len().to_string()),
                Entry::new("AGPL-3.0-only", Action::None),
            ],
            _ => Vec::new(),
        }
    }

    /// The rooms of the household the controlled group belongs to.
    fn household_zones(&self) -> Vec<&Zone> {
        let Some(lead) = self.controlled() else { return Vec::new() };
        let household = self.state.households.iter().find(|h| h.zone_uuids.contains(&lead.uuid));
        match household {
            Some(h) => h.zone_uuids.iter().filter_map(|u| self.zone(u)).collect(),
            None => vec![lead],
        }
    }

    /// Ask for a page of a fetched list.
    fn fetch(&mut self, list: &mut ListScreen, start: usize) {
        let zone = encode(self.controlled().map_or(self.room.as_str(), |z| z.uuid.as_str()));
        let (path, fetch) = match &list.kind {
            Kind::Queue => (format!("/api/queue/{zone}?start={start}&count={PAGE}"), Fetch::Page),
            Kind::Browse(id) => (format!("/api/browse?object_id={}&zone={zone}&start={start}&count={PAGE}", encode(id)), Fetch::Page),
            Kind::Service { sid, item } => (format!("/api/services/{sid}/browse?zone={zone}&item={}&index={start}&count={PAGE}&plain=true", encode(item)), Fetch::Page),
            Kind::Favorites => (format!("/api/favorites?zone={zone}"), Fetch::Whole),
            Kind::Playlists => (format!("/api/playlists?zone={zone}"), Fetch::Whole),
            Kind::SavedRadio => (format!("/api/radio?zone={zone}"), Fetch::Whole),
            Kind::Services => (format!("/api/services?zone={zone}"), Fetch::Services),
            Kind::Alarms => (format!("/api/alarms?zone={zone}"), Fetch::Alarms),
            _ => return,
        };
        let token = self.next_id;
        self.next_id += 1;
        self.pending.insert(token, (list.id, fetch));
        list.fetching = true;
        self.requests.push(Request::Get { token, path });
    }

    fn item_entry(&self, item: Item, sid: Option<i64>, number: Option<usize>) -> Entry {
        let detail = match (item.artist.is_empty(), item.album.is_empty()) {
            (false, false) => format!("{} \u{b7} {}", item.artist, item.album),
            (false, true) => item.artist.clone(),
            (true, false) => item.album.clone(),
            (true, true) => item.summary.clone(),
        };
        let container = item.is_container || item.can_enumerate == Some(true);
        let mut entry = Entry::new(item.title.clone(), Action::None).detail(detail);
        entry.art = item.art.clone();
        match number {
            // A queue row: its number is its place in the queue.
            Some(n) => entry.action = Action::Jump(n as u32),
            None => {
                entry.mark = if container { Mark::Opens } else { Mark::None };
                entry.dim = !container && item.uri.is_empty();
                entry.action = Action::Item(Box::new(item), sid);
            }
        }
        entry
    }

    fn reply(&mut self, token: u64, result: Result<String, String>) {
        if let Some((_, key)) = self.lyrics_token.as_ref().filter(|(t, _)| *t == token).cloned() {
            self.lyrics_token = None;
            let answer = result.map(|body| lyrics::decode(&body)).unwrap_or(Answer::Error);
            self.lyrics = Some((key, answer));
            self.refresh(|_| false);
            self.follow_lyrics(true);
            return;
        }
        if self.time_token == Some(token) {
            self.time_token = None;
            let local = result.ok().and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok()).and_then(|v| v.get("local").and_then(|l| l.as_str()).map(str::to_owned));
            if let Some(offset) = local.and_then(|l| zones::offset_from_local(&l, self.now_utc)) {
                if self.speaker_offset != Some(offset) {
                    self.speaker_offset = Some(offset);
                    self.dirty = true;
                }
            }
            return;
        }
        let Some((screen, fetch)) = self.pending.remove(&token) else { return };
        let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.id == screen)) else { return };
        let (kind, had) = match &self.stack[at] {
            Screen::List(l) => (l.kind.clone(), l.entries.len()),
            _ => return,
        };
        let sid = match &kind {
            Kind::Service { sid, .. } => Some(*sid),
            _ => None,
        };

        let mut entries = Vec::new();
        let mut message = String::new();
        let mut next = None;
        let mut total = 0;
        let mut append = false;
        match result {
            Err(error) => message = error,
            Ok(body) => match fetch {
                Fetch::Page | Fetch::Whole => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    if let Some(error) = value.get("error") {
                        message = error.get("message").and_then(|m| m.as_str()).unwrap_or("").to_owned();
                    }
                    let page: model::Page = serde_json::from_value(value).unwrap_or_default();
                    let start = page.start.max(page.index);
                    append = start > 0 && start == had;
                    let base = if append { had } else { 0 };
                    let count = page.items.len();
                    total = if matches!(fetch, Fetch::Whole) { count } else { page.total };
                    for (i, item) in page.items.into_iter().enumerate() {
                        let number = (kind == Kind::Queue).then_some(base + i + 1);
                        entries.push(self.item_entry(item, sid, number));
                    }
                    if matches!(fetch, Fetch::Page) && count > 0 && base + count < total {
                        next = Some(base + count);
                    }
                }
                Fetch::Services => {
                    let services: model::Services = serde_json::from_str(&body).unwrap_or_default();
                    for service in services.households.into_iter().flat_map(|h| h.in_use) {
                        entries.push(Entry::opens(service.name, Kind::Service { sid: service.id, item: "root".into() }));
                    }
                    total = entries.len();
                }
                Fetch::Alarms => {
                    let alarms: model::Alarms = serde_json::from_str(&body).unwrap_or_default();
                    for alarm in alarms.alarms {
                        let days = match alarm.recurrence.as_str() {
                            "DAILY" => self.t(Key::AlarmDaily),
                            "WEEKDAYS" => self.t(Key::AlarmWeekdays),
                            "WEEKENDS" => self.t(Key::AlarmWeekends),
                            "ONCE" => self.t(Key::AlarmOnce),
                            _ => "",
                        };
                        let time = alarm.start_time.get(..5).unwrap_or(&alarm.start_time).to_owned();
                        let detail = [alarm.room.as_str(), days].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
                        let on = alarm.is_enabled();
                        entries.push(Entry::new(time, Action::Alarm(alarm.id.clone(), !on)).detail(detail).value(self.on_off(on)));
                    }
                    total = entries.len();
                }
            },
        }
        if entries.is_empty() && message.is_empty() && !append {
            message = self.t(if kind == Kind::Queue { Key::QueueEmpty } else { Key::Empty }).to_owned();
        }

        let Screen::List(list) = &mut self.stack[at] else { return };
        list.loading = false;
        list.fetching = false;
        list.next = next;
        list.total = total;
        if append {
            list.entries.extend(entries);
            list.message.clear();
        } else {
            list.message = message;
            list.set_entries(entries);
        }
        self.mark_queue();
        self.dirty = true;
    }

    /// Put the playing mark on the queue row that is playing.
    fn mark_queue(&mut self) {
        let playing = self.controlled().filter(|z| z.transport.on_queue()).map(|z| (z.transport.track_number, z.transport.is_playing));
        for screen in &mut self.stack {
            let Screen::List(list) = screen else { continue };
            if list.kind != Kind::Queue {
                continue;
            }
            for (i, entry) in list.entries.iter_mut().enumerate() {
                entry.mark = match playing {
                    Some((n, true)) if n as usize == i + 1 => Mark::Playing,
                    Some((n, false)) if n as usize == i + 1 => Mark::Paused,
                    _ => Mark::None,
                };
            }
        }
    }

    /// Rebuild every list that is made from state, and fetch again those
    /// of the kinds `refetch` picks.
    fn refresh(&mut self, refetch: impl Fn(&Kind) -> bool) {
        for at in 0..self.stack.len() {
            let Screen::List(list) = &self.stack[at] else { continue };
            if list.kind.fetched() {
                if refetch(&list.kind) && !list.fetching {
                    let Screen::List(mut list) = std::mem::replace(&mut self.stack[at], Screen::Now) else { unreachable!() };
                    list.next = None;
                    self.fetch(&mut list, 0);
                    self.stack[at] = Screen::List(list);
                }
            } else {
                let entries = self.static_entries(list);
                let Screen::List(list) = &mut self.stack[at] else { unreachable!() };
                list.set_entries(entries);
            }
        }
        self.mark_queue();
        self.dirty = true;
    }

    // ---- backend events ----

    pub fn event(&mut self, event: Event) {
        match event {
            Event::Online(online) => {
                let was = self.online;
                self.online = online;
                if online && !was && self.have_state {
                    self.refresh(|_| true);
                }
                self.dirty = true;
            }
            Event::Snapshot(state) => {
                let first = !self.have_state;
                self.state = *state;
                self.have_state = true;
                self.settle_room();
                self.sync_position();
                self.refresh(|_| false);
                if first {
                    if let Screen::List(mut rooms) = std::mem::replace(&mut self.stack[0], Screen::Now) {
                        self.focus_room(&mut rooms);
                        self.stack[0] = Screen::List(rooms);
                    }
                }
            }
            Event::Zone(zone) => {
                let lead = self.controlled().map(|z| z.uuid.clone());
                let is_lead = lead.as_deref() == Some(zone.uuid.as_str());
                match self.state.zones.iter_mut().find(|z| z.uuid == zone.uuid) {
                    Some(slot) => *slot = *zone,
                    None => self.state.zones.push(*zone),
                }
                if is_lead {
                    self.sync_position();
                }
                self.refresh(|_| false);
            }
            Event::Notice { kind, zone } => {
                let ours = zone.is_empty() || self.coordinator_of(&zone).map(|z| &z.uuid) == self.controlled().map(|z| &z.uuid);
                match kind.as_str() {
                    "queue" if ours => self.refresh(|k| *k == Kind::Queue),
                    "favorites" => self.refresh(|k| *k == Kind::Favorites),
                    "playlists" => self.refresh(|k| *k == Kind::Playlists),
                    "radio" => self.refresh(|k| *k == Kind::SavedRadio),
                    "alarms" => self.refresh(|k| *k == Kind::Alarms),
                    _ => {}
                }
            }
            Event::PlaybackError(message) | Event::CommandFailed(message) => self.show_toast(message),
            Event::Reply { token, result } => self.reply(token, result),
            Event::Art { id, image } => {
                let state = match image {
                    Some(image) => {
                        self.images.insert(id, image);
                        Art::Here
                    }
                    None => Art::Failed,
                };
                self.art.insert(id, (state, self.frame));
                self.dirty = true;
            }
        }
    }

    /// Make sure the controlled room exists, falling back to the one
    /// remembered by name, then to the first group.
    fn settle_room(&mut self) {
        if self.zone(&self.room).is_none() {
            let by_name = self.state.zones.iter().find(|z| !self.settings.room_name.is_empty() && z.name == self.settings.room_name);
            let fallback = by_name.map(|z| z.uuid.clone()).or_else(|| self.state.groups.first().map(|g| g.coordinator.clone()));
            self.room = fallback.unwrap_or_default();
        }
    }

    fn sync_position(&mut self) {
        if let Some(zone) = self.controlled() {
            let t = &zone.transport;
            let base = model::parse_time(&t.rel_time).unwrap_or(0.0);
            // The speaker's seconds are whole, truncated: a playing song is
            // on average half a second past the reading, unless the backend
            // read it as the second ticked over (Sonora's positionNow).
            let part = if t.position_exact { 0.0 } else { 0.5 };
            self.position = if t.is_playing && !t.position_waiting { base + t.position_age + part } else { base };
        }
    }

    fn show_toast(&mut self, message: String) {
        if !message.is_empty() {
            self.toast = message;
            self.toast_left = TOAST_SHOWN;
            self.dirty = true;
        }
    }

    // ---- commands ----

    fn post(&mut self, path: String, body: String) {
        self.requests.push(Request::Post { path, body });
    }

    fn zone_post(&mut self, verb: &str, body: String) {
        if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
            self.post(format!("/api/zones/{}/{verb}", encode(&uuid)), body);
        }
    }

    fn change_volume(&mut self, by: i32) {
        let Some(zone) = self.controlled() else { return };
        let grouped = zone.group_members.len() > 1;
        if zone.fixed_output && !grouped {
            return;
        }
        let Some((now, _)) = self.volume() else { return };
        let level = (now + by).clamp(0, 100);
        self.volume_shown = VOLUME_SHOWN;
        self.dirty = true;
        if level == now {
            return;
        }
        self.volume_local = Some((level, 0.0));
        let body = if grouped { format!("{{\"level\":{level},\"group\":true}}") } else { format!("{{\"level\":{level}}}") };
        self.zone_post("volume", body);
    }

    fn transport(&mut self, input: Input) {
        let Some(zone) = self.controlled() else { return };
        let t = &zone.transport;
        // Sonora's rules (lib/transport.js): a fixed input is stopped, never
        // paused; nothing is sent where the speaker would refuse it.
        let action = match input {
            Input::PlayPause => match t.next_press() {
                Some(action) => action,
                None => return,
            },
            Input::Next if t.can_go_next() => "next",
            Input::Previous if t.can_go_previous() => "previous",
            _ => return,
        };
        self.zone_post(&format!("transport/{action}"), String::new());
    }

    fn play(&mut self, item: &Item, how: How) {
        if item.uri.is_empty() {
            return;
        }
        let kind = if item.kind.is_empty() { &item.item_type } else { &item.kind };
        let extra = match how {
            How::Now => "",
            How::Next => ",\"enqueue\":true,\"next\":true",
            How::AtEnd => ",\"enqueue\":true",
            How::Replace => ",\"replace\":true",
        };
        let body = format!(
            "{{\"uri\":{},\"metadata\":{},\"title\":{},\"kind\":{}{extra}}}",
            json_string(&item.uri),
            json_string(&item.metadata),
            json_string(&item.title),
            json_string(kind)
        );
        self.zone_post("source", body);
        let key = match how {
            How::Now => Key::PlayingNow,
            How::Next => Key::QueuedNext,
            How::AtEnd => Key::AddedToQueue,
            How::Replace => Key::ReplacedQueue,
        };
        self.show_toast(strings::fill(self.t(key), &[("title", &item.title)]));
    }

    fn toggle_member(&mut self, uuid: &str) {
        let Some(lead) = self.controlled() else { return };
        let lead_uuid = lead.uuid.clone();
        let member = lead.group_members.iter().any(|m| m == uuid);
        if uuid == lead_uuid {
            // The lead can only leave by handing the group to another room.
            let Some(heir) = lead.group_members.iter().find(|m| *m != uuid).cloned() else { return };
            self.post(format!("/api/zones/{}/delegate", encode(uuid)), format!("{{\"heir\":{}}}", json_string(&heir)));
            self.set_room(heir);
        } else if member {
            self.requests.push(Request::Delete { path: format!("/api/zones/{}/group", encode(uuid)) });
        } else {
            self.post(format!("/api/zones/{}/group", encode(uuid)), format!("{{\"coordinator\":{}}}", json_string(&lead_uuid)));
        }
    }

    fn set_room(&mut self, uuid: String) {
        self.room = uuid;
        self.volume_local = None;
        self.settings.room = self.room.clone();
        self.settings.room_name = self.zone(&self.room).map(|z| z.name.clone()).unwrap_or_default();
        self.settings_dirty = true;
        self.sync_position();
    }

    // ---- input ----

    fn push(&mut self, kind: Kind, title: String, subject: Option<Box<Item>>) {
        let mut list = self.new_list(kind, title);
        if subject.is_some() {
            list.subject = subject;
            list.entries = self.static_entries(&list);
        }
        if list.kind == Kind::Lyrics {
            self.lyrics_hand = f32::MAX;
        }
        if list.kind == Kind::Styles {
            // At the kind of the style kept.
            list.drum.jump(style_group(&style::ALL[self.settings.style % style::ALL.len()]) as usize);
        }
        if matches!(list.kind, Kind::StyleGroup(_) | Kind::Languages | Kind::TimeZones) {
            // Open a choice at what is chosen; the zones at UTC if none is.
            let chosen = list.entries.iter().position(|e| e.mark == Mark::Checked);
            let start = chosen;
            list.drum.jump(start.unwrap_or(0));
        }
        if list.kind == Kind::Queue {
            // Open the queue at the playing track.
            if let Some(n) = self.controlled().filter(|z| z.transport.on_queue()).map(|z| z.transport.track_number as usize) {
                list.drum.jump(n.saturating_sub(1).min(PAGE - 1));
            }
        }
        self.stack.push(Screen::List(list));
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        // Back out of a kind's styles: the screen goes back to the one kept.
        if self.tried.is_some() && !matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::StyleGroup(_))) {
            self.tried = None;
            self.wear();
        }
    }

    pub fn input(&mut self, input: Input) {
        self.dirty = true;
        let input = match input {
            Input::WheelClockwise if self.settings.invert_wheel => Input::WheelCounterclockwise,
            Input::WheelCounterclockwise if self.settings.invert_wheel => Input::WheelClockwise,
            other => other,
        };
        // Every detent ticks, whether or not anything moves for it; every
        // key but the volume's and the power key clicks.
        match input {
            Input::WheelClockwise | Input::WheelCounterclockwise => {
                self.sound(Sound::Detent { soft: self.wheel_run.2 < 0.045 });
                if let Some(engine) = &mut self.motion {
                    engine.turn(if input == Input::WheelClockwise { 1 } else { -1 });
                }
                self.lyrics_hand = 0.0;
            }
            Input::Select if matches!(self.top(), Screen::Entry(_)) => self.sound(Sound::Typed),
            Input::VolumeUp | Input::VolumeDown | Input::Power => {}
            _ => self.sound(Sound::Key),
        }
        if let Some(Screen::Entry(entry)) = self.stack.last_mut() {
            let outcome = match input {
                Input::WheelClockwise => {
                    entry.turn(1);
                    Outcome::None
                }
                Input::WheelCounterclockwise => {
                    entry.turn(-1);
                    Outcome::None
                }
                Input::Next | Input::Previous => {
                    entry.skip(input == Input::Next);
                    Outcome::None
                }
                Input::Select => entry.select(),
                Input::Menu | Input::PlayPause => Outcome::Done,
                Input::Back => entry.back(),
                Input::Home => Outcome::Leave,
                _ => Outcome::None,
            };
            match outcome {
                Outcome::None => {}
                Outcome::Leave => self.pop(),
                Outcome::Done => {
                    let Some(Screen::Entry(entry)) = self.stack.pop() else { return };
                    // A WPA password is 8 to 63 characters.
                    if entry.text.chars().count() >= 8 {
                        self.wifi_requests.push(wifi::Request::Join { name: entry.title, password: Some(entry.text) });
                    } else {
                        self.stack.push(Screen::Entry(entry));
                    }
                }
            }
            return;
        }
        match input {
            Input::VolumeUp => return self.change_volume(KEY_VOLUME_STEP),
            Input::VolumeDown => return self.change_volume(-KEY_VOLUME_STEP),
            Input::PlayPause | Input::Next | Input::Previous => return self.transport(input),
            Input::Home => return self.stack.truncate(1),
            Input::Back => return self.pop(),
            Input::Power => return,
            _ => {}
        }
        if matches!(self.top(), Screen::Now) {
            match input {
                // The volume belongs to the volume keys alone.
                Input::Select | Input::Menu => {
                    let title = self.controlled().map(|z| self.group_name(z)).unwrap_or_default();
                    self.push(Kind::NowMenu, title, None);
                }
                _ => {}
            }
            return;
        }
        match input {
            Input::WheelClockwise | Input::WheelCounterclockwise => {
                let way = if input == Input::WheelClockwise { 1 } else { -1 };
                let (last_way, run, age) = self.wheel_run;
                let run = if way == last_way && age < WHEEL_RUN_GAP { run + 1 } else { 0 };
                self.wheel_run = (way, run, 0.0);
                let Some(Screen::List(list)) = self.stack.last_mut() else { return };
                if list.kind.plain() {
                    return;
                }
                // A long spin through a long list covers more rows a detent.
                let len = list.total.max(list.entries.len());
                let steps = way * match run {
                    40.. if len > 200 => 8,
                    24.. if len > 60 => 4,
                    12.. if len > 30 => 2,
                    _ => 1,
                };
                list.drum.turn(steps, list.entries.len());
                let want = list.next.filter(|_| !list.fetching && list.drum.focus() + PAGE_AHEAD >= list.entries.len());
                if let Some(start) = want {
                    let Some(Screen::List(mut list)) = self.stack.pop() else { return };
                    self.fetch(&mut list, start);
                    self.stack.push(Screen::List(list));
                }
            }
            Input::Select | Input::Menu => {
                let Screen::List(list) = self.top() else { return };
                let Some(entry) = list.focused() else { return };
                if entry.dim {
                    return;
                }
                let (action, kind) = (entry.action.clone(), list.kind.clone());
                self.act(action, kind, input == Input::Menu);
            }
            _ => {}
        }
    }

    fn act(&mut self, action: Action, from: Kind, held: bool) {
        match action {
            Action::None => {}
            Action::Cancel => self.pop(),
            Action::LyricsAgree => {
                self.settings.lyrics_agreed = true;
                self.changed_settings();
                self.want_lyrics();
                self.refresh(|_| false);
            }
            Action::SeekTo(seconds) => {
                let s = seconds.max(0.0) as u32;
                self.zone_post("seek", format!("{{\"position\":\"{}:{:02}:{:02}\"}}", s / 3600, s / 60 % 60, s % 60));
                self.lyrics_hand = f32::MAX;
            }
            Action::Room(uuid) => {
                self.set_room(uuid);
                if held {
                    self.push(Kind::Grouping, self.t(Key::GroupRooms).to_owned(), None);
                } else {
                    self.stack.push(Screen::Now);
                }
            }
            Action::Open(kind, title) => {
                if kind == Kind::Wifi {
                    self.wifi_requests.push(wifi::Request::Scan);
                }
                if kind == Kind::Lyrics {
                    self.want_lyrics();
                }
                if kind == Kind::Updates && !matches!(self.update, Update::Working(_) | Update::Available(_)) {
                    self.update = Update::Checking;
                    self.host_actions.push(HostAction::CheckUpdate);
                }
                self.push(kind, title, None)
            }
            Action::Item(item, sid) => {
                // A favorite from a service no longer on the system, and a
                // collection the provider will neither open nor play, do
                // nothing. A favorite album or playlist opens in its service.
                if item.available == Some(false) || item.dead() {
                    return;
                }
                if from == Kind::Favorites && !held && !item.browse_id.is_empty() {
                    if let Some(sid) = item.service_id {
                        return self.push(Kind::Service { sid, item: item.browse_id.clone() }, item.title.clone(), None);
                    }
                }
                // A station or program plays where it is pressed; only a
                // collection is opened.
                let leaf = item.playable_leaf();
                let container = !leaf && (item.is_container || item.can_enumerate == Some(true));
                if container && !(held && !item.uri.is_empty()) {
                    let kind = match sid {
                        Some(sid) => Kind::Service { sid, item: item.id.clone() },
                        None => Kind::Browse(item.id.clone()),
                    };
                    self.push(kind, item.title.clone(), None);
                } else if item.uri.is_empty() {
                    // Nothing to play and nothing to open.
                } else if !held && (from == Kind::Favorites || from == Kind::SavedRadio || item.kind == "station" || (leaf && item.is_container)) {
                    self.play(&item, How::Now);
                } else {
                    self.push(Kind::ItemMenu, item.title.clone(), Some(item));
                }
            }
            Action::Play(item, how) => {
                self.play(&item, how);
                self.pop();
            }
            Action::Jump(n) => {
                if held && from == Kind::Queue {
                    let title = match self.top() {
                        Screen::List(l) => l.focused().map(|e| e.title.clone()).unwrap_or_default(),
                        _ => String::new(),
                    };
                    return self.push(Kind::QueueRow(n), title, None);
                }
                let playing = self.controlled().is_some_and(|z| z.transport.is_playing);
                self.zone_post("seek", format!("{{\"track\":{n}}}"));
                if !playing {
                    self.zone_post("transport/play", String::new());
                }
                if from != Kind::Queue {
                    self.pop();
                }
            }
            Action::RemoveTrack(n) => {
                self.sound(Sound::Delete);
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.requests.push(Request::Delete { path: format!("/api/queue/{}/{n}", encode(&uuid)) });
                }
                self.pop();
            }
            Action::ClearQueue => {
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.requests.push(Request::Delete { path: format!("/api/queue/{}", encode(&uuid)) });
                }
                self.pop();
            }
            Action::ToggleMember(uuid) => self.toggle_member(&uuid),
            Action::Shuffle | Action::Repeat => {
                let Some(t) = self.controlled().map(|z| &z.transport) else { return };
                let (shuffle, repeat) = if action == Action::Shuffle { (!t.shuffle(), t.repeat()) } else { (t.shuffle(), (t.repeat() + 1) % 3) };
                let held_mode = !t.on_queue();
                self.zone_post("playmode", format!("{{\"mode\":\"{}\",\"held\":{held_mode}}}", model::play_mode(shuffle, repeat)));
            }
            Action::Crossfade => {
                let on = self.controlled().is_some_and(|z| z.transport.crossfade);
                self.zone_post("crossfade", format!("{{\"enabled\":{}}}", !on));
            }
            Action::Mute => {
                let Some(zone) = self.controlled() else { return };
                let grouped = zone.group_members.len() > 1;
                let muted = if grouped { zone.group_muted } else { zone.muted };
                self.zone_post("mute", format!("{{\"muted\":{},\"group\":{grouped}}}", !muted));
            }
            Action::PauseAll => {
                // As Sonora's Pause All: Stop for what will not pause, and
                // television rooms left alone.
                let leads: Vec<(String, &str)> = self
                    .state
                    .zones
                    .iter()
                    .filter(|z| z.is_coordinator && z.transport.state == "PLAYING" && z.transport.source != "tv")
                    .map(|z| (z.uuid.clone(), if z.transport.pausable() { "pause" } else { "stop" }))
                    .collect();
                for (uuid, action) in leads {
                    self.post(format!("/api/zones/{}/transport/{action}", encode(&uuid)), String::new());
                }
                self.pop();
            }
            Action::Sleep(minutes) => {
                let body = if minutes == 0 { "{\"duration\":null}".to_owned() } else { format!("{{\"duration\":\"{}:{:02}:00\"}}", minutes / 60, minutes % 60) };
                self.zone_post("sleep", body);
                self.pop();
            }
            Action::Style(index) => {
                // A press keeps the style and closes both pages.
                self.settings.style = index % style::ALL.len();
                self.tried = None;
                self.wear();
                self.changed_settings();
                self.pop();
                self.pop();
            }
            Action::TimeZone(zone) => {
                self.settings.time_zone = zone;
                if zone.is_none() {
                    self.time_asked = f32::MAX;
                }
                self.changed_settings();
            }
            Action::Network(at) => {
                let Some(network) = self.wifi.networks.get(at).cloned() else { return };
                // The network the player is on opens what is known about
                // the connection.
                if self.wifi.connected.as_deref() == Some(network.name.as_str()) {
                    self.push(Kind::WifiStatus, network.name, None);
                    return;
                }
                match network.security {
                    Security::Unsupported => {}
                    _ if network.saved && !held => self.wifi_requests.push(wifi::Request::Join { name: network.name, password: None }),
                    Security::Open => self.wifi_requests.push(wifi::Request::Join { name: network.name, password: Some(String::new()) }),
                    Security::Password => {
                        let entry = EntryScreen::new(network.name, self.t(Key::Password).to_owned(), self.t(Key::Done), self.t(Key::Delete), 63);
                        self.stack.push(Screen::Entry(entry));
                    }
                }
            }
            Action::Locale(index) => {
                self.settings.locale = LOCALES[index.min(LOCALES.len() - 1)].to_owned();
                self.changed_settings();
                // Titles were written in the old language.
                let (settings, language) = (self.t(Key::Settings), self.t(Key::Language));
                for screen in &mut self.stack {
                    match screen {
                        Screen::List(l) if l.kind == Kind::Settings => l.title = settings.to_owned(),
                        Screen::List(l) if l.kind == Kind::Languages => l.title = language.to_owned(),
                        _ => {}
                    }
                }
            }
            Action::HomeRing(ring) => {
                self.settings.home_ring = ring;
                self.changed_settings();
            }
            Action::Sounds => {
                let next = Wanted::from_setting(&self.settings.sounds).next();
                self.settings.sounds = next.setting().to_owned();
                // The new choice is heard, as Sonora lets it be.
                self.sound(if next == Wanted::KeyboardOnly { Sound::Typed } else { Sound::Key });
                self.changed_settings();
            }
            Action::InvertWheel => {
                self.settings.invert_wheel = !self.settings.invert_wheel;
                self.changed_settings();
            }
            Action::Debug => {
                self.settings.debug = !self.settings.debug;
                self.changed_settings();
            }
            Action::Alarm(id, enable) => {
                let zone = self.controlled().map(|z| z.uuid.clone()).unwrap_or_default();
                self.post(format!("/api/alarms/{}", encode(&id)), format!("{{\"zone\":{},\"enabled\":{enable}}}", json_string(&zone)));
            }
            Action::LineIn(uuid) => {
                self.zone_post("source", format!("{{\"uri\":{},\"metadata\":\"\"}}", json_string(&format!("x-rincon-stream:{uuid}"))));
                self.pop();
            }
            Action::Host(host) => {
                match host {
                    HostAction::Brightness(level) => self.settings.brightness = level,
                    HostAction::DisplaySleep(seconds) => self.settings.display_sleep = seconds,
                    HostAction::CheckUpdate => self.update = Update::Checking,
                    HostAction::InstallUpdate => self.update = Update::Working(0),
                    _ => {}
                }
                let setting = matches!(host, HostAction::Brightness(_) | HostAction::DisplaySleep(_));
                self.host_actions.push(host);
                if setting {
                    self.changed_settings();
                } else {
                    self.refresh(|_| false);
                }
            }
        }
    }

    fn changed_settings(&mut self) {
        self.settings_dirty = true;
        self.refresh(|_| false);
    }

    // ---- time ----

    /// Move on by `real_dt` seconds of real time. Clocks (the song's place,
    /// the timers) take all of it; animations take at most a quarter second,
    /// so a long pause does not jump them. Returns true if the screen should
    /// be drawn again.
    pub fn tick(&mut self, real_dt: f32) -> bool {
        let real_dt = real_dt.max(0.0);
        let dt = real_dt.min(0.25);
        let mut dirty = std::mem::take(&mut self.dirty);
        self.wheel_run.2 += real_dt;
        self.ask_time(real_dt);
        self.lyrics_hand += real_dt;
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) {
            // Another song: its words, looked up.
            let key = self.lyrics_song().map(|s| s.key());
            if key.is_some() && self.lyrics.as_ref().map(|l| &l.0) != key.as_ref() && self.lyrics_token.as_ref().map(|l| &l.1) != key.as_ref() {
                self.want_lyrics();
                self.refresh(|_| false);
            }
            self.follow_lyrics(false);
        }
        match self.stack.last_mut() {
            Some(Screen::List(list)) => dirty |= list.drum.tick(dt),
            Some(Screen::Entry(entry)) => dirty |= entry.tick(dt),
            _ => {}
        }
        if self.motion.is_some() {
            self.run_motion(dt);
            dirty = true;
        }
        if let Some((_, left)) = &mut self.fading {
            *left -= real_dt;
            dirty = true;
            if *left <= 0.0 {
                let (gone, _) = self.fading.take().unwrap_or_default();
                if gone != self.worn_from.0 {
                    for id in [style::wall_id(gone), style::calm_id(gone)] {
                        self.images.remove(id);
                    }
                }
            }
        }
        // In a kind's list the screen wears the style the wheel rests on,
        // a moment after it comes to rest: a turn through the list does
        // not flash each one by.
        if let Some(Screen::List(list)) = self.stack.last() {
            if matches!(list.kind, Kind::StyleGroup(_)) && self.wheel_run.2 >= STYLE_REST {
                if let Some(Action::Style(i)) = list.focused().map(|e| e.action.clone()) {
                    let tried = (i != self.settings.style).then_some(i);
                    if tried != self.tried {
                        self.tried = tried;
                        dirty = true;
                    }
                }
            }
        }
        if let Some((_, age)) = &mut self.volume_local {
            *age += real_dt;
            if *age > VOLUME_HOLD {
                self.volume_local = None;
                dirty = true;
            }
        }
        for timer in [&mut self.volume_shown, &mut self.toast_left] {
            if *timer > 0.0 {
                *timer -= real_dt;
                dirty |= *timer <= 0.0;
            }
        }
        // The playing bars move a few times a second while any are shown.
        if self.bars_shown() {
            let before = (self.beat * BEAT_RATE) as i64;
            self.beat += dt;
            dirty |= (self.beat * BEAT_RATE) as i64 != before;
            let beat = self.beat;
            if let Some(Screen::List(list)) = self.stack.last_mut() {
                list.drum.beat = beat;
            }
        }
        let playing = self.controlled().is_some_and(|z| z.transport.is_playing && !z.transport.position_waiting);
        if playing {
            self.position += real_dt;
            if matches!(self.top(), Screen::Now) && self.position as i64 != self.shown_second {
                dirty = true;
            }
        }
        if dirty {
            self.wear();
            self.shown_second = self.position as i64;
            self.frame += 1;
            self.want_art();
        }
        dirty
    }

    /// True if the screen shows the bars that mean "playing".
    fn bars_shown(&self) -> bool {
        if !self.have_state {
            return false;
        }
        match self.top() {
            Screen::Now => self.controlled().is_some_and(|z| z.transport.is_playing),
            Screen::List(list) => list.drum.visible(list.entries.len()).any(|i| list.entries[i].mark == Mark::Playing),
            Screen::Entry(_) => false,
        }
    }

    /// Seconds until `tick` next has something to do without new input or
    /// events. `Some(0.0)` means every frame; `None` means nothing is due.
    /// True while something glides under the hand: the drum turning, the
    /// keyboard moving, a style fading in. The host then draws as fast as
    /// the panel refreshes, and otherwise about thirty times a second.
    pub fn gliding(&self) -> bool {
        let moving = match self.top() {
            Screen::List(l) => l.drum.moving(),
            Screen::Entry(e) => e.moving(),
            Screen::Now => false,
        };
        moving || self.fading.is_some()
    }

    pub fn wake_in(&self) -> Option<f32> {
        let moving = match self.top() {
            Screen::List(l) => l.drum.moving(),
            Screen::Entry(e) => e.moving(),
            Screen::Now => false,
        };
        if self.dirty || moving || self.style().picture != Picture::None || self.fading.is_some() {
            return Some(0.0);
        }
        if let Screen::List(list) = self.top() {
            if matches!(list.kind, Kind::StyleGroup(_)) && self.wheel_run.2 < STYLE_REST {
                return Some((STYLE_REST - self.wheel_run.2).max(0.01));
            }
        }
        let mut wake: Option<f32> = None;
        let mut sooner = |t: f32| wake = Some(wake.map_or(t, |w: f32| w.min(t)));
        if self.volume_shown > 0.0 {
            sooner(self.volume_shown);
        }
        // Timed lyrics are read four times a second while the song plays.
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) && self.timed_lines().is_some() && self.controlled().is_some_and(|z| z.transport.is_playing) {
            sooner(0.25);
        }
        if self.toast_left > 0.0 {
            sooner(self.toast_left);
        }
        if let Some((_, age)) = self.volume_local {
            sooner(VOLUME_HOLD - age);
        }
        if matches!(self.top(), Screen::Now) && self.controlled().is_some_and(|z| z.transport.is_playing) {
            sooner(1.0 - self.position.fract());
        }
        if self.bars_shown() {
            sooner((1.0 - (self.beat * BEAT_RATE).fract()) / BEAT_RATE);
        }
        wake.map(|w| w.max(0.01))
    }

    // ---- pictures ----

    pub(crate) fn art_id(path: &str) -> ImageId {
        hash(path)
    }

    /// The picture to show for what the controlled room plays, if one is
    /// known: its id and whether it has arrived.
    pub(crate) fn cover(&self) -> Option<(ImageId, bool)> {
        let zone = self.controlled()?;
        self.cover_paths(zone).into_iter().map(|p| Self::art_id(&p)).find_map(|id| match self.art.get(&id) {
            Some((Art::Failed, _)) => None,
            Some((Art::Here, _)) => Some((id, true)),
            _ => Some((id, false)),
        })
    }

    fn cover_paths(&self, zone: &Zone) -> Vec<String> {
        let t = &zone.transport;
        let mut paths = Vec::new();
        if t.album_art_uri.starts_with('/') {
            paths.push(art_path(&format!("http://{}:1400{}", zone.host, t.album_art_uri), 256));
        } else if !t.album_art_uri.is_empty() {
            paths.push(art_path(&t.album_art_uri, 256));
        }
        if !t.provider_art_uri.is_empty() {
            paths.push(art_path(&t.provider_art_uri, 256));
        }
        paths
    }

    /// Ask for the pictures the screen on top needs, and drop the ones
    /// that have gone unused longest.
    fn want_art(&mut self) {
        let mut wanted: Vec<(String, u32)> = Vec::new();
        match self.top() {
            Screen::Now => {
                if let Some(zone) = self.controlled() {
                    // Try the speaker's picture first; the service's only
                    // if that one fails.
                    let paths = self.cover_paths(zone);
                    let first = paths.into_iter().find(|p| !matches!(self.art.get(&Self::art_id(p)), Some((Art::Failed, _))));
                    wanted.extend(first.map(|p| (p, COVER_SIZE)));
                }
            }
            Screen::List(list) if list.thumbs => {
                for entry in &list.entries[list.drum.visible(list.entries.len())] {
                    if !entry.art.is_empty() {
                        wanted.push((art_path(&entry.art, THUMB_ART), 40));
                    }
                }
            }
            Screen::List(_) | Screen::Entry(_) => {}
        }
        for (path, size) in wanted {
            let id = Self::art_id(&path);
            match self.art.get_mut(&id) {
                Some(slot) => slot.1 = self.frame,
                None => {
                    self.art.insert(id, (Art::Asked, self.frame));
                    self.requests.push(Request::Art { id, path, size });
                }
            }
        }
        if self.art.len() > ART_KEPT {
            let mut by_age: Vec<(u64, ImageId)> = self.art.iter().filter(|(_, (state, _))| *state != Art::Asked).map(|(id, (_, used))| (*used, *id)).collect();
            by_age.sort_unstable();
            for (_, id) in by_age.into_iter().take(self.art.len() - ART_KEPT) {
                self.art.remove(&id);
                self.images.remove(id);
            }
        }
    }
}

fn next_display_sleep(seconds: u32) -> u32 {
    const CHOICES: [u32; 5] = [15, 30, 60, 120, 300];
    CHOICES.iter().copied().find(|c| *c > seconds).unwrap_or(CHOICES[0])
}

/// Which of the four kinds a style is: dark, light, dark in motion, light
/// in motion.
fn style_group(style: &Style) -> u8 {
    style.light as u8 + if style.motion.is_some() { 2 } else { 0 }
}
