// SPDX-License-Identifier: AGPL-3.0-only

//! List screens: what each kind of list is, what its rows do, and how one
//! is drawn.

use crate::draw::{DrawList, Rect};
use crate::drum::{Drum, Mark, Row, BASELINE_SHIFT};
use crate::image::{ImageId, Images};
use crate::model::Item;
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Rooms,
    /// What can be done from Now Playing.
    NowMenu,
    Queue,
    /// What can be done with one queue track.
    QueueRow(u32),
    Music,
    Favorites,
    Playlists,
    SavedRadio,
    LibraryRoot,
    Browse(String),
    Services,
    Service { sid: i64, item: String },
    /// How to play one item.
    ItemMenu,
    LineIn,
    Grouping,
    Settings,
    /// The four kinds of style.
    Styles,
    /// One kind's styles: dark, light, dark in motion, light in motion.
    StyleGroup(u8),
    /// The words of what plays.
    Lyrics,
    /// Sonora's scenes, what can be done with one, and the question
    /// before one is deleted.
    /// The rooms whose settings can be opened: every room, or those of
    /// the group in hand.
    RoomList(bool),
    /// One room's settings, its sound, and the pages they open.
    RoomSetup(String),
    RoomEq(String),
    RoomChoice(String, RoomField),
    RoomNames(String),
    RoomIcons(String),
    RoomPair(String),
    RoomPairAsk(String, String),
    RoomSeparateAsk(String),
    RoomResetAsk(String),
    /// The question before a speaker update: a system's every speaker, or
    /// one (household, player uuid).
    SpeakerUpdateAsk(String, String),
    /// Manage Music Sources: the systems to choose from, then a system's
    /// services (by household id), and what can be done with one (by
    /// service id and account).
    SourceSystems,
    /// How a library folder's songs are ordered, a choice.
    FolderSorts,
    /// Saving the queue: under a new name or over a playlist; the
    /// playlists; the question before one is saved over (its id, title).
    SaveQueueHow,
    SaveQueueOver,
    SaveQueueAsk(String, String),
    /// The scene editor, and its pages for a group (by its place): the
    /// system, the rooms, their tone (a room's by its id), the music and
    /// where it comes from, shuffle and repeat, start delay, play duration.
    SceneEdit,
    SceneSystem(usize),
    SceneRooms(usize),
    SceneTones(usize),
    SceneTone(usize, String),
    SceneMusicKind(usize),
    SceneMusic(usize),
    SceneSource(usize),
    SceneMode(usize),
    SceneDelay(usize),
    SceneSleep(usize),
    /// Doom: the data file asked for, or the game not on this player.
    Doom,
    /// Whether to leave the game.
    DoomLeave,
    /// The player itself cannot do what was asked: why.
    LocalRefused(String),
    /// How long the screen stays lit, a choice.
    DisplaySleepChoices,
    /// How long Now Playing waits before it dims.
    NowDimChoices,
    /// How long Now Playing stays dimmed before the screen sleeps.
    NowDimSleepChoices,
    /// Which of the controller's sounds are made, and how loud.
    SoundsPage,
    /// What every service found for these words.
    SearchAll(String),
    /// The controller's own settings, the advanced ones, and the question
    /// before it turns off (false) or restarts (true).
    Controller,
    ControllerAdvanced,
    PowerAsk(bool),
    /// What the held power key asks: turn the player off, or restart it.
    PowerMenu,
    /// What the app is, and what one speaker says of itself (its uuid).
    AboutPlayer(String),
    /// A system's date and time (by household id), and its choices: the
    /// zone, the formats, and a date or time set by hand (year, month).
    TimeSystems,
    SysTime(String),
    SysZones(String),
    SysDateFormat(String),
    SysTimeFormat(String),
    SysHour(String),
    SysMinute(String, u32),
    SysYear(String),
    SysMonth(String, i64),
    SysDay(String, i64, u32),
    /// A system's music library: its settings, its shares, and the
    /// questions and choices they open (by household id).
    Library(String),
    Shares(String),
    ShareHow(String),
    ShareAdded(String),
    ShareRemoveAsk(String, String),
    ScanAsk(String),
    IndexTimes(String),
    Compilations(String),
    Sources(String),
    ServicesMenu(String),
    MyServices(String),
    AvailableServices(String),
    ServiceMenu(String, i64, String),
    ServiceRemove(String, i64, String),
    /// Adding a service, or signing one in again (household, service,
    /// account, again).
    ServiceLink(String, i64, String, bool),
    /// The clock, the sleep timer and the alarms, in one place.
    AlarmsTimers,
    Scenes,
    SceneMenu(String),
    SceneDelete(String),
    /// Info & Options for an item, or for what plays when it has none.
    Info,
    /// The prose behind a service's text row (About this Book).
    InfoText { sid: i64, item: String, kind: String },
    /// The Sonos playlists, to add the item in Info & Options to one.
    PlaylistPick,
    /// An alarm being made or changed, and its pages.
    AlarmEdit,
    AlarmAdvanced,
    AlarmRoom,
    AlarmFrequency,
    AlarmHour,
    AlarmMinute,
    AlarmLength,
    AlarmMusic,
    AlarmUseMusic,
    AlarmDelete,
    AlarmLeave,
    /// What to search a source by; `None` is the music library.
    SearchBy(Option<i64>),
    /// What a search found.
    SearchResults { sid: Option<i64>, category: String, term: String },
    /// Asks before the queue is emptied.
    ConfirmClear,
    /// Asks before the last room is unticked, which stops the music.
    ConfirmStop,
    Languages,
    TimeZones,
    Sleep,
    Alarms,
    Wifi,
    Updates,
    /// A new version found: install it now or not.
    UpdateOffer,
    /// What a system update does, before the owner chooses it.
    SystemUpdateAsk,
    /// The Wi-Fi connection in detail.
    WifiStatus,
    /// Asks before handing the player to its other app.
    OtherApp,
    About,
}

