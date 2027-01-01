// SPDX-License-Identifier: AGPL-3.0-only

//! List screens: what each kind of list is, what its rows do, and how one
//! is drawn.

use std::borrow::Cow;

use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::drum::{Cut, Drum, Mark, Row, Thumb, BASELINE_SHIFT};
use crate::image::{Arrival, ImageId, Images};
use crate::model::Item;
use crate::stand_in::StandIn;
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

/// A list CR300 lets be edited.
#[derive(Clone, Debug, PartialEq)]
pub enum LibList {
    Favorites,
    Playlists,
    /// Radio stations or shows kept.
    Radio,
    /// The songs of one playlist, by its id.
    Playlist(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LibDo {
    Rename,
    Delete,
    Remove,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Every room of the group in hand at its own volume.
    Mixer,
    Rooms,
    /// What can be done from Now Playing.
    NowMenu,
    Queue,
    /// What can be done with one queue track.
    QueueRow(u32),
    /// What to do with a row of a list being edited: the page's subject.
    LibRow(LibList),
    /// Asked before a row of a list being edited is deleted.
    LibDelete(LibList),
    Music,
    Favorites,
    Playlists,
    SavedRadio,
    LibraryRoot,
    Browse(String),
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
    /// The colors a speaker's model came in, for one that does not say.
    PlayerColor(String),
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
    /// A service plays here only with a sign-in of the player's own: its
    /// name, the system it was found on, and the account it is for there.
    LocalNeedsLink { service: String, household: String, sid: i64, account: String },
    /// What the speakers said when they refused something, over the page
    /// it was asked from, with an OK that puts it away.
    Said(String),
    /// The player's FM tuner: its stations, or the words asking for the
    /// headphones that are its antenna.
    FmRadio,
    /// The whole FM band, a row to each step of it: the tuner follows
    /// the wheel.
    FmTune,
    /// When the screen goes dark, and when the player sleeps.
    PowerSettings,
    /// How long the screen stays lit, a choice.
    DisplaySleepChoices(bool),
    /// That and `KeepNowChoices` are each chosen apart for a player on its
    /// own and one plugged in (`true`), a row to each on these pages.
    DisplaySleepPair,
    KeepNowPair,
    /// Off, Light or Strong for the tick on each button press.
    HapticsChoices,
    /// How long Now Playing stays on, dimmed, past the time the screen
    /// would go dark.
    KeepNowChoices(bool),
    /// How long after the screen goes dark the player itself sleeps.
    DeviceSleepChoices,
    /// Which of the controller's sounds are made, and how loud.
    SoundsPage,
    /// What every service found for these words.
    SearchAll(String),
    /// The controller's own settings, the advanced ones, and the question
    /// before it turns off (false) or restarts (true).
    Controller,
    ControllerAdvanced,
    /// The Sonos account: what signing in is for, who is signed in, and
    /// signing in or out.
    Account,
    PowerAsk(bool),
    /// What the held power key asks: lock the controller, turn the player
    /// off, or restart it.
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
    /// A system's music library: its settings, its shares, and the
    /// questions and choices they open (by household id).
    Library(String),
    Shares(String),
    ShareHow(String),
    ShareAdded(String),
    ShareRemoveAsk(String, String),
    ScanAsk(String),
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
    /// Alarms & Timers: from Settings (true) it lists the sleep timer of
    /// every room that has one; from Now Playing, the room in hand's.
    AlarmsTimers(bool),
    Scenes,
    SceneMenu(String),
    SceneDelete(String),
    /// Whether to end a scene whose rooms have all gone quiet.
    SceneQuiet,
    /// Info & Options for an item, or for what plays when it has none.
    Info,
    /// The prose behind a service's text row (About this Book).
    InfoText { sid: i64, item: String, kind: String },
    /// The Sonos playlists, to add the item in Info & Options to one.
    PlaylistPick,
    /// How to move local radio: a ZIP code, or a city picked.
    LocationHow,
    /// A level of TuneIn's tree of places (by its id), to pick a city in.
    PickCity(String),
    /// The account's own playlists on a service (by its id), to add the
    /// song in Info & Options to one.
    ServicePlaylists(i64),
    /// An alarm being made or changed, and its pages.
    AlarmEdit,
    AlarmAdvanced,
    AlarmRoom,
    AlarmFrequency,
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
    /// Asks before an album or playlist replaces a queue that was edited.
    QueueEdited,
    Languages,
    TimeZones,
    Sleep,
    Alarms,
    Wifi,
    Updates,
    /// A new version found: install it now or not.
    UpdateOffer,
    /// What the version found changes, a page of words.
    UpdateChanges,
    /// Whether this player is counted in the usage statistics.
    Usage,
    /// Asks the owner that, once.
    UsageAsk,
    /// What the player sends for them, a page of words.
    UsageSent,
    /// The Wi-Fi connection in detail.
    WifiStatus,
    /// What can be done with a saved network: join it, change its
    /// password, forget it.
    NetworkMenu(String),
    /// Asks before forgetting a saved network.
    ForgetNetworkAsk(String),
    /// Bluetooth: on or off, its devices, and a search for more.
    Bluetooth,
    /// Where the player's own sound goes.
    Output,
    /// A paired Bluetooth device, by address.
    BtDevice(String),
    /// Asks before a Bluetooth device is forgotten.
    BtForgetAsk(String),
    /// A pairing's code, to accept or not.
    BtPairAsk,
    /// A service being removed: how it is going.
    ServiceRemoving,
    About,
    /// About Sonora: the logo, the version, the license and where the
    /// source is.
    AboutSonora,
    /// The third-party notices and the app's license, a page of words.
    Licenses,
}

impl Kind {
    /// True for pages that only show facts, with nothing to choose: drawn
    /// as a plain table, with no arc.
    pub fn plain(&self) -> bool {
        matches!(self, Kind::WifiStatus | Kind::AboutPlayer(_))
    }

    /// True for the songs of a Sonos playlist.
    pub fn is_playlist(&self) -> bool {
        matches!(self, Kind::Browse(id) if id.strip_prefix("SQ:").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
    }

    /// True for pages about the player itself, which are of use with no
    /// speaker in reach.
    pub fn of_player(&self) -> bool {
        matches!(
            self,
            Kind::Settings
                | Kind::Controller
                | Kind::ControllerAdvanced
                | Kind::Styles
                | Kind::StyleGroup(_)
                | Kind::SoundsPage
                | Kind::HapticsChoices
                | Kind::Languages
                | Kind::TimeZones
                | Kind::PowerSettings
                | Kind::DisplaySleepPair
                | Kind::DisplaySleepChoices(_)
                | Kind::KeepNowPair
                | Kind::KeepNowChoices(_)
                | Kind::DeviceSleepChoices
                | Kind::PowerAsk(_)
                | Kind::PowerMenu
                | Kind::Wifi
                | Kind::WifiStatus
                | Kind::NetworkMenu(_)
                | Kind::ForgetNetworkAsk(_)
                | Kind::Bluetooth
                | Kind::Output
                | Kind::BtDevice(_)
                | Kind::BtForgetAsk(_)
                | Kind::BtPairAsk
                | Kind::FmRadio
                | Kind::FmTune
                | Kind::LocalRefused(_)
                | Kind::LocalNeedsLink { .. }
                | Kind::Doom
                | Kind::DoomLeave
                | Kind::Updates
                | Kind::UpdateOffer
                | Kind::UpdateChanges
                | Kind::Usage
                | Kind::UsageAsk
                | Kind::UsageSent
                | Kind::About
                | Kind::AboutSonora
                | Kind::Licenses
        )
    }

    /// True for lists whose rows come from the backend.
    pub fn fetched(&self) -> bool {
        matches!(
            self,
            Kind::Queue | Kind::Favorites | Kind::Playlists | Kind::SavedRadio | Kind::Browse(_) | Kind::Service { .. } | Kind::Alarms | Kind::SearchResults { .. } | Kind::PlaylistPick | Kind::ServicePlaylists(_) | Kind::PickCity(_) | Kind::Scenes | Kind::MyServices(_) | Kind::AvailableServices(_)
        ) || matches!(self, Kind::SearchBy(Some(_)))
    }

    /// The music service whose page it is, read as one of its accounts.
    pub fn service(&self) -> Option<i64> {
        match self {
            Kind::Service { sid, .. } | Kind::SearchBy(Some(sid)) | Kind::SearchResults { sid: Some(sid), .. } => Some(*sid),
            _ => None,
        }
    }
}

/// Who has to hear of a press for it to do anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tells {
    /// No speaker: a page opens, or something of the player's own changes.
    Nobody,
    /// The room in hand, which may be the player itself.
    Room,
    /// A speaker, or what the speakers and their services keep.
    Speakers,
}

/// What is asked of this room alone: nothing of a speaker, where it is the
/// player itself.
pub(crate) fn tells_room(uuid: &str) -> Tells {
    if uuid == crate::app::LOCAL_UUID { Tells::Nobody } else { Tells::Speakers }
}

/// A room setting chosen from a list of values.
#[derive(Clone, Debug, PartialEq)]
pub enum RoomField {
    AutoplayRoom,
    SpeechLevel,
    LineInLevel,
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
    /// The place in the song playing in the room in hand, in seconds.
    Seek,
    /// A room's volume, or with `true` its group's.
    Volume(String, bool),
    /// A room's volume, bass or treble in the scene being edited.
    SceneLevel(usize, String, &'static str),
}

impl Slide {
    pub fn tells(&self) -> Tells {
        match self {
            // The last two are of an alarm or a scene not saved yet.
            Slide::SoundVolume | Slide::Brightness | Slide::AlarmVolume | Slide::SceneLevel(..) => Tells::Nobody,
            Slide::Seek => Tells::Room,
            Slide::Volume(uuid, _) => tells_room(uuid),
            Slide::Tone(..) | Slide::Setting(..) | Slide::Eq(..) => Tells::Speakers,
        }
    }
}

/// A row of Info & Options.
#[derive(Clone, Debug, PartialEq)]
pub enum InfoAct {
    AddFavorite,
    RemoveFavorite(String),
    AddMyStation,
    RemoveMyStation(String),
    /// Save the show on air to TuneIn's My Radio Shows.
    AddMyShow,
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
    /// The time, "HH:MM", from the picker.
    Time(String),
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
    DisplaySleepSet(u32, bool),
    HapticsSet(String),
    KeepNowSet(u32, bool),
    DeviceSleepSet(u32),
    /// Go back without doing anything.
    Cancel,
    /// Take control of the group this room leads.
    Room(String),
    Open(Kind, String),
    /// A row of a browse list; the service id if it came from a service.
    Item(Box<Item>, Option<i64>),
    Play(Box<Item>, How),
    /// Play from Here: the album or playlist `page` replaces the queue and
    /// plays from `song`, its `number`th track (from 1). `force` goes ahead
    /// over a queue that was edited.
    PlayFrom { page: Box<Item>, number: usize, song: Box<Item>, force: bool },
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
    /// End the scene whose rooms have all gone quiet (true), or leave it on.
    SceneQuietEnd(bool),
    /// Info & Options for this item, or for what plays.
    OpenInfo(Option<Box<Item>>),
    InfoDo(InfoAct),
    /// Add the Info item to this Sonos playlist (id, title).
    AddToPlaylist(String, String),
    /// Add the Info song to this playlist of the service's (id, title).
    AddToServicePlaylist(String, String),
    /// Name a new playlist, Sonos' or the service's, and add the Info item
    /// to it.
    NewPlaylist,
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
    /// Back to Now Playing from its list.
    ToNow,
    /// Open a service as one of its accounts.
    OpenService { sid: i64, account: String, title: String },
    /// A row of one system's sources in a Music menu that lists every
    /// system's: what it does, with that system's speakers to read through.
    InSystem(String, Box<Action>),
    /// Every room of the group at its own volume, or the room's alone.
    Mixer,
    /// Mute a room, or with `group` its whole group, or unmute it.
    Mute { uuid: String, group: bool, muted: bool },
    /// Press the service's rating button `n` for the song that plays.
    Rate(usize),
    /// A soundbar's Night Sound or Speech Enhancement (its EQ key).
    TvToggle(&'static str),
    /// The queue's Edit row: into edit mode, or out of it.
    QueueEdit,
    /// Edit, or Done, at the foot of a list that can be edited.
    LibEdit,
    /// Rename, delete, remove, or move the row of a list being edited that
    /// the page is about: the list, and what to do.
    LibDo(LibList, LibDo),
    /// Lock the controller.
    Lock,
    /// Ask for a postcode for local radio.
    ChangeLocation,
    /// Make this place of TuneIn's (its id, its name) local radio's.
    SetCity(String, String),
    /// Minutes, or 0 for off.
    Sleep(u32),
    /// Open the picker for a time or a date.
    Pick(crate::picker::PickFor),
    /// Tell a speaker its color: the speaker, and the color's key ('' is
    /// Unknown).
    PlayerColor(String, String),
    /// Choose the sleep timer of this room.
    SleepFor(String),
    Style(usize),
    Locale(usize),
    /// Join the Wi-Fi network of this name.
    Network(String),
    /// Join the saved network of this name.
    JoinNetwork(String),
    /// Type the name of a network that is not in the list.
    OtherNetwork,
    /// Type a new password for the network of this name.
    NetworkPassword(String),
    /// Forget the saved network of this name.
    ForgetNetwork(String),
    /// Bluetooth on or off.
    BtPower,
    /// Look for new Bluetooth devices.
    BtScan,
    /// Pair with the device of this address, found by a search.
    BtPair(String),
    BtConnect(String),
    BtDisconnect(String),
    /// Remove the pairing with this device.
    BtForget(String),
    /// The answer to the pairing question.
    BtConfirm(bool),
    /// The player's sound to the headphone jack.
    OutputJack,
    /// The player's sound to this Bluetooth device.
    OutputBluetooth(String),
    /// Search the band for FM stations.
    FmScan,
    /// Play this frequency, in kHz, on the player itself.
    FmPlay(u32),
    /// On the volume page: take hold of a room's bar (or the group's,
    /// `true`), or let it go.
    HoldVolume(String, bool),
    /// Remove a library folder: its system and id.
    RemoveShare(String, String),
    /// Minutes east of UTC.
    /// A zone of the speakers' table, or with none the speakers' own.
    TimeZone(Option<usize>),
    /// Install the version offered, and watch it on the Updates page.
    UpdateNow,
    /// Count this player in the usage statistics, or not.
    Usage(bool),
    SplitRings,
    /// Sign in to the Sonos account (asks for the email, then the
    /// password), or sign out of it.
    AccountSignIn,
    AccountSignOut,
    InvertWheel,
    /// Between the two frame rates.
    FrameRate,
    BatteryPercent,
    /// Show the frames drawn each second, and a moving style's frame time.
    Debug,
    Alarm(String, bool),
    LineIn(String),
    Host(HostAction),
}

impl Action {
    /// Every action is named here: one that is not known to leave the
    /// speakers alone must not go out while they can't be reached.
    pub fn tells(&self) -> Tells {
        match self {
            Action::SeekTo(_)
            | Action::Play(..)
            | Action::PlayFrom { .. }
            | Action::Jump(_)
            | Action::RemoveTrack(_)
            | Action::ClearQueue
            | Action::MoveTrack(..)
            | Action::StopRoom
            | Action::Shuffle
            | Action::Repeat
            | Action::Crossfade
            | Action::Rate(_)
            | Action::TvToggle(_)
            | Action::Sleep(_)
            | Action::LineIn(_) => Tells::Room,

            Action::SaveQueueOver(..)
            | Action::SceneTry
            | Action::SceneEndTry
            | Action::SceneSave
            | Action::SceneApply(_)
            | Action::SceneEnd(_)
            | Action::SceneRemove(_)
            | Action::PartyMode
            | Action::ToggleMember(_)
            | Action::RoomPatch { .. }
            | Action::PairRooms(..)
            | Action::SeparateRooms(_)
            | Action::PlayerColor(..)
            | Action::StartSpeakerUpdate(..)
            | Action::StartLink
            | Action::RemoveService { .. }
            | Action::TimePatch { .. }
            | Action::LibraryPatch { .. }
            | Action::RemoveShare(..)
            | Action::InfoDo(_)
            | Action::AddToPlaylist(..)
            | Action::AddToServicePlaylist(..)
            | Action::AlarmSave
            | Action::AlarmDelete
            | Action::Alarm(..)
            | Action::StopAlarm(_)
            | Action::SetCity(..)
            | Action::AccountSignOut => Tells::Speakers,

            Action::SceneQuietEnd(end) => if *end { Tells::Speakers } else { Tells::Nobody },
            Action::LibDo(_, what) => match what {
                LibDo::Remove | LibDo::Up | LibDo::Down => Tells::Speakers,
                // A keyboard, or a question, comes first.
                LibDo::Rename | LibDo::Delete => Tells::Nobody,
            },
            Action::Mute { uuid, .. } => tells_room(uuid),
            Action::InSystem(_, action) => action.tells(),

            Action::None
            | Action::LyricsAgree
            | Action::SetSounds(_)
            | Action::ToggleContributing
            | Action::FolderSort(_)
            | Action::SaveQueue
            | Action::SaveQueueNew
            | Action::SceneOpen(_)
            | Action::SceneForm(_)
            | Action::DoomOpen
            | Action::DoomFetch
            | Action::DoomLeave(_)
            | Action::Slide(_)
            | Action::DisplaySleepSet(..)
            | Action::HapticsSet(_)
            | Action::KeepNowSet(..)
            | Action::DeviceSleepSet(_)
            | Action::Cancel
            | Action::Room(_)
            | Action::Open(..)
            | Action::Item(..)
            | Action::Whole
            | Action::RoomType(..)
            | Action::SearchAllServices
            | Action::TypeShare(_)
            | Action::OpenClock
            | Action::OpenInfo(_)
            | Action::NewPlaylist
            | Action::EditAlarm(_)
            | Action::AlarmSet(_)
            | Action::AlarmFrequency
            | Action::AlarmFrequencyDone
            | Action::AlarmDiscard
            | Action::AlarmUseMusic
            | Action::SearchIn { .. }
            | Action::ToNow
            | Action::OpenService { .. }
            | Action::Mixer
            | Action::QueueEdit
            | Action::LibEdit
            | Action::Lock
            | Action::ChangeLocation
            | Action::Pick(_)
            | Action::SleepFor(_)
            | Action::Style(_)
            | Action::Locale(_)
            | Action::Network(_)
            | Action::JoinNetwork(_)
            | Action::OtherNetwork
            | Action::NetworkPassword(_)
            | Action::ForgetNetwork(_)
            | Action::BtPower
            | Action::BtScan
            | Action::BtPair(_)
            | Action::BtConnect(_)
            | Action::BtDisconnect(_)
            | Action::BtForget(_)
            | Action::BtConfirm(_)
            | Action::OutputJack
            | Action::OutputBluetooth(_)
            | Action::FmScan
            | Action::FmPlay(_)
            | Action::HoldVolume(..)
            | Action::TimeZone(_)
            | Action::UpdateNow
            | Action::Usage(_)
            | Action::SplitRings
            | Action::AccountSignIn
            | Action::InvertWheel
            | Action::FrameRate
            | Action::BatteryPercent
            | Action::Debug
            | Action::Host(_) => Tells::Nobody,
        }
    }
}

/// Things only the machine the app runs on can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    PowerOff,
    Restart,
    /// Panel brightness, 1 to 10.
    Brightness(u8),
    /// Look for a newer version of the app.
    CheckUpdate,
    /// Download and install the version that was found.
    InstallUpdate,
    /// Light the screen, as a key press would.
    Wake,
    /// Buzz the player's vibration motor for this many milliseconds, this
    /// hard (a force-feedback rumble magnitude, up to 0xffff).
    Rumble(u16, u16),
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
    /// A backend path for the row's picture, or empty; and how it is cut.
    pub art: String,
    pub cut: Cut,
    pub action: Action,
    pub dim: bool,
    /// A style's chip before the title: its index.
    pub chip: Option<usize>,
    /// A picture drawn here, not fetched, before the title.
    pub picture: Option<ImageId>,
    /// A service's rating icon, drawn as the glyphs are: its picture at
    /// rest, and on the line.
    pub stencil: Option<(ImageId, ImageId)>,
    /// CR300's glyph at the head of the row (`row_glyph`), where it has no
    /// picture.
    pub glyph: Option<usize>,
    /// Nothing at its head, and nothing at the left for it: a row CR300
    /// draws so (a search, More from).
    pub bare: bool,
    /// What stands in for the row's picture. A piece of music and a place in
    /// a source have one (CR300's ItemRow, and its rows of the queue); a row
    /// the app adds to their page (Search, My Radio Stations, Change
    /// Location) has none, as CR300's plain Row has none, and neither has a
    /// service, which has its logo or nothing.
    pub stand: Option<StandIn>,
    /// The glyph is in the accent at rest too (CR300's row that adds).
    pub glyph_lit: bool,
    /// The value is in the accent: a switch that is on.
    pub lit: bool,
    /// The title is in the accent: a row that saves or finishes (CR300's
    /// row-go).
    pub go: bool,
    /// A level from 0 to 1 shown as a bar in the row (a room's volume).
    pub bar: Option<f32>,
    pub held: bool,
    /// A picture at the row's end in place of a value.
    pub trail_picture: Option<ImageId>,
    /// Letters shown in a round tile where a service has no logo.
    pub initials: String,
    /// A line each for the left column, in place of the detail (a scene's
    /// groups).
    pub parts: Vec<String>,
    /// CR300's infinity in place of a value: a scene on until it is ended.
    pub endless: bool,
    /// A line in the accent under the value (a build waiting), with the
    /// Update glyph before it when `note_glyph`.
    pub note: String,
    pub note_glyph: bool,
    /// A heading among the rows, or with no title a hairline, that turns
    /// with them and is never stopped on (CR300's lens head).
    pub head: bool,
    /// The place of a row not read yet, in a list gone to part way down.
    pub hole: bool,
    /// Read before the list was last read again from its start. It is shown
    /// until its page has been read again too.
    pub old: bool,
    /// What the setting does, shown at the left while its row is on the
    /// line (CR300's data-c3-say).
    pub say: String,
    /// The row is there until what is waited for comes, with a ring that
    /// turns at its head (CR300's Busy).
    pub waits: bool,
}

impl Entry {
    pub fn new(title: impl Into<String>, action: Action) -> Entry {
        Entry { title: title.into(), detail: String::new(), value: String::new(), mark: Mark::None, art: String::new(), cut: Cut::Cover, action, dim: false, chip: None, picture: None, stencil: None, glyph: None, bare: false, stand: None, glyph_lit: false, lit: false, go: false, bar: None, held: false, trail_picture: None, initials: String::new(), parts: Vec::new(), endless: false, note: String::new(), note_glyph: false, head: false, hole: false, old: false, say: String::new(), waits: false }
    }

    /// What is waited for, until it comes.
    pub fn waits(words: impl Into<String>) -> Entry {
        Entry { waits: true, ..Entry::new(words, Action::None) }
    }

    /// The place of a row not read yet.
    pub fn hole() -> Entry {
        Entry { hole: true, dim: true, ..Entry::new("", Action::None) }
    }

    /// A heading the wheel passes over; with no words, a hairline.
    pub fn head(title: impl Into<String>) -> Entry {
        Entry { head: true, ..Entry::new(title, Action::None) }
    }

    pub fn opens(title: impl Into<String>, kind: Kind) -> Entry {
        let title = title.into();
        Entry { mark: Mark::Opens, ..Entry::new(title.clone(), Action::Open(kind, title)) }
    }

    /// A row that opens a page but, as in CR300, shows no chevron: one
    /// that asks or changes something rather than going on to a list.
    pub fn opens_plain(title: impl Into<String>, kind: Kind) -> Entry {
        Entry::opens(title, kind).plain()
    }

    /// The row with CR300's glyph of this name at its head, as its lists
    /// draw it.
    pub fn lead(mut self, name: &str) -> Entry {
        self.glyph = crate::row_glyph::find(name, crate::row_glyph::LIST);
        self
    }

    /// The row with CR300's glyph at its head, as the Music menu draws it.
    pub fn menu_lead(mut self, name: &str) -> Entry {
        self.glyph = crate::row_glyph::find(name, crate::row_glyph::MENU);
        self
    }

    /// What the row has where a picture goes; none where it has a glyph, or
    /// letters, or nothing.
    pub fn thumb(&self, images: &Images, art: impl Fn(&str) -> Arrival) -> Option<Thumb> {
        if let Some(id) = self.picture {
            return Some(if images.contains(id) { Thumb::Picture(id) } else { Thumb::Kept });
        }
        if self.art.is_empty() {
            return self.stand.map(Thumb::Stand);
        }
        match (art(&self.art), self.stand) {
            (Arrival::Here(id), Some(_)) if images.is_clear(id) => Some(Thumb::Clear(id)),
            (Arrival::Here(id), _) => Some(Thumb::Picture(id)),
            (Arrival::Coming, Some(stand)) => Some(Thumb::Stand(stand.meanwhile())),
            (Arrival::Coming, None) => Some(Thumb::Kept),
            // Whatever it is a picture of, the record is what CR300 has for
            // one that would not come.
            (Arrival::Failed, Some(_)) => Some(Thumb::Stand(StandIn::Disc)),
            (Arrival::Failed, None) => None,
        }
    }

    /// How what is there is cut.
    pub fn cut(&self) -> Cut {
        if self.picture.is_some() { Cut::Whole } else { self.cut }
    }

    /// The row with its service's logo, if that has one.
    pub fn logo(mut self, art: String) -> Entry {
        (self.art, self.cut) = (art, Cut::Logo);
        self
    }

    /// The row with what stands in for the picture it lacks.
    pub fn stand(mut self, stand: StandIn) -> Entry {
        self.stand = Some(stand);
        self
    }

    /// A song on its album's page: its number there at its head, and its
    /// name alone (CR300's ItemRow with a number).
    pub fn numbered(mut self, number: usize, title: String) -> Entry {
        (self.title, self.detail) = (title, String::new());
        self.art.clear();
        self.glyph = None;
        self.stand(StandIn::Number(number))
    }

    /// The row with nothing at its head.
    pub fn bare(mut self) -> Entry {
        self.bare = true;
        self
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

    /// What the setting does, said at the left while the row is chosen.
    pub fn say(mut self, words: &str) -> Entry {
        self.say = words.to_owned();
        self
    }

    /// Drawn dim: a note, not a choice.
    pub fn dim(mut self) -> Entry {
        self.dim = true;
        self
    }

    /// One of several choices, chosen or not: only the chosen one is
    /// marked.
    pub fn check(self, on: bool) -> Entry {
        self.mark(if on { Mark::Checked } else { Mark::Unchecked })
    }

    /// A row of a list where several are ticked: a tick box at its head.
    pub fn tick(self, on: bool) -> Entry {
        self.mark(if on { Mark::Ticked } else { Mark::Unticked })
    }

    /// A switch's value, in the accent while it is on.
    pub fn lit(mut self, on: bool) -> Entry {
        self.lit = on;
        self
    }

    /// A row that saves or finishes, its title in the accent.
    pub fn go(mut self) -> Entry {
        self.go = true;
        self
    }

    /// A row that adds something: CR300's glyph, always in the accent.
    pub fn adds(mut self, glyph: &str) -> Entry {
        self = self.lead(glyph);
        self.glyph_lit = true;
        self
    }

    /// No chevron, though the row opens a page (CR300 marks only rows that
    /// go on to another list).
    pub fn plain(mut self) -> Entry {
        if self.mark == Mark::Opens {
            self.mark = Mark::None;
        }
        self
    }
}

/// The size of the words on a page of nothing but words. Where they share
/// the page with a sign-in's code or its service's logo, they are set
/// smaller, down to the second, if that shows all of them at once.
const WORDS: f32 = 17.0;
const WORDS_SMALL: f32 = 13.0;

/// A page of words set in lines, each with the space from the one before it
/// to it and whether it is a heading; and the size they are set at.
#[derive(Default)]
struct Words {
    of: u64,
    size: f32,
    lines: Vec<(String, f32, bool)>,
}

impl Words {
    /// `words` in lines no wider than `width`, as large as they can be and
    /// still end within `room`, or at `WORDS` with no `room` to keep to.
    fn set(of: u64, words: &str, fonts: &mut Fonts, width: f32, room: Option<f32>) -> Words {
        let mut size = WORDS;
        loop {
            let line = (size * 1.3).round();
            let text = TextStyle { size, weight: 400, color: crate::color::Color::WHITE };
            let bold = TextStyle { weight: 700, ..text };
            let mut lines: Vec<(String, f32, bool)> = Vec::new();
            for para in words.split('\n').filter(|p| !p.trim().is_empty()) {
                let (para, heading) = para.trim().strip_prefix(HEADING_MARK).map_or((para.trim(), false), |words| (words, true));
                let above = line + if heading { size } else { (size * 0.53).round() };
                for (n, words) in fonts.wrap(para, if heading { bold } else { text }, width, usize::MAX).into_iter().enumerate() {
                    let gap = if lines.is_empty() { Words::first(size) } else if n == 0 { above } else { line };
                    lines.push((words, gap, heading));
                }
            }
            let tall: f32 = lines.iter().map(|l| l.1).sum();
            if room.is_none_or(|room| tall <= room) || size <= WORDS_SMALL {
                return Words { of, size, lines };
            }
            size -= 0.5;
        }
    }

    /// From the top of the page to the first line on it.
    fn first(size: f32) -> f32 {
        size + 3.0
    }
}

/// The words in the column at a list's left, `column` wide, over a screen
/// `h` high, all pages alike: CR300's place and size for them. Words too
/// long for that start higher, then are set smaller, until all of them
/// fit. `under` keeps them clear of a picture that tall at the column's
/// top. Returns where the next line would go.
#[allow(clippy::too_many_arguments)]
pub fn draw_side_words(list: &mut DrawList, fonts: &mut Fonts, color: Color, words: &str, column: f32, under: f32, h: f32) -> f32 {
    const PLACE: f32 = 122.0 * 0.8;
    const LEADING: f32 = 1.36;
    let highest = STATUS_H + HEADING_H + 4.0 + under;
    let paras: Vec<&str> = words.split('\n').map(str::trim).filter(|p| !p.is_empty()).collect();
    let mut size = 14.5 * crate::view::SIDE_TEXT;
    let (lines, tall, text) = loop {
        let text = TextStyle { size, weight: 400, color };
        // Each line, and whether it starts a paragraph after the first.
        let mut lines: Vec<(String, bool)> = Vec::new();
        for para in &paras {
            for (n, line) in fonts.wrap(para, text, column - 21.0 - 10.0, 40).into_iter().enumerate() {
                lines.push((line, n == 0 && !lines.is_empty()));
            }
        }
        let gaps = lines.iter().filter(|l| l.1).count() as f32 * 0.5;
        let tall = (lines.len() as f32 + gaps) * size * LEADING;
        if highest + tall <= h - 4.0 || size <= 11.5 {
            break (lines, tall, text);
        }
        size -= 0.5;
    };
    let mut y = PLACE.max(highest).min(h - 4.0 - tall).max(highest) + size;
    for (line, new) in &lines {
        if *new {
            y += size * LEADING * 0.5;
        }
        if y > h - 4.0 {
            break;
        }
        fonts.draw(list, line, 21.0, y, text);
        y += size * LEADING;
    }
    y
}

/// Where the wheel goes as a page's rows are made again: on the row it was
/// on, wherever that is now. Where that row is gone, or only said that
/// something was waited for, it goes as far below the nearest row above that
/// is still there.
fn place_again(was: &[Entry], at: usize, now: &[Entry]) -> Option<usize> {
    (0..=at).find_map(|below| {
        let row = was.get(at - below).filter(|e| !e.head && !e.waits)?;
        let same = |e: &Entry| !e.head && e.action == row.action && (row.action != Action::None || e.title == row.title);
        let places = now.iter().enumerate().filter(|(_, e)| same(e)).map(|(i, _)| i);
        Some(places.min_by_key(|i| i.abs_diff(at - below))? + below)
    })
}

/// Before a line of a page of words that is a heading, drawn bold.
pub const HEADING_MARK: char = '\u{2}';

pub struct ListScreen {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    /// On a music service's page, the account it is read as.
    pub account: String,
    pub entries: Vec<Entry>,
    pub drum: Drum,
    /// A fetch is out and nothing is shown yet.
    pub loading: bool,
    /// Where the next page starts, if there is one.
    pub next: Option<usize>,
    pub fetching: bool,
    /// What it lists has changed since it was asked for.
    pub stale: bool,
    /// Where the page last asked for starts.
    pub reading: usize,
    /// Rows of the list's own, before those of what it lists: Search, or
    /// All Songs.
    pub heads: usize,
    /// How much further down a row is here than in what the list was read
    /// from, for the rows of its own and the shelves laid out in it.
    pub shift: usize,
    /// Its own title, while it is being edited and its heading says so.
    pub plain: Option<String>,
    pub total: usize,
    /// Shown in place of rows when the list could not be read, or beside
    /// the ones it has all the same.
    pub message: String,
    /// The message says what went wrong.
    pub failed: bool,
    /// How long what is waited for has been, in seconds; less than nothing
    /// before the first of them.
    pub waited: f32,
    /// The item an item menu is about.
    pub subject: Option<Box<Item>>,
    /// On a page of choices, the row they are for, as `for_choices` made it.
    pub opener: Option<Box<Entry>>,
    /// What a page of Info & Options is about, and what has been heard of it.
    pub info: Option<Box<crate::info::Info>>,
    /// On a page of words alone: the first line shown, and from the last
    /// drawing, how many lines there are and how many fit.
    pub scroll: usize,
    pub lines: std::cell::Cell<(usize, usize)>,
    /// The words last drawn, broken into lines, by what they were and how
    /// wide: a long page is not broken again for every frame.
    wrapped: std::cell::RefCell<Words>,
    /// How far down the page's words begin, below a picture drawn over
    /// them (a service's logo on its sign-in pages).
    pub prose_drop: std::cell::Cell<f32>,
    /// How many of the drawing's commands are its heading's, which come
    /// first.
    pub heading: std::cell::Cell<usize>,
    /// Where among them its rows are, with the arc they hang on.
    pub rows: std::cell::Cell<(usize, usize)>,
    /// What `letter_starts` found, until more of the list is here.
    pub(crate) starts: std::cell::OnceCell<Vec<(char, usize)>>,
    /// Where each letter starts, as the backend gave it.
    pub letters: Vec<(char, usize)>,
    /// The letter last gone to, if its rows had not been read then, until the
    /// wheel leaves it.
    pub sought: Option<char>,
    /// The row at the list's foot (Edit, Save Queue) the wheel was on as the
    /// list was read again, until that is back or the wheel is turned.
    pub foot: Option<Action>,
}

pub const STATUS_H: f32 = 28.0;
pub const HEADING_H: f32 = 34.0;

impl ListScreen {
    pub fn new(id: u64, kind: Kind, title: String) -> ListScreen {
        ListScreen {
            id,
            kind,
            title,
            account: String::new(),
            entries: Vec::new(),
            drum: Drum::new(0),
            loading: false,
            next: None,
            fetching: false,
            stale: false,
            reading: 0,
            heads: 0,
            shift: 0,
            plain: None,
            total: 0,
            message: String::new(),
            failed: false,
            waited: -1.0,
            subject: None,
            opener: None,
            info: None,
            scroll: 0,
            lines: std::cell::Cell::new((0, 0)),
            wrapped: Default::default(),
            prose_drop: std::cell::Cell::new(0.0),
            heading: std::cell::Cell::new(0),
            rows: std::cell::Cell::new((0, 0)),
            letters: Vec::new(),
            starts: Default::default(),
            sought: None,
            foot: None,
        }
    }

    /// What the left of the page shows: the row on the line, or the one that
    /// choices are for, whichever of them the wheel is on. A song with its
    /// number at its head has its album's cover there.
    pub fn at_left(&self) -> Option<Cow<'_, Entry>> {
        if let Some(opener) = self.opener.as_deref() {
            return Some(Cow::Borrowed(opener));
        }
        let row = self.focused().filter(|e| !e.head && !e.hole && !e.waits)?;
        Some(match self.subject.as_deref() {
            Some(album) if matches!(row.stand, Some(StandIn::Number(_))) => {
                Cow::Owned(Entry { art: album.art.clone(), ..Entry::new(row.title.clone(), Action::None).stand(StandIn::Disc) })
            }
            _ => self.pictured(row),
        })
    }

    /// A row with the picture it has on this page. A song that can't be played
    /// has CR300's sign in place of one, but not while its playlist is being
    /// edited, where it can be taken out like any other (EditRows).
    pub fn pictured<'a>(&self, row: &'a Entry) -> Cow<'a, Entry> {
        match self.edited(row) {
            Some(song) if matches!(row.stand, Some(StandIn::Barred(_))) => Cow::Owned(Entry { art: song.art.clone(), ..row.clone().stand(StandIn::of(song)) }),
            _ => Cow::Borrowed(row),
        }
    }

    /// What the left goes on showing while the choices for the row on the line
    /// are in front (CR300's openerRow). Its name is their heading, and is not
    /// said again; who a numbered song is by, or a whole album, is said only
    /// there.
    pub fn for_choices(&self) -> Option<Box<Entry>> {
        let row = self.focused()?;
        let under = match (&row.action, row.stand) {
            (Action::Item(song, _), Some(StandIn::Number(_))) => song.artist.as_str(),
            (Action::Whole, _) => self.subject.as_deref()?.artist.as_str(),
            _ => self.says(row).1,
        };
        let detail = under.to_owned();
        Some(Box::new(Entry { title: String::new(), detail, ..self.at_left()?.into_owned() }))
    }

    /// The song of a row, in a playlist that is being edited.
    fn edited<'a>(&self, row: &'a Entry) -> Option<&'a Item> {
        match &row.action {
            Action::Item(song, _) if self.plain.is_some() && self.kind.is_playlist() => Some(song),
            _ => None,
        }
    }

    /// What a row says: its title, and what is under it. That is the artist
    /// alone for a song of a playlist being edited (CR300's EditRows).
    pub fn says<'a>(&self, row: &'a Entry) -> (&'a str, &'a str) {
        self.edited(row).map_or((&row.title, &row.detail), |song| (&song.title, &song.artist))
    }

    /// Which of what is listed the wheel is on, and how many there are.
    pub fn count(&self) -> String {
        if self.total == 0 {
            return String::new();
        }
        format!("{} / {}", (self.drum.focus() + 1).saturating_sub(self.heads).clamp(1, self.total), self.total)
    }

    /// The rows of what is listed, each with its place on the page: without
    /// the list's own rows before them, and Edit after them.
    pub fn listed(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate().skip(self.heads).filter(|(_, e)| !e.head && e.action != Action::LibEdit)
    }

    /// Which of what is listed an item is, counting from one. It is the one
    /// the wheel is on, if that will do: a playlist may have a song twice.
    pub fn number_of(&self, same: impl Fn(&Item) -> bool) -> Option<usize> {
        let is = |e: &Entry| matches!(&e.action, Action::Item(item, _) if same(item));
        let row = if self.focused().is_some_and(is) { self.drum.focus() } else { self.entries.iter().position(is)? };
        Some(self.entries[..=row].iter().filter(|e| e.hole || matches!(e.action, Action::Item(..))).count())
    }

    /// Whether the page has a row that says something is waited for.
    pub fn waiting(&self) -> bool {
        (self.loading && self.entries.is_empty()) || self.has_own(|e| e.waits)
    }

    /// Whether the page has settings that say what they do.
    pub fn explains(&self) -> bool {
        self.has_own(|e| !e.say.is_empty())
    }

    /// Whether the page has such a row, of a kind that only pages made by the
    /// app have. One read from the backend has none, and is not looked
    /// through: it may have thousands of rows, and this is asked at each
    /// frame.
    fn has_own(&self, such: impl Fn(&Entry) -> bool) -> bool {
        !self.kind.fetched() && self.entries.iter().any(such)
    }

    /// Where each letter starts: the backend's places, or the rows'. A list
    /// may have thousands of rows, and this is asked at each detent of a
    /// spin, so it is worked out once for what has come of the list: whatever
    /// changes the rows lets go of `starts`.
    pub fn letter_starts(&self) -> &[(char, usize)] {
        let starts = self.starts.get_or_init(|| self.find_starts());
        debug_assert_eq!(*starts, self.find_starts(), "the rows have changed since the letters were looked for");
        starts
    }

    fn find_starts(&self) -> Vec<(char, usize)> {
        let given: Vec<(char, usize)> = self.letters.iter().map(|(letter, at)| (*letter, at + self.heads)).collect();
        let rows: Vec<(usize, &str)> = if given.is_empty() {
            self.listed().filter(|(_, e)| !e.hole).map(|(i, e)| (i, e.title.as_str())).collect()
        } else {
            Vec::new()
        };
        crate::letters::starts(&given, &rows)
    }

    /// The letter gone to, while its rows are still being read.
    pub fn awaited(&self) -> Option<char> {
        self.sought.filter(|_| self.focused().is_some_and(|e| e.hole))
    }

    /// The page the wheel wants read next, `page` rows long: the rows not
    /// read, or old, nearest the focus within `ahead` rows, or past the end.
    pub fn want_page(&self, page: usize, ahead: usize) -> Option<usize> {
        if self.fetching {
            return None;
        }
        let len = self.entries.len();
        // For a row at the foot, it is read to its end.
        let f = if self.foot.is_some() { len.saturating_sub(1) } else { self.drum.focus() };
        let lo = f.saturating_sub(ahead);
        let hi = (f + ahead).min(len);
        let near = (lo..hi).filter(|i| self.entries[*i].hole || self.entries[*i].old).min_by_key(|i| i.abs_diff(f));
        if let Some(i) = near {
            // An old row's own page.
            if self.entries[i].old {
                return Some(i.saturating_sub(self.shift) / page * page);
            }
            // The run of rows not read that it is in.
            let (mut a, mut b) = (i, i + 1);
            while a > 0 && self.entries[a - 1].hole {
                a -= 1;
            }
            while b < len && self.entries[b].hole {
                b += 1;
            }
            // Read from the end nearer the wheel: the run's top when the
            // wheel comes down into it, the page ending at its foot when it
            // comes up.
            let from_foot = f >= b || (f >= a && b - f <= f - a);
            let row = if from_foot { a.max(b.saturating_sub(page)) } else { a };
            return Some(row.saturating_sub(self.heads));
        }
        self.next.filter(|_| f + ahead >= len)
    }

    pub fn focused(&self) -> Option<&Entry> {
        self.entries.get(self.drum.focus()).filter(|e| !e.head)
    }

    /// Replace the rows, keeping the focus on the same row number.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.starts.take();
        self.entries = entries;
        self.drum.clamp(self.entries.len());
        self.off_heads(1);
    }

    /// Note which row at the foot the wheel is on, before the rows are
    /// replaced by those read again from the list's start. The foot is not
    /// among these: `to_foot` puts the wheel back on it.
    pub fn leave_foot(&mut self) {
        let foot = |e: &&Entry| matches!(e.action, Action::LibEdit | Action::QueueEdit | Action::SaveQueue | Action::Open(Kind::ConfirmClear, _));
        if let Some(row) = self.focused().filter(foot) {
            self.foot = Some(row.action.clone());
        }
    }

    /// Go to a row at the foot, or to the last there is until the list has
    /// been read that far.
    pub fn go_to_foot(&mut self, foot: Action) {
        self.jump(self.entries.len().saturating_sub(1));
        self.foot = Some(foot);
        self.to_foot();
    }

    /// Put the wheel back on the row at the foot it was on, if that is there
    /// again.
    pub fn to_foot(&mut self) {
        if let Some(foot) = self.foot.take() {
            self.put_on(&foot);
            self.foot = Some(foot).filter(|foot| self.focused().is_none_or(|e| e.action != *foot));
        }
    }

    /// Replace the rows by the same page's, made again as what they show has
    /// changed. The wheel stays on its row, wherever that is now, so that a
    /// press is never for a row that has just come under it.
    pub fn renew(&mut self, entries: Vec<Entry>) {
        let at = self.drum.focus();
        if let Some(now) = place_again(&self.entries, at, &entries) {
            self.drum.shift(now as i32 - at as i32);
        }
        self.set_entries(entries);
    }

    /// Take a row out. The wheel stays on its row, or as far down the page
    /// where that is the one.
    pub fn take_row(&mut self, row: usize) -> Entry {
        self.starts.take();
        let taken = self.entries.remove(row);
        self.total = self.total.saturating_sub(1);
        if row < self.drum.focus() {
            self.drum.shift(-1);
        }
        self.drum.clamp(self.entries.len());
        self.off_heads(1);
        taken
    }

    /// Put a row in. The wheel stays on its row.
    pub fn put_row(&mut self, row: usize, entry: Entry) {
        self.starts.take();
        self.entries.insert(row, entry);
        self.total += 1;
        if row <= self.drum.focus() {
            self.drum.shift(1);
        }
        self.drum.clamp(self.entries.len());
    }

    /// Put a row in another place. The wheel stays on its row, wherever that
    /// is then.
    pub fn move_row(&mut self, from: usize, to: usize) {
        self.starts.take();
        let row = self.entries.remove(from);
        self.entries.insert(to, row);
        let at = self.drum.focus();
        let now = match at {
            _ if at == from => to,
            _ if from < at && at <= to => at - 1,
            _ if to <= at && at < from => at + 1,
            _ => at,
        };
        self.drum.shift(now as i32 - at as i32);
    }

    /// Put the wheel on the row that does this, if there is one.
    pub fn put_on(&mut self, action: &Action) {
        if let Some(at) = self.entries.iter().position(|e| e.action == *action).filter(|at| *at != self.drum.focus()) {
            self.jump(at);
        }
    }

    /// Turn the wheel's way by `steps` rows, passing over headings.
    /// Returns true if the focus moved.
    pub fn turn(&mut self, steps: i32) -> bool {
        let before = self.drum.focus();
        let len = self.entries.len();
        (self.sought, self.foot) = (None, None);
        self.drum.turn(steps, len);
        self.off_heads(if steps < 0 { -1 } else { 1 });
        self.drum.focus() != before
    }

    /// Put the focus on a row, the turn shown, off any heading.
    pub fn glide(&mut self, at: usize) {
        let len = self.entries.len();
        (self.sought, self.foot) = (None, None);
        self.drum.glide(at, len);
        self.off_heads(1);
    }

    /// Put the focus on a row at once, off any heading.
    pub fn jump(&mut self, at: usize) {
        // Before its rows arrive a list may be put where they will be.
        (self.sought, self.foot) = (None, None);
        self.drum.jump(at);
        self.off_heads(1);
    }

    /// A heading is never the focus: on one, move on the way given, or
    /// back the other way at the end of the list.
    fn off_heads(&mut self, way: i32) {
        let len = self.entries.len();
        let is_head = |i: usize, e: &[Entry]| e.get(i).is_some_and(|e| e.head);
        if !is_head(self.drum.focus(), &self.entries) {
            return;
        }
        for way in [way, -way] {
            let mut at = self.drum.focus() as i64;
            while at >= 0 && (at as usize) < len && is_head(at as usize, &self.entries) {
                at += way as i64;
            }
            if at >= 0 && (at as usize) < len {
                let len = self.entries.len();
                self.drum.glide(at as usize, len);
                return;
            }
        }
    }

    /// Draw the list. With `prose`, the words are a paragraph at the left
    /// and the arc with its choices stands at the right.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, images: &Images, art: impl Fn(&str) -> Arrival, w: f32, h: f32, loading_text: &str, prose: &str) {
        self.draw_from(list, fonts, style, images, art, 0.0, w, h, loading_text, prose);
    }

    /// Draw the list with its rows starting `left` pixels in, the rest of
    /// the screen left for something beside them. `art` says how far the
    /// picture a row names has come.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_from(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, images: &Images, art: impl Fn(&str) -> Arrival, left: f32, w: f32, h: f32, loading_text: &str, prose: &str) {
        let mut top = STATUS_H;
        let from = list.cmds.len();
        if self.kind != Kind::Rooms {
            let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
            let aside = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(0.72) };
            let count = self.count();
            let count_w = if count.is_empty() { 0.0 } else { fonts.draw_right(list, &count, w - 16.0, top + 22.0, aside) + 12.0 };
            let title = fonts.fit(&self.title, heading, w - 30.0 - count_w);
            fonts.draw(list, &title, 14.0, top + HEADING_H / 2.0 + 19.0 * BASELINE_SHIFT, heading);
            top += HEADING_H;
        }
        self.heading.set(list.cmds.len() - from);
        self.rows.set((list.cmds.len(), list.cmds.len()));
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
        // A page of words alone has the screen's width; one with choices
        // keeps the right for their arc, and its words are the column's.
        if !prose.is_empty() && !(self.entries.is_empty() && !self.loading) {
            let color = if self.failed && !self.message.is_empty() { style.error() } else { style.ink.alpha(style.dim) };
            draw_side_words(list, fonts, color, prose, left, self.prose_drop.get(), h);
        } else if !prose.is_empty() {
            let column = w;
            let drop = self.prose_drop.get();
            // Each line with the space above it; the page scrolls a line
            // at a time from `scroll`.
            let of = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                (prose, column.to_bits(), drop.to_bits()).hash(&mut hasher);
                hasher.finish()
            };
            let mut set = self.wrapped.borrow_mut();
            if set.of != of || set.lines.is_empty() {
                let shared = drop > 0.0 || column < crate::view::screen_w();
                *set = Words::set(of, prose, fonts, column - 34.0, shared.then_some(h - 8.0 - top - drop));
            }
            let text = TextStyle { size: set.size, weight: 400, color: style.ink.alpha(0.86) };
            let bold = TextStyle { weight: 700, color: style.ink, ..text };
            let lines = &set.lines;
            let first = self.scroll.min(lines.len().saturating_sub(1));
            let mut baseline = top + drop;
            let mut fit = 0;
            for (line, gap, heading) in &lines[first.min(lines.len())..] {
                let next = baseline + if fit == 0 { Words::first(set.size) } else { *gap };
                if next > h - 8.0 {
                    break;
                }
                baseline = next;
                fonts.draw(list, line, 18.0, baseline, if *heading { bold } else { text });
                fit += 1;
            }
            self.lines.set((lines.len(), fit));
            if lines.len() > fit {
                // How far down the page is, as a thin bar at the right.
                let track = h - top - 16.0;
                let bar = (track * fit as f32 / lines.len() as f32).max(16.0);
                let at = (track - bar) * first as f32 / (lines.len() - fit).max(1) as f32;
                list.fill(Rect::new(w - 8.0, top + 8.0 + at, 3.0, bar), 1.5, style.ink.alpha(0.25));
            }
            area = Rect::new(column, top, w - column, h - top);
        }

        let rows = list.cmds.len();
        // A page that is waited for has one row, which says so.
        let wait = Entry::waits(loading_text);
        let entries = if self.loading && self.entries.is_empty() && self.message.is_empty() { std::slice::from_ref(&wait) } else { &self.entries };
        let row = |i: usize| {
            let e = &entries[i];
            let pictured = self.pictured(e);
            let thumb = pictured.thumb(images, &art);
            // What stands at a row's head where it has no picture, or one
            // that would not come.
            let bare = thumb.is_none();
            let (title, detail) = self.says(e);
            Row {
                title,
                detail,
                // A row with a value shows the value alone; Now Playing's
                // rows and the Music menu's show no chevron (CR300).
                mark: if e.mark == Mark::Opens && (!e.value.is_empty() || matches!(self.kind, Kind::NowMenu | Kind::Music)) { Mark::None } else { e.mark },
                value: &e.value,
                thumb,
                cut: pictured.cut(),
                glyph: e.glyph.filter(|_| bare),
                stencil: e.stencil,
                glyph_lit: e.glyph_lit,
                lit: e.lit,
                go: e.go,
                bar: e.bar,
                held: e.held,
                trail_picture: e.trail_picture,
                initials: if bare { &e.initials } else { "" },
                endless: e.endless,
                note: &e.note,
                note_glyph: e.note_glyph,
                // Any song can be taken out, or moved.
                dim: e.dim && self.edited(e).is_none(),
                chip: e.chip,
                head: e.head,
                carry: self.kind == Kind::Lyrics,
                waited: e.waits.then_some(self.waited),
            }
        };
        if entries.is_empty() {
            let color = if self.failed { style.error() } else { style.ink.alpha(style.dim) };
            crate::drum::draw_words(list, fonts, style, area, &self.message, color);
        } else {
            self.drum.draw(list, fonts, style, area, entries.len(), row);
        }
        self.rows.set((rows, list.cmds.len()));
    }
}
