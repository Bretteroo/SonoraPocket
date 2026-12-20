// SPDX-License-Identifier: AGPL-3.0-only

//! The player as a room: a URL the backend resolved is fetched over HTTP,
//! decoded (Symphonia), brought to the card's rate and channels, and fed to
//! the mixer as a stream (`audio::Stream`). One track at a time, on a thread
//! of its own; a new track or a stop ends the one before. On a player with
//! an FM tuner the room plays that too (`fm::Radio`), into the same stream.
//!
//! With crossfade on, each track holds back its last `CROSSFADE` seconds
//! and says it has ended as soon as it has decoded them, so the next one is
//! asked for while the music before them plays. The next track takes that
//! tail and mixes it, fading out, under its own first seconds, fading in,
//! at even power. A next track that comes after the tail has begun follows
//! it with no cut; with no next track the tail plays out as it is. A track
//! no longer than twice the overlap is not crossed, and a pause or a track
//! the owner chose ends an overlap at once. All as Sonora's own room does.

use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sonora_ui::app::LocalOut;
use sonora_ui::sound::RATE;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::audio::Stream;
use crate::fm::{News, Radio};

/// What is held decoded ahead of the card: two seconds, for a network
/// that pauses now and then.
const AHEAD: usize = RATE as usize * 2;
/// A file whose index may come at its end (MP4) is fetched whole first,
/// up to this size; a larger one is tried as it comes.
const WHOLE_MOST: u64 = 96 * 1024 * 1024;
/// How long two tracks overlap with crossfade on, in seconds: what a
/// Sonos speaker overlaps (Sonora measured 11.4 to 12 s on one).
const CROSSFADE: f32 = 12.0;