impl Kind {
    /// True for pages that only show facts, with nothing to choose: drawn
    /// as a plain table, with no arc.
    pub fn plain(&self) -> bool {
        matches!(self, Kind::WifiStatus | Kind::AboutPlayer(_))
    }

    /// True for lists whose rows come from the backend.
    pub fn fetched(&self) -> bool {
        matches!(
            self,
            Kind::Queue | Kind::Favorites | Kind::Playlists | Kind::SavedRadio | Kind::Browse(_) | Kind::Services | Kind::Service { .. } | Kind::Alarms | Kind::SearchResults { .. } | Kind::PlaylistPick | Kind::Scenes | Kind::MyServices(_) | Kind::AvailableServices(_)
        ) || matches!(self, Kind::SearchBy(Some(_)))
    }
}

/// A room setting chosen from a list of values.
#[derive(Clone, Debug, PartialEq)]
pub enum RoomField {
    AutoplayRoom,
    SpeechLevel,
    /// One of the speakers' own levels or choices, by the speakers' name.
    Eq(&'static str),
}

/// A change to the scene being edited; a group by its place, a room by
/// its id.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneChange {
    Name,
    System(usize, String),
    ToggleRoom(usize, String),
    KeepLevels(usize),
    /// "keep", "favorite", "playlist", "tv", "line_in" or "silence".
    PlayKind(usize, String),
    /// The music chosen, by its place in the list offered.
    PlayItem(usize, usize),
    Source(usize, String),
    /// A play mode, or empty to leave it as it is.
    Mode(usize, String),
    /// Minutes, or 0 for none.
    Delay(usize, i64),
    Sleep(usize, i64),
    Loudness(usize, String),
    NightMode(usize, String),
    Speech(usize, String),
    RemoveGroup(usize),
    AddGroup,
    PauseOthers,
}

