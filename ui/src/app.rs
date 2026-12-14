// SPDX-License-Identifier: AGPL-3.0-only

//! The app: its state, what input and backend events do to it, and what it
//! asks of the backend in return.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::drum::{Mark, BEAT_RATE};
use crate::entry::{EntryScreen, Outcome, Purpose};
use crate::model::Found;
use crate::wifi::{self, Security, Wifi};
use crate::image::{ImageId, Images};
use crate::input::Input;
use crate::alarm::{self, Form};
use crate::info::{Info, Line};
use crate::list::{Action, AlarmChange, Entry, HostAction, How, InfoAct, Kind, ListScreen, RoomField, SceneChange, Slide};
use crate::slider::{Shown, SliderScreen};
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
/// The least time between frames drawn on their own thread, in seconds.
const MOTION_WORKER_GAP: f32 = 1.0 / 12.0;

/// How the picture in motion is coming along.
struct MotionRun {
    /// Seconds since the last frame was handed over, and how long the one
    /// before took; how far the newest frame has faded in.
    age: f32,
    period: f32,
    fade: f32,
    /// What a row costs, in milliseconds, as measured.
    row_ms: f32,
    /// Seconds since a frame was last asked of the worker.
    since_offer: f32,
}

impl Default for MotionRun {
    fn default() -> Self {
        MotionRun { age: 0.0, period: 1.0, fade: 1.0, row_ms: 1.0, since_offer: 0.0 }
    }
}

/// Lyrics: how long a hand on them keeps them where it left them; a song
/// whose singing starts this late has a line of music first; and the
/// letters in a row.
const LYRICS_HOLD: f32 = 5.0;
const LYRICS_LEAD: f32 = 2.0;
const LYRICS_ROW: usize = 34;
const KEY_VOLUME_STEP: i32 = 2;
pub const COVER_SIZE: u32 = 232;
pub const THUMB_ART: u32 = 64;
/// Where this app's source is, as About says.
const SOURCE: &str = "https://github.com/Bretteroo/SonoraPocket";
/// The largest side of a speaker's picture on its About page.
pub const PLAYER_PICTURE: u32 = 150;
/// Seconds a source is taken to be starting, during which the same press
/// again is not sent again.
const PLAY_GUARD: f32 = 3.0;
/// How often a service is asked whether its sign-in is done, in seconds.
const LINK_POLL: f32 = 3.0;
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

/// A system release bundled with the version that runs, by its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum SystemUpdate {
    /// None to offer.
    #[default]
    None,
    Offered(String),
    /// Being fetched and checked, with percent done.
    Working(String, u8),
    /// Ready; the player is restarting to install it.
    Installing(String),
    /// It could not be made ready, and why.
    Failed(String, String),
}

impl SystemUpdate {
    fn release(&self) -> Option<&str> {
        match self {
            SystemUpdate::None => None,
            SystemUpdate::Offered(r) | SystemUpdate::Working(r, _) | SystemUpdate::Installing(r) | SystemUpdate::Failed(r, _) => Some(r),
        }
    }
}

/// A style in a settings file: its id. A number, from before styles had
/// ids, is still read.
mod doom_page;
mod home_ring;
mod local_room;
pub use local_room::{LocalOut, LOCAL_UUID};
mod scene_edit;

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
    /// Home is the ring of rooms, not the list alone.
    pub home_ring: bool,
    /// On the ring, S1 rooms inside and S2 rooms on a ring of their own.
    pub split_rings: bool,
    pub invert_wheel: bool,
    /// The frame rate is shown in the status line.
    pub debug: bool,
    /// Lyrics may be looked up (the owner has read what that sends).
    pub lyrics_agreed: bool,
    /// The controller's sounds: "on", "keyboard" or "off", as Sonora stores it.
    pub sounds: String,
    /// How loud they are, 1 to 10.
    pub sounds_volume: u8,
    /// The library root lists Contributing Artists; a folder's songs are
    /// ordered so ("songName", "songNumber", "fileName"). The controller's
    /// own, as Sonora keeps them in the browser.
    pub library_contributing: bool,
    pub folder_sort: String,
    pub brightness: u8,
    pub display_sleep: u32,
    /// On Now Playing, seconds alone before the screen dims (it then stays
    /// on, dimmed); 0 for the display sleep timer as everywhere else.
    pub now_dim: u32,
    /// Seconds dimmed on Now Playing before the screen sleeps; 0 to stay
    /// dimmed.
    pub now_dim_sleep: u32,
    /// Minutes east of UTC for the clock; None is the system's own zone.
    /// A zone of the speakers' table chosen by hand; with none, the
    /// player keeps the zone the speakers keep.
    pub time_zone: Option<usize>,
    /// The speakers' offset from UTC in minutes, as last heard, so the
    /// clock is right from the first frame after a start.
    pub speaker_offset: Option<i32>,
    /// Alarms, by the speakers' number, that do not bring the clock up
    /// here when they sound (each controller keeps its own answer).
    pub alarm_clock_off: Vec<String>,
    /// Doom's own sound, 0 to 100, as CR300 keeps it.
    pub doom_volume: u8,
    /// The level of what plays on the player itself, 0 to 100.
    pub local_volume: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            style: 0,
            locale: "en-US".into(),
            room: String::new(),
            room_name: String::new(),
            home_ring: false,
            split_rings: false,
            invert_wheel: false,
            debug: false,
            lyrics_agreed: false,
            sounds: "on".to_owned(),
            sounds_volume: 10,
            library_contributing: false,
            folder_sort: "songNumber".to_owned(),
            brightness: 8,
            display_sleep: 30,
            now_dim: 0,
            now_dim_sleep: 0,
            time_zone: None,
            speaker_offset: None,
            alarm_clock_off: Vec::new(),
            doom_volume: 70,
            local_volume: 40,
        }
    }
}

pub enum Screen {
    List(ListScreen),
    Now,
    /// Typing a Wi-Fi password for the named network.
    Entry(EntryScreen),
    /// The time across the screen.
    Clock,
    /// A number set with the wheel.
    Slider(SliderScreen),
    /// Doom's picture, the game having the keys.
    Game,
}

/// A service being added or signed in again, and how far it has got.
#[derive(Clone, Debug)]
struct Link {
    household: String,
    sid: i64,
    account: String,
    again: bool,
    name: String,
    auth: String,
    zone: String,
    state: LinkState,
    /// Seconds until the service is asked again whether it is linked.
    poll_in: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum LinkState {
    Idle,
    Starting,
    /// The code to enter, if any, the page to enter it on, and the
    /// backend's id for the device.
    Waiting { code: String, url: String, device: String },
    NeedsApp,
    Failed(String),
    Done { registered: bool },
}

#[derive(Clone, Copy, Debug)]
enum LinkStep {
    Start,
    Complete,
    Remove,
}

/// What an Info & Options read was for.
#[derive(Clone, Copy, Debug)]
enum InfoPart {
    Favorites,
    Radio,
    Extended,
    Meta,
    ItemMetadata,
    StartRadio,
    Text,
}

enum Fetch {
    Page,
    Whole,
    Services,
    Alarms,
    /// What a service can be searched by.
    Categories(i64),
    /// What a service search found.
    Found,
    Scenes,
    /// The music services, to be managed.
    ServiceAdmin,
}

/// The library's categories that can be searched, as its root lists them;
/// Folders is a share listing, not a searchable container.
const LIBRARY_SEARCH: [(Key, &str); 6] = [
    (Key::Artists, "A:ARTIST"),
    (Key::Albums, "A:ALBUM"),
    (Key::Songs, "A:TRACKS"),
    (Key::Genres, "A:GENRE"),
    (Key::Composers, "A:COMPOSER"),
    (Key::ImportedPlaylists, "A:PLAYLISTS"),
];

#[derive(Clone, Copy, PartialEq)]
enum Art {
    Asked,
    Here,
    Failed,
}

pub struct App {
    /// The player this app runs on.
    device: crate::device::Profile,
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
    /// The last thing asked to play, and how long ago.
    play_guard: Option<(String, f32)>,
    /// The source and category the search keyboard searches.
    search_target: Option<(Option<i64>, String)>,
    /// Search All Services: whether the keyboard is for it, each service's
    /// first finds as they come (its place, id, name, finds), and the reads
    /// awaited.
    search_all: bool,
    all_found: Vec<(usize, i64, String, Vec<Item>)>,
    all_tokens: HashMap<u64, Option<(usize, i64, String)>>,
    /// The household's alarms, as last read.
    alarms: Vec<model::Alarm>,
    /// The alarm being made or changed, whether it has been changed, and
    /// the frequency page's copy of its days.
    alarm_form: Option<Form>,
    alarm_changed: bool,
    /// The room and alarm last seen sounding, "room|number", so the clock
    /// comes up once for each.
    rang: String,
    /// Doom: whether the program is on this player, the backend's word on
    /// the data file, whether the owner asked for it, the question out,
    /// how long since it was asked, the game, and its messages.
    doom_program: bool,
    doom_status: Option<doom_page::DoomStatus>,
    doom_asked: bool,
    doom_token: Option<u64>,
    /// The player itself as a room, once the host says it can play.
    local: Option<local_room::Local>,
    /// The last speaker in hand, through which the player's room browses.
    last_speaker: String,
    doom_poll: f32,
    doom: Option<doom_page::DoomRun>,
    doom_out: Vec<crate::doom::Message>,
    /// A new alarm's answer about the clock, kept until the speakers list
    /// it with its number: the numbers there were before, and the answer.
    new_alarm_clock: Option<(Vec<String>, bool)>,
    alarm_draft: Option<(bool, Vec<u8>)>,
    /// Info & Options being shown, the reads it waits on, and the prose of
    /// a service's text page.
    info: Option<Info>,
    info_tokens: HashMap<u64, InfoPart>,
    info_text: Option<String>,
    /// The scenes as last read (the backend's whole answer), and the
    /// reports awaited: the scene's name, and whether it was an End.
    scenes: serde_json::Value,
    scene_tokens: HashMap<u64, (String, bool)>,
    /// The scene being edited, as the backend takes it; whether it is being
    /// tried; the favorites or playlists offered for it, and their read.
    scene_form: Option<serde_json::Value>,
    scene_tried: bool,
    scene_music: Vec<Item>,
    scene_music_token: Option<u64>,
    /// The playlists the queue can be saved over (id, title), and their read.
    save_over: Vec<(String, String)>,
    save_over_token: Option<u64>,
    /// The sleep timer of the room in hand: seconds left when read, and
    /// when (seconds since 1970); and the read awaited.
    sleep_left: Option<(i64, i64)>,
    sleep_token: Option<u64>,
    /// The settings a room's speakers report, for its page; the read or
    /// change awaited, and which room a keyboard names.
    room_extras: Option<(String, serde_json::Value)>,
    room_tokens: HashMap<u64, String>,
    /// What each speaker says of itself (`/api/players/ID/details`), for
    /// its About page: its picture, color and Max Volume.
    player_details: HashMap<String, serde_json::Value>,
    details_tokens: HashMap<u64, String>,
    entry_room: Option<String>,
    /// What each system's speakers have waiting, by household, and the
    /// reads awaited.
    speaker_updates: HashMap<String, serde_json::Value>,
    update_tokens: HashMap<u64, String>,
    /// The music services as last read (the backend's households), the
    /// sign-in under way, and the answers awaited.
    services: serde_json::Value,
    removing_service: String,
    link_code: String,
    link: Option<Link>,
    link_tokens: HashMap<u64, LinkStep>,
    /// The music library's settings as last read, by household; the reads
    /// awaited; when to read again; and a share being typed in.
    library: HashMap<String, serde_json::Value>,
    library_tokens: HashMap<u64, String>,
    library_read_in: f32,
    /// Each system's time settings as last read, and the reads awaited.
    sys_time: HashMap<String, serde_json::Value>,
    time_tokens: HashMap<u64, String>,
    share_draft: (String, Vec<String>),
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
    system_update: SystemUpdate,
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
    /// Where frames are drawn away from the tick, once the host asks for
    /// it, and which engine they are for.
    motion_worker: Option<motion::worker::Worker>,
    motion_generation: u64,
    /// The clock the playing bars move to, running while any are shown.
    pub(crate) beat: f32,
    dirty: bool,
    shown_second: i64,
    /// The screen coming on, while it plays.
    pub(crate) boot: Option<crate::boot::Boot>,
    /// The ring of rooms, between frames.
    pub(crate) home: crate::ring::Home,
    /// The rooms' pictures, in the colors they were last made in.
    room_icons: crate::room_icon::Tinted,
    /// The newest version offered, and whether its offer is yet to show.
    offered: String,
    offer_waiting: bool,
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
/// The picture a speaker serves of itself, through the backend.
pub fn player_icon(uuid: &str) -> String {
    format!("/api/players/{}/icon", encode(uuid))
}

/// Where to fetch `art` no larger than `size`: the backend's own pictures
/// as they are, anything else through its art proxy.
pub fn art_path(art: &str, size: u32) -> String {
    if art.starts_with("/api/players/") || art.starts_with("/api/products/") {
        art.to_owned()
    } else if art.starts_with("/api/art?") {
        format!("{art}&s={size}")
    } else {
        format!("/api/art?u={}&s={size}", encode(art))
    }
}

impl App {
    /// The app for one player (`device::Profile`), whose screen it draws for.
    pub fn new(settings: Settings, device: crate::device::Profile) -> App {
        crate::device::use_profile(&device);
        let speaker_offset = settings.speaker_offset;
        let mut app = App {
            device,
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
            play_guard: None,
            search_target: None,
            search_all: false,
            all_found: Vec::new(),
            all_tokens: HashMap::new(),
            alarms: Vec::new(),
            alarm_form: None,
            alarm_changed: false,
            rang: String::new(),
            doom_program: false,
            doom_status: None,
            doom_asked: false,
            doom_token: None,
            local: None,
            last_speaker: String::new(),
            doom_poll: 0.0,
            doom: None,
            doom_out: Vec::new(),
            new_alarm_clock: None,
            alarm_draft: None,
            info: None,
            info_tokens: HashMap::new(),
            info_text: None,
            scenes: serde_json::Value::Null,
            scene_tokens: HashMap::new(),
            scene_form: None,
            scene_tried: false,
            scene_music: Vec::new(),
            scene_music_token: None,
            save_over: Vec::new(),
            save_over_token: None,
            sleep_left: None,
            sleep_token: None,
            room_extras: None,
            room_tokens: HashMap::new(),
            player_details: HashMap::new(),
            details_tokens: HashMap::new(),
            entry_room: None,
            speaker_updates: HashMap::new(),
            update_tokens: HashMap::new(),
            services: serde_json::Value::Null,
            removing_service: String::new(),
            link_code: String::new(),
            link: None,
            link_tokens: HashMap::new(),
            library: HashMap::new(),
            library_tokens: HashMap::new(),
            library_read_in: 0.0,
            sys_time: HashMap::new(),
            time_tokens: HashMap::new(),
            share_draft: (String::new(), Vec::new()),
            fps: 0.0,
            lyrics: None,
            lyrics_token: None,
            lyrics_hand: f32::MAX,
            now_utc: 0,
            speaker_offset,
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
            system_update: SystemUpdate::None,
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
            motion_worker: None,
            motion_generation: 0,
            beat: 0.0,
            dirty: true,
            shown_second: -1,
            boot: None,
            home: crate::ring::Home::default(),
            room_icons: crate::room_icon::Tinted::default(),
            offered: String::new(),
            offer_waiting: false,
        };
        app.settings.style %= style::ALL.len();
        app.room = app.settings.room.clone();
        let rooms = app.new_list(Kind::Rooms, String::new());
        app.stack.push(Screen::List(rooms));
        app.wear();
        // Coming on: the sound, and the name drawn over the screen with it.
        app.sound(Sound::Boot);
        let style = *app.style();
        app.boot = Some(crate::boot::Boot::start(&mut app.images, &style));
        app
    }

    /// The screen coming on as it is `age` seconds in, from the start, to
    /// look at it.
    pub fn boot_at(&mut self, age: f32) {
        let style = *self.style();
        let mut boot = crate::boot::Boot::start(&mut self.images, &style);
        let mut gone = 0.0;
        while gone + 0.05 <= age {
            if !boot.tick(0.05, &mut self.images, &style) {
                return;
            }
            gone += 0.05;
        }
        boot.tick(age - gone, &mut self.images, &style);
        self.boot = Some(boot);
    }

    /// Leave out the screen coming on, for a run that looks at the app at
    /// once (a snapshot) or a test.
    pub fn skip_boot(&mut self) {
        if let Some(mut boot) = self.boot.take() {
            let style = *self.style();
            while boot.tick(1.0, &mut self.images, &style) {}
            self.dirty = true;
        }
    }

    // ---- what the host reads and sets ----

    /// What the screen should be after `idle` seconds with no key pressed.
    /// Lyrics keep it lit at its brightness. Now Playing, if the owner has
    /// asked, dims it and keeps it on, then lets it sleep later or never.
    /// Anywhere else, and on Now Playing otherwise, the display sleep timer
    /// decides.
    pub fn shade(&self, idle: f32) -> Shade {
        let timer = |seconds: u32| if seconds > 0 && idle >= seconds as f32 { Shade::Dark } else { Shade::Lit };
        match self.top() {
            Screen::List(l) if l.kind == Kind::Lyrics => Shade::Lit,
            Screen::Now if self.settings.now_dim > 0 => {
                let dim = self.settings.now_dim as f32;
                let sleep = self.settings.now_dim_sleep;
                if idle < dim {
                    Shade::Lit
                } else if sleep > 0 && idle >= dim + sleep as f32 {
                    Shade::Dark
                } else {
                    Shade::Dim
                }
            }
            _ => timer(self.settings.display_sleep),
        }
    }

