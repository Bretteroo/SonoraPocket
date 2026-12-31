// SPDX-License-Identifier: AGPL-3.0-only

//! The player as a room: a URL the backend resolved is fetched over HTTP,
//! decoded (Symphonia), brought to the card's rate and channels, and fed to
//! the mixer as a stream (`audio::Stream`). One track at a time, on a thread
//! of its own; a new track or a stop ends the one before. On a player with
//! an FM tuner the room plays that too (`fm::Radio`), into the same stream.
//! An HLS playlist is fetched a piece at a time and joined (`hls`).
//!
//! With crossfade on, each track holds back its last `CROSSFADE` seconds
//! and says it has ended as soon as it has decoded them, so the next one is
//! asked for while the music before them plays. The next track takes that
//! tail and mixes it, fading out, under its own first seconds, fading in,
//! at even power. A next track that comes after the tail has begun follows
//! it with no cut; with no next track the tail plays out as it is. A track
//! no longer than twice the overlap is not crossed, and a pause or a track
//! the owner chose ends an overlap at once. A pause before the next track is
//! here keeps the tail, which is still the playing track's own. All as
//! Sonora's own room does.
//!
//! The track after the one playing may be made ready ahead of its turn
//! (`Player::next`): fetched on a thread of its own, it waits with its first
//! frames in hand, and goes into the stream right behind the last ones of the
//! track before. Nothing comes between the two, and the player goes on to it
//! by itself (`went_on`).
//!
//! A move within a track fetches it again from the place asked for, by a
//! range request where the server takes one. A track that stops well short
//! of its length, or whose connection gives out, is fetched again and taken
//! up where it stopped, a few times while what was decoded ahead is heard,
//! before it is called an end. A stream without a length is not: only the
//! app knows whether that is a station or a song, and so where it goes on.

use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::app::LocalOut;
use sonora_ui::sound::RATE;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::{MetadataOptions, MetadataRevision, RawValue};
use symphonia::core::units::Time;

use crate::audio::Stream;
use crate::fm::{News, Radio};
use crate::hls::Hls;

/// What is held decoded ahead of the card: two seconds, for a network
/// that pauses now and then.
const AHEAD: usize = RATE as usize * 2;
/// An MP4, whose index may come at its end, is kept as it comes, up to this
/// size (`Arriving`); of a larger one only what is wanted is asked for.
const WHOLE_MOST: u64 = 96 * 1024 * 1024;
/// How far ahead in a file what comes before is read past; from further on,
/// it is asked for anew.
const STEP: u64 = 256 * 1024;
/// How much of a file's beginning is kept, which a reader comes back to once
/// it has looked at how long the file is, or at its end.
const FRONT: usize = 64 * 1024;
/// How long two tracks overlap with crossfade on, in seconds: what a
/// Sonos speaker overlaps (Sonora measured 11.4 to 12 s on one).
const CROSSFADE: f32 = 12.0;
/// A track that stops more than this many seconds short of its length
/// has not ended: the connection gave out under it.
const SHORT_BY: f64 = 5.0;
/// A track whose connection gave out is fetched again at once, and then after
/// so many seconds more, before it is let go: a network that is gone for a
/// moment only is back by then, and what was decoded ahead is heard meanwhile.
const TAKE_UP: [f32; 3] = [0.0, 1.0, 2.0];
/// Played on this many seconds past where it gave out, it has all of these
/// again.
const PAST: f64 = 10.0;

/// What goes into the stream right behind a track.
#[derive(Default, PartialEq)]
enum Behind {
    /// Nothing yet: there is more of it to come, or it gave out.
    #[default]
    Nothing,
    /// The track made ready, if it is there in time.
    Open,
    /// That has gone in, so this one has no end to tell.
    Taken,
    /// Nothing any more: its end has been told.
    Told,
}

/// When the track made ready may go into the stream.
#[derive(Default, PartialEq)]
enum Turn {
    /// Once all of the one before is in.
    #[default]
    After,
    /// Not by itself. It is kept, as it may be asked for yet.
    Held,
    /// At once: it is the one to play now.
    Now,
}

/// How a track ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// There is no more of it.
    Over,
    /// It gave out partway, and could not be taken up again.
    Broke,
    /// Nothing of it could be played.
    Unplayed,
}

#[derive(Default)]
struct Shared {
    /// Seconds, when the audio says.
    length: f32,
    /// The length is worked out from the stream's first seconds, and may
    /// be some way off.
    estimated: bool,
    /// The track is over, and how it came to be.
    end: Option<End>,
    /// The last seconds of a track that ended with crossfade on, for the
    /// next track to fade under its start.
    tail: Option<Vec<[i16; 2]>>,
    /// The playing track's audio has begun to come, and where on the
    /// stream's count it did, and the place in the track it began at, in
    /// seconds.
    begun: bool,
    base: u64,
    start: f32,
    /// A track said it had ended early, for crossfade, and what it holds
    /// is still to play.
    ending: bool,
    /// The end of what plays is one to cross, as things stand.
    cross: bool,
    /// An overlap under way is to end at once.
    cut: bool,
    /// It is a playlist with no end, which is asked for what is new in it for
    /// as long as it plays, and the first of its pieces not had yet.
    live: bool,
    had: Arc<AtomicU64>,
    /// There is nothing to be had by going back to its address.
    spent: bool,
    /// What is behind it in the stream, and when the track made ready may be.
    behind: Behind,
    turn: Turn,
}

impl Shared {
    /// The frames a track holds back for the one after it.
    fn hold(&self) -> usize {
        if self.cross && self.length > CROSSFADE * 2.0 {
            (CROSSFADE * RATE as f32) as usize
        } else {
            0
        }
    }
}

/// Whether a track's thread is still wanted: a newer track, a move within
/// it, or a stop leaves it behind. That of the track made ready is as well.
#[derive(Clone)]
pub(crate) struct Alive {
    current: Arc<AtomicU64>,
    ready: Arc<AtomicU64>,
    number: u64,
}

impl Alive {
    pub(crate) fn get(&self) -> bool {
        // (In this order: a track whose turn comes is the current one before
        // it stops being the one made ready.)
        self.ready.load(Ordering::SeqCst) == self.number || self.current.load(Ordering::SeqCst) == self.number
    }

    /// One that never stops, for a check run alone.
    #[cfg(test)]
    pub(crate) fn always() -> Alive {
        Alive { current: Arc::default(), ready: Arc::default(), number: 0 }
    }
}

/// A track with a thread of its own, and what the two have in common.
struct Track {
    number: u64,
    url: String,
    shared: Arc<Mutex<Shared>>,
    done: Arc<AtomicBool>,
    flows: Arc<AtomicBool>,
}

/// What a track made ready waits for with its first frames in hand: its turn,
/// as the track before has it. What becomes of the two is settled under that
/// one's lock.
struct Gate(Arc<Mutex<Shared>>);

impl Gate {
    fn opens(&self, alive: &Alive) -> bool {
        let mut before = self.0.lock().unwrap();
        if !alive.get() {
            return false;
        }
        if before.turn == Turn::After && before.behind == Behind::Open {
            before.behind = Behind::Taken;
        }
        before.turn == Turn::Now || before.behind == Behind::Taken
    }
}

/// Why a track could not be had, or not to its end.
#[derive(Debug)]
pub(crate) enum Fault {
    /// No connection could be made, or it gave out.
    Lost(String),
    /// The server says that there is no such track, or no longer.
    Gone(String),
    /// What came can't be played.
    Unplayable(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Fault::Lost(why) | Fault::Gone(why) | Fault::Unplayable(why)) = self;
        f.write_str(why)
    }
}

impl std::error::Error for Fault {}

impl From<ureq::Error> for Fault {
    fn from(error: ureq::Error) -> Fault {
        let why = error.to_string();
        match error {
            // (A server that is busy, or has trouble of its own, may answer
            // in a moment.)
            ureq::Error::Status(code, _) if !matches!(code, 408 | 429 | 500 | 503 | 504) => Fault::Gone(why),
            _ => Fault::Lost(why),
        }
    }
}

impl From<std::io::Error> for Fault {
    /// A reader that knows why it failed has put that into its error.
    fn from(error: std::io::Error) -> Fault {
        error.downcast().unwrap_or_else(|error| Fault::Lost(error.to_string()))
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Fault {
        match error {
            Error::IoError(error) => error.into(),
            error => Fault::Unplayable(error.to_string()),
        }
    }
}

/// A track that plays, with nothing of it to be heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dry {
    /// For how long, in seconds.
    pub seconds: f32,
    /// Something of it was heard since it was last asked for.
    pub begun: bool,
    /// It is a playlist without an end, which asks for each piece by itself,
    /// and goes on asking where one does not come.
    pub live: bool,
}

pub struct Player {
    base: String,
    pub sound: Arc<Stream>,
    /// The last number given to a track, that of the one playing, and that of
    /// the one made ready, or none. A thread with neither of the two stops.
    count: u64,
    current: Arc<AtomicU64>,
    ready: Arc<AtomicU64>,
    shared: Arc<Mutex<Shared>>,
    /// The track made ready ahead of its turn.
    next: Option<Track>,
    loaded: bool,
    paused: bool,
    /// The track before was still to be heard as this one was asked for.
    follows: bool,
    /// The track's thread has nothing more to give.
    done: Arc<AtomicBool>,
    /// It has given something to be heard.
    flows: Arc<AtomicBool>,
    /// Since when there has been nothing to be heard, though it plays.
    dry: Option<Instant>,
    /// The address of the track held, for a move within it.
    url: String,
    /// The player's FM tuner, if it has one, and whether the room is on it.
    radio: Option<Radio>,
    tuned: bool,
    /// What the tuner's threads have to say.
    news: Arc<Mutex<Vec<News>>>,
}

impl Player {
    /// `base` is the backend's address, for the paths it answers with.
    pub fn new(base: &str, radio: Option<Radio>) -> Player {
        Player {
            base: base.trim_end_matches('/').to_owned(),
            sound: Stream::buffered(0.16, AHEAD),
            count: 0,
            current: Arc::default(),
            ready: Arc::default(),
            shared: Arc::default(),
            next: None,
            loaded: false,
            paused: false,
            follows: false,
            done: Arc::new(AtomicBool::new(true)),
            flows: Arc::default(),
            dry: None,
            url: String::new(),
            radio,
            tuned: false,
            news: Arc::default(),
        }
    }

    /// What the app asks for, in turn. A place asked for along with a track
    /// is where that begins, so that its start is not fetched for nothing.
    pub fn apply_all(&mut self, outs: Vec<LocalOut>) {
        let mut outs = outs.into_iter().peekable();
        while let Some(out) = outs.next() {
            let LocalOut::Play(url) = out else {
                self.apply(out);
                continue;
            };
            let pause = outs.next_if_eq(&LocalOut::Pause);
            let from = match outs.peek() {
                Some(LocalOut::SeekTo(from)) => from.max(0.0),
                _ => 0.0,
            };
            if from > 0.0 {
                outs.next();
            }
            self.play(&url, false, from);
            if let Some(pause) = pause {
                self.apply(pause);
            }
        }
    }

