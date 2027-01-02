// SPDX-License-Identifier: AGPL-3.0-only

//! The app: its state, what input and backend events do to it, and what it
//! asks of the backend in return.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::drum::{bars_due, Cut, Mark};
use crate::entry::{EntryScreen, Outcome, Purpose};
use crate::model::{parse_time, Found};
use crate::wifi::{self, Security, Wifi};
use crate::image::{Image, ImageId, Images};
use crate::input::Input;
use crate::alarm::{self, Form};
use crate::info::{Info, Line};
use crate::list::{tells_room, Action, AlarmChange, Entry, HostAction, How, InfoAct, Kind, LibDo, LibList, ListScreen, RoomField, SceneChange, Slide, Tells};
use crate::picker::{PickFor, PickerScreen};
use crate::slider::{Shown, SliderScreen};
use crate::stand_in::{self, StandIn};
use crate::model::{self, encode, json_string, Event, Item, Request, State, Transport, Zone};
use crate::strings::{self, Key, LOCALES};
use crate::sound::{Sound, Wanted};
use crate::style::{self, Picture, Style};
use crate::zones;
use crate::motion::{self, fitting::{Fitted, Fitting, Scene}, worker::{Done, Of}};
use crate::letters::Wheel;
use crate::lyrics::{self, Answer};
use crate::now_lines::{self, Provider, Say};

/// Rows asked for at a time.
const PAGE: usize = 100;
/// Fetch the next page when the focus is this close to the end.
/// Detents closer together than this, in seconds, are one spin.
const WHEEL_RUN_GAP: f32 = 0.16;
const PAGE_AHEAD: usize = 30;
/// The letters of a fast spin go once the wheel has rested this long. A key
/// is told of when it is let go, and one let go this soon after them was
/// pressed for the letter.
const LETTER_REST: f32 = 0.65;
const LETTER_PRESS: f32 = 0.25;
/// The rows dim under the letters over this long, and a letter fades in over
/// this long.
pub(crate) const SPIN_DIM: f32 = 0.12;
pub(crate) const LETTER_IN: f32 = 0.09;
const VOLUME_SHOWN: f32 = 2.2;
/// How long before a next song that came back failed or empty is asked
/// for again.
const NEXT_RETRY: f32 = 5.0;
/// How long a locked controller's screen stays on, saying that it is locked.
const LOCK_SHOWN: f32 = 5.0;
/// How often the rating buttons of a song that plays are read again.
const RATINGS_EVERY: f32 = 10.0;
/// How long the speakers last known stay on the screen while the backend
/// finds none (the player stepping from one access point to the next).
const SPEAKERS_GONE_AFTER: f32 = 90.0;
/// Set in the name of a rating icon trimmed to its glyph.
const GLYPH_OF: ImageId = 1 << 62;
/// The same for a row of a list, at rest and on the line.
const GLYPH_REST: ImageId = 1 << 61;
const GLYPH_NEAR: ImageId = 1 << 60;
/// The size a rating button's picture is fetched at: its glyph is a small
/// part of it.
const RATING_ART: u32 = 160;

/// Where a rating button's picture comes from.
fn stencil_path(icon: &str) -> String {
    art_path(icon, RATING_ART)
}

#[cfg(test)]
thread_local! {
    /// How many times a rating picture was read through.
    pub(crate) static STENCILS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The shape in a service's rating picture, a byte a pixel, and where in it
/// anything is drawn (left, top, across, down). The shape is what is not
/// clear (a service may tell chosen from not by that alone); in a picture
/// with nothing clear, what differs from its corner. None for one with
/// nothing drawn.
#[allow(clippy::type_complexity)]
fn stencil_shape(image: &crate::image::Image) -> Option<(Vec<u8>, (usize, usize, usize, usize))> {
    #[cfg(test)]
    STENCILS_READ.set(STENCILS_READ.get() + 1);
    let w = image.w as usize;
    let solid = image.rgba.chunks_exact(4).all(|p| p[3] > 250);
    let shape: Vec<u8> = image
        .rgba
        .chunks_exact(4)
        .map(|p| if solid { (0..3).map(|i| p[i].abs_diff(image.rgba[i])).max().unwrap_or(0) } else { p[3] })
        .collect();
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (at, _) in shape.iter().enumerate().filter(|(_, a)| **a > 8) {
        let (x, y) = (at % w, at / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    (x0 <= x1 && y0 <= y1).then(|| (shape, (x0, y0, x1 - x0 + 1, y1 - y0 + 1)))
}

/// The longer side of what is drawn in a rating picture.
fn stencil_size(image: &crate::image::Image) -> Option<usize> {
    stencil_shape(image).map(|(_, (_, _, iw, ih))| iw.max(ih))
}

/// A service's rating picture as Sonora has it: a stencil, its shape cut
/// down to what is drawn, in a square at least `least` pixels a side, and
/// filled with one color.
pub(crate) fn stencil(image: &crate::image::Image, color: crate::color::Color, least: usize) -> Option<crate::image::Image> {
    let w = image.w as usize;
    let (shape, (x0, y0, iw, ih)) = stencil_shape(image)?;
    let side = iw.max(ih).max(least);
    let (left, top) = ((side - iw) / 2, (side - ih) / 2);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut rgba = [byte(color.r), byte(color.g), byte(color.b), 0].repeat(side * side);
    for y in 0..ih {
        for x in 0..iw {
            rgba[((top + y) * side + left + x) * 4 + 3] = byte(shape[(y0 + y) * w + x0 + x] as f32 / 255.0 * color.a);
        }
    }
    Some(crate::image::Image { w: side as u32, h: side as u32, rgba })
}

/// How long a tick in Group Rooms waits for the speakers to agree with
/// it before it shows what they say.
const GROUP_WAIT: f32 = 15.0;
/// How long the player buzzes as the screen comes on with its chime.
const BOOT_RUMBLE_MS: u16 = 400;
/// Now Playing's long lines take turns, as CR300's do (Sonora's marquee):
/// a wait, then one line drops its ellipsis and slides left in one pass.
const MARQUEE_WAIT: f32 = 3.0;
/// How long a line shows whole before it moves.
pub(crate) const MARQUEE_PREPARE: f32 = 0.3;
/// Pixels a second.
pub(crate) const MARQUEE_SPEED: f32 = 40.0;
/// The copy that follows a line in comes this share of the box behind it.
pub(crate) const MARQUEE_GAP: f32 = 0.4;
/// A title that rolls up its lines on Now Playing's stage moves this many
/// pixels a second.
pub(crate) const MARQUEE_ROLL_SPEED: f32 = 22.0;

/// Which line is moving `t` seconds after the lines came, and for how long
/// it has been; `runs` has, a line each, how far the line travels if it is
/// too long to fit, in the order they are drawn.
pub(crate) fn marquee_at(t: f32, runs: &[Option<f32>]) -> Option<(usize, f32)> {
    let turns: Vec<(usize, f32)> = runs.iter().enumerate().filter_map(|(i, d)| d.map(|d| (i, MARQUEE_PREPARE + d / MARQUEE_SPEED))).collect();
    let period: f32 = turns.iter().map(|(_, d)| MARQUEE_WAIT + d).sum();
    if turns.is_empty() || period <= 0.0 {
        return None;
    }
    let mut t = t % period;
    for (i, d) in turns {
        if t < MARQUEE_WAIT {
            return None;
        }
        t -= MARQUEE_WAIT;
        if t < d {
            return Some((i, t));
        }
        t -= d;
    }
    None
}

/// Seconds from `t` until a line of `runs` is moving: 0 while one moves,
/// None when no line is too long to fit.
pub(crate) fn marquee_due(t: f32, runs: &[Option<f32>]) -> Option<f32> {
    let turns: Vec<f32> = runs.iter().flatten().map(|d| MARQUEE_PREPARE + d / MARQUEE_SPEED).collect();
    let period: f32 = turns.iter().map(|d| MARQUEE_WAIT + d).sum();
    if turns.is_empty() || period <= 0.0 {
        return None;
    }
    let mut t = t % period;
    for d in turns {
        if t < MARQUEE_WAIT {
            return Some(MARQUEE_WAIT - t);
        }
        t -= MARQUEE_WAIT;
        if t < d {
            return Some(0.0);
        }
        t -= d;
    }
    Some(0.0)
}
/// How long Now Playing takes to move between the whole screen and its
/// place beside its menu (CR300's STAGE_MOVE).
pub(crate) const STAGE_MOVE: f32 = 0.32;
/// And how long Home's ring takes to fade as Home leaves for Now Playing.
pub(crate) const RING_GOES: f32 = 0.18;
/// The size a service's logo is fetched at.
pub(crate) const LOGO_ART: u32 = 32;
/// Now Playing asks for the services again this long after a list that
/// lacked the playing one's logo, doubling each time up to the longest.
const SERVICES_FIRST_WAIT: f32 = 5.0;
const SERVICES_LONGEST_WAIT: f32 = 120.0;
/// While a sleep timer shows, it is read again this often, as Sonora's
/// useSleepTimer and useSleepTimers do, so the countdown stays near the
/// speakers' own.
const SLEEP_READ_EVERY: f32 = 30.0;
/// How long the search for speakers goes on, with Wi-Fi up, before OK is
/// offered to choose another network.
const SEARCH_HINT_AFTER: f32 = 30.0;
/// How often the backend is asked to look again once it has found none.
const SEARCH_AGAIN: f32 = 30.0;
/// How many times a second the looking dots move.
const LOOKING_STEPS: f32 = 12.0;
/// And the ring that turns while a page is waited for.
const WAIT_STEPS: f32 = 30.0;
/// Online Updates shows each look for at least this long, once around for
/// its dots: the speakers' answer is mostly there before a frame is drawn.
const UPDATES_LOOK_SHOWN: f32 = 1.0;
/// How long the volume bar takes to rise into view, and to sink away.
const VOLUME_RISE: f32 = 0.25;
/// How long the battery's percentage takes to come or go.
const PERCENT_OPEN: f32 = 0.35;
/// While the battery charges, a glint crosses its charge in this long, and
/// again each time this much longer has passed.
const GLINT: f32 = 0.9;
const GLINT_EVERY: f32 = 2.6;
/// How long a line of the words pressed is held on the line while the song
/// gets there.
const LYRICS_JUMP: f32 = 3.0;
/// A message runs out over this long, its line of light draining; it
/// comes in over 280 ms and goes over 200 ms.
pub(crate) const TOAST_SHOWN: f32 = 4.5;
pub(crate) const TOAST_IN: f32 = 0.28;
pub(crate) const TOAST_OUT: f32 = 0.2;
/// How long the wheel rests on a style before the screen wears it, and
/// how long one style takes to fade into the next.
const STYLE_REST: f32 = 0.14;
/// The round of the light along the song's progress (CR300's
/// c3-seek-glint): it waits, then crosses what has played.
pub(crate) const GLINT_ROUND: f32 = 5.5;
/// The share of the round the light waits before it crosses.
pub(crate) const GLINT_WAIT: f32 = 0.4;
/// The most time one tick turns the drum by, a frame of a slow screen.
const DRUM_TICK_MOST: f32 = 1.0 / 30.0;
const STYLE_FADE: f32 = 0.25;
/// The last frame drawn: its page, how deep that was, what was on it, and
/// the still backdrop behind it.
#[derive(Default)]
pub(crate) struct LastFrame {
    pub(crate) key: String,
    pub(crate) depth: usize,
    /// The page had something to wait for.
    pub(crate) waiting: bool,
    pub(crate) cmds: Vec<crate::draw::Cmd>,
    /// Where among that its rows were, with the arc they hang on.
    pub(crate) rows: std::ops::Range<usize>,
    pub(crate) backdrop: Option<u64>,
    /// Another that was seen over it, and how much of that.
    pub(crate) over: Option<(u64, f32)>,
}

/// The page turned from, fading as the new one comes: what was on it, its rows
/// among that, the time left, and the whole time.
pub(crate) struct Ghost {
    pub(crate) cmds: Vec<crate::draw::Cmd>,
    pub(crate) rows: std::ops::Range<usize>,
    pub(crate) left: f32,
    pub(crate) time: f32,
}

/// A list's arc on its way from where the page before had it (its leftmost
/// point), for how long it has been, and whether Home leaves for Now Playing
/// with it.
#[derive(Clone, Copy)]
pub(crate) struct ArcMove {
    pub(crate) from: (f32, f32),
    pub(crate) age: f32,
    pub(crate) leaves: bool,
}

/// How long a tick may spend drawing the picture in motion, in milliseconds.
const MOTION_BUDGET_MS: f32 = 7.0;
const MOTION_BUDGET_GLIDING_MS: f32 = 2.5;
/// How long after the last, in seconds, a frame drawn on its own thread is
/// asked for even though none has come of that one.
const MOTION_WORKER_GAP: f32 = 1.0 / 12.0;
/// Frames this close together, in seconds, fade in as they come.
const MOTION_AT_ONCE: f32 = 0.05;
/// Frames no more than this many refreshes of the screen apart, or one drawing
/// of it, are shown whole, each in its turn: a fade from one to the next would
/// show what moves twice over, and have the screen drawn for it in between.
const MOTION_WHOLE: f32 = 2.0;
/// How far short of a refresh a time may fall and still count as one: the
/// refreshes are added up in seconds.
const REFRESH_SLACK: f32 = 0.1;
/// The light on the arc is made again when it has gone a pixel further, but no
/// sooner than this, in seconds, and no later than that.
const MOTION_GLINT: (f32, f32) = (0.11, 1.0);
/// How much quicker than its own time a frame fades in while another waits
/// behind it: too little to see, and enough that none waits for long.
const MOTION_CATCH_UP: f32 = 0.9;

/// The longest from one drawing of the screen to the next while a frame of
/// the picture fades in, in seconds, however little it changes.
const FADE_GAP: f32 = 0.1;

/// How the picture in motion is coming along.
struct MotionRun {
    /// Seconds since the last frame was handed over; how long the newest takes
    /// to fade in, and how far it has.
    age: f32,
    period: f32,
    fade: f32,
    /// Seconds since it was all the way in, and whether one that should have
    /// followed it by then is late.
    rest: f32,
    late: bool,
    /// How far the picture has got in the newest frame, in seconds from the
    /// first one on, and how much of that it is ahead of the one before it.
    #[cfg(test)]
    got: (f32, f32),
    /// What a row costs, in milliseconds, as measured.
    row_ms: f32,
    /// Seconds since a frame was last asked of the worker.
    since_offer: f32,
    /// Seconds since the light on the arc was last made again, and how long
    /// that will do.
    since_glint: f32,
    glint_lasts: f32,
    /// How far the newest frame may fade in from one drawing of the screen to
    /// the next, and how far it was in at the last.
    step: f32,
    drawn: f32,
    /// A frame was asked of the worker and is still to come; and whether it
    /// has all it can take.
    awaited: bool,
    busy: bool,
    /// Frames that are done and wait for the newest to be all the way in.
    held: VecDeque<(Image, Of)>,
    /// Which page the newest is for, and the last that was asked of the worker.
    page: u64,
    asked: u64,
}

/// The page the picture in motion is drawn for.
#[derive(Default)]
struct MotionPage {
    /// They are counted, where another has the picture otherwise
    /// (`Engine::set_otherwise`).
    number: u64,
    depth: usize,
    /// How long the picture of the one before takes to go: as long as a page
    /// does that opens or closes.
    time: f32,
    /// The last picture of that one, going from over those of this one: its
    /// name, the time left, and the whole time.
    left: Option<(ImageId, f32, f32)>,
    /// Which three names the frames go by. The other three have the last
    /// picture of the page before.
    names: u64,
}

impl MotionPage {
    /// What the frame `n` goes by.
    fn name(&self, n: u64) -> ImageId {
        motion::FRAME_ID + 3 * self.names + n % 3
    }
}

/// How long it is from one drawing of the screen to the next, in seconds, at
/// the frame rate that was chosen, on one that refreshes every so many.
fn drawing(frame_rate: u8, refresh: f32) -> f32 {
    (1.0 / (frame_rate.max(1) as f32 * refresh) + REFRESH_SLACK).floor().max(1.0) * refresh
}

/// How far apart frames of the picture are to be, in seconds: as many drawings
/// of the screen as fit in what the picture can wait, but at least so many as
/// `least` is. A lower frame rate is there to save the battery: at half the
/// rate, a picture whose frames could come no sooner has half as many, and no
/// picture has more of them than at the highest. Nothing is said where the
/// sooner they come the better, which at the lower rates is never so.
pub(crate) fn motion_gap(wait: Option<f32>, least: f32, frame_rate: u8, refresh: f32) -> Option<f32> {
    let wait = if frame_rate >= 60 { wait? } else { wait.unwrap_or(0.0) };
    let (quickest, drawing) = (drawing(60, refresh), drawing(frame_rate, refresh));
    let fewest = (least / quickest - REFRESH_SLACK).ceil().max(1.0);
    let apart = (wait / quickest + REFRESH_SLACK).floor().max(fewest) * quickest;
    Some((apart / drawing - REFRESH_SLACK).ceil().max(fewest) * drawing)
}

impl Default for MotionRun {
    fn default() -> Self {
        MotionRun { age: 0.0, period: 1.0, fade: 1.0, rest: 0.0, late: false, #[cfg(test)] got: (0.0, 0.0), row_ms: 1.0, since_offer: 0.0, since_glint: 0.0, glint_lasts: 0.0, step: 1.0, drawn: 1.0, awaited: false, busy: false, held: VecDeque::new(), page: 0, asked: 0 }
    }
}

/// A fast spin down a long list, by its letters.
pub(crate) struct Spin {
    /// The list, by its id.
    list: u64,
    pub(crate) letter: char,
    /// How long the letter has been coming in, and how long the wheel has
    /// rested.
    pub(crate) age: f32,
    rest: f32,
}

/// A style on its way: made ready away from the tick (`Fitting`), while the
/// one before it stays on.
struct Coming {
    index: usize,
    /// Which job of the worker's it is.
    generation: u64,
    /// It, once it is ready.
    fitted: Option<Box<Fitted>>,
}

/// Lyrics: how long a hand on them keeps them where it left them; a song
/// whose singing starts this late has a line of music first; the letters in
/// a row; and how long a song's length is waited for before the song is
/// looked up without it.
const LYRICS_LENGTH_WAIT: f32 = 5.0;
const LYRICS_HOLD: f32 = 5.0;
const LYRICS_LEAD: f32 = 2.0;
const LYRICS_ROW: usize = 26;
/// How long the wheel rests on a slider before its value is sent
/// (CR300's SETTLE_MS).
const SLIDER_SETTLE: f32 = 0.28;
/// A page turned to comes in under the last, which fades from over it:
/// quicker going back.
pub(crate) const PAGE_OPEN: f32 = 0.14;
pub(crate) const PAGE_CLOSE: f32 = 0.08;
/// Now Playing's lines coming in from Home: how long each takes, and when
/// the last is in.
pub(crate) const COME_IN: f32 = 0.36;
const COME_IN_ALL: f32 = 0.15 + COME_IN;
const FORMAT_OPEN: f32 = 0.3;
/// A setting's words come in over this long.
pub(crate) const SAY_IN: f32 = 0.22;
const KEY_VOLUME_STEP: i32 = 2;
pub const COVER_SIZE: u32 = 232;
pub const THUMB_ART: u32 = 64;
/// Where this app's source is, as About says.
const SOURCE: &str = "https://github.com/Bretteroo/SonoraPocket";
/// The largest side of a speaker's picture on its About page.
pub const PLAYER_PICTURE: u32 = 150;
/// The focused row's picture at the left of a list.
pub const PREVIEW_ART: u32 = 100;
/// How long Now Playing's menu stays up untouched before the cover takes
/// the screen again (CR300's STAGE_AFTER_MS).
const MENU_PUT_AWAY: f32 = 8.0;
/// How often a service is asked whether its sign-in is done, in seconds.
const LINK_POLL: f32 = 3.0;
/// The most of a page's fade one frame takes, in seconds: five frames at
/// least going in, three coming back.
const GHOST_STEP: f32 = 0.028;
/// Frames the page turned from is held whole while the new one is drawn.
pub(crate) const GHOST_WAIT: u8 = 2;
/// Pictures kept before the least recently drawn are dropped.
const ART_KEPT: usize = 72;

/// Why a look for updates failed, when nothing answered at all.
pub const UNREACHED: &str = "unreached";
/// Said the same way of an update there is no room to install.
pub const NO_ROOM: &str = "no room";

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

/// What goes into the battery while the cable is in, as the player reads or
/// reckons it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    pub volts: f32,
    pub amps: f32,
}

/// How a line at the left of Online Updates stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Being asked about.
    Looking,
    UpToDate,
    /// An update is waiting or going in.
    Due,
    /// The look got no answer.
    Unknown,
}

mod cannot_play;
mod doom_page;
mod fm_radio;
mod home_ring;
mod levels;
mod local_room;
mod offer;
mod outputs;
mod pictures;
mod playlist_edit;
mod reach;
mod rest;
pub use local_room::{LocalMemory, LocalOut, LocalRow, LOCAL_UUID};
use pictures::COVER_FADE;
mod scene_edit;
mod search;
mod sending;
mod usage;
pub use usage::{Day, Usage};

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
    /// On the ring, S1 rooms inside and S2 rooms on a ring of their own.
    pub split_rings: bool,
    pub invert_wheel: bool,
    /// The most frames drawn in a second: 60, or 30 or 15 to save the battery.
    pub frame_rate: u8,
    /// The charge is written beside the battery in the status line.
    pub battery_percent: bool,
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
    /// Seconds left alone before the screen goes dark, 0 for never: on its
    /// own, and plugged in.
    pub display_sleep: u32,
    pub display_sleep_docked: u32,
    /// Seconds Now Playing stays on, dimmed, past the time the screen would
    /// go dark; 0 to go dark as everywhere else, `ALWAYS` to stay on.
    pub keep_now: u32,
    /// The same for a player plugged in.
    pub keep_now_docked: u32,
    /// What earlier versions kept in its place: when Now Playing dimmed,
    /// and how long it then stayed so (0 for always). Read once, never
    /// written.
    #[serde(skip_serializing)]
    pub now_dim: u32,
    #[serde(skip_serializing)]
    pub now_dim_sleep: u32,
    /// Seconds in the dark, on battery with nothing playing here, before the
    /// player itself sleeps, off the network; 0 for never.
    pub device_sleep: u32,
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
    /// Whether the player itself is muted, kept with its level.
    pub local_muted: bool,
    /// Whether the player's own tracks overlap end to start.
    pub local_crossfade: bool,
    /// The Bluetooth device the player's sound goes to while it is
    /// connected, by address; empty for the headphone jack.
    pub local_output: String,
    /// The FM stations the last search found, in kHz.
    pub fm_stations: Vec<u32>,
    /// What the player itself last played, shown again, paused, when the
    /// app starts.
    pub local_last: Option<LocalMemory>,
    /// The account last used with a service of which a system has several,
    /// as "system:service".
    pub service_accounts: BTreeMap<String, String>,
    /// The tick on each button press: "off", "light" or "strong".
    pub haptics: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            style: style::RUNNING_NEON,
            locale: "en-US".into(),
            room: String::new(),
            room_name: String::new(),
            split_rings: false,
            invert_wheel: false,
            frame_rate: 60,
            battery_percent: false,
            debug: false,
            lyrics_agreed: false,
            sounds: "on".to_owned(),
            sounds_volume: 10,
            library_contributing: false,
            folder_sort: "songNumber".to_owned(),
            brightness: 6,
            display_sleep: 60,
            display_sleep_docked: 300,
            keep_now: 0,
            keep_now_docked: ALWAYS,
            now_dim: 0,
            now_dim_sleep: 0,
            device_sleep: 1800,
            time_zone: None,
            speaker_offset: None,
            alarm_clock_off: Vec::new(),
            doom_volume: 70,
            local_volume: 40,
            local_muted: false,
            local_crossfade: false,
            local_output: String::new(),
            fm_stations: Vec::new(),
            local_last: None,
            service_accounts: BTreeMap::new(),
            haptics: "light".to_owned(),
        }
    }
}

pub enum Screen {
    List(ListScreen),
    Now,
    /// Typing a Wi-Fi password for the named network.
    Entry(EntryScreen),
    /// A time or a date set with steppers.
    Picker(PickerScreen),
    /// The time across the screen.
    Clock,
    /// A number set with the wheel.
    Slider(SliderScreen),
    /// Doom's picture, the game having the keys.
    Game,
}

/// A service being added or signed in again, and how far it has got.
/// One of a service's rating buttons for the song that plays (a thumb, a
/// star), as the backend reads them from the service.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rating {
    id: String,
    pub(crate) icon: String,
    /// The icon once pressed, when the service has one.
    toggled: String,
    label: String,
    message: String,
    /// Lit, with no way back the service gives: pressing does nothing.
    inert: bool,
}

/// The rating buttons of the song a room plays: for which room and song,
/// from which service, the item to rate, and the buttons.
#[derive(Clone, Debug, Default)]
struct Ratings {
    key: String,
    sid: i64,
    item: String,
    buttons: Vec<Rating>,
    /// What else the service says of the item: an episode's podcast, a
    /// chapter's author (CR300's `provider`).
    provider: Provider,
    /// Seconds since they were read.
    age: f32,
    /// They could not be read.
    failed: bool,
}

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
#[derive(Clone, Debug)]
enum InfoPart {
    Favorites,
    Radio,
    Extended,
    Meta,
    ItemMetadata,
    /// The station a service starts from a song, to be played in `room`; it
    /// is found through the speaker `zone`.
    StartRadio { room: String, zone: String, title: String, kind: String },
    Text,
    /// Whether the service keeps the account's own playlists.
    UserPlaylists,
}

/// What Info & Options puts in a Sonos playlist: the room it is read
/// through, its address and metadata, its name, and where a speaker finds
/// what the metadata doesn't say.
#[derive(Clone, Default)]
struct ForPlaylist {
    zone: String,
    uri: String,
    metadata: String,
    title: String,
    source: &'static str,
}

/// A song just chosen in the queue, or on this device the one Next or
/// Previous goes to, shown at once: the room, its place in the queue, the
/// room's own transport under it, and how long it has shown.
struct Picked {
    uuid: String,
    number: u32,
    item: Item,
    /// The service its row names, or 0; that service's name, if known; and
    /// the system named with it, as a transport has it.
    service: (i64, String, String),
    real: Transport,
    /// This device as it is shown meanwhile. Its own transport is written by
    /// the app and stays as it is.
    over: Option<Box<Zone>>,
    age: f32,
}

/// How long a song chosen in the queue is shown before the room has to
/// say it is on it (CR300's Player).
const PICKED_WAIT: f32 = 4.0;

/// What to say once a change is done, from the backend's answer: the
/// words when it was made, and when it was there already, with `{title}`
/// the name the answer gives or else this one. `failed` is said where the
/// answer has `ok` false; `info` is the page of Info & Options whose lists
/// are read again.
struct Said {
    done: String,
    exists: Option<String>,
    title: String,
    failed: Option<String>,
    info: Option<u64>,
}

enum Fetch {
    Page,
    Whole,
    Alarms,
    /// What a service can be searched by.
    Categories(i64),
    /// What a service search found.
    Found,
    Scenes,
    /// The music services, to be managed.
    ServiceAdmin,
}

/// The library's categories that can be searched, named and in the order CR300
/// has them. The artists are those its list of them holds, not everyone on a
/// song; Folders is a share listing, not a searchable container.
const LIBRARY_SEARCH: [(Key, &str); 6] = [
    (Key::Artists, "A:ALBUMARTIST"),
    (Key::Albums, "A:ALBUM"),
    (Key::Genres, "A:GENRE"),
    (Key::Composers, "A:COMPOSER"),
    (Key::Songs, "A:TRACKS"),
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
    /// The rows of a service's shelves, by service and shelf: they came
    /// with the service's home, and a shelf opened is shown from them,
    /// since a service need not answer for a shelf's own id.
    shelves: HashMap<(i64, String), Vec<serde_json::Value>>,
    /// Answers already in hand (a shelf's rows), taken as replies at the
    /// next tick.
    held_replies: Vec<(u64, String)>,
    /// Sounds made since the host last took them.
    sounds: Vec<Sound>,
    pub(crate) images: Images,
    /// The style as worn now: the chosen one, its highlight taken from
    /// the cover of what plays where the style has it so.
    worn: Style,
    /// What `worn` was made from: the style and the cover.
    worn_from: (usize, Option<ImageId>),
    /// The highlight before the one in `worn`, which goes over into it as the
    /// covers they are taken from do, and how long that has left.
    highlight: Option<(crate::color::Color, f32)>,
    /// The style the wheel rests on in a kind's list, worn before it is kept.
    tried: Option<usize>,
    /// The source the search keyboard searches, the kind of thing looked for,
    /// and that kind in words; both empty for everything there is.
    search_target: Option<(Option<i64>, String, String)>,
    /// Search All Services: whether the keyboard is for it, what each
    /// service found as it comes, and the reads awaited.
    search_all: bool,
    all_found: Vec<search::Section>,
    all_tokens: HashMap<u64, Option<search::Section>>,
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
    /// The room in hand is in the place of the one that was chosen, which is
    /// not there now.
    room_stand_in: bool,
    /// The wheel has been turned at Home since a room was last taken in hand.
    /// Until it is, it goes with the room in hand.
    home_turned: bool,
    doom_poll: f32,
    doom: Option<doom_page::DoomRun>,
    doom_out: Vec<crate::doom::Message>,
    /// A new alarm's answer about the clock, kept until the speakers list
    /// it with its number: the numbers there were before, and the answer.
    new_alarm_clock: Option<(Vec<String>, bool)>,
    alarm_draft: Option<(bool, Vec<u8>)>,
    /// Every system's alarms read at once: the list's own token, and each
    /// system's read with its answer once it is in.
    alarm_reads: Option<(u64, Vec<(u64, Option<Result<String, String>>)>)>,
    /// An alarm being saved: the answer awaited, and the alarm it came
    /// from when it moves to the other system and that one is to go.
    alarm_saving: Option<(u64, Option<String>)>,
    /// The backend's account of failed requests whose answers are wanted,
    /// kept until each answer comes.
    failures: HashMap<u64, model::Failure>,
    /// A key that clicks once it is known to do something, and whether the
    /// key is one held down repeating, which clicked when it went down.
    key_click: bool,
    key_repeat: bool,
    /// The reads the pages of Info & Options wait on, by which page, and the
    /// prose of a service's text page.
    info_tokens: HashMap<u64, (u64, InfoPart)>,
    info_text: Option<String>,
    said_tokens: HashMap<u64, Said>,
    /// What a service's page says when Sonora has no login for it, by the
    /// page's id.
    link_needed: HashMap<u64, String>,
    /// For this player's own room: the system whose sources were chosen
    /// in the Music menu, read through while its pages are open.
    pub(crate) browse_system: Option<String>,
    /// While a page's rows are made: the service's display types, and the
    /// display type and kind of the item the page is of.
    browse_lines: (serde_json::Value, String, String),
    /// Places of TuneIn's tree looked into, to know what each holds: the
    /// page they are rows of, and the place.
    city_peeks: HashMap<u64, (u64, String)>,
    picked: Option<Picked>,
    /// A new Sonos playlist asked for, by its name, for the Info item to go
    /// into once the speakers have made it.
    new_playlist: Option<(u64, String, ForPlaylist)>,
    /// The scenes as last read (the backend's whole answer), and the
    /// reports awaited: the scene's name, and whether it was an End.
    scenes: serde_json::Value,
    scene_tokens: HashMap<u64, (String, bool)>,
    /// The scenes' own read, made for Home while their page is not open,
    /// and whether it is still to be made (at the start, and after the
    /// stream comes back).
    scenes_token: Option<u64>,
    scenes_due: bool,
    /// A scene whose rooms have all gone quiet: its key and name, and
    /// whether the question has been put. Asked once; gone once answered,
    /// put away, or taken back.
    scene_quiet: Option<(String, String, bool)>,
    /// The scene being set (false) or ended (true) just now: its row says so.
    scene_busy: Option<(String, bool)>,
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
    /// The request for the services in use, made as Music opens.
    services_token: Option<u64>,
    /// The backend has said that they changed.
    services_told: bool,
    /// Seconds since the services were last asked for Now Playing's logo,
    /// and how long to wait before asking again while it is missing.
    services_age: f32,
    services_wait: f32,
    /// TuneIn's place for local radio, and its city; and the read under
    /// way.
    radio_location: (String, String),
    radio_location_token: Option<u64>,
    /// The queue in edit mode: a song's row asks what to do with it.
    queue_edit: bool,
    /// The room's queue was edited here (a song removed or moved, or all
    /// cleared) since it was last replaced: Play from Here asks first.
    queue_edited: bool,
    /// The Play from Here waiting on that question.
    replace_ask: Option<Action>,
    /// The list being edited (CR300's Edit at a list's foot), and the row
    /// being renamed.
    lib_edit: Option<Kind>,
    lib_naming: Option<(LibList, Item)>,
    /// The changes to such lists the speakers have been told of, and what to
    /// say once each is made; those to a playlist's songs apart.
    lib_sent: HashMap<u64, String>,
    changes: playlist_edit::Changes,
    /// The songs of the queue as read, by their place in it.
    queue_items: std::collections::BTreeMap<u32, Item>,
    /// The song after the one playing, as read from the queue: the room,
    /// its place, and its words; and the read under way.
    next_song: Option<(String, u32, String)>,
    /// The song before the one playing, likewise.
    prev_song: Option<(String, u32, String)>,
    prev_token: Option<(u64, String, u32)>,
    /// Rooms ticked or unticked in Group Rooms that the speakers have not
    /// yet said they joined or left: what was asked, and for how long.
    group_wanted: HashMap<String, (bool, f32)>,
    /// Seconds until a next song that came back failed or empty is asked
    /// for again.
    next_retry: f32,
    /// The rating buttons of what plays, and the reading of them asked for.
    ratings: Option<Ratings>,
    ratings_token: Option<(u64, String, i64)>,
    /// A picture of the household with no speakers in it, come while
    /// speakers were known, and how long it has waited: the player
    /// stepping from one access point to the next loses them for a moment,
    /// and the screen keeps the ones it knew until they are back or this
    /// has gone on too long.
    held_empty: Option<(Box<State>, f32)>,
    /// The network the player was on has been forgotten: the household is
    /// set aside here until the player is on a network again, and the
    /// screen a new player starts on is shown meanwhile.
    forgotten: Option<(String, Box<State>)>,
    next_token: Option<(u64, String, u32)>,
    /// Seconds since the app started, and when the key in hand was pressed,
    /// if that is known better than by the frame.
    uptime: f64,
    pressed_at: Option<f64>,
    /// How the wheel is being turned down a list.
    wheel: Wheel,
    spin: Option<Spin>,
    /// How long ago the last spin went to its letter.
    landed: f32,
    /// How long the row on the line has been there, and which it is, for
    /// its words coming in.
    pub(crate) say_age: f32,
    /// How long the language page's flag has been moving, for its sway
    /// and the light across its folds.
    pub(crate) flag_time: f32,
    /// Seconds the networks' page has been looking, for its dots.
    pub(crate) looking_time: f32,
    say_on: (u64, usize),
    /// Seconds Now Playing's menu has been up with nothing touched.
    menu_idle: f32,
    /// The screen is dimmed, left alone: nothing moves on it (the ring's
    /// halo, the style's picture, the playing bars) until it is lit again.
    pub(crate) dimmed: bool,
    /// The wait before the player itself sleeps.
    rest: rest::Rest,
    reach: reach::Reach,
    /// Seconds the room in hand has not been playing.
    silent_for: f32,
    /// How far the rows have dimmed under the letters, 0 to 1.
    pub(crate) spin_dim: f32,
    /// Letter indexes asked for, by the list they are for.
    letter_tokens: HashMap<u64, u64>,
    /// On the clock, the chip the wheel is on: Snooze (0) or Stop (1).
    pub(crate) clock_chip: usize,
    /// The controller is locked: nothing but the power key held answers.
    pub locked: bool,
    sleep_token: Option<u64>,
    /// Every room's sleep timer as last read: the room and the seconds
    /// left, when read; the read under way; and the room whose timer is
    /// being chosen, when it is not the one in hand.
    sleep_all: Vec<(String, i64)>,
    sleep_all_at: i64,
    sleep_all_token: Option<u64>,
    /// How long until the sleep timers shown are read again.
    sleep_read_in: f32,
    /// The Sonos account, once the backend has said: whether it is signed
    /// in, and with which email.
    pub(crate) account: Option<(bool, String)>,
    /// The account's answer awaited, and whether it is for a sign-in or
    /// sign-out (which change what the speakers can say) or only a look.
    account_token: Option<(u64, bool)>,
    /// What went wrong signing in or out, in the backend's words.
    account_error: String,
    /// The email typed, while the password is asked for.
    account_email: String,
    sleep_for: Option<String>,
    /// The settings a room's speakers report, for its page; the read or
    /// change awaited, and which room a keyboard names.
    room_extras: Option<(String, serde_json::Value)>,
    room_tokens: HashMap<u64, String>,
    /// What each speaker says of itself (`/api/players/ID/details`), for
    /// its About page: its picture, color and Max Volume.
    pub(crate) player_details: HashMap<String, serde_json::Value>,
    details_tokens: HashMap<u64, String>,
    entry_room: Option<String>,
    /// What each system's speakers have waiting, by household, and the
    /// reads awaited.
    speaker_updates: HashMap<String, serde_json::Value>,
    update_tokens: HashMap<u64, String>,
    /// The systems Online Updates is asking about since it opened.
    updates_looking: HashSet<String>,
    /// Seconds since Online Updates was first drawn, below zero until it is.
    updates_open: f32,
    /// The music services as last read (the backend's households), the
    /// sign-in under way, and the answers awaited.
    pub(crate) services: serde_json::Value,
    removing_service: String,
    /// How the service removal shown on its page went: nothing yet while
    /// it runs, then done or the reason it failed.
    removal: Option<Result<(), String>>,
    link_code: String,
    link: Option<Link>,
    /// The services that have refused a sign-in from here, by system and id.
    /// That is learned when one is picked, and no service is asked before.
    no_sign_in: HashSet<(String, i64)>,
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
    /// Seconds from one refresh of the screen to the next (`set_refresh`).
    refresh: f32,
    /// The system under the app, its name and release, where the host says.
    system: Option<String>,
    /// The words of the song in hand, once looked up, by its key; and the lookup out.
    pub(crate) lyrics: Option<(String, lyrics::Answer)>,
    lyrics_token: Option<(u64, String)>,
    /// The song whose length is waited for, and for how long it has been.
    lyrics_wait: (String, f32),
    /// Seconds since a hand last turned the lyrics.
    lyrics_hand: f32,
    /// The line of the words last pressed, the song it is of, and the
    /// seconds it is still held on the line. A speaker takes whole seconds,
    /// so the song lands a little before the line pressed, in the one ahead
    /// of it (Sonora's noteJump).
    pub(crate) lyrics_jump: Option<(usize, String, f32)>,
    /// The time now, seconds since 1970 in UTC, as the host last said.
    now_utc: i64,
    /// A library folder being removed: its system and id, marked on its
    /// row until the speakers no longer list it.
    share_removing: Option<(String, String)>,
    /// On the volume page, the room (or the group, `true`) whose bar the
    /// wheel has hold of.
    pub(crate) mixer_held: Option<(String, bool)>,
    /// How long ago the clock's ring last moved, for its 400 ms fade.
    pub(crate) ring_age: f32,
    /// The offset from UTC the speakers keep, once read, and the read out.
    speaker_offset: Option<i32>,
    time_token: Option<u64>,
    time_asked: f32,
    /// The style faded out of, and how much of it is still showing.
    fading: Option<(usize, f32)>,
    /// That style as it was worn, and how many panes of glass there have been.
    gone: Style,
    panes: u64,
    /// The style chosen, while it is not on yet.
    coming: Option<Coming>,
    art: HashMap<ImageId, (Art, u64)>,
    failing: pictures::Failing,
    covers: pictures::Covers,
    frame: u64,
    /// Seconds into the track, counted locally between reports.
    pub(crate) position: f32,
    pub(crate) volume_shown: f32,
    /// How far the volume bar has risen into view, 0 to 1.
    pub(crate) volume_rise: f32,
    /// How far the battery's percentage has come in, 0 to 1.
    pub(crate) percent_open: f32,
    /// Where the charging battery's glint is in its round, in seconds.
    glint_time: f32,
    levels: levels::Levels,
    sending: Vec<sending::Sending>,
    pub(crate) toast: String,
    update: Update,
    /// What the version found changes, as the releases' notes say it.
    update_changes: String,
    pub(crate) wifi: Wifi,
    /// The host has said something about Wi-Fi: it is the one that joins
    /// networks.
    wifi_known: bool,
    /// The host joins Wi-Fi itself, so the network comes before the speakers.
    wifi_expected: bool,
    /// The backend was asked to look for speakers on the network the
    /// player is on now.
    search_asked: bool,
    /// How long the screen that finds the speakers has been searching with
    /// Wi-Fi up.
    searching_for: f32,
    /// How long the backend has looked on this network and had no speakers
    /// to tell of, and how long since it was last asked to look.
    none_for: f32,
    search_age: f32,
    wifi_requests: Vec<wifi::Request>,
    /// What Bluetooth has, once the host has said; none on a player without it.
    bluetooth: Option<crate::bluetooth::Bluetooth>,
    bt_requests: Vec<crate::bluetooth::Request>,
    /// Wired headphones are in the player's jack; none where the player
    /// cannot tell, or has not said yet.
    headphones: Option<bool>,
    /// The player's FM tuner, on a player that has one.
    fm: Option<crate::fm::Fm>,
    fm_requests: Vec<crate::fm::Request>,
    /// The wheel has turned on the band's page since it came up, so the
    /// tuner follows it.
    fm_dialing: bool,
    /// The Wi-Fi screen on the stack was put there unasked, at this depth.
    wifi_shown: Option<usize>,
    pub(crate) toast_left: f32,
    /// The message replaced or run out, going, and the time it has left.
    pub(crate) toast_leaving: Option<(String, String, f32)>,
    /// A notice's title over its words; a notice is not timed, and stays
    /// until put away.
    pub(crate) toast_title: String,
    pub(crate) toast_timed: bool,
    /// Wheel detents in a row in one direction, and how long since the last.
    wheel_run: (i32, u32, f32),
    pub(crate) clock: String,
    pub(crate) battery: Option<f32>,
    /// Power is coming in by cable: a bolt in the battery.
    pub(crate) charging: bool,
    /// The charger is at work: with the cable in it may still have stopped.
    filling: bool,
    /// What it charges with, where the player can tell, for Debug.
    power: Option<Power>,
    /// Whether the cable has been looked at yet since the app started.
    cable_known: bool,
    /// The style in motion, running, and the frame it last made.
    pub(crate) motion: Option<motion::Engine>,
    motion_frame: u64,
    motion_run: MotionRun,
    motion_page: MotionPage,
    /// Where frames are drawn away from the tick, once the host asks for
    /// it, and which engine they are for.
    motion_worker: Option<motion::worker::Worker>,
    motion_generation: u64,
    /// Whether each tick has the picture whole, as it stands then.
    motion_whole: bool,
    /// How much of the style's moving picture shows (1, all), and the
    /// frame it waits for before it shows again: a record is put back in
    /// its sleeve while Now Playing moves, and the frames drawn before
    /// then still show it out.
    motion_veil: f32,
    /// Where the light on the arc goes from the arc's leftmost point, and
    /// its size.
    glint_at: (f32, f32, f32, f32),
    veil_until: Option<u64>,
    /// The clock the playing bars move to, running while any are shown.
    pub(crate) beat: f32,
    /// What it was when the screen was last drawn.
    beat_drawn: f32,
    /// Where the light that runs along the song's progress is in its
    /// round, in seconds.
    pub(crate) glint: f32,
    /// The page turned from, while it fades.
    pub(crate) ghost: std::cell::RefCell<Option<Ghost>>,
    /// Frames the page turned from waits, whole, before it fades: the new
    /// page is drawn first (CR300 waits two).
    pub(crate) ghost_wait: std::cell::Cell<u8>,
    /// Now Playing's lines as last drawn, the seconds since they came, and
    /// how far each one too long for its place travels when it moves.
    pub(crate) scroll_lines: std::cell::RefCell<String>,
    pub(crate) scroll_time: std::cell::Cell<f32>,
    pub(crate) scroll_runs: std::cell::RefCell<Vec<Option<f32>>>,
    /// The last frame drawn, and the page it was.
    pub(crate) last_frame: std::cell::RefCell<LastFrame>,
    /// The arc, where the page turned to has it elsewhere than the last.
    pub(crate) arc_move: std::cell::Cell<Option<ArcMove>>,
    /// Where in this frame's drawing the rows are, with the arc they hang on.
    pub(crate) rows_cmds: std::cell::Cell<Option<(usize, usize)>>,
    /// The still backdrop behind the page turned from, and how much of it was
    /// seen then.
    pub(crate) ghost_ground: std::cell::Cell<Option<(u64, f32)>>,
    /// Seconds since Now Playing came in from Home, while its lines come in.
    pub(crate) came_in: f32,
    last_top: (usize, bool),
    /// Now Playing moving to the whole screen (true) or to beside its menu,
    /// and how long it has been moving.
    pub(crate) stage_move: Option<(bool, f32)>,
    /// The cover moving between its place beside Now Playing's menu and
    /// its place on the lyrics page (true: to the lyrics page), and for
    /// how long it has (CR300's artFly, at STAGE_MOVE's pace).
    pub(crate) cover_fly: Option<(bool, f32)>,
    /// Where in this frame's drawing the song's cover is, and where it was
    /// in the last frame's, so the page fading out does not show a second.
    pub(crate) cover_cmds: std::cell::Cell<Option<(usize, usize)>>,
    pub(crate) last_cover: std::cell::Cell<Option<(usize, usize)>>,
    /// The menu was in front at the last turn of the page.
    menu_was: bool,
    /// The menu's rows as last drawn, which slide away after it closes.
    pub(crate) menu_rows: std::cell::RefCell<Vec<crate::draw::Cmd>>,
    /// How far the audio's tags are open, 0 to 1.
    pub(crate) format_open: f32,
    dirty: bool,
    shown_second: i64,
    /// The screen coming on, while it plays.
    pub(crate) boot: Option<crate::boot::Boot>,
    /// What is under the wordmark on a player with no network yet.
    pub(crate) setup: Option<crate::setup::Setup>,
    /// It is on its way off the screen with the wordmark.
    setup_went: bool,
    /// The ring of rooms, between frames.
    pub(crate) home: crate::ring::Home,
    /// The rooms' pictures, in the colors they were last made in.
    room_icons: crate::room_icon::Tinted,
    row_glyphs: crate::row_glyph::Tinted,
    stand_ins: stand_in::Tinted,
    /// What each rating icon was last cut from: its color, and which putting
    /// of its picture and of the picture of its button's other state.
    rating_cuts: HashMap<ImageId, (u32, u8, u64, Option<u64>)>,
    offer: offer::Offer,
    usage: usage::Statistics,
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
    } else if art.starts_with("/api/services/logo/") {
        // A service's logo, which the backend sizes itself.
        format!("{art}?size={}", size.clamp(20, 512))
    } else if art.starts_with("/api/art?") {
        format!("{art}&s={size}")
    } else {
        format!("/api/art?u={}&s={size}", encode(art))
    }
}

impl App {
    /// The app for one player (`device::Profile`), whose screen it draws for.
    pub fn new(mut settings: Settings, device: crate::device::Profile) -> App {
        crate::device::use_profile(&device);
        if settings.now_dim > 0 && settings.keep_now == 0 {
            settings.keep_now = if settings.now_dim_sleep == 0 { ALWAYS } else { settings.now_dim_sleep.max(KEEP_NOW[1]) };
        }
        (settings.now_dim, settings.now_dim_sleep) = (0, 0);
        let speaker_offset = settings.speaker_offset;
        let mut app = App {
            device,
            glint_time: 0.0,
            percent_open: if settings.battery_percent { 1.0 } else { 0.0 },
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
            shelves: HashMap::new(),
            held_replies: Vec::new(),
            sounds: Vec::new(),
            images: Images::default(),
            worn: style::ALL[style::BASIC_BLACK],
            worn_from: (usize::MAX, None),
            highlight: None,
            tried: None,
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
            room_stand_in: false,
            home_turned: false,
            doom_poll: 0.0,
            doom: None,
            doom_out: Vec::new(),
            new_alarm_clock: None,
            alarm_draft: None,
            alarm_reads: None,
            alarm_saving: None,
            failures: HashMap::new(),
            key_click: false,
            key_repeat: false,
            info_tokens: HashMap::new(),
            info_text: None,
            said_tokens: HashMap::new(),
            link_needed: HashMap::new(),
            browse_system: None,
            browse_lines: (serde_json::Value::Null, String::new(), String::new()),
            city_peeks: HashMap::new(),
            picked: None,
            new_playlist: None,
            scenes: serde_json::Value::Null,
            scene_tokens: HashMap::new(),
            scenes_token: None,
            scenes_due: true,
            scene_quiet: None,
            scene_busy: None,
            scene_form: None,
            scene_tried: false,
            scene_music: Vec::new(),
            scene_music_token: None,
            save_over: Vec::new(),
            save_over_token: None,
            sleep_left: None,
            services_token: None,
            services_told: false,
            services_age: 0.0,
            services_wait: SERVICES_FIRST_WAIT,
            radio_location: (String::new(), String::new()),
            radio_location_token: None,
            queue_edit: false,
            queue_edited: false,
            replace_ask: None,
            lib_edit: None,
            lib_naming: None,
            lib_sent: HashMap::new(),
            changes: Default::default(),
            queue_items: Default::default(),
            locked: false,
            clock_chip: 0,
            uptime: 0.0,
            pressed_at: None,
            wheel: Wheel::default(),
            spin: None,
            landed: LETTER_PRESS,
            spin_dim: 0.0,
            say_age: 0.0,
            flag_time: 0.0,
            looking_time: 0.0,
            dimmed: false,
            rest: Default::default(),
            reach: Default::default(),
            silent_for: SONG_GAP,
            menu_idle: 0.0,
            say_on: (0, 0),
            letter_tokens: HashMap::new(),
            next_song: None,
            prev_song: None,
            prev_token: None,
            group_wanted: HashMap::new(),
            next_retry: 0.0,
            ratings: None,
            ratings_token: None,
            held_empty: None,
            forgotten: None,
            next_token: None,
            sleep_token: None,
            sleep_all: Vec::new(),
            sleep_all_at: 0,
            sleep_all_token: None,
            sleep_read_in: SLEEP_READ_EVERY,
            account: None,
            account_token: None,
            account_error: String::new(),
            account_email: String::new(),
            sleep_for: None,
            room_extras: None,
            room_tokens: HashMap::new(),
            player_details: HashMap::new(),
            details_tokens: HashMap::new(),
            entry_room: None,
            speaker_updates: HashMap::new(),
            update_tokens: HashMap::new(),
            updates_looking: HashSet::new(),
            updates_open: 0.0,
            services: serde_json::Value::Null,
            removing_service: String::new(),
            removal: None,
            no_sign_in: HashSet::new(),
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
            refresh: 1.0 / 60.0,
            system: None,
            lyrics: None,
            lyrics_token: None,
            lyrics_wait: (String::new(), 0.0),
            lyrics_hand: f32::MAX,
            lyrics_jump: None,
            now_utc: 0,
            share_removing: None,
            mixer_held: None,
            ring_age: 1.0,
            speaker_offset,
            time_token: None,
            time_asked: f32::MAX,
            fading: None,
            gone: style::ALL[style::BASIC_BLACK],
            panes: 0,
            coming: None,
            art: HashMap::new(),
            failing: Default::default(),
            covers: Default::default(),
            frame: 0,
            position: 0.0,
            volume_shown: 0.0,
            volume_rise: 0.0,
            levels: Default::default(),
            sending: Vec::new(),
            toast: String::new(),
            update: Update::Unknown,
            update_changes: String::new(),
            wifi: Wifi::default(),
            wifi_known: false,
            wifi_expected: false,
            search_asked: false,
            searching_for: 0.0,
            none_for: 0.0,
            search_age: 0.0,
            wifi_requests: Vec::new(),
            bluetooth: None,
            bt_requests: Vec::new(),
            headphones: None,
            fm: None,
            fm_requests: Vec::new(),
            fm_dialing: false,
            wifi_shown: None,
            toast_left: 0.0,
            toast_leaving: None,
            toast_title: String::new(),
            toast_timed: true,
            wheel_run: (0, 0, 0.0),
            clock: String::new(),
            battery: None,
            charging: false,
            filling: false,
            power: None,
            cable_known: false,
            motion: None,
            motion_frame: 0,
            motion_run: MotionRun::default(),
            motion_page: MotionPage::default(),
            motion_worker: None,
            motion_generation: 0,
            motion_whole: false,
            motion_veil: 1.0,
            glint_at: (0.0, 0.0, 0.0, 0.0),
            veil_until: None,
            beat: 0.0,
            beat_drawn: 0.0,
            glint: 0.0,
            ghost: Default::default(),
            ghost_wait: Default::default(),
            scroll_lines: Default::default(),
            scroll_time: Default::default(),
            scroll_runs: Default::default(),
            last_frame: Default::default(),
            arc_move: Default::default(),
            rows_cmds: Default::default(),
            ghost_ground: Default::default(),
            came_in: f32::MAX,
            last_top: (1, false),
            stage_move: None,
            cover_fly: None,
            cover_cmds: Default::default(),
            last_cover: Default::default(),
            menu_was: false,
            menu_rows: Default::default(),
            format_open: 0.0,
            dirty: true,
            shown_second: -1,
            boot: None,
            setup: None,
            setup_went: false,
            home: crate::ring::Home::default(),
            room_icons: crate::room_icon::Tinted::default(),
            row_glyphs: crate::row_glyph::Tinted::default(),
            stand_ins: Default::default(),
            rating_cuts: HashMap::new(),
            offer: Default::default(),
            usage: Default::default(),
        };
        app.settings.style %= style::ALL.len();
        app.room = app.settings.room.clone();
        let rooms = app.new_list(Kind::Rooms, String::new(), String::new());
        app.stack.push(Screen::List(rooms));
        app.wear();
        // Coming on: a buzz in the hand, and the name over the screen. Its
        // sound comes when the name rises off the screen.
        app.host_actions.push(HostAction::Rumble(BOOT_RUMBLE_MS, 0xffff));
        crate::splash::load(&mut app.images);
        app.boot = Some(crate::boot::Boot::start(&mut app.images));
        app
    }

    /// The screen coming on as it is `age` seconds in, from the start, to
    /// look at it.
    pub fn boot_at(&mut self, age: f32) {
        let mut boot = crate::boot::Boot::start(&mut self.images);
        let waiting = self.connecting_shown();
        let mut gone = 0.0;
        while gone + 0.05 <= age {
            if !boot.tick(0.05, waiting) {
                return;
            }
            gone += 0.05;
        }
        boot.tick(age - gone, waiting);
        self.boot = Some(boot);
    }

    /// Leave out the screen coming on, for a run that looks at the app at
    /// once (a snapshot) or a test.
    pub fn skip_boot(&mut self) {
        // The buzz goes with it.
        self.host_actions.retain(|a| !matches!(a, HostAction::Rumble(..)));
        if self.boot.take().is_some() {
            self.dirty = true;
        }
    }

    // ---- what the host reads and sets ----

    /// What the screen should be after `idle` seconds with no key pressed.
    /// Lyrics keep it lit at its brightness, and the screen that looks for
    /// the speakers does for a while. Anywhere else it goes dark after the
    /// time chosen, except that Now Playing, if the owner has asked and while
    /// music plays, then dims and stays on for a time of its own.
    pub fn shade(&self, idle: f32) -> Shade {
        let (sleep, keep) = (self.display_sleep(self.charging), self.keep_now(self.charging));
        let timer = |seconds: u32| if seconds > 0 && idle >= seconds as f32 { Shade::Dark } else { Shade::Lit };
        // Locked, the screen only says so, and how to unlock it, however long
        // or short it stays on for a page.
        if self.locked {
            return if idle >= LOCK_SHOWN { Shade::Dark } else { Shade::Lit };
        }
        // Still looking for the speakers: the screen stays on to say how
        // that goes, but not for good, as they may be out of reach.
        if self.connecting_shown() {
            return timer(SEARCH_LIT);
        }
        match self.top() {
            Screen::List(l) if l.kind == Kind::Lyrics => Shade::Lit,
            Screen::Now if keep > 0 && self.silent_for < SONG_GAP => match timer(sleep) {
                Shade::Dark if keep == ALWAYS || idle < sleep as f32 + keep as f32 => Shade::Dim,
                shade => shade,
            },
            _ => timer(sleep),
        }
    }

    /// Plugged in, which is what this player has for a cradle.
    pub fn docked(&self) -> bool {
        self.charging
    }

    /// The battery's charge, 0 to 1, where it is known.
    pub fn battery(&self) -> Option<f32> {
        self.battery
    }

    fn display_sleep(&self, docked: bool) -> u32 {
        if docked { self.settings.display_sleep_docked } else { self.settings.display_sleep }
    }

    fn keep_now(&self, docked: bool) -> u32 {
        if docked { self.settings.keep_now_docked } else { self.settings.keep_now }
    }

    fn keep_now_label(&self, seconds: u32) -> String {
        if seconds == ALWAYS { self.t(Key::AlwaysWords).to_owned() } else { sleep_label(self.locale(), seconds) }
    }

    /// The host dimmed the screen, or lit it again.
    pub fn set_dimmed(&mut self, on: bool) {
        if on != self.dimmed {
            self.dimmed = on;
            self.dirty = true;
            if !on {
                self.touched();
            }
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
        let requests = self.reach_lets_go();
        self.usage_asked(&requests);
        requests
    }

    /// Now Playing is about to move: a record out of its sleeve goes back
    /// in at once, the frames that show it out are dropped, and the picture
    /// is hidden until frames drawn without it come.
    fn sleeve_record(&mut self) {
        let goal = self.now_cover_goal();
        let Some(engine) = self.motion.as_mut().filter(|e| e.sleeves()) else { return };
        engine.sleeve(goal);
        self.motion_generation += 1;
        self.motion_run.held.clear();
        self.veil_until = Some(self.motion_frame + 2);
    }

    /// How much of the style's moving picture shows.
    pub(crate) fn motion_veil(&self) -> f32 {
        self.motion_veil
    }

    /// What a style in motion is told: where the screen is, and how the music
    /// goes.
    fn motion_want(&self) -> motion::Want {
        let playing = self.controlled().is_some_and(|z| now_lines::playing(&z.transport));
        let song = self.controlled().and_then(|z| {
            let length = Some(now_lines::duration(&z.transport)).filter(|d| *d > 0.0)?;
            Some(((self.position / length).min(1.0), if z.transport.is_playing && !z.transport.position_waiting { 1.0 / length } else { 0.0 }))
        });
        let (lens, quiet) = match self.top() {
            Screen::List(_) => (true, false),
            Screen::Now => (false, false),
            Screen::Entry(_) | Screen::Clock | Screen::Slider(_) | Screen::Picker(_) | Screen::Game => (false, true),
        };
        let (art, ring) = match self.now_cover_place() {
            // While a record is in its sleeve for the move, its cover is
            // already where it is going; it comes out once the cover is there.
            Some(_) if self.veil_until.is_some() && self.motion.as_ref().is_some_and(|e| e.sleeves()) => (self.now_cover_goal(), None),
            // As Home leaves for Now Playing, the cover among the rooms is the
            // one there is until it has grown into that page's place.
            place if self.leaving().is_some() => (None, place),
            place => (place, self.home_cover_place()),
        };
        motion::Want { lens, quiet, art, ring, playing, song, hours: (self.local_now().rem_euclid(86_400), self.locale() == 0), utc: self.now_utc, waiting: self.connecting() }
    }

    /// What plays, for a style in motion: its cover once that is here, its
    /// album, and the room.
    fn motion_subject(&self) -> (Option<ImageId>, String, String) {
        let (album, room) = self.controlled().map(|z| (now_lines::motion_subject(&z.transport).to_owned(), z.uuid.clone())).unwrap_or_default();
        (self.cover().now.here(), album, room)
    }

    /// The style in motion: told what the screen shows and what plays, a
    /// step on, and a new frame made of it. Whether the screen is to be drawn
    /// again, for it or because it is anyway.
    fn run_motion(&mut self, dt: f32, mut draw: bool) -> bool {
        // Hidden while Now Playing moves with a record in its sleeve, and
        // until the frames drawn since come; then shown again.
        if self.veil_until.is_some_and(|f| self.motion_frame >= f) && self.stage_move.is_none() {
            self.veil_until = None;
        }
        let veil = if self.veil_until.is_some() { 0.0 } else { 1.0 };
        if self.motion_veil != veil {
            let step = dt / if veil > self.motion_veil { 0.3 } else { 0.08 };
            self.motion_veil = if veil > self.motion_veil { (self.motion_veil + step).min(1.0) } else { (self.motion_veil - step).max(0.0) };
            draw = true;
        }
        let want = self.motion_want();
        let quiet = want.quiet;
        let (cover, album, room) = self.motion_subject();
        // Less time for the picture while the list glides, so its frames come on time.
        let budget = if self.gliding() { MOTION_BUDGET_GLIDING_MS } else { MOTION_BUDGET_MS };
        let ground = self.style().ground_bottom.hex();
        let depth = self.page_depth();
        let images = &self.images;
        let Some(engine) = &mut self.motion else { return draw };
        engine.subject(cover.and_then(|id| images.get(id).map(|image| (id, image))), &album, &room);
        // With another cover on the page than there was, or with none, the
        // picture is another at once. The last there was goes as its page does.
        let page = &mut self.motion_page;
        if engine.set_otherwise(&want) {
            page.number += 1;
            page.time = if depth < page.depth { PAGE_CLOSE } else { PAGE_OPEN };
            engine.start_over();
        }
        page.depth = depth;
        engine.step(dt, &want);
        let (w, h) = engine.size(crate::view::screen_w() as u32, crate::view::screen_h() as u32);
        let (refresh, slack) = (self.refresh, REFRESH_SLACK * self.refresh);
        let whole = (MOTION_WHOLE * refresh).max(drawing(self.settings.frame_rate, refresh)) + slack;
        let m = &mut self.motion_run;
        m.age += dt;
        m.since_offer += dt;
        m.since_glint += dt;
        if m.fade < 1.0 {
            let far = m.fade * m.period + dt;
            (m.fade, m.rest) = if far > m.period - slack { (1.0, (far - m.period).max(0.0)) } else { (far / m.period, 0.0) };
        } else {
            m.rest += dt;
        }
        // How long the frame that comes now took, if one does.
        let took = m.since_offer;
        let (wait, least) = (engine.wait(), engine.least());
        // The frame to go on to, if there is one; how long it takes to fade
        // in, and how much of that has passed already. One that takes no time
        // is shown whole.
        let frame = if self.motion_frame == 0 || self.motion_whole {
            // The first frame at once, so that the style is seen at once.
            Some((engine.first(w, h, quiet, ground, motion::CORES), 0.0, 0.0, page.number))
        } else if let Some(worker) = &mut self.motion_worker {
            // Frames drawn on their own thread: take one that is done (and
            // for this style), and offer the next no sooner than the picture
            // needs it, which for most leaves the cores nothing to do in
            // between. While the wheel or the page moves it, that is at once.
            // While another style is made ready there, this one stands still.
            let generation = self.motion_generation;
            let alone = self.coming.is_none();
            let done = if alone { worker.take() } else { None };
            let done = done.filter(|(g, _)| *g == generation).and_then(|(_, done)| if let Done::Frame(image, of) = done { Some((image, of)) } else { None });
            let came = done.is_some();
            m.held.extend(done);
            let gap = motion_gap(wait, least, self.settings.frame_rate, refresh);
            let due = m.asked != page.number || gap.map_or(came || took >= MOTION_WORKER_GAP, |gap| took > gap - slack);
            if alone && !worker.busy() && due {
                worker.offer(generation, engine, w, h, quiet, Of { after: took, page: page.number });
                (m.since_offer, m.asked) = (0.0, page.number);
            }
            (m.awaited, m.busy) = (worker.awaited(), worker.busy());
            if wait.is_none() || m.held.back().is_some_and(|(_, of)| of.page != m.page) {
                // The newest at once, over the time it took. (The first one
                // the wheel moves comes long after the last: the next will
                // not.)
                #[cfg(test)]
                {
                    m.got = m.held.iter().fold(m.got, |got, (_, of)| (got.0 + of.after, of.after));
                }
                let newest = m.held.pop_back();
                m.held.clear();
                if newest.is_some() {
                    (m.rest, m.late) = (0.0, false);
                }
                let period = m.age.min(took).max(refresh);
                newest.map(|(image, of)| if period <= whole { (image, 0.0, 0.0, of.page) } else { (image, period, dt.min(period), of.page) })
            } else {
                // Each in its turn, over the time that lies between it and
                // the last: so the picture moves on evenly, however unevenly
                // its frames get done. One that follows closely waits that
                // long and is then shown whole. (Where a drawing of the screen
                // took too long, those it kept from the screen are passed
                // over.)
                let mut next = None;
                while m.fade >= 1.0 && m.held.front().is_some_and(|(_, of)| of.after > whole || m.rest > of.after - slack) {
                    let Some((image, Of { after, page })) = m.held.pop_front() else { break };
                    #[cfg(test)]
                    {
                        m.got = (m.got.0 + after, after);
                    }
                    let over = if m.late { m.rest.min(dt) } else { m.rest };
                    if after > whole {
                        let period = if m.held.is_empty() { after } else { after * MOTION_CATCH_UP };
                        next = Some((image, period, over.min(period), page));
                        break;
                    }
                    m.rest = if m.late { 0.0 } else { (m.rest - after).max(0.0) };
                    m.late = false;
                    next = Some((image, 0.0, 0.0, page));
                }
                m.late = m.fade >= 1.0 && next.is_none() && m.held.is_empty() && gap.is_some_and(|gap| gap > whole || m.rest > gap - slack);
                next
            }
        } else {
            // A few rows a tick, as many as fit the time a tick can spare.
            let rows = ((budget / m.row_ms.max(0.01)) as u32).clamp(1, h);
            let started = std::time::Instant::now();
            let frame = engine.work(w, h, quiet, rows);
            let spent = started.elapsed().as_secs_f32() * 1000.0;
            m.row_ms = m.row_ms * 0.8 + spent / rows as f32 * 0.2;
            frame.map(|image| (image, m.age.max(0.03), 0.0, page.number))
        };
        let fresh = frame.is_some();
        if let Some((frame, period, over, of)) = frame {
            // The first for a page that has the picture otherwise is there
            // whole, under the last for the page before.
            let turned = self.motion_frame > 0 && of != m.page;
            m.page = of;
            m.age = 0.0;
            if period > 0.0 && !turned {
                m.period = period.clamp(0.01, 4.0);
                m.fade = (over / m.period).min(1.0);
                m.rest = 0.0;
                // What the screen still lacks of the last one counts as well.
                m.drawn -= 1.0;
                // Where they come as soon as they can, each drawing of the
                // screen has one, and it need not be known how far apart they
                // are.
                let was = self.images.get(page.name(self.motion_frame)).filter(|_| wait.is_some() || m.period > MOTION_AT_ONCE);
                m.step = was.map_or(1.0, |was| motion::fade_step(was, &frame)).min(FADE_GAP / m.period);
            } else {
                (m.fade, m.drawn) = (1.0, 0.0);
            }
            if turned {
                self.images.remove(page.name(self.motion_frame + 2));
                page.left = Some((page.name(self.motion_frame), page.time, page.time));
                page.names ^= 1;
                (0..3).for_each(|n| self.images.remove(page.name(n)));
            }
            // Three names in turn: the frame shown, the one it fades from, and
            // one free, so the screen sees each new frame as new.
            self.motion_frame += 1;
            self.images.insert(page.name(self.motion_frame), frame);
            self.images.remove(page.name(self.motion_frame + 1));
        }
        // While the wheel or the page moves it, every drawing counts.
        draw |= wait.is_none() || (m.fade < 1.0 && m.fade - m.drawn >= m.step) || (m.fade >= 1.0 && m.drawn < 1.0);
        // The light on the arc goes with another drawing if one comes soon,
        // and what is under it may be moving. Between frames far apart it
        // goes on by itself.
        let lasts = if wait.is_none() { MOTION_WORKER_GAP } else { m.glint_lasts };
        let glint_due = m.since_glint >= if draw { 0.7 * lasts } else { lasts } && engine.glint_shown() > 0.004;
        if fresh || glint_due {
            self.make_glint();
        }
        draw || glint_due || (fresh && self.glint().is_some())
    }

    /// When the picture in motion has something to do next: a step of the
    /// frame that fades in, one to ask for or to take, or the light on the arc.
    /// None where none is shown.
    fn motion_wake(&self) -> Option<f32> {
        if self.coming.is_some() {
            return Some(0.0);
        }
        if self.style().picture == Picture::None || self.dimmed || matches!(self.top(), Screen::Game) {
            return None;
        }
        let veil = if self.veil_until.is_some() { 0.0 } else { 1.0 };
        let wait = self.motion.as_ref().and_then(|engine| engine.wait()).filter(|_| self.motion_frame > 0 && self.motion_worker.is_some() && self.motion_veil == veil);
        let least = self.motion.as_ref().map_or(0.0, |engine| engine.least());
        let Some(gap) = motion_gap(wait, least, self.settings.frame_rate, self.refresh).filter(|_| wait.is_some()) else { return Some(0.0) };
        let m = &self.motion_run;
        if m.page != self.motion_page.number {
            return Some(0.0);
        }
        let whole = (MOTION_WHOLE * self.refresh).max(drawing(self.settings.frame_rate, self.refresh)) + REFRESH_SLACK * self.refresh;
        let step = if m.fade < 1.0 {
            // The next step of the fade, which may lie in the frame after.
            let goal = m.drawn + m.step;
            match m.held.front() {
                Some((_, of)) if goal > 1.0 && of.after > whole => (1.0 - m.fade) * m.period + (goal - 1.0) * of.after,
                _ => (goal.min(1.0) - m.fade) * m.period,
            }
        } else {
            m.held.front().map_or(gap, |(_, of)| of.after) - m.rest
        };
        // A frame that is late is looked for at every refresh.
        let next = if m.awaited && m.late {
            0.0
        } else if m.busy {
            gap
        } else {
            gap - m.since_offer
        };
        let glint = if self.glint().is_some() { m.glint_lasts - m.since_glint } else { gap };
        Some(step.min(next).min(glint).max(0.0))
    }

    /// The light on the arc made again, for where it has got to and the
    /// picture it now lies over.
    fn make_glint(&mut self) {
        self.motion_run.since_glint = 0.0;
        let arc = self.arc_drawn();
        let Some(engine) = &self.motion else { return };
        self.motion_run.glint_lasts = engine.glint_lasts().clamp(MOTION_GLINT.0, MOTION_GLINT.1);
        let frame = self.images.get(self.motion_page.name(self.motion_frame));
        let (x0, y0) = arc.unwrap_or((crate::view::screen_w() / 2.0, crate::view::screen_h() / 2.0));
        let made = engine.glint(|x, y| {
            let Some(frame) = frame else { return [0; 3] };
            let at = |v: f32, whole: f32, n: u32| ((v / whole * n as f32).max(0.0) as u32).min(n - 1);
            let i = ((at(y0 + y, crate::view::screen_h(), frame.h) * frame.w + at(x0 + x, crate::view::screen_w(), frame.w)) * 4) as usize;
            [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2]]
        });
        match made {
            Some((image, x, y)) => {
                self.glint_at = (x, y, image.w as f32 * 2.0, image.h as f32 * 2.0);
                self.images.insert(motion::GLINT_ID, image);
            }
            None => {
                self.images.remove(motion::GLINT_ID);
            }
        }
    }

    /// The arc's leftmost point, as the last frame had it.
    fn arc_drawn(&self) -> Option<(f32, f32)> {
        self.last_frame.borrow().cmds.iter().find_map(crate::drum::arc_of).map(|(x, y, _)| (x, y))
    }

    /// The light on the arc, if there is any to draw: where it goes from
    /// the arc's leftmost point, its size, and how much of it shows.
    pub(crate) fn glint(&self) -> Option<((f32, f32, f32, f32), f32)> {
        let shown = self.motion.as_ref()?.glint_shown() * self.motion_veil;
        (shown > 0.004 && self.images.contains(motion::GLINT_ID)).then_some((self.glint_at, shown))
    }

    /// Draw the frames of a style in motion on a thread of their own,
    /// shared among `threads` cores, instead of a few rows each tick.
    pub fn draw_motion_apart(&mut self, threads: usize) {
        self.motion_worker = Some(motion::worker::Worker::start(threads.max(1)));
    }

    /// Have the picture of a style in motion drawn whole at each tick from now
    /// on, as it stands then and however long that takes: for a film or a
    /// single frame of the screen, whose time is not the clock's.
    pub fn draw_motion_whole(&mut self) {
        self.motion_whole = true;
    }

    /// Wait for the style's next frame, if one is being drawn: a test's time
    /// is not the clock's.
    #[cfg(test)]
    pub fn settle_motion(&mut self) {
        if let Some(worker) = &mut self.motion_worker {
            worker.settle();
        }
    }

    /// How far the picture in motion has got, as the screen shows it, in
    /// seconds from its first frame on.
    #[cfg(test)]
    pub fn motion_got(&self) -> f32 {
        let m = &self.motion_run;
        m.got.0 - (1.0 - m.fade) * m.got.1
    }

    /// The frames of the style in motion to draw: the one fading in, how
    /// far it is in, and the one it fades in over.
    pub(crate) fn motion_frame(&self) -> Option<(ImageId, f32, Option<ImageId>)> {
        let (id, was) = (self.motion_page.name(self.motion_frame), self.motion_page.name(self.motion_frame + 2));
        if self.motion.is_none() || !self.images.contains(id) {
            return None;
        }
        let fade = self.motion_run.fade;
        Some((id, fade, (fade < 1.0 && self.images.contains(was)).then_some(was)))
    }

    /// The picture as it last was on the page turned from, where the new one
    /// has it otherwise, and how much of it still shows.
    pub(crate) fn motion_left(&self) -> Option<(ImageId, f32)> {
        self.motion_page.left.map(|(id, left, time)| (id, 1.0 - crate::ease::ease(1.0 - left / time)))
    }

    /// The song in hand, to look up.
    fn lyrics_song(&self) -> Option<lyrics::Song> {
        self.controlled().and_then(|z| lyrics::song_of(&z.transport))
    }

    /// Look up the words of the song in hand, unless they are known or
    /// being looked up, or the owner has not agreed to it. Returns whether
    /// they are looked up now.
    fn want_lyrics(&mut self) -> bool {
        // A song on its way may not have its own length yet, and the words
        // are looked up by that as well.
        if !self.settings.lyrics_agreed || self.on_its_way() {
            return false;
        }
        let Some(song) = self.lyrics_song() else { return false };
        let key = song.key();
        if self.lyrics.as_ref().is_some_and(|(k, _)| *k == key) || self.lyrics_token.as_ref().is_some_and(|(_, k)| *k == key) {
            return false;
        }
        // Timed words are picked by the song's length, which is about to come.
        if song.unmeasured {
            if self.lyrics_wait.0 != key {
                self.lyrics_wait = (key, 0.0);
                return false;
            }
            if self.lyrics_wait.1 < LYRICS_LENGTH_WAIT {
                return false;
            }
        }
        let token = self.next_id;
        self.next_id += 1;
        self.lyrics_token = Some((token, key));
        self.requests.push(Request::Lyrics { token, song });
        true
    }

    /// The lines of timed words, with a line of music before the singing
    /// when the singing starts late. None for a song they can't follow.
    fn timed_lines(&self) -> Option<Vec<(f32, String)>> {
        let song = self.lyrics_song().filter(lyrics::Song::followed)?;
        match &self.lyrics {
            Some((k, Answer::Timed(lines, _))) if *k == song.key() => {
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
            return vec![Entry::new(t(Key::LyricsAgree), Action::LyricsAgree), Entry::new(t(Key::Cancel), Action::Cancel)];
        }
        let Some(song) = self.lyrics_song() else { return vec![note(Key::LyricsNone)] };
        let answer = match &self.lyrics {
            Some((k, a)) if *k == song.key() => a,
            _ => return vec![Entry::waits(t(Key::LyricsLoading))],
        };
        match answer {
            Answer::Timed(..) if song.followed() => {
                self.timed_lines()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(at, words)| {
                        // A break in the singing is a note; a long line goes on below.
                        let parts = if words.is_empty() { vec!["\u{266a}".to_owned()] } else { lyrics::wrap(&words, fits) };
                        let entry = Entry::new(parts[0].clone(), Action::SeekTo(at));
                        if parts.len() > 1 { entry.detail(parts[1..].join(" ")) } else { entry }
                    })
                    .collect()
            }
            Answer::Plain(text) | Answer::Timed(_, text) => {
                // That these are not timed, and where they came from, is said
                // in the left column.
                let mut rows = Vec::new();
                for line in text.lines() {
                    if line.trim().is_empty() {
                        rows.push(Entry::new("", Action::None));
                    } else {
                        rows.extend(lyrics::wrap(line.trim(), fits).into_iter().map(|w| Entry::new(w, Action::None)));
                    }
                }
                rows
            }
            Answer::Instrumental => vec![note(Key::LyricsInstrumental)],
            Answer::None => vec![note(Key::LyricsNone)],
            Answer::Error => vec![note(Key::LyricsError)],
        }
    }

    /// What the lyrics page says under the song at its left, as CR300
    /// does: that the words are not timed, when they are not, and where
    /// words of either kind came from.
    pub(crate) fn lyrics_notes(&self) -> (Option<&'static str>, Option<&'static str>) {
        match (&self.lyrics, self.lyrics_song()) {
            (Some((k, a)), Some(song)) if self.settings.lyrics_agreed && *k == song.key() => match a {
                Answer::Timed(..) if song.followed() => (None, Some(self.t(Key::LyricsCredit))),
                Answer::Plain(_) | Answer::Timed(..) => (Some(self.t(Key::LyricsUntimed)), Some(self.t(Key::LyricsCredit))),
                _ => (None, None),
            },
            _ => (None, None),
        }
    }

    /// What a page under Settings is for, for the column at its left and at
    /// that of the row that opens it.
    fn page_words(&self, kind: &Kind) -> Option<String> {
        let key = match kind {
            Kind::Scenes | Kind::SceneMenu(_) | Kind::SceneEdit | Kind::SceneSystem(_) | Kind::SceneRooms(_) | Kind::SceneTones(_) | Kind::SceneTone(..) | Kind::SceneMusicKind(_) | Kind::SceneMusic(_) | Kind::SceneSource(_) | Kind::SceneMode(_) | Kind::SceneDelay(_) | Kind::SceneSleep(_) => Key::SayScenes,
            Kind::AlarmsTimers(_) | Kind::Alarms | Kind::Sleep | Kind::AlarmEdit | Kind::AlarmAdvanced | Kind::AlarmRoom | Kind::AlarmFrequency | Kind::AlarmLength | Kind::AlarmMusic => Key::SayAlarms,
            Kind::Controller => Key::SayController,
            Kind::SoundsPage => Key::SaySounds,
            Kind::PowerSettings => Key::SayPowerWords,
            Kind::HapticsChoices => Key::SayHapticsWords,
            Kind::Styles => Key::SayStyle,
            Kind::ControllerAdvanced => Key::SayAdvanced,
            Kind::Account => Key::AccountBlurb,
            Kind::Languages => Key::SayLanguageWords,
            Kind::PowerAsk(true) => Key::RestartText,
            Kind::PowerAsk(false) => Key::TurnOffWords,
            Kind::SourceSystems | Kind::Sources(_) => Key::SaySources,
            Kind::Library(_) | Kind::Shares(_) => Key::SayLibraryWords,
            Kind::Compilations(_) => Key::SayCompilations,
            Kind::FolderSorts => Key::SaySortFoldersWords,
            Kind::ServicesMenu(_) | Kind::MyServices(_) | Kind::AvailableServices(_) => Key::SayServicesWords,
            Kind::RoomList(_) => Key::SayRooms,
            Kind::RoomNames(_) => Key::SayRoomNameWords,
            Kind::RoomIcons(_) => Key::SayRoomIconWords,
            Kind::RoomEq(_) | Kind::RoomChoice(_, RoomField::SpeechLevel | RoomField::Eq(_)) => Key::SayEqWords,
            Kind::RoomChoice(_, RoomField::LineInLevel) => Key::SayLineInWords,
            Kind::RoomChoice(_, RoomField::AutoplayRoom) => Key::SayAutoplayWords,
            Kind::PlayerColor(_) => Key::SayColorWords,
            Kind::TimeSystems | Kind::SysTime(_) | Kind::SysZones(_) | Kind::SysDateFormat(_) | Kind::SysTimeFormat(_) | Kind::TimeZones => Key::SayTime,
            Kind::Wifi | Kind::NetworkMenu(_) => Key::SayWifiWords,
            Kind::Bluetooth | Kind::BtDevice(_) => Key::SayBluetoothWords,
            Kind::Output => Key::SayOutput,
            Kind::AboutSonora => Key::SayAboutPocketWords,
            Kind::Licenses => Key::SayLicensesWords,
            Kind::Usage => Key::SayUsage,
            Kind::UsageAsk => Key::UsageAsk,
            Kind::UpdateOffer => {
                let Update::Available(version) = &self.update else { return None };
                return Some(strings::fill(self.t(Key::AppUpdateWords), &[("version", version)]));
            }
            _ => return None,
        };
        Some(self.t(key).to_owned())
    }

    /// The words at a list's left about the row on the line: its own, else
    /// what the page it opens is for, else what this page is for. Nothing
    /// where the page has something else to show there.
    pub(crate) fn side_words(&self, list: &ListScreen) -> String {
        let row = list.focused();
        if let Some(own) = row.map(|e| &e.say).filter(|s| !s.is_empty()) {
            return own.clone();
        }
        // The networks page says it is looking; the languages have a flag,
        // with these words under it.
        if matches!(list.kind, Kind::Wifi | Kind::Languages) {
            return String::new();
        }
        let opened = || match row.map(|e| &e.action) {
            Some(Action::Open(kind, _)) => self.page_words(kind),
            _ => None,
        };
        // (Settings itself has no words: its every row has.)
        let Some(here) = self.page_words(&list.kind).or_else(|| (list.kind == Kind::Settings).then(String::new)) else { return String::new() };
        if !self.prose(list).is_empty() { String::new() } else { opened().unwrap_or(here) }
    }

    /// The paragraph a list shows beside its choices, if any.
    pub(crate) fn prose(&self, list: &ListScreen) -> String {
        if list.kind == Kind::Lyrics && !self.settings.lyrics_agreed {
            return self.t(Key::LyricsNotice).to_owned();
        }
        if let Some(words) = self.link_needed.get(&list.id) {
            return words.clone();
        }
        // What a page has to say is said beside its rows, if it has any.
        if !list.message.is_empty() && !list.entries.is_empty() {
            return list.message.clone();
        }
        match &list.kind {
            Kind::Info => return self.info_prose(list),
            Kind::SceneEdit => return self.scene_side(),
            // Nothing to choose: CR300 says so.
            Kind::SceneMusic(_) if !list.loading && list.entries.is_empty() => return self.t(Key::SceneNoMusic).to_owned(),
            // No scenes yet: CR300's notice, over the row that adds one.
            Kind::Scenes if !list.loading && list.entries.len() == 1 => return format!("{}\n{}", self.t(Key::ScenesNone), self.t(Key::ScenesNoneBody)),
            Kind::Mixer => return self.mixer_prose(list),
            Kind::Account => {
                let signed = match &self.account {
                    Some((true, email)) if self.account_token.is_none() => strings::fill(self.t(Key::SignedInAs), &[("email", email)]),
                    _ => String::new(),
                };
                // Who is signed in, or what went wrong, comes first: the
                // column is too short for all of it after the explanation.
                return [&signed, &self.account_error, self.t(Key::AccountBlurb), self.t(Key::AccountOptional)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
            }
            Kind::RoomEq(uuid) if self.zone(uuid).is_some_and(|z| z.fixed_output) => return self.t(Key::EqFixed).to_owned(),
            Kind::RoomPair(uuid) => return self.t(if self.pair_candidates(uuid).is_empty() { Key::NoPairCandidates } else { Key::PairWith }).to_owned(),
            Kind::RoomPairAsk(left, right) => {
                let name = |u: &str| self.zone(u).map(|z| z.name.clone()).unwrap_or_default();
                return strings::fill(self.t(Key::PairBody), &[("left", &name(left)), ("right", &name(right))]);
            }
            Kind::RoomSeparateAsk(uuid) => return strings::fill(self.t(Key::SeparateBody), &[("room", &self.zone(uuid).map(|z| z.name.clone()).unwrap_or_default())]),
            Kind::RoomResetAsk(uuid) => return format!("{} - {}", self.t(Key::MusicEq), self.zone(uuid).map(|z| z.name.as_str()).unwrap_or("")),
            Kind::ServiceMenu(..) => return self.t(Key::SelectFollowing).to_owned(),
            Kind::SaveQueueHow => return self.t(Key::QueueChooseName).to_owned(),
            Kind::SaveQueueAsk(_, title) => return strings::fill(self.t(Key::QueueSaveOverAsk), &[("name", title)]),
            Kind::SearchAll(_) if self.all_tokens.is_empty() && self.all_found.iter().all(|s| s.rows.is_empty()) => return self.t(Key::SearchAllNone).to_owned(),
            Kind::PowerAsk(true) => return self.t(Key::RestartText).to_owned(),
            Kind::PowerAsk(false) => return self.t(Key::TurnOffWords).to_owned(),
            Kind::Doom | Kind::DoomLeave => return self.doom_prose(&list.kind),
            Kind::LocalRefused(detail) | Kind::Said(detail) => return detail.clone(),
            Kind::LocalNeedsLink { service, .. } => return strings::fill(self.t(Key::LocalNeedsLink), &[("service", service)]),
            Kind::About => return self.about_prose(),
            Kind::Licenses => return crate::notices::words().to_owned(),
            Kind::UsageSent => return self.usage_sent(),
            Kind::UpdateChanges => return crate::notices::changes(&self.update_changes, |version| strings::fill(self.t(Key::VersionOf), &[("version", version)])),
            Kind::Library(household) => {
                let error = self.library.get(household).and_then(|l| l.get("index_error")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                return if error.is_empty() { String::new() } else { strings::fill(self.t(Key::IndexError), &[("error", &error)]) };
            }
            Kind::Shares(_) => return self.t(Key::SharesHead).to_owned(),
            Kind::ShareHow(_) => return self.t(Key::AddShareHow).to_owned(),
            Kind::ShareAdded(_) => return self.t(Key::ShareAdded).to_owned(),
            Kind::ScanAsk(_) => return self.t(Key::ScanAsk).to_owned(),
            Kind::ForgetNetworkAsk(name) => return strings::fill(self.t(Key::ForgetAskWords), &[("name", name)]),
            Kind::Bluetooth => return self.bluetooth_prose(),
            Kind::FmRadio => return self.fm_prose(),
            Kind::FmTune => return if self.headphones == Some(true) { String::new() } else { self.t(Key::FmAntenna).to_owned() },
            Kind::BtForgetAsk(address) => return self.bt_forget_prose(address),
            Kind::BtPairAsk => return self.bt_pair_prose(),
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
            Kind::ServiceRemoving => {
                return match &self.removal {
                    None => self.t(Key::ServiceRemoving).to_owned(),
                    Some(Ok(())) => self.t(Key::ServiceRemoved).to_owned(),
                    Some(Err(why)) => why.clone(),
                };
            }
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
            Kind::SceneQuiet => return strings::fill(self.t(Key::SceneQuietBody), &[("name", self.scene_quiet.as_ref().map_or("", |q| q.1.as_str()))]),
            Kind::InfoText { .. } => return self.info_text.clone().unwrap_or_default(),
            Kind::AlarmUseMusic => return self.t(Key::UseMusic).to_owned(),
            Kind::AlarmDelete => return self.t(Key::AlarmDeleteAsk).to_owned(),
            Kind::AlarmLeave => return self.t(Key::AlarmSaveAsk).to_owned(),
            Kind::Sleep => return self.t(Key::SleepHint).to_owned(),
            Kind::LineIn if list.entries.is_empty() => return self.t(Key::LineInNone).to_owned(),
            _ => {}
        }
        if list.kind == Kind::ConfirmClear {
            return self.t(Key::ClearQueueAsk).to_owned();
        }
        if list.kind == Kind::ConfirmStop {
            return self.t(Key::NoRoomsAsk).to_owned();
        }
        if list.kind == Kind::QueueEdited {
            return self.t(Key::QueueEditedBody).to_owned();
        }
        String::new()
    }

    /// The line being sung: the one just pressed until the song is seen in
    /// it, or a few seconds pass.
    fn line_sung(&self, lines: &[(f32, String)]) -> Option<usize> {
        let at = lyrics::line_at(lines, self.position);
        match &self.lyrics_jump {
            Some((line, song, _)) if *line < lines.len() && self.lyrics_song().is_some_and(|s| s.key() == *song) => Some(*line),
            _ => at,
        }
    }

    /// Keep the line being sung on the line, unless a hand has just put
    /// the words somewhere else. `now` brings it there at once.
    fn follow_lyrics(&mut self, now: bool) {
        let Some(lines) = self.timed_lines() else { return };
        if !now && self.lyrics_hand < LYRICS_HOLD {
            return;
        }
        let at = self.line_sung(&lines).unwrap_or(0);
        if let Some(Screen::List(list)) = self.stack.last_mut() {
            if list.kind == Kind::Lyrics && list.drum.focus() != at {
                if now {
                    list.jump(at);
                } else {
                    list.glide(at);
                }
                self.dirty = true;
            }
        }
    }

    /// Tell the app the time: seconds since 1970, UTC.
    pub fn set_clock(&mut self, now_utc: i64) {
        // A new second moves the clock's ring, and the sleep timer's count.
        let counting = matches!(self.top(), Screen::Clock) || matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::AlarmsTimers(_)) && (self.sleep_left.is_some() || !self.sleep_all.is_empty() || self.local_sleep_left().is_some()));
        // A scene's time left counts down on its page.
        let scene_clock = matches!(self.top(), Screen::List(l) if l.kind == Kind::Scenes)
            && self.scenes.get("active").and_then(|a| a.as_object()).is_some_and(|a| a.values().any(|v| v.get("ends").is_some_and(|e| !e.is_null())));
        if now_utc != self.now_utc && scene_clock {
            self.now_utc = now_utc;
            return self.redo_scene_list();
        }
        if now_utc != self.now_utc && counting {
            self.dirty = true;
            self.ring_age = 0.0;
            if !matches!(self.top(), Screen::Clock) {
                self.now_utc = now_utc;
                return self.refresh(|_| false);
            }
        }
        self.now_utc = now_utc;
    }

    /// What is left on the room's sleep timer, counted down from the last
    /// reading.
    /// What plays after this song, for Now Playing: the queue's next song,
    /// or what a Connect session says comes next.
    pub(crate) fn next_up(&self) -> Option<String> {
        if self.is_local() {
            return self.local_next_words();
        }
        let zone = self.controlled()?;
        let t = now_lines::without_addresses(&zone.transport);
        if self.on_lyrics() {
            return self.beside(&self.next_song, now_lines::lyrics_around(&t).1);
        }
        match now_lines::next_track(&t) {
            now_lines::Next::Said(words) => Some(words),
            now_lines::Next::Queue(at) => self.beside(&self.next_song, Some(at)),
            now_lines::Next::None => None,
        }
    }

    /// What played before this song in the queue, for the line over the
    /// next one's.
    pub(crate) fn previous_up(&self) -> Option<String> {
        if self.is_local() {
            return self.local_previous_words();
        }
        let zone = self.controlled()?;
        let t = &zone.transport;
        let at = if self.on_lyrics() { now_lines::lyrics_around(t).0 } else { now_lines::previous_track(t) };
        self.beside(&self.prev_song, at)
    }

    fn on_lyrics(&self) -> bool {
        matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics)
    }

    /// The words read for the queue's song at `at` (from 0) of the room in
    /// hand, if that is the song `read` holds.
    fn beside(&self, read: &Option<(String, u32, String)>, at: Option<u32>) -> Option<String> {
        let zone = self.controlled()?;
        let at = at.filter(|at| *at < zone.transport.queue_length)?;
        let (room, place, words) = read.as_ref()?;
        (*room == zone.uuid && *place == at + 1 && !words.is_empty()).then(|| words.clone())
    }

    /// A long list in letter order, other than an album's or a playlist's
    /// own songs: one a fast spin goes through by letters.
    fn lettered(list: &ListScreen) -> bool {
        let kind_ok = match &list.kind {
            Kind::Browse(id) => !id.starts_with("SQ:"),
            Kind::Service { .. } | Kind::Favorites | Kind::Playlists | Kind::SavedRadio => true,
            _ => false,
        };
        let collection = list.subject.as_deref().is_some_and(|page| matches!(collection(page), "album" | "playlist"));
        // In one laid out in shelves the rows are not where the letters are
        // said to be.
        let long = || list.total > crate::letters::LONG_LIST || list.listed().nth(crate::letters::LONG_LIST).is_some();
        kind_ok && !collection && list.shift == list.heads && long()
    }

    /// Ask where each letter starts in a long list just read.
    fn ask_letters(&mut self, at: usize) {
        let Some(Screen::List(list)) = self.stack.get(at) else { return };
        if !Self::lettered(list) {
            return;
        }
        let zone = encode(&self.browse_room());
        let path = match &list.kind {
            Kind::Browse(id) if id.starts_with("A:") && id.len() > 2 => format!("/api/browse/letters?object_id={}&zone={zone}", encode(id)),
            Kind::Service { sid, item } => format!("/api/services/{sid}/letters?item={}&zone={zone}{}", encode(item), search::as_account(&list.account)),
            _ => return,
        };
        let token = self.next_id;
        self.next_id += 1;
        self.letter_tokens.insert(token, list.id);
        self.requests.push(Request::Get { token, path });
    }

    /// A detent `way` on a list, `fast` while the wheel is being spun: true
    /// if it went to the letters.
    fn spin_letters(&mut self, way: i32, fast: bool) -> bool {
        let Some(Screen::List(list)) = self.stack.last() else { return false };
        let on = self.spinning();
        if on.is_none() && !(fast && Self::lettered(list)) {
            return false;
        }
        let starts = list.letter_starts();
        if starts.is_empty() {
            return false;
        }
        let letter = match on {
            Some(spin) => crate::letters::step(starts, spin.letter, way),
            None => crate::letters::letter_at(starts, list.drum.focus()),
        };
        // Each fades in, as CR300's do, but not one after another faster than
        // that takes: none of them would be seen.
        let age = on.filter(|spin| spin.letter == letter || spin.rest < LETTER_IN).map_or(0.0, |spin| spin.age);
        self.spin = Some(Spin { list: list.id, letter, age, rest: 0.0 });
        self.dirty = true;
        true
    }

    /// The letters, while the list they are of is in front.
    pub(crate) fn spinning(&self) -> Option<&Spin> {
        self.spin.as_ref().filter(|spin| matches!(self.top(), Screen::List(list) if list.id == spin.list))
    }

    /// Done with the letters: the list goes to the one the wheel is on.
    fn land(&mut self) {
        let Some(spin) = self.spin.take() else { return };
        self.wheel = Wheel::default();
        self.landed = 0.0;
        self.go_to_letter(spin.letter);
    }

    /// Go to where a letter starts: at once if it has been read, else to
    /// its place, the rows before it held empty until read.
    pub(crate) fn go_to_letter(&mut self, letter: char) {
        let Some(Screen::List(list)) = self.stack.last_mut() else { return };
        let Some(target) = crate::letters::place_of(list.letter_starts(), letter) else { return };
        if target >= list.entries.len() || list.entries[target].hole {
            let rows = (list.total + list.heads).max(target + 1);
            while list.entries.len() < rows {
                list.entries.push(Entry::hole());
            }
            list.next = None;
            list.jump(target);
            list.sought = Some(letter);
            if !list.fetching {
                let Some(Screen::List(mut list)) = self.stack.pop() else { return };
                let start = target - list.heads;
                self.fetch(&mut list, start);
                self.stack.push(Screen::List(list));
            }
        } else {
            list.jump(target);
        }
        self.dirty = true;
    }

    /// The logo of the service `zone` plays from, as a backend path: its
    /// own system's first, any system's if that has none.
    pub(crate) fn service_logo(&self, zone: &Zone) -> Option<String> {
        let sid = zone.transport.service_id?;
        let home = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == zone.uuid)).map(|h| h.id.as_str()).unwrap_or("");
        let all = self.services.as_array()?;
        let icons = |h: &serde_json::Value| -> Vec<String> {
            ["in_use", "available"]
                .iter()
                .filter_map(|k| h.get(*k).and_then(|v| v.as_array()))
                .flatten()
                .filter(|s| s.get("id").and_then(|v| v.as_i64()) == Some(sid))
                .filter_map(|s| s.get("icon").and_then(|v| v.as_str()).filter(|i| !i.is_empty()).map(str::to_owned))
                .collect()
        };
        let own = all.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(home)).and_then(|h| icons(h).into_iter().next());
        own.or_else(|| all.iter().flat_map(icons).next()).map(|icon| art_path(&icon, LOGO_ART))
    }

    /// Now Playing is in front, or its menu with the song beside it.
    /// Whether the light runs along the song's progress: under a style in
    /// motion, on Now Playing, while the room plays.
    pub(crate) fn glint_shown(&self) -> bool {
        self.motion.is_some() && !self.dimmed && self.shows_now() && self.controlled().is_some_and(|z| z.transport.state == "PLAYING")
    }

    fn shows_now(&self) -> bool {
        matches!(self.top(), Screen::Now) || matches!(self.top(), Screen::List(l) if l.kind == Kind::NowMenu)
    }

    /// A rating button's icon to draw on the song's page, and how much larger
    /// its picture is than the icon in it: CR300's own drawing where it has
    /// one, in the screen's ink, or filled and in the accent once the rating
    /// is given; else the service's picture, once it has come.
    pub(crate) fn rating_icon(&self, button: &Rating) -> Option<(ImageId, f32)> {
        if let Some((index, given)) = crate::row_glyph::reaction(&button.icon) {
            let id = if given { crate::row_glyph::id(index, true) } else { crate::row_glyph::in_ink(index) };
            return Some((id, 40.0 / 22.0));
        }
        let id = Self::art_id(&stencil_path(&button.icon)) ^ GLYPH_OF;
        self.images.contains(id).then_some((id, 1.0))
    }

    /// The same for a row of the menu: at rest, and on the line.
    fn rating_marks(button: &Rating) -> (ImageId, ImageId) {
        let id = Self::art_id(&stencil_path(&button.icon));
        (id ^ GLYPH_REST, id ^ GLYPH_NEAR)
    }

    /// Cut the rating buttons' pictures that came, in the style's colors: a
    /// row's are those of the glyphs drawn here. This is looked at in every
    /// tick, and the pictures are read only where one of them or a color is
    /// new.
    fn cut_rating_icons(&mut self, ink: crate::color::Color, rest: crate::color::Color, near: crate::color::Color) {
        let ids: Vec<(ImageId, ImageId)> = self
            .rating_buttons()
            .iter()
            .filter(|b| crate::row_glyph::reaction(&b.icon).is_none())
            .flat_map(|b| [(b.icon.as_str(), b.toggled.as_str()), (b.toggled.as_str(), b.icon.as_str())])
            .filter(|(i, _)| !i.is_empty())
            .map(|(i, other)| (Self::art_id(&stencil_path(i)), Self::art_id(&stencil_path(other))))
            .collect();
        for (id, other) in ids {
            let Some(picture) = self.images.generation(id) else { continue };
            let twin = self.images.generation(other);
            let mut least = None;
            for (of, color) in [(GLYPH_OF, ink), (GLYPH_REST, rest), (GLYPH_NEAR, near)] {
                let made_of = (color.hex(), (color.a * 255.0) as u8, picture, twin);
                if self.rating_cuts.insert(id ^ of, made_of) == Some(made_of) {
                    continue;
                }
                // A given rating may be a disc with the icon cut out of it:
                // both are cut to the larger, so neither changes size when
                // pressed.
                let least = *least.get_or_insert_with(|| self.images.get(other).and_then(stencil_size).unwrap_or(0));
                if let Some(cut) = self.images.get(id).and_then(|image| stencil(image, color, least)) {
                    self.images.insert(id ^ of, cut);
                    self.dirty = true;
                }
            }
        }
    }

    /// The rating pictures to fetch: those CR300 has no drawing of, both
    /// ways each button can stand.
    fn rating_pictures(&self) -> Vec<(String, u32)> {
        let drawn = |b: &&Rating| crate::row_glyph::reaction(&b.icon).is_none();
        self.rating_buttons().iter().filter(drawn).flat_map(|b| [&b.icon, &b.toggled]).filter(|i| !i.is_empty()).map(|i| (stencil_path(i), RATING_ART)).collect()
    }

    /// The key the rating buttons of what a room plays are kept under.
    fn ratings_key(zone: &Zone) -> String {
        format!("{}|{}", zone.uuid, zone.transport.track_uri)
    }

    /// The rating buttons of what the room in hand plays (two at most, as
    /// CR300 shows them), once read for this song.
    pub(crate) fn rating_buttons(&self) -> &[Rating] {
        let Some(zone) = self.controlled() else { return &[] };
        match &self.ratings {
            Some(r) if r.key == Self::ratings_key(zone) && zone.transport.service_id == Some(r.sid) => &r.buttons[..r.buttons.len().min(2)],
            _ => &[],
        }
    }

    /// Read what the service says of the song that plays, while Now Playing
    /// shows: once a song, and one with rating buttons every ten seconds
    /// while it plays, as one may have been pressed elsewhere (CR300's
    /// useProviderMetadata). On a screen left alone that waits.
    fn want_ratings(&mut self) {
        if !self.shows_now() || self.ratings_token.is_some() || !self.have_state {
            return;
        }
        let local_path = if self.is_local() {
            match self.local_rating_path() {
                Some(path) => Some(path),
                None => return,
            }
        } else {
            None
        };
        // What is asked is about the song the room is on.
        if self.on_its_way() {
            return;
        }
        let Some(zone) = self.controlled() else { return };
        let t = &zone.transport;
        let Some(sid) = t.service_id.filter(|_| !t.track_uri.is_empty()) else { return };
        let key = Self::ratings_key(zone);
        let fresh = self.ratings.as_ref().is_some_and(|r| {
            let again = t.is_playing && !self.dimmed && (r.failed || !r.buttons.is_empty());
            r.key == key && (r.age < RATINGS_EVERY || !again)
        });
        if fresh {
            return;
        }
        let uuid = zone.uuid.clone();
        let token = self.next_id;
        self.next_id += 1;
        self.ratings_token = Some((token, key, sid));
        let path = local_path.unwrap_or_else(|| format!("/api/zones/{}/item-metadata", encode(&uuid)));
        self.requests.push(Request::Get { token, path });
    }

    /// Press rating button `n`: the service is told, its icon turns at
    /// once, and its message is shown.
    fn rate(&mut self, n: usize) {
        let Some(zone) = self.controlled() else { return };
        let uuid = zone.uuid.clone();
        let local = self.is_local();
        let derived = if local { self.local_item_id() } else { Self::item_of_uri(&zone.transport.track_uri) };
        let Some(r) = self.ratings.as_mut() else { return };
        let Some(button) = r.buttons.get_mut(n) else { return };
        if button.inert {
            return;
        }
        let item = if r.item.is_empty() { derived } else { r.item.clone() };
        if item.is_empty() {
            return;
        }
        let body = serde_json::json!({ "zone": uuid, "item_id": item, "rating": button.id }).to_string();
        let path = format!("/api/services/{}/rate", r.sid);
        if !button.toggled.is_empty() {
            std::mem::swap(&mut button.icon, &mut button.toggled);
        }
        let message = button.message.clone();
        // Read again shortly, for how the service now has it.
        r.age = RATINGS_EVERY - 2.0;
        let rating = button.id.to_string();
        if local {
            self.local_rate(&rating, 0);
        } else {
            self.post(path, body);
        }
        if !message.is_empty() {
            self.show_toast(message);
        }
        self.want_art();
        self.refresh(|_| false);
    }

    /// The service's item in a track's URI (`x-sonos-http:ITEM.ext?...`),
    /// for a service that does not say it otherwise.
    fn item_of_uri(uri: &str) -> String {
        let Some(rest) = uri.strip_prefix("x-sonos-http:") else { return String::new() };
        let head = rest.split('?').next().unwrap_or("");
        let head = match head.rsplit_once('.') {
            Some((stem, ext)) if !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
            _ => head,
        };
        crate::info::percent_decode(head).unwrap_or_default()
    }

    /// Take a new picture of the household.
    fn apply_snapshot(&mut self, state: Box<State>) {
        // The backend knows nothing of this player's own room: what it
        // plays is carried over, so a new picture of the speakers leaves
        // its track and its place as they were.
        let own = self.local.as_ref().and_then(|_| self.state.zones.iter().position(|z| z.uuid == LOCAL_UUID)).map(|i| self.state.zones.swap_remove(i));
        self.state = *state;
        if let Some(own) = own {
            self.state.zones.retain(|z| z.uuid != LOCAL_UUID);
            self.state.zones.push(own);
        }
        self.place_local();
        self.local_resume();
        self.keep_picked(None);
        self.keep_levels(None);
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
    }

    /// Take a room's new state.
    fn apply_zone(&mut self, zone: Box<Zone>) {
        let lead = self.controlled().map(|z| z.uuid.clone());
        let is_lead = lead.as_deref() == Some(zone.uuid.as_str());
        let uuid = zone.uuid.clone();
        match self.state.zones.iter_mut().find(|z| z.uuid == uuid) {
            Some(slot) => *slot = *zone,
            None => self.state.zones.push(*zone),
        }
        self.keep_picked(Some(&uuid));
        self.keep_levels(Some(&uuid));
        if is_lead {
            self.sync_position();
        }
        self.watch_alarms();
        self.refresh(|_| false);
    }

    /// A song chosen in the queue stays shown over what the room says
    /// until the room is on it; the room's own word is kept under it.
    /// `of` is the room whose word has come in, or none for all of them:
    /// another room's says nothing of this one.
    fn keep_picked(&mut self, of: Option<&str>) {
        let Some(picked) = self.picked.as_mut().filter(|p| of.is_none_or(|uuid| p.uuid == uuid)) else { return };
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == picked.uuid) else { return };
        if zone.transport.track_number == picked.number {
            self.picked = None;
            return;
        }
        if picked.over.is_some() {
            let Some(local) = self.local.as_ref().filter(|local| local.heads_for(picked.number)) else {
                self.picked = None;
                return self.refresh(|_| false);
            };
            let mut over = zone.clone();
            show_picked(&mut over.transport, picked);
            local_room::on_the_way(&mut over.transport, local.comes_in_paused());
            picked.over = Some(Box::new(over));
            return;
        }
        picked.real = zone.transport.clone();
        show_picked(&mut zone.transport, picked);
    }

    /// Song `number` of the queue of the room `uuid`, just chosen.
    fn pick_song(&self, uuid: String, number: u32, item: Item, system: String) -> Picked {
        let sid = item.service_id.filter(|sid| *sid > 0).unwrap_or_else(|| crate::info::sid_of(&item.uri));
        let name = if sid > 0 { self.service_name(sid) } else { String::new() };
        Picked { uuid, number, item, service: (sid, name, system), real: Transport::default(), over: None, age: 0.0 }
    }

    /// The room's own word again, once a chosen song has shown long enough,
    /// or on this device once it is no longer on its way.
    fn tick_picked(&mut self, dt: f32) -> bool {
        let Some(picked) = &mut self.picked else { return false };
        picked.age += dt;
        let shows = match &self.local {
            Some(local) if picked.over.is_some() => local.heads_for(picked.number),
            _ => picked.age < PICKED_WAIT,
        };
        if shows {
            return false;
        }
        let Some(picked) = self.picked.take() else { return false };
        if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == picked.uuid && picked.over.is_none()) {
            zone.transport = picked.real;
        }
        self.sync_position();
        self.refresh(|_| false);
        true
    }

    /// Ask the queue for the songs after and before this one, while Now
    /// Playing or the lyrics page shows them.
    fn want_next_song(&mut self) {
        if !(self.shows_now() || self.on_lyrics()) || self.is_local() {
            return;
        }
        let Some(zone) = self.controlled() else { return };
        let t = &zone.transport;
        let (before, after) = if self.on_lyrics() {
            now_lines::lyrics_around(t)
        } else {
            let after = match now_lines::next_track(t) {
                now_lines::Next::Queue(at) => Some(at),
                _ => None,
            };
            (now_lines::previous_track(t), after)
        };
        let (room, length) = (zone.uuid.clone(), t.queue_length);
        for (at, next) in [(after, true), (before, false)] {
            let Some(at) = at.filter(|at| *at < length) else { continue };
            let place = at + 1;
            let (read, asked) = if next { (&self.next_song, &self.next_token) } else { (&self.prev_song, &self.prev_token) };
            // Asked already, unless the answer was empty: a wake before the
            // network is back, or a backend still starting, is asked again.
            if asked.is_some() || read.as_ref().is_some_and(|(r, p, words)| *r == room && *p == place && (!words.is_empty() || self.next_retry > 0.0)) {
                continue;
            }
            let token = self.next_id;
            self.next_id += 1;
            let asked = Some((token, room.clone(), place));
            if next {
                self.next_token = asked;
            } else {
                self.prev_token = asked;
            }
            self.requests.push(Request::Get { token, path: format!("/api/queue/{}?start={at}&count=1", encode(&room)) });
        }
    }

    /// How this app says what plays: its language and its clock.
    pub(crate) fn say(&self) -> Say {
        Say { locale: self.locale(), utc_offset: self.utc_offset().unwrap_or(0) }
    }

    /// What the service says of the item `t` is, once read: the room in
    /// hand's, for the item it plays now.
    fn provider_for(&self, t: &Transport) -> Option<&Provider> {
        let zone = self.controlled()?;
        self.ratings.as_ref().filter(|r| r.key == Self::ratings_key(zone) && zone.transport.track_uri == t.track_uri).map(|r| &r.provider)
    }

    /// Whether Now Playing has something to show for the room in hand
    /// (CR300's `shown`).
    pub(crate) fn now_shown(&self) -> bool {
        let Some(zone) = self.controlled() else { return false };
        let t = now_lines::without_addresses(&zone.transport);
        now_lines::shown(&t, &now_lines::now_lines(&t, self.provider_for(&t), &self.say()))
    }

    /// Where the music comes from, and the place in the queue (CR300's
    /// source line).
    pub(crate) fn source_line(&self) -> String {
        let Some(zone) = self.controlled() else { return String::new() };
        now_lines::source_line(&zone.transport, self.now_shown(), &self.say())
    }

    /// The service playing, by its own name, or the kind of source.
    pub(crate) fn source_name(&self) -> String {
        self.controlled().map(|z| now_lines::source_name(&z.transport, &self.say())).unwrap_or_default()
    }

    /// Where the music in the queue comes from and the place in it, for
    /// the foot of the queue page.
    pub(crate) fn queue_from(&self) -> String {
        self.controlled().map(|z| now_lines::queue_from(&z.transport, &self.say())).unwrap_or_default()
    }

    /// The song and the artist the lyrics page names: those the words are
    /// looked up for (a station's are the ones its own text names), or the
    /// room's title and artist when there is no such song.
    pub(crate) fn lyrics_named(&self) -> (String, String) {
        match self.lyrics_song() {
            Some(song) => (song.title, song.artist),
            None => self.controlled().map(|z| (crate::model::words(&z.transport.title).to_owned(), crate::model::words(&z.transport.artist).to_owned())).unwrap_or_default(),
        }
    }

    /// The station a song comes from, where the page does not say it
    /// already (CR300's stationOf).
    pub(crate) fn station_line(&self) -> Option<String> {
        let zone = self.controlled()?;
        let t = now_lines::without_addresses(&zone.transport);
        Some(now_lines::station_line(&t, self.provider_for(&t), &self.say())).filter(|s| !s.is_empty())
    }

    pub(crate) fn sleep_running(&self) -> bool {
        self.sleep_seconds().is_some()
    }

    /// The volume shown is a group's: OK then opens every room's.
    pub(crate) fn volume_of_group(&self) -> bool {
        !self.doom_running() && self.controlled().is_some_and(|z| z.group_members.len() > 1)
    }

    /// Every room's sleep timer still running, and the seconds it has left.
    /// The player's own room keeps its timer here, and is listed with the
    /// speakers' (Sonora's sleepTimers).
    fn sleep_all_left(&self) -> Vec<(String, i64)> {
        let gone = self.now_utc - self.sleep_all_at;
        let speakers = self.sleep_all.iter().filter(|(u, _)| u != LOCAL_UUID).map(|(u, s)| (u.clone(), s - gone)).filter(|(_, s)| *s > 0);
        speakers.chain(self.local_sleep_left().map(|s| (LOCAL_UUID.to_owned(), s))).collect()
    }

    fn sleep_seconds(&self) -> Option<i64> {
        if self.is_local() {
            return self.local_sleep_left();
        }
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
        let at = self.locale().min(strings::DATE_PATTERN.len() - 1);
        let month_name = strings::MONTHS[at][(month as usize).clamp(1, 12) - 1];
        let date = strings::fill(strings::DATE_PATTERN[at], &[("w", self.t(day_key)), ("m", month_name), ("d", &day.to_string())]);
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
        // A speaker's: this player's own room has no clock to ask.
        let Some(uuid) = self.state.zones.iter().find(|z| z.uuid != LOCAL_UUID).map(|z| z.uuid.clone()) else { return };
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

    /// The owner wants the wheel's clicks.
    pub fn clicks(&self) -> bool {
        Wanted::from_setting(&self.settings.sounds).allows(Sound::Detent { soft: false })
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

    /// The style to have on: the one tried, or else the one kept.
    fn chosen_index(&self) -> usize {
        self.tried.unwrap_or(self.settings.style) % style::ALL.len()
    }

    /// The style on the screen, which is the one chosen as soon as that is
    /// ready.
    pub(crate) fn worn_index(&self) -> usize {
        self.worn_from.0.min(style::ALL.len() - 1)
    }

    /// The style being faded out of, with how much of it shows.
    pub(crate) fn fading(&self) -> Option<(usize, f32)> {
        self.fading.map(|(index, left)| (index, (left / STYLE_FADE).clamp(0.0, 1.0)))
    }

    /// The colors to draw in: those of the style that is on, with what is left
    /// in them of the one being faded out of.
    pub(crate) fn colors(&self) -> Style {
        let mut worn = self.worn;
        if let Some((before, left)) = self.highlight {
            worn.accent = worn.accent.lerp(before, (left / COVER_FADE).clamp(0.0, 1.0));
        }
        self.fading().map_or(worn, |(_, left)| worn.toward(&self.gone, left))
    }

    /// The colors of the pictures that are made in them (icons, the ring's
    /// gauge), which go over from the ones to the others half way.
    fn icon_colors(&self) -> Style {
        if self.fading().is_some_and(|(_, left)| left > 0.5) {
            return self.gone;
        }
        let before = self.highlight.filter(|(_, left)| *left > COVER_FADE / 2.0);
        Style { accent: before.map_or(self.worn.accent, |(accent, _)| accent), ..self.worn }
    }

    /// The name of the pane of glass of the style that is on.
    pub(crate) fn pane(&self) -> ImageId {
        crate::drum::PANE_ID + self.panes % 2
    }

    /// Put on the chosen style, if there is nothing to make it ready while the
    /// one before stays on (`dress`), and see to the highlight, which a style
    /// may take from the cover. Nothing happens if neither the style nor the
    /// cover has changed.
    fn wear(&mut self) {
        let index = self.chosen_index();
        let first = self.worn_from.0 >= style::ALL.len();
        if self.worn_from.0 != index && (first || self.motion_worker.is_none()) {
            let fitted = self.fitting(index, false).fit(motion::CORES);
            self.put_on(index, fitted);
        }
        let chosen = &style::ALL[self.worn_from.0];
        let cover = self.cover().now.here().filter(|_| chosen.accent_from_cover);
        if self.worn_from.1 != cover {
            let before = self.colors().accent;
            self.worn = *chosen;
            if let Some(accent) = cover.and_then(|id| self.images.get(id)).and_then(|image| style::cover_accent(image, chosen)) {
                self.worn.accent = accent;
            }
            // (A style just put on comes in as a whole, with its highlight.)
            let goes_over = !first && self.fading.is_none() && !self.dimmed && before != self.worn.accent;
            self.highlight = goes_over.then_some((before, COVER_FADE));
            self.worn_from.1 = cover;
            self.dirty = true;
        }
    }

    /// Where there is a thread for it, the chosen style is made ready there
    /// while the one before stays on, and put on once that is all the way in
    /// itself. Whether it was put on now.
    fn dress(&mut self) -> bool {
        if self.motion_worker.is_none() || self.worn_from.0 >= style::ALL.len() {
            return false;
        }
        let index = self.chosen_index();
        // While the wheel turns on, it has left the one it last rested on.
        let turning = matches!(self.stack.last(), Some(Screen::List(l)) if matches!(l.kind, Kind::StyleGroup(_))) && self.wheel_run.2 < STYLE_REST;
        if self.worn_from.0 == index || turning {
            // One given up before it was ready.
            if self.coming.take().is_some() {
                self.motion_generation += 1;
            }
            return false;
        }
        if self.coming.as_ref().is_none_or(|c| c.index != index) {
            let fitting = self.fitting(index, true);
            self.motion_generation += 1;
            self.coming = Some(Coming { index, generation: self.motion_generation, fitted: None });
            if let Some(worker) = &mut self.motion_worker {
                worker.fit(self.motion_generation, fitting);
            }
        }
        let (Some(coming), Some(worker)) = (&mut self.coming, &mut self.motion_worker) else { return false };
        while let Some((generation, done)) = worker.take() {
            if let Done::Fitted(fitted) = done {
                if generation == coming.generation {
                    coming.fitted = Some(fitted);
                }
            }
        }
        if self.fading.is_some() || coming.fitted.is_none() {
            return false;
        }
        let Some(fitted) = self.coming.take().and_then(|c| c.fitted) else { return false };
        self.put_on(index, *fitted);
        true
    }

    /// What it takes to make a style ready: with its first frame, for the
    /// screen as it is now, or without.
    fn fitting(&self, index: usize, first: bool) -> Fitting {
        let (y, mo, d) = zones::date_of(self.now_utc + self.utc_offset().unwrap_or(0) as i64 * 60);
        let scene = first.then(|| {
            let (cover, album, room) = self.motion_subject();
            let cover = cover.and_then(|id| self.images.get(id).map(|i| (id, Image { w: i.w, h: i.h, rgba: i.rgba.clone() })));
            Scene { want: self.motion_want(), cover, album, room }
        });
        Fitting { style: &style::ALL[index], day: format!("{y}-{mo}-{d}"), was: self.motion.clone(), scene }
    }

    /// Put a style on, once it is ready. The one before is kept until it has
    /// been faded out of; one faded out of earlier goes now.
    fn put_on(&mut self, index: usize, fitted: Fitted) {
        self.put_away();
        let was = self.worn_from.0;
        if was < style::ALL.len() {
            // One in motion as it last was.
            let last = self.motion_frame().filter(|_| self.motion_veil >= 1.0).map(|(id, ..)| id);
            if let Some(last) = last.and_then(|id| self.images.take(id)) {
                self.images.insert(motion::GONE_ID, last);
            }
            (self.fading, self.gone) = (Some((was, STYLE_FADE)), Style { accent: self.colors().accent, ..self.worn });
            self.highlight = None;
        }
        self.panes += 1;
        let seams = match fitted.seams {
            Some(seams) => [Some(seams.seam), seams.rest, seams.bare],
            None => [None, None, None],
        };
        let backdrops = [(style::calm_id(index), fitted.calm), (style::wall_id(index), fitted.wall), (style::home_id(index), fitted.home), (self.pane(), fitted.pane)];
        for (id, image) in backdrops.into_iter().chain(style::seam_ids(index).into_iter().zip(seams)) {
            match image {
                Some(image) => self.images.insert(id, image),
                None => self.images.remove(id),
            }
        }
        for id in (motion::FRAME_ID..motion::FRAME_ID + 6).chain([motion::GLINT_ID]) {
            self.images.remove(id);
        }
        self.motion_page.left = None;
        // A style in motion starts its picture, or goes on from the one
        // before; another stops it.
        self.motion = fitted.motion;
        let page = self.motion_page.number;
        self.motion_run = MotionRun { page, asked: page, ..Default::default() };
        self.motion_frame = 0;
        self.motion_generation += 1;
        if let Some(first) = fitted.first {
            self.motion_frame = 1;
            self.images.insert(self.motion_page.name(1), first);
        }
        (self.veil_until, self.motion_veil) = (None, 1.0);
        self.worn = style::ALL[index];
        self.worn_from = (index, None);
        self.dirty = true;
    }

    /// Put away the style that was faded out of.
    fn put_away(&mut self) {
        self.images.remove(motion::GONE_ID);
        self.images.remove(self.pane() ^ 1);
        if let Some((gone, _)) = self.fading.take().filter(|(gone, _)| *gone != self.worn_from.0) {
            for id in [style::calm_id(gone), style::wall_id(gone), style::home_id(gone)].into_iter().chain(style::seam_ids(gone)) {
                self.images.remove(id);
            }
        }
    }

    pub fn locale(&self) -> usize {
        strings::locale_index(&self.settings.locale)
    }

    pub fn t(&self, key: Key) -> &'static str {
        strings::text(self.locale(), key)
    }

    /// What the style at this place in `style::ALL` shows, in a few words.
    pub(crate) fn style_about(&self, index: usize) -> &'static str {
        strings::STYLES[self.locale()][index % style::ALL.len()]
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
            // Alarms & Timers has it in a row as well, which goes over with
            // the status line's.
            if self.stack.iter().any(|s| matches!(s, Screen::List(l) if matches!(l.kind, Kind::AlarmsTimers(_)))) {
                self.refresh(|_| false);
            }
        }
    }

    /// Draw on the next tick whether or not anything changed.
    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// The host's news about Wi-Fi. With no connection the networks are
    /// shown unasked; they go away again once one is joined.
    pub fn set_wifi(&mut self, wifi: Wifi) {
        if !self.wifi_known {
            self.wifi_known = true;
            self.dirty = true;
        }
        let wifi = self.wifi_since(wifi);
        if wifi == self.wifi {
            return;
        }
        // Until the radio has let it go, it may still say it is on the
        // network just forgotten.
        let wifi = match &self.forgotten {
            Some((name, _)) if wifi.connected.as_ref() == Some(name) => Wifi { connected: None, link: None, ..wifi },
            _ => wifi,
        };
        let joined = self.wifi.connected.is_none() && wifi.connected.is_some();
        self.wifi = wifi;
        if joined {
            if let Some((_, state)) = self.forgotten.take() {
                self.apply_snapshot(state);
            }
        }
        if self.wifi.connected.is_none() {
            self.searching_for = 0.0;
            self.none_for = 0.0;
        }
        // The networks are never put over what is on the screen unasked: a
        // player carried from one access point to the next is off the
        // network for a while and finds it again by itself. Until speakers
        // are found, the screen that looks for them offers the networks.
        if joined {
            if let Some(depth) = self.wifi_shown.take() {
                self.stack.truncate(depth.max(1));
            }
        }
        if !self.wifi.needed && self.wifi.connected.is_some() {
            self.wifi_shown = None;
        }
        self.refresh(|_| false);
        self.say_wifi_loading();
        self.reach_wifi();
    }

    /// "Loading..." on the networks' page while it waits for the first.
    fn say_wifi_loading(&mut self) {
        let scanning = self.wifi.scanning;
        for screen in &mut self.stack {
            if let Screen::List(list) = screen {
                if list.kind == Kind::Wifi {
                    list.loading = list.entries.is_empty() && scanning;
                }
            }
        }
    }

    /// True until speakers have been found: the app shows only its logo,
    /// what it is doing, and the networks when there is none to join.
    /// Whether any speakers are known.
    pub fn speakers_known(&self) -> bool {
        !self.connecting()
    }

    /// Home lists groups, and the backend can know a speaker before it has
    /// read its household's groups: the search lasts until Home has a
    /// speaker's row to show.
    pub(crate) fn connecting(&self) -> bool {
        !self.have_state || !self.state.groups.iter().any(|g| g.coordinator != LOCAL_UUID && self.zone(&g.coordinator).is_some())
    }

    /// The screen that finds the speakers is in front: nothing but Home's
    /// page is open.
    pub(crate) fn connecting_shown(&self) -> bool {
        (self.connecting() || self.dawning()) && self.stack.len() == 1
    }

    /// Speakers have been found on a network that had none: the sun comes up
    /// before Home does.
    fn dawning(&self) -> bool {
        !self.connecting() && self.boot.as_ref().is_none_or(|b| b.settled()) && self.stack.len() == 1 && self.setup.as_ref().is_some_and(|s| s.dark())
    }

    /// The network has no Sonos devices: the backend answers, and has had
    /// none to tell of for a while. One that does not answer yet (it waits
    /// for every speaker it knows) proves nothing.
    fn none_found(&self) -> bool {
        self.connecting() && self.none_for >= SEARCH_HINT_AFTER
    }

    /// What that screen says: a line, and the line under it that offers
    /// OK, if any. With no network to join the offer stands alone: a new
    /// player has none, and nothing is wrong.
    /// Two steps on a player that joins Wi-Fi itself: connecting, then
    /// looking for the speakers once it is on a network.
    pub(crate) fn connecting_words(&self) -> (&str, Option<&'static str>) {
        if (self.wifi_known || self.wifi_expected) && self.wifi.connected.is_none() {
            if self.network_offered() {
                return ("", Some(self.t(Key::ChooseNetworkWords)));
            }
            return (self.t(Key::Connecting), None);
        }
        let offer = (self.wifi_known && self.searching_for >= SEARCH_HINT_AFTER).then_some(self.t(Key::OtherNetworkWords));
        (self.t(Key::SearchingWords), offer)
    }

    /// There is no network to join until the owner chooses one.
    fn network_offered(&self) -> bool {
        self.wifi_known && self.wifi.connected.is_none() && self.wifi.joining.is_none() && (self.wifi.needed || self.forgotten.is_some())
    }

    /// What is shown under the wordmark while the radio has no firmware or
    /// there is no network to join: it comes on once the screen has, and
    /// stays until the speakers are found. True if it is to be drawn again.
    fn tick_setup(&mut self, dt: f32) -> bool {
        let front = self.connecting_shown();
        let firmware = self.wifi.firmware.clone();
        if self.setup.is_none() {
            if !front || !self.boot.as_ref().is_none_or(|b| b.settled()) || !(firmware.is_some() || self.network_offered() || self.none_found()) {
                return false;
            }
            crate::setup::load(&mut self.images);
            self.setup = Some(if firmware.is_none() && self.none_found() { crate::setup::Setup::night() } else { crate::setup::Setup::new(firmware.clone()) });
        }
        if self.dawning() {
            if let Some(setup) = &mut self.setup {
                setup.set(None, Default::default());
                setup.tick(dt);
            }
            return true;
        }
        if !self.connecting() {
            // Speakers: it goes as the wordmark rises off the screen.
            if self.boot.is_none() {
                if self.setup_went || self.stack.len() > 1 {
                    self.setup = None;
                    self.setup_went = false;
                    crate::setup::unload(&mut self.images);
                } else {
                    self.boot = Some(crate::boot::Boot::leaving(&mut self.images));
                }
            }
            self.setup_went = self.setup.is_some();
            return true;
        }
        if !front {
            return false;
        }
        let (line, offer) = self.connecting_words();
        let alone = self.wifi.connected.is_none() && self.wifi.joining.is_none();
        let mut said = crate::setup::Said { ready: false, line: line.to_owned(), offer: offer.unwrap_or_default().to_owned(), none: self.none_found() };
        let Some(setup) = &mut self.setup else { return false };
        if alone && (setup.had_bar() || self.wifi.fresh) {
            said.ready = true;
            said.line.clear();
        }
        let changed = setup.set(firmware.as_ref(), said);
        let moving = setup.moving();
        setup.tick(dt);
        changed || moving
    }

    /// The host joins Wi-Fi itself and will say how that stands: until it
    /// does, the player is taken to be connecting.
    pub fn expect_wifi(&mut self) {
        self.wifi_expected = true;
        self.dirty = true;
    }

    /// The keys while that screen is in front: OK opens the networks once
    /// they are offered; nothing else does anything.
    fn connecting_input(&mut self, input: Input) {
        if input == Input::Select && self.connecting() && self.wifi.firmware.is_none() && self.connecting_words().1.is_some() {
            self.wifi_shown = Some(self.stack.len());
            self.open_wifi();
        }
    }

    /// A network asked for while the speakers are still being looked
    /// for: back to that screen, which says how the joining goes.
    fn join(&mut self, name: String, password: Option<String>) {
        self.join_as(name, password, false)
    }

    fn join_as(&mut self, name: String, password: Option<String>, hidden: bool) {
        self.wifi_requests.push(wifi::Request::Join { name, password, hidden });
        if self.connecting() {
            self.stack.truncate(1);
            self.wifi_shown = None;
            self.searching_for = 0.0;
            self.none_for = 0.0;
        }
    }

    /// Show the networks now.
    pub fn open_wifi(&mut self) {
        if !self.wants_networks() {
            let title = self.t(Key::Wifi).to_owned();
            self.wifi_requests.push(wifi::Request::Scan);
            self.wifi.scanning = self.wifi.networks.is_empty();
            self.push(Kind::Wifi, title, None);
            self.say_wifi_loading();
            self.dirty = true;
        }
    }

    pub fn take_wifi_requests(&mut self) -> Vec<wifi::Request> {
        std::mem::take(&mut self.wifi_requests)
    }

    /// True while the networks or the password screen is on top, which is
    /// when the host should keep looking for networks.
    pub fn wants_networks(&self) -> bool {
        match self.top() {
            Screen::List(l) => l.kind == Kind::Wifi,
            Screen::Entry(e) => matches!(e.purpose, Purpose::WifiPassword | Purpose::WifiName | Purpose::HiddenPassword),
            _ => false,
        }
    }


    /// What the version about to be offered changes: the notes of each release
    /// since this one under a `## VERSION`, or nothing if there are none.
    /// Told before the offer.
    pub fn set_update_changes(&mut self, changes: String) {
        self.update_changes = changes;
    }

    /// The way to the changes, beside Update, if there are any to read.
    fn changes_row(&self) -> Option<Entry> {
        (!self.update_changes.trim().is_empty()).then(|| Entry::opens(self.t(Key::WhatsNew), Kind::UpdateChanges))
    }

    fn update_failure(&self, why: &str) -> String {
        // Anything else is told in full only in the host's log.
        self.t(match why {
            UNREACHED => Key::UpdateUnreachedWords,
            NO_ROOM => Key::UpdateNoRoomWords,
            _ => Key::UpdateFailedWords,
        })
        .to_owned()
    }

    /// Tell the app the name and release of the system it runs on, which
    /// the About pages show.
    pub fn set_system(&mut self, system: String) {
        self.system = Some(system);
    }

    /// For a report: how many frames the style's moving picture has had, and
    /// how long the last one took to come.
    pub fn motion_pace(&self) -> Option<(u64, f32)> {
        self.motion.is_some().then_some((self.motion_frame, self.motion_run.period))
    }

    /// How long it is from one refresh of the player's screen to the next, in
    /// seconds. Frames are drawn as the screen refreshes, or as every few do.
    pub fn set_refresh(&mut self, seconds: f32) {
        if (0.004..0.1).contains(&seconds) {
            self.refresh = seconds;
        }
    }

    /// Tell the app how many frames the host drew in the last second.
    pub fn set_fps(&mut self, fps: f32) {
        if self.settings.debug && (fps - self.fps).abs() >= 0.5 {
            self.dirty = true;
        }
        self.fps = fps;
    }

    /// Whether the charger is at work, told beside `set_charging`.
    pub fn set_filling(&mut self, on: bool) {
        self.dirty |= on != self.filling;
        self.filling = on;
    }

    /// Whether anyone is looking at what the battery charges with.
    pub fn wants_power(&self) -> bool {
        self.settings.debug && self.charging
    }

    pub fn set_power(&mut self, power: Option<Power>) {
        if power != self.power {
            self.power = power;
            self.dirty |= self.wants_power();
        }
    }

    /// Debug's words for the status line: the frames drawn in the last
    /// second, and with the cable in what the battery charges with.
    pub(crate) fn debug_words(&self) -> String {
        let mut words = format!("{:.0} fps", self.fps);
        if let Some(p) = self.power.filter(|_| self.charging) {
            words += &format!(" \u{b7} {:.1} W \u{b7} {:.2} V \u{b7} {:.0} mA", p.volts * p.amps, p.volts, p.amps * 1000.0);
        }
        words
    }

    /// The cable that charging is on with next was in all along, and is not
    /// felt as one just plugged in.
    pub fn cable_was_in(&mut self) {
        self.cable_known = false;
    }

    pub fn set_charging(&mut self, on: bool) {
        // A charger plugged in is felt in the hand, as a phone's is; not
        // one already in when the app starts.
        if on && !self.charging && self.cable_known {
            self.buzz(PLUGGED_MS);
        }
        self.cable_known = true;
        if on != self.charging {
            self.charging = on;
            self.dirty = true;
        }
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
        self.shown_ahead(&self.room).or_else(|| self.coordinator_of(&self.room))
    }

    /// The room in hand is not on the song shown yet, which was only just
    /// chosen.
    fn on_its_way(&self) -> bool {
        self.picked.as_ref().is_some_and(|picked| self.controlled().is_some_and(|zone| zone.uuid == picked.uuid))
    }

    /// This device, if `uuid` is its own and a song on its way is shown there.
    fn shown_ahead(&self, uuid: &str) -> Option<&Zone> {
        self.picked.as_ref()?.over.as_deref().filter(|zone| zone.uuid == uuid)
    }

    /// What a group is called: every room in it by name, its leader first
    /// and the rest in the order of their names (CR300's groupTitle).
    pub(crate) fn group_name(&self, coordinator: &Zone) -> String {
        let mut rest: Vec<String> = coordinator.group_members.iter().filter(|m| **m != coordinator.uuid).filter_map(|m| self.zone(m)).map(|z| z.name.clone()).collect();
        rest.sort_by_key(|n| n.to_lowercase());
        std::iter::once(coordinator.name.clone()).chain(rest).collect::<Vec<_>>().join(" + ")
    }

    /// Now Playing's three lines, as CR300 has them for each kind of source
    /// (`now_lines`), or the one line saying no music is selected.
    pub(crate) fn now_lines(&self, t: &Transport) -> [String; 3] {
        let t = now_lines::without_addresses(t);
        let mut values = now_lines::now_values(&t, self.provider_for(&t), &self.say()).into_iter();
        std::array::from_fn(|_| values.next().unwrap_or_default())
    }

    /// The name of a haptics strength.
    fn haptics_label(&self, strength: &str) -> &str {
        self.t(match strength {
            "light" => Key::HapticsLightWords,
            "strong" => Key::HapticsStrongWords,
            _ => Key::Off,
        })
    }

    /// One line saying what a room plays, for its row in the rooms list.
    pub(crate) fn summary(&self, t: &Transport) -> String {
        now_lines::room_line(&now_lines::without_addresses(t), &self.say())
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
        Some(if grouped { (zone.group_volume, zone.group_muted) } else { (zone.volume, zone.muted) })
    }

    // ---- lists ----

    fn new_list(&mut self, kind: Kind, title: String, account: String) -> ListScreen {
        let id = self.next_id;
        self.next_id += 1;
        let mut list = ListScreen::new(id, kind, title);
        list.account = account;
        if list.kind.fetched() {
            list.loading = true;
            let start = if list.kind == Kind::Queue { self.queue_opens_at() } else { 0 };
            self.fetch(&mut list, start);
        } else {
            list.entries = self.static_entries(&list);
            // With nothing to show, Now Playing's menu opens on Music (the
            // row CR300's list focuses then).
            if list.kind == Kind::NowMenu && self.ringing().is_none() && !self.now_shown() {
                if let Some(i) = list.entries.iter().position(|e| matches!(&e.action, Action::Open(Kind::Music, _))) {
                    list.jump(i);
                }
            }
        }
        list
    }

    fn on_off(&self, on: bool) -> &'static str {
        self.t(if on { Key::On } else { Key::Off })
    }

    /// The rows of a list that is built from what the app already knows.
    fn static_entries(&self, list: &ListScreen) -> Vec<Entry> {
        let t = |key| self.t(key);
        match &list.kind {
            Kind::Rooms => {
                let (groups, split) = self.home_groups();
                let mut rows = Vec::new();
                let mut last_gen = String::new();
                for g in &groups {
                    let Some(lead) = self.shown_ahead(&g.coordinator).or_else(|| self.zone(&g.coordinator)) else { continue };
                    // Two rings: a small word over the first room of each
                    // system says which it is.
                    if split && lead.uuid != LOCAL_UUID {
                        let generation = if self.generation_of(&lead.uuid) == "S2" { "S2" } else { "S1" };
                        if generation != last_gen {
                            rows.push(Entry::head(generation));
                            last_gen = generation.to_owned();
                        }
                    }
                    let tr = &lead.transport;
                    let mark = if now_lines::sounding(tr) {
                        Mark::Playing
                    } else if model::has_music(tr) && tr.source != "tv" {
                        Mark::Paused
                    } else {
                        Mark::None
                    };
                    let count = g.members.len().max(1);
                    let detail = self.summary(tr);
                    let row = Entry::new(self.group_name(lead), Action::Room(lead.uuid.clone())).detail(detail).mark(mark);
                    rows.push(if count > 1 { row.value(count.to_string()) } else { row });
                }
                // A hairline parts the rooms from the things of the whole
                // house: the scenes, once there are any, and the player's
                // own settings.
                if !rows.is_empty() {
                    rows.push(Entry::head(""));
                }
                if self.scenes.get("scenes").and_then(|v| v.as_array()).is_some_and(|s| !s.is_empty()) {
                    rows.push(Entry::opens(t(Key::Scenes), Kind::Scenes).lead("Sparkle"));
                }
                // The ring marks Settings with CR300's gear; its row does too.
                rows.push(Entry::opens(t(Key::Settings), Kind::Settings).lead("Gear"));
                rows
            }
            Kind::NowMenu => {
                let Some(zone) = self.controlled() else { return Vec::new() };
                let tr = &zone.transport;
                let local = self.is_local();
                let loaded = tr.loaded();
                // Loaded, and with something to say of it.
                let shown = self.now_shown();
                let mut rows = Vec::new();
                // While an alarm sounds, a row to stop it comes first: the room
                // in hand's alarm, or one sounding in another room.
                let ringing = self.ringing().map(|z| z.uuid.clone());
                if let Some(uuid) = &ringing {
                    rows.push(Entry::new(t(Key::StopAlarm), Action::StopAlarm(uuid.clone())).lead("Alarm"));
                }
                // Now Playing itself, while there is something to show there,
                // then the Music menu for this room.
                rows.push(Entry { dim: !shown || ringing.is_some(), ..Entry::new(t(Key::NowPlaying), Action::ToNow).lead("NowPlaying") });
                rows.push(Entry::opens(t(Key::Music), Kind::Music).lead("Note"));
                // The place in the song, set from here with the wheel.
                if shown {
                    let can_seek = now_lines::seekable(tr);
                    rows.push(Entry { dim: !can_seek, ..Entry::new(t(Key::Seek), Action::Slide(Slide::Seek)).value("\u{2039} \u{203a}").lead("Seek") });
                }
                // The service's own rating buttons, pressed from here.
                for (n, button) in self.rating_buttons().iter().enumerate() {
                    let mut row = Entry { dim: button.inert, ..Entry::new(button.label.clone(), Action::Rate(n)) };
                    match crate::row_glyph::reaction(&button.icon) {
                        Some((index, given)) => (row.glyph, row.glyph_lit) = (Some(index), given),
                        None => row.stencil = Some(Self::rating_marks(button)),
                    }
                    rows.push(row);
                }
                if lyrics::song_of(tr).is_some() {
                    rows.push(Entry::opens(t(Key::Lyrics), Kind::Lyrics).lead("Lyrics"));
                }
                let members = zone.group_members.len().max(1);
                // The player itself groups with no room.
                if !local {
                    let row = Entry::new(t(Key::GroupRooms), Action::Open(Kind::Grouping, t(Key::GroupRooms).to_owned())).lead("Rooms");
                    rows.push(if members > 1 { row.value(members.to_string()) } else { row });
                }
                let (level, muted) = self.volume().unwrap_or((0, false));
                rows.push(Entry::new(t(Key::Volume), Action::Mixer).value(level.to_string()).lead(if muted || self.controlled().is_some_and(|z| z.group_muted) { "Muted" } else { "Volume" }));
                // The player has no Mute key: muting is a row.
                rows.push(Entry::new(t(if muted { Key::Unmute } else { Key::Mute }), Action::Mute { uuid: zone.uuid.clone(), group: members > 1, muted: !muted }).lead(if muted { "Volume" } else { "Muted" }));
                if tr.source == "tv" {
                    // A soundbar's two switches, read from its EQ.
                    let eq = self.extras(&zone.uuid).and_then(|e| e.get("eq")).cloned();
                    for (key, label, glyph) in [("NightMode", Key::NightSound, "Moon"), ("DialogLevel", Key::Speech, "Speech")] {
                        let on = eq.as_ref().and_then(|e| e.get(key)).and_then(|v| v.as_i64());
                        let row = Entry::new(t(label), Action::TvToggle(key)).lead(glyph);
                        rows.push(match on {
                            Some(v) => row.value(self.on_off(v == 1)).lit(v == 1),
                            None => Entry { dim: true, ..row },
                        });
                    }
                } else {
                    let repeat = match tr.repeat() {
                        0 => t(Key::AlarmOff),
                        1 => t(Key::RepeatAll),
                        _ => t(Key::SceneModeRepeatOne),
                    };
                    rows.push(Entry { dim: !tr.can_shuffle, ..Entry::new(t(Key::Shuffle), Action::Shuffle).value(self.on_off(tr.shuffle())).lit(tr.shuffle()).lead("Shuffle") });
                    rows.push(Entry { dim: !tr.can_repeat, ..Entry::new(t(Key::Repeat), Action::Repeat).value(repeat).lit(tr.repeat() != 0).lead("Repeat") });
                    rows.push(Entry { dim: !tr.can_crossfade, ..Entry::new(t(Key::Crossfade), Action::Crossfade).value(self.on_off(tr.crossfade)).lit(tr.crossfade).lead("Crossfade") });
                }
                let sleeping = self.sleep_seconds().map(|left| sleep_clock(left)).unwrap_or_default();
                rows.push(Entry::opens(t(Key::AlarmsTimers), Kind::AlarmsTimers(false)).lit(!sleeping.is_empty()).value(sleeping).lead("Moon"));
                // The player's own track is not a speaker's, which Info asks about.
                rows.push(Entry { dim: !loaded || tr.fixed() || (local && self.local_fm().is_some()), ..Entry::opens(t(Key::InfoOptions), Kind::Info).with(Action::OpenInfo(None)).lead("Info") });
                if !local {
                    rows.push(match zone.group_members.len() {
                        0 | 1 => Entry::opens(t(Key::RoomSettings), Kind::RoomSetup(zone.uuid.clone())),
                        _ => Entry::opens(t(Key::RoomSettings), Kind::RoomList(true)),
                    }
                    .lead("Settings"));
                }
                rows
            }
            Kind::Mixer => {
                // CR300's mixer: the group, then each room, each with its
                // mute glyph and its bar.
                let Some(zone) = self.controlled() else { return Vec::new() };
                let glyph = |level: i32, muted: bool| if muted { "Muted" } else if level < 40 { "VolumeLow" } else { "Volume" };
                let row = |title: String, uuid: &str, group: bool, level: i32, muted: bool| {
                    let held = self.mixer_held.as_ref().is_some_and(|(u, g)| u == uuid && *g == group);
                    Entry { bar: Some(level as f32 / 100.0), held, ..Entry::new(title, Action::HoldVolume(uuid.to_owned(), group)).value(level.to_string()).lead(glyph(level, muted)) }
                };
                let mut rows = Vec::new();
                if zone.group_members.len() > 1 {
                    rows.push(row(t(Key::Group).to_owned(), &zone.uuid, true, zone.group_volume, zone.group_muted));
                }
                for m in zone.group_members.iter().filter_map(|u| self.zone(u)) {
                    rows.push(Entry { dim: !m.online, ..row(m.name.clone(), &m.uuid, false, m.volume, m.muted) });
                }
                rows
            }
            Kind::QueueRow(n) => {
                let n = *n;
                let len = self.controlled().map(|z| z.transport.queue_length).unwrap_or(0);
                let podcast = list.subject.as_deref().is_some_and(|i| i.kind == "podcast");
                let mut rows = vec![Entry::new(t(if podcast { Key::RemoveEpisode } else { Key::RemoveSong }), Action::RemoveTrack(n))];
                rows.push(Entry { dim: n <= 1, ..Entry::new(t(Key::MoveUp), Action::MoveTrack(n, n.saturating_sub(1))) });
                rows.push(Entry { dim: n >= len, ..Entry::new(t(Key::MoveDown), Action::MoveTrack(n, n + 2)) });
                rows.push(Entry::new(t(Key::Play), Action::Jump(n)));
                if let Some(item) = list.subject.clone() {
                    rows.push(Entry::new(t(Key::InfoOptions), Action::OpenInfo(Some(item))));
                }
                rows
            }
            Kind::Info => self.info_entries(list),
            Kind::RoomList(group) => {
                let lead = self.controlled().map(|z| z.group_members.clone()).unwrap_or_default();
                let mut rooms: Vec<&Zone> = self.state.zones.iter().filter(|z| z.uuid != LOCAL_UUID && (!*group || lead.contains(&z.uuid))).collect();
                rooms.sort_by_key(|z| z.name.to_lowercase());
                // Where the house has both S1 and S2 rooms, each says which.
                let mut kinds: Vec<&str> = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect();
                kinds.dedup();
                let several = kinds.len() > 1;
                rooms
                    .into_iter()
                    .map(|z| {
                        let sub = if several { self.state.households.iter().find(|h| h.zone_uuids.contains(&z.uuid)).map(|h| h.generation.clone()).unwrap_or_default() } else { String::new() };
                        Entry { picture: crate::room_icon::id(&z.room_icon, crate::room_icon::ROW), ..Entry::opens(z.name.clone(), Kind::RoomSetup(z.uuid.clone())).detail(sub) }
                    })
                    .collect()
            }
            Kind::RoomSetup(uuid) => self.room_rows(uuid),
            Kind::RoomEq(uuid) => self.eq_rows(uuid),
            Kind::PlayerColor(id) => {
                let f = self.player_details.get(id).cloned().unwrap_or_default();
                let choice = f.get("color_choice").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let mut rows = Vec::new();
                if choice.is_empty() {
                    rows.push(Entry::new(t(Key::ColorUnknown), Action::PlayerColor(id.clone(), String::new())).check(true));
                }
                for c in f.get("colors").and_then(|v| v.as_array()).into_iter().flatten() {
                    let (Some(key), Some(name)) = (c.get("key").and_then(|v| v.as_str()), c.get("name").and_then(|v| v.as_str())) else { continue };
                    rows.push(Entry::new(name, Action::PlayerColor(id.clone(), key.to_owned())).check(key == choice));
                }
                rows
            }
            Kind::RoomChoice(uuid, field) => self.room_choices(uuid, field),
            Kind::RoomNames(uuid) => {
                let Some(zone) = self.zone(uuid) else { return Vec::new() };
                let mut rows = vec![Entry::new(t(Key::EnterNew), Action::RoomType(uuid.clone(), false)).lead("Edit")];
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
            Kind::RoomPairAsk(left, right) => vec![Entry::new(t(Key::CreatePair), Action::PairRooms(left.clone(), right.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::RoomSeparateAsk(uuid) => vec![Entry::new(t(Key::SeparatePair), Action::SeparateRooms(uuid.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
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
            Kind::SearchAll(term) => self.section_rows(term),
            Kind::TimeSystems => self
                .state
                .households
                .iter()
                .map(|h| {
                    let name = if h.generation.is_empty() { h.id.clone() } else { h.generation.clone() };
                    let mut rooms: Vec<String> = h.zone_uuids.iter().filter_map(|u| self.zone(u)).map(|z| z.name.clone()).collect();
                    rooms.sort();
                    Entry::opens(name, Kind::SysTime(h.id.clone())).with(Action::Open(Kind::SysTime(h.id.clone()), t(Key::DateTime).to_owned())).detail(rooms.join(", "))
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
            Kind::Shares(household) => {
                let Some(lib) = self.library.get(household) else { return Vec::new() };
                let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
                let mut rows: Vec<Entry> = lib.get("shares").and_then(|v| v.as_array()).into_iter().flatten().map(|s| {
                    let name = if text(s, "path").is_empty() { text(s, "title") } else { text(s, "path") };
                    let going = self.share_removing.as_ref().is_some_and(|(h, id)| h == household && *id == text(s, "id"));
                    let row = Entry::opens_plain(name, Kind::ShareRemoveAsk(household.clone(), text(s, "id"))).lead("Folder");
                    if going { Entry { dim: true, ..row.detail(t(Key::ShareRemoving)) } } else { row }
                }).collect();
                for p in lib.get("pending_shares").and_then(|v| v.as_array()).into_iter().flatten() {
                    let detail = match text(p, "state").as_str() {
                        "failed" => if text(p, "hint").is_empty() { t(Key::ShareAddFailed).to_owned() } else { text(p, "hint") },
                        "indexing" => t(Key::UpdatingIndex).to_owned(),
                        _ => t(Key::ShareAdding).to_owned(),
                    };
                    let mut row = Entry::new(text(p, "path"), Action::None).detail(detail).lead("Folder");
                    row.dim = true;
                    rows.push(row);
                }
                rows.push(Entry::opens_plain(t(Key::AddShare), Kind::ShareHow(household.clone())).adds("Plus"));
                rows
            }
            Kind::ShareHow(household) => vec![Entry::new(t(Key::EnterShare), Action::TypeShare(household.clone()))],
            Kind::ShareAdded(_) => vec![Entry::new(t(Key::Done), Action::Cancel)],
            Kind::ShareRemoveAsk(household, id) => vec![
                Entry::new(t(Key::ShareRemove), Action::RemoveShare(household.clone(), id.clone())),
                Entry::new(t(Key::Cancel), Action::Cancel),
            ],
            Kind::ScanAsk(household) => vec![
                Entry::new(t(Key::ScanNow), Action::LibraryPatch { household: household.clone(), body: "\"refresh\":true".to_owned(), back: 1 }),
                Entry::new(t(Key::Cancel), Action::Cancel),
            ],
            Kind::Compilations(household) => {
                let now = self.library.get(household).and_then(|l| l.get("album_artist_option")).and_then(|v| v.as_str()).unwrap_or("WMP").to_owned();
                [("ITUNES", Key::GroupItunes), ("WMP", Key::GroupWmp), ("NONE", Key::GroupNone)]
                    .into_iter()
                    .map(|(o, k)| Entry::new(t(k), Action::LibraryPatch { household: household.clone(), body: format!("\"album_artist_option\":\"{o}\""), back: 1 }).check(o == now))
                    .collect()
            }
            Kind::ServiceRemoving => match self.removal {
                Some(Ok(())) => vec![Entry::new(t(Key::Done), Action::Cancel)],
                _ => Vec::new(),
            },
            Kind::ServiceMenu(household, sid, account) => {
                let Some(service) = self.service(household, *sid, account, true) else { return Vec::new() };
                let mut rows = Vec::new();
                // Where Sonora has no login of its own yet, this signs it in
                // and leaves the speakers' as it is (CR300's).
                let held = service.get("sonora_linked").and_then(|v| v.as_bool()).unwrap_or(false);
                if service.get("auth").and_then(|v| v.as_str()) != Some("Anonymous") {
                    rows.push(Entry::opens(t(Key::Reauthorize), Kind::ServiceLink(household.clone(), *sid, account.clone(), held)));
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
                        Entry::new(t(Key::RemoveSonora), go(true, false)).detail(t(Key::RemoveSonoraSub)),
                        Entry::new(sonos_label, go(false, true)).detail(t(Key::RemoveSonosSub)),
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
                Entry::new(t(if player.is_empty() { Key::UpdateAll } else { Key::UpdateOne }), Action::StartSpeakerUpdate(household.clone(), player.clone())),
                Entry::new(t(Key::UpdateNotNow), Action::Cancel),
            ],
            Kind::RoomResetAsk(uuid) => vec![
                Entry::new(t(Key::ResetAll), Action::RoomPatch { uuid: uuid.clone(), verb: "tone", body: r#"{"bass":0,"treble":0,"balance":0,"loudness":true}"#.to_owned(), back: true }),
                Entry::new(t(Key::Cancel), Action::Cancel),
            ],
            Kind::AlarmsTimers(every) => {
                let clock = sleep_clock;
                let mut rows = vec![Entry::new(format!("{} ({})", t(Key::ViewClock), self.clock), Action::OpenClock)];
                if *every {
                    // Every room with a timer running, then the room in hand
                    // if it has none, to set one.
                    let mut running: Vec<(String, String, i64)> = self
                        .sleep_all_left()
                        .into_iter()
                        .filter_map(|(uuid, left)| self.zone(&uuid).map(|z| (z.name.clone(), uuid, left)))
                        .collect();
                    running.sort_by_key(|(name, ..)| name.to_lowercase());
                    let mine = self.controlled().map(|z| (z.uuid.clone(), z.name.clone()));
                    let have_mine = mine.as_ref().is_some_and(|(u, _)| running.iter().any(|(_, r, _)| r == u));
                    for (name, uuid, left) in running {
                        rows.push(Entry::new(format!("{} ({})", t(Key::SleepTimer), clock(left)), Action::SleepFor(uuid)).detail(name));
                    }
                    if let Some((uuid, name)) = mine.filter(|_| !have_mine) {
                        rows.push(Entry::new(format!("{} ({})", t(Key::SleepTimer), t(Key::Off)), Action::SleepFor(uuid)).detail(name));
                    }
                } else {
                    let sleep = self.sleep_seconds().map(clock).unwrap_or_else(|| t(Key::Off).to_owned());
                    let mut row = Entry::opens(format!("{} ({sleep})", t(Key::SleepTimer)), Kind::Sleep).plain();
                    row.dim = self.controlled().is_none();
                    rows.push(row);
                }
                // The list keeps the page's name, as CR300's does.
                rows.push(Entry::opens(t(Key::Alarms), Kind::Alarms).with(Action::Open(Kind::Alarms, t(Key::AlarmsTimers).to_owned())));
                rows
            }
            Kind::SceneMenu(id) => {
                let on = self.scenes.pointer(&format!("/active/{}", id.replace('~', "~0").replace('/', "~1"))).is_some_and(|v| !v.is_null());
                vec![
                    if on { Entry::new(t(Key::SceneEnd), Action::SceneEnd(id.clone())) } else { Entry::new(t(Key::SceneSet), Action::SceneApply(id.clone())) },
                    Entry::new(t(Key::SceneEdit), Action::SceneOpen(Some(id.clone()))),
                    Entry::opens_plain(t(Key::SceneDelete), Kind::SceneDelete(id.clone())).with(Action::Open(Kind::SceneDelete(id.clone()), t(Key::SceneDeleteTitle).to_owned())),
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
            Kind::SceneDelete(id) => vec![Entry::new(t(Key::SceneDelete), Action::SceneRemove(id.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::SceneQuiet => vec![Entry::new(t(Key::Yes), Action::SceneQuietEnd(true)), Entry::new(t(Key::No), Action::SceneQuietEnd(false))],
            Kind::Doom | Kind::DoomLeave => self.doom_rows(&list.kind),
            Kind::LocalRefused(_) | Kind::Said(_) => vec![Entry::new(t(Key::Ok), Action::Cancel)],
            Kind::LocalNeedsLink { service, household, sid, account } => vec![self.sign_in_row(household.clone(), *sid, account.clone(), service), Entry::new(t(Key::Ok), Action::Cancel)],
            Kind::InfoText { .. } => Vec::new(),
            Kind::AlarmEdit
            | Kind::AlarmAdvanced
            | Kind::AlarmRoom
            | Kind::AlarmFrequency
            | Kind::AlarmLength
            | Kind::AlarmMusic
            | Kind::AlarmUseMusic
            | Kind::AlarmDelete
            | Kind::AlarmLeave => self.alarm_entries(&list.kind),
            Kind::LibRow(which) => {
                let act = |what| Action::LibDo(which.clone(), what);
                match which {
                    LibList::Favorites => vec![Entry::new(t(Key::RenameFavorite), act(LibDo::Rename)), Entry::new(t(Key::DeleteFavorite), act(LibDo::Delete))],
                    LibList::Playlists => vec![Entry::new(t(Key::Rename), act(LibDo::Rename)), Entry::new(t(Key::DeleteAction), act(LibDo::Delete))],
                    LibList::Radio => vec![Entry::new(t(Key::DeleteAction), act(LibDo::Delete))],
                    LibList::Playlist(id) => {
                        let (at, songs) = list.subject.as_deref().and_then(|song| self.place_in_playlist(id, song)).unwrap_or_default();
                        vec![
                            Entry::new(t(Key::PlaylistRemoveSong), act(LibDo::Remove)),
                            Entry { dim: at <= 1, ..Entry::new(t(Key::MoveUp), act(LibDo::Up)) },
                            Entry { dim: at >= songs, ..Entry::new(t(Key::MoveDown), act(LibDo::Down)) },
                        ]
                    }
                }
            }
            Kind::LibDelete(which) => vec![Entry::new(t(Key::DeleteAction), Action::LibDo(which.clone(), LibDo::Remove)), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::ConfirmClear => vec![Entry::new(t(Key::ClearAction), Action::ClearQueue), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::ConfirmStop => vec![Entry::new(t(Key::NoRoomsYes), Action::StopRoom), Entry::new(t(Key::No), Action::Cancel)],
            Kind::QueueEdited => match &self.replace_ask {
                Some(Action::PlayFrom { page, number, song, .. }) => vec![
                    Entry::new(t(Key::PlayAnyway), Action::PlayFrom { page: page.clone(), number: *number, song: song.clone(), force: true }),
                    Entry::new(t(Key::Cancel), Action::Cancel),
                ],
                _ => Vec::new(),
            },
            Kind::Music => self.music_rows(),
            Kind::LibraryRoot => std::iter::once(Entry::opens(t(Key::Search), Kind::SearchBy(None)).bare())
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
                let mut rows: Vec<Entry> = [(Key::PlayNow, How::Now), (Key::PlayNext, How::Next), (Key::AddToQueueC3, How::AtEnd), (Key::ReplaceQueue, How::Replace)]
                    .into_iter()
                    .take(ways)
                    .map(|(key, how)| Entry::new(t(key), Action::Play(item.clone(), how)))
                    .collect();
                // A song on an album's or a playlist's page can play the
                // whole page from itself (CR300's Play from Here).
                if let Some((page, number)) = self.play_from_here(list, item) {
                    let action = Action::PlayFrom { page: Box::new(page), number, song: item.clone(), force: false };
                    rows.insert(1, Entry::new(t(Key::PlayFromHere), action));
                }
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
                // A pick asks how to play it, as anything else to play does.
                // Titled by the input's own name, with the room's under it.
                .map(|z| {
                    let title = if z.line_in_name.is_empty() { z.name.clone() } else { z.line_in_name.clone() };
                    let item = Item { title: title.clone(), uri: format!("x-rincon-stream:{}", z.uuid), ..Default::default() };
                    let under = if z.line_in_name.is_empty() { String::new() } else { z.name.clone() };
                    Entry::new(title, Action::Item(Box::new(item), None)).detail(under)
                })
                .collect(),
            Kind::Grouping => {
                let Some(lead) = self.controlled() else { return Vec::new() };
                let mut rooms = self.household_zones();
                rooms.sort_by_key(|z| z.name.to_lowercase());
                rooms
                    .into_iter()
                    .map(|z| {
                        let ticked = self.group_wanted.get(&z.uuid).map_or(lead.group_members.contains(&z.uuid), |w| w.0);
                        Entry::new(z.name.clone(), Action::ToggleMember(z.uuid.clone())).tick(ticked)
                    })
                    .chain(std::iter::once(Entry::new(t(Key::PartyMode), Action::PartyMode)))
                    .collect()
            }
            Kind::Settings => vec![
                Entry::opens(t(Key::Scenes), Kind::Scenes).say(t(Key::SayScenes)),
                Entry::opens(t(Key::AlarmsTimers), Kind::AlarmsTimers(true)).say(t(Key::SayAlarms)),
                Entry::opens(t(Key::ControllerSettings), Kind::Controller).say(t(Key::SayController)),
                Entry::opens(t(Key::OnlineUpdates), Kind::Updates).say(t(Key::SayUpdates)),
                match self.state.households.as_slice() {
                    [only] => Entry::opens(t(Key::ManageSources), Kind::Sources(only.id.clone())),
                    _ => Entry::opens(t(Key::ManageSources), Kind::SourceSystems),
                }
                .say(t(Key::SaySources)),
                Entry::opens(t(Key::RoomSettings), Kind::RoomList(false)).say(t(Key::SayRooms)),
                match self.state.households.as_slice() {
                    [only] => Entry::opens(t(Key::DateTime), Kind::SysTime(only.id.clone())),
                    _ => Entry::opens(t(Key::DateTime), Kind::TimeSystems),
                }
                .say(t(Key::SayTime)),
                Entry::opens(t(Key::Wifi), Kind::Wifi).value(self.wifi.connected.clone().unwrap_or_default()),
            ]
            .into_iter()
            .chain(self.has_bluetooth().then(|| Entry::opens(t(Key::BluetoothWords), Kind::Bluetooth).value(self.bluetooth_label())))
            .chain(self.has_outputs().then(|| Entry::opens(t(Key::OutputWords), Kind::Output).value(self.output_label()).say(t(Key::SayOutput))))
            .chain([
                Entry::opens(t(Key::AboutSystem), Kind::About).say(t(Key::SayAbout)),
                Entry::opens(t(Key::AboutPocket), Kind::AboutSonora),
                Entry::opens(t(Key::ThirdPartyLicenses), Kind::Licenses),
                Entry::new(crate::doom::TITLE, Action::DoomOpen).say(t(Key::SayDoom)),
            ])
            .collect(),
            // CR300's Controller Settings, as far as this player has them, the
            // style first here. Its Lock Controller is in the power key's menu.
            Kind::Controller => vec![
                Entry::opens(t(Key::Style), Kind::Styles).value(style::ALL[self.settings.style % style::ALL.len()].name).say(t(Key::SayStyle)),
                Entry::opens(t(Key::ControllerSounds), Kind::SoundsPage).value(match Wanted::from_setting(&self.settings.sounds) {
                    Wanted::On => t(Key::On),
                    Wanted::KeyboardOnly => t(Key::KeyboardOnly),
                    Wanted::Off => t(Key::Off),
                })
                .say(t(Key::SaySounds)),
                Entry::new(t(Key::InvertWheel), Action::InvertWheel)
                    .value(self.on_off(self.settings.invert_wheel)).lit(self.settings.invert_wheel)
                    .say(t(if self.settings.invert_wheel { Key::InvertWheelOn } else { Key::InvertWheelOff })),
                Entry::new(t(Key::SplitRings), Action::SplitRings)
                    .value(self.on_off(self.settings.split_rings)).lit(self.settings.split_rings)
                    .say(t(if self.settings.split_rings { Key::SplitRingsOn } else { Key::SplitRingsOff })),
                Entry::opens(t(Key::PowerSettingsWords), Kind::PowerSettings),
                Entry::opens(t(Key::HapticsWords), Kind::HapticsChoices).value(self.haptics_label(&self.settings.haptics)),
                slide_row(t(Key::Brightness), Slide::Brightness, self.settings.brightness.to_string()).say(t(Key::SayBrightness)),
                Entry::opens(t(Key::AdvancedSettings), Kind::ControllerAdvanced).say(t(Key::SayAdvanced)),
            ]
            .into_iter()
            // Only a house with both S1 and S2 rooms has rings to part.
            .filter(|e| e.action != Action::SplitRings || self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect::<std::collections::HashSet<_>>().len() > 1)
            .collect(),
            Kind::PowerSettings => vec![
                Entry::opens(t(Key::ScreenOffWords), Kind::DisplaySleepPair).say(t(Key::SayDisplaySleep)),
                Entry::opens(t(Key::KeepNowWords), Kind::KeepNowPair).say(t(Key::SayKeepNowWords)),
                Entry::opens(t(Key::DeviceSleepWords), Kind::DeviceSleepChoices).value(sleep_label(self.locale(), self.settings.device_sleep)).say(t(Key::SayDeviceSleepWords)),
                // (In round numbers: frames keep step with the screen, so one that refreshes
                // 65 times a second shows 65, 32, and 16.)
                Entry::new(t(Key::FrameRateWords), Action::FrameRate).value(format!("{} fps", self.settings.frame_rate)).say(t(Key::SayFrameRateWords)),
                Entry::new(t(Key::BatteryPercentWords), Action::BatteryPercent)
                    .value(self.on_off(self.settings.battery_percent))
                    .lit(self.settings.battery_percent)
                    .say(t(Key::SayBatteryPercentWords)),
            ]
            .into_iter()
            .filter(|e| self.can_sleep() || !matches!(&e.action, Action::Open(Kind::DeviceSleepChoices, _)))
            .collect(),
            Kind::SoundsPage => {
                let now = Wanted::from_setting(&self.settings.sounds);
                let mut rows: Vec<Entry> = [(Wanted::On, Key::On), (Wanted::KeyboardOnly, Key::KeyboardOnly), (Wanted::Off, Key::Off)]
                    .into_iter()
                    .map(|(w, k)| Entry::new(t(k), Action::SetSounds(w.setting().to_owned())).check(w == now))
                    .collect();
                // How loud they are: Sonora Pocket's own, since a browser's
                // sounds have the computer's volume.
                if now != Wanted::Off {
                    rows.push(slide_row(t(Key::Volume), Slide::SoundVolume, self.settings.sounds_volume.to_string()));
                }
                rows
            }
            Kind::LocationHow => vec![Entry::new(t(Key::EnterZip), Action::ChangeLocation), Entry::opens(t(Key::PickCity), Kind::PickCity("r0".to_owned()))],
            Kind::SaveQueueHow => vec![Entry::new(t(Key::QueueEnterNew), Action::SaveQueueNew), Entry::opens(t(Key::QueueSaveOver), Kind::SaveQueueOver)],
            Kind::SaveQueueOver => self
                .save_over
                .iter()
                .map(|(id, title)| Entry::opens(title.clone(), Kind::SaveQueueAsk(id.clone(), title.clone())).with(Action::Open(Kind::SaveQueueAsk(id.clone(), title.clone()), t(Key::SaveQueue).to_owned())))
                .collect(),
            Kind::SaveQueueAsk(id, title) => vec![Entry::new(t(Key::Save), Action::SaveQueueOver(id.clone(), title.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::FolderSorts => ["songName", "songNumber", "fileName"]
                .into_iter()
                .map(|mode| Entry::new(t(folder_sort_key(mode)), Action::FolderSort(mode.to_owned())).check(mode == self.settings.folder_sort))
                .collect(),
            Kind::HapticsChoices => ["off", "light", "strong"]
                .into_iter()
                .map(|h| Entry::new(self.haptics_label(h), Action::HapticsSet(h.to_owned())).check(h == self.settings.haptics))
                .collect(),
            Kind::DisplaySleepPair => [(Key::UndockedWords, false), (Key::DockedWords, true)]
                .into_iter()
                .map(|(name, docked)| Entry::opens(t(name), Kind::DisplaySleepChoices(docked)).value(sleep_label(self.locale(), self.display_sleep(docked))).say(t(Key::SayDisplaySleep)))
                .collect(),
            Kind::KeepNowPair => [(Key::UndockedWords, false), (Key::DockedWords, true)]
                .into_iter()
                .map(|(name, docked)| Entry::opens(t(name), Kind::KeepNowChoices(docked)).value(self.keep_now_label(self.keep_now(docked))).say(t(Key::SayKeepNowWords)))
                .collect(),
            Kind::KeepNowChoices(docked) => KEEP_NOW.iter().map(|s| Entry::new(self.keep_now_label(*s), Action::KeepNowSet(*s, *docked)).check(*s == self.keep_now(*docked)).say(t(Key::SayKeepNowWords))).collect(),
            Kind::DeviceSleepChoices => rest::DEVICE_SLEEP.iter().map(|s| Entry::new(sleep_label(self.locale(), *s), Action::DeviceSleepSet(*s)).check(*s == self.settings.device_sleep).say(t(Key::SayDeviceSleepWords))).collect(),
            Kind::DisplaySleepChoices(docked) => DISPLAY_SLEEP
                .iter()
                .map(|s| Entry::new(sleep_label(self.locale(), *s), Action::DisplaySleepSet(*s, *docked)).check(*s == self.display_sleep(*docked)).say(t(Key::SayDisplaySleep)))
                .collect(),
            Kind::ControllerAdvanced => vec![
                Entry::opens_plain(t(Key::AccountTitle), Kind::Account).detail(match &self.account {
                    Some((true, email)) => email.clone(),
                    Some((false, _)) => t(Key::NotSignedIn).to_owned(),
                    None => String::new(),
                }),
                Entry::opens_plain(format!("{} ({})", t(Key::Language), strings::LOCALE_NAMES[strings::locale_index(&self.settings.locale)]), Kind::Languages)
                    .with(Action::Open(Kind::Languages, t(Key::Language).to_owned())),
            ]
            .into_iter()
            .chain(self.usage_row())
            .chain([
                // A developer's switch, named as developers name it.
                Entry::new("Debug", Action::Debug).value(self.on_off(self.settings.debug)).say(t(Key::SayDebugWords)),
                Entry::opens_plain(t(Key::TurnOff), Kind::PowerAsk(false)),
                Entry::opens_plain(t(Key::Restart), Kind::PowerAsk(true)),
            ])
            .collect(),
            Kind::Account => match (&self.account_token, &self.account) {
                (Some((_, true)), signed) => vec![Entry::waits(if matches!(signed, Some((true, _))) { "" } else { t(Key::SigningIn) })],
                (_, Some((true, _))) => vec![Entry::new(t(Key::SignOut), Action::AccountSignOut)],
                (_, Some((false, _))) => vec![Entry::new(t(Key::SignIn), Action::AccountSignIn)],
                (_, None) => Vec::new(),
            },
            Kind::PowerMenu => vec![
                Entry::new(t(Key::Cancel), Action::Cancel).say(t(Key::SayPowerCancel)),
                Entry::new(t(Key::Lock), Action::Lock).say(t(Key::LockSay)),
                Entry::new(t(Key::TurnOff), Action::Host(HostAction::PowerOff)).say(t(Key::TurnOffWords)),
                Entry::new(t(Key::Restart), Action::Host(HostAction::Restart)).say(t(Key::RestartText)),
            ],
            Kind::PowerAsk(restart) => vec![
                if *restart { Entry::new(t(Key::RestartAction), Action::Host(HostAction::Restart)) } else { Entry::new(t(Key::TurnOffAction), Action::Host(HostAction::PowerOff)) },
                Entry::new(t(Key::Cancel), Action::Cancel),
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
                    // The room chosen from every room's timers, or the one in hand.
                    let on = match &self.sleep_for {
                        Some(room) => self.sleep_all_left().iter().any(|(u, _)| u == room),
                        None => self.sleep_seconds().is_some(),
                    };
                    Entry::new(title, Action::Sleep(minutes)).check(minutes == 0 && !on)
                })
                .collect(),
            Kind::NetworkMenu(name) => {
                let network = self.wifi.networks.iter().find(|n| n.name == *name);
                let mut rows = Vec::new();
                if self.wifi.connected.as_deref() == Some(name.as_str()) {
                    rows.push(Entry::opens(t(Key::NetDetails), Kind::WifiStatus).with(Action::Open(Kind::WifiStatus, name.clone())));
                } else {
                    rows.push(Entry::new(t(Key::JoinNetworkWords), Action::JoinNetwork(name.clone())));
                }
                if network.is_none_or(|n| n.security == Security::Password) {
                    rows.push(Entry::new(t(Key::ChangePasswordWords), Action::NetworkPassword(name.clone())));
                }
                rows.push(Entry::opens(t(Key::ForgetNetworkWords), Kind::ForgetNetworkAsk(name.clone())).with(Action::Open(Kind::ForgetNetworkAsk(name.clone()), t(Key::ForgetNetworkWords).to_owned())));
                rows
            }
            Kind::ForgetNetworkAsk(name) => vec![Entry::new(t(Key::ForgetWords), Action::ForgetNetwork(name.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::Bluetooth => self.bluetooth_entries(),
            Kind::Output => self.output_entries(),
            Kind::FmRadio => self.fm_entries(),
            Kind::FmTune => self.fm_dial_entries(),
            Kind::BtDevice(address) => self.bt_device_entries(address),
            Kind::BtForgetAsk(address) => vec![Entry::new(t(Key::ForgetWords), Action::BtForget(address.clone())), Entry::new(t(Key::Cancel), Action::Cancel)],
            Kind::BtPairAsk => vec![Entry::new(t(Key::BluetoothPair), Action::BtConfirm(true)), Entry::new(t(Key::Cancel), Action::BtConfirm(false))],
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
                .map(|network| {
                    let here = self.wifi.connected.as_deref() == Some(network.name.as_str());
                    let mut entry = Entry::new(network.name.clone(), Action::Network(network.name.clone())).value("\u{2022}".repeat(network.bars.clamp(1, 4) as usize));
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
                // A network that does not announce its name is typed in.
                // The row waits for the first look to end, so that it is
                // not alone under "Loading".
                .chain((!self.wifi.networks.is_empty() || !self.wifi.scanning).then(|| Entry::new(t(Key::HiddenNetwork), Action::OtherNetwork)))
                .collect(),
            Kind::Updates => {
                // The app and its version. How it stands is said at the left;
                // only why a look failed is said here.
                let mut app = Entry::new("Sonora Pocket", Action::None).value(env!("CARGO_PKG_VERSION"));
                match &self.update {
                    Update::Failed(why) => app = app.detail(self.update_failure(why)),
                    _ => {}
                }
                let mut rows = vec![app];
                // The changes stay over Update while it installs, so that
                // the row chosen stays under the wheel.
                if matches!(self.update, Update::Available(_) | Update::Working(_)) {
                    rows.extend(self.changes_row());
                }
                match &self.update {
                    Update::Available(version) => rows.push(Entry::new(t(Key::UpdateStart), Action::Host(HostAction::InstallUpdate)).detail(strings::fill(t(Key::VersionOf), &[("version", version)]))),
                    Update::Working(percent) => rows.push(Entry::new(t(Key::UpdateStart), Action::None).value(format!("{percent}%"))),
                    _ => {}
                }
                rows.extend(self.speaker_update_rows());
                rows
            }
            Kind::Usage | Kind::UsageAsk => self.usage_rows(&list.kind),
            Kind::UpdateOffer => match &self.update {
                Update::Available(version) => self
                    .changes_row()
                    .into_iter()
                    .chain([
                        Entry::new(t(Key::UpdateStart), Action::UpdateNow).detail(strings::fill(t(Key::VersionOf), &[("version", version)])),
                        Entry::new(t(Key::UpdateNotNow), Action::Cancel),
                    ])
                    .collect(),
                // Chosen: how far it has come, until the app starts again.
                Update::Working(percent) => vec![Entry { dim: true, ..Entry::new(t(Key::UpdateStart), Action::None).value(format!("{percent}%")) }],
                Update::Failed(why) => vec![Entry::new(self.update_failure(why), Action::None).dim(), Entry::new(t(Key::Ok), Action::Cancel)],
                _ => vec![Entry::new(t(Key::Ok), Action::Cancel)],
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
            Kind::About | Kind::AboutSonora | Kind::Licenses | Kind::UpdateChanges | Kind::UsageSent => Vec::new(),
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

    /// Whether the alarms are every system's, each read through one of its
    /// rooms: in a house of two systems (S1 and S2), and with this player's
    /// own room in hand, which is of no system (Sonora's useAlarms).
    fn alarms_every(&self) -> bool {
        self.state.households.len() > 1 || self.is_local()
    }

    /// The room each system's alarms are read through: its first that is
    /// online, else its first.
    fn alarm_readers(&self) -> Vec<String> {
        self.state
            .households
            .iter()
            .filter_map(|h| {
                let known = h.zone_uuids.iter().filter(|u| *u != LOCAL_UUID).filter_map(|u| self.zone(u));
                known.clone().find(|z| z.online).or_else(|| known.clone().next()).map(|z| z.uuid.clone())
            })
            .collect()
    }

    /// The system a room is of.
    fn system_of(&self, uuid: &str) -> Option<&str> {
        self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| u == uuid)).map(|h| h.id.as_str())
    }

    /// The rooms an alarm may be for, by name: every system's in a house
    /// of two, else those of the room in hand's system (the first system
    /// with this player's own room in hand).
    fn alarm_rooms(&self) -> Vec<&Zone> {
        let several = self.state.households.len() > 1;
        let mine = self.controlled().and_then(|z| self.state.households.iter().find(|h| h.zone_uuids.contains(&z.uuid))).or(self.state.households.first());
        let mut rooms: Vec<&Zone> = self
            .state
            .zones
            .iter()
            .filter(|z| z.uuid != LOCAL_UUID)
            .filter(|z| if several { self.system_of(&z.uuid).is_some() } else { mine.is_some_and(|h| h.zone_uuids.contains(&z.uuid)) })
            .collect();
        rooms.sort_by(|a, b| a.name.cmp(&b.name));
        rooms
    }

    /// The room a change to an alarm goes through, and the speakers' own
    /// id for it. Every system's list keeps a room's alarm as
    /// "room|number"; a scene's alarm is Sonora's and keeps its own id.
    fn alarm_target(&self, id: &str) -> (String, String) {
        if !self.alarms_every() {
            return (self.browse_room(), id.to_owned());
        }
        match id.rsplit_once('|') {
            Some((room, own)) => (room.to_owned(), own.to_owned()),
            None => (self.alarm_readers().into_iter().next().unwrap_or_default(), id.to_owned()),
        }
    }

    /// One system's alarms have come in. Once every system's have, they
    /// are the list's answer together: a room's alarm by "room|number",
    /// and a scene's, which every system lists, once.
    fn alarm_part(&mut self, token: u64, result: Result<String, String>) {
        let Some((_, parts)) = &mut self.alarm_reads else { return };
        if let Some(part) = parts.iter_mut().find(|(t, _)| *t == token) {
            part.1 = Some(result);
        }
        if parts.iter().any(|(_, r)| r.is_none()) {
            return;
        }
        let Some((list_token, parts)) = self.alarm_reads.take() else { return };
        let mut rooms = Vec::new();
        let mut scenes: Vec<serde_json::Value> = Vec::new();
        for (_, answer) in parts {
            let body = match answer {
                Some(Ok(body)) => body,
                Some(Err(error)) => return self.reply(list_token, Err(error)),
                None => continue,
            };
            let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            for mut alarm in value.get("alarms").and_then(|a| a.as_array()).cloned().unwrap_or_default() {
                let id = alarm.get("ID").map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())).unwrap_or_default();
                if alarm.get("scene").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty()) {
                    if !scenes.iter().any(|a| a.get("ID") == alarm.get("ID")) {
                        scenes.push(alarm);
                    }
                    continue;
                }
                let room = alarm.get("RoomUUID").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                alarm["ID"] = serde_json::Value::String(format!("{room}|{id}"));
                rooms.push(alarm);
            }
        }
        rooms.extend(scenes);
        self.reply(list_token, Ok(serde_json::json!({ "alarms": rooms }).to_string()));
    }

    /// Where the reading of a room's queue begins: at its top, or about the
    /// song playing where the first page would not have that one and those
    /// after it (CR300 reads as far as eight past it).
    fn queue_opens_at(&self) -> usize {
        let playing = self.controlled().filter(|z| z.transport.on_queue()).map_or(0, |z| z.transport.track_number as usize);
        if playing + 8 > PAGE { playing - PAGE / 2 } else { 0 }
    }

    /// Ask for a page of a fetched list.
    fn fetch(&mut self, list: &mut ListScreen, start: usize) {
        list.reading = start;
        // The list of the player's own room is held here, all of it.
        if list.kind == Kind::Queue && self.is_local() {
            let mut rows = self.local_queue_rows();
            list.message.clear();
            if rows.is_empty() {
                list.message = self.queue_empty();
            } else {
                rows.extend(self.queue_tail_rows());
            }
            (list.loading, list.fetching) = (false, false);
            list.leave_foot();
            list.set_entries(rows);
            list.to_foot();
            return;
        }
        // A shelf of a service's home: its rows came with the home.
        if let Kind::Service { sid, item } = &list.kind {
            if let Some(rows) = self.shelves.get(&(*sid, item.clone())).filter(|_| start == 0) {
                let token = self.next_id;
                self.next_id += 1;
                self.pending.insert(token, (list.id, Fetch::Page));
                list.fetching = true;
                self.held_replies.push((token, serde_json::json!({ "items": rows, "total": rows.len() }).to_string()));
                return;
            }
        }
        if list.kind == Kind::Alarms && self.alarms_every() {
            let token = self.next_id;
            self.next_id += 1;
            self.pending.insert(token, (list.id, Fetch::Alarms));
            list.fetching = true;
            let mut parts = Vec::new();
            for reader in self.alarm_readers() {
                let part = self.next_id;
                self.next_id += 1;
                parts.push((part, None));
                self.requests.push(Request::Get { token: part, path: format!("/api/alarms?zone={}", encode(&reader)) });
            }
            if parts.is_empty() {
                self.held_replies.push((token, "{\"alarms\":[]}".to_owned()));
            } else {
                self.alarm_reads = Some((token, parts));
            }
            return;
        }
        let zone = encode(&self.browse_room());
        let account = search::as_account(&list.account);
        let (path, fetch) = match &list.kind {
            Kind::Queue => (format!("/api/queue/{zone}?start={start}&count={PAGE}"), Fetch::Page),
            Kind::Browse(id) => (format!("/api/browse?object_id={}&zone={zone}&start={start}&count={PAGE}", encode(id)), Fetch::Page),
            Kind::Service { sid, item } => (format!("/api/services/{sid}/browse?zone={zone}&item={}&index={start}&count={PAGE}{account}", encode(item)), Fetch::Page),
            Kind::Favorites => (format!("/api/favorites?zone={zone}"), Fetch::Whole),
            Kind::Playlists => (format!("/api/playlists?zone={zone}"), Fetch::Whole),
            Kind::SavedRadio => (format!("/api/radio?zone={zone}"), Fetch::Whole),
            Kind::Alarms => (format!("/api/alarms?zone={zone}"), Fetch::Alarms),
            Kind::PlaylistPick => (format!("/api/playlists?zone={zone}"), Fetch::Whole),
            Kind::ServicePlaylists(sid) => {
                let of = search::as_account(self.info().map_or("", |i| &i.account));
                (format!("/api/services/{sid}/user-playlists?zone={zone}{of}"), Fetch::Whole)
            }
            Kind::PickCity(item) => (format!("/api/services/254/browse?zone={zone}&item={}&index={start}&count={PAGE}", encode(item)), Fetch::Page),
            Kind::Scenes => ("/api/scenes".to_owned(), Fetch::Scenes),
            Kind::MyServices(_) | Kind::AvailableServices(_) => ("/api/services".to_owned(), Fetch::ServiceAdmin),
            Kind::SearchBy(Some(sid)) => (format!("/api/services/{sid}/search?zone={zone}&term={account}"), Fetch::Categories(*sid)),
            Kind::SearchResults { sid: Some(sid), category, term } => {
                (format!("/api/services/{sid}/search?zone={zone}&term={}&category={}&count=30{account}", encode(term), encode(category)), Fetch::Found)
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
        let favorite = item.kind == "favorite";
        let unavailable = favorite && item.available == Some(false);
        let restricted = !favorite && !item.is_container && item.can_play == Some(false);
        let (title, detail) = match number {
            // A queue row says the artist, or the album of a song with none.
            Some(_) => (item.title.clone(), if item.artist.is_empty() { item.album.clone() } else { item.artist.clone() }),
            None => self.row_lines(&item),
        };
        // Marked as opening only where a press opens it (Sonora's ItemRow).
        let container = (!item.playable_leaf() && (item.is_container || item.can_enumerate == Some(true)) && !item.dead()) || (favorite && !item.browse_id.is_empty() && !unavailable);
        let mut entry = Entry::new(title, Action::None).detail(detail);
        entry.art = item.art.clone();
        entry.stand = Some(if number.is_some() { StandIn::Track } else { StandIn::of(&item) });
        // A row that cannot be played has CR300's mark in place of its
        // picture: restricted, or a favorite whose service is gone.
        if number.is_none() && (restricted || unavailable) {
            entry.art.clear();
            let mark = if restricted { "Prohibit" } else { "Warning" };
            entry.stand = crate::row_glyph::find(mark, crate::row_glyph::MENU).map(StandIn::Barred);
        }
        // An artist's picture is a circle, as services themselves show them.
        if item.item_type == "artist" && !entry.art.is_empty() {
            entry.cut = Cut::Round;
        }
        match number {
            // A queue row: its number is its place in the queue.
            Some(n) => entry.action = Action::Jump(n as u32),
            None => {
                entry.mark = if container { Mark::Opens } else { Mark::None };
                entry.dim = (!container && item.uri.is_empty()) || restricted || unavailable || item.dead();
                entry.action = Action::Item(Box::new(item), sid);
            }
        }
        entry
    }

    /// A browse row's title and what it says under it (CR300's ItemRow and
    /// subtitleOf): a favorite's description; the lines the service's
    /// display type names; an episode's date; artist and album; or how
    /// many items a container holds.
    fn row_lines(&self, item: &Item) -> (String, String) {
        let (types, parent_type, parent_kind) = &self.browse_lines;
        let typed = row_typed_lines(item, types);
        let title = match &typed {
            Some((second, true)) => format!("{} / {second}", item.title),
            _ => item.title.clone(),
        };
        if item.kind == "favorite" {
            return (title, item.description.clone());
        }
        let parent_lines: Option<Vec<&str>> = types.get(parent_type.as_str()).and_then(|t| t.get("lines")).and_then(|l| l.as_array()).map(|l| l.iter().filter_map(|v| v.as_str()).collect());
        let artist_kept = parent_lines.as_ref().is_none_or(|l| l.contains(&"artist"));
        let kind = if item.item_type.is_empty() { item.kind.as_str() } else { item.item_type.as_str() };
        if (parent_kind == "artist" || !artist_kept) && kind == "album" {
            return (title, String::new());
        }
        if (parent_kind == "artist" || parent_lines.as_ref().is_some_and(|l| !l.is_empty() && !l.contains(&"artist"))) && !item.is_container && (item.item_type.is_empty() || item.item_type == "track") {
            return (title, String::new());
        }
        if let Some((second, inline)) = typed {
            return (title, if inline { String::new() } else { second });
        }
        if item.semantic_type.starts_with("episode.") && !item.release_date.is_empty() {
            let day = now_lines::numeric_date(&item.release_date, &self.say());
            if !day.is_empty() {
                return (title, day);
            }
        }
        let container = item.is_container && !item.playable_leaf();
        let by = if item.artist.is_empty() { item.author.as_str() } else { item.artist.as_str() };
        let line = [by, item.album.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
        if (!container || matches!(kind, "album" | "playlist")) && !line.is_empty() {
            return (title, line);
        }
        let count = item.child_count.filter(|n| *n > 0).map(|n| strings::fill(self.t(if n == 1 { Key::ItemsOne } else { Key::ItemsOther }), &[("count", &n.to_string())])).unwrap_or_default();
        (title, count)
    }

    fn reply(&mut self, token: u64, result: Result<String, String>) {
        let failure = self.failures.remove(&token);
        if self.reach_reply(token, &result, failure.as_ref()) {
            return;
        }
        if self.alarm_reads.as_ref().is_some_and(|(_, parts)| parts.iter().any(|(t, _)| *t == token)) {
            return self.alarm_part(token, result);
        }
        if self.alarm_saving.as_ref().is_some_and(|(t, _)| *t == token) {
            return self.alarm_saved(result, failure);
        }
        if self.rest_reply(token, &result) {
            return;
        }
        if self.local_doubts(token, &result, failure.as_ref()) || self.local_reply(token, &result) {
            return;
        }
        if self.doom_token == Some(token) {
            return self.doom_reply(result);
        }
        if let Some((page, part)) = self.info_tokens.remove(&token) {
            return self.info_reply(page, part, result);
        }
        if let Some(said) = self.said_tokens.remove(&token) {
            return self.said_reply(said, result);
        }
        if let Some((page, place)) = self.city_peeks.remove(&token) {
            return self.city_peeked(page, &place, result);
        }
        if self.new_playlist.as_ref().is_some_and(|(t, ..)| *t == token) {
            let (_, title, what) = self.new_playlist.take().unwrap_or_default();
            let id = result.as_ref().ok().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()).and_then(|v| v.get("id").and_then(|i| i.as_str()).map(str::to_owned)).unwrap_or_default();
            match result {
                Ok(_) if !id.is_empty() => self.add_to_playlist(&id, &title, what),
                Ok(_) => self.show_toast(self.t(Key::ActionFailed).to_owned()),
                Err(e) => self.show_toast(if e.is_empty() { self.t(Key::ActionFailed).to_owned() } else { e }),
            }
            return;
        }
        if let Some(section) = self.all_tokens.remove(&token) {
            return self.section_answered(section, result);
        }
        if let Some(step) = self.link_tokens.remove(&token) {
            // Why it failed, in the reader's words where Sonora has them.
            let result = match (result, &failure) {
                (Err(_), Some(failure)) => Err(self.failure_words(failure)),
                (result, _) => result,
            };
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
        if self.ratings_token.as_ref().is_some_and(|(t, ..)| *t == token) {
            let Some((_, key, sid)) = self.ratings_token.take() else { return };
            let Ok(value) = result.and_then(|b| serde_json::from_str::<serde_json::Value>(&b).map_err(|e| e.to_string())) else {
                // Asked again in a little while.
                if let Some(r) = self.ratings.as_mut().filter(|r| r.key == key) {
                    r.age = RATINGS_EVERY - 3.0;
                } else {
                    self.ratings = Some(Ratings { key, sid, age: RATINGS_EVERY - 3.0, failed: true, ..Default::default() });
                }
                return;
            };
            let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
            let buttons = value.get("ratings").and_then(|v| v.as_array()).into_iter().flatten()
                .filter(|b| !text(b, "icon").is_empty())
                .map(|b| Rating {
                    id: b.get("id").map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())).unwrap_or_default(),
                    icon: text(b, "icon"),
                    toggled: text(b, "toggled_icon"),
                    label: text(b, "label"),
                    message: text(b, "message"),
                    inert: b.get("inert").and_then(|v| v.as_bool()).unwrap_or(false),
                })
                .collect();
            self.ratings = Some(Ratings { key, sid, item: text(&value, "item_id"), buttons, provider: Provider::from_json(&value), age: 0.0, failed: false });
            self.want_art();
            self.refresh(|_| false);
            self.dirty = true;
            return;
        }
        let next = self.next_token.as_ref().is_some_and(|(t, ..)| *t == token);
        if next || self.prev_token.as_ref().is_some_and(|(t, ..)| *t == token) {
            let Some((_, room, place)) = (if next { self.next_token.take() } else { self.prev_token.take() }) else { return };
            let page: model::Page = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
            // A song with no title of its own yet has no next line: its
            // URI is never shown as words.
            let words = page.items.first().filter(|i| !model::words(&i.title).is_empty()).map(|i| [model::words(&i.title), model::words(&i.artist)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ")).unwrap_or_default();
            if words.is_empty() {
                self.next_retry = NEXT_RETRY;
            }
            if next {
                self.next_song = Some((room, place, words));
            } else {
                self.prev_song = Some((room, place, words));
            }
            self.dirty = true;
            return;
        }
        if let Some(said) = self.lib_sent.remove(&token) {
            match result {
                Ok(_) => self.show_toast(said),
                Err(_) => self.change_refused(failure),
            }
            return self.refresh(|k| lib_list(k).is_some());
        }
        let Some(result) = self.playlist_reply(token, result, &failure) else { return };
        if let Some(list_id) = self.letter_tokens.remove(&token) {
            let letters: Vec<(char, usize)> = result
                .ok()
                .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
                .and_then(|v| v.get("letters").and_then(|l| l.as_array()).cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|l| Some((crate::letters::letter_named(l.get("letter")?.as_str()?), l.get("index")?.as_u64()? as usize)))
                .collect();
            if let Some(Screen::List(list)) = self.stack.iter_mut().find(|s| matches!(s, Screen::List(l) if l.id == list_id)) {
                list.letters = letters;
                list.starts.take();
            }
            return;
        }
        if self.radio_location_token == Some(token) {
            self.radio_location_token = None;
            if let Some(v) = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()) {
                let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
                self.radio_location = (get("node"), get("city"));
            }
            return self.refresh(|k| matches!(k, Kind::Service { sid: 254, item } if item == "root"));
        }
        if self.services_token == Some(token) {
            self.services_token = None;
            // An answer without households, or none, leaves an empty list:
            // Now Playing asks once, for the playing service's logo.
            let value = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).unwrap_or_default();
            self.services = value.get("households").cloned().filter(|v| v.is_array()).unwrap_or(serde_json::json!([]));
            self.want_art();
            let told = std::mem::take(&mut self.services_told);
            if told {
                self.close_gone_services();
            }
            let again = self.learn_accounts();
            return self.refresh(|k| *k == Kind::Music || (told && matches!(k, Kind::Service { .. })) || again.contains(k));
        }
        if let Some(household) = self.library_tokens.remove(&token) {
            match result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object()) {
                Some(v) => {
                    if let Some((h, id)) = &self.share_removing {
                        let listed = v.get("shares").and_then(|s| s.as_array()).is_some_and(|s| s.iter().any(|x| x.get("id").and_then(|i| i.as_str()) == Some(id.as_str())));
                        if *h == household && !listed {
                            self.share_removing = None;
                        }
                    }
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
            self.updates_looking.remove(&household);
            if let Some(v) = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()) {
                self.speaker_updates.insert(household, v);
            }
            return self.refresh(|_| false);
        }
        if let Some(uuid) = self.details_tokens.remove(&token) {
            let value = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object());
            match value {
                Some(v) => {
                    self.player_details.insert(uuid, v);
                }
                // A refusal keeps what was known; nothing known, it is
                // known there is nothing.
                None => {
                    if self.player_details.contains_key(&uuid) {
                        self.show_toast(self.t(Key::ActionFailed).to_owned());
                    } else {
                        self.player_details.insert(uuid, serde_json::json!({}));
                    }
                }
            }
            return self.refresh(|k| matches!(k, Kind::AboutPlayer(_) | Kind::RoomSetup(_) | Kind::PlayerColor(_)));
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
        if let Some((_, changes)) = self.account_token.filter(|(t, _)| *t == token) {
            self.account_token = None;
            match result {
                Ok(body) => {
                    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let signed = v.get("signed_in").and_then(|x| x.as_bool()).unwrap_or(false);
                    let email = v.get("email").and_then(|x| x.as_str()).unwrap_or("").to_owned();
                    self.account = Some((signed, email));
                    if changes {
                        self.account_error.clear();
                    }
                }
                // A look that fails reads as signed out; a sign-in or out
                // that fails says why.
                Err(why) if changes => self.account_error = why,
                Err(_) => self.account = Some((false, String::new())),
            }
            // What the speakers can say changes with the account.
            if changes {
                self.post("/api/refresh".to_owned(), String::new());
            }
            return self.refresh(|_| false);
        }
        if self.sleep_all_token == Some(token) {
            self.sleep_all_token = None;
            let value: serde_json::Value = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
            self.sleep_all = value
                .get("items")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|row| Some((row.get("zone")?.as_str()?.to_owned(), model::parse_time(row.get("remaining")?.as_str()?)? as i64)))
                .filter(|(_, s)| *s > 0)
                .collect();
            self.sleep_all_at = self.now_utc;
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
        if self.scenes_token == Some(token) {
            self.scenes_token = None;
            if let Some(value) = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).filter(|v| v.is_object()) {
                self.scenes = value;
                self.redo_scene_list();
                self.refresh(|_| false);
            }
            return;
        }
        if let Some((name, ended)) = self.scene_tokens.remove(&token) {
            let report = result.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok());
            let text = self.scene_report(&name, report.as_ref(), ended);
            self.show_toast(text);
            self.scene_busy = None;
            return self.read_scenes();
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
        self.page_came(at, fetch, result);
        if matches!(self.stack.get(at), Some(Screen::List(l)) if l.stale && !l.fetching) {
            self.read_from_start(at);
        }
    }

    /// A page of the list in this place on the stack is here, or can't be had.
    fn page_came(&mut self, at: usize, fetch: Fetch, result: Result<String, String>) {
        let Screen::List(ListScreen { id: screen, .. }) = self.stack[at] else { return };
        let (kind, account, had, shift, subject) = match &self.stack[at] {
            Screen::List(l) => (l.kind.clone(), l.account.clone(), l.entries.len(), l.shift, l.subject.as_ref().map(|i| (i.display_type.clone(), i.item_type.clone())).unwrap_or_default()),
            _ => return,
        };
        // A later page that fails leaves the rows shown (Sonora's
        // followPages). One gone to by its letter is what is looked at, and
        // says what is wrong with it.
        let later = matches!(&self.stack[at], Screen::List(l) if l.reading > 0 && l.focused().is_some_and(|e| !e.hole));
        let sid = kind.service();

        let mut entries = Vec::new();
        let mut message = String::new();
        let mut failed = false;
        // The service will not have Sonora as a caller.
        let mut turned_away = false;
        let mut next = None;
        let mut total = 0;
        let mut append = false;
        // A page read into the places of rows not read yet, part way down.
        let mut splice = None;
        // The rows of the list's own put before the others, and how many
        // rows the others make more than they are where they come from.
        let (mut heads, mut more) = (0, 0);
        // How many rows came.
        let mut read = 0;
        match result {
            // No answer: asked for again as the wheel goes on.
            Err(_) if later => {
                if let Screen::List(list) = &mut self.stack[at] {
                    list.fetching = false;
                }
                return;
            }
            Err(error) => (message, failed) = (error, true),
            Ok(body) => match fetch {
                Fetch::Page | Fetch::Whole => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    self.link_needed.remove(&screen);
                    self.browse_lines = (value.get("display_types").cloned().unwrap_or_default(), subject.0.clone(), subject.1.clone());
                    if let Some(error) = value.get("error") {
                        // Refused: the list ends with what it has.
                        if later {
                            self.browse_lines = Default::default();
                            if let Screen::List(list) = &mut self.stack[at] {
                                (list.fetching, list.next) = (false, None);
                            }
                            return;
                        }
                        (message, failed) = (self.page_error(&value), true);
                        let is = |k: &str| error.get(k).and_then(|v| v.as_bool()) == Some(true);
                        turned_away = is("refuses_caller") || is("system_login_refused");
                        // A service the speakers have but Sonora has no
                        // login for: CR300's words, and a row that links it.
                        if let (Some(sid), true) = (sid, is("needs_auth")) {
                            message.clear();
                            entries.extend(self.needs_link(screen, sid, account.clone()));
                        }
                    }
                    // A service's home that comes as shelves (Sonos Radio's):
                    // a shelf with an id is one row that opens it, with its
                    // rows kept for it, and one without lists its rows here;
                    // the rows on no shelf follow (CR300's shelves).
                    let mut shelved = Vec::new();
                    if let (Some(sid), Some(items)) = (sid, value.get("items").and_then(|v| v.as_array())) {
                        if items.iter().any(|i| i.get("children").and_then(|c| c.as_array()).is_some_and(|c| !c.is_empty())) {
                            for shelf in items.iter().filter(|i| i.get("children").and_then(|c| c.as_array()).is_some_and(|c| !c.is_empty())) {
                                let children = shelf["children"].as_array().cloned().unwrap_or_default();
                                let id = shelf.get("id").and_then(|v| v.as_str()).unwrap_or("");
                                if id.is_empty() {
                                    for child in children {
                                        if let Ok(item) = serde_json::from_value::<model::Item>(child) {
                                            shelved.push(self.item_entry(item, Some(sid), None));
                                        }
                                    }
                                } else {
                                    let itself: serde_json::Map<_, _> = shelf.as_object().into_iter().flatten().filter(|(name, _)| *name != "children").map(|(name, v)| (name.clone(), v.clone())).collect();
                                    let item: Item = serde_json::from_value(itself.into()).unwrap_or_default();
                                    self.shelves.insert((sid, id.to_owned()), children);
                                    let mut row = Entry::opens(item.title.clone(), Kind::Service { sid, item: id.to_owned() }).stand(StandIn::of(&item));
                                    row.art = item.art;
                                    shelved.push(row);
                                }
                            }
                        }
                    }
                    let shelf_count = shelved.len();
                    entries.extend(shelved);
                    // New Playlist leads the playlists to add to (CR300's
                    // AddToPlaylistWindow and ServicePlaylistWindow); a
                    // service's lists only those the account may change.
                    if matches!(kind, Kind::PlaylistPick | Kind::ServicePlaylists(_)) {
                        entries.push(Entry::new(self.t(Key::NewPlaylist), Action::NewPlaylist).lead("Plus"));
                    }
                    if matches!(kind, Kind::ServicePlaylists(_)) {
                        let editable: Vec<&serde_json::Value> = value.get("items").and_then(|v| v.as_array()).into_iter().flatten().filter(|i| i.get("editable").and_then(|e| e.as_bool()) == Some(true)).collect();
                        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
                        for row in editable {
                            let mut entry = Entry::new(text(row, "title"), Action::AddToServicePlaylist(text(row, "id"), text(row, "title"))).detail(text(row, "owner"));
                            entry.art = text(row, "art");
                            entries.push(entry.stand(StandIn::Container));
                        }
                    }
                    let mut page: model::Page = serde_json::from_value(value).unwrap_or_default();
                    if matches!(kind, Kind::ServicePlaylists(_)) {
                        page.items.clear();
                    }
                    // A library folder's rows in the order chosen, a page
                    // at a time; folders stay ahead of files.
                    if matches!(&kind, Kind::Browse(id) if id.starts_with("S:")) {
                        sort_folder(&mut page.items, &self.settings.folder_sort);
                    }
                    // Where it goes in the list: at its end, or among rows
                    // that wait to be read.
                    let start = page.start.max(page.index);
                    append = start > 0 && had > 0 && start + shift >= had;
                    splice = (start > 0 && !append && page.total > 0).then_some(start + shift);
                    let base = if append || splice.is_some() { start } else { 0 };
                    let count = page.items.len();
                    read = count;
                    total = if matches!(fetch, Fetch::Whole) { count } else { page.total };
                    if matches!(fetch, Fetch::Page) && count > 0 && base + count < total {
                        next = Some(base + count);
                    }
                    if shelf_count > 0 {
                        page.items.retain(|i| i.children.is_empty());
                        total = total.max(entries.len() + page.items.len());
                        more = (entries.len() + page.items.len()).saturating_sub(count);
                    }
                    // An album's songs have their numbers at their heads.
                    let album = matches!(&self.stack[at], Screen::List(l) if l.subject.as_deref().is_some_and(|page| collection(page) == "album"));
                    for (i, item) in page.items.into_iter().enumerate() {
                        // A place opens on the places in it until it is
                        // known to hold stations: then it is a city to pick.
                        if matches!(kind, Kind::PickCity(_)) && item.is_container {
                            let token = self.next_id;
                            self.next_id += 1;
                            self.city_peeks.insert(token, (screen, item.id.clone()));
                            let zone = encode(&self.browse_room());
                            self.requests.push(Request::Get { token, path: format!("/api/services/254/browse?zone={zone}&item={}&index=0&count=1", encode(&item.id)) });
                            let mut entry = Entry::opens(item.title.clone(), Kind::PickCity(item.id.clone()));
                            entry.art = item.art.clone();
                            entries.push(entry.stand(StandIn::of(&item)));
                            continue;
                        }
                        if kind == Kind::PlaylistPick {
                            entries.push(Entry::new(item.title.clone(), Action::AddToPlaylist(item.id.clone(), item.title.clone())).lead("Playlist"));
                            continue;
                        }
                        let number = (kind == Kind::Queue).then_some(base + i + 1);
                        if let Some(n) = number {
                            self.queue_items.insert(n as u32, item.clone());
                        }
                        let song = (album && !item.is_container).then(|| item.title.clone());
                        let entry = self.item_entry(item, sid, number);
                        entries.push(match song {
                            Some(title) => entry.numbered(base + i + 1, title),
                            None => entry,
                        });
                    }
                    if matches!(kind, Kind::PlaylistPick | Kind::ServicePlaylists(_)) {
                        total = entries.len();
                    }
                }
                Fetch::Categories(_) | Fetch::Found if !body.is_empty() => {
                    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    self.browse_lines = (value.get("display_types").cloned().unwrap_or_default(), String::new(), String::new());
                    if value.get("error").is_some() {
                        (message, failed) = (self.page_error(&value), true);
                    }
                    let found: Found = serde_json::from_value(value).unwrap_or_default();
                    if let Fetch::Categories(service) = fetch {
                        let mut kinds = self.criteria(found.available);
                        // With nothing to choose between, the keyboard comes
                        // in place of the page.
                        if kinds.len() < 2 && !failed && at + 1 == self.stack.len() {
                            let (category, label) = kinds.pop().unwrap_or_default();
                            self.browse_lines = Default::default();
                            self.stack.pop();
                            self.ask_for_words(Some(service), category, label);
                            self.dirty = true;
                            return;
                        }
                        entries.extend(kinds.into_iter().map(|(category, label)| Entry::new(label.clone(), Action::SearchIn { sid: Some(service), category, label })));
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
                    self.scenes = serde_json::from_str(&body).unwrap_or_default();
                    entries = self.scene_list();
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
                        let time = self.clock_label(alarm.start_time.get(..5).unwrap_or(&alarm.start_time));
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
                    let no_rooms = !self.state.zones.iter().any(|z| z.uuid != LOCAL_UUID);
                    entries.push(Entry { dim: no_rooms, ..Entry::new(self.t(Key::NewAlarm), Action::EditAlarm(None)).adds("Plus") });
                    total = entries.len();
                }
            },
        }
        let first_page = !append && splice.is_none();
        if let (Kind::Service { sid, item }, true) = (&kind, first_page) {
            let mut lead = Vec::new();
            // One that has closed down says so, with the way to take it off
            // the system beside it.
            let ended = if failed && !message.is_empty() { self.remove_ended(*sid, &account) } else { None };
            if let Some(row) = ended {
                failed = false;
                lead.push(row);
            } else if item == "root" && !self.link_needed.contains_key(&screen) && !turned_away && self.can_search(*sid, &account) {
                // Its own list begins with Search, which searches it, also
                // where there is nothing else on the page. One that can't be
                // searched has none.
                lead.push(Entry::opens(self.t(Key::Search).to_owned(), Kind::SearchBy(Some(*sid))).bare());
                if entries.is_empty() && message.is_empty() && *sid != 254 {
                    message = self.t(Key::Empty).to_owned();
                }
            }
            // Radio's own rows come next: the stations and shows kept, and
            // the radio nearby.
            if *sid == 254 && item == "root" {
                let (node, city) = self.radio_location.clone();
                let local = if city.is_empty() { self.t(Key::LocalRadio).to_owned() } else { strings::fill(self.t(Key::LocalRadioIn), &[("city", &city)]) };
                let local_item = if node.is_empty() { "local".to_owned() } else { node };
                lead.push(Entry::opens(self.t(Key::MyStations).to_owned(), Kind::Browse("R:0/0".into())));
                lead.push(Entry::opens(self.t(Key::MyShows).to_owned(), Kind::Browse("R:0/1".into())));
                lead.push(Entry::opens(local, Kind::Service { sid: 254, item: local_item }));
            }
            // Local radio begins with the way to move it.
            if *sid == 254 && (item == "local" || (!self.radio_location.0.is_empty() && *item == self.radio_location.0)) {
                lead.push(Entry::opens(self.t(Key::ChangeLocation), Kind::LocationHow));
            }
            heads = lead.len();
            entries.splice(0..0, lead);
        }
        if entries.is_empty() && message.is_empty() && !append {
            message = match &kind {
                Kind::Queue => self.queue_empty(),
                Kind::SearchResults { sid, category, .. } => strings::fill(self.t(Key::NoResults), &[("category", &self.searched(*sid, category))]),
                _ => self.t(Key::Empty).to_owned(),
            };
        }

        if first_page && !entries.is_empty() && message.is_empty() && self.lib_edit.as_ref() != Some(&kind) {
            if let Some(Screen::List(l)) = self.stack.get(at) {
                if let Some(row) = l.subject.as_deref().and_then(|page| self.whole_row(page, total)) {
                    entries.insert(0, row);
                    heads += 1;
                }
            }
        }
        self.browse_lines = Default::default();
        let Screen::List(list) = &mut self.stack[at] else { return };
        list.loading = false;
        list.fetching = false;
        list.next = next;
        list.starts.take();
        let before = std::mem::replace(&mut list.total, total);
        if let Some(start) = splice {
            if list.entries.is_empty() {
                list.entries.resize_with(list.total + list.heads, Entry::hole);
                list.drum.clamp(list.entries.len());
            }
            list.entries.iter_mut().skip(start).take(PAGE).for_each(|e| e.old = false);
            for (i, entry) in entries.into_iter().enumerate() {
                match list.entries.get_mut(start + i) {
                    Some(slot) => *slot = entry,
                    None => list.entries.push(entry),
                }
            }
            // What is still to read past the last row read.
            let read_to = list.entries.iter().rposition(|e| !e.hole).map_or(0, |i| i + 1);
            let all = list.total + list.heads;
            list.next = (read_to < all && list.entries.len() < all).then_some(list.entries.len() - list.heads);
            list.message.clear();
        } else if append {
            list.shift += more;
            list.entries.extend(entries);
            list.message.clear();
        } else {
            // Read again from its start, as after a sleep, a list keeps the
            // rows past its first page: the wheel may be among them.
            let shift = heads + more;
            list.leave_foot();
            if next.is_some() && list.shift == shift {
                let kept = std::mem::take(&mut list.entries).into_iter().take(shift + before.min(total)).skip(entries.len());
                entries.extend(kept.map(|e| Entry { old: !e.hole, ..e }));
                list.next = (entries.len() < shift + total).then_some(entries.len() - shift);
            }
            (list.message, list.failed) = (message, failed);
            (list.heads, list.shift) = (heads, shift);
            match kind {
                // Each row names what it is for: the wheel goes with its own.
                Kind::Alarms | Kind::Scenes | Kind::MyServices(_) | Kind::AvailableServices(_) => list.renew(entries),
                _ => list.set_entries(entries),
            }
        }
        if first_page {
            self.changes.is_read(screen);
            self.ask_letters(at);
        }
        // Gone to a letter not read yet, among rows to be read again, or on
        // the foot of a list that is longer now: read on from where the wheel
        // is, as long as there is something there.
        if let Some(Screen::List(list)) = self.stack.get(at) {
            if (read > 0 || had == 0) && (list.foot.is_some() || list.focused().is_some_and(|e| e.hole || e.old)) {
                if let Some(start) = list.want_page(PAGE, PAGE_AHEAD) {
                    let Screen::List(mut list) = std::mem::replace(&mut self.stack[at], Screen::Now) else { unreachable!() };
                    self.fetch(&mut list, start);
                    self.stack[at] = Screen::List(list);
                }
            }
        }
        if kind == Kind::Queue {
            self.queue_tail();
        }
        // Music for an alarm is only picked from (CR300's picker has no Edit).
        if lib_list(&kind).is_some() && !self.picking_alarm_music() {
            self.lib_tail(&kind);
        }
        // Home's row and mark for the scenes, and the menus made from
        // them, follow the scenes just read.
        if kind == Kind::Scenes {
            return self.refresh(|_| false);
        }
        self.mark_queue();
        self.dirty = true;
    }

    /// The row an album's or a playlist's page begins with, for the whole of
    /// it (Sonora's PageHead).
    fn whole_row(&self, page: &Item, total: usize) -> Option<Entry> {
        let (head, stand) = match collection(page) {
            "album" => {
                let songs = strings::fill(self.t(if total == 1 { Key::SongsOne } else { Key::SongsOther }), &[("count", &total.to_string())]);
                (format!("{} ({songs})", self.t(Key::CompleteAlbum)), StandIn::Disc)
            }
            "playlist" => (self.t(Key::AllSongs).to_owned(), StandIn::Playlist),
            _ => return None,
        };
        let mut row = Entry::new(head, Action::Whole).stand(stand);
        row.art = page.art.clone();
        Some(row)
    }

    fn queue_empty(&self) -> String {
        format!("{}.", self.t(Key::QueueEmpty))
    }

    /// The rows after the last song of the queue: Edit (Done while
    /// editing), then Save Queue and Clear Queue.
    fn queue_tail_rows(&self) -> Vec<Entry> {
        let t = |k| self.t(k).to_owned();
        let mut rows = vec![Entry::head(""), Entry::new(t(if self.queue_edit { Key::Done } else { Key::EditQueue }), Action::QueueEdit).lead(if self.queue_edit { "Check" } else { "Edit" })];
        if !self.queue_edit {
            rows.push(Entry::new(t(Key::SaveQueue), Action::SaveQueue).lead("Playlist"));
            rows.push(Entry::opens(t(Key::ClearQueue), Kind::ConfirmClear).lead("Close"));
        }
        rows
    }

    /// Put them at the end of the queue, once it has been read that far.
    fn queue_tail(&mut self) {
        let rows = self.queue_tail_rows();
        for screen in &mut self.stack {
            let Screen::List(list) = screen else { continue };
            if list.kind != Kind::Queue {
                continue;
            }
            list.entries.retain(|e| e.hole || matches!(e.action, Action::Jump(_)));
            if list.next.is_none() && !list.entries.is_empty() {
                list.entries.extend(rows.iter().cloned());
            }
            list.drum.clamp(list.entries.len());
            list.to_foot();
        }
        self.dirty = true;
    }

    /// Do what was chosen for a row of a list being edited, which the page in
    /// front is about.
    fn lib_do(&mut self, which: LibList, what: LibDo) {
        let Screen::List(ListScreen { subject: Some(item), .. }) = self.top() else { return };
        let item = (**item).clone();
        self.pop();
        match what {
            LibDo::Rename => {
                let (title, label) = if which == LibList::Favorites { (Key::RenameFavoriteTitle, Key::RenameFavoriteBody) } else { (Key::RenamePlaylistTitle, Key::RenamePlaylistBody) };
                let mut entry = EntryScreen::new(self.t(title).to_owned(), self.t(label).to_owned(), self.t(Key::Ok), self.t(Key::Space), 100);
                entry.text = item.title.clone();
                entry.purpose = Purpose::LibName;
                self.lib_naming = Some((which, item));
                self.stack.push(Screen::Entry(entry));
            }
            LibDo::Delete => {
                let title = strings::fill(self.t(Key::DeleteAsk), &[("name", &item.title)]);
                self.push(Kind::LibDelete(which), title, Some(Box::new(item)));
            }
            LibDo::Remove | LibDo::Up | LibDo::Down => {
                let (path, said) = match which {
                    LibList::Playlist(id) => return self.change_playlist(&id, &item, what),
                    LibList::Favorites => ("/api/favorites/remove", Some(Key::FavoriteRemoved)),
                    LibList::Playlists => ("/api/playlists/remove", Some(Key::PlaylistDeleted)),
                    LibList::Radio => ("/api/radio/remove", None),
                };
                let said = said.map(|k| strings::fill(self.t(k), &[("title", &item.title)])).unwrap_or_default();
                let body = serde_json::json!({ "zone": self.browse_room(), "id": item.id }).to_string();
                self.lib_send(path, body, said);
            }
        }
    }

    /// Tell the speakers of a change to one of these lists, which is read
    /// again once it is made; `said` is said then.
    fn lib_send(&mut self, path: &str, body: String, said: String) {
        let token = self.next_id;
        self.next_id += 1;
        self.lib_sent.insert(token, said);
        self.requests.push(Request::PostFor { token, path: path.to_owned(), body });
    }

    /// How far in the page in front is. A list that is being edited is a page
    /// further in than the list.
    pub(crate) fn page_depth(&self) -> usize {
        self.stack.len() + self.stack.iter().filter(|s| matches!(s, Screen::List(l) if l.plain.is_some())).count()
    }

    /// Begin to edit the list in front, or end it. Edit stands at its foot:
    /// what that opens begins at the first row, and leaving it goes back to
    /// Edit.
    fn lib_edit_turn(&mut self) {
        let Screen::List(list) = self.top() else { return };
        let kind = list.kind.clone();
        let begins = self.lib_edit.as_ref() != Some(&kind);
        self.lib_edit = begins.then(|| kind.clone());
        self.lib_tail(&kind);
        match self.stack.last_mut() {
            Some(Screen::List(list)) if begins => list.jump(0),
            Some(Screen::List(list)) => list.go_to_foot(Action::LibEdit),
            _ => {}
        }
        self.read_on();
    }

    /// The foot of a list that can be edited: a hairline, then Edit, or
    /// Done while it is being edited.
    fn lib_tail_rows(&self, editing: bool) -> [Entry; 2] {
        let (word, lead) = if editing { (Key::Done, "Check") } else { (Key::EditRow, "Edit") };
        [Entry::head(""), Entry::new(self.t(word), Action::LibEdit).lead(lead)]
    }

    /// Give a list that can be edited its foot, and the heading it has while
    /// it is being edited.
    fn lib_tail(&mut self, kind: &Kind) {
        let editing = self.lib_edit.as_ref() == Some(kind);
        let foot = self.lib_tail_rows(editing);
        let heading = self.t(Key::EditTitle).to_owned();
        let whole = self.stack.iter().find_map(|s| match s {
            Screen::List(l) if l.kind == *kind => self.whole_row(l.subject.as_deref()?, l.total),
            _ => None,
        });
        for screen in &mut self.stack {
            let Screen::List(list) = screen else { continue };
            if list.kind != *kind {
                continue;
            }
            list.starts.take();
            // While it is edited its heading says so, and there is no row
            // for the whole of it.
            match (editing, list.plain.take()) {
                (true, None) => {
                    let name = std::mem::take(&mut list.title);
                    list.title = strings::fill(&heading, &[("name", &name)]);
                    list.plain = Some(name);
                    if list.entries.first().is_some_and(|e| e.action == Action::Whole) {
                        list.entries.remove(0);
                        (list.heads, list.shift) = (list.heads - 1, list.shift - 1);
                        list.jump(list.drum.focus().saturating_sub(1));
                    }
                }
                (true, name) => list.plain = name,
                (false, Some(name)) => {
                    list.title = name;
                    if let Some(row) = whole.clone().filter(|_| !list.entries.is_empty()) {
                        list.entries.insert(0, row);
                        (list.heads, list.shift) = (list.heads + 1, list.shift + 1);
                        list.jump(list.drum.focus() + 1);
                    }
                }
                (false, None) => {}
            }
            list.entries.retain(|e| !e.head && e.action != Action::LibEdit);
            if list.next.is_none() && list.entries.iter().any(|e| matches!(e.action, Action::Item(..))) {
                list.entries.extend(foot.iter().cloned());
            }
            list.drum.clamp(list.entries.len());
            list.to_foot();
        }
        self.dirty = true;
    }

    /// Put the playing mark on the queue row that is playing.
    fn mark_queue(&mut self) {
        let playing = self.controlled().filter(|z| z.transport.on_queue()).map(|z| (z.transport.track_number, z.transport.is_playing));
        // Its heading says when the queue is not what plays.
        let heading = self.controlled().map(|z| now_lines::queue_heading(&z.transport, &self.say()));
        for screen in &mut self.stack {
            let Screen::List(list) = screen else { continue };
            if list.kind != Kind::Queue {
                continue;
            }
            if let Some(heading) = &heading {
                list.title.clone_from(heading);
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

    /// Read a list again from its start. One that is being read may come as it
    /// was before what has changed: it is read again after that.
    fn read_from_start(&mut self, at: usize) {
        let Screen::List(list) = &mut self.stack[at] else { return };
        if list.fetching {
            list.stale = lib_list(&list.kind).is_some() || matches!(list.kind, Kind::Queue | Kind::Alarms | Kind::Scenes);
            return;
        }
        let Screen::List(mut list) = std::mem::replace(&mut self.stack[at], Screen::Now) else { unreachable!() };
        (list.next, list.stale) = (None, false);
        self.fetch(&mut list, 0);
        self.stack[at] = Screen::List(list);
    }

    /// Rebuild every list that is made from state, and fetch again those
    /// of the kinds `refetch` picks.
    pub(crate) fn refresh(&mut self, refetch: impl Fn(&Kind) -> bool) {
        for at in 0..self.stack.len() {
            let Screen::List(list) = &self.stack[at] else { continue };
            if list.kind.fetched() {
                if refetch(&list.kind) && !self.playlist_read_here(at) {
                    self.read_from_start(at);
                }
            } else {
                let entries = self.static_entries(list);
                // At Home the wheel goes with the room in hand, into a group
                // and out of one, until it is turned.
                let hand = (list.kind == Kind::Rooms && !self.home_turned).then(|| self.controlled()).flatten().map(|z| Action::Room(z.uuid.clone()));
                let Screen::List(list) = &mut self.stack[at] else { unreachable!() };
                list.renew(entries);
                if let Some(hand) = hand {
                    list.put_on(&hand);
                }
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
                    self.ask_for_pictures_again();
                    self.refresh(|_| true);
                    self.scenes_due = true;
                }
                if online {
                    self.local_heard_again();
                }
                self.dirty = true;
            }
            Event::Snapshot(state) if self.forgotten.is_some() => {
                if let Some((_, kept)) = self.forgotten.as_mut() {
                    *kept = state;
                }
            }
            Event::Zone(_) if self.forgotten.is_some() => {}
            Event::Snapshot(state) => {
                let speakers = |s: &State| s.zones.iter().any(|z| z.uuid != LOCAL_UUID);
                if self.have_state && speakers(&self.state) && !speakers(&state) {
                    let waited = self.held_empty.as_ref().map_or(0.0, |h| h.1);
                    self.held_empty = Some((state, waited));
                    return;
                }
                self.held_empty = None;
                self.apply_snapshot(state);
            }
            Event::Zone(zone) => {
                if self.held_empty.is_some() {
                    // Speakers again: the household as last known, with this.
                    self.held_empty = None;
                }
                self.apply_zone(zone);
            }
            Event::Notice { kind, zone } => {
                let ours = zone.is_empty() || self.coordinator_of(&zone).map(|z| &z.uuid) == self.controlled().map(|z| &z.uuid);
                let open = |app: &Self, which: &dyn Fn(&Kind) -> bool| app.stack.iter().any(|s| matches!(s, Screen::List(l) if which(&l.kind)));
                match kind.as_str() {
                    // A timer set, cleared, or run out, here or elsewhere:
                    // the timers shown are read again.
                    "sleep" => {
                        let every = open(self, &|k| *k == Kind::AlarmsTimers(true));
                        let room = open(self, &|k| matches!(k, Kind::AlarmsTimers(_) | Kind::Sleep | Kind::NowMenu));
                        self.read_sleep(every, room);
                    }
                    // A service linked or removed, here or elsewhere: the
                    // lists of services, and Music, are read again, and then
                    // the pages of services that are open.
                    "services" => {
                        self.services_told = true;
                        self.refresh(|k| matches!(k, Kind::MyServices(_) | Kind::AvailableServices(_)));
                        if self.have_state && self.services_token.is_none() && (!self.services.is_null() || open(self, &|k| *k == Kind::Music)) {
                            self.services_read();
                        }
                    }
                    // A share added or removed, or an index begun or done:
                    // every system's library read so far is read again,
                    // which brings Music's library row and the library's
                    // pages up to date.
                    "library" => {
                        let known: Vec<String> = self.library.keys().filter(|h| !self.library_tokens.values().any(|t| t == *h)).cloned().collect();
                        for household in known {
                            self.library_read(&household);
                        }
                    }
                    // An update found for the speakers, or begun: read again
                    // wherever it has been read or shows.
                    "softwareUpdate" => {
                        if !self.speaker_updates.is_empty() || open(self, &|k| matches!(k, Kind::Updates | Kind::Music)) {
                            self.ask_speaker_updates(false);
                        }
                    }
                    "queue" if ours => self.refresh(|k| *k == Kind::Queue),
                    "favorites" => self.refresh(|k| *k == Kind::Favorites),
                    "playlists" => self.refresh(|k| *k == Kind::Playlists),
                    "radio" => self.refresh(|k| *k == Kind::SavedRadio),
                    "alarms" => self.refresh(|k| *k == Kind::Alarms),
                    "scenes" => self.read_scenes(),
                    _ => {}
                }
            }
            Event::SceneQuiet { key, name, over } => {
                if over {
                    // Taken back: only the question about this scene goes.
                    if self.scene_quiet.as_ref().is_some_and(|q| q.0 == key) {
                        self.scene_quiet = None;
                        self.close_scene_quiet();
                    }
                } else {
                    // A question about another scene takes the place of
                    // the one shown.
                    self.close_scene_quiet();
                    self.scene_quiet = Some((key, name, false));
                    self.ask_scene_quiet();
                }
            }
            Event::PlaybackError(error) => {
                let words = self.cannot_play(&error);
                self.show_notice(self.t(Key::CannotPlayTitle).to_owned(), words);
            }
            Event::CommandFailed(message) => self.show_notice(self.t(Key::NoticeError).to_owned(), message),
            Event::Answered { path, body, taken } => {
                self.level_answered(&path, &body, taken);
                self.song_answered(&path, &body, taken);
            }
            Event::Failed(failure) => match failure.token {
                Some(token) => {
                    self.failures.insert(token, failure);
                }
                None => self.command_failed(failure),
            },
            Event::Reply { token, result } => self.reply(token, result.map_err(|why| self.unanswered(why))),
            Event::Art { id, image } => {
                let state = match image {
                    Some(image) => {
                        self.images.insert_picture(id, image);
                        self.failing.forget(id);
                        Art::Here
                    }
                    None => {
                        self.failing.failed(id);
                        Art::Failed
                    }
                };
                self.art.insert(id, (state, self.frame));
                self.dirty = true;
            }
        }
    }

    /// The room in hand is the one chosen last. While that one is not there,
    /// another is in its place: one of the same name, else the first, and
    /// this player's own only while there are no speakers. Only choosing a
    /// room changes which one was chosen, as in Sonora (`useShellSelection`),
    /// so it is in hand again as soon as it is there: after its speaker has
    /// started again, or when its system is found later than the other.
    fn settle_room(&mut self) {
        let here = self.zone(&self.room).is_some();
        if here && !self.room_stand_in {
            return;
        }
        let speaker = |uuid: &str| uuid != LOCAL_UUID;
        let speakers = self.state.zones.iter().any(|z| speaker(&z.uuid));
        // The one in its place stays the same, wherever it comes in the list.
        let same = Some(self.room.clone()).filter(|u| here && (speaker(u) || !speakers));
        let chosen = self.zone(&self.settings.room).map(|z| z.uuid.clone());
        let by_name = self.state.zones.iter().find(|z| !self.settings.room_name.is_empty() && z.name == self.settings.room_name).map(|z| z.uuid.clone()).filter(|u| speaker(u));
        let first_speaker = self.home_groups().0.iter().map(|g| g.coordinator.clone()).find(|u| speaker(u));
        self.room_stand_in = chosen.is_none();
        let room = chosen.or(by_name).or(same).or(first_speaker).or_else(|| self.state.groups.first().map(|g| g.coordinator.clone()));
        self.room = room.unwrap_or_default();
    }

    fn sync_position(&mut self) {
        if let Some(zone) = self.controlled() {
            let t = &zone.transport;
            let base = model::parse_time(&t.rel_time).unwrap_or(0.0);
            // The speaker's seconds are whole, truncated: a playing song is
            // on average half a second past the reading, unless the backend
            // read it as the second ticked over (Sonora's positionNow).
            let part = if t.position_exact { 0.0 } else { 0.5 };
            // A song that comes as several tracks is counted through them.
            let before = t.song_before.unwrap_or(0.0);
            self.position = before + if t.is_playing && !t.position_waiting { base + t.position_age + part } else { base };
        }
    }

    fn show_toast(&mut self, message: String) {
        if !message.is_empty() {
            // One at a time: the one shown gives way.
            self.put_toast_away();
            self.toast = message;
            self.toast_title.clear();
            self.toast_timed = true;
            self.toast_left = TOAST_SHOWN;
            self.dirty = true;
        }
    }

    /// A notice: what the system says went wrong, under its title. It
    /// stays until Back puts it away or another takes its place.
    fn show_notice(&mut self, title: String, message: String) {
        // With nothing more to say, the title is said by itself.
        let (title, message) = if message.is_empty() { (String::new(), title) } else { (title, message) };
        self.show_toast(message);
        self.toast_title = title;
        self.toast_timed = false;
    }

    /// A room as a notice names it: its group's name while it is grouped
    /// (Sonora's roomLabel).
    fn room_label(&self, uuid: &str) -> String {
        let zone = self.zone(uuid).map(|z| z.name.clone()).unwrap_or_default();
        match self.state.groups.iter().find(|g| g.members.iter().any(|m| m == uuid)) {
            Some(g) if g.members.len() > 1 => Some(g.name.clone()).filter(|n| !n.is_empty()).or_else(|| self.zone(&g.coordinator).map(|z| z.name.clone())).unwrap_or(zone),
            _ => zone,
        }
    }

    /// A speaker's refusal in plain words for `room`, by its UPnP error
    /// (Sonora's refusalKey); None when it is not a refusal.
    fn refusal_key(failure: &model::Failure) -> Option<Key> {
        let conflict = failure.error == "conflict";
        if failure.code.is_empty() || !(conflict || failure.error == "speaker_refused") {
            return None;
        }
        Some(match failure.code.as_str() {
            "701" => Key::RefusedState,
            "702" => Key::RefusedEmptyQueue,
            "711" => Key::RefusedSeek,
            "712" => Key::RefusedMode,
            "714" => Key::RefusedOpen,
            "718" => Key::RefusedPlace,
            "800" => Key::RefusedUnsupported,
            _ if conflict => Key::RefusedBusy,
            _ => Key::RefusedFailed,
        })
    }

    /// What the backend said of a failure, in the reader's words where
    /// Sonora has them (its ApiError's message).
    fn failure_words(&self, failure: &model::Failure) -> String {
        match failure.error.as_str() {
            "alarm_taken" => return strings::fill(self.t(Key::AlarmTaken), &[("room", &failure.room)]),
            "other_account" => return strings::fill(self.t(Key::OtherAccount), &[("service", &failure.service), ("account", &failure.account)]),
            "speakers_refused" => return strings::fill(self.t(Key::SpeakersRefused), &[("service", &failure.service)]),
            _ => {}
        }
        match Self::refusal_key(failure) {
            Some(key) if !failure.room.is_empty() => strings::fill(self.t(key), &[("room", &failure.room)]),
            _ => self.unanswered(failure.message.clone()),
        }
    }

    /// Why a request failed, in the reader's words where it got no answer.
    /// What the backend said of any other is left as it is.
    fn unanswered(&self, why: String) -> String {
        match why.as_str() {
            model::NO_ANSWER => self.t(Key::SilentTitle).to_owned(),
            model::NOT_REACHED => self.t(Key::NoticeNetwork).to_owned(),
            _ => why,
        }
    }

    /// A command the backend refused or never got, said as Sonora's store
    /// says it: a speaker's refusal in plain words for the room it was
    /// asked of, a speaker gone quiet as such, and Next and Previous only
    /// at a station's skip limit.
    fn command_failed(&mut self, failure: model::Failure) {
        if !self.reach_doubts(&failure) {
            self.say_failure(failure);
        }
    }

    /// A change to one of the speakers' lists was not made.
    fn change_refused(&mut self, failure: Option<model::Failure>) {
        match failure {
            Some(failure) => self.command_failed(failure),
            None => self.show_notice(self.t(Key::NoticeError).to_owned(), String::new()),
        }
    }

    fn say_failure(&mut self, failure: model::Failure) {
        let uuid = if failure.zone.is_empty() {
            ["/api/zones/", "/api/queue/"].iter().find_map(|head| failure.path.strip_prefix(head)).map(|rest| rest.split(['/', '?']).next().unwrap_or("").to_owned()).unwrap_or_default()
        } else {
            failure.zone.clone()
        };
        let room = if uuid.is_empty() { String::new() } else { self.room_label(&uuid) };
        let words = self.failure_words(&failure);
        let detail = if room.is_empty() { words } else { format!("{room}: {words}") };
        if failure.message == model::NOT_REACHED {
            return self.show_notice(self.t(Key::NoticeNetwork).to_owned(), String::new());
        }
        let skip = failure.path.ends_with("/transport/next") || failure.path.ends_with("/transport/previous");
        if skip {
            if failure.code == "800" {
                self.show_notice(self.t(Key::SkipLimitTitle).to_owned(), self.t(Key::SkipLimitBody).to_owned());
            }
            return;
        }
        // An action for a room is described as the speaker refusing it.
        let describe = if uuid.is_empty() { None } else { Some(Key::NoticeConflict) };
        let named = if room.is_empty() { failure.room.clone() } else { room.clone() };
        let plain = Self::refusal_key(&failure).filter(|_| !named.is_empty()).map(|key| strings::fill(self.t(key), &[("room", &named)]));
        let (title, text) = if failure.error == "conflict" {
            (describe.unwrap_or(Key::NoticeConflict), plain.unwrap_or(detail))
        } else if let Some(plain) = plain {
            (describe.unwrap_or(Key::NoticeError), plain)
        } else if failure.message == model::NO_ANSWER {
            (Key::SilentTitle, if room.is_empty() { String::new() } else { strings::fill(self.t(Key::SilentBody), &[("room", &room)]) })
        } else {
            (describe.unwrap_or(Key::NoticeError), detail)
        };
        self.show_notice(self.t(title).to_owned(), text);
    }

    /// The message shown goes, over 200 ms.
    fn put_toast_away(&mut self) {
        if self.toast_left > 0.0 && !self.toast.is_empty() {
            self.toast_leaving = Some((std::mem::take(&mut self.toast), std::mem::take(&mut self.toast_title), TOAST_OUT));
        }
        self.toast_left = 0.0;
        self.dirty = true;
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
        let Some(zone) = self.controlled() else {
            self.key_click = false;
            return;
        };
        let (uuid, grouped) = (zone.uuid.clone(), zone.group_members.len() > 1);
        if zone.fixed_output && !grouped || self.reach_holds(Tells::Room) {
            return;
        }
        let Some((now, _)) = self.volume() else { return };
        let level = (now + by).clamp(0, 100);
        self.volume_shown = VOLUME_SHOWN;
        self.dirty = true;
        if level == now {
            return;
        }
        self.set_level(&uuid, grouped, level);
    }

    /// Beside a group's volumes: which group it is, and what Play/Pause does
    /// on the row the wheel is on, which nothing else on the page would say.
    fn mixer_prose(&self, list: &ListScreen) -> String {
        let name = self.controlled().map(|z| self.group_name(z)).unwrap_or_default();
        let muted = match list.focused().map(|e| &e.action) {
            Some(Action::HoldVolume(uuid, group)) => self.zone(uuid).map(|z| if *group { z.group_muted } else { z.muted }),
            _ => None,
        };
        match muted {
            Some(muted) => format!("{name}\n{}: {}", self.t(Key::PlayPause), self.t(if muted { Key::Unmute } else { Key::Mute })),
            None => name,
        }
    }

    /// The keys on the volume page, as CR300 has them: with hold of a
    /// bar, the wheel turns it two at a step and OK or Back lets it go;
    /// the volume keys turn the row the wheel is on, and Play/Pause (the
    /// player has no Mute key) mutes or unmutes it. True when the key was
    /// taken.
    fn mixer_input(&mut self, input: Input) -> bool {
        let focused = match self.top() {
            Screen::List(l) => l.entries.get(l.drum.focus()).map(|e| e.action.clone()),
            _ => None,
        };
        let row = match focused {
            Some(Action::HoldVolume(uuid, group)) => Some((uuid, group)),
            _ => None,
        };
        if let Some((uuid, group)) = self.mixer_held.clone() {
            match input {
                Input::WheelClockwise => {
                    self.mixer_nudge(&uuid, group, 2);
                    return true;
                }
                Input::WheelCounterclockwise => {
                    self.mixer_nudge(&uuid, group, -2);
                    return true;
                }
                Input::Select | Input::Back => {
                    self.mixer_held = None;
                    self.refresh(|_| false);
                    return true;
                }
                _ => {}
            }
        }
        let Some((uuid, group)) = row else { return false };
        match input {
            Input::VolumeUp => self.mixer_nudge(&uuid, group, KEY_VOLUME_STEP),
            Input::VolumeDown => self.mixer_nudge(&uuid, group, -KEY_VOLUME_STEP),
            Input::PlayPause => {
                let Some(zone) = self.zone(&uuid) else { return true };
                let muted = if group { zone.group_muted } else { zone.muted };
                self.act(Action::Mute { uuid, group, muted: !muted }, Kind::Mixer);
            }
            _ => return false,
        }
        true
    }

    /// The name Save Queue offers: the album or playlist the queue holds
    /// alone, else "<Weekday> <Part> Mix" (Sonora's suggestedQueueName).
    fn suggested_queue_name(&self) -> String {
        if let Some(source) = self.controlled().map(|z| z.transport.queue_source.clone()).filter(|s| !s.is_empty()) {
            return source;
        }
        let local = self.local_now();
        // 1970-01-01 was a Thursday, day 4 counting from Sunday.
        let weekday = ((local.div_euclid(86_400) + 4).rem_euclid(7)) as usize;
        let hour = local.rem_euclid(86_400) / 3600;
        let day = [Key::DayLong0, Key::DayLong1, Key::DayLong2, Key::DayLong3, Key::DayLong4, Key::DayLong5, Key::DayLong6][weekday];
        // The apps' three parts: Morning from midnight, Afternoon from
        // noon, Night from five.
        let part = if hour < 12 { Key::MixMorning } else if hour < 17 { Key::MixAfternoon } else { Key::MixNight };
        strings::fill(self.t(Key::MixName), &[("weekday", self.t(day)), ("part", self.t(part))])
    }

    /// Every room muted, or every room unmuted where all are muted: CR300's
    /// Mute key held for three seconds, Play/Pause held on the player.
    fn mute_all(&mut self) {
        let leads: Vec<String> = self.state.groups.iter().map(|g| g.coordinator.clone()).filter(|c| self.zone(c).is_some()).collect();
        if leads.is_empty() || leads.iter().any(|lead| self.reach_holds(tells_room(lead))) {
            return;
        }
        let muted = !leads.iter().all(|c| self.zone(c).is_some_and(|z| z.group_muted));
        for lead in &leads {
            self.set_mute(lead, true, muted);
        }
    }

    /// One row of the volume page louder or softer, shown at once.
    fn mixer_nudge(&mut self, uuid: &str, group: bool, by: i32) {
        let Some(zone) = self.zone(uuid) else { return };
        let now = if group { zone.group_volume } else { zone.volume };
        let level = (now + by).clamp(0, 100);
        if level == now || self.reach_holds(tells_room(uuid)) {
            return;
        }
        self.keep_slider(Slide::Volume(uuid.to_owned(), group), level as i64);
        self.refresh(|_| false);
    }

    fn transport(&mut self, input: Input) {
        // A key that does nothing here is silent.
        let Some(zone) = self.controlled() else {
            self.key_click = false;
            return;
        };
        let t = &zone.transport;
        // Sonora's rules (lib/transport.js): a fixed input is stopped, never
        // paused; nothing is sent where the speaker would refuse it.
        let action = match input {
            Input::PlayPause => match t.next_press() {
                Some(action) => action,
                None => {
                    self.key_click = false;
                    return;
                }
            },
            Input::Next if t.can_go_next() => "next",
            Input::Previous if t.can_go_previous() => "previous",
            _ => {
                self.key_click = false;
                return;
            }
        };
        if !self.reach_holds(Tells::Room) {
            self.zone_post(&format!("transport/{action}"), String::new());
        }
    }

    fn play(&mut self, item: &Item, how: How) {
        if item.uri.is_empty() && item.songs.is_empty() {
            return;
        }
        let press = format!("{}|{how:?}|{}|{}", self.room, item.uri, item.id);
        if self.is_sending(&press) {
            return;
        }
        if matches!(how, How::Now | How::Replace) {
            self.queue_edited = false;
        }
        const NEXT: &str = ",\"enqueue\":true,\"next\":true";
        const END: &str = ",\"enqueue\":true";
        const REPLACE: &str = ",\"replace\":true";
        let songs = if item.songs.is_empty() { std::slice::from_ref(item) } else { &item.songs[..] };
        let Some((first, rest)) = songs.split_first() else { return };
        // The first song as asked, and the rest after it in their order.
        let (key, sent): (Key, Vec<(&Item, &str)>) = match how {
            How::Now => (Key::PlayingNow, std::iter::once((first, "")).chain(rest.iter().rev().map(|s| (s, NEXT))).collect()),
            How::Replace => (Key::ReplacedQueue, std::iter::once((first, REPLACE)).chain(rest.iter().map(|s| (s, END))).collect()),
            How::Next => (Key::QueuedNext, songs.iter().rev().map(|s| (s, NEXT)).collect()),
            How::AtEnd => (Key::AddedToQueue, songs.iter().map(|s| (s, END)).collect()),
        };
        // This player's own room has to know which speaker they were found
        // through, though another may be in hand by the time they are sent, and
        // the picture of their row: a favorite has none in its metadata.
        let from = self.is_local().then(|| format!(",\"from_zone\":{}", json_string(&self.browse_room())));
        let own = |song: &Item| from.as_ref().map(|from| format!("{from},\"art\":{}", json_string(&song.art))).unwrap_or_default();
        let sent = sent.into_iter().map(|(song, extra)| sending::source_body(song, &format!("{extra}{}", own(song)))).collect();
        let words = strings::fill(self.t(key), &[("title", &item.title)]);
        self.send_music(press, sent, matches!(how, How::Now | How::Replace), words);
    }

    /// The album or playlist page a song's menu was opened from, and the
    /// song's place in it (from 1), when Play from Here can play the whole
    /// page from that song (Sonora's albumPlayback): a page a speaker plays
    /// as a station, and a song that cannot play, keep to the song alone.
    fn play_from_here(&self, menu: &ListScreen, song: &Item) -> Option<(Item, usize)> {
        let below = match self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.id == menu.id)) {
            Some(at) => self.stack[..at].last()?,
            None => self.stack.last()?,
        };
        let Screen::List(list) = below else { return None };
        let page = list.subject.as_deref()?;
        let kind = collection(page);
        const STATIONS: [&str; 6] = ["x-sonos-htastream:", "x-rincon-stream:", "x-sonosapi-radio:", "x-sonosapi-stream:", "x-sonosapi-hls:", "x-rincon-mp3radio:"];
        if !matches!(kind, "album" | "playlist") || page.uri.is_empty() || STATIONS.iter().any(|s| page.uri.starts_with(s)) {
            return None;
        }
        let song_kind = if song.item_type.is_empty() { song.kind.as_str() } else { song.item_type.as_str() };
        if song.uri.is_empty() || song.is_container || song.can_play == Some(false) || song.available == Some(false) || !(song_kind.is_empty() || song_kind == "track") {
            return None;
        }
        if self.is_local() && song.id.is_empty() {
            return None;
        }
        // Its place among the page's songs, in the service's order: rows
        // not read yet count, the row for the whole page does not.
        Some((page.clone(), list.number_of(|item| item.id == song.id && item.uri == song.uri)?))
    }

    /// Play from Here: shuffle off and repeat as it was, then the page
    /// replaces the queue and starts at the song. The player itself starts
    /// the page's list at the song by its id.
    fn play_from(&mut self, page: &Item, number: usize, song: &Item) {
        self.queue_edited = false;
        let want = self.controlled().map(|z| &z.transport).and_then(|t| {
            let mode = if t.queue_play_mode.is_empty() { t.play_mode.as_str() } else { t.queue_play_mode.as_str() };
            model::album_mode(mode, false)
        });
        if let Some(want) = want {
            self.zone_post("playmode", format!("{{\"mode\":\"{want}\",\"held\":true}}"));
        }
        let start = if self.is_local() { format!(",\"start\":{}", json_string(&song.id)) } else { format!(",\"start_track\":{number}") };
        let words = strings::fill(self.t(Key::PlayingNow), &[("title", &song.title)]);
        self.send_music(String::new(), vec![sending::source_body(page, &format!(",\"replace\":true{start}"))], true, words);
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
        } else {
            // The tick moves at once; the speakers take a while to say so.
            let member = self.group_wanted.get(uuid).map_or(member, |w| w.0);
            if member {
                self.requests.push(Request::Delete { path: format!("/api/zones/{}/group", encode(uuid)) });
            } else {
                self.post(format!("/api/zones/{}/group", encode(uuid)), format!("{{\"coordinator\":{}}}", json_string(&lead_uuid)));
            }
            self.group_wanted.insert(uuid.to_owned(), (!member, 0.0));
            self.refresh(|_| false);
        }
    }

    /// The room an alarm is sounding (or snoozed) in: the room in hand
    /// first, then any other.
    /// The clock's chips: Snooze while an alarm sounds, Stop while one
    /// sounds or is put off.
    pub(crate) fn clock_chips(&self) -> (bool, bool) {
        match self.ringing() {
            Some(z) => (z.transport.alarm_running, true),
            None => (false, false),
        }
    }

    pub(crate) fn ringing(&self) -> Option<&Zone> {
        let mine = self.controlled().filter(|z| z.transport.alarm_running || z.transport.snooze_running);
        mine.or_else(|| self.household_zones().into_iter().find(|z| z.is_coordinator && z.transport.alarm_running))
    }

    /// Read the sleep timers: every room's (`every`), and the room in
    /// hand's (`room`), unless that is this player's own, whose timer is
    /// kept here.
    fn read_sleep(&mut self, every: bool, room: bool) {
        self.sleep_read_in = SLEEP_READ_EVERY;
        if every && self.sleep_all_token.is_none() {
            let token = self.next_id;
            self.next_id += 1;
            self.sleep_all_token = Some(token);
            self.requests.push(Request::Get { token, path: "/api/sleep".to_owned() });
        }
        if room && self.sleep_token.is_none() {
            if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()).filter(|u| u != LOCAL_UUID) {
                let token = self.next_id;
                self.next_id += 1;
                self.sleep_token = Some(token);
                self.requests.push(Request::Get { token, path: format!("/api/zones/{}/sleep", encode(&uuid)) });
            }
        }
    }

    /// Which sleep timers the page on top shows and keeps reading, every
    /// room's and the room in hand's: every room's all the while, the
    /// room's while it has one running.
    fn sleep_shown(&self) -> (bool, bool) {
        let Screen::List(l) = self.top() else { return (false, false) };
        let running = self.sleep_left.is_some();
        match l.kind {
            Kind::AlarmsTimers(true) => (true, running),
            Kind::AlarmsTimers(false) | Kind::Sleep | Kind::NowMenu => (false, running),
            _ => (false, false),
        }
    }

    /// Read the scenes again, as CR300 does whenever they change: the
    /// Scenes page if it is open, else for Home's row and mark and the
    /// pages made from them.
    fn read_scenes(&mut self) {
        if self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::Scenes)) {
            return self.refresh(|k| *k == Kind::Scenes);
        }
        if self.scenes_token.is_some() {
            return;
        }
        let token = self.next_id;
        self.next_id += 1;
        self.scenes_token = Some(token);
        self.requests.push(Request::Get { token, path: "/api/scenes".to_owned() });
    }

    /// Put the question about a quiet scene over whatever shows, once,
    /// unless a game has the screen; it waits for the game to go.
    fn ask_scene_quiet(&mut self) {
        let Some((_, name, asked)) = self.scene_quiet.clone() else { return };
        if asked || matches!(self.top(), Screen::Game) || self.connecting_shown() {
            return;
        }
        if let Some(q) = self.scene_quiet.as_mut() {
            q.2 = true;
        }
        self.push(Kind::SceneQuiet, name, None);
        self.dirty = true;
    }

    /// Take the question about a quiet scene off the screen, wherever it is.
    fn close_scene_quiet(&mut self) {
        if let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.kind == Kind::SceneQuiet)) {
            if at > 0 {
                self.stack.remove(at);
            }
            self.dirty = true;
        }
    }

    fn scene_name(&self, id: &str) -> String {
        self.scenes.get("scenes").and_then(|v| v.as_array()).into_iter().flatten()
            .find(|s| s.get("id").and_then(|v| v.as_str()) == Some(id))
            .and_then(|s| s.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_owned()
    }

    /// A row for each scene: those that are on first, in the order they
    /// were set, then the rest as they were made (Sonora's orderScenes).
    /// The Scenes page: the scenes, then a new scene as the last row, its
    /// Plus in the accent (CR300's).
    fn scene_list(&self) -> Vec<Entry> {
        let mut entries = self.scene_rows(&self.scenes);
        let mut add = Entry::new(self.t(Key::SceneAdd), Action::SceneOpen(None)).adds("Plus");
        add.dim = self.scenes.get("households").and_then(|v| v.as_array()).is_none_or(|h| h.is_empty());
        entries.push(add);
        entries
    }

    /// The Scenes page's rows made again where it is open (a scene set,
    /// ended, or a second of one's time gone).
    fn redo_scene_list(&mut self) {
        let rows = self.scene_list();
        for screen in &mut self.stack {
            if let Screen::List(l) = screen {
                if l.kind == Kind::Scenes && !l.loading {
                    l.total = rows.len();
                    l.entries = rows.clone();
                }
            }
        }
        self.dirty = true;
    }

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
                // Setting the scene, or ending it, while that runs; else
                // what it does, and a line a group at the left.
                let busy = self.scene_busy.as_ref().filter(|(b, _)| *b == id).map(|(_, ended)| *ended);
                let detail = match busy {
                    Some(false) => self.t(Key::SceneApplying).to_owned(),
                    Some(true) => self.t(Key::SceneEnding).to_owned(),
                    None => self.scene_summary(s),
                };
                let mut entry = Entry::opens_plain(text(s, "name"), Kind::SceneMenu(id.clone())).detail(detail).lead("Sparkle");
                entry.dim = self.scene_busy.as_ref().is_some_and(|(b, _)| *b != id);
                if busy.is_none() {
                    entry.parts = self.scene_parts(s);
                }
                if !live {
                    return entry;
                }
                // A scene that is on: its time left, counting down, or
                // CR300's infinity for one that plays until it is ended.
                match active.get(&id).and_then(|a| a.get("ends")).and_then(|v| v.as_f64()) {
                    Some(ends) => entry.value(sleep_clock((ends - self.now_utc as f64).ceil() as i64)),
                    None => Entry { endless: true, ..entry },
                }
            })
            .collect()
    }

    /// A scene of several groups, a line a group, for the left column.
    fn scene_parts(&self, scene: &serde_json::Value) -> Vec<String> {
        let groups: Vec<serde_json::Value> = scene.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        if groups.len() < 2 {
            return Vec::new();
        }
        groups
            .iter()
            .map(|g| {
                let one = serde_json::json!({ "groups": [g] });
                self.scene_summary(&one)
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
    /// The Music menu (CR300's Directory): the queue of the room in hand,
    /// then what its system can play, in CR300's order.
    fn music_rows(&self) -> Vec<Entry> {
        let t = |k| self.t(k);
        let mut rows = Vec::new();
        let room = self.browse_room();
        if let Some(zone) = self.controlled() {
            let count = zone.transport.queue_length;
            let detail = [self.group_name(zone), if count > 0 { count.to_string() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
            rows.push(Entry::opens(t(Key::Queue), Kind::Queue).detail(detail).menu_lead("Queue"));
        }
        // The player's own tuner, for the player's own room.
        if self.is_local() && self.fm.is_some() {
            rows.push(Entry::opens(t(Key::FmRadio), Kind::FmRadio).menu_lead("Radio"));
        }
        // This player belongs to no system and plays from any: every
        // system's sources, S1 first, each under its heading where there
        // are several (CR300's Directory for This browser).
        if self.is_local() {
            let systems = self.systems_in_order();
            let search_all = self.any_to_search(&systems);
            for (at, h) in systems.iter().enumerate() {
                if systems.len() > 1 {
                    rows.push(Entry::head(h.generation.clone()));
                }
                rows.extend(self.system_rows(h, at == 0 && search_all).into_iter().map(|mut row| {
                    if !matches!(row.action, Action::None) {
                        row.action = Action::InSystem(h.id.clone(), Box::new(row.action));
                    }
                    row
                }));
            }
            return rows;
        }
        let Some(h) = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == room)) else { return rows };
        rows.extend(self.system_rows(h, self.any_to_search(&[h])));
        rows
    }

    /// The systems with a speaker of their own, S1 first (Sonora's
    /// orderedHouseholds).
    fn systems_in_order(&self) -> Vec<&model::Household> {
        let mut systems: Vec<&model::Household> = self.state.households.iter().filter(|h| self.system_room(&h.id).is_some()).collect();
        systems.sort_by(|a, b| a.generation.cmp(&b.generation).then(a.id.cmp(&b.id)));
        systems
    }

    /// A speaker of the system to read its sources through: a group's
    /// lead where there is one.
    pub(crate) fn system_room(&self, household: &str) -> Option<String> {
        let h = self.state.households.iter().find(|h| h.id == household)?;
        let ours = |u: &String| *u != LOCAL_UUID && h.zone_uuids.contains(u);
        self.state.groups.iter().map(|g| &g.coordinator).find(|u| ours(u)).or_else(|| h.zone_uuids.iter().find(|u| ours(u) && self.zone(u).is_some())).cloned()
    }

    /// One system's rows of the Music menu: Search All Services only in
    /// the first system's, and where a service can be searched, Add Music
    /// Services ending each.
    fn system_rows(&self, h: &model::Household, search_all: bool) -> Vec<Entry> {
        let t = |k| self.t(k);
        let mut rows = Vec::new();
        // Update Now heads the system's rows while its speakers have an
        // update waiting.
        if self.speaker_updates.get(&h.id).and_then(|u| u.get("pending")).and_then(|v| v.as_bool()).unwrap_or(false) {
            rows.push(Entry::opens(t(Key::UpdateNow), Kind::SpeakerUpdateAsk(h.id.clone(), String::new())).menu_lead("Update"));
        }
        rows.push(Entry::opens(t(Key::Playlists), Kind::Playlists).menu_lead("Playlist"));
        rows.push(Entry::opens(t(Key::Favorites), Kind::Favorites).menu_lead("Star"));
        // Search All Services stands under Sonos Favorites.
        if search_all {
            rows.push(Entry::new(t(Key::SearchAll), Action::SearchAllServices).menu_lead("Search"));
        }
        // The television input, for a room in hand that has one: never for
        // this player's own room, whose music is read through a speaker.
        if let Some(zone) = self.controlled().filter(|z| z.uuid != LOCAL_UUID).filter(|z| ["arc", "beam", "ray", "playbar", "playbase", "amp"].iter().any(|m| z.model.to_lowercase().contains(m))) {
            let item = Item { title: t(Key::Tv).to_owned(), uri: format!("x-sonos-htastream:{}:spdif", zone.uuid), ..Default::default() };
            rows.push(Entry::new(t(Key::Tv), Action::Item(Box::new(item), None)).menu_lead("Tv"));
        }
        // The library only where the system has a share to read from.
        let lib = self.library.get(&h.id);
        let has_shares = lib.and_then(|l| l.get("shares")).and_then(|v| v.as_array()).is_none_or(|s| !s.is_empty());
        if has_shares {
            let indexing = lib.and_then(|l| l.get("indexing")).and_then(|v| v.as_bool()).unwrap_or(false);
            rows.push(Entry::opens(t(if indexing { Key::LibIndexing } else { Key::Library }), Kind::LibraryRoot).with(Action::Open(Kind::LibraryRoot, t(Key::Library).to_owned())).menu_lead("Folder"));
        }
        rows.extend(self.services_in_use(h, false));
        if h.zone_uuids.iter().filter_map(|u| self.zone(u)).any(|z| z.supports_line_in) {
            rows.push(Entry::opens(t(Key::LineIn), Kind::LineIn).menu_lead("LineIn"));
        }
        rows.push(Entry::opens(t(Key::AddServices), Kind::AvailableServices(h.id.clone())).with(Action::Open(Kind::AvailableServices(h.id.clone()), t(Key::AddServices).to_owned())).menu_lead("Plus"));
        rows
    }

    /// The household's services in use, as the Music menu lists them: each
    /// account a row of its own, radio first. The account's name is under the
    /// service's where there are several, or, asked `whose`, always.
    fn services_in_use(&self, h: &model::Household, whose: bool) -> Vec<Entry> {
        let t = |k| self.t(k);
        let mut rows = Vec::new();
        let in_use = self.services_at(&h.id).map(search::listed).unwrap_or_default();
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let mut services: Vec<(i64, String, String, String, String)> = in_use
            .iter()
            .map(|s| {
                let id = search::service_id(s);
                let title = if id == 254 && h.generation == "S1" { t(Key::RadioTuneIn).to_owned() } else { text(s, "name") };
                let several = in_use.iter().filter(|o| search::service_id(o) == id).count() > 1;
                let named = text(s, "nickname");
                let named = if several || (whose && named != text(s, "name")) { named } else { String::new() };
                (id, title, named, account_of_service(s), text(s, "icon"))
            })
            .collect();
        services.sort_by(|a, b| (a.0 != 254).cmp(&(b.0 != 254)).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())).then(a.2.cmp(&b.2)));
        for (id, title, sub, account, icon) in services {
            // A service with no logo of its own keeps CR300's mark: radio's
            // for TuneIn, a note for the rest.
            let mut row = Entry::new(title.clone(), Action::OpenService { sid: id, account, title }).detail(sub).mark(Mark::Opens).menu_lead(if id == 254 { "Radio" } else { "Note" });
            row = row.logo(icon);
            rows.push(row);
        }
        rows
    }

    /// Whether the system has a share for its library (not yet known counts
    /// as having one).
    fn has_shares(&self, household: &str) -> bool {
        self.library.get(household).and_then(|l| l.get("shares")).and_then(|v| v.as_array()).is_none_or(|s| !s.is_empty())
    }

    /// The battery is filling, in sight of someone: a glint goes across it.
    fn glinting(&self) -> bool {
        self.charging && self.filling && !self.dimmed && self.battery.is_some_and(|level| level < 0.995) && !matches!(self.top(), Screen::Game)
    }

    /// How far across the charge the glint is, 0 to 1, while there is one.
    pub(crate) fn glint_way(&self) -> Option<f32> {
        (self.glinting() && self.glint_time < GLINT).then_some(self.glint_time / GLINT)
    }

    /// Something on the screen moves to say that a look is under way.
    fn looking_shown(&self) -> bool {
        match self.top() {
            _ if self.reach_shown() => true,
            // The dots of "Searching..." and "Connecting..."
            _ if self.connecting_shown() => self.wifi.firmware.is_none() && !self.connecting_words().0.is_empty(),
            Screen::List(l) if l.kind == Kind::Wifi => true,
            Screen::List(l) if l.kind == Kind::Updates => self.updates_lines().iter().any(|(_, s)| *s == Standing::Looking),
            _ => false,
        }
    }

    /// The lines at the left of Online Updates, as CR300 has them: this app,
    /// then the speakers (a line a system where the house has both S1 and
    /// S2), and how each stands.
    pub(crate) fn updates_lines(&self) -> Vec<(String, Standing)> {
        let opened = self.updates_open < UPDATES_LOOK_SHOWN;
        let app = match self.update {
            Update::UpToDate if opened => Standing::Looking,
            Update::Checking => Standing::Looking,
            Update::UpToDate => Standing::UpToDate,
            Update::Available(_) | Update::Working(_) => Standing::Due,
            Update::Failed(_) | Update::Unknown => Standing::Unknown,
        };
        let one = |h: &model::Household| match self.speaker_updates.get(&h.id) {
            _ if opened || self.updates_looking.contains(&h.id) => Standing::Looking,
            None if self.update_tokens.values().any(|id| *id == h.id) => Standing::Looking,
            None => Standing::Unknown,
            Some(u) if u.get("pending").and_then(|v| v.as_bool()).unwrap_or(false) || u.get("updating").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty()) => Standing::Due,
            Some(_) => Standing::UpToDate,
        };
        // Up to date only once every system in the line is known to be.
        let speakers = |generation: Option<&str>| {
            let all: Vec<Standing> = self.state.households.iter().filter(|h| generation.is_none_or(|g| h.generation == g)).map(one).collect();
            [Standing::Looking, Standing::Due, Standing::Unknown].into_iter().find(|s| all.contains(s)).unwrap_or(if all.is_empty() { Standing::Unknown } else { Standing::UpToDate })
        };
        let gens: std::collections::BTreeSet<&str> = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect();
        let mut lines = vec![("Sonora Pocket".to_owned(), app)];
        if gens.len() > 1 {
            for generation in gens {
                // Short, since the column cuts off anything longer.
                lines.push((format!("Sonos {generation}"), speakers(Some(generation))));
            }
        } else {
            lines.push((self.t(Key::SonosDevices).to_owned(), speakers(None)));
        }
        lines
    }

    /// What there is to say under the lines: an update started, the
    /// speakers' waiting updates (each build a line, by system where the
    /// house has both), and a newer release of this app.
    pub(crate) fn updates_news(&self) -> Vec<String> {
        let t = |k| self.t(k);
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let gens: std::collections::BTreeSet<&str> = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect();
        let mut news = Vec::new();
        let installing = |u: &serde_json::Value| u.get("updating").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty());
        if self.speaker_updates.values().any(installing) {
            news.push(t(Key::UpdateStarted).to_owned());
        }
        let mut total = 0;
        let mut sections = Vec::new();
        for h in &self.state.households {
            let Some(u) = self.speaker_updates.get(&h.id) else { continue };
            if !u.get("pending").and_then(|v| v.as_bool()).unwrap_or(false) || installing(u) {
                continue;
            }
            // Each build, and how many speakers take it.
            let mut builds: Vec<(String, usize)> = Vec::new();
            for target in u.get("targets").and_then(|v| v.as_array()).into_iter().flatten() {
                let label = model::version_label(&text(target, "display"), &text(target, "version"));
                match builds.iter_mut().find(|(l, _)| *l == label) {
                    Some((_, n)) => *n += 1,
                    None => builds.push((label, 1)),
                }
            }
            let lines: Vec<String> = builds
                .iter()
                .map(|(label, n)| {
                    total += n;
                    strings::fill(t(if *n == 1 { Key::UpdateLineOne } else { Key::UpdateLineOther }), &[("version", label), ("count", &n.to_string())])
                })
                .collect();
            if !lines.is_empty() {
                let head = if gens.len() > 1 && !h.generation.is_empty() { format!("{}:\n", h.generation) } else { String::new() };
                sections.push(format!("{head}{}", lines.join("\n")));
            }
        }
        if !sections.is_empty() {
            news.push([t(if total == 1 { Key::UpdateLeadOne } else { Key::UpdateLeadOther }).to_owned(), sections.join("\n\n"), t(Key::UpdateInterrupt).to_owned()].join("\n\n"));
        }
        if let Update::Available(version) = &self.update {
            news.push(format!("{}\n{SOURCE}", strings::fill(self.t(Key::AppUpdateWords), &[("version", version)])));
        }
        news
    }

    /// The lines Info & Options shows at its left: each one's name and
    /// value.
    pub(crate) fn info_leaders(&self, list: &ListScreen) -> Vec<(String, String)> {
        let Some(info) = &list.info else { return Vec::new() };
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
                    Line::Chapter => Key::LineChapter,
                    Line::Narrator => Key::LineNarrator,
                    Line::Provider => Key::InfoProvider,
                };
                (self.t(key).to_owned(), value)
            })
            .collect()
    }

    fn speaker_update_rows(&self) -> Vec<Entry> {
        let t = |k| self.t(k);
        let several = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect::<std::collections::BTreeSet<_>>().len() > 1;
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let names = |v: &serde_json::Value, k: &str| -> Vec<String> { v.get(k).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect() };
        let mut heads = Vec::new();
        let mut rows = Vec::new();
        for h in &self.state.households {
            let update = self.speaker_updates.get(&h.id);
            let updating = update.map(|u| names(u, "updating")).unwrap_or_default();
            let pending = update.and_then(|u| u.get("pending")).and_then(|v| v.as_bool()).unwrap_or(false);
            if pending && updating.is_empty() {
                let label = if several { format!("{} ({})", t(Key::UpdateAll), h.generation) } else { t(Key::UpdateAll).to_owned() };
                heads.push(Entry::opens_plain(label, Kind::SpeakerUpdateAsk(h.id.clone(), String::new())).adds("Update").go());
            }
            let mut players = h.players.clone();
            players.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.role.cmp(&b.role)));
            // A heading a system, where the house has both.
            if several && !players.is_empty() {
                rows.push(Entry::head(h.generation.clone()));
            }
            for p in players {
                let going = updating.iter().any(|n| *n == p.name || *n == p.label());
                let target = update.and_then(|u| u.get("targets")).and_then(|v| v.as_array()).and_then(|ts| ts.iter().find(|x| text(x, "uuid") == p.uuid)).cloned();
                let due = !going && pending && target.is_some();
                // CR300's table: the speaker, its model under it, and at the
                // end its version, with the build waiting (or Started) in
                // the accent under that.
                let mut row = if due {
                    Entry::opens_plain(p.label(), Kind::SpeakerUpdateAsk(h.id.clone(), p.uuid.clone())).go()
                } else {
                    Entry::new(p.label(), Action::None)
                };
                row = row.detail(p.model.clone()).value(p.version());
                row.note = match &target {
                    _ if going => t(Key::UpdateStarted).to_owned(),
                    Some(x) if due => model::version_label(&text(x, "display"), &text(x, "version")),
                    _ => String::new(),
                };
                row.note_glyph = due;
                rows.push(row);
            }
        }
        // Whether all is up to date is said at the left (view.rs).
        let mut out = Vec::new();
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
                SliderScreen::new(t(Key::AlarmVolume), slide.clone(), form.volume as i64, 0, 100, 2, Shown::Plain)
            }
            Slide::Seek => {
                let Some(tr) = self.controlled().map(|z| &z.transport) else { return };
                let Some(duration) = parse_time(&tr.track_duration).filter(|d| *d > 0.0) else { return };
                if !tr.can_seek || tr.state == "STOPPED" {
                    return;
                }
                let step = ((duration / 50.0).round() as i64).max(1);
                SliderScreen::new(t(Key::Seek), slide.clone(), self.position as i64, 0, duration as i64, step, Shown::Plain)
            }
            Slide::Volume(uuid, group) => {
                let Some(zone) = self.zone(uuid) else { return };
                let (title, level) = if *group { (t(Key::Group), zone.group_volume) } else { (zone.name.clone(), zone.volume) };
                SliderScreen::new(title, slide.clone(), level as i64, 0, 100, 2, Shown::Plain)
            }
            Slide::Tone(uuid, key) => {
                let Some(zone) = self.zone(uuid) else { return };
                match *key {
                    "bass" => SliderScreen::new(t(Key::Bass), slide.clone(), zone.bass as i64, -10, 10, 1, Shown::Signed),
                    "treble" => SliderScreen::new(t(Key::Treble), slide.clone(), zone.treble as i64, -10, 10, 1, Shown::Signed),
                    _ => SliderScreen::new(t(Key::Balance), slide.clone(), zone.balance as i64, -100, 100, 4, Shown::Signed),
                }
            }
            Slide::Setting(uuid, key) => {
                let now = extras(uuid).get(*key).and_then(|v| v.as_i64());
                if *key == "line_in_level" {
                    SliderScreen::new(t(Key::LineInLevel), slide.clone(), now.unwrap_or(1), 1, 10, 1, Shown::Plain)
                } else {
                    SliderScreen::new(t(Key::AutoplayVolume), slide.clone(), now.unwrap_or(0), 0, 100, 2, Shown::Plain)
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
        if slide == Slide::Seek {
            slider.ends = (model::format_time(0.0), model::format_time(slider.max as f32));
        }
        self.stack.push(Screen::Slider(slider));
    }

    /// The words a slider's value reads as, where a number says too little.
    fn label_slider(&self, slider: &mut SliderScreen) {
        slider.label = match &slider.slide {
            Slide::Tone(_, "balance") => Some(balance_label(self, slider.value as i32)),
            Slide::Setting(_, "line_in_level") => Some(strings::fill(self.t(Key::LevelN), &[("n", &slider.value.to_string())])),
            Slide::Seek => Some(crate::model::format_time(slider.value as f32)),
            _ => None,
        };
    }

    /// What the wheel and keys do on a slider. Volume and brightness are
    /// tried as they move, so they are heard and seen; the rest are sent
    /// once kept.
    fn slider_input(&mut self, input: Input) {
        let Screen::Slider(slider) = self.top() else { return };
        let tells = slider.slide.tells();
        if matches!(input, Input::WheelClockwise | Input::WheelCounterclockwise) && self.reach_holds(tells) {
            return;
        }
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
                    // The rest is sent once the wheel rests (tick).
                    _ => slider.unsent = true,
                }
                if let Some(Screen::Slider(mut slider)) = self.stack.pop() {
                    self.label_slider(&mut slider);
                    self.stack.push(Screen::Slider(slider));
                }
            }
            // OK or Back lets go of the slider, as CR300's do, with what
            // it was turned to kept.
            Input::Select | Input::Menu | Input::Back | Input::Home => {
                let Some(Screen::Slider(slider)) = self.stack.pop() else { return };
                if (slider.unsent && !self.out_of_reach(tells)) || matches!(slider.slide, Slide::SoundVolume | Slide::Brightness) {
                    self.keep_slider(slider.slide, slider.value);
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

    /// The slider in front was turned, and those it is for are still to hear
    /// of it, and can.
    fn slider_waits(&self) -> bool {
        matches!(self.top(), Screen::Slider(s) if s.unsent && !self.out_of_reach(s.slide.tells()))
    }

    /// The picker for a time or a date, starting at what is set now.
    fn open_picker(&mut self, goes: PickFor) {
        let done = self.t(Key::Done).to_owned();
        let twelve = self.locale() == 0;
        let picker = match &goes {
            PickFor::Alarm => {
                let Some(form) = &self.alarm_form else { return };
                PickerScreen::time(self.t(Key::AlarmTimeTitle).to_owned(), goes.clone(), &form.time, twelve, done)
            }
            PickFor::Index(household) => {
                let now = self.library.get(household).and_then(|l| l.get("daily_refresh")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("02:00:00").to_owned();
                PickerScreen::time(self.t(Key::IndexTime).to_owned(), goes.clone(), &now, twelve, done)
            }
            PickFor::SysTime(household) => {
                let (_, _, _, h, mi) = self.sys_local(household);
                let twelve = self.sys_time.get(household).and_then(|d| d.get("time_format")).and_then(|v| v.as_str()) != Some("24H");
                PickerScreen::time(self.t(Key::SysTime).to_owned(), goes.clone(), &format!("{h:02}:{mi:02}"), twelve, done)
            }
            PickFor::SysDate(household) => {
                let (y, mo, d, _, _) = self.sys_local(household);
                PickerScreen::date(self.t(Key::SysDate).to_owned(), goes.clone(), y, mo, d, done)
            }
        };
        self.stack.push(Screen::Picker(picker));
    }

    /// The wheel turns the column in hand, a step a notch and up for
    /// clockwise, as a slider; OK goes on to the next column and from the
    /// last presses Done; Back leaves what was set.
    fn picker_input(&mut self, input: Input) {
        let Some(Screen::Picker(picker)) = self.stack.last_mut() else { return };
        match input {
            Input::WheelClockwise | Input::Next => picker.step(1),
            Input::WheelCounterclockwise | Input::Previous => picker.step(-1),
            Input::Select | Input::PlayPause => {
                if !picker.press() && input == Input::Select {
                    return;
                }
                let tells = picker.goes.tells();
                if self.reach_holds(tells) {
                    return;
                }
                let Some(Screen::Picker(picker)) = self.stack.pop() else { return };
                self.picked(picker);
            }
            Input::Back => {
                self.stack.pop();
            }
            Input::Home => self.stack.truncate(1),
            Input::VolumeUp => self.change_volume(KEY_VOLUME_STEP),
            Input::VolumeDown => self.change_volume(-KEY_VOLUME_STEP),
            _ => {}
        }
    }

    /// Done on a picker: the value goes where it was asked for.
    fn picked(&mut self, picker: PickerScreen) {
        let value = picker.value();
        match picker.goes {
            PickFor::Alarm => self.alarm_set(AlarmChange::Time(value)),
            PickFor::Index(household) => self.act(Action::LibraryPatch { household, body: format!("\"daily_refresh\":\"{value}:00\""), back: 0 }, Kind::Settings),
            PickFor::SysTime(household) => {
                let (y, mo, d, _, _) = self.sys_local(&household);
                let body = format!("\"desired_time\":\"{y:04}-{mo:02}-{d:02} {value}:00\"");
                self.act(Action::TimePatch { household, body, back: 0 }, Kind::Settings);
            }
            PickFor::SysDate(household) => {
                let (_, _, _, h, mi) = self.sys_local(&household);
                let body = format!("\"desired_time\":\"{value} {h:02}:{mi:02}:00\"");
                self.act(Action::TimePatch { household, body, back: 0 }, Kind::Settings);
            }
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
            Slide::Seek => {
                self.position = value as f32;
                self.act(Action::SeekTo(value as f32), Kind::NowMenu);
            }
            Slide::Volume(uuid, group) => self.set_level(&uuid, group, value.clamp(0, 100) as i32),
            Slide::SceneLevel(g, uuid, field) => self.scene_level_kept(g, &uuid, field, value),
            Slide::Tone(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "tone", body: format!("{{\"{key}\":{value}}}"), back: false }, Kind::Rooms),
            Slide::Setting(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "settings", body: serde_json::json!({ key: value }).to_string(), back: false }, Kind::Rooms),
            Slide::Eq(uuid, key) => self.act(Action::RoomPatch { uuid, verb: "settings", body: serde_json::json!({ "eq": { key: value } }).to_string(), back: false }, Kind::Rooms),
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
        let mut rows = vec![Entry::opens_plain(format!("{} ({zone_label})", t(Key::SysTimeZone)), Kind::SysZones(household.to_owned()))];
        if entry.as_ref().and_then(|z| z.get("dst")).and_then(|v| v.as_bool()).unwrap_or(false) {
            rows.push(Entry::new(t(Key::Dst), patch(format!("\"auto_dst\":{}", !auto_dst))).value(self.on_off(auto_dst)).lit(auto_dst));
        }
        if !fixed {
            rows.push(Entry::new(t(Key::InternetTime), patch(format!("\"internet_time\":{}", !internet))).value(self.on_off(internet)).lit(internet));
        }
        if !internet {
            let (y, mo, d, h, mi) = self.sys_local(household);
            let date = match text("date_format").as_str() {
                "DMY" => format!("{d:02}/{mo:02}/{y}"),
                "YMD" => format!("{y}/{mo:02}/{d:02}"),
                _ => format!("{mo:02}/{d:02}/{y}"),
            };
            let time = if text("time_format") == "24H" { format!("{h:02}:{mi:02}") } else { format!("{}:{mi:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }) };
            rows.push(Entry::new(format!("{} ({date})", t(Key::SysDate)), Action::Pick(PickFor::SysDate(household.to_owned()))));
            rows.push(Entry::new(format!("{} ({time})", t(Key::SysTime)), Action::Pick(PickFor::SysTime(household.to_owned()))));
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

    /// Ask which services the systems have.
    fn services_read(&mut self) {
        let token = self.next_id;
        self.next_id += 1;
        self.services_token = Some(token);
        self.requests.push(Request::Get { token, path: "/api/services".to_owned() });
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
        let mut scan = Entry::opens_plain(t(if indexing { Key::UpdatingIndex } else { Key::UpdateIndexNow }), Kind::ScanAsk(household.to_owned()));
        if indexing {
            scan.action = Action::None;
            scan.dim = true;
        }
        let schedule = if daily.is_empty() { format!("\"daily_refresh\":\"{time}:00\"") } else { "\"daily_refresh\":\"\"".to_owned() };
        let mut when = Entry::opens_plain(format!("{} ({})", t(Key::IndexTime), self.clock_label(&time)), Kind::Library(String::new())).with(Action::Pick(PickFor::Index(household.to_owned())));
        if daily.is_empty() {
            when.action = Action::None;
            when.dim = true;
        }
        vec![
            Entry::opens(t(Key::LibrarySetup), Kind::Shares(household.to_owned())),
            scan,
            Entry::new(t(Key::ScheduleIndex), Action::LibraryPatch { household: household.to_owned(), body: schedule, back: 0 }).value(self.on_off(!daily.is_empty())).lit(!daily.is_empty()),
            when,
            Entry::opens(t(Key::Compilations), Kind::Compilations(household.to_owned())).value(t(group)),
            Entry::new(t(Key::ViewContributing), Action::ToggleContributing).value(self.on_off(self.settings.library_contributing)).lit(self.settings.library_contributing).say(t(Key::SayContributing)),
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

    /// Ask the backend about the account, or change it: the answer is its
    /// state either way.
    fn account_ask(&mut self, path: &str, body: String, changes: bool) {
        let token = self.next_id;
        self.next_id += 1;
        self.account_token = Some((token, changes));
        let path = path.to_owned();
        self.requests.push(if changes { Request::PostFor { token, path, body } } else { Request::Get { token, path } });
    }

    /// The keyboard for the account's email or its password.
    fn open_account_field(&mut self, purpose: Purpose) {
        let (label, done) = if purpose == Purpose::AccountEmail { (Key::AccountEmail, Key::Ok) } else { (Key::Password, Key::SignIn) };
        let mut entry = EntryScreen::new(self.t(Key::AccountTitle).to_owned(), self.t(label).to_owned(), self.t(done), self.t(Key::Space), 200);
        entry.purpose = purpose;
        if purpose == Purpose::AccountEmail {
            entry.text = self.account_email.clone();
        }
        self.stack.push(Screen::Entry(entry));
    }

    fn open_share_field(&mut self, purpose: Purpose) {
        let key = match purpose {
            Purpose::SharePath => Key::SharePath,
            Purpose::ShareUser => Key::ShareUser,
            _ => Key::SharePass,
        };
        let mut entry = EntryScreen::new(self.t(Key::AddShare).to_owned(), self.t(key).to_owned(), self.t(Key::Ok), self.t(Key::Space), 200);
        entry.purpose = purpose;
        self.stack.push(Screen::Entry(entry));
    }

    /// A service of a system: one in use (by its account) or one that can
    /// be added.
    fn service(&self, household: &str, sid: i64, account: &str, in_use: bool) -> Option<&serde_json::Value> {
        let hh = self.services.as_array()?.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(household))?;
        let id = |s: &&serde_json::Value| s.get("id").and_then(|v| v.as_i64()) == Some(sid);
        let acct = |s: &&serde_json::Value| account_of_service(s) == account;
        let list = |k: &str| hh.get(k).and_then(|v| v.as_array());
        if in_use {
            if let Some(s) = list("in_use").into_iter().flatten().find(|s| id(s) && acct(s)) {
                return Some(s);
            }
        }
        list("available").into_iter().flatten().find(id).or_else(|| list("in_use").into_iter().flatten().find(id))
    }

    /// A service of a system by its name, which is all an answer may say.
    fn service_named(&self, household: &str, name: &str) -> Option<i64> {
        let system = self.services.as_array()?.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(household))?;
        let listed = ["in_use", "available"].into_iter().filter_map(|k| system.get(k).and_then(|v| v.as_array())).flatten();
        listed.into_iter().find(|s| s.get("name").and_then(|v| v.as_str()) == Some(name))?.get("id")?.as_i64()
    }

    /// What the backend listed of a system's services.
    fn services_at(&self, household: &str) -> Option<&serde_json::Value> {
        self.services.as_array()?.iter().find(|h| h.get("household").and_then(|v| v.as_str()) == Some(household))
    }

    /// A system's entries for one service, one an account.
    fn services_held(&self, household: &str, sid: i64) -> Vec<&serde_json::Value> {
        self.services_at(household).map(search::listed).unwrap_or_default().into_iter().filter(|s| search::service_id(s) == sid).collect()
    }

    /// The accounts a system has with a service.
    fn accounts_held(&self, household: &str, sid: i64) -> Vec<String> {
        self.services_held(household, sid).into_iter().map(account_of_service).collect()
    }

    /// The account a service is asked as on a system, where nothing says
    /// whose it is to be.
    fn account_here(&self, household: &str, sid: i64) -> String {
        match self.services_held(household, sid).as_slice() {
            // Not listed yet.
            [] => self.account_chosen(household, sid).cloned().unwrap_or_default(),
            same => self.account_among(household, same),
        }
    }

    /// The account a page of a service is read as, as CR300's pages have
    /// theirs: that of the page it is opened from, where that is of the same
    /// service and the system has it.
    fn page_account(&self, kind: &Kind) -> String {
        let Some(sid) = kind.service() else { return String::new() };
        let room = self.browse_room();
        let system = self.system_of(&room).unwrap_or("");
        let under = self.stack.iter().rev().find_map(|s| match s {
            Screen::List(l) if l.kind == Kind::Info => l.info.as_deref().filter(|i| i.sid == sid).map(|i| i.account.as_str()),
            Screen::List(l) if l.kind.service() == Some(sid) => Some(l.account.as_str()),
            _ => None,
        });
        let held = self.accounts_held(system, sid);
        under.filter(|a| held.is_empty() || held.iter().any(|h| h == a)).map_or_else(|| self.account_here(system, sid), str::to_owned)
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
                        row.initials = text(s, "initials");
                        row.logo(icon(s))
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
                        let detail = if used.contains(&sid) {
                            t(Key::AnotherAccount).to_owned()
                        } else {
                            match text(s, "auth").as_str() {
                                "Anonymous" => t(Key::AuthAnonymous).to_owned(),
                                "AppLink" => t(Key::AuthAppLink).to_owned(),
                                "DeviceLink" => t(Key::AuthDeviceLink).to_owned(),
                                _ => String::new(),
                            }
                        };
                        let mut row = Entry::opens_plain(text(s, "name"), Kind::ServiceLink(household.clone(), sid, String::new(), false));
                        row.initials = text(s, "initials");
                        row.logo(icon(s)).detail(detail)
                    })
                    .collect()
            }
        }
    }

    /// The address to sign in at, while the page waits for it: the one
    /// a phone reads from the code beside the words.
    pub(crate) fn link_address(&self) -> Option<&str> {
        match self.link.as_ref().map(|l| &l.state) {
            Some(LinkState::Waiting { url, .. }) if !url.is_empty() => Some(url),
            _ => None,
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
                // The address itself is the QR code beside the words.
                // Without one (none came) there is nothing to scan.
                if url.is_empty() {
                    lines.push(self.t(Key::LinkEnterCode).to_owned());
                    lines.push(code.clone());
                } else if code.is_empty() {
                    lines.push(fill(Key::LinkScan, &[]));
                } else {
                    lines.push(self.t(Key::LinkEnterCode).to_owned());
                    lines.push(code.clone());
                    lines.push(self.t(Key::LinkScanCode).to_owned());
                }
                lines.push(fill(Key::LinkRefresh, &[]));
                lines.join("\n")
            }
            LinkState::Done { registered } => {
                let linked = self.state.households.iter().find(|h| h.id == link.household);
                let generation = linked.map(|h| h.generation.clone()).unwrap_or_default();
                let other = self.state.households.iter().find(|h| h.id != link.household).map(|h| h.generation.clone());
                let multi = !generation.is_empty() && other.is_some();
                let other = other.unwrap_or_default();
                // Every add is on the speakers; what they may refuse and
                // Sonora still keep is the new login of a Reauthorize.
                let key = match (registered, multi) {
                    (true, false) => Key::DoneSystemSolo,
                    (true, true) => Key::DoneSystemMulti,
                    (false, false) => Key::DoneSonoraSolo,
                    (false, true) => Key::DoneSonoraMulti,
                };
                let relink = strings::fill(self.t(Key::RelinkText), &[("other", &other)]);
                fill(key, &[("gen", &generation), ("other", &other)]).replace("{link}", &relink)
            }
        }
    }

    /// The logo of the service being signed in to, as its list showed it.
    pub(crate) fn link_logo(&self) -> Option<String> {
        let sid = self.link.as_ref()?.sid;
        let icon = self.services.as_array()?.iter().flat_map(|h| {
            ["in_use", "available"].into_iter().flat_map(move |k| h.get(k).and_then(|v| v.as_array()).into_iter().flatten())
        })
        .find(|s| s.get("id").and_then(|v| v.as_i64()) == Some(sid))
        .and_then(|s| s.get("icon").and_then(|v| v.as_str()))
        .filter(|i| !i.is_empty())?;
        Some(art_path(icon, PREVIEW_ART))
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
            if result.is_ok() {
                self.show_toast(strings::fill(self.t(Key::ServiceRemovedToast), &[("service", &name)]));
            }
            self.removal = Some(result.map(|_| ()).map_err(|_| strings::fill(self.t(Key::ServiceRemoveFailed), &[("service", &name), ("error", &error)])));
            return self.refresh(|k| matches!(k, Kind::MyServices(_) | Kind::AvailableServices(_) | Kind::ServiceRemoving));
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
        let service = (link.household.clone(), link.sid);
        if let LinkState::NeedsApp = link.state {
            let name = link.name.clone();
            self.no_sign_in.insert(service);
            self.local_sign_in_refused(&name);
        } else if let LinkState::Done { .. } = link.state {
            self.no_sign_in.remove(&service);
            // The page that asked for the sign-in has said what it had to:
            // Done leads back to where the music was chosen.
            self.stack.retain(|s| !matches!(s, Screen::List(l) if matches!(l.kind, Kind::LocalNeedsLink { .. })));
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
    /// What About Sonora says under the logo, a line each.
    pub(crate) fn about_sonora_lines(&self) -> Vec<String> {
        let mut lines = vec![format!("Sonora Pocket {} \u{b7} {}", env!("CARGO_PKG_VERSION"), self.device.name)];
        lines.extend(self.system.clone());
        lines.push(strings::fill(self.t(Key::AboutPocketLicense), &[("license", "AGPL-3.0-only")]));
        lines.push(SOURCE.trim_start_matches("https://").to_owned());
        lines.extend(self.t(Key::AboutPocketTrademark).lines().map(str::to_owned));
        lines
    }

    fn about_prose(&self) -> String {
        // A newer release said beside the version, and where the notices
        // for what the app is made with are, as CR300 has them.
        let newer = match &self.update {
            Update::Available(version) => format!(" ({})", strings::fill(self.t(Key::AppUpdateWords), &[("version", version)])),
            _ => String::new(),
        };
        let mut lines = vec![
            format!("Sonora Pocket {} ({}){newer}", env!("CARGO_PKG_VERSION"), self.device.name),
            strings::fill(self.t(Key::AboutPocketLicense), &[("license", "AGPL-3.0-only")]),
            SOURCE.to_owned(),
            format!("{SOURCE}/blob/main/THIRD-PARTY-NOTICES.md"),
            self.t(Key::AboutPocketTrademark).to_owned(),
        ];
        if let Some(system) = &self.system {
            lines.insert(1, system.clone());
        }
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
            Entry::new(t(label), Action::RoomPatch { uuid: uuid.to_owned(), verb: "settings", body, back: false }).value(self.on_off(flag(k))).lit(flag(k))
        };
        let icon = zone.room_icon.strip_prefix("x-rincon-roomicon:").unwrap_or("");
        let icon_label = room_names(self.locale()).into_iter().find(|(k, _)| *k == icon).map(|(_, l)| l).unwrap_or("");
        // What the room is made of is at the page's left (view.rs).
        let mut rows: Vec<Entry> = Vec::new();
        rows.extend([
            Entry::opens_plain(format!("{} ({})", t(Key::RoomName), zone.name), Kind::RoomNames(uuid.to_owned())),
            // The room's picture at the row's end; its name where there is none.
            match crate::room_icon::id(&zone.room_icon, crate::room_icon::ROW).filter(|id| self.images.contains(*id)) {
                Some(id) => Entry { trail_picture: Some(id), ..Entry::opens_plain(t(Key::RoomIcon), Kind::RoomIcons(uuid.to_owned())) },
                None => Entry::opens_plain(t(Key::RoomIcon), Kind::RoomIcons(uuid.to_owned())).value(icon_label),
            },
            switch(if zone.paired { Key::StatusLights } else { Key::StatusLight }, "status_light"),
            // The page is named for the room too, unless it has nothing to set.
            Entry::opens(t(Key::MusicEq), Kind::RoomEq(uuid.to_owned())).with(Action::Open(
                Kind::RoomEq(uuid.to_owned()),
                if zone.fixed_output { t(Key::MusicEq).to_owned() } else { format!("{} - {}", t(Key::MusicEq), zone.name) },
            )),
        ]);
        // A speaker that does not say what color it is is told here, from
        // the colors its model came in: each half of a pair on its own row.
        for (id, role) in self.room_sides(uuid) {
            let Some(f) = self.player_details.get(&id) else { continue };
            let colors = f.get("colors").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let reported = f.get("color_reported").and_then(|v| v.as_bool()).unwrap_or(false);
            let online = f.get("online").and_then(|v| v.as_bool()).unwrap_or(true);
            if !online || reported || colors.is_empty() {
                continue;
            }
            let choice = f.get("color_choice").and_then(|v| v.as_str()).unwrap_or("");
            let shown = colors.iter().find(|c| c.get("key").and_then(|k| k.as_str()) == Some(choice)).and_then(|c| c.get("name")).and_then(|n| n.as_str()).unwrap_or(t(Key::ColorUnknown));
            let label = if role.is_empty() { t(Key::RoomColor).to_owned() } else { format!("{} ({role})", t(Key::RoomColor)) };
            rows.push(Entry::opens(label, Kind::PlayerColor(id)).value(shown));
        }
        rows.extend([
        ]);
        if has("line_in_level") {
            let name = extras.get("line_in_name").and_then(|v| v.as_str()).unwrap_or("");
            rows.push(Entry::new(format!("{} ({name})", t(Key::LineInName)), Action::RoomType(uuid.to_owned(), true)));
            let level = extras.get("line_in_level").and_then(|v| v.as_i64()).unwrap_or(0);
            let label = strings::fill(t(Key::LevelN), &[("n", &level.to_string())]);
            rows.push(Entry::opens(t(Key::LineInLevel), Kind::RoomChoice(uuid.to_owned(), RoomField::LineInLevel)).value(label));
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
            rows.push(Entry::opens_plain(t(Key::SeparatePair), Kind::RoomSeparateAsk(uuid.to_owned())));
        } else if zone.can_stereo_pair() {
            rows.push(Entry::opens_plain(t(Key::CreatePair), Kind::RoomPair(uuid.to_owned())));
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
        rows.push(Entry::new(t(Key::Loudness), Action::RoomPatch { uuid: uuid.to_owned(), verb: "tone", body: format!("{{\"loudness\":{}}}", !zone.loudness), back: false }).value(self.on_off(zone.loudness)).lit(zone.loudness));
        let extras = self.extras(uuid).cloned().unwrap_or_default();
        let eq = extras.get("eq").cloned().unwrap_or_default();
        let patch = |body: serde_json::Value| Action::RoomPatch { uuid: uuid.to_owned(), verb: "settings", body: body.to_string(), back: false };
        for (kind, key, label) in EQ_EXTRAS {
            let Some(value) = eq.get(key).and_then(|v| v.as_i64()) else { continue };
            match kind {
                'l' => rows.push(slide(label, Slide::Eq(uuid.to_owned(), key), if key == "AudioDelay" { value.to_string() } else { signed(value) })),
                's' => rows.push(Entry::new(t(label), patch(serde_json::json!({ "eq": { key: if value == 1 { 0 } else { 1 } } }))).value(self.on_off(value == 1)).lit(value == 1)),
                _ => rows.push(choice(label, RoomField::Eq(key), eq_choices(key).into_iter().find(|(v, _)| *v == value).map(|(_, l)| eq_choice_label(self, l)).unwrap_or_default())),
            }
        }
        if extras.get("speech_level").is_some() && eq.get("DialogLevel").and_then(|v| v.as_i64()) == Some(1) {
            let level = extras.get("speech_level").and_then(|v| v.as_i64()).unwrap_or(1);
            rows.push(choice(Key::SpeechLevel, RoomField::SpeechLevel, t(SPEECH_LEVELS.iter().find(|(v, _)| *v == level).map_or(Key::LevelLow, |(_, k)| *k)).to_owned()));
        }
        if let Some(on) = extras.get("trueplay").and_then(|v| v.as_bool()) {
            rows.push(Entry::new(t(Key::Trueplay), patch(serde_json::json!({ "trueplay": !on }))).value(self.on_off(on)).lit(on));
        }
        if let Some(locked) = extras.get("button_lock").and_then(|v| v.as_bool()) {
            rows.push(Entry::new(t(Key::TouchControls), patch(serde_json::json!({ "button_lock": !locked }))).value(self.on_off(!locked)).lit(!locked));
        }
        rows.push(Entry::opens_plain(t(Key::ResetAll), Kind::RoomResetAsk(uuid.to_owned())).with(Action::Open(Kind::RoomResetAsk(uuid.to_owned()), t(Key::ResetAsk).to_owned())));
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
            RoomField::LineInLevel => (1..=10)
                .map(|n| Entry::new(strings::fill(self.t(Key::LevelN), &[("n", &n.to_string())]), set(serde_json::json!({ "line_in_level": n }))).check(int("line_in_level") == Some(n)))
                .collect(),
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

    /// A system's page, titled with its generation in a house with both S1
    /// and S2, as CR300 titles it.
    fn system_title(&self, kind: &Kind) -> Option<String> {
        let (household, plain, named) = match kind {
            Kind::Sources(h) => (h, Key::ManageSources, Key::ManageSourcesGen),
            Kind::Library(h) => (h, Key::ManageLibrary, Key::ManageLibraryGen),
            Kind::ServicesMenu(h) => (h, Key::ManageServices, Key::ManageServicesGen),
            Kind::MyServices(h) => (h, Key::MyServices, Key::MyServicesGen),
            Kind::AvailableServices(h) => (h, Key::AvailableServices, Key::AvailableServicesGen),
            Kind::Shares(h) => (h, Key::LibrarySetup, Key::LibrarySetupGen),
            _ => return None,
        };
        let several = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| !g.is_empty()).collect::<std::collections::HashSet<_>>().len() > 1;
        let generation = self.state.households.iter().find(|h| h.id == *household).map(|h| h.generation.as_str()).unwrap_or("");
        if several && !generation.is_empty() {
            Some(strings::fill(self.t(named), &[("gen", generation)]))
        } else if matches!(kind, Kind::Sources(_)) {
            Some(self.t(plain).to_owned())
        } else {
            None
        }
    }

    /// Open Info & Options for a browsed item, or for what plays, and ask
    /// the backend and the service what they know of it.
    fn open_info(&mut self, item: Option<Item>) {
        let mut info = match &item {
            Some(item) => {
                let browsing = self.stack.iter().rev().find_map(|s| if let Screen::List(l) = s { l.kind.service() } else { None });
                Info::of_item(item, browsing)
            }
            // The player's own track is an item of its list, or the source
            // asked for: its transport plays the backend's address.
            None if self.is_local() => match self.local_item() {
                Some(item) => Info::of_item(&item, None),
                None => return,
            },
            None => match self.controlled() {
                Some(z) => {
                    let mut info = Info::of_transport(&z.transport);
                    // A picture the speaker serves itself is a path on it.
                    if info.art.starts_with('/') {
                        info.art = format!("http://{}:1400{}", z.host, info.art);
                    }
                    info
                }
                None => return,
            },
        };
        // A song of this player's own list may be from another system than
        // the one that is browsed.
        let own = info.item.as_ref().map(|item| item.from_zone.clone()).filter(|room| self.zone(room).is_some());
        let zone = own.unwrap_or_else(|| self.browse_room());
        info.zone = zone.clone();
        info.playing = item.is_none();
        if let Some(Screen::List(ListScreen { info: Some(from), .. })) = self.stack.last() {
            info.service = self.info_service(from);
        }
        info.account = self.info_account(&info);
        let of = search::as_account(&info.account);
        let z = encode(&zone);
        let mut asks: Vec<(InfoPart, String)> = vec![(InfoPart::Favorites, format!("/api/favorites?zone={z}"))];
        if info.sid == 254 {
            asks.push((InfoPart::Radio, format!("/api/radio?zone={z}")));
        }
        if !info.provider_id.is_empty() && info.sid != 0 {
            asks.push((InfoPart::Extended, format!("/api/services/{}/extended?item={}&zone={z}{of}", info.sid, encode(&info.provider_id))));
            asks.push((InfoPart::Meta, format!("/api/services/{}/item?item={}&zone={z}{of}", info.sid, encode(&info.provider_id))));
        }
        let probe = (info.listed() && info.sid != 0 && !info.provider_id.is_empty()).then(|| format!("/api/services/{}/user-playlists?zone={z}{of}&probe=true", info.sid));
        if item.is_none() {
            if self.is_local() {
                if let Some(path) = self.local_rating_path() {
                    asks.push((InfoPart::ItemMetadata, path));
                }
            } else {
                asks.push((InfoPart::ItemMetadata, format!("/api/zones/{z}/item-metadata")));
            }
        }
        info.waiting = asks.len();
        let title = self.t(Key::InfoOptions).to_owned();
        self.push(Kind::Info, title, None);
        let Some(Screen::List(l)) = self.stack.last_mut() else { return };
        let page = l.id;
        l.loading = true;
        l.info = Some(Box::new(info));
        for (part, path) in asks {
            self.info_get(page, part, path);
        }
        // The page does not wait on this one: the row comes when it does.
        if let Some(path) = probe {
            self.info_get(page, InfoPart::UserPlaylists, path);
        }
    }

    /// The page of Info & Options in front, or the one that the page in
    /// front was opened from. An item's album and artist have pages of their
    /// own, over the item's.
    fn info_list(&self) -> Option<&ListScreen> {
        self.stack.iter().rev().find_map(|s| match s {
            Screen::List(l) if l.info.is_some() => Some(l),
            _ => None,
        })
    }

    /// What that page is about.
    fn info(&self) -> Option<&Info> {
        self.info_list()?.info.as_deref()
    }

    /// What this page is about, for as long as it is there.
    fn info_on(&mut self, page: u64) -> Option<&mut Info> {
        self.stack.iter_mut().find_map(|s| match s {
            Screen::List(l) if l.id == page => l.info.as_deref_mut(),
            _ => None,
        })
    }

    fn info_get(&mut self, page: u64, part: InfoPart, path: String) {
        let token = self.next_id;
        self.next_id += 1;
        self.info_tokens.insert(token, (page, part));
        self.requests.push(Request::Get { token, path });
    }

    fn info_reply(&mut self, page: u64, part: InfoPart, result: Result<String, String>) {
        let value: serde_json::Value = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
        match part {
            InfoPart::StartRadio { room, zone, title, kind } => {
                let uri = value.get("uri").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                if uri.is_empty() {
                    return self.show_toast(self.t(Key::ActionFailed).to_owned());
                }
                let metadata = value.get("metadata").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let from = if room == LOCAL_UUID { format!(",\"from_zone\":{}", json_string(&zone)) } else { String::new() };
                let body = sending::source_body(&Item { uri, metadata, title, kind, ..Default::default() }, &from);
                match room == LOCAL_UUID {
                    true => self.local_command("source", &body),
                    false => self.post(format!("/api/zones/{}/source", encode(&room)), body),
                }
                return;
            }
            InfoPart::Text => {
                let text = value.get("text").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let none = if text.is_empty() { self.t(Key::Empty).to_owned() } else { String::new() };
                self.info_text = Some(text);
                for screen in &mut self.stack {
                    if let Screen::List(l) = screen {
                        if matches!(l.kind, Kind::InfoText { .. }) {
                            (l.loading, l.message) = (false, none.clone());
                        }
                    }
                }
                self.dirty = true;
                return;
            }
            InfoPart::UserPlaylists => {
                if let Some(info) = self.info_on(page) {
                    info.user_playlists = value.get("available").and_then(|v| v.as_bool()).unwrap_or(false);
                }
                return self.refresh(|_| false);
            }
            _ => {}
        }
        let Some(info) = self.info_on(page) else { return };
        let zone = encode(&info.zone);
        info.waiting = info.waiting.saturating_sub(1);
        let mut late = Vec::new();
        let mut probe = None;
        match part {
            InfoPart::Favorites => info.favorites = Some(serde_json::from_value::<model::Page>(value).unwrap_or_default().items),
            InfoPart::Radio => info.radio = Some(serde_json::from_value::<model::Page>(value).unwrap_or_default().items),
            InfoPart::Extended => merge(&mut info.extended, value),
            InfoPart::Meta => {
                // Only the service says what some things are: an album goes
                // into its own playlists as a song does.
                let asked = info.listed();
                info.meta = value;
                if info.listed() && !asked {
                    let of = search::as_account(&info.account);
                    probe = Some(format!("/api/services/{}/user-playlists?zone={zone}{of}&probe=true", info.sid));
                }
            }
            InfoPart::ItemMetadata => {
                // What plays names its id only here: the service is asked
                // about it then.
                let id = value.get("item_id").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                merge(&mut info.extended, value);
                if !id.is_empty() && info.provider_id.is_empty() && info.sid != 0 {
                    let of = search::as_account(&info.account);
                    info.provider_id = id.clone();
                    late.push((InfoPart::Extended, format!("/api/services/{}/extended?item={}&zone={zone}{of}", info.sid, encode(&id))));
                    late.push((InfoPart::Meta, format!("/api/services/{}/item?item={}&zone={zone}{of}", info.sid, encode(&id))));
                    info.waiting += 2;
                    if info.listed() {
                        probe = Some(format!("/api/services/{}/user-playlists?zone={zone}{of}&probe=true", info.sid));
                    }
                }
            }
            InfoPart::StartRadio { .. } | InfoPart::Text | InfoPart::UserPlaylists => {}
        }
        let settled = info.waiting == 0;
        for (part, path) in late {
            self.info_get(page, part, path);
        }
        if let Some(path) = probe {
            self.info_get(page, InfoPart::UserPlaylists, path);
        }
        if settled {
            for screen in &mut self.stack {
                if let Screen::List(l) = screen {
                    if l.id == page {
                        l.loading = false;
                    }
                }
            }
        }
        self.refresh(|_| false);
    }

    fn info_prose(&self, list: &ListScreen) -> String {
        let Some(info) = &list.info else { return String::new() };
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
                    Line::Chapter => Key::LineChapter,
                    Line::Narrator => Key::LineNarrator,
                    Line::Provider => Key::InfoProvider,
                };
                format!("{}: {value}", self.t(key))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The rows, once every answer is in (Sonora draws them together).
    fn info_entries(&self, list: &ListScreen) -> Vec<Entry> {
        let t = |key| self.t(key);
        let Some(info) = &list.info else { return Vec::new() };
        if info.waiting > 0 {
            return Vec::new();
        }
        let kind = info.kind();
        let episode = info.episode();
        // An artist, a playlist, or a folder is no song: the rows that keep
        // it say so in plain words.
        let folder = info.folder();
        let said = info.meta.get("item_type").and_then(|v| v.as_str()).unwrap_or("");
        let favorite = match info.favorite() {
            Some(f) => Entry::new(t(Key::RemoveFavorite), Action::InfoDo(InfoAct::RemoveFavorite(f.id.clone()))).menu_lead("Star"),
            None => {
                let key = if said == "artist" {
                    Key::AddArtistFavorite
                } else if said == "playlist" {
                    Key::AddPlaylistFavorite
                } else if info.station {
                    Key::AddStationFavorite
                } else if kind == "album" {
                    Key::AddAlbumFavorite
                } else if kind == "audiobook" {
                    Key::AddBookFavorite
                } else if episode {
                    Key::AddEpisodeFavorite
                } else if folder {
                    Key::AddFavorite
                } else {
                    Key::AddSongFavorite
                };
                Entry::new(t(key), Action::InfoDo(InfoAct::AddFavorite)).menu_lead("Star")
            }
        };
        if info.station {
            let mut rows = Vec::new();
            if info.sid == 254 {
                let row = match info.my_station() {
                    Some(s) => Some(Entry::new(t(Key::RemoveMyStations), Action::InfoDo(InfoAct::RemoveMyStation(s.id.clone())))),
                    None => (!info.uri.is_empty() && !info.station_name().is_empty()).then(|| Entry::new(t(Key::AddMyStations), Action::InfoDo(InfoAct::AddMyStation))),
                };
                rows.extend(row.map(|row| row.menu_lead("Radio")));
                if info.item.is_none() && !info.show_id.is_empty() && !info.show_name.is_empty() {
                    rows.push(Entry::new(t(Key::AddMyShows), Action::InfoDo(InfoAct::AddMyShow)).menu_lead("Radio"));
                }
            }
            rows.push(favorite);
            return rows;
        }
        let ext = &info.extended;
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        // The album, the artist, or the podcast it is from has its own Info &
        // Options, as in the desktop apps, read as the same account.
        let about = |key: Key, id: &str, title: &str, item_type: &str, art: String| {
            let item = Item { id: text(&info.meta, id), title: text(&info.meta, title), item_type: item_type.to_owned(), is_container: true, service_id: Some(info.sid), sn: info.account.clone(), art, ..Default::default() };
            (!item.id.is_empty()).then(|| Entry::opens(t(key), Kind::Info).with(Action::OpenInfo(Some(Box::new(item)))))
        };
        let artist = || about(Key::ArtistInfo, "artist_id", "artist", "artist", String::new());
        let not_whole = !matches!(kind.as_str(), "album" | "artist" | "playlist");
        let related_play = ext.get("related_play").filter(|v| !v.is_null() && !text(v, "id").is_empty()).is_some() && not_whole;
        let menu = info.menu_rows();
        let mut rows = Vec::new();
        if related_play && !menu.iter().any(|(i, _)| i == "RelatedPlay") {
            rows.push(Entry::new(t(Key::StartRadio), Action::InfoDo(InfoAct::StartRadio)).menu_lead("Radio"));
        }
        // The service's own playlists, where it keeps any for the account.
        if info.user_playlists && info.listed() {
            let key = match said {
                "album" => Key::AddAlbumToServicePlaylist,
                "playlist" => Key::AddWholeToServicePlaylist,
                _ => Key::AddToServicePlaylist,
            };
            let label = strings::fill(t(key), &[("service", &self.info_account_shown(info))]);
            rows.push(Entry::opens(label, Kind::ServicePlaylists(info.sid)).menu_lead("Playlist"));
        }
        for (item, label) in menu {
            if item == "RelatedPlay" {
                rows.push(Entry::new(label, Action::InfoDo(InfoAct::StartRadio)).menu_lead("Radio"));
            } else if info.item.is_some() || !info.provider_id.is_empty() {
                rows.push(Entry::new(label.clone(), Action::InfoDo(InfoAct::ServiceFavorite(item.starts_with("Add"), label))).menu_lead("Heart"));
            }
        }
        for r in ext.get("related").and_then(|v| v.as_array()).into_iter().flatten() {
            let (mut label, id, title) = (text(r, "label"), text(r, "id"), text(r, "title"));
            // Where the service only says what a row leads to, it is worded
            // here.
            if label.is_empty() {
                label = match text(r, "type").as_str() {
                    "BROWSE_ARTIST" => t(Key::BrowseArtist).to_owned(),
                    "RELATED_ARTISTS" => t(Key::RelatedArtists).to_owned(),
                    _ => label,
                };
            }
            if !label.is_empty() && !id.is_empty() {
                let kind = Kind::Service { sid: info.sid, item: id };
                let title = if title.is_empty() { label.clone() } else { title };
                rows.push(Entry::opens(label, kind.clone()).with(Action::Open(kind, title)));
            }
        }
        let text_label = text(ext, "text_label");
        if !text(ext, "text").is_empty() && !text_label.is_empty() {
            let kind = if text(ext, "text_type").is_empty() { "DESCRIPTION".to_owned() } else { text(ext, "text_type") };
            rows.push(Entry::opens(text_label, Kind::InfoText { sid: info.sid, item: text(ext, "text"), kind }));
        }
        if kind == "album" {
            // Its page plays the whole of it, so it is told what it is.
            if let Some(album) = info.album_page() {
                rows.push(Entry::opens(t(Key::ViewAllSongs), Kind::Service { sid: info.sid, item: album.id.clone() }).with(Action::Item(Box::new(album), Some(info.sid))));
            }
            rows.extend(artist());
        } else if episode {
            rows.extend(about(Key::PodcastInfo, "podcast_id", "podcast", "container", String::new()));
        } else {
            let own = info.item.as_ref().map(|item| item.art.clone()).unwrap_or_default();
            rows.extend(about(Key::AlbumInfo, "album_id", "album", "album", Some(text(&info.meta, "art")).filter(|art| !art.is_empty()).unwrap_or(own)));
            rows.extend(artist());
        }
        // A service's own actions; one that would open a web page is not
        // offered, as the controller has no browser.
        for l in ext.get("links").and_then(|v| v.as_array()).into_iter().flatten() {
            let label = text(l, "label");
            if !label.is_empty() && text(l, "type") != "openUrl" {
                rows.push(Entry::new(label, Action::InfoDo(InfoAct::Link { url: text(l, "url"), success: text(l, "success"), failure: text(l, "failure") })).menu_lead("Link"));
            }
        }
        rows.push(favorite);
        if kind != "audiobook" && !info.linked() && !info.address().0.is_empty() {
            let key = if kind == "album" {
                Key::AddAlbumPlaylist
            } else if episode {
                Key::AddEpisodePlaylist
            } else if folder {
                Key::AddPlaylist
            } else {
                Key::AddSongPlaylist
            };
            rows.push(Entry::opens(t(key), Kind::PlaylistPick).menu_lead("Playlist"));
        }
        // A row with no glyph of its own has CR300's sparkle.
        for row in &mut rows {
            if row.glyph.is_none() {
                *row = std::mem::replace(row, Entry::new("", Action::None)).menu_lead("Sparkle");
            }
        }
        rows
    }

    fn info_do(&mut self, act: InfoAct) {
        let Some((page, info)) = self.info_list().and_then(|l| Some((l.id, l.info.as_deref()?.clone()))) else { return };
        let zone = info.zone.clone();
        let name = if info.station { info.station_name() } else { info.name() };
        let said = |done: &str, exists: Option<&str>, title: &str| Said { done: done.to_owned(), exists: exists.map(str::to_owned), title: title.to_owned(), failed: None, info: Some(page) };
        match act {
            InfoAct::AddFavorite => {
                let words = said(self.t(Key::AddedFavorite), Some(self.t(Key::AlreadyFavorite)), &name);
                match &info.item {
                    Some(item) => {
                        let (uri, metadata) = info.favorite_address();
                        self.post_said(
                            "/api/favorites/add".to_owned(),
                            format!("{{\"zone\":{},\"uri\":{},\"metadata\":{},\"title\":{},\"art\":{},\"description\":{}}}", json_string(&zone), json_string(&uri), json_string(&metadata), json_string(&name), json_string(&info.held_art()), json_string(&crate::info::describe_favorite(item, &self.service_name(info.sid)))),
                            words,
                        );
                    }
                    None if self.is_local() => {
                        self.zone_post("favorite", String::new());
                        self.show_toast(strings::fill(self.t(Key::AddedFavorite), &[("title", &name)]));
                    }
                    None => {
                        let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) else { return };
                        self.post_said(format!("/api/zones/{}/favorite", encode(&uuid)), String::new(), words);
                    }
                }
            }
            InfoAct::RemoveFavorite(id) => {
                let title = info.favorite().map(|f| f.title.clone()).unwrap_or(name);
                self.post_said("/api/favorites/remove".to_owned(), format!("{{\"zone\":{},\"id\":{}}}", json_string(&zone), json_string(&id)), said(self.t(Key::RemovedFavorite), None, &title));
            }
            InfoAct::AddMyStation => {
                let words = said(self.t(Key::AddedMine), Some(self.t(Key::AlreadyMine)), &name);
                self.post_said("/api/radio".to_owned(), format!("{{\"zone\":{},\"url\":{},\"title\":{},\"kind\":\"stations\"}}", json_string(&zone), json_string(&info.uri), json_string(&name)), words);
            }
            InfoAct::AddMyShow => {
                let sid = if info.sid == 0 { 254 } else { info.sid };
                let uri = format!("x-sonosapi-stream:{}?sid={sid}&flags=8224&sn=0", encode(&info.show_id));
                let words = said(self.t(Key::AddedShow), Some(self.t(Key::AlreadyShow)), &info.show_name);
                self.post_said("/api/radio".to_owned(), format!("{{\"zone\":{},\"url\":{},\"title\":{},\"kind\":\"shows\"}}", json_string(&zone), json_string(&uri), json_string(&info.show_name)), words);
            }
            InfoAct::RemoveMyStation(id) => {
                self.post_said("/api/radio/remove".to_owned(), format!("{{\"zone\":{},\"id\":{}}}", json_string(&zone), json_string(&id)), said(self.t(Key::RemovedMine), None, &name));
            }
            InfoAct::StartRadio => {
                let of = |key: &str| info.extended.pointer(&format!("/related_play/{key}")).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                let id = of("id");
                let Some(room) = self.controlled().map(|z| z.uuid.clone()).filter(|_| !id.is_empty() && info.sid != 0) else { return };
                let path = format!("/api/services/{}/item?item={}&zone={}{}", info.sid, encode(&id), encode(&zone), search::as_account(&info.account));
                self.info_get(page, InfoPart::StartRadio { room, zone, title: of("title"), kind: of("item_type") }, path);
            }
            InfoAct::ServiceFavorite(on, label) => {
                // The service's own id for it, never the row's: a queue row's
                // is its place in the queue.
                let own = info.extended.get("item_id").and_then(|v| v.as_str()).unwrap_or("");
                let target = if info.provider_id.is_empty() { own.to_owned() } else { info.provider_id.clone() };
                if target.is_empty() {
                    return;
                }
                let body = serde_json::json!({ "item": target, "favorite": on, "zone": zone, "account": info.account }).to_string();
                self.post_said(format!("/api/services/{}/favorite", info.sid), body, said(&label, None, ""));
            }
            InfoAct::Link { url, success, failure } => {
                let done = if success.is_empty() { self.t(Key::ActionDone).to_owned() } else { success };
                let failed = if failure.is_empty() { self.t(Key::ActionFailed).to_owned() } else { failure };
                self.post_said(format!("/api/services/{}/action", info.sid), format!("{{\"zone\":{},\"url\":{}}}", json_string(&zone), json_string(&url)), Said { failed: Some(failed), ..said(&done, None, "") });
            }
        }
    }

    /// What the Info page would put in a Sonos playlist.
    fn for_playlist(&self) -> Option<ForPlaylist> {
        let info = self.info()?;
        let (uri, metadata) = info.address();
        let source = if info.item.is_some() { "" } else { "Q:0" };
        (!uri.is_empty()).then(|| ForPlaylist { zone: info.zone.clone(), uri, metadata, title: info.name(), source })
    }

    /// Add it to one, and say so once it is in.
    fn add_to_playlist(&mut self, id: &str, playlist: &str, what: ForPlaylist) {
        let done = strings::fill(self.t(Key::AddedToPlaylist), &[("playlist", playlist)]);
        self.post_said(
            "/api/playlists/add".to_owned(),
            format!("{{\"zone\":{},\"id\":{},\"uri\":{},\"metadata\":{},\"title\":{},\"source_id\":{}}}", json_string(&what.zone), json_string(id), json_string(&what.uri), json_string(&what.metadata), json_string(&what.title), json_string(what.source)),
            Said { done, exists: None, title: what.title, failed: None, info: None },
        );
    }

    /// Add what the Info page is about to one of the service's playlists
    /// (`{"playlist": id}`) or to a new one (`{"title": name}`), and say so
    /// once it is in.
    fn add_to_service_playlist(&mut self, target: serde_json::Value, playlist: &str) {
        let Some(info) = self.info() else { return };
        let song = info.name();
        let mut body = serde_json::json!({ "zone": info.zone, "item": info.provider_id, "account": info.account });
        merge(&mut body, target);
        let path = format!("/api/services/{}/user-playlists/add", info.sid);
        let done = strings::fill(self.t(Key::AddedToPlaylist), &[("playlist", playlist)]);
        // The answer names the playlist, not the song.
        self.post_said(path, body.to_string(), Said { done: strings::fill(&done, &[("title", &song)]), exists: None, title: song, failed: None, info: None });
    }

    /// What a place of TuneIn's tree holds, looked at one level down:
    /// nothing, and its row goes; stations, and it is a city to pick; more
    /// places, and it opens on them (CR300's peek).
    fn city_peeked(&mut self, page: u64, place: &str, result: Result<String, String>) {
        let first = result.ok().and_then(|b| serde_json::from_str::<model::Page>(&b).ok()).map(|p| p.items.into_iter().next());
        let Some(Screen::List(list)) = self.stack.iter_mut().find(|s| matches!(s, Screen::List(l) if l.id == page)) else { return };
        let Some(at) = list.entries.iter().position(|e| matches!(&e.action, Action::Open(Kind::PickCity(id), _) if id == place)) else { return };
        match first {
            Some(None) => {
                list.entries.remove(at);
                list.total = list.total.saturating_sub(1);
                list.drum.clamp(list.entries.len());
            }
            Some(Some(item)) if !item.is_container => {
                let row = &mut list.entries[at];
                row.action = Action::SetCity(place.to_owned(), row.title.clone());
                row.mark = Mark::None;
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// Back to radio's own list, with local radio moved.
    fn back_to_radio(&mut self) {
        while self.stack.len() > 1 && !matches!(self.top(), Screen::List(l) if matches!(&l.kind, Kind::Service { sid: 254, item } if item == "root")) {
            self.stack.pop();
        }
        self.refresh(|k| matches!(k, Kind::Service { sid: 254, item } if item == "root"));
    }

    /// What a page says went wrong, in the reader's words where Sonora has
    /// them (its `worded`, lib/api.js). A service that has closed down says
    /// that, and leaves out where else to go to remove it.
    fn page_error(&self, page: &serde_json::Value) -> String {
        let is = |k: &str| page.pointer(&format!("/error/{k}")).and_then(|v| v.as_bool()).unwrap_or(false);
        let text = |at: &str| page.pointer(at).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let ended = text("/error/ended");
        if !ended.is_empty() {
            return ended;
        }
        let key = match (is("system_login_refused"), is("refuses_caller")) {
            (true, _) => Key::SystemLoginRefused,
            (_, true) => Key::RefusesSonora,
            _ => return text("/error/message"),
        };
        strings::fill(self.t(key), &[("service", &text("/service/name"))])
    }

    /// The row that takes a service that has closed down off the system being
    /// browsed, if that has it. It opens the question My Services asks.
    fn remove_ended(&self, sid: i64, account: &str) -> Option<Entry> {
        let room = self.browse_room();
        let household = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == room))?.id.clone();
        let service = self.service(&household, sid, account, true)?;
        let is = |k: &str| service.get(k).and_then(|v| v.as_bool()) == Some(true);
        (is("ended") && is("on_system")).then(|| Entry::opens(self.t(Key::RemoveFromSonos), Kind::ServiceRemove(household, sid, account.to_owned())))
    }

    /// Close the pages of services no longer on their system, as when one
    /// was taken off it from another controller (CR300's Library goes back
    /// to its start). What was opened over them stays.
    fn close_gone_services(&mut self) {
        let room = self.browse_room();
        let here = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == room)).map(|h| h.id.clone()).unwrap_or_default();
        let has = |household: &str, sid: i64| {
            let listed = self.services_at(household).map(search::listed).unwrap_or_default();
            // A system that lists none has not said yet.
            listed.is_empty() || listed.into_iter().any(|s| search::service_id(s) == sid)
        };
        let stay: Vec<bool> = self
            .stack
            .iter()
            .map(|screen| match screen {
                Screen::List(l) => match &l.kind {
                    Kind::ServiceMenu(household, sid, _) | Kind::ServiceRemove(household, sid, _) => has(household, *sid),
                    kind => kind.service().is_none_or(|sid| has(&here, sid)),
                },
                _ => true,
            })
            .collect();
        let mut stay = stay.into_iter();
        self.stack.retain(|_| stay.next() == Some(true));
    }

    /// A service's page that Sonora cannot read without its own login: the
    /// words for the page's left, and the row that sets the service up, for
    /// the account the page is read as. Naming none would put another on the
    /// speakers.
    fn needs_link(&mut self, page: u64, sid: i64, account: String) -> Option<Entry> {
        let room = self.browse_room();
        let household = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == room)).map(|h| (h.id.clone(), h.generation.clone()))?;
        let name = self.service_name(sid);
        let generation = if household.1.is_empty() { "S1".to_owned() } else { household.1.clone() };
        self.link_needed.insert(page, strings::fill(self.t(Key::NeedsLinkBody), &[("service", &name), ("gen", &generation)]));
        Some(self.sign_in_row(household.0, sid, account, &name))
    }

    /// The row that opens a service's sign-in, for one account of a system.
    fn sign_in_row(&self, household: String, sid: i64, account: String, name: &str) -> Entry {
        let title = strings::fill(self.t(Key::LinkSetUp), &[("service", name)]);
        Entry::opens(title, Kind::ServiceLink(household, sid, account, false))
    }

    /// Send a change, and say how it went once the backend answers.
    fn post_said(&mut self, path: String, body: String, said: Said) {
        let token = self.next_id;
        self.next_id += 1;
        self.said_tokens.insert(token, said);
        self.requests.push(Request::PostFor { token, path, body });
    }

    fn said_reply(&mut self, said: Said, result: Result<String, String>) {
        match result {
            Ok(body) => {
                let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                let named = value.get("title").and_then(|v| v.as_str()).filter(|t| !t.is_empty()).unwrap_or(&said.title).to_owned();
                let exists = value.get("exists").and_then(|v| v.as_bool()).unwrap_or(false);
                let words = match (&said.failed, &said.exists) {
                    (Some(failed), _) if value.get("ok").and_then(|v| v.as_bool()) == Some(false) => failed.clone(),
                    (_, Some(already)) if exists => already.clone(),
                    _ => said.done.clone(),
                };
                self.show_toast(strings::fill(&words, &[("title", &named)]));
            }
            Err(e) => self.show_toast(if e.is_empty() { self.t(Key::ActionFailed).to_owned() } else { e }),
        }
        // The page's own rows follow what was done once its lists are read
        // again.
        if let Some((page, zone, tunein)) = said.info.and_then(|page| self.info_on(page).map(|info| (page, encode(&info.zone), info.sid == 254))) {
            self.info_get(page, InfoPart::Favorites, format!("/api/favorites?zone={zone}"));
            if tunein {
                self.info_get(page, InfoPart::Radio, format!("/api/radio?zone={zone}"));
            }
        }
    }

    /// A service's name, by its id, as the systems list it.
    fn service_name(&self, sid: i64) -> String {
        let listed = self.services.as_array().into_iter().flatten().flat_map(|h| ["in_use", "available"].into_iter().filter_map(move |k| h.get(k).and_then(|v| v.as_array()))).flatten();
        let mut name = listed.into_iter().find(|s| s.get("id").and_then(|v| v.as_i64()) == Some(sid)).and_then(|s| s.get("name").and_then(|v| v.as_str())).unwrap_or("").to_owned();
        if name.is_empty() {
            name = self.controlled().filter(|z| z.transport.service_id == Some(sid)).map(|z| z.transport.service_name.clone()).unwrap_or_default();
        }
        name
    }

    /// The line under a page's title, where CR300 has one: the service that
    /// Info & Options is about, and what is being added to a playlist.
    pub(crate) fn under_title(&self, list: &ListScreen) -> String {
        match list.kind {
            Kind::Info => list.info.as_deref().map(|info| self.info_service(info)).unwrap_or_default(),
            Kind::PlaylistPick | Kind::ServicePlaylists(_) => self.info().map(Info::name).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The service of what an Info page is about.
    fn info_service(&self, info: &Info) -> String {
        let playing = self.controlled().filter(|_| info.playing).map(|z| now_lines::service_shown(&z.transport)).unwrap_or_default();
        let named = if playing.is_empty() { info.service.clone() } else { playing };
        if named.is_empty() && info.sid > 0 { self.service_name(info.sid) } else { named }
    }

    /// The same with the name of its account, where the item's own system has
    /// several with that service.
    fn info_account_shown(&self, info: &Info) -> String {
        let service = self.info_service(info);
        let system = self.system_of(&info.zone);
        let every: Vec<_> = self.services.as_array().into_iter().flatten().collect();
        let own = every.iter().position(|h| h.get("household").and_then(|v| v.as_str()) == system);
        let of = own.map_or(&every[..], |at| &every[at..=at]);
        let in_use = of.iter().filter_map(|h| h.get("in_use")?.as_array()).flatten();
        let accounts: Vec<_> = in_use.filter(|s| s.get("id").and_then(|v| v.as_i64()) == Some(info.sid)).collect();
        let nickname = accounts.iter().find(|s| account_of_service(s) == info.account).and_then(|s| s.get("nickname")).and_then(|v| v.as_str()).unwrap_or("");
        if accounts.len() < 2 || nickname.is_empty() { service } else { format!("{service} ({nickname})") }
    }

    /// The account of its service that the Info item came from (Sonora's
    /// itemAccount.js): the one it says, or the number in its URI, unless
    /// that is none of the system's accounts (a Spotify Connect session's),
    /// and then the one chosen here, the first Sonora holds a login for, or
    /// the first. Empty where nothing names one.
    fn info_account(&self, info: &Info) -> String {
        let named = match &info.item {
            Some(item) if !item.sn.is_empty() => &item.sn,
            Some(item) => crate::info::account_of(&item.uri),
            None if !info.track_uri.is_empty() => crate::info::account_of(&info.track_uri),
            None => crate::info::account_of(&info.uri),
        };
        self.account_held(&info.zone, info.sid, named)
    }

    /// The account of its service that something came from, by its address:
    /// the one it names, unless the system being browsed no longer has that.
    /// Empty where it names none.
    fn account_of_item(&self, sid: i64, uri: &str) -> String {
        self.account_held(&self.browse_room(), sid, crate::info::account_of(uri))
    }

    /// This account of a service, or another where the system of this speaker
    /// does not have it.
    fn account_held(&self, room: &str, sid: i64, named: &str) -> String {
        let system = self.system_of(room).unwrap_or("");
        let held = self.accounts_held(system, sid);
        if named.is_empty() || held.is_empty() || held.iter().any(|a| a == named) { named.to_owned() } else { self.account_here(system, sid) }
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
                // As CR300 has them: only Advanced goes on with a chevron;
                // the room shows its name; Save stands in the accent under a
                // hairline.
                let mut rows = vec![
                    Entry::new(t(Key::AlarmToggle), Action::AlarmSet(AlarmChange::Enabled)).value(self.on_off(form.enabled)).lit(form.enabled),
                    Entry::opens(format!("{} ({})", t(Key::AlarmTime), self.clock_label(&form.time)), Kind::Alarms).with(Action::Pick(PickFor::Alarm)).plain(),
                    Entry::opens(t(Key::AlarmRoom), Kind::AlarmRoom).value(room),
                    Entry::opens(format!("{} ({music})", t(Key::AlarmMusic)), Kind::AlarmMusic).plain(),
                    Entry::new(format!("{} ({})", t(Key::AlarmFrequency), self.when_label(form)), Action::AlarmFrequency),
                    Entry::new(t(Key::AlarmVolume), Action::Slide(Slide::AlarmVolume)),
                    Entry::opens(t(Key::Advanced), Kind::AlarmAdvanced),
                    Entry::head(""),
                    Entry { dim: form.room.is_empty(), ..Entry::new(t(Key::AlarmSave), Action::AlarmSave).go() },
                ];
                if form.id.is_some() {
                    rows.push(Entry::opens(t(Key::AlarmDeleteTitle), Kind::AlarmDelete).plain());
                }
                rows
            }
            Kind::AlarmAdvanced => vec![
                Entry::opens(t(Key::AlarmDuration), Kind::AlarmLength).value(if form.no_limit { t(Key::NoLimit).to_owned() } else { length(&form.duration) }),
                Entry::new(t(Key::IncludeGrouped), Action::AlarmSet(AlarmChange::Linked)).value(self.on_off(form.linked)).lit(form.linked),
                Entry::new(t(Key::ShowClock), Action::AlarmSet(AlarmChange::ShowClock)).value(self.on_off(form.show_clock)).lit(form.show_clock),
                Entry::new(t(Key::AlarmShuffle), Action::AlarmSet(AlarmChange::Shuffle)).value(self.on_off(form.shuffle)).lit(form.shuffle),
            ],
            Kind::AlarmRoom => {
                self.alarm_rooms()
                    .into_iter().map(|z| Entry::new(z.name.clone(), Action::AlarmSet(AlarmChange::Room(z.uuid.clone()))).check(z.uuid == form.room)).collect()
            }
            Kind::AlarmFrequency => {
                let (once, days) = self.alarm_draft.clone().unwrap_or((form.once, form.days.clone()));
                let day_keys = [Key::DayLong0, Key::DayLong1, Key::DayLong2, Key::DayLong3, Key::DayLong4, Key::DayLong5, Key::DayLong6];
                std::iter::once(Entry::new(t(Key::AlarmOnce), Action::AlarmSet(AlarmChange::Once)).tick(once))
                    .chain((0..7u8).map(|d| Entry::new(t(day_keys[d as usize]), Action::AlarmSet(AlarmChange::Day(d))).tick(!once && days.contains(&d))))
                    .chain([Entry::head(""), Entry::new(t(Key::Done), Action::AlarmFrequencyDone).go()])
                    .collect()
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
                // As CR300's picker: the chime, the library where there is
                // one, each service with its logo, then the playlists.
                let mut rows = vec![Entry::new(t(Key::Chime), Action::Item(Box::new(chime), None))];
                let h = self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == form.room)).cloned();
                if h.as_ref().is_none_or(|h| self.has_shares(&h.id)) {
                    rows.push(Entry::opens(t(Key::MusicLibraryShort), Kind::LibraryRoot));
                }
                if let Some(h) = &h {
                    rows.extend(self.services_in_use(h, true).into_iter().map(|mut r| {
                        r.glyph = None;
                        r
                    }));
                }
                rows.push(Entry::opens(t(Key::Playlists), Kind::Playlists));
                rows
            }
            Kind::AlarmUseMusic => vec![Entry::new(t(Key::NoRoomsYes), Action::AlarmUseMusic), Entry::new(t(Key::No), Action::Cancel)],
            Kind::AlarmDelete => vec![Entry::new(t(Key::DeleteAction), Action::AlarmDelete), Entry::new(t(Key::Cancel), Action::Cancel)],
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
                // A room of the other system has that system's music, not
                // this one's: music chosen here goes back to the chime, to
                // be chosen again there. A scene is Sonora's and stays.
                let system = |room: &str| self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| u == room)).map(|h| h.id.clone());
                if form.scene.is_empty() && form.program_uri != alarm::CHIME && system(&uuid) != system(&form.room) {
                    form.program_uri = alarm::CHIME.to_owned();
                    form.program_metadata.clear();
                    form.music_title.clear();
                }
                form.room = uuid;
                back = 1;
            }
            // The picker has gone already.
            AlarmChange::Time(time) => {
                form.time = time;
                back = 0;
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

    /// The speakers' answer to an alarm saved. Refused, the editor stays,
    /// with their reason over it; taken, an alarm moved to the other system
    /// goes from the one it was on, and the editor closes.
    fn alarm_saved(&mut self, result: Result<String, String>, failure: Option<model::Failure>) {
        let Some((_, moved_from)) = self.alarm_saving.take() else { return };
        if let Err(words) = result {
            let words = failure.map(|f| self.failure_words(&f)).unwrap_or(words);
            if self.alarm_form.is_some() {
                let title = self.stack.iter().rev().find_map(|s| match s {
                    Screen::List(l) if l.kind == Kind::AlarmEdit => Some(l.title.clone()),
                    _ => None,
                });
                self.push(Kind::Said(words), title.unwrap_or_default(), None);
            } else {
                self.show_notice(self.t(Key::NoticeError).to_owned(), words);
            }
            return;
        }
        let Some(form) = self.alarm_form.clone() else { return };
        if let Some(old) = &moved_from {
            let (zone, own) = self.alarm_target(old);
            self.requests.push(Request::Delete { path: format!("/api/alarms/{}?zone={}", encode(&own), encode(&zone)) });
        }
        match form.id.as_ref().filter(|_| moved_from.is_none()) {
            Some(id) => self.set_shows_clock(id, form.show_clock),
            // A new alarm has no number until the speakers list it.
            None => self.new_alarm_clock = Some((self.alarms.iter().map(|a| a.id.clone()).collect(), form.show_clock)),
        }
        self.close_alarm();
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
        strings::fill(self.t(Key::AlarmHeader), &[("time", &self.clock_label(&form.time))])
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
        list.glide(at);
        self.home_turned |= list.kind == Kind::Rooms;
        self.dirty = true;
        true
    }

    /// Take the room of this name in hand and open its Now Playing, as a
    /// press on its row would, once the household is known. Returns its id.
    pub fn choose_room_named(&mut self, name: &str) -> Option<String> {
        let uuid = self.state.zones.iter().find(|z| z.name == name && z.is_coordinator)?.uuid.clone();
        self.set_room(uuid.clone());
        self.stack.truncate(1);
        self.refresh(|_| false);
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
    /// comes up, in the room it sounds in, on a screen that is lit. That room
    /// stays in hand, and Home's wheel goes to it.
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
                if self.room != room || self.room_stand_in {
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
        if uuid != self.room {
            self.queue_edited = false;
        }
        self.room = uuid;
        self.room_stand_in = false;
        self.home_turned = false;
        self.settings.room = self.room.clone();
        self.settings.room_name = self.zone(&self.room).map(|z| z.name.clone()).unwrap_or_default();
        self.settings_dirty = true;
        self.sync_position();
        self.reach_hand();
    }

    // ---- input ----

    fn push(&mut self, kind: Kind, title: String, subject: Option<Box<Item>>) {
        let account = self.page_account(&kind);
        self.push_as(kind, title, subject, account);
    }

    /// Open a page, read as `account` where it is a service's.
    fn push_as(&mut self, kind: Kind, title: String, subject: Option<Box<Item>>, account: String) {
        let title = self.system_title(&kind).unwrap_or(title);
        // A list that opens is not being edited, whatever was left on.
        if self.lib_edit.as_ref() == Some(&kind) {
            self.lib_edit = None;
        }
        if kind == Kind::Queue {
            self.queue_edit = false;
        }
        // The cover goes from beside the menu to its place by the words.
        if kind == Kind::Lyrics && self.settings.lyrics_agreed && matches!(self.top(), Screen::List(l) if l.kind == Kind::NowMenu) {
            self.cover_fly = Some((true, 0.0));
        }
        // A page of choices for a row goes on showing it at the left.
        let choices = matches!(kind, Kind::ItemMenu | Kind::QueueRow(_) | Kind::LibRow(_) | Kind::LibDelete(_));
        let opener = match self.top() {
            Screen::List(from) if choices => from.for_choices(),
            _ => None,
        };
        let mut list = self.new_list(kind, title, account);
        list.opener = opener;
        if subject.is_some() {
            list.subject = subject;
            list.entries = self.static_entries(&list);
        }
        if list.kind == Kind::Lyrics {
            self.lyrics_hand = f32::MAX;
        }
        // Radio's own rows name the city its local radio is for.
        if matches!(&list.kind, Kind::Service { sid: 254, item } if item == "root") {
            let token = self.next_id;
            self.next_id += 1;
            self.radio_location_token = Some(token);
            let zone = encode(&self.browse_room());
            self.requests.push(Request::Get { token, path: format!("/api/radio-location?zone={zone}") });
        }
        // Music is made from the system's services, its library and its
        // updates: each is asked for again as it opens.
        if list.kind == Kind::Music {
            self.services_read();
            let room = self.browse_room();
            let systems: Vec<String> = if self.is_local() {
                self.systems_in_order().into_iter().map(|h| h.id.clone()).collect()
            } else {
                self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| *u == room)).map(|h| h.id.clone()).into_iter().collect()
            };
            for h in systems {
                self.library_read(&h);
            }
            self.ask_speaker_updates(true);
        }
        // So is what an alarm can play, of the system its room is on.
        if list.kind == Kind::AlarmMusic {
            self.services_read();
            let system = self.alarm_form.as_ref().and_then(|form| self.system_of(&form.room)).map(str::to_owned);
            if let Some(system) = system {
                self.library_read(&system);
            }
        }
        // Now Playing's list shows the room's sleep timer, read as it
        // opens, as Sonora's useSleepTimer reads it.
        if list.kind == Kind::NowMenu {
            self.read_sleep(false, true);
        }
        // Now Playing's list reads a soundbar's switches.
        if list.kind == Kind::NowMenu {
            if let Some(uuid) = self.controlled().filter(|z| z.transport.source == "tv").map(|z| z.uuid.clone()) {
                self.room_get(&uuid);
            }
        }
        if let Kind::AboutPlayer(uuid) = &list.kind {
            let token = self.next_id;
            self.next_id += 1;
            self.details_tokens.insert(token, uuid.clone());
            self.requests.push(Request::Get { token, path: format!("/api/players/{}/details", encode(uuid)) });
        }
        if let Kind::RoomSetup(uuid) = &list.kind {
            // What each of its speakers says of itself, for its color.
            let mut ids: Vec<String> = self.state.households.iter().flat_map(|h| h.players.iter()).filter(|p| p.zone == *uuid).map(|p| p.uuid.clone()).collect();
            if ids.is_empty() {
                ids.push(uuid.clone());
            }
            for id in ids.into_iter().filter(|id| !self.player_details.contains_key(id)) {
                let token = self.next_id;
                self.next_id += 1;
                self.details_tokens.insert(token, id.clone());
                self.requests.push(Request::Get { token, path: format!("/api/players/{}/details", encode(&id)) });
            }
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
            // This player's own room searches every system's services.
            let path = if self.is_local() { "/api/services".to_owned() } else { format!("/api/services?zone={}", encode(&self.browse_room())) };
            let token = self.next_id;
            self.next_id += 1;
            self.all_tokens.insert(token, None);
            self.requests.push(Request::Get { token, path });
            list.loading = true;
        }
        if list.kind == Kind::SaveQueueOver {
            list.loading = true;
            self.save_over.clear();
            let zone = encode(&self.queue_room());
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
            self.updates_open = -1.0;
            self.updates_looking = self.state.households.iter().map(|h| h.id.clone()).collect();
        }
        // The account is asked about each time its row or page opens.
        if matches!(list.kind, Kind::ControllerAdvanced | Kind::Account) && self.account_token.is_none() {
            self.account_ask("/api/cloud/status", String::new(), false);
        }
        if let Kind::AlarmsTimers(every) = list.kind {
            self.read_sleep(every, true);
        }
        if let Kind::InfoText { sid, item, kind } = &list.kind {
            self.info_text = None;
            list.loading = true;
            let zone = encode(&self.browse_room());
            let of = search::as_account(self.info().map_or("", |i| &i.account));
            let path = format!("/api/services/{sid}/text?item={}&type={}&zone={zone}{of}", encode(item), encode(kind));
            self.info_get(list.id, InfoPart::Text, path);
        }
        if list.kind == Kind::Styles {
            // At the kind of the style kept.
            list.jump(style_group(&style::ALL[self.settings.style % style::ALL.len()]) as usize);
        }
        if matches!(list.kind, Kind::StyleGroup(_) | Kind::Languages | Kind::TimeZones | Kind::AlarmRoom | Kind::AlarmLength | Kind::RoomChoice(..) | Kind::RoomNames(_) | Kind::RoomIcons(_) | Kind::SysZones(_) | Kind::SysDateFormat(_) | Kind::SysTimeFormat(_) | Kind::Compilations(_) | Kind::SceneSystem(_) | Kind::SceneMusicKind(_) | Kind::SceneMusic(_) | Kind::SceneSource(_) | Kind::SceneMode(_) | Kind::SceneDelay(_) | Kind::SceneSleep(_)) {
            // Open a choice at what is chosen; the zones at UTC if none is.
            let chosen = list.entries.iter().position(|e| e.mark == Mark::Checked);
            let start = chosen;
            list.jump(start.unwrap_or(0));
        }
        // The stations open at the one the tuner is on, and the outputs
        // at the one that has the sound.
        if matches!(list.kind, Kind::FmRadio | Kind::FmTune | Kind::Output) {
            if let Some(at) = list.entries.iter().position(|e| matches!(e.mark, Mark::Playing | Mark::Paused | Mark::Checked)) {
                list.jump(at);
            }
        }
        // Now Playing's list opens on its first row that can be chosen:
        // the alarm's Stop, Now Playing, or Music when nothing plays.
        if list.kind == Kind::NowMenu {
            let first = list.entries.iter().position(|e| !e.dim && !e.head).unwrap_or(0);
            list.jump(first);
        }
        // Open the queue at the playing track.
        let queue = list.kind == Kind::Queue;
        if queue {
            if let Some(n) = self.controlled().filter(|z| z.transport.on_queue()).map(|z| z.transport.track_number as usize) {
                list.jump(n.saturating_sub(1));
            }
        }
        self.stack.push(Screen::List(list));
        if queue {
            self.mark_queue();
        }
    }

    fn pop(&mut self) {
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Sleep) {
            self.sleep_for = None;
        }
        if self.stack.len() > 1 {
            let lyrics = self.settings.lyrics_agreed && matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics);
            self.stack.pop();
            // And back again.
            if lyrics && matches!(self.top(), Screen::List(l) if l.kind == Kind::NowMenu) {
                self.cover_fly = Some((false, 0.0));
            }
        }
        // Back out of a kind's styles: the screen goes back to the one kept.
        if self.tried.is_some() && !matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::StyleGroup(_))) {
            self.tried = None;
            self.wear();
        }
    }

    /// A key, and when it was pressed, in seconds on whatever clock the
    /// player's keys go by. How fast the wheel is spun is told by these: the
    /// app's own time goes on only with its frames, which may be few.
    pub fn input_at(&mut self, input: Input, at: Option<f64>) {
        self.pressed_at = at;
        self.input(input);
        self.pressed_at = None;
    }

    pub fn input(&mut self, input: Input) {
        if input == Input::Home && self.home_stays() {
            return self.touched();
        }
        // A button press ticks the motor; the wheel's steps and the game's
        // keys do not, nor any key that a locked controller or one out of
        // reach of its speakers does nothing with, and the power key has its
        // own work.
        let heard = !self.locked && (!self.reach_shown() || self.reach_takes(input));
        let button = heard && !matches!(input, Input::WheelClockwise | Input::WheelCounterclockwise | Input::Power | Input::PowerHeld | Input::Pad(..));
        if button && !matches!(self.top(), Screen::Game) {
            self.tick_motor();
        }
        self.key_click = false;
        self.menu_idle = 0.0;
        self.touched();
        // A detent ticks only where it turns something: not at the end of a
        // list or a slider, nor on a page with nothing to turn.
        let turned = matches!(input, Input::WheelClockwise | Input::WheelCounterclockwise).then(|| (self.wheel_mark(), self.wheel_run.2 < 0.045));
        let asked = self.requests.len();
        self.input_here(input);
        self.reach_waits(asked);
        if let Some((_, soft)) = turned.filter(|(was, _)| *was != self.wheel_mark()) {
            self.sound(Sound::Detent { soft });
        }
        if std::mem::take(&mut self.key_click) {
            self.sound(Sound::Key);
        }
        self.note_top();
    }

    /// The volume bar is up, so the wheel is for it. Not on the page of every
    /// room's volume, whose rows the wheel walks, nor for a game's volume.
    fn wheel_has_volume(&self) -> bool {
        self.volume_shown > 0.0 && !self.doom_running() && !matches!(self.top(), Screen::List(l) if l.kind == Kind::Mixer)
    }

    /// Where the wheel stands: whatever a detent can change on the page in
    /// front, so that two of these differ if one did something.
    fn wheel_mark(&self) -> (usize, i64, String) {
        let depth = self.stack.len();
        if self.wheel_has_volume() {
            return (depth, self.volume().map_or(0, |(level, _)| level as i64), String::new());
        }
        match self.top() {
            Screen::List(list) => {
                // A fast turn goes by letters, and a volume in hand turns
                // while the row stays.
                let letter = self.spinning().map(|spin| format!("{:?}", spin.letter)).unwrap_or_default();
                let held = self.mixer_held.as_ref().and_then(|(uuid, group)| self.zone(uuid).map(|z| if *group { z.group_volume } else { z.volume }));
                (depth, list.drum.focus() as i64, format!("{}|{letter}|{held:?}", list.scroll))
            }
            Screen::Slider(slider) => (depth, slider.value, String::new()),
            Screen::Entry(entry) => (depth, entry.turned_to(), String::new()),
            Screen::Picker(picker) => (depth, 0, picker.value()),
            Screen::Clock => (depth, self.clock_chip as i64, String::new()),
            Screen::Now | Screen::Game => (depth, 0, String::new()),
        }
    }

    /// A volume key held down, repeating: heard as a press, but it does
    /// not click again.
    pub fn input_repeated(&mut self, input: Input) {
        self.key_repeat = true;
        self.input(input);
        self.key_repeat = false;
    }

    /// Now Playing's menu can give way to the cover: there is something to
    /// show, and no alarm sounds whose row must stay in reach.
    fn menu_can_go(&self) -> bool {
        matches!(self.top(), Screen::List(l) if l.kind == Kind::NowMenu) && !self.dimmed && self.ringing().is_none() && self.now_shown()
    }

    /// One tick of the motor at the strength chosen, if any.
    fn tick_motor(&mut self) {
        self.buzz(TICK_MS);
    }

    /// The motor for `ms` at the strength chosen for it, if any.
    fn buzz(&mut self, ms: u16) {
        // Light is the lowest rung of the motor's supply; Strong is its
        // full voltage, as the stock firmware drives it.
        let strength = match self.settings.haptics.as_str() {
            "light" => 0x2000,
            "strong" => 0xffff,
            _ => return,
        };
        self.host_actions.push(HostAction::Rumble(ms, strength));
    }

    /// Note a page turned to Now Playing from Home, so its lines come in
    /// from the first frame it is drawn.
    fn note_top(&mut self) {
        let top = (self.stack.len(), matches!(self.top(), Screen::Now));
        // Between Now Playing and its menu, Now Playing moves.
        let menu = matches!(self.top(), Screen::List(l) if l.kind == Kind::NowMenu);
        if top.1 && !self.last_top.1 && top.0 + 1 == self.last_top.0 && self.menu_was {
            self.stage_move = Some((true, 0.0));
            self.sleeve_record();
        } else if menu && self.last_top.1 && top.0 == self.last_top.0 + 1 {
            self.stage_move = Some((false, 0.0));
            self.sleeve_record();
        } else if !top.1 && !menu {
            // From there to Home, say, the page turns as any other.
            self.stage_move = None;
        }
        self.menu_was = menu;
        if top.1 && !self.last_top.1 && self.last_top.0 == 1 {
            self.came_in = 0.0;
        } else if !top.1 && self.stage_move.is_none() {
            self.came_in = f32::MAX;
        }
        self.last_top = top;
    }

    /// The page turned to, a step on: the one before fades from over it, and
    /// the arc goes to its place. True while there is something to show.
    fn turn_on(&mut self, dt: f32) -> bool {
        let mut ghost = self.ghost.borrow_mut();
        let arc = self.arc_move.get();
        if ghost.is_none() && arc.is_none() {
            return false;
        }
        if ghost.is_some() && self.ghost_wait.get() > 0 {
            self.ghost_wait.set(self.ghost_wait.get() - 1);
            return true;
        }
        // A slow frame (the new page's first, as a rule) takes no more than
        // its share, so that all of this is seen on a player that draws a page
        // in a good part of its time.
        let most = GHOST_STEP.max(1.5 * drawing(self.settings.frame_rate, self.refresh));
        let on = arc.map(|arc| ArcMove { age: arc.age + dt.min(most), ..arc }).filter(|arc| arc.age < STAGE_MOVE);
        self.arc_move.set(on);
        if let Some(was) = ghost.as_mut() {
            was.left -= dt.min(GHOST_STEP);
            // Home, leaving for Now Playing, goes with the arc.
            let gone = if arc.is_some_and(|arc| arc.leaves) { on.is_none() } else { was.left <= 0.0 };
            if gone {
                *ghost = None;
            }
        }
        true
    }

    fn input_here(&mut self, input: Input) {
        self.dirty = true;
        // Back on the Music menu, or away from it, no system is chosen.
        if !self.stack.iter().rev().skip(1).any(|s| matches!(s, Screen::List(l) if l.kind == Kind::Music)) {
            self.browse_system = None;
        }
        // Locked, the keys answer nothing; the power key held unlocks.
        if self.locked {
            if input == Input::PowerHeld {
                self.locked = false;
            }
            return;
        }
        // Held, the power key asks whether to lock, turn off, or restart,
        // over whatever is in front.
        if input == Input::PowerHeld {
            self.reach_under_menu();
            if !matches!(self.top(), Screen::List(l) if l.kind == Kind::PowerMenu) {
                if self.scene_form.is_some() {
                    self.scene_close();
                }
                let title = self.t(Key::PowerTitle).to_owned();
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
        // The offer of a new version has only just come into sight: this
        // was meant for what it covers.
        if self.offer_unseen() && matches!(input, Input::Select | Input::Menu | Input::Back | Input::Home) {
            return;
        }
        if self.reach_shown() && self.reach_input(input) {
            return;
        }
        let input = match input {
            Input::WheelClockwise if self.settings.invert_wheel => Input::WheelCounterclockwise,
            Input::WheelCounterclockwise if self.settings.invert_wheel => Input::WheelClockwise,
            other => other,
        };
        // Every key but the power key clicks, as CR300's case keys do: once as it
        // goes down, not as it repeats held, and not at all where it does
        // nothing (Next with no next song, the volume with no room).
        // Whether the play and volume keys do anything is known once they
        // have been heard, so their click waits until then.
        match input {
            Input::VolumeUp | Input::VolumeDown | Input::PlayPause | Input::Next | Input::Previous => self.key_click = !self.key_repeat,
            Input::WheelClockwise | Input::WheelCounterclockwise => {
                if let Some(engine) = &mut self.motion {
                    engine.turn(if input == Input::WheelClockwise { 1 } else { -1 });
                }
                self.lyrics_hand = 0.0;
            }
            Input::Select if matches!(self.top(), Screen::Entry(_)) => self.sound(Sound::Typed),
            Input::Power => {}
            _ => self.sound(Sound::Key),
        }
        if self.connecting_shown() {
            return self.connecting_input(input);
        }
        if input == Input::PlayPauseHeld {
            return self.mute_all();
        }
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Mixer) && self.mixer_input(input) {
            return;
        }
        // While the volume shows, the wheel turns it, whatever page is under
        // the bar, and the bar stays for as long as it is being turned.
        // Clockwise is louder, whichever way the wheel walks a list.
        if matches!(input, Input::WheelClockwise | Input::WheelCounterclockwise) && self.wheel_has_volume() {
            self.wheel_run.2 = 0.0;
            let up = (input == Input::WheelClockwise) != self.settings.invert_wheel;
            return self.change_volume(if up { KEY_VOLUME_STEP } else { -KEY_VOLUME_STEP });
        }
        // While a group's volume shows, OK puts the bar away and opens every
        // room's volume, as CR300's does; the group is muted from the Mute
        // row of its menu.
        if input == Input::Select && self.volume_shown > 0.0 && self.volume_of_group() && !matches!(self.top(), Screen::List(l) if l.kind == Kind::Mixer) {
            self.volume_shown = 0.0;
            let title = self.t(Key::Volume).to_owned();
            self.mixer_held = None;
            return self.push(Kind::Mixer, title, None);
        }
        // A room alone has no such page: there OK mutes or unmutes it, as
        // the player has no Mute key, and the bar stays to show it.
        if input == Input::Select && self.volume_shown > 0.0 && !self.doom_running() && !matches!(self.top(), Screen::List(l) if l.kind == Kind::Mixer) {
            if let Some(zone) = self.controlled() {
                let uuid = zone.uuid.clone();
                let muted = zone.muted;
                self.volume_shown = VOLUME_SHOWN;
                self.dirty = true;
                return self.act(Action::Mute { uuid, group: false, muted: !muted }, Kind::NowMenu);
            }
        }
        if matches!(self.top(), Screen::Picker(_)) {
            return self.picker_input(input);
        }
        if matches!(self.top(), Screen::Slider(_)) {
            // Sliders always go up clockwise, whichever way the wheel walks
            // a list.
            let input = match input {
                Input::WheelClockwise | Input::WheelCounterclockwise => {
                    self.wheel_run.2 = 0.0;
                    let up = (input == Input::WheelClockwise) != self.settings.invert_wheel;
                    if up { Input::WheelClockwise } else { Input::WheelCounterclockwise }
                }
                other => other,
            };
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
                // OK held on a letter brings up its capital and accents.
                Input::Menu => {
                    entry.hold();
                    Outcome::None
                }
                Input::PlayPause if entry.can_finish() => Outcome::Done,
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
                    let tells = entry.purpose.tells();
                    if self.reach_holds(tells) {
                        return;
                    }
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
                            Some((sid, category, _)) if !term.is_empty() => {
                                // The keyboard stays under the results, so
                                // Back returns to the words.
                                self.stack.push(Screen::Entry(entry));
                                let title = self.search_title(sid);
                                self.push(Kind::SearchResults { sid, category, term }, title, None);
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
                                self.act(Action::LibraryPatch { household: household.clone(), body, back: 1 }, Kind::Rooms);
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
                        self.act(Action::RoomPatch { uuid, verb: "settings", body, back: false }, Kind::Rooms);
                        return;
                    }
                    if entry.purpose == Purpose::LibName {
                        let title = entry.text.trim().to_owned();
                        let Some((which, item)) = self.lib_naming.take() else { return };
                        if title.is_empty() {
                            self.lib_naming = Some((which, item));
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        let route = if which == LibList::Favorites { "/api/favorites/rename" } else { "/api/playlists/rename" };
                        let body = serde_json::json!({ "zone": self.browse_room(), "id": item.id, "current": item.title, "title": title }).to_string();
                        return self.lib_send(route, body, String::new());
                    }
                    if matches!(entry.purpose, Purpose::AccountEmail | Purpose::AccountPass) {
                        if entry.text.trim().is_empty() {
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        if entry.purpose == Purpose::AccountEmail {
                            self.account_email = entry.text.trim().to_owned();
                            return self.open_account_field(Purpose::AccountPass);
                        }
                        // Both pages go; the account's page says how it went.
                        // The password goes to the backend once and is not kept.
                        while matches!(self.top(), Screen::Entry(_)) {
                            self.stack.pop();
                        }
                        let body = serde_json::json!({ "email": self.account_email, "password": entry.text }).to_string();
                        self.account_error.clear();
                        self.account_ask("/api/cloud/login", body, true);
                        return self.refresh(|_| false);
                    }
                    if entry.purpose == Purpose::RadioZip {
                        let place: String = entry.text.chars().filter(|c| !c.is_whitespace()).collect();
                        if place.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        let zone = self.browse_room();
                        let node = format!("z{place}");
                        self.post("/api/radio-location".to_owned(), serde_json::json!({ "zone": zone, "node": node, "city": "" }).to_string());
                        self.show_toast(strings::fill(self.t(Key::LocationSet), &[("city", &place)]));
                        self.radio_location = (node.clone(), String::new());
                        return self.back_to_radio();
                    }
                    if entry.purpose == Purpose::SceneName {
                        self.scene_named(entry.text.trim());
                        return;
                    }
                    if entry.purpose == Purpose::PlaylistName {
                        let title = entry.text.trim().to_owned();
                        if title.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                            return;
                        }
                        let service = match self.top() {
                            Screen::List(l) => match l.kind {
                                Kind::ServicePlaylists(sid) => Some(sid),
                                _ => None,
                            },
                            _ => None,
                        };
                        self.pop();
                        match service {
                            Some(_) => self.add_to_service_playlist(serde_json::json!({ "title": title }), &title),
                            None => {
                                let Some(what) = self.for_playlist() else { return };
                                let token = self.next_id;
                                self.next_id += 1;
                                let body = serde_json::json!({ "zone": what.zone, "title": title });
                                self.new_playlist = Some((token, title.clone(), what));
                                self.requests.push(Request::PostFor { token, path: "/api/playlists".to_owned(), body: body.to_string() });
                            }
                        }
                        return;
                    }
                    if entry.purpose == Purpose::QueueName {
                        let title = entry.text.trim().to_owned();
                        if title.is_empty() {
                            self.stack.push(Screen::Entry(entry));
                        } else if self.is_local() {
                            self.local_save(&title, "");
                        } else if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                            self.post(format!("/api/queue/{}/save", encode(&uuid)), format!("{{\"title\":{}}}", json_string(&title)));
                            self.show_toast(strings::fill(self.t(Key::QueueSaved), &[("title", &title)]));
                        }
                        return;
                    }
                    if entry.purpose == Purpose::WifiName {
                        let name = entry.text.trim().to_owned();
                        let mut password = EntryScreen::new(name, self.t(Key::PasswordIfAny).to_owned(), self.t(Key::Done), self.t(Key::Space), 63);
                        password.purpose = Purpose::HiddenPassword;
                        // Back from the password is the name again.
                        self.stack.push(Screen::Entry(entry));
                        self.stack.push(Screen::Entry(password));
                        return;
                    }
                    if entry.purpose == Purpose::HiddenPassword {
                        while matches!(self.top(), Screen::Entry(_)) {
                            self.pop();
                        }
                        return self.join_as(entry.title, Some(entry.text), true);
                    }
                    // A WPA password is 8 to 63 characters.
                    if entry.text.chars().count() >= 8 {
                        self.join(entry.title, Some(entry.text));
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
            // At Home already, it goes to the first room that plays.
            Input::Home if self.stack.len() == 1 => return self.go_to_playing(),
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
            // A message is put away before anything else answers Back.
            Input::Back if self.toast_left > 0.0 => return self.put_toast_away(),
            // Back leaves editing first, as Done does.
            Input::Back if matches!(self.top(), Screen::List(l) if Some(&l.kind) == self.lib_edit.as_ref()) => return self.lib_edit_turn(),
            Input::Back if self.queue_edit && matches!(self.top(), Screen::List(l) if l.kind == Kind::Queue) => {
                self.queue_edit = false;
                return self.queue_tail();
            }
            Input::Back => return self.pop(),
            Input::Power => return,
            _ => {}
        }
        if matches!(self.top(), Screen::Clock) {
            // While an alarm sounds, Snooze and Stop: the wheel goes from
            // one to the other and a press presses it. With neither, a
            // press leaves the clock.
            let (snooze, stop) = self.clock_chips();
            match input {
                Input::WheelClockwise | Input::WheelCounterclockwise if snooze && stop => self.clock_chip = 1 - self.clock_chip.min(1),
                Input::Select | Input::Menu => {
                    let ringing = self.ringing().map(|z| z.uuid.clone());
                    if (snooze || stop) && self.reach_holds(Tells::Speakers) {
                        return;
                    }
                    match (ringing, snooze, stop) {
                        (Some(uuid), true, _) if self.clock_chip == 0 || !stop => {
                            self.post(format!("/api/zones/{}/alarm/snooze", encode(&uuid)), "{\"duration\":\"0:09:00\"}".to_owned());
                        }
                        (Some(uuid), _, true) => {
                            let Some(zone) = self.zone(&uuid) else { return };
                            let t = &zone.transport;
                            let action = if t.snooze_running || t.next_press() == Some("stop") { "stop" } else { "pause" };
                            self.post(format!("/api/zones/{}/transport/{action}", encode(&uuid)), String::new());
                            self.clock_chip = 0;
                        }
                        _ => self.pop(),
                    }
                }
                _ => {}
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
                self.fm_dialing = list.kind == Kind::FmTune;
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
                let _ = run;
                // Spun fast down a long list in letter order, the wheel goes
                // by letters (CR300's fast turn), and while it does the list
                // stays where it is.
                let fast = self.wheel.turned(way, self.pressed_at.unwrap_or(self.uptime));
                if self.spin_letters(way, fast) {
                    return;
                }
                let Some(Screen::List(list)) = self.stack.last_mut() else { return };
                let was = list.drum.focus();
                list.turn(way);
                self.home_turned |= list.kind == Kind::Rooms;
                if let Some(engine) = &mut self.motion {
                    engine.pass(list.drum.focus() as i32 - was as i32);
                }
                self.read_on();
            }
            // On a letter, the key goes to it, as resting there does (CR300).
            Input::Select | Input::Menu if self.spinning().is_some() => self.land(),
            Input::Select if self.landed < LETTER_PRESS => {}
            Input::Select | Input::Menu => {
                let Screen::List(list) = self.top() else { return };
                // On Edit, say, of a list that has not been read that far again.
                if list.foot.is_some() {
                    return self.read_on();
                }
                let Some(entry) = list.focused() else { return };
                // What can't be played can be taken out of a list all the same.
                let edited = self.lib_edit.as_ref() == Some(&list.kind);
                if entry.dim && !edited {
                    return;
                }
                // Another song may have an old row's number by now: what goes
                // by that waits until the row has been read again.
                let by_number = matches!(entry.action, Action::Jump(_)) || edited;
                if entry.old && by_number {
                    return self.read_on();
                }
                let (action, kind) = (entry.action.clone(), list.kind.clone());
                // OK held does what a press does: holding it opens a
                // submenu only on the keyboard.
                self.act(action, kind);
            }
            _ => {}
        }
    }

    /// Read the page of the list in front that the wheel wants next.
    fn read_on(&mut self) {
        let Screen::List(list) = self.top() else { return };
        let Some(start) = list.want_page(PAGE, PAGE_AHEAD).filter(|_| !self.playlist_ahead(&list.kind)) else { return };
        let Some(Screen::List(mut list)) = self.stack.pop() else { return };
        self.fetch(&mut list, start);
        self.stack.push(Screen::List(list));
    }

    pub(crate) fn act(&mut self, action: Action, from: Kind) {
        if self.reach_holds_action(&action) {
            return;
        }
        match action {
            Action::None => {}
            Action::Cancel => self.pop(),
            Action::UpdateNow => {
                self.pop();
                if !matches!(self.top(), Screen::List(l) if l.kind == Kind::Updates) {
                    self.push(Kind::Updates, self.t(Key::OnlineUpdates).to_owned(), None);
                }
                self.act(Action::Host(HostAction::InstallUpdate), Kind::Updates);
            }
            Action::Usage(share) => self.usage_answer(share),
            Action::LyricsAgree => {
                self.settings.lyrics_agreed = true;
                self.changed_settings();
                self.want_lyrics();
                self.refresh(|_| false);
            }
            Action::SeekTo(seconds) => {
                // The line being sung is where the song already is: a
                // press on it does nothing (CR300). Nor does one in a song
                // that can't be moved within, as a station's often can't.
                if from == Kind::Lyrics {
                    if !self.controlled().is_some_and(|z| now_lines::seekable(&z.transport)) {
                        return;
                    }
                    let lines = self.timed_lines().unwrap_or_default();
                    let sung = self.line_sung(&lines).map(|i| lines[i].0);
                    if sung == Some(seconds) {
                        return;
                    }
                    let line = lines.iter().position(|l| l.0 == seconds);
                    self.lyrics_jump = line.zip(self.lyrics_song()).map(|(line, song)| (line, song.key(), LYRICS_JUMP));
                }
                let s = seconds.max(0.0) as u32;
                self.zone_post("seek", format!("{{\"position\":\"{}:{:02}:{:02}\"}}", s / 3600, s / 60 % 60, s % 60));
                self.lyrics_hand = f32::MAX;
            }
            Action::Room(uuid) => {
                self.set_room(uuid);
                // A room that plays opens on its cover; any other on its menu
                // (CR300's openRoom).
                let playing = self.controlled().is_some_and(|z| matches!(z.transport.state.as_str(), "PLAYING" | "TRANSITIONING"));
                if playing {
                    self.stack.push(Screen::Now);
                } else {
                    let title = self.controlled().map(|z| self.group_name(z)).unwrap_or_default();
                    self.push(Kind::NowMenu, title, None);
                }
            }
            Action::Open(kind, title) => {
                if kind == Kind::Wifi {
                    self.wifi_requests.push(wifi::Request::Scan);
                    self.wifi.scanning = self.wifi.networks.is_empty();
                }
                if kind == Kind::Lyrics {
                    self.want_lyrics();
                }
                if kind == Kind::Updates && !matches!(self.update, Update::Working(_) | Update::Available(_)) {
                    self.update = Update::Checking;
                    self.host_actions.push(HostAction::CheckUpdate);
                }
                let wifi = kind == Kind::Wifi;
                self.push(kind, title, None);
                if wifi {
                    self.say_wifi_loading();
                }
            }
            Action::Item(item, _) if self.picking_alarm_music() && item.playable_leaf() => {
                // A press on something that can play asks whether it is the
                // music for the alarm.
                let title = self.t(Key::SelectMusic).to_owned();
                self.push(Kind::AlarmUseMusic, title, Some(item));
            }
            Action::Item(item, _) if self.lib_edit.as_ref() == Some(&from) && lib_list(&from).is_some() => {
                // In edit mode a row asks what to do with it.
                if let Some(which) = lib_list(&from) {
                    let title = item.title.clone();
                    self.push(Kind::LibRow(which), title, Some(item));
                }
            }
            Action::Item(item, sid) => {
                // A favorite from a service no longer on the system, and a
                // collection the provider will neither open nor play, do
                // nothing. A favorite album or playlist opens in its service.
                if item.available == Some(false) || item.dead() {
                    return;
                }
                if from == Kind::Favorites && !item.browse_id.is_empty() {
                    if let Some(sid) = item.service_id {
                        // The page is an album's or a playlist's, so it
                        // begins with the row that plays the whole of it.
                        // The metadata's class says which in any language
                        // (Sonora's favoriteTarget).
                        let album = item.metadata.contains("<upnp:class>object.container.album") || item.description.to_lowercase().contains("album");
                        let page = Item { id: item.browse_id.clone(), kind: String::new(), item_type: if album { "album" } else { "playlist" }.to_owned(), is_container: true, ..(*item).clone() };
                        // It is read as the account it was saved from.
                        let mut account = self.account_of_item(sid, &item.uri);
                        if account.is_empty() {
                            account = self.account_here(self.system_of(&self.browse_room()).unwrap_or(""), sid);
                        }
                        return self.push_as(Kind::Service { sid, item: item.browse_id.clone() }, item.title.clone(), Some(Box::new(page)), account);
                    }
                }
                // A station or program plays where it is pressed; only a
                // collection is opened.
                let leaf = item.playable_leaf();
                let container = !leaf && (item.is_container || item.can_enumerate == Some(true));
                if container {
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
            Action::PlayFrom { page, number, song, force } => {
                if self.queue_edited && !force {
                    self.replace_ask = Some(Action::PlayFrom { page, number, song, force: true });
                    let title = self.t(Key::QueueEditedTitle).to_owned();
                    return self.push(Kind::QueueEdited, title, None);
                }
                self.replace_ask = None;
                self.play_from(&page, number, &song);
                // The question, if it was asked, and the song's menu close;
                // the page is a queue now, so on to Now Playing, with the
                // page kept under it for Back.
                if matches!(self.top(), Screen::List(l) if l.kind == Kind::QueueEdited) {
                    self.pop();
                }
                if matches!(self.top(), Screen::List(l) if l.kind == Kind::ItemMenu) {
                    self.pop();
                }
                self.stack.push(Screen::Now);
            }
            Action::Jump(n) => {
                // In edit mode a song's row asks what to do with it.
                if self.queue_edit && from == Kind::Queue {
                    let title = match self.top() {
                        Screen::List(l) => l.focused().map(|e| e.title.clone()).unwrap_or_default(),
                        _ => String::new(),
                    };
                    let item = if self.is_local() { self.local_queue_item(n) } else { self.queue_items.get(&n).cloned() };
                    return self.push(Kind::QueueRow(n), title, item.map(Box::new));
                }
                let local = self.is_local();
                let playing = self.controlled().is_some_and(|z| z.transport.is_playing);
                self.zone_post("seek", format!("{{\"track\":{n}}}"));
                // (This device plays the song it goes to. Told to play as
                // well, it would take up the one it had.)
                if !playing && !local {
                    self.zone_post("transport/play", String::new());
                }
                if from != Kind::Queue {
                    self.pop();
                }
                // The song chosen shows at once, from its start, until the
                // room says it is on it (CR300's picked).
                if local {
                    self.local_ahead(n);
                } else if let (Some(item), Some(uuid)) = (self.queue_items.get(&n).cloned(), self.controlled().map(|z| z.uuid.clone())) {
                    let mut picked = self.pick_song(uuid, n, item, String::new());
                    if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == picked.uuid) {
                        picked.real = zone.transport.clone();
                        show_picked(&mut zone.transport, &picked);
                        self.picked = Some(picked);
                        self.sync_position();
                    }
                }
                // The song chosen, playing: on to Now Playing, as Sonora's
                // queue does.
                self.stack.push(Screen::Now);
            }
            Action::RemoveTrack(n) if self.is_local() => {
                self.queue_edited = true;
                self.sound(Sound::Delete);
                self.local_edit(Some(n));
                self.pop();
            }
            Action::ClearQueue if self.is_local() => {
                self.queue_edited = true;
                self.local_edit(None);
                self.pop();
            }
            Action::RemoveTrack(n) => {
                self.queue_edited = true;
                self.sound(Sound::Delete);
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.requests.push(Request::Delete { path: format!("/api/queue/{}/{n}", encode(&uuid)) });
                }
                self.pop();
            }
            Action::ClearQueue => {
                self.queue_edited = true;
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.requests.push(Request::Delete { path: format!("/api/queue/{}", encode(&uuid)) });
                }
                // The question closes on the queue.
                self.pop();
            }
            Action::InSystem(household, action) => {
                self.browse_system = Some(household);
                self.act(*action, from);
            }
            Action::SearchAllServices => {
                let label = self.t(Key::SearchAll).to_owned();
                let mut entry = EntryScreen::new(label.clone(), label, self.t(Key::Search), self.t(Key::Space), 100);
                entry.purpose = Purpose::Search;
                self.search_all = true;
                self.stack.push(Screen::Entry(entry));
            }
            Action::SearchIn { sid, category, label } => self.ask_for_words(sid, category, label),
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
                self.removing_service = name.clone();
                self.removal = None;
                // A page of its own says how it goes, over My Services
                // (CR300's): Removing, then Removed with Done.
                self.pop();
                self.pop();
                self.push(Kind::ServiceRemoving, name, None);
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
                let mut entry = EntryScreen::new(title.to_owned(), title.to_owned(), self.t(Key::Ok), self.t(Key::Space), 60);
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
                self.scene_busy = Some((id, ended));
                self.pop();
                self.redo_scene_list();
            }
            Action::SceneQuietEnd(end) => {
                let asked = self.scene_quiet.take();
                self.close_scene_quiet();
                if let Some((key, name, _)) = asked.filter(|_| end) {
                    let token = self.next_id;
                    self.next_id += 1;
                    self.scene_tokens.insert(token, (name, true));
                    self.requests.push(Request::PostFor { token, path: format!("/api/scenes/{}/end", encode(&key)), body: String::new() });
                }
            }
            Action::SceneRemove(id) => {
                self.requests.push(Request::Delete { path: format!("/api/scenes/{}", encode(&id)) });
                self.pop();
                self.pop();
                self.refresh(|k| *k == Kind::Scenes);
            }
            Action::InfoDo(act) => self.info_do(act),
            Action::AddToPlaylist(id, title) => {
                if let Some(what) = self.for_playlist() {
                    self.add_to_playlist(&id, &title, what);
                }
                self.pop();
            }
            Action::AddToServicePlaylist(id, title) => {
                self.add_to_service_playlist(serde_json::json!({ "playlist": id }), &title);
                self.pop();
            }
            Action::NewPlaylist => {
                let mut entry = EntryScreen::new(self.t(Key::PlaylistNameTitle).to_owned(), self.t(Key::PlaylistNameBody).to_owned(), self.t(Key::Ok), self.t(Key::Space), 100);
                entry.purpose = Purpose::PlaylistName;
                self.stack.push(Screen::Entry(entry));
            }
            Action::EditAlarm(id) => {
                // A new alarm is for the room in hand; with this player's own
                // in hand, which no alarm plays in, for the first room.
                let room = if self.is_local() { self.alarm_rooms().first().map(|z| z.uuid.clone()).unwrap_or_default() } else { self.browse_room() };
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
                // One save at a time: the editor waits for the speakers' answer.
                if form.room.is_empty() || self.alarm_saving.is_some() {
                    return;
                }
                if matches!(self.top(), Screen::List(l) if l.kind == Kind::AlarmLeave) {
                    self.pop();
                }
                let every = self.alarms_every();
                let first = self.alarm_readers().into_iter().next().unwrap_or_default();
                // Given to a room of the other system, an alarm is made anew
                // there and taken from the list it was on: neither system
                // holds an alarm for the other's rooms.
                let was = form.id.as_ref().and_then(|id| self.alarms.iter().find(|a| a.id == *id));
                let moved = was.is_some_and(|a| {
                    self.state.households.len() > 1 && form.scene.is_empty() && a.scene.is_empty() && !a.room_uuid.is_empty() && self.system_of(&form.room) != self.system_of(&a.room_uuid)
                });
                let token = self.next_id;
                self.next_id += 1;
                match form.id.as_ref().filter(|_| !moved) {
                    Some(id) => {
                        let (zone, own) = self.alarm_target(id);
                        // A scene's alarm made a room's again goes to that
                        // room's system.
                        let via = if every && form.scene.is_empty() && !id.contains('|') { form.room.clone() } else if every { zone } else { self.controlled().map(|z| z.uuid.clone()).unwrap_or(zone) };
                        self.requests.push(Request::PutFor { token, path: format!("/api/alarms/{}", encode(&own)), body: form.definition(&via) });
                    }
                    None => {
                        let zone = if every {
                            Some(form.room.clone()).filter(|r| !r.is_empty()).unwrap_or(first)
                        } else {
                            self.controlled().map(|z| z.uuid.clone()).unwrap_or_else(|| form.room.clone())
                        };
                        self.requests.push(Request::PostFor { token, path: "/api/alarms".to_owned(), body: form.definition(&zone) });
                    }
                }
                self.alarm_saving = Some((token, form.id.clone().filter(|_| moved)));
            }
            Action::AlarmDelete => {
                let Some(id) = self.alarm_form.as_ref().and_then(|f| f.id.clone()) else { return };
                let (zone, own) = self.alarm_target(&id);
                self.requests.push(Request::Delete { path: format!("/api/alarms/{}?zone={}", encode(&own), encode(&zone)) });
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
            Action::MoveTrack(from_row, before) if self.is_local() => {
                self.queue_edited = true;
                self.local_move(from_row.saturating_sub(1) as usize, before.saturating_sub(1) as usize);
                self.pop();
            }
            Action::MoveTrack(from_row, before) => {
                self.queue_edited = true;
                if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.post(format!("/api/queue/{}/reorder", encode(&uuid)), format!("{{\"start\":{from_row},\"count\":1,\"insert_before\":{before}}}"));
                }
                self.pop();
            }
            Action::SaveQueue => {
                let title = self.t(Key::SaveQueue).to_owned();
                self.push(Kind::SaveQueueHow, title, None);
            }
            Action::SaveQueueOver(id, title) => {
                if self.is_local() {
                    self.local_save(&title, &id);
                } else if let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) {
                    self.post(format!("/api/queue/{}/save", encode(&uuid)), format!("{{\"title\":{},\"object_id\":{}}}", json_string(&title), json_string(&id)));
                    self.show_toast(strings::fill(self.t(Key::QueueSaved), &[("title", &title)]));
                }
                for _ in 0..3 {
                    self.pop();
                }
            }
            Action::SaveQueueNew => {
                self.pop();
                let mut entry = EntryScreen::new(self.t(Key::SaveQueue).to_owned(), self.t(Key::QueueName).to_owned(), self.t(Key::Ok), self.t(Key::Space), 100);
                entry.purpose = Purpose::QueueName;
                entry.text = self.suggested_queue_name();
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
                // Repeat goes round: off, everything, the one song. Where the
                // speaker said it will not take Repeat One for what it plays,
                // everything is followed by off.
                let repeat = if repeat == 2 && t.can_repeat_one == Some(false) { 0 } else { repeat };
                self.zone_post("playmode", format!("{{\"mode\":\"{}\",\"held\":{held_mode}}}", model::play_mode(shuffle, repeat)));
            }
            Action::Crossfade => {
                let on = self.controlled().is_some_and(|z| z.transport.crossfade);
                self.zone_post("crossfade", format!("{{\"enabled\":{}}}", !on));
            }
            Action::SetCity(place, city) => {
                let zone = self.browse_room();
                self.post("/api/radio-location".to_owned(), serde_json::json!({ "zone": zone, "node": place, "city": city }).to_string());
                self.show_toast(strings::fill(self.t(Key::LocationSet), &[("city", &city)]));
                self.radio_location = (place, city);
                self.back_to_radio();
            }
            Action::ChangeLocation => {
                let mut entry = EntryScreen::new(self.t(Key::EnterZip).to_owned(), self.t(Key::ZipBody).to_owned(), self.t(Key::Ok), self.t(Key::Space), 12);
                entry.purpose = Purpose::RadioZip;
                entry.start_on_figures();
                self.stack.push(Screen::Entry(entry));
            }
            Action::OpenService { sid, account, title } => {
                self.choose_account(sid, &account);
                self.push_as(Kind::Service { sid, item: "root".into() }, title, None, account);
            }
            Action::ToNow => {
                self.pop();
                if !matches!(self.top(), Screen::Now) {
                    self.stack.push(Screen::Now);
                }
            }
            Action::Rate(n) => self.rate(n),
            Action::RemoveShare(household, id) => {
                // Marked at once: the speakers take a few seconds to let go.
                self.share_removing = Some((household.clone(), id.clone()));
                self.act(Action::LibraryPatch { household, body: format!("\"remove_id\":{}", json_string(&id)), back: 1 }, Kind::Shares(String::new()));
                self.refresh(|_| false);
            }
            Action::HoldVolume(uuid, group) => {
                let target = (uuid, group);
                self.mixer_held = if self.mixer_held.as_ref() == Some(&target) { None } else { Some(target) };
                self.refresh(|_| false);
            }
            Action::Mute { uuid, group, muted } => self.set_mute(&uuid, group, muted),
            Action::Mixer => {
                let Some(zone) = self.controlled() else { return };
                if zone.group_members.len() > 1 {
                    let title = self.t(Key::Volume).to_owned();
                    self.mixer_held = None;
                    self.push(Kind::Mixer, title, None);
                } else {
                    let uuid = zone.uuid.clone();
                    self.open_slider(Slide::Volume(uuid, false));
                }
            }
            Action::TvToggle(key) => {
                let Some(uuid) = self.controlled().map(|z| z.uuid.clone()) else { return };
                let now = self.extras(&uuid).and_then(|e| e.get("eq")).and_then(|e| e.get(key)).and_then(|v| v.as_i64());
                let Some(now) = now else { return };
                let on = if now == 1 { 0 } else { 1 };
                if let Some((_, extras)) = &mut self.room_extras {
                    extras["eq"][key] = serde_json::Value::from(on);
                }
                self.act(Action::RoomPatch { uuid, verb: "settings", body: serde_json::json!({ "eq": { key: on } }).to_string(), back: false }, Kind::Rooms);
                let message = if key == "NightMode" {
                    self.t(if on == 1 { Key::NightOn } else { Key::NightOff }).to_owned()
                } else {
                    strings::fill(self.t(Key::SpeechIs), &[("state", self.t(if on == 1 { Key::AlarmOn } else { Key::AlarmOff }))])
                };
                self.show_toast(message);
                self.refresh(|_| false);
            }
            Action::LibEdit => self.lib_edit_turn(),
            Action::LibDo(which, what) => return self.lib_do(which, what),
            Action::QueueEdit => {
                self.queue_edit = !self.queue_edit;
                self.queue_tail();
            }
            Action::Lock => {
                // Unlocking finds the page the menu came up over.
                self.pop();
                self.locked = true;
            }
            Action::Pick(goes) => self.open_picker(goes),
            Action::PlayerColor(id, key) => {
                // The answer is the speaker's details as they now read.
                let token = self.next_id;
                self.next_id += 1;
                self.details_tokens.insert(token, id.clone());
                self.requests.push(Request::PostFor { token, path: format!("/api/players/{}/color", encode(&id)), body: serde_json::json!({ "color": key }).to_string() });
                self.pop();
            }
            Action::SleepFor(room) => {
                self.sleep_for = Some(room);
                let title = self.t(Key::SleepTimer).to_owned();
                self.push(Kind::Sleep, title, None);
            }
            Action::Sleep(minutes) => {
                let body = if minutes == 0 { "{\"duration\":null}".to_owned() } else { format!("{{\"duration\":\"{}:{:02}:00\"}}", minutes / 60, minutes % 60) };
                // A room chosen from every room's timers, or the one in hand.
                let mine = self.controlled().map(|z| z.uuid.clone());
                let room = self.sleep_for.take().or_else(|| mine.clone().filter(|_| !self.is_local()));
                match &room {
                    Some(uuid) if uuid == LOCAL_UUID => self.local_command("sleep", &body),
                    Some(uuid) if Some(uuid) != mine.as_ref() => self.post(format!("/api/zones/{}/sleep", encode(uuid)), body),
                    _ => self.zone_post("sleep", body),
                }
                if room == mine || room.is_none() {
                    self.sleep_left = (minutes > 0).then(|| (minutes as i64 * 60, self.now_utc));
                }
                self.pop();
                if let Some(room) = room {
                    self.sleep_all.retain(|(u, _)| *u != room);
                    if minutes > 0 {
                        self.sleep_all.push((room, minutes as i64 * 60));
                    }
                    self.sleep_all_at = self.now_utc;
                }
                self.refresh(|k| matches!(k, Kind::AlarmsTimers(_)));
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
            Action::AccountSignIn => {
                self.account_error.clear();
                self.open_account_field(Purpose::AccountEmail);
            }
            Action::AccountSignOut => {
                self.account_error.clear();
                self.account_ask("/api/cloud/logout", String::new(), true);
                self.refresh(|_| false);
            }
            Action::TimeZone(zone) => {
                self.settings.time_zone = zone;
                if zone.is_none() {
                    self.time_asked = f32::MAX;
                }
                self.changed_settings();
            }
            Action::JoinNetwork(name) => {
                self.pop();
                self.join(name, None);
            }
            Action::OtherNetwork => {
                let mut entry = EntryScreen::new(self.t(Key::HiddenNetwork).trim_end_matches('.').to_owned(), self.t(Key::NetworkName).to_owned(), self.t(Key::Ok), self.t(Key::Space), 32);
                entry.purpose = Purpose::WifiName;
                self.stack.push(Screen::Entry(entry));
            }
            Action::NetworkPassword(name) => {
                let entry = EntryScreen::new(name, self.t(Key::Password).to_owned(), self.t(Key::Done), self.t(Key::Space), 63);
                // Done goes back to the networks, past this page.
                self.pop();
                self.stack.push(Screen::Entry(entry));
            }
            action @ (Action::BtPower | Action::BtScan | Action::BtPair(_) | Action::BtConnect(_) | Action::BtDisconnect(_) | Action::BtForget(_) | Action::BtConfirm(_) | Action::OutputJack | Action::OutputBluetooth(_)) => self.bluetooth_act(action),
            Action::FmScan => self.fm_scan(),
            Action::FmPlay(khz) => {
                self.fm_play(khz);
                // On to Now Playing, with the stations kept under it for Back.
                if self.local_fm().is_some() {
                    self.stack.push(Screen::Now);
                }
            }
            Action::ForgetNetwork(name) => {
                // The network the player is on: off it, nothing here works,
                // so back to where a new player starts.
                if self.wifi.connected.as_deref() == Some(name.as_str()) {
                    self.wifi_requests.push(wifi::Request::Forget { name: name.clone() });
                    self.wifi.connected = None;
                    self.wifi.link = None;
                    self.held_empty = None;
                    let gone = std::mem::take(&mut self.state);
                    // The player itself stays: it plays without a network.
                    self.state.zones = gone.zones.iter().filter(|z| z.uuid == LOCAL_UUID).cloned().collect();
                    self.forgotten = Some((name, Box::new(gone)));
                    self.stack.truncate(1);
                    self.wifi_shown = None;
                    self.searching_for = 0.0;
                    self.none_for = 0.0;
                    self.refresh(|_| false);
                    return;
                }
                self.wifi_requests.push(wifi::Request::Forget { name });
                // Back to the networks.
                while matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::NetworkMenu(_) | Kind::ForgetNetworkAsk(_))) {
                    self.pop();
                }
            }
            Action::Network(name) => {
                let Some(network) = self.wifi.networks.iter().find(|n| n.name == name).cloned() else { return };
                // A saved network, and the one the player is on, open what
                // can be done with it.
                let here = self.wifi.connected.as_deref() == Some(network.name.as_str());
                match network.security {
                    _ if here || network.saved => self.push(Kind::NetworkMenu(network.name.clone()), network.name, None),
                    Security::Unsupported => {}
                    Security::Open => self.join(network.name, Some(String::new())),
                    Security::Password => {
                        let entry = EntryScreen::new(network.name, self.t(Key::Password).to_owned(), self.t(Key::Done), self.t(Key::Space), 63);
                        self.stack.push(Screen::Entry(entry));
                    }
                }
            }
            Action::Locale(index) => {
                self.settings.locale = LOCALES[index.min(LOCALES.len() - 1)].to_owned();
                self.changed_settings();
                // Titles were written in the old language.
                let (settings, controller, advanced) = (self.t(Key::Settings), self.t(Key::ControllerSettings), self.t(Key::AdvancedSettings));
                for screen in &mut self.stack {
                    match screen {
                        Screen::List(l) if l.kind == Kind::Settings => l.title = settings.to_owned(),
                        Screen::List(l) if l.kind == Kind::Controller => l.title = controller.to_owned(),
                        Screen::List(l) if l.kind == Kind::ControllerAdvanced => l.title = advanced.to_owned(),
                        _ => {}
                    }
                }
                // The language chosen, its page closes.
                self.pop();
            }
            Action::SplitRings => {
                self.settings.split_rings = !self.settings.split_rings;
                self.changed_settings();
                self.refresh(|_| false);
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
            Action::HapticsSet(strength) => {
                self.settings.haptics = strength;
                self.changed_settings();
                self.tick_motor();
                self.pop();
            }
            Action::KeepNowSet(seconds, docked) => {
                *(if docked { &mut self.settings.keep_now_docked } else { &mut self.settings.keep_now }) = seconds;
                self.changed_settings();
                self.pop();
            }
            Action::DeviceSleepSet(seconds) => {
                self.settings.device_sleep = seconds;
                self.changed_settings();
                self.pop();
            }
            Action::DisplaySleepSet(seconds, docked) => {
                *(if docked { &mut self.settings.display_sleep_docked } else { &mut self.settings.display_sleep }) = seconds;
                self.changed_settings();
                self.pop();
            }
            Action::InvertWheel => {
                self.settings.invert_wheel = !self.settings.invert_wheel;
                self.changed_settings();
            }
            Action::FrameRate => {
                self.settings.frame_rate = match self.settings.frame_rate {
                    60 => 30,
                    30 => 15,
                    _ => 60,
                };
                self.changed_settings();
            }
            Action::BatteryPercent => {
                self.settings.battery_percent = !self.settings.battery_percent;
                self.changed_settings();
            }
            Action::Debug => {
                self.settings.debug = !self.settings.debug;
                self.changed_settings();
            }
            Action::Alarm(id, enable) => {
                let (zone, id) = self.alarm_target(&id);
                self.post(format!("/api/alarms/{}", encode(&id)),format!("{{\"zone\":{},\"enabled\":{enable}}}", json_string(&zone)));
            }
            Action::LineIn(uuid) => {
                self.zone_post("source", format!("{{\"uri\":{},\"metadata\":\"\"}}", json_string(&format!("x-rincon-stream:{uuid}"))));
                self.pop();
                self.stack.push(Screen::Now);
            }
            Action::Host(host) => {
                match host {
                    HostAction::Brightness(level) => self.settings.brightness = level,
                    HostAction::InstallUpdate => self.update = Update::Working(0),
                    _ => {}
                }
                let setting = matches!(host, HostAction::Brightness(_));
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
        for (token, body) in std::mem::take(&mut self.held_replies) {
            self.reply(token, Ok(body));
        }
        let real_dt = real_dt.max(0.0);
        let dt = real_dt.min(0.25);
        let reach_moves = self.tick_reach(real_dt);
        self.fm_watch();
        let playing = self.controlled().is_some_and(|z| now_lines::playing(&z.transport));
        self.silent_for = if playing { 0.0 } else { self.silent_for + real_dt };
        let mut dirty = std::mem::take(&mut self.dirty) | reach_moves;
        // A picture that would not come is asked for again.
        if !self.dimmed && self.failing.pass(real_dt) {
            self.want_art();
        }
        dirty |= self.tick_picked(real_dt);
        // Left alone, Now Playing's menu goes and the cover takes the
        // screen, as CR300's does.
        if self.menu_can_go() {
            self.menu_idle += real_dt;
            if self.menu_idle >= MENU_PUT_AWAY {
                self.menu_idle = 0.0;
                self.act(Action::ToNow, Kind::NowMenu);
                dirty = true;
            }
        } else {
            self.menu_idle = 0.0;
        }
        // The flag on the language page sways, and light runs across it.
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Languages) {
            self.flag_time = (self.flag_time + real_dt) % (4.6 * 2.6 * 10.0);
            dirty = true;
        }
        // The dots that say the networks' page is still looking pulse in
        // turn, and those of Online Updates go around, drawn again at each
        // step.
        let looking = self.looking_shown();
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Updates) {
            // The first step holds the wait before the page was opened.
            self.updates_open = if self.updates_open < 0.0 { 0.0 } else { self.updates_open + real_dt };
            dirty |= looking && !self.looking_shown();
        }
        if looking {
            let step = |t: f32| (t * LOOKING_STEPS) as u32;
            let before = self.looking_time;
            self.looking_time = (before + real_dt) % 60.0;
            dirty |= step(before) != step(self.looking_time);
        }
        // What a page waits for is said once the wait is long enough to
        // notice, and the ring beside it turns.
        if let Some(Screen::List(l)) = self.stack.last_mut() {
            // The first step holds the wait before the page was opened.
            let was = l.waited;
            l.waited = if !l.waiting() { -1.0 } else if was < 0.0 { 0.0 } else { was + real_dt };
            dirty |= l.waited >= crate::drum::WAIT_FROM && l.waited != was;
        }
        // Now Playing's long lines take turns moving, drawn again only
        // while one moves.
        if self.shows_now() || matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) {
            let runs = self.scroll_runs.borrow().clone();
            if runs.iter().any(Option::is_some) {
                let before = self.scroll_time.get();
                self.scroll_time.set(before + real_dt);
                dirty |= marquee_at(before, &runs).is_some() || marquee_at(before + real_dt, &runs).is_some();
            }
        }
        // The clock's dot fades in over 400 ms, as CR300's does.
        if self.ring_age < 0.4 && matches!(self.top(), Screen::Clock) {
            self.ring_age = (self.ring_age + real_dt).min(0.4);
            dirty = true;
        }
        let colors = self.icon_colors();
        let Style { accent, ink, dim, .. } = colors;
        self.room_icons.tint(&mut self.images, accent, ink);
        // A row's glyph is dim at rest and in the accent on the line.
        let dim = ink.alpha(dim);
        let over = if crate::style::contrast(crate::color::Color::BLACK, accent) >= crate::style::contrast(crate::color::Color::WHITE, accent) { crate::color::Color::BLACK } else { crate::color::Color::WHITE };
        self.row_glyphs.tint(&mut self.images, dim, accent, over, ink);
        self.stand_ins.tint(&mut self.images, colors.surface(style::surface::DEFART_MARK), dim);
        self.cut_rating_icons(ink, dim, accent);
        crate::flag::load(&mut self.images);
        if self.connecting_shown() && self.wifi_known && self.wifi.connected.is_some() {
            let was = self.searching_for;
            self.searching_for += real_dt;
            self.none_for = if self.online && self.have_state { self.none_for + real_dt } else { 0.0 };
            dirty |= was < SEARCH_HINT_AFTER && self.searching_for >= SEARCH_HINT_AFTER;
        }
        if let Some(mut boot) = self.boot.take() {
            if boot.moving() {
                dirty = true;
            }
            let rising = boot.rising();
            let going = boot.tick(real_dt, self.connecting_shown());
            if !rising && boot.rising() {
                self.sound(Sound::Boot);
            }
            if going {
                self.boot = Some(boot);
            } else {
                dirty = true;
            }
        }
        dirty |= self.tick_setup(real_dt);
        self.wheel_run.2 += real_dt;
        self.uptime += f64::from(real_dt);
        self.next_retry = (self.next_retry - real_dt).max(0.0);
        if let Some(r) = &mut self.ratings {
            r.age += real_dt;
        }
        self.want_ratings();
        // A household with no speakers waits a while before it is taken.
        if let Some((_, waited)) = self.held_empty.as_mut() {
            *waited += real_dt;
            if *waited >= SPEAKERS_GONE_AFTER {
                if let Some((state, _)) = self.held_empty.take() {
                    self.apply_snapshot(state);
                    dirty = true;
                }
            }
        }
        // A tick in Group Rooms follows the speakers again once they agree,
        // or once they have had long enough to.
        if !self.group_wanted.is_empty() {
            let members = self.controlled().map(|z| z.group_members.clone()).unwrap_or_default();
            let before = self.group_wanted.len();
            self.group_wanted.retain(|uuid, (want, age)| {
                *age += real_dt;
                *age < GROUP_WAIT && members.contains(uuid) != *want
            });
            if self.group_wanted.len() != before {
                self.refresh(|_| false);
                dirty = true;
            }
        }
        self.want_next_song();
        // The sleep timers shown are read again now and then.
        let (every, room) = self.sleep_shown();
        if every || room {
            self.sleep_read_in -= real_dt;
            if self.sleep_read_in <= 0.0 {
                self.read_sleep(every, room);
            }
        } else {
            self.sleep_read_in = SLEEP_READ_EVERY;
        }
        // A quiet scene's question waits for a game to go; once put, it is
        // done with when its page is.
        match &self.scene_quiet {
            Some((_, _, false)) => self.ask_scene_quiet(),
            Some((_, _, true)) if !self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::SceneQuiet)) => self.scene_quiet = None,
            _ => {}
        }
        // Home has a row and a mark for the scenes once there are any.
        if self.scenes_due && self.have_state && self.online {
            self.scenes_due = false;
            self.read_scenes();
        }
        dirty |= self.local_tick(real_dt);
        // The letters go to the one rested on, and the rows brighten again.
        // A page that has been left has taken its letters with it.
        self.landed += real_dt;
        if self.spin.is_some() && self.spinning().is_none() {
            (self.spin, self.spin_dim) = (None, 0.0);
        }
        if let Some(spin) = self.spin.as_mut() {
            spin.age += real_dt;
            spin.rest += real_dt;
            dirty = true;
            if spin.rest >= LETTER_REST {
                self.land();
            }
        }
        // A setting's words come in when its row comes to the line.
        let on = match self.top() {
            Screen::List(l) => match self.side_words(l) {
                words if words.is_empty() => (0, 0),
                // The same words stay as they are from row to row.
                words => {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    words.hash(&mut hasher);
                    (l.id, hasher.finish() as usize)
                }
            },
            _ => (0, 0),
        };
        if on != self.say_on {
            self.say_on = on;
            self.say_age = 0.0;
        }
        if on.0 != 0 && self.say_age < SAY_IN {
            self.say_age += real_dt;
            dirty = true;
        }
        let dim_to = if self.spin.is_some() { 1.0 } else { 0.0 };
        if self.spin_dim != dim_to {
            let step = real_dt / SPIN_DIM;
            self.spin_dim = if dim_to > self.spin_dim { (self.spin_dim + step).min(1.0) } else { (self.spin_dim - step).max(0.0) };
            dirty = true;
        }
        dirty |= self.turn_on(real_dt);
        if let Some((id, left, _)) = &mut self.motion_page.left {
            *left -= real_dt.min(GHOST_STEP);
            dirty = true;
            if *left <= 0.0 {
                self.images.remove(*id);
                self.motion_page.left = None;
            }
        }
        // Now Playing's lines come in when it is gone to from Home, once that
        // has left.
        self.note_top();
        if self.came_in < COME_IN_ALL && self.leaving().is_none() {
            self.came_in += real_dt;
            dirty = true;
        }
        if let Some((to, age)) = self.cover_fly {
            let age = age + real_dt;
            self.cover_fly = (age < STAGE_MOVE).then_some((to, age));
            dirty = true;
        }
        // Now Playing moving between its two places.
        if let Some((to, age)) = self.stage_move {
            let age = age + real_dt;
            self.stage_move = (age < STAGE_MOVE).then_some((to, age));
            if self.stage_move.is_none() && to {
                self.menu_rows.borrow_mut().clear();
            }
            dirty = true;
        }
        // A backend that looked before there was a network waits longer
        // each time before it looks again. Once the player is on a network
        // and reaches the backend, with no speakers known, it is asked to
        // look now, once for each time the player joins.
        self.search_age += real_dt;
        if self.none_found() && self.search_age >= SEARCH_AGAIN {
            self.search_asked = false;
        }
        if self.wifi.connected.is_none() || !self.online {
            self.search_asked = false;
        } else if !self.search_asked && !self.state.zones.iter().any(|z| z.uuid != LOCAL_UUID) {
            self.search_asked = true;
            self.search_age = 0.0;
            // It answers only once it has looked, which can take longer
            // than a command is given, so it is asked as a read is.
            let token = self.next_id;
            self.next_id += 1;
            self.requests.push(Request::PostFor { token, path: "/api/refresh".to_owned(), body: String::new() });
        }
        // The services, for the logo of the one playing. The backend
        // learns them over its first minute or so, so a service missing
        // from the list is asked for again, less often each time.
        self.services_age += real_dt;
        let missing = || self.controlled().is_some_and(|z| z.transport.service_id.is_some() && self.service_logo(z).is_none());
        let lacking = missing();
        let due = self.services.is_null() || (lacking && self.services_age >= self.services_wait);
        if !lacking && !self.services.is_null() {
            self.services_wait = SERVICES_FIRST_WAIT;
        }
        if self.shows_now() && due && self.services_token.is_none() && self.have_state {
            if !self.services.is_null() {
                self.services_wait = (self.services_wait * 2.0).min(SERVICES_LONGEST_WAIT);
            }
            self.services_age = 0.0;
            self.services_read();
        }
        // The volume bar rises while it is shown and sinks once it is not.
        let want = if self.volume_shown > 0.0 { 1.0 } else { 0.0 };
        if self.volume_rise != want {
            let step = real_dt / VOLUME_RISE;
            self.volume_rise = if want > self.volume_rise { (self.volume_rise + step).min(1.0) } else { (self.volume_rise - step).max(0.0) };
            dirty = true;
        }
        if self.glinting() {
            // Drawn once more as it ends, so that nothing of it stays.
            let before = self.glint_way().is_some();
            self.glint_time = (self.glint_time + real_dt) % GLINT_EVERY;
            dirty |= before || self.glint_way().is_some();
        } else {
            self.glint_time = 0.0;
        }
        // The battery's percentage comes and goes as it is turned on and off.
        let want = if self.settings.battery_percent { 1.0 } else { 0.0 };
        if self.percent_open != want {
            // The first step may hold a wait: it moves no more than the rest.
            let step = real_dt.min(0.05) / PERCENT_OPEN;
            self.percent_open = if want > self.percent_open { (self.percent_open + step).min(1.0) } else { (self.percent_open - step).max(0.0) };
            dirty = true;
        }
        // The audio's tags open and close over 300 ms.
        let tags = self.controlled().is_some_and(|z| now_lines::format_tags(&z.transport).is_some());
        let want = if tags { 1.0 } else { 0.0 };
        if self.format_open != want {
            let step = real_dt / FORMAT_OPEN;
            self.format_open = if want > self.format_open { (self.format_open + step).min(1.0) } else { (self.format_open - step).max(0.0) };
            dirty = true;
        }
        // A slider's value goes once the wheel has rested on it.
        if self.wheel_run.2 >= SLIDER_SETTLE && self.slider_waits() {
            if let Some(Screen::Slider(slider)) = self.stack.last_mut() {
                slider.unsent = false;
                let (slide, value) = (slider.slide.clone(), slider.value);
                self.keep_slider(slide, value);
                dirty = true;
            }
        }
        self.tick_link(real_dt);
        self.tick_library(real_dt);
        self.ask_time(real_dt);
        self.doom_tick(real_dt);
        self.lyrics_hand += real_dt;
        self.lyrics_wait.1 += real_dt;
        if let Some((line, song, left)) = self.lyrics_jump.take() {
            let there = self.timed_lines().is_some_and(|l| lyrics::line_at(&l, self.position) == Some(line));
            if !there && left > real_dt {
                self.lyrics_jump = Some((line, song, left - real_dt));
            }
        }
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) {
            // Another song: its words, looked up.
            if self.want_lyrics() {
                self.refresh(|_| false);
            }
            self.follow_lyrics(false);
        }
        match self.stack.last_mut() {
            // A tick that comes after a long wait (the words are read four
            // times a second) does not carry a turn begun in it to its
            // end: the turn is shown.
            Some(Screen::List(list)) => dirty |= list.drum.tick(dt.min(DRUM_TICK_MOST)),
            Some(Screen::Entry(entry)) => dirty |= entry.tick(dt),
            _ => {}
        }
        dirty |= self.follow_covers(real_dt);
        dirty |= self.tick_ring(dt);
        dirty |= self.tick_offer(real_dt);
        if let Some((_, left)) = &mut self.fading {
            *left -= real_dt;
            dirty = true;
            if *left <= 0.0 {
                self.put_away();
            }
        }
        if let Some((before, left)) = self.highlight.take() {
            self.highlight = (left > real_dt).then_some((before, left - real_dt));
            dirty = true;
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
        dirty |= self.dress();
        dirty |= self.fm_dial_tick();
        dirty |= self.tick_levels(real_dt);
        if self.volume_shown > 0.0 {
            self.volume_shown -= real_dt;
            dirty |= self.volume_shown <= 0.0;
        }
        // A message drains, and goes when it has run out. A notice only
        // comes in, and stays.
        if self.toast_left > 0.0 && (self.toast_timed || self.toast_left > TOAST_SHOWN - TOAST_IN) {
            self.toast_left -= real_dt;
            if !self.toast_timed {
                self.toast_left = self.toast_left.max(TOAST_SHOWN - TOAST_IN);
            }
            dirty = true;
            if self.toast_left <= 0.0 {
                self.toast_left = 1e-6;
                self.put_toast_away();
            }
        }
        if let Some((_, _, left)) = self.toast_leaving.as_mut() {
            *left -= real_dt;
            dirty = true;
            if *left <= 0.0 {
                self.toast_leaving = None;
            }
        }
        if self.glint_shown() {
            let was = self.glint;
            self.glint = (self.glint + dt) % GLINT_ROUND;
            dirty |= self.glint >= GLINT_WAIT * GLINT_ROUND || was >= GLINT_WAIT * GLINT_ROUND;
        } else {
            self.glint = 0.0;
        }
        // The playing bars move a few times a second while any are shown.
        if self.bars_shown() && !self.dimmed {
            self.beat += dt;
            dirty |= bars_due(self.beat_drawn, self.beat) <= 0.0;
            let beat = self.beat;
            if let Some(Screen::List(list)) = self.stack.last_mut() {
                list.drum.beat = beat;
            }
        }
        let playing = self.controlled().is_some_and(|z| z.transport.is_playing && !z.transport.position_waiting);
        if playing {
            self.position += real_dt;
            // The Seek bar goes on with the song while the wheel leaves it be.
            let length = self.controlled().and_then(|z| parse_time(&z.transport.track_duration)).filter(|d| *d > 0.0);
            if let Some(Screen::Slider(slider)) = self.stack.last_mut() {
                // Another song has its own length.
                if let Some(length) = length.map(|l| l as i64).filter(|l| slider.slide == Slide::Seek && !slider.unsent && *l != slider.max) {
                    slider.max = length;
                    slider.step = ((length as f32 / 50.0).round() as i64).max(1);
                    slider.ends.1 = model::format_time(length as f32);
                    dirty = true;
                }
                let at = (self.position as i64).clamp(slider.min, slider.max);
                if slider.slide == Slide::Seek && !slider.unsent && slider.value != at {
                    slider.value = at;
                    slider.label = Some(model::format_time(at as f32));
                    dirty = true;
                }
            }
            if self.shows_now() && self.position as i64 != self.shown_second {
                dirty = true;
            }
        }
        // The game covers the screen: the style's picture waits under it.
        if self.motion.is_some() && !self.dimmed && !matches!(self.top(), Screen::Game) {
            dirty = self.run_motion(dt, dirty);
        }
        if dirty {
            self.wear();
            self.shown_second = self.position as i64;
            // What moves a little at a time waits from this drawing on.
            self.beat_drawn = self.beat;
            self.home.drawn();
            self.motion_run.drawn = self.motion_run.fade;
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
            Screen::Now => self.controlled().is_some_and(|z| now_lines::playing(&z.transport)),
            Screen::List(list) if list.kind == Kind::NowMenu && self.controlled().is_some_and(|z| now_lines::playing(&z.transport)) => true,
            Screen::List(list) => list.drum.visible(list.entries.len()).any(|i| list.entries[i].mark == Mark::Playing),
            Screen::Entry(_) | Screen::Clock | Screen::Slider(_) | Screen::Picker(_) | Screen::Game => false,
        }
    }

    /// Seconds until `tick` next has something to do without new input or
    /// events. `Some(0.0)` means every frame; `None` means nothing is due.
    /// True while something glides under the hand: the drum turning, the
    /// keyboard moving, a style fading in. The picture in motion then takes
    /// less of each tick, so the glide's frames come on time.
    pub fn gliding(&self) -> bool {
        let moving = match self.top() {
            Screen::List(l) => l.drum.moving(),
            Screen::Entry(e) => e.moving(),
            Screen::Now | Screen::Clock | Screen::Slider(_) | Screen::Picker(_) | Screen::Game => false,
        };
        // A page fading from over the next, Now Playing's lines coming in,
        // a message coming or going, the audio's tags opening: all drawn at
        // the glide's pace.
        let toast_moving = self.toast_left > TOAST_SHOWN - TOAST_IN || self.toast_leaving.is_some();
        let turning = self.ghost.borrow().is_some() || self.arc_move.get().is_some() || self.stage_move.is_some() || self.came_in < COME_IN_ALL || toast_moving || (self.format_open > 0.0 && self.format_open < 1.0) || (self.volume_rise > 0.0 && self.volume_rise < 1.0) || (self.percent_open > 0.0 && self.percent_open < 1.0) || self.spin.is_some() || (self.spin_dim > 0.0 && self.spin_dim < 1.0);
        moving || turning || self.reach_fading() || self.fading.is_some() || self.covers.fading() || self.highlight.is_some() || self.motion_page.left.is_some()
    }

    /// How soon the app has something to do or to draw, in seconds.
    pub fn wake_in(&self) -> Option<f32> {
        let rest = self.wake_but_motion();
        self.motion_wake().map(|motion| rest.map_or(motion, |rest| rest.min(motion))).or(rest)
    }

    /// The same, but for the style's picture in motion.
    fn wake_but_motion(&self) -> Option<f32> {
        if !self.held_replies.is_empty() {
            return Some(0.0);
        }
        let moving = match self.top() {
            Screen::List(l) => l.drum.moving(),
            Screen::Entry(e) => e.moving(),
            Screen::Now | Screen::Clock | Screen::Slider(_) | Screen::Picker(_) | Screen::Game => false,
        };
        // A game draws its own frames; the host looks for them often.
        if matches!(self.top(), Screen::Game) {
            return Some(if self.dirty { 0.0 } else { 0.01 });
        }
        let turning = self.ghost.borrow().is_some() || self.arc_move.get().is_some() || self.stage_move.is_some() || self.came_in < COME_IN_ALL || (self.format_open > 0.0 && self.format_open < 1.0) || (self.volume_rise > 0.0 && self.volume_rise < 1.0) || (self.percent_open > 0.0 && self.percent_open < 1.0) || self.spin.is_some() || self.spin_dim > 0.0 || (self.say_on.0 != 0 && self.say_age < SAY_IN);
        if self.dirty || moving || turning || self.reach_fading() || self.fading.is_some() || self.covers.fading() || self.highlight.is_some() || self.motion_page.left.is_some() || self.boot.is_some() || self.setup.as_ref().is_some_and(|s| s.moving()) {
            return Some(0.0);
        }
        if self.ring_shown() {
            if self.home.turning() {
                return Some(0.0);
            }
            if self.wheel_run.2 < home_ring::SELECT_REST {
                return Some((home_ring::SELECT_REST - self.wheel_run.2).max(0.01));
            }
        }
        if self.slider_waits() {
            return Some((SLIDER_SETTLE - self.wheel_run.2).max(0.01));
        }
        if self.landed < LETTER_PRESS {
            return Some((LETTER_PRESS - self.landed).max(0.01));
        }
        if let Screen::List(list) = self.top() {
            if list.kind == Kind::FmTune && self.fm_dialing && self.wheel_run.2 < fm_radio::DIAL_REST {
                return Some((fm_radio::DIAL_REST - self.wheel_run.2).max(0.01));
            }
            if matches!(list.kind, Kind::StyleGroup(_)) && self.wheel_run.2 < STYLE_REST {
                return Some((STYLE_REST - self.wheel_run.2).max(0.01));
            }
        }
        let mut wake: Option<f32> = None;
        let mut sooner = |t: f32| wake = Some(wake.map_or(t, |w: f32| w.min(t)));
        if self.ring_shown() && !self.dimmed {
            if let Some(due) = self.home.halo_due(&self.ring_view()) {
                sooner(due);
            }
        }
        if self.glinting() {
            sooner(if self.glint_way().is_some() { 1.0 / 30.0 } else { GLINT_EVERY - self.glint_time });
        }
        if self.looking_shown() && !self.dimmed {
            sooner(1.0 / LOOKING_STEPS);
        }
        if let Screen::List(l) = self.top() {
            if l.waiting() && !self.dimmed {
                sooner((crate::drum::WAIT_FROM - l.waited.max(0.0)).max(1.0 / WAIT_STEPS));
            }
        }
        if self.volume_shown > 0.0 {
            sooner(self.volume_shown);
        }
        if let Some(t) = [self.failing.wake(), self.covers.wake()].into_iter().flatten().min_by(f32::total_cmp).filter(|_| !self.dimmed) {
            sooner(t);
        }
        if let Some(t) = self.offer_wake() {
            sooner(t);
        }
        if let Some(t) = self.reach_wake() {
            sooner(t);
        }
        if let Some(t) = self.local_wake() {
            sooner(t);
        }
        if self.menu_can_go() {
            sooner(MENU_PUT_AWAY - self.menu_idle);
        }
        if self.connecting_shown() && self.searching_for < SEARCH_HINT_AFTER && self.wifi.connected.is_some() {
            sooner(SEARCH_HINT_AFTER - self.searching_for);
        }
        if self.connecting_shown() && self.none_for > 0.0 && self.none_for < SEARCH_HINT_AFTER {
            sooner(SEARCH_HINT_AFTER - self.none_for);
        }
        // Timed lyrics are read four times a second while the song plays.
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) && self.timed_lines().is_some() && self.controlled().is_some_and(|z| z.transport.is_playing) {
            sooner(0.25);
        }
        // A message's line drains smoothly.
        if (self.toast_left > 0.0 && (self.toast_timed || self.toast_left > TOAST_SHOWN - TOAST_IN)) || self.toast_leaving.is_some() {
            sooner(0.0);
        }
        if let Some(left) = self.levels_wake() {
            sooner(left.max(0.0));
        }
        if let Some(left) = self.local_lapses_in() {
            sooner(left);
        }
        if matches!(self.top(), Screen::Clock) || matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::AlarmsTimers(_)) && (self.sleep_left.is_some() || !self.sleep_all.is_empty() || self.local_sleep_left().is_some())) {
            sooner(0.25);
        }
        if self.sleep_shown() != (false, false) {
            sooner(self.sleep_read_in.max(0.0));
        }
        let seeking = matches!(self.top(), Screen::Slider(s) if s.slide == Slide::Seek);
        if (self.shows_now() || seeking) && self.controlled().is_some_and(|z| z.transport.is_playing) {
            sooner(1.0 - self.position.fract());
        }
        // A line too long to fit moves smoothly in its turn, and the wait
        // before its turn is slept through.
        if self.shows_now() || matches!(self.top(), Screen::List(l) if l.kind == Kind::Lyrics) {
            if let Some(due) = marquee_due(self.scroll_time.get(), &self.scroll_runs.borrow()) {
                sooner(due);
            }
        }
        if self.bars_shown() && !self.dimmed {
            sooner(bars_due(self.beat_drawn, self.beat));
        }
        if self.glint_shown() {
            sooner((GLINT_WAIT * GLINT_ROUND - self.glint).max(0.0));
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

    /// The speakers a room is made of, and each one's side of a pair
    /// ("L", "R"; empty for a speaker alone): left, then right.
    pub(crate) fn room_sides(&self, uuid: &str) -> Vec<(String, String)> {
        let mut halves: Vec<(String, String)> = self.state.households.iter().flat_map(|h| h.players.iter()).filter(|p| p.zone == uuid).map(|p| (p.uuid.clone(), p.role.clone())).collect();
        halves.sort_by(|a, b| a.1.cmp(&b.1));
        if halves.is_empty() {
            halves.push((uuid.to_owned(), String::new()));
        }
        halves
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

    fn cover_paths(&self, zone: &Zone) -> Vec<String> {
        let t = &zone.transport;
        // The tuner has a cover of the app's own, also while it is only
        // remembered from before the app started.
        if crate::fm::khz_of(&t.track_uri).is_some() || (zone.uuid == LOCAL_UUID && self.local_fm().is_some()) {
            return vec![crate::fm::COVER_PATH.to_owned()];
        }
        let mut paths = Vec::new();
        // The service's own picture first, as CR300's stage asks: the
        // speaker's copy is fetched from the service again on every
        // request, and is slow to come or not there at all.
        if !t.provider_art_uri.is_empty() {
            // The size it is drawn at and the service it is from, so that
            // the backend can ask the service for a larger copy of a cover
            // it names smaller than that.
            let mut path = art_path(&t.provider_art_uri, 256);
            if path.starts_with("/api/art?") {
                path.push_str(&format!("&d={COVER_SIZE}&zone={}", encode(&zone.uuid)));
                if let Some(sid) = t.service_id {
                    path.push_str(&format!("&sid={sid}"));
                }
            }
            paths.push(path);
        }
        if t.album_art_uri.starts_with('/') {
            paths.push(art_path(&format!("http://{}:1400{}", zone.host, t.album_art_uri), 256));
        } else if !t.album_art_uri.is_empty() {
            paths.push(art_path(&t.album_art_uri, 256));
        }
        paths.dedup();
        paths
    }

    /// Ask for the pictures the screen on top needs, and drop the ones
    /// that have gone unused longest.
    fn want_art(&mut self) {
        let mut wanted: Vec<(String, u32)> = Vec::new();
        // Covers, and the pictures of rows, fill a square.
        let mut squares: Vec<(String, u32)> = Vec::new();
        squares.extend(self.ring_art().into_iter().map(|p| (p, COVER_SIZE)));
        // The queue page names the service at its foot, with its logo.
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::Queue) && !self.queue_from().is_empty() {
            wanted.extend(self.controlled().and_then(|z| self.service_logo(z)).map(|p| (p, LOGO_ART)));
        }
        match self.top() {
            Screen::Now => {
                if let Some(zone) = self.controlled() {
                    // Try the service's picture first; the speaker's only
                    // if that one fails, or is slow.
                    squares.extend(self.covers_in_turn(zone).into_iter().map(|p| (p, COVER_SIZE)));
                    wanted.extend(self.service_logo(zone).map(|p| (p, LOGO_ART)));
                }
                wanted.extend(self.rating_pictures());
            }
            // A service's sign-in pages show its logo, large.
            Screen::List(list) if matches!(list.kind, Kind::ServiceLink(..)) => {
                wanted.extend(self.link_logo().map(|p| (p, PREVIEW_ART)));
            }
            Screen::List(list) if matches!(list.kind, Kind::AboutPlayer(_)) => {
                if let Kind::AboutPlayer(uuid) = &list.kind {
                    wanted.extend(self.in_turn(self.player_picture_paths(uuid)).into_iter().map(|p| (p, PLAYER_PICTURE)));
                }
            }
            Screen::List(list) if matches!(list.kind, Kind::RoomSetup(_)) => {
                if let Kind::RoomSetup(room) = &list.kind {
                    for (id, _) in self.room_sides(room) {
                        wanted.extend(self.in_turn(self.player_picture_paths(&id)).into_iter().map(|p| (p, PLAYER_PICTURE)));
                    }
                }
            }
            // Info & Options and the lyrics show a cover at their left.
            Screen::List(list) if matches!(list.kind, Kind::Info | Kind::Lyrics | Kind::NowMenu) => {
                if let Some(logo) = self.controlled().filter(|_| matches!(list.kind, Kind::NowMenu | Kind::Lyrics)).and_then(|z| self.service_logo(z)) {
                    wanted.push((logo, LOGO_ART));
                }
                if list.kind == Kind::NowMenu {
                    wanted.extend(self.rating_pictures());
                }
                if list.info.as_ref().is_some_and(|info| !info.playing) {
                    squares.extend(self.info_picture(list).map(|p| (p, PREVIEW_ART)));
                } else if let Some(zone) = self.controlled() {
                    squares.extend(self.covers_in_turn(zone).into_iter().map(|p| (p, COVER_SIZE)));
                }
            }
            Screen::List(list) => {
                // The one at the left, which is large.
                if let Some(entry) = list.at_left().filter(|e| !e.art.is_empty()) {
                    squares.push((art_path(&entry.art, PREVIEW_ART), PREVIEW_ART));
                }
                for entry in &list.entries[list.drum.visible(list.entries.len())] {
                    let entry = list.pictured(entry);
                    if !entry.art.is_empty() {
                        squares.push((art_path(&entry.art, THUMB_ART), 40));
                    }
                }
            }
            Screen::Entry(_) | Screen::Clock | Screen::Slider(_) | Screen::Picker(_) | Screen::Game => {}
        }
        // Off the network a picture waits, and so it does with no backend to
        // ask, or no speaker found that could have it: it would only fail.
        let reaches = self.reaches() && self.online && !self.connecting();
        self.failing.turn_to(self.page_in_front());
        // The cover that waits for the next one is not on the page's list.
        for id in self.covers.ids() {
            if let Some(slot) = self.art.get_mut(&id) {
                slot.1 = self.frame;
            }
        }
        // (A service's logo keeps its shape, in a row as well.)
        let squares = squares.into_iter().map(|(path, size)| (path.starts_with("/api/art?"), path, size));
        for (square, path, size) in wanted.into_iter().map(|(path, size)| (false, path, size)).chain(squares) {
            let id = Self::art_id(&path);
            if path == crate::fm::COVER_PATH {
                if !self.images.contains(id) {
                    self.images.insert(id, crate::fm::cover());
                    self.dirty = true;
                }
                self.art.insert(id, (Art::Here, self.frame));
                continue;
            }
            match self.art.get_mut(&id) {
                Some(slot) => {
                    slot.1 = self.frame;
                    if slot.0 == Art::Failed && reaches && self.failing.due(id) {
                        self.requests.push(Request::Art { id, path, size, square });
                    }
                }
                None if !reaches => {}
                None => {
                    self.art.insert(id, (Art::Asked, self.frame));
                    self.requests.push(Request::Art { id, path, size, square });
                }
            }
        }
        if self.art.len() > ART_KEPT {
            let mut by_age: Vec<(u64, ImageId)> = self.art.iter().filter(|(_, (state, _))| *state != Art::Asked).map(|(id, (_, used))| (*used, *id)).collect();
            by_age.sort_unstable();
            for (_, id) in by_age.into_iter().take(self.art.len() - ART_KEPT) {
                self.art.remove(&id);
                self.images.remove(id);
                self.failing.forget(id);
            }
        }
    }
}

/// Which account with its service one of the systems' services is.
fn account_of_service(service: &serde_json::Value) -> String {
    service.get("account_id").filter(|v| !v.is_null()).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default()
}

/// What a page opened from an item is a page of: `album` and `playlist` are
/// its songs, with a row for the whole of it.
fn collection(page: &Item) -> &str {
    if page.kind.is_empty() { &page.item_type } else { &page.kind }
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

/// How long the screen may stay lit, in seconds: CR300's lengths, and 0
/// for never going dark.
const DISPLAY_SLEEP: [u32; 14] = [10, 30, 60, 120, 300, 600, 1800, 3600, 7200, 14400, 18000, 28800, 43200, 0];
/// How long it stays lit looking for the speakers, in seconds.
const SEARCH_LIT: u32 = 300;
/// How long Now Playing may stay on, dimmed, once the screen would go
/// dark: not at all (0), for a time, or always.
const KEEP_NOW: [u32; 8] = [0, 300, 600, 1800, 3600, 7200, 14400, ALWAYS];
const ALWAYS: u32 = u32::MAX;
/// How long the music may stop and still count as playing, in seconds: a
/// room can say it has stopped between one song and the next.
const SONG_GAP: f32 = 10.0;
/// One tick of the motor: the length of the stock firmware's key press.
const TICK_MS: u16 = 60;
/// The buzz that says a charger is plugged in.
const PLUGGED_MS: u16 = 180;


/// A transport read as already on a song chosen in the queue, from its
/// start. How it is recorded is not known before the room is on it.
fn show_picked(t: &mut Transport, picked: &Picked) {
    let (item, (sid, service, system)) = (&picked.item, &picked.service);
    t.service_id = (*sid > 0).then_some(*sid);
    if *sid <= 0 || !service.is_empty() {
        t.service_name = service.clone();
    }
    t.service_system = system.clone();
    local_room::clear_format(t);
    // Nothing is known of a book or an episode until the room is on it.
    t.track_kind.clear();
    t.narrator.clear();
    t.book.clear();
    t.title = item.title.clone();
    t.artist = item.artist.clone();
    t.album = item.album.clone();
    t.album_art_uri.clear();
    t.provider_art_uri = item.art.clone();
    t.track_number = picked.number;
    if !item.uri.is_empty() {
        t.track_uri = item.uri.clone();
    }
    if !item.duration.is_empty() {
        t.track_duration = item.duration.clone();
    }
    t.rel_time = "0:00:00".to_owned();
    t.position_age = 0.0;
    t.position_exact = true;
    t.position_waiting = false;
    t.song_before = None;
    t.next_title.clear();
    t.next_artist.clear();
}

/// The lines a service's display type names for a row, past the title,
/// and whether they go on the title's own line (a container whose type
/// has no mode); none where the row names no type the service lists
/// (CR300's linesOf).
fn row_typed_lines(item: &Item, types: &serde_json::Value) -> Option<(String, bool)> {
    let name = if item.display_type.is_empty() { item.item_type.as_str() } else { item.display_type.as_str() };
    let declared = types.get(name)?;
    let mode = declared.get("mode").and_then(|m| m.as_str()).unwrap_or("");
    if !matches!(mode, "" | "LIST" | "EDITORIAL") {
        return None;
    }
    let line = |token: &str| match token {
        "title" => item.title.clone(),
        "artist" => if item.artist.is_empty() { item.author.clone() } else { item.artist.clone() },
        "album" => item.album.clone(),
        "summary" => item.summary.clone(),
        _ => String::new(),
    };
    let lines: Vec<String> = declared.get("lines").and_then(|l| l.as_array()).into_iter().flatten().skip(1).filter_map(|v| v.as_str()).map(line).filter(|s| !s.is_empty()).collect();
    let second = lines.join(" \u{b7} ");
    let inline = !second.is_empty() && item.can_play != Some(true) && mode.is_empty();
    Some((second, inline))
}

/// What the screen should be, left alone for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    Lit,
    /// On, at the lowest brightness.
    Dim,
    Dark,
}

/// A length of time as CR300 writes it on its Display Sleep page.
fn sleep_label(locale: usize, seconds: u32) -> String {
    let t = |key| strings::text(locale, key);
    if seconds == 0 {
        t(Key::NeverWords).to_owned()
    } else if seconds < 60 {
        strings::fill(t(Key::DurSeconds), &[("count", &seconds.to_string())])
    } else if seconds == 60 {
        t(Key::DurMinute).to_owned()
    } else if seconds < 3600 {
        strings::fill(t(Key::LengthMinutes), &[("count", &(seconds / 60).to_string())])
    } else {
        let hours = seconds / 3600;
        strings::fill(t(if hours == 1 { Key::LengthHoursOne } else { Key::LengthHoursOther }), &[("count", &hours.to_string())])
    }
}

/// A row whose number is set on a slider.
/// A sleep timer's time left as CR300 writes it: m:ss, or h:mm:ss from an
/// hour up.
fn sleep_clock(left: i64) -> String {
    let left = left.max(0);
    if left >= 3600 {
        format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
    } else {
        format!("{}:{:02}", left / 60, left % 60)
    }
}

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

/// The list a page is, if CR300 lets it be edited.
fn lib_list(kind: &Kind) -> Option<LibList> {
    match kind {
        Kind::Favorites => Some(LibList::Favorites),
        Kind::Playlists => Some(LibList::Playlists),
        Kind::SavedRadio => Some(LibList::Radio),
        Kind::Browse(id) if id == "FV:2" => Some(LibList::Favorites),
        Kind::Browse(id) if id == "SQ:" => Some(LibList::Playlists),
        Kind::Browse(id) if id == "R:0/0" || id == "R:0/1" => Some(LibList::Radio),
        Kind::Browse(id) if kind.is_playlist() => Some(LibList::Playlist(id.clone())),
        _ => None,
    }
}