    /// The player this app runs on.
    pub fn device(&self) -> &crate::device::Profile {
        &self.device
    }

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
            Screen::Clock | Screen::Slider(_) | Screen::Game => (false, true, 0.0),
        };
        let art = matches!(self.top(), Screen::Now).then(|| crate::view::now_cover());
        let want = motion::Want { lens, quiet, depth: (self.stack.len() - 1) as f32, place, art, playing, song };
        // Less time for the picture while the list glides, so its frames come on time.
        let budget = if self.gliding() { MOTION_BUDGET_GLIDING_MS } else { MOTION_BUDGET_MS };
        let images = &self.images;
        let Some(engine) = &mut self.motion else { return };
        engine.subject(cover.and_then(|id| images.get(id).map(|image| (id, image))), &album, &room);
        engine.step(dt, &want);
        let (w, h) = engine.size(crate::view::screen_w() as u32, crate::view::screen_h() as u32);
        let (screen_w, screen_h) = (crate::view::screen_w(), crate::view::screen_h());
        let m = &mut self.motion_run;
        m.age += dt;
        m.since_offer += dt;
        m.fade = (m.fade + dt / m.period).min(1.0);
        let frame = if self.motion_frame == 0 {
            // The first frame at once, coarse, so the style is seen at once.
            Some(engine.render((w / 2).max(1), (h / 2).max(1), screen_w, screen_h, quiet))
        } else if let Some(worker) = &mut self.motion_worker {
            // Frames drawn on their own thread: take one that is done (and
            // for this style), and offer the next once a little time has
            // passed, so a quick picture does not keep the cores busy.
            let generation = self.motion_generation;
            let done = worker.take().filter(|(g, _)| *g == generation).map(|(_, image)| image);
            if !worker.busy() && (done.is_some() || self.motion_run.since_offer >= MOTION_WORKER_GAP) {
                worker.offer(generation, engine, w, h, screen_w, screen_h, quiet);
                self.motion_run.since_offer = 0.0;
            }
            done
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

    /// Draw the frames of a style in motion on a thread of their own,
    /// shared among `threads` cores, instead of a few rows each tick.
    pub fn draw_motion_apart(&mut self, threads: usize) {
        self.motion_worker = Some(motion::worker::Worker::start(threads.max(1)));
    }

    /// How long the style in motion took over its last frame, in seconds.
    pub(crate) fn motion_period(&self) -> Option<f32> {
        self.motion.as_ref().map(|_| self.motion_run.period)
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
        match &list.kind {
            Kind::Info => return self.info_prose(),
            Kind::RoomEq(uuid) if self.zone(uuid).is_some_and(|z| z.fixed_output) => return self.t(Key::EqFixed).to_owned(),
            Kind::RoomPair(uuid) => return self.t(if self.pair_candidates(uuid).is_empty() { Key::NoPairCandidates } else { Key::PairWith }).to_owned(),
            Kind::RoomPairAsk(left, right) => {
                let name = |u: &str| self.zone(u).map(|z| z.name.clone()).unwrap_or_default();
                return strings::fill(self.t(Key::PairBody), &[("left", &name(left)), ("right", &name(right))]);
            }
            Kind::RoomSeparateAsk(uuid) => return strings::fill(self.t(Key::SeparateBody), &[("room", &self.zone(uuid).map(|z| z.name.clone()).unwrap_or_default())]),
            Kind::RoomResetAsk(_) => return self.t(Key::ResetAsk).to_owned(),
            Kind::ServiceMenu(..) => return self.t(Key::SelectFollowing).to_owned(),
            Kind::SaveQueueHow => return self.t(Key::QueueChooseName).to_owned(),
            Kind::SaveQueueAsk(_, title) => return strings::fill(self.t(Key::QueueSaveOverAsk), &[("name", title)]),
            Kind::SearchAll(_) if self.all_tokens.is_empty() && self.all_found.iter().all(|(.., items)| items.is_empty()) => return self.t(Key::SearchAllNone).to_owned(),
            Kind::PowerAsk(true) => return self.t(Key::RestartText).to_owned(),
            Kind::Doom | Kind::DoomLeave => return self.doom_prose(&list.kind),
            Kind::LocalRefused(detail) => return detail.clone(),
            Kind::About => return self.about_prose(),
            Kind::SystemUpdateAsk => return strings::fill(SYSTEM_UPDATE_TEXT, &[("release", self.system_update.release().unwrap_or(""))]),
            Kind::Library(household) => {
                let error = self.library.get(household).and_then(|l| l.get("index_error")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                return if error.is_empty() { String::new() } else { strings::fill(self.t(Key::IndexError), &[("error", &error)]) };
            }
            Kind::Shares(_) => return self.t(Key::SharesHead).to_owned(),
            Kind::ShareHow(_) => return self.t(Key::AddShareHow).to_owned(),
            Kind::ShareAdded(_) => return self.t(Key::ShareAdded).to_owned(),
            Kind::ScanAsk(_) => return self.t(Key::ScanAsk).to_owned(),
            Kind::ShareRemoveAsk(household, id) => {
                let share = self.library.get(household).and_then(|l| l.get("shares")).and_then(|v| v.as_array()).and_then(|ss| ss.iter().find(|s| s.get("id").and_then(|x| x.as_str()) == Some(id.as_str()))).cloned().unwrap_or_default();
                let path = share.get("path").and_then(|v| v.as_str()).filter(|p| !p.is_empty()).or(share.get("title").and_then(|v| v.as_str())).unwrap_or("").to_owned();
                return strings::fill(self.t(Key::ShareRemoveBody), &[("folder", &path)]);
            }
            Kind::ServiceRemove(household, sid, account) => {
                let service = self.service(household, *sid, account, true).cloned().unwrap_or_default();
                let name = service.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let flag = |k: &str| service.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                let key = if flag("sonora_linked") != flag("on_system") { Key::ServiceRemoveAsk } else { Key::ServiceRemoveChoose };
                return strings::fill(self.t(key), &[("service", &name)]);
            }
            Kind::ServiceLink(..) => return self.link_prose(),
            Kind::SpeakerUpdateAsk(household, player) => {
                let update = self.speaker_updates.get(household).cloned().unwrap_or_default();
                let targets: Vec<serde_json::Value> = update.get("targets").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
                let mine: Vec<&serde_json::Value> = targets.iter().filter(|t| player.is_empty() || text(t, "uuid") == *player).collect();
                let mut builds: Vec<String> = mine.iter().map(|t| model::version_label(&text(t, "display"), &text(t, "version"))).filter(|b| !b.is_empty()).collect();
                builds.dedup();
                let title = self.t(if builds.len() > 1 { Key::UpdateTitleMany } else { Key::UpdateTitle });
                let names: Vec<String> = mine.iter().map(|t| text(t, "name")).collect();
                return format!("{title}\n{}\n{}\n{}", builds.join(", "), names.join(", "), self.t(Key::UpdateInterrupt));
            }
            Kind::SceneDelete(id) => return strings::fill(self.t(Key::SceneDeleteBody), &[("name", &self.scene_name(id))]),
            Kind::InfoText { .. } => return self.info_text.clone().unwrap_or_else(|| self.t(Key::Loading).to_owned()),
            Kind::AlarmUseMusic => return self.t(Key::UseMusic).to_owned(),
            Kind::AlarmDelete => return self.t(Key::AlarmDeleteAsk).to_owned(),
            Kind::AlarmLeave => return self.t(Key::AlarmSaveAsk).to_owned(),
            _ => {}
        }
        if list.kind == Kind::ConfirmClear {
            return self.t(Key::ClearQueueAsk).to_owned();
        }
        if list.kind == Kind::ConfirmStop {
            return self.t(Key::NoRoomsAsk).to_owned();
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
        // A new second moves the clock's ring, and the sleep timer's count.
        let counting = matches!(self.top(), Screen::Clock) || matches!(self.top(), Screen::List(l) if l.kind == Kind::AlarmsTimers && self.sleep_left.is_some());
        if now_utc != self.now_utc && counting {
            self.dirty = true;
            if !matches!(self.top(), Screen::Clock) {
                self.now_utc = now_utc;
                return self.refresh(|_| false);
            }
        }
        self.now_utc = now_utc;
    }

    /// What is left on the room's sleep timer, counted down from the last
    /// reading.
    fn sleep_seconds(&self) -> Option<i64> {
        let (left, at) = self.sleep_left?;
        Some(left - (self.now_utc - at)).filter(|s| *s > 0)
    }

    /// The local time as seconds since 1970, for the clock.
    pub fn local_now(&self) -> i64 {
        self.now_utc + self.utc_offset().unwrap_or(0) as i64 * 60
    }

    /// The clock's lines: the time, its half of the day if the language
    /// counts twelve hours, and the day.
    pub fn clock_face(&self) -> (String, String, String) {
        let local = self.local_now();
        let (hour, minute) = ((local.rem_euclid(86_400) / 3600) as u32, (local.rem_euclid(3600) / 60) as u32);
        let (time, half) = if self.locale() == 0 {
            (format!("{}:{minute:02}", (hour + 11) % 12 + 1), if hour < 12 { "AM" } else { "PM" }.to_owned())
        } else {
            (format!("{hour:02}:{minute:02}"), String::new())
        };
        // 1970-01-01 was a Thursday.
        let weekday = (local.div_euclid(86_400) + 4).rem_euclid(7) as usize;
        let day_key = [Key::DayLong0, Key::DayLong1, Key::DayLong2, Key::DayLong3, Key::DayLong4, Key::DayLong5, Key::DayLong6][weekday];
        let (_, month, day) = zones::date_of(local);
        let date = if self.locale() == 0 { format!("{}, {month}/{day}", self.t(day_key)) } else { format!("{}, {day}.{month}.", self.t(day_key)) };
        (time, half, date)
    }

    /// Whether an alarm of the room in hand is set to sound, and whether
    /// one is put off for now.
    pub fn clock_marks(&self) -> (bool, bool) {
        let uuid = self.controlled().map(|z| z.uuid.clone()).unwrap_or_default();
        let armed = self.alarms.iter().any(|a| a.is_enabled() && a.room_uuid == uuid);
        let snoozed = self.controlled().is_some_and(|z| z.transport.snooze_running);
        (armed, snoozed)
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

    /// What the sounds are scaled by, from the owner's level: each step
    /// down is heard about as much as the last.
    pub fn sound_gain(&self) -> f32 {
        let level = self.settings.sounds_volume.clamp(1, 10) as f32 / 10.0;
        level * level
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
            self.motion_generation += 1;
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
    /// What there is to say of a system release bundled with this version.
    /// An offer heard while one is under way changes nothing.
    pub fn set_system_update(&mut self, update: SystemUpdate) {
        let busy = matches!(self.system_update, SystemUpdate::Working(..) | SystemUpdate::Installing(_));
        if busy && matches!(update, SystemUpdate::None | SystemUpdate::Offered(_)) {
            return;
        }
        if update != self.system_update {
            self.system_update = update;
            self.refresh(|_| false);
        }
    }

    pub fn set_update(&mut self, update: Update) {
        if update != self.update {
            // A version not offered before is offered once, over whatever
            // is on the screen (tick_offer).
            if let Update::Available(version) = &update {
                if *version != self.offered {
                    self.offered = version.clone();
                    self.offer_waiting = true;
                }
            }
            self.update = update;
            self.refresh(|_| false);
        }
    }

    /// Put the offer of a new version on the screen once nothing would be
    /// cut short by it: not over a game, a keyboard or a slider, and not
    /// where the Updates page already shows it.
    fn tick_offer(&mut self) -> bool {
        if !self.offer_waiting || !matches!(self.update, Update::Available(_)) {
            self.offer_waiting &= matches!(self.update, Update::Checking);
            return false;
        }
        match self.top() {
            Screen::Game | Screen::Entry(_) | Screen::Slider(_) => return false,
            Screen::List(l) if matches!(l.kind, Kind::Updates | Kind::UpdateOffer) => {
                self.offer_waiting = false;
                return false;
            }
            _ => {}
        }
        self.offer_waiting = false;
        self.push(Kind::UpdateOffer, self.t(Key::UpdateTitle).to_owned(), None);
        true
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

    #[cfg(test)]
    pub(crate) fn stack_top_mut(&mut self) -> Option<&mut Screen> {
        self.stack.last_mut()
    }

    #[cfg(test)]
    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    #[cfg(test)]
    pub(crate) fn zones(&self) -> &[Zone] {
        &self.state.zones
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
        // While a game runs, the volume keys are its own.
        if self.doom_running() {
            return Some((self.settings.doom_volume as i32, false));
        }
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
                .home_groups()
                .0
                .into_iter()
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
                let mut rows = vec![Entry::opens(t(Key::Queue), Kind::Queue), Entry::opens(t(Key::Music), Kind::Music)];
                // The player itself is never grouped and has no settings of a room.
                if !self.is_local() {
                    rows.push(Entry::opens(t(Key::GroupRooms), Kind::Grouping));
                }
                // The settings of the room in hand, or of the rooms of its group.
                let members = self.controlled().map(|z| z.group_members.len()).unwrap_or(0);
                match self.controlled() {
                    _ if self.is_local() => {}
                    Some(z) if members <= 1 => rows.push(Entry::opens(t(Key::RoomSettings), Kind::RoomSetup(z.uuid.clone()))),
                    Some(_) => rows.push(Entry::opens(t(Key::RoomSettings), Kind::RoomList(true))),
                    None => {}
                }
                // The player's own track is not a speaker's, which Info asks about.
                if tr.loaded() && !tr.fixed() && !self.is_local() {
                    rows.push(Entry::opens(t(Key::InfoOptions), Kind::Info).with(Action::OpenInfo(None)));
                }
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
                rows.push(Entry::opens(t(Key::AlarmsTimers), Kind::AlarmsTimers));
                if lyrics::song_of(tr).is_some() {
                    rows.insert(1, Entry::opens(t(Key::Lyrics), Kind::Lyrics));
                }
                // While an alarm sounds, a row to stop it comes first: the room
                // in hand's alarm, or one sounding in another room.
                if let Some(ringing) = self.ringing() {
                    rows.insert(0, Entry::new(t(Key::StopAlarm), Action::StopAlarm(ringing.uuid.clone())));
                }
                rows
            }
            Kind::QueueRow(n) => {
                let n = *n;
                let len = self.controlled().map(|z| z.transport.queue_length).unwrap_or(0);
                let mut rows = vec![Entry::new(t(Key::Play), Action::Jump(n)), Entry::new(t(Key::Remove), Action::RemoveTrack(n))];
                // The player's own list is the backend's session: it takes
                // removals and clearing, not moves or saving.
                if self.is_local() {
                    rows.push(Entry::opens(t(Key::ClearQueue), Kind::ConfirmClear));
                    return rows;
                }
                if n > 1 {
                    rows.push(Entry::new(t(Key::MoveUp), Action::MoveTrack(n, n - 1)));
                }
                if n < len {
                    rows.push(Entry::new(t(Key::MoveDown), Action::MoveTrack(n, n + 2)));
                }
                rows.push(Entry::new(t(Key::SaveQueue), Action::SaveQueue));
                rows.push(Entry::opens(t(Key::ClearQueue), Kind::ConfirmClear));
                rows
            }
            Kind::Info => self.info_entries(),
            Kind::RoomList(group) => {
                let lead = self.controlled().map(|z| z.group_members.clone()).unwrap_or_default();
                let mut rooms: Vec<&Zone> = self.state.zones.iter().filter(|z| z.uuid != LOCAL_UUID && (!*group || lead.contains(&z.uuid))).collect();
                rooms.sort_by_key(|z| z.name.to_lowercase());
                rooms
                    .into_iter()
                    .map(|z| Entry { picture: crate::room_icon::id(&z.room_icon, crate::room_icon::ROW), ..Entry::opens(z.name.clone(), Kind::RoomSetup(z.uuid.clone())) })
                    .collect()
            }
            Kind::RoomSetup(uuid) => self.room_rows(uuid),
            Kind::RoomEq(uuid) => self.eq_rows(uuid),
            Kind::RoomChoice(uuid, field) => self.room_choices(uuid, field),
            Kind::RoomNames(uuid) => {
                let Some(zone) = self.zone(uuid) else { return Vec::new() };
                let mut rows = vec![Entry::new(t(Key::EnterNew), Action::RoomType(uuid.clone(), false))];
                for (key, label) in room_names(self.locale()) {
                    let icon = if key == "lounge" { "living" } else { key };
                    let name = (label != zone.name).then_some(label);
                    let mut body = serde_json::json!({ "icon": format!("x-rincon-roomicon:{icon}") });
                    if let Some(name) = name {
                        body["name"] = serde_json::Value::from(name);
                    }
                    rows.push(Entry::new(label, Action::RoomPatch { uuid: uuid.clone(), verb: "settings", body: body.to_string(), back: true }).check(label == zone.name));
                }
                rows
            }
            Kind::RoomIcons(uuid) => {
                let Some(zone) = self.zone(uuid) else { return Vec::new() };
                room_names(self.locale())
                    .into_iter()
                    .filter(|(key, _)| *key != "lounge")
                    .map(|(key, label)| {
                        let icon = format!("x-rincon-roomicon:{key}");
                        let body = serde_json::json!({ "icon": icon }).to_string();
                        Entry { picture: crate::room_icon::id(&icon, crate::room_icon::ROW), ..Entry::new(label, Action::RoomPatch { uuid: uuid.clone(), verb: "settings", body, back: true }).check(zone.room_icon == icon) }
                    })
                    .collect()
            }
            Kind::RoomPair(uuid) => self.pair_candidates(uuid).into_iter().map(|z| Entry::opens(z.name.clone(), Kind::RoomPairAsk(uuid.clone(), z.uuid.clone()))).collect(),
            Kind::RoomPairAsk(left, right) => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::CreatePair), Action::PairRooms(left.clone(), right.clone()))],
            Kind::RoomSeparateAsk(uuid) => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::SeparatePair), Action::SeparateRooms(uuid.clone()))],
            Kind::SourceSystems => self.state.households.iter().map(|h| {
                let mut names: Vec<String> = h.zone_uuids.iter().filter_map(|u| self.zone(u)).map(|z| z.name.clone()).collect();
                names.sort();
                Entry::opens(if h.generation.is_empty() { h.id.clone() } else { h.generation.clone() }, Kind::Sources(h.id.clone())).detail(names.join(", "))
            }).collect(),
            Kind::Sources(household) => vec![
                Entry::opens(t(Key::ManageLibrary), Kind::Library(household.clone())),
                Entry::opens(t(Key::ManageServices), Kind::ServicesMenu(household.clone())),
            ],
            Kind::ServicesMenu(household) => vec![
                Entry::opens(t(Key::MyServices), Kind::MyServices(household.clone())),
                Entry::opens(t(Key::AvailableServices), Kind::AvailableServices(household.clone())),
            ],
            Kind::Library(household) => self.library_rows(household),
            Kind::SearchAll(term) => {
                let mut rows = Vec::new();
                for (_, sid, name, items) in self.all_found.iter().filter(|(.., items)| !items.is_empty()) {
                    let mut head = Entry::new(name.clone(), Action::None);
                    head.dim = true;
                    rows.push(head);
                    rows.extend(items.iter().map(|item| self.item_entry(item.clone(), Some(*sid), None)));
                    let more = strings::fill(t(Key::MoreFrom), &[("service", name)]);
                    let title = strings::fill(t(Key::SearchService), &[("service", name)]);
                    rows.push(Entry::opens(more, Kind::SearchResults { sid: Some(*sid), category: String::new(), term: term.clone() }).with(Action::Open(Kind::SearchResults { sid: Some(*sid), category: String::new(), term: term.clone() }, title)));
                }
                rows
            }
            Kind::TimeSystems => self
                .state
                .households
                .iter()
                .map(|h| {
                    let name = if h.generation.is_empty() { h.id.clone() } else { h.generation.clone() };
                    Entry::opens(name, Kind::SysTime(h.id.clone())).with(Action::Open(Kind::SysTime(h.id.clone()), t(Key::DateTime).to_owned()))
                })
                .collect(),
            Kind::SysTime(household) => self.sys_time_rows(household),
            Kind::SysZones(household) => {
                let Some(data) = self.sys_time.get(household) else { return Vec::new() };
                let now = data.get("index").and_then(|v| v.as_i64());
                data.get("zones").and_then(|v| v.as_array()).into_iter().flatten().map(|z| {
                    let index = z.get("index").and_then(|v| v.as_i64()).unwrap_or(0);
                    let label = zones::entry_label(index as usize, z.get("offset").and_then(|v| v.as_i64()).unwrap_or(0) as i32, z.get("dst").and_then(|v| v.as_bool()).unwrap_or(false));
                    Entry::new(label, Action::TimePatch { household: household.clone(), body: format!("\"index\":{index}"), back: 1 }).check(Some(index) == now)
                }).collect()
            }
            Kind::SysDateFormat(household) | Kind::SysTimeFormat(household) => {
                let (field, choices): (&str, &[(&str, Key)]) = if matches!(list.kind, Kind::SysDateFormat(_)) {
                    ("date_format", &[("MDY", Key::FmtMdy), ("DMY", Key::FmtDmy), ("YMD", Key::FmtYmd)])
                } else {
                    ("time_format", &[("12H", Key::Fmt12), ("24H", Key::Fmt24)])
                };
                let now = self.sys_time.get(household).and_then(|d| d.get(field)).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                choices.iter().map(|(v, k)| Entry::new(t(*k), Action::TimePatch { household: household.clone(), body: format!("\"{field}\":\"{v}\""), back: 1 }).check(*v == now)).collect()
            }
            Kind::SysHour(household) => {
                let (_, _, _, hour, _) = self.sys_local(household);
                (0..24u32).map(|h| Entry::opens(self.clock_label(&format!("{h:02}:00")).replace(":00", ""), Kind::SysMinute(household.clone(), h)).check(h == hour)).collect()
            }
            Kind::SysMinute(household, hour) => {
                let (y, mo, d, _, minute) = self.sys_local(household);
                (0..60u32).map(|m| {
                    let body = format!("\"desired_time\":\"{y:04}-{mo:02}-{d:02} {hour:02}:{m:02}:00\"");
                    Entry::new(self.clock_label(&format!("{hour:02}:{m:02}")), Action::TimePatch { household: household.clone(), body, back: 2 }).check(m == minute)
                }).collect()
            }
            Kind::SysYear(household) => {
                let (y, _, _, _, _) = self.sys_local(household);
                (y - 1..=y + 5).map(|year| Entry::opens(year.to_string(), Kind::SysMonth(household.clone(), year)).check(year == y)).collect()
            }
            Kind::SysMonth(household, year) => {
                let (_, mo, _, _, _) = self.sys_local(household);
                (1..=12u32).map(|m| Entry::opens(format!("{m:02}"), Kind::SysDay(household.clone(), *year, m)).check(m == mo)).collect()
            }
            Kind::SysDay(household, year, month) => {
                let (_, _, d, hour, minute) = self.sys_local(household);
                let days = match month {
                    2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
                    2 => 28,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                (1..=days).map(|day| {
                    let body = format!("\"desired_time\":\"{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:00\"");
                    Entry::new(format!("{day:02}"), Action::TimePatch { household: household.clone(), body, back: 3 }).check(day == d)
                }).collect()
            }
            Kind::Shares(household) => {
                let Some(lib) = self.library.get(household) else { return Vec::new() };
                let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
                let mut rows: Vec<Entry> = lib.get("shares").and_then(|v| v.as_array()).into_iter().flatten().map(|s| {
                    let name = if text(s, "path").is_empty() { text(s, "title") } else { text(s, "path") };
                    Entry::opens(name, Kind::ShareRemoveAsk(household.clone(), text(s, "id")))
                }).collect();
                for p in lib.get("pending_shares").and_then(|v| v.as_array()).into_iter().flatten() {
                    let detail = match text(p, "state").as_str() {
                        "failed" => if text(p, "hint").is_empty() { t(Key::ShareAddFailed).to_owned() } else { text(p, "hint") },
                        "indexing" => t(Key::UpdatingIndex).to_owned(),
                        _ => t(Key::ShareAdding).to_owned(),
                    };
                    let mut row = Entry::new(text(p, "path"), Action::None).detail(detail);
                    row.dim = true;
                    rows.push(row);
                }
                rows.push(Entry::opens(t(Key::AddShare), Kind::ShareHow(household.clone())));
                rows
            }
            Kind::ShareHow(household) => vec![Entry::new(t(Key::EnterShare), Action::TypeShare(household.clone()))],
            Kind::ShareAdded(_) => vec![Entry::new(t(Key::Done), Action::Cancel)],
            Kind::ShareRemoveAsk(household, id) => vec![
                Entry::new(t(Key::Cancel), Action::Cancel),
                Entry::new(t(Key::ShareRemove), Action::LibraryPatch { household: household.clone(), body: format!("\"remove_id\":{}", json_string(id)), back: 1 }),
            ],
            Kind::ScanAsk(household) => vec![
                Entry::new(t(Key::Cancel), Action::Cancel),
                Entry::new(t(Key::ScanNow), Action::LibraryPatch { household: household.clone(), body: "\"refresh\":true".to_owned(), back: 1 }),
            ],
            Kind::IndexTimes(household) => {
                let now = self.library.get(household).and_then(|l| l.get("daily_refresh")).and_then(|v| v.as_str()).unwrap_or("02:00:00").get(..5).unwrap_or("02:00").to_owned();
                (0..48).map(|i| {
                    let hhmm = format!("{:02}:{:02}", i / 2, (i % 2) * 30);
                    Entry::new(self.clock_label(&hhmm), Action::LibraryPatch { household: household.clone(), body: format!("\"daily_refresh\":\"{hhmm}:00\""), back: 1 }).check(hhmm == now)
                }).collect()
            }
            Kind::Compilations(household) => {
                let now = self.library.get(household).and_then(|l| l.get("album_artist_option")).and_then(|v| v.as_str()).unwrap_or("WMP").to_owned();
                [("ITUNES", Key::GroupItunes), ("WMP", Key::GroupWmp), ("NONE", Key::GroupNone)]
                    .into_iter()
                    .map(|(o, k)| Entry::new(t(k), Action::LibraryPatch { household: household.clone(), body: format!("\"album_artist_option\":\"{o}\""), back: 1 }).check(o == now))
                    .collect()
            }
            Kind::ServiceMenu(household, sid, account) => {
                let Some(service) = self.service(household, *sid, account, true) else { return Vec::new() };
                let mut rows = Vec::new();
                if service.get("auth").and_then(|v| v.as_str()) != Some("Anonymous") {
                    rows.push(Entry::opens(t(Key::Reauthorize), Kind::ServiceLink(household.clone(), *sid, account.clone(), true)));
                }
                rows.push(Entry::opens(t(Key::DeleteAccount), Kind::ServiceRemove(household.clone(), *sid, account.clone())));
                rows
            }
            Kind::ServiceRemove(household, sid, account) => {
                let Some(service) = self.service(household, *sid, account, true) else { return Vec::new() };
                let flag = |k: &str| service.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                let (sonora, sonos) = (flag("sonora_linked"), flag("on_system"));
                let go = |a: bool, b: bool| Action::RemoveService { household: household.clone(), sid: *sid, account: account.clone(), sonora: a, sonos: b };
                if sonora != sonos {
                    vec![Entry::new(t(Key::YesRemove), go(sonora, sonos)), Entry::new(t(Key::No), Action::Cancel)]
                } else {
                    let generation = self.state.households.iter().find(|h| h.id == *household).map(|h| h.generation.clone()).unwrap_or_default();
                    let sonos_label = strings::fill(t(Key::RemoveSonos), &[("gen", &generation)]);
                    vec![
                        Entry::new(format!("{} + {sonos_label}", t(Key::RemoveSonora)), go(true, true)),
                        Entry::new(t(Key::RemoveSonora), go(true, false)),
                        Entry::new(sonos_label, go(false, true)),
                    ]
                }
            }
            Kind::ServiceLink(..) => match self.link.as_ref().map(|l| &l.state) {
                Some(LinkState::Idle) => {
                    let link = self.link.as_ref().unwrap();
                    let label = if link.again { t(Key::Reauthorize).to_owned() } else { strings::fill(t(Key::LinkSetUp), &[("service", &link.name)]) };
                    let mut row = Entry::new(label, Action::StartLink);
                    row.dim = link.zone.is_empty();
                    vec![row]
                }
                Some(LinkState::Done { .. }) => vec![Entry::new(t(Key::Done), Action::Cancel)],
                _ => Vec::new(),
            },
            Kind::SpeakerUpdateAsk(household, player) => vec![
                Entry::new(t(Key::UpdateNotNow), Action::Cancel),
                Entry::new(t(if player.is_empty() { Key::UpdateAll } else { Key::UpdateOne }), Action::StartSpeakerUpdate(household.clone(), player.clone())),
            ],
            Kind::RoomResetAsk(uuid) => vec![
                Entry::new(t(Key::Cancel), Action::Cancel),
                Entry::new(t(Key::ResetAll), Action::RoomPatch { uuid: uuid.clone(), verb: "tone", body: r#"{"bass":0,"treble":0,"balance":0,"loudness":true}"#.to_owned(), back: true }),
            ],
            Kind::AlarmsTimers => {
                let (time, half, _) = self.clock_face();
                let now = if half.is_empty() { time } else { format!("{time} {half}") };
                let sleep = match self.sleep_seconds() {
                    Some(left) => format!("{}:{:02}", left / 60, left % 60),
                    None => t(Key::Off).to_owned(),
                };
                vec![
                    Entry::new(format!("{} ({now})", t(Key::ViewClock)), Action::OpenClock),
                    {
                        let mut row = Entry::opens(format!("{} ({sleep})", t(Key::SleepTimer)), Kind::Sleep);
                        row.dim = self.controlled().is_none();
                        row
                    },
                    Entry::opens(t(Key::Alarms), Kind::Alarms),
                ]
            }
            Kind::SceneMenu(id) => {
                let on = self.scenes.pointer(&format!("/active/{}", id.replace('~', "~0").replace('/', "~1"))).is_some_and(|v| !v.is_null());
                vec![
                    if on { Entry::new(t(Key::SceneEnd), Action::SceneEnd(id.clone())) } else { Entry::new(t(Key::SceneSet), Action::SceneApply(id.clone())) },
                    Entry::new(t(Key::SceneEdit), Action::SceneOpen(Some(id.clone()))),
                    Entry::opens(t(Key::SceneDelete), Kind::SceneDelete(id.clone())),
                ]
            }
            Kind::SceneEdit
            | Kind::SceneSystem(_)
            | Kind::SceneRooms(_)
            | Kind::SceneTones(_)
            | Kind::SceneTone(..)
            | Kind::SceneMusicKind(_)
            | Kind::SceneMusic(_)
            | Kind::SceneSource(_)
            | Kind::SceneMode(_)
            | Kind::SceneDelay(_)
            | Kind::SceneSleep(_) => self.scene_edit_rows(&list.kind),
            Kind::SceneDelete(id) => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::SceneDelete), Action::SceneRemove(id.clone()))],
            Kind::Doom | Kind::DoomLeave => self.doom_rows(&list.kind),
            Kind::LocalRefused(_) => vec![Entry::new(t(Key::Ok), Action::Cancel)],
            Kind::InfoText { .. } => Vec::new(),
            Kind::AlarmEdit
            | Kind::AlarmAdvanced
            | Kind::AlarmRoom
            | Kind::AlarmFrequency
            | Kind::AlarmHour
            | Kind::AlarmMinute
            | Kind::AlarmLength
            | Kind::AlarmMusic
            | Kind::AlarmUseMusic
            | Kind::AlarmDelete
            | Kind::AlarmLeave => self.alarm_entries(&list.kind),
            Kind::ConfirmClear => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::ClearAction), Action::ClearQueue)],
            Kind::ConfirmStop => vec![Entry::new(t(Key::No), Action::Cancel), Entry::new(t(Key::NoRoomsYes), Action::StopRoom)],
            Kind::Music => vec![
                Entry::opens(t(Key::Favorites), Kind::Favorites),
                // Search All Services stands under Sonos Favorites.
                Entry::new(t(Key::SearchAll), Action::SearchAllServices),
                Entry::opens(t(Key::Playlists), Kind::Playlists),
                Entry::opens(t(Key::Library), Kind::LibraryRoot),
                Entry::opens(t(Key::Radio), Kind::SavedRadio),
                Entry::opens(t(Key::Sources), Kind::Services),
                Entry::opens(t(Key::LineIn), Kind::LineIn),
            ],
            Kind::LibraryRoot => std::iter::once(Entry::opens(t(Key::Search), Kind::SearchBy(None)))
                // In the desktop app's order; Contributing Artists only where
                // the controller's preference asks for them (Sonora's
                // libraryRootRows).
                .chain(
                    [
                        (Key::Artists, "A:ALBUMARTIST"),
                        (Key::ContributingArtists, "A:ARTIST"),
                        (Key::Albums, "A:ALBUM"),
                        (Key::Composers, "A:COMPOSER"),
                        (Key::Genres, "A:GENRE"),
                        (Key::Songs, "A:TRACKS"),
                        (Key::ImportedPlaylists, "A:PLAYLISTS"),
                        (Key::Folders, "S:"),
                    ]
                    .into_iter()
                    .filter(|(_, id)| *id != "A:ARTIST" || self.settings.library_contributing)
                    .map(|(key, id)| Entry::opens(t(key), Kind::Browse(id.into()))),
                )
                .collect(),
            Kind::SearchBy(None) => LIBRARY_SEARCH
                .iter()
                .map(|(key, id)| {
                    let label = t(*key).to_owned();
                    Entry::new(label.clone(), Action::SearchIn { sid: None, category: (*id).to_owned(), label })
                })
                .collect(),
            Kind::ItemMenu => {
                let Some(item) = &list.subject else { return Vec::new() };
                // A station, a line-in or an audiobook plays and nothing else.
                let ways = if item.queueable() || !item.songs.is_empty() { 4 } else { 1 };
                let mut rows: Vec<Entry> = [(Key::PlayNow, How::Now), (Key::PlayNext, How::Next), (Key::AddToQueue, How::AtEnd), (Key::ReplaceQueue, How::Replace)]
                    .into_iter()
                    .take(ways)
                    .map(|(key, how)| Entry::new(t(key), Action::Play(item.clone(), how)))
                    .collect();
                // Info & Options, for what can play or is a collection worth
                // knowing about; not for the chime of an alarm or a line-in.
                let collection = item.is_container && matches!(item.item_type.as_str(), "playlist" | "album" | "artist" | "show");
                if (!item.uri.is_empty() || collection) && !item.uri.starts_with("x-rincon-stream:") {
                    rows.push(Entry::opens(t(Key::InfoOptions), Kind::Info).with(Action::OpenInfo(Some(item.clone()))));
                }
                rows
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
                    .chain(std::iter::once(Entry::new(t(Key::PartyMode), Action::PartyMode)))
                    .collect()
            }
            Kind::Settings => vec![
                Entry::opens(t(Key::Scenes), Kind::Scenes),
                Entry::opens(t(Key::AlarmsTimers), Kind::AlarmsTimers),
                Entry::opens(t(Key::ControllerSettings), Kind::Controller),
                Entry::opens(t(Key::OnlineUpdates), Kind::Updates).value(match &self.update {
                    Update::Available(_) => t(Key::UpdateAvailable),
                    _ => "",
                }),
                match self.state.households.as_slice() {
                    [only] => Entry::opens(t(Key::ManageSources), Kind::Sources(only.id.clone())),
                    _ => Entry::opens(t(Key::ManageSources), Kind::SourceSystems),
                },
                Entry::opens(t(Key::RoomSettings), Kind::RoomList(false)),
                match self.state.households.as_slice() {
                    [only] => Entry::opens(t(Key::DateTime), Kind::SysTime(only.id.clone())),
                    _ => Entry::opens(t(Key::DateTime), Kind::TimeSystems),
                },
                Entry::opens(t(Key::Wifi), Kind::Wifi).value(self.wifi.connected.clone().unwrap_or_default()),
                Entry::opens(t(Key::About), Kind::About).with(Action::Open(Kind::About, t(Key::AboutSystem).to_owned())),
                Entry::new(crate::doom::TITLE, Action::DoomOpen),
                // A developer's switch, named as developers name it.
                Entry::new("Debug", Action::Debug).value(self.on_off(self.settings.debug)),
            ]
            .into_iter()
            .chain(self.other_app.iter().map(|name| Entry::opens(name.clone(), Kind::OtherApp)))
            .collect(),
            Kind::OtherApp => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::Ok), Action::Host(HostAction::SwitchApp))],
            // CR300's Controller Settings, as far as this player has them.
            Kind::Controller => vec![
                Entry::opens(t(Key::ControllerSounds), Kind::SoundsPage).value(match Wanted::from_setting(&self.settings.sounds) {
                    Wanted::On => t(Key::On),
                    Wanted::KeyboardOnly => t(Key::KeyboardOnly),
                    Wanted::Off => t(Key::Off),
                }),
                Entry::new(t(Key::InvertWheel), Action::InvertWheel).value(self.on_off(self.settings.invert_wheel)),
                Entry::new(t(Key::Home), Action::HomeRing(!self.settings.home_ring)).value(if self.settings.home_ring { home_ring::RING_WORD } else { home_ring::LIST_WORD }),
                Entry::new(t(Key::SplitRings), Action::SplitRings).value(self.on_off(self.settings.split_rings)),
                Entry::opens(t(Key::DisplaySleep), Kind::DisplaySleepChoices).value(sleep_label(self.settings.display_sleep)),
                Entry::opens(NOW_DIM_WORDS, Kind::NowDimChoices).value(off_or_label(self.settings.now_dim, t(Key::Off))),
                Entry::opens(NOW_DIM_SLEEP_WORDS, Kind::NowDimSleepChoices).value(off_or_label(self.settings.now_dim_sleep, t(Key::Off))),
                slide_row(t(Key::Brightness), Slide::Brightness, self.settings.brightness.to_string()),
                Entry::opens(t(Key::Style), Kind::Styles).value(style::ALL[self.settings.style % style::ALL.len()].name),
                Entry::opens(t(Key::AdvancedSettings), Kind::ControllerAdvanced),
            ]
            .into_iter()
            .filter(|e| self.settings.home_ring || e.action != Action::SplitRings)
            .filter(|e| self.settings.now_dim > 0 || !matches!(&e.action, Action::Open(Kind::NowDimSleepChoices, _)))
            .collect(),
            Kind::SoundsPage => {
                let now = Wanted::from_setting(&self.settings.sounds);
                let mut rows: Vec<Entry> = [(Wanted::On, Key::On), (Wanted::KeyboardOnly, Key::KeyboardOnly), (Wanted::Off, Key::Off)]
                    .into_iter()
                    .map(|(w, k)| Entry::new(t(k), Action::SetSounds(w.setting().to_owned())).check(w == now))
                    .collect();
                let level = self.settings.sounds_volume.clamp(1, 10);
                let mut volume = slide_row(t(Key::Volume), Slide::SoundVolume, level.to_string());
                volume.dim = now == Wanted::Off;
                rows.push(volume);
                rows
            }
            Kind::SaveQueueHow => vec![Entry::new(t(Key::QueueEnterNew), Action::SaveQueueNew), Entry::opens(t(Key::QueueSaveOver), Kind::SaveQueueOver)],
            Kind::SaveQueueOver => self
                .save_over
                .iter()
                .map(|(id, title)| Entry::opens(title.clone(), Kind::SaveQueueAsk(id.clone(), title.clone())).with(Action::Open(Kind::SaveQueueAsk(id.clone(), title.clone()), t(Key::SaveQueue).to_owned())))
                .collect(),
            Kind::SaveQueueAsk(id, title) => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::Save), Action::SaveQueueOver(id.clone(), title.clone()))],
            Kind::FolderSorts => ["songName", "songNumber", "fileName"]
                .into_iter()
                .map(|mode| Entry::new(t(folder_sort_key(mode)), Action::FolderSort(mode.to_owned())).check(mode == self.settings.folder_sort))
                .collect(),
            Kind::NowDimChoices => NOW_DIM.iter().map(|s| Entry::new(off_or_label(*s, t(Key::Off)), Action::NowDimSet(*s)).check(*s == self.settings.now_dim)).collect(),
            Kind::NowDimSleepChoices => NOW_DIM_SLEEP.iter().map(|s| Entry::new(off_or_label(*s, t(Key::Off)), Action::NowDimSleepSet(*s)).check(*s == self.settings.now_dim_sleep)).collect(),
            Kind::DisplaySleepChoices => DISPLAY_SLEEP
                .iter()
                .map(|s| Entry::new(sleep_label(*s), Action::DisplaySleepSet(*s)).check(*s == self.settings.display_sleep))
                .collect(),
            Kind::ControllerAdvanced => vec![
                Entry::opens(format!("{} ({})", t(Key::Language), strings::LOCALE_NAMES[strings::locale_index(&self.settings.locale)]), Kind::Languages)
                    .with(Action::Open(Kind::Languages, t(Key::Language).to_owned())),
                Entry::opens(t(Key::TimeZone), Kind::TimeZones).value(self.utc_offset().map(|m| zones::offset_label(m).trim_matches(['(', ')']).to_owned()).unwrap_or_default()),
                Entry::opens(t(Key::TurnOff), Kind::PowerAsk(false)),
                Entry::opens(t(Key::Restart), Kind::PowerAsk(true)),
            ],
            // Cancel first, so a press that slips does nothing.
            Kind::PowerMenu => vec![
                Entry::new(t(Key::Cancel), Action::Cancel),
                Entry::new(t(Key::TurnOff), Action::Host(HostAction::PowerOff)),
                Entry::new(t(Key::Restart), Action::Host(HostAction::Restart)),
            ],
            Kind::PowerAsk(restart) => vec![
                Entry::new(t(Key::Cancel), Action::Cancel),
                if *restart { Entry::new(t(Key::RestartAction), Action::Host(HostAction::Restart)) } else { Entry::new(t(Key::TurnOffAction), Action::Host(HostAction::PowerOff)) },
            ],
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
            // Sonora's choices, named as it names them.
            Kind::Sleep => [0u32, 15, 30, 45, 60, 120]
                .into_iter()
                .map(|minutes| {
                    let title = match minutes {
                        0 => t(Key::Off).to_owned(),
                        60 => strings::fill(t(Key::LengthHoursOne), &[("count", "1")]),
                        m if m > 60 => strings::fill(t(Key::LengthHoursOther), &[("count", &(m / 60).to_string())]),
                        m => strings::fill(t(Key::LengthMinutes), &[("count", &m.to_string())]),
                    };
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
                match &self.update {
                    Update::Unknown => {}
                    Update::Checking => rows.push(Entry::new(t(Key::Loading), Action::None)),
                    Update::UpToDate => rows.push(Entry::new(t(Key::UpToDate), Action::None)),
                    Update::Available(version) => {
                        rows.push(Entry::new(t(Key::UpdateStart), Action::Host(HostAction::InstallUpdate)).detail(strings::fill(t(Key::VersionOf), &[("version", version)])))
                    }
                    Update::Working(percent) => rows.push(Entry::new(t(Key::UpdateStart), Action::None).value(format!("{percent}%"))),
                    Update::Failed(why) => rows.push(Entry::new(why.clone(), Action::None).dim()),
                }
                // A system release this version bundles: its own row, which
                // says what it does before anything is installed.
                if let Some(release) = self.system_update.release() {
                    let detail = strings::fill(t(Key::VersionOf), &[("version", release)]);
                    match &self.system_update {
                        SystemUpdate::Working(_, percent) => rows.push(Entry::new(SYSTEM_UPDATE_WORDS, Action::None).detail(detail).value(format!("{percent}%"))),
                        SystemUpdate::Installing(_) => rows.push(Entry::new(SYSTEM_UPDATE_WORDS, Action::None).detail(SYSTEM_RESTARTING_WORDS)),
                        SystemUpdate::Failed(_, why) => {
                            rows.push(Entry::opens(SYSTEM_UPDATE_WORDS, Kind::SystemUpdateAsk).detail(detail));
                            rows.push(Entry::new(why.clone(), Action::None).dim());
                        }
                        _ => rows.push(Entry::opens(SYSTEM_UPDATE_WORDS, Kind::SystemUpdateAsk).detail(detail)),
                    }
                }
                // Looking again, by hand, whenever nothing is under way.
                if !matches!(self.update, Update::Checking | Update::Working(_)) {
                    rows.push(Entry::new(t(Key::CheckUpdates), Action::Host(HostAction::CheckUpdate)));
                }
                rows.extend(self.speaker_update_rows());
                rows
            }
            // Not Now first, so a press that slips does nothing.
            Kind::SystemUpdateAsk => vec![Entry::new(t(Key::UpdateNotNow), Action::Cancel), Entry::new(t(Key::UpdateStart), Action::SystemUpdateNow)],
            Kind::UpdateOffer => match &self.update {
                Update::Available(version) => vec![
                    Entry::new(t(Key::UpdateStart), Action::UpdateNow).detail(strings::fill(t(Key::VersionOf), &[("version", version)])),
                    Entry::new(t(Key::UpdateNotNow), Action::Cancel),
                ],
                _ => vec![Entry::new(t(Key::UpdateNotNow), Action::Cancel)],
            },
            // What the speaker says of itself, a row each, as CR300's room
            // page lists it; its picture and model stand at the left.
            Kind::AboutPlayer(uuid) => {
                let Some(p) = self.state.households.iter().flat_map(|h| h.players.iter()).find(|p| p.uuid == *uuid) else { return Vec::new() };
                let facts = self.player_details.get(uuid);
                let fact = |k: &str| facts.and_then(|f| f.get(k)).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let mut rows = Vec::new();
                let mut row = |value: String, name: &str| {
                    if !value.is_empty() {
                        rows.push(Entry::new(value, Action::None).detail(name));
                    }
                };
                row(if p.serial.is_empty() { fact("serial") } else { p.serial.clone() }, t(Key::Serial));
                row(fact("color"), t(Key::RoomColor));
                row(facts.and_then(|f| f.get("max_volume")).and_then(|v| v.as_i64()).map(|v| format!("{v}%")).unwrap_or_default(), t(Key::MaxVolume));
                row(p.version(), t(Key::Version));
                row(p.hardware_version.clone(), t(Key::HardwareVersion));
                row(p.host.clone(), t(Key::Address));
                rows
            }
            Kind::About => Vec::new(),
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
        if list.kind == Kind::Queue && self.is_local() {
            let rows = self.local_queue_rows();
            list.fetching = false;
            list.set_entries(rows);
            return;
        }
        let zone = encode(&self.browse_room());
        let (path, fetch) = match &list.kind {
            Kind::Queue => (format!("/api/queue/{zone}?start={start}&count={PAGE}"), Fetch::Page),
            Kind::Browse(id) => (format!("/api/browse?object_id={}&zone={zone}&start={start}&count={PAGE}", encode(id)), Fetch::Page),
            Kind::Service { sid, item } => (format!("/api/services/{sid}/browse?zone={zone}&item={}&index={start}&count={PAGE}&plain=true", encode(item)), Fetch::Page),
            Kind::Favorites => (format!("/api/favorites?zone={zone}"), Fetch::Whole),
            Kind::Playlists => (format!("/api/playlists?zone={zone}"), Fetch::Whole),
            Kind::SavedRadio => (format!("/api/radio?zone={zone}"), Fetch::Whole),
            Kind::Services => (format!("/api/services?zone={zone}"), Fetch::Services),
            Kind::Alarms => (format!("/api/alarms?zone={zone}"), Fetch::Alarms),
            Kind::PlaylistPick => (format!("/api/playlists?zone={zone}"), Fetch::Whole),
            Kind::Scenes => ("/api/scenes".to_owned(), Fetch::Scenes),
            Kind::MyServices(_) | Kind::AvailableServices(_) => ("/api/services".to_owned(), Fetch::ServiceAdmin),
            Kind::SearchBy(Some(sid)) => (format!("/api/services/{sid}/search?zone={zone}&term="), Fetch::Categories(*sid)),
            Kind::SearchResults { sid: Some(sid), category, term } => {
                (format!("/api/services/{sid}/search?zone={zone}&term={}&category={}&count=30", encode(term), encode(category)), Fetch::Found)
            }
            // The library answers a browse of "<category>:<words>" with the matches.
            Kind::SearchResults { sid: None, category, term } => {
                (format!("/api/browse?object_id={}&zone={zone}&start={start}&count={PAGE}", encode(&format!("{category}:{term}"))), Fetch::Page)
            }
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
        // Marked as opening only where a press opens it (Sonora's ItemRow).
        let container = (!item.playable_leaf() && (item.is_container || item.can_enumerate == Some(true)) && !item.dead()) || (item.kind == "favorite" && !item.browse_id.is_empty() && item.available != Some(false));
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
        if self.local_reply(token, &result) {
            return;
        }
        if self.doom_token == Some(token) {
            return self.doom_reply(result);
        }
        if let Some(part) = self.info_tokens.remove(&token) {
            return self.info_reply(part, result);
        }
        if let Some(step) = self.all_tokens.remove(&token) {
            let value = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).unwrap_or_default();
            match step {
                // The services of the room's system: each is asked at once.
                None => {
                    let term = self.stack.iter().rev().find_map(|s| match s {
                        Screen::List(l) => match &l.kind {
                            Kind::SearchAll(term) => Some(term.clone()),
                            _ => None,
                        },
                        _ => None,
                    });
                    let Some(term) = term else { return };
                    let services: model::Services = serde_json::from_value(value).unwrap_or_default();
                    let zone = encode(&self.browse_room());
                    for (order, service) in services.households.into_iter().flat_map(|h| h.in_use).enumerate() {
                        let token = self.next_id;
                        self.next_id += 1;
                        self.all_tokens.insert(token, Some((order, service.id, service.name.clone())));
                        self.requests.push(Request::Get { token, path: format!("/api/services/{}/search?zone={zone}&term={}&count=6", service.id, encode(&term)) });
                    }
                }
                Some((order, sid, name)) => {
                    // A few of each category's finds, taken in turn.
                    let found: Found = serde_json::from_value(value).unwrap_or_default();
                    let lists: Vec<Vec<Item>> = found.categories.into_iter().map(|c| c.items).collect();
                    let mut items = Vec::new();
                    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
                    for i in 0..longest {
                        for list in &lists {
                            if let Some(item) = list.get(i) {
                                items.push(item.clone());
                            }
                        }
                    }
                    items.truncate(5);
                    self.all_found.push((order, sid, name, items));
                    self.all_found.sort_by_key(|(order, ..)| *order);
                }
            }
            let waiting = !self.all_tokens.is_empty();
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if matches!(l.kind, Kind::SearchAll(_)) {
                        l.loading = waiting;
                    }
                }
            }
            return self.refresh(|_| false);
        }
        if let Some(step) = self.link_tokens.remove(&token) {
            return self.link_reply(step, result);
        }
        if let Some(household) = self.time_tokens.remove(&token) {
            match result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object()) {
                Some(v) => {
                    self.sys_time.insert(household, v);
                }
                None => self.show_toast(self.t(Key::ActionFailed).to_owned()),
            }
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if matches!(l.kind, Kind::SysTime(_)) {
                        l.loading = false;
                    }
                }
            }
            return self.refresh(|_| false);
        }
        if let Some(household) = self.library_tokens.remove(&token) {
            match result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object()) {
                Some(v) => {
                    self.library.insert(household, v);
                }
                None => self.show_toast(self.t(Key::ActionFailed).to_owned()),
            }
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if matches!(l.kind, Kind::Library(_)) {
                        l.loading = false;
                    }
                }
            }
            return self.refresh(|_| false);
        }
        if let Some(household) = self.update_tokens.remove(&token) {
            if let Some(v) = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()) {
                self.speaker_updates.insert(household, v);
            }
            return self.refresh(|_| false);
        }
        if let Some(uuid) = self.details_tokens.remove(&token) {
            let value = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object());
            self.player_details.insert(uuid, value.unwrap_or_else(|| serde_json::json!({})));
            return self.refresh(|k| matches!(k, Kind::AboutPlayer(_)));
        }
        if let Some(uuid) = self.room_tokens.remove(&token) {
            let value = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object());
            match value {
                Some(v) => self.room_extras = Some((uuid, v)),
                None if self.room_extras.as_ref().is_none_or(|(u, _)| *u != uuid) => self.room_extras = Some((uuid, serde_json::json!({"eq": {}}))),
                None => {}
            }
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if matches!(l.kind, Kind::RoomSetup(_)) {
                        l.loading = false;
                    }
                }
            }
            return self.refresh(|_| false);
        }
        if self.sleep_token == Some(token) {
            self.sleep_token = None;
            let remaining = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).and_then(|v| v.get("remaining").and_then(|r| r.as_str()).map(str::to_owned));
            let seconds = remaining.as_deref().and_then(model::parse_time).map(|s| s as i64).filter(|s| *s > 0);
            self.sleep_left = seconds.map(|s| (s, self.now_utc));
            return self.refresh(|_| false);
        }
        if self.save_over_token == Some(token) {
            self.save_over_token = None;
            let value: serde_json::Value = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
            self.save_over = value
                .get("items")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|p| Some((p.get("id")?.as_str()?.to_owned(), p.get("title")?.as_str()?.to_owned())))
                .collect();
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if l.kind == Kind::SaveQueueOver {
                        l.loading = false;
                    }
                }
            }
            return self.refresh(|_| false);
        }
        if self.scene_music_token == Some(token) {
            self.scene_music_token = None;
            return self.scene_music_reply(result);
        }
        if let Some((name, ended)) = self.scene_tokens.remove(&token) {
            let report = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok());
            let text = self.scene_report(&name, report.as_ref(), ended);
            self.show_toast(text);
            return self.refresh(|k| *k == Kind::Scenes);
        }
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
                if self.settings.speaker_offset != Some(offset) {
                    self.settings.speaker_offset = Some(offset);
                    self.settings_dirty = true;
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
            Kind::SearchResults { sid, .. } => *sid,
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
                    let mut page: model::Page = serde_json::from_value(value).unwrap_or_default();
                    // A library folder's rows in the order chosen, a page
                    // at a time; folders stay ahead of files.
                    if matches!(&kind, Kind::Browse(id) if id.starts_with("S:")) {
                        sort_folder(&mut page.items, &self.settings.folder_sort);
                    }
                    let start = page.start.max(page.index);
                    append = start > 0 && start == had;
                    let base = if append { had } else { 0 };
                    let count = page.items.len();
                    total = if matches!(fetch, Fetch::Whole) { count } else { page.total };
                    for (i, item) in page.items.into_iter().enumerate() {
                        if kind == Kind::PlaylistPick {
                            entries.push(Entry::new(item.title.clone(), Action::AddToPlaylist(item.id.clone(), item.title.clone())));
                            continue;
                        }
                        let number = (kind == Kind::Queue).then_some(base + i + 1);
                        entries.push(self.item_entry(item, sid, number));
                    }
                    if matches!(fetch, Fetch::Page) && count > 0 && base + count < total {
                        next = Some(base + count);
                    }
                }
                Fetch::Categories(_) | Fetch::Found if !body.is_empty() => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    if let Some(error) = value.get("error") {
                        message = error.get("message").and_then(|m| m.as_str()).unwrap_or("").to_owned();
                    }
                    let found: Found = serde_json::from_value(value).unwrap_or_default();
                    if let Fetch::Categories(service) = fetch {
                        for cat in found.available {
                            let label = self.category_label(&cat.id, &cat.title, cat.custom);
                            entries.push(Entry::new(label.clone(), Action::SearchIn { sid: Some(service), category: cat.id, label }));
                        }
                    } else {
                        for item in found.categories.into_iter().flat_map(|c| c.items) {
                            entries.push(self.item_entry(item, sid, None));
                        }
                    }
                    total = entries.len();
                }
                Fetch::Categories(_) | Fetch::Found => {}
                Fetch::ServiceAdmin => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    self.services = value.get("households").cloned().unwrap_or_default();
                    entries = self.service_rows(&kind);
                    total = entries.len();
                    if entries.is_empty() && matches!(kind, Kind::MyServices(_)) {
                        message = self.t(Key::ServicesNone).to_owned();
                    }
                }
                Fetch::Scenes => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    entries = self.scene_rows(&value);
                    // A new scene is the last row, under the scenes there are.
                    let mut add = Entry::new(self.t(Key::SceneAdd), Action::SceneOpen(None));
                    if entries.is_empty() {
                        add = add.detail(format!("{} {}", self.t(Key::ScenesNone), self.t(Key::ScenesNoneBody)));
                    }
                    add.dim = value.get("households").and_then(|v| v.as_array()).is_none_or(|h| h.is_empty());
                    entries.push(add);
                    self.scenes = value;
                    total = entries.len();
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
                    for alarm in alarms.alarms.clone() {
                        let days = match alarm.recurrence.as_str() {
                            "DAILY" => self.t(Key::AlarmDaily),
                            "WEEKDAYS" => self.t(Key::AlarmWeekdays),
                            "WEEKENDS" => self.t(Key::AlarmWeekends),
                            "ONCE" => self.t(Key::AlarmOnce),
                            _ => "",
                        };
                        let time = alarm.start_time.get(..5).unwrap_or(&alarm.start_time).to_owned();
                        let when = if alarm.recurrence.starts_with("ON_") { self.days_label(&Form::from_alarm(&alarm).days) } else if alarm.recurrence == "DAILY" { self.t(Key::AlarmDailyShort).to_owned() } else { days.to_owned() };
                        let room = if alarm.scene_name.is_empty() { alarm.room.as_str() } else { alarm.scene_name.as_str() };
                        let detail = [room, when.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" - ");
                        let on = alarm.is_enabled();
                        // A press opens the alarm to be changed (Sonora's Clock).
                        let title = format!("{time} ({})", self.t(if on { Key::AlarmOn } else { Key::AlarmOff }));
                        entries.push(Entry::new(title, Action::EditAlarm(Some(alarm.id.clone()))).detail(detail));
                    }
                    self.alarms = alarms.alarms;
                    // A new alarm has a number once the speakers list it.
                    if let Some((before, on)) = self.new_alarm_clock.clone() {
                        if let Some(fresh) = self.alarms.iter().find(|a| !before.contains(&a.id)).map(|a| a.id.clone()) {
                            self.set_shows_clock(&fresh, on);
                            self.new_alarm_clock = None;
                        }
                    }
                    // A new alarm is the last row, under the alarms there are.
                    entries.push(Entry::new(self.t(Key::NewAlarm), Action::EditAlarm(None)));
                    total = entries.len();
                }
            },
        }
        // A source's own list begins with Search, which searches that source.
        if let Kind::Service { sid, item } = &kind {
            if item == "root" && !append && message.is_empty() {
                entries.insert(0, Entry::opens(self.t(Key::Search).to_owned(), Kind::SearchBy(Some(*sid))));
            }
        }
        if entries.is_empty() && message.is_empty() && !append {
            message = self.t(if kind == Kind::Queue { Key::QueueEmpty } else { Key::Empty }).to_owned();
        }

        // An album's or a playlist's page begins with a row for the whole of
        // it (Sonora's PageHead).
        if !append && !entries.is_empty() {
            if let Some(Screen::List(l)) = self.stack.get(at) {
                if let Some(page) = l.subject.as_deref() {
                    let kind = if page.kind.is_empty() { page.item_type.as_str() } else { page.kind.as_str() };
                    let head = match kind {
                        "album" => {
                            let songs = strings::fill(self.t(if total == 1 { Key::SongsOne } else { Key::SongsOther }), &[("count", &total.to_string())]);
                            Some(format!("{} ({songs})", self.t(Key::CompleteAlbum)))
                        }
                        "playlist" => Some(self.t(Key::AllSongs).to_owned()),
                        _ => None,
                    };
                    if let Some(head) = head {
                        let mut entry = Entry::new(head, Action::Whole);
                        entry.art = page.art.clone();
                        entries.insert(0, entry);
                    }
                }
            }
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
                self.place_local();
                self.have_state = true;
                self.settle_room();
                self.sync_position();
                self.watch_alarms();
                // Systems that came in after Online Updates opened are asked
                // what their speakers have waiting.
                if self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::Updates)) {
                    self.ask_speaker_updates(true);
                }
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
                self.watch_alarms();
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
                    "scenes" => self.refresh(|k| *k == Kind::Scenes),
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
        if self.is_local() {
            return self.local_command(verb, &body);
        }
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
        if item.uri.is_empty() && item.songs.is_empty() {
            return;
        }
        // A second press on the same row while its source is still starting
        // is the same request, not another (Sonora's Library).
        let key = format!("{}|{how:?}|{}|{}", self.room, item.uri, item.id);
        if self.play_guard.as_ref().is_some_and(|(k, age)| *k == key && *age < PLAY_GUARD) {
            return;
        }
        self.play_guard = Some((key, 0.0));
        const NOW: &str = "";
        const NEXT: &str = ",\"enqueue\":true,\"next\":true";
        const END: &str = ",\"enqueue\":true";
        const REPLACE: &str = ",\"replace\":true";
        if item.songs.is_empty() {
            let extra = match how {
                How::Now => NOW,
                How::Next => NEXT,
                How::AtEnd => END,
                How::Replace => REPLACE,
            };
            self.post_source(item, extra);
        } else {
            // Sonora's playItems: the first song as asked, the rest queued
            // after it in order.
            let songs = &item.songs;
            match how {
                How::Now => {
                    self.post_source(&songs[0], NOW);
                    for song in songs[1..].iter().rev() {
                        self.post_source(song, NEXT);
                    }
                }
                How::Replace => {
                    self.post_source(&songs[0], REPLACE);
                    for song in &songs[1..] {
                        self.post_source(song, END);
                    }
                }
                How::Next => {
                    for song in songs.iter().rev() {
                        self.post_source(song, NEXT);
                    }
                }
                How::AtEnd => {
                    for song in songs {
                        self.post_source(song, END);
                    }
                }
            }
        }
        let key = match how {
            How::Now => Key::PlayingNow,
            How::Next => Key::QueuedNext,
            How::AtEnd => Key::AddedToQueue,
            How::Replace => Key::ReplacedQueue,
        };
        self.show_toast(strings::fill(self.t(key), &[("title", &item.title)]));
    }

    fn post_source(&mut self, item: &Item, extra: &str) {
        let kind = if item.kind.is_empty() { &item.item_type } else { &item.kind };
        let body = format!(
            "{{\"uri\":{},\"metadata\":{},\"title\":{},\"kind\":{}{extra}}}",
            json_string(&item.uri),
            json_string(&item.metadata),
            json_string(&item.title),
            json_string(kind)
        );
        self.zone_post("source", body);
    }

    fn toggle_member(&mut self, uuid: &str) {
        let Some(lead) = self.controlled() else { return };
        let lead_uuid = lead.uuid.clone();
        let member = lead.group_members.iter().any(|m| m == uuid);
        if uuid == lead_uuid {
            // The lead can only leave by handing the group to another room;
            // alone, unticking it would leave no room, so it asks to stop.
            let Some(heir) = lead.group_members.iter().find(|m| *m != uuid).cloned() else {
                let title = self.t(Key::GroupRooms).to_owned();
                return self.push(Kind::ConfirmStop, title, None);
            };
            self.post(format!("/api/zones/{}/delegate", encode(uuid)), format!("{{\"heir\":{}}}", json_string(&heir)));
            self.set_room(heir);
        } else if member {
            self.requests.push(Request::Delete { path: format!("/api/zones/{}/group", encode(uuid)) });
        } else {
            self.post(format!("/api/zones/{}/group", encode(uuid)), format!("{{\"coordinator\":{}}}", json_string(&lead_uuid)));
        }
    }

    /// The room an alarm is sounding (or snoozed) in: the room in hand
    /// first, then any other.
    fn ringing(&self) -> Option<&Zone> {
        let mine = self.controlled().filter(|z| z.transport.alarm_running || z.transport.snooze_running);
        mine.or_else(|| self.household_zones().into_iter().find(|z| z.is_coordinator && z.transport.alarm_running))
    }

    fn scene_name(&self, id: &str) -> String {
        self.scenes.get("scenes").and_then(|v| v.as_array()).into_iter().flatten()
            .find(|s| s.get("id").and_then(|v| v.as_str()) == Some(id))
            .and_then(|s| s.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_owned()
    }

    /// A row for each scene: those that are on first, in the order they
    /// were set, then the rest as they were made (Sonora's orderScenes).
    fn scene_rows(&self, value: &serde_json::Value) -> Vec<Entry> {
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let active = value.get("active").cloned().unwrap_or_default();
        let when = |s: &serde_json::Value| active.get(text(s, "id")).and_then(|a| a.get("at")).and_then(|v| v.as_f64());
        let scenes: Vec<serde_json::Value> = value.get("scenes").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let mut on: Vec<&serde_json::Value> = scenes.iter().filter(|s| when(s).is_some() || active.get(text(s, "id")).is_some_and(|a| !a.is_null())).collect();
        on.sort_by(|a, b| when(a).unwrap_or(0.0).total_cmp(&when(b).unwrap_or(0.0)));
        let off = scenes.iter().filter(|s| !on.iter().any(|o| text(o, "id") == text(s, "id")));
        on.iter().copied().map(|s| (s, true)).chain(off.map(|s| (s, false)))
            .map(|(s, live)| {
                let id = text(s, "id");
                let entry = Entry::opens(text(s, "name"), Kind::SceneMenu(id.clone())).detail(self.scene_summary(s));
                if live { entry.value(self.t(Key::On)) } else { entry }
            })
            .collect()
    }

    /// The line under a scene's name: its rooms and what they play, a group
    /// at a time (Sonora's sceneSummaryLines, without the live counts).
    fn scene_summary(&self, scene: &serde_json::Value) -> String {
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let groups: Vec<serde_json::Value> = scene.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let play = |g: &serde_json::Value| -> String {
            let p = g.get("play").cloned().unwrap_or_default();
            if p.is_null() {
                return self.t(Key::SceneKeepShort).to_owned();
            }
            match text(&p, "kind").as_str() {
                "tv" => self.t(Key::Tv).to_owned(),
                "line_in" => self.t(Key::LineIn).to_owned(),
                "silence" => self.t(Key::SceneSilence).to_owned(),
                _ => {
                    let title = text(&p, "title");
                    let from = [text(&p, "service"), text(&p, "service_name")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
                    if !from.is_empty() && !title.is_empty() { format!("{from}: {title}") } else if title.is_empty() { from } else { title }
                }
            }
        };
        let rooms = |g: &serde_json::Value| g.get("rooms").and_then(|v| v.as_array()).into_iter().flatten().map(|r| text(r, "name")).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
        let mut line = if groups.len() == 1 {
            [rooms(&groups[0]), play(&groups[0])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ")
        } else {
            groups.iter().map(|g| format!("{}: {}", rooms(g), play(g))).collect::<Vec<_>>().join(" \u{b7} ")
        };
        if groups.len() == 1 {
            if let Some(minutes) = groups[0].get("sleep").and_then(|v| v.as_i64()) {
                line = format!("{line} \u{b7} {}", strings::fill(self.t(Key::SleepMinutes), &[("minutes", &minutes.to_string())]));
            }
        }
        line
    }

    /// What became of a Set or an End, in a sentence or three (Sonora's
    /// reportText).
    fn scene_report(&self, name: &str, report: Option<&serde_json::Value>, ended: bool) -> String {
        let t = |k| self.t(k);
        let fill = |k, pairs: &[(&str, &str)]| strings::fill(t(k), pairs);
        let Some(report) = report else { return fill(if ended { Key::SceneReportEndFailed } else { Key::SceneReportFailed }, &[("name", name)]) };
        let list = |k: &str| report.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let name = if name.is_empty() { report.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned() } else { name.to_owned() };
        let mut out = Vec::new();
        if ended {
            out.push(fill(Key::SceneReportEnded, &[("name", &name)]));
        } else if !list("set").is_empty() || !list("later").is_empty() {
            out.push(fill(Key::SceneReportSet, &[("name", &name)]));
        } else {
            out.push(fill(Key::SceneReportNothing, &[("name", &name)]));
        }
        let missing: Vec<String> = list("missing").iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        if missing.len() == 1 {
            out.push(fill(Key::SceneMissingOne, &[("room", &missing[0])]));
        } else if missing.len() > 1 {
            out.push(fill(Key::SceneMissingOther, &[("rooms", &missing.join(", "))]));
        }
        for f in list("failed") {
            let step = match f.get("step").and_then(|v| v.as_str()).unwrap_or("") {
                "group" => Key::SceneStepGroup,
                "pause" => Key::SceneStepPause,
                "play" => Key::SceneStepPlay,
                "play_mode" => Key::SceneStepPlayMode,
                "queue" => Key::SceneStepQueue,
                "sleep" => Key::SceneStepSleep,
                "soundbar" => Key::SceneStepSoundbar,
                "tone" => Key::SceneStepTone,
                _ => Key::SceneStepVolume,
            };
            let room = f.get("room").and_then(|v| v.as_str()).unwrap_or("");
            out.push(fill(Key::SceneRefused, &[("room", room), ("step", t(step))]));
        }
        if !ended {
            for l in list("later") {
                let rooms: Vec<String> = l.get("rooms").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
                let minutes = l.get("minutes").and_then(|v| v.as_i64()).unwrap_or(0);
                let time = fill(if minutes == 1 { Key::SceneMinutesOne } else { Key::SceneMinutesOther }, &[("count", &minutes.to_string())]);
                out.push(fill(if rooms.len() == 1 { Key::SceneLaterOne } else { Key::SceneLaterOther }, &[("rooms", &rooms.join(", ")), ("time", &time)]));
            }
        }
        out.join(" ")
    }

    /// The speakers on the updates page: whether the systems are up to
    /// date, a row to update each system with something waiting, and each
    /// speaker with its software (Sonora's UpdatesPage).
    fn speaker_update_rows(&self) -> Vec<Entry> {
        let t = |k| self.t(k);
        let several = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect::<std::collections::BTreeSet<_>>().len() > 1;
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let names = |v: &serde_json::Value, k: &str| -> Vec<String> { v.get(k).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect() };
        let mut heads = Vec::new();
        let mut rows = Vec::new();
        let mut due_any = false;
        for h in &self.state.households {
            let update = self.speaker_updates.get(&h.id);
            let updating = update.map(|u| names(u, "updating")).unwrap_or_default();
            let pending = update.and_then(|u| u.get("pending")).and_then(|v| v.as_bool()).unwrap_or(false);
            if pending && updating.is_empty() {
                due_any = true;
                let label = if several { format!("{} ({})", t(Key::UpdateAll), h.generation) } else { t(Key::UpdateAll).to_owned() };
                heads.push(Entry::opens(label, Kind::SpeakerUpdateAsk(h.id.clone(), String::new())));
            }
            let mut players = h.players.clone();
            players.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.role.cmp(&b.role)));
            for p in players {
                let going = updating.iter().any(|n| *n == p.name || *n == p.label());
                let target = update.and_then(|u| u.get("targets")).and_then(|v| v.as_array()).and_then(|ts| ts.iter().find(|x| text(x, "uuid") == p.uuid)).cloned();
                let due = !going && pending && target.is_some();
                let mut row = if due {
                    Entry::opens(p.label(), Kind::SpeakerUpdateAsk(h.id.clone(), p.uuid.clone()))
                } else {
                    Entry::new(p.label(), Action::None)
                };
                let detail = match &target {
                    _ if going => t(Key::UpdateStarted).to_owned(),
                    Some(x) if due => format!("{}: {}", t(Key::UpdateTitle), model::version_label(&text(x, "display"), &text(x, "version"))),
                    _ if several => format!("{} \u{b7} {}", p.model, h.generation),
                    _ => p.model.clone(),
                };
                row = row.detail(detail).value(p.version());
                rows.push(row);
            }
        }
        let summary = Entry::new(t(if due_any || self.speaker_updates.values().any(|u| !names(u, "updating").is_empty()) { Key::UpdatesDue } else { Key::SystemUpToDate }), Action::None);
        let mut out = vec![summary];
        out.extend(heads);
        out.extend(rows);
        out
    }

    /// Open the slider for a number, at its value now.
    fn open_slider(&mut self, slide: Slide) {
        let t = |k| self.t(k).to_owned();
        let extras = |uuid: &str| self.extras(uuid).cloned().unwrap_or_default();
        let mut slider = match &slide {
            Slide::SoundVolume => SliderScreen::new(t(Key::Volume), slide.clone(), self.settings.sounds_volume as i64, 1, 10, 1, Shown::Plain),
            Slide::Brightness => SliderScreen::new(t(Key::Brightness), slide.clone(), self.settings.brightness as i64, 1, 10, 1, Shown::Plain),
            Slide::SceneLevel(g, uuid, field) => {
                let Some((value, lo, hi, step)) = self.scene_level(*g, uuid, field) else { return };
                let title = match *field {
                    "volume" => self.scene_form.as_ref().and_then(|f| f["groups"][*g]["rooms"].as_array().and_then(|r| r.iter().find(|r| r["uuid"] == uuid.as_str())).and_then(|r| r["name"].as_str().map(str::to_owned))).unwrap_or_default(),
                    "bass" => t(Key::Bass),
                    _ => t(Key::Treble),
                };
                SliderScreen::new(title, slide.clone(), value, lo, hi, step, if lo < 0 { Shown::Signed } else { Shown::Plain })
            }
            Slide::AlarmVolume => {
                let Some(form) = &self.alarm_form else { return };
                SliderScreen::new(t(Key::AlarmVolume), slide.clone(), form.volume as i64, 0, 100, 1, Shown::Plain)
            }
            Slide::Tone(uuid, key) => {
                let Some(zone) = self.zone(uuid) else { return };
                match *key {
                    "bass" => SliderScreen::new(t(Key::Bass), slide.clone(), zone.bass as i64, -10, 10, 1, Shown::Signed),
                    "treble" => SliderScreen::new(t(Key::Treble), slide.clone(), zone.treble as i64, -10, 10, 1, Shown::Signed),
                    _ => SliderScreen::new(t(Key::Balance), slide.clone(), zone.balance as i64, -100, 100, 10, Shown::Signed),
                }
            }
            Slide::Setting(uuid, key) => {
                let now = extras(uuid).get(*key).and_then(|v| v.as_i64());
                if *key == "line_in_level" {
                    SliderScreen::new(t(Key::LineInLevel), slide.clone(), now.unwrap_or(1), 1, 10, 1, Shown::Plain)
                } else {
                    SliderScreen::new(t(Key::AutoplayVolume), slide.clone(), now.unwrap_or(0), 0, 100, 1, Shown::Plain)
                }
            }
            Slide::Eq(uuid, key) => {
                let now = extras(uuid).get("eq").and_then(|e| e.get(*key)).and_then(|v| v.as_i64()).unwrap_or(0);
                let (lo, hi) = eq_range(key);
                let title = EQ_EXTRAS.iter().find(|(_, k, _)| k == key).map(|(_, _, label)| t(*label)).unwrap_or_else(|| (*key).to_owned());
                SliderScreen::new(title, slide.clone(), now, lo, hi, 1, if lo < 0 { Shown::Signed } else { Shown::Plain })
            }
        };
        self.label_slider(&mut slider);
        if matches!(slide, Slide::Tone(_, "balance")) {
            slider.ends = (balance_label(self, -100), balance_label(self, 100));
        }
        self.stack.push(Screen::Slider(slider));
    }

    /// The words a slider's value reads as, where a number says too little.
    fn label_slider(&self, slider: &mut SliderScreen) {
        slider.label = match &slider.slide {
            Slide::Tone(_, "balance") => Some(balance_label(self, slider.value as i32)),
            Slide::Setting(_, "line_in_level") => Some(strings::fill(self.t(Key::LevelN), &[("n", &slider.value.to_string())])),
            _ => None,
        };
    }

    /// What the wheel and keys do on a slider. Volume and brightness are
    /// tried as they move, so they are heard and seen; the rest are sent
    /// once kept.
    fn slider_input(&mut self, input: Input) {
        let Some(Screen::Slider(slider)) = self.stack.last_mut() else { return };
        match input {
            Input::WheelClockwise | Input::WheelCounterclockwise => {
                if !slider.turn(if input == Input::WheelClockwise { 1 } else { -1 }) {
                    return;
                }
                let (slide, value) = (slider.slide.clone(), slider.value);
                match slide {
                    Slide::SoundVolume => self.settings.sounds_volume = value as u8,
                    Slide::Brightness => self.host_actions.push(HostAction::Brightness(value as u8)),
                    _ => {}
                }
                if let Some(Screen::Slider(mut slider)) = self.stack.pop() {
                    self.label_slider(&mut slider);
                    self.stack.push(Screen::Slider(slider));
                }
            }
            Input::Select | Input::Menu => {
                let Some(Screen::Slider(slider)) = self.stack.pop() else { return };
                self.keep_slider(slider.slide, slider.value);
            }
            Input::Back | Input::Home => {
                let Some(Screen::Slider(slider)) = self.stack.pop() else { return };
                match slider.slide {
                    Slide::SoundVolume => self.settings.sounds_volume = slider.kept as u8,
                    Slide::Brightness => self.host_actions.push(HostAction::Brightness(self.settings.brightness)),
                    _ => {}
                }
                if input == Input::Home {
                    self.stack.truncate(1);
                }
            }
            Input::VolumeUp => self.change_volume(KEY_VOLUME_STEP),
            Input::VolumeDown => self.change_volume(-KEY_VOLUME_STEP),
            _ => {}
        }
    }

    /// A slider's value kept: saved, or sent to the speaker.
    fn keep_slider(&mut self, slide: Slide, value: i64) {
        match slide {
            Slide::SoundVolume => {
                self.settings.sounds_volume = value.clamp(1, 10) as u8;
                self.changed_settings();
            }
            Slide::Brightness => {
                self.settings.brightness = value.clamp(1, 10) as u8;
                self.host_actions.push(HostAction::Brightness(self.settings.brightness));
                self.changed_settings();
            }
            Slide::AlarmVolume => self.alarm_set(AlarmChange::Volume(value as i32)),
            Slide::SceneLevel(g, uuid, field) => self.scene_level_kept(g, &uuid, field, value),
            Slide::Tone(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "tone", body: format!("{{\"{key}\":{value}}}"), back: false }, Kind::Rooms, false),
            Slide::Setting(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "settings", body: serde_json::json!({ key: value }).to_string(), back: false }, Kind::Rooms, false),
            Slide::Eq(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "settings", body: serde_json::json!({ "eq": { key: value } }).to_string(), back: false }, Kind::Rooms, false),
        }
        self.refresh(|_| false);
    }

    /// Ask each system what its speakers have waiting; with `missing`, only
    /// those not answered or asked yet.
    fn ask_speaker_updates(&mut self, missing: bool) {
        for id in self.state.households.iter().map(|h| h.id.clone()).collect::<Vec<_>>() {
            if missing && (self.speaker_updates.contains_key(&id) || self.update_tokens.values().any(|h| *h == id)) {
                continue;
            }
            let token = self.next_id;
            self.next_id += 1;
            self.update_tokens.insert(token, id.clone());
            self.requests.push(Request::Get { token, path: format!("/api/households/{}/software-update", encode(&id)) });
        }
    }

    /// A system's clock as it reads it: year, month, day, hour, minute.
    fn sys_local(&self, household: &str) -> (i64, u32, u32, u32, u32) {
        let local = self.sys_time.get(household).and_then(|d| d.get("local")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let n = |a: usize, b: usize| local.get(a..b).and_then(|s| s.parse::<i64>().ok());
        match (n(0, 4), n(5, 7), n(8, 10), n(11, 13), n(14, 16)) {
            (Some(y), Some(mo), Some(d), Some(h), Some(mi)) => (y, mo as u32, d as u32, h as u32, mi as u32),
            _ => {
                let (y, mo, d) = zones::date_of(self.local_now());
                let local = self.local_now();
                (y, mo as u32, d as u32, (local.rem_euclid(86_400) / 3600) as u32, (local.rem_euclid(3600) / 60) as u32)
            }
        }
    }

    /// A system's Date and Time Settings (Sonora's TimeMenu).
    fn sys_time_rows(&self, household: &str) -> Vec<Entry> {
        let t = |k| self.t(k);
        let Some(data) = self.sys_time.get(household) else { return Vec::new() };
        let text = |k: &str| data.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let index = data.get("index").and_then(|v| v.as_i64());
        let entry = data.get("zones").and_then(|v| v.as_array()).and_then(|zs| zs.iter().find(|z| z.get("index").and_then(|v| v.as_i64()) == index)).cloned();
        let zone_label = match &entry {
            Some(z) => zones::entry_label(index.unwrap_or(0) as usize, z.get("offset").and_then(|v| v.as_i64()).unwrap_or(0) as i32, z.get("dst").and_then(|v| v.as_bool()).unwrap_or(false)),
            None => t(Key::NotSet).to_owned(),
        };
        let fixed = data.get("server_fixed").and_then(|v| v.as_bool()).unwrap_or(false);
        let internet = fixed || !text("server").is_empty();
        let auto_dst = data.get("auto_dst").and_then(|v| v.as_bool()).unwrap_or(false);
        let patch = |body: String| Action::TimePatch { household: household.to_owned(), body, back: 0 };
        let mut rows = vec![Entry::opens(format!("{} ({zone_label})", t(Key::SysTimeZone)), Kind::SysZones(household.to_owned()))];
        if entry.as_ref().and_then(|z| z.get("dst")).and_then(|v| v.as_bool()).unwrap_or(false) {
            rows.push(Entry::new(t(Key::Dst), patch(format!("\"auto_dst\":{}", !auto_dst))).value(self.on_off(auto_dst)));
        }
        if !fixed {
            rows.push(Entry::new(t(Key::InternetTime), patch(format!("\"internet_time\":{}", !internet))).value(self.on_off(internet)));
        }
        if !internet {
            let (y, mo, d, h, mi) = self.sys_local(household);
            let date = match text("date_format").as_str() {
                "DMY" => format!("{d:02}/{mo:02}/{y}"),
                "YMD" => format!("{y}/{mo:02}/{d:02}"),
                _ => format!("{mo:02}/{d:02}/{y}"),
            };
            let time = if text("time_format") == "24H" { format!("{h:02}:{mi:02}") } else { format!("{}:{mi:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }) };
            rows.push(Entry::opens(format!("{} ({date})", t(Key::SysDate)), Kind::SysYear(household.to_owned())));
            rows.push(Entry::opens(format!("{} ({time})", t(Key::SysTime)), Kind::SysHour(household.to_owned())));
        }
        let date_fmt = match text("date_format").as_str() {
            "MDY" => t(Key::FmtMdy),
            "DMY" => t(Key::FmtDmy),
            "YMD" => t(Key::FmtYmd),
            _ => t(Key::NotSet),
        };
        let time_fmt = match text("time_format").as_str() {
            "12H" => t(Key::Fmt12),
            "24H" => t(Key::Fmt24),
            _ => t(Key::NotSet),
        };
        rows.push(Entry::opens(t(Key::DateFormat), Kind::SysDateFormat(household.to_owned())).value(date_fmt));
        rows.push(Entry::opens(t(Key::TimeFormat), Kind::SysTimeFormat(household.to_owned())).value(time_fmt));
        rows
    }

    /// A room of a system, to name it by in the backend's routes.
    fn household_zone(&self, household: &str) -> Option<String> {
        self.state.households.iter().find(|h| h.id == household)?.zone_uuids.iter().find(|u| self.zone(u).is_some()).cloned()
    }

    fn library_read(&mut self, household: &str) {
        let Some(zone) = self.household_zone(household) else { return };
        let token = self.next_id;
        self.next_id += 1;
        self.library_tokens.insert(token, household.to_owned());
        self.requests.push(Request::Get { token, path: format!("/api/library?zone={}", encode(&zone)) });
    }

    /// While the library's page is open its settings are read again, often
    /// while it indexes or adds a share (Sonora's useLibrarySettings).
    fn tick_library(&mut self, dt: f32) {
        let household = self.stack.iter().rev().find_map(|s| match s {
            Screen::List(l) => match &l.kind {
                Kind::Library(h) | Kind::Shares(h) => Some(h.clone()),
                _ => None,
            },
            _ => None,
        });
        let Some(household) = household else { return };
        if self.library_tokens.values().any(|h| *h == household) {
            return;
        }
        self.library_read_in -= dt;
        if self.library_read_in > 0.0 {
            return;
        }
        let lib = self.library.get(&household);
        let busy = lib.is_some_and(|l| l.get("indexing").and_then(|v| v.as_bool()).unwrap_or(false) || l.get("pending_shares").and_then(|v| v.as_array()).into_iter().flatten().any(|p| p.get("state").and_then(|s| s.as_str()) == Some("adding")));
        self.library_read_in = if busy { 5.0 } else { 15.0 };
        if lib.is_some() {
            self.library_read(&household);
        }
    }

    fn library_rows(&self, household: &str) -> Vec<Entry> {
        let t = |k| self.t(k);
        let Some(lib) = self.library.get(household) else { return Vec::new() };
        let indexing = lib.get("indexing").and_then(|v| v.as_bool()).unwrap_or(false);
        let daily = lib.get("daily_refresh").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let time = if daily.is_empty() { "02:00".to_owned() } else { daily.get(..5).unwrap_or("02:00").to_owned() };
        let option = lib.get("album_artist_option").and_then(|v| v.as_str()).filter(|o| ["ITUNES", "WMP", "NONE"].contains(o)).unwrap_or("WMP");
        let group = match option {
            "ITUNES" => Key::GroupItunes,
            "NONE" => Key::GroupNone,
            _ => Key::GroupWmp,
        };
        let mut scan = Entry::opens(t(if indexing { Key::UpdatingIndex } else { Key::UpdateIndexNow }), Kind::ScanAsk(household.to_owned()));
        if indexing {
            scan.action = Action::None;
            scan.dim = true;
        }
        let schedule = if daily.is_empty() { format!("\"daily_refresh\":\"{time}:00\"") } else { "\"daily_refresh\":\"\"".to_owned() };
        let mut when = Entry::opens(format!("{} ({})", t(Key::IndexTime), self.clock_label(&time)), Kind::IndexTimes(household.to_owned()));
        if daily.is_empty() {
            when.action = Action::None;
            when.dim = true;
        }
        vec![
            Entry::opens(t(Key::LibrarySetup), Kind::Shares(household.to_owned())),
            scan,
            Entry::new(t(Key::ScheduleIndex), Action::LibraryPatch { household: household.to_owned(), body: schedule, back: 0 }).value(self.on_off(!daily.is_empty())),
            when,
            Entry::opens(t(Key::Compilations), Kind::Compilations(household.to_owned())).value(t(group)),
            Entry::new(t(Key::ViewContributing), Action::ToggleContributing).value(self.on_off(self.settings.library_contributing)),
            Entry::opens(t(Key::SortFoldersBy), Kind::FolderSorts).value(t(folder_sort_key(&self.settings.folder_sort))),
        ]
    }

    /// A time of day as the language writes it: "2:00 AM", or "02:00".
    fn clock_label(&self, hhmm: &str) -> String {
        let (h, m) = hhmm.split_once(':').unwrap_or(("0", "0"));
        let (h, m): (u32, u32) = (h.parse().unwrap_or(0), m.parse().unwrap_or(0));
        if self.locale() == 0 {
            format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
        } else {
            format!("{h:02}:{m:02}")
        }
    }

    fn open_share_field(&mut self, purpose: Purpose) {
        let key = match purpose {
            Purpose::SharePath => Key::SharePath,
            Purpose::ShareUser => Key::ShareUser,
            _ => Key::SharePass,
        };
        let mut entry = EntryScreen::new(self.t(Key::AddShare).to_owned(), self.t(key).to_owned(), self.t(Key::Ok), self.t(Key::Delete), 200);
        entry.purpose = purpose;
        self.stack.push(Screen::Entry(entry));
    }

    /// A service of a system: one in use (by its account) or one that can
    /// be added.
    fn service(&self, household: &str, sid: i64, account: &str, in_use: bool) -> Option<&serde_json::Value> {
        let hh = self.services.as_array()?.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(household))?;
        let id = |s: &&serde_json::Value| s.get("id").and_then(|v| v.as_i64()) == Some(sid);
        let acct = |s: &&serde_json::Value| s.get("account_id").map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })).unwrap_or_default() == account;
        let list = |k: &str| hh.get(k).and_then(|v| v.as_array());
        if in_use {
            if let Some(s) = list("in_use").into_iter().flatten().find(|s| id(s) && acct(s)) {
                return Some(s);
            }
        }
        list("available").into_iter().flatten().find(id).or_else(|| list("in_use").into_iter().flatten().find(id))
    }

    /// The rows of My Services or Available Services (Sonora's
    /// useServiceLists).
    fn service_rows(&self, kind: &Kind) -> Vec<Entry> {
        let t = |k| self.t(k);
        let (Kind::MyServices(household) | Kind::AvailableServices(household)) = kind else { return Vec::new() };
        let all = self.services.as_array().cloned().unwrap_or_default();
        let Some(hh) = all.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(household)).or(all.first()) else { return Vec::new() };
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let account = |v: &serde_json::Value| v.get("account_id").map(|a| a.as_str().map(str::to_owned).unwrap_or_else(|| if a.is_null() { String::new() } else { a.to_string() })).unwrap_or_default();
        let mine: Vec<serde_json::Value> = hh.get("in_use").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let icon = |v: &serde_json::Value| text(v, "icon");
        match kind {
            Kind::MyServices(_) => {
                let mut mine = mine.clone();
                mine.sort_by(|a, b| text(a, "name").to_lowercase().cmp(&text(b, "name").to_lowercase()).then(text(a, "nickname").cmp(&text(b, "nickname"))));
                mine.iter()
                    .map(|s| {
                        let sid = s.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                        let nick = text(s, "nickname");
                        let mut row = Entry::opens(text(s, "name"), Kind::ServiceMenu(household.clone(), sid, account(s)));
                        if !nick.is_empty() && nick != text(s, "name") {
                            row = row.detail(nick);
                        }
                        row.art = icon(s);
                        row
                    })
                    .collect()
            }
            _ => {
                let used: Vec<i64> = mine.iter().filter_map(|s| s.get("id").and_then(|v| v.as_i64())).collect();
                let mut available: Vec<serde_json::Value> = hh.get("available").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                available.retain(|s| !used.contains(&s.get("id").and_then(|v| v.as_i64()).unwrap_or(0)) || text(s, "auth") != "Anonymous");
                available.sort_by_key(|s| text(s, "name").to_lowercase());
                available
                    .iter()
                    .map(|s| {
                        let sid = s.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                        let unpairable = s.get("pairable") == Some(&serde_json::Value::Bool(false));
                        let detail = if unpairable {
                            t(Key::AppOnly).to_owned()
                        } else if used.contains(&sid) {
                            t(Key::AnotherAccount).to_owned()
                        } else {
                            match text(s, "auth").as_str() {
                                "Anonymous" => t(Key::AuthAnonymous).to_owned(),
                                "AppLink" => t(Key::AuthAppLink).to_owned(),
                                "DeviceLink" => t(Key::AuthDeviceLink).to_owned(),
                                _ => String::new(),
                            }
                        };
                        let mut row = if unpairable { Entry::new(text(s, "name"), Action::None) } else { Entry::opens(text(s, "name"), Kind::ServiceLink(household.clone(), sid, String::new(), false)) };
                        row.dim = unpairable;
                        row.art = icon(s);
                        row.detail(detail)
                    })
                    .collect()
            }
        }
    }

    fn link_prose(&self) -> String {
        let Some(link) = &self.link else { return String::new() };
        let fill = |k, extra: &[(&str, &str)]| {
            let mut pairs = vec![("service", link.name.as_str())];
            pairs.extend_from_slice(extra);
            strings::fill(self.t(k), &pairs)
        };
        match &link.state {
            LinkState::Idle => match link.auth.as_str() {
                "Anonymous" => self.t(Key::AuthAnonymous).to_owned(),
                "AppLink" => self.t(Key::AuthAppLink).to_owned(),
                "DeviceLink" => self.t(Key::AuthDeviceLink).to_owned(),
                _ => String::new(),
            },
            LinkState::Starting => fill(if link.auth == "Anonymous" { Key::LinkLinking } else { Key::LinkStarting }, &[]),
            LinkState::NeedsApp => fill(Key::LinkNeedsApp, &[]),
            LinkState::Failed(error) => fill(Key::LinkFailed, &[("error", error)]),
            LinkState::Waiting { code, url, .. } => {
                let mut lines = Vec::new();
                if code.is_empty() {
                    lines.push(self.t(Key::LinkVisitOnly).to_owned());
                } else {
                    lines.push(self.t(Key::LinkEnterCode).to_owned());
                    lines.push(code.clone());
                    lines.push(self.t(Key::LinkVisit).to_owned());
                }
                lines.push(url.clone());
                lines.push(fill(Key::LinkRefresh, &[]));
                lines.join("\n")
            }
            LinkState::Done { registered } => {
                let linked = self.state.households.iter().find(|h| h.id == link.household);
                let generation = linked.map(|h| h.generation.clone()).unwrap_or_default();
                let other = self.state.households.iter().find(|h| h.id != link.household).map(|h| h.generation.clone());
                let multi = !generation.is_empty() && other.is_some();
                let other = other.unwrap_or_default();
                let key = match (registered, link.auth == "Anonymous", multi) {
                    (true, _, false) => Key::DoneSystemSolo,
                    (true, _, true) => Key::DoneSystemMulti,
                    (false, true, false) => Key::DoneAnonSolo,
                    (false, true, true) => Key::DoneAnonMulti,
                    (false, false, false) => Key::DoneSonoraSolo,
                    (false, false, true) => Key::DoneSonoraMulti,
                };
                let relink = strings::fill(self.t(Key::RelinkText), &[("other", &other)]);
                fill(key, &[("gen", &generation), ("other", &other)]).replace("{link}", &relink)
            }
        }
    }

    fn link_reply(&mut self, step: LinkStep, result: Result<String, String>) {
        let value = result.as_ref().ok().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()).unwrap_or_default();
        // The backend says why in its "detail" when it refuses.
        let error = match &result {
            Err(e) => serde_json::from_str::<serde_json::Value>(e.split_once(": ").map_or(e.as_str(), |(_, b)| b)).ok().and_then(|v| v.get("detail").and_then(|d| d.as_str()).map(str::to_owned)).unwrap_or_else(|| e.clone()),
            Ok(_) => String::new(),
        };
        if let LinkStep::Remove = step {
            let name = std::mem::take(&mut self.removing_service);
            let text = if result.is_ok() { strings::fill(self.t(Key::ServiceRemovedToast), &[("service", &name)]) } else { strings::fill(self.t(Key::ServiceRemoveFailed), &[("service", &name), ("error", &error)]) };
            self.show_toast(text);
            return self.refresh(|k| matches!(k, Kind::MyServices(_) | Kind::AvailableServices(_)));
        }
        let Some(link) = &mut self.link else { return };
        let linked = value.get("linked").and_then(|v| v.as_bool()).unwrap_or(false);
        let registered = value.get("registered") != Some(&serde_json::Value::Bool(false)) && value.get("replaced") != Some(&serde_json::Value::Bool(false));
        match (step, result.is_ok()) {
            (_, false) => link.state = LinkState::Failed(error),
            (_, true) if linked => link.state = LinkState::Done { registered },
            (LinkStep::Start, true) if value.get("method").and_then(|v| v.as_str()) == Some("app") => link.state = LinkState::NeedsApp,
            (LinkStep::Start, true) => {
                let text = |k: &str| value.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let show = value.get("show_link_code").and_then(|v| v.as_bool()).unwrap_or(false);
                link.state = LinkState::Waiting { code: if show { text("link_code") } else { String::new() }, url: text("reg_url"), device: text("device_id") };
                // The code itself is wanted for the asking, shown or not.
                link.poll_in = LINK_POLL;
                self.link_code = text("link_code");
            }
            (LinkStep::Complete, true) => link.poll_in = LINK_POLL,
            (LinkStep::Remove, _) => {}
        }
        if matches!(self.link.as_ref().map(|l| &l.state), Some(LinkState::Done { .. })) {
            self.refresh(|k| matches!(k, Kind::MyServices(_) | Kind::AvailableServices(_)));
        }
        self.refresh(|_| false);
    }

    /// While a sign-in waits, ask every few seconds whether it is done, for
    /// as long as its page is open.
    fn tick_link(&mut self, dt: f32) {
        let open = matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::ServiceLink(..)));
        let Some(link) = &mut self.link else { return };
        if !open {
            if !matches!(self.stack.iter().any(|s| matches!(s, Screen::List(l) if matches!(l.kind, Kind::ServiceLink(..)))), true) {
                self.link = None;
            }
            return;
        }
        let LinkState::Waiting { device, .. } = &link.state else { return };
        if self.link_tokens.values().any(|s| matches!(s, LinkStep::Complete)) {
            return;
        }
        link.poll_in -= dt;
        if link.poll_in > 0.0 {
            return;
        }
        link.poll_in = LINK_POLL;
        let body = format!(
            "{{\"zone\":{},\"link_code\":{},\"device_id\":{},\"account_id\":{},\"reauthorize\":{}}}",
            json_string(&link.zone),
            json_string(&self.link_code),
            json_string(device),
            json_string(&link.account),
            link.again
        );
        let path = format!("/api/services/{}/link/complete", link.sid);
        let token = self.next_id;
        self.next_id += 1;
        self.link_tokens.insert(token, LinkStep::Complete);
        self.requests.push(Request::PostFor { token, path, body });
    }

    fn room_get(&mut self, uuid: &str) {
        let token = self.next_id;
        self.next_id += 1;
        self.room_tokens.insert(token, uuid.to_owned());
        self.requests.push(Request::Get { token, path: format!("/api/zones/{}/settings", encode(uuid)) });
    }

    fn extras(&self, uuid: &str) -> Option<&serde_json::Value> {
        self.room_extras.as_ref().filter(|(u, _)| u == uuid).map(|(_, v)| v)
    }

    /// The rooms of the same model, unpaired, that this one could pair with.
    fn pair_candidates(&self, uuid: &str) -> Vec<&Zone> {
        let Some(zone) = self.zone(uuid) else { return Vec::new() };
        let base = |m: &str| m.split(" (Gen ").next().unwrap_or(m).to_owned();
        let home = self.state.households.iter().find(|h| h.zone_uuids.contains(&zone.uuid));
        self.state
            .zones
            .iter()
            .filter(|z| z.uuid != zone.uuid && home.is_none_or(|h| h.zone_uuids.contains(&z.uuid)) && !z.paired && base(&z.model) == base(&zone.model) && z.can_stereo_pair() && zone.can_stereo_pair())
            .collect()
    }

    /// A room's page: what the room reports, each a row (Sonora's RoomMenu).
    /// About My Sonos System, as CR300 has it: the app, then every
    /// speaker of every system with its model, serial number, software,
    /// hardware and address.
    fn about_prose(&self) -> String {
        let mut lines = vec![
            format!("Sonora Pocket {} ({})", env!("CARGO_PKG_VERSION"), self.device.name),
            strings::fill(self.t(Key::AboutLicense), &[("license", "AGPL-3.0-only")]),
            SOURCE.to_owned(),
            self.t(Key::AboutTrademark).to_owned(),
        ];
        for h in &self.state.households {
            let mut players = h.players.clone();
            players.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.role.cmp(&b.role)));
            for p in players {
                lines.push("---------------------------------".to_owned());
                lines.push(format!("{}: {}", p.label(), p.model));
                if !p.serial.is_empty() {
                    lines.push(format!("{}: {}", self.t(Key::Serial), p.serial));
                }
                lines.push(format!("{}: {}", self.t(Key::Version), p.version()));
                if !p.hardware_version.is_empty() {
                    lines.push(format!("{}: {}", self.t(Key::HardwareVersion), p.hardware_version));
                }
                lines.push(format!("{}: {}", self.t(Key::Address), p.host));
            }
        }
        lines.join("\n")
    }

    fn room_rows(&self, uuid: &str) -> Vec<Entry> {
        let t = |k| self.t(k);
        let Some(zone) = self.zone(uuid) else { return Vec::new() };
        let Some(extras) = self.extras(uuid) else { return Vec::new() };
        let has = |k: &str| extras.get(k).is_some();
        let flag = |k: &str| extras.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let switch = |label: Key, k: &str| {
            let body = serde_json::json!({ k: !flag(k) }).to_string();
            Entry::new(t(label), Action::RoomPatch { uuid: uuid.to_owned(), verb: "settings", body, back: false }).value(self.on_off(flag(k)))
        };
        let icon = zone.room_icon.strip_prefix("x-rincon-roomicon:").unwrap_or("");
        let icon_label = room_names(self.locale()).into_iter().find(|(k, _)| *k == icon).map(|(_, l)| l).unwrap_or("");
        // The speakers the room is made of, each opening its picture and
        // what it says of itself: a pair's halves left, then right.
        let mut halves: Vec<_> = self.state.households.iter().flat_map(|h| h.players.iter()).filter(|p| p.zone == uuid).collect();
        halves.sort_by(|a, b| a.role.cmp(&b.role));
        let mut rows: Vec<Entry> = halves
            .iter()
            .map(|p| {
                let title = if p.role.is_empty() { t(Key::About).to_owned() } else { format!("{} ({})", t(Key::About), p.role) };
                Entry::opens(title, Kind::AboutPlayer(p.uuid.clone())).with(Action::Open(Kind::AboutPlayer(p.uuid.clone()), p.label())).value(p.model.clone())
            })
            .collect();
        if rows.is_empty() {
            rows.push(Entry::opens(t(Key::About), Kind::AboutPlayer(uuid.to_owned())).with(Action::Open(Kind::AboutPlayer(uuid.to_owned()), zone.name.clone())).value(zone.model.clone()));
        }
        rows.extend([
            Entry::opens(format!("{} ({})", t(Key::RoomName), zone.name), Kind::RoomNames(uuid.to_owned())),
            Entry::opens(t(Key::RoomIcon), Kind::RoomIcons(uuid.to_owned())).value(icon_label),
            switch(if zone.paired { Key::StatusLights } else { Key::StatusLight }, "status_light"),
            Entry::opens(t(Key::MusicEq), Kind::RoomEq(uuid.to_owned())),
        ]);
        if has("line_in_level") {
            let name = extras.get("line_in_name").and_then(|v| v.as_str()).unwrap_or("");
            rows.push(Entry::new(format!("{} ({name})", t(Key::LineInName)), Action::RoomType(uuid.to_owned(), true)));
            let level = extras.get("line_in_level").and_then(|v| v.as_i64()).unwrap_or(0);
            rows.push(slide_row(t(Key::LineInLevel), Slide::Setting(uuid.to_owned(), "line_in_level"), strings::fill(t(Key::LevelN), &[("n", &level.to_string())])));
        }
        if has("autoplay_room") {
            let room = extras.get("autoplay_room").and_then(|v| v.as_str()).unwrap_or("");
            let name = self.zone(room).map(|z| z.name.clone()).unwrap_or_else(|| t(Key::AutoplayOff).to_owned());
            rows.push(Entry::opens(t(Key::AutoplayRoom), Kind::RoomChoice(uuid.to_owned(), RoomField::AutoplayRoom)).value(name));
            if !room.is_empty() {
                rows.push(switch(Key::AutoplayLinked, "autoplay_linked"));
                rows.push(switch(Key::AutoplayUseVolume, "autoplay_use_volume"));
                if flag("autoplay_use_volume") {
                    let volume = extras.get("autoplay_volume").and_then(|v| v.as_i64()).unwrap_or(0);
                    rows.push(slide_row(t(Key::AutoplayVolume), Slide::Setting(uuid.to_owned(), "autoplay_volume"), volume.to_string()));
                }
            }
        }
        if has("tv_autoplay") {
            rows.push(switch(Key::TvAutoplay, "tv_autoplay"));
            if flag("tv_autoplay") {
                rows.push(switch(Key::TvUngroup, "tv_autoplay_ungroup"));
            }
        }
        if has("ir_light") {
            rows.push(switch(Key::IrLight, "ir_light"));
        }
        if has("ir_repeater") {
            rows.push(switch(Key::IrRepeater, "ir_repeater"));
        }
        if zone.paired {
            rows.push(Entry::opens(t(Key::SeparatePair), Kind::RoomSeparateAsk(uuid.to_owned())));
        } else if zone.can_stereo_pair() {
            rows.push(Entry::opens(t(Key::CreatePair), Kind::RoomPair(uuid.to_owned())));
        }
        rows
    }

    /// Music Equalization: bass, treble, balance and loudness, then what the
    /// room's own speakers add (Sonora's EqWindow).
    fn eq_rows(&self, uuid: &str) -> Vec<Entry> {
        let t = |k| self.t(k);
        let Some(zone) = self.zone(uuid) else { return Vec::new() };
        if zone.fixed_output {
            return Vec::new();
        }
        let signed = |n: i64| if n > 0 { format!("+{n}") } else { n.to_string() };
        let choice = |label: Key, field: RoomField, value: String| Entry::opens(t(label), Kind::RoomChoice(uuid.to_owned(), field)).value(value);
        let slide = |label: Key, s: Slide, value: String| slide_row(t(label), s, value);
        let mut rows = vec![slide(Key::Bass, Slide::Tone(uuid.to_owned(), "bass"), signed(zone.bass as i64)), slide(Key::Treble, Slide::Tone(uuid.to_owned(), "treble"), signed(zone.treble as i64))];
        if zone.has_balance != Some(false) {
            rows.push(slide(Key::Balance, Slide::Tone(uuid.to_owned(), "balance"), balance_label(self, zone.balance)));
        }
        rows.push(Entry::new(t(Key::Loudness), Action::RoomPatch { uuid: uuid.to_owned(), verb: "tone", body: format!("{{\"loudness\":{}}}", !zone.loudness), back: false }).value(self.on_off(zone.loudness)));
        let extras = self.extras(uuid).cloned().unwrap_or_default();
        let eq = extras.get("eq").cloned().unwrap_or_default();
        let patch = |body: serde_json::Value| Action::RoomPatch { uuid: uuid.to_owned(), verb: "settings", body: body.to_string(), back: false };
        for (kind, key, label) in EQ_EXTRAS {
            let Some(value) = eq.get(key).and_then(|v| v.as_i64()) else { continue };
            match kind {
                'l' => rows.push(slide(label, Slide::Eq(uuid.to_owned(), key), if key == "AudioDelay" { value.to_string() } else { signed(value) })),
                's' => rows.push(Entry::new(t(label), patch(serde_json::json!({ "eq": { key: if value == 1 { 0 } else { 1 } } }))).value(self.on_off(value == 1))),
                _ => rows.push(choice(label, RoomField::Eq(key), eq_choices(key).into_iter().find(|(v, _)| *v == value).map(|(_, l)| eq_choice_label(self, l)).unwrap_or_default())),
            }
        }
        if extras.get("speech_level").is_some() && eq.get("DialogLevel").and_then(|v| v.as_i64()) == Some(1) {
            let level = extras.get("speech_level").and_then(|v| v.as_i64()).unwrap_or(1);
            rows.push(choice(Key::SpeechLevel, RoomField::SpeechLevel, t(SPEECH_LEVELS.iter().find(|(v, _)| *v == level).map_or(Key::LevelLow, |(_, k)| *k)).to_owned()));
        }
        if let Some(on) = extras.get("trueplay").and_then(|v| v.as_bool()) {
            rows.push(Entry::new(t(Key::Trueplay), patch(serde_json::json!({ "trueplay": !on }))).value(self.on_off(on)));
        }
        if let Some(locked) = extras.get("button_lock").and_then(|v| v.as_bool()) {
            rows.push(Entry::new(t(Key::TouchControls), patch(serde_json::json!({ "button_lock": !locked }))).value(self.on_off(!locked)));
        }
        rows.push(Entry::opens(t(Key::ResetAll), Kind::RoomResetAsk(uuid.to_owned())));
        rows
    }

    /// The values a room setting can take, the one it has checked.
    fn room_choices(&self, uuid: &str, field: &RoomField) -> Vec<Entry> {
        let Some(_) = self.zone(uuid) else { return Vec::new() };
        let extras = self.extras(uuid).cloned().unwrap_or_default();
        let int = |k: &str| extras.get(k).and_then(|v| v.as_i64());
        let set = |body: serde_json::Value| Action::RoomPatch { uuid: uuid.to_owned(), verb: "settings", body: body.to_string(), back: true };
        match field {
            RoomField::AutoplayRoom => {
                let now = extras.get("autoplay_room").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let mut rows = vec![Entry::new(self.t(Key::AutoplayOff), set(serde_json::json!({ "autoplay_room": "" }))).check(now.is_empty())];
                let mut rooms: Vec<&Zone> = self.state.zones.iter().filter(|z| z.uuid != LOCAL_UUID).collect();
                rooms.sort_by_key(|z| z.name.to_lowercase());
                rows.extend(rooms.into_iter().map(|z| Entry::new(z.name.clone(), set(serde_json::json!({ "autoplay_room": z.uuid }))).check(z.uuid == now)));
                rows
            }
            RoomField::SpeechLevel => {
                let max = extras.get("speech_max").and_then(|v| v.as_bool()).unwrap_or(false);
                SPEECH_LEVELS.iter().filter(|(v, _)| *v < 4 || max).map(|(v, k)| Entry::new(self.t(*k), set(serde_json::json!({ "speech_level": v }))).check(int("speech_level").unwrap_or(1) == *v)).collect()
            }
            RoomField::Eq(key) => {
                let now = extras.get("eq").and_then(|e| e.get(*key)).and_then(|v| v.as_i64());
                let choices = eq_choices(key);
                if !choices.is_empty() {
                    return choices.into_iter().map(|(v, l)| Entry::new(eq_choice_label(self, l), set(serde_json::json!({ "eq": { *key: v } }))).check(now == Some(v))).collect();
                }
                Vec::new()
            }
        }
    }

    /// Open Info & Options for a browsed item, or for what plays, and ask
    /// the backend and the service what they know of it.
    fn open_info(&mut self, item: Option<Item>) {
        let zone = self.browse_room();
        let info = match &item {
            Some(item) => {
                let browsing = match self.stack.iter().rev().find_map(|s| match s {
                    Screen::List(l) => match &l.kind {
                        Kind::Service { sid, .. } => Some(*sid),
                        Kind::SearchResults { sid, .. } => *sid,
                        _ => None,
                    },
                    _ => None,
                }) {
                    Some(sid) => Some(sid),
                    None => None,
                };
                Info::of_item(item, browsing)
            }
            None => match self.controlled() {
                Some(z) => Info::of_transport(&z.transport),
                None => return,
            },
        };
        let z = encode(&zone);
        let mut asks: Vec<(InfoPart, String)> = vec![(InfoPart::Favorites, format!("/api/favorites?zone={z}"))];
        if info.sid == 254 {
            asks.push((InfoPart::Radio, format!("/api/radio?zone={z}")));
        }
        if !info.provider_id.is_empty() && info.sid != 0 {
            asks.push((InfoPart::Extended, format!("/api/services/{}/extended?item={}&zone={z}", info.sid, encode(&info.provider_id))));
            asks.push((InfoPart::Meta, format!("/api/services/{}/item?item={}&zone={z}", info.sid, encode(&info.provider_id))));
        }
        if item.is_none() {
            asks.push((InfoPart::ItemMetadata, format!("/api/zones/{z}/item-metadata")));
        }
        let mut info = info;
        info.waiting = asks.len();
        self.info = Some(info);
        for (part, path) in asks {
            self.info_get(part, path);
        }
        let title = self.t(Key::InfoOptions).to_owned();
        self.push(Kind::Info, title, None);
        if let Some(Screen::List(l)) = self.stack.last_mut() {
            l.loading = true;
        }
    }

    fn info_get(&mut self, part: InfoPart, path: String) {
        let token = self.next_id;
        self.next_id += 1;
        self.info_tokens.insert(token, part);
        self.requests.push(Request::Get { token, path });
    }

    fn info_reply(&mut self, part: InfoPart, result: Result<String, String>) {
        let value: serde_json::Value = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
        match part {
            InfoPart::StartRadio => {
                let uri = value.get("uri").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                if uri.is_empty() {
                    return self.show_toast(self.t(Key::ActionFailed).to_owned());
                }
                let info = self.info.as_ref();
                let title = info.and_then(|i| i.extended.pointer("/related_play/title")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let kind = info.and_then(|i| i.extended.pointer("/related_play/item_type")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let metadata = value.get("metadata").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let item = Item { uri, metadata, title, kind, ..Default::default() };
                self.post_source(&item, "");
                return;
            }
            InfoPart::Text => {
                self.info_text = Some(value.get("text").and_then(|v| v.as_str()).unwrap_or("").to_owned());
                self.dirty = true;
                return;
            }
            _ => {}
        }
        let zone = encode(&self.browse_room());
        let Some(info) = &mut self.info else { return };
        info.waiting = info.waiting.saturating_sub(1);
        let mut late = Vec::new();
        match part {
            InfoPart::Favorites => info.favorites = Some(serde_json::from_value::<model::Page>(value).unwrap_or_default().items),
            InfoPart::Radio => info.radio = Some(serde_json::from_value::<model::Page>(value).unwrap_or_default().items),
            InfoPart::Extended => merge(&mut info.extended, value),
            InfoPart::Meta => info.meta = value,
            InfoPart::ItemMetadata => {
                // What plays names its id only here: the service is asked
                // about it then.
                let id = value.get("item_id").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                merge(&mut info.extended, value);
                if !id.is_empty() && info.provider_id.is_empty() && info.sid != 0 {
                    info.provider_id = id.clone();
                    late.push((InfoPart::Extended, format!("/api/services/{}/extended?item={}&zone={zone}", info.sid, encode(&id))));
                    late.push((InfoPart::Meta, format!("/api/services/{}/item?item={}&zone={zone}", info.sid, encode(&id))));
                    info.waiting += 2;
                }
            }
            InfoPart::StartRadio | InfoPart::Text => {}
        }
        let settled = info.waiting == 0;
        for (part, path) in late {
            self.info_get(part, path);
        }
        if settled {
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if l.kind == Kind::Info {
                        l.loading = false;
                    }
                }
            }
        }
        self.refresh(|_| false);
    }

    fn info_prose(&self) -> String {
        let Some(info) = &self.info else { return String::new() };
        info.lines()
            .into_iter()
            .map(|(line, value)| {
                let key = match line {
                    Line::Station => Key::InfoStation,
                    Line::Song => Key::InfoSong,
                    Line::Artist => Key::InfoArtist,
                    Line::Album => Key::InfoAlbum,
                    Line::Book => Key::InfoBook,
                    Line::Author => Key::InfoAuthor,
                    Line::Episode => Key::InfoEpisode,
                    Line::Podcast => Key::InfoPodcast,
                };
                format!("{}: {value}", self.t(key))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The rows, once every answer is in (Sonora draws them together).
    fn info_entries(&self) -> Vec<Entry> {
        let t = |key| self.t(key);
        let Some(info) = &self.info else { return Vec::new() };
        if info.waiting > 0 {
            return Vec::new();
        }
        let kind = info.kind();
        let episode = info.episode();
        let favorite = match info.favorite() {
            Some(f) => Entry::new(t(Key::RemoveFavorite), Action::InfoDo(InfoAct::RemoveFavorite(f.id.clone()))),
            None => {
                let key = if info.station {
                    Key::AddStationFavorite
                } else if kind == "album" {
                    Key::AddAlbumFavorite
                } else if kind == "audiobook" {
                    Key::AddBookFavorite
                } else if episode {
                    Key::AddEpisodeFavorite
                } else {
                    Key::AddSongFavorite
                };
                Entry::new(t(key), Action::InfoDo(InfoAct::AddFavorite))
            }
        };
        let open = |label: String, id: &str| Entry::opens(label.clone(), Kind::Service { sid: info.sid, item: id.to_owned() });
        if info.station {
            let mut rows = Vec::new();
            if info.sid == 254 {
                rows.push(match info.my_station() {
                    Some(s) => Entry::new(t(Key::RemoveMyStations), Action::InfoDo(InfoAct::RemoveMyStation(s.id.clone()))),
                    None => Entry::new(t(Key::AddMyStations), Action::InfoDo(InfoAct::AddMyStation)),
                });
            }
            rows.push(favorite);
            return rows;
        }
        let ext = &info.extended;
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let not_whole = !matches!(kind.as_str(), "album" | "artist" | "playlist");
        let related_play = ext.get("related_play").filter(|v| !v.is_null() && !text(v, "id").is_empty()).is_some() && not_whole;
        let menu = info.menu_rows();
        let mut rows = Vec::new();
        if related_play && !menu.iter().any(|(i, _)| i == "RelatedPlay") {
            rows.push(Entry::new(t(Key::StartRadio), Action::InfoDo(InfoAct::StartRadio)));
        }
        for (item, label) in menu {
            if item == "RelatedPlay" {
                rows.push(Entry::new(label, Action::InfoDo(InfoAct::StartRadio)));
            } else if info.item.is_some() || !info.provider_id.is_empty() {
                rows.push(Entry::new(label.clone(), Action::InfoDo(InfoAct::ServiceFavorite(item.starts_with("Add"), label))));
            }
        }
        for r in ext.get("related").and_then(|v| v.as_array()).into_iter().flatten() {
            let (label, id) = (text(r, "label"), text(r, "id"));
            if !label.is_empty() && !id.is_empty() {
                rows.push(open(label, &id));
            }
        }
        let text_label = text(ext, "text_label");
        if !text(ext, "text").is_empty() && !text_label.is_empty() {
            let kind = if text(ext, "text_type").is_empty() { "DESCRIPTION".to_owned() } else { text(ext, "text_type") };
            rows.push(Entry::opens(text_label, Kind::InfoText { sid: info.sid, item: text(ext, "text"), kind }));
        }
        let meta = &info.meta;
        if kind == "album" {
            if let Some(item) = &info.item {
                rows.push(open(t(Key::ViewAllSongs).to_owned(), &item.id));
            }
            if !text(meta, "artist_id").is_empty() {
                rows.push(open(t(Key::ArtistInfo).to_owned(), &text(meta, "artist_id")));
            }
        } else if episode {
            if !text(meta, "podcast_id").is_empty() {
                rows.push(open(t(Key::PodcastInfo).to_owned(), &text(meta, "podcast_id")));
            }
        } else {
            if !text(meta, "album_id").is_empty() {
                rows.push(open(t(Key::AlbumInfo).to_owned(), &text(meta, "album_id")));
            }
            if !text(meta, "artist_id").is_empty() {
                rows.push(open(t(Key::ArtistInfo).to_owned(), &text(meta, "artist_id")));
            }
        }
        // A service's own actions; one that would open a web page is not
        // offered, as the controller has no browser.
        for l in ext.get("links").and_then(|v| v.as_array()).into_iter().flatten() {
            let label = text(l, "label");
            if !label.is_empty() && text(l, "type") != "openUrl" {
                rows.push(Entry::new(label, Action::InfoDo(InfoAct::Link { url: text(l, "url"), success: text(l, "success"), failure: text(l, "failure") })));
            }
        }
        rows.push(favorite);
        let playlist_uri = match &info.item {
            Some(item) => item.uri.clone(),
            None => info.track_uri.clone(),
        };
        if kind != "audiobook" && !playlist_uri.is_empty() {
            let key = if kind == "album" { Key::AddAlbumPlaylist } else if episode { Key::AddEpisodePlaylist } else { Key::AddSongPlaylist };
            rows.push(Entry::opens(t(key), Kind::PlaylistPick));
        }
        rows
    }

    fn info_do(&mut self, act: InfoAct) {
        let Some(info) = self.info.clone() else { return };
        let zone = self.browse_room();
        let name = if !info.container_title.is_empty() && info.item.is_none() && info.station { info.container_title.clone() } else { info.title.clone() };
        match act {
            InfoAct::AddFavorite => {
                match &info.item {
                    Some(item) => self.post(
                        "/api/favorites/add".to_owned(),
                        format!("{{\"zone\":{},\"uri\":{},\"metadata\":{},\"title\":{},\"art\":{},\"description\":\"\"}}", json_string(&zone), json_string(&item.uri), json_string(&item.metadata), json_string(&item.title), json_string(&item.art)),
                    ),
                    None => self.zone_post("favorite", String::new()),
                }
                self.show_toast(strings::fill(self.t(Key::AddedFavorite), &[("title", &name)]));
            }
            InfoAct::RemoveFavorite(id) => {
                let title = info.favorite().map(|f| f.title.clone()).unwrap_or(name);
                self.post("/api/favorites/remove".to_owned(), format!("{{\"zone\":{},\"id\":{}}}", json_string(&zone), json_string(&id)));
                self.show_toast(strings::fill(self.t(Key::RemovedFavorite), &[("title", &title)]));
            }
            InfoAct::AddMyStation => {
                self.post("/api/radio".to_owned(), format!("{{\"zone\":{},\"url\":{},\"title\":{},\"kind\":\"stations\"}}", json_string(&zone), json_string(&info.uri), json_string(&name)));
                self.show_toast(strings::fill(self.t(Key::AddedMine), &[("title", &name)]));
            }
            InfoAct::RemoveMyStation(id) => {
                self.post("/api/radio/remove".to_owned(), format!("{{\"zone\":{},\"id\":{}}}", json_string(&zone), json_string(&id)));
                self.show_toast(strings::fill(self.t(Key::RemovedMine), &[("title", &name)]));
            }
            InfoAct::StartRadio => {
                let id = info.extended.pointer("/related_play/id").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                if id.is_empty() || info.sid == 0 {
                    return;
                }
                self.info_get(InfoPart::StartRadio, format!("/api/services/{}/item?item={}&zone={}", info.sid, encode(&id), encode(&zone)));
            }
            InfoAct::ServiceFavorite(on, label) => {
                let target = info.item.as_ref().map(|i| i.id.clone()).unwrap_or(info.provider_id.clone());
                self.post(format!("/api/services/{}/favorite", info.sid), format!("{{\"item\":{},\"favorite\":{on},\"zone\":{}}}", json_string(&target), json_string(&zone)));
                self.show_toast(label);
            }
            InfoAct::Link { url, success, .. } => {
                self.post(format!("/api/services/{}/action", info.sid), format!("{{\"zone\":{},\"url\":{}}}", json_string(&zone), json_string(&url)));
                self.show_toast(if success.is_empty() { self.t(Key::ActionDone).to_owned() } else { success });
            }
        }
        // The page's own rows follow what was done once the lists are read
        // again.
        let z = encode(&zone);
        if let Some(i) = &mut self.info {
            i.waiting += 1 + usize::from(i.sid == 254);
        }
        self.info_get(InfoPart::Favorites, format!("/api/favorites?zone={z}"));
        if info.sid == 254 {
            self.info_get(InfoPart::Radio, format!("/api/radio?zone={z}"));
        }
    }

    /// The rows of the alarm editor's pages.
    fn alarm_entries(&self, kind: &Kind) -> Vec<Entry> {
        let t = |key| self.t(key);
        let Some(form) = &self.alarm_form else { return Vec::new() };
        let length = |hhmm: &str| {
            let m = alarm::minutes(hhmm);
            if m < 60 {
                strings::fill(t(Key::LengthMinutes), &[("count", &m.to_string())])
            } else {
                let h = m / 60;
                strings::fill(t(if h == 1 { Key::LengthHoursOne } else { Key::LengthHoursOther }), &[("count", &h.to_string())])
            }
        };
        match kind {
            Kind::AlarmEdit => {
                let room = self.zone(&form.room).map(|z| z.name.clone()).unwrap_or_default();
                let music = if !form.scene.is_empty() {
                    form.music_title.clone()
                } else if form.program_uri == alarm::CHIME || form.music_title.is_empty() {
                    t(Key::Chime).to_owned()
                } else {
                    form.music_title.clone()
                };
                let mut rows = vec![
                    Entry::new(t(Key::AlarmToggle), Action::AlarmSet(AlarmChange::Enabled)).value(self.on_off(form.enabled)),
                    Entry::opens(format!("{} ({})", t(Key::AlarmTime), form.time), Kind::AlarmHour),
                    Entry::opens(t(Key::AlarmRoom), Kind::AlarmRoom).value(room),
                    Entry::opens(format!("{} ({music})", t(Key::AlarmMusic)), Kind::AlarmMusic),
                    Entry { mark: crate::drum::Mark::Opens, ..Entry::new(format!("{} ({})", t(Key::AlarmFrequency), self.when_label(form)), Action::AlarmFrequency) },
                    slide_row(t(Key::AlarmVolume), Slide::AlarmVolume, form.volume.to_string()),
                    Entry::opens(t(Key::Advanced), Kind::AlarmAdvanced),
                    Entry::new(t(Key::AlarmSave), Action::AlarmSave),
                ];
                if form.id.is_some() {
                    rows.push(Entry::opens(t(Key::AlarmDeleteTitle), Kind::AlarmDelete));
                }
                rows
            }
            Kind::AlarmAdvanced => vec![
                Entry::opens(t(Key::AlarmDuration), Kind::AlarmLength).value(if form.no_limit { t(Key::NoLimit).to_owned() } else { length(&form.duration) }),
                Entry::new(t(Key::IncludeGrouped), Action::AlarmSet(AlarmChange::Linked)).value(self.on_off(form.linked)),
                Entry::new(t(Key::ShowClock), Action::AlarmSet(AlarmChange::ShowClock)).value(self.on_off(form.show_clock)),
                Entry::new(t(Key::AlarmShuffle), Action::AlarmSet(AlarmChange::Shuffle)).value(self.on_off(form.shuffle)),
            ],
            Kind::AlarmRoom => {
                let mut zones = self.household_zones();
                zones.sort_by(|a, b| a.name.cmp(&b.name));
                zones.into_iter().map(|z| Entry::new(z.name.clone(), Action::AlarmSet(AlarmChange::Room(z.uuid.clone()))).check(z.uuid == form.room)).collect()
            }
            Kind::AlarmFrequency => {
                let (once, days) = self.alarm_draft.clone().unwrap_or((form.once, form.days.clone()));
                let day_keys = [Key::DayLong0, Key::DayLong1, Key::DayLong2, Key::DayLong3, Key::DayLong4, Key::DayLong5, Key::DayLong6];
                std::iter::once(Entry::new(t(Key::AlarmOnce), Action::AlarmSet(AlarmChange::Once)).check(once))
                    .chain((0..7u8).map(|d| Entry::new(t(day_keys[d as usize]), Action::AlarmSet(AlarmChange::Day(d))).check(!once && days.contains(&d))))
                    .chain(std::iter::once(Entry::new(t(Key::Done), Action::AlarmFrequencyDone)))
                    .collect()
            }
            Kind::AlarmHour => {
                let (h, _) = form.hour_minute();
                (0..24).map(|i| Entry::new(format!("{i:02}"), Action::AlarmSet(AlarmChange::Hour(i))).check(i == h)).collect()
            }
            Kind::AlarmMinute => {
                let (_, m) = form.hour_minute();
                (0..60).map(|i| Entry::new(format!("{i:02}"), Action::AlarmSet(AlarmChange::Minute(i))).check(i == m)).collect()
            }
            Kind::AlarmLength => {
                let mut lengths: Vec<String> = alarm::LENGTHS.iter().map(|s| (*s).to_owned()).collect();
                if !lengths.contains(&form.duration) {
                    lengths.push(form.duration.clone());
                    lengths.sort();
                }
                lengths
                    .into_iter()
                    .map(|l| Entry::new(length(&l), Action::AlarmSet(AlarmChange::Length(Some(l.clone())))).check(!form.no_limit && l == form.duration))
                    .chain(std::iter::once(Entry::new(t(Key::NoLimit), Action::AlarmSet(AlarmChange::Length(None))).check(form.no_limit)))
                    .collect()
            }
            // The chime, then everything the room's system can play.
            Kind::AlarmMusic => {
                let chime = Item { title: t(Key::Chime).to_owned(), uri: alarm::CHIME.to_owned(), ..Default::default() };
                vec![
                    Entry::new(t(Key::Chime), Action::Item(Box::new(chime), None)),
                    Entry::opens(t(Key::MusicLibraryShort), Kind::LibraryRoot),
                    Entry::opens(t(Key::Sources), Kind::Services),
                    Entry::opens(t(Key::Playlists), Kind::Playlists),
                ]
            }
            Kind::AlarmUseMusic => vec![Entry::new(t(Key::No), Action::Cancel), Entry::new(t(Key::NoRoomsYes), Action::AlarmUseMusic)],
            Kind::AlarmDelete => vec![Entry::new(t(Key::Cancel), Action::Cancel), Entry::new(t(Key::DeleteAction), Action::AlarmDelete)],
            Kind::AlarmLeave => vec![Entry::new(t(Key::AlarmSave), Action::AlarmSave), Entry::new(t(Key::AlarmDiscard), Action::AlarmDiscard)],
            _ => Vec::new(),
        }
    }

    fn alarm_set(&mut self, change: AlarmChange) {
        if let AlarmChange::Day(d) = change {
            if let Some((once, days)) = &mut self.alarm_draft {
                *once = false;
                if let Some(i) = days.iter().position(|x| *x == d) {
                    days.remove(i);
                } else {
                    days.push(d);
                }
            }
            return self.refresh(|_| false);
        }
        if change == AlarmChange::Once {
            if let Some((once, days)) = &mut self.alarm_draft {
                *once = !*once;
                if *once {
                    days.clear();
                }
            }
            return self.refresh(|_| false);
        }
        let Some(form) = &mut self.alarm_form else { return };
        let mut back = 0;
        match change {
            AlarmChange::Enabled => form.enabled = !form.enabled,
            AlarmChange::Linked => form.linked = !form.linked,
            AlarmChange::Shuffle => form.shuffle = !form.shuffle,
            AlarmChange::ShowClock => form.show_clock = !form.show_clock,
            AlarmChange::Room(uuid) => {
                form.room = uuid;
                back = 1;
            }
            AlarmChange::Hour(h) => {
                let (_, m) = form.hour_minute();
                form.time = format!("{h:02}:{m:02}");
                let title = self.t(Key::AlarmTimeTitle).to_owned();
                self.alarm_changed = true;
                return self.push(Kind::AlarmMinute, title, None);
            }
            AlarmChange::Minute(m) => {
                let (h, _) = form.hour_minute();
                form.time = format!("{h:02}:{m:02}");
                back = 2;
            }
            AlarmChange::Volume(v) => {
                form.volume = v;
                back = 0;
            }
            AlarmChange::Length(length) => {
                match length {
                    Some(l) => {
                        form.no_limit = false;
                        form.duration = l;
                    }
                    None => form.no_limit = true,
                }
                back = 1;
            }
            AlarmChange::Day(_) | AlarmChange::Once => {}
        }
        for _ in 0..back {
            self.pop();
        }
        self.alarm_touched();
    }

    /// The alarm was changed: its pages and its header say so.
    fn alarm_touched(&mut self) {
        self.alarm_changed = true;
        if let Some(form) = &self.alarm_form {
            let title = self.alarm_title(form);
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if l.kind == Kind::AlarmEdit {
                        l.title = title.clone();
                    }
                }
            }
        }
        self.refresh(|_| false);
    }

    /// Leave the alarm editor and read the alarms again.
    fn close_alarm(&mut self) {
        if let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.kind == Kind::AlarmEdit)) {
            self.stack.truncate(at);
        }
        self.alarm_form = None;
        self.alarm_changed = false;
        self.alarm_draft = None;
        self.refresh(|k| *k == Kind::Alarms);
    }

    fn picking_alarm_music(&self) -> bool {
        self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::AlarmMusic))
    }

    fn top_title(&self) -> String {
        match self.top() {
            Screen::List(l) => l.title.clone(),
            _ => String::new(),
        }
    }

    fn alarm_title(&self, form: &Form) -> String {
        strings::fill(self.t(Key::AlarmHeader), &[("time", &form.time)])
    }

    /// Once, Daily, or the days it sounds on, Sunday first.
    fn when_label(&self, form: &Form) -> String {
        match form.recurrence().as_str() {
            "ONCE" => self.t(Key::AlarmOnce).to_owned(),
            "DAILY" => self.t(Key::AlarmDailyShort).to_owned(),
            _ => self.days_label(&form.days),
        }
    }

    fn days_label(&self, days: &[u8]) -> String {
        let keys = [Key::DayShort0, Key::DayShort1, Key::DayShort2, Key::DayShort3, Key::DayShort4, Key::DayShort5, Key::DayShort6];
        (0..7u8).filter(|d| days.contains(d)).map(|d| self.t(keys[d as usize])).collect::<Vec<_>>().join(", ")
    }

    /// A search category's name: Sonora's own word for it where it has
    /// one, else the service's.
    fn category_label(&self, id: &str, title: &str, custom: bool) -> String {
        if custom && !title.is_empty() {
            return title.to_owned();
        }
        let key = match id.to_lowercase().as_str() {
            "albums" => Some(Key::CatAlbums),
            "artists" => Some(Key::CatArtists),
            "audiobooks" => Some(Key::CatAudiobooks),
            "episodes" => Some(Key::CatEpisodes),
            "genres" => Some(Key::CatGenres),
            "hosts" => Some(Key::CatHosts),
            "people" => Some(Key::CatPeople),
            "playlists" => Some(Key::CatPlaylists),
            "podcasts" => Some(Key::CatPodcasts),
            "shows" => Some(Key::CatShows),
            "stations" => Some(Key::CatStations),
            "tracks" => Some(Key::CatTracks),
            _ => None,
        };
        match key {
            Some(key) => self.t(key).to_owned(),
            None if !title.is_empty() => title.to_owned(),
            None => id.to_owned(),
        }
    }

    /// Turn the list in view to the row titled `title`, for scripted runs.
    /// False when the list has no such row.
    /// The titles of the rows on screen, for a scripted run that misses one.
    pub fn row_titles(&self) -> Vec<String> {
        match self.stack.last() {
            Some(Screen::List(list)) => std::iter::once(format!("{:?} ({} households)", list.kind, self.state.households.len())).chain(list.entries.iter().map(|e| e.title.clone())).collect(),
            _ => vec![format!("{} screens, no list on top", self.stack.len())],
        }
    }

    /// The household has been heard from at least once.
    pub fn has_state(&self) -> bool {
        self.have_state
    }

    pub fn focus_named(&mut self, title: &str) -> bool {
        let Some(Screen::List(list)) = self.stack.last_mut() else { return false };
        let Some(at) = list.entries.iter().position(|e| e.title == title) else { return false };
        let len = list.entries.len();
        list.drum.glide(at, len);
        self.dirty = true;
        true
    }

    /// Take the room of this name in hand and open its Now Playing, as a
    /// press on its row would, once the household is known. Returns its id.
    pub fn choose_room_named(&mut self, name: &str) -> Option<String> {
        let uuid = self.state.zones.iter().find(|z| z.name == name && z.is_coordinator)?.uuid.clone();
        self.set_room(uuid.clone());
        self.stack.truncate(1);
        self.stack.push(Screen::Now);
        self.dirty = true;
        Some(uuid)
    }

    /// Whether an alarm brings the clock up here when it sounds.
    fn shows_clock(&self, id: &str) -> bool {
        let own = alarm::own_id(id);
        !self.settings.alarm_clock_off.iter().any(|x| x == own)
    }

    fn set_shows_clock(&mut self, id: &str, on: bool) {
        let own = alarm::own_id(id).to_owned();
        let off = &mut self.settings.alarm_clock_off;
        let before = off.clone();
        off.retain(|x| *x != own);
        if !on {
            off.push(own);
        }
        if *off != before {
            self.settings_dirty = true;
        }
    }

    /// When an alarm set to show the clock here begins to sound, the clock
    /// comes up, in the room it sounds in, on a screen that is lit.
    fn watch_alarms(&mut self) {
        let sounding = self
            .state
            .households
            .iter()
            .flat_map(|h| h.zone_uuids.iter())
            .filter_map(|u| self.zone(u))
            .find(|z| z.is_coordinator && z.transport.alarm_running)
            .map(|z| (z.uuid.clone(), z.transport.alarm_id.clone()));
        let key = sounding.as_ref().map(|(room, id)| format!("{room}|{id}")).unwrap_or_default();
        if let Some((room, id)) = sounding {
            if key != self.rang && self.shows_clock(&id) {
                if self.room != room {
                    self.set_room(room);
                }
                if !matches!(self.top(), Screen::Clock) {
                    self.stack.push(Screen::Clock);
                }
                self.host_actions.push(HostAction::Wake);
                self.dirty = true;
            }
        }
        self.rang = key;
    }

    fn set_room(&mut self, uuid: String) {
        if uuid != LOCAL_UUID {
            self.last_speaker = uuid.clone();
        }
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
        if let Kind::AboutPlayer(uuid) = &list.kind {
            let token = self.next_id;
            self.next_id += 1;
            self.details_tokens.insert(token, uuid.clone());
            self.requests.push(Request::Get { token, path: format!("/api/players/{}/details", encode(uuid)) });
        }
        if let Kind::RoomSetup(uuid) = &list.kind {
            let uuid = uuid.clone();
            if self.room_extras.as_ref().is_none_or(|(u, _)| *u != uuid) {
                self.room_extras = None;
            }
            self.room_get(&uuid);
            list.loading = self.room_extras.is_none();
        }
        if let Kind::ServiceLink(household, sid, account, again) = &list.kind {
            let service = self.service(household, *sid, account, *again).cloned().unwrap_or_default();
            let text = |k: &str| service.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
            let zone = self.state.households.iter().find(|h| h.id == *household).and_then(|h| h.zone_uuids.iter().find(|u| self.zone(u).is_some()).cloned()).unwrap_or_default();
            self.link = Some(Link { household: household.clone(), sid: *sid, account: account.clone(), again: *again, name: text("name"), auth: text("auth"), zone, state: LinkState::Idle, poll_in: 0.0 });
            list.entries = self.static_entries(&list);
        }
        if matches!(list.kind, Kind::SearchAll(_)) {
            self.all_found.clear();
            self.all_tokens.clear();
            let zone = encode(&self.browse_room());
            let token = self.next_id;
            self.next_id += 1;
            self.all_tokens.insert(token, None);
            self.requests.push(Request::Get { token, path: format!("/api/services?zone={zone}") });
            list.loading = true;
        }
        if list.kind == Kind::SaveQueueOver {
            list.loading = true;
            self.save_over.clear();
            let zone = encode(&self.browse_room());
            let token = self.next_id;
            self.next_id += 1;
            self.save_over_token = Some(token);
            self.requests.push(Request::Get { token, path: format!("/api/playlists?zone={zone}") });
        }
        if let Kind::SceneMusic(g) = list.kind {
            list.loading = true;
            self.scene_music_get(g);
        }
        if let Kind::SysTime(household) = &list.kind {
            let household = household.clone();
            list.loading = !self.sys_time.contains_key(&household);
            if let Some(zone) = self.household_zone(&household) {
                let token = self.next_id;
                self.next_id += 1;
                self.time_tokens.insert(token, household);
                self.requests.push(Request::Get { token, path: format!("/api/time?zone={}", encode(&zone)) });
            }
        }
        if let Kind::Library(household) = &list.kind {
            let household = household.clone();
            list.loading = !self.library.contains_key(&household);
            self.library_read(&household);
        }
        if list.kind == Kind::Updates {
            self.ask_speaker_updates(false);
        }
        if list.kind == Kind::AlarmsTimers {
            if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                let token = self.next_id;
                self.next_id += 1;
                self.sleep_token = Some(token);
                self.requests.push(Request::Get { token, path: format!("/api/zones/{}/sleep", encode(&uuid)) });
            }
        }
        if let Kind::InfoText { sid, item, kind } = &list.kind {
            self.info_text = None;
            let zone = encode(&self.browse_room());
            let path = format!("/api/services/{sid}/text?item={}&type={}&zone={zone}", encode(item), encode(kind));
            self.info_get(InfoPart::Text, path);
        }
        if list.kind == Kind::Styles {
            // At the kind of the style kept.
            list.drum.jump(style_group(&style::ALL[self.settings.style % style::ALL.len()]) as usize);
        }
        if matches!(list.kind, Kind::StyleGroup(_) | Kind::Languages | Kind::TimeZones | Kind::AlarmRoom | Kind::AlarmHour | Kind::AlarmMinute | Kind::AlarmLength | Kind::RoomChoice(..) | Kind::RoomNames(_) | Kind::RoomIcons(_) | Kind::SysZones(_) | Kind::SysDateFormat(_) | Kind::SysTimeFormat(_) | Kind::SysHour(_) | Kind::SysMinute(..) | Kind::SysYear(_) | Kind::SysMonth(..) | Kind::SysDay(..) | Kind::IndexTimes(_) | Kind::Compilations(_) | Kind::SceneSystem(_) | Kind::SceneMusicKind(_) | Kind::SceneMusic(_) | Kind::SceneSource(_) | Kind::SceneMode(_) | Kind::SceneDelay(_) | Kind::SceneSleep(_)) {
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
        // Held, the power key asks whether to turn off or restart, over
        // whatever is in front.
        if input == Input::PowerHeld {
            if !matches!(self.top(), Screen::List(l) if l.kind == Kind::PowerMenu) {
                if self.scene_form.is_some() {
                    self.scene_close();
                }
                let title = self.device.name.to_owned();
                self.push(Kind::PowerMenu, title, None);
            }
            return;
        }
        // The game has every key but the power key while it is in front.
        if matches!(self.top(), Screen::Game) && input != Input::Power {
            return self.doom_input(input);
        }
        // Under a question or the keyboard, the volume keys stay the game's.
        if self.doom_running() && matches!(input, Input::VolumeUp | Input::VolumeDown) {
            return self.doom_input(input);
        }
        // A key let go after the game gave up the keys means nothing.
        if matches!(input, Input::Pad(..)) {
            return;
        }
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
        if matches!(self.top(), Screen::Slider(_)) {
            return self.slider_input(input);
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
                Outcome::Leave => {
                    if matches!(self.top(), Screen::Entry(e) if e.purpose == Purpose::DoomName) {
                        self.doom_named(None);
                    }
                    self.pop()
                }
                Outcome::Done => {
                    let Some(Screen::Entry(entry)) = self.stack.pop() else { return };
                    if entry.purpose == Purpose::DoomName {
                        return self.doom_named(Some(entry.text.trim()));
                    }
                    if entry.purpose == Purpose::Search {
                        let term = entry.text.trim().to_owned();
                        if self.search_all {
                            self.stack.push(Screen::Entry(entry));
                            if !term.is_empty() {
                                let title = self.t(Key::SearchAll).to_owned();
                                self.push(Kind::SearchAll(term), title, None);
                            }
                            return;
                        }
                        match self.search_target.clone() {
                            Some((sid, category)) if !term.is_empty() => {
                                // The keyboard stays under the results, so
                                // Back returns to the words. The page is the
                                // service's search, as CR300 heads it.
                                self.stack.push(Screen::Entry(entry));
                                let service = sid.and_then(|sid| {
                                    self.stack.iter().find_map(|s| match s {
                                        Screen::List(l) if matches!(&l.kind, Kind::Service { sid: id, item } if *id == sid && item == "root") => Some(l.title.clone()),
                                        _ => None,
                                    })
                                });
                                let title = match service {
                                    Some(name) => strings::fill(self.t(Key::SearchService), &[("service", &name)]),
                                    None => term.clone(),
                                };
                                self.push(Kind::SearchResults { sid, category, term: term.clone() }, title, None);
                            }
                            _ => self.stack.push(Screen::Entry(entry)),
                        }
                        return;
                    }
                    if matches!(entry.purpose, Purpose::SharePath | Purpose::ShareUser | Purpose::SharePass) {
                        let text = entry.text.trim().to_owned();
                        if entry.purpose == Purpose::SharePath && text.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        self.share_draft.1.push(text);
                        match entry.purpose {
                            Purpose::SharePath => self.open_share_field(Purpose::ShareUser),
                            Purpose::ShareUser => self.open_share_field(Purpose::SharePass),
                            _ => {
                                // The fields' pages go, and the share is added; the page
                                // that says so comes up over the way it was asked for.
                                while matches!(self.top(), Screen::Entry(_)) {
                                    self.stack.pop();
                                }
                                let (household, fields) = std::mem::take(&mut self.share_draft);
                                let body = format!("\"add_path\":{},\"add_username\":{},\"add_password\":{}", json_string(&fields[0]), json_string(&fields[1]), json_string(&fields[2]));
                                self.act(Action::LibraryPatch { household: household.clone(), body, back: 1 }, Kind::Rooms, false);
                                let title = self.t(Key::AddShare).to_owned();
                                self.push(Kind::ShareAdded(household), title, None);
                            }
                        }
                        return;
                    }
                    if matches!(entry.purpose, Purpose::RoomName | Purpose::LineInName) {
                        let name = entry.text.trim().to_owned();
                        if name.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        let Some(uuid) = self.entry_room.take() else { return };
                        let key = if entry.purpose == Purpose::RoomName { "name" } else { "line_in_name" };
                        let body = serde_json::json!({ key: name }).to_string();
                        self.act(Action::RoomPatch { uuid, verb: "settings", body, back: false }, Kind::Rooms, false);
                        return;
                    }
                    if entry.purpose == Purpose::SceneName {
                        self.scene_named(entry.text.trim());
                        return;
                    }
                    if entry.purpose == Purpose::QueueName {
                        let title = entry.text.trim().to_owned();
                        if title.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                        } else if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                            self.post(format!("/api/queue/{}/save", encode(&uuid)), format!("{{\"title\":{}}}", json_string(&title)));
                            self.show_toast(strings::fill(self.t(Key::QueueSaved), &[("title", &title)]));
                        }
                        return;
                    }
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
            Input::Home => {
                if self.scene_form.is_some() {
                    self.scene_close();
                }
                // Home from under a game leaves it.
                if self.doom_running() {
                    self.doom_leave_now();
                }
                return self.stack.truncate(1);
            }
            Input::Back if matches!(self.top(), Screen::List(l) if l.kind == Kind::SceneEdit) => {
                // Out of the editor without saving; a test still on ends.
                self.scene_close();
                return self.pop();
            }
            Input::Back if matches!(self.top(), Screen::List(l) if l.kind == Kind::AlarmEdit) => {
                // Out of an alarm that was changed, only once asked.
                if self.alarm_changed {
                    let title = self.top_title();
                    return self.push(Kind::AlarmLeave, title, None);
                }
                return self.close_alarm();
            }
            Input::Back if matches!(self.top(), Screen::List(l) if l.kind == Kind::DoomLeave) => return self.doom_leave(false),
            Input::Back => return self.pop(),
            Input::Power => return,
            _ => {}
        }
        if matches!(self.top(), Screen::Clock) {
            // A press puts off a sounding alarm, or else leaves the clock.
            if matches!(input, Input::Select | Input::Menu) {
                match self.controlled().filter(|z| z.transport.alarm_running).map(|z| z.uuid.clone()) {
                    Some(uuid) => self.post(format!("/api/zones/{}/alarm/snooze", encode(&uuid)), "{\"duration\":\"0:09:00\"}".to_owned()),
                    None => self.pop(),
                }
            }
            return;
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
                // A page of words alone scrolls a line a detent.
                if list.entries.is_empty() && !list.loading {
                    let (lines, fit) = list.lines.get();
                    let last = lines.saturating_sub(fit);
                    list.scroll = if way > 0 { (list.scroll + 1).min(last) } else { list.scroll.saturating_sub(1) };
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

    pub(crate) fn act(&mut self, action: Action, from: Kind, held: bool) {
        match action {
            Action::None => {}
            Action::Cancel => self.pop(),
            Action::SystemUpdateNow => {
                self.pop();
                if !matches!(self.top(), Screen::List(l) if l.kind == Kind::Updates) {
                    self.push(Kind::Updates, self.t(Key::OnlineUpdates).to_owned(), None);
                }
                if let SystemUpdate::Offered(release) | SystemUpdate::Failed(release, _) = self.system_update.clone() {
                    self.system_update = SystemUpdate::Working(release, 0);
                    self.refresh(|_| false);
                    self.act(Action::Host(HostAction::InstallSystem), Kind::Updates, false);
                }
            }
            Action::UpdateNow => {
                self.pop();
                if !matches!(self.top(), Screen::List(l) if l.kind == Kind::Updates) {
                    self.push(Kind::Updates, self.t(Key::OnlineUpdates).to_owned(), None);
                }
                self.act(Action::Host(HostAction::InstallUpdate), Kind::Updates, false);
            }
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
            Action::Item(item, _) if self.picking_alarm_music() && item.playable_leaf() => {
                // A press on something that can play asks whether it is the
                // music for the alarm.
                let title = self.t(Key::SelectMusic).to_owned();
                self.push(Kind::AlarmUseMusic, title, Some(item));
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
                    let title = item.title.clone();
                    self.push(kind, title, Some(item));
                } else if !item.uri.is_empty() {
                    // Something playable brings up the ways to play it, as
                    // in Sonora: a station's menu holds Play Now alone.
                    self.push(Kind::ItemMenu, item.title.clone(), Some(item));
                }
            }
            Action::Play(item, how) => {
                self.play(&item, how);
                self.pop();
                // Something that only plays leaves no queue to go on making,
                // and a whole album or playlist is a queue already: on to Now
                // Playing, with the list kept under it for Back. A single
                // song stays: there may be more to add after it.
                let whole = item.is_container || item.item_type == "playlist" || item.kind == "playlist" || item.id.starts_with("SQ:");
                if how == How::Now && (whole || !item.queueable()) {
                    self.stack.push(Screen::Now);
                }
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
                // The song chosen, playing: on to Now Playing, as Sonora's
                // queue does.
                self.stack.push(Screen::Now);
            }
            Action::RemoveTrack(n) if self.is_local() => {
                self.sound(Sound::Delete);
                self.local_edit(Some(n));
                self.pop();
            }
            Action::ClearQueue if self.is_local() => {
                self.local_edit(None);
                self.pop();
                self.pop();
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
                // The question, then the row's menu.
                self.pop();
                self.pop();
            }
            Action::SearchAllServices => {
                let label = self.t(Key::SearchAll).to_owned();
                let mut entry = EntryScreen::new(label.clone(), label, self.t(Key::Search), self.t(Key::Delete), 100);
                entry.purpose = Purpose::Search;
                self.search_all = true;
                self.stack.push(Screen::Entry(entry));
            }
            Action::SearchIn { sid, category, label } => {
                self.search_all = false;
                let prompt = strings::fill(self.t(Key::SearchFor), &[("category", &label)]);
                let mut entry = EntryScreen::new(self.t(Key::Search).to_owned(), prompt, self.t(Key::Search), self.t(Key::Delete), 100);
                entry.purpose = Purpose::Search;
                self.search_target = Some((sid, category));
                self.stack.push(Screen::Entry(entry));
            }
            Action::OpenInfo(item) => self.open_info(item.map(|i| *i)),
            Action::OpenClock => self.stack.push(Screen::Clock),
            Action::LibraryPatch { household, body, back } => {
                let Some(zone) = self.household_zone(&household) else { return };
                let token = self.next_id;
                self.next_id += 1;
                self.library_tokens.insert(token, household);
                self.requests.push(Request::PostFor { token, path: "/api/library".to_owned(), body: format!("{{\"zone\":{},{body}}}", json_string(&zone)) });
                for _ in 0..back {
                    self.pop();
                }
            }
            Action::TimePatch { household, body, back } => {
                let Some(zone) = self.household_zone(&household) else { return };
                let token = self.next_id;
                self.next_id += 1;
                self.time_tokens.insert(token, household);
                self.requests.push(Request::PostFor { token, path: "/api/time".to_owned(), body: format!("{{\"zone\":{},{body}}}", json_string(&zone)) });
                for _ in 0..back {
                    self.pop();
                }
            }
            Action::TypeShare(household) => {
                self.share_draft = (household, Vec::new());
                self.open_share_field(Purpose::SharePath);
            }
            Action::StartLink => {
                let Some(link) = &mut self.link else { return };
                if link.zone.is_empty() || !matches!(link.state, LinkState::Idle) {
                    return;
                }
                link.state = LinkState::Starting;
                let body = format!("{{\"zone\":{},\"account_id\":{}}}", json_string(&link.zone), json_string(&link.account));
                let path = format!("/api/services/{}/link", link.sid);
                let token = self.next_id;
                self.next_id += 1;
                self.link_tokens.insert(token, LinkStep::Start);
                self.requests.push(Request::PostFor { token, path, body });
                self.refresh(|_| false);
            }
            Action::RemoveService { household, sid, account, sonora, sonos } => {
                let zone = self.state.households.iter().find(|h| h.id == household).and_then(|h| h.zone_uuids.iter().find(|u| self.zone(u).is_some()).cloned()).unwrap_or_default();
                let body = format!("{{\"zone\":{},\"account_id\":{},\"from_sonora\":{sonora},\"from_system\":{sonos}}}", json_string(&zone), json_string(&account));
                let token = self.next_id;
                self.next_id += 1;
                self.link_tokens.insert(token, LinkStep::Remove);
                self.requests.push(Request::DeleteFor { token, path: format!("/api/services/{sid}"), body });
                let name = self.service(&household, sid, &account, true).and_then(|s| s.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                self.show_toast(self.t(Key::ServiceRemoving).to_owned());
                self.removing_service = name;
                // Back to My Services, whose list is read again once it is done.
                self.pop();
                self.pop();
            }
            Action::StartSpeakerUpdate(household, player) => {
                self.post(format!("/api/households/{}/software-update", encode(&household)), format!("{{\"player\":{}}}", json_string(&player)));
                self.show_toast(self.t(Key::UpdateStarted).to_owned());
                if player.is_empty() {
                    self.speaker_updates.remove(&household);
                }
                self.pop();
            }
            Action::RoomPatch { uuid, verb, body, back } => {
                let path = format!("/api/zones/{}/{verb}", encode(&uuid));
                if verb == "settings" {
                    // The answer is the room's settings as they now stand.
                    let token = self.next_id;
                    self.next_id += 1;
                    self.room_tokens.insert(token, uuid.clone());
                    self.requests.push(Request::PostFor { token, path, body });
                } else {
                    self.post(path, body);
                }
                if back {
                    self.pop();
                }
            }
            Action::RoomType(uuid, line_in) => {
                let (title, initial) = if line_in {
                    (self.t(Key::LineInName), self.room_extras.as_ref().and_then(|(_, v)| v.get("line_in_name")).and_then(|v| v.as_str()).unwrap_or("").to_owned())
                } else {
                    (self.t(Key::RoomName), self.zone(&uuid).map(|z| z.name.clone()).unwrap_or_default())
                };
                if !line_in {
                    self.pop();
                }
                let mut entry = EntryScreen::new(title.to_owned(), title.to_owned(), self.t(Key::Ok), self.t(Key::Delete), 60);
                entry.text = initial;
                entry.purpose = if line_in { Purpose::LineInName } else { Purpose::RoomName };
                self.entry_room = Some(uuid);
                self.stack.push(Screen::Entry(entry));
            }
            Action::PairRooms(left, right) => {
                self.post(format!("/api/zones/{}/stereo-pair", encode(&left)), format!("{{\"right_uuid\":{}}}", json_string(&right)));
                self.pop();
                self.pop();
            }
            Action::SeparateRooms(uuid) => {
                self.post(format!("/api/zones/{}/separate", encode(&uuid)), String::new());
                self.pop();
            }
            Action::SceneApply(ref id) | Action::SceneEnd(ref id) => {
                let ended = matches!(action, Action::SceneEnd(_));
                let id = id.clone();
                let name = self.scene_name(&id);
                let token = self.next_id;
                self.next_id += 1;
                self.scene_tokens.insert(token, (name, ended));
                let verb = if ended { "end" } else { "apply" };
                self.requests.push(Request::PostFor { token, path: format!("/api/scenes/{}/{verb}", encode(&id)), body: String::new() });
                self.pop();
            }
            Action::SceneRemove(id) => {
                self.requests.push(Request::Delete { path: format!("/api/scenes/{}", encode(&id)) });
                self.pop();
                self.pop();
                self.refresh(|k| *k == Kind::Scenes);
            }
            Action::InfoDo(act) => self.info_do(act),
            Action::AddToPlaylist(id, title) => {
                let Some(info) = &self.info else { return };
                let zone = self.browse_room();
                let (uri, metadata, name, source) = match &info.item {
                    Some(item) => (item.uri.clone(), item.metadata.clone(), item.title.clone(), ""),
                    None => (info.track_uri.clone(), String::new(), info.title.clone(), "Q:0"),
                };
                if uri.is_empty() {
                    return;
                }
                self.post(
                    "/api/playlists/add".to_owned(),
                    format!("{{\"zone\":{},\"id\":{},\"uri\":{},\"metadata\":{},\"title\":{},\"source_id\":{}}}", json_string(&zone), json_string(&id), json_string(&uri), json_string(&metadata), json_string(&name), json_string(source)),
                );
                self.show_toast(strings::fill(self.t(Key::AddedToPlaylist), &[("title", &name), ("playlist", &title)]));
                self.pop();
            }
            Action::EditAlarm(id) => {
                let room = self.browse_room();
                let form = match &id {
                    Some(id) => match self.alarms.iter().find(|a| a.id == *id) {
                        Some(alarm) => Form { show_clock: self.shows_clock(&alarm.id), ..Form::from_alarm(alarm) },
                        None => return,
                    },
                    None => Form::new(&room),
                };
                self.alarm_changed = id.is_none();
                let title = self.alarm_title(&form);
                self.alarm_form = Some(form);
                self.push(Kind::AlarmEdit, title, None);
            }
            Action::AlarmSet(change) => self.alarm_set(change),
            Action::AlarmFrequency => {
                let Some(form) = &self.alarm_form else { return };
                self.alarm_draft = Some((form.once || form.days.is_empty(), form.days.clone()));
                let title = self.t(Key::AlarmFrequency).to_owned();
                self.push(Kind::AlarmFrequency, title, None);
            }
            Action::AlarmFrequencyDone => {
                if let (Some(form), Some((once, days))) = (&mut self.alarm_form, self.alarm_draft.take()) {
                    form.once = once || days.is_empty();
                    form.days = if once { Vec::new() } else { days };
                }
                self.pop();
                self.alarm_touched();
            }
            Action::AlarmSave => {
                let Some(form) = self.alarm_form.clone() else { return };
                if form.room.is_empty() {
                    return;
                }
                let zone = self.controlled().map(|z| z.uuid.clone()).unwrap_or_else(|| form.room.clone());
                let body = form.definition(&zone);
                match &form.id {
                    Some(id) => {
                        self.set_shows_clock(id, form.show_clock);
                        self.requests.push(Request::Put { path: format!("/api/alarms/{}", encode(id)), body })
                    }
                    None => {
                        self.new_alarm_clock = Some((self.alarms.iter().map(|a| a.id.clone()).collect(), form.show_clock));
                        self.post("/api/alarms".to_owned(), body)
                    }
                }
                self.close_alarm();
            }
            Action::AlarmDelete => {
                let Some(id) = self.alarm_form.as_ref().and_then(|f| f.id.clone()) else { return };
                let zone = self.browse_room();
                self.requests.push(Request::Delete { path: format!("/api/alarms/{}?zone={}", encode(&id), encode(&zone)) });
                self.close_alarm();
            }
            Action::AlarmDiscard => self.close_alarm(),
            Action::AlarmUseMusic => {
                let Screen::List(list) = self.top() else { return };
                let Some(item) = list.subject.as_deref().cloned() else { return };
                if let Some(form) = &mut self.alarm_form {
                    form.program_uri = item.uri.clone();
                    form.program_metadata = item.metadata.clone();
                    form.music_title = if item.uri == alarm::CHIME { String::new() } else { item.title.clone() };
                    form.scene.clear();
                }
                // Back to the alarm, the music pages put away.
                if let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.kind == Kind::AlarmEdit)) {
                    self.stack.truncate(at + 1);
                }
                self.alarm_touched();
            }
            Action::MoveTrack(from_row, before) => {
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.post(format!("/api/queue/{}/reorder", encode(&uuid)), format!("{{\"start\":{from_row},\"count\":1,\"insert_before\":{before}}}"));
                }
                self.pop();
            }
            Action::SaveQueue => {
                self.pop();
                let title = self.t(Key::SaveQueue).to_owned();
                self.push(Kind::SaveQueueHow, title, None);
            }
            Action::SaveQueueOver(id, title) => {
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.post(format!("/api/queue/{}/save", encode(&uuid)), format!("{{\"title\":{},\"object_id\":{}}}", json_string(&title), json_string(&id)));
                    self.show_toast(strings::fill(self.t(Key::QueueSaved), &[("title", &title)]));
                }
                for _ in 0..3 {
                    self.pop();
                }
            }
            Action::SaveQueueNew => {
                self.pop();
                let mut entry = EntryScreen::new(self.t(Key::SaveQueue).to_owned(), self.t(Key::QueueName).to_owned(), self.t(Key::Ok), self.t(Key::Delete), 100);
                entry.purpose = Purpose::QueueName;
                self.stack.push(Screen::Entry(entry));
            }
            Action::Whole if self.picking_alarm_music() => {
                let Screen::List(list) = self.top() else { return };
                let Some(page) = list.subject.as_deref().filter(|p| !p.uri.is_empty()).cloned() else { return };
                let title = self.t(Key::SelectMusic).to_owned();
                self.push(Kind::AlarmUseMusic, title, Some(Box::new(page)));
            }
            Action::Whole => {
                let Screen::List(list) = self.top() else { return };
                let Some(page) = list.subject.as_deref() else { return };
                let mut whole = page.clone();
                whole.is_container = true;
                // A playlist the service gives no address for the whole of
                // is played by its songs.
                if whole.uri.is_empty() {
                    whole.songs = list
                        .entries
                        .iter()
                        .filter_map(|e| match &e.action {
                            Action::Item(item, _) if item.queueable() => Some((**item).clone()),
                            _ => None,
                        })
                        .collect();
                    if whole.songs.is_empty() {
                        return;
                    }
                }
                let title = whole.title.clone();
                self.push(Kind::ItemMenu, title, Some(Box::new(whole)));
            }
            Action::PartyMode => {
                let Some(lead) = self.controlled() else { return };
                let lead_uuid = lead.uuid.clone();
                let joining: Vec<String> = self.household_zones().into_iter().filter(|z| z.online && !lead.group_members.contains(&z.uuid)).map(|z| z.uuid.clone()).collect();
                for uuid in joining {
                    self.post(format!("/api/zones/{}/group", encode(&uuid)), format!("{{\"coordinator\":{}}}", json_string(&lead_uuid)));
                }
            }
            Action::StopRoom => {
                // The question, then the grouping page.
                self.zone_post("transport/stop", String::new());
                self.pop();
                self.pop();
            }
            Action::StopAlarm(uuid) => {
                let Some(zone) = self.zone(&uuid) else { return };
                let t = &zone.transport;
                let action = if t.snooze_running || t.next_press() == Some("stop") { "stop" } else { "pause" };
                self.post(format!("/api/zones/{}/transport/{action}", encode(&uuid)), String::new());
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
                    .filter(|z| z.is_coordinator && z.uuid != LOCAL_UUID && z.transport.state == "PLAYING" && z.transport.source != "tv")
                    .map(|z| (z.uuid.clone(), if z.transport.pausable() { "pause" } else { "stop" }))
                    .collect();
                for (uuid, action) in leads {
                    self.post(format!("/api/zones/{}/transport/{action}", encode(&uuid)), String::new());
                }
                self.local_pause();
                self.pop();
            }
            Action::Sleep(minutes) => {
                let body = if minutes == 0 { "{\"duration\":null}".to_owned() } else { format!("{{\"duration\":\"{}:{:02}:00\"}}", minutes / 60, minutes % 60) };
                self.zone_post("sleep", body);
                self.sleep_left = (minutes > 0).then(|| (minutes as i64 * 60, self.now_utc));
                self.pop();
                self.refresh(|k| *k == Kind::AlarmsTimers);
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
                self.rooms_reordered();
            }
            Action::SplitRings => {
                self.settings.split_rings = !self.settings.split_rings;
                self.changed_settings();
                self.rooms_reordered();
            }
            Action::SetSounds(setting) => {
                let next = Wanted::from_setting(&setting);
                self.settings.sounds = next.setting().to_owned();
                self.sound(if next == Wanted::KeyboardOnly { Sound::Typed } else { Sound::Key });
                self.changed_settings();
            }
            Action::Slide(slide) => self.open_slider(slide),
            Action::ToggleContributing => {
                self.settings.library_contributing = !self.settings.library_contributing;
                self.changed_settings();
            }
            Action::FolderSort(mode) => {
                self.settings.folder_sort = mode;
                self.changed_settings();
                self.pop();
            }
            Action::SceneOpen(id) => {
                // Out of the scene's menu first, as CR300's choice box closes.
                if matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::SceneMenu(_))) {
                    self.pop();
                }
                self.scene_open(id);
            }
            Action::SceneForm(change) => self.scene_change(change),
            Action::SceneTry => self.scene_try(),
            Action::SceneEndTry => self.scene_end_try(),
            Action::SceneSave => self.scene_save(),
            Action::DoomOpen => self.doom_open(),
            Action::DoomFetch => self.doom_fetch(),
            Action::DoomLeave(yes) => self.doom_leave(yes),
            Action::NowDimSet(seconds) => {
                self.settings.now_dim = seconds;
                self.changed_settings();
                self.pop();
            }
            Action::NowDimSleepSet(seconds) => {
                self.settings.now_dim_sleep = seconds;
                self.changed_settings();
                self.pop();
            }
            Action::DisplaySleepSet(seconds) => {
                self.settings.display_sleep = seconds;
                self.host_actions.push(HostAction::DisplaySleep(seconds));
                self.changed_settings();
                self.pop();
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
                let zone = self.browse_room();
                self.post(format!("/api/alarms/{}", encode(&id)), format!("{{\"zone\":{},\"enabled\":{enable}}}", json_string(&zone)));
            }
            Action::LineIn(uuid) => {
                self.zone_post("source", format!("{{\"uri\":{},\"metadata\":\"\"}}", json_string(&format!("x-rincon-stream:{uuid}"))));
                self.pop();
                self.stack.push(Screen::Now);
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
        let (accent, ink) = (self.style().accent, self.style().ink);
        self.room_icons.tint(&mut self.images, accent, ink);
        if let Some(mut boot) = self.boot.take() {
            let style = *self.style();
            if boot.tick(real_dt, &mut self.images, &style) {
                self.boot = Some(boot);
            }
            dirty = true;
        }
        self.wheel_run.2 += real_dt;
        self.tick_link(real_dt);
        self.tick_library(real_dt);
        if let Some((_, age)) = &mut self.play_guard {
            *age += real_dt;
        }
        self.ask_time(real_dt);
        self.doom_tick(real_dt);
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
        dirty |= self.tick_ring(dt);
        dirty |= self.tick_offer();
        // The game covers the screen: the style's picture waits under it.
        if self.motion.is_some() && !matches!(self.top(), Screen::Game) {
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
            Screen::Entry(_) | Screen::Clock | Screen::Slider(_) | Screen::Game => false,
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
            Screen::Now | Screen::Clock | Screen::Slider(_) | Screen::Game => false,
        };
        moving || self.fading.is_some()
    }

    pub fn wake_in(&self) -> Option<f32> {
        let moving = match self.top() {
            Screen::List(l) => l.drum.moving(),
            Screen::Entry(e) => e.moving(),
            Screen::Now | Screen::Clock | Screen::Slider(_) | Screen::Game => false,
        };
        // A game draws its own frames; the host looks for them often.
        if matches!(self.top(), Screen::Game) {
            return Some(if self.dirty { 0.0 } else { 0.01 });
        }
        if self.dirty || moving || self.style().picture != Picture::None || self.fading.is_some() || self.boot.is_some() {
            return Some(0.0);
        }
        if self.ring_shown() {
            if self.home.turning() || crate::ring::Home::pulsing(&self.ring_view()) {
                return Some(0.0);
            }
            if self.wheel_run.2 < home_ring::SELECT_REST {
                return Some((home_ring::SELECT_REST - self.wheel_run.2).max(0.01));
            }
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
        if matches!(self.top(), Screen::Clock) || matches!(self.top(), Screen::List(l) if l.kind == Kind::AlarmsTimers && self.sleep_left.is_some()) {
            sooner(0.25);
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

    /// Where a speaker's picture may be had, best first: its model's own
    /// render, once its details have said where, then its own small icon.
    fn player_picture_paths(&self, uuid: &str) -> Vec<String> {
        let render = self.player_details.get(uuid).and_then(|f| f.get("picture")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        [render, player_icon(uuid)].into_iter().filter(|p| !p.is_empty()).collect()
    }

    /// The speaker's picture for its About page, once it has arrived.
    pub(crate) fn player_picture(&self, uuid: &str) -> Option<ImageId> {
        self.player_picture_paths(uuid).into_iter().map(|p| Self::art_id(&p)).find_map(|id| match self.art.get(&id) {
            Some((Art::Failed, _)) => None,
            Some((Art::Here, _)) => Some(Some(id)),
            _ => Some(None),
        })?
    }

    /// The model a speaker is, for under its picture.
    pub(crate) fn player_model(&self, uuid: &str) -> String {
        let fact = self.player_details.get(uuid).and_then(|f| f.get("model")).and_then(|v| v.as_str()).unwrap_or("");
        if !fact.is_empty() {
            return fact.to_owned();
        }
        self.state.households.iter().flat_map(|h| h.players.iter()).find(|p| p.uuid == uuid).map(|p| p.model.clone()).unwrap_or_default()
    }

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
        wanted.extend(self.ring_art().map(|p| (p, COVER_SIZE)));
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
            Screen::List(list) if matches!(list.kind, Kind::AboutPlayer(_)) => {
                if let Kind::AboutPlayer(uuid) = &list.kind {
                    let first = self.player_picture_paths(uuid).into_iter().find(|p| !matches!(self.art.get(&Self::art_id(p)), Some((Art::Failed, _))));
                    wanted.extend(first.map(|p| (p, PLAYER_PICTURE)));
                }
            }
            Screen::List(list) if list.thumbs => {
                for entry in &list.entries[list.drum.visible(list.entries.len())] {
                    if !entry.art.is_empty() {
                        wanted.push((art_path(&entry.art, THUMB_ART), 40));
                    }
                }
            }
            Screen::List(_) | Screen::Entry(_) | Screen::Clock | Screen::Slider(_) | Screen::Game => {}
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

fn folder_sort_key(mode: &str) -> Key {
    match mode {
        "songName" => Key::SortSongName,
        "fileName" => Key::SortFileName,
        _ => Key::SortSongNumber,
    }
}

/// A folder's rows by song name or file name (Sonora's sortFolderItems);
/// by song number they stay as the speakers list them.
fn sort_folder(items: &mut [Item], mode: &str) {
    if mode != "songName" && mode != "fileName" {
        return;
    }
    let file = |i: &Item| {
        let path = if i.uri.is_empty() { &i.id } else { &i.uri };
        let last = path.rsplit('/').next().unwrap_or("");
        crate::info::percent_decode(last).unwrap_or_else(|| last.to_owned()).to_lowercase()
    };
    let key = |i: &Item| if mode == "fileName" { file(i) } else { i.title.to_lowercase() };
    items.sort_by(|a, b| b.is_container.cmp(&a.is_container).then_with(|| natural_cmp(&key(a), &key(b))));
}

/// Words compared with their numbers as numbers: "Track 2" before "Track 10".
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let order = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// How long the screen may stay lit, in seconds.
const DISPLAY_SLEEP: [u32; 5] = [15, 30, 60, 120, 300];
/// Now Playing's dimming: after how long, or not at all (0); and how long
/// dimmed before it sleeps, or never (0).
const NOW_DIM: [u32; 7] = [0, 15, 30, 60, 120, 300, 600];
const NOW_DIM_SLEEP: [u32; 7] = [0, 60, 300, 600, 1800, 3600, 7200];
/// Sonora has no words for these two settings yet; until it does they are
/// English here.
const NOW_DIM_WORDS: &str = "Dim on Now Playing";
const SYSTEM_UPDATE_WORDS: &str = "System Update";
const SYSTEM_RESTARTING_WORDS: &str = "Restarting to install";
const SYSTEM_UPDATE_TEXT: &str = "This update also brings the player's system to {release}.\nThe player restarts to install it. Afterward it starts its own app in place of Sonora Pocket, and bringing Sonora Pocket back needs a computer: the release notes say how. Your music, settings and Wi-Fi are kept.\nThe player needs its charger, or at least half its battery.";
const NOW_DIM_SLEEP_WORDS: &str = "Sleep After Dimming";

fn off_or_label(seconds: u32, off: &str) -> String {
    if seconds == 0 { off.to_owned() } else { sleep_label(seconds) }
}

/// What the screen should be, left alone for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    Lit,
    /// On, at the lowest brightness.
    Dim,
    Dark,
}

fn sleep_label(seconds: u32) -> String {
    if seconds >= 60 && seconds % 60 == 0 { format!("{} min", seconds / 60) } else { format!("{seconds} s") }
}

/// A row whose number is set on a slider.
fn slide_row(title: &str, slide: Slide, value: String) -> Entry {
    Entry { mark: Mark::Opens, ..Entry::new(title, Action::Slide(slide)) }.value(value)
}

/// Which of the four kinds a style is: dark, light, dark in motion, light
/// in motion.
fn style_group(style: &Style) -> u8 {
    style.light as u8 + if style.motion.is_some() { 2 } else { 0 }
}

/// Lay the fields of `more` over `into`, as Sonora spreads one answer over
/// another.
fn merge(into: &mut serde_json::Value, more: serde_json::Value) {
    match (into.as_object_mut(), more) {
        (Some(map), serde_json::Value::Object(more)) => map.extend(more),
        (None, more @ serde_json::Value::Object(_)) => *into = more,
        _ => {}
    }
}

/// The names a room can be given from the list, with the picture each
/// brings (Sonora's ROOM_NAMES): the key, and the name in the language.
fn room_names(locale: usize) -> Vec<(&'static str, &'static str)> {
    [
        ("bathroom", Key::RoomCalledBathroom),
        ("bedroom", Key::RoomCalledBedroom),
        ("den", Key::RoomCalledDen),
        ("dining", Key::RoomCalledDining),
        ("family", Key::RoomCalledFamily),
        ("foyer", Key::RoomCalledFoyer),
        ("garage", Key::RoomCalledGarage),
        ("garden", Key::RoomCalledGarden),
        ("guestroom", Key::RoomCalledGuestroom),
        ("hallway", Key::RoomCalledHallway),
        ("kitchen", Key::RoomCalledKitchen),
        ("library", Key::RoomCalledLibrary),
        ("living", Key::RoomCalledLiving),
        ("lounge", Key::RoomCalledLounge),
        ("masterbedroom", Key::RoomCalledMasterbedroom),
        ("media", Key::RoomCalledMedia),
        ("office", Key::RoomCalledOffice),
        ("patio", Key::RoomCalledPatio),
        ("playroom", Key::RoomCalledPlayroom),
        ("pool", Key::RoomCalledPool),
        ("portable", Key::RoomCalledPortable),
        ("tvroom", Key::RoomCalledTvroom),
    ]
    .into_iter()
    .map(|(k, key)| (k, strings::text(locale, key)))
    .collect()
}

/// What a room's own speakers add to its sound, in Sonora's order: a level
/// ('l'), a switch ('s') or a choice ('c'), by the speakers' name.
const EQ_EXTRAS: [(char, &str, Key); 12] = [
    ('l', "HeightChannelLevel", Key::HeightLevel),
    ('s', "SubEnable", Key::Sub),
    ('l', "SubGain", Key::SubLevel),
    ('c', "SubPolarity", Key::SubPhase),
    ('s', "SurroundEnable", Key::Surround),
    ('l', "SurroundLevel", Key::SurroundLevel),
    ('l', "MusicSurroundLevel", Key::MusicSurroundLevel),
    ('c', "AudioDelayLeftRear", Key::SurroundDistanceLeft),
    ('c', "AudioDelayRightRear", Key::SurroundDistanceRight),
    ('l', "AudioDelay", Key::AudioDelay),
    ('s', "NightMode", Key::NightSound),
    ('s', "DialogLevel", Key::Speech),
];

const SPEECH_LEVELS: [(i64, Key); 4] = [(1, Key::LevelLow), (2, Key::LevelMedium), (3, Key::LevelHigh), (4, Key::LevelMax)];

fn eq_range(key: &str) -> (i64, i64) {
    match key {
        "HeightChannelLevel" => (-10, 10),
        "AudioDelay" => (0, 5),
        _ => (-15, 15),
    }
}

/// A choice's values and labels: a label is a string key, or the text.
fn eq_choices(key: &str) -> Vec<(i64, Result<Key, &'static str>)> {
    match key {
        "SubPolarity" => vec![(0, Err("0\u{b0}")), (1, Err("180\u{b0}"))],
        "AudioDelayLeftRear" | "AudioDelayRightRear" => vec![(0, Ok(Key::DistanceFar)), (1, Ok(Key::DistanceMid)), (2, Ok(Key::DistanceNear))],
        _ => Vec::new(),
    }
}

fn eq_choice_label(app: &App, label: Result<Key, &'static str>) -> String {
    match label {
        Ok(key) => app.t(key).to_owned(),
        Err(text) => text.to_owned(),
    }
}

/// Balance as a side and how far: "L 30", "R 50", or 0 in the middle.
fn balance_label(app: &App, balance: i32) -> String {
    match balance {
        0 => "0".to_owned(),
        b if b < 0 => format!("{} {}", app.t(Key::BalanceLeft), -b),
        b => format!("{} {b}", app.t(Key::BalanceRight)),
    }
}

#[cfg(test)]
mod folder_sort_tests {
    use super::*;

    fn item(title: &str, uri: &str, folder: bool) -> Item {
        Item { title: title.into(), uri: uri.into(), is_container: folder, ..Default::default() }
    }

    #[test]
    fn folders_stay_first_and_numbers_sort_as_numbers() {
        let mut items = vec![item("Track 10", "x-file:///m/b%2010.flac", false), item("Zed", "", true), item("Track 2", "x-file:///m/a%2002.flac", false), item("Alpha", "", true)];
        sort_folder(&mut items, "songName");
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Alpha", "Zed", "Track 2", "Track 10"]);
        sort_folder(&mut items, "fileName");
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Alpha", "Zed", "Track 2", "Track 10"], "a 02 before b 10");
        let mut kept = vec![item("B", "", false), item("A", "", false)];
        sort_folder(&mut kept, "songNumber");
        assert_eq!(kept[0].title, "B", "by number they stay as listed");
    }
}