    pub fn apply(&mut self, out: LocalOut) {
        match out {
            LocalOut::Play(url) => self.play(&url, false, 0.0),
            LocalOut::Follow(url) => self.play(&url, true, 0.0),
            LocalOut::Ready(Some(url)) => self.make_ready(&url),
            LocalOut::Ready(None) => self.hold_next(),
            LocalOut::SeekTo(seconds) => self.seek(seconds),
            LocalOut::Tune(khz) => self.tune(khz),
            LocalOut::Seek(up) => {
                if let Some(radio) = self.radio.as_ref().filter(|_| self.tuned && self.playing()) {
                    let (current, number) = (self.current.clone(), self.current.load(Ordering::SeqCst));
                    radio.seek(up, move || current.load(Ordering::SeqCst) == number, self.news.clone());
                }
            }
            LocalOut::Pause => {
                self.paused = true;
                // The tuner has nothing to take up later: it stops, and
                // Play tunes it again.
                if self.tuned {
                    self.begin();
                    self.sound.clear();
                }
                // An overlap ends at once, and what is left of the track
                // before goes unheard.
                if std::mem::take(&mut self.follows) {
                    let mut shared = self.shared.lock().unwrap();
                    shared.tail = None;
                    shared.cut = true;
                    let before = if shared.begun { shared.base.saturating_sub(self.sound.taken()) as usize } else { self.sound.len() };
                    self.sound.skip(before);
                }
            }
            LocalOut::Resume => self.paused = false,
            // Silent at once, the last seconds of a track that has said its
            // end included.
            LocalOut::Stop => {
                self.begin();
                (self.tuned, self.follows, self.loaded) = (false, false, false);
                let mut shared = self.shared.lock().unwrap();
                (shared.tail, shared.end, shared.ending) = (None, None, false);
                self.sound.clear();
            }
            LocalOut::Gain(gain) => self.sound.set_gain(gain),
            LocalOut::Crossfade(on) => self.shared.lock().unwrap().cross = on,
        }
    }

    /// What the tuner's threads have said since the last call.
    pub fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut *self.news.lock().unwrap())
    }

    /// Something else is to play, and is given its number: whatever played
    /// gives no more, and nothing is ready to come after it.
    fn begin(&mut self) -> u64 {
        self.count += 1;
        self.current.store(self.count, Ordering::SeqCst);
        self.drop_next();
        self.count
    }

    /// The tuner at `khz`, in place of whatever played.
    fn tune(&mut self, khz: u32) {
        let number = self.begin();
        self.follows = false;
        {
            let mut shared = self.shared.lock().unwrap();
            *shared = Shared { cross: shared.cross, ..Shared::default() };
            self.sound.clear();
        }
        // Never done: the tuner has no end for `settle` to find.
        self.done = Arc::new(AtomicBool::new(false));
        self.news.lock().unwrap().clear();
        let Some(radio) = &self.radio else {
            self.news.lock().unwrap().push(News::Failed(sonora_ui::fm::Fault::Refused));
            return;
        };
        self.loaded = true;
        self.paused = false;
        self.tuned = true;
        self.url.clear();
        let current = self.current.clone();
        radio.play(khz, self.sound.clone(), move || current.load(Ordering::SeqCst) == number, self.news.clone());
    }

    /// Something is to be heard now.
    pub fn playing(&self) -> bool {
        self.loaded && !self.paused
    }

    pub fn position(&self) -> f32 {
        let shared = self.shared.lock().unwrap();
        // The end of the track before is still heard, and nothing of this one.
        if self.follows && !shared.begun {
            return 0.0;
        }
        shared.start + self.sound.taken().saturating_sub(shared.base) as f32 / RATE as f32
    }

    pub fn length(&self) -> f32 {
        self.shared.lock().unwrap().length
    }

    /// Once, when the track has ended: how it did. Its last seconds may
    /// still be to come (`lasts`).
    pub fn take_end(&mut self) -> Option<End> {
        let mut shared = self.shared.lock().unwrap();
        let end = shared.end.take()?;
        // A track ended early for crossfade still has its tail and what is
        // held to play: it stays loaded until they have. The tail may be on
        // its way out already.
        if shared.tail.is_none() && self.sound.len() == 0 {
            self.loaded = false;
        }
        Some(end)
    }

    /// Something of what it was given is still to be heard, playing or
    /// paused.
    pub fn lasts(&self) -> bool {
        self.loaded
    }

    /// Whether what plays has nothing to be heard, and since when. The
    /// connection it has may be dead without a word.
    pub fn dry(&mut self) -> Option<Dry> {
        let waits = self.playing() && !self.tuned && self.sound.len() == 0 && !self.done.load(Ordering::SeqCst);
        let shared = self.shared.lock().unwrap();
        if !waits || shared.tail.is_some() {
            self.dry = None;
            return None;
        }
        let since = *self.dry.get_or_insert_with(Instant::now);
        Some(Dry { seconds: since.elapsed().as_secs_f32(), begun: self.flows.load(Ordering::SeqCst), live: shared.live })
    }

    /// Of a track that broke: its address has nothing more to give, and going
    /// back there is of no use.
    pub fn spent(&self) -> bool {
        self.shared.lock().unwrap().spent
    }

    /// Called often: a player left only with a tail playing out stops
    /// once it has, and says so.
    pub fn settle(&mut self) -> bool {
        let over = self.loaded && self.sound.len() == 0 && self.shared.lock().unwrap().tail.is_none() && self.done.load(Ordering::SeqCst);
        if over {
            self.loaded = false;
        }
        over
    }

    /// A path the backend answers with is at its own address.
    fn whole(&self, url: &str) -> String {
        if url.starts_with('/') { format!("{}{url}", self.base) } else { url.to_owned() }
    }

    /// Fetch what comes after the track playing, which it then goes on to by
    /// itself.
    fn make_ready(&mut self, url: &str) {
        let url = self.whole(url);
        if self.next.as_ref().is_some_and(|next| next.url == url && !next.done.load(Ordering::SeqCst)) {
            self.shared.lock().unwrap().turn = Turn::After;
            return;
        }
        self.drop_next();
        if self.tuned || !self.loaded {
            return;
        }
        self.count += 1;
        let next = Track { number: self.count, url, shared: Arc::default(), done: Arc::default(), flows: Arc::default() };
        self.ready.store(next.number, Ordering::SeqCst);
        self.start(&next, Some(Gate(self.shared.clone())), 0.0);
        self.next = Some(next);
    }

    /// The player is not to go on by itself. What was made ready is kept, as
    /// it may be asked for yet, unless some of it is in the stream already.
    fn hold_next(&mut self) {
        // (Heard already, it is what plays: see `went_on`.)
        if self.next_in().is_none_or(|wait| !wait.is_zero()) {
            let mut before = self.shared.lock().unwrap();
            before.turn = Turn::Held;
            let gone_in = before.behind == Behind::Taken;
            drop(before);
            if gone_in {
                self.drop_next();
            }
        }
    }

    /// What was made ready is not wanted any more: nothing of it is heard, and
    /// the track playing has an end again.
    fn drop_next(&mut self) {
        let next = self.next.take();
        self.ready.store(0, Ordering::SeqCst);
        if let Some(next) = next {
            // (Its thread puts nothing into the stream but under this lock.)
            let shared = next.shared.lock().unwrap();
            if shared.begun {
                self.sound.end_at(shared.base);
            }
        }
        let mut before = self.shared.lock().unwrap();
        before.turn = Turn::After;
        if before.behind == Behind::Taken {
            before.behind = Behind::Open;
        }
    }

    /// It is the track that plays from now on.
    fn take_next(&mut self, next: Track) {
        self.current.store(next.number, Ordering::SeqCst);
        self.ready.store(0, Ordering::SeqCst);
        (self.url, self.shared, self.done, self.flows) = (next.url, next.shared, next.done, next.flows);
        self.dry = None;
    }

    /// The track asked for is the one made ready: it is not fetched again.
    /// False where it isn't, or could not be had, or is in the stream already.
    fn play_next(&mut self, url: &str, follow: bool) -> bool {
        let Some(next) = self.next.take_if(|next| next.url == url) else { return false };
        let shared = self.shared.clone();
        let mut before = shared.lock().unwrap();
        if next.done.load(Ordering::SeqCst) || before.behind == Behind::Taken {
            self.next = Some(next);
            return false;
        }
        before.turn = Turn::Now;
        self.follows = follow && (before.ending || self.sound.len() > 0);
        if !self.follows {
            before.tail = None;
            self.sound.clear();
        }
        {
            let mut shared = next.shared.lock().unwrap();
            (shared.cross, shared.tail) = (before.cross, before.tail.take());
            shared.base = self.sound.taken();
        }
        drop(before);
        self.take_next(next);
        (self.loaded, self.paused) = (true, false);
        true
    }

    /// Once, as the first of what was made ready is heard: that is the track
    /// playing now.
    pub fn went_on(&mut self) -> bool {
        if self.next_in().is_none_or(|wait| !wait.is_zero()) {
            return false;
        }
        let Some(next) = self.next.take() else { return false };
        next.shared.lock().unwrap().cross = self.shared.lock().unwrap().cross;
        self.take_next(next);
        self.follows = false;
        true
    }

    /// How long until what was made ready is heard, once it is in the stream.
    pub fn next_in(&self) -> Option<Duration> {
        let shared = self.next.as_ref()?.shared.lock().unwrap();
        let wait = shared.base.saturating_sub(self.sound.taken());
        shared.begun.then(|| Duration::from_secs_f32(wait as f32 / RATE as f32))
    }

    /// `follow`: the track before ended by itself, so what is left of it
    /// is kept: a tail waiting to be faded under this one, or one already
    /// playing out, which this one comes after with no cut. A track the
    /// owner chose starts from silence.
    fn play(&mut self, url: &str, follow: bool, from: f32) {
        // Nothing of the tuner's is kept under a track.
        let follow = follow && !std::mem::take(&mut self.tuned);
        let url = self.whole(url);
        // (What is ready begins at its start.)
        if from <= 0.0 && self.play_next(&url, follow) {
            return;
        }
        let number = self.begin();
        {
            let mut shared = self.shared.lock().unwrap();
            // A station begun again goes on with what it has not had yet.
            if url != self.url {
                shared.had = Arc::default();
            }
            self.follows = follow && (shared.ending || self.sound.len() > 0);
            if !self.follows {
                shared.tail = None;
                shared.base = 0;
                shared.start = from;
                self.sound.clear();
            }
            shared.begun = false;
            shared.cut = false;
            shared.length = 0.0;
            shared.estimated = false;
            shared.live = false;
            shared.end = None;
            shared.behind = Behind::Nothing;
        }
        self.loaded = true;
        self.paused = false;
        self.url = url;
        self.run(number, from);
    }

    /// Move within the track held, playing or paused as it was: what is
    /// decoded ahead is dropped, and the track fetched again from there.
    fn seek(&mut self, to: f32) {
        if self.tuned || !self.loaded || self.url.is_empty() {
            return;
        }
        let number = self.begin();
        self.follows = false;
        {
            let mut shared = self.shared.lock().unwrap();
            self.sound.clear();
            // An overlap under way ends: the tail is let go.
            shared.tail = None;
            shared.ending = false;
            shared.end = None;
            shared.cut = false;
            shared.behind = Behind::Nothing;
            shared.base = self.sound.taken();
            shared.start = to.max(0.0);
        }
        self.run(number, to.max(0.0));
    }

    /// The track held plays, from `from` seconds in.
    fn run(&mut self, number: u64, from: f32) {
        self.done = Arc::default();
        self.flows = Arc::default();
        self.dry = None;
        let track = Track { number, url: self.url.clone(), shared: self.shared.clone(), done: self.done.clone(), flows: self.flows.clone() };
        self.start(&track, None, from);
    }

    /// The track's thread: fetch, decode and feed from `from` seconds in,
    /// fetched again where it gives out, then tell its end. One made ready
    /// waits at the `gate` before anything of it goes in.
    fn start(&self, track: &Track, mut gate: Option<Gate>, from: f32) {
        let alive = Alive { current: self.current.clone(), ready: self.ready.clone(), number: track.number };
        let (url, sound, shared, done, heard) = (track.url.clone(), self.sound.clone(), track.shared.clone(), track.done.clone(), track.flows.clone());
        thread::spawn(move || {
            let mut out = Out::new(0, from);
            let mut from = f64::from(from);
            // How many times running it has given out, and where it last did.
            let (mut short, mut gave_out) = (0, 0.0);
            let arrived = AtomicBool::new(false);
            let result = loop {
                let mut reached = from;
                let result = decode(&url, from, &sound, &alive, &mut gate, &heard, &arrived, &shared, &mut out, &mut reached);
                if !alive.get() {
                    break result;
                }
                // (A move may begin a little before the place asked for.)
                let reached = reached.max(from);
                if reached > gave_out + PAST {
                    short = 0;
                }
                let (length, estimated) = {
                    let shared = shared.lock().unwrap();
                    (f64::from(shared.length), shared.estimated)
                };
                let at_its_end = length > 0.0 && reached >= length - SHORT_BY;
                // It was gone back to, and nothing more of it came.
                let no_more = short > 0 && reached <= from;
                let again = match &result {
                    // Against a length only worked out, one more look from
                    // there tells a broken stream from one that is over.
                    Ok(()) => length > 0.0 && !at_its_end && !no_more && !(estimated && short > 0),
                    Err(Fault::Lost(_)) => arrived.load(Ordering::SeqCst) && !(at_its_end && short > 0),
                    Err(Fault::Gone(_)) => false,
                    Err(Fault::Unplayable(_)) => !no_more && (heard.load(Ordering::SeqCst) || reached > from),
                };
                // A place to go on from is known where it has a length, or
                // where nothing of it has come yet.
                if again && (length > 0.0 || reached <= from) && short < TAKE_UP.len() {
                    if let Err(error) = &result {
                        eprintln!("player: {error}");
                    }
                    eprintln!("player: stopped at {reached:.1} s of {length:.1} s; fetched again");
                    let wait = Instant::now() + Duration::from_secs_f32(TAKE_UP[short]);
                    while alive.get() && Instant::now() < wait {
                        thread::sleep(Duration::from_millis(20));
                    }
                    short += 1;
                    (gave_out, from) = (reached, reached);
                    continue;
                }
                if let Err(error) = &result {
                    eprintln!("player: {error}");
                }
                // What is lost in its last seconds is over.
                break if at_its_end { Ok(()) } else { result };
            };
            if alive.get() {
                let mut shared = shared.lock().unwrap();
                shared.spent = shared.live || !matches!(&result, Err(Fault::Lost(_)));
            }
            // Made ready, it could not be had, or is not wanted any more. It is
            // fetched anew when its turn comes, unless that is now.
            if let Some(Gate(before)) = gate {
                let before = before.lock().unwrap();
                if !alive.get() || before.turn != Turn::Now {
                    return done.store(true, Ordering::SeqCst);
                }
            }
            let end = match &result {
                Ok(()) => End::Over,
                Err(_) if heard.load(Ordering::SeqCst) => End::Broke,
                Err(_) => End::Unplayed,
            };
            let mut early = false;
            if end != End::Unplayed {
                let mut shared = shared.lock().unwrap();
                if alive.get() && end == End::Over {
                    shared.behind = Behind::Open;
                }
                if alive.get() && out.finish(&mut shared) {
                    shared.behind = Behind::Nothing;
                    // Said at once, so the next track is asked for while the
                    // music held plays.
                    early = true;
                    shared.end = Some(end);
                    shared.ending = true;
                }
            }
            let finished = || {
                shared.lock().unwrap().ending = false;
                done.store(true, Ordering::SeqCst);
            };
            // What was decoded plays out before the end is told. A tail
            // nobody has taken when the rest has played goes out as it is.
            while sound.len() > RATE as usize / 20 && (alive.get() || early) {
                if early && shared.lock().unwrap().tail.is_none() {
                    return finished();
                }
                thread::sleep(Duration::from_millis(20));
            }
            if early {
                {
                    let mut shared = shared.lock().unwrap();
                    if let Some(tail) = shared.tail.take() {
                        sound.push_frames(&tail);
                    }
                }
                return finished();
            }
            loop {
                while alive.get() && sound.len() > 0 {
                    thread::sleep(Duration::from_millis(50));
                }
                let mut shared = shared.lock().unwrap();
                if !alive.get() {
                    break;
                }
                // With another right behind it, it has no end to tell, unless
                // that is taken away again.
                if shared.behind != Behind::Taken {
                    (shared.behind, shared.end) = (Behind::Told, Some(end));
                    break;
                }
                drop(shared);
                thread::sleep(Duration::from_millis(20));
            }
            finished();
        });
    }
}

