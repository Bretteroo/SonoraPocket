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

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::*;

mod cut_off;
mod plays;
#[cfg(test)]
mod presses;
mod program;
mod turns;

use program::{Ahead, Program};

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
/// The most turns of a list the backend takes at once.
const TURNS_MOST: usize = 4000;
/// This many tracks in a row that the host can make nothing of, and the room
/// goes on to no other.
const FAILURES_MOST: usize = 10;
/// This many empty answers in a row and the stream is taken to name nothing.
const TITLE_MISSES: u8 = 3;
/// What stands for the address of something remembered from before the app
/// started: nothing is fetched by it, and Play asks for the source again.
const REMEMBERED: &str = "x-sonora-pocket:remembered";
/// The longest list kept with the settings. A longer one is remembered by
/// its source and the track it was at, and read again when it is played.
const REMEMBERED_MOST: usize = 200;
/// A stream with no length paused this many seconds is not taken up where
/// it was: the station has let the connection go by then, so it is asked
/// for again, as a speaker starts radio again.
const LIVE_PAUSE: i64 = 10;
/// What goes on from where it was does so only this many seconds in or more.
const BACK_TO: f32 = 2.0;
/// How long after the app went a start still takes up what was playing:
/// longer than any restart, and short of a player put down and picked up
/// hours later, which should not start playing by itself.
const RESUME_FOR: i64 = 10 * 60;
/// Within a list, Previous goes to the track before only in a track's
/// first seconds; after them it goes back to this one's start.
const PREVIOUS_WITHIN: f32 = 3.0;

/// What the host is told to do with the player's own output.
#[derive(Clone, Debug, PartialEq)]
pub enum LocalOut {
    /// Fetch this and play it from the start: a backend path, or a URL.
    Play(String),
    /// The same, for the track after one that ended by itself: what is
    /// left of that one is kept, to fade under this one or play out before it.
    Follow(String),
    /// Fetch this as well, and go on to it by itself where what plays ends,
    /// with nothing between the two (`App::local_went_on`). `None`: go on to
    /// nothing.
    Ready(Option<String>),
    Pause,
    Resume,
    Stop,
    /// Move within the track held to this many seconds in, playing or
    /// paused as it was.
    SeekTo(f32),
    /// The level, 0.0 to 1.0, muting included.
    Gain(f32),
    /// Whether the end of what plays overlaps the next track's start: the
    /// setting, where there is a track of the list to go to.
    Crossfade(bool),
    /// Play the player's FM tuner at this frequency, in kHz, switching it
    /// on first. `Pause` and `Stop` end it; there is no `Resume` for it.
    Tune(u32),
    /// Look for the next station up the band, or down, and say where the
    /// tuner stopped (`App::fm_tuned`).
    Seek(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// An answer that names something to play.
    Stream,
    /// The song after the one playing (`Local::ahead`).
    Ahead,
    /// A list begun by "Add to Queue", and where the room is in it.
    Begun,
    /// An edit's answer: the list as it now is.
    List,
    /// A rating's answer.
    Rate,
    /// The list saved as a playlist.
    Saved,
    /// What a stream says is on now.
    Title,
    /// What a service says of its station, for the picture of it.
    Station,
    /// What the audio is, read from the stream's opening.
    Format,
    /// A session made again for the list the room holds.
    Rebuilt,
    /// The track at random a shuffled list opens on (`Local::opening`).
    Opening,
    /// A track put into the list to be played there (`Local::placing`).
    Placed,
    /// Something the backend is only told.
    Told,
}

/// Something asked of the session. The backend forgets its sessions when
/// it starts again, and a quiet one after some hours, so a step that fails
/// is taken once more on a session made for it.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// Play the list's track at this place, from 0: one picked by hand,
    /// which plays or is said not to.
    Jump(usize),
    /// Play the first of the tracks at these places that can be played here.
    Turns(Vec<usize>),
    /// A station's next track.
    Next,
    /// An edit of the list: the body it is posted with.
    Edit(String),
    /// The list saved as a playlist of this name: a new one, or over the one
    /// with this id.
    Save(String, String),
}

impl Step {
    /// It says what the room plays next.
    fn goes(&self) -> bool {
        matches!(self, Step::Jump(_) | Step::Turns(_) | Step::Next)
    }
}

/// A step out now, and what there is to know of it once it is answered.
#[derive(Clone, Debug)]
struct Asked {
    step: Step,
    why: Onward,
    /// It has failed once, on a session the backend no longer had.
    again: bool,
}

/// A track as it is kept with the settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalRow {
    uri: String,
    title: String,
    artist: String,
    album: String,
    art: String,
    sid: i64,
    /// Whose it is, where the service has more than one account.
    sn: String,
    duration: String,
    /// The speaker it was browsed through.
    from_zone: String,
}

impl LocalRow {
    fn of(item: &Item) -> LocalRow {
        LocalRow { uri: item.uri.clone(), title: item.title.clone(), artist: item.artist.clone(), album: item.album.clone(), art: item.art.clone(), sid: item.service_id.unwrap_or(0), sn: item.sn.clone(), duration: item.duration.clone(), from_zone: item.from_zone.clone() }
    }

    fn item(&self, place: usize) -> Item {
        Item { id: format!("BQ:{place}"), kind: "track".to_owned(), uri: self.uri.clone(), title: self.title.clone(), artist: self.artist.clone(), album: self.album.clone(), art: self.art.clone(), service_id: (self.sid > 0).then_some(self.sid), sn: self.sn.clone(), duration: self.duration.clone(), from_zone: self.from_zone.clone(), ..Item::default() }
    }
}

/// What the room last played, kept with the settings so that the app
/// starting again shows it, paused. No address of the audio is kept: those
/// do not last, and Play asks for the source again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalMemory {
    /// The speaker the source was browsed through.
    home: String,
    /// The source asked for, and its name.
    uri: String,
    name: String,
    /// What Now Playing showed: `uri` is the service's id for the track.
    now: LocalRow,
    duration: String,
    service: String,
    source: String,
    /// The list, where it is no longer than `REMEMBERED_MOST`.
    rows: Vec<LocalRow>,
    /// There was a list, kept here or not.
    listed: bool,
    index: Option<usize>,
    station: bool,
    mode: String,
    /// What played was a track of the list; read from `index` where a
    /// memory from before says nothing.
    in_list: Option<bool>,
    /// The source the list came from, where a station or a lone track
    /// played beside it.
    list_uri: String,
    list_name: String,
    /// The speaker the list was browsed through, where that was another.
    list_home: String,
    /// A station's picture, and until when the station keeps the place of its
    /// song, in UTC seconds, where it does so for a time only.
    station_art: String,
    until: Option<i64>,
    /// The room was playing when the app went: taken up again if it
    /// starts soon enough.
    resume: Option<LocalResume>,
}

/// Where the room was when the app went while it played (Sonora's
/// browserRecall resume record).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalResume {
    /// When, in UTC seconds.
    at: i64,
    /// Seconds into the track.
    position: f32,
    /// The song of a station that has a say in them (`Program`), by its name
    /// there and the station's session, and how much of it was in the pieces
    /// before this one.
    session: String,
    item: String,
    offset: f32,
    /// Another station's song, put back in place of the one the station serves
    /// when it starts again: its address and what it showed.
    url: String,
    title: String,
    artist: String,
    album: String,
    art: String,
    duration: String,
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
    /// What the service states about the audio: its type, and a station's
    /// bitrate. The format tags show these until the stream is read.
    mime: String,
    bitrate: serde_json::Value,
}

/// A track of a list that can't be played here, and why.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Unplayed {
    title: String,
    reason: String,
    service: String,
}

/// Why the room goes on to another track.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Onward {
    /// The last seconds of the one before are still to be heard, and this
    /// one begins under them (crossfade).
    Ending,
    /// The one before came to its end.
    Ended,
    /// It would not play.
    Failed,
    /// A key was pressed. With nothing to come, what plays goes on.
    Pressed,
    /// Not another, but the station's song that the room has: by a new
    /// address, after a pause longer than the station allows, or once the app
    /// has started again.
    Anew,
    Resumed,
    Back,
}

/// How the host comes to what the room is given to play.
#[derive(Clone, Copy, PartialEq)]
enum Begin {
    /// At once.
    Now,
    /// Once what is left of the track before has been heard.
    After,
    /// It has gone on to it by itself.
    Already,
}

/// What the room has been asked to play and is waiting for: a song of its
/// list, a station's next, or something new. There is one at most, as the
/// last press counts (`Local::want`; Sonora's `coming`).
#[derive(Debug, Default)]
struct Awaited {
    /// The room shows that it is on its way to it. A station's next song and
    /// something new leave it as it was until they are here.
    shown: bool,
    /// Pause has been pressed since, so it comes in paused.
    paused: bool,
    /// What played before it has come to its end since.
    over: bool,
    /// Nobody pressed for it: it is to begin under the last seconds of the
    /// song playing (`Onward::Ending`). Nothing is said of it, and a press
    /// counts from that song.
    early: bool,
    /// It is what the room had, asked for anew because its address no longer
    /// answered: it goes on from where it was.
    anew: bool,
    /// Nobody pressed for it: it comes after what was heard, or is that once
    /// more. Refused, it is asked for a second time before that is believed
    /// (`refused`).
    follows: bool,
    refused: bool,
    /// The station's song that was paused is to go on, once its service has
    /// said from where.
    resumes: bool,
    /// It is a station's next song, and why that is wanted. How many more of
    /// them have been pressed for since, and the last answer that had one.
    next: Option<Onward>,
    more: usize,
    best: Option<Answer>,
}

impl Awaited {
    /// Why it came to nothing. A service that plays a song and then refuses it
    /// a new address does not refuse this device, whatever else is wrong.
    fn reason(&self, answer: &Answer) -> String {
        if self.anew && answer.reason == "service-refused" { String::new() } else { answer.reason.clone() }
    }
}

/// What `/api/stream` and the session's calls answer.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    url: String,
    reason: String,
    service: String,
    /// The name of a track of the list that is refused.
    title: String,
    /// The tracks of the list gone past on the way to this one.
    passed: Vec<Unplayed>,
    /// The service the track is from, by its number.
    sid: Option<i64>,
    /// Whose account the track is, where the service has more than one.
    account: String,
    session: String,
    host: String,
    /// A station's playlist: every address in it, the one to play first.
    urls: Vec<String>,
    track: Option<Track>,
    #[serde(deserialize_with = "listed")]
    queue: Option<Vec<Item>>,
    index: Option<i64>,
    /// An edit's answer: whether the track playing is still in the list.
    playing: Option<bool>,
    /// A rating the service answered by skipping on.
    skip: bool,
    /// What a station's service says of this song of it, where to begin in it,
    /// and that it is to wait for a press.
    program: Option<Program>,
    from: f32,
    hold: bool,
}

/// A list as the backend sends it. Each row names its service as `sid`,
/// which a browse row does not; it is kept, as the list is given back by it
/// when a session has to be made again.
fn listed<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Vec<Item>>, D::Error> {
    let rows = Option::<Vec<serde_json::Value>>::deserialize(from)?;
    Ok(rows.map(|rows| {
        rows.into_iter()
            .map(|row| {
                let sid = row.get("sid").and_then(|s| s.as_i64()).filter(|s| *s > 0);
                let mut item: Item = serde_json::from_value(row).unwrap_or_default();
                item.service_id = item.service_id.or(sid);
                item
            })
            .collect()
    }))
}

/// The room's own state.
#[derive(Default)]
pub(crate) struct Local {
    /// The speaker what plays was browsed through, whose household's
    /// login fetches it.
    home: String,
    /// The list's session, which its edits, jumps and Save name.
    session: String,
    /// The album or playlist playing, or the list "Add to Queue" began.
    /// A station or a lone track plays beside it and leaves it as it was.
    queue: Vec<Item>,
    /// Where in `queue` the room is, from 0; none while what plays is not
    /// a track of it.
    index: Option<usize>,
    /// The track playing has been taken out of the list, and this is the
    /// place of the one that had its turn after it.
    after: Option<usize>,
    /// The track playing, where `queue` doesn't have it: it has been taken
    /// out, or the list was too long to be kept.
    apart: Option<Item>,
    /// What plays is a track of the list.
    in_list: bool,
    /// The source the list came from, asked again at one of its tracks
    /// where the backend no longer holds it; empty for a list begun by
    /// "Add to Queue".
    list_from: Item,
    /// The speaker the list was browsed through. What plays beside it may
    /// be from the other system.
    list_home: String,
    /// The one a song was browsed through that is being added to the list.
    adding: String,
    /// A station: the next track is asked of its own session.
    station: bool,
    radio_session: String,
    /// What its service says of the song playing, where it has a say, and
    /// whether the song came because Next was pressed.
    program: Option<Program>,
    skipped: bool,
    /// How much of the song was in the pieces of it before this one.
    offset: f32,
    /// The song after it, asked for shortly before its end.
    ahead: Option<Ahead>,
    /// What the service is told of the listening.
    plays: plays::Plays,
    /// What was asked for, for the titles a station has no track for.
    asked: Item,
    /// The rest of a station's playlist: each played in turn when the one
    /// before ends or fails (a pre-roll, then the stream).
    rest: Vec<String>,
    /// The length its service states for what plays, in seconds, or none, and
    /// the one that the host finds.
    stated: f32,
    measured: f32,
    /// Seconds into what the host has, as last reported.
    position: f32,
    /// The host has said that what plays is over, and has the last seconds
    /// of it still to play.
    ending: bool,
    /// The services that have refused a track of what plays, each told of
    /// once.
    refusing: HashSet<String>,
    /// Tracks in a row the host could make nothing of.
    failures: usize,
    /// A shuffled list's first answer, held while a track at random is
    /// asked for in its place: the question, the answer, and the source.
    opening: Option<(u64, Answer, Item, String)>,
    /// A track to play within the list, while the list takes it: the
    /// question, the track, the speaker, whether it goes at the end, and
    /// the list's length before.
    placing: Option<(u64, Item, String, bool, usize)>,
    /// What to take up once the household is known, after a start, and
    /// then while its answer is awaited.
    resume: Option<LocalResume>,
    resuming: Option<LocalResume>,
    /// A station's song put back in place of the one its station served
    /// at a start (`LocalResume`) is what plays.
    retaken: bool,
    /// The service and its id for the track playing, for its ratings, and
    /// whose account it is where the service has more than one.
    sid: i64,
    item_id: String,
    account: String,
    /// The name a save of the list is under way with.
    saving: String,
    url: String,
    playing: bool,
    /// The host has the audio: a pause can be taken up where it was. Not
    /// so once it has ended or failed, or when it is only remembered.
    held: bool,
    /// When it was paused, in the app's UTC seconds.
    paused_at: Option<i64>,
    /// Until when the station of a song that is only remembered keeps its
    /// place, where it does so for a time only.
    until: Option<i64>,
    /// What the room showed of a station's song, whose place the station has
    /// let go of in a long pause: the station alone is what it shows instead
    /// (`local_lapses`).
    lapsed: Option<Box<model::Transport>>,
    /// The host has lost it, and it keeps its place: Play asks for it anew and
    /// goes on from `position`.
    lost: bool,
    /// How the host is getting on with it.
    host: cut_off::Host,
    /// What was cut off and is waited for, and for how many seconds the room
    /// has waited.
    cut: Option<cut_off::Cut>,
    waited: f32,
    /// A source asked for and not yet answered: the question, what was
    /// asked, the speaker it was browsed through, and whether it begins at
    /// a track of its own. What the room has stays until the answer names
    /// something to play.
    fresh: Option<(u64, Item, String, bool)>,
    /// What the room is to play next, where that is not here yet.
    awaited: Option<Awaited>,
    /// The session's steps out now, each to take again if it fails.
    steps: HashMap<u64, Asked>,
    /// The steps to take once the session is made again, in their order.
    then: Vec<Asked>,
    /// A list too long to have been kept: the service's id for the track
    /// it was at, to begin there when its source is asked for again.
    start: String,
    /// Shuffle and repeat, as a speaker's play mode names them.
    mode: String,
    /// The order the list plays in while shuffled: its indexes, the track
    /// shuffle began on first.
    order: Vec<usize>,
    /// Draws the shuffled order.
    seed: u64,
    /// When the sleep timer stops the room, in the app's UTC seconds.
    sleep_at: Option<i64>,
    /// What the host was last told about crossing the end of what plays.
    crossing: bool,
    /// Seconds of playing until the stream's title is asked for again, or
    /// none for audio that names nothing (a track, or a stream found silent).
    title_due: Option<f32>,
    /// The question out now, so an answer about an earlier stream is dropped.
    title_token: Option<u64>,
    title_misses: u8,
    /// The format question out now, and the playlist's other addresses to
    /// ask in turn if it finds nothing.
    format_token: Option<u64>,
    format_later: Vec<String>,
    /// The show on air, which gives up the second line to a title.
    show: String,
    /// The answer in hand was that something can't be played here.
    refused: bool,
    /// The last question about what to play, for it to be asked again.
    question: Option<(u64, Request)>,
    tokens: HashMap<u64, Ask>,
    out: Vec<LocalOut>,
}

/// The item with the speaker it was browsed through, which is `zone` where it
/// names none.
fn of_system(mut item: Item, zone: &str) -> Item {
    if item.from_zone.is_empty() {
        item.from_zone = zone.to_owned();
    }
    item
}

/// The length of a song that has not said it yet. No length at all is a
/// broadcast's (`now_lines::live`).
const UNSAID: &str = "-:--:--";

/// The address of a song, as against a station's or a list's.
fn is_song(uri: &str) -> bool {
    ["x-sonos-http:", "x-sonosprog-http:", "x-sonosapi-hls-static:", "x-sonos-spotify:"].iter().any(|scheme| uri.get(..scheme.len()).is_some_and(|head| head.eq_ignore_ascii_case(scheme)))
}

/// The song of a row of the list, named as its service names it. The row has
/// that name in place of an address, and its place in the list for an id. An
/// address comes with what the service says of the song.
fn song_of(row: &Item) -> Item {
    let named = row.service_id.is_some() && !row.uri.is_empty() && crate::info::provider_id(&row.uri).is_empty();
    if named { Item { id: row.uri.clone(), uri: String::new(), ..row.clone() } } else { row.clone() }
}

impl Local {
    /// The step on its way that says what the room plays next. There is one
    /// at most (`want`).
    fn onward(&self) -> Option<&Step> {
        self.then.iter().chain(self.steps.values()).map(|asked| &asked.step).find(|step| step.goes())
    }

    /// The place in the list that the room is on its way to.
    fn goes_to(&self) -> Option<usize> {
        self.awaited.as_ref().filter(|awaited| !awaited.early)?;
        match self.onward()? {
            Step::Jump(place) => Some(*place),
            Step::Turns(turns) => turns.first().copied(),
            _ => None,
        }
    }

    /// The room is on its way to song `number` of its list, from 1.
    pub(super) fn heads_for(&self, number: u32) -> bool {
        self.goes_to().is_some_and(|place| place as u32 + 1 == number)
    }

    /// What is on its way is what the room has, from another address.
    fn comes_anew(&self) -> bool {
        self.awaited.as_ref().is_some_and(|awaited| awaited.anew)
    }

    /// What is on its way is to come in paused.
    pub(super) fn comes_in_paused(&self) -> bool {
        self.awaited.as_ref().is_some_and(|awaited| awaited.paused)
    }

    /// What plays is asked for its titles from now on: a stream with no
    /// length that comes through the backend may name what is on, as a
    /// speaker reads it from the stream itself.
    fn ask_titles(&mut self) {
        let titled = self.url.starts_with(PASSED_ON) && self.stated <= 0.0 && !self.in_list && self.program.is_none();
        self.title_due = titled.then_some(TITLE_FIRST);
        self.title_token = None;
        self.title_misses = 0;
    }

    /// The host goes on with what it has, from where it was paused.
    fn take_up(&mut self) {
        self.playing = true;
        // Its address may have run out since: the backend forgets its own when
        // it starts again and after some hours, and a service's can expire.
        self.host.good |= self.paused_at.take().is_some();
        self.out.push(LocalOut::Resume);
    }

    /// The host has nothing of what the room shows any more, and Play asks for
    /// it again.
    fn put_down(&mut self) {
        (self.playing, self.held, self.ending, self.lost) = (false, false, false, false);
        self.paused_at = None;
    }

    /// Something has been asked for, and is what the room plays next: the
    /// last press counts.
    fn want(&mut self, awaited: Awaited) {
        self.let_go();
        self.holds_ahead();
        self.awaited = Some(awaited);
    }

    /// Whatever was on its way is no longer wanted. Its answer is not waited
    /// for, and nothing is said if it fails.
    fn let_go(&mut self) {
        self.waits_no_more();
        (self.awaited, self.fresh, self.opening, self.placing, self.resuming) = (None, None, None, None, None);
        self.then.retain(|asked| !asked.step.goes());
        let steps = &mut self.steps;
        self.tokens.retain(|token, ask| {
            let goes = matches!(ask, Ask::Stream | Ask::Opening);
            if goes {
                steps.remove(token);
            }
            !goes
        });
    }

    /// The frequency, in kHz, when what the room has is the FM tuner.
    fn fm(&self) -> Option<u32> {
        if self.url.is_empty() {
            return None;
        }
        crate::fm::khz_of(&self.asked.uri)
    }

    /// The speaker the list was browsed through.
    fn list_room(&self) -> &str {
        if self.list_home.is_empty() { &self.home } else { &self.list_home }
    }

    /// The list has gone, and with it whatever was asked of it.
    fn drop_edits(&mut self) {
        self.tokens.retain(|_, ask| !matches!(ask, Ask::List | Ask::Begun | Ask::Placed | Ask::Rebuilt));
        self.steps.clear();
        self.then.clear();
    }

    /// The song of the list that is on, for an edit to name to the backend:
    /// the backend's own place is wherever it last answered for, and the room
    /// may have let that answer go.
    fn with_place(&self, edit: &str) -> String {
        let mut edit: serde_json::Value = serde_json::from_str(edit).unwrap_or_default();
        let row = self.index.filter(|_| self.in_list).and_then(|at| Some((at, self.queue.get(at)?)));
        if let (Some((at, row)), Some(edit)) = (row, edit.as_object_mut()) {
            edit.insert("at".to_owned(), at.into());
            edit.insert("on".to_owned(), row.uri.clone().into());
        }
        edit.to_string()
    }

    /// The room plays through its list, or holds one and nothing else.
    fn via_list(&self) -> bool {
        !self.queue.is_empty() && (self.in_list || self.url.is_empty())
    }
}

/// What a room that holds nothing says of itself.
fn nothing() -> model::Transport {
    model::Transport { state: "STOPPED".to_owned(), can_pause: true, ..Default::default() }
}

/// The room on its way to a song of its list, whatever it has played beside
/// that: playing to the buttons, while its time stands until the song is
/// heard (as Sonora's own room has it), or `paused`, as it is to come in.
pub(super) fn on_the_way(t: &mut model::Transport, paused: bool) {
    t.state = if paused { "PAUSED_PLAYBACK" } else { "TRANSITIONING" }.to_owned();
    t.is_playing = false;
    t.can_pause = true;
    t.source = "queue".to_owned();
    t.media_uri = own_queue();
    t.container_title.clear();
    t.stream_show.clear();
    t.stream_content.clear();
}

/// What the room is set to play while it goes through its list.
fn own_queue() -> String {
    format!("x-rincon-queue:{LOCAL_UUID}#0")
}

/// No format tags: nothing has been read of the sound, or, for the tuner's,
/// there is nothing to read.
pub(super) fn clear_format(t: &mut model::Transport) {
    t.audio_codec.clear();
    t.audio_mime.clear();
    t.audio_bitrate = 0.0;
    t.audio_variable = false;
    t.audio_sample_rate = 0.0;
    t.audio_bit_depth = 0.0;
    t.audio_lossless = None;
    t.audio_pending = false;
}