#[derive(Default)]
struct Shared {
    /// Seconds, when the audio says.
    length: f32,
    /// The track is over: true if it never played.
    end: Option<bool>,
    /// The last seconds of a track that ended with crossfade on, for the
    /// next track to fade under its start.
    tail: Option<Vec<[i16; 2]>>,
    /// Where on the stream's count the playing track began.
    base: u64,
    /// A track said it had ended early, for crossfade, and what it holds
    /// is still to play.
    ending: bool,
    /// The end of what plays is one to cross, as things stand.
    cross: bool,
    /// An overlap under way is to end at once.
    cut: bool,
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

pub struct Player {
    base: String,
    pub sound: Arc<Stream>,
    /// Bumped for each track; a thread whose number is old stops.
    generation: Arc<AtomicU64>,
    shared: Arc<Mutex<Shared>>,
    loaded: bool,
    paused: bool,
    /// The track's thread has nothing more to give.
    done: Arc<AtomicBool>,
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
            done: Arc::new(AtomicBool::new(true)),
            radio,
            tuned: false,
            news: Arc::default(),
        }
    }

    pub fn apply(&mut self, out: LocalOut) {
        match out {
            LocalOut::Play(url) => self.play(&url, false),
            LocalOut::Follow(url) => self.play(&url, true),
            LocalOut::Tune(khz) => self.tune(khz),
            LocalOut::Seek(up) => {
                if let Some(radio) = self.radio.as_ref().filter(|_| self.tuned && self.playing()) {
                    radio.seek(up, self.news.clone());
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
                // An overlap ends at once: the tail is let go.
                let mut shared = self.shared.lock().unwrap();
                shared.tail = None;
                shared.cut = true;
            }
            LocalOut::Resume => self.paused = false,
            LocalOut::Stop => {
                self.generation.fetch_add(1, Ordering::SeqCst);
                self.tuned = false;
                // The end of a list with crossfade on: what is held plays
                // out (`settle`).
                if !self.shared.lock().unwrap().ending {
                    self.sound.clear();
                    self.loaded = false;
                }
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
        self.sound.clear();
        {
            let mut shared = self.shared.lock().unwrap();
            *shared = Shared { cross: shared.cross, ..Shared::default() };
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
        let current = self.generation.clone();
        radio.play(khz, self.sound.clone(), move || current.load(Ordering::SeqCst) == generation, self.news.clone());
    }

    /// Something is to be heard now.
    pub fn playing(&self) -> bool {
        self.loaded && !self.paused
    }

    pub fn position(&self) -> f32 {
        let base = self.shared.lock().unwrap().base;
        self.sound.taken().saturating_sub(base) as f32 / RATE as f32
    }

    pub fn length(&self) -> f32 {
        self.shared.lock().unwrap().length
    }

    /// Once, when the track has ended: whether it failed before any of it
    /// was heard.
    pub fn take_end(&mut self) -> Option<bool> {
        let mut shared = self.shared.lock().unwrap();
        let end = shared.end.take()?;
        // A track ended early for crossfade still has its tail and what is
        // held to play: it stays loaded until they have.
        if shared.tail.is_none() {
            self.loaded = false;
        }
        Some(end)
    }

    /// Called often: a player left only with a tail playing out stops
    /// once it has.
    pub fn settle(&mut self) {
        if self.loaded && self.sound.len() == 0 && self.shared.lock().unwrap().tail.is_none() && self.done.load(Ordering::SeqCst) {
            self.loaded = false;
        }
    }

    /// `follow`: the track before ended by itself, so what is left of it
    /// is kept: a tail waiting to be faded under this one, or one already
    /// playing out, which this one comes after with no cut. A track the
    /// owner chose starts from silence.
    fn play(&mut self, url: &str, follow: bool) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        // Nothing of the tuner's is kept under a track.
        let follow = follow && !std::mem::take(&mut self.tuned);
        let following = follow && (self.shared.lock().unwrap().ending || self.sound.len() > 0);
        self.shared.lock().unwrap().cut = false;
        if !following {
            self.sound.clear();
            let mut shared = self.shared.lock().unwrap();
            shared.tail = None;
            shared.base = 0;
        }
        self.loaded = true;
        self.paused = false;
        {
            let mut shared = self.shared.lock().unwrap();
            shared.length = 0.0;
            shared.end = None;
        }
        self.done = Arc::new(AtomicBool::new(false));
        let url = if url.starts_with('/') { format!("{}{url}", self.base) } else { url.to_owned() };
        let (sound, current, shared, done) = (self.sound.clone(), self.generation.clone(), self.shared.clone(), self.done.clone());
        thread::spawn(move || {
            let alive = || current.load(Ordering::SeqCst) == generation;
            let heard = AtomicBool::new(false);
            let result = decode(&url, &sound, &alive, &heard, &shared);
            if let Err(error) = &result {
                eprintln!("player: {error}");
            }
            let early = matches!(result, Ok(true));
            if early && alive() {
                // Said at once, so the next track is asked for while the
                // music held plays.
                let mut shared = shared.lock().unwrap();
                shared.end = Some(false);
                shared.ending = true;
            }
            let finished = || {
                shared.lock().unwrap().ending = false;
                done.store(true, Ordering::SeqCst);
            };
            // What was decoded plays out before the end is told. A tail
            // nobody has taken when the rest has played goes out as it is.
            while sound.len() > RATE as usize / 20 && (alive() || early) {
                if early && shared.lock().unwrap().tail.is_none() {
                    return finished();
                }
                thread::sleep(Duration::from_millis(20));
            }
            if early {
                let tail = shared.lock().unwrap().tail.take();
                if let Some(tail) = tail {
                    sound.push_frames(&tail);
                }
                return finished();
            }
            while alive() && sound.len() > 0 {
                thread::sleep(Duration::from_millis(50));
            }
            if alive() {
                shared.lock().unwrap().end = Some(result.is_err() && !heard.load(Ordering::SeqCst));
            }
            finished();
        });
    }
}

/// Fetch, decode and feed until the end, a failure, or a newer track. With
/// frames to hold back (crossfade, as `shared` has it from moment to
/// moment), the track's last ones are left in `shared` as its tail at its
/// end, and the answer is true.
fn decode(url: &str, sound: &Stream, alive: &dyn Fn() -> bool, heard: &AtomicBool, shared: &Mutex<Shared>) -> Result<bool, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(20)).build();
    let response = agent.get(url).call().map_err(|e| format!("{e}"))?;
    let mime = response.content_type().to_ascii_lowercase();
    let size: Option<u64> = response.header("Content-Length").and_then(|v| v.parse().ok());
    let mut hint = Hint::new();
    hint.mime_type(&mime);
    let path = url.split(['?', '#']).next().unwrap_or("");
    if let Some((_, ext)) = path.rsplit_once('.').filter(|(_, e)| e.len() <= 4) {
        hint.with_extension(ext);
    }
    let head = Arc::new(Mutex::new(Vec::new()));
    let boxed = mime.contains("mp4") || mime.contains("m4a") || path.ends_with(".m4a") || path.ends_with(".mp4");
    let source: Box<dyn MediaSource> = match size {
        Some(n) if boxed && n <= WHOLE_MOST => {
            let mut bytes = Vec::with_capacity(n as usize);
            response.into_reader().take(n).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            Box::new(Cursor::new(bytes))
        }
        _ => Box::new(ReadOnlySource::new(Head { inner: response.into_reader(), seen: head.clone() })),
    };
    let stream = MediaSourceStream::new(source, Default::default());
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("{mime}: {e}"))?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("no audio in it")?;
    let id = track.id;
    let stated = if let (Some(frames), Some(rate)) = (track.codec_params.n_frames, track.codec_params.sample_rate) {
        shared.lock().unwrap().length = frames as f32 / rate as f32;
        true
    } else {
        false
    };
    // A stream that does not say its length (an MP3 with no header for it)
    // is measured as a browser measures it: its size over the rate its
    // first seconds come at. Once, so that the length does not shift.
    let mut measure = size.filter(|_| !stated).map(|size| (size, 0u64, 0f64));
    eprintln!("player: {} at {} Hz", if mime.is_empty() { "audio" } else { &mime }, track.codec_params.sample_rate.unwrap_or(0));
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let mut resampler = Resampler::default();
    let mut samples: Option<(SampleBuffer<f32>, usize)> = None;
    let mut out = Out::new(0);
    while alive() {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(out.finish(shared)),
            Err(Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) if heard.load(Ordering::SeqCst) => {
                eprintln!("player: stopped: {e}");
                return Ok(out.finish(shared));
            }
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id() != id {
            continue;
        }
        let packet_bytes = packet.data.len() as u64;
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let spec = *decoded.spec();
        if let Some((size, bytes, seconds)) = &mut measure {
            *bytes += packet_bytes;
            *seconds += decoded.frames() as f64 / spec.rate.max(1) as f64;
            if *seconds >= MEASURED_OVER {
                let length = estimated_length(*size, &head.lock().unwrap(), *bytes, *seconds);
                let mut shared = shared.lock().unwrap();
                if shared.length <= 0.0 {
                    shared.length = length;
                }
                measure = None;
            }
        }
        let channels = spec.channels.count().max(1);
        let (buffer, _) = match &mut samples {
            Some((b, frames)) if *frames >= decoded.capacity() => (b, *frames),
            _ => {
                let frames = decoded.capacity();
                let made = samples.insert((SampleBuffer::new(frames as u64, spec), frames));
                (&mut made.0, frames)
            }
        };
        buffer.copy_interleaved_ref(decoded);
        let frames: Vec<[f32; 2]> = buffer
            .samples()
            .chunks_exact(channels)
            .map(|c| if channels == 1 { [c[0], c[0]] } else { [c[0], c[1]] })
            .collect();
        let frames = resampler.feed(&frames, spec.rate);
        {
            let mut shared = shared.lock().unwrap();
            out.hold = shared.hold();
            if std::mem::take(&mut shared.cut) {
                out.under = None;
            }
        }
        let ready = out.add(&frames, sound, shared);
        // Wait for room, so the decoder runs only as far ahead as it should.
        while alive() && !sound.room_for(ready.len()) {
            thread::sleep(Duration::from_millis(20));
        }
        if !alive() {
            break;
        }
        sound.push_frames(&ready);
        heard.store(true, Ordering::SeqCst);
    }
    Ok(false)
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
}