/// The body of an answer. One that stops before all of it has come was cut
/// off, which the decoder would take for the end of the track.
struct Body(Box<dyn Read + Send + Sync>);

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf).map_err(|e| if e.kind() == std::io::ErrorKind::UnexpectedEof { std::io::Error::other(e) } else { e })
    }
}

/// Where a reader that is at `pos` of `len` bytes goes to.
fn moved(to: SeekFrom, pos: u64, len: u64) -> std::io::Result<u64> {
    let target = match to {
        SeekFrom::Start(n) => n as i64,
        SeekFrom::End(by) => len as i64 + by,
        SeekFrom::Current(by) => pos as i64 + by,
    };
    u64::try_from(target).map_err(|_| std::io::Error::other("before the start"))
}

/// A file that is read while it still comes. A thread of its own takes it in
/// as fast as the network gives it, and a reader that is further along waits.
/// So an MP4 with its index first plays at once, one with its index at its
/// end plays when all of it is here, and what is here needs no network.
struct Arriving {
    here: Arc<(Mutex<Here>, Condvar)>,
    len: u64,
    pos: u64,
}

/// What has come of it.
#[derive(Default)]
struct Here {
    bytes: Vec<u8>,
    /// Set once nothing more comes: all of it is here, or this kept the rest
    /// away.
    over: Option<std::io::Result<()>>,
    /// Nobody reads it any longer.
    left: bool,
}

impl Arriving {
    fn new(response: ureq::Response, len: u64) -> Arriving {
        let here = Arc::new((Mutex::new(Here { bytes: Vec::with_capacity(len as usize), ..Here::default() }), Condvar::new()));
        let arriving = Arriving { here: here.clone(), len, pos: 0 };
        thread::spawn(move || {
            let mut body = Body(Box::new(response.into_reader().take(len)));
            let mut block = vec![0; 32 * 1024];
            let (here, news) = &*here;
            loop {
                let came = body.read(&mut block);
                let mut here = here.lock().unwrap();
                if here.left {
                    return;
                }
                match came {
                    Ok(0) => here.over = Some(Ok(())),
                    Ok(n) => here.bytes.extend_from_slice(&block[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => here.over = Some(Err(e)),
                }
                news.notify_all();
                if here.over.is_some() {
                    return;
                }
            }
        });
        arriving
    }
}

impl Read for Arriving {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let (here, news) = &*self.here;
        let mut here = news.wait_while(here.lock().unwrap(), |here| here.bytes.len() as u64 <= self.pos && here.over.is_none()).unwrap();
        let from = here.bytes.get(self.pos as usize..).unwrap_or_default();
        if from.is_empty() {
            return match here.over.replace(Err(std::io::Error::other("the rest of it did not come"))) {
                Some(Err(e)) => Err(e),
                _ => {
                    here.over = Some(Ok(()));
                    Ok(0)
                }
            };
        }
        let n = from.len().min(buf.len());
        buf[..n].copy_from_slice(&from[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Arriving {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = moved(to, self.pos, self.len)?;
        Ok(self.pos)
    }
}

impl MediaSource for Arriving {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        self.here.0.lock().unwrap().left = true;
    }
}

/// A file fetched by range requests, so that a reader can move within it
/// (`MediaSource`). A server that answers a range with the whole file is
/// read from its start up to the place asked for.
struct Ranged {
    agent: ureq::Agent,
    url: String,
    len: u64,
    pos: u64,
    /// What is being read, and how far along that is: not at `pos` after a
    /// move, until something is read there.
    reader: Option<(Body, u64)>,
    /// The beginning of it, as far as that was read.
    front: Vec<u8>,
    ranges: bool,
}

impl Ranged {
    /// From the answer to a request for the whole of it, as a range or not.
    fn new(agent: ureq::Agent, url: &str, response: ureq::Response) -> Ranged {
        let ranges = in_parts(&response) || response.header("Accept-Ranges").is_some_and(|by| by.trim().eq_ignore_ascii_case("bytes"));
        let whole = response.header("Content-Range").and_then(|r| r.rsplit('/').next()).and_then(|n| n.trim().parse().ok());
        let len = whole.or_else(|| response.header("Content-Length").and_then(|n| n.parse().ok())).unwrap_or(0);
        Ranged { agent, url: url.to_owned(), len, pos: 0, reader: Some((Body(response.into_reader()), 0)), front: Vec::new(), ranges }
    }

    fn fetch(&self, at: u64) -> std::io::Result<Body> {
        let response = self.agent.get(&self.url).set("Range", &format!("bytes={at}-")).call().map_err(|e| std::io::Error::other(Fault::from(e)))?;
        let whole = !in_parts(&response);
        let mut reader = Body(response.into_reader());
        if whole && at > 0 {
            std::io::copy(&mut reader.by_ref().take(at), &mut std::io::sink())?;
        }
        Ok(reader)
    }
}

/// Whether the server gave the part asked for, and not all of it.
fn in_parts(response: &ureq::Response) -> bool {
    response.status() == 206
}

impl Read for Ranged {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.len > 0 && self.pos >= self.len {
            return Ok(0);
        }
        let kept = self.front.get(self.pos as usize..).unwrap_or_default();
        if !kept.is_empty() {
            let n = kept.len().min(buf.len());
            buf[..n].copy_from_slice(&kept[..n]);
            self.pos += n as u64;
            return Ok(n);
        }
        let mut reader = match self.reader.take() {
            Some((reader, at)) if at == self.pos => reader,
            Some((mut reader, at)) if at < self.pos && self.pos - at <= STEP => {
                std::io::copy(&mut reader.by_ref().take(self.pos - at), &mut std::io::sink())?;
                reader
            }
            before => {
                // (That connection is let go of first.)
                drop(before);
                self.fetch(self.pos)?
            }
        };
        let n = reader.read(buf)?;
        if self.pos == self.front.len() as u64 && self.front.len() < FRONT {
            self.front.extend_from_slice(&buf[..n]);
        }
        self.pos += n as u64;
        self.reader = Some((reader, self.pos));
        Ok(n)
    }
}

impl Seek for Ranged {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = moved(to, self.pos, self.len)?;
        Ok(self.pos)
    }
}

impl MediaSource for Ranged {
    fn is_seekable(&self) -> bool {
        self.ranges && self.len > 0
    }