/// The text of the first `tag` in a DIDL document, its entities read.
fn didl_field(metadata: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut from = 0;
    while let Some(at) = metadata[from..].find(&open).map(|i| i + from) {
        from = at + open.len();
        let rest = &metadata[from..];
        // `<dc:title>`, or one with attributes, never `<dc:titleX>`.
        if !rest.starts_with(['>', ' ']) {
            continue;
        }
        let Some(start) = rest.find('>') else { break };
        let body = &rest[start + 1..];
        let Some(end) = body.find('<') else { break };
        if !body[end..].starts_with(&close) {
            continue;
        }
        return body[..end].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    }
    String::new()
}

fn seconds(value: &serde_json::Value) -> f32 {
    match value {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        serde_json::Value::String(s) => model::parse_time(s).or_else(|| s.parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// The length to show and look lyrics up by (Sonora's trackLength): the
/// service's while the audio's own measure agrees with it to within two
/// seconds, so that it does not shift by a rounding; the audio's where it
/// measures something else; the service's where it measures nothing.
fn track_length(measured: f32, said: f32) -> f32 {
    if !(measured.is_finite() && measured > 0.0) {
        return said;
    }
    if said > 0.0 && (measured - said).abs() < 2.0 { said } else { measured.floor() }
}

fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0) as u32;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl App {
    /// The host can play: the room appears.
    pub fn set_local_player(&mut self) {
        let new = self.local.is_none();
        self.local.get_or_insert_with(Local::default);
        let gain = self.local_gain();
        if let Some(local) = &mut self.local {
            local.out.push(LocalOut::Gain(gain));
        }
        self.place_local();
        if new {
            self.local_recall();
        }
        if self.settings.room == LOCAL_UUID && self.room != LOCAL_UUID {
            self.room = LOCAL_UUID.to_owned();
            self.room_stand_in = false;
            self.sync_position();
        }
        self.refresh(|k| *k == Kind::Rooms);
        self.dirty = true;
    }

    /// What the host is to do with its output, oldest first.
    pub fn take_local_out(&mut self) -> Vec<LocalOut> {
        let out = self.local.as_mut().map(|l| std::mem::take(&mut l.out)).unwrap_or_default();
        self.usage_heard(&out);
        out
    }

    /// How far the host has got: seconds in, the length when the audio
    /// says it, and whether it is playing.
    pub fn local_progress(&mut self, position: f32, length: f32, playing: bool) {
        let now = self.now_utc;
        let Some(local) = &mut self.local else { return };
        // Cut off, it is not the host's any more.
        if local.cut_short() && !local.playing {
            return;
        }
        local.playing = playing;
        local.heard_to(position);
        if local.sleep_at.is_some_and(|at| now >= at) {
            local.sleep_at = None;
            return self.local_stopped();
        }
        self.local_length(length);
        self.local_mark(Some(position));
        self.local_looks_ahead();
    }

    /// The length that the audio says, taken where it differs. Whether it
    /// did. (What a station hands over without one may be a piece of a song,
    /// and its length is that piece's.)
    fn local_length(&mut self, length: f32) -> bool {
        if let Some(local) = &mut self.local {
            local.measured = length.max(0.0);
            if local.program.is_some() && local.stated <= 0.0 {
                return false;
            }
        }
        let t = self.local_song();
        let said = model::parse_time(&t.track_duration).unwrap_or(0.0);
        let measured = track_length(length, said);
        if measured != said {
            t.track_duration = clock(measured);
        }
        measured != said
    }

    /// The host has a track that is paused. One that came in so has not
    /// been heard, and says its length here.
    pub fn local_says_length(&mut self, length: f32) {
        if self.local.is_some() && self.local_length(length) {
            self.local_mark(None);
            self.local_remember();
        }
    }

    /// The track came to its end, or could not be played.
    pub fn local_ended(&mut self, failed: bool) {
        let Some(local) = &mut self.local else { return };
        // Paused in its last moment, it has what follows come in paused.
        let paused = !local.playing && local.paused_at.is_some();
        // Lost in a pause, it stays as it is, and silent, until Play.
        if paused && local.awaited.is_none() && (failed || local.lost || local.gave_out()) {
            let since = local.paused_at;
            local.cut_out();
            local.paused_at = since;
            return self.local_mark(None);
        }
        if self.local_failed(failed) {
            return;
        }
        // A station's playlist plays its entries in turn, as a speaker does: a
        // pre-roll and then the stream.
        let Some(local) = &mut self.local else { return };
        if !local.rest.is_empty() {
            return self.local_next_address(failed, paused);
        }
        local.retaken = false;
        if paused {
            local.ahead_waits();
        }
        local.plays.ends(local.measured);
        local.put_down();
        // Another is on its way in its place, or this one from a new address,
        // and is waited for.
        if let Some(awaited) = &mut local.awaited {
            if awaited.anew {
                return self.local_mark(None);
            }
            awaited.over = true;
            return;
        }
        if !self.local_next(Onward::Ended) {
            return self.local_stopped();
        }
        if let Some(awaited) = self.local.as_mut().and_then(|local| local.awaited.as_mut()) {
            awaited.paused = paused;
        }
    }

    /// On to the next address of a station's playlist.
    fn local_next_address(&mut self, failed: bool, paused: bool) {
        let Some(local) = &mut self.local else { return };
        let url = local.rest.remove(0);
        local.url = url.clone();
        local.held = true;
        local.playing = !paused;
        local.next_begins(failed);
        local.out.push(if failed { LocalOut::Play(url.clone()) } else { LocalOut::Follow(url.clone()) });
        if paused {
            local.out.push(LocalOut::Pause);
        }
        // The length measured was the last one's, and this one may name what
        // is on where that had nothing to say.
        let stated = local.stated;
        local.ask_titles();
        let t = &mut self.local_zone().transport;
        t.track_uri = url;
        t.track_duration = if stated > 0.0 { clock(stated) } else { String::new() };
        self.local_mark(Some(0.0));
    }

    /// The host has fetched the last of the track, and the end of it is still
    /// to be heard: what comes next is asked for now, to begin under that
    /// (crossfade). Not in a room that has been paused meanwhile, nor while
    /// something else is on its way: that is left for when nothing is heard
    /// any more.
    pub fn local_ending(&mut self) {
        let Some(local) = &mut self.local else { return };
        local.ending = true;
        let next = local.playing && local.crossing && local.awaited.is_none();
        if !self.local_gives_out() && next {
            self.local_next(Onward::Ending);
        }
    }

    /// The host has played the end of a track, after `local_ending`.
    pub fn local_played_out(&mut self) {
        if self.local.as_ref().is_some_and(|local| local.ending) {
            self.local_ended(false);
        }
    }

    /// Nothing follows what ended: the room stops and keeps what it had,
    /// a list at its last track.
    fn local_stopped(&mut self) {
        let Some(local) = &mut self.local else { return };
        local.let_go();
        local.drop_ahead();
        local.put_down();
        local.out.push(LocalOut::Stop);
        self.local_mark(Some(0.0));
        self.local_remember();
    }

    /// What was on its way does not come. What is heard goes on, and so does
    /// a list or a station whose song has come to its end meanwhile. With
    /// nothing left to be heard the room stops, and one that was idle stays
    /// as it was. A song that lost its address keeps its place, for Play to go
    /// back to.
    ///
    /// What was awaited is given back, for what there is to say of it.
    fn local_came_to_nothing(&mut self) -> Awaited {
        let Some(local) = &mut self.local else { return Awaited::default() };
        let awaited = local.awaited.take().unwrap_or_default();
        let silent = !local.held && !local.playing;
        local.let_go();
        if awaited.over && !awaited.paused && self.local_next(Onward::Ended) {
            return awaited;
        }
        if let Some(local) = self.local.as_mut().filter(|local| silent && (awaited.anew || local.lost)) {
            local.lost = true;
            self.local_mark(None);
        } else if silent && (awaited.over || awaited.shown) {
            self.local_stopped();
        } else {
            self.local_mark(None);
        }
        awaited
    }

    /// Keep what the room has with the settings, for the next start.
    fn local_remember(&mut self) {
        let now = self.now_utc;
        let memory = self.local.as_ref().filter(|l| !l.url.is_empty() || !l.queue.is_empty()).and_then(|local| {
            let t = &self.zone(LOCAL_UUID)?.transport;
            let whole = local.queue.len() <= REMEMBERED_MOST;
            Some(LocalMemory {
                home: local.home.clone(),
                uri: local.asked.uri.clone(),
                name: local.asked.title.clone(),
                now: LocalRow { uri: self.local_item_id(), title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), art: t.album_art_uri.clone(), sid: local.sid, sn: local.account.clone(), duration: String::new(), from_zone: local.home.clone() },
                duration: t.track_duration.clone(),
                service: t.service_name.clone(),
                source: t.source.clone(),
                rows: if whole { local.queue.iter().map(LocalRow::of).collect() } else { Vec::new() },
                listed: !local.queue.is_empty() || !local.start.is_empty(),
                index: local.index.filter(|_| whole),
                station: local.station,
                mode: local.mode.clone(),
                in_list: Some(local.in_list),
                list_uri: local.list_from.uri.clone(),
                list_name: local.list_from.title.clone(),
                list_home: if local.list_home == local.home { String::new() } else { local.list_home.clone() },
                station_art: if local.station { local.asked.art.clone() } else { String::new() },
                until: local.keeps_until(now),
                resume: None,
            })
        });
        if self.settings.local_last != memory {
            self.settings.local_last = memory;
            self.settings_dirty = true;
        }
    }

    /// The app has started: the room shows what it last played, paused.
    /// Nothing is asked of the backend or the host until Play is pressed.
    fn local_recall(&mut self) {
        let Some(memory) = self.settings.local_last.clone() else { return };
        let now = self.now_utc;
        let Some(local) = &mut self.local else { return };
        if !local.url.is_empty() {
            return;
        }
        local.list_home = if memory.list_home.is_empty() { memory.home.clone() } else { memory.list_home };
        local.home = memory.home;
        local.asked = Item { uri: memory.uri, title: memory.name, art: memory.station_art, ..Item::default() };
        local.until = memory.until;
        local.queue = memory.rows.iter().take(REMEMBERED_MOST).enumerate().map(|(i, row)| row.item(i + 1)).collect();
        local.index = memory.index.filter(|i| *i < local.queue.len());
        // A memory from before the list could be held beside a station
        // played through its list wherever it had a place in it.
        local.in_list = memory.listed && memory.in_list.unwrap_or(memory.index.is_some() || !memory.station);
        local.list_from = if memory.list_uri.is_empty() && local.in_list { local.asked.clone() } else { Item { uri: memory.list_uri, title: memory.list_name, ..Item::default() } };
        local.station = memory.station && !local.in_list;
        local.start = if memory.listed && local.in_list && local.queue.is_empty() { memory.now.uri.clone() } else { String::new() };
        // Taken up, if it is soon enough, once the household is known.
        local.resume = memory.resume;
        local.mode = memory.mode;
        // Of a list that has not been played, there is only the list.
        let waits = !local.in_list && local.asked.uri.is_empty() && memory.now.uri.is_empty() && memory.now.title.is_empty();
        local.url = if waits { String::new() } else { REMEMBERED.to_owned() };
        local.sid = memory.now.sid;
        local.apart = (local.in_list && local.index.is_none()).then(|| Item { id: memory.now.uri.clone(), uri: String::new(), ..memory.now.item(0) });
        local.item_id = memory.now.uri;
        local.account = memory.now.sn;
        local.playing = false;
        local.held = false;
        if local.shuffled() {
            local.seed = local.seed.wrapping_add(now as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
            local.reshuffle();
        }
        let sid = local.sid;
        let t = &mut self.local_zone().transport;
        t.title = memory.now.title;
        t.artist = memory.now.artist;
        t.album = memory.now.album;
        t.album_art_uri = memory.now.art;
        t.track_duration = memory.duration;
        t.service_name = memory.service;
        t.source = memory.source;
        t.service_id = (sid > 0).then_some(sid);
        t.track_uri = REMEMBERED.to_owned();
        // The tuner's words are made here, so they are in the language of now.
        if let Some(khz) = self.local_fm() {
            let (title, frequency) = (self.t(Key::FmRadio).to_owned(), self.fm_name(khz));
            let t = &mut self.local_zone().transport;
            t.title = title;
            t.artist = frequency;
        }
        self.local_mark(Some(0.0));
    }

    /// The app is about to go (an update, a restart): whether the room is
    /// playing, and where, is kept with what it plays, so that a start soon
    /// after takes it up again. The tuner is not: whether its antenna is
    /// plugged in is not known as the app starts.
    pub fn local_leaving(&mut self) {
        self.local_remember();
        self.local_heard_out();
        let Some(local) = &self.local else { return };
        // (What was cut off is to go on as well.)
        let goes = local.playing || local.cut_short() || local.awaited.as_ref().is_some_and(|awaited| awaited.anew && !awaited.paused);
        if !goes || local.url.is_empty() || local.url == REMEMBERED || local.fm().is_some() {
            return;
        }
        let Some(t) = self.zone(LOCAL_UUID).map(|z| z.transport.clone()) else { return };
        // A station's song, to be asked for again, or put back in place of the
        // one the station serves when it starts again.
        let program = local.program.as_ref();
        let song = !local.in_list && local.station && program.is_none();
        let resume = LocalResume {
            at: self.now_utc,
            position: local.position,
            session: program.map(|program| program.session.clone()).unwrap_or_default(),
            item: program.map(|program| program.item.clone()).unwrap_or_default(),
            offset: local.offset,
            url: if song { local.url.clone() } else { String::new() },
            title: if song { t.title.clone() } else { String::new() },
            artist: if song { t.artist.clone() } else { String::new() },
            album: if song { t.album.clone() } else { String::new() },
            art: if song { t.album_art_uri.clone() } else { String::new() },
            duration: if song { t.track_duration.clone() } else { String::new() },
        };
        if let Some(memory) = &mut self.settings.local_last {
            memory.resume = Some(resume);
            self.settings_dirty = true;
        }
    }

    /// The household is known: what was playing when the app went is taken
    /// up again, if the app went no longer ago than `RESUME_FOR`. Otherwise
    /// it stays as it is shown, paused, until Play.
    pub(super) fn local_resume(&mut self) {
        let now = self.now_utc;
        let Some(local) = &mut self.local else { return };
        let Some(resume) = local.resume.take() else { return };
        if !(0..RESUME_FOR).contains(&(now - resume.at)) || local.url != REMEMBERED || local.fm().is_some() {
            return;
        }
        if resume.session.is_empty() {
            self.local_command("transport/play", "");
        } else {
            local.radio_session = resume.session.clone();
            local.program = Some(Program { session: resume.session.clone(), item: resume.item.clone(), ..Program::default() });
            local.offset = resume.offset;
            self.local_song_again(Awaited { shown: true, ..Awaited::default() }, Onward::Back);
            self.local_mark(None);
        }
        if let Some(local) = self.local.as_mut().filter(|local| local.awaited.is_some()) {
            local.resuming = Some(resume);
        }
    }

    pub(crate) fn is_local(&self) -> bool {
        self.room == LOCAL_UUID && self.local.is_some()
    }

    /// The room a listing is fetched through: the room in hand, or for
    /// the player itself a speaker of the household it last played from.
    pub(crate) fn browse_room(&self) -> String {
        // An alarm's music is chosen from what the room it is for can play,
        // while that room is there.
        if let Some(form) = self.alarm_form.as_ref().filter(|form| self.zone(&form.room).is_some() && self.picking_alarm_music()) {
            return form.room.clone();
        }
        if !self.is_local() {
            return self.controlled().map(|z| z.uuid.clone()).unwrap_or_else(|| self.room.clone());
        }
        // What Info & Options is about has a system of its own, and so has all
        // that is opened from there.
        if let Some(info) = self.info().filter(|info| self.zone(&info.zone).is_some()) {
            return info.zone.clone();
        }
        // A system chosen in the Music menu, while its pages are open.
        if let Some(room) = self.browse_system.as_deref().and_then(|h| self.system_room(h)) {
            return room;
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
        if self.settings.local_muted {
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
        if self.local.is_none() {
            return;
        }
        let name = self.t(Key::LocalName).to_owned();
        let muted = self.settings.local_muted;
        let volume = self.settings.local_volume as i32;
        // Which system its music is from is known once the speakers are.
        let system = self.local.as_ref().filter(|local| local.fm().is_none()).map(|local| self.generation_beside(&local.home).to_owned()).unwrap_or_default();
        if !self.state.zones.iter().any(|z| z.uuid == LOCAL_UUID) {
            let mut zone = Zone { uuid: LOCAL_UUID.to_owned(), online: true, is_coordinator: true, transport: nothing(), ..Zone::default() };
            zone.group_members = vec![LOCAL_UUID.to_owned()];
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
            zone.transport.service_system = system;
        }
        self.keep_picked(Some(LOCAL_UUID));
    }

    /// Bring the zone's transport in line with the room's state, and the
    /// position with it when `position` is given.
    fn local_mark(&mut self, position: Option<f32>) {
        let Some(local) = &mut self.local else { return };
        if let Some(p) = position {
            local.position = p;
        }
        let local = &*local;
        let playing = local.playing;
        // Something is on its way, or was cut off and is to go on, and nothing
        // is heard until it is here.
        let under_way = !playing && (local.cut_short() || local.awaited.as_ref().is_some_and(|awaited| !awaited.paused && (awaited.shown || awaited.over)));
        let loaded = !local.url.is_empty();
        let remembered = local.url == REMEMBERED;
        let lapsed = local.lapsed.is_some();
        let count = local.queue.len();
        let index = local.index;
        let station = local.station;
        let mode = local.mode.clone();
        // Whether the room plays through its list. A station, a stream or
        // a lone track playing beside the list leaves it held and out of
        // use, as a speaker's queue waits while radio plays.
        let via_list = local.via_list();
        // What was asked for, by its address and its name, and the show a
        // station says is on: a speaker's transport has all three.
        let (asked, name, show) = (local.asked.uri.clone(), local.asked.title.clone(), local.show.clone());
        let crossfade = self.settings.local_crossfade;
        // The tuner goes on to the station above or below.
        let fm = local.fm().is_some();
        // A station may keep a song from being skipped, moved within, or gone
        // back in.
        let program = local.program.is_some();
        let unsaid = program && local.stated <= 0.0;
        let can_next = if program || lapsed { local.skips() } else { station || fm || local.goes_on(local.place()) };
        let (may_seek, may_go_back) = local.program.as_ref().map_or((true, true), |program| (program.seek, program.back));
        let offset = local.offset;
        // The end of what plays is crossed where the room plays through
        // its list, the track is not repeated on itself, and there is a
        // track to go to (Sonora's own room).
        let crossing = crossfade && local.in_list && count > 0 && local.rest.is_empty() && local.repeat() != 2 && local.goes_on(local.index);
        let told = local.crossing;
        let back_in_list = via_list && index.is_some_and(|i| i > 0);
        if crossing != told {
            if let Some(local) = &mut self.local {
                local.crossing = crossing;
                local.out.push(LocalOut::Crossfade(crossing));
            }
        }
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID) else { return };
        let t = &mut zone.transport;
        let state = match (loaded, playing) {
            _ if under_way => "TRANSITIONING",
            (true, true) => "PLAYING",
            (true, false) if !lapsed => "PAUSED_PLAYBACK",
            _ => "STOPPED",
        };
        let changed = t.state != state;
        t.state = state.to_owned();
        t.is_playing = loaded && playing;
        t.local = true;
        // A broadcast, or a stream with no length playing, stops rather
        // than pausing, as a speaker's does (Sonora's liveActions). A song
        // has a length, though it may not have said it yet.
        let length = model::parse_time(&t.track_duration).unwrap_or(0.0);
        let song = loaded && (via_list || program || is_song(&asked));
        if song && length <= 0.0 {
            // A station that hands its songs over without one, as it does
            // those it cuts in pieces, never says it. Its song is shown as
            // on a speaker, which has none to tell of either: "Live", and
            // the whole line lit while it plays.
            t.track_duration = if unsaid || lapsed { "0:00:00" } else { UNSAID }.to_owned();
        }
        let live = asked.starts_with("x-sonosapi-stream:") || (loaded && playing && length <= 0.0 && !song);
        t.can_pause = !live && (!lapsed || under_way);
        t.can_next = can_next;
        // Moved within wherever there is a length and audio to move in.
        let had = loaded && !remembered && !lapsed;
        let moves = !fm && length > 0.0 && had;
        t.can_seek = moves && may_seek;
        // Previous goes back to the top of what plays, which a live stream
        // has not; a list remembered or played out still has a track
        // before this one.
        t.can_previous = fm || (may_go_back && (moves || (!live && (had || back_in_list))));
        t.can_skip = Some(t.can_next || t.can_previous);
        // The modes are the list's: offered while the room plays through
        // it, and kept for it while a station plays beside it.
        t.can_shuffle = via_list;
        t.can_repeat = via_list;
        // A station, a live stream and a lone track have nothing to fade into.
        t.can_crossfade = via_list;
        t.crossfade = crossfade;
        let mode = if mode.is_empty() { "NORMAL".to_owned() } else { mode };
        t.queue_play_mode = if !via_list && count > 0 { mode.clone() } else { String::new() };
        t.play_mode = if via_list { mode } else { "NORMAL".to_owned() };
        t.queue_length = count as u32;
        t.track_number = if via_list { index.map_or(0, |i| i as u32 + 1) } else { u32::from(loaded && !lapsed) };
        // A list is a queue; anything else is told by the address asked
        // for, as a speaker's is by what it was set to play: a service's
        // broadcast then reads as one (`now_lines`).
        t.media_uri = if via_list {
            own_queue()
        } else if loaded {
            asked
        } else {
            String::new()
        };
        // A station's own name apart from what plays on it, and its show.
        t.container_title = if loaded && !via_list && t.source == "radio" { name } else { String::new() };
        t.stream_show = if loaded && !via_list && !lapsed { show } else { String::new() };
        if !loaded || lapsed {
            t.track_uri.clear();
        }
        // A song in pieces is counted through them, each from its own start.
        t.song_before = (unsaid && loaded && !lapsed).then_some(offset);
        if let Some(p) = position {
            // The clock reads whole seconds; the part of a second is kept
            // as time since the reading, so a report never sets the
            // position back (a lyric line would turn back, then on).
            t.rel_time = clock(p);
            t.position_age = p.max(0.0).fract();
            t.position_exact = true;
            t.position_waiting = false;
        }
        self.keep_picked(Some(LOCAL_UUID));
        if self.is_local() {
            self.sync_position();
        }
        // The rooms list says what each room plays.
        if changed {
            self.refresh(|_| false);
        }
        self.dirty = true;
        self.local_tells();
    }

    fn local_ask(&mut self, path: String, ask: Ask) {
        self.local_sends(ask, Request::Get { token: self.next_id, path });
    }

    fn local_post(&mut self, path: String, body: String, ask: Ask) {
        self.local_sends(ask, Request::PostFor { token: self.next_id, path, body });
    }

    /// Send a request that has the next token.
    fn local_sends(&mut self, ask: Ask, request: Request) {
        let token = self.next_id;
        self.next_id += 1;
        if let Some(local) = &mut self.local {
            local.tokens.insert(token, ask);
            if matches!(ask, Ask::Stream | Ask::Rebuilt) {
                local.question = Some((token, request.clone()));
            }
        }
        self.requests.push(request);
    }

    /// The room still wants the answer to `token`.
    pub(super) fn local_wants(&self, token: u64) -> bool {
        self.local.as_ref().is_some_and(|local| local.tokens.contains_key(&token))
    }

    /// What has been asked, from the token `from` on, that must be answered
    /// before the room has what it was given to play or to queue.
    pub(super) fn local_asked(&self, from: u64) -> Vec<u64> {
        let tokens = self.local.iter().flat_map(|l| &l.tokens);
        tokens.filter(|(token, ask)| **token >= from && matches!(ask, Ask::Stream | Ask::Begun | Ask::List | Ask::Rebuilt | Ask::Opening | Ask::Placed)).map(|(token, _)| *token).collect()
    }

    /// Whether this answer is the room's, which it then takes.
    pub(super) fn local_reply(&mut self, token: u64, result: &Result<String, String>) -> bool {
        let from = self.next_id;
        if !self.local_answered(token, result) {
            return false;
        }
        let refused = self.local.as_mut().is_some_and(|l| std::mem::take(&mut l.refused));
        self.own_song_answered(token, from, refused);
        true
    }

    fn local_answered(&mut self, token: u64, result: &Result<String, String>) -> bool {
        let Some(local) = self.local.as_mut() else { return false };
        let Some(ask) = local.tokens.remove(&token) else { return false };
        local.refused = false;
        let step = local.steps.remove(&token);
        let fresh = if local.fresh.as_ref().is_some_and(|f| f.0 == token) { local.fresh.take() } else { None };
        // A step of the session that failed: the session may be gone (the
        // backend started again, or let it go), so it is made again and
        // the step taken once more. (Not for one more of a station's songs:
        // the last one it gave plays.)
        let has_one = local.awaited.as_ref().is_some_and(|awaited| awaited.best.is_some());
        if let (Err(_), Some(asked)) = (result, step.as_ref().filter(|asked| !asked.again && !(has_one && asked.step == Step::Next))) {
            self.local_reopen(asked.clone());
            return true;
        }
        let mut answer: Answer = match result {
            Ok(body) => serde_json::from_str(body).unwrap_or_default(),
            Err(_) => Answer { reason: "unknown".into(), ..Answer::default() },
        };
        match ask {
            Ask::Stream => {
                if let Some((_, item, home, false)) = &fresh {
                    if self.local_open_at_random(&answer, item, home) {
                        return true;
                    }
                }
                // The song it had is not to be had again: the station begins
                // afresh.
                if let Some(asked) = step.as_ref().filter(|asked| answer.url.is_empty() && matches!(asked.why, Onward::Anew | Onward::Back)) {
                    self.local_reopen(asked.clone());
                    return true;
                }
                let awaited = self.local.as_ref().and_then(|local| local.awaited.as_ref()).filter(|_| fresh.is_none());
                let (next, resumes) = awaited.map_or((None, false), |awaited| (awaited.next, awaited.resumes));
                if next.is_some_and(|why| self.local_one_more(&mut answer, why)) {
                    return true;
                }
                if resumes {
                    self.local_resumed(answer, result.is_ok());
                    return true;
                }
                match step {
                    Some(Asked { step: Step::Turns(_) | Step::Next, why, .. }) if answer.url.is_empty() => self.local_none_next(&answer, why),
                    step => {
                        let follows = step.is_some_and(|asked| matches!(asked.why, Onward::Ending | Onward::Ended | Onward::Failed));
                        self.local_take(answer, fresh.map(|(_, item, home, _)| (item, home)), if follows { Begin::After } else { Begin::Now });
                    }
                }
            }
            Ask::Ahead => self.local_ahead_known(token, answer),
            Ask::Opening => {
                let Some(local) = self.local.as_mut() else { return true };
                let Some((_, first, item, home)) = local.opening.take_if(|o| o.0 == token) else { return true };
                // The list and its session are the first answer's; where the
                // track at random will not play, the first answer's does.
                let answer = if answer.url.is_empty() { first } else { Answer { queue: first.queue.clone(), session: first.session.clone(), ..answer } };
                self.local_take(answer, Some((item, home)), Begin::Now);
            }
            Ask::Placed => self.local_placed(token, answer),
            Ask::Told => {}
            Ask::Begun | Ask::List => {
                let song = self.own_song(token);
                self.local_list(answer, &song, ask == Ask::Begun);
            }
            Ask::Rebuilt => self.local_rebuilt(answer),
            Ask::Format => self.local_format(token, result),
            Ask::Title => {
                let title = result.as_ref().ok().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()).and_then(|v| v.get("title").and_then(|t| t.as_str()).map(str::to_owned));
                self.local_title(token, title.unwrap_or_default());
            }
            Ask::Station => self.local_station_known(result.as_deref().unwrap_or_default()),
            Ask::Rate => {
                if answer.skip {
                    self.local_next(Onward::Pressed);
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
        self.local_cannot_play(Kind::LocalRefused(detail));
    }

    /// The page on something that can't be played here, in place of the word
    /// that it was. It comes once, where one song after another is refused.
    fn local_cannot_play(&mut self, page: Kind) {
        if self.toast_timed {
            self.put_toast_away();
        }
        if let Some(local) = &mut self.local {
            local.refused = true;
        }
        if !matches!(self.top(), Screen::List(l) if l.kind == page) {
            let title = self.t(Key::LocalCannotPlay).to_owned();
            self.push(page, title, None);
        }
    }

    /// The page saying why the backend named nothing to play. Where a
    /// service wants a sign-in of the player's own, the page offers it, for
    /// the account that `uri` came from. `home` is the room it was asked
    /// for through.
    fn local_turned_down(&mut self, answer: &Answer, uri: &str, home: &str) {
        let household = self.system_of(home).unwrap_or_default().to_owned();
        let sid = self.service_named(&household, &answer.service).filter(|_| answer.reason == "needs-link");
        let Some(sid) = sid else {
            let detail = self.refusal(&answer.reason, &answer.service);
            return self.local_refused(detail);
        };
        // A service that has refused a sign-in from here plays on speakers only.
        if self.no_sign_in.contains(&(household.clone(), sid)) {
            let detail = self.refusal("service-refused", &answer.service);
            return self.local_refused(detail);
        }
        let named = if crate::info::sid_of(uri) == sid { crate::info::account_of(uri) } else { "" };
        let held = self.accounts_held(&household, sid).into_iter().find(|a| !a.is_empty() && a == named);
        let account = held.unwrap_or_else(|| self.account_here(&household, sid));
        self.local_cannot_play(Kind::LocalNeedsLink { service: answer.service.clone(), household, sid, account });
    }

    /// A service has refused to sign anyone in from here. Where that was
    /// asked for by something this room was to play, the page says so in
    /// place of the offer: it plays on speakers only.
    pub(super) fn local_sign_in_refused(&mut self, service: &str) {
        let offers = |s: &Screen| matches!(s, Screen::List(l) if matches!(l.kind, Kind::LocalNeedsLink { .. }));
        if !self.stack.iter().any(offers) {
            return;
        }
        self.stack.retain(|s| !offers(s) && !matches!(s, Screen::List(l) if matches!(l.kind, Kind::ServiceLink(..))));
        let detail = self.refusal("service-refused", service);
        self.local_refused(detail);
    }

    /// A track of the list that the room goes on past, or stops at, is told
    /// of by name, as one a speaker can't play is: nobody has just picked it.
    /// A service that refuses, or lets an account play in only so many places,
    /// does so for every track of its own, and is told of once for as long as
    /// the list goes on past them (Sonora's sayUnplayed).
    fn local_unplayed(&mut self, track: &Unplayed, going: bool) {
        // A station has let the owner skip as often as it does.
        if track.reason == "skip-limit" {
            return self.show_notice(self.t(Key::SkipLimitTitle).to_owned(), self.t(Key::SkipLimitBody).to_owned());
        }
        let Some(local) = &mut self.local else { return };
        if going && matches!(track.reason.as_str(), "service-refused" | "stream-limit") && !local.refusing.insert(track.service.clone()) {
            return;
        }
        if track.title.is_empty() {
            return self.show_notice(self.t(Key::LocalCannotPlay).to_owned(), self.refusal(&track.reason, &track.service));
        }
        self.show_notice(self.t(Key::CannotPlayTitle).to_owned(), self.local_unplayed_words(track));
    }

    fn local_unplayed_words(&self, track: &Unplayed) -> String {
        let reason = self.refusal(&track.reason, &track.service);
        strings::fill(self.t(Key::CannotPlayDetail), &[("room", self.t(Key::LocalName)), ("item", &track.title), ("reason", &reason)])
    }

    /// What was asked for in place of `title` came to nothing, and this is why.
    /// Where a key was pressed for it a page says so. Where it was to come by
    /// itself, nobody may be looking: a notice says it by name, or nothing
    /// does in a room that has been paused meanwhile, until Play asks again.
    fn local_says_why(&mut self, answer: &Answer, awaited: &Awaited, title: String, uri: &str, home: &str) {
        if !awaited.follows {
            return self.local_turned_down(answer, uri, home);
        }
        if !awaited.early && !awaited.paused {
            self.local_unplayed(&Unplayed { title, reason: awaited.reason(answer), service: answer.service.clone() }, false);
        }
    }

    /// Nothing that was to come next can be played here. What is heard goes
    /// on: the track Next was pressed on, as a speaker's does at the end of
    /// its queue, or the last seconds of one that is ending, after which it
    /// is asked for again. Otherwise the room stops. Why is said, but not
    /// over those last seconds.
    fn local_none_next(&mut self, answer: &Answer, why: Onward) {
        let shown = self.zone(LOCAL_UUID).map(|z| z.transport.title.clone());
        // An ad that would not play has not been told of yet.
        let untold = why == Onward::Failed && self.local.as_ref().and_then(|local| local.program.as_ref()).is_some_and(|program| !program.named);
        let awaited = self.local_came_to_nothing();
        let title = shown.filter(|_| awaited.anew && answer.title.is_empty()).unwrap_or_else(|| answer.title.clone());
        let quiet = awaited.early || (awaited.follows && awaited.paused);
        if !quiet && (answer.reason != "ended" || untold) {
            self.local_unplayed(&Unplayed { title, reason: awaited.reason(answer), service: answer.service.clone() }, false);
        }
    }

    /// A station's next song is here, and Next has been pressed again since.
    /// One more is asked for now: two asked for at once can both be answered
    /// with the same song. True if it was; where the station has no more, the
    /// last one it gave is the answer.
    fn local_one_more(&mut self, answer: &mut Answer, why: Onward) -> bool {
        let Some(awaited) = self.local.as_mut().and_then(|local| local.awaited.as_mut()) else { return false };
        if answer.url.is_empty() {
            if let Some(best) = awaited.best.take() {
                *answer = best;
            }
            return false;
        }
        if awaited.more == 0 {
            return false;
        }
        awaited.more -= 1;
        awaited.best = Some(std::mem::take(answer));
        self.local_do(Asked { step: Step::Next, why, again: false });
        true
    }

    fn refusal(&self, reason: &str, service: &str) -> String {
        let key = match reason {
            "needs-speaker" => Key::LocalNeedsSpeaker,
            "needs-queue" => Key::LocalNeedsQueue,
            "needs-link" => Key::LocalNeedsLink,
            "service-refused" => Key::LocalServiceRefused,
            "protected" => Key::LocalProtected,
            "gone" => Key::CannotPlayMissing,
            "stream-limit" => Key::CannotPlayStreamLimit,
            _ => Key::PlayerCannotPlay,
        };
        strings::fill(self.t(key), &[("service", service)])
    }

    /// An answer that names a track or a station to play.
    /// `fresh` is the source it answers, where the owner chose one: only
    /// now does it take the place of what the room had, so a source that
    /// is refused leaves the room as it was. `begin` says how the host comes
    /// to it. It comes in paused where Pause has been pressed since it was
    /// asked for, or where its station has it wait.
    fn local_take(&mut self, mut answer: Answer, fresh: Option<(Item, String)>, begin: Begin) {
        if !answer.url.is_empty() {
            self.local_has_its_song();
        }
        let now = self.now_utc;
        let (shown, shown_length) = self.zone(LOCAL_UUID).map(|z| (z.transport.title.clone(), model::parse_time(&z.transport.track_duration).unwrap_or(0.0))).unwrap_or_default();
        let opened = fresh.is_some();
        let Some(local) = &mut self.local else { return };
        // Taken up after a start: a station started again serves a new
        // song, and the one that was playing is put back in its place, the
        // station carrying on after it (Sonora's retake).
        let resuming = if fresh.is_none() { local.resuming.take() } else { None };
        // What the room had, from a new address: it goes on from where it was.
        let anew = local.awaited.as_ref().is_some_and(|awaited| awaited.anew);
        let was_at = local.position;
        let mut retaken = false;
        if let Some(r) = resuming.as_ref().filter(|_| !answer.url.is_empty() && answer.program.is_none() && answer.queue.is_none() && answer.index.is_none() && !answer.session.is_empty()) {
            if !r.url.is_empty() && r.url != answer.url && !r.title.is_empty() {
                answer.url = r.url.clone();
                answer.urls.clear();
                let show = answer.track.as_ref().map(|t| t.show.clone()).unwrap_or_default();
                answer.track = Some(Track { title: r.title.clone(), artist: r.artist.clone(), album: r.album.clone(), art: r.art.clone(), show, duration: serde_json::Value::String(r.duration.clone()), ..Track::default() });
                retaken = true;
            }
        }
        if answer.url.is_empty() {
            let (item, home) = fresh.unwrap_or_else(|| (local.asked.clone(), local.home.clone()));
            let awaited = self.local_came_to_nothing();
            return self.local_says_why(&answer, &awaited, shown, &item.uri, &home);
        }
        let paused = if begin == Begin::Already { !local.playing } else { local.comes_in_paused() || answer.hold };
        let awaited = local.awaited.take().unwrap_or_default();
        local.ending = false;
        // The song of a station that the room had, or another.
        let again = awaited.anew && answer.track.as_ref().is_some_and(|track| !track.title.is_empty() && track.title == shown);
        let same = answer.program.as_ref().is_some_and(|program| program.same || again);
        local.offset = local.heard_before(&answer, same);
        local.program = answer.program.take().map(|program| Program { session: answer.session.clone(), ..program });
        local.skipped = awaited.next == Some(Onward::Pressed);
        local.measured = 0.0;
        local.drop_ahead();
        // An album or a playlist answers with its list, and a jump in it
        // with its place; a station, a stream or a lone track with neither.
        let listed = answer.queue.is_some() || answer.index.is_some();
        if let Some((item, home)) = fresh {
            // Only a new list takes the place of the list held: anything
            // else plays beside it, and the list is there afterward, as a
            // speaker's queue is after radio.
            if answer.queue.is_some() {
                local.drop_edits();
                local.session.clear();
                local.relist(Vec::new(), None, None);
                local.order.clear();
                local.list_from = item.clone();
                local.list_home = home.clone();
            }
            local.refusing.clear();
            local.failures = 0;
            local.asked = item;
            local.home = home;
            local.station = false;
            local.radio_session.clear();
        } else if listed && !local.in_list {
            // Back in the list from beside it: the list's own source, and
            // the system it is from.
            local.asked = local.list_from.clone();
            local.home = local.list_room().to_owned();
        }
        local.start.clear();
        local.held = true;
        local.paused_at = paused.then_some(now);
        local.lost = false;
        local.begins(anew && (same || local.program.is_none()));
        if listed {
            if !answer.session.is_empty() {
                local.session = answer.session.clone();
            }
            let index = answer.index.and_then(|i| usize::try_from(i).ok());
            if let Some(queue) = answer.queue.take() {
                local.relist(queue, index, None);
            }
            if index.is_some() {
                (local.index, local.after) = (index, None);
            }
            // Each song of a list is from the system it was browsed on.
            if let Some(row) = local.index.and_then(|i| local.queue.get(i)).filter(|row| !row.from_zone.is_empty()) {
                local.home = row.from_zone.clone();
            }
            local.apart = None;
            // The list's own Next, not a station's.
            local.in_list = true;
            local.station = false;
            local.radio_session.clear();
        } else {
            local.in_list = false;
            (local.index, local.after) = (None, None);
            if !answer.session.is_empty() {
                local.station = true;
                local.radio_session = answer.session.clone();
            }
        }
        // The rest of a station's playlist, played in turn after this.
        let at = answer.urls.iter().position(|u| *u == answer.url).map_or(1, |i| i + 1);
        local.rest = answer.urls.iter().skip(at).filter(|u| !u.is_empty()).cloned().collect();
        local.url = answer.url.clone();
        local.playing = !paused;
        local.stated = answer.track.as_ref().map_or(0.0, |t| seconds(&t.duration));
        local.ask_titles();
        local.show = answer.track.as_ref().map(|t| t.show.clone()).unwrap_or_default();
        // (What is still heard of a song that broke is had anew as well.)
        if begin != Begin::Already {
            local.out.push(if begin == Begin::After && !paused && !anew { LocalOut::Follow(answer.url.clone()) } else { LocalOut::Play(answer.url.clone()) });
            if paused {
                local.out.push(LocalOut::Pause);
            }
        }
        let asked = local.asked.clone();
        let listed = local.index.and_then(|i| local.queue.get(i)).cloned();
        let track = answer.track.clone().unwrap_or_default();
        let (station, program) = (local.station, local.program.is_some());
        let listed_any = local.in_list;
        let home = local.home.clone();
        let listed = listed.unwrap_or_default();
        // The service, and its id for the track, for the rating buttons. A
        // track of a list or a station says which it is from; the address
        // that began the list may name another, or none.
        let uri = if listed.uri.is_empty() { asked.uri.clone() } else { listed.uri.clone() };
        let sid = [answer.sid, listed.service_id].into_iter().flatten().find(|s| *s > 0).unwrap_or_else(|| crate::info::sid_of(&uri));
        let (named, system) = (if sid > 0 { self.service_name(sid) } else { String::new() }, self.generation_beside(&home).to_owned());
        let zone = self.local_zone();
        let t = &mut zone.transport;
        let pick = |a: &str, b: &str, c: &str| [a, b, c].into_iter().find(|s| !s.is_empty()).unwrap_or("").to_owned();
        t.title = pick(&track.title, &listed.title, &asked.title);
        if t.title.is_empty() {
            t.title = answer.host.clone();
        }
        t.artist = pick(&track.artist, &listed.artist, &asked.artist);
        t.album = pick(&track.album, &listed.album, &asked.album);
        t.stream_content.clear();
        t.album_art_uri = pick(&track.art, &listed.art, &asked.art);
        let item_id = if track.id.is_empty() { crate::info::provider_id(&uri) } else { track.id.clone() };
        t.service_id = (sid > 0).then_some(sid);
        let length = seconds(&track.duration);
        t.track_duration = if length > 0.0 { clock(length) } else { String::new() };
        // The format tags: what the service states, held back until the
        // stream's own opening has been read, so they arrive together.
        t.audio_mime = track.mime.clone();
        t.audio_bitrate = seconds(&track.bitrate).max(0.0);
        t.audio_codec.clear();
        t.audio_variable = false;
        t.audio_sample_rate = 0.0;
        t.audio_bit_depth = 0.0;
        t.audio_lossless = None;
        t.audio_pending = true;
        let others: Vec<String> = answer.urls.iter().filter(|u| !u.is_empty() && **u != answer.url).take(2).cloned().collect();
        let read = answer.url.clone();
        t.track_uri = answer.url;
        // Named as a speaker names what it plays, for the source line: the
        // service by its own name, a list as a queue with its place, and a
        // stream with no length as radio. An answer that says nothing of the
        // service leaves the song to be named by its row's, since a list may
        // hold songs of several.
        t.service_system = system;
        if opened || !answer.service.is_empty() {
            t.service_name = answer.service.clone();
        } else if sid > 0 {
            if !named.is_empty() {
                t.service_name = named;
            }
        } else if listed_any {
            t.service_name.clear();
        }
        t.source = if station || (!listed_any && length <= 0.0 && !is_song(&asked.uri)) {
            "radio"
        } else if listed_any {
            "queue"
        } else {
            "service_track"
        }
        .to_owned();
        let title = t.title.clone();
        if let Some(local) = &mut self.local {
            local.sid = sid;
            local.item_id = item_id;
            local.account = answer.account;
            local.retaken = retaken;
        }
        self.local_mark(Some(0.0));
        // Taken up where it was, in the same track only: a live stream has
        // no place to go back to. A station that has a say in its songs may
        // name the place.
        let back = resuming.map(|r| (r.position, if retaken { r.title } else { shown.clone() })).or(anew.then_some((was_at, shown)));
        let place = match back {
            _ if answer.from > 0.0 => Some(answer.from),
            Some((at, _)) if program => Some(at).filter(|_| same),
            Some((at, of)) => Some(at).filter(|_| title == of && (length > 0.0 || shown_length > 0.0)),
            None => None,
        };
        if let Some(at) = place.filter(|at| *at > BACK_TO) {
            if let Some(local) = &mut self.local {
                local.begins_at(at);
                local.out.push(LocalOut::SeekTo(at));
            }
            self.local_mark(Some(at));
        }
        self.local_remember();
        self.local_read_format(read, length, others);
        self.refresh(|_| false);
        // Songs before this one could not be played.
        if let Some(track) = answer.passed.first() {
            self.local_unplayed(track, true);
        }
    }

    /// A list begun with shuffle on opens on any of its tracks, not always
    /// the one the answer starts at: that track is asked for, and the
    /// answer held until it comes. True if it was asked.
    fn local_open_at_random(&mut self, answer: &Answer, item: &Item, home: &str) -> bool {
        let Some(local) = &mut self.local else { return false };
        let Some(queue) = &answer.queue else { return false };
        if !local.shuffled() || answer.session.is_empty() || answer.url.is_empty() || queue.len() < 2 {
            return false;
        }
        let at = local.draw(queue.len());
        if answer.index == Some(at as i64) {
            return false;
        }
        let token = self.next_id;
        self.local_ask(format!("/api/stream/jump?session={}&index={at}", encode(&answer.session)), Ask::Opening);
        if let Some(local) = &mut self.local {
            local.opening = Some((token, answer.clone(), item.clone(), home.to_owned()));
        }
        true
    }

    /// Play Now on a single track while the room holds a list: the track
    /// goes into the list after the one last played there, or at its end,
    /// and plays from there, as a speaker's Play Now does with its queue.
    /// False where there is no list on the backend to take it.
    fn local_play_in_list(&mut self, item: &Item, home: &str, at_end: bool) -> bool {
        let Some(local) = &self.local else { return false };
        let track = didl_field(&item.metadata, "upnp:class").contains("object.item.audioItem.musicTrack");
        if local.session.is_empty() || local.queue.is_empty() || !(at_end || track) {
            return false;
        }
        let before = local.queue.len();
        let body = local.with_place(&serde_json::json!({ "action": "add", "uri": item.uri, "zone": home, "next": !at_end }).to_string());
        let path = format!("/api/stream/{}/queue", encode(&local.session));
        let token = self.next_id;
        self.local_post(path, body, Ask::Placed);
        if let Some(local) = &mut self.local {
            local.placing = Some((token, item.clone(), home.to_owned(), at_end, before));
        }
        true
    }

    /// The list's answer to a track put into it to play: the track is
    /// played there, or, where the list would not take it, on its own. The
    /// list keeps it where something else has been chosen since.
    fn local_placed(&mut self, token: u64, answer: Answer) {
        let Some(local) = &mut self.local else { return };
        let placing = local.placing.take_if(|p| p.0 == token);
        let queue = answer.queue.filter(|_| answer.reason.is_empty());
        let listed = queue.is_some();
        if let Some(queue) = queue {
            local.edited(queue, answer.index, answer.playing);
            self.local_mark(None);
            self.refresh(|k| *k == Kind::Queue);
        }
        let Some((_, item, home, at_end, before)) = placing else { return self.local_remember() };
        if !listed {
            return self.local_stream(item, home, String::new());
        }
        // The first of what was added: an album adds all its tracks.
        let at = if at_end { before } else { answer.index.map_or(0, |i| (i + 1).max(0) as usize) };
        let Some(local) = &mut self.local else { return };
        local.failures = 0;
        local.pull(at);
        if let Some(awaited) = &mut local.awaited {
            awaited.shown = true;
        }
        self.local_do(Asked { step: Step::Jump(at), why: Onward::Pressed, again: false });
    }

    /// Ask the backend for a source to play, chosen by the owner: what the
    /// room has stays until the answer names something to play.
    fn local_stream(&mut self, item: Item, home: String, start: String) {
        let mut path = format!("/api/stream?uri={}&zone={}", encode(&item.uri), encode(&home));
        if !start.is_empty() {
            path.push_str(&format!("&start={}", encode(&start)));
        }
        let token = self.next_id;
        self.local_ask(path, Ask::Stream);
        if let Some(local) = &mut self.local {
            local.fresh = Some((token, item, home, !start.is_empty()));
        }
    }

    /// Ask the backend what the audio is (`/api/stream/format`), as it reads
    /// a speaker's: the encoding, the bitrate and whether it varies, and the
    /// sample format. Once per stream, after it has been started.
    fn local_read_format(&mut self, url: String, length: f32, later: Vec<String>) {
        let path = format!("/api/stream/format?url={}&duration={}", encode(&url), length.max(0.0).floor() as u32);
        let token = self.next_id;
        self.local_ask(path, Ask::Format);
        if let Some(local) = &mut self.local {
            local.format_token = Some(token);
            local.format_later = later;
        }
    }

    /// The backend's reading of the audio. A station's playlist may open
    /// with a second of silence that says nothing, so its other addresses
    /// are asked in turn; the tags show once there is an answer or none.
    fn local_format(&mut self, token: u64, result: &Result<String, String>) {
        let Some(local) = &mut self.local else { return };
        if local.format_token != Some(token) {
            return;
        }
        local.format_token = None;
        let read = result.as_ref().ok().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()).unwrap_or_default();
        let number = |key: &str| read.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let codec = read.get("codec").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let found = !codec.is_empty() || number("bitrate") > 0.0;
        if !found && !local.format_later.is_empty() {
            let next = local.format_later.remove(0);
            let later = std::mem::take(&mut local.format_later);
            let length = model::parse_time(&self.local_song().track_duration).unwrap_or(0.0);
            return self.local_read_format(next, length, later);
        }
        let t = self.local_song();
        if found {
            t.audio_codec = codec;
            if number("bitrate") > 0.0 {
                t.audio_bitrate = number("bitrate");
            }
            t.audio_variable = read.get("variable").and_then(|v| v.as_bool()).unwrap_or(false);
            t.audio_sample_rate = number("sample_rate");
            t.audio_bit_depth = number("bit_depth");
            t.audio_lossless = read.get("lossless").and_then(|v| v.as_bool());
        }
        t.audio_pending = false;
        self.refresh(|_| false);
        self.dirty = true;
    }

    /// Time passing: a stream that may name what is on is asked for its
    /// title now and then while it plays. True if the screen changed.
    pub(super) fn local_tick(&mut self, dt: f32) -> bool {
        self.local_wait(dt);
        self.local_plays_on(dt);
        self.local_lapses();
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

    /// What the stream says is on, or nothing: the stream's text, shown
    /// where a speaker's own reading of the stream is (`now_lines`).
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
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == LOCAL_UUID) else { return };
        let t = &mut zone.transport;
        if t.stream_content == title {
            return;
        }
        t.stream_content = title;
        self.refresh(|_| false);
        self.dirty = true;
    }

    /// What plays now, as an item of the list or the source asked for, for
    /// Info & Options.
    pub(super) fn local_item(&self) -> Option<Item> {
        // A song just chosen in the list is the one that is shown.
        if let Some(picked) = self.picked.as_ref().filter(|picked| picked.over.is_some()) {
            return Some(song_of(&picked.item));
        }
        let local = self.local.as_ref()?;
        if local.url.is_empty() || local.fm().is_some() {
            return None;
        }
        let row = local.index.and_then(|i| local.queue.get(i)).or(local.apart.as_ref());
        let item = row.filter(|_| local.in_list).map(song_of).or_else(|| Some(&local.asked).filter(|i| !i.uri.is_empty()).cloned())?;
        Some(of_system(item, &local.home))
    }

    /// The song after this one in the order the list plays, for Now
    /// Playing: its title and artist.
    pub(super) fn local_next_words(&self) -> Option<String> {
        let local = self.local.as_ref()?;
        // After a song just chosen, once that is the one shown.
        let picked = self.picked.as_ref().filter(|picked| picked.over.is_some()).and_then(|picked| (picked.number as usize).checked_sub(1));
        if (local.station || local.url.is_empty()) && picked.is_none() {
            return None;
        }
        let item = local.queue.get(local.next_place(picked.or(local.index))?)?;
        let words: Vec<&str> = [model::words(&item.title), model::words(&item.artist)].into_iter().filter(|s| !s.is_empty()).collect();
        (!words.is_empty()).then(|| words.join(" \u{b7} "))
    }

    /// The track before this one in the room's list, where the list
    /// plays and this is not its first (CR300's prevTrack).
    pub(super) fn local_previous_words(&self) -> Option<String> {
        let local = self.local.as_ref()?;
        let t = &self.controlled()?.transport;
        let item = local.queue.get(crate::now_lines::previous_track(t)? as usize)?;
        let words = crate::now_lines::named(model::words(&item.title), model::words(&item.artist));
        (!local.station && !words.is_empty()).then_some(words)
    }

    /// The service's id for the track playing.
    pub(super) fn local_item_id(&self) -> String {
        self.local.as_ref().filter(|l| l.lapsed.is_none()).map(|l| l.item_id.clone()).unwrap_or_default()
    }

    /// Where the rating buttons are read.
    pub(super) fn local_rating_path(&self) -> Option<String> {
        self.local_item_path(&self.local_item_id())
    }

    /// Where the service is asked about something of it that the room plays:
    /// the service, its id for that, and the room it was browsed through.
    fn local_item_path(&self, id: &str) -> Option<String> {
        let local = self.local.as_ref().filter(|l| l.sid > 0 && !id.is_empty())?;
        let account = if local.account.is_empty() { String::new() } else { format!("&account={}", encode(&local.account)) };
        Some(format!("/api/stream/item-metadata?sid={}&item={}&zone={}{account}", local.sid, encode(id), encode(&local.home)))
    }

    /// Rate the track playing: straight to the service, as there is no
    /// speaker to rate through. A rating the service skips on moves on.
    pub(super) fn local_rate(&mut self, rating: &str, current: i64) {
        let Some(local) = &self.local else { return };
        let body = serde_json::json!({ "sid": local.sid, "item_id": local.item_id, "rating": rating, "current": current, "zone": local.home, "account": local.account }).to_string();
        self.local_post("/api/stream/rate".to_owned(), body, Ask::Rate);
    }

    /// A track of the list moved: `from` and `before` from 0.
    pub(super) fn local_move(&mut self, from: usize, before: usize) {
        let Some(local) = &self.local else { return };
        if local.queue.is_empty() {
            return;
        }
        let body = serde_json::json!({ "action": "move", "start": from, "count": 1, "insert_before": before }).to_string();
        self.local_step(Step::Edit(body));
    }

    /// The speaker through which the queue in hand is saved, and the
    /// playlists are read that it may be saved over: for this player's own
    /// list, one of the system it was browsed on.
    pub(super) fn queue_room(&self) -> String {
        let own = self.local.as_ref().filter(|_| self.is_local()).map(|local| local.list_room()).filter(|room| self.zone(room).is_some());
        own.map_or_else(|| self.browse_room(), str::to_owned)
    }

    /// The list saved as a Sonos playlist, written through a speaker of the
    /// household it was browsed on: a new one, or `over` the one with this id.
    pub(super) fn local_save(&mut self, title: &str, over: &str) -> bool {
        let Some(local) = &mut self.local else { return false };
        if local.queue.is_empty() {
            return false;
        }
        local.saving = title.to_owned();
        self.local_step(Step::Save(title.to_owned(), over.to_owned()));
        true
    }

    /// An answer that is the list and where the room is in it. `song` is what
    /// was to be added to it, if anything was, and `begun` says that this
    /// began it.
    fn local_list(&mut self, answer: Answer, song: &str, begun: bool) {
        let Some(local) = &mut self.local else { return };
        if !answer.reason.is_empty() && answer.queue.is_none() {
            let home = local.adding.clone();
            return self.local_turned_down(&answer, song, &home);
        }
        if !answer.session.is_empty() {
            local.session = answer.session.clone();
        }
        // A list begun by "Add to Queue" is headed by the track playing, if
        // one was. With nothing playing it waits for Play, as a speaker's
        // queue does.
        if begun {
            local.in_list = answer.playing == Some(true) && !local.url.is_empty();
            if local.in_list {
                local.list_from = Item::default();
            }
        }
        if let Some(queue) = answer.queue {
            local.edited(queue, answer.index, answer.playing);
        }
        self.local_mark(None);
        self.local_remember();
        self.refresh(|k| *k == Kind::Queue);
    }

    /// Play the list's track at `index`, from 0, picked by hand: it takes the
    /// next turn of a shuffle. Picked again while it is on its way, it is the
    /// one song asked for.
    fn local_jump(&mut self, index: usize) {
        let Some(local) = &mut self.local else { return };
        if local.goes_to() == Some(index) && !local.comes_in_paused() {
            return;
        }
        local.pull(index);
        self.local_step(Step::Jump(index));
    }

    /// Ask a step of the session that a key was pressed for. One that says
    /// what the room plays next is what it waits for from here on.
    fn local_step(&mut self, step: Step) {
        let Some(local) = &mut self.local else { return };
        local.failures = 0;
        if step.goes() {
            let next = (step == Step::Next).then_some(Onward::Pressed);
            local.want(Awaited { shown: next.is_none(), next, ..Awaited::default() });
        }
        self.local_do(Asked { step, why: Onward::Pressed, again: false });
    }

    /// Ask a step of the session. With no session (the app has started
    /// again and the room only remembers its list) one is made first.
    fn local_do(&mut self, asked: Asked) {
        let Some(local) = &mut self.local else { return };
        // A station's next track is asked of the station's own session.
        let held = if asked.step == Step::Next { local.next_session() } else { &local.session };
        if held.is_empty() {
            if !asked.again {
                self.local_reopen(asked);
            } else if asked.step.goes() {
                self.local_came_to_nothing();
            }
            return;
        }
        let session = encode(held);
        let home = local.list_room().to_owned();
        let token = self.next_id;
        match &asked.step {
            Step::Jump(index) => self.local_ask(format!("/api/stream/jump?session={session}&index={index}"), Ask::Stream),
            Step::Turns(turns) => {
                let body = serde_json::json!({ "turns": &turns[..turns.len().min(TURNS_MOST)] }).to_string();
                self.local_post(format!("/api/stream/{session}/turn"), body, Ask::Stream);
            }
            Step::Next => {
                let path = local.next_path(asked.why);
                self.local_ask(path, Ask::Stream);
            }
            Step::Edit(body) => {
                let body = local.with_place(body);
                self.local_post(format!("/api/stream/{session}/queue"), body, Ask::List);
            }
            Step::Save(title, over) => {
                let body = serde_json::json!({ "title": title, "zone": home, "object_id": over }).to_string();
                self.local_post(format!("/api/stream/{session}/save"), body, Ask::Saved);
            }
        }
        if let Some(local) = &mut self.local {
            local.steps.insert(token, asked);
        }
    }

    /// The session is gone, or there never was one since the app started.
    /// The list the room holds is given to the backend again, as the reader
    /// sees it, and `step` taken on the session that makes. With no list
    /// here (a station, or a list too long to have been kept) the source is
    /// asked for again.
    fn local_reopen(&mut self, asked: Asked) {
        let Some(local) = &mut self.local else { return };
        // A station's session gone: the station from its start.
        if asked.step == Step::Next {
            local.radio_session.clear();
            return self.local_source_again(false);
        }
        local.session.clear();
        if local.queue.is_empty() {
            return match asked.step {
                Step::Jump(_) | Step::Turns(_) | Step::Next => self.local_source_again(true),
                // What is added to an empty list begins a new one.
                Step::Edit(body) => {
                    let edit: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    if edit["action"] == "add" {
                        self.local_begin_list(edit["uri"].as_str().unwrap_or(""), edit["zone"].as_str().unwrap_or(""));
                    }
                }
                Step::Save(..) => {
                    local.saving.clear();
                    self.event(Event::CommandFailed(String::new()));
                }
            };
        }
        let rows: Vec<serde_json::Value> = local.queue.iter().map(|i| serde_json::json!({ "uri": i.uri, "sid": i.service_id.unwrap_or(0), "sn": i.sn, "title": i.title, "artist": i.artist, "album": i.album, "art": i.art, "duration": i.duration, "from_zone": i.from_zone })).collect();
        let index = local.index.map_or(-1, |i| i as i64);
        let body = serde_json::json!({ "rows": rows, "zone": local.list_room(), "source": local.list_from.uri, "index": index }).to_string();
        local.then.push(Asked { again: true, ..asked });
        // The list may be on its way to the backend already.
        if !local.tokens.values().any(|ask| *ask == Ask::Rebuilt) {
            self.local_post("/api/stream/rebuild".to_owned(), body, Ask::Rebuilt);
        }
    }

    /// The session made again, or why not. Nobody is told why where nothing
    /// is waiting for it any more.
    fn local_rebuilt(&mut self, answer: Answer) {
        let title = self.local_coming_title();
        let Some(local) = &mut self.local else { return };
        let then = std::mem::take(&mut local.then);
        if answer.session.is_empty() {
            if then.iter().any(|asked| matches!(asked.step, Step::Save(..))) {
                local.saving.clear();
            }
            let (uri, home) = (local.list_from.uri.clone(), local.list_room().to_owned());
            let awaited = if then.iter().any(|asked| asked.step.goes()) { self.local_came_to_nothing() } else { Awaited::default() };
            if !then.is_empty() {
                self.local_says_why(&answer, &awaited, title, &uri, &home);
            }
            return;
        }
        local.session = answer.session;
        for asked in then {
            self.local_do(asked);
        }
    }

    /// Ask again for the source the room last took: a station from its
    /// start, a list from the track it was at where that is known.
    /// `list`: the list's source, rather than what plays beside it.
    fn local_source_again(&mut self, list: bool) {
        let Some(local) = &self.local else { return };
        let (uri, home) = if list && !local.list_from.uri.is_empty() { (&local.list_from.uri, local.list_room()) } else { (&local.asked.uri, local.home.as_str()) };
        if uri.is_empty() {
            let shown = self.zone(LOCAL_UUID).map(|z| z.transport.title.clone()).unwrap_or_default();
            let awaited = self.local_came_to_nothing();
            return self.local_says_why(&Answer::default(), &awaited, shown, "", "");
        }
        let mut path = format!("/api/stream?uri={}&zone={}", encode(uri), encode(home));
        if list && !local.start.is_empty() {
            path.push_str(&format!("&start={}", encode(&local.start)));
        }
        self.local_ask(path, Ask::Stream);
    }

    /// Play pressed with nothing in the host to take up: what the room
    /// remembers is asked for again. A list at the track it shows, or, where
    /// it has not begun, at its first turn; a station at its next track; and
    /// anything else from its source. What was lost in a pause goes on from
    /// where it was.
    fn local_again(&mut self) {
        let Some(local) = &mut self.local else { return };
        // It had come to its end, and only what follows it was missing.
        if std::mem::take(&mut local.host.over) && self.local_next(Onward::Ended) {
            if let Some(awaited) = self.local.as_mut().and_then(|local| local.awaited.as_mut()) {
                awaited.follows = false;
            }
            return self.local_mark(None);
        }
        let Some(local) = &mut self.local else { return };
        let lost = std::mem::take(&mut local.lost);
        if local.via_list() {
            match local.index.filter(|i| *i < local.queue.len()) {
                Some(at) => self.local_step(Step::Jump(at)),
                None => {
                    let turns = Some(local.next_turns(true)).filter(|turns| !turns.is_empty()).unwrap_or_else(|| local.turns());
                    self.local_step(Step::Turns(turns));
                }
            }
        } else if local.station && !local.radio_session.is_empty() {
            // The song it had, where the station can be asked for that.
            if local.program.is_some() { self.local_song_again(Awaited::default(), Onward::Anew) } else { self.local_step(Step::Next) }
        } else {
            let list = local.in_list;
            local.want(Awaited::default());
            self.local_source_again(list);
        }
        // Nothing is heard until it is here, and the room says so.
        if let Some(awaited) = self.local.as_mut().and_then(|local| local.awaited.as_mut()) {
            awaited.shown = true;
            awaited.anew = lost;
        }
        self.local_mark(None);
    }

    /// Play pressed while something is on its way: it is not held any more,
    /// and until it is here the host goes on with what it has.
    fn local_goes_on(&mut self, stale: bool) {
        // (The tuner only with its antenna, as in `fm_play`.)
        let tuned = self.local_fm().filter(|_| self.headphones == Some(true));
        let Some(local) = &mut self.local else { return };
        let held = local.held && !stale && local.lapsed.is_none();
        if let Some(awaited) = &mut local.awaited {
            awaited.paused = false;
            awaited.shown |= !held;
        }
        if let Some(khz) = tuned.filter(|_| !local.playing) {
            local.playing = true;
            local.paused_at = None;
            local.out.push(LocalOut::Tune(khz));
        } else if !local.playing && held {
            local.take_up();
        }
        self.local_mark(None);
    }

    /// On to the next track, if there is one to go to. The list's modes say
    /// which that is, and which come after it for where it can't be played.
    fn local_next(&mut self, why: Onward) -> bool {
        let Some(local) = &mut self.local else { return false };
        if why == Onward::Failed && local.failures >= FAILURES_MOST {
            return false;
        }
        if why == Onward::Pressed && local.keeps_on() {
            return false;
        }
        // Something without a place in the list is on its way: a station's
        // next song, and this is one more of them, or something new, which
        // nothing is known to come after yet.
        if why == Onward::Pressed && local.goes_to().is_none() {
            if let Some(awaited) = local.awaited.as_mut().filter(|awaited| !awaited.early) {
                if awaited.next.is_some() {
                    awaited.more += 1;
                    awaited.paused = false;
                }
                return true;
            }
        }
        // What was made ready follows the end of a song only.
        if why == Onward::Ended && self.local_takes_ahead() {
            return true;
        }
        let Some(local) = &mut self.local else { return false };
        let turns = local.next_turns(matches!(why, Onward::Failed | Onward::Pressed));
        let step = match turns.is_empty() {
            false => Step::Turns(turns),
            true if local.station => Step::Next,
            true => return false,
        };
        let next = Some(why).filter(|_| step == Step::Next);
        local.want(Awaited { shown: next.is_none() || why != Onward::Pressed, early: why == Onward::Ending, follows: why != Onward::Pressed, next, ..Awaited::default() });
        self.local_do(Asked { step, why, again: false });
        if why == Onward::Pressed {
            self.local_shows_ahead();
        }
        true
    }

    /// Show the song a key has just sent the room to.
    fn local_shows_ahead(&mut self) {
        if let Some(place) = self.local.as_ref().and_then(Local::goes_to) {
            self.local_ahead(place as u32 + 1);
        }
    }

    /// A command for the room in hand, when that is the player itself.
    pub(super) fn local_command(&mut self, verb: &str, body: &str) {
        let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let now = self.now_utc;
        let timed = self.zone(LOCAL_UUID).is_some_and(|z| model::parse_time(&z.transport.track_duration).unwrap_or(0.0) > 0.0);
        let Some(local) = &mut self.local else { return };
        // Something is on its way that a key was pressed for, or that comes
        // after what has ended.
        let awaited = local.awaited.as_ref().is_some_and(|awaited| !awaited.early);
        // The tuner: Play switches it on and tunes it again, and the keys
        // either side go to the station above or below.
        if let Some(khz) = local.fm().filter(|_| !awaited) {
            match verb {
                "transport/play" => return self.fm_play(khz),
                "transport/next" => return self.fm_step(true),
                "transport/previous" => return self.fm_step(false),
                _ => {}
            }
        }
        match verb {
            "transport/play" if !local.url.is_empty() || !local.queue.is_empty() => {
                let live = !local.in_list && !local.station && !timed;
                let stale = live && local.paused_at.is_some_and(|at| now - at >= LIVE_PAUSE);
                if awaited {
                    self.local_goes_on(stale);
                } else if local.held && local.expired(now) {
                    self.local_resumes();
                } else if local.held && !stale {
                    local.take_up();
                    self.local_mark(None);
                } else {
                    // Ended, failed, lost, or only remembered: asked for again.
                    self.local_again();
                }
            }
            // It has stopped already, and only what is on its way is let go of.
            "transport/stop" if local.lapsed.is_some() => {
                local.let_go();
                self.local_mark(None);
            }
            // Stop lets the stream go, as Sonora's does, and whatever is on
            // its way: Play asks for it again. What the room shows stays.
            "transport/stop" => {
                local.let_go();
                local.drop_ahead();
                local.put_down();
                local.out.push(LocalOut::Stop);
                self.local_mark(Some(0.0));
            }
            "transport/pause" => self.local_hold(),
            "transport/next" => {
                self.local_next(Onward::Pressed);
            }
            // As a player means it: within a list, the track before while
            // this one has barely begun; otherwise back to this one's top.
            "transport/previous" if local.lapsed.is_some() || local.program.as_ref().is_some_and(|program| !program.back) => {}
            "transport/previous" => {
                let listed = local.in_list && local.index.is_some_and(|i| i < local.queue.len());
                // (What is asked for anew is the song the room has.)
                let awaited = awaited && !local.comes_anew();
                if (awaited && local.goes_to().is_some()) || (listed && !awaited && local.position < PREVIOUS_WITHIN) {
                    let turns = local.previous_turns();
                    if !turns.is_empty() {
                        self.local_step(Step::Turns(turns));
                        return self.local_shows_ahead();
                    }
                }
                // What is on its way begins at its top.
                if awaited {
                    return;
                }
                self.local_move_to(0.0);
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
                self.local_remember();
                self.refresh(|_| false);
            }
            "seek" => {
                if let Some(n) = value.get("track").and_then(|v| v.as_u64()).filter(|n| *n > 0) {
                    return self.local_jump(n as usize - 1);
                }
                // A place in the track: only where it has a length, and the
                // host holds its audio (a live stream ignores it).
                let Some(to) = value.get("position").and_then(|v| v.as_str()).and_then(model::parse_time) else { return };
                let length = self.zone(LOCAL_UUID).and_then(|z| model::parse_time(&z.transport.track_duration)).unwrap_or(0.0);
                let Some(local) = &mut self.local else { return };
                // The song shown may be one that is still on its way. One that
                // the host has lost goes on from there when it is here again.
                let anew = local.comes_anew();
                if length <= 0.0 || !(local.held || local.lost || anew) || local.fm().is_some() || (local.goes_to().is_some() && !anew) {
                    return;
                }
                if local.program.as_ref().is_some_and(|program| !program.seek) {
                    return;
                }
                self.local_move_to(to.clamp(0.0, length));
            }
            "volume" => {
                if let Some(level) = value.get("level").and_then(|v| v.as_i64()) {
                    self.settings.local_volume = level.clamp(0, 100) as u8;
                    self.settings_dirty = true;
                    self.local_level();
                }
            }
            "mute" => {
                self.settings.local_muted = value.get("muted").and_then(|v| v.as_bool()).unwrap_or(!self.settings.local_muted);
                self.settings_dirty = true;
                self.local_level();
            }
            "source" => self.local_source(&value),
            // A sleep timer of its own: "H:MM:SS", or null for none.
            "sleep" => {
                let left = value.get("duration").and_then(|v| v.as_str()).and_then(model::parse_time);
                local.sleep_at = left.map(|s| self.now_utc + s as i64);
                self.usage_used(usage::Feature::SleepTimer);
            }
            _ => {
                let title = self.t(Key::LocalCannotDo).to_owned();
                let detail = self.t(Key::LocalCannotDoMore).to_owned();
                self.push(Kind::LocalRefused(detail), title, None);
            }
        }
    }

    /// Seconds left on the room's own sleep timer, which no speaker keeps:
    /// shown wherever a speaker's is, and among every room's.
    pub(super) fn local_sleep_left(&self) -> Option<i64> {
        let at = self.local.as_ref()?.sleep_at?;
        Some(at - self.now_utc).filter(|s| *s > 0)
    }

    /// Move within the track the host has. What was to begin under its last
    /// seconds is asked for again when it comes to them.
    fn local_move_to(&mut self, seconds: f32) {
        let Some(local) = &mut self.local else { return };
        if local.awaited.as_ref().is_some_and(|awaited| awaited.early) {
            local.let_go();
        }
        local.moves_to(seconds);
        // What the host has lost is moved within once it is here again.
        if local.held {
            local.ending = false;
            local.ahead_goes();
            local.out.push(LocalOut::SeekTo(seconds));
        }
        self.local_mark(Some(seconds));
    }

    /// Pause: what plays stays where it is, and what is on its way comes in
    /// paused. (What was to begin under the last seconds of the song playing
    /// is let go of: that song is the one paused, and the next one is asked
    /// for at its end.)
    fn local_hold(&mut self) {
        let Some(local) = &mut self.local else { return };
        if local.awaited.as_ref().is_some_and(|awaited| awaited.early) {
            local.let_go();
        }
        if let Some(awaited) = &mut local.awaited {
            awaited.paused = true;
        }
        if local.playing || local.cut_short() {
            local.paused_at = Some(self.now_utc);
        }
        local.rests();
        local.playing = false;
        local.out.push(LocalOut::Pause);
        self.local_mark(None);
    }

    /// Pause the player's own output, if it plays or is about to (headphones
    /// pulled out).
    pub(super) fn local_pause(&mut self) {
        if self.local.as_ref().is_some_and(|local| local.playing || local.cut_short() || local.awaited.is_some()) {
            self.local_hold();
        }
    }

    /// The frequency the room is tuned to, when what it has is the FM tuner.
    pub(super) fn local_fm(&self) -> Option<u32> {
        self.local.as_ref().and_then(Local::fm)
    }

    /// The room is tuned to a frequency and playing it.
    pub(super) fn local_fm_playing(&self) -> bool {
        self.local.as_ref().is_some_and(|l| l.playing && l.fm().is_some())
    }

    /// Play the tuner at `khz` in the player's room. Without wired
    /// headphones, which are its antenna, the page that asks for them
    /// comes up and nothing plays.
    pub(super) fn fm_play(&mut self, khz: u32) {
        if self.local.is_none() || !self.has_tuner() {
            return;
        }
        if self.headphones != Some(true) {
            if !matches!(self.top(), Screen::List(l) if l.kind == Kind::FmRadio) {
                let title = self.t(Key::FmRadio).to_owned();
                self.push(Kind::FmRadio, title, None);
            }
            return;
        }
        self.fm_clear_fault();
        let (title, frequency) = (self.t(Key::FmRadio).to_owned(), self.fm_name(khz));
        let Some(local) = &mut self.local else { return };
        let uri = crate::fm::uri(khz);
        local.asked = Item { uri: uri.clone(), title: title.clone(), ..Item::default() };
        // The tuner plays beside the list, as a station does.
        (local.index, local.after) = (None, None);
        local.in_list = false;
        local.station = false;
        local.radio_session.clear();
        local.program = None;
        local.lapsed = None;
        local.offset = 0.0;
        local.drop_ahead();
        local.rest.clear();
        local.start.clear();
        local.let_go();
        local.tokens.retain(|_, ask| *ask != Ask::Title);
        // Never taken up where it was: Play tunes again, since the tuner
        // may have been switched off since (the player slept).
        local.put_down();
        local.url = uri.clone();
        local.playing = true;
        local.title_due = None;
        local.title_token = None;
        local.show.clear();
        local.sid = 0;
        local.item_id.clear();
        local.account.clear();
        local.out.push(LocalOut::Tune(khz));
        let t = &mut self.local_zone().transport;
        t.title = title;
        t.artist = frequency;
        t.album.clear();
        t.stream_content.clear();
        t.album_art_uri.clear();
        t.service_id = None;
        t.service_name.clear();
        t.service_system.clear();
        t.track_duration.clear();
        clear_format(t);
        t.track_uri = uri;
        t.source = "radio".to_owned();
        self.local_mark(Some(0.0));
        self.local_remember();
        self.refresh(|_| false);
    }

    /// Next or Previous on the tuner: the saved station above or below,
    /// round the band, where a search has found some; with none saved the
    /// tuner looks for the next one itself.
    fn fm_step(&mut self, up: bool) {
        let Some(khz) = self.local_fm() else { return };
        let stations = &self.settings.fm_stations;
        let next = if up { stations.iter().copied().find(|s| *s > khz).or(stations.first().copied()) } else { stations.iter().rev().copied().find(|s| *s < khz).or(stations.last().copied()) };
        match next {
            Some(next) => self.fm_play(next),
            None if self.headphones == Some(true) => {
                if let Some(local) = &mut self.local {
                    local.out.push(LocalOut::Seek(up));
                }
            }
            None => self.fm_play(khz),
        }
    }

    /// The host's tuner stopped at this frequency after looking for the
    /// next station.
    pub fn fm_tuned(&mut self, khz: u32) {
        if self.local_fm().is_none() || self.local_fm() == Some(khz) || crate::fm::khz_of(&crate::fm::uri(khz)).is_none() {
            return;
        }
        let frequency = self.fm_name(khz);
        let Some(local) = &mut self.local else { return };
        local.asked.uri = crate::fm::uri(khz);
        local.url = local.asked.uri.clone();
        let uri = local.url.clone();
        let t = &mut self.local_zone().transport;
        t.artist = frequency;
        t.track_uri = uri;
        self.local_mark(Some(0.0));
        self.local_remember();
        self.refresh(|_| false);
    }

    /// The tuner stopped by itself, or never started: the room shows it
    /// paused, and Play tries again.
    pub(super) fn fm_stopped(&mut self) {
        let Some(local) = &mut self.local else { return };
        if local.fm().is_none() {
            return;
        }
        local.playing = false;
        local.held = false;
        local.out.push(LocalOut::Stop);
        self.local_mark(None);
    }

    fn local_level(&mut self) {
        let gain = self.local_gain();
        if let Some(local) = &mut self.local {
            local.out.push(LocalOut::Gain(gain));
        }
        self.place_local();
        self.dirty = true;
    }

    /// Begin a list with this, after the track playing if there is one.
    fn local_begin_list(&mut self, uri: &str, home: &str) {
        let Some(local) = &mut self.local else { return };
        let lone = !local.station && !local.url.is_empty() && local.url != REMEMBERED && local.fm().is_none();
        let now = if lone { local.asked.uri.clone() } else { String::new() };
        let body = serde_json::json!({ "uri": uri, "zone": home, "now_uri": now, "now_zone": local.home }).to_string();
        local.list_home = home.to_owned();
        self.local_post("/api/stream/queue".to_owned(), body, Ask::Begun);
    }

    /// Something chosen to play, or to add to the room's list.
    fn local_source(&mut self, value: &serde_json::Value) {
        let text = |k: &str| value.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let flag = |k: &str| value.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let uri = text("uri");
        if uri.is_empty() {
            return;
        }
        let home = Some(text("from_zone")).filter(|z| !z.is_empty()).unwrap_or_else(|| self.browse_room());
        let Some(local) = &mut self.local else { return };
        if flag("enqueue") {
            local.adding = home.clone();
            // What plays stays with the speaker it came by.
            if local.url.is_empty() {
                local.home = home.clone();
            }
            let next = flag("next");
            // A list the room only remembers is added to as well: its
            // session is made again first.
            if !local.queue.is_empty() || !local.session.is_empty() {
                let body = serde_json::json!({ "action": "add", "uri": uri, "zone": home, "next": next }).to_string();
                return self.local_step(Step::Edit(body));
            }
            return self.local_begin_list(&uri, &home);
        }
        // What the room has stays until the answer names something to
        // play (`local_take`): a source that is refused changes nothing.
        // The browsed item's own DIDL names what the backend's answer may
        // not: a lone track's artist and album, and a cover.
        let metadata = text("metadata");
        let title = Some(text("title")).filter(|t| !t.is_empty()).unwrap_or_else(|| didl_field(&metadata, "dc:title"));
        let artist = Some(didl_field(&metadata, "dc:creator")).filter(|a| !a.is_empty()).unwrap_or_else(|| didl_field(&metadata, "upnp:artist"));
        let album = didl_field(&metadata, "upnp:album");
        let art = Some(self.whole_art(text("art"), &home)).filter(|a| !a.is_empty()).unwrap_or_else(|| self.whole_art(didl_field(&metadata, "upnp:albumArtURI"), &home));
        let item = Item { uri, title, artist, album, art, metadata, ..Item::default() };
        // Play from Here: the page's list begins at this song.
        let start = text("start");
        // Of several things asked for one after the other the last is played,
        // whichever is answered last.
        if let Some(local) = &mut self.local {
            local.want(Awaited::default());
        }
        self.local_mark(None);
        // A single track played while the room holds a list goes into it.
        if start.is_empty() && !flag("replace") && self.local_play_in_list(&item, &home, flag("at_end")) {
            return;
        }
        self.local_stream(item, home, start);
    }

    /// The cover a browsed item names, made whole: a speaker's own path,
    /// which begins with a slash, is fetched from the speaker it was browsed
    /// through, or any speaker found (Sonora's artFrom). Any other path is a
    /// service's, and no speaker has the picture.
    fn whole_art(&self, raw: String, home: &str) -> String {
        if raw.starts_with("http://") || raw.starts_with("https://") {
            return raw;
        }
        if !raw.starts_with('/') {
            return String::new();
        }
        let host = self.zone(home).map(|z| z.host.clone()).filter(|h| !h.is_empty()).or_else(|| self.state.zones.iter().find(|z| !z.host.is_empty() && z.online).map(|z| z.host.clone()));
        match host {
            Some(host) => format!("http://{host}:1400{raw}"),
            None => String::new(),
        }
    }

    /// The rows of the room's list, numbered as a speaker's queue is.
    pub(super) fn local_queue_rows(&self) -> Vec<Entry> {
        let Some(local) = &self.local else { return Vec::new() };
        local.queue.iter().enumerate().map(|(i, item)| self.item_entry(item.clone(), None, Some(i + 1))).collect()
    }

    /// One of its rows, by its number.
    pub(super) fn local_row(&self, n: u32) -> Option<&Item> {
        self.local.as_ref()?.queue.get((n as usize).checked_sub(1)?)
    }

    /// Show song `n` of the list, which is on its way, at once and from its
    /// start. The answer takes a second or more, and a key that seemed to do
    /// nothing would be pressed again.
    pub(super) fn local_ahead(&mut self, n: u32) {
        let Some(item) = self.local_row(n).cloned() else { return };
        let system = self.local.as_ref().map(|local| self.generation_beside(local.list_room()).to_owned()).unwrap_or_default();
        self.picked = Some(Picked { over: Some(Box::default()), ..self.pick_song(LOCAL_UUID.to_owned(), n, item, system) });
        // (What Next can do goes by that song.)
        self.local_mark(None);
        self.sync_position();
        self.refresh(|_| false);
    }

    /// The song of one of its rows, for Info & Options.
    pub(super) fn local_queue_item(&self, n: u32) -> Option<Item> {
        let list = self.local.as_ref()?.list_room();
        self.local_row(n).map(|row| of_system(song_of(row), list))
    }

    /// A track taken out of the room's list (`n` from 1), or the list
    /// emptied, which stops the room.
    pub(super) fn local_edit(&mut self, remove: Option<u32>) {
        let Some(local) = &mut self.local else { return };
        if local.queue.is_empty() && local.session.is_empty() {
            return;
        }
        match remove {
            Some(n) => {
                let body = serde_json::json!({ "action": "remove", "index": n.saturating_sub(1) }).to_string();
                self.local_step(Step::Edit(body));
            }
            None => {
                // The room stops and holds nothing, whatever played or was
                // about to. The backend is told, for the session it keeps.
                local.let_go();
                local.drop_edits();
                local.put_down();
                local.out.push(LocalOut::Stop);
                local.url.clear();
                local.in_list = false;
                local.station = false;
                local.radio_session.clear();
                local.program = None;
                local.lapsed = None;
                local.offset = 0.0;
                local.drop_ahead();
                local.rest.clear();
                local.list_from = Item::default();
                local.relist(Vec::new(), None, None);
                let session = std::mem::take(&mut local.session);
                if !session.is_empty() {
                    let body = serde_json::json!({ "action": "clear" }).to_string();
                    self.local_post(format!("/api/stream/{}/queue", encode(&session)), body, Ask::Told);
                }
                self.local_zone().transport = nothing();
                self.refresh(|k| *k == Kind::Queue);
            }
        }
        self.local_mark(Some(0.0));
        // Emptied by the owner, the room has nothing to remember.
        self.local_remember();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod songs;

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
                Request::Get { path, .. } if path.starts_with("/api/stream/format") => None,
                Request::Get { token, .. } | Request::PostFor { token, .. } => Some(token),
                _ => None,
            })
            .expect("a request");
        assert!(app.local_reply(token, &Ok(body.to_owned())));
        // The format question a stream raises is the tests' of it alone.
        app.requests.retain(|r| !matches!(r, Request::Get { path, .. } if path.starts_with("/api/stream/format")));
    }

    /// As `answer`, keeping the format question the answer raises.
    fn answer_read(app: &mut App, body: &str) {
        let token = app
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                Request::Get { path, .. } if path.starts_with("/api/stream/format") => None,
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

    /// As `app`, in a house with an S1 and an S2 system.
    fn two_systems() -> App {
        let mut app = app();
        let system = |id: &str, generation: &str, room: &str| model::Household { id: id.into(), generation: generation.into(), zone_uuids: vec![room.into()], ..Default::default() };
        app.state.households = vec![system("Sonos_ONE", "S1", "RINCON_ONE"), system("Sonos_TWO", "S2", "RINCON_TWO")];
        app.services = serde_json::json!([{ "household": "Sonos_ONE", "in_use": [{ "id": 9, "name": "Tidewater Music" }, { "id": 12, "name": "Harbor Music" }] }]);
        app
    }

    /// There, with an album of the first's playing.
    fn an_album_of_s1() -> App {
        let mut app = two_systems();
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album?sid=9","title":"Album","from_zone":"RINCON_ONE"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/a","service":"Tidewater Music","session":"s1","index":0,"queue":[{"title":"One","sid":9},{"title":"Two","sid":9},{"title":"Three","sid":12},{"title":"Four","uri":"x-file-cifs://share/four.mp3"}]}"#);
        app
    }

    fn goes_to(app: &mut App, index: usize) {
        app.local_command("seek", &format!(r#"{{"track":{}}}"#, index + 1));
        answer(app, &format!(r#"{{"url":"/api/stream/audio/{index}","session":"s1","index":{index}}}"#));
    }

    #[test]
    fn every_song_of_a_list_is_named_by_its_own_service() {
        let mut app = an_album_of_s1();
        assert_eq!(app.source_name(), "Tidewater Music (S1)");
        // Only the answer that opened the list said the service.
        for (index, name) in [(1, "Tidewater Music (S1)"), (2, "Harbor Music (S1)"), (3, "Queue"), (0, "Tidewater Music (S1)")] {
            goes_to(&mut app, index);
            assert_eq!(app.source_name(), name, "song {index}");
        }
        // It is remembered as it is called, and whose it is goes without
        // saying in a house of one system.
        assert_eq!(app.settings.local_last.as_ref().unwrap().service, "Tidewater Music");
        app.state.households.pop();
        goes_to(&mut app, 1);
        assert_eq!(app.source_name(), "Tidewater Music");
        // With the services not read yet, it keeps the name it had.
        app.services = serde_json::Value::Null;
        goes_to(&mut app, 0);
        assert_eq!(app.source_name(), "Tidewater Music");
    }

    #[test]
    fn a_song_on_its_way_is_shown_with_its_own_service_and_none_of_the_last_ones_words() {
        let mut app = an_album_of_s1();
        let known = |app: &App| crate::audio_format::of(&app.controlled().unwrap().transport).is_some();
        let sounds = |app: &mut App| {
            let t = &mut app.local_zone().transport;
            (t.audio_pending, t.audio_codec, t.audio_lossless) = (false, "flac".to_owned(), Some(true));
        };
        sounds(&mut app);
        assert!(known(&app));
        for name in ["Tidewater Music (S1)", "Harbor Music (S1)", "Queue"] {
            app.local_command("transport/next", "{}");
            assert_eq!((app.source_name().as_str(), known(&app)), (name, false));
        }
        // A station of the other system's plays beside the list, and a song
        // of the list is picked.
        app.take_requests();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Harbor Mix","from_zone":"RINCON_TWO"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/r","service":"Tidewater Music","session":"r1","track":{"title":"Air","show":"Early","duration":200}}"#);
        sounds(&mut app);
        let line = |app: &App| {
            let t = &app.controlled().unwrap().transport;
            (now_lines::source_line(t, true, &app.say()), now_lines::station_of(t, &[]), app.now_lines(t)[0].clone(), known(app))
        };
        assert_eq!(line(&app), ("Tidewater Music (S2)".to_owned(), "Harbor Mix".to_owned(), "Air".to_owned(), true));
        app.push(Kind::Queue, "Queue".into(), None);
        app.act(Action::Jump(3), Kind::Queue);
        assert_eq!(line(&app), ("Harbor Music (S1)  \u{b7}  3 / 4".to_owned(), String::new(), "Three".to_owned(), false));
    }

    #[test]
    fn a_list_remembered_names_its_system_once_the_speakers_are_known() {
        let app = an_album_of_s1();
        let mut again = restarted(&app);
        again.services = app.services.clone();
        assert_eq!(again.source_name(), "Tidewater Music");
        let state = model::State { households: app.state.households.clone(), ..Default::default() };
        again.event(Event::Snapshot(Box::new(state)));
        assert_eq!(again.source_name(), "Tidewater Music (S1)");
    }

    #[test]
    fn a_song_is_of_the_service_its_answer_names() {
        // A mix saved from one service that plays songs of another's, first
        // to last: they are named so, and rated there.
        let mut app = two_systems();
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:mix?sid=9","title":"Mix","from_zone":"RINCON_ONE"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/a","service":"Harbor Music","sid":12,"session":"s1","index":0,"queue":[{"title":"One"},{"title":"Two"}]}"#);
        let of = |app: &App| (app.source_name(), app.local.as_ref().unwrap().sid);
        assert_eq!(of(&app), ("Harbor Music (S1)".to_owned(), 12));
        app.local_command("seek", r#"{"track":2}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/b","service":"Tidewater Music","sid":9,"session":"s1","index":1}"#);
        assert_eq!(of(&app), ("Tidewater Music (S1)".to_owned(), 9));
    }

    #[test]
    fn a_list_stays_with_the_system_it_came_from() {
        let mut app = an_album_of_s1();
        // A station of the other system's plays beside it.
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Mix","from_zone":"RINCON_TWO"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/r","service":"Tidewater Music","session":"r1","track":{"title":"Air","duration":200}}"#);
        assert_eq!(app.source_name(), "Tidewater Music (S2)");
        let memory = app.settings.local_last.clone().unwrap();
        assert_eq!((memory.home.as_str(), memory.list_home.as_str()), ("RINCON_TWO", "RINCON_ONE"));
        goes_to(&mut app, 1);
        assert_eq!(app.source_name(), "Tidewater Music (S1)");
        assert_eq!(app.local.as_ref().unwrap().home, "RINCON_ONE", "its rating is asked for there");
        assert_eq!(app.settings.local_last.as_ref().unwrap().list_home, "", "said once");
        // A song of the other system's goes into the list, and what plays
        // stays with its own.
        app.local_command("source", r#"{"uri":"x-sonos-http:song?sid=9","title":"Song","from_zone":"RINCON_TWO","enqueue":true}"#);
        let sent = app.take_requests();
        let Some(Request::PostFor { token, body, .. }) = sent.first() else { panic!("{sent:?}") };
        assert!(body.contains(r#""zone":"RINCON_TWO""#), "{body}");
        assert_eq!(app.local.as_ref().unwrap().home, "RINCON_ONE");
        // Its session is gone: the list is made again where it came from.
        assert!(app.local_reply(*token, &Err("gone".into())));
        let sent = app.take_requests();
        assert!(matches!(&sent[0], Request::PostFor { path, body, .. } if path == "/api/stream/rebuild" && body.contains(r#""zone":"RINCON_ONE""#)), "{sent:?}");
    }

    #[test]
    fn a_list_begun_with_the_song_that_plays_asks_for_each_where_it_came_from() {
        let mut app = two_systems();
        app.local_command("source", r#"{"uri":"x-sonos-http:one?sid=9","title":"One","from_zone":"RINCON_ONE"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/one","service":"Tidewater Music","track":{"title":"One","duration":200}}"#);
        app.local_command("source", r#"{"uri":"x-sonos-http:two?sid=9","title":"Two","from_zone":"RINCON_TWO","enqueue":true}"#);
        let sent = app.take_requests();
        let Some(Request::PostFor { path, body, .. }) = sent.iter().find(|r| matches!(r, Request::PostFor { .. })) else { panic!("{sent:?}") };
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!((path.as_str(), body["zone"].as_str(), body["now_zone"].as_str()), ("/api/stream/queue", Some("RINCON_TWO"), Some("RINCON_ONE")));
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
    fn the_sleep_timer_stops_the_player() {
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
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
        assert!(!app.controlled().unwrap().transport.is_playing);
    }

    #[test]
    fn a_report_of_the_position_never_sets_it_back() {
        let mut app = app();
        app.set_room(LOCAL_UUID.to_owned());
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.local_progress(12.0, 0.0, true);
        app.tick(0.8);
        let ticked = app.position;
        // The player's own reading, as far on as the clock here.
        app.local_progress(12.8, 0.0, true);
        assert!(app.position >= ticked - 0.01, "{} went back from {ticked}", app.position);
        assert!((app.position - 12.8).abs() < 0.01);
    }

    #[test]
    fn the_length_follows_sonoras_rule_for_what_the_audio_measures() {
        assert_eq!(track_length(0.0, 229.0), 229.0);
        assert_eq!(track_length(228.4, 229.0), 229.0, "close: the service's stays");
        assert_eq!(track_length(241.7, 229.0), 241.0, "otherwise the audio's");
        assert_eq!(track_length(229.6, 0.0), 229.0, "none said: the audio's");
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonos-http:a.mp3?sid=212"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","track":{"title":"Song A","artist":"Band","duration":0}}"#);
        assert_eq!(app.controlled().unwrap().transport.track_duration, UNSAID);
        app.local_progress(3.0, 229.6, true);
        assert_eq!(app.controlled().unwrap().transport.track_duration, "0:03:49");
    }

    #[test]
    fn volume_and_mute_stay_on_the_player() {
        let mut app = app();
        app.local_command("volume", r#"{"level":50}"#);
        app.local_command("mute", r#"{"muted":true}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.25), LocalOut::Gain(0.0)]);
        assert!(app.take_requests().is_empty());
        assert_eq!(app.settings().local_volume, 50);
        // Both are there after the app starts again (Sonora's saved level).
        let mut app = restarted(&app);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.0)]);
        assert!(app.controlled().unwrap().muted);
        app.local_command("mute", r#"{"muted":false}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.25)]);
    }

    #[test]
    fn the_players_own_volume_stays_where_it_was_put() {
        let mut app = app();
        app.skip_boot();
        app.event(crate::model::Event::Snapshot(Box::new(crate::sample::state())));
        app.set_room(LOCAL_UUID.to_owned());
        let (before, _) = app.volume().unwrap();
        app.input(Input::VolumeUp);
        let (level, _) = app.volume().unwrap();
        assert!(level > before);
        app.tick(4.0);
        app.event(crate::model::Event::Snapshot(Box::new(crate::sample::state())));
        assert_eq!(app.volume().unwrap().0, level, "no speaker has a say in it");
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

    /// The turns a step was posted with.
    fn turns(body: &str) -> Vec<usize> {
        serde_json::from_value(serde_json::from_str::<serde_json::Value>(body).unwrap()["turns"].clone()).unwrap()
    }

    /// The place of the list that is asked for, before any that come after it.
    /// The room is then as if it had been answered, where it was.
    fn jumped(app: &mut App) -> Option<usize> {
        let sent = app.take_requests();
        app.local.as_mut().unwrap().let_go();
        sent.into_iter().find_map(|r| match r {
            Request::Get { path, .. } => path.split("index=").nth(1).and_then(|n| n.parse().ok()),
            Request::PostFor { path, body, .. } if path.ends_with("/turn") => turns(&body).first().copied(),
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
            let sent = asked(app);
            let (token, path, posted) = sent.first().expect("the track is asked for");
            assert_eq!((path.as_str(), turns(posted)), ("/api/stream/s1/turn", vec![to]));
            assert!(app.local_reply(*token, &Ok(body.to_owned())));
        };
        app.local_ended(false);
        app.local_progress(95.0, 100.0, true);
        assert!(!app.controlled().unwrap().transport.can_next, "on its way to the last");
        assert_eq!(app.take_local_out(), vec![], "the last seconds are to go under it");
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
        assert!(app.local_save("Road Trip", ""));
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
        assert!(!path.contains("account"), "the service has only one: {path}");
        app.local_rate("1", 0);
        let sent = posted(&mut app);
        assert_eq!(sent[0].0, "/api/stream/rate");
        assert!(sent[0].1.contains(r#""item_id":"tr:42""#));
        // With two of them, the answer says whose the track is.
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:st1?sid=236&sn=7","title":"Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k2","session":"s10","service":"Harbor Radio","account":"7","track":{"title":"Song B","id":"tr:43","duration":200}}"#);
        assert!(app.local_rating_path().unwrap().ends_with("&account=7"));
        app.local_rate("1", 0);
        assert!(posted(&mut app).iter().any(|(path, body)| path == "/api/stream/rate" && body.contains(r#""account":"7""#)));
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

    /// An album of `tracks` playing its second track, as the backend lists it.
    fn listed_album(app: &mut App, tracks: usize) {
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:1004206calbum%3a77?sid=9","title":"Low Tide"}"#);
        let queue: Vec<String> = (0..tracks).map(|i| format!(r#"{{"id":"BQ:{}","title":"T{i}","artist":"The Gulls","album":"Low Tide","art":"/api/art?u=a{i}","uri":"tr:{i}","sid":9,"sn":"4","duration":"0:01:4{i}"}}"#, i + 1)).collect();
        answer(app, &format!(r#"{{"url":"/api/stream/audio/a","session":"s1","service":"Harbor Music","account":"4","index":1,"queue":[{}],"track":{{"title":"T1","artist":"The Gulls","album":"Low Tide","art":"/api/art?u=a1","id":"tr:1","duration":100}}}}"#, queue.join(",")));
        app.take_local_out();
    }

    /// The app started again with the settings `app` would have saved.
    fn restarted(app: &App) -> App {
        let saved = serde_json::to_string(app.settings()).unwrap();
        let mut app = App::new(serde_json::from_str(&saved).unwrap(), crate::device::TEST);
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        app
    }

    /// The requests out now, as method, path and body.
    fn asked(app: &mut App) -> Vec<(u64, String, String)> {
        app.take_requests().into_iter().filter_map(|r| match r {
            // The format question a stream raises is the tests' of it alone.
            Request::Get { path, .. } if path.starts_with("/api/stream/format") => None,
            Request::Get { token, path } => Some((token, path, String::new())),
            Request::PostFor { token, path, body } => Some((token, path, body)),
            _ => None,
        }).collect()
    }

    #[test]
    fn an_album_is_shown_paused_when_the_app_starts_again_and_play_takes_it_up_at_its_track() {
        let mut app = app();
        listed_album(&mut app, 3);
        assert!(app.take_settings_changed(), "kept for the next start");
        let mut app = restarted(&app);
        // Nothing starts by itself, and nothing is asked of the backend.
        assert!(asked(&mut app).is_empty());
        assert!(app.take_local_out().iter().all(|o| matches!(o, LocalOut::Gain(_))));
        let zone = app.controlled().unwrap();
        assert_eq!(zone.uuid, LOCAL_UUID);
        assert_eq!(zone.transport.state, "PAUSED_PLAYBACK");
        assert!(!zone.transport.is_playing);
        assert_eq!((zone.transport.title.as_str(), zone.transport.artist.as_str(), zone.transport.album.as_str()), ("T1", "The Gulls", "Low Tide"));
        assert_eq!(zone.transport.album_art_uri, "/api/art?u=a1");
        assert_eq!((zone.transport.track_number, zone.transport.queue_length), (2, 3));
        assert!(app.source_line().starts_with("Harbor Music"), "{}", app.source_line());
        assert_eq!(app.local_queue_rows().len(), 3);
        assert!(app.local_rating_path().unwrap().ends_with("&account=4"), "a rating goes to the account the track is from");
        // Play: the backend is given the list again, then asked for the track.
        app.local_command("transport/play", "");
        let sent = asked(&mut app);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        let body: serde_json::Value = serde_json::from_str(&sent[0].2).unwrap();
        assert_eq!(body["index"], 1);
        assert_eq!(body["rows"].as_array().unwrap().len(), 3);
        assert_eq!(body["rows"][2], serde_json::json!({ "uri": "tr:2", "sid": 9, "sn": "4", "title": "T2", "artist": "The Gulls", "album": "Low Tide", "art": "/api/art?u=a2", "duration": "0:01:42", "from_zone": "" }));
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2","index":1,"queue":[],"reason":""}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/jump?session=s2&index=1");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/b","session":"s2","index":1,"track":{"title":"T1","duration":100}}"#.to_owned())));
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/b".into())]);
        assert!(app.controlled().unwrap().transport.is_playing);
        assert_eq!(app.local_queue_rows().len(), 3);
        // Paused now, it is taken up where it was.
        app.local_command("transport/pause", "");
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause, LocalOut::Resume]);
    }

    #[test]
    fn the_tuner_remembered_from_before_keeps_its_cover() {
        let mut app = app();
        app.set_tuner();
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        let cover = |app: &App| app.cover_paths(app.controlled().unwrap());
        assert_eq!(cover(&app), [crate::fm::COVER_PATH]);
        let mut app = restarted(&app);
        app.set_tuner();
        assert_eq!(cover(&app), [crate::fm::COVER_PATH], "the tuner's cover, though nothing plays yet");
    }

    #[test]
    fn radio_and_a_station_are_shown_when_the_app_starts_again_and_play_asks_for_them_again() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        let mut app = restarted(&app);
        assert!(asked(&mut app).is_empty());
        let zone = app.controlled().unwrap();
        assert_eq!(app.now_lines(&zone.transport)[0], "Harbor FM");
        assert_eq!(zone.transport.state, "PAUSED_PLAYBACK");
        assert_eq!(app.source_line(), app.t(Key::SourceRadio));
        app.local_command("transport/play", "");
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream?uri=x-rincon-mp3radio%3A%2F%2Fexample.invalid%2Flive&zone=");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"http://example.invalid/live"}"#.to_owned())));
        assert_eq!(app.take_local_out().last(), Some(&LocalOut::Play("http://example.invalid/live".into())));
        // A station: its session went with the old backend, so its source.
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","artist":"Band","duration":200}}"#);
        let mut app = restarted(&app);
        assert_eq!(app.controlled().unwrap().transport.title, "Song A");
        app.local_command("transport/play", "");
        let sent = asked(&mut app);
        assert!(sent[0].1.starts_with("/api/stream?uri=x-sonosapi-radio"), "{}", sent[0].1);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/k2","session":"s10","track":{"title":"Song B","duration":200}}"#.to_owned())));
        assert!(app.controlled().unwrap().transport.can_next, "a station again");
    }

    #[test]
    fn a_list_too_long_to_keep_is_read_again_from_the_track_it_was_at() {
        let mut app = app();
        listed_album(&mut app, REMEMBERED_MOST + 1);
        let kept = app.settings().local_last.clone().unwrap();
        assert!(kept.rows.is_empty() && kept.listed);
        let mut app = restarted(&app);
        assert_eq!(app.controlled().unwrap().transport.title, "T1");
        app.local_command("transport/play", "");
        let sent = asked(&mut app);
        assert!(sent[0].1.starts_with("/api/stream?uri=x-rincon-cpcontainer") && sent[0].1.ends_with("&start=tr%3A1"), "{}", sent[0].1);
        // Still remembered so if the app starts once more before Play.
        app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
        assert!(app.settings().local_last.as_ref().unwrap().listed);
    }

    #[test]
    fn a_session_the_backend_has_lost_is_made_again_and_the_list_plays_on() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.take_requests();
        app.local_ended(false);
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), turns(&sent[0].2)), ("/api/stream/s1/turn", vec![2]));
        assert!(app.local_reply(sent[0].0, &Err("that album is no longer playing here".into())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2","index":1,"queue":[]}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), turns(&sent[0].2)), ("/api/stream/s2/turn", vec![2]));
        // A second failure is told, and not tried a third time.
        assert!(app.local_reply(sent[0].0, &Err("no".into())));
        assert!(asked(&mut app).is_empty());
        assert_eq!(app.toast_title, "This device can't play that");
        // What it had is still there, and Play tries again.
        assert_eq!(app.local_queue_rows().len(), 3);
        assert_eq!(app.controlled().unwrap().transport.title, "T1");
        app.local_command("transport/play", "");
        assert_eq!(asked(&mut app)[0].1, "/api/stream/jump?session=s2&index=1");
        // With the backend not answering at all, the same.
        let mut app = self::app();
        listed_album(&mut app, 3);
        app.local_command("transport/next", "");
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Err("timed out".into())));
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Err("timed out".into())));
        assert!(asked(&mut app).is_empty());
        assert_eq!(app.local_queue_rows().len(), 3);
    }

    fn state(app: &App) -> String {
        app.zone(LOCAL_UUID).unwrap().transport.state.clone()
    }

    /// The notice up, and none of it left.
    fn told(app: &mut App) -> (String, String) {
        let said = (app.toast_title.clone(), app.toast.clone());
        app.put_toast_away();
        app.toast_title.clear();
        said
    }

    const REFUSED: &str = r#"{"url":"","reason":"service-refused","service":"Tidewater Music","title":"High Tide","session":"s1"}"#;

    fn refusal_of(song: &str) -> (String, String) {
        ("That would not play".to_owned(), format!("This device could not play {song}. Tidewater Music does not allow Sonora to stream this outside of the Sonos ecosystem. Try streaming it directly to a Sonos player."))
    }

    #[test]
    fn what_comes_next_is_asked_for_with_the_turns_after_it() {
        let mut app = app();
        listed_album(&mut app, 5);
        let went = |app: &mut App| {
            let sent = asked(app);
            assert_eq!(sent[0].1, "/api/stream/s1/turn");
            app.local.as_mut().unwrap().let_go();
            turns(&sent[0].2)
        };
        asked(&mut app);
        app.local_ended(false);
        assert_eq!(went(&mut app), [2, 3, 4]);
        app.local_command("transport/next", "");
        assert_eq!(went(&mut app), [2, 3, 4]);
        app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
        app.local_ended(false);
        assert_eq!(went(&mut app), [2, 3, 4, 0, 1], "round from the start");
        app.local_command("playmode", r#"{"mode":"REPEAT_ONE"}"#);
        app.local_ended(false);
        assert_eq!(went(&mut app), [1]);
        app.local_command("transport/next", "");
        assert_eq!(went(&mut app), [2, 3, 4]);
        // The other way, the nearest first.
        app.local.as_mut().unwrap().index = Some(3);
        app.local_progress(1.0, 100.0, true);
        app.local_command("transport/previous", "");
        assert_eq!(went(&mut app), [2, 1, 0]);
        // A row picked by hand is that row and no other.
        app.local_command("seek", r#"{"track":5}"#);
        assert_eq!(asked(&mut app)[0].1, "/api/stream/jump?session=s1&index=4");
    }

    #[test]
    fn tracks_gone_past_are_told_of_by_name_and_a_service_that_refuses_once() {
        let mut app = app();
        listed_album(&mut app, 12);
        let comes = |app: &mut App, index: usize, passed: &str| {
            asked(app);
            app.local_ended(false);
            let sent = asked(app);
            assert!(app.local_reply(sent[0].0, &Ok(format!(r#"{{"url":"/api/stream/audio/{index}","session":"s1","index":{index},"passed":[{passed}]}}"#))));
            assert_eq!(app.zone(LOCAL_UUID).unwrap().transport.track_number, index as u32 + 1);
            told(app)
        };
        let refused = |song: &str| format!(r#"{{"title":"{song}","reason":"service-refused","service":"Tidewater Music"}}"#);
        // The first of several stands for them.
        assert_eq!(comes(&mut app, 3, &format!("{},{}", refused("High Tide"), refused("Low Water"))), refusal_of("High Tide"));
        assert_eq!(comes(&mut app, 5, &refused("Slack Water")), Default::default(), "that service has been told of");
        assert_eq!(comes(&mut app, 7, r#"{"title":"Neap","reason":"gone","service":"Tidewater Music"}"#).1, "This device could not play Neap. It is no longer there.");
        assert_eq!(comes(&mut app, 8, ""), Default::default());
        // One whose account plays elsewhere already is told of once as well.
        let limited = r#"{"title":"Spring Tide","reason":"stream-limit","service":"Harbor Music"}"#;
        assert_eq!(comes(&mut app, 9, limited).1, "This device could not play Spring Tide. This account is already playing on as many devices as its service allows. Stop it on one of them, then try again.");
        assert_eq!(comes(&mut app, 10, limited), Default::default());
        // Music chosen anew is told of anew, a list's first songs as well.
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:other?sid=9","title":"Other"}"#);
        answer(&mut app, &format!(r#"{{"url":"/api/stream/audio/z","session":"s2","index":1,"queue":[{{"title":"High Tide"}},{{"title":"Ebb"}}],"passed":[{}]}}"#, refused("High Tide")));
        assert_eq!(told(&mut app), refusal_of("High Tide"));
        assert_eq!(app.zone(LOCAL_UUID).unwrap().transport.title, "Ebb");
    }

    #[test]
    fn a_notice_of_a_track_gone_past_is_shown_to_its_end_in_every_language() {
        let mut fonts = crate::text::Fonts::new();
        let text = crate::text::TextStyle { size: 12.0, weight: 400, color: crate::color::Color::rgb(0xffffff) };
        for locale in crate::strings::LOCALES {
            let app = App::new(Settings { locale: locale.to_owned(), ..Default::default() }, crate::device::TEST);
            for reason in ["needs-speaker", "needs-queue", "needs-link", "service-refused", "protected", "gone", "stream-limit", "format"] {
                let words = app.local_unplayed_words(&Unplayed { title: "The Long Way Down to the Water (Live)".into(), reason: reason.into(), service: "Tidewater Music".into() });
                let shown = crate::view::message_lines(&mut fonts, &words, text).concat();
                assert_eq!(shown.replace(' ', ""), words.replace(' ', ""), "{locale}");
            }
        }
    }

    #[test]
    fn the_list_ends_in_the_rows_that_edit_it_save_it_and_clear_it() {
        let page = |app: &App| match app.top() {
            Screen::List(l) => (l.kind.clone(), l.entries.iter().map(|e| e.title.clone()).collect::<Vec<_>>(), l.message.clone(), l.focused().map(|e| e.title.clone()).unwrap_or_default()),
            _ => panic!("a page"),
        };
        let mut app = app();
        app.push(Kind::Queue, "Queue".into(), None);
        assert_eq!(page(&app), (Kind::Queue, vec![], "The Queue is empty.".into(), String::new()));
        assert!(!matches!(app.top(), Screen::List(l) if l.loading));
        app.pop();

        listed_album(&mut app, 4);
        app.take_requests();
        app.push(Kind::Queue, "Queue".into(), None);
        let (_, rows, message, on) = page(&app);
        assert_eq!((rows, message.as_str(), on.as_str()), (["T0", "T1", "T2", "T3", "", "Edit Queue", "Save Queue", "Clear Queue"].map(String::from).to_vec(), "", "T1"));

        // Under edit, a song's row asks what to do with that song.
        app.act(Action::QueueEdit, Kind::Queue);
        assert_eq!(page(&app).1[4..], ["", "Done"]);
        app.input(Input::WheelClockwise);
        app.input(Input::Select);
        let Screen::List(menu) = app.top() else { panic!("a menu") };
        assert_eq!((&menu.kind, menu.title.as_str(), menu.subject.as_ref().unwrap().id.as_str()), (&Kind::QueueRow(3), "T2", "tr:2"));
        app.act(Action::RemoveTrack(3), Kind::QueueRow(3));
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), sent[0].2.as_str()), ("/api/stream/s1/queue", r#"{"action":"remove","at":1,"index":2,"on":"tr:1"}"#));
        let left = r#"{"queue":[{"title":"T0","uri":"tr:0"},{"title":"T1","uri":"tr:1"},{"title":"T3","uri":"tr:3"}],"index":1,"playing":true}"#;
        assert!(app.local_reply(sent[0].0, &Ok(left.to_owned())));
        assert_eq!(page(&app).1, ["T0", "T1", "T3", "", "Done"], "still under edit");
        app.input(Input::Back);
        assert_eq!(page(&app).1[3..], ["", "Edit Queue", "Save Queue", "Clear Queue"]);

        app.take_local_out();
        app.act(Action::Open(Kind::ConfirmClear, "Clear Queue".into()), Kind::Queue);
        app.act(Action::ClearQueue, Kind::ConfirmClear);
        assert_eq!(app.take_local_out()[0], LocalOut::Stop, "at once");
        assert_eq!(page(&app), (Kind::Queue, vec![], "The Queue is empty.".into(), String::new()));
        // Nothing of what it played is left to be shown.
        let left = &app.controlled().unwrap().transport;
        assert_eq!((&left.title, &left.album_art_uri, &left.service_name, &left.track_duration), (&String::new(), &String::new(), &String::new(), &String::new()));
    }

    #[test]
    fn a_long_list_opens_at_the_song_playing() {
        let mut app = app();
        listed_album(&mut app, 150);
        app.take_requests();
        app.act(Action::Jump(130), Kind::Queue);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/b","session":"s1","index":129,"track":{"title":"T129","id":"tr:129"}}"#.to_owned())));
        app.push(Kind::Queue, "Queue".into(), None);
        let Screen::List(page) = app.top() else { panic!("a page") };
        assert_eq!((page.focused().unwrap().title.as_str(), page.focused().unwrap().mark, page.entries.len()), ("T129", Mark::Playing, 154));
    }

    #[test]
    fn a_song_picked_from_the_list_is_the_one_that_plays_and_is_shown_at_once() {
        let shown = |app: &App| (app.now_lines(&app.controlled().unwrap().transport)[0].clone(), app.position);
        let pick = |app: &mut App, n: u32| {
            app.push(Kind::Queue, "Queue".into(), None);
            app.act(Action::Jump(n), Kind::Queue);
            assert!(matches!(app.top(), Screen::Now));
        };
        let track = |n: usize| format!(r#"{{"url":"/api/stream/audio/{n}","session":"s2","index":{n},"track":{{"title":"T{n}","artist":"The Gulls","id":"tr:{n}"}}}}"#);

        // After a start the list is only remembered, and is given to the
        // backend first. The song it was at is not asked for as well.
        let mut app = app();
        listed_album(&mut app, 5);
        app.local_progress(30.0, 200.0, true);
        app.local_leaving();
        let mut app = restarted(&app);
        app.settings.local_last.as_mut().unwrap().resume = None;
        app.take_requests();
        pick(&mut app, 4);
        assert_eq!(shown(&app), ("T3".to_owned(), 0.0));
        // However long the answer takes.
        app.tick(6.0);
        assert_eq!(shown(&app), ("T3".to_owned(), 0.0));
        let sent = asked(&mut app);
        assert_eq!(sent.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["/api/stream/rebuild"]);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2"}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!(sent.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["/api/stream/jump?session=s2&index=3"]);
        app.take_local_out();
        assert!(app.local_reply(sent[0].0, &Ok(track(3))));
        assert_eq!(app.take_local_out()[0], LocalOut::Play("/api/stream/audio/3".into()));
        assert!(app.picked.is_none());
        assert_eq!((shown(&app).0.as_str(), app.zone(LOCAL_UUID).unwrap().transport.title.as_str()), ("T3", "T3"));

        // Paused, the song before is not heard again meanwhile. What is said
        // of it goes on under the one shown, and a level is set at once.
        app.local_progress(12.0, 200.0, true);
        app.local_command("transport/pause", "");
        app.take_local_out();
        app.take_requests();
        pick(&mut app, 1);
        assert_eq!(app.take_local_out(), []);
        app.local_progress(13.0, 200.0, false);
        app.local_command("volume", r#"{"level":31}"#);
        app.tick(1.0);
        assert_eq!((shown(&app), app.controlled().unwrap().volume), (("T0".to_owned(), 0.0), 31));
        assert_eq!(app.zone(LOCAL_UUID).unwrap().transport.title, "T3");
        assert_eq!(app.local_item().unwrap().title, "T0");
        // It is on its way, so the key doesn't ask for the one before.
        assert!(app.controlled().unwrap().transport.playing_state());
        // It can't be played: the room's own song is back.
        let sent = asked(&mut app);
        assert_eq!(sent.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["/api/stream/jump?session=s2&index=0"]);
        assert!(app.local_reply(sent[0].0, &Ok(REFUSED.to_owned())));
        app.tick(0.0);
        assert_eq!(shown(&app), ("T3".to_owned(), 13.0));
        assert!(!app.controlled().unwrap().transport.playing_state());
        // Nor is it shown any longer once the list is cleared.
        pick(&mut app, 2);
        assert!(app.now_shown() && shown(&app).0 == "T1");
        app.act(Action::ClearQueue, Kind::ConfirmClear);
        app.tick(0.0);
        assert!(!app.now_shown());
    }

    #[test]
    fn the_last_of_several_presses_counts_and_goes_on_from_the_one_before() {
        let said = |n: usize| Ok(format!(r#"{{"url":"/api/stream/audio/{n}","session":"s1","index":{n},"track":{{"title":"T{n}","artist":"The Gulls","id":"tr:{n}"}}}}"#));
        let shown = |app: &App| app.now_lines(&app.controlled().unwrap().transport)[0].clone();
        let at_home = |app: &App| {
            let Screen::List(home) = &app.stack[0] else { panic!("Home is under every page") };
            let row = home.entries.iter().find(|row| row.action == Action::Room(LOCAL_UUID.into())).unwrap();
            row.detail.split(" \u{b7} ").next().unwrap().to_owned()
        };
        // The one thing asked for: its token, and the places it names.
        let press = |app: &mut App, verb: &str| -> (u64, Vec<usize>) {
            app.local_command(verb, "{}");
            let sent = asked(app);
            assert_eq!((sent.len(), sent[0].1.as_str()), (1, "/api/stream/s1/turn"));
            (sent[0].0, turns(&sent[0].2))
        };
        let pick = |app: &mut App, n: usize| -> u64 {
            app.push(Kind::Queue, "Queue".into(), None);
            app.act(Action::Jump(n as u32 + 1), Kind::Queue);
            let sent = asked(app);
            assert_eq!(sent.iter().map(|s| s.1.clone()).collect::<Vec<_>>(), [format!("/api/stream/jump?session=s1&index={n}")]);
            sent[0].0
        };
        let mut app = app();
        listed_album(&mut app, 6);
        app.local_progress(30.0, 200.0, true);
        app.take_requests();
        app.take_local_out();

        // Next twice is two songs on, whichever answer comes first, and each
        // press shows where it goes at once, at Home as well.
        let (first, to) = press(&mut app, "transport/next");
        assert_eq!((to, shown(&app).as_str()), (vec![2, 3, 4, 5], "T2"));
        let (second, to) = press(&mut app, "transport/next");
        assert_eq!((to, shown(&app).as_str()), (vec![3, 4, 5], "T3"));
        assert_eq!((app.position, app.local_next_words().as_deref()), (0.0, Some("T4 \u{b7} The Gulls")));
        assert_eq!(at_home(&app), "T3");
        // The song playing may end meanwhile.
        app.local_ended(false);
        assert_eq!(asked(&mut app), []);
        assert!(app.local_reply(second, &said(3)));
        assert!(!app.local_reply(first, &said(2)));
        assert_eq!((shown(&app).as_str(), app.take_local_out()[0].clone()), ("T3", LocalOut::Play("/api/stream/audio/3".into())));

        // So does the last song chosen, and what follows and goes before is
        // told of that one.
        let early = pick(&mut app, 5);
        let late = pick(&mut app, 1);
        assert_eq!((shown(&app).as_str(), app.local_next_words().as_deref(), app.local_previous_words().as_deref()), ("T1", Some("T2 \u{b7} The Gulls"), Some("T0 \u{b7} The Gulls")));
        assert!(app.local_reply(late, &said(1)) && !app.local_reply(early, &said(5)));
        assert_eq!(app.zone(LOCAL_UUID).unwrap().transport.title, "T1");

        // Next and Previous go by a song that is only on its way.
        app.local_progress(30.0, 200.0, true);
        pick(&mut app, 3);
        let (token, to) = press(&mut app, "transport/previous");
        assert_eq!(to, [2, 1, 0]);
        app.tick(0.1);
        app.local_progress(31.0, 200.0, true);
        assert_eq!((shown(&app).as_str(), app.position), ("T2", 0.0));
        // One that can't be played gives way to the next that can, and where
        // none can to the one the room has, here as it is paused.
        assert!(app.local_reply(token, &said(1)));
        assert_eq!(shown(&app), "T1");
        app.local_command("transport/pause", "{}");
        let (token, _) = press(&mut app, "transport/next");
        assert_eq!(at_home(&app), "T2");
        assert!(app.local_reply(token, &Ok(r#"{"url":"","reason":"protected","title":"T2"}"#.into())));
        app.tick(0.1);
        assert_eq!((shown(&app).as_str(), at_home(&app).as_str()), ("T1", "T1"));
        let first = pick(&mut app, 0);
        app.take_local_out();
        app.local_command("transport/previous", "{}");
        assert_eq!((asked(&mut app), app.take_local_out()), (Vec::new(), Vec::new()));
        assert!(app.local_reply(first, &said(0)));

        // An edit answered meanwhile leaves a shuffle's turns in order: the
        // song playing has had its own.
        app.local_command("playmode", r#"{"mode":"SHUFFLE_NOREPEAT"}"#);
        app.take_requests();
        app.local_edit(Some(6));
        let edit = asked(&mut app)[0].0;
        let token = pick(&mut app, 3);
        let rows: Vec<String> = (0..5).map(|i| format!(r#"{{"id":"BQ:{}","title":"T{i}","artist":"The Gulls","uri":"tr:{i}","sid":9}}"#, i + 1)).collect();
        assert!(app.local_reply(edit, &Ok(format!(r#"{{"session":"s1","index":0,"playing":true,"queue":[{}]}}"#, rows.join(",")))));
        assert!(app.local_reply(token, &said(3)));
        let mut left = press(&mut app, "transport/next").1;
        left.sort();
        assert_eq!(left, [1, 2, 4]);
    }

    #[test]
    fn the_words_of_a_song_are_looked_up_once_the_room_is_on_it() {
        let mut app = app();
        listed_album(&mut app, 4);
        app.local_progress(30.0, 200.0, true);
        app.take_requests();
        let words = |sent: &[Request]| sent.iter().filter_map(|r| if let Request::Lyrics { song, .. } = r { Some(song.title.clone()) } else { None }).collect::<Vec<_>>();
        app.push(Kind::Lyrics, "Lyrics".into(), None);
        app.tick(0.1);
        assert_eq!(words(&app.take_requests()), [""; 0], "not before the owner has agreed to it");
        assert!(!app.dirty, "a page that asks stands still");
        app.settings.lyrics_agreed = true;
        app.tick(0.1);
        let playing = words(&app.take_requests());
        assert_eq!(playing.len(), 1);

        app.local_command("transport/next", "{}");
        app.tick(0.1);
        let sent = app.take_requests();
        assert_eq!(words(&sent), [""; 0]);
        let Screen::List(page) = app.top() else { panic!("the words are still open") };
        assert!(page.entries[0].waits, "their place is held meanwhile");
        let token = sent.iter().find_map(|r| if let Request::PostFor { token, .. } = r { Some(*token) } else { None }).unwrap();
        assert!(app.local_reply(token, &Ok(r#"{"url":"/api/stream/audio/2","session":"s1","index":2,"track":{"title":"T2","artist":"The Gulls","id":"tr:2","duration":102}}"#.into())));
        app.tick(0.1);
        assert_eq!(words(&app.take_requests()), ["T2"]);
    }

    #[test]
    fn info_asks_the_service_about_the_song_and_not_its_place_in_the_list() {
        let mut app = app();
        listed_album(&mut app, 4);
        app.take_requests();
        let (extended, item) = ("/api/services/9/extended?item=", "/api/services/9/item?item=");
        let mut about = |of: Option<Item>| -> Vec<String> {
            app.act(Action::OpenInfo(of.map(Box::new)), Kind::Queue);
            asked(&mut app).into_iter().map(|(_, path, _)| path).filter(|path| path.starts_with(extended) || path.starts_with(item)).collect()
        };
        assert_eq!(about(None), [format!("{extended}tr%3A1&zone=&account=4"), format!("{item}tr%3A1&zone=&account=4")]);
        let mut app = self::app();
        listed_album(&mut app, 4);
        app.push(Kind::Queue, "Queue".into(), None);
        app.act(Action::QueueEdit, Kind::Queue);
        app.input(Input::WheelClockwise);
        app.input(Input::Select);
        app.take_requests();
        for _ in 0..4 {
            app.input(Input::WheelClockwise);
        }
        app.input(Input::Select);
        let paths: Vec<String> = asked(&mut app).into_iter().map(|(_, path, _)| path).collect();
        assert!(paths.contains(&format!("{item}tr%3A2&zone=&account=4")), "{}", paths.len());
        // What the service says of it brings the address it is kept with.
        let page = app.info().unwrap();
        assert_eq!((page.title.as_str(), page.address().0.as_str(), page.sid), ("T2", "", 9));
        // One that has an address already keeps it.
        let row = Item { id: "BQ:1".into(), uri: "x-sonos-http:tr%3a9.mp3?sid=9".into(), service_id: Some(9), ..Item::default() };
        assert_eq!((song_of(&row).id, song_of(&row).uri), (row.id.clone(), row.uri.clone()));
        let row = Item { id: "BQ:1".into(), uri: "http://radio.example/live".into(), ..Item::default() };
        assert_eq!(song_of(&row).uri, row.uri);
    }

    #[test]
    fn with_nothing_left_that_plays_the_room_says_why_and_stops() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.take_requests();
        app.take_local_out();
        app.local_ended(false);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(REFUSED.to_owned())));
        assert_eq!(told(&mut app), refusal_of("High Tide"));
        assert_eq!(app.zone(LOCAL_UUID).unwrap().transport.title, "T1");
        assert_eq!(state(&app), "PAUSED_PLAYBACK");
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
        // Play begins the track that ended again.
        app.local_command("transport/play", "");
        assert_eq!(asked(&mut app)[0].1, "/api/stream/jump?session=s1&index=1");

        // Next pressed on a track leaves it playing.
        let mut app = self::app();
        listed_album(&mut app, 3);
        app.take_requests();
        app.local_command("transport/next", "");
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(REFUSED.to_owned())));
        assert_eq!(told(&mut app), refusal_of("High Tide"));
        assert_eq!((state(&app).as_str(), app.take_local_out()), ("PLAYING", vec![]));
        app.local_played_out();
        assert_eq!(state(&app), "PLAYING", "it says nothing of a track that is playing");
        // A row picked by hand has its page.
        app.local_command("seek", r#"{"track":3}"#);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(REFUSED.to_owned())));
        assert!(matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
        assert_eq!((state(&app).as_str(), app.take_local_out()), ("PLAYING", vec![]));
    }

    #[test]
    fn what_comes_after_a_crossfade_is_asked_for_again_once_nothing_is_heard() {
        // The next one is asked for while the last seconds of this one play.
        // They are heard, and nothing is said over them.
        let begun = || {
            let mut app = app();
            app.settings.local_crossfade = true;
            listed_album(&mut app, 3);
            app.take_requests();
            app.local_ending();
            let sent = asked(&mut app);
            app.local_progress(170.0, 180.0, true);
            app.take_local_out();
            (app, sent[0].0)
        };
        let (mut app, token) = begun();
        assert!(app.local_reply(token, &Ok(REFUSED.to_owned())));
        assert_eq!((state(&app).as_str(), told(&mut app)), ("PLAYING", Default::default()));
        app.local_progress(179.0, 180.0, true);
        assert!(asked(&mut app).is_empty());
        app.local_played_out();
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), turns(&sent[0].2)), ("/api/stream/s1/turn", vec![2]));
        assert!(app.local_reply(sent[0].0, &Ok(REFUSED.to_owned())));
        assert_eq!((state(&app).as_str(), told(&mut app)), ("PAUSED_PLAYBACK", refusal_of("High Tide")));
        app.local_played_out();
        assert!(asked(&mut app).is_empty(), "twice is enough");

        // One that is slow to come is waited for.
        let (mut app, token) = begun();
        app.local_played_out();
        assert_eq!(state(&app), "PLAYING");
        assert!(app.local_reply(token, &Ok(r#"{"url":"http://example.invalid/2.mp3","index":2,"session":"s1"}"#.to_owned())));
        assert_eq!(app.take_local_out(), vec![LocalOut::Follow("http://example.invalid/2.mp3".into()), LocalOut::Crossfade(false)]);
        assert_eq!(state(&app), "PLAYING");
    }

    #[test]
    fn next_does_nothing_at_the_end_of_a_list_that_ends() {
        for (mode, ends) in [("NORMAL", true), ("REPEAT_ONE", true), ("SHUFFLE_NOREPEAT", true), ("SHUFFLE_REPEAT_ONE", true), ("REPEAT_ALL", false), ("SHUFFLE", false)] {
            let mut app = app();
            listed_album(&mut app, 3);
            app.local_command("playmode", &format!(r#"{{"mode":"{mode}"}}"#));
            let local = app.local.as_mut().unwrap();
            local.index = local.turns().last().copied();
            app.local_mark(None);
            assert_eq!(app.controlled().unwrap().transport.can_go_next(), !ends, "{mode}");
            app.local.as_mut().unwrap().index = Some(app.local.as_ref().unwrap().turns()[1]);
            app.local_mark(None);
            assert!(app.controlled().unwrap().transport.can_go_next(), "{mode}, with one more to come");
        }
    }

    #[test]
    fn a_track_the_player_can_make_nothing_of_is_gone_past_too() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
        asked(&mut app);
        for nth in 1..FAILURES_MOST {
            app.local_ended(true);
            assert!(told(&mut app).1.starts_with("This device could not play T"));
            let sent = asked(&mut app);
            let next = turns(&sent[0].2)[0];
            assert!(app.local_reply(sent[0].0, &Ok(format!(r#"{{"url":"/api/stream/audio/{nth}","session":"s1","index":{next}}}"#))));
            asked(&mut app);
        }
        // Not without end: where so many fail, so will the rest.
        app.take_local_out();
        app.local_ended(true);
        assert!(asked(&mut app).is_empty());
        assert_eq!((state(&app).as_str(), app.take_local_out()), ("PAUSED_PLAYBACK", vec![LocalOut::Stop]));
        // One heard in between begins the count again.
        app.local.as_mut().unwrap().failures = FAILURES_MOST - 1;
        app.local_progress(5.0, 100.0, true);
        app.local_ended(true);
        assert_eq!(asked(&mut app)[0].1, "/api/stream/s1/turn");
    }

    #[test]
    fn a_track_taken_out_of_the_list_as_it_plays_gives_way_to_what_followed_it() {
        let taken_out = |mode: &str, place: usize| {
            let mut app = app();
            listed_album(&mut app, 4);
            app.local_command("playmode", &format!(r#"{{"mode":"{mode}"}}"#));
            app.local.as_mut().unwrap().index = Some(place);
            let after = app.local.as_mut().unwrap().next_turns(true).first().map(|next| format!("T{next}"));
            asked(&mut app);
            app.local_edit(Some(place as u32 + 1));
            let sent = asked(&mut app);
            let rows: Vec<String> = (0..4).filter(|i| *i != place).map(|i| format!(r#"{{"title":"T{i}","uri":"tr:{i}","sid":9}}"#)).collect();
            assert!(app.local_reply(sent[0].0, &Ok(format!(r#"{{"queue":[{}],"index":{},"playing":false}}"#, rows.join(","), place as i32 - 1))));
            let t = &app.zone(LOCAL_UUID).unwrap().transport;
            assert_eq!((t.track_number, t.queue_length, t.is_playing), (0, 3, true), "no row is the one playing");
            let said = app.local_next_words();
            app.local_ended(false);
            let next = asked(&mut app).first().map(|sent| turns(&sent.2));
            let title = next.as_ref().map(|turns| app.local.as_ref().unwrap().queue[turns[0]].title.clone());
            (after, title, said.map(|said| said.split(' ').next().unwrap().to_owned()), next, state(&app))
        };
        for place in 0..3 {
            let (after, title, said, turns, _) = taken_out("NORMAL", place);
            assert_eq!((&title, &said), (&after, &after), "{place}");
            assert_eq!(turns.unwrap(), (place..3).collect::<Vec<_>>());
        }
        let (_, title, _, _, state) = taken_out("NORMAL", 3);
        assert_eq!((title, state.as_str()), (None, "PAUSED_PLAYBACK"), "it was the last");
        assert_eq!(taken_out("REPEAT_ALL", 3).3.unwrap(), [0, 1, 2], "round from the start");
        for place in 0..4 {
            let (after, title, ..) = taken_out("SHUFFLE_NOREPEAT", place);
            assert_eq!(title, after, "{place}");
        }
    }

    #[test]
    fn info_stays_with_the_song_playing_once_it_is_out_of_the_list() {
        let mut app = app();
        listed_album(&mut app, 3);
        asked(&mut app);
        assert_eq!(app.local_item().unwrap().id, "tr:1");
        app.local_edit(Some(2));
        let sent = asked(&mut app);
        let left = r#"{"queue":[{"title":"T0","uri":"tr:0","sid":9},{"title":"T2","uri":"tr:2","sid":9}],"index":0,"playing":false}"#;
        assert!(app.local_reply(sent[0].0, &Ok(left.to_owned())));
        let item = app.local_item().unwrap();
        assert_eq!((item.title.as_str(), item.id.as_str(), item.sn.as_str()), ("T1", "tr:1", "4"), "and not the album it came with");
        // Started again, there is only what its service calls it.
        let item = restarted(&app).local_item().unwrap();
        assert_eq!((item.title.as_str(), item.uri.as_str(), item.id.as_str(), item.service_id, item.sn.as_str()), ("T1", "", "tr:1", Some(9), "4"));
        // With the next song, it is about that one.
        app.local_ended(false);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/b","session":"s1","index":1,"track":{"title":"T2","id":"tr:2"}}"#.to_owned())));
        assert_eq!(app.local_item().unwrap().id, "tr:2");
        // A station beside the list is itself.
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s1?sid=9","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/c","track":{"title":"Harbor FM"}}"#);
        assert_eq!(app.local_item().unwrap().title, "Harbor FM");
    }

    #[test]
    fn music_added_to_an_empty_room_waits_for_play_and_is_there_after_a_restart() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a1.mp3?sid=9","title":"One","enqueue":true}"#);
        answer(&mut app, r#"{"session":"s1","queue":[{"title":"One","uri":"tr:1","sid":9},{"title":"Two","uri":"tr:2","sid":9}],"index":-1,"playing":false}"#);
        assert!(app.take_local_out().is_empty() && asked(&mut app).is_empty());
        let t = &app.controlled().unwrap().transport;
        assert_eq!((t.state.as_str(), t.queue_length, t.track_number, t.next_press()), ("STOPPED", 2, 0, Some("play")));
        let mut app = restarted(&app);
        let t = &app.controlled().unwrap().transport;
        assert_eq!((t.state.as_str(), t.queue_length, t.track_number, t.next_press()), ("STOPPED", 2, 0, Some("play")));
        assert_eq!(app.now_lines(t)[0], app.t(Key::NoMusicNow));
        app.local_command("transport/play", "");
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2","index":-1,"queue":[]}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), turns(&sent[0].2)), ("/api/stream/s2/turn", vec![0, 1]));
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/k1","session":"s2","index":0}"#.to_owned())));
        assert_eq!((state(&app).as_str(), app.zone(LOCAL_UUID).unwrap().transport.title.as_str()), ("PLAYING", "One"));
    }

    #[test]
    fn the_tuner_plays_on_as_a_source_is_refused() {
        let mut app = app();
        app.set_tuner();
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        app.take_requests();
        app.take_local_out();
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:1006a?sid=9","title":"Night Train"}"#);
        answer(&mut app, r#"{"url":"","reason":"service-refused","service":"Tidewater Music"}"#);
        app.local_played_out();
        let zone = app.zone(LOCAL_UUID).unwrap();
        assert_eq!(zone.transport.state, "PLAYING");
        assert!(!app.take_local_out().contains(&LocalOut::Stop));
    }

    #[test]
    fn a_station_whose_session_is_lost_starts_again_from_its_source() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","duration":200}}"#);
        app.local_ended(false);
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/next?session=s9");
        assert!(app.local_reply(sent[0].0, &Err("that station is no longer playing here".into())));
        let sent = asked(&mut app);
        assert!(sent[0].1.starts_with("/api/stream?uri=x-sonosapi-radio"), "{}", sent[0].1);
        // A station that has run out is not asked over and over.
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/k2","session":"s10","track":{"title":"Song B","duration":200}}"#.to_owned())));
        app.local_ended(false);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"","reason":"ended","session":"s10"}"#.to_owned())));
        assert!(asked(&mut app).is_empty());
        assert_eq!(app.controlled().unwrap().transport.title, "Song B");
        assert_eq!(app.controlled().unwrap().transport.state, "PAUSED_PLAYBACK");
    }

    #[test]
    fn what_ended_or_failed_stays_in_the_room_and_play_starts_it_again() {
        // A stream that ends by itself, with nothing after it.
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.take_local_out();
        app.local_ended(false);
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
        let zone = app.controlled().unwrap();
        assert_eq!(app.now_lines(&zone.transport)[0], "Harbor FM");
        assert_eq!(zone.transport.state, "PAUSED_PLAYBACK");
        // The host has nothing to take up: the source is asked for again.
        app.local_command("transport/play", "");
        assert!(app.take_local_out().is_empty());
        let sent = asked(&mut app);
        assert!(sent[0].1.starts_with("/api/stream?uri=x-rincon-mp3radio"), "{}", sent[0].1);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"http://example.invalid/live"}"#.to_owned())));
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("http://example.invalid/live".into())]);
        // One that fails is told, and stays too.
        app.local_ended(true);
        assert!(matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
        let zone = app.zone(LOCAL_UUID).unwrap();
        assert_eq!(zone.transport.title, "Harbor FM");
        assert_eq!(zone.transport.state, "PAUSED_PLAYBACK");
        assert!(app.settings().local_last.is_some(), "and is there after a start");
        app.local_command("transport/play", "");
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-rincon-mp3radio"));
    }

    #[test]
    fn a_list_that_plays_out_keeps_its_last_track_and_play_starts_that_again() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.local.as_mut().unwrap().index = Some(2);
        app.take_requests();
        app.local_ended(false);
        assert!(asked(&mut app).is_empty());
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
        let zone = app.controlled().unwrap();
        assert_eq!((zone.transport.title.as_str(), zone.transport.track_number, zone.transport.queue_length), ("T1", 3, 3));
        assert_eq!(zone.transport.state, "PAUSED_PLAYBACK");
        app.local_command("transport/play", "");
        assert!(app.take_local_out().is_empty(), "the host has nothing to take up");
        assert_eq!(asked(&mut app)[0].1, "/api/stream/jump?session=s1&index=2");
    }

    #[test]
    fn a_source_that_is_refused_leaves_what_the_room_had() {
        let mut app = app();
        listed_album(&mut app, 3);
        let before = app.settings().local_last.clone();
        app.local_command("source", r#"{"uri":"x-file-cifs://share/a.mp3","title":"A File"}"#);
        answer(&mut app, r#"{"url":"","reason":"needs-speaker"}"#);
        assert!(app.take_local_out().is_empty(), "what plays is left playing");
        let zone = app.zone(LOCAL_UUID).unwrap();
        assert_eq!((zone.transport.title.as_str(), zone.transport.queue_length), ("T1", 3));
        assert!(zone.transport.is_playing);
        assert_eq!(app.settings().local_last, before);
        // And the album goes on to its next track when this one ends.
        app.local_ended(false);
        assert_eq!(turns(&asked(&mut app)[0].2), [2]);
        // A source that plays takes its place; the list waits beside it.
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor FM"}"#);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"http://example.invalid/live"}"#.to_owned())));
        let zone = app.zone(LOCAL_UUID).unwrap();
        assert_eq!((zone.transport.title.as_str(), zone.transport.queue_length, zone.transport.source.as_str()), ("Harbor FM", 3, "radio"));
        assert_eq!(app.local_queue_rows().len(), 3);
    }

    #[test]
    fn a_station_plays_beside_the_list_and_a_row_of_the_list_returns_to_it() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.local_command("playmode", r#"{"mode":"REPEAT_ALL"}"#);
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"r9","track":{"title":"Song A","duration":200}}"#);
        let t = app.controlled().unwrap().transport.clone();
        assert_eq!((t.title.as_str(), t.queue_length, t.source.as_str()), ("Song A", 3, "radio"));
        assert!(!t.can_shuffle && !t.can_repeat && t.can_next, "the modes are the list's, kept for it");
        assert_eq!((t.play_mode.as_str(), t.queue_play_mode.as_str()), ("NORMAL", "REPEAT_ALL"));
        assert!(!t.media_uri.starts_with("x-rincon-queue:"));
        // Next is the station's own.
        app.local_command("transport/next", "");
        assert_eq!(asked(&mut app)[0].1, "/api/stream/next?session=r9");
        // A row of the list: back in it, on the list's own session.
        app.local_command("seek", r#"{"track":3}"#);
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/jump?session=s1&index=2");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/c","session":"s1","index":2,"track":{"title":"T2","duration":100}}"#.to_owned())));
        let t = app.controlled().unwrap().transport.clone();
        assert_eq!((t.title.as_str(), t.track_number, t.source.as_str(), t.play_mode.as_str()), ("T2", 3, "queue", "REPEAT_ALL"));
        assert!(t.can_shuffle && t.media_uri.starts_with("x-rincon-queue:"));
        // The list's Next again, round with repeat, not the station's.
        app.local_command("transport/next", "");
        let sent = asked(&mut app);
        assert_eq!((sent[0].1.as_str(), turns(&sent[0].2)), ("/api/stream/s1/turn", vec![0, 1, 2]));
        // Remembered beside the station, Play after a start is the station.
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k2","session":"r10","track":{"title":"Song B","duration":200}}"#);
        let mut app = restarted(&app);
        assert_eq!(app.controlled().unwrap().transport.queue_length, 3);
        app.local_command("transport/play", "");
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-sonosapi-radio"));
    }

    #[test]
    fn play_now_on_a_track_while_a_list_is_held_plays_it_within_the_list() {
        let mut app = app();
        listed_album(&mut app, 3);
        let track = r#"{"uri":"x-sonos-http:tr%3a9.mp3?sid=9","title":"New One","metadata":"<DIDL-Lite><item><upnp:class>object.item.audioItem.musicTrack</upnp:class></item></DIDL-Lite>"}"#;
        app.local_command("source", track);
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/s1/queue");
        assert!(sent[0].2.contains(r#""action":"add""#) && sent[0].2.contains(r#""next":true"#), "{}", sent[0].2);
        let rows: Vec<String> = ["T0", "T1", "New One", "T2"].iter().map(|t| format!(r#"{{"title":"{t}"}}"#)).collect();
        assert!(app.local_reply(sent[0].0, &Ok(format!(r#"{{"queue":[{}],"index":1,"playing":true,"session":"s1"}}"#, rows.join(",")))));
        // Played from its place, after the track that was playing.
        assert_eq!(asked(&mut app)[0].1, "/api/stream/jump?session=s1&index=2");
        assert_eq!(app.local_queue_rows().len(), 4);
        // A list that will not take it: the track plays on its own.
        app.local_command("source", track);
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Err("that album is no longer playing here".into())));
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-sonos-http"));
        // An album is no single track: it is a list of its own.
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:other","title":"Other"}"#);
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-rincon-cpcontainer"));
    }

    #[test]
    fn a_shuffled_list_opens_on_a_track_at_random() {
        let mut app = app();
        app.local_command("playmode", r#"{"mode":"SHUFFLE_NOREPEAT"}"#);
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album","title":"Album"}"#);
        let queue: Vec<String> = (0..8).map(|i| format!(r#"{{"title":"T{i}"}}"#)).collect();
        answer(&mut app, &format!(r#"{{"url":"/api/stream/audio/a","session":"s1","index":0,"queue":[{}],"track":{{"title":"T0","duration":100}}}}"#, queue.join(",")));
        assert!(app.take_local_out().is_empty(), "the first answer waits");
        let sent = asked(&mut app);
        let at: usize = sent[0].1.split("index=").nth(1).unwrap().parse().unwrap();
        assert!(at > 0 && sent[0].1.starts_with("/api/stream/jump?session=s1"), "{}", sent[0].1);
        assert!(app.local_reply(sent[0].0, &Ok(format!(r#"{{"url":"/api/stream/audio/r","session":"s1","index":{at},"track":{{"title":"T{at}","duration":100}}}}"#))));
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/r".into())]);
        let t = app.controlled().unwrap().transport.clone();
        assert_eq!((t.title, t.queue_length, t.track_number), (format!("T{at}"), 8, at as u32 + 1));
        // The shuffled order begins there.
        assert_eq!(app.local.as_ref().unwrap().order[0], at);
        // A track at random that will not play: the first answer plays.
        let mut app = self::app();
        app.local_command("playmode", r#"{"mode":"SHUFFLE"}"#);
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album","title":"Album"}"#);
        answer(&mut app, &format!(r#"{{"url":"/api/stream/audio/a","session":"s1","index":0,"queue":[{}]}}"#, queue.join(",")));
        let sent = asked(&mut app);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"","reason":"service-refused","session":"s1"}"#.to_owned())));
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/a".into())]);
        // Play from Here begins where it is asked to.
        app.local_command("source", r#"{"uri":"x-rincon-cpcontainer:album","title":"Album","start":"tr:3"}"#);
        answer(&mut app, &format!(r#"{{"url":"/api/stream/audio/d","session":"s2","index":3,"queue":[{}]}}"#, queue.join(",")));
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("/api/stream/audio/d".into())]);
    }

    #[test]
    fn next_on_a_station_with_nothing_more_keeps_the_song_playing() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","duration":200}}"#);
        app.take_local_out();
        app.local_command("transport/next", "");
        answer(&mut app, r#"{"url":"","reason":"ended","session":"s9"}"#);
        assert!(app.take_local_out().is_empty(), "the song plays on");
        assert!(app.controlled().unwrap().transport.is_playing);
        assert!(!matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
        // At the song's own end, the room stops.
        app.local_ended(false);
        answer(&mut app, r#"{"url":"","reason":"ended","session":"s9"}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
    }

    #[test]
    fn previous_goes_back_a_track_only_at_the_start_of_one_and_otherwise_to_its_top() {
        let mut app = app();
        listed_album(&mut app, 3);
        app.local_progress(1.5, 100.0, true);
        app.local_command("transport/previous", "");
        assert_eq!(jumped(&mut app), Some(0), "barely begun: the track before");
        app.local_progress(42.0, 100.0, true);
        app.local_command("transport/previous", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::SeekTo(0.0)]);
        assert!(asked(&mut app).is_empty());
        // The first track, a lone track, and a station's song go to their top.
        app.local.as_mut().unwrap().index = Some(0);
        app.local_progress(1.0, 100.0, true);
        app.local_command("transport/previous", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::SeekTo(0.0)]);
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","duration":200}}"#);
        app.take_local_out();
        assert!(app.controlled().unwrap().transport.can_previous, "offered outside a list");
        app.local_command("transport/previous", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::SeekTo(0.0)]);
        // Not on a live stream.
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s2?sid=254","title":"Live"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k2","track":{"duration":0}}"#);
        assert!(!app.controlled().unwrap().transport.can_previous);
    }

    #[test]
    fn the_seek_bar_and_a_lyric_line_move_within_a_track_with_a_length() {
        let mut app = app();
        listed_album(&mut app, 3);
        let t = app.controlled().unwrap().transport.clone();
        assert!(t.can_seek && crate::now_lines::seekable(&t));
        app.local_command("seek", r#"{"position":"0:01:05"}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::SeekTo(65.0)]);
        assert_eq!(app.controlled().unwrap().transport.rel_time, "0:01:05");
        app.act(Action::SeekTo(30.0), Kind::Lyrics);
        assert_eq!(app.take_local_out(), vec![LocalOut::SeekTo(30.0)]);
        assert!(app.take_requests().is_empty(), "nothing goes to a speaker");
        // A live stream has no place to move to.
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Live"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.take_local_out();
        assert!(!app.controlled().unwrap().transport.can_seek);
        app.local_command("seek", r#"{"position":"0:01:05"}"#);
        assert!(app.take_local_out().is_empty());
        // Nor does a track only remembered.
        let mut app = restarted(&{
            let mut app = self::app();
            listed_album(&mut app, 3);
            app
        });
        assert!(!app.controlled().unwrap().transport.can_seek);
        app.local_command("seek", r#"{"position":"0:00:30"}"#);
        assert!(app.take_local_out().iter().all(|o| matches!(o, LocalOut::Gain(_))));
    }

    #[test]
    fn a_stations_playlist_plays_its_entries_in_turn() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/pls","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/preroll","urls":["http://example.invalid/preroll","http://example.invalid/live","http://example.invalid/mirror"]}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("http://example.invalid/preroll".into())]);
        // The pre-roll ends, and the stream follows it.
        app.local_ended(false);
        assert_eq!(app.take_local_out(), vec![LocalOut::Follow("http://example.invalid/live".into())]);
        assert!(app.controlled().unwrap().transport.is_playing);
        // A dead entry gives way to the next, and nothing is said.
        app.local_ended(true);
        assert_eq!(app.take_local_out(), vec![LocalOut::Play("http://example.invalid/mirror".into())]);
        assert!(!matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
        // With none left, as any stream that ends.
        app.local_ended(false);
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
    }

    #[test]
    fn a_restart_while_playing_takes_up_the_track_where_it_was() {
        let mut app = app();
        app.now_utc = 1_000_000;
        listed_album(&mut app, 3);
        app.local_progress(42.0, 100.0, true);
        app.local_leaving();
        let mut app = restarted(&app);
        app.now_utc = 1_000_000 + 60;
        // Nothing until the household is known.
        assert!(asked(&mut app).is_empty());
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2","index":1,"queue":[]}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/jump?session=s2&index=1");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/b","session":"s2","index":1,"track":{"title":"T1","duration":100}}"#.to_owned())));
        let out = app.take_local_out();
        assert_eq!(&out[out.len() - 2..], [LocalOut::Play("/api/stream/audio/b".into()), LocalOut::SeekTo(42.0)]);
        assert!(app.controlled().unwrap().transport.is_playing);
        // Too long after, or paused when the app went: it stays paused.
        for (later, playing) in [(RESUME_FOR + 1, true), (60, false)] {
            let mut app = self::app();
            app.now_utc = 1_000_000;
            listed_album(&mut app, 3);
            app.local_progress(42.0, 100.0, playing);
            app.local_leaving();
            let mut app = restarted(&app);
            app.now_utc = 1_000_000 + later;
            app.event(Event::Snapshot(Box::new(crate::sample::state())));
            assert!(asked(&mut app).is_empty());
            assert_eq!(app.controlled().unwrap().transport.state, "PAUSED_PLAYBACK");
        }
    }

    #[test]
    fn a_restart_while_a_station_plays_puts_its_song_back() {
        let mut app = app();
        app.now_utc = 1_000_000;
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","session":"s9","track":{"title":"Song A","artist":"Band","duration":200}}"#);
        app.local_progress(80.0, 200.0, true);
        app.local_leaving();
        let mut app = restarted(&app);
        app.now_utc = 1_000_000 + 30;
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        let sent = asked(&mut app);
        assert!(sent[0].1.starts_with("/api/stream?uri=x-sonosapi-radio"));
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"url":"/api/stream/audio/k2","session":"s10","track":{"title":"Song B","duration":180}}"#.to_owned())));
        let out = app.take_local_out();
        assert_eq!(&out[out.len() - 2..], [LocalOut::Play("/api/stream/audio/k1".into()), LocalOut::SeekTo(80.0)]);
        let t = app.controlled().unwrap().transport.clone();
        assert_eq!((t.title.as_str(), t.artist.as_str()), ("Song A", "Band"));
        // The station carries on after it.
        app.local_ended(false);
        assert_eq!(asked(&mut app)[0].1, "/api/stream/next?session=s10");
    }

    #[test]
    fn a_songs_address_that_no_longer_answers_after_a_restart_gives_way_to_the_stations_next() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-radio:s1?sid=9","title":"Morning Mix"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k2","session":"s10","track":{"title":"Song B","duration":180}}"#);
        app.local.as_mut().unwrap().retaken = true;
        app.take_requests();
        app.local_ended(true);
        assert!(!matches!(app.top(), Screen::List(l) if matches!(l.kind, Kind::LocalRefused(_))));
        assert!(app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path == "/api/stream/next?session=s10")));
    }

    #[test]
    fn radio_paused_a_while_is_asked_for_again_and_a_track_is_taken_up_where_it_was() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live","title":"Harbor FM"}"#);
        answer(&mut app, r#"{"url":"http://example.invalid/live"}"#);
        app.take_local_out();
        app.local_command("transport/pause", "");
        app.now_utc += LIVE_PAUSE - 1;
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause, LocalOut::Resume]);
        app.local_command("transport/pause", "");
        app.now_utc += 600;
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-rincon-mp3radio"));
        // A track has a place to go back to, however long the pause.
        let mut app = self::app();
        listed_album(&mut app, 3);
        app.take_requests();
        app.local_command("transport/pause", "");
        app.now_utc += 600;
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause, LocalOut::Resume]);
        assert!(asked(&mut app).is_empty());
    }

    #[test]
    fn a_list_only_remembered_is_edited_and_added_to_on_a_session_made_for_it() {
        let mut app = app();
        listed_album(&mut app, 3);
        let mut app = restarted(&app);
        app.local_edit(Some(3));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s2","index":1,"queue":[]}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/s2/queue");
        assert!(sent[0].2.contains(r#""action":"remove""#) && sent[0].2.contains(r#""index":2"#), "{}", sent[0].2);
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"index":1,"queue":[{"title":"T0","uri":"tr:0","sid":9},{"title":"T1","uri":"tr:1","sid":9}]}"#.to_owned())));
        assert_eq!(app.local_queue_rows().len(), 2);
        assert!(app.take_local_out().iter().all(|o| matches!(o, LocalOut::Gain(_))), "an edit starts nothing");
        assert_eq!(app.settings().local_last.as_ref().unwrap().rows.len(), 2);
        // Added to after another start: the list is kept, not begun anew.
        let mut app = restarted(&app);
        app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a9.mp3?sid=9","enqueue":true}"#);
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/rebuild");
        assert!(app.local_reply(sent[0].0, &Ok(r#"{"session":"s3","index":1,"queue":[]}"#.to_owned())));
        let sent = asked(&mut app);
        assert_eq!(sent[0].1, "/api/stream/s3/queue");
        assert!(sent[0].2.contains(r#""action":"add""#), "{}", sent[0].2);
    }

    #[test]
    fn a_list_the_owner_empties_is_not_remembered() {
        let mut app = app();
        listed_album(&mut app, 3);
        assert!(app.settings().local_last.is_some());
        app.local_edit(None);
        assert!(app.settings().local_last.is_none());
        let app = restarted(&app);
        assert_eq!(app.controlled().unwrap().transport.state, "STOPPED");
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

    /// The format question out now: its path, answered with `read`.
    fn format(app: &mut App, read: serde_json::Value) -> String {
        let (token, path) = app
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                Request::Get { token, path } if path.starts_with("/api/stream/format") => Some((token, path)),
                _ => None,
            })
            .expect("the format asked for");
        assert!(app.local_reply(token, &Ok(read.to_string())));
        path
    }

    #[test]
    fn this_device_shows_the_format_the_backend_reads_from_the_stream() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a1.flac?sid=9","title":"Low Tide"}"#);
        answer_read(&mut app, r#"{"url":"/api/stream/audio/k1","track":{"title":"Low Tide","duration":229,"mime":"audio/flac"}}"#);
        // Nothing shows while the stream is read, so the tags arrive together.
        let t = app.controlled().unwrap().transport.clone();
        assert!(t.audio_pending && crate::audio_format::of(&t).is_none());
        let path = format(&mut app, serde_json::json!({"codec": "flac", "bitrate": 1411.2, "sample_rate": 96000, "bit_depth": 24, "lossless": true, "variable": false}));
        assert_eq!(path, "/api/stream/format?url=%2Fapi%2Fstream%2Faudio%2Fk1&duration=229");
        let t = app.controlled().unwrap().transport.clone();
        assert!(!t.audio_pending);
        let shown = crate::audio_format::of(&t).expect("tags");
        assert_eq!((shown.codec, shown.kbps, shown.bits, shown.khz), ("FLAC", 1411, 24.0, 96.0));
    }

    #[test]
    fn a_station_whose_first_address_says_nothing_is_read_at_the_next() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/reggae","title":"Harbor Reggae"}"#);
        answer_read(&mut app, r#"{"url":"http://example.invalid/a","urls":["http://example.invalid/a","http://example.invalid/b"],"track":{"bitrate":128}}"#);
        format(&mut app, serde_json::json!({}));
        assert!(app.controlled().unwrap().transport.audio_pending, "still being read");
        let path = format(&mut app, serde_json::json!({"codec": "mp3", "bitrate": 128}));
        assert!(path.starts_with("/api/stream/format?url=http%3A%2F%2Fexample.invalid%2Fb"), "{path}");
        let shown = crate::audio_format::of(&app.controlled().unwrap().transport).expect("tags");
        assert_eq!((shown.codec, shown.kbps), ("MP3", 128));
    }

    #[test]
    fn a_stream_that_cannot_be_read_shows_what_the_service_said() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonos-http:tr%3a2.mp3?sid=9","title":"Song"}"#);
        answer_read(&mut app, r#"{"url":"/api/stream/audio/k2","track":{"title":"Song","duration":200,"mime":"audio/mpeg","bitrate":256}}"#);
        format(&mut app, serde_json::json!({}));
        let shown = crate::audio_format::of(&app.controlled().unwrap().transport).expect("tags");
        assert_eq!((shown.codec, shown.kbps), ("MP3", 256));
    }

    #[test]
    fn a_radio_address_on_this_device_reads_as_cr300_reads_one() {
        // Only a service's broadcast has a line for its stream's text on
        // Now Playing; a station played by its own address has its name.
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/reggae","title":"Harbor Reggae"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k7","upstream":"http://example.invalid/reggae"}"#);
        app.take_requests();
        app.tick(1.0);
        app.tick(2.5);
        title(&mut app, "Night Tide - Low Sun");
        let t = app.controlled().unwrap().transport.clone();
        assert_eq!(t.stream_content, "Night Tide - Low Sun");
        assert_eq!(app.now_lines(&t), ["Harbor Reggae".to_owned(), String::new(), String::new()]);
        assert_eq!(app.summary(&t), "Harbor Reggae");
    }

    #[test]
    fn a_radio_stream_on_this_device_shows_what_the_stream_says_is_on() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s100?sid=254&flags=8224","title":"Harbor Reggae"}"#);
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
    fn titles_come_from_the_address_of_a_station_that_is_on() {
        let next_title = |app: &mut App, said: &str| {
            app.take_requests();
            app.tick(2.0);
            assert!(app.take_requests().is_empty(), "not at once");
            app.tick(1.5);
            title(app, said)
        };
        // A greeting that names nothing, asked about until it is left alone,
        // and then the station.
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s100?sid=254&flags=8224","title":"Harbor Reggae"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","urls":["/api/stream/audio/k1","/api/stream/audio/k2","/api/stream/audio/k3"],"upstream":"http://example.invalid/hello"}"#);
        next_title(&mut app, "");
        for _ in 0..2 {
            app.tick(10.0);
            title(&mut app, "");
        }
        app.tick(30.0);
        assert!(app.take_requests().is_empty());
        app.local_progress(8.0, 9.0, true);
        assert_eq!(app.controlled().unwrap().transport.track_duration, "0:00:09");
        app.local_ended(false);
        assert_eq!(app.controlled().unwrap().transport.track_duration, "", "the greeting's length went with it");
        assert_eq!(next_title(&mut app, "Night Tide - Low Sun"), "/api/stream/title?url=%2Fapi%2Fstream%2Faudio%2Fk2&station=Harbor%20Reggae");
        assert_eq!(app.now_lines(&app.controlled().unwrap().transport)[1], "Night Tide - Low Sun");
        // The next one after a failure, with a question about the last still
        // out: its answer is dropped.
        app.tick(10.0);
        let stale = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, .. } => Some(token), _ => None }).unwrap();
        app.local_ended(true);
        assert!(app.local_reply(stale, &Ok(r#"{"title":"Old Song"}"#.to_owned())));
        assert_eq!(app.now_lines(&app.controlled().unwrap().transport)[1], "Night Tide - Low Sun");
        assert!(next_title(&mut app, "Night Tide - Shoreline").contains("audio%2Fk3"));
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

    #[test]
    fn a_lone_tracks_artist_album_and_cover_come_from_its_own_metadata() {
        let mut app = app();
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.set_room(LOCAL_UUID.to_owned());
        let host = app.state.zones.iter().find(|z| z.uuid != LOCAL_UUID && !z.host.is_empty()).unwrap().host.clone();
        let didl = r#"<DIDL-Lite><item><dc:title>Low Tide</dc:title><dc:creator>The Gulls &amp; Co</dc:creator><upnp:album>Shore</upnp:album><upnp:albumArtURI>/getaa?s=1&amp;u=x</upnp:albumArtURI><upnp:class>object.item.audioItem.musicTrack</upnp:class></item></DIDL-Lite>"#;
        let body = serde_json::json!({ "uri": "x-sonos-http:tr%3a5.mp3?sid=9", "metadata": didl, "title": "" }).to_string();
        app.local_command("source", &body);
        answer(&mut app, r#"{"url":"/api/stream/audio/k5","track":{"duration":200}}"#);
        let t = &app.controlled().unwrap().transport;
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_str()), ("Low Tide", "The Gulls & Co", "Shore"));
        assert_eq!(t.album_art_uri, format!("http://{host}:1400/getaa?s=1&u=x"));
        assert_eq!(app.whole_art("pictures/heart.png".to_owned(), ""), "", "a service's own path");
        // What the backend says comes first.
        app.local_command("source", &body);
        answer(&mut app, r#"{"url":"/api/stream/audio/k6","track":{"title":"Low Tide","artist":"Harbor","art":"http://example.invalid/a.jpg","duration":200}}"#);
        let t = &app.controlled().unwrap().transport;
        assert_eq!((t.artist.as_str(), t.album_art_uri.as_str()), ("Harbor", "http://example.invalid/a.jpg"));
        assert_eq!(didl_field("<dc:titleX>no</dc:titleX><dc:title id=\"1\">yes</dc:title>", "dc:title"), "yes");
    }

    #[test]
    fn a_broadcast_or_a_stream_with_no_length_stops_rather_than_pausing() {
        let mut app = app();
        app.local_command("source", r#"{"uri":"x-sonosapi-stream:s1?sid=254","title":"Harbor Reggae"}"#);
        answer(&mut app, r#"{"url":"/api/stream/audio/k1","track":{"title":"Harbor Reggae","duration":0}}"#);
        app.take_local_out();
        let t = app.controlled().unwrap().transport.clone();
        assert!(!t.can_pause);
        assert_eq!(t.next_press(), Some("stop"));
        app.local_command("transport/stop", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Stop]);
        assert!(!app.controlled().unwrap().transport.is_playing);
        app.local_command("transport/play", "");
        assert!(asked(&mut app)[0].1.starts_with("/api/stream?uri=x-sonosapi-stream"));
        // A track pauses.
        album(&mut app, 2);
        assert!(app.controlled().unwrap().transport.can_pause);
    }

    #[test]
    fn the_players_own_sleep_timer_shows_wherever_a_timer_does() {
        let mut app = app();
        app.local_command("sleep", r#"{"duration":"0:15:00"}"#);
        assert_eq!(app.sleep_seconds(), Some(900));
        app.now_utc += 60;
        assert_eq!(app.sleep_seconds(), Some(840));
        // Its own page asks no speaker for it, and every room's lists it.
        let title = app.t(Key::AlarmsTimers).to_owned();
        app.push(Kind::AlarmsTimers(false), title.clone(), None);
        assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Get { path, .. } if path.contains(LOCAL_UUID))));
        app.push(Kind::AlarmsTimers(true), title, None);
        let token = app
            .take_requests()
            .into_iter()
            .find_map(|r| match r {
                Request::Get { token, path } if path == "/api/sleep" => Some(token),
                _ => None,
            })
            .expect("every room's timers");
        app.event(Event::Reply { token, result: Ok(r#"{"items":[{"zone":"RINCON_SAMPLE01","remaining":"0:20:00"}]}"#.to_owned()) });
        let all = app.sleep_all_left();
        assert!(all.contains(&(LOCAL_UUID.to_owned(), 840)), "{all:?}");
        assert!(all.iter().any(|(u, _)| u == "RINCON_SAMPLE01"));
        // Set from that list while a speaker is in hand, it stays the player's.
        app.sleep_for = Some(LOCAL_UUID.to_owned());
        app.act(Action::Sleep(0), Kind::Sleep);
        assert!(!app.take_requests().iter().any(|r| matches!(r, Request::Post { path, .. } | Request::PostFor { path, .. } if path.contains("/sleep"))));
        assert_eq!(app.local_sleep_left(), None);
    }
}