/// A number set on a slider, and where it goes once kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    /// The controller's sounds, 1 to 10.
    SoundVolume,
    /// The screen, 1 to 10.
    Brightness,
    /// A room's bass, treble or balance (the backend's field).
    Tone(String, &'static str),
    /// A number among a room's settings (line_in_level, autoplay_volume).
    Setting(String, &'static str),
    /// One of a room's EQ levels, by the speakers' name.
    Eq(String, &'static str),
    /// The alarm being edited.
    AlarmVolume,
    /// A room's volume, bass or treble in the scene being edited.
    SceneLevel(usize, String, &'static str),
}

/// A row of Info & Options.
#[derive(Clone, Debug, PartialEq)]
pub enum InfoAct {
    AddFavorite,
    RemoveFavorite(String),
    AddMyStation,
    RemoveMyStation(String),
    StartRadio,
    /// A service's own favorite row: add or remove, and its label.
    ServiceFavorite(bool, String),
    /// A service's own action: its URL, and what to say after.
    Link { url: String, success: String, failure: String },
}

/// One change to the alarm being edited.
#[derive(Clone, Debug, PartialEq)]
pub enum AlarmChange {
    Enabled,
    Linked,
    Shuffle,
    /// Whether the clock comes up here when the alarm sounds.
    ShowClock,
    Room(String),
    /// On the frequency page's copy.
    Day(u8),
    Once,
    Hour(u32),
    Minute(u32),
    Volume(i32),
    /// None is no limit.
    Length(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Now,
    Next,
    AtEnd,
    Replace,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    /// Agree to lyrics being looked up.
    LyricsAgree,
    /// Take the song to a moment, in seconds.
    SeekTo(f32),
    /// Make these of the controller's sounds ("on", "keyboard", "off").
    SetSounds(String),
    /// Show the library's Contributing Artists, or not.
    ToggleContributing,
    /// Order a library folder's songs so ("songName", "songNumber", "fileName").
    FolderSort(String),
    /// Type a new name for the queue saved as a playlist.
    SaveQueueNew,
    /// Save the queue over this playlist (its id, its title).
    SaveQueueOver(String, String),
    /// Open the scene editor on a scene (by id), or on a new one.
    SceneOpen(Option<String>),
    /// Change the scene being edited.
    SceneForm(SceneChange),
    /// Try the scene being edited, end the try, save it.
    SceneTry,
    SceneEndTry,
    SceneSave,
    /// Open Doom.
    DoomOpen,
    /// Have the backend fetch Doom's data file.
    DoomFetch,
    /// The leave question answered: leave, or play on.
    DoomLeave(bool),
    /// Set a number with the wheel on a slider of its own.
    Slide(Slide),
    /// Put the screen to sleep after this many seconds.
    DisplaySleepSet(u32),
    NowDimSet(u32),
    NowDimSleepSet(u32),
    /// Go back without doing anything.
    Cancel,
    /// Take control of the group this room leads.
    Room(String),
    Open(Kind, String),
    /// A row of a browse list; the service id if it came from a service.
    Item(Box<Item>, Option<i64>),
    Play(Box<Item>, How),
    Jump(u32),
    RemoveTrack(u32),
    ClearQueue,
    /// Every room of the household into this group.
    PartyMode,
    /// The whole album or playlist the page shows: its ways to play.
    Whole,
    /// Move queue row n to before row m.
    MoveTrack(u32, u32),
    /// Set a scene, end one that is on (by its key), or delete one.
    SceneApply(String),
    /// Change a room's settings (`settings`) or its tone (`tone`), with
    /// this body; `back` closes the page it was chosen from.
    RoomPatch { uuid: String, verb: &'static str, body: String, back: bool },
    /// Type a new name for the room, or for its line-in.
    RoomType(String, bool),
    PairRooms(String, String),
    SeparateRooms(String),
    /// Start a speaker update: a system's, or one speaker's.
    StartSpeakerUpdate(String, String),
    /// Ask the service for a sign-in link, or remove an account (from
    /// Sonora, from the system).
    StartLink,
    /// Type words to search every service with.
    SearchAllServices,
    /// Change a system's time settings with this body (its fields after
    /// the zone), then close this many pages.
    TimePatch { household: String, body: String, back: u8 },
    /// Change the music library's settings with this body (its fields
    /// after the zone); `back` closes the page it was chosen from.
    LibraryPatch { household: String, body: String, back: u8 },
    /// Type the location of a new share.
    TypeShare(String),
    RemoveService { household: String, sid: i64, account: String, sonora: bool, sonos: bool },
    /// Show the clock across the screen.
    OpenClock,
    SceneEnd(String),
    SceneRemove(String),
    /// Info & Options for this item, or for what plays.
    OpenInfo(Option<Box<Item>>),
    InfoDo(InfoAct),
    /// Add the Info item to this Sonos playlist (id, title).
    AddToPlaylist(String, String),
    /// Open an alarm to change it, or a new one.
    EditAlarm(Option<String>),
    AlarmSet(AlarmChange),
    /// Open the frequency page on a copy of the days.
    AlarmFrequency,
    AlarmFrequencyDone,
    AlarmSave,
    AlarmDelete,
    AlarmDiscard,
    /// The music asked about becomes the alarm's.
    AlarmUseMusic,
    /// Type the words to search this source's category for.
    SearchIn { sid: Option<i64>, category: String, label: String },
    /// Ask for a name and save the queue as a playlist.
    SaveQueue,
    /// Stop the music in the room in hand.
    StopRoom,
    /// Stop or pause the alarm sounding in this room.
    StopAlarm(String),
    ToggleMember(String),
    Shuffle,
    Repeat,
    Crossfade,
    Mute,
    PauseAll,
    /// Minutes, or 0 for off.
    Sleep(u32),
    Style(usize),
    Locale(usize),
    /// Join the Wi-Fi network at this place in the host's list.
    Network(usize),
    /// Minutes east of UTC.
    /// A zone of the speakers' table, or with none the speakers' own.
    TimeZone(Option<usize>),
    HomeRing(bool),
    /// Install the version offered, and watch it on the Updates page.
    UpdateNow,
    /// Install the system release offered, and watch it there too.
    SystemUpdateNow,
    SplitRings,
    InvertWheel,
    /// Show the frame rate.
    Debug,
    Alarm(String, bool),
    LineIn(String),
    Host(HostAction),
}

/// Things only the machine the app runs on can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    PowerOff,
    Restart,
    /// Panel brightness, 1 to 10.
    Brightness(u8),
    /// Seconds without input before the screen goes dark.
    DisplaySleep(u32),
    /// Look for a newer version of the app.
    CheckUpdate,
    /// Download and install the version that was found.
    InstallUpdate,
    /// Download the system release this version bundles, and restart into
    /// the system's installer.
    InstallSystem,
    /// Make the player's other app the one that runs, and stop.
    SwitchApp,
    /// Light the screen, as a key press would.
    Wake,
    /// Start the Doom program, and stop it.
    DoomStart,
    DoomStop,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub detail: String,
    pub value: String,
    pub mark: Mark,
    /// A backend path for the row's picture, or empty.
    pub art: String,
    pub action: Action,
    pub dim: bool,
    /// A style's chip before the title: its index.
    pub chip: Option<usize>,
    /// A picture drawn here, not fetched, before the title.
    pub picture: Option<ImageId>,
}

impl Entry {
    pub fn new(title: impl Into<String>, action: Action) -> Entry {
        Entry { title: title.into(), detail: String::new(), value: String::new(), mark: Mark::None, art: String::new(), action, dim: false, chip: None, picture: None }
    }

    pub fn opens(title: impl Into<String>, kind: Kind) -> Entry {
        let title = title.into();
        Entry { mark: Mark::Opens, ..Entry::new(title.clone(), Action::Open(kind, title)) }
    }

    /// The same row, doing something else when pressed.
    pub fn with(mut self, action: Action) -> Entry {
        self.action = action;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Entry {
        self.detail = detail.into();
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Entry {
        self.value = value.into();
        self
    }

    pub fn mark(mut self, mark: Mark) -> Entry {
        self.mark = mark;
        self
    }

    /// Drawn dim: a note, not a choice.
    pub fn dim(mut self) -> Entry {
        self.dim = true;
        self
    }

    pub fn check(self, on: bool) -> Entry {
        self.mark(if on { Mark::Checked } else { Mark::Unchecked })
    }
}

pub struct ListScreen {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub entries: Vec<Entry>,
    pub drum: Drum,
    /// A fetch is out and nothing is shown yet.
    pub loading: bool,
    /// Where the next page starts, if there is one.
    pub next: Option<usize>,
    pub fetching: bool,
    pub total: usize,
    /// Shown in place of rows when the list could not be read.
    pub message: String,
    /// The item an item menu is about.
    pub subject: Option<Box<Item>>,
    /// Thumbnails are drawn (and their places kept) on this list.
    pub thumbs: bool,
    /// On a page of words alone: the first line shown, and from the last
    /// drawing, how many lines there are and how many fit.
    pub scroll: usize,
    pub lines: std::cell::Cell<(usize, usize)>,
}

pub const STATUS_H: f32 = 28.0;
pub const HEADING_H: f32 = 34.0;

impl ListScreen {
    pub fn new(id: u64, kind: Kind, title: String) -> ListScreen {
        let thumbs = matches!(kind, Kind::Queue | Kind::Favorites | Kind::Playlists | Kind::SavedRadio | Kind::Browse(_) | Kind::Service { .. } | Kind::SearchResults { .. });
        ListScreen {
            id,
            kind,
            title,
            entries: Vec::new(),
            drum: Drum::new(0),
            loading: false,
            next: None,
            fetching: false,
            total: 0,
            message: String::new(),
            subject: None,
            thumbs,
            scroll: 0,
            lines: std::cell::Cell::new((0, 0)),
        }
    }

    pub fn focused(&self) -> Option<&Entry> {
        self.entries.get(self.drum.focus())
    }

    /// Replace the rows, keeping the focus on the same row number.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        self.drum.clamp(self.entries.len());
    }

    /// Draw the list. With `prose`, the words are a paragraph at the left
    /// and the arc with its choices stands at the right.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, images: &Images, art_id: impl Fn(&str) -> ImageId, w: f32, h: f32, loading_text: &str, prose: &str) {
        self.draw_from(list, fonts, style, images, art_id, 0.0, w, h, loading_text, prose);
    }

    /// Draw the list with its rows starting `left` pixels in, the rest of
    /// the screen left for something beside them.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_from(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, images: &Images, art_id: impl Fn(&str) -> ImageId, left: f32, w: f32, h: f32, loading_text: &str, prose: &str) {
        let mut top = STATUS_H;
        if self.kind != Kind::Rooms {
            let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
            let aside = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(0.72) };
            let count = if self.total > 0 { format!("{} / {}", (self.drum.focus() + 1).min(self.total), self.total) } else { String::new() };
            let count_w = if count.is_empty() { 0.0 } else { fonts.draw_right(list, &count, w - 16.0, top + 22.0, aside) + 12.0 };
            let title = fonts.fit(&self.title, heading, w - 30.0 - count_w);
            fonts.draw(list, &title, 14.0, top + HEADING_H / 2.0 + 19.0 * BASELINE_SHIFT, heading);
            top += HEADING_H;
        }
        if self.kind.plain() {
            // Facts, a row each: the name dim at the left, the value at the right.
            let name = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.6) };
            let value = TextStyle { size: 15.0, weight: 400, color: style.ink };
            let mut baseline = top + 22.0;
            let x = left + 20.0;
            for e in &self.entries {
                if baseline > h - 8.0 {
                    break;
                }
                let name_w = fonts.draw(list, &e.detail, x, baseline, name) + 16.0;
                let shown = fonts.fit(&e.title, value, w - 20.0 - x - name_w);
                fonts.draw_right(list, &shown, w - 20.0, baseline, value);
                list.fill(Rect::new(x, baseline + 11.0, w - 20.0 - x, 1.0), 0.0, style.ink.alpha(0.08));
                baseline += 32.0;
            }
            return;
        }
        let mut area = Rect::new(left, top, w - left, h - top);
        if !prose.is_empty() {
            // A page of words alone has the screen's width; one with
            // choices keeps the right for their arc.
            let alone = self.entries.is_empty() && !self.loading;
            let column = if alone { w } else { (w * 0.6).round() };
            let text = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.86) };
            // Each line with the space above it; alone, the page scrolls
            // a line at a time from `scroll`.
            let mut lines: Vec<(String, f32)> = Vec::new();
            for para in prose.split('\n').filter(|p| !p.trim().is_empty()) {
                for (n, line) in fonts.wrap(para.trim(), text, column - 34.0, 40).into_iter().enumerate() {
                    lines.push((line, if n == 0 && !lines.is_empty() { 24.0 } else { 17.0 }));
                }
            }
            let first = if alone { self.scroll.min(lines.len().saturating_sub(1)) } else { 0 };
            let mut baseline = top + 12.0 - 17.0;
            let mut fit = 0;
            for (line, gap) in &lines[first.min(lines.len())..] {
                let next = baseline + if fit == 0 { 17.0 } else { *gap };
                if next > h - 8.0 {
                    break;
                }
                baseline = next;
                fonts.draw(list, line, 18.0, baseline, text);
                fit += 1;
            }
            self.lines.set((lines.len(), fit));
            if alone && lines.len() > fit {
                // How far down the page is, as a thin bar at the right.
                let track = h - top - 16.0;
                let bar = (track * fit as f32 / lines.len() as f32).max(16.0);
                let at = (track - bar) * first as f32 / (lines.len() - fit).max(1) as f32;
                list.fill(Rect::new(w - 8.0, top + 8.0 + at, 3.0, bar), 1.5, style.ink.alpha(0.25));
            }
            area = Rect::new(column, top, w - column, h - top);
        }

        let rows: Vec<Row> = self
            .entries
            .iter()
            .map(|e| Row {
                title: &e.title,
                detail: &e.detail,
                mark: e.mark,
                value: &e.value,
                thumb: match e.picture {
                    Some(id) => Some(Some(id).filter(|id| images.contains(*id))),
                    None => (self.thumbs).then(|| if e.art.is_empty() { None } else { Some(art_id(&e.art)).filter(|id| images.contains(*id)) }),
                },
                dim: e.dim,
                chip: e.chip,
            })
            .collect();
        self.drum.draw(list, fonts, style, area, &rows);

        let note = if !self.message.is_empty() {
            &self.message
        } else if self.loading && self.entries.is_empty() {
            loading_text
        } else {
            ""
        };
        if !note.is_empty() {
            let text = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(0.72) };
            let lines = fonts.wrap(note, text, w - 120.0, 4);
            let mut baseline = area.y + area.h / 2.0 - (lines.len() as f32 - 1.0) * 10.0 + 5.0;
            for line in lines {
                fonts.draw(list, &line, 60.0, baseline, text);
                baseline += 20.0;
            }
        }
    }
}