    fn byte_len(&self) -> Option<u64> {
        (self.len > 0).then_some(self.len)
    }
}

/// Fetch, decode and feed from `from` seconds in until the end, a failure,
/// or a newer track, `reached` following how far into the track it has
/// decoded. With frames to hold back (crossfade, as `shared` has it from
/// moment to moment), `out` keeps the track's last ones for its end.
/// `arrived` is set once there is an answer, and `heard` once the stream has
/// been given something, which one made ready waits for at its `gate`.
#[allow(clippy::too_many_arguments)]
fn decode(url: &str, from: f64, sound: &Stream, alive: &Alive, gate: &mut Option<Gate>, heard: &AtomicBool, arrived: &AtomicBool, shared: &Mutex<Shared>, out: &mut Out, reached: &mut f64) -> Result<(), Fault> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(20)).build();
    // Asked as a range where the place is not the start, so a server that
    // takes ranges says so.
    let mut request = agent.get(url);
    if from > 0.0 {
        request = request.set("Range", "bytes=0-");
    }
    let response = request.call()?;
    arrived.store(true, Ordering::SeqCst);
    let mime = response.content_type().to_ascii_lowercase();
    let size: Option<u64> = response.header("Content-Length").and_then(|v| v.parse().ok());
    let mut hint = Hint::new();
    let path = url.split(['?', '#']).next().unwrap_or("");
    let head = Arc::new(Mutex::new(Vec::new()));
    let boxed = mime.contains("mp4") || mime.contains("m4a") || path.ends_with(".m4a") || path.ends_with(".mp4");
    // Where the audio the reader gives begins in the track, where it is
    // not its start (an HLS playlist begun at a later piece).
    let mut opens_at = 0.0;
    let joined = crate::hls::is_playlist(&mime, path);
    let source: Box<dyn MediaSource> = if joined {
        let had = shared.lock().unwrap().had.clone();
        let (hls, extension, length, at) = Hls::open(&response.get_url().to_owned(), response, from as f32, alive.clone(), had)?;
        hint.with_extension(extension);
        let mut shared = shared.lock().unwrap();
        if alive.get() {
            (shared.length, shared.live) = (length, length <= 0.0);
        }
        opens_at = f64::from(at);
        Box::new(ReadOnlySource::new(hls))
    } else {
        hint.mime_type(&mime);
        if let Some((_, ext)) = path.rsplit_once('.').filter(|(_, e)| e.len() <= 4) {
            hint.with_extension(ext);
        }
        match size {
            Some(n) if boxed && n <= WHOLE_MOST && !(from > 0.0 && in_parts(&response)) => Box::new(Arriving::new(response, n)),
            _ if from > 0.0 || boxed && size.is_some() => Box::new(Ranged::new(agent, url, response)),
            _ => Box::new(ReadOnlySource::new(Head { inner: Body(response.into_reader()), seen: head.clone() })),
        }
    };
    let stream = MediaSourceStream::new(source, Default::default());
    let none = |why: &str| Fault::Unplayable(format!("{mime}: {why}"));
    let mut format = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).map_err(|e| match e {
        // All of it has come, and there is nothing in it to play.
        Error::IoError(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => none(&e.to_string()),
        Error::IoError(e) => e.into(),
        e => none(&e.to_string()),
    })?;
    let track = format.default_track(TrackType::Audio).ok_or_else(|| none("no audio in it"))?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(|| none("no audio in it"))?.clone();
    let id = track.id;
    let time_base = track.time_base;
    let frames = track.num_frames;
    // The silence before the track's own sound, and how long that is.
    let (mut lead, mut own) = (0.0, f64::INFINITY);
    let mut length = 0.0;
    let stated = if let (Some(frames), Some(rate)) = (frames, params.sample_rate) {
        length = frames as f64 / f64::from(rate);
        if let Some(said) = format.metadata().current().filter(|_| !joined).and_then(|tags| without_padding(tags, frames, rate)) {
            (lead, own) = said;
            length = own;
        }
        // As it is read at the start. A reader that can move within the file
        // may only estimate it, which will do where nothing is known yet.
        let mut shared = shared.lock().unwrap();
        if alive.get() && (from <= 0.0 || shared.length <= 0.0) {
            (shared.length, shared.estimated) = (length as f32, from > 0.0);
        }
        true
    } else {
        false
    };
    // A stream that does not say its length (an MP3 with no header for it)
    // is measured as a browser measures it: its size over the rate its
    // first seconds come at. Once, so that the length does not shift. A
    // playlist's size says nothing of its audio's.
    let mut measure = size.filter(|_| !stated && !joined && from <= 0.0).map(|size| (size, 0u64, 0f64));
    eprintln!("player: {} at {} Hz{}", if mime.is_empty() { "audio" } else { &mime }, params.sample_rate.unwrap_or(0), if from > 0.0 { format!(", from {from:.1} s") } else { String::new() });
    // Gapless: the decoder drops the padding an encoder put at either end of
    // an MP3. That of an MP4 is left to us, and falls before the track's
    // start and after its end.
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(true))?;
    // How far into the track the next audio decoded falls, in seconds.
    let mut clock = opens_at - lead;
    // A playlist's pieces are joined from the one the place is in, and
    // what comes before the place is dropped as it is decoded.
    if from > opens_at && !joined {
        let to = Time::try_from_secs_f64(from + lead).ok_or_else(|| none("no such place"))?;
        match format.seek(SeekMode::Coarse, SeekTo::Time { time: to, track_id: Some(id) }) {
            Ok(seeked) => {
                clock = match time_base {
                    Some(tb) => seeked.actual_ts.get() as f64 * f64::from(tb.numer.get()) / f64::from(tb.denom.get()) - lead,
                    None => from,
                };
                decoder.reset();
            }
            Err(Error::IoError(e)) if e.kind() != std::io::ErrorKind::UnexpectedEof => return Err(e.into()),
            // Past its end there is nothing more of it to be heard. (Radio
            // Paradise names the song that a listener was on, and the time
            // gone by since.)
            Err(_) if length > 0.0 && from >= length => return Ok(()),
            // A reader that cannot move: decoded from the start, and what
            // comes before the place dropped.
            Err(e) => eprintln!("player: no seek ({e}); decoding up to {from:.1} s"),
        }
    }
    *reached = clock.max(0.0);
    let mut resampler = Resampler::default();
    let mut samples: Vec<f32> = Vec::new();
    while alive.get() {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => return Ok(()),
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        if packet.track_id != id {
            continue;
        }
        let packet_bytes = packet.data.len() as u64;
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.into()),
        };
        let rate = decoded.spec().rate();
        if let Some((size, bytes, seconds)) = &mut measure {
            *bytes += packet_bytes;
            *seconds += decoded.frames() as f64 / rate.max(1) as f64;
            if *seconds >= MEASURED_OVER {
                let length = estimated_length(*size, &head.lock().unwrap(), *bytes, *seconds);
                let mut shared = shared.lock().unwrap();
                if shared.length <= 0.0 {
                    shared.length = length;
                    shared.estimated = true;
                }
                measure = None;
            }
        }
        // What comes before the place asked for is dropped, and what comes
        // after the track's own end.
        let begins = clock;
        clock += decoded.frames() as f64 / rate.max(1) as f64;
        *reached = clock.min(own);
        if clock <= from || begins >= own {
            continue;
        }
        let skip = if begins < from { ((from - begins) * f64::from(rate)).round() as usize } else { 0 };
        let last = decoded.frames() - if clock > own { ((clock - own) * f64::from(rate)).round() as usize } else { 0 };
        let channels = decoded.spec().channels().count().max(1);
        samples.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut samples);
        let frames: Vec<[f32; 2]> = samples
            .chunks_exact(channels)
            .take(last)
            .skip(skip)
            .map(|c| if channels == 1 { [c[0], c[0]] } else { [c[0], c[1]] })
            .collect();
        let frames = resampler.feed(&frames, rate);
        if let Some(turn) = gate {
            while alive.get() && !turn.opens(alive) {
                thread::sleep(Duration::from_millis(10));
            }
            if !alive.get() {
                break;
            }
            *gate = None;
        }
        {
            let mut shared = shared.lock().unwrap();
            out.hold = shared.hold();
            if std::mem::take(&mut shared.cut) {
                out.under = None;
            }
        }
        let ready = out.add(&frames, sound, shared);
        // Wait for room, so the decoder runs only as far ahead as it should.
        while alive.get() && !sound.room_for(ready.len()) {
            thread::sleep(Duration::from_millis(20));
        }
        // Under the lock, so that nothing comes after a newer track or a stop
        // has emptied the stream.
        let _held = shared.lock().unwrap();
        if !alive.get() {
            break;
        }
        sound.push_frames(&ready);
        heard.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// How many seconds an encoder put before the sound of an MP4, and how long
/// that sound is itself: a tag says how many samples there are before it,
/// after it, and in it, in hexadecimal. It is believed if they come to all
/// the `frames` there are, or to twice as many (HE-AAC, which is counted at
/// twice the rate of its lower half).
fn without_padding(tags: &MetadataRevision, frames: u64, rate: u32) -> Option<(f64, f64)> {
    let RawValue::String(said) = &tags.media.tags.iter().find(|tag| tag.raw.key.ends_with("iTunSMPB"))?.raw.value else { return None };
    let mut counts = said.split_ascii_whitespace().skip(1).map_while(|count| u64::from_str_radix(count, 16).ok());
    let (before, after, own) = (counts.next()?, counts.next()?, counts.next()?);
    let all = before.checked_add(after)?.checked_add(own)?;
    let times = all.checked_div(frames).filter(|times| times * frames == all && (1..=2).contains(times))?;
    let seconds = |count: u64| count as f64 / (u64::from(rate) * times) as f64;
    (rate > 0 && own > 0).then(|| (seconds(before), seconds(own)))
}

/// Seconds of a stream decoded before its length is worked out from them.
const MEASURED_OVER: f64 = 3.0;

/// A reader that keeps the first bytes it passes on: an MP3's ID3 tag,
/// which can be large (a cover in it), says its own size there.
struct Head<R> {
    inner: R,
    seen: Arc<Mutex<Vec<u8>>>,
}

impl<R: Read> Read for Head<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        let mut seen = self.seen.lock().unwrap();
        if seen.len() < 10 {
            let take = (10 - seen.len()).min(n);
            seen.extend_from_slice(&buf[..take]);
        }
        Ok(n)
    }
}

/// The length of a stream of `size` bytes whose audio came at `bytes` for
/// `seconds`, less the ID3 tag that `head` (its first ten bytes) names.
fn estimated_length(size: u64, head: &[u8], bytes: u64, seconds: f64) -> f32 {
    let tag = if head.len() >= 10 && &head[..3] == b"ID3" {
        let syncsafe = head[6..10].iter().fold(0u64, |n, b| n << 7 | u64::from(b & 0x7f));
        10 + syncsafe + if head[5] & 0x10 != 0 { 10 } else { 0 }
    } else {
        0
    };
    if bytes == 0 || seconds <= 0.0 {
        return 0.0;
    }
    (size.saturating_sub(tag) as f64 * seconds / bytes as f64) as f32
}

/// What a track gives the stream: its frames, after the tail of the track
/// before is faded under its first ones, and less its own last `hold`
/// frames, kept back for the track after.
struct Out {
    hold: usize,
    held: std::collections::VecDeque<[i16; 2]>,
    /// The track before's tail, and how far into it the fade is.
    under: Option<(Vec<[i16; 2]>, usize)>,
    started: bool,
    /// The place in the track its first frame is at, in seconds.
    start: f32,
}

impl Out {
    fn new(hold: usize, start: f32) -> Out {
        Out { hold, held: Default::default(), under: None, started: false, start }
    }

    /// Take in decoded frames and give back those ready for the stream.
    fn add(&mut self, frames: &[[i16; 2]], sound: &Stream, shared: &Mutex<Shared>) -> Vec<[i16; 2]> {
        if !self.started {
            self.started = true;
            let mut shared = shared.lock().unwrap();
            if let Some(tail) = shared.tail.take() {
                self.under = Some((tail, 0));
            }
            // This track's time counts from where its first frame goes in.
            shared.begun = true;
            shared.base = sound.given();
            shared.start = self.start;
        }
        self.held.extend(frames.iter().copied());
        let ready = self.held.len().saturating_sub(self.hold);
        let mut out: Vec<[i16; 2]> = self.held.drain(..ready).collect();
        if let Some((tail, at)) = &mut self.under {
            for frame in out.iter_mut() {
                let Some(old) = tail.get(*at) else { break };
                *frame = mix(*old, *frame, *at as f32 / tail.len() as f32);
                *at += 1;
            }
            if *at >= tail.len() {
                self.under = None;
            }
        }
        out
    }