impl Out {
    fn new(hold: usize) -> Out {
        Out { hold, held: Default::default(), under: None, started: false }
    }

    /// Take in decoded frames and give back those ready for the stream.
    fn add(&mut self, frames: &[[i16; 2]], sound: &Stream, shared: &Mutex<Shared>) -> Vec<[i16; 2]> {
        if !self.started {
            self.started = true;
            let mut shared = shared.lock().unwrap();
            self.under = shared.tail.take().map(|t| (t, 0));
            // This track's time counts from where its first frame goes in.
            shared.base = sound.taken() + sound.len() as u64;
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
    fn finish(&mut self, shared: &Mutex<Shared>) -> bool {
        if self.hold == 0 || self.held.is_empty() {
            return false;
        }
        shared.lock().unwrap().tail = Some(self.held.drain(..).collect());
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
        let mut first = Out::new(4);
        let out = first.add(&[[1000, 1000]; 10], &sound, &shared);
        assert_eq!(out.len(), 6);
        assert!(first.finish(&shared));
        assert_eq!(shared.lock().unwrap().tail.as_ref().map(Vec::len), Some(4));
        // The next starts at full strength under the tail's fading.
        let mut next = Out::new(0);
        let out = next.add(&[[0, 0]; 8], &sound, &shared);
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], [1000, 1000], "the tail at its start");
        assert!(out[3][0] < 1000 && out[3][0] > 0, "fading");
        assert_eq!(out[4], [0, 0], "the tail is over");
        assert!(shared.lock().unwrap().tail.is_none());
        // Holding nothing back, a track leaves no tail.
        assert!(!Out::new(0).finish(&shared));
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
}
