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
//! A move within a track fetches it again from the place asked for, by a
//! range request where the server takes one. A track that stops well short
//! of its length, or whose connection gives out, is fetched again and taken
//! up where it stopped, a few times while what was decoded ahead is heard,
//! before it is called an end. A stream without a length is not: only the
//! app knows whether that is a station or a song, and so where it goes on.

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::app::LocalOut;
use sonora_ui::sound::RATE;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use crate::audio::Stream;
use crate::fm::{News, Radio};
use crate::hls::Hls;

/// What is held decoded ahead of the card: two seconds, for a network
/// that pauses now and then.
const AHEAD: usize = RATE as usize * 2;
/// A file whose index may come at its end (MP4) is fetched whole first,
/// up to this size; a larger one is tried as it comes.
const WHOLE_MOST: u64 = 96 * 1024 * 1024;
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

/// Whether a track's thread is still the one wanted: a newer track, a
/// move within it, or a stop leaves it behind.
#[derive(Clone)]
pub(crate) struct Alive {
    current: Arc<AtomicU64>,
    generation: u64,
}

impl Alive {
    pub(crate) fn get(&self) -> bool {
        self.current.load(Ordering::SeqCst) == self.generation
    }

    /// One that never stops, for a check run alone.
    #[cfg(test)]
    pub(crate) fn always() -> Alive {
        Alive { current: Arc::new(AtomicU64::new(0)), generation: 0 }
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
    /// Bumped for each track; a thread whose number is old stops.
    generation: Arc<AtomicU64>,
    shared: Arc<Mutex<Shared>>,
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
            generation: Arc::new(AtomicU64::new(0)),
            shared: Arc::default(),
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

    pub fn apply(&mut self, out: LocalOut) {
        match out {
            LocalOut::Play(url) => self.play(&url, false),
            LocalOut::Follow(url) => self.play(&url, true),
            LocalOut::SeekTo(seconds) => self.seek(seconds),
            LocalOut::Tune(khz) => self.tune(khz),
            LocalOut::Seek(up) => {
                if let Some(radio) = self.radio.as_ref().filter(|_| self.tuned && self.playing()) {
                    let (current, generation) = (self.generation.clone(), self.generation.load(Ordering::SeqCst));
                    radio.seek(up, move || current.load(Ordering::SeqCst) == generation, self.news.clone());
                }
            }
            LocalOut::Pause => {
                self.paused = true;
                // The tuner has nothing to take up later: it stops, and
                // Play tunes it again.
                if self.tuned {
                    self.generation.fetch_add(1, Ordering::SeqCst);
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
                self.generation.fetch_add(1, Ordering::SeqCst);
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

    /// The tuner at `khz`, in place of whatever played.
    fn tune(&mut self, khz: u32) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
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
        let current = self.generation.clone();
        radio.play(khz, self.sound.clone(), move || current.load(Ordering::SeqCst) == generation, self.news.clone());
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

    /// `follow`: the track before ended by itself, so what is left of it
    /// is kept: a tail waiting to be faded under this one, or one already
    /// playing out, which this one comes after with no cut. A track the
    /// owner chose starts from silence.
    fn play(&mut self, url: &str, follow: bool) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        // Nothing of the tuner's is kept under a track.
        let follow = follow && !std::mem::take(&mut self.tuned);
        let url = if url.starts_with('/') { format!("{}{url}", self.base) } else { url.to_owned() };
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
                shared.start = 0.0;
                self.sound.clear();
            }
            shared.begun = false;
            shared.cut = false;
            shared.length = 0.0;
            shared.estimated = false;
            shared.live = false;
            shared.end = None;
        }
        self.loaded = true;
        self.paused = false;
        self.url = url;
        self.run(generation, 0.0);
    }

    /// Move within the track held, playing or paused as it was: what is
    /// decoded ahead is dropped, and the track fetched again from there.
    fn seek(&mut self, to: f32) {
        if self.tuned || !self.loaded || self.url.is_empty() {
            return;
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.follows = false;
        {
            let mut shared = self.shared.lock().unwrap();
            self.sound.clear();
            // An overlap under way ends: the tail is let go.
            shared.tail = None;
            shared.ending = false;
            shared.end = None;
            shared.cut = false;
            shared.base = self.sound.taken();
            shared.start = to.max(0.0);
        }
        self.run(generation, to.max(0.0));
    }

    /// The track's thread: fetch, decode and feed from `from` seconds in,
    /// fetched again where it gives out, then tell its end.
    fn run(&mut self, generation: u64, from: f32) {
        self.done = Arc::new(AtomicBool::new(false));
        self.flows = Arc::new(AtomicBool::new(false));
        self.dry = None;
        let alive = Alive { current: self.generation.clone(), generation };
        let (url, sound, shared, done, heard) = (self.url.clone(), self.sound.clone(), self.shared.clone(), self.done.clone(), self.flows.clone());
        thread::spawn(move || {
            let mut out = Out::new(0, from);
            let mut from = f64::from(from);
            // How many times running it has given out, and where it last did.
            let (mut short, mut gave_out) = (0, 0.0);
            let arrived = AtomicBool::new(false);
            let result = loop {
                let mut reached = from;
                let result = decode(&url, from, &sound, &alive, &heard, &arrived, &shared, &mut out, &mut reached);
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
            let end = match &result {
                Ok(()) => End::Over,
                Err(_) if heard.load(Ordering::SeqCst) => End::Broke,
                Err(_) => End::Unplayed,
            };
            let mut early = false;
            if end != End::Unplayed {
                let mut shared = shared.lock().unwrap();
                if alive.get() && out.finish(&mut shared) {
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
            while alive.get() && sound.len() > 0 {
                thread::sleep(Duration::from_millis(50));
            }
            if alive.get() {
                shared.lock().unwrap().end = Some(end);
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

/// A file fetched by range requests, so that a reader can move within it
/// (`MediaSource`). A server that answers a range with the whole file is
/// read from its start up to the place asked for.
struct Ranged {
    agent: ureq::Agent,
    url: String,
    len: u64,
    pos: u64,
    reader: Option<Body>,
    ranges: bool,
}

impl Ranged {
    /// From the answer to a request for the whole of it, as a range.
    fn new(agent: ureq::Agent, url: &str, response: ureq::Response) -> Ranged {
        let ranges = response.status() == 206;
        let whole = response.header("Content-Range").and_then(|r| r.rsplit('/').next()).and_then(|n| n.trim().parse().ok());
        let len = whole.or_else(|| response.header("Content-Length").and_then(|n| n.parse().ok())).unwrap_or(0);
        Ranged { agent, url: url.to_owned(), len, pos: 0, reader: Some(Body(response.into_reader())), ranges }
    }

    fn fetch(&self, at: u64) -> std::io::Result<Body> {
        let response = self.agent.get(&self.url).set("Range", &format!("bytes={at}-")).call().map_err(|e| std::io::Error::other(Fault::from(e)))?;
        let whole = response.status() != 206;
        let mut reader = Body(response.into_reader());
        if whole && at > 0 {
            std::io::copy(&mut reader.by_ref().take(at), &mut std::io::sink())?;
        }
        Ok(reader)
    }
}

impl Read for Ranged {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.len > 0 && self.pos >= self.len {
            return Ok(0);
        }
        if self.reader.is_none() {
            self.reader = Some(self.fetch(self.pos)?);
        }
        let n = self.reader.as_mut().map_or(Ok(0), |r| r.read(buf))?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Ranged {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(by) => self.len as i64 + by,
            SeekFrom::Current(by) => self.pos as i64 + by,
        };
        let target = u64::try_from(target).map_err(|_| std::io::Error::other("before the start"))?;
        if target != self.pos {
            self.reader = None;
            self.pos = target;
        }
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
/// been given something.
#[allow(clippy::too_many_arguments)]
fn decode(url: &str, from: f64, sound: &Stream, alive: &Alive, heard: &AtomicBool, arrived: &AtomicBool, shared: &Mutex<Shared>, out: &mut Out, reached: &mut f64) -> Result<(), Fault> {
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
            Some(n) if boxed && n <= WHOLE_MOST => {
                let mut bytes = Vec::with_capacity(n as usize);
                response.into_reader().take(n).read_to_end(&mut bytes)?;
                Box::new(Cursor::new(bytes))
            }
            _ if from > 0.0 => Box::new(Ranged::new(agent, url, response)),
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
    let stated = if let (Some(frames), Some(rate)) = (track.num_frames, params.sample_rate) {
        // As it is read at the start. A reader that can move within the file
        // may only estimate it, which will do where nothing is known yet.
        let mut shared = shared.lock().unwrap();
        if alive.get() && (from <= 0.0 || shared.length <= 0.0) {
            (shared.length, shared.estimated) = (frames as f32 / rate as f32, from > 0.0);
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
    // Gapless: the decoder drops the padding an encoder put at either end.
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(true))?;
    // How far into the track the next audio decoded falls, in seconds.
    let mut clock = opens_at;
    // A playlist's pieces are joined from the one the place is in, and
    // what comes before the place is dropped as it is decoded.
    if from > opens_at && !joined {
        let to = Time::try_from_secs_f64(from).ok_or_else(|| none("no such place"))?;
        match format.seek(SeekMode::Coarse, SeekTo::Time { time: to, track_id: Some(id) }) {
            Ok(seeked) => {
                clock = match time_base {
                    Some(tb) => seeked.actual_ts.get() as f64 * f64::from(tb.numer.get()) / f64::from(tb.denom.get()),
                    None => from,
                };
                decoder.reset();
            }
            Err(Error::IoError(e)) if e.kind() != std::io::ErrorKind::UnexpectedEof => return Err(e.into()),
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
        // What comes before the place asked for is dropped.
        let begins = clock;
        clock += decoded.frames() as f64 / rate.max(1) as f64;
        *reached = clock;
        if clock <= from {
            continue;
        }
        let skip = if begins < from { ((from - begins) * f64::from(rate)).round() as usize } else { 0 };
        let channels = decoded.spec().channels().count().max(1);
        samples.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut samples);
        let frames: Vec<[f32; 2]> = samples
            .chunks_exact(channels)
            .skip(skip)
            .map(|c| if channels == 1 { [c[0], c[0]] } else { [c[0], c[1]] })
            .collect();
        let frames = resampler.feed(&frames, rate);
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
            shared.base = sound.taken() + sound.len() as u64;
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
            let level = (i / 44_100 % 30) as i16 * 1000;
            wav.extend_from_slice(&level.to_le_bytes());
            wav.extend_from_slice(&level.to_le_bytes());
        }
        wav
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
        let (listener, url) = asked_for();
        serve_on(listener, body, ranges, cuts);
        url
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

    fn serve_on(listener: std::net::TcpListener, body: Vec<u8>, ranges: bool, cuts: &[usize]) {
        use std::io::{BufRead, BufReader, Write};
        let mut cuts = cuts.to_vec().into_iter();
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
                let head = if from.is_some() && ranges {
                    format!("HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nContent-Range: bytes {at}-{}/{}\r\nConnection: close\r\n\r\n", body.len() - at, body.len() - 1, body.len())
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                };
                let end = cuts.next().map_or(body.len(), |n| at.saturating_add(n).min(body.len()));
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body[at..end]));
            }
        });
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
    /// `done` says so.
    fn heard_until(player: &mut Player, mut done: impl FnMut(&mut Player, usize) -> bool) -> Vec<[i16; 2]> {
        let started = std::time::Instant::now();
        let mut heard = Vec::new();
        while !done(player, heard.len()) {
            assert!(started.elapsed() < Duration::from_secs(30), "it never came");
            let frames = player.sound.take_frames_for_test(RATE as usize / 4);
            if frames.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
            heard.extend(frames);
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

    /// For a check by hand: the address in `SONORA_PLAY_URL` (an HLS
    /// playlist made with ffmpeg and served on this computer, say) is
    /// played through, moved within to `SONORA_PLAY_SEEK` seconds if set.
    #[test]
    #[ignore]
    fn an_address_from_the_environment_plays() {
        let Ok(url) = std::env::var("SONORA_PLAY_URL") else { return };
        let seek = std::env::var("SONORA_PLAY_SEEK").ok().and_then(|s| s.parse().ok());
        let (heard, _) = played(&url, seek);
        let loud = heard.iter().filter(|f| f[0].unsigned_abs() > 1000).count();
        eprintln!("{:.2} s heard, {loud} frames of it loud", heard.len() as f32 / RATE as f32);
        assert!(loud > 0);
    }
}