    /// At the track's end: what was held back becomes its tail. True if
    /// there is one.
    fn finish(&mut self, shared: &mut Shared) -> bool {
        if self.hold == 0 || self.held.is_empty() {
            return false;
        }
        shared.tail = Some(self.held.drain(..).collect());
        true
    }
}

/// `old` fading out and `new` fading in, `w` of the way through, at even
/// power so the middle does not dip.
fn mix(old: [i16; 2], new: [i16; 2], w: f32) -> [i16; 2] {
    let (a, b) = ((w * std::f32::consts::FRAC_PI_2).cos(), (w * std::f32::consts::FRAC_PI_2).sin());
    let one = |o: i16, n: i16| (o as f32 * a + n as f32 * b).clamp(-32768.0, 32767.0) as i16;
    [one(old[0], new[0]), one(old[1], new[1])]
}

/// From any rate to the card's, by straight lines between samples: plain,
/// and good enough for 44.1 and 48 kHz music on this output.
#[derive(Default)]
pub(crate) struct Resampler {
    /// Where the next output sample falls, in input samples after `last`.
    at: f64,
    last: [f32; 2],
}

impl Resampler {
    fn feed(&mut self, input: &[[f32; 2]], rate: u32) -> Vec<[i16; 2]> {
        let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
        if rate == RATE || rate == 0 {
            return input.iter().map(|[l, r]| [to_i16(*l), to_i16(*r)]).collect();
        }
        self.feed_step(input, rate as f64 / RATE as f64)
    }

    /// The same with the step given: how many input samples each output
    /// sample moves on, for a source whose clock is not the card's.
    pub(crate) fn feed_step(&mut self, input: &[[f32; 2]], step: f64) -> Vec<[i16; 2]> {
        let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
        let mut out = Vec::with_capacity((input.len() as f64 / step) as usize + 2);
        let n = input.len() as f64;
        let last = self.last;
        // Sample i of the joined run: `last` is 0, the input from 1.
        let get = |i: usize| if i == 0 { last } else { input[i - 1] };
        while self.at < n {
            let i = self.at.floor() as usize;
            let f = (self.at - i as f64) as f32;
            let (a, b) = (get(i), get(i + 1));
            out.push([to_i16(a[0] + (b[0] - a[0]) * f), to_i16(a[1] + (b[1] - a[1]) * f)]);
            self.at += step;
        }
        self.at -= n;
        if let Some(last) = input.last() {
            self.last = *last;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_with_no_stated_length_is_measured_from_its_size() {
        // 320 kbit/s is 40,000 bytes a second: 229 seconds of it.
        let audio = 229 * 40_000;
        assert_eq!(estimated_length(audio, b"\xff\xfb\x90\x00\x00\x00\x00\x00\x00\x00", 120_000, 3.0).round(), 229.0);
        // A 100,000-byte ID3 tag (a cover in it) is not audio.
        let tag = [b'I', b'D', b'3', 4, 0, 0, 0, 0x06, 0x0d, 0x16];
        let size = 10 + ((0x06 << 14) | (0x0d << 7) | 0x16) as u64;
        assert_eq!(estimated_length(audio + size, &tag, 120_000, 3.0).round(), 229.0);
        assert_eq!(estimated_length(audio, &[], 0, 0.0), 0.0);
    }

    #[test]
    fn a_tail_fades_under_the_next_tracks_start_and_nothing_is_lost() {
        let shared = Mutex::new(Shared::default());
        let sound = Stream::buffered(1.0, 1 << 20);
        // The first track: 10 frames, the last 4 held back.
        let mut first = Out::new(4, 0.0);
        let out = first.add(&[[1000, 1000]; 10], &sound, &shared);
        assert_eq!(out.len(), 6);
        assert!(first.finish(&mut shared.lock().unwrap()));
        assert_eq!(shared.lock().unwrap().tail.as_ref().map(Vec::len), Some(4));
        // The next starts at full strength under the tail's fading.
        let mut next = Out::new(0, 0.0);
        let out = next.add(&[[0, 0]; 8], &sound, &shared);
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], [1000, 1000], "the tail at its start");
        assert!(out[3][0] < 1000 && out[3][0] > 0, "fading");
        assert_eq!(out[4], [0, 0], "the tail is over");
        assert!(shared.lock().unwrap().tail.is_none());
        // Holding nothing back, a track leaves no tail.
        assert!(!Out::new(0, 0.0).finish(&mut shared.lock().unwrap()));
    }

    #[test]
    fn a_short_track_is_not_crossed_and_the_setting_is_followed_as_it_changes() {
        let mut shared = Shared { cross: true, length: 200.0, ..Default::default() };
        assert_eq!(shared.hold(), 12 * RATE as usize);
        shared.length = 24.0;
        assert_eq!(shared.hold(), 0, "no longer than twice the overlap");
        shared.length = 0.0;
        assert_eq!(shared.hold(), 0, "a stream with no end");
        shared = Shared { cross: false, length: 200.0, ..Default::default() };
        assert_eq!(shared.hold(), 0);
    }

    #[test]
    fn the_crossfade_keeps_the_level_through_its_middle() {
        let middle = mix([10000, 10000], [10000, 10000], 0.5);
        assert!(middle[0] > 13000, "even power: {}", middle[0]);
        assert_eq!(mix([5, 5], [9, 9], 0.0), [5, 5]);
    }

    #[test]
    fn a_second_at_48_khz_becomes_a_second_at_the_cards_rate() {
        let mut r = Resampler::default();
        let input = vec![[0.5f32, -0.5]; 4800];
        let mut total = 0;
        for _ in 0..10 {
            total += r.feed(&input, 48_000).len();
        }
        assert!((total as i64 - RATE as i64).abs() <= 1, "{total}");
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_its_level_from_48_khz_to_the_cards_rate() {
        // 1 kHz at half scale, fed in chunks of 10 ms as a tuner gives it.
        let mut r = Resampler::default();
        let mut out = Vec::new();
        for chunk in 0..100 {
            let input: Vec<[f32; 2]> = (0..480).map(|i| ((chunk * 480 + i) as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).map(|v| [v, -v]).collect();
            out.extend(r.feed_step(&input, 48_000.0 / RATE as f64));
        }
        assert!((out.len() as i64 - RATE as i64).abs() <= 1, "{}", out.len());
        // A thousand cycles in the second: two thousand crossings of zero.
        let crossings = out.windows(2).filter(|w| (w[0][0] < 0) != (w[1][0] < 0)).count();
        assert!((1998..=2002).contains(&crossings), "{crossings}");
        let peak = out.iter().map(|f| f[0].unsigned_abs()).max().unwrap();
        assert!((16_000..=16_400).contains(&peak), "{peak}");
        // The right channel is the left turned over, and no chunk's edge clicks.
        assert!(out.iter().all(|f| (f[0] as i32 + f[1] as i32).abs() <= 1));
        let step = out.windows(2).map(|w| (w[1][0] as i32 - w[0][0] as i32).abs()).max().unwrap();
        assert!(step < 2_600, "{step}");
    }

    #[test]
    fn a_longer_step_makes_fewer_frames() {
        let input = vec![[0.1f32, 0.1]; 4800];
        let frames = |step: f64| {
            let mut r = Resampler::default();
            (0..10).map(|_| r.feed_step(&input, step).len()).sum::<usize>()
        };
        let even = frames(48_000.0 / RATE as f64);
        assert!(frames(48_000.0 / RATE as f64 * 1.005) < even);
        assert!(frames(48_000.0 / RATE as f64 * 0.995) > even);
    }

    /// Seconds of WAV at 44.1 kHz whose level is a thousand times the
    /// second it is in, so a frame tells where in the file it came from. (It
    /// begins at none again every thirty.)
    fn counted_wav(seconds: usize) -> Vec<u8> {
        counted_from(0, seconds)
    }

    /// The same, whose first second counts as this one.
    fn counted_from(first: usize, seconds: usize) -> Vec<u8> {
        let frames = 44_100 * seconds;
        let mut wav = Vec::new();
        let data = frames * 4;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&[16, 0, 0, 0, 1, 0, 2, 0]);
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        wav.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        wav.extend_from_slice(&[4, 0, 16, 0]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data as u32).to_le_bytes());
        for i in 0..frames {
            let level = ((first + i / 44_100) % 30) as i16 * 1000;
            wav.extend_from_slice(&level.to_le_bytes());
            wav.extend_from_slice(&level.to_le_bytes());
        }
        wav
    }

    /// The same as an MP4, a hundred packets to a second, with its index first
    /// or at its end.
    fn boxed(seconds: usize, index_first: bool) -> Vec<u8> {
        padded(0, seconds, index_first, None)
    }

    /// The same from its `first` second on, with as many frames before it and
    /// after it as an encoder puts there, loud, and a tag that says so.
    fn padded(first: usize, seconds: usize, index_first: bool, ends: Option<(u32, u32)>) -> Vec<u8> {
        fn atom(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
            let body = parts.concat();
            [&(body.len() as u32 + 8).to_be_bytes()[..], name, &body].concat()
        }
        let words = |words: &[u32]| words.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
        let own = seconds as u32 * 44_100;
        let (before, after) = ends.unwrap_or_default();
        let frames = before + own + after;
        assert_eq!(frames % 441, 0, "whole packets");
        let packets = frames / 441;
        let loud = |frames: u32| (-30_000i16).to_le_bytes().repeat(frames as usize * 2);
        let sound = atom(b"mdat", &[&loud(before), &counted_from(first, seconds)[44..], &loud(after)]);
        let named = atom(b"ftyp", &[b"M4A \0\0\0\0M4A "]);
        let tags = ends.map_or(Vec::new(), |_| {
            let said = format!(" 00000000 {before:08X} {after:08X} {own:016X} 00000000 00000000");
            let tag = atom(b"----", &[
                &atom(b"mean", &[&[0; 4], b"com.apple.iTunes"]),
                &atom(b"name", &[&[0; 4], b"iTunSMPB"]),
                &atom(b"data", &[&words(&[1, 0]), said.as_bytes()]),
            ]);
            let kind = atom(b"hdlr", &[&words(&[0, 0]), b"mdirappl", &[0; 9]]);
            atom(b"udta", &[&atom(b"meta", &[&[0; 4], &kind, &atom(b"ilst", &[&tag])])])
        });
        let index = |at: u32| {
            let entry = atom(b"lpcm", &[
                &words(&[0, 1, 2 << 16, 0, 3 << 16 | 16, 0xfffe << 16, 1 << 16, 72]),
                &44_100f64.to_be_bytes(),
                &words(&[2, 0x7f00_0000, 16, 4, 441 * 4, 441]),
            ]);
            let table = atom(b"stbl", &[
                &atom(b"stsd", &[&words(&[0, 1]), &entry]),
                &atom(b"stts", &[&words(&[0, 1, packets, 441])]),
                &atom(b"stsc", &[&words(&[0, 1, 1, packets, 1])]),
                &atom(b"stsz", &[&words(&[0, 441 * 4, packets])]),
                &atom(b"stco", &[&words(&[0, 1, at + 8])]),
            ]);
            let media = atom(b"mdia", &[
                &atom(b"mdhd", &[&words(&[0, 0, 0, 44_100, frames, 0x55c4 << 16])]),
                &atom(b"hdlr", &[&words(&[0, 0]), b"soun", &[0; 13]]),
                &atom(b"minf", &[&table]),
            ]);
            let track = atom(b"trak", &[&atom(b"tkhd", &[&words(&[3, 0, 0, 1, 0, frames]), &[0; 60]]), &media]);
            atom(b"moov", &[&atom(b"mvhd", &[&words(&[0, 0, 0, 44_100, frames]), &[0; 80]]), &track, &tags])
        };
        if index_first {
            let index = index((named.len() + index(0).len()) as u32);
            [named, index, sound].concat()
        } else {
            let index = index(named.len() as u32);
            [named, sound, index].concat()
        }
    }

    /// The levels of what was heard, one for each second.
    fn levels(heard: &[[i16; 2]]) -> Vec<i16> {
        let mut levels: Vec<i16> = heard.iter().map(|f| (f32::from(f[0]) / 1000.0).round() as i16).collect();
        levels.dedup();
        levels
    }

    /// The bytes of so many seconds of it.
    fn bytes(seconds: usize) -> usize {
        44 + seconds * 44_100 * 4
    }

    /// Serves `body` on this computer, by ranges if `ranges`; the first
    /// answers stop after `cuts` bytes, as a connection that gives out.
    fn serve(body: Vec<u8>, ranges: bool, cuts: &[usize]) -> String {
        noted(body, ranges, cuts).0
    }

    /// The same, with the places that were asked for.
    fn noted(body: Vec<u8>, ranges: bool, cuts: &[usize]) -> (String, Arc<Mutex<Vec<usize>>>) {
        let (listener, url) = asked_for();
        (url, serve_on(listener, body, ranges, cuts))
    }

    /// Serves so many seconds of a track of thirty, and after that says
    /// nothing more, or that it has no such track.
    fn once(seconds: usize, gone: bool) -> String {
        use std::io::{BufRead, BufReader, Write};
        let (listener, url) = asked_for();
        thread::spawn(move || {
            let mut kept = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut asked = BufReader::new(stream.try_clone().unwrap()).lines();
                while asked.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                if gone && !kept.is_empty() {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let body = counted_wav(30);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body[..bytes(seconds)]));
                kept.push(if gone { None } else { Some(stream) });
            }
        });
        url
    }

    /// Serves the first third of `body` each time it is asked, and then
    /// what no answer can go on with.
    fn breaking(body: &[u8]) -> String {
        use std::io::{BufRead, BufReader, Write};
        let (listener, url) = asked_for();
        let part = body[..body.len() / 3].to_vec();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut asked = BufReader::new(stream.try_clone().unwrap()).lines();
                while asked.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", part.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&part)).and_then(|_| stream.write_all(b"\r\nno length\r\n"));
            }
        });
        url
    }

    /// An address on this computer that nothing answers yet.
    fn asked_for() -> (std::net::TcpListener, String) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/track.wav", listener.local_addr().unwrap());
        (listener, url)
    }

    fn serve_on(listener: std::net::TcpListener, body: Vec<u8>, ranges: bool, cuts: &[usize]) -> Arc<Mutex<Vec<usize>>> {
        use std::io::{BufRead, BufReader, Write};
        let mut cuts = cuts.to_vec().into_iter();
        let kind = if body[4..].starts_with(b"ftyp") { "audio/mp4" } else { "audio/wav" };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let places = asked.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut from = None;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = r.trim().trim_end_matches('-').parse::<usize>().ok();
                    }
                }
                let at = from.filter(|_| ranges).unwrap_or(0);
                places.lock().unwrap().push(at);
                let head = if from.is_some() && ranges {
                    format!("HTTP/1.1 206 Partial Content\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Range: bytes {at}-{}/{}\r\nConnection: close\r\n\r\n", body.len() - at, body.len() - 1, body.len())
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                };
                let end = cuts.next().map_or(body.len(), |n| at.saturating_add(n).min(body.len()));
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body[at..end]));
            }
        });
        asked
    }

    /// Everything the player gives, taken as a card would take it, until
    /// the track ends; with a move to `seek` seconds once one second has
    /// been taken.
    fn played(url: &str, seek: Option<f32>) -> (Vec<[i16; 2]>, Option<f32>) {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(url.to_owned()));
        let mut heard = Vec::new();
        let mut after = None;
        let started = std::time::Instant::now();
        loop {
            assert!(started.elapsed() < Duration::from_secs(30), "it never ended");
            if let Some(end) = player.take_end() {
                assert_eq!(end, End::Over);
                break;
            }
            let frames = player.sound.take_frames_for_test(RATE as usize / 10);
            if frames.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
            heard.extend(frames);
            if let Some(to) = seek.filter(|_| after.is_none() && heard.len() >= RATE as usize) {
                player.apply(LocalOut::SeekTo(to));
                after = Some(heard.len() as f32);
                // Nothing of the place left behind plays after the move.
                heard.clear();
                thread::sleep(Duration::from_millis(200));
                assert!((player.position() - to).abs() < 0.3, "at {} after a move to {to}", player.position());
            }
        }
        (heard, after)
    }

    #[test]
    fn a_move_within_a_track_plays_from_the_place_asked_for() {
        let seconds = |frames: usize| frames as f32 / RATE as f32;
        for ranges in [true, false] {
            let url = serve(counted_wav(10), ranges, &[]);
            let (heard, _) = played(&url, Some(7.0));

            assert!(heard.first().is_some_and(|f| (f[0] - 7000).abs() <= 2), "{:?}, ranges {ranges}", heard.first());
            assert!((seconds(heard.len()) - 3.0).abs() < 0.1, "{} s after the move, ranges {ranges}", seconds(heard.len()));
        }
    }

    #[test]
    fn a_track_that_begins_at_a_place_is_fetched_from_there_only() {
        for pause in [false, true] {
            for body in [counted_wav(20), boxed(20, true)] {
                let (url, asked) = noted(body, true, &[]);
                let mut player = Player::new("http://unused.invalid", None);
                let outs = [Some(LocalOut::Play(url)), pause.then_some(LocalOut::Pause), Some(LocalOut::SeekTo(12.0))];
                player.apply_all(outs.into_iter().flatten().collect());
                assert_eq!((player.position(), player.playing()), (12.0, !pause));
                until("it says its length", || player.length() == 20.0);
                player.apply(LocalOut::Resume);
                assert_eq!(levels(&heard_until(&mut player, |player, _| player.take_end().is_some())), (12..20).collect::<Vec<i16>>());
                let asked = asked.lock().unwrap();
                assert!(asked.len() == 2 && asked[1] > bytes(11), "{asked:?}");
            }
        }
    }

    #[test]
    fn a_track_that_begins_past_its_end_is_over_at_once() {
        for body in [counted_wav(20), boxed(20, true)] {
            let (url, asked) = noted(body, true, &[]);
            let mut player = Player::new("http://unused.invalid", None);
            player.apply_all(vec![LocalOut::Play(url), LocalOut::SeekTo(1_400.0)]);
            let mut end = None;
            until("its end", || {
                end = player.take_end();
                end.is_some()
            });
            assert_eq!((end, player.sound.len(), player.playing()), (Some(End::Over), 0, false));
            assert_eq!(asked.lock().unwrap().len(), 1, "it is not gone back to");
        }
    }

    #[test]
    fn an_mp4_is_heard_while_the_rest_of_it_still_comes() {
        use std::io::{BufRead, BufReader, Write};
        let (listener, url) = asked_for();
        let (more, wait) = std::sync::mpsc::channel::<()>();
        thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut asked = BufReader::new(stream.try_clone().unwrap()).lines();
            while asked.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
            let body = boxed(20, true);
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).unwrap();
            stream.write_all(&body[..bytes(4)]).unwrap();
            wait.recv().unwrap();
            stream.write_all(&body[bytes(4)..]).unwrap();
        });
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(url));
        let mut heard = heard_until(&mut player, |_, frames| frames >= RATE as usize * 3);
        assert_eq!(player.length(), 20.0, "it says how long it is before all of it is here");
        more.send(()).unwrap();
        heard.extend(heard_until(&mut player, |player, _| player.take_end().is_some()));

        assert_eq!(levels(&heard), (0..20).collect::<Vec<i16>>());
        assert!((heard.len() as f32 / RATE as f32 - 20.0).abs() < 0.1);
    }

    #[test]
    fn an_mp4_plays_wherever_its_index_is() {
        for index_first in [true, false] {
            for ranges in [true, false] {
                let (url, asked) = noted(boxed(10, index_first), ranges, &[]);
                let (heard, _) = played(&url, None);
                assert_eq!(levels(&heard), (0..10).collect::<Vec<i16>>(), "index first {index_first}");
                assert_eq!(*asked.lock().unwrap(), [0], "it is asked for once");

                let (url, asked) = noted(boxed(20, index_first), ranges, &[]);
                let (heard, _) = played(&url, Some(12.0));
                assert_eq!(levels(&heard), (12..20).collect::<Vec<i16>>(), "index first {index_first}, ranges {ranges}");
                assert!((heard.len() as f32 / RATE as f32 - 8.0).abs() < 0.1);
                // From the place on, where the server gives that.
                let asked = asked.lock().unwrap();
                assert_eq!(asked.last().is_some_and(|at| *at > bytes(11)), ranges, "{asked:?}");
                assert_eq!(asked[..2], [0, 0]);
                assert_eq!(asked.len(), if !ranges { 2 } else if index_first { 3 } else { 4 }, "{asked:?}");
            }
        }
    }

    #[test]
    fn what_an_encoder_put_at_either_end_of_an_mp4_is_not_heard() {
        let ends = Some((2_112, 534));
        let own = |heard: &[[i16; 2]]| heard.iter().all(|f| f[0] >= 0);
        for index_first in [true, false] {
            let url = serve(padded(0, 10, index_first, ends), true, &[]);
            let (heard, _) = played(&url, None);
            assert_eq!((heard.len(), own(&heard)), (RATE as usize * 10, true));
            assert_eq!(levels(&heard), (0..10).collect::<Vec<i16>>());
            let (heard, _) = played(&url, Some(7.5));
            assert_eq!((heard.len(), own(&heard)), (RATE as usize * 5 / 2, true), "the place asked for is the sound's own");
        }
        // Three parts of a song join as if it had never been cut.
        let part = |first, seconds| serve(padded(first, seconds, true, ends), true, &[]);
        let mut parts = [part(4, 3), part(7, 5)].into_iter();
        let mut player = with_next(part(0, 4), &parts.next().unwrap());
        let heard = heard_until(&mut player, |player, _| {
            if player.went_on() && let Some(next) = parts.next() {
                assert!([4.0, 3.0].contains(&player.length()), "{}", player.length());
                player.apply(LocalOut::Ready(Some(next)));
            }
            player.take_end().is_some()
        });
        assert_eq!((heard.len(), own(&heard)), (RATE as usize * 12, true));
        assert_eq!(levels(&heard), (0..12).collect::<Vec<i16>>());
        // A tag that speaks of another length is not believed.
        let mut other = padded(0, 3, true, ends);
        let at = other.windows(8).position(|w| w == b"iTunSMPB").unwrap() + 8 + 16 + 9;
        other[at..at + 8].copy_from_slice(b" 0000999");
        let (heard, _) = played(&serve(other, true, &[]), None);
        assert_eq!((heard.len(), own(&heard)), (RATE as usize * 3 + 2_112 + 534, false));
    }

    #[test]
    fn an_mp4_cut_off_is_heard_as_far_as_it_came_and_taken_up_there() {
        for ranges in [true, false] {
            let (heard, _) = played(&serve(boxed(12, true), ranges, &[bytes(5)]), None);
            assert_eq!(levels(&heard), (0..12).collect::<Vec<i16>>(), "ranges {ranges}");
            assert!((heard.len() as f32 / RATE as f32 - 12.0).abs() < 0.2);
        }
    }

    #[test]
    fn a_large_mp4_is_read_as_it_is_played() {
        // More than is kept: its zeros stand for hours of sound.
        let index = boxed(6, true);
        let large = |ranges: bool| {
            use std::io::{BufRead, BufReader, Write};
            let (listener, url) = asked_for();
            let body = index.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                    let mut from = 0;
                    while let Some(Ok(line)) = lines.next().filter(|line| line.as_ref().is_ok_and(|line| !line.is_empty())) {
                        if let Some(at) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            from = at.trim_end_matches('-').parse::<usize>().unwrap();
                        }
                    }
                    let whole = WHOLE_MOST as usize + 1;
                    let _ = if ranges && from > 0 {
                        write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{whole}\r\n\r\n", whole - from, whole - 1)
                    } else {
                        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {whole}\r\n{}\r\n", if ranges { "Accept-Ranges: bytes\r\n" } else { "" })
                    };
                    let _ = stream.write_all(body.get(from..).unwrap_or_default());
                }
            });
            url
        };
        for ranges in [true, false] {
            assert_eq!(levels(&played(&large(ranges), None).0), (0..6).collect::<Vec<i16>>(), "ranges {ranges}");
        }
    }

    #[test]
    fn a_track_whose_connection_gives_out_is_taken_up_where_it_stopped() {
        for ranges in [true, false] {
            let (heard, _) = played(&serve(counted_wav(10), ranges, &[bytes(3)]), None);
            let seconds = heard.len() as f32 / RATE as f32;
            assert!((seconds - 10.0).abs() < 0.2, "{seconds} s heard of 10, ranges {ranges}");
            // Each second's level in turn, none twice.
            assert_eq!(levels(&heard), (0..10).collect::<Vec<i16>>(), "ranges {ranges}");
        }
    }

    #[test]
    fn a_track_cut_off_again_and_again_is_heard_once_to_its_end() {
        // Every eleven seconds, which is more often in all than it is gone
        // back to at one place. (Taken up, it is asked for twice: for what
        // it is, and then from the place on.)
        let cuts = [bytes(11), usize::MAX, 11 * 44_100 * 4].into_iter().chain([usize::MAX, 11 * 44_100 * 4].repeat(3)).collect::<Vec<_>>();
        let (heard, _) = played(&serve(counted_wav(60), true, &cuts), None);
        let seconds = heard.len() as f32 / RATE as f32;
        assert!((seconds - 60.0).abs() < 0.2, "{seconds} s heard of 60");
        assert_eq!(levels(&heard), (0..60).map(|second| second % 30).collect::<Vec<i16>>());
    }

    #[test]
    fn a_track_shorter_than_it_says_is_heard_once_and_is_over() {
        let mut wav = counted_wav(20);
        wav.truncate(bytes(6));
        let begun = std::time::Instant::now();
        let (heard, _) = played(&serve(wav, true, &[]), None);
        assert_eq!(levels(&heard), (0..6).collect::<Vec<i16>>());
        assert!(begun.elapsed() < Duration::from_secs(1), "it is looked at once more, and no longer waited for");
    }

    #[test]
    fn a_track_lost_in_its_last_seconds_is_over() {
        // It is gone back to once, for what is left of it.
        let (heard, _) = played(&serve(counted_wav(10), true, &[bytes(8)]), None);
        assert_eq!(levels(&heard), (0..10).collect::<Vec<i16>>());
        let mut wav = counted_wav(10);
        wav.truncate(bytes(8));
        assert_eq!(levels(&played(&serve(wav, true, &[]), None).0), (0..8).collect::<Vec<i16>>());
        assert_eq!(how(&once(26, true)).0, End::Over);
    }

    /// How what is at `url` ends, whether there is any use in going back
    /// there, and how many seconds of it are heard.
    fn how(url: &str) -> (End, bool, f32) {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(url.to_owned()));
        let started = std::time::Instant::now();
        let mut heard = 0;
        loop {
            assert!(started.elapsed() < Duration::from_secs(30), "it never ended");
            if let Some(end) = player.take_end() {
                return (end, player.spent(), heard as f32 / RATE as f32);
            }
            let frames = player.sound.take_frames_for_test(RATE as usize / 4);
            if frames.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
            heard += frames.len();
        }
    }

    #[test]
    fn a_track_that_gives_out_for_good_has_not_come_to_its_end() {
        assert_eq!(how(&serve(counted_wav(2), true, &[])).0, End::Over);
        let (end, spent, seconds) = how(&breaking(&counted_wav(30)));
        assert_eq!((end, spent), (End::Broke, false));
        assert!((seconds - 10.0).abs() < 0.2, "{seconds} s heard of 10, and none of them twice");
        // Nothing at its address at all, and nothing any more.
        let (listener, url) = asked_for();
        drop(listener);
        assert_eq!(how(&url), (End::Unplayed, false, 0.0));
        let begun = std::time::Instant::now();
        let (end, spent, seconds) = how(&once(10, true));
        assert_eq!((end, spent), (End::Broke, true));
        assert!((seconds - 10.0).abs() < 0.2, "{seconds} s heard of 10");
        assert!(begun.elapsed() < Duration::from_secs(1), "a server that says so is not asked again");
    }

    #[test]
    fn a_live_station_with_nothing_new_is_let_go_and_not_begun_again() {
        let (end, spent, seconds) = how(&crate::hls::tests::station(4));
        assert_eq!((end, spent), (End::Broke, true));
        assert!((seconds - 4.0).abs() < 0.2, "{seconds} s heard of 4");
    }

    #[test]
    fn a_track_with_nothing_to_be_heard_says_so_only_while_it_plays() {
        let mut player = Player::new("http://unused.invalid", None);
        assert_eq!(player.dry(), None);
        // Its server does not answer, and then another stops partway.
        let (listener, url) = asked_for();
        player.apply(LocalOut::Play(url));
        player.dry();
        thread::sleep(Duration::from_millis(50));
        assert!(player.dry().is_some_and(|dry| dry.seconds > 0.04 && !dry.begun && !dry.live));
        drop(listener);
        player.apply(LocalOut::Play(once(3, false)));
        let heard = heard_until(&mut player, |player, heard| heard > 2 * RATE as usize && player.dry().is_some_and(|dry| dry.seconds > 0.1));
        assert_eq!(levels(&heard), [0, 1, 2]);
        assert!(player.dry().is_some_and(|dry| dry.begun && !dry.live));
        player.apply(LocalOut::Pause);
        assert_eq!(player.dry(), None);
    }

    #[test]
    fn a_track_moved_within_before_it_is_heard_knows_its_length() {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(serve(counted_wav(10), true, &[])));
        player.apply(LocalOut::SeekTo(7.0));
        let heard = heard_until(&mut player, |_, heard| heard > 0);
        assert_eq!((player.length(), levels(&heard)), (10.0, vec![7]));
    }

    #[test]
    fn a_track_with_nothing_after_it_is_heard_to_its_end_and_that_is_said_once() {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Crossfade(true));
        player.apply(LocalOut::Play(serve(counted_wav(30), true, &[])));
        let (mut heard, mut ended) = (0, None);
        let started = std::time::Instant::now();
        while !player.settle() {
            assert!(started.elapsed() < Duration::from_secs(30), "it never ended");
            if let Some(end) = player.take_end() {
                assert!(end == End::Over && ended.is_none() && player.playing(), "its last seconds are still to be heard");
                ended = Some(heard);
            }
            let frames = player.sound.take_frames_for_test(RATE as usize / 4);
            if frames.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
            heard += frames.len();
        }
        let seconds = |frames: usize| frames as f32 / RATE as f32;
        assert!(ended.is_some_and(|at| seconds(at) < 20.0), "{ended:?}");
        assert!((seconds(heard) - 30.0).abs() < 0.1, "{} s heard of 30", seconds(heard));
        assert!(!player.playing() && !player.settle() && player.take_end().is_none());
    }

    /// Seconds of what the player gives, as a card would take it, until
    /// `done` says so. (The last of the stream is taken once nothing more has
    /// come for a while: a card would still be playing it.)
    fn heard_until(player: &mut Player, mut done: impl FnMut(&mut Player, usize) -> bool) -> Vec<[i16; 2]> {
        const LAST: usize = RATE as usize / 10;
        let started = std::time::Instant::now();
        let mut heard = Vec::new();
        while !done(player, heard.len()) {
            assert!(started.elapsed() < Duration::from_secs(30), "it never came");
            let held = player.sound.len();
            let ready = if held > LAST {
                held - LAST
            } else {
                thread::sleep(Duration::from_millis(if held == 0 { 5 } else { 60 }));
                if player.sound.len() == held { held } else { 0 }
            };
            heard.extend(player.sound.take_frames_for_test(ready.min(RATE as usize / 4)));
        }
        heard
    }

    /// A track of 30 seconds that has said its end with its last seconds
    /// still to be heard, and what has been heard of it.
    fn ending() -> (Player, usize) {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Crossfade(true));
        player.apply(LocalOut::Play(serve(counted_wav(30), true, &[])));
        let heard = heard_until(&mut player, |player, _| player.take_end().is_some()).len();
        assert!(player.lasts() && heard < 20 * RATE as usize, "{heard}");
        (player, heard)
    }

    #[test]
    fn a_pause_in_a_tracks_last_seconds_keeps_them() {
        let (mut player, before) = ending();
        player.apply(LocalOut::Pause);
        thread::sleep(Duration::from_millis(100));
        assert!(!player.playing() && player.lasts() && !player.settle(), "it waits where it is");
        player.apply(LocalOut::Resume);
        let after = heard_until(&mut player, |player, _| player.settle()).len();
        let seconds = (before + after) as f32 / RATE as f32;
        assert!((seconds - 30.0).abs() < 0.1, "{seconds} s heard of 30");
    }

    #[test]
    fn a_track_that_is_paused_from_the_start_says_its_length() {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(serve(counted_wav(30), true, &[])));
        player.apply(LocalOut::Pause);
        let waited = std::time::Instant::now();
        while player.length() == 0.0 && waited.elapsed().as_secs() < 10 {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((player.length(), player.position()), (30.0, 0.0));
        assert!(player.lasts() && !player.playing());
    }

    #[test]
    fn a_pause_before_the_next_track_is_heard_leaves_nothing_of_the_one_before() {
        let (mut player, _) = ending();
        let (listener, url) = asked_for();
        player.apply(LocalOut::Follow(url));
        player.apply(LocalOut::Pause);
        assert_eq!(player.sound.len(), 0);
        serve_on(listener, counted_wav(4), true, &[]);
        player.apply(LocalOut::Resume);
        let heard = heard_until(&mut player, |_, heard| heard > 3 * RATE as usize);
        assert_eq!(levels(&heard), [0, 1, 2, 3]);
        assert!((player.position() - heard.len() as f32 / RATE as f32).abs() < 0.01, "at {}", player.position());
    }

    #[test]
    fn a_track_that_follows_is_at_its_top_until_something_of_it_is_heard() {
        let (mut player, _) = ending();
        assert!(player.position() > 10.0);
        let (listener, url) = asked_for();
        player.apply(LocalOut::Follow(url));
        assert_eq!((player.position(), player.length()), (0.0, 0.0));
        serve_on(listener, counted_wav(20), true, &[]);
        heard_until(&mut player, |player, _| player.position() > 2.0);
        assert_eq!(player.length(), 20.0);
        // One that can't be had is at no other place either.
        let (mut player, _) = ending();
        player.apply(LocalOut::Follow("http://127.0.0.1:1/gone.wav".into()));
        let mut places = Vec::new();
        heard_until(&mut player, |player, _| {
            places.push(player.position());
            player.take_end() == Some(End::Unplayed)
        });
        assert!(places.iter().all(|place| *place == 0.0), "{places:?}");
    }

    #[test]
    fn a_stop_is_silent_at_once_in_a_tracks_last_seconds_too() {
        let (mut player, _) = ending();
        player.apply(LocalOut::Stop);
        for _ in 0..10 {
            assert_eq!(player.sound.len(), 0);
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!player.lasts() && !player.settle() && player.take_end().is_none());
    }

    /// So many seconds counted from `first`, which can be had once only.
    fn had_once(first: usize, seconds: usize) -> String {
        serve(counted_from(first, seconds), true, &[usize::MAX, 0, 0, 0, 0, 0, 0, 0, 0])
    }

    /// A track plays, and another is made ready to follow it.
    fn with_next(url: String, next: &str) -> Player {
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Play(url));
        player.apply(LocalOut::Ready(Some(next.to_owned())));
        player
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// What is heard until the track that plays has ended, and how often the
    /// player went on by itself meanwhile.
    fn to_the_end(player: &mut Player) -> (Vec<i16>, f32, usize) {
        let mut went_on = 0;
        let heard = heard_until(player, |player, _| {
            went_on += usize::from(player.went_on());
            player.take_end().inspect(|end| assert_eq!(*end, End::Over)).is_some()
        });
        (levels(&heard), heard.len() as f32 / RATE as f32, went_on)
    }

    #[test]
    fn what_was_made_ready_goes_in_right_behind_the_track_playing() {
        const SECOND: usize = RATE as usize;
        let mut player = with_next(had_once(1, 1), &had_once(5, 1));
        // Nothing is taken from the stream until both are in it.
        until("the two are never together", || player.sound.len() == 2 * SECOND);
        assert!(!player.went_on() && player.take_end().is_none());
        let mut heard = player.sound.take_frames_for_test(SECOND - 10);
        assert!(!player.went_on() && player.next_in().is_some_and(|wait| wait < Duration::from_millis(1)));
        assert!(player.position() > 0.99);
        heard.extend(player.sound.take_frames_for_test(110));
        assert!(player.went_on(), "it says so as the first of it is heard");
        assert!(!player.went_on() && player.next_in().is_none(), "and once");
        assert!((player.position() - 100.0 / RATE as f32).abs() < 0.0001, "at {}", player.position());
        heard.extend(player.sound.take_frames_for_test(2 * SECOND));
        assert_eq!((levels(&heard), heard.len()), (vec![1, 5], 2 * SECOND));
        until("it never ends", || player.take_end() == Some(End::Over));
        assert!(!player.lasts());
    }

    #[test]
    fn one_track_after_another_is_made_ready_and_each_is_as_long_as_it_says() {
        let mut player = with_next(had_once(0, 3), &had_once(3, 4));
        let mut heard = heard_until(&mut player, |player, _| player.went_on());
        assert_eq!(player.length(), 4.0);
        player.apply(LocalOut::Ready(Some(had_once(7, 5))));
        heard.extend(heard_until(&mut player, |player, _| player.went_on()));
        assert_eq!(player.length(), 5.0);
        // Moved within, it is as any other track.
        player.apply(LocalOut::SeekTo(3.0));
        heard.retain(|frame| frame[0] < 6500);
        assert_eq!((levels(&heard), heard.len()), ((0..7).collect(), 7 * RATE as usize), "nothing is lost where they meet");
    }

    #[test]
    fn what_is_not_to_follow_by_itself_is_kept_and_not_heard() {
        let next = had_once(5, 2);
        let mut player = with_next(had_once(0, 3), &next);
        player.apply(LocalOut::Ready(None));
        assert_eq!(to_the_end(&mut player), (vec![0, 1, 2], 3.0, 0));
        thread::sleep(Duration::from_millis(60));
        assert_eq!(player.sound.len(), 0);
        // Its turn comes after all, and it is here already.
        player.apply(LocalOut::Follow(next));
        assert_eq!(to_the_end(&mut player), (vec![5, 6], 2.0, 0));
        // It may be told of again, too.
        let next = had_once(5, 2);
        let mut player = with_next(had_once(0, 3), &next);
        player.apply(LocalOut::Ready(None));
        player.apply(LocalOut::Ready(Some(next)));
        assert_eq!(to_the_end(&mut player), (vec![0, 1, 2, 5, 6], 5.0, 1));
        // Chosen by hand, it is heard at once.
        let next = had_once(5, 2);
        let mut player = with_next(had_once(0, 3), &next);
        heard_until(&mut player, |_, heard| heard > 0);
        player.apply(LocalOut::Ready(None));
        player.apply(LocalOut::Play(next));
        assert_eq!(to_the_end(&mut player), (vec![5, 6], 2.0, 0));
    }

    #[test]
    fn what_has_gone_in_is_taken_out_again() {
        const SECOND: usize = RATE as usize;
        let next = serve(counted_from(5, 1), true, &[]);
        let together = || {
            let player = with_next(had_once(1, 1), &next);
            until("the two are never together", || player.sound.len() == 2 * SECOND);
            player
        };
        let mut player = together();
        player.apply(LocalOut::Ready(None));
        assert_eq!(player.sound.len(), SECOND);
        assert_eq!(to_the_end(&mut player), (vec![1], 1.0, 0), "the track playing has an end again");
        player.apply(LocalOut::Follow(next.clone()));
        assert_eq!(to_the_end(&mut player), (vec![5], 1.0, 0));
        // It is heard already: then it plays, and says so.
        let mut player = together();
        player.sound.take_frames_for_test(SECOND + 1);
        player.apply(LocalOut::Ready(None));
        assert!(player.went_on() && player.sound.len() == SECOND - 1);
        // Another, a stop, and a pause.
        let mut player = together();
        player.apply(LocalOut::Play(had_once(8, 1)));
        assert_eq!(to_the_end(&mut player), (vec![8], 1.0, 0));
        let mut player = together();
        player.apply(LocalOut::Stop);
        thread::sleep(Duration::from_millis(60));
        assert!(player.sound.len() == 0 && !player.lasts() && !player.went_on() && player.take_end().is_none());
        let mut player = together();
        player.apply(LocalOut::Pause);
        player.apply(LocalOut::Resume);
        assert_eq!(to_the_end(&mut player), (vec![1, 5], 2.0, 1));
    }

    #[test]
    fn a_move_lets_go_of_what_was_made_ready() {
        let mut player = with_next(serve(counted_wav(10), true, &[]), &had_once(20, 2));
        heard_until(&mut player, |_, heard| heard > 0);
        player.apply(LocalOut::SeekTo(8.0));
        assert_eq!(to_the_end(&mut player), (vec![8, 9], 2.0, 0));
    }

    #[test]
    fn what_comes_too_late_follows_when_it_is_asked_for() {
        let (listener, next) = asked_for();
        let mut player = with_next(had_once(0, 2), &next);
        assert_eq!(to_the_end(&mut player), (vec![0, 1], 2.0, 0));
        player.apply(LocalOut::Follow(next));
        assert_eq!((player.position(), player.length()), (0.0, 0.0));
        assert!(player.playing() && player.take_end().is_none());
        // It was asked for once, and that is answered now.
        serve_on(listener, counted_from(5, 2), true, &[usize::MAX, 0, 0, 0, 0]);
        let heard = heard_until(&mut player, |player, _| player.position() > 1.4);
        assert_eq!((levels(&heard), player.length()), (vec![5, 6], 2.0));
        assert_eq!(to_the_end(&mut player).2, 0);
    }

    #[test]
    fn what_could_not_be_had_ahead_is_asked_for_again_in_its_turn() {
        let (listener, next) = asked_for();
        let at = listener.local_addr().unwrap();
        drop(listener);
        let mut player = with_next(had_once(0, 2), &next);
        assert_eq!(to_the_end(&mut player), (vec![0, 1], 2.0, 0));
        serve_on(std::net::TcpListener::bind(at).unwrap(), counted_from(5, 2), true, &[]);
        player.apply(LocalOut::Follow(next));
        assert_eq!(to_the_end(&mut player), (vec![5, 6], 2.0, 0));
        // Not to be had then either, it says so.
        let (listener, next) = asked_for();
        drop(listener);
        let mut player = with_next(had_once(0, 2), &next);
        to_the_end(&mut player);
        player.apply(LocalOut::Follow(next));
        until("it never says so", || player.take_end() == Some(End::Unplayed));
    }

    #[test]
    fn nothing_follows_by_itself_where_a_track_gives_out() {
        let mut player = with_next(breaking(&counted_wav(9)), &had_once(20, 2));
        let heard = heard_until(&mut player, |player, _| player.take_end().inspect(|end| assert_eq!(*end, End::Broke)).is_some());
        assert_eq!(levels(&heard), [0, 1, 2]);
        assert!(!player.went_on());
    }

    #[test]
    fn what_was_made_ready_is_crossed_with_the_track_before_as_any_other() {
        let next = had_once(0, 20);
        let mut player = Player::new("http://unused.invalid", None);
        player.apply(LocalOut::Crossfade(true));
        player.apply(LocalOut::Play(had_once(0, 30)));
        player.apply(LocalOut::Ready(Some(next.clone())));
        // It says its end with sound still in the stream, as it does where a
        // card takes that in its own time.
        let mut heard = heard_until(&mut player, |_, heard| heard >= 17 * RATE as usize).len();
        until("it never ends", || player.take_end().is_some());
        assert!(player.lasts() && !player.went_on());
        player.apply(LocalOut::Follow(next));
        heard += heard_until(&mut player, |player, _| player.take_end().is_some()).len();
        // (The second has none after it, and says its end before its last
        // seconds are heard, unless it is too short to be crossed.)
        assert!((heard as f32 / RATE as f32 - 38.0).abs() < 0.1, "{} s heard of 38", heard as f32 / RATE as f32);
    }

    /// For a check by hand: the address in `SONORA_PLAY_URL` (an HLS
    /// playlist made with ffmpeg and served on this computer, say) is
    /// played through, moved within to `SONORA_PLAY_SEEK` seconds if set. Of
    /// several, with spaces between them, each is made ready while the one
    /// before plays. What is heard goes into the file `SONORA_PLAY_INTO`, if
    /// set, as 16-bit samples.
    #[test]
    #[ignore]
    fn an_address_from_the_environment_plays() {
        let Ok(urls) = std::env::var("SONORA_PLAY_URL") else { return };
        let mut urls = urls.split_whitespace().map(str::to_owned);
        let url = urls.next().unwrap();
        let seek = std::env::var("SONORA_PLAY_SEEK").ok().and_then(|s| s.parse().ok());
        let heard = if let Some(next) = urls.next() {
            let mut player = with_next(url, &next);
            let (mut heard, mut done) = (Vec::new(), false);
            while !done {
                heard.extend(heard_until(&mut player, |player, frames| {
                    done = player.take_end().is_some();
                    if player.went_on() && let Some(next) = urls.next() {
                        player.apply(LocalOut::Ready(Some(next)));
                    }
                    done || frames >= RATE as usize * 60
                }));
            }
            heard
        } else {
            played(&url, seek).0
        };
        let loud = heard.iter().filter(|f| f[0].unsigned_abs() > 1000).count();
        eprintln!("{:.2} s heard, {loud} frames of it loud", heard.len() as f32 / RATE as f32);
        if let Ok(file) = std::env::var("SONORA_PLAY_INTO") {
            std::fs::write(file, heard.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        }
        assert!(loud > 0);
    }
}
